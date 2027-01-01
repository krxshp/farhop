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
    recent_direct_query, recent_payload_json, recent_query_for_target, recent_target_destination,
    RecentPayload,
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

fn device_matches_query(device: &Device, query: &str) -> bool {
    let nickname = normalize_nickname(query);
    device.id.eq_ignore_ascii_case(query)
        || matches_name(device, query)
        || nickname
            .as_deref()
            .zip(device.nickname.as_deref())
            .is_some_and(|(query, saved)| query == saved)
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

fn hidden_device_blocks_query(devices: &[Device], query: &str) -> bool {
    devices
        .iter()
        .any(|device| device.hidden && device_matches_query(device, query))
        && !query_is_direct_address_or_url(query)
}

fn ssh_query_match<'a>(ssh: &'a [SshConfigHost], query: &str) -> Option<&'a SshConfigHost> {
    ssh.iter()
        .find(|entry| entry.alias.eq_ignore_ascii_case(query))
        .or_else(|| {
            ssh.iter()
                .find(|entry| entry.host.eq_ignore_ascii_case(query))
        })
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
    if hidden_device_blocks_query(devices, query) {
        return Err(CliError::Message(
            "Device not found. Enter a nickname, profile, SSH host, or direct address with a protocol."
                .into(),
        ));
    }

    let ssh_entry = ssh_query_match(ssh, query);
    if let Some(entry) = ssh_entry.filter(|_| request.protocol == Some(Protocol::Ssh)) {
        return Ok((ssh_target(entry), None, false));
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
    if let Some(entry) = ssh_entry {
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

pub(crate) fn connection_history_key(target: &LaunchTarget) -> String {
    let protocol = target.protocol;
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
                recent_query_for_target(target)
            )
        }
        Protocol::RustDesk => rustdesk_launch_target(
            target.rustdesk_id.as_deref(),
            target.host.as_deref(),
            target.port,
        )
        .unwrap_or_else(|| target.label.clone()),
        _ => target
            .rdp_file
            .clone()
            .unwrap_or_else(|| recent_query_for_target(target)),
    };
    format!(
        "{}:{destination}",
        protocol_label(protocol).to_ascii_lowercase()
    )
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
    validate_recent(
        RecentInput {
            id: String::new(),
            device_id,
            label: target.label.clone(),
            protocol,
            target_key: connection_history_key(&target),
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
            let mut target = LaunchTarget {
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
            };
            fill_missing_legacy_login_port(recent, &payload.query, &mut target);
            return Some(target);
        }
    }
    direct_target(&recent_direct_query(recent), Some(recent.protocol))
}

fn fill_missing_legacy_login_port(
    recent: &farhop_core::model::RecentLaunch,
    query: &str,
    target: &mut LaunchTarget,
) {
    if !matches!(
        recent.protocol,
        Protocol::Ssh | Protocol::Rdp | Protocol::Vnc
    ) || (target.username.is_some() && target.port.is_some())
    {
        return;
    }
    let destination = match recent.protocol {
        Protocol::Ssh => target.ssh_alias.as_deref().or(target.host.as_deref()),
        _ => target.host.as_deref(),
    };
    let Some(destination) = destination else {
        return;
    };
    let key = recent_target_destination(recent);
    for candidate in std::iter::once(query).chain(key.as_deref()) {
        // A URI declares its protocol. A bare authority inherits the recorded one.
        let protocol_hint = (!candidate.contains("://")).then_some(recent.protocol);
        let Some(parsed) = detect_direct_query(candidate, protocol_hint) else {
            continue;
        };
        if parsed.protocol != recent.protocol
            || !parsed
                .host
                .as_deref()
                .is_some_and(|host| host.eq_ignore_ascii_case(destination))
        {
            continue;
        }
        target.username = target.username.take().or(parsed.username);
        target.port = target.port.or(parsed.port);
        if target.username.is_some() && target.port.is_some() {
            break;
        }
    }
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
                .list_visible_recents(RECENTS_LIMIT)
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

    use uuid::Uuid;

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("farhop-cli-conn-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn saved_device(id: &str, name: &str, host: &str, hidden: bool) -> Device {
        let input = json!({
            "id": id, "nickname": name, "display_name": name, "hidden": hidden,
            "default_protocol": "ssh",
            "endpoints": [{
                "protocol": "ssh", "host": host, "ssh_alias": format!("{name}-ssh")
            }]
        });
        let device = crate::validate::parse_json(&input.to_string()).unwrap();
        crate::validate::validate_device(device, 1).unwrap()
    }

    fn resolve_query(
        query: &str,
        protocol: Option<Protocol>,
        rdp_folder: Option<PathBuf>,
        devices: &[Device],
        ssh: &[SshConfigHost],
    ) -> Result<LaunchTarget, CliError> {
        let request = Request {
            selection: Selection::Query {
                query: query.into(),
            },
            protocol,
            rdp_folder,
            include_ssh_config: None,
            preferred_apps: PreferredApps::default(),
            rustdesk_uri_style: None,
        };
        target_for_query(&request, query, devices, ssh).map(|(target, _, _)| target)
    }

    #[test]
    fn hidden_names_and_aliases_do_not_fall_through_to_other_sources() {
        let mut hidden = saved_device("dev-hidden", "hidden-peer", "192.0.2.10", true);
        hidden.display_name = "Shared Box".into();
        let mut visible = saved_device("dev-visible", "visible", "192.0.2.11", false);
        visible.display_name = hidden.display_name.clone();
        let devices = [hidden, visible];
        let ssh = [SshConfigHost {
            alias: "hidden-peer-ssh".into(),
            host: "other.example".into(),
            port: None,
            username: None,
        }];

        for query in ["hidden-peer", "hidden-peer-ssh"] {
            for protocol in [None, Some(Protocol::Ssh)] {
                let error = resolve_query(query, protocol, None, &devices, &ssh).unwrap_err();
                assert!(error.to_string().contains("Device not found"), "{error}");
            }
        }
        for query in ["192.0.2.10", "ssh://alex@192.0.2.10"] {
            let target = resolve_query(query, Some(Protocol::Ssh), None, &devices, &ssh).unwrap();
            assert_eq!(target.host.as_deref(), Some("192.0.2.10"));
        }
        let shared = resolve_query("Shared Box", None, None, &devices, &ssh).unwrap();
        assert_eq!(shared.host.as_deref(), Some("192.0.2.11"));
    }

    #[test]
    fn hidden_linked_recent_replay_is_rejected_until_unhidden() {
        let storage = test_storage();
        let device = saved_device("dev-hidden", "hidden-peer", "192.0.2.10", true);
        storage.upsert_device(&device).unwrap();
        storage
            .record_recent(&farhop_core::model::RecentLaunch {
                id: "recent-hidden".into(),
                device_id: Some(device.id.clone()),
                label: "hidden-peer".into(),
                protocol: Protocol::Ssh,
                target_key: "ssh:192.0.2.10".into(),
                payload_json: json!({"host": "192.0.2.10"}).to_string(),
                launched_at: 2,
            })
            .unwrap();

        let body = json!({
            "source": "recent", "recent_id": "recent-hidden", "include_ssh_config": false
        });
        let plan = || connection(&storage, Path::new("."), &body.to_string(), None);
        let error = plan().err().expect("cached hidden recent must not replay");
        assert!(error.to_string().contains("no longer available"), "{error}");
        storage.set_device_hidden(&device.id, false).unwrap();
        assert!(plan().is_ok());
    }

    #[test]
    fn legacy_recent_restores_login_and_port_only_for_the_recorded_destination() {
        let cases = [
            (
                Protocol::Ssh,
                "ssh:alex@192.0.2.77:2222",
                json!({"query": "192.0.2.77"}),
                Some("alex"),
                Some(2222),
            ),
            (
                Protocol::Rdp,
                "rdp:192.0.2.77",
                json!({"query": "alex@192.0.2.77:3390"}),
                Some("alex"),
                Some(3390),
            ),
            (
                Protocol::Ssh,
                "ssh:alex@192.0.2.77:2222",
                json!({"username": "sam", "port": 2200}),
                Some("sam"),
                Some(2200),
            ),
            (
                Protocol::Ssh,
                "ssh:alex@192.0.2.88:2221",
                json!({}),
                None,
                None,
            ),
            (
                Protocol::Ssh,
                "ssh:192.0.2.77",
                json!({"query": "vnc://alex@192.0.2.77:5901"}),
                None,
                None,
            ),
            (
                Protocol::Ssh,
                "ssh:alex@192.0.2.77:2222",
                json!({"ssh_alias": "lab-peer"}),
                None,
                None,
            ),
        ];
        for (protocol, key, mut payload, username, port) in cases {
            payload["host"] = json!("192.0.2.77");
            let target = recent_target(&farhop_core::model::RecentLaunch {
                id: "recent-legacy".into(),
                device_id: None,
                label: "Example".into(),
                protocol,
                target_key: key.into(),
                payload_json: payload.to_string(),
                launched_at: 3,
            })
            .unwrap();
            assert_eq!(target.host.as_deref(), Some("192.0.2.77"));
            assert_eq!(target.username.as_deref(), username, "{payload}");
            assert_eq!(target.port, port, "{payload}");
        }
    }

    #[test]
    fn explicit_ssh_prefers_same_named_alias_over_rdp_profile() {
        let folder = TempDir::new();
        let profile = folder.path.as_path().join("office.rdp");
        std::fs::write(&profile, "full address:s:office.example:3390\n").unwrap();
        let ssh = [SshConfigHost {
            alias: "office".into(),
            host: "shell.example".into(),
            port: Some(2222),
            username: None,
        }];
        let resolve = |protocol, devices: &[Device]| {
            resolve_query(
                "office",
                protocol,
                Some(folder.path.as_path().into()),
                devices,
                &ssh,
            )
            .unwrap()
        };
        for protocol in [None, Some(Protocol::Rdp)] {
            let target = resolve(protocol, &[]);
            assert_eq!(target.rdp_file.as_deref(), profile.to_str());
        }
        let explicit = resolve(Some(Protocol::Ssh), &[]);
        assert_eq!(explicit.ssh_alias.as_deref(), Some("office"));
        assert_eq!(explicit.port, Some(2222));

        let saved = [saved_device("dev-office", "office", "192.0.2.90", false)];
        assert_eq!(
            resolve(Some(Protocol::Ssh), &saved).host.as_deref(),
            Some("192.0.2.90")
        );
    }
}
