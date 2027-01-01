//! Recent launch payloads and relaunch query reconstruction.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::launcher::LaunchTarget;
use crate::model::{Protocol, RecentLaunch};
use crate::protocols::{detect_direct_query, protocol_label};

/// Stored launch details used to seed recents and replay a target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RecentPayload {
    #[serde(default)]
    pub label: String,
    #[serde(default = "default_protocol")]
    pub protocol: Protocol,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub username: Option<String>,
    #[serde(default)]
    pub rdp_file: Option<String>,
    #[serde(default)]
    pub rdp_file_path: Option<String>,
    #[serde(default)]
    pub rustdesk_id: Option<String>,
    #[serde(default)]
    pub anydesk_id: Option<String>,
    #[serde(default)]
    pub custom_url: Option<String>,
    #[serde(default)]
    pub ssh_alias: Option<String>,
    #[serde(default)]
    pub query: String,
}

fn default_protocol() -> Protocol {
    Protocol::Ssh
}

/// Serializes a launch target plus a query `detect_direct_query` can parse.
pub fn recent_payload_json(target: &LaunchTarget) -> String {
    let payload = RecentPayload {
        label: target.label.clone(),
        protocol: target.protocol,
        host: target.host.clone(),
        port: target.port,
        username: target.username.clone(),
        rdp_file: target.rdp_file.clone(),
        rdp_file_path: target.rdp_file.clone(),
        rustdesk_id: target.rustdesk_id.clone(),
        anydesk_id: target.anydesk_id.clone(),
        custom_url: target.custom_url.clone(),
        ssh_alias: target.ssh_alias.clone(),
        query: recent_query_for_target(target),
    };
    serde_json::to_string(&payload).unwrap_or_else(|_| "{}".to_string())
}

/// Builds the storage key shared by desktop launches and CLI imports.
pub fn recent_target_key(target: &LaunchTarget, protocol: Protocol) -> String {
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

/// Builds a direct-connect query from the recorded launch target.
pub fn recent_query_for_target(target: &LaunchTarget) -> String {
    match target.protocol {
        Protocol::Url => {
            first_nonempty([target.custom_url.as_deref(), Some(target.label.as_str())])
        }
        Protocol::RustDesk => first_nonempty([
            target.rustdesk_id.as_deref(),
            target.host.as_deref(),
            Some(target.label.as_str()),
        ]),
        Protocol::AnyDesk => {
            first_nonempty([target.anydesk_id.as_deref(), Some(target.label.as_str())])
        }
        Protocol::Ssh => ssh_query(target),
        Protocol::Rdp | Protocol::Vnc => host_query(target),
    }
}

/// Reconstructs a query `detect_direct_query` can parse for a recorded recent.
///
/// Prefers `payload_json`, then `target_key`, then `label`. The recorded
/// protocol is applied separately by the caller as a protocol override.
pub fn recent_direct_query(recent: &RecentLaunch) -> String {
    if let Some(payload) = parse_payload(&recent.payload_json) {
        if let Some(query) = nonempty(Some(payload.query.as_str())) {
            if detect_direct_query(query, Some(recent.protocol)).is_some() {
                return query.to_string();
            }
        }
        if let Some(query) = query_from_payload(recent.protocol, &payload) {
            if detect_direct_query(&query, Some(recent.protocol)).is_some() {
                return query;
            }
        }
    }

    if let Some(destination) = recent_target_destination(recent) {
        if detect_direct_query(&destination, Some(recent.protocol)).is_some() {
            return destination;
        }
        if let Some(query) = protocol_prefixed_query(recent.protocol, &destination) {
            if detect_direct_query(&query, Some(recent.protocol)).is_some() {
                return query;
            }
        }
    }

    let label = recent.label.trim();
    if detect_direct_query(label, Some(recent.protocol)).is_some() {
        return label.to_string();
    }

    recent_target_destination(recent)
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| recent.label.clone())
}

/// Returns the recorded host, alias, or destination used for relaunch.
pub fn recent_recorded_destination(recent: &RecentLaunch) -> Option<String> {
    if let Some(payload) = parse_payload(&recent.payload_json) {
        if recent.protocol == Protocol::Ssh {
            if let Some(alias) = nonempty(payload.ssh_alias.as_deref()) {
                return Some(alias.to_string());
            }
        }
        if let Some(host) = nonempty(payload.host.as_deref()) {
            return Some(host.to_string());
        }
        if let Some(alias) = nonempty(payload.ssh_alias.as_deref()) {
            return Some(alias.to_string());
        }
        if let Some(id) = nonempty(payload.rustdesk_id.as_deref()) {
            return Some(id.to_string());
        }
        if let Some(id) = nonempty(payload.anydesk_id.as_deref()) {
            return Some(id.to_string());
        }
        if let Some(url) = nonempty(payload.custom_url.as_deref()) {
            return Some(url.to_string());
        }
        if let Some(path) = nonempty(payload.rdp_file.as_deref())
            .or_else(|| nonempty(payload.rdp_file_path.as_deref()))
        {
            return Some(path.to_string());
        }
    }
    recent_target_destination(recent)
}

/// Destination stored after the protocol prefix in `target_key`.
pub fn recent_target_destination(recent: &RecentLaunch) -> Option<String> {
    let key = recent.target_key.trim();
    if key.is_empty() {
        return None;
    }
    let prefix = format!("{}:", protocol_label(recent.protocol).to_ascii_lowercase());
    let destination = key
        .strip_prefix(&prefix)
        .or_else(|| key.split_once(':').map(|(_, rest)| rest))
        .unwrap_or(key)
        .trim();
    if destination.is_empty() {
        None
    } else {
        Some(destination.to_string())
    }
}

fn parse_payload(payload_json: &str) -> Option<RecentPayload> {
    if let Ok(payload) = serde_json::from_str::<RecentPayload>(payload_json) {
        return Some(payload);
    }
    let value: Value = serde_json::from_str(payload_json).ok()?;
    let object = value.as_object()?;
    Some(RecentPayload {
        label: string_field(object, "label").unwrap_or_default(),
        protocol: Protocol::Ssh,
        host: string_field(object, "host"),
        port: object
            .get("port")
            .and_then(Value::as_u64)
            .and_then(|port| u16::try_from(port).ok()),
        username: string_field(object, "username"),
        rdp_file: string_field(object, "rdp_file"),
        rdp_file_path: string_field(object, "rdp_file_path"),
        rustdesk_id: string_field(object, "rustdesk_id"),
        anydesk_id: string_field(object, "anydesk_id"),
        custom_url: string_field(object, "custom_url"),
        ssh_alias: string_field(object, "ssh_alias").or_else(|| string_field(object, "alias")),
        query: string_field(object, "query").unwrap_or_default(),
    })
}

fn query_from_payload(protocol: Protocol, payload: &RecentPayload) -> Option<String> {
    let target = LaunchTarget {
        label: payload.label.clone(),
        protocol,
        host: payload.host.clone(),
        port: payload.port,
        username: payload.username.clone(),
        rdp_file: payload
            .rdp_file
            .clone()
            .or_else(|| payload.rdp_file_path.clone()),
        rustdesk_id: payload.rustdesk_id.clone(),
        anydesk_id: payload.anydesk_id.clone(),
        custom_url: payload.custom_url.clone(),
        ssh_alias: payload.ssh_alias.clone(),
    };
    let query = recent_query_for_target(&target);
    if query.trim().is_empty() {
        None
    } else {
        Some(query)
    }
}

fn ssh_query(target: &LaunchTarget) -> String {
    if let Some(alias) = nonempty(target.ssh_alias.as_deref()) {
        return alias.to_string();
    }
    host_query(target)
}

fn host_query(target: &LaunchTarget) -> String {
    if let Some(path) = nonempty(target.rdp_file.as_deref()) {
        if target.host.is_none() {
            return path.to_string();
        }
    }
    let Some(host) = nonempty(target.host.as_deref()) else {
        return target.label.clone();
    };
    let authority = match target.port {
        Some(port) if host.contains(':') && !host.starts_with('[') => {
            format!("[{host}]:{port}")
        }
        Some(port) => format!("{host}:{port}"),
        None => host.to_string(),
    };
    match nonempty(target.username.as_deref()) {
        Some(username) if target.protocol == Protocol::Ssh => format!("{username}@{authority}"),
        _ => authority,
    }
}

fn protocol_prefixed_query(protocol: Protocol, destination: &str) -> Option<String> {
    match protocol {
        Protocol::Ssh => Some(format!("ssh://{destination}")),
        Protocol::Vnc => Some(format!("vnc://{destination}")),
        Protocol::Url => Some(destination.to_string()),
        _ => None,
    }
}

fn first_nonempty<const N: usize>(values: [Option<&str>; N]) -> String {
    values
        .into_iter()
        .flatten()
        .map(str::trim)
        .find(|value| !value.is_empty())
        .unwrap_or("")
        .to_string()
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|item| !item.is_empty())
}

fn string_field(object: &serde_json::Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}
