//! Headless desktop-shell tests that do not need a live display server.

use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

use farhop_core::launcher::LaunchPlan;
use farhop_core::model::{
    AppSettings, Device, DeviceEndpoint, DeviceSource, DiscoveryRecord, NetworkRoutePreference,
    OnlineStatus, OsHint, Protocol, RecentLaunch,
};
use farhop_core::secrets::MemorySecretStore;
use farhop_core::status::StatusQuery;
use farhop_core::tailscale_api::{HttpResponse, MockTailscaleApiClient};
use uuid::Uuid;

use crate::smoke::{smoke_test_enabled, SMOKE_TEST_ENV};
use crate::state::{
    resolve_data_dir, settings_need_inventory_refresh, AppState, DATA_DIR_ENV, DRY_RUN_ENV,
};
use crate::tray::{build_tray_menu_model, tray_recent_can_launch};

static ENV_LOCK: Mutex<()> = Mutex::new(());

fn lock_env() -> MutexGuard<'static, ()> {
    ENV_LOCK
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

struct DryRunGuard;

impl DryRunGuard {
    fn start() -> Self {
        std::env::set_var(DRY_RUN_ENV, "1");
        Self
    }
}

impl Drop for DryRunGuard {
    fn drop(&mut self) {
        std::env::remove_var(DRY_RUN_ENV);
    }
}

fn temp_state() -> (AppState, PathBuf) {
    let dir = std::env::temp_dir().join(format!("farhop-state-{}", Uuid::new_v4()));
    let state =
        AppState::open_with_secrets(dir.clone(), Box::new(MemorySecretStore::new())).unwrap();
    (state, dir)
}

fn sample_device(id: &str, name: &str, host: &str, pinned: bool) -> Device {
    Device {
        id: id.to_string(),
        nickname: Some(name.to_string()),
        display_name: name.to_string(),
        os_hint: Some(OsHint::Linux),
        default_protocol: Protocol::Ssh,
        pinned,
        hidden: false,
        mac_address: Some("02:00:00:00:00:01".to_string()),
        wol_broadcast: None,
        notes: None,
        endpoints: vec![DeviceEndpoint {
            id: format!("{id}-ssh"),
            device_id: id.to_string(),
            protocol: Protocol::Ssh,
            host: Some(host.to_string()),
            port: Some(22),
            username: Some("demo".to_string()),
            rdp_file_path: None,
            rustdesk_id: None,
            anydesk_id: None,
            custom_url: None,
            ssh_alias: None,
            source: DeviceSource::Manual,
            source_key: None,
            is_primary: true,
        }],
        tags: vec!["lab".to_string()],
        online_status: OnlineStatus::Unknown,
        ip_addresses: vec![host.to_string()],
        created_at: 1,
        updated_at: 1,
        saved: true,
    }
}

#[test]
fn smoke_test_flag_is_detected() {
    let _guard = lock_env();
    std::env::set_var(SMOKE_TEST_ENV, "1");
    let enabled = smoke_test_enabled();
    std::env::remove_var(SMOKE_TEST_ENV);
    assert!(enabled);
}

#[test]
fn data_dir_override_is_used_when_set() {
    let _guard = lock_env();
    let dir = std::env::temp_dir().join(format!("farhop-data-{}", Uuid::new_v4()));
    std::env::set_var(DATA_DIR_ENV, &dir);
    let resolved = resolve_data_dir(Some(PathBuf::from("ignored-default")));
    std::env::remove_var(DATA_DIR_ENV);
    assert_eq!(resolved, dir);
}

#[test]
fn snapshot_includes_saved_device_from_isolated_dir() {
    let (state, dir) = temp_state();
    assert!(dir.join("farhop.db").is_file());
    state
        .storage
        .upsert_device(&sample_device(
            "dev-workstation",
            "workstation",
            "100.64.0.10",
            true,
        ))
        .unwrap();
    state.rebuild_from_storage().unwrap();
    let snapshot = state.snapshot().unwrap();
    assert_eq!(snapshot.devices.len(), 1);
    assert_eq!(snapshot.devices[0].display_name, "workstation");
    assert!(snapshot.devices[0].saved);
    assert!(!snapshot.has_tailscale_api_token);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn snapshot_marks_persisted_discovered_devices_as_saved() {
    let (state, dir) = temp_state();
    state
        .storage
        .replace_discovery_cache(
            DeviceSource::Tailscale,
            &[DiscoveryRecord {
                source: DeviceSource::Tailscale,
                source_key: "node-lab-box".to_string(),
                hostname: Some("lab-box".to_string()),
                dns_name: Some("lab-box.example.ts.net".to_string()),
                ip_addresses: vec!["100.64.0.22".to_string()],
                os_hint: Some(OsHint::Windows),
                online: true,
                last_seen_at: Some(1),
                services: vec!["rdp".to_string()],
                ports: vec![3389],
                tags: Vec::new(),
                username: None,
            }],
        )
        .unwrap();
    state.rebuild_from_storage().unwrap();
    let discovered = state
        .cached_devices()
        .into_iter()
        .find(|device| device.display_name == "lab-box")
        .expect("discovered lab-box");
    assert!(!discovered.saved);
    assert!(discovered
        .endpoints
        .iter()
        .all(|endpoint| endpoint.source == DeviceSource::Tailscale));

    let mut persisted = discovered.clone();
    persisted.pinned = true;
    state.storage.upsert_device(&persisted).unwrap();
    state.rebuild_from_storage().unwrap();
    let saved = state
        .cached_devices()
        .into_iter()
        .find(|device| device.id == persisted.id)
        .expect("persisted lab-box");
    assert!(saved.saved);
    assert!(saved.pinned);
    assert!(saved
        .endpoints
        .iter()
        .all(|endpoint| endpoint.source == DeviceSource::Tailscale));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dry_run_launch_records_recent_without_requiring_a_client() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    state
        .storage
        .upsert_device(&sample_device(
            "dev-homelab",
            "homelab-vm",
            "192.0.2.25",
            false,
        ))
        .unwrap();
    state.rebuild_from_storage().unwrap();
    let plan = state
        .launch_device("dev-homelab", Some("ssh"), None)
        .unwrap();
    assert!(matches!(
        plan,
        LaunchPlan::Command { .. } | LaunchPlan::OpenUri { .. } | LaunchPlan::OpenFile { .. }
    ));
    let recents = state.storage.list_recents(10).unwrap();
    let snapshot = state.snapshot().unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].label, "homelab-vm");
    assert_eq!(snapshot.recents[0].label, "homelab-vm");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn snapshot_recents_include_lab_jump_and_direct_address_launches() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    // Recents collapse by protocol plus target key. Preferring ssh_alias
    // keeps the named lab-jump launch distinct from a later 192.0.2.10 query.
    let mut device = sample_device("dev-lab-jump", "lab-jump", "192.0.2.10", false);
    device.endpoints[0].ssh_alias = Some("lab-jump".to_string());
    state.storage.upsert_device(&device).unwrap();
    state.rebuild_from_storage().unwrap();
    state
        .launch_device("dev-lab-jump", Some("ssh"), None)
        .unwrap();
    state
        .launch_direct_query("192.0.2.10", Some("ssh"))
        .unwrap();
    let snapshot = state.snapshot().unwrap();
    assert!(snapshot
        .recents
        .iter()
        .any(|recent| recent.label == "lab-jump"));
    assert!(snapshot
        .recents
        .iter()
        .any(|recent| recent.label == "192.0.2.10"));
    assert!(snapshot
        .recents
        .iter()
        .any(|recent| recent.target_key == "ssh:lab-jump"));
    assert!(snapshot
        .recents
        .iter()
        .any(|recent| recent.target_key == "ssh:192.0.2.10"));
    let _ = std::fs::remove_dir_all(dir);
}

fn merged_rdp_device(id: &str, name: &str, profile: &std::path::Path) -> Device {
    Device {
        id: id.to_string(),
        nickname: Some(name.to_string()),
        display_name: name.to_string(),
        os_hint: Some(OsHint::Windows),
        default_protocol: Protocol::Rdp,
        pinned: false,
        hidden: false,
        mac_address: None,
        wol_broadcast: None,
        notes: None,
        endpoints: vec![DeviceEndpoint {
            id: format!("{id}-rdp"),
            device_id: id.to_string(),
            protocol: Protocol::Rdp,
            host: Some("192.0.2.10".to_string()),
            port: Some(3389),
            username: Some("alex".to_string()),
            rdp_file_path: Some(profile.to_string_lossy().into_owned()),
            rustdesk_id: None,
            anydesk_id: None,
            custom_url: None,
            ssh_alias: None,
            source: DeviceSource::RdpFile,
            source_key: Some(profile.to_string_lossy().into_owned()),
            is_primary: true,
        }],
        tags: Vec::new(),
        online_status: OnlineStatus::Unknown,
        ip_addresses: vec!["192.0.2.10".to_string(), "100.64.0.10".to_string()],
        created_at: 1,
        updated_at: 1,
        saved: true,
    }
}

fn rdp_launch_file(plan: &LaunchPlan) -> PathBuf {
    match plan {
        LaunchPlan::OpenFile { path, .. } => path.clone(),
        LaunchPlan::Command {
            args,
            generated_rdp_file,
            ..
        } => generated_rdp_file.clone().unwrap_or_else(|| {
            args.iter()
                .find(|arg| {
                    let lower = arg.to_ascii_lowercase();
                    lower.ends_with(".rdp") || lower.ends_with(".rdpw")
                })
                .map(PathBuf::from)
                .unwrap_or_else(|| panic!("expected rdp file in command args, got {args:?}"))
        }),
        other => panic!("expected rdp file launch, got {other:?}"),
    }
}

fn assert_rdp_opens_profile(plan: &LaunchPlan, profile: &std::path::Path) {
    let profile_arg = profile.to_string_lossy();
    #[cfg(target_os = "windows")]
    {
        match plan {
            LaunchPlan::Command {
                program,
                args,
                generated_rdp_file,
            } => {
                assert_eq!(program, "mstsc.exe");
                assert_eq!(args, &[profile_arg.into_owned()]);
                assert!(generated_rdp_file.is_none());
            }
            other => panic!("expected windows rdp command, got {other:?}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match plan {
            LaunchPlan::OpenFile { path, .. } => assert_eq!(path, profile),
            other => panic!("expected mac rdp open file, got {other:?}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        match plan {
            LaunchPlan::Command {
                args,
                generated_rdp_file,
                ..
            } => {
                assert!(
                    args.iter().any(|arg| arg == profile_arg.as_ref()),
                    "linux rdp args should include the saved profile, got {args:?}"
                );
                assert!(generated_rdp_file.is_none());
            }
            other => panic!("expected linux rdp command, got {other:?}"),
        }
    }
}

fn assert_rdp_connects_to_host(plan: &LaunchPlan, profile: &std::path::Path, host: &str) {
    let launched = rdp_launch_file(plan);
    assert_ne!(launched, profile);
    #[cfg(target_os = "windows")]
    {
        match plan {
            LaunchPlan::Command {
                program,
                args,
                generated_rdp_file,
            } => {
                assert_eq!(program, "mstsc.exe");
                let generated = generated_rdp_file
                    .as_ref()
                    .expect("generated rdp for host override");
                assert_eq!(args, &[generated.to_string_lossy().into_owned()]);
            }
            other => panic!("expected windows rdp command, got {other:?}"),
        }
    }
    #[cfg(target_os = "macos")]
    {
        match plan {
            LaunchPlan::OpenFile { path, .. } => assert_eq!(path, &launched),
            other => panic!("expected mac rdp open file, got {other:?}"),
        }
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        match plan {
            LaunchPlan::Command {
                args,
                generated_rdp_file,
                ..
            } => {
                let generated = generated_rdp_file
                    .as_ref()
                    .expect("generated rdp for host override");
                assert!(
                    args.iter()
                        .any(|arg| arg == generated.to_string_lossy().as_ref()),
                    "linux rdp args should include the generated file, got {args:?}"
                );
            }
            other => panic!("expected linux rdp command, got {other:?}"),
        }
    }
    let content = std::fs::read_to_string(&launched).expect("read launched rdp");
    assert!(
        content.contains(&format!("full address:s:{host}")),
        "launched rdp should connect to {host}, got {content}"
    );
    assert!(content.contains("prompt for credentials:i:1"));
    assert!(!content.to_ascii_lowercase().contains("password"));
}

#[test]
fn merged_rdp_profile_host_override_connects_to_that_host() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    let profile = dir.join("lab-box.rdp");
    std::fs::write(
        &profile,
        "full address:s:192.0.2.10\r\nprompt for credentials:i:1\r\n",
    )
    .unwrap();
    state
        .storage
        .upsert_device(&merged_rdp_device("dev-lab-box", "lab-box", &profile))
        .unwrap();
    state
        .storage
        .replace_discovery_cache(
            DeviceSource::Tailscale,
            &[DiscoveryRecord {
                source: DeviceSource::Tailscale,
                source_key: "node-lab-box".to_string(),
                hostname: Some("lab-box".to_string()),
                dns_name: Some("lab-box.example.ts.net".to_string()),
                ip_addresses: vec!["100.64.0.10".to_string()],
                os_hint: Some(OsHint::Windows),
                online: true,
                last_seen_at: Some(1),
                services: vec!["rdp".to_string()],
                ports: vec![3389],
                tags: Vec::new(),
                username: None,
            }],
        )
        .unwrap();
    state.rebuild_from_storage().unwrap();
    let merged = state.find_device("dev-lab-box").expect("merged lab-box");
    assert!(
        merged
            .ip_addresses
            .iter()
            .any(|address| address == "100.64.0.10"),
        "merged device should keep the Tailscale address"
    );

    let profile_plan = state
        .launch_device("dev-lab-box", Some("rdp"), None)
        .unwrap();
    assert_rdp_opens_profile(&profile_plan, &profile);

    let override_plan = state
        .launch_device("dev-lab-box", Some("rdp"), Some("100.64.0.10"))
        .unwrap();
    assert_rdp_connects_to_host(&override_plan, &profile, "100.64.0.10");

    let recents = state.storage.list_recents(10).unwrap();
    let override_recent = recents
        .iter()
        .find(|item| item.payload_json.contains("\"host\":\"100.64.0.10\""))
        .expect("host override recent");
    let replay = state.launch_recent(&override_recent.id).unwrap();
    assert_rdp_connects_to_host(&replay, &profile, "100.64.0.10");
    let _ = std::fs::remove_dir_all(dir);
}

fn discovered_device(id: &str, name: &str, host: &str, extra_host: Option<&str>) -> Device {
    let mut device = sample_device(id, name, host, false);
    device.endpoints[0].source = DeviceSource::Tailscale;
    device.endpoints[0].source_key = Some("node-lab".to_string());
    device.ip_addresses = extra_host
        .map(|other| vec![host.to_string(), other.to_string()])
        .unwrap_or_else(|| vec![host.to_string()]);
    device
}

fn hidden_peer_device() -> Device {
    let mut device = sample_device("dev-hidden-peer", "hidden-peer", "192.0.2.10", false);
    device.hidden = true;
    device.endpoints[0].ssh_alias = Some("hidden-peer-ssh".to_string());
    device
}

fn plan_mentions_host(plan: &LaunchPlan, host: &str) -> bool {
    match plan {
        LaunchPlan::Command { args, .. } => args.iter().any(|arg| arg.contains(host)),
        LaunchPlan::OpenUri { uri, .. } => uri.contains(host),
        LaunchPlan::OpenFile { path, .. } => path.to_string_lossy().contains(host),
    }
}

fn ssh_plan_passes_port(plan: &LaunchPlan, port: u16) -> bool {
    let port_text = port.to_string();
    match plan {
        LaunchPlan::Command { args, .. } => args
            .windows(2)
            .any(|pair| pair[0] == "-p" && pair[1] == port_text),
        LaunchPlan::OpenUri { uri, .. } => uri.contains(&format!(":{port}")),
        LaunchPlan::OpenFile { .. } => false,
    }
}

fn ssh_alias_device(id: &str) -> Device {
    let mut device = sample_device(id, "lab-jump", "192.0.2.10", false);
    device.endpoints[0].ssh_alias = Some("lab-jump".to_string());
    device.endpoints[0].source = DeviceSource::SshConfig;
    device.endpoints[0].source_key = Some("lab-jump".to_string());
    device.endpoints[0].username = Some("alex".to_string());
    device.ip_addresses = vec!["192.0.2.10".to_string()];
    device
}

#[test]
fn ssh_alias_launch_keeps_alias_unless_a_different_host_is_chosen() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    let device = ssh_alias_device("dev-lab-jump");
    save_and_rebuild(&state, &device);

    let default_plan = state
        .launch_device("dev-lab-jump", Some("ssh"), None)
        .unwrap();
    assert!(plan_mentions_host(&default_plan, "lab-jump"));
    assert!(!plan_mentions_host(&default_plan, "192.0.2.10"));

    let alias_plan = state
        .launch_device("dev-lab-jump", Some("ssh"), Some("lab-jump"))
        .unwrap();
    assert!(plan_mentions_host(&alias_plan, "lab-jump"));
    assert!(!plan_mentions_host(&alias_plan, "192.0.2.10"));

    let host_plan = state
        .launch_device("dev-lab-jump", Some("ssh"), Some("192.0.2.10"))
        .unwrap();
    assert!(plan_mentions_host(&host_plan, "192.0.2.10"));
    assert!(!plan_mentions_host(&host_plan, "lab-jump"));
    assert!(!ssh_plan_passes_port(&default_plan, 22));
    assert!(!ssh_plan_passes_port(&alias_plan, 22));
    assert!(!ssh_plan_passes_port(&host_plan, 22));

    let recents = state.storage.list_recents(10).unwrap();
    // Recents collapse by protocol and target key, so the two alias launches
    // leave one lab-jump row and the IP override leaves 192.0.2.10.
    // Millisecond timestamps can collide, so UUID id order may decide recents[0].
    assert_eq!(recents.len(), 2);
    assert!(recents
        .iter()
        .any(|recent| recent.target_key == "ssh:lab-jump"));
    assert!(recents
        .iter()
        .any(|recent| recent.target_key == "ssh:192.0.2.10"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn discovered_device_recents_keep_inventory_id_and_relaunch() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    let device = discovered_device(
        "discovered:tailscale:node-lab",
        "lab-node",
        "100.64.0.10",
        Some("192.0.2.10"),
    );
    *state.devices.lock().unwrap() = vec![device];
    let plan = state
        .launch_device(
            "discovered:tailscale:node-lab",
            Some("ssh"),
            Some("192.0.2.10"),
        )
        .unwrap();
    assert!(plan_mentions_host(&plan, "192.0.2.10"));
    let recents = state.storage.list_recents(10).unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(
        recents[0].device_id.as_deref(),
        Some("discovered:tailscale:node-lab")
    );
    let replay = state.launch_recent(&recents[0].id).unwrap();
    assert!(plan_mentions_host(&replay, "192.0.2.10"));
    let replayed = state.storage.list_recents(10).unwrap();
    assert_eq!(
        replayed[0].device_id.as_deref(),
        Some("discovered:tailscale:node-lab")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tray_direct_recent_keeps_recorded_protocol_and_host_port() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    state
        .launch_direct_query("lab-node.example.ts.net:3390", Some("rdp"))
        .unwrap();
    let recents = state.storage.list_recents(10).unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].device_id, None);
    assert_eq!(recents[0].protocol, Protocol::Rdp);
    assert!(recents[0].payload_json.contains("lab-node.example.ts.net"));
    assert!(recents[0].payload_json.contains("3390"));
    state.relaunch_recent(&recents[0]).unwrap();
    let replayed = state.storage.list_recents(1).unwrap();
    assert_eq!(replayed[0].protocol, Protocol::Rdp);
    assert!(replayed[0]
        .payload_json
        .contains("lab-node.example.ts.net:3390"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exact_hidden_name_does_not_launch_from_direct_query() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    save_and_rebuild(&state, &hidden_peer_device());
    let error = state
        .launch_direct_query("hidden-peer", Some("ssh"))
        .expect_err("hidden name must not launch");
    let recents = state.storage.list_recents(10).unwrap();
    assert_eq!(
        error,
        "That query is not a known device or connection target."
    );
    assert!(recents.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn exact_hidden_ssh_alias_does_not_launch_from_direct_query() {
    let _guard = ENV_LOCK.lock().unwrap();
    std::env::set_var(DRY_RUN_ENV, "1");
    let (state, dir) = temp_state();
    save_and_rebuild(&state, &hidden_peer_device());
    let error = state
        .launch_direct_query("hidden-peer-ssh", Some("ssh"))
        .expect_err("hidden SSH alias must not launch");
    let recents = state.storage.list_recents(10).unwrap();
    std::env::remove_var(DRY_RUN_ENV);
    assert_eq!(
        error,
        "That query is not a known device or connection target."
    );
    assert!(recents.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn hidden_machine_address_and_url_still_direct_connect() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    save_and_rebuild(&state, &hidden_peer_device());
    let ip_plan = state
        .launch_direct_query("192.0.2.10", Some("ssh"))
        .unwrap();
    assert!(plan_mentions_host(&ip_plan, "192.0.2.10"));
    assert!(!plan_mentions_host(&ip_plan, "hidden-peer-ssh"));
    let recents = state.storage.list_recents(10).unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].device_id, None);
    let url_plan = state
        .launch_direct_query("ssh://alex@192.0.2.10", None)
        .unwrap();
    assert!(plan_mentions_host(&url_plan, "192.0.2.10"));
    assert!(!plan_mentions_host(&url_plan, "hidden-peer-ssh"));
    let recents = state.storage.list_recents(10).unwrap();
    assert_eq!(recents[0].device_id, None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn visible_device_name_still_launches_from_direct_query() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    save_and_rebuild(
        &state,
        &sample_device("dev-lab-box", "lab-box", "192.0.2.40", false),
    );
    let plan = state.launch_direct_query("lab-box", None).unwrap();
    let recents = state.storage.list_recents(10).unwrap();
    assert!(matches!(
        plan,
        LaunchPlan::Command { .. } | LaunchPlan::OpenUri { .. } | LaunchPlan::OpenFile { .. }
    ));
    assert_eq!(recents[0].device_id.as_deref(), Some("dev-lab-box"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn visible_machine_launches_from_ssh_alias_query() {
    let _guard = ENV_LOCK.lock().unwrap();
    std::env::set_var(DRY_RUN_ENV, "1");
    let (state, dir) = temp_state();
    let mut device = ssh_alias_device("dev-lab-jump");
    device.nickname = Some("jump-box".to_string());
    device.display_name = "Jump Box".to_string();
    save_and_rebuild(&state, &device);
    let plan = state.launch_direct_query("lab-jump", Some("ssh")).unwrap();
    let recents = state.storage.list_recents(10).unwrap();
    std::env::remove_var(DRY_RUN_ENV);
    assert!(plan_mentions_host(&plan, "lab-jump"));
    assert!(!plan_mentions_host(&plan, "192.0.2.10"));
    assert_eq!(recents[0].device_id.as_deref(), Some("dev-lab-jump"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dry_run_rdp_direct_query_launches_rdp_not_a_url() {
    let _guard = lock_env();
    let _dry_run = DryRunGuard::start();
    let (state, dir) = temp_state();
    let plan = state
        .launch_direct_query("rdp://alex@192.0.2.10:3389", None)
        .unwrap();
    assert!(
        !matches!(plan, LaunchPlan::OpenUri { .. }),
        "rdp:// must launch RDP, not a browser URL"
    );
    assert!(matches!(
        plan,
        LaunchPlan::Command { .. } | LaunchPlan::OpenFile { .. }
    ));
    let recents = state.storage.list_recents(10).unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].protocol, Protocol::Rdp);
    assert_eq!(recents[0].label, "alex@192.0.2.10");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn tray_menu_model_lists_hotkey_pinned_and_recent() {
    let devices = vec![
        sample_device("dev-1", "workstation", "100.64.0.10", true),
        sample_device("dev-2", "mac-studio", "192.0.2.25", false),
    ];
    let recents = vec![RecentLaunch {
        id: "recent-1".to_string(),
        device_id: Some("dev-2".to_string()),
        label: "mac-studio".to_string(),
        protocol: Protocol::Vnc,
        target_key: "vnc:192.0.2.25".to_string(),
        payload_json: "{}".to_string(),
        launched_at: 1,
    }];
    let model = build_tray_menu_model("Alt+Space", &devices, &recents);
    assert_eq!(model.open_quick_switcher, "Open Quick Switcher (Alt+Space)");
    assert_eq!(model.pinned.len(), 1);
    assert_eq!(model.pinned[0].label, "workstation");
    assert_eq!(model.recents[0].label, "mac-studio");
    assert!(model.refresh_label.starts_with("Refresh Discovery"));
}

#[test]
fn tray_menu_skips_hidden_machine_recents_and_keeps_direct_recents() {
    let mut hidden = sample_device("dev-hidden-peer", "hidden-peer", "192.0.2.10", true);
    hidden.hidden = true;
    let devices = vec![
        hidden,
        sample_device("dev-workstation", "workstation", "100.64.0.10", false),
    ];
    let recents = vec![
        RecentLaunch {
            id: "recent-hidden-1".to_string(),
            device_id: Some("dev-hidden-peer".to_string()),
            label: "hidden-peer".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 6,
        },
        RecentLaunch {
            id: "recent-hidden-2".to_string(),
            device_id: Some("dev-hidden-peer".to_string()),
            label: "hidden-peer".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 5,
        },
        RecentLaunch {
            id: "recent-hidden-3".to_string(),
            device_id: Some("dev-hidden-peer".to_string()),
            label: "hidden-peer".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 4,
        },
        RecentLaunch {
            id: "recent-hidden-4".to_string(),
            device_id: Some("dev-hidden-peer".to_string()),
            label: "hidden-peer".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 3,
        },
        RecentLaunch {
            id: "recent-hidden-5".to_string(),
            device_id: Some("dev-hidden-peer".to_string()),
            label: "hidden-peer".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 2,
        },
        RecentLaunch {
            id: "recent-direct".to_string(),
            device_id: None,
            label: "192.0.2.10".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 1,
        },
        RecentLaunch {
            id: "recent-workstation".to_string(),
            device_id: Some("dev-workstation".to_string()),
            label: "workstation".to_string(),
            protocol: Protocol::Rdp,
            target_key: "rdp:100.64.0.10".to_string(),
            payload_json: "{}".to_string(),
            launched_at: 0,
        },
    ];
    let model = build_tray_menu_model("Alt+Space", &devices, &recents);
    assert!(model.pinned.is_empty());
    assert_eq!(
        model
            .recents
            .iter()
            .map(|item| item.label.as_str())
            .collect::<Vec<_>>(),
        vec!["192.0.2.10", "workstation"]
    );
    assert!(!tray_recent_can_launch(
        "recent-hidden-1",
        &devices,
        &recents
    ));
    assert!(tray_recent_can_launch("recent-direct", &devices, &recents));
    assert!(tray_recent_can_launch(
        "recent-workstation",
        &devices,
        &recents
    ));
}

fn wol_wait_device(id: &str, host: &str, port: u16) -> Device {
    let mut device = sample_device(id, "lab-box", host, false);
    device.mac_address = Some("02:00:00:00:00:01".to_string());
    device.ip_addresses = vec!["192.0.2.10".to_string()];
    device.online_status = OnlineStatus::Unknown;
    if let Some(endpoint) = device.endpoints.first_mut() {
        endpoint.host = Some(host.to_string());
        endpoint.port = Some(port);
    }
    device
}

fn save_and_rebuild(state: &AppState, device: &Device) {
    state.storage.upsert_device(device).unwrap();
    state.rebuild_from_storage().unwrap();
}

#[test]
fn wait_target_uses_synthetic_host_and_launch_port() {
    let (state, dir) = temp_state();
    let device = wol_wait_device("dev-wol-target", "192.0.2.10", 22);
    save_and_rebuild(&state, &device);
    let target = state
        .wait_target_for_device(&device, None)
        .expect("wait target");
    assert_eq!(target, ("192.0.2.10".to_string(), 22));
    let overridden = state
        .wait_target_for_device(&device, Some("192.0.2.10"))
        .expect("override wait target");
    assert_eq!(overridden.0, "192.0.2.10");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn wait_and_connect_uses_launch_port_when_status_checks_are_off() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind wait listener");
    let port = listener.local_addr().expect("wait addr").port();
    let (state, dir) = temp_state();
    let mut settings = state.settings().unwrap();
    settings.online_status_enabled = false;
    state.save_settings(&settings).unwrap();

    let mut device = wol_wait_device("dev-wol-ready", "127.0.0.1", port);
    device.ip_addresses = vec!["192.0.2.10".to_string(), "127.0.0.1".to_string()];
    save_and_rebuild(&state, &device);

    let query = StatusQuery::from_device(&device, None);
    let statuses = state.status_checker.check_devices(&[query], false).await;
    assert_eq!(statuses.get(&device.id), Some(&OnlineStatus::Unknown));

    let ready = state
        .wait_until_device_reachable(&device.id, None, 1_500, 50)
        .await
        .unwrap();
    assert!(ready);
    let _ = std::fs::remove_dir_all(dir);
}

fn merged_address_device() -> Device {
    let mut device = sample_device("dev-merged", "lab-box", "100.64.0.10", false);
    device.ip_addresses = vec!["100.64.0.10".to_string(), "192.0.2.10".to_string()];
    device.endpoints[0].ssh_alias = Some("lab-box".to_string());
    device.endpoints[0].source = DeviceSource::Tailscale;
    device.endpoints.push(DeviceEndpoint {
        id: "dev-merged-ssh-lan".to_string(),
        device_id: "dev-merged".to_string(),
        protocol: Protocol::Ssh,
        host: Some("192.0.2.10".to_string()),
        port: Some(22),
        username: Some("demo".to_string()),
        rdp_file_path: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
        source: DeviceSource::Mdns,
        source_key: Some("lab-box.local".to_string()),
        is_primary: false,
    });
    device
}

#[test]
fn copy_ssh_and_probe_honor_selected_synthetic_address() {
    let (state, dir) = temp_state();
    let device = merged_address_device();
    save_and_rebuild(&state, &device);

    let default_copy = state
        .copy_ssh_command(&device.id, None)
        .unwrap()
        .expect("default ssh command");
    assert_eq!(default_copy, "ssh demo@lab-box");

    let lan_copy = state
        .copy_ssh_command(&device.id, Some("192.0.2.10"))
        .unwrap()
        .expect("lan ssh command");
    assert_eq!(lan_copy, "ssh demo@192.0.2.10");

    let tailscale_copy = state
        .copy_ssh_command(&device.id, Some("100.64.0.10"))
        .unwrap()
        .expect("tailscale ssh command");
    assert_eq!(tailscale_copy, "ssh demo@100.64.0.10");

    let preferred = state
        .probe_host_for_device(&device, None)
        .expect("preferred probe host");
    assert_eq!(preferred, "100.64.0.10");
    let selected = state
        .probe_host_for_device(&device, Some("192.0.2.10"))
        .expect("selected probe host");
    assert_eq!(selected, "192.0.2.10");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn probe_device_ports_refuses_when_opt_in_probing_is_off() {
    let (state, dir) = temp_state();
    let device = sample_device("dev-probe-off", "lab-box", "192.0.2.10", false);
    save_and_rebuild(&state, &device);

    assert!(!state.settings().unwrap().port_probing_enabled);
    let error = state
        .probe_device_ports(&device.id, Some("192.0.2.10"))
        .await
        .expect_err("probing stays off by default");
    assert!(error.contains("Port probing is off"));
    assert!(!error.contains("No remote ports were detected"));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn probe_host_honors_selected_address_when_port_probing_is_on() {
    let (state, dir) = temp_state();
    let mut settings = state.settings().unwrap();
    settings.port_probing_enabled = true;
    state.save_settings(&settings).unwrap();

    let device = merged_address_device();
    save_and_rebuild(&state, &device);

    assert!(state.settings().unwrap().port_probing_enabled);
    let selected = state
        .probe_host_for_device(&device, Some("192.0.2.10"))
        .expect("selected probe host");
    assert_eq!(selected, "192.0.2.10");
    let preferred = state
        .probe_host_for_device(&device, None)
        .expect("preferred probe host");
    assert_eq!(preferred, "100.64.0.10");
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn probe_device_ports_uses_selected_synthetic_address_when_enabled() {
    let (state, dir) = temp_state();
    let mut settings = state.settings().unwrap();
    settings.port_probing_enabled = true;
    state.save_settings(&settings).unwrap();

    let device = merged_address_device();
    save_and_rebuild(&state, &device);

    let found = state
        .probe_device_ports(&device.id, Some("192.0.2.10"))
        .await
        .expect("enabled Detect Ports still probes the selected host");
    assert!(found.is_empty());
    let _ = std::fs::remove_dir_all(dir);
}

fn rdp_only_device(id: &str, name: &str, host: &str) -> Device {
    let mut device = sample_device(id, name, host, false);
    device.os_hint = Some(OsHint::Windows);
    device.default_protocol = Protocol::Rdp;
    device.mac_address = None;
    device.endpoints[0].id = format!("{id}-rdp");
    device.endpoints[0].protocol = Protocol::Rdp;
    device.endpoints[0].port = Some(3389);
    device.endpoints[0].username = None;
    device
}

#[test]
fn copy_ssh_returns_none_when_machine_has_no_ssh_endpoint() {
    let (state, dir) = temp_state();
    let mut device = rdp_only_device("dev-workstation", "workstation", "100.64.0.10");
    device.ip_addresses = vec!["100.64.0.10".to_string(), "192.0.2.10".to_string()];
    save_and_rebuild(&state, &device);

    assert_eq!(state.copy_ssh_command(&device.id, None).unwrap(), None);
    assert_eq!(
        state
            .copy_ssh_command(&device.id, Some("192.0.2.10"))
            .unwrap(),
        None
    );
    assert_eq!(
        state
            .copy_ssh_command(&device.id, Some("100.64.0.10"))
            .unwrap(),
        None
    );

    let vnc = {
        let mut machine = sample_device("dev-mac-studio", "mac-studio", "192.0.2.25", false);
        machine.os_hint = Some(OsHint::MacOs);
        machine.default_protocol = Protocol::Vnc;
        machine.mac_address = None;
        machine.endpoints[0].id = "dev-mac-studio-vnc".to_string();
        machine.endpoints[0].protocol = Protocol::Vnc;
        machine.endpoints[0].port = Some(5900);
        machine.endpoints[0].username = None;
        machine
    };
    save_and_rebuild(&state, &vnc);
    assert_eq!(state.copy_ssh_command(&vnc.id, None).unwrap(), None);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn copy_ssh_omits_default_port_and_keeps_custom_port() {
    let _guard = ENV_LOCK.lock().unwrap();
    std::env::set_var(DRY_RUN_ENV, "1");
    let (state, dir) = temp_state();
    let mut device = ssh_alias_device("dev-lab-jump");
    save_and_rebuild(&state, &device);

    let alias_copy = state
        .copy_ssh_command(&device.id, None)
        .unwrap()
        .expect("alias ssh command");
    assert_eq!(alias_copy, "ssh alex@lab-jump");

    let host_copy = state
        .copy_ssh_command(&device.id, Some("192.0.2.10"))
        .unwrap()
        .expect("host ssh command");
    assert_eq!(host_copy, "ssh alex@192.0.2.10");

    let alias_plan = state
        .launch_device("dev-lab-jump", Some("ssh"), None)
        .unwrap();
    assert!(plan_mentions_host(&alias_plan, "lab-jump"));
    assert!(!ssh_plan_passes_port(&alias_plan, 22));

    let host_plan = state
        .launch_device("dev-lab-jump", Some("ssh"), Some("192.0.2.10"))
        .unwrap();
    assert!(plan_mentions_host(&host_plan, "192.0.2.10"));
    assert!(!plan_mentions_host(&host_plan, "lab-jump"));
    assert!(!ssh_plan_passes_port(&host_plan, 22));

    device.endpoints[0].port = Some(2222);
    save_and_rebuild(&state, &device);
    let custom_copy = state
        .copy_ssh_command(&device.id, None)
        .unwrap()
        .expect("custom port ssh command");
    assert_eq!(custom_copy, "ssh -p 2222 alex@lab-jump");

    let custom_host_copy = state
        .copy_ssh_command(&device.id, Some("192.0.2.10"))
        .unwrap()
        .expect("custom port host ssh command");
    assert_eq!(custom_host_copy, "ssh -p 2222 alex@192.0.2.10");

    let custom_plan = state
        .launch_device("dev-lab-jump", Some("ssh"), None)
        .unwrap();
    std::env::remove_var(DRY_RUN_ENV);
    assert!(plan_mentions_host(&custom_plan, "lab-jump"));
    assert!(ssh_plan_passes_port(&custom_plan, 2222));
    let _ = std::fs::remove_dir_all(dir);
}

#[tokio::test]
async fn wait_and_connect_times_out_when_synthetic_host_stays_unreachable() {
    let (state, dir) = temp_state();
    let mut settings = state.settings().unwrap();
    settings.online_status_enabled = false;
    state.save_settings(&settings).unwrap();

    let device = wol_wait_device("dev-wol-timeout", "192.0.2.10", 22);
    save_and_rebuild(&state, &device);

    let ready = state
        .wait_until_device_reachable(&device.id, None, 300, 50)
        .await
        .unwrap();
    assert!(!ready);
    let _ = std::fs::remove_dir_all(dir);
}

fn isolated_discovery_settings() -> AppSettings {
    AppSettings {
        tailscale_cli_enabled: false,
        tailscale_api_enabled: false,
        mdns_enabled: false,
        ssh_config_enabled: false,
        online_status_enabled: false,
        rdp_folders: Vec::new(),
        ..AppSettings::default()
    }
}

fn block_on<F: std::future::Future>(future: F) -> F::Output {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime")
        .block_on(future)
}

fn mark_cached_status(state: &AppState, device_id: &str, status: OnlineStatus) {
    let mut devices = state
        .devices
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner());
    let device = devices
        .iter_mut()
        .find(|device| device.id == device_id)
        .expect("cached device");
    device.online_status = status;
}

fn find_cached<'a>(devices: &'a [Device], device_id: &str) -> &'a Device {
    devices
        .iter()
        .find(|device| device.id == device_id)
        .expect("cached device")
}

#[test]
fn discovery_settings_changes_need_inventory_refresh() {
    let previous = isolated_discovery_settings();
    let mut next = previous.clone();
    next.theme = "dark".to_string();
    assert!(!settings_need_inventory_refresh(&previous, &next));

    next = previous.clone();
    next.preferred_route = NetworkRoutePreference::Lan;
    assert!(settings_need_inventory_refresh(&previous, &next));

    next = previous.clone();
    next.rdp_folders = vec!["C:/rdp-profiles".to_string()];
    assert!(settings_need_inventory_refresh(&previous, &next));

    next = previous.clone();
    next.ssh_config_enabled = true;
    assert!(settings_need_inventory_refresh(&previous, &next));

    next = previous.clone();
    next.mdns_enabled = true;
    assert!(settings_need_inventory_refresh(&previous, &next));
}

#[test]
fn saving_rdp_folder_settings_rebuilds_inventory() {
    let (state, dir) = temp_state();
    let rdp_dir = dir.join("rdp-profiles");
    std::fs::create_dir_all(&rdp_dir).unwrap();
    std::fs::write(
        rdp_dir.join("lab-box.rdp"),
        "full address:s:192.0.2.80\r\nusername:s:demo\r\n",
    )
    .unwrap();

    let previous = isolated_discovery_settings();
    state.save_settings(&previous).unwrap();
    state.rebuild_from_storage().unwrap();
    assert!(state.cached_devices().is_empty());

    let mut next = previous.clone();
    next.rdp_folders = vec![rdp_dir.to_string_lossy().into_owned()];
    state.save_settings(&next).unwrap();
    let refreshed = block_on(state.refresh_inventory_after_settings(&previous, &next)).unwrap();
    assert!(refreshed);

    let devices = state.cached_devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].display_name, "192.0.2.80");
    assert!(devices[0]
        .endpoints
        .iter()
        .any(|endpoint| endpoint.host.as_deref() == Some("192.0.2.80")));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn preferred_route_settings_rebuild_reorders_cached_addresses() {
    let (state, dir) = temp_state();
    let previous = isolated_discovery_settings();
    state.save_settings(&previous).unwrap();

    state
        .storage
        .replace_discovery_cache(
            DeviceSource::Tailscale,
            &[DiscoveryRecord {
                source: DeviceSource::Tailscale,
                source_key: "nLAB0001".to_string(),
                hostname: Some("lab-box".to_string()),
                dns_name: Some("lab-box.example.ts.net".to_string()),
                ip_addresses: vec!["100.64.0.20".to_string()],
                os_hint: Some(OsHint::Linux),
                online: true,
                last_seen_at: Some(1),
                services: vec!["ssh".to_string()],
                ports: vec![22],
                tags: Vec::new(),
                username: None,
            }],
        )
        .unwrap();
    state
        .storage
        .replace_discovery_cache(
            DeviceSource::Mdns,
            &[DiscoveryRecord {
                source: DeviceSource::Mdns,
                source_key: "lab-box.local".to_string(),
                hostname: Some("lab-box".to_string()),
                dns_name: Some("lab-box.local".to_string()),
                ip_addresses: vec!["192.0.2.80".to_string()],
                os_hint: Some(OsHint::Linux),
                online: true,
                last_seen_at: Some(1),
                services: vec!["ssh".to_string()],
                ports: vec![22],
                tags: vec!["lan".to_string()],
                username: None,
            }],
        )
        .unwrap();

    let mut next = previous.clone();
    next.preferred_route = NetworkRoutePreference::Lan;
    state.save_settings(&next).unwrap();
    state.rebuild_from_storage().unwrap();
    let devices = state.cached_devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(
        devices[0].ip_addresses.first().map(String::as_str),
        Some("192.0.2.80")
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn pin_and_hide_preserve_live_online_status() {
    let (state, dir) = temp_state();
    state
        .storage
        .upsert_device(&sample_device(
            "dev-lab-box",
            "lab-box",
            "192.0.2.80",
            false,
        ))
        .unwrap();
    state.rebuild_from_storage().unwrap();
    mark_cached_status(&state, "dev-lab-box", OnlineStatus::Online);

    state
        .storage
        .set_device_pinned("dev-lab-box", true)
        .unwrap();
    state.rebuild_from_storage().unwrap();
    let devices = state.cached_devices();
    let pinned = find_cached(&devices, "dev-lab-box");
    assert!(pinned.pinned);
    assert_eq!(pinned.online_status, OnlineStatus::Online);

    state
        .storage
        .set_device_hidden("dev-lab-box", true)
        .unwrap();
    state.rebuild_from_storage().unwrap();
    let devices = state.cached_devices();
    let hidden = find_cached(&devices, "dev-lab-box");
    assert!(hidden.hidden);
    assert_eq!(hidden.online_status, OnlineStatus::Online);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn mdns_updates_refresh_cached_inventory() {
    let (state, dir) = temp_state();
    let mut settings = isolated_discovery_settings();
    settings.mdns_enabled = true;
    state.storage.save_settings(&settings).unwrap();
    assert!(state.cached_devices().is_empty());

    state
        .apply_mdns_records(&[DiscoveryRecord {
            source: DeviceSource::Mdns,
            source_key: "lab-box.local".to_string(),
            hostname: Some("lab-box".to_string()),
            dns_name: Some("lab-box.local".to_string()),
            ip_addresses: vec!["192.0.2.80".to_string()],
            os_hint: Some(OsHint::Linux),
            online: true,
            last_seen_at: Some(1),
            services: vec!["ssh".to_string()],
            ports: vec![22],
            tags: vec!["lan".to_string()],
            username: None,
        }])
        .unwrap();

    let devices = state.cached_devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].display_name, "lab-box");
    assert_eq!(devices[0].online_status, OnlineStatus::Online);
    let _ = std::fs::remove_dir_all(dir);
}

const SYNTHETIC_TAILSCALE_TOKEN: &str = "tskey-api-synthetic-test-token";

fn lab_jump_api_json() -> &'static str {
    r#"{
      "devices": [
        {
          "id": "2001",
          "nodeId": "nLabJump01CNTRL",
          "hostname": "lab-jump",
          "name": "lab-jump.example.ts.net",
          "os": "linux",
          "addresses": ["192.0.2.10"],
          "connectedToControl": true,
          "authorized": true
        }
      ]
    }"#
}

fn inject_lab_jump_api_client(state: &AppState) {
    state.set_tailscale_api_http_client_for_tests(Box::new(MockTailscaleApiClient::with_response(
        HttpResponse {
            status: 200,
            body: lab_jump_api_json().to_string(),
        },
    )));
}

#[test]
fn saving_tailscale_api_token_refreshes_inventory_when_api_is_enabled() {
    let (state, dir) = temp_state();
    inject_lab_jump_api_client(&state);

    let mut settings = isolated_discovery_settings();
    settings.tailscale_api_enabled = true;
    state.save_settings(&settings).unwrap();
    state.rebuild_from_storage().unwrap();
    assert!(state.cached_devices().is_empty());

    state
        .set_tailscale_api_token(SYNTHETIC_TAILSCALE_TOKEN)
        .unwrap();
    let refreshed = block_on(state.refresh_inventory_after_tailscale_token_change()).unwrap();
    assert!(refreshed);

    let devices = state.cached_devices();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].display_name, "lab-jump");
    assert!(devices[0]
        .ip_addresses
        .iter()
        .any(|address| address == "192.0.2.10"));
    let snapshot = serde_json::to_string(&state.snapshot().unwrap()).unwrap();
    assert!(!snapshot.contains(SYNTHETIC_TAILSCALE_TOKEN));
    assert!(state.has_tailscale_api_token().unwrap());
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn clearing_tailscale_api_token_drops_api_only_machines() {
    let (state, dir) = temp_state();
    inject_lab_jump_api_client(&state);

    let mut settings = isolated_discovery_settings();
    settings.tailscale_api_enabled = true;
    state.save_settings(&settings).unwrap();
    state
        .set_tailscale_api_token(SYNTHETIC_TAILSCALE_TOKEN)
        .unwrap();
    block_on(state.refresh_inventory_after_tailscale_token_change()).unwrap();
    assert_eq!(state.cached_devices()[0].display_name, "lab-jump");

    state.clear_tailscale_api_token().unwrap();
    let refreshed = block_on(state.refresh_inventory_after_tailscale_token_change()).unwrap();
    assert!(refreshed);
    assert!(state.cached_devices().is_empty());
    assert!(!state.has_tailscale_api_token().unwrap());
    let snapshot = serde_json::to_string(&state.snapshot().unwrap()).unwrap();
    assert!(!snapshot.contains(SYNTHETIC_TAILSCALE_TOKEN));
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn token_change_skips_discovery_when_tailscale_api_is_disabled() {
    let (state, dir) = temp_state();
    inject_lab_jump_api_client(&state);
    state.save_settings(&isolated_discovery_settings()).unwrap();
    state.rebuild_from_storage().unwrap();

    state
        .set_tailscale_api_token(SYNTHETIC_TAILSCALE_TOKEN)
        .unwrap();
    let refreshed = block_on(state.refresh_inventory_after_tailscale_token_change()).unwrap();
    assert!(!refreshed);
    assert!(state.cached_devices().is_empty());
    let _ = std::fs::remove_dir_all(dir);
}
