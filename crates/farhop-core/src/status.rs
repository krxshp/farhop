//! Online status checks and strictly opt-in protocol port probing.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::sync::Semaphore;
use tokio::time::timeout;

use crate::model::{Device, DeviceSource, OnlineStatus, Protocol};
use crate::protocols::{format_host_for_authority, has_control_char, is_valid_host};
use crate::tailscale_cli::default_port_for_protocol;

/// Default TCP connect timeout for status and port probes.
pub const DEFAULT_PROBE_TIMEOUT: Duration = Duration::from_millis(1500);

/// Default online-status cache TTL.
pub const DEFAULT_STATUS_CACHE_TTL: Duration = Duration::from_secs(60);

/// Maximum concurrent TCP probes.
pub const DEFAULT_MAX_CONCURRENCY: usize = 16;

/// Standard remote ports probed only after an explicit opt-in or single-host trigger.
pub const REMOTE_PROBE_PORTS: [(u16, Protocol); 4] = [
    (3389, Protocol::Rdp),
    (22, Protocol::Ssh),
    (5900, Protocol::Vnc),
    (21118, Protocol::RustDesk),
];

/// One device query for [`StatusChecker`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusQuery {
    /// Canonical device id used as the result map key.
    pub device_id: String,
    /// True when every source on the device is Tailscale.
    pub tailscale_only: bool,
    /// Tailscale CLI online signal, when already known.
    pub tailscale_online: Option<bool>,
    /// Host or IP to probe for LAN, saved, and SSH devices.
    pub host: Option<String>,
    /// Primary protocol port to probe.
    pub port: Option<u16>,
}

impl StatusQuery {
    /// Builds a query from a [`Device`] and an optional Tailscale online signal.
    pub fn from_device(device: &Device, tailscale_online: Option<bool>) -> Self {
        let tailscale_only = is_tailscale_only(device);
        let (host, port) = primary_probe_target(device);
        Self {
            device_id: device.id.clone(),
            tailscale_only,
            tailscale_online,
            host,
            port,
        }
    }
}

/// Bounded async TCP reachability checker with a short TTL cache.
#[derive(Clone)]
pub struct StatusChecker {
    timeout: Duration,
    cache_ttl: Duration,
    concurrency: usize,
    cache: Arc<Mutex<HashMap<(String, u16), CacheEntry>>>,
}

#[derive(Clone, Copy)]
struct CacheEntry {
    status: OnlineStatus,
    stored_at: Instant,
}

impl Default for StatusChecker {
    fn default() -> Self {
        Self::new()
    }
}

impl StatusChecker {
    /// Creates a checker with PLAN.md defaults: 1.5s timeout, 16 concurrent, 60s TTL.
    pub fn new() -> Self {
        Self::with_config(
            DEFAULT_PROBE_TIMEOUT,
            DEFAULT_STATUS_CACHE_TTL,
            DEFAULT_MAX_CONCURRENCY,
        )
    }

    /// Creates a checker with explicit timeout, cache TTL, and concurrency.
    pub fn with_config(timeout: Duration, cache_ttl: Duration, concurrency: usize) -> Self {
        Self {
            timeout,
            cache_ttl,
            concurrency: concurrency.max(1),
            cache: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Returns online status keyed by `device_id`.
    ///
    /// Tailscale-only devices with an existing Tailscale online signal are
    /// returned directly and never receive extra TCP packets. LAN, saved, and
    /// SSH devices are probed only when `online_status_enabled` is true.
    pub async fn check_devices(
        &self,
        queries: &[StatusQuery],
        online_status_enabled: bool,
    ) -> HashMap<String, OnlineStatus> {
        let semaphore = Arc::new(Semaphore::new(self.concurrency));
        let mut handles = Vec::with_capacity(queries.len());

        for query in queries {
            let checker = self.clone();
            let query = query.clone();
            let semaphore = Arc::clone(&semaphore);
            handles.push(tokio::spawn(async move {
                let status = checker
                    .check_one(&query, online_status_enabled, semaphore)
                    .await;
                (query.device_id, status)
            }));
        }

        let mut results = HashMap::with_capacity(queries.len());
        for handle in handles {
            if let Ok((device_id, status)) = handle.await {
                results.insert(device_id, status);
            }
        }
        results
    }

    async fn check_one(
        &self,
        query: &StatusQuery,
        online_status_enabled: bool,
        semaphore: Arc<Semaphore>,
    ) -> OnlineStatus {
        if query.tailscale_only {
            if let Some(online) = query.tailscale_online {
                return if online {
                    OnlineStatus::Online
                } else {
                    OnlineStatus::Offline
                };
            }
        }

        if !online_status_enabled {
            return OnlineStatus::Unknown;
        }

        let Some(host) =
            query.host.as_deref().map(str::trim).filter(|value| {
                !value.is_empty() && !has_control_char(value) && is_valid_host(value)
            })
        else {
            return OnlineStatus::Unknown;
        };
        let Some(port) = query.port.filter(|port| *port != 0) else {
            return OnlineStatus::Unknown;
        };

        if let Some(cached) = self.cached_status(host, port) {
            return cached;
        }

        let _permit = match semaphore.acquire_owned().await {
            Ok(permit) => permit,
            Err(_) => return OnlineStatus::Unknown,
        };

        if let Some(cached) = self.cached_status(host, port) {
            return cached;
        }

        let online = tcp_port_open(host, port, self.timeout).await;
        let status = if online {
            OnlineStatus::Online
        } else {
            OnlineStatus::Offline
        };
        self.store_status(host, port, status);
        status
    }

    fn cached_status(&self, host: &str, port: u16) -> Option<OnlineStatus> {
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        let entry = cache.get(&(host.to_string(), port))?;
        if entry.stored_at.elapsed() <= self.cache_ttl {
            Some(entry.status)
        } else {
            None
        }
    }

    fn store_status(&self, host: &str, port: u16, status: OnlineStatus) {
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        cache.insert(
            (host.to_string(), port),
            CacheEntry {
                status,
                stored_at: Instant::now(),
            },
        );
    }
}

/// Probes the standard remote ports on one already-discovered host when enabled.
///
/// Returns an empty list when `port_probing_enabled` is false. Never scans a
/// subnet or any host that was not passed in.
pub async fn probe_host_ports(host: &str, port_probing_enabled: bool) -> Vec<(u16, Protocol)> {
    if !port_probing_enabled {
        return Vec::new();
    }
    probe_single_host_ports(host).await
}

/// Explicit single-host "Detect Ports" probe of [`REMOTE_PROBE_PORTS`].
pub async fn probe_single_host_ports(host: &str) -> Vec<(u16, Protocol)> {
    probe_ports(host, &REMOTE_PROBE_PORTS, DEFAULT_PROBE_TIMEOUT).await
}

/// Probes a caller-supplied port list on a single host with bounded concurrency.
pub async fn probe_ports(
    host: &str,
    ports: &[(u16, Protocol)],
    probe_timeout: Duration,
) -> Vec<(u16, Protocol)> {
    let host = host.trim();
    if host.is_empty() || has_control_char(host) || !is_valid_host(host) {
        return Vec::new();
    }

    let semaphore = Arc::new(Semaphore::new(DEFAULT_MAX_CONCURRENCY));
    let mut handles = Vec::with_capacity(ports.len());
    for &(port, protocol) in ports {
        if port == 0 {
            continue;
        }
        let host = host.to_string();
        let semaphore = Arc::clone(&semaphore);
        handles.push(tokio::spawn(async move {
            let _permit = semaphore.acquire_owned().await.ok()?;
            if tcp_port_open(&host, port, probe_timeout).await {
                Some((port, protocol))
            } else {
                None
            }
        }));
    }

    let mut discovered = Vec::new();
    for handle in handles {
        if let Ok(Some(found)) = handle.await {
            discovered.push(found);
        }
    }
    discovered.sort_by_key(|(port, _)| *port);
    discovered
}

fn is_tailscale_only(device: &Device) -> bool {
    if device.endpoints.is_empty() {
        return false;
    }
    device
        .endpoints
        .iter()
        .all(|endpoint| endpoint.source == DeviceSource::Tailscale)
}

fn primary_probe_target(device: &Device) -> (Option<String>, Option<u16>) {
    let endpoint = device
        .endpoints
        .iter()
        .find(|endpoint| endpoint.is_primary && endpoint.host.is_some())
        .or_else(|| {
            device
                .endpoints
                .iter()
                .find(|endpoint| endpoint.host.is_some())
        });

    if let Some(endpoint) = endpoint {
        let host = endpoint.host.clone();
        let port = endpoint
            .port
            .or_else(|| default_port_for_protocol(endpoint.protocol))
            .or_else(|| default_port_for_protocol(device.default_protocol));
        return (host, port);
    }

    let host = device.ip_addresses.first().cloned();
    let port = default_port_for_protocol(device.default_protocol);
    (host, port)
}

async fn tcp_port_open(host: &str, port: u16, connect_timeout: Duration) -> bool {
    let target = format_host_for_authority(host, Some(port));
    matches!(
        timeout(connect_timeout, TcpStream::connect(target)).await,
        Ok(Ok(_))
    )
}
