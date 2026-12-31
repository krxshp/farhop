//! Canonical shared data model for Farhop.

use serde::{Deserialize, Serialize};

/// Remote protocol used to open a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Protocol {
    Rdp,
    Ssh,
    Vnc,
    RustDesk,
    AnyDesk,
    Url,
}

/// RustDesk URI style used when launching a session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum RustDeskUriStyle {
    #[default]
    ConnectionNew,
    Direct,
}

/// Best-effort operating system hint for a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OsHint {
    Windows,
    MacOs,
    Linux,
    Other,
}

/// Origin of a device record or endpoint.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DeviceSource {
    Manual,
    Tailscale,
    Mdns,
    SshConfig,
    RdpFile,
}

/// Preferred network path when a device has more than one address.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum NetworkRoutePreference {
    Tailscale,
    Lan,
    #[default]
    Auto,
}

/// Reachability reported for a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum OnlineStatus {
    Online,
    Offline,
    #[default]
    Unknown,
}

/// One protocol endpoint attached to a device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceEndpoint {
    pub id: String,
    pub device_id: String,
    pub protocol: Protocol,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub rdp_file_path: Option<String>,
    pub rustdesk_id: Option<String>,
    pub anydesk_id: Option<String>,
    pub custom_url: Option<String>,
    pub ssh_alias: Option<String>,
    pub source: DeviceSource,
    pub source_key: Option<String>,
    pub is_primary: bool,
}

/// Canonical saved or reconciled machine record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Device {
    pub id: String,
    pub nickname: Option<String>,
    pub display_name: String,
    pub os_hint: Option<OsHint>,
    pub default_protocol: Protocol,
    pub pinned: bool,
    pub hidden: bool,
    pub mac_address: Option<String>,
    pub wol_broadcast: Option<String>,
    pub notes: Option<String>,
    pub endpoints: Vec<DeviceEndpoint>,
    pub tags: Vec<String>,
    pub online_status: OnlineStatus,
    pub ip_addresses: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
    /// True when this machine exists in local storage.
    #[serde(default)]
    pub saved: bool,
}

/// A previously launched connection, used for Recents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentLaunch {
    pub id: String,
    pub device_id: Option<String>,
    pub label: String,
    pub protocol: Protocol,
    pub target_key: String,
    pub payload_json: String,
    pub launched_at: i64,
}

/// Cached discovery snapshot from one provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscoveryRecord {
    pub source: DeviceSource,
    pub source_key: String,
    pub hostname: Option<String>,
    pub dns_name: Option<String>,
    pub ip_addresses: Vec<String>,
    pub os_hint: Option<OsHint>,
    pub online: bool,
    pub last_seen_at: Option<i64>,
    pub services: Vec<String>,
    pub ports: Vec<u16>,
    pub tags: Vec<String>,
    /// SSH or RDP username from the source config or profile. Never a password.
    #[serde(default)]
    pub username: Option<String>,
}

/// Health and enablement of a discovery provider.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderStatus {
    pub source: DeviceSource,
    pub available: bool,
    pub enabled: bool,
    pub device_count: u32,
    pub message: Option<String>,
    pub last_refreshed_at: Option<i64>,
}

/// Preferred native apps, keyed by protocol. `None` means auto-detect.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct PreferredApps {
    pub rdp: Option<String>,
    pub ssh: Option<String>,
    pub vnc: Option<String>,
    pub rustdesk: Option<String>,
    pub anydesk: Option<String>,
    pub url: Option<String>,
}

/// User-facing application settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppSettings {
    pub preferred_apps: PreferredApps,
    pub global_hotkey: String,
    pub rustdesk_uri_style: RustDeskUriStyle,
    pub tailscale_cli_enabled: bool,
    pub tailscale_api_enabled: bool,
    pub tailscale_tailnet: Option<String>,
    pub show_mobile_peers: bool,
    pub mdns_enabled: bool,
    pub online_status_enabled: bool,
    pub port_probing_enabled: bool,
    pub ssh_config_enabled: bool,
    pub rdp_folders: Vec<String>,
    pub rdp_folders_recursive: bool,
    pub preferred_route: NetworkRoutePreference,
    pub theme: String,
    pub launch_at_login: bool,
    pub minimize_to_tray: bool,
    pub auto_update_enabled: bool,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            preferred_apps: PreferredApps::default(),
            global_hotkey: default_global_hotkey().to_string(),
            rustdesk_uri_style: RustDeskUriStyle::ConnectionNew,
            tailscale_cli_enabled: true,
            tailscale_api_enabled: false,
            tailscale_tailnet: None,
            show_mobile_peers: false,
            mdns_enabled: true,
            online_status_enabled: true,
            port_probing_enabled: false,
            ssh_config_enabled: true,
            rdp_folders: Vec::new(),
            rdp_folders_recursive: false,
            preferred_route: NetworkRoutePreference::Auto,
            theme: "system".to_string(),
            launch_at_login: false,
            minimize_to_tray: true,
            auto_update_enabled: true,
        }
    }
}

fn default_global_hotkey() -> &'static str {
    #[cfg(target_os = "macos")]
    {
        "Option+Space"
    }
    #[cfg(not(target_os = "macos"))]
    {
        "Alt+Space"
    }
}
