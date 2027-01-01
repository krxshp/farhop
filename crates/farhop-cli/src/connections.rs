//! JSON boundary for local discovery, launch planning, and native connection handoff.

use std::path::{Path, PathBuf};

use farhop_core::importers::{read_ssh_config_hosts, scan_rdp_folder, RdpProfile, SshConfigHost};
use farhop_core::launcher::{build_launch_plan, LaunchPlan, LaunchTarget, OsLauncher, TargetOs};
use farhop_core::model::{
    AppSettings, Device, DeviceSource, PreferredApps, Protocol, RustDeskUriStyle,
};
use farhop_core::protocols::{
    build_ssh_command, detect_direct_query, format_host_for_authority, normalize_nickname,
    protocol_label, rustdesk_launch_target, split_host_and_port,
};
use farhop_core::recents::{
    recent_direct_query, recent_payload_json, recent_query_for_target, RecentPayload,
};
use farhop_core::storage::Storage;
use serde::{Deserialize, Serialize};

use crate::validate::{parse_json, validate_recent, RecentInput};
use crate::{load_devices_from, now_ms, CliError, RECENTS_LIMIT};

#[derive(Deserialize)]
pub(crate) struct FolderInput {
    pub folder: PathBuf,
}

#[derive(Deserialize)]
#[serde(tag = "source", rename_all = "snake_case")]
enum Selection {
    Query { query: String },
    Target { target: LaunchTarget },
    Device { device_id: String },
    Recent { recent_id: String },
}

#[derive(Deserialize)]
struct SshCommandInput {
    host: String,
    username: Option<String>,
    port: Option<u16>,
}

pub(crate) fn ssh_command(stdin: &str) -> Result<String, CliError> {
    let input: SshCommandInput = parse_json(stdin).map_err(CliError::Message)?;
    build_ssh_command(&input.host, input.username.as_deref(), input.port)
        .map_err(|error| CliError::Message(error.to_string()))
}

#[derive(Deserialize)]
struct Request {
    #[serde(flatten)]
    selection: Selection,
    protocol: Option<Protocol>,
    rdp_folder: Option<PathBuf>,
    include_ssh_config: Option<bool>,
    #[serde(default)]
    preferred_apps: PreferredApps,
    rustdesk_uri_style: Option<RustDeskUriStyle>,
}

#[derive(Serialize)]
pub(crate) struct ConnectionResult {
    plan: LaunchPlan,
    history_warning: Option<String>,
}

fn settings_for_request(settings: &mut AppSettings, request: &Request) {
    let preferred = &request.preferred_apps;
    for (current, requested) in [
        (&mut settings.preferred_apps.rdp, &preferred.rdp),
        (&mut settings.preferred_apps.ssh, &preferred.ssh),
        (&mut settings.preferred_apps.vnc, &preferred.vnc),
        (&mut settings.preferred_apps.rustdesk, &preferred.rustdesk),
        (&mut settings.preferred_apps.anydesk, &preferred.anydesk),
        (&mut settings.preferred_apps.url, &preferred.url),
    ] {
        if let Some(requested) = requested {
            *current = Some(requested.clone());
        }
    }
    if let Some(style) = request.rustdesk_uri_style {
        settings.rustdesk_uri_style = style;
    }
}

pub(crate) fn rdp_profiles(folder: &Path) -> Result<Vec<RdpProfile>, CliError> {
    let scanned = scan_rdp_folder(folder, false);
    if let Some(error) = scanned.errors.first() {
        return Err(CliError::Message(format!(
            "Could not read .rdp folder: {}",
            error.message
        )));
    }
    Ok(scanned.profiles)
}

fn profile_target(profile: RdpProfile) -> LaunchTarget {
    LaunchTarget {
        label: profile.name,
        protocol: Protocol::Rdp,
        host: profile.host,
        port: profile.port,
        username: profile.username,
        rdp_file: Some(profile.file_path.to_string_lossy().into_owned()),
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
    }
}

fn ssh_target(entry: &SshConfigHost) -> LaunchTarget {
    LaunchTarget {
        label: entry.alias.clone(),
        protocol: Protocol::Ssh,
        host: Some(entry.host.clone()),
        port: entry.port,
        username: entry.username.clone(),
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: Some(entry.alias.clone()),
    }
}

fn device_target(device: &Device, protocol: Option<Protocol>) -> Result<LaunchTarget, CliError> {
    let requested = protocol.unwrap_or(device.default_protocol);
    let endpoint = device
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == requested && endpoint.is_primary)
        .or_else(|| {
            device
                .endpoints
                .iter()
                .find(|endpoint| endpoint.protocol == requested)
        })
        .or_else(|| {
            device
                .endpoints
                .iter()
                .find(|endpoint| endpoint.protocol == device.default_protocol)
        })
        .or_else(|| device.endpoints.first())
        .ok_or_else(|| CliError::Message("This device has no connection endpoint.".to_string()))?;
    let mut target = LaunchTarget::from_device_and_endpoint(device, endpoint);
    // A single saved endpoint can contain alternate protocol fields.
    if target.host.is_none() {
        target.host = device.endpoints.iter().find_map(|entry| entry.host.clone());
    }
    Ok(target)
}

fn matches_name(device: &Device, query: &str) -> bool {
    device
        .nickname
        .as_deref()
        .is_some_and(|name| name.eq_ignore_ascii_case(query))
        || device.display_name.eq_ignore_ascii_case(query)
}

fn direct_target(query: &str, protocol: Option<Protocol>) -> Option<LaunchTarget> {
    let connection = detect_direct_query(query, protocol)?;
    Some(LaunchTarget {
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
    })
}

fn target_for_query(
    request: &Request,
    query: &str,
    devices: &[Device],
    ssh: &[SshConfigHost],
) -> Result<(LaunchTarget, Option<String>, bool), CliError> {
    let query = query.trim();
    if query.is_empty() {
        return Err(CliError::Message(
            "Enter a device name or connection target.".into(),
        ));
    }
    let nickname = normalize_nickname(query);
    if let Some(device) = devices.iter().find(|device| {
        !device.hidden
            && device.saved
            && (matches_name(device, query)
                || nickname
                    .as_deref()
                    .zip(device.nickname.as_deref())
                    .is_some_and(|(query, saved)| query == saved))
    }) {
        return Ok((
            device_target(device, request.protocol)?,
            Some(device.id.clone()),
            false,
        ));
    }

    let mut folder_error = None;
    if let Some(folder) = &request.rdp_folder {
        match rdp_profiles(folder) {
            Ok(profiles) => {
                if let Some(profile) = profiles
                    .into_iter()
                    .find(|profile| profile.name.eq_ignore_ascii_case(query))
                {
                    return Ok((profile_target(profile), None, false));
                }
            }
            Err(error) => folder_error = Some(error),
        }
    }
    if let Some(entry) = ssh
        .iter()
        .find(|entry| entry.alias.eq_ignore_ascii_case(query))
        .or_else(|| {
            ssh.iter()
                .find(|entry| entry.host.eq_ignore_ascii_case(query))
        })
    {
        return Ok((ssh_target(entry), None, false));
    }
    if let Some(device) = devices.iter().find(|device| {
        !device.hidden
            && !device.saved
            && matches_name(device, query)
            && device.endpoints.iter().any(|endpoint| {
                matches!(
                    endpoint.source,
                    DeviceSource::Tailscale | DeviceSource::Mdns
                )
            })
    }) {
        return Ok((
            device_target(device, request.protocol)?,
            Some(device.id.clone()),
            false,
        ));
    }
    direct_target(query, request.protocol).map(|target| (target, None, true)).ok_or_else(|| {
        folder_error.unwrap_or_else(|| CliError::Message("Device not found. Enter a nickname, profile, SSH host, or direct address with a protocol.".into()))
    })
}

fn resolve_target(
    mut target: LaunchTarget,
    protocol: Protocol,
    ssh: &[SshConfigHost],
    direct: bool,
) -> LaunchTarget {
    if matches!(protocol, Protocol::Rdp | Protocol::Vnc | Protocol::RustDesk)
        && (direct || target.protocol == Protocol::Ssh || target.ssh_alias.is_some())
    {
        let candidate = target
            .ssh_alias
            .as_deref()
            .or(target.host.as_deref())
            .or(target.rustdesk_id.as_deref());
        let parsed = candidate.and_then(split_host_and_port);
        let alias = parsed.as_ref().map(|(host, _)| host.as_str()).or(candidate);
        let entry = alias.and_then(|alias| {
            ssh.iter()
                .find(|entry| entry.alias.eq_ignore_ascii_case(alias))
        });
        if let Some(entry) = entry {
            if target.rustdesk_id.as_deref() == candidate {
                target.rustdesk_id = None;
            }
            if direct {
                target.port = target.port.or(parsed.and_then(|(_, port)| port));
            }
            target.host = Some(entry.host.clone());
            target.username = target.username.or_else(|| entry.username.clone());
        }
        if target.protocol == Protocol::Ssh && !direct {
            target.port = None;
        }
        target.ssh_alias = None;
    }
    target.protocol = protocol;
    target
}

fn recent_after_launch(
    target: &LaunchTarget,
    device_id: Option<String>,
) -> Result<farhop_core::model::RecentLaunch, String> {
    let mut target = target.clone();
    let protocol = target.protocol;
    if protocol != Protocol::Rdp {
        target.rdp_file = None;
    }
    if protocol != Protocol::RustDesk {
        target.rustdesk_id = None;
    }
    if protocol != Protocol::AnyDesk {
        target.anydesk_id = None;
    }
    if protocol != Protocol::Url {
        target.custom_url = None;
    }
    if protocol == Protocol::RustDesk {
        target.rustdesk_id = rustdesk_launch_target(
            target.rustdesk_id.as_deref(),
            target.host.as_deref(),
            target.port,
        );
    }
    let destination = match protocol {
        Protocol::Ssh if target.ssh_alias.is_some() => {
            let authority = format_host_for_authority(
                target.ssh_alias.as_deref().unwrap_or_default(),
                target.port,
            );
            match &target.username {
                Some(username) => format!("{username}@{authority}"),
                None => authority,
            }
        }
        Protocol::Vnc if target.username.is_some() => {
            format!(
                "{}@{}",
                target.username.as_deref().unwrap_or_default(),
                recent_query_for_target(&target)
            )
        }
        _ => target
            .rdp_file
            .clone()
            .unwrap_or_else(|| recent_query_for_target(&target)),
    };
    validate_recent(
        RecentInput {
            id: String::new(),
            device_id,
            label: target.label.clone(),
            protocol,
            target_key: format!(
                "{}:{destination}",
                protocol_label(protocol).to_ascii_lowercase()
            ),
            payload_json: recent_payload_json(&target),
            launched_at: now_ms(),
        },
        now_ms(),
    )
}

fn recent_target(recent: &farhop_core::model::RecentLaunch) -> Option<LaunchTarget> {
    if let Ok(payload) = serde_json::from_str::<RecentPayload>(&recent.payload_json) {
        let rdp_file = payload.rdp_file.or(payload.rdp_file_path);
        if payload.host.is_some()
            || payload.ssh_alias.is_some()
            || rdp_file.is_some()
            || payload.rustdesk_id.is_some()
            || payload.anydesk_id.is_some()
            || payload.custom_url.is_some()
        {
            return Some(LaunchTarget {
                label: recent.label.clone(),
                protocol: recent.protocol,
                host: payload.host,
                port: payload.port,
                username: payload.username,
                rdp_file,
                rustdesk_id: payload.rustdesk_id,
                anydesk_id: payload.anydesk_id,
                custom_url: payload.custom_url,
                ssh_alias: payload.ssh_alias,
            });
        }
    }
    direct_target(&recent_direct_query(recent), Some(recent.protocol))
}

pub(crate) fn connection(
    storage: &Storage,
    data_dir: &Path,
    stdin: &str,
    launcher: Option<&dyn OsLauncher>,
) -> Result<ConnectionResult, CliError> {
    let request: Request = parse_json(stdin).map_err(CliError::Message)?;
    let mut settings = storage
        .get_settings()
        .map_err(|error| CliError::Message(error.to_string()))?;
    settings_for_request(&mut settings, &request);
    let ssh = if request
        .include_ssh_config
        .unwrap_or(settings.ssh_config_enabled)
    {
        read_ssh_config_hosts().map_err(|error| CliError::Message(error.to_string()))?
    } else {
        Vec::new()
    };
    let (target, device_id, direct) = match &request.selection {
        Selection::Query { query } => target_for_query(
            &request,
            query,
            &load_devices_from(storage, data_dir)?,
            &ssh,
        )?,
        Selection::Target { target } => (target.clone(), None, false),
        Selection::Recent { recent_id } => {
            let recent = storage
                .list_recents(RECENTS_LIMIT)
                .map_err(|error| CliError::Message(error.to_string()))?
                .into_iter()
                .find(|recent| &recent.id == recent_id)
                .ok_or_else(|| {
                    CliError::Message("This recent connection is no longer available.".into())
                })?;
            let target = recent_target(&recent).ok_or_else(|| {
                CliError::Message("This recent connection has no valid target.".into())
            })?;
            (target, recent.device_id, false)
        }
        Selection::Device { device_id } => {
            let devices = load_devices_from(storage, data_dir)?;
            let device = devices
                .iter()
                .find(|device| &device.id == device_id && !device.hidden)
                .ok_or_else(|| CliError::Message("This device is no longer available.".into()))?;
            (
                device_target(device, request.protocol)?,
                Some(device.id.clone()),
                false,
            )
        }
    };
    let protocol = request.protocol.unwrap_or(target.protocol);
    let target = resolve_target(target, protocol, &ssh, direct);
    let mut plan_target = target.clone();
    if protocol == Protocol::Rdp && target.rdp_file.is_some() {
        // A selected .rdp profile is authoritative, including its own gateway settings.
        plan_target.host = None;
    }
    let plan = build_launch_plan(
        &plan_target,
        None,
        &settings,
        TargetOs::current(),
        &data_dir.join("rdp-cache"),
    )
    .map_err(|error| CliError::Message(error.to_string()))?;
    let history_warning = if let Some(launcher) = launcher {
        launcher
            .execute(&plan)
            .map_err(|error| CliError::Message(error.to_string()))?;
        recent_after_launch(&target, device_id)
            .and_then(|recent| {
                storage
                    .record_recent(&recent)
                    .map_err(|error| error.to_string())
            })
            .err()
    } else {
        None
    };
    Ok(ConnectionResult {
        plan,
        history_warning,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use farhop_core::launcher::{LaunchError, MockOsLauncher};
    use serde_json::json;

    fn test_storage() -> Storage {
        Storage::open_in_memory().unwrap()
    }

    #[test]
    fn retains_explicit_port_when_using_an_ssh_alias_with_another_protocol() {
        let ssh = vec![SshConfigHost {
            alias: "work".into(),
            host: "workstation.example".into(),
            port: Some(2222),
            username: Some("alex".into()),
        }];
        let direct = direct_target("ssh://alex@work:5901", Some(Protocol::Vnc)).unwrap();
        let resolved = resolve_target(direct, Protocol::Vnc, &ssh, true);
        assert_eq!(resolved.host.as_deref(), Some("workstation.example"));
        assert_eq!(resolved.port, Some(5901));
        assert_eq!(resolved.username.as_deref(), Some("alex"));
        let from_config = resolve_target(ssh_target(&ssh[0]), Protocol::Vnc, &ssh, false);
        assert_eq!(from_config.port, None);
        let saved_vnc = direct_target("vnc://work:5901", None).unwrap();
        let saved_vnc = resolve_target(saved_vnc, Protocol::Vnc, &ssh, false);
        assert_eq!(saved_vnc.host.as_deref(), Some("work"));
        assert_eq!(saved_vnc.port, Some(5901));
    }

    #[test]
    fn native_handoff_records_each_effective_destination() {
        let storage = test_storage();
        let launcher = MockOsLauncher::new();
        for port in [5900, 5901] {
            let body = json!({
                "source": "query", "query": format!("[2001:db8::1]:{port}"),
                "protocol": "vnc", "include_ssh_config": false
            });
            let result =
                connection(&storage, Path::new("."), &body.to_string(), Some(&launcher)).unwrap();
            assert!(result.history_warning.is_none());
        }
        let recents = storage.list_recents(10).unwrap();
        assert_eq!(recents.len(), 2);
        assert!(recents
            .iter()
            .any(|recent| recent.target_key == "vnc:[2001:db8::1]:5900"));
        assert!(recents
            .iter()
            .any(|recent| recent.target_key == "vnc:[2001:db8::1]:5901"));
        assert_eq!(launcher.executed().len(), 2);
    }

    #[test]
    fn does_not_record_plans_failed_handoffs_or_urls_with_credentials() {
        struct FailedLauncher;
        impl OsLauncher for FailedLauncher {
            fn execute(&self, _plan: &LaunchPlan) -> Result<(), LaunchError> {
                Err(LaunchError::MissingProgram)
            }
        }

        let storage = test_storage();
        let path = Path::new(".");
        let ordinary =
            json!({"source":"query", "query":"ssh://user@lab.example", "include_ssh_config":false});
        assert!(connection(&storage, path, &ordinary.to_string(), None).is_ok());
        assert!(connection(&storage, path, &ordinary.to_string(), Some(&FailedLauncher)).is_err());
        let with_secret = json!({"source":"query", "query":"https://example.test/?token=fixture", "include_ssh_config":false});
        let launcher = MockOsLauncher::new();
        let result = connection(&storage, path, &with_secret.to_string(), Some(&launcher)).unwrap();
        assert!(result.history_warning.is_some());
        assert!(storage.list_recents(10).unwrap().is_empty());
    }
}
