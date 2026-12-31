//! Headless desktop-shell tests that do not need a live display server.

use std::path::PathBuf;
use std::sync::Mutex;

use farhop_core::launcher::LaunchPlan;
use farhop_core::model::{
    Device, DeviceEndpoint, DeviceSource, OnlineStatus, OsHint, Protocol, RecentLaunch,
};
use farhop_core::secrets::MemorySecretStore;
use farhop_core::status::StatusQuery;
use uuid::Uuid;

use crate::smoke::{smoke_test_enabled, SMOKE_TEST_ENV};
use crate::state::{resolve_data_dir, AppState, DATA_DIR_ENV, DRY_RUN_ENV};
use crate::tray::build_tray_menu_model;

static ENV_LOCK: Mutex<()> = Mutex::new(());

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
    }
}

#[test]
fn smoke_test_flag_is_detected() {
    let _guard = ENV_LOCK.lock().unwrap();
    std::env::set_var(SMOKE_TEST_ENV, "1");
    let enabled = smoke_test_enabled();
    std::env::remove_var(SMOKE_TEST_ENV);
    assert!(enabled);
}

#[test]
fn data_dir_override_is_used_when_set() {
    let _guard = ENV_LOCK.lock().unwrap();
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
    assert!(!snapshot.has_tailscale_api_token);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn dry_run_launch_records_recent_without_requiring_a_client() {
    let _guard = ENV_LOCK.lock().unwrap();
    std::env::set_var(DRY_RUN_ENV, "1");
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
    std::env::remove_var(DRY_RUN_ENV);
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].label, "homelab-vm");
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
