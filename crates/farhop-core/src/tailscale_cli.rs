//! Tailscale local CLI discovery and OS-to-protocol defaults.

use std::collections::HashMap;
use std::env;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use tokio::process::Command;
use tokio::time::timeout;

use crate::model::{DeviceSource, DiscoveryRecord, OsHint, Protocol, ProviderStatus};

const TAILSCALE_TIMEOUT: Duration = Duration::from_secs(5);
const TAILSCALE_CGNAT_PREFIX: [u8; 2] = [100, 64];

/// Options for parsing `tailscale status --json` and running discovery.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TailscaleParseOptions {
    pub show_mobile_peers: bool,
    pub include_self: bool,
}

/// Maps a raw OS string from Tailscale, mDNS, or user input to an [`OsHint`].
pub fn parse_os_hint(raw: &str) -> Option<OsHint> {
    let normalized = normalize_os_token(raw)?;
    Some(match normalized.as_str() {
        "windows" | "win" | "win32" | "win64" => OsHint::Windows,
        "macos" | "mac" | "osx" | "darwin" => OsHint::MacOs,
        "linux" | "freebsd" | "openbsd" | "netbsd" | "dragonfly" | "unix" | "illumos"
        | "solaris" => OsHint::Linux,
        _ => OsHint::Other,
    })
}

/// Returns true when the OS string names a phone or tablet peer.
pub fn is_mobile_os(raw: &str) -> bool {
    matches!(
        normalize_os_token(raw).as_deref(),
        Some("ios" | "ipados" | "android")
    )
}

/// Chooses a default protocol using PLAN.md section 3.5 priority order.
pub fn default_protocol_for_device(
    user_override: Option<Protocol>,
    advertised_protocols: &[Protocol],
    os_hint: Option<OsHint>,
    has_ssh: bool,
) -> Protocol {
    if let Some(protocol) = user_override {
        return protocol;
    }
    if advertised_protocols.len() == 1 {
        return advertised_protocols[0];
    }
    match os_hint {
        Some(OsHint::Windows) => Protocol::Rdp,
        Some(OsHint::MacOs) => Protocol::Vnc,
        Some(OsHint::Linux) => Protocol::Ssh,
        Some(OsHint::Other) | None => {
            // SSH remains the safe desktop fallback when OS mapping does not apply.
            let _ = has_ssh;
            Protocol::Ssh
        }
    }
}

/// Default TCP port for a protocol, when Farhop knows one.
pub fn default_port_for_protocol(protocol: Protocol) -> Option<u16> {
    match protocol {
        Protocol::Rdp => Some(3389),
        Protocol::Ssh => Some(22),
        Protocol::Vnc => Some(5900),
        Protocol::RustDesk => Some(21118),
        Protocol::AnyDesk | Protocol::Url => None,
    }
}

/// Locates the Tailscale CLI on PATH and well-known install paths.
pub fn find_tailscale_binary() -> Option<PathBuf> {
    for name in path_binary_names() {
        if let Some(found) = find_in_path(name) {
            return Some(found);
        }
    }
    well_known_tailscale_paths()
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// Parses `tailscale status --json` into discovery records and a provider status.
pub fn parse_tailscale_status_json(
    json: &str,
    show_mobile_peers: bool,
) -> (Vec<DiscoveryRecord>, ProviderStatus) {
    parse_tailscale_status_json_with_options(
        json,
        TailscaleParseOptions {
            show_mobile_peers,
            include_self: false,
        },
    )
}

/// Parses Tailscale status JSON with explicit Self and mobile-peer options.
pub fn parse_tailscale_status_json_with_options(
    json: &str,
    options: TailscaleParseOptions,
) -> (Vec<DiscoveryRecord>, ProviderStatus) {
    let parsed: TailscaleStatusJson = match serde_json::from_str(json) {
        Ok(value) => value,
        Err(_) => {
            return (
                Vec::new(),
                provider_status(
                    false,
                    0,
                    Some("Tailscale status JSON could not be parsed.".to_string()),
                ),
            );
        }
    };

    if let Some(message) = inactive_backend_message(parsed.backend_state.as_deref()) {
        return (Vec::new(), provider_status(false, 0, Some(message)));
    }

    let mut records = Vec::new();
    if options.include_self {
        if let Some(self_peer) = parsed.self_peer.as_ref() {
            if let Some(record) = peer_to_record(self_peer, None, options.show_mobile_peers, true) {
                records.push(record);
            }
        }
    }

    if let Some(peers) = parsed.peer.as_ref() {
        for (map_key, peer) in peers {
            if let Some(record) = peer_to_record(
                peer,
                Some(map_key.as_str()),
                options.show_mobile_peers,
                false,
            ) {
                records.push(record);
            }
        }
    }

    records.sort_by(|left, right| left.source_key.cmp(&right.source_key));
    let count = records.len() as u32;
    (records, provider_status(true, count, None))
}

/// Runs `tailscale status --json` and returns discovery records plus provider status.
pub async fn discover_tailscale_cli(
    show_mobile_peers: bool,
) -> (Vec<DiscoveryRecord>, ProviderStatus) {
    discover_tailscale_cli_with_options(TailscaleParseOptions {
        show_mobile_peers,
        include_self: false,
    })
    .await
}

/// Runs Tailscale discovery with explicit parse options.
pub async fn discover_tailscale_cli_with_options(
    options: TailscaleParseOptions,
) -> (Vec<DiscoveryRecord>, ProviderStatus) {
    let Some(binary) = find_tailscale_binary() else {
        return (
            Vec::new(),
            provider_status(
                false,
                0,
                Some("Tailscale CLI was not found on this machine.".to_string()),
            ),
        );
    };

    discover_tailscale_cli_from_bin(&binary, options).await
}

async fn discover_tailscale_cli_from_bin(
    binary: &Path,
    options: TailscaleParseOptions,
) -> (Vec<DiscoveryRecord>, ProviderStatus) {
    let mut command = Command::new(binary);
    command
        .args(["status", "--json"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);

    let output = match timeout(TAILSCALE_TIMEOUT, command.output()).await {
        Ok(Ok(output)) => output,
        Ok(Err(_)) => {
            return (
                Vec::new(),
                provider_status(
                    false,
                    0,
                    Some("Tailscale CLI could not be started.".to_string()),
                ),
            );
        }
        Err(_) => {
            return (
                Vec::new(),
                provider_status(
                    false,
                    0,
                    Some("Tailscale CLI timed out after 5 seconds.".to_string()),
                ),
            );
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let trimmed = stdout.trim();
    if !trimmed.is_empty() {
        let (records, mut status) = parse_tailscale_status_json_with_options(trimmed, options);
        status.last_refreshed_at = Some(now_ms());
        return (records, status);
    }

    let message = if output.status.success() {
        "Tailscale CLI returned no status output.".to_string()
    } else {
        "Tailscale CLI returned an error.".to_string()
    };
    (Vec::new(), provider_status(false, 0, Some(message)))
}

fn peer_to_record(
    peer: &TailscalePeerJson,
    map_key: Option<&str>,
    show_mobile_peers: bool,
    is_self: bool,
) -> Option<DiscoveryRecord> {
    let os_raw = peer.os.as_deref().unwrap_or("");
    if is_mobile_os(os_raw) && !show_mobile_peers {
        return None;
    }

    let source_key = peer_source_key(peer, map_key)?;
    let hostname = nonempty_owned(peer.host_name.as_deref());
    let dns_name = peer
        .dns_name
        .as_deref()
        .map(trim_dns_name)
        .filter(|value| !value.is_empty());
    let ip_addresses = order_tailscale_ips(peer.tailscale_ips.as_deref().unwrap_or(&[]));
    let os_hint = parse_os_hint(os_raw);
    let last_seen_at = peer.last_seen.as_deref().and_then(parse_rfc3339_epoch_ms);
    let mut tags = peer.tags.clone().unwrap_or_default();
    tags.retain(|tag| !tag.trim().is_empty());

    let mut services = Vec::new();
    let mut ports = Vec::new();
    if is_self {
        services.push("self".to_string());
    }
    if has_tailscale_ssh(peer) {
        services.push("ssh".to_string());
        ports.push(22);
    }
    let online = match (peer.online, peer.active) {
        (Some(online), _) => online,
        (None, Some(active)) => active,
        (None, None) => false,
    };

    Some(DiscoveryRecord {
        source: DeviceSource::Tailscale,
        source_key,
        hostname,
        dns_name,
        ip_addresses,
        os_hint,
        online,
        last_seen_at,
        services,
        ports,
        tags,
        username: None,
    })
}

fn peer_source_key(peer: &TailscalePeerJson, map_key: Option<&str>) -> Option<String> {
    nonempty_owned(peer.stable_id.as_deref())
        .or_else(|| nonempty_owned(peer.id.as_deref()))
        .or_else(|| nonempty_owned(map_key))
}

fn has_tailscale_ssh(peer: &TailscalePeerJson) -> bool {
    peer.ssh_host_keys
        .as_ref()
        .is_some_and(|keys| keys.iter().any(|key| !key.trim().is_empty()))
}

fn order_tailscale_ips(raw: &[String]) -> Vec<String> {
    let mut cgnat_v4 = Vec::new();
    let mut other_v4 = Vec::new();
    let mut ipv6 = Vec::new();

    for value in raw {
        let trimmed = value.trim();
        if trimmed.is_empty() {
            continue;
        }
        match trimmed.parse::<IpAddr>() {
            Ok(IpAddr::V4(addr)) => {
                let octets = addr.octets();
                if octets[0] == TAILSCALE_CGNAT_PREFIX[0] && (64..=127).contains(&octets[1]) {
                    cgnat_v4.push(trimmed.to_string());
                } else {
                    other_v4.push(trimmed.to_string());
                }
            }
            Ok(IpAddr::V6(_)) => ipv6.push(trimmed.to_string()),
            Err(_) => other_v4.push(trimmed.to_string()),
        }
    }

    cgnat_v4.extend(other_v4);
    cgnat_v4.extend(ipv6);
    cgnat_v4
}

fn trim_dns_name(raw: &str) -> String {
    raw.trim().trim_end_matches('.').to_string()
}

fn inactive_backend_message(state: Option<&str>) -> Option<String> {
    let state = state.map(str::trim).filter(|value| !value.is_empty())?;
    if state.eq_ignore_ascii_case("Running") {
        return None;
    }
    let message = match state.to_ascii_lowercase().as_str() {
        "needslogin" => "Tailscale is installed but needs login.",
        "needsmachineauth" => "Tailscale is installed but needs machine authorization.",
        "stopped" => "Tailscale is installed but stopped.",
        "nostate" => "Tailscale is installed but has no backend state.",
        "starting" => "Tailscale is starting.",
        _ => "Tailscale is installed but is not running.",
    };
    Some(message.to_string())
}

fn provider_status(available: bool, device_count: u32, message: Option<String>) -> ProviderStatus {
    ProviderStatus {
        source: DeviceSource::Tailscale,
        available,
        enabled: true,
        device_count,
        message,
        last_refreshed_at: Some(now_ms()),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn normalize_os_token(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    Some(trimmed.to_ascii_lowercase())
}

fn nonempty_owned(raw: Option<&str>) -> Option<String> {
    raw.map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn path_binary_names() -> &'static [&'static str] {
    #[cfg(windows)]
    {
        &["tailscale.exe", "tailscale"]
    }
    #[cfg(target_os = "macos")]
    {
        &["tailscale", "Tailscale"]
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        &["tailscale"]
    }
}

fn find_in_path(binary_name: &str) -> Option<PathBuf> {
    let path_var = env::var_os("PATH")?;
    env::split_paths(&path_var).find_map(|dir| {
        let candidate = dir.join(binary_name);
        candidate.is_file().then_some(candidate)
    })
}

fn well_known_tailscale_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    #[cfg(target_os = "macos")]
    {
        paths.push(PathBuf::from(
            "/Applications/Tailscale.app/Contents/MacOS/Tailscale",
        ));
        paths.push(PathBuf::from("/opt/homebrew/bin/tailscale"));
        paths.push(PathBuf::from("/usr/local/bin/tailscale"));
    }
    #[cfg(windows)]
    {
        if let Some(program_files) = env::var_os("ProgramFiles") {
            paths.push(
                PathBuf::from(program_files)
                    .join("Tailscale")
                    .join("tailscale.exe"),
            );
        }
        if let Some(program_files_x86) = env::var_os("ProgramFiles(x86)") {
            paths.push(
                PathBuf::from(program_files_x86)
                    .join("Tailscale")
                    .join("tailscale.exe"),
            );
        }
    }
    #[cfg(target_os = "linux")]
    {
        paths.push(PathBuf::from("/usr/bin/tailscale"));
    }
    paths
}

fn parse_rfc3339_epoch_ms(raw: &str) -> Option<i64> {
    let value = raw.trim();
    if value.is_empty() || value.starts_with("0001-01-01") {
        return None;
    }

    let (datetime, offset_minutes) = split_rfc3339_offset(value)?;
    let (date, time) = datetime
        .split_once('T')
        .or_else(|| datetime.split_once(' '))?;
    let mut date_parts = date.split('-');
    let year: i32 = date_parts.next()?.parse().ok()?;
    let month: u32 = date_parts.next()?.parse().ok()?;
    let day: u32 = date_parts.next()?.parse().ok()?;
    if date_parts.next().is_some() {
        return None;
    }

    let (time_main, fraction) = match time.split_once('.') {
        Some((main, frac)) => (main, Some(frac)),
        None => (time, None),
    };
    let mut time_parts = time_main.split(':');
    let hour: u32 = time_parts.next()?.parse().ok()?;
    let minute: u32 = time_parts.next()?.parse().ok()?;
    let second: u32 = time_parts.next()?.parse().ok()?;
    if time_parts.next().is_some() {
        return None;
    }
    if !(1..=12).contains(&month)
        || day == 0
        || day > days_in_month(year, month)
        || hour > 23
        || minute > 59
        || second > 59
    {
        return None;
    }

    let millis_frac = match fraction {
        Some(frac) => {
            let digits: String = frac.chars().take_while(|ch| ch.is_ascii_digit()).collect();
            if digits.is_empty() {
                return None;
            }
            let mut padded = digits;
            if padded.len() > 3 {
                padded.truncate(3);
            } else {
                while padded.len() < 3 {
                    padded.push('0');
                }
            }
            padded.parse::<i64>().ok()?
        }
        None => 0,
    };

    let days = days_from_civil(year, month, day);
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3_600)?
        .checked_add(i64::from(minute) * 60)?
        .checked_add(i64::from(second))?
        .checked_sub(i64::from(offset_minutes) * 60)?;
    seconds.checked_mul(1_000)?.checked_add(millis_frac)
}

fn split_rfc3339_offset(value: &str) -> Option<(&str, i32)> {
    if let Some(stripped) = value.strip_suffix('Z').or_else(|| value.strip_suffix('z')) {
        return Some((stripped, 0));
    }
    if value.len() < 6 {
        return None;
    }
    let sign_index = value.rfind(['+', '-'])?;
    if sign_index < 19 {
        return None;
    }
    let (datetime, offset) = value.split_at(sign_index);
    let sign = if offset.starts_with('+') { 1 } else { -1 };
    let offset_body = &offset[1..];
    let (hours, minutes) = if let Some((h, m)) = offset_body.split_once(':') {
        (h, m)
    } else if offset_body.len() == 4 {
        (&offset_body[..2], &offset_body[2..])
    } else {
        return None;
    };
    let hour: i32 = hours.parse().ok()?;
    let minute: i32 = minutes.parse().ok()?;
    if hour > 23 || minute > 59 {
        return None;
    }
    Some((datetime, sign * (hour * 60 + minute)))
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    // Howard Hinnant civil-from-days inverse, Unix epoch relative.
    let year = i64::from(year);
    let month = i64::from(month);
    let day = i64::from(day);
    let year_adj = if month <= 2 { year - 1 } else { year };
    let era = if year_adj >= 0 {
        year_adj
    } else {
        year_adj - 399
    } / 400;
    let yoe = year_adj - era * 400;
    let mp = if month > 2 { month - 3 } else { month + 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

#[derive(Debug, Deserialize)]
struct TailscaleStatusJson {
    #[serde(rename = "BackendState", default)]
    backend_state: Option<String>,
    #[serde(rename = "Self", default)]
    self_peer: Option<TailscalePeerJson>,
    #[serde(rename = "Peer", default)]
    peer: Option<HashMap<String, TailscalePeerJson>>,
}

#[derive(Debug, Default, Deserialize)]
struct TailscalePeerJson {
    #[serde(rename = "ID", alias = "id", default)]
    id: Option<String>,
    #[serde(rename = "StableID", alias = "stableID", alias = "stableId", default)]
    stable_id: Option<String>,
    #[serde(rename = "HostName", alias = "hostname", default)]
    host_name: Option<String>,
    #[serde(rename = "DNSName", alias = "dnsName", default)]
    dns_name: Option<String>,
    #[serde(rename = "OS", alias = "os", default)]
    os: Option<String>,
    #[serde(rename = "TailscaleIPs", alias = "tailscaleIPs", default)]
    tailscale_ips: Option<Vec<String>>,
    #[serde(rename = "Online", alias = "online", default)]
    online: Option<bool>,
    #[serde(rename = "Active", alias = "active", default)]
    active: Option<bool>,
    #[serde(rename = "LastSeen", alias = "lastSeen", default)]
    last_seen: Option<String>,
    #[serde(rename = "Tags", alias = "tags", default)]
    tags: Option<Vec<String>>,
    #[serde(
        rename = "sshHostKeys",
        alias = "SSHHostKeys",
        alias = "SSH_HostKeys",
        default
    )]
    ssh_host_keys: Option<Vec<String>>,
}
