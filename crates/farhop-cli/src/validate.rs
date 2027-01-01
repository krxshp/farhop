//! Desktop-form validation and normalization for CLI inventory writes.

use std::net::IpAddr;

use farhop_core::model::{Device, DeviceEndpoint, DeviceSource, OnlineStatus, Protocol};
use farhop_core::protocols::{
    custom_url_has_embedded_secret_warning, has_control_char, normalize_anydesk_target,
    normalize_custom_url, normalize_host, normalize_mac_address, normalize_nickname,
    normalize_rdp_profile_path, normalize_rustdesk_target, normalize_ssh_destination,
    normalize_tag, normalize_username,
};
use farhop_core::recents::RecentPayload;
use serde::Deserialize;

const MAX_STDIN_HINT: &str = "stdin JSON is invalid";

/// JSON accepted by `upsert-device`. Computed list fields are optional.
#[derive(Debug, Deserialize)]
pub struct DeviceInput {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub nickname: Option<String>,
    pub display_name: String,
    #[serde(default)]
    pub os_hint: Option<farhop_core::model::OsHint>,
    pub default_protocol: Protocol,
    #[serde(default)]
    pub pinned: bool,
    #[serde(default)]
    pub hidden: bool,
    #[serde(default)]
    pub mac_address: Option<String>,
    #[serde(default)]
    pub wol_broadcast: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub endpoints: Vec<EndpointInput>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub created_at: i64,
}

/// JSON endpoint accepted by `upsert-device`.
#[derive(Debug, Deserialize)]
pub struct EndpointInput {
    #[serde(default)]
    pub id: String,
    pub protocol: Protocol,
    #[serde(default)]
    pub host: Option<String>,
    #[serde(default)]
    pub port: Option<u16>,
    #[serde(default)]
    pub username: Option<String>,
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
    #[serde(default = "default_source")]
    pub source: DeviceSource,
    #[serde(default)]
    pub source_key: Option<String>,
    #[serde(default)]
    pub is_primary: bool,
}

fn default_source() -> DeviceSource {
    DeviceSource::Manual
}

/// JSON accepted by `record-recent`.
#[derive(Debug, Deserialize)]
pub struct RecentInput {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub device_id: Option<String>,
    #[serde(default)]
    pub label: String,
    pub protocol: Protocol,
    pub target_key: String,
    #[serde(default = "empty_payload")]
    pub payload_json: String,
    #[serde(default)]
    pub launched_at: i64,
}

fn empty_payload() -> String {
    "{}".to_string()
}

#[derive(Debug, Deserialize)]
pub struct DeviceIdInput {
    #[serde(alias = "id")]
    pub device_id: String,
}

#[derive(Debug, Deserialize)]
pub struct SetPinnedInput {
    #[serde(alias = "id")]
    pub device_id: String,
    pub pinned: bool,
}

#[derive(Debug, Deserialize)]
pub struct RecentIdInput {
    #[serde(alias = "id")]
    pub recent_id: String,
}

pub fn parse_json<T: for<'de> Deserialize<'de>>(raw: &str) -> Result<T, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("stdin JSON is required".to_string());
    }
    serde_json::from_str(trimmed).map_err(|err| format!("{MAX_STDIN_HINT}: {err}"))
}

pub fn parse_optional_object(raw: &str) -> Result<(), String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(());
    }
    let value: serde_json::Value =
        serde_json::from_str(trimmed).map_err(|err| format!("{MAX_STDIN_HINT}: {err}"))?;
    if value.as_object().is_some() {
        Ok(())
    } else {
        Err("stdin JSON must be an object".to_string())
    }
}

pub fn validate_device(input: DeviceInput, now: i64) -> Result<Device, String> {
    let display_name = input.display_name.trim();
    if display_name.is_empty() {
        return Err("display_name cannot be empty".to_string());
    }
    if has_control_char(display_name) {
        return Err("display_name cannot contain control characters".to_string());
    }

    let nickname = match input.nickname.as_deref().map(str::trim) {
        None | Some("") => None,
        Some(raw) => Some(
            normalize_nickname(raw)
                .ok_or_else(|| {
                    "nickname must start with a letter or number, use only letters, numbers, spaces, dots, underscores, colons, or hyphens, and be at most 40 characters".to_string()
                })?,
        ),
    };

    let mac_address = normalize_optional_mac(input.mac_address.as_deref())?;
    let wol_broadcast = normalize_optional_broadcast(input.wol_broadcast.as_deref())?;
    let notes = normalize_optional_notes(input.notes.as_deref())?;
    let tags = normalize_input_tags(&input.tags)?;

    if input.endpoints.is_empty() {
        return Err("device must include at least one endpoint".to_string());
    }

    let id = ensure_cli_id(&input.id);
    let mut endpoints = Vec::with_capacity(input.endpoints.len());
    for endpoint in input.endpoints {
        endpoints.push(validate_endpoint(endpoint, &id)?);
    }
    if !endpoints.iter().any(|endpoint| endpoint.is_primary) {
        endpoints[0].is_primary = true;
    }

    Ok(Device {
        id,
        nickname,
        display_name: display_name.to_string(),
        os_hint: input.os_hint,
        default_protocol: input.default_protocol,
        pinned: input.pinned,
        hidden: input.hidden,
        mac_address,
        wol_broadcast,
        notes,
        endpoints,
        tags,
        online_status: OnlineStatus::Unknown,
        ip_addresses: Vec::new(),
        created_at: if input.created_at == 0 {
            now
        } else {
            input.created_at
        },
        updated_at: now,
        saved: true,
    })
}

fn validate_endpoint(input: EndpointInput, device_id: &str) -> Result<DeviceEndpoint, String> {
    if let Some(port) = input.port {
        if port == 0 {
            return Err("endpoint port must be between 1 and 65535".to_string());
        }
    }
    let username = match nonempty(input.username.as_deref()) {
        None => None,
        Some(raw) => Some(normalize_username(raw).ok_or_else(|| {
            "username cannot contain control characters or exceed 64 characters".to_string()
        })?),
    };

    let mut host = nonempty(input.host.as_deref()).map(ToOwned::to_owned);
    let mut rdp_file_path = nonempty(input.rdp_file_path.as_deref()).map(ToOwned::to_owned);
    let mut rustdesk_id = nonempty(input.rustdesk_id.as_deref()).map(ToOwned::to_owned);
    let mut anydesk_id = nonempty(input.anydesk_id.as_deref()).map(ToOwned::to_owned);
    let mut custom_url = nonempty(input.custom_url.as_deref()).map(ToOwned::to_owned);
    let mut ssh_alias = nonempty(input.ssh_alias.as_deref()).map(ToOwned::to_owned);

    if let Some(url) = custom_url.as_deref() {
        reject_url_credentials(url)?;
    }

    match input.protocol {
        Protocol::Rdp => {
            if host.is_none() && rdp_file_path.is_none() {
                return Err("RDP endpoint needs a host or an .rdp/.rdpw file path".to_string());
            }
            if let Some(value) = host.as_deref() {
                host = Some(
                    normalize_host(value)
                        .ok_or_else(|| "RDP host is not a valid hostname or IP".to_string())?,
                );
            }
            if let Some(value) = rdp_file_path.as_deref() {
                rdp_file_path =
                    Some(normalize_rdp_profile_path(value).ok_or_else(|| {
                        "RDP profile path must end with .rdp or .rdpw".to_string()
                    })?);
            }
        }
        Protocol::Ssh => {
            if host.is_none() && ssh_alias.is_none() {
                return Err("SSH endpoint needs a host or an SSH config alias".to_string());
            }
            if let Some(value) = host.as_deref() {
                host =
                    Some(normalize_ssh_destination(value).ok_or_else(|| {
                        "SSH host is not a valid hostname, IP, or alias".to_string()
                    })?);
            }
            if let Some(value) = ssh_alias.as_deref() {
                ssh_alias = Some(normalize_ssh_destination(value).ok_or_else(|| {
                    "SSH alias cannot start with a hyphen or contain spaces".to_string()
                })?);
            }
        }
        Protocol::Vnc => {
            let value = host
                .as_deref()
                .ok_or_else(|| "VNC endpoint needs a host".to_string())?;
            host = Some(
                normalize_host(value)
                    .ok_or_else(|| "VNC host is not a valid hostname or IP".to_string())?,
            );
        }
        Protocol::RustDesk => {
            let target = rustdesk_id.as_deref().or(host.as_deref()).ok_or_else(|| {
                "RustDesk endpoint needs a 6-12 digit ID or a valid host".to_string()
            })?;
            let normalized = normalize_rustdesk_target(target).ok_or_else(|| {
                "RustDesk target must be a 6-12 digit ID or a valid host or IP".to_string()
            })?;
            rustdesk_id = Some(normalized);
        }
        Protocol::AnyDesk => {
            let target = anydesk_id
                .as_deref()
                .ok_or_else(|| "AnyDesk endpoint needs an ID or alias".to_string())?;
            anydesk_id = Some(normalize_anydesk_target(target).ok_or_else(|| {
                "AnyDesk target must be a 6-12 digit ID or a name@namespace alias".to_string()
            })?);
        }
        Protocol::Url => {
            let target = custom_url
                .as_deref()
                .ok_or_else(|| "URL endpoint needs a custom URL".to_string())?;
            custom_url = Some(normalize_custom_url(target).ok_or_else(|| {
                "custom URL needs a scheme and cannot use javascript:, data:, vbscript:, or file:"
                    .to_string()
            })?);
        }
    }

    Ok(DeviceEndpoint {
        id: ensure_cli_id(&input.id),
        device_id: device_id.to_string(),
        protocol: input.protocol,
        host,
        port: input.port,
        username,
        rdp_file_path,
        rustdesk_id,
        anydesk_id,
        custom_url,
        ssh_alias,
        source: input.source,
        source_key: nonempty(input.source_key.as_deref()).map(ToOwned::to_owned),
        is_primary: input.is_primary,
    })
}

pub fn validate_recent(
    input: RecentInput,
    now: i64,
) -> Result<farhop_core::model::RecentLaunch, String> {
    let target_key = input.target_key.trim();
    if target_key.is_empty() {
        return Err("recent target_key cannot be empty".to_string());
    }
    if has_control_char(target_key) {
        return Err("recent target_key cannot contain control characters".to_string());
    }
    if has_control_char(&input.label) {
        return Err("recent label cannot contain control characters".to_string());
    }
    let raw_payload = input.payload_json.trim();
    let mut payload: RecentPayload = serde_json::from_str(if raw_payload.is_empty() {
        "{}"
    } else {
        raw_payload
    })
    .map_err(|_| "payload_json must describe a recent launch".to_string())?;
    payload.protocol = input.protocol;
    if let Some(url) = payload.custom_url.as_deref() {
        reject_url_credentials(url)?;
    }
    if input.protocol == Protocol::Url {
        reject_url_credentials(target_key.strip_prefix("url:").unwrap_or(target_key))?;
        reject_url_credentials(&payload.query)?;
        reject_url_credentials(&input.label)?;
    }
    Ok(farhop_core::model::RecentLaunch {
        id: ensure_cli_id(&input.id),
        device_id: nonempty(input.device_id.as_deref()).map(ToOwned::to_owned),
        label: input.label,
        protocol: input.protocol,
        target_key: target_key.to_string(),
        payload_json: serde_json::to_string(&payload).map_err(|err| err.to_string())?,
        launched_at: if input.launched_at == 0 {
            now
        } else {
            input.launched_at
        },
    })
}

fn reject_url_credentials(value: &str) -> Result<(), String> {
    if custom_url_has_embedded_secret_warning(value) {
        return Err("URLs with embedded credentials cannot be saved".to_string());
    }
    Ok(())
}

pub fn require_id(value: &str, field: &str) -> Result<String, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Err(format!("{field} cannot be empty"));
    }
    if has_control_char(trimmed) {
        return Err(format!("{field} cannot contain control characters"));
    }
    Ok(trimmed.to_string())
}

fn normalize_optional_mac(value: Option<&str>) -> Result<Option<String>, String> {
    match nonempty(value) {
        None => Ok(None),
        Some(raw) => normalize_mac_address(raw)
            .ok_or_else(|| "MAC address must look like AA:BB:CC:DD:EE:FF".to_string())
            .map(Some),
    }
}

fn normalize_optional_broadcast(value: Option<&str>) -> Result<Option<String>, String> {
    match nonempty(value) {
        None => Ok(None),
        Some(raw) => {
            if has_control_char(raw) || raw.starts_with('-') || raw.parse::<IpAddr>().is_err() {
                return Err("broadcast address must be a valid IPv4 or IPv6 address".to_string());
            }
            Ok(Some(raw.to_string()))
        }
    }
}

fn normalize_optional_notes(value: Option<&str>) -> Result<Option<String>, String> {
    match nonempty(value) {
        None => Ok(None),
        Some(raw) => {
            if has_control_char(raw) {
                return Err("notes cannot contain control characters".to_string());
            }
            Ok(Some(raw.to_string()))
        }
    }
}

fn normalize_input_tags(raw: &[String]) -> Result<Vec<String>, String> {
    let mut tags = Vec::new();
    for tag in raw {
        if tag.trim().is_empty() {
            continue;
        }
        let normalized = normalize_tag(tag).ok_or_else(|| {
            "tags must be 1 to 24 characters and cannot contain control characters".to_string()
        })?;
        if !tags
            .iter()
            .any(|existing: &String| existing.eq_ignore_ascii_case(&normalized))
        {
            tags.push(normalized);
        }
    }
    Ok(tags)
}

fn ensure_cli_id(id: &str) -> String {
    let trimmed = id.trim();
    if trimmed.is_empty() {
        uuid::Uuid::new_v4().to_string()
    } else {
        trimmed.to_string()
    }
}

fn nonempty(value: Option<&str>) -> Option<&str> {
    value.map(str::trim).filter(|item| !item.is_empty())
}
