//! Merge Remote Devices LocalStorage JSON into the Farhop inventory.
//! The CLI reads a LocalStorage dump from stdin and never opens Raycast files.

use std::collections::{HashMap, HashSet};

use farhop_core::launcher::LaunchTarget;
use farhop_core::model::{Device, DeviceEndpoint, Protocol, RecentLaunch};
use farhop_core::protocols::{
    custom_url_has_embedded_secret_warning, detect_direct_query, normalize_host,
    normalize_nickname, normalize_protocol, normalize_rdp_profile_path, normalize_ssh_destination,
};
use farhop_core::recents::{recent_payload_json, recent_target_key};
use farhop_core::storage::Storage;
use serde::Serialize;
use serde_json::{Map, Value};

use crate::validate::{validate_device, validate_recent, DeviceInput, EndpointInput, RecentInput};

const DEVICE_PREFIX: &str = "device:";
const RECENT_PREFIX: &str = "recent:";
const SOURCE_KEY_PREFIX: &str = "raycast-device:";
const RAYCAST_SUFFIX: &str = "-raycast";
const NICKNAME_MAX: usize = 40;

/// Summary written to stdout after a successful merge.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ImportRaycastSummary {
    pub ok: bool,
    pub devices_imported: usize,
    pub devices_kept: usize,
    pub devices_renamed: usize,
    pub recents_imported: usize,
    pub recents_kept: usize,
    pub ignored_keys: usize,
    pub skipped_devices: usize,
    pub skipped_recents: usize,
    pub stripped_alternate_urls: usize,
}

struct ParsedDevice {
    nickname: String,
    protocol: Protocol,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    rdp_file: Option<String>,
    rustdesk_id: Option<String>,
    anydesk_id: Option<String>,
    custom_url: Option<String>,
    pinned: bool,
    tag: Option<String>,
}

struct ParsedRecent {
    label: String,
    protocol: Protocol,
    target: String,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    rdp_file: Option<String>,
    rustdesk_id: Option<String>,
    anydesk_id: Option<String>,
    custom_url: Option<String>,
    opened_at: i64,
}

pub(crate) struct ParsedDump {
    devices: Vec<ParsedDevice>,
    recents: Vec<ParsedRecent>,
    ignored_keys: usize,
    skipped_devices: usize,
    skipped_recents: usize,
    stripped_alternate_urls: usize,
    skip_invalid: bool,
}

/// Plans and writes an atomic merge of a parsed LocalStorage dump.
pub fn import_raycast(
    storage: &Storage,
    dump: ParsedDump,
    now: i64,
) -> Result<ImportRaycastSummary, String> {
    let existing = storage.list_devices(true).map_err(|err| err.to_string())?;
    let plan = plan_devices(&dump.devices, &existing, now, dump.skip_invalid)?;
    let (recents, skipped_recents) = plan_recents(
        &dump.recents,
        &existing,
        &plan.inserted,
        now,
        dump.skip_invalid,
    )?;
    let merge = storage
        .merge_saved_inventory(&plan.inserted, &recents)
        .map_err(|err| err.to_string())?;
    Ok(ImportRaycastSummary {
        ok: true,
        devices_imported: plan.inserted.len(),
        devices_kept: plan.kept,
        devices_renamed: plan.renamed,
        recents_imported: merge.recents_written,
        recents_kept: merge.recents_kept,
        ignored_keys: dump.ignored_keys,
        skipped_devices: dump.skipped_devices + plan.skipped,
        skipped_recents: dump.skipped_recents + skipped_recents,
        stripped_alternate_urls: dump.stripped_alternate_urls,
    })
}

pub(crate) fn parse_dump(stdin: &str, skip_invalid: bool) -> Result<ParsedDump, String> {
    let trimmed = stdin.trim();
    if trimmed.is_empty() {
        return Err("stdin JSON is required".to_string());
    }
    let value: Value =
        serde_json::from_str(trimmed).map_err(|_| "stdin JSON is invalid".to_string())?;
    let object = value
        .as_object()
        .ok_or_else(|| "stdin JSON must be a LocalStorage object".to_string())?;

    let mut dump = ParsedDump {
        devices: Vec::new(),
        recents: Vec::new(),
        ignored_keys: 0,
        skipped_devices: 0,
        skipped_recents: 0,
        stripped_alternate_urls: 0,
        skip_invalid,
    };
    for (key, raw_value) in object {
        if key.starts_with(DEVICE_PREFIX) {
            let device = nickname_from_storage_key(key)
                .ok_or_else(|| "invalid Remote Devices nickname key".to_string())
                .and_then(|nickname| parse_device_entry(key, &nickname, raw_value));
            match device {
                Ok(mut device) => {
                    if skip_invalid
                        && device.protocol != Protocol::Url
                        && device
                            .custom_url
                            .as_deref()
                            .is_some_and(custom_url_has_embedded_secret_warning)
                    {
                        device.custom_url = None;
                        dump.stripped_alternate_urls += 1;
                    }
                    dump.devices.push(device);
                }
                Err(_) if skip_invalid => dump.skipped_devices += 1,
                Err(error) => return Err(error),
            }
        } else if key.starts_with(RECENT_PREFIX) {
            match parse_recent_entry(raw_value) {
                Ok(recent) => dump.recents.push(recent),
                Err(_) if skip_invalid => dump.skipped_recents += 1,
                Err(error) => return Err(error),
            }
        } else {
            dump.ignored_keys += 1;
        }
    }
    dump.devices
        .sort_by(|left, right| left.nickname.cmp(&right.nickname));
    Ok(dump)
}

fn nickname_from_storage_key(key: &str) -> Option<String> {
    let nickname = key.strip_prefix(DEVICE_PREFIX)?;
    let normalized = normalize_nickname(nickname)?;
    if normalized == nickname {
        Some(normalized)
    } else {
        None
    }
}

fn parse_device_entry(
    key: &str,
    nickname: &str,
    raw_value: &Value,
) -> Result<ParsedDevice, String> {
    let object =
        storage_object(raw_value).map_err(|_| format!("{key} is not a saved device record"))?;
    let protocol = object
        .get("protocol")
        .and_then(Value::as_str)
        .and_then(normalize_protocol)
        .ok_or_else(|| format!("{key} is missing a supported protocol"))?;
    let pinned = object
        .get("pinned")
        .and_then(Value::as_bool)
        .ok_or_else(|| format!("{key} is missing a boolean pinned flag"))?;
    let host = optional_string(&object, "host");
    let rdp_file = optional_string(&object, "rdpFile");
    let rustdesk_id = optional_string(&object, "rustdeskId");
    let anydesk_id = optional_string(&object, "anydeskId");
    let custom_url = optional_string(&object, "customUrl");
    if !has_primary_target(
        protocol,
        host.as_deref(),
        rdp_file.as_deref(),
        rustdesk_id.as_deref(),
        anydesk_id.as_deref(),
        custom_url.as_deref(),
    ) {
        return Err(format!("{key} is missing a valid primary target"));
    }
    Ok(ParsedDevice {
        nickname: nickname.to_string(),
        protocol,
        host,
        port: optional_port(&object),
        username: optional_string(&object, "username"),
        rdp_file,
        rustdesk_id,
        anydesk_id,
        custom_url,
        pinned,
        tag: optional_string(&object, "tag"),
    })
}

fn parse_recent_entry(raw_value: &Value) -> Result<ParsedRecent, String> {
    let object =
        storage_object(raw_value).map_err(|_| "invalid recent launch record".to_string())?;
    let protocol = object
        .get("protocol")
        .and_then(Value::as_str)
        .and_then(normalize_protocol)
        .ok_or_else(|| "recent record is missing a supported protocol".to_string())?;
    let label = required_string(&object, "label")
        .ok_or_else(|| "recent record is missing a label".to_string())?;
    let target = required_string(&object, "target")
        .ok_or_else(|| "recent record is missing a target".to_string())?;
    let opened_at = object
        .get("openedAt")
        .and_then(json_i64)
        .ok_or_else(|| "recent record is missing openedAt".to_string())?;
    Ok(ParsedRecent {
        label,
        protocol,
        target,
        host: optional_string(&object, "host"),
        port: optional_port(&object),
        username: optional_string(&object, "username"),
        rdp_file: optional_string(&object, "rdpFile"),
        rustdesk_id: optional_string(&object, "rustdeskId"),
        anydesk_id: optional_string(&object, "anydeskId"),
        custom_url: optional_string(&object, "customUrl"),
        opened_at,
    })
}

fn storage_object(value: &Value) -> Result<Map<String, Value>, ()> {
    match value {
        Value::String(raw) => serde_json::from_str::<Value>(raw)
            .ok()
            .and_then(|parsed| parsed.as_object().cloned())
            .ok_or(()),
        Value::Object(object) => Ok(object.clone()),
        _ => Err(()),
    }
}

fn optional_string(object: &Map<String, Value>, key: &str) -> Option<String> {
    object
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn required_string(object: &Map<String, Value>, key: &str) -> Option<String> {
    optional_string(object, key)
}

fn optional_port(object: &Map<String, Value>) -> Option<u16> {
    match object.get("port") {
        Some(Value::Number(number)) => number.as_u64().and_then(|port| u16::try_from(port).ok()),
        Some(Value::String(raw)) => farhop_core::protocols::normalize_port(raw.as_str()),
        _ => None,
    }
    .filter(|port| *port > 0)
}

fn json_i64(value: &Value) -> Option<i64> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().and_then(|item| i64::try_from(item).ok()))
            .or_else(|| number.as_f64().map(|item| item as i64)),
        _ => None,
    }
}

fn has_primary_target(
    protocol: Protocol,
    host: Option<&str>,
    rdp_file: Option<&str>,
    rustdesk_id: Option<&str>,
    anydesk_id: Option<&str>,
    custom_url: Option<&str>,
) -> bool {
    match protocol {
        Protocol::Rdp => rdp_file.is_some() || host.is_some(),
        Protocol::RustDesk => rustdesk_id.is_some() || host.is_some(),
        Protocol::AnyDesk => anydesk_id.is_some(),
        Protocol::Ssh | Protocol::Vnc => host.is_some(),
        Protocol::Url => custom_url.is_some(),
    }
}

struct DevicePlan {
    inserted: Vec<Device>,
    kept: usize,
    renamed: usize,
    skipped: usize,
}

fn plan_devices(
    parsed: &[ParsedDevice],
    existing: &[Device],
    now: i64,
    skip_invalid: bool,
) -> Result<DevicePlan, String> {
    let mut taken: HashSet<String> = existing
        .iter()
        .filter_map(|device| device.nickname.clone())
        .collect();
    let mut inserted = Vec::new();
    let mut kept = 0usize;
    let mut renamed = 0usize;
    let mut skipped = 0usize;

    for item in parsed {
        if find_imported_device(existing, &item.nickname).is_some()
            || find_imported_device(&inserted, &item.nickname).is_some()
        {
            kept += 1;
            continue;
        }
        if find_matching_device(existing, item).is_some() {
            kept += 1;
            continue;
        }

        let nickname_taken = taken.contains(&item.nickname);
        let nickname = if nickname_taken {
            unique_raycast_nickname(&item.nickname, &taken)?
        } else {
            item.nickname.clone()
        };
        let device = match build_device(item, &nickname, now) {
            Ok(device) => device,
            Err(_) if skip_invalid => {
                skipped += 1;
                continue;
            }
            Err(error) => return Err(error),
        };
        if nickname != item.nickname {
            renamed += 1;
        }
        taken.insert(nickname);
        inserted.push(device);
    }

    Ok(DevicePlan {
        inserted,
        kept,
        renamed,
        skipped,
    })
}

fn find_imported_device<'a>(devices: &'a [Device], nickname: &str) -> Option<&'a Device> {
    let source_key = source_key_for(nickname);
    devices.iter().find(|device| {
        device
            .endpoints
            .iter()
            .any(|endpoint| endpoint.source_key.as_deref() == Some(source_key.as_str()))
    })
}

fn find_matching_device<'a>(devices: &'a [Device], item: &ParsedDevice) -> Option<&'a Device> {
    let destination = parsed_destination(item)?;
    devices.iter().find(|device| {
        device.nickname.as_deref() == Some(item.nickname.as_str())
            && device.default_protocol == item.protocol
            && destinations_match(
                device_destination(device, item.protocol).as_deref(),
                &destination,
            )
    })
}

fn unique_raycast_nickname(base: &str, taken: &HashSet<String>) -> Result<String, String> {
    for index in 1..1000 {
        let suffix = if index == 1 {
            RAYCAST_SUFFIX.to_string()
        } else {
            format!("{RAYCAST_SUFFIX}-{index}")
        };
        let max_base = NICKNAME_MAX.saturating_sub(suffix.chars().count());
        let truncated: String = base.chars().take(max_base).collect();
        let candidate = format!("{truncated}{suffix}");
        if let Some(normalized) = normalize_nickname(&candidate) {
            if !taken.contains(&normalized) {
                return Ok(normalized);
            }
        }
    }
    Err("could not allocate a unique Raycast nickname".to_string())
}

fn build_device(item: &ParsedDevice, nickname: &str, now: i64) -> Result<Device, String> {
    let ssh_alias = ssh_alias_for(item);
    let rustdesk_id = match item.protocol {
        Protocol::RustDesk => item.rustdesk_id.clone().or_else(|| item.host.clone()),
        _ => item.rustdesk_id.clone(),
    };
    let input = DeviceInput {
        id: String::new(),
        nickname: Some(nickname.to_string()),
        display_name: nickname.to_string(),
        os_hint: None,
        default_protocol: item.protocol,
        pinned: item.pinned,
        hidden: false,
        mac_address: None,
        wol_broadcast: None,
        notes: None,
        endpoints: vec![EndpointInput {
            id: String::new(),
            protocol: item.protocol,
            host: item.host.clone(),
            port: item.port,
            username: item.username.clone(),
            rdp_file_path: item.rdp_file.clone(),
            rustdesk_id,
            anydesk_id: item.anydesk_id.clone(),
            custom_url: item.custom_url.clone(),
            ssh_alias,
            source: farhop_core::model::DeviceSource::Manual,
            source_key: Some(source_key_for(&item.nickname)),
            is_primary: true,
        }],
        tags: item.tag.clone().into_iter().collect(),
        created_at: now,
    };
    validate_device(input, now)
}

fn ssh_alias_for(item: &ParsedDevice) -> Option<String> {
    if item.protocol != Protocol::Ssh {
        return None;
    }
    let host = item.host.as_deref()?;
    if normalize_host(host).is_none() && normalize_ssh_destination(host).is_some() {
        Some(host.to_string())
    } else {
        None
    }
}

fn plan_recents(
    parsed: &[ParsedRecent],
    existing: &[Device],
    inserted: &[Device],
    now: i64,
    skip_invalid: bool,
) -> Result<(Vec<RecentLaunch>, usize), String> {
    let mut newest: HashMap<String, RecentLaunch> = HashMap::new();
    let mut skipped = 0;
    for item in parsed {
        let recent = match build_recent(item, existing, inserted, now, skip_invalid) {
            Ok(recent) => recent,
            Err(_) if skip_invalid => {
                skipped += 1;
                continue;
            }
            Err(error) => return Err(error),
        };
        if newest
            .get(&recent.target_key)
            .is_none_or(|current| recent.launched_at > current.launched_at)
        {
            newest.insert(recent.target_key.clone(), recent);
        }
    }
    let mut recents: Vec<_> = newest.into_values().collect();
    recents.sort_by(|left, right| {
        left.launched_at
            .cmp(&right.launched_at)
            .then_with(|| left.target_key.cmp(&right.target_key))
    });
    Ok((recents, skipped))
}

fn build_recent(
    item: &ParsedRecent,
    existing: &[Device],
    inserted: &[Device],
    now: i64,
    use_launch_key: bool,
) -> Result<RecentLaunch, String> {
    let target = recent_launch_target(item)?;
    let payload_json = recent_payload_json(&target);
    let device_id = match_recent_device(&target, existing.iter().chain(inserted))
        .map(|device| device.id.clone());
    let mut recent = validate_recent(
        RecentInput {
            id: String::new(),
            device_id,
            label: item.label.clone(),
            protocol: item.protocol,
            target_key: if use_launch_key {
                crate::connections::connection_history_key(&target)
            } else {
                recent_target_key(&target, item.protocol)
            },
            payload_json,
            launched_at: item.opened_at,
        },
        now,
    )?;
    recent.launched_at = item.opened_at;
    Ok(recent)
}

fn recent_launch_target(item: &ParsedRecent) -> Result<LaunchTarget, String> {
    if (item.protocol == Protocol::Url || item.target.contains("://"))
        && custom_url_has_embedded_secret_warning(&item.target)
    {
        return Err("URLs with embedded credentials cannot be saved".to_string());
    }
    let rdp_file = item.rdp_file.clone().or_else(|| {
        (item.protocol == Protocol::Rdp)
            .then(|| normalize_rdp_profile_path(&item.target))
            .flatten()
    });
    let fallback = if rdp_file.is_none() {
        detect_direct_query(&item.target, Some(item.protocol))
            .filter(|connection| connection.protocol == item.protocol)
    } else {
        None
    };
    let host = item
        .host
        .clone()
        .or_else(|| fallback.as_ref()?.host.clone());
    let ssh_alias = host
        .as_deref()
        .filter(|host| item.protocol == Protocol::Ssh && normalize_host(host).is_none())
        .and_then(normalize_ssh_destination);
    let target = LaunchTarget {
        label: item.label.clone(),
        protocol: item.protocol,
        host,
        port: item.port.or_else(|| fallback.as_ref()?.port),
        username: item
            .username
            .clone()
            .or_else(|| fallback.as_ref()?.username.clone()),
        rdp_file,
        rustdesk_id: item
            .rustdesk_id
            .clone()
            .or_else(|| fallback.as_ref()?.rustdesk_id.clone()),
        anydesk_id: item
            .anydesk_id
            .clone()
            .or_else(|| fallback.as_ref()?.anydesk_id.clone()),
        custom_url: item
            .custom_url
            .clone()
            .or_else(|| fallback.as_ref()?.custom_url.clone()),
        ssh_alias,
    };
    if !has_primary_target(
        target.protocol,
        target.host.as_deref(),
        target.rdp_file.as_deref(),
        target.rustdesk_id.as_deref(),
        target.anydesk_id.as_deref(),
        target.custom_url.as_deref(),
    ) {
        return Err("recent record is missing a valid primary target".to_string());
    }
    Ok(target)
}

fn match_recent_device<'a>(
    target: &LaunchTarget,
    devices: impl Iterator<Item = &'a Device>,
) -> Option<&'a Device> {
    let key = recent_target_key(target, target.protocol);
    let nickname = normalize_nickname(&target.label);
    let mut matching = devices.filter(|device| {
        device.endpoints.iter().any(|endpoint| {
            endpoint.protocol == target.protocol
                && endpoint.port == target.port
                && endpoint.username == target.username
                && endpoint.rdp_file_path == target.rdp_file
                && recent_target_key(
                    &LaunchTarget::from_device_and_endpoint(device, endpoint),
                    target.protocol,
                ) == key
        })
    });
    let first = matching.next()?;
    if first.nickname == nickname && nickname.is_some() {
        return Some(first);
    }
    let Some(second) = matching.next() else {
        return Some(first);
    };
    std::iter::once(second)
        .chain(matching)
        .find(|device| device.nickname == nickname && nickname.is_some())
}

fn parsed_destination(item: &ParsedDevice) -> Option<String> {
    match item.protocol {
        Protocol::Url => item.custom_url.clone(),
        Protocol::AnyDesk => item.anydesk_id.clone(),
        Protocol::RustDesk => item.rustdesk_id.clone().or_else(|| item.host.clone()),
        Protocol::Rdp | Protocol::Ssh | Protocol::Vnc => {
            item.host.clone().or_else(|| item.rdp_file.clone())
        }
    }
}

fn device_destination(device: &Device, protocol: Protocol) -> Option<String> {
    let endpoint = device
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == protocol && endpoint.is_primary)
        .or_else(|| {
            device
                .endpoints
                .iter()
                .find(|endpoint| endpoint.protocol == protocol)
        })?;
    endpoint_destination(endpoint)
}

fn endpoint_destination(endpoint: &DeviceEndpoint) -> Option<String> {
    match endpoint.protocol {
        Protocol::Rdp => endpoint
            .host
            .clone()
            .or_else(|| endpoint.rdp_file_path.clone()),
        Protocol::Ssh => endpoint.host.clone().or_else(|| endpoint.ssh_alias.clone()),
        Protocol::Vnc => endpoint.host.clone(),
        Protocol::RustDesk => endpoint
            .rustdesk_id
            .clone()
            .or_else(|| endpoint.host.clone()),
        Protocol::AnyDesk => endpoint.anydesk_id.clone(),
        Protocol::Url => endpoint.custom_url.clone(),
    }
}

fn destinations_match(left: Option<&str>, right: &str) -> bool {
    left.map(str::trim).is_some_and(|left| {
        let right = right.trim();
        if right.contains(['/', '\\']) {
            left == right
        } else {
            left.eq_ignore_ascii_case(right)
        }
    })
}

fn source_key_for(nickname: &str) -> String {
    format!("{SOURCE_KEY_PREFIX}{nickname}")
}
