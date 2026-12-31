//! Desktop shell state: storage, discovery orchestration, and launch helpers.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use farhop_core::importers::{read_ssh_config_hosts, scan_rdp_folders};
use farhop_core::launcher::{
    build_launch_plan, LaunchPlan, LaunchTarget, NativeOsLauncher, OsLauncher, TargetOs,
};
use farhop_core::mdns::MdnsDiscoveryHandle;
use farhop_core::model::{
    AppSettings, Device, DeviceEndpoint, DeviceSource, DiscoveryRecord, OnlineStatus, Protocol,
    ProviderStatus, RecentLaunch,
};
use farhop_core::protocols::{
    build_ssh_command, detect_direct_query, normalize_protocol, protocol_label, split_host_and_port,
};
use farhop_core::recents::{recent_direct_query, recent_payload_json, recent_recorded_destination};
use farhop_core::reconciler::{
    preferred_address_for_device, reconcile_devices, split_merged_device, SplitRule,
};
use farhop_core::secrets::{KeyringSecretStore, SecretStore, TAILSCALE_API_TOKEN_KEY};
use farhop_core::status::{probe_host_ports, StatusChecker, StatusQuery};
use farhop_core::storage::{ImportMode, Storage};
use farhop_core::tailscale_api::{
    discover_tailscale_api, ReqwestTailscaleApiClient, TailscaleApiConfig, TailscaleApiHttpClient,
};
use farhop_core::tailscale_cli::{default_port_for_protocol, discover_tailscale_cli};
use farhop_core::wol::{send_magic_packet, wait_until_online};
use serde::Serialize;
use uuid::Uuid;

/// Environment override for the Farhop data directory.
pub const DATA_DIR_ENV: &str = "FARHOP_DATA_DIR";

/// When set to `1`, launches are planned and recorded without spawning clients.
pub const DRY_RUN_ENV: &str = "FARHOP_DRY_RUN_LAUNCH";

const SPLIT_RULES_FILE: &str = "split-rules.json";
const RECENTS_LIMIT: usize = 50;

type MdnsUpdateHandler = Arc<dyn Fn(Vec<DiscoveryRecord>) + Send + Sync>;

/// Snapshot returned by `get_snapshot`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppSnapshot {
    pub devices: Vec<Device>,
    pub recents: Vec<RecentLaunch>,
    pub providers: Vec<ProviderStatus>,
    pub settings: AppSettings,
    pub hotkey_error: Option<String>,
    pub has_tailscale_api_token: bool,
}

/// One detected native client.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DetectedClient {
    pub protocol: String,
    pub name: String,
    pub path: Option<String>,
    pub installed: bool,
}

/// Result of probing one device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PortProbeResult {
    pub port: u16,
    pub protocol: Protocol,
}

/// Managed application state for the Tauri shell.
pub struct AppState {
    pub data_dir: PathBuf,
    pub rdp_cache_dir: PathBuf,
    pub storage: Storage,
    pub secrets: Box<dyn SecretStore>,
    pub status_checker: StatusChecker,
    pub mdns: Mutex<Option<MdnsDiscoveryHandle>>,
    pub devices: Mutex<Vec<Device>>,
    pub providers: Mutex<Vec<ProviderStatus>>,
    pub split_rules: Mutex<Vec<SplitRule>>,
    pub hotkey_error: Mutex<Option<String>>,
    mdns_on_update: Mutex<Option<MdnsUpdateHandler>>,
    tailscale_api_http: Mutex<Option<Box<dyn TailscaleApiHttpClient>>>,
}

impl AppState {
    /// Opens production state using the OS keyring.
    pub fn open(data_dir: PathBuf) -> Result<Self, String> {
        Self::open_with_secrets(data_dir, Box::new(KeyringSecretStore::new()))
    }

    /// Opens state with an explicit secret store. Used by tests and production.
    pub fn open_with_secrets(
        data_dir: PathBuf,
        secrets: Box<dyn SecretStore>,
    ) -> Result<Self, String> {
        fs::create_dir_all(&data_dir).map_err(|err| err.to_string())?;
        let rdp_cache_dir = data_dir.join("rdp-cache");
        fs::create_dir_all(&rdp_cache_dir).map_err(|err| err.to_string())?;
        let storage = Storage::open(data_dir.join("farhop.db")).map_err(|err| err.to_string())?;
        let split_rules = load_split_rules(&data_dir);
        let state = Self {
            data_dir,
            rdp_cache_dir,
            storage,
            secrets,
            status_checker: StatusChecker::new(),
            mdns: Mutex::new(None),
            devices: Mutex::new(Vec::new()),
            providers: Mutex::new(Vec::new()),
            split_rules: Mutex::new(split_rules),
            hotkey_error: Mutex::new(None),
            mdns_on_update: Mutex::new(None),
            tailscale_api_http: Mutex::new(None),
        };
        state.rebuild_from_storage()?;
        Ok(state)
    }

    /// Rebuilds the in-memory inventory from saved devices and the discovery cache.
    ///
    /// Saved rows decode with `online_status = unknown`. Live dots from the last
    /// status check are copied back when discovery did not supply a signal.
    pub fn rebuild_from_storage(&self) -> Result<(), String> {
        let settings = self.settings()?;
        let saved = self
            .storage
            .list_devices(true)
            .map_err(|err| err.to_string())?;
        let cached = self
            .storage
            .list_discovery_cache(None)
            .map_err(|err| err.to_string())?;
        let split_rules = lock(&self.split_rules).clone();
        let previous_status: HashMap<String, OnlineStatus> = lock(&self.devices)
            .iter()
            .map(|device| (device.id.clone(), device.online_status))
            .collect();
        let mut devices =
            reconcile_devices(&saved, &cached, &split_rules, settings.preferred_route);
        preserve_online_status(&mut devices, &previous_status);
        *lock(&self.devices) = devices;
        Ok(())
    }

    /// Loads settings, returning defaults when none have been saved.
    pub fn settings(&self) -> Result<AppSettings, String> {
        self.storage.get_settings().map_err(|err| err.to_string())
    }

    /// Builds the frontend snapshot from cached inventory.
    pub fn snapshot(&self) -> Result<AppSnapshot, String> {
        let devices = self.cached_devices();
        let recents = self
            .storage
            .list_recents(RECENTS_LIMIT)
            .map_err(|err| err.to_string())?;
        let providers = lock(&self.providers).clone();
        let settings = self.settings()?;
        let hotkey_error = lock(&self.hotkey_error).clone();
        let has_tailscale_api_token = self
            .secrets
            .has_secret(TAILSCALE_API_TOKEN_KEY)
            .unwrap_or(false);
        Ok(AppSnapshot {
            devices,
            recents,
            providers,
            settings,
            hotkey_error,
            has_tailscale_api_token,
        })
    }

    /// Returns the cached reconciled device list.
    pub fn cached_devices(&self) -> Vec<Device> {
        lock(&self.devices).clone()
    }

    /// Finds a cached or saved device by id.
    pub fn find_device(&self, device_id: &str) -> Result<Device, String> {
        if let Some(device) = self
            .cached_devices()
            .into_iter()
            .find(|device| device.id == device_id)
        {
            return Ok(device);
        }
        self.storage
            .get_device(device_id)
            .map_err(|err| err.to_string())?
            .ok_or_else(|| format!("Device '{device_id}' was not found."))
    }

    /// Runs discovery, reconciles devices, updates status, and caches the result.
    pub async fn refresh_all(&self) -> Result<(), String> {
        let settings = self.settings()?;
        self.sync_mdns(settings.mdns_enabled);

        let mut discovered = Vec::new();
        let mut providers = Vec::new();
        let mut tailscale_records = Vec::new();

        if settings.tailscale_cli_enabled {
            let (records, status) = discover_tailscale_cli(settings.show_mobile_peers).await;
            tailscale_records.extend(records);
            providers.push(status);
        } else {
            providers.push(disabled_provider(DeviceSource::Tailscale, "Tailscale CLI"));
        }

        if settings.tailscale_api_enabled {
            let (records, status) = self.discover_tailscale_api(&settings);
            merge_tailscale_records(&mut tailscale_records, records);
            providers.push(status);
        }

        self.storage
            .replace_discovery_cache(DeviceSource::Tailscale, &tailscale_records)
            .map_err(|err| err.to_string())?;
        discovered.extend(tailscale_records);

        let mdns_records = self.mdns_snapshot();
        self.storage
            .replace_discovery_cache(DeviceSource::Mdns, &mdns_records)
            .map_err(|err| err.to_string())?;
        providers.push(ProviderStatus {
            source: DeviceSource::Mdns,
            available: settings.mdns_enabled && lock(&self.mdns).is_some(),
            enabled: settings.mdns_enabled,
            device_count: mdns_records.len() as u32,
            message: if settings.mdns_enabled {
                None
            } else {
                Some("Local network discovery is turned off.".to_string())
            },
            last_refreshed_at: Some(now_ms()),
        });
        discovered.extend(mdns_records);

        let ssh_records = if settings.ssh_config_enabled {
            match read_ssh_config_hosts() {
                Ok(hosts) => {
                    let records: Vec<DiscoveryRecord> = hosts
                        .iter()
                        .map(|host| host.to_discovery_record())
                        .collect();
                    providers.push(ProviderStatus {
                        source: DeviceSource::SshConfig,
                        available: true,
                        enabled: true,
                        device_count: records.len() as u32,
                        message: None,
                        last_refreshed_at: Some(now_ms()),
                    });
                    records
                }
                Err(err) => {
                    providers.push(ProviderStatus {
                        source: DeviceSource::SshConfig,
                        available: false,
                        enabled: true,
                        device_count: 0,
                        message: Some(format!("Could not read SSH config: {err}")),
                        last_refreshed_at: Some(now_ms()),
                    });
                    Vec::new()
                }
            }
        } else {
            providers.push(disabled_provider(DeviceSource::SshConfig, "SSH config"));
            Vec::new()
        };
        self.storage
            .replace_discovery_cache(DeviceSource::SshConfig, &ssh_records)
            .map_err(|err| err.to_string())?;
        discovered.extend(ssh_records);

        let rdp_folders: Vec<PathBuf> = settings.rdp_folders.iter().map(PathBuf::from).collect();
        let scan = scan_rdp_folders(&rdp_folders, settings.rdp_folders_recursive);
        let rdp_records: Vec<DiscoveryRecord> = scan
            .profiles
            .iter()
            .map(|profile| profile.to_discovery_record())
            .collect();
        let rdp_message = if scan.errors.is_empty() {
            None
        } else {
            Some(format!(
                "{} RDP folder(s) could not be scanned.",
                scan.errors.len()
            ))
        };
        providers.push(ProviderStatus {
            source: DeviceSource::RdpFile,
            available: rdp_message.is_none(),
            enabled: !settings.rdp_folders.is_empty(),
            device_count: rdp_records.len() as u32,
            message: rdp_message,
            last_refreshed_at: Some(now_ms()),
        });
        self.storage
            .replace_discovery_cache(DeviceSource::RdpFile, &rdp_records)
            .map_err(|err| err.to_string())?;
        discovered.extend(rdp_records);

        let saved = self
            .storage
            .list_devices(true)
            .map_err(|err| err.to_string())?;
        let split_rules = lock(&self.split_rules).clone();
        let mut devices =
            reconcile_devices(&saved, &discovered, &split_rules, settings.preferred_route);

        let queries: Vec<StatusQuery> = devices
            .iter()
            .map(|device| {
                let tailscale_online = tailscale_online_hint(device, &discovered);
                StatusQuery::from_device(device, tailscale_online)
            })
            .collect();
        let statuses = self
            .status_checker
            .check_devices(&queries, settings.online_status_enabled)
            .await;
        for device in &mut devices {
            if let Some(status) = statuses.get(&device.id) {
                device.online_status = *status;
            }
        }

        *lock(&self.devices) = devices;
        *lock(&self.providers) = providers;
        Ok(())
    }

    /// Registers the callback used when LAN records change.
    ///
    /// Call this before the first [`Self::sync_mdns`] so updates are not dropped.
    pub fn set_mdns_update_handler<F>(&self, handler: F)
    where
        F: Fn(Vec<DiscoveryRecord>) + Send + Sync + 'static,
    {
        *lock(&self.mdns_on_update) = Some(Arc::new(handler));
    }

    /// Starts or stops mDNS to match the current setting.
    pub fn sync_mdns(&self, enabled: bool) {
        let mut guard = lock(&self.mdns);
        if enabled {
            if guard.is_none() {
                let on_update = lock(&self.mdns_on_update).clone();
                if let Ok(handle) = MdnsDiscoveryHandle::start(move |records| {
                    if let Some(handler) = on_update.as_ref() {
                        handler(records);
                    }
                }) {
                    *guard = Some(handle);
                }
            }
        } else if let Some(mut handle) = guard.take() {
            let _ = handle.stop();
        }
    }

    /// Writes a LAN snapshot into the discovery cache and rebuilds inventory.
    pub fn apply_mdns_records(&self, records: &[DiscoveryRecord]) -> Result<(), String> {
        let settings = self.settings()?;
        if !settings.mdns_enabled {
            return Ok(());
        }
        if records
            .iter()
            .any(|record| record.source != DeviceSource::Mdns)
        {
            return Err("mDNS updates must use the mdns discovery source.".to_string());
        }
        self.storage
            .replace_discovery_cache(DeviceSource::Mdns, records)
            .map_err(|err| err.to_string())?;
        self.rebuild_from_storage()?;
        let mut providers = lock(&self.providers);
        if let Some(status) = providers
            .iter_mut()
            .find(|provider| provider.source == DeviceSource::Mdns)
        {
            status.available = true;
            status.enabled = true;
            status.device_count = records.len() as u32;
            status.message = None;
            status.last_refreshed_at = Some(now_ms());
        }
        Ok(())
    }

    fn mdns_snapshot(&self) -> Vec<DiscoveryRecord> {
        lock(&self.mdns)
            .as_ref()
            .map(MdnsDiscoveryHandle::snapshot)
            .unwrap_or_default()
    }

    fn discover_tailscale_api(
        &self,
        settings: &AppSettings,
    ) -> (Vec<DiscoveryRecord>, ProviderStatus) {
        let config = TailscaleApiConfig {
            enabled: true,
            tailnet: settings.tailscale_tailnet.clone(),
            show_mobile_peers: settings.show_mobile_peers,
        };
        let store = SecretStoreRef(self.secrets.as_ref());
        if let Some(client) = lock(&self.tailscale_api_http).as_ref() {
            return discover_tailscale_api(&config, &store, client.as_ref());
        }
        match ReqwestTailscaleApiClient::new() {
            Ok(client) => discover_tailscale_api(&config, &store, &client),
            Err(_) => (
                Vec::new(),
                ProviderStatus {
                    source: DeviceSource::Tailscale,
                    available: false,
                    enabled: true,
                    device_count: 0,
                    message: Some("Tailscale API client could not be created.".to_string()),
                    last_refreshed_at: Some(now_ms()),
                },
            ),
        }
    }

    /// Replaces the Tailscale API HTTP client. Used by headless tests.
    #[cfg(test)]
    pub fn set_tailscale_api_http_client_for_tests(&self, client: Box<dyn TailscaleApiHttpClient>) {
        *lock(&self.tailscale_api_http) = Some(client);
    }

    /// Plans and optionally executes a device launch, then records a recent.
    pub fn launch_device(
        &self,
        device_id: &str,
        protocol_override: Option<&str>,
        host_override: Option<&str>,
    ) -> Result<LaunchPlan, String> {
        let device = self.find_device(device_id)?;
        let settings = self.settings()?;
        let protocol = parse_protocol_override(protocol_override)?;
        let mut target = launch_target_for_device(&device, protocol, &settings)?;
        if let Some(host) = host_override
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            apply_launch_host_override(&mut target, host);
        }
        self.execute_target(&device.id, &target, protocol, &settings)
    }

    /// Launches a typed or pasted Quick Switcher query.
    pub fn launch_direct_query(
        &self,
        query: &str,
        protocol_override: Option<&str>,
    ) -> Result<LaunchPlan, String> {
        let trimmed = query.trim();
        if trimmed.is_empty() {
            return Err("Enter a device name or connection target.".to_string());
        }
        if let Some(device) = self.match_device_query(trimmed) {
            return self.launch_device(&device.id, protocol_override, None);
        }
        if self.match_hidden_device_query(trimmed) && !query_is_direct_address_or_url(trimmed) {
            return Err("That query is not a known device or connection target.".to_string());
        }
        let protocol = parse_protocol_override(protocol_override)?;
        let connection = detect_direct_query(trimmed, protocol)
            .ok_or_else(|| "That query is not a known device or connection target.".to_string())?;
        let settings = self.settings()?;
        let target = LaunchTarget {
            label: connection.label,
            protocol: connection.protocol,
            host: connection.host,
            port: connection.port,
            username: connection.username,
            rdp_file: None,
            rustdesk_id: connection.rustdesk_id,
            anydesk_id: connection.anydesk_id,
            custom_url: connection.custom_url,
            ssh_alias: None,
        };
        self.execute_target("", &target, Some(connection.protocol), &settings)
    }

    /// Relaunches a recorded recent using its device id, protocol, and host.
    pub fn launch_recent(&self, recent_id: &str) -> Result<LaunchPlan, String> {
        let recent = self
            .storage
            .list_recents(RECENTS_LIMIT)
            .map_err(|err| err.to_string())?
            .into_iter()
            .find(|item| item.id == recent_id)
            .ok_or_else(|| format!("Recent launch '{recent_id}' was not found."))?;
        self.relaunch_recent(&recent)
    }

    /// Relaunches a recent from its stored fields.
    pub fn relaunch_recent(&self, recent: &RecentLaunch) -> Result<LaunchPlan, String> {
        let protocol = protocol_override_value(recent.protocol);
        if let Some(device_id) = recent
            .device_id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            if let Ok(device) = self.find_device(device_id) {
                let host_override = recorded_host_override(&device, recent);
                return self.launch_device(device_id, Some(protocol), host_override.as_deref());
            }
        }
        let query = recent_direct_query(recent);
        self.launch_direct_query(&query, Some(protocol))
    }

    fn execute_target(
        &self,
        device_id: &str,
        target: &LaunchTarget,
        protocol_override: Option<Protocol>,
        settings: &AppSettings,
    ) -> Result<LaunchPlan, String> {
        let plan = build_launch_plan(
            target,
            protocol_override,
            settings,
            TargetOs::current(),
            &self.rdp_cache_dir,
        )
        .map_err(|err| err.to_string())?;
        if !dry_run_launch() {
            NativeOsLauncher
                .execute(&plan)
                .map_err(|err| err.to_string())?;
        }
        let protocol = protocol_override.unwrap_or(target.protocol);
        let recent = RecentLaunch {
            id: Uuid::new_v4().to_string(),
            device_id: if device_id.is_empty() {
                None
            } else {
                Some(device_id.to_string())
            },
            label: target.label.clone(),
            protocol,
            target_key: recent_target_key(target, protocol),
            payload_json: recent_payload_json(target),
            launched_at: now_ms(),
        };
        self.storage
            .record_recent(&recent)
            .map_err(|err| err.to_string())?;
        Ok(plan)
    }

    fn match_device_query(&self, query: &str) -> Option<Device> {
        self.cached_devices()
            .into_iter()
            .find(|device| !device.hidden && device_matches_query(device, query))
    }

    fn match_hidden_device_query(&self, query: &str) -> bool {
        self.cached_devices()
            .into_iter()
            .any(|device| device.hidden && device_matches_query(&device, query))
    }

    /// Builds a copyable SSH command for a device, if possible.
    ///
    /// A selected address replaces the SSH alias or endpoint host. With no
    /// selection, the current alias / endpoint host behavior is kept.
    pub fn copy_ssh_command(
        &self,
        device_id: &str,
        host_override: Option<&str>,
    ) -> Result<Option<String>, String> {
        let device = self.find_device(device_id)?;
        let endpoint = device
            .endpoints
            .iter()
            .find(|endpoint| endpoint.protocol == Protocol::Ssh);
        let Some(endpoint) = endpoint else {
            return Ok(None);
        };
        let host = nonempty_host(host_override).or_else(|| {
            endpoint
                .ssh_alias
                .as_deref()
                .or(endpoint.host.as_deref())
                .and_then(|value| nonempty_host(Some(value)))
        });
        let Some(host) = host else {
            return Ok(None);
        };
        match build_ssh_command(host, endpoint.username.as_deref(), endpoint.port) {
            Ok(command) => Ok(Some(command)),
            Err(_) => Ok(None),
        }
    }

    /// Sends a Wake-on-LAN packet for a saved MAC address.
    pub fn send_wol(&self, device_id: &str) -> Result<(), String> {
        let device = self.find_device(device_id)?;
        let mac = device
            .mac_address
            .as_deref()
            .ok_or_else(|| "This device has no saved MAC address.".to_string())?;
        if dry_run_launch() {
            return Ok(());
        }
        send_magic_packet(mac, device.wol_broadcast.as_deref(), None).map_err(|err| err.to_string())
    }

    /// Resolves the host and launch port used after Wake-on-LAN.
    pub fn wait_target_for_device(
        &self,
        device: &Device,
        host_override: Option<&str>,
    ) -> Result<(String, u16), String> {
        let settings = self.settings()?;
        let target = launch_target_for_device(device, None, &settings)?;
        let host = nonempty_host(host_override)
            .map(ToOwned::to_owned)
            .or_else(|| {
                target
                    .host
                    .as_deref()
                    .and_then(|value| nonempty_host(Some(value)))
                    .map(ToOwned::to_owned)
            })
            .or_else(|| preferred_address_for_device(device, settings.preferred_route))
            .or_else(|| {
                device
                    .ip_addresses
                    .iter()
                    .map(|value| value.trim())
                    .find(|value| !value.is_empty())
                    .map(ToOwned::to_owned)
            })
            .ok_or_else(|| "This device has no address to wait on.".to_string())?;
        let port = target
            .port
            .filter(|port| *port != 0)
            .or_else(|| default_port_for_protocol(target.protocol))
            .ok_or_else(|| "This device has no launch port to wait on.".to_string())?;
        Ok((host, port))
    }

    /// Waits until a device is reachable after Wake-on-LAN.
    ///
    /// A successful status probe or an open launch port both count as ready.
    /// When online status checks are off, this still waits on the launch port.
    pub async fn wait_until_device_reachable(
        &self,
        device_id: &str,
        host_override: Option<&str>,
        timeout_ms: u64,
        poll_interval_ms: u64,
    ) -> Result<bool, String> {
        let device = self.find_device(device_id)?;
        let timeout = Duration::from_millis(timeout_ms.max(1));
        let poll_interval = Duration::from_millis(poll_interval_ms.max(50));

        if self.device_reports_online(&device).await {
            return Ok(true);
        }

        match self.wait_target_for_device(&device, host_override) {
            Ok((host, port)) => {
                if wait_until_online(&host, port, timeout, poll_interval).await {
                    return Ok(true);
                }
                let latest = self.find_device(device_id)?;
                Ok(self.device_reports_online(&latest).await)
            }
            Err(_) => Ok(self
                .wait_for_online_status(&device, timeout, poll_interval)
                .await),
        }
    }

    async fn device_reports_online(&self, device: &Device) -> bool {
        if device.online_status == OnlineStatus::Online {
            return true;
        }
        let Ok(settings) = self.settings() else {
            return false;
        };
        let query = StatusQuery::from_device(device, None);
        let results = self
            .status_checker
            .check_devices(&[query], settings.online_status_enabled)
            .await;
        matches!(results.get(&device.id), Some(OnlineStatus::Online))
    }

    async fn wait_for_online_status(
        &self,
        device: &Device,
        timeout: Duration,
        poll_interval: Duration,
    ) -> bool {
        let started = Instant::now();
        loop {
            if self.device_reports_online(device).await {
                return true;
            }
            if started.elapsed() >= timeout {
                return false;
            }
            let remaining = timeout.saturating_sub(started.elapsed());
            tokio::time::sleep(poll_interval.min(remaining)).await;
        }
    }

    /// Resolves the host used by Detect Ports.
    ///
    /// A selected address is probed as-is. With no selection, the preferred
    /// route or the first endpoint host is used.
    pub fn probe_host_for_device(
        &self,
        device: &Device,
        host_override: Option<&str>,
    ) -> Result<String, String> {
        if let Some(host) = nonempty_host(host_override) {
            return Ok(host.to_string());
        }
        let settings = self.settings()?;
        preferred_address_for_device(device, settings.preferred_route)
            .or_else(|| {
                device
                    .endpoints
                    .iter()
                    .find_map(|endpoint| endpoint.host.clone())
            })
            .ok_or_else(|| "This device has no address to probe.".to_string())
    }

    /// Probes standard remote ports on one device after an explicit request.
    ///
    /// Returns an error and does not scan when LAN port probing is off.
    pub async fn probe_device_ports(
        &self,
        device_id: &str,
        host_override: Option<&str>,
    ) -> Result<Vec<PortProbeResult>, String> {
        let settings = self.settings()?;
        if !settings.port_probing_enabled {
            return Err(
                "Port probing is off. Turn on Opt-in LAN Port Probing in Settings to detect ports."
                    .to_string(),
            );
        }
        let device = self.find_device(device_id)?;
        let host = self.probe_host_for_device(&device, host_override)?;
        let found = probe_host_ports(&host, settings.port_probing_enabled).await;
        Ok(found
            .into_iter()
            .map(|(port, protocol)| PortProbeResult { port, protocol })
            .collect())
    }

    /// Records a split rule and rebuilds inventory from storage.
    pub fn split_device(
        &self,
        device_id: &str,
        source: DeviceSource,
        source_key: &str,
    ) -> Result<(), String> {
        let device = self.find_device(device_id)?;
        let rule = split_merged_device(&device, source, source_key)
            .ok_or_else(|| "That source is not merged into this device.".to_string())?;
        {
            let mut rules = lock(&self.split_rules);
            if !rules.iter().any(|existing| existing == &rule) {
                rules.push(rule);
            }
            save_split_rules(&self.data_dir, &rules)?;
        }
        self.rebuild_from_storage()
    }

    /// Stores the optional Tailscale API token in the OS credential store.
    pub fn set_tailscale_api_token(&self, token: &str) -> Result<(), String> {
        let trimmed = token.trim();
        if trimmed.is_empty() {
            return Err("Tailscale API token cannot be empty.".to_string());
        }
        self.secrets
            .set_secret(TAILSCALE_API_TOKEN_KEY, trimmed)
            .map_err(|err| err.to_string())
    }

    /// Removes the optional Tailscale API token.
    pub fn clear_tailscale_api_token(&self) -> Result<(), String> {
        self.secrets
            .delete_secret(TAILSCALE_API_TOKEN_KEY)
            .map_err(|err| err.to_string())
    }

    /// Returns whether a Tailscale API token is stored. Never returns the token.
    pub fn has_tailscale_api_token(&self) -> Result<bool, String> {
        self.secrets
            .has_secret(TAILSCALE_API_TOKEN_KEY)
            .map_err(|err| err.to_string())
    }

    /// Saves settings and returns the previous settings document.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<AppSettings, String> {
        let previous = self.settings()?;
        self.storage
            .save_settings(settings)
            .map_err(|err| err.to_string())?;
        self.sync_mdns(settings.mdns_enabled);
        Ok(previous)
    }

    /// Rebuilds and refreshes inventory when settings affect discovery or routing.
    pub async fn refresh_inventory_after_settings(
        &self,
        previous: &AppSettings,
        next: &AppSettings,
    ) -> Result<bool, String> {
        if !settings_need_inventory_refresh(previous, next) {
            return Ok(false);
        }
        self.refresh_all().await?;
        Ok(true)
    }

    /// Refreshes inventory after a Tailscale API token change when API discovery is on.
    pub async fn refresh_inventory_after_tailscale_token_change(&self) -> Result<bool, String> {
        let settings = self.settings()?;
        if !settings.tailscale_api_enabled {
            return Ok(false);
        }
        self.refresh_all().await?;
        Ok(true)
    }

    /// Imports a portable backup, then rebuilds inventory.
    pub fn import_backup_json(&self, json: &str, mode: ImportMode) -> Result<(), String> {
        self.storage
            .import_backup_json(json, mode)
            .map_err(|err| err.to_string())?;
        self.rebuild_from_storage()
    }
}

/// Resolves the data directory, honoring `FARHOP_DATA_DIR` when set.
pub fn resolve_data_dir(default_dir: Option<PathBuf>) -> PathBuf {
    if let Ok(value) = std::env::var(DATA_DIR_ENV) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    default_dir.unwrap_or_else(|| std::env::temp_dir().join("farhop"))
}

/// Returns true when launches should be planned without spawning clients.
pub fn dry_run_launch() -> bool {
    matches!(
        std::env::var(DRY_RUN_ENV).ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE")
    )
}

/// Parses a backup import mode string.
pub fn parse_import_mode(mode: &str) -> Result<ImportMode, String> {
    match mode.trim().to_ascii_lowercase().as_str() {
        "merge" => Ok(ImportMode::Merge),
        "replace" => Ok(ImportMode::Replace),
        other => Err(format!(
            "Unknown import mode '{other}'. Use merge or replace."
        )),
    }
}

/// Detects installed native remote clients using PATH and standard locations.
pub fn detect_installed_clients() -> Vec<DetectedClient> {
    client_candidates()
        .into_iter()
        .map(|(protocol, name, candidates)| {
            let path = candidates.into_iter().find(|candidate| {
                Path::new(candidate).is_file() || find_on_path(candidate).is_some()
            });
            let resolved = path.as_ref().and_then(|candidate| {
                if Path::new(candidate).is_file() {
                    Some(candidate.clone())
                } else {
                    find_on_path(candidate)
                }
            });
            DetectedClient {
                protocol: protocol.to_string(),
                name: name.to_string(),
                installed: resolved.is_some(),
                path: resolved,
            }
        })
        .collect()
}

fn client_candidates() -> Vec<(&'static str, &'static str, Vec<String>)> {
    let mut clients = Vec::new();
    #[cfg(target_os = "windows")]
    {
        let system_root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".to_string());
        let program_files =
            std::env::var("ProgramFiles").unwrap_or_else(|_| "C:\\Program Files".to_string());
        let program_files_x86 = std::env::var("ProgramFiles(x86)")
            .unwrap_or_else(|_| "C:\\Program Files (x86)".to_string());
        clients.push((
            "rdp",
            "Remote Desktop Connection",
            vec![format!("{system_root}\\System32\\mstsc.exe")],
        ));
        clients.push((
            "rdp",
            "Windows App",
            vec![
                format!("{program_files}\\Windows App\\Windows App.exe"),
                format!("{program_files}\\Remote Desktop\\msrdc.exe"),
            ],
        ));
        clients.push(("ssh", "Windows Terminal", vec!["wt.exe".to_string()]));
        clients.push((
            "vnc",
            "RealVNC Viewer",
            vec![format!(
                "{program_files}\\RealVNC\\VNC Viewer\\vncviewer.exe"
            )],
        ));
        clients.push((
            "rustdesk",
            "RustDesk",
            vec![
                format!("{program_files}\\RustDesk\\rustdesk.exe"),
                "rustdesk.exe".to_string(),
            ],
        ));
        clients.push((
            "anydesk",
            "AnyDesk",
            vec![
                format!("{program_files_x86}\\AnyDesk\\AnyDesk.exe"),
                format!("{program_files}\\AnyDesk\\AnyDesk.exe"),
                "AnyDesk.exe".to_string(),
            ],
        ));
    }
    #[cfg(target_os = "macos")]
    {
        clients.push((
            "rdp",
            "Windows App",
            vec!["/Applications/Windows App.app".to_string()],
        ));
        clients.push((
            "ssh",
            "Terminal",
            vec!["/System/Applications/Utilities/Terminal.app".to_string()],
        ));
        clients.push(("ssh", "iTerm2", vec!["/Applications/iTerm.app".to_string()]));
        clients.push((
            "ssh",
            "Ghostty",
            vec!["/Applications/Ghostty.app".to_string()],
        ));
        clients.push((
            "vnc",
            "Screen Sharing",
            vec![
                "/System/Library/CoreServices/Applications/Screen Sharing.app".to_string(),
                "/Applications/Screen Sharing.app".to_string(),
            ],
        ));
        clients.push((
            "rustdesk",
            "RustDesk",
            vec!["/Applications/RustDesk.app".to_string()],
        ));
        clients.push((
            "anydesk",
            "AnyDesk",
            vec!["/Applications/AnyDesk.app".to_string()],
        ));
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        clients.push(("rdp", "Remmina", vec!["remmina".to_string()]));
        clients.push(("rdp", "FreeRDP", vec!["xfreerdp".to_string()]));
        clients.push(("ssh", "GNOME Terminal", vec!["gnome-terminal".to_string()]));
        clients.push(("ssh", "Ghostty", vec!["ghostty".to_string()]));
        clients.push(("vnc", "TigerVNC", vec!["vncviewer".to_string()]));
        clients.push(("rustdesk", "RustDesk", vec!["rustdesk".to_string()]));
        clients.push(("anydesk", "AnyDesk", vec!["anydesk".to_string()]));
    }
    clients
}

fn find_on_path(name: &str) -> Option<String> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(name);
        if candidate.is_file() {
            return Some(candidate.to_string_lossy().into_owned());
        }
    }
    None
}

fn apply_launch_host_override(target: &mut LaunchTarget, host: &str) {
    if ssh_override_keeps_alias(target, host) {
        return;
    }
    target.host = Some(host.to_string());
    if target.protocol == Protocol::Ssh {
        target.ssh_alias = None;
    }
}

fn ssh_override_keeps_alias(target: &LaunchTarget, host: &str) -> bool {
    if target.protocol != Protocol::Ssh {
        return false;
    }
    target
        .ssh_alias
        .as_deref()
        .map(str::trim)
        .filter(|alias| !alias.is_empty())
        .is_some_and(|alias| alias.eq_ignore_ascii_case(host))
}

fn launch_target_for_device(
    device: &Device,
    protocol_override: Option<Protocol>,
    settings: &AppSettings,
) -> Result<LaunchTarget, String> {
    let protocol = protocol_override.unwrap_or(device.default_protocol);
    if let Some(endpoint) = select_endpoint(device, protocol) {
        let mut target = LaunchTarget::from_device_and_endpoint(device, endpoint);
        target.protocol = protocol;
        return Ok(target);
    }
    let host = preferred_address_for_device(device, settings.preferred_route).or_else(|| {
        device
            .endpoints
            .iter()
            .find_map(|endpoint| endpoint.host.clone())
    });
    if host.is_none() && protocol != Protocol::Url {
        return Err(format!(
            "No {} endpoint is available for this device.",
            protocol_label(protocol)
        ));
    }
    Ok(LaunchTarget {
        label: device
            .nickname
            .clone()
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| device.display_name.clone()),
        protocol,
        host,
        port: None,
        username: None,
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
    })
}

fn select_endpoint(device: &Device, protocol: Protocol) -> Option<&DeviceEndpoint> {
    device
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == protocol && endpoint.is_primary)
        .or_else(|| {
            device
                .endpoints
                .iter()
                .find(|endpoint| endpoint.protocol == protocol)
        })
}

fn protocol_override_value(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rdp => "rdp",
        Protocol::Ssh => "ssh",
        Protocol::Vnc => "vnc",
        Protocol::RustDesk => "rustdesk",
        Protocol::AnyDesk => "anydesk",
        Protocol::Url => "url",
    }
}

fn nonempty_host(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|host| !host.is_empty())
}

fn recorded_host_override(device: &Device, recent: &RecentLaunch) -> Option<String> {
    let destination = recent_recorded_destination(recent)?;
    if device_uses_ssh_alias(device, &destination) {
        return None;
    }
    if device_has_destination(device, &destination) {
        Some(destination)
    } else {
        None
    }
}

fn device_uses_ssh_alias(device: &Device, destination: &str) -> bool {
    device.endpoints.iter().any(|endpoint| {
        endpoint
            .ssh_alias
            .as_deref()
            .is_some_and(|alias| alias.eq_ignore_ascii_case(destination))
    })
}

fn device_has_destination(device: &Device, destination: &str) -> bool {
    device
        .ip_addresses
        .iter()
        .any(|address| address.eq_ignore_ascii_case(destination))
        || device.endpoints.iter().any(|endpoint| {
            endpoint
                .host
                .as_deref()
                .is_some_and(|host| host.eq_ignore_ascii_case(destination))
                || endpoint.rdp_file_path.as_deref() == Some(destination)
                || endpoint.rustdesk_id.as_deref() == Some(destination)
                || endpoint.anydesk_id.as_deref() == Some(destination)
                || endpoint.custom_url.as_deref() == Some(destination)
        })
}

fn parse_protocol_override(value: Option<&str>) -> Result<Option<Protocol>, String> {
    match value.map(str::trim).filter(|item| !item.is_empty()) {
        Some(raw) => normalize_protocol(raw)
            .map(Some)
            .ok_or_else(|| format!("Unknown protocol '{raw}'.")),
        None => Ok(None),
    }
}

fn recent_target_key(target: &LaunchTarget, protocol: Protocol) -> String {
    let destination = target
        .ssh_alias
        .as_deref()
        .or(target.host.as_deref())
        .or(target.rustdesk_id.as_deref())
        .or(target.anydesk_id.as_deref())
        .or(target.custom_url.as_deref())
        .or(target.rdp_file.as_deref())
        .unwrap_or(target.label.as_str());
    format!(
        "{}:{destination}",
        protocol_label(protocol).to_ascii_lowercase()
    )
}

/// Returns true when a settings change can alter inventory, routing, or status.
pub fn settings_need_inventory_refresh(previous: &AppSettings, next: &AppSettings) -> bool {
    previous.tailscale_cli_enabled != next.tailscale_cli_enabled
        || previous.tailscale_api_enabled != next.tailscale_api_enabled
        || previous.tailscale_tailnet != next.tailscale_tailnet
        || previous.show_mobile_peers != next.show_mobile_peers
        || previous.mdns_enabled != next.mdns_enabled
        || previous.online_status_enabled != next.online_status_enabled
        || previous.ssh_config_enabled != next.ssh_config_enabled
        || previous.rdp_folders != next.rdp_folders
        || previous.rdp_folders_recursive != next.rdp_folders_recursive
        || previous.preferred_route != next.preferred_route
}

fn preserve_online_status(devices: &mut [Device], previous: &HashMap<String, OnlineStatus>) {
    for device in devices {
        if device.online_status != OnlineStatus::Unknown {
            continue;
        }
        if let Some(status) = previous.get(&device.id).copied() {
            if status != OnlineStatus::Unknown {
                device.online_status = status;
            }
        }
    }
}

fn merge_tailscale_records(existing: &mut Vec<DiscoveryRecord>, extra: Vec<DiscoveryRecord>) {
    for record in extra {
        if let Some(current) = existing
            .iter_mut()
            .find(|item| item.source_key == record.source_key)
        {
            if current.ip_addresses.is_empty() {
                current.ip_addresses = record.ip_addresses;
            }
            if current.hostname.is_none() {
                current.hostname = record.hostname;
            }
            current.online = current.online || record.online;
        } else {
            existing.push(record);
        }
    }
}

fn tailscale_online_hint(device: &Device, discovered: &[DiscoveryRecord]) -> Option<bool> {
    let keys: Vec<&str> = device
        .endpoints
        .iter()
        .filter(|endpoint| endpoint.source == DeviceSource::Tailscale)
        .filter_map(|endpoint| endpoint.source_key.as_deref())
        .collect();
    if keys.is_empty() {
        return None;
    }
    discovered
        .iter()
        .find(|record| {
            record.source == DeviceSource::Tailscale && keys.contains(&record.source_key.as_str())
        })
        .map(|record| record.online)
}

fn disabled_provider(source: DeviceSource, label: &str) -> ProviderStatus {
    ProviderStatus {
        source,
        available: false,
        enabled: false,
        device_count: 0,
        message: Some(format!("{label} discovery is turned off.")),
        last_refreshed_at: Some(now_ms()),
    }
}

fn device_matches_query(device: &Device, query: &str) -> bool {
    let needle = query.to_ascii_lowercase();
    device.id.eq_ignore_ascii_case(query)
        || device
            .nickname
            .as_deref()
            .is_some_and(|nickname| nickname.eq_ignore_ascii_case(query))
        || device.display_name.to_ascii_lowercase() == needle
        || device.endpoints.iter().any(|endpoint| {
            endpoint
                .ssh_alias
                .as_deref()
                .map(str::trim)
                .filter(|alias| !alias.is_empty())
                .is_some_and(|alias| alias.eq_ignore_ascii_case(query))
        })
}

fn query_is_direct_address_or_url(query: &str) -> bool {
    if detect_direct_query(query, None).is_some() {
        return true;
    }
    split_host_and_port(query)
        .map(|(host, _)| host.parse::<std::net::IpAddr>().is_ok())
        .unwrap_or(false)
}

fn load_split_rules(data_dir: &Path) -> Vec<SplitRule> {
    let path = data_dir.join(SPLIT_RULES_FILE);
    fs::read_to_string(path)
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

fn save_split_rules(data_dir: &Path, rules: &[SplitRule]) -> Result<(), String> {
    let json = serde_json::to_string_pretty(rules).map_err(|err| err.to_string())?;
    fs::write(data_dir.join(SPLIT_RULES_FILE), json).map_err(|err| err.to_string())
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn lock<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

struct SecretStoreRef<'a>(&'a dyn SecretStore);

impl SecretStore for SecretStoreRef<'_> {
    fn get_secret(&self, key: &str) -> Result<Option<String>, farhop_core::secrets::SecretError> {
        self.0.get_secret(key)
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<(), farhop_core::secrets::SecretError> {
        self.0.set_secret(key, value)
    }

    fn delete_secret(&self, key: &str) -> Result<(), farhop_core::secrets::SecretError> {
        self.0.delete_secret(key)
    }

    fn has_secret(&self, key: &str) -> Result<bool, farhop_core::secrets::SecretError> {
        self.0.has_secret(key)
    }
}
