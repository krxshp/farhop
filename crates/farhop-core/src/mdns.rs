//! Local network mDNS/Bonjour discovery for LAN remote services.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use mdns_sd::{ResolvedService, ScopedIp, ServiceDaemon, ServiceEvent};

use crate::model::{DeviceSource, DiscoveryRecord, OsHint};

/// DNS-SD service types Farhop browses on the local network.
pub const MDNS_SERVICE_TYPES: [&str; 7] = [
    "_ssh._tcp.local.",
    "_sftp-ssh._tcp.local.",
    "_rfb._tcp.local.",
    "_rdp._tcp.local.",
    "_smb._tcp.local.",
    "_workstation._tcp.local.",
    "_device-info._tcp.local.",
];

const APPLE_MODEL_PREFIXES: [&str; 6] =
    ["macbook", "macstudio", "macmini", "imac", "macpro", "apple"];

/// Failures while starting or stopping the mDNS browse daemon.
#[derive(Debug, thiserror::Error)]
pub enum MdnsError {
    /// The underlying `mdns-sd` daemon returned an error.
    #[error("mdns daemon error: {0}")]
    Daemon(String),
    /// The background browse worker panicked.
    #[error("mdns worker thread panicked")]
    WorkerPanicked,
}

/// One resolved or removed DNS-SD advertisement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MdnsServiceEvent {
    /// A service instance was resolved with host, addresses, and TXT data.
    Resolved(MdnsServiceInfo),
    /// A previously seen service instance left the network.
    Removed {
        /// Full DNS-SD instance name, such as `Studio._ssh._tcp.local.`.
        fullname: String,
        /// Service type, such as `_ssh._tcp.local.`.
        service_type: String,
    },
}

/// Resolved DNS-SD service details used by the aggregator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MdnsServiceInfo {
    /// Full DNS-SD instance name.
    pub fullname: String,
    /// Service type, such as `_ssh._tcp.local.`.
    pub service_type: String,
    /// Advertised target hostname.
    pub hostname: String,
    /// Resolved IPv4 and IPv6 addresses.
    pub addresses: Vec<IpAddr>,
    /// Advertised TCP port.
    pub port: u16,
    /// TXT record key/value pairs.
    pub txt_properties: HashMap<String, String>,
    /// Observation time in Unix epoch milliseconds.
    pub seen_at_ms: i64,
}

#[derive(Debug, Clone)]
struct TrackedService {
    info: MdnsServiceInfo,
    live: bool,
}

#[derive(Debug, Clone, Default)]
struct HostState {
    services: BTreeMap<String, TrackedService>,
}

/// Pure aggregator that turns mDNS service events into per-host discovery records.
#[derive(Debug, Default)]
pub struct MdnsRegistry {
    hosts: BTreeMap<String, HostState>,
    fullname_hosts: HashMap<String, String>,
}

impl MdnsRegistry {
    /// Creates an empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies one resolved or removed service event.
    pub fn apply(&mut self, event: MdnsServiceEvent) {
        match event {
            MdnsServiceEvent::Resolved(info) => self.apply_resolved(info),
            MdnsServiceEvent::Removed {
                fullname,
                service_type,
            } => self.apply_removed(&fullname, &service_type),
        }
    }

    /// Marks services last seen before `cutoff_ms` as expired.
    ///
    /// Hosts whose services have all expired stay in the snapshot with
    /// `online = false` instead of disappearing.
    pub fn mark_stale_before(&mut self, cutoff_ms: i64) {
        for host in self.hosts.values_mut() {
            for tracked in host.services.values_mut() {
                if tracked.live && tracked.info.seen_at_ms < cutoff_ms {
                    tracked.live = false;
                }
            }
        }
    }

    /// Returns the current aggregated discovery records, one per LAN host.
    pub fn snapshot(&self) -> Vec<DiscoveryRecord> {
        self.hosts
            .iter()
            .filter_map(|(dns_name, host)| record_from_host(dns_name, host))
            .collect()
    }

    fn apply_resolved(&mut self, mut info: MdnsServiceInfo) {
        info.service_type = normalize_service_type(&info.service_type);
        if !is_tracked_service_type(&info.service_type) {
            return;
        }
        let Some(dns_name) = normalize_local_hostname(&info.hostname) else {
            return;
        };
        info.hostname = dns_name.clone();

        if let Some(previous_host) = self.fullname_hosts.get(&info.fullname).cloned() {
            if previous_host != dns_name {
                self.remove_fullname_from_host(&previous_host, &info.fullname);
            }
        }

        self.fullname_hosts
            .insert(info.fullname.clone(), dns_name.clone());
        let host = self.hosts.entry(dns_name).or_default();
        host.services
            .insert(info.fullname.clone(), TrackedService { info, live: true });
    }

    fn apply_removed(&mut self, fullname: &str, service_type: &str) {
        let normalized_type = normalize_service_type(service_type);
        let host_key = self.fullname_hosts.get(fullname).cloned().or_else(|| {
            self.hosts.iter().find_map(|(dns_name, host)| {
                host.services.get(fullname).and_then(|tracked| {
                    if tracked.info.service_type == normalized_type {
                        Some(dns_name.clone())
                    } else {
                        None
                    }
                })
            })
        });
        let Some(host_key) = host_key else {
            return;
        };
        if let Some(host) = self.hosts.get_mut(&host_key) {
            if let Some(tracked) = host.services.get_mut(fullname) {
                if tracked.info.service_type == normalized_type || normalized_type.is_empty() {
                    tracked.live = false;
                }
            }
        }
    }

    fn remove_fullname_from_host(&mut self, host_key: &str, fullname: &str) {
        if let Some(host) = self.hosts.get_mut(host_key) {
            host.services.remove(fullname);
            if host.services.is_empty() {
                self.hosts.remove(host_key);
            }
        }
    }
}

/// Background mDNS browser that feeds [`MdnsRegistry`] from `mdns-sd`.
pub struct MdnsDiscoveryHandle {
    daemon: Option<ServiceDaemon>,
    registry: Arc<Mutex<MdnsRegistry>>,
    stop_flag: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
    feeders: Vec<JoinHandle<()>>,
}

impl MdnsDiscoveryHandle {
    /// Starts browsing [`MDNS_SERVICE_TYPES`] and invokes `on_update` after changes.
    pub fn start<F>(on_update: F) -> Result<Self, MdnsError>
    where
        F: Fn(Vec<DiscoveryRecord>) + Send + 'static,
    {
        let daemon = ServiceDaemon::new().map_err(|err| MdnsError::Daemon(err.to_string()))?;
        let registry = Arc::new(Mutex::new(MdnsRegistry::new()));
        let stop_flag = Arc::new(AtomicBool::new(false));
        let (tx, rx) = std::sync::mpsc::channel::<MdnsServiceEvent>();
        let mut feeders: Vec<JoinHandle<()>> = Vec::new();

        for service_type in MDNS_SERVICE_TYPES {
            let receiver = match daemon.browse(service_type) {
                Ok(receiver) => receiver,
                Err(err) => {
                    stop_flag.store(true, Ordering::SeqCst);
                    let _ = daemon.shutdown();
                    drop(tx);
                    for feeder in feeders {
                        let _ = feeder.join();
                    }
                    return Err(MdnsError::Daemon(err.to_string()));
                }
            };
            let tx = tx.clone();
            let stop_flag = Arc::clone(&stop_flag);
            feeders.push(thread::spawn(move || {
                while !stop_flag.load(Ordering::SeqCst) {
                    match receiver.recv_timeout(Duration::from_millis(200)) {
                        Ok(event) => {
                            if let Some(mapped) = map_service_event(event, now_ms()) {
                                if tx.send(mapped).is_err() {
                                    break;
                                }
                            }
                        }
                        Err(mdns_sd::RecvTimeoutError::Timeout) => {}
                        Err(mdns_sd::RecvTimeoutError::Disconnected) => break,
                    }
                }
            }));
        }
        drop(tx);

        let worker_registry = Arc::clone(&registry);
        let worker_stop = Arc::clone(&stop_flag);
        let worker = thread::spawn(move || {
            while !worker_stop.load(Ordering::SeqCst) {
                match rx.recv_timeout(Duration::from_millis(200)) {
                    Ok(event) => {
                        let snapshot = {
                            let mut registry = worker_registry
                                .lock()
                                .unwrap_or_else(|poisoned| poisoned.into_inner());
                            registry.apply(event);
                            registry.snapshot()
                        };
                        on_update(snapshot);
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        });

        Ok(Self {
            daemon: Some(daemon),
            registry,
            stop_flag,
            worker: Some(worker),
            feeders,
        })
    }

    /// Returns the latest aggregated LAN discovery records.
    pub fn snapshot(&self) -> Vec<DiscoveryRecord> {
        self.registry
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .snapshot()
    }

    /// Stops browsing, shuts down the daemon, and joins background threads.
    pub fn stop(&mut self) -> Result<(), MdnsError> {
        self.stop_flag.store(true, Ordering::SeqCst);
        if let Some(daemon) = self.daemon.take() {
            for service_type in MDNS_SERVICE_TYPES {
                let _ = daemon.stop_browse(service_type);
            }
            match daemon.shutdown() {
                Ok(status) => {
                    let _ = status.recv_timeout(Duration::from_secs(2));
                }
                Err(err) => {
                    self.join_threads()?;
                    return Err(MdnsError::Daemon(err.to_string()));
                }
            }
        }
        self.join_threads()
    }

    fn join_threads(&mut self) -> Result<(), MdnsError> {
        for feeder in self.feeders.drain(..) {
            feeder.join().map_err(|_| MdnsError::WorkerPanicked)?;
        }
        if let Some(worker) = self.worker.take() {
            worker.join().map_err(|_| MdnsError::WorkerPanicked)?;
        }
        Ok(())
    }
}

impl Drop for MdnsDiscoveryHandle {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

/// Converts a resolved `mdns-sd` service into aggregator input.
pub fn service_info_from_resolved(resolved: &ResolvedService, seen_at_ms: i64) -> MdnsServiceInfo {
    let mut txt_properties = HashMap::new();
    for property in resolved.txt_properties.iter() {
        txt_properties.insert(property.key().to_string(), property.val_str().to_string());
    }
    let addresses = resolved
        .addresses
        .iter()
        .map(ScopedIp::to_ip_addr)
        .collect();
    MdnsServiceInfo {
        fullname: resolved.fullname.clone(),
        service_type: normalize_service_type(&resolved.ty_domain),
        hostname: resolved.host.clone(),
        addresses,
        port: resolved.port,
        txt_properties,
        seen_at_ms,
    }
}

fn map_service_event(event: ServiceEvent, seen_at_ms: i64) -> Option<MdnsServiceEvent> {
    match event {
        ServiceEvent::ServiceResolved(resolved) => Some(MdnsServiceEvent::Resolved(
            service_info_from_resolved(&resolved, seen_at_ms),
        )),
        ServiceEvent::ServiceRemoved(service_type, fullname) => Some(MdnsServiceEvent::Removed {
            fullname,
            service_type: normalize_service_type(&service_type),
        }),
        _ => None,
    }
}

fn record_from_host(dns_name: &str, host: &HostState) -> Option<DiscoveryRecord> {
    if host.services.is_empty() {
        return None;
    }

    let live_services: Vec<&TrackedService> = host
        .services
        .values()
        .filter(|tracked| tracked.live)
        .collect();
    let online = !live_services.is_empty();
    let source_services: Vec<&TrackedService> = if online {
        live_services
    } else {
        host.services.values().collect()
    };
    let last_seen_at = host
        .services
        .values()
        .map(|tracked| tracked.info.seen_at_ms)
        .max();
    let hostname = dns_name
        .strip_suffix(".local")
        .unwrap_or(dns_name)
        .to_string();

    Some(DiscoveryRecord {
        source: DeviceSource::Mdns,
        source_key: dns_name.to_string(),
        hostname: Some(hostname),
        dns_name: Some(dns_name.to_string()),
        ip_addresses: collect_ip_addresses(&source_services),
        os_hint: infer_os_hint(&source_services),
        online,
        last_seen_at,
        services: collect_service_tags(&source_services),
        ports: collect_ports(&source_services),
        tags: vec!["lan".to_string()],
        username: None,
    })
}

fn collect_ip_addresses(services: &[&TrackedService]) -> Vec<String> {
    let mut ipv4 = HashSet::new();
    let mut ipv6 = HashSet::new();
    for tracked in services {
        for address in &tracked.info.addresses {
            match address {
                IpAddr::V4(v4) if is_usable_ipv4(*v4) => {
                    ipv4.insert(*v4);
                }
                IpAddr::V6(v6) if is_usable_ipv6(*v6) => {
                    ipv6.insert(*v6);
                }
                _ => {}
            }
        }
    }

    let mut ipv4: Vec<Ipv4Addr> = ipv4.into_iter().collect();
    ipv4.sort();
    let mut ipv6: Vec<Ipv6Addr> = ipv6.into_iter().collect();
    ipv6.sort();

    ipv4.into_iter()
        .map(|ip| ip.to_string())
        .chain(ipv6.into_iter().map(|ip| ip.to_string()))
        .collect()
}

fn collect_service_tags(services: &[&TrackedService]) -> Vec<String> {
    let mut tags = Vec::new();
    for service_type in MDNS_SERVICE_TYPES {
        if let Some(tag) = protocol_tag(service_type) {
            if services
                .iter()
                .any(|tracked| tracked.info.service_type == service_type)
                && !tags.iter().any(|existing| existing == tag)
            {
                tags.push(tag.to_string());
            }
        }
    }
    tags
}

fn collect_ports(services: &[&TrackedService]) -> Vec<u16> {
    let mut ports: Vec<u16> = services
        .iter()
        .map(|tracked| tracked.info.port)
        .filter(|port| *port > 0)
        .collect();
    ports.sort_unstable();
    ports.dedup();
    ports
}

fn infer_os_hint(services: &[&TrackedService]) -> Option<OsHint> {
    if services
        .iter()
        .any(|tracked| apple_model_hint(&tracked.info))
    {
        return Some(OsHint::MacOs);
    }
    if services
        .iter()
        .any(|tracked| tracked.info.service_type == "_workstation._tcp.local.")
    {
        return Some(OsHint::Linux);
    }
    if services
        .iter()
        .any(|tracked| tracked.info.service_type == "_rdp._tcp.local.")
    {
        return Some(OsHint::Windows);
    }
    if services
        .iter()
        .any(|tracked| tracked.info.service_type == "_rfb._tcp.local.")
    {
        return Some(OsHint::MacOs);
    }
    None
}

fn apple_model_hint(info: &MdnsServiceInfo) -> bool {
    let Some(model) = txt_value(&info.txt_properties, "model") else {
        return false;
    };
    let normalized = model.trim().to_ascii_lowercase();
    APPLE_MODEL_PREFIXES
        .iter()
        .any(|prefix| normalized.starts_with(prefix))
}

fn txt_value<'a>(properties: &'a HashMap<String, String>, key: &str) -> Option<&'a str> {
    properties.iter().find_map(|(candidate, value)| {
        if candidate.eq_ignore_ascii_case(key) {
            Some(value.as_str())
        } else {
            None
        }
    })
}

fn protocol_tag(service_type: &str) -> Option<&'static str> {
    match service_type {
        "_ssh._tcp.local." => Some("ssh"),
        "_sftp-ssh._tcp.local." => Some("sftp"),
        "_rfb._tcp.local." => Some("vnc"),
        "_rdp._tcp.local." => Some("rdp"),
        "_smb._tcp.local." => Some("smb"),
        "_workstation._tcp.local." => Some("workstation"),
        _ => None,
    }
}

fn is_tracked_service_type(service_type: &str) -> bool {
    MDNS_SERVICE_TYPES.contains(&service_type)
}

fn normalize_service_type(service_type: &str) -> String {
    let trimmed = service_type
        .trim()
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if trimmed.is_empty() {
        String::new()
    } else {
        format!("{trimmed}.")
    }
}

/// Normalizes an mDNS hostname to lowercase `name.local` without a trailing dot.
pub fn normalize_local_hostname(hostname: &str) -> Option<String> {
    let trimmed = hostname.trim().trim_end_matches('.').to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.contains('.') {
        Some(trimmed)
    } else {
        Some(format!("{trimmed}.local"))
    }
}

fn is_usable_ipv4(ip: Ipv4Addr) -> bool {
    !ip.is_unspecified() && !ip.is_multicast() && !ip.is_broadcast()
}

fn is_usable_ipv6(ip: Ipv6Addr) -> bool {
    !ip.is_unspecified() && !ip.is_multicast() && !ip.is_unicast_link_local()
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{Ipv4Addr, Ipv6Addr};

    #[test]
    fn normalize_hostname_adds_local_suffix() {
        assert_eq!(
            normalize_local_hostname("Studio.local."),
            Some("studio.local".to_string())
        );
        assert_eq!(
            normalize_local_hostname("homelab"),
            Some("homelab.local".to_string())
        );
    }

    #[test]
    fn protocol_tags_cover_browsed_types() {
        assert_eq!(protocol_tag("_ssh._tcp.local."), Some("ssh"));
        assert_eq!(protocol_tag("_device-info._tcp.local."), None);
        assert!(is_usable_ipv4(Ipv4Addr::new(192, 0, 2, 10)));
        assert!(!is_usable_ipv6(
            "fe80::1".parse::<Ipv6Addr>().expect("link-local")
        ));
    }
}
