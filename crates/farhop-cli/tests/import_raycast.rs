//! Headless import-raycast coverage with synthetic LocalStorage dumps.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use farhop_cli::DATA_DIR_ENV;
use farhop_core::model::{
    Device, DeviceEndpoint, DeviceSource, OnlineStatus, OsHint, Protocol, RecentLaunch,
};
use farhop_core::storage::Storage;
use uuid::Uuid;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!("farhop-cli-import-{}", Uuid::new_v4()));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn run_import(dir: &Path, stdin: &str) -> (i32, String, String) {
    run_import_command(dir, stdin, "import-raycast")
}

fn run_import_command(dir: &Path, stdin: &str, command: &str) -> (i32, String, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_farhop-cli"))
        .arg(command)
        .env(DATA_DIR_ENV, dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("launch farhop-cli");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(stdin.as_bytes())
        .unwrap();
    let output = child.wait_with_output().expect("collect import response");
    (
        output.status.code().unwrap(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

fn sample_device(id: &str, nickname: &str, host: &str) -> Device {
    Device {
        id: id.to_string(),
        nickname: Some(nickname.to_string()),
        display_name: nickname.to_string(),
        os_hint: Some(OsHint::Linux),
        default_protocol: Protocol::Ssh,
        pinned: false,
        hidden: false,
        mac_address: None,
        wol_broadcast: None,
        notes: Some("keep-me".to_string()),
        endpoints: vec![DeviceEndpoint {
            id: format!("{id}-ssh"),
            device_id: id.to_string(),
            protocol: Protocol::Ssh,
            host: Some(host.to_string()),
            port: Some(22),
            username: Some("alex".to_string()),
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

fn device_value(
    protocol: &str,
    pinned: bool,
    host: Option<&str>,
    extra: serde_json::Value,
) -> String {
    let mut value = serde_json::json!({
        "protocol": protocol,
        "pinned": pinned,
    });
    if let Some(host) = host {
        value["host"] = serde_json::Value::String(host.to_string());
    }
    if let Some(object) = extra.as_object() {
        for (key, item) in object {
            value[key] = item.clone();
        }
    }
    value.to_string()
}

#[test]
fn import_raycast_merges_saved_devices_pins_tags_and_recents() {
    let dir = TempDir::new();
    Storage::open(dir.path.join("farhop.db")).unwrap();
    let stdin = serde_json::json!({
        "device:lab-box": device_value(
            "ssh",
            true,
            Some("192.0.2.50"),
            serde_json::json!({"username":"alex","tag":"Homelab","port":22}),
        ),
        "device:office-pc": {
            "protocol": "rdp",
            "pinned": false,
            "host": "192.0.2.60"
        },
        "recent:v2:ssh:192.0.2.50": serde_json::json!({
            "label": "lab-box",
            "protocol": "ssh",
            "target": "192.0.2.50",
            "host": "192.0.2.50",
            "openedAt": 40
        }).to_string(),
        "jump-box": "ssh-config-entry",
        "C:\\Profiles\\nas.rdp": "rdp-folder-entry"
    })
    .to_string();

    let (code, stdout, stderr) = run_import(&dir.path, &stdin);
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(summary["devices_imported"], 2);
    assert_eq!(summary["recents_imported"], 1);
    assert_eq!(summary["ignored_keys"], 2);

    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    let lab = storage.find_device_by_nickname("lab-box").unwrap().unwrap();
    assert!(lab.pinned);
    assert_eq!(lab.tags, vec!["homelab".to_string()]);
    let recents = storage.list_recents(10).unwrap();
    assert_eq!(recents[0].target_key, "ssh:192.0.2.50");
    assert!(recents[0].payload_json.contains("192.0.2.50"));
}

#[test]
fn import_raycast_keeps_match_and_renames_conflicts() {
    let dir = TempDir::new();
    let storage = Storage::open(dir.path.join("farhop.db")).unwrap();
    storage
        .upsert_device(&sample_device("dev-lab", "lab-box", "192.0.2.50"))
        .unwrap();
    storage
        .upsert_device(&sample_device("dev-office", "office-pc", "192.0.2.70"))
        .unwrap();
    let long_nickname = "abcdefghijklmnopqrstuvwxyzabcdefghijklmn";
    storage
        .upsert_device(&sample_device("dev-long", long_nickname, "192.0.2.10"))
        .unwrap();
    drop(storage);

    let mut dump = serde_json::Map::new();
    dump.insert(
        "device:lab-box".to_string(),
        serde_json::Value::String(device_value(
            "ssh",
            true,
            Some("192.0.2.50"),
            serde_json::json!({}),
        )),
    );
    dump.insert(
        "device:office-pc".to_string(),
        serde_json::Value::String(device_value(
            "ssh",
            false,
            Some("192.0.2.99"),
            serde_json::json!({}),
        )),
    );
    dump.insert(
        format!("device:{long_nickname}"),
        serde_json::Value::String(device_value(
            "ssh",
            false,
            Some("192.0.2.88"),
            serde_json::json!({}),
        )),
    );
    let (code, stdout, stderr) =
        run_import(&dir.path, &serde_json::Value::Object(dump).to_string());
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(summary["devices_kept"], 1);
    assert_eq!(summary["devices_renamed"], 2);

    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    let lab = storage.get_device("dev-lab").unwrap().unwrap();
    assert_eq!(lab.notes.as_deref(), Some("keep-me"));
    assert!(!lab.pinned);
    assert!(storage
        .find_device_by_nickname("office-pc-raycast")
        .unwrap()
        .is_some());
    let truncated = format!("{}-raycast", &long_nickname[..32]);
    assert_eq!(truncated.chars().count(), 40);
    assert!(storage
        .find_device_by_nickname(&truncated)
        .unwrap()
        .is_some());
}

#[test]
fn import_raycast_repeated_import_and_newer_recents() {
    let dir = TempDir::new();
    let storage = Storage::open(dir.path.join("farhop.db")).unwrap();
    storage
        .upsert_device(&sample_device("dev-office", "office-pc", "192.0.2.70"))
        .unwrap();
    storage
        .record_recent(&RecentLaunch {
            id: "recent-farhop".to_string(),
            device_id: Some("dev-office".to_string()),
            label: "office-pc".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:192.0.2.70".to_string(),
            payload_json: "{\"host\":\"192.0.2.70\"}".to_string(),
            launched_at: 200,
        })
        .unwrap();
    drop(storage);

    let stdin = serde_json::json!({
        "device:office-pc": device_value("ssh", true, Some("192.0.2.99"), serde_json::json!({})),
        "recent:v2:ssh:192.0.2.70": serde_json::json!({
            "label": "office-pc",
            "protocol": "ssh",
            "target": "192.0.2.70",
            "host": "192.0.2.70",
            "openedAt": 50
        }).to_string(),
        "recent:office-legacy": serde_json::json!({
            "label": "office-pc",
            "protocol": "ssh",
            "target": "192.0.2.99",
            "host": "192.0.2.99",
            "openedAt": 80
        }).to_string()
    })
    .to_string();

    let (code, stdout, stderr) = run_import(&dir.path, &stdin);
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(summary["devices_renamed"], 1);
    assert_eq!(summary["recents_kept"], 1);
    assert_eq!(summary["recents_imported"], 1);

    let (code, stdout, stderr) = run_import(&dir.path, &stdin);
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(summary["devices_imported"], 0);
    assert_eq!(summary["devices_kept"], 1);

    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    assert_eq!(storage.list_devices(true).unwrap().len(), 2);
    let recents = storage.list_recents(10).unwrap();
    let farhop_recent = recents
        .iter()
        .find(|recent| recent.target_key == "ssh:192.0.2.70")
        .unwrap();
    assert_eq!(farhop_recent.id, "recent-farhop");
    assert_eq!(farhop_recent.launched_at, 200);
    let imported_device = storage
        .find_device_by_nickname("office-pc-raycast")
        .unwrap()
        .unwrap();
    let imported_recent = recents
        .iter()
        .find(|recent| recent.target_key == "ssh:192.0.2.99")
        .unwrap();
    assert_eq!(
        imported_recent.device_id.as_deref(),
        Some(imported_device.id.as_str())
    );
}

#[test]
fn import_raycast_replays_legacy_profile_and_ssh_targets() {
    let dir = TempDir::new();
    let dump = serde_json::json!({
        "recent:profile": {
            "label": "Example profile",
            "protocol": "rdp",
            "target": "/example/profiles/lab.rdp",
            "openedAt": 0
        },
        "recent:ssh": {
            "label": "Example SSH",
            "protocol": "ssh",
            "target": "alex@192.0.2.30:2222",
            "openedAt": 100
        }
    });
    let (code, _, stderr) = run_import(&dir.path, &dump.to_string());
    assert_eq!(code, 0, "{stderr}");
    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    let recents = storage.list_recents(10).unwrap();
    let ssh: farhop_core::recents::RecentPayload =
        serde_json::from_str(&recents[0].payload_json).unwrap();
    assert_eq!(ssh.host.as_deref(), Some("192.0.2.30"));
    assert_eq!(ssh.username.as_deref(), Some("alex"));
    assert_eq!(ssh.port, Some(2222));
    let rdp: farhop_core::recents::RecentPayload =
        serde_json::from_str(&recents[1].payload_json).unwrap();
    assert_eq!(
        rdp.rdp_file_path.as_deref(),
        Some("/example/profiles/lab.rdp")
    );
    assert!(rdp.host.is_none());
    let (code, stdout, stderr) = run_import(&dir.path, &dump.to_string());
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(summary["recents_kept"], 2);
}

#[test]
fn import_raycast_atomic_failure_and_required_formats() {
    let dir = TempDir::new();
    let storage = Storage::open(dir.path.join("farhop.db")).unwrap();
    storage
        .upsert_device(&sample_device("dev-lab", "lab-box", "192.0.2.50"))
        .unwrap();
    drop(storage);

    let secret = "https://console.example.test/?password=placeholder";
    let stdin = serde_json::json!({
        "device:media-box": device_value("vnc", false, Some("192.0.2.80"), serde_json::json!({})),
        "device:console": device_value(
            "url",
            false,
            None,
            serde_json::json!({"customUrl": secret}),
        )
    })
    .to_string();
    let (code, stdout, stderr) = run_import(&dir.path, &stdin);
    assert_eq!(code, 1);
    assert!(stdout.is_empty());
    assert!(stderr.contains("embedded credentials"));
    assert!(!stderr.contains("placeholder"));
    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    assert_eq!(storage.list_devices(true).unwrap().len(), 1);

    let empty = TempDir::new();
    let (code, stdout, stderr) = run_import(&empty.path, "[]");
    assert_eq!(code, 1);
    assert!(stdout.is_empty());
    assert!(stderr.contains("LocalStorage object"));
    assert!(!empty.path.join("farhop.db").exists());

    let (code, _, stderr) = run_import(
        &empty.path,
        r#"{"device:lab-box":"{\"protocol\":\"ssh\",\"host\":\"192.0.2.50\"}"}"#,
    );
    assert_eq!(code, 1);
    assert!(stderr.contains("device:lab-box"));
    assert!(!stderr.contains("192.0.2.50"));
    assert!(!empty.path.join("farhop.db").exists());
}

#[test]
fn import_raycast_maps_supported_protocols() {
    let dir = TempDir::new();
    Storage::open(dir.path.join("farhop.db")).unwrap();
    let stdin = serde_json::json!({
        "device:rdp-box": device_value("rdp", false, Some("192.0.2.10"), serde_json::json!({})),
        "device:ssh-box": device_value("ssh", false, Some("lab_jump"), serde_json::json!({})),
        "device:vnc-box": device_value("vnc", false, Some("192.0.2.25"), serde_json::json!({})),
        "device:desk-box": device_value("rustdesk", false, None, serde_json::json!({"rustdeskId":"123456789"})),
        "device:any-box": device_value("anydesk", false, None, serde_json::json!({"anydeskId":"987654321"})),
        "device:url-box": device_value("url", false, None, serde_json::json!({"customUrl":"https://console.example.test/"}))
    })
    .to_string();
    let (code, stdout, stderr) = run_import(&dir.path, &stdin);
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
    assert_eq!(summary["devices_imported"], 6);
    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    let ssh = storage.find_device_by_nickname("ssh-box").unwrap().unwrap();
    assert_eq!(ssh.endpoints[0].ssh_alias.as_deref(), Some("lab_jump"));
}

#[test]
fn tolerant_import_keeps_usable_entries_and_distinct_destinations() {
    let dir = TempDir::new();
    let mut dump = serde_json::json!({
        "device:usable": {
            "protocol": "ssh", "pinned": false, "host": "test.example",
            "customUrl": "https://test.example/?token=fixture"
        },
        "device:incompatible": {
            "protocol": "url", "pinned": false, "customUrl": "https://test.example/?token=fixture"
        },
        "recent:v2:url:fixture": {
            "protocol": "url", "label": "Old URL", "target": "https://test.example/?token=fixture",
            "openedAt": 5
        }
    });
    for port in [5901, 5902] {
        dump[format!("recent:v2:vnc:{port}")] = serde_json::json!({
            "protocol": "vnc", "label": "Lab", "target": format!("test.example:{port}"),
            "host": "test.example", "port": port, "openedAt": port
        });
    }

    let (code, stdout, stderr) =
        run_import_command(&dir.path, &dump.to_string(), "import-raycast-tolerant");
    assert_eq!(code, 0, "{stderr}");
    let summary: serde_json::Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(summary["devices_imported"], 1);
    assert_eq!(summary["recents_imported"], 2);
    assert_eq!(summary["skipped_devices"], 1);
    assert_eq!(summary["skipped_recents"], 1);
    assert_eq!(summary["stripped_alternate_urls"], 1);

    let storage = Storage::open_read_only(dir.path.join("farhop.db")).unwrap();
    let devices = storage.list_devices(true).unwrap();
    assert_eq!(devices.len(), 1);
    assert!(devices[0].endpoints[0].custom_url.is_none());
    let mut keys: Vec<_> = storage
        .list_recents(10)
        .unwrap()
        .into_iter()
        .map(|r| r.target_key)
        .collect();
    keys.sort();
    assert_eq!(keys, ["vnc:test.example:5901", "vnc:test.example:5902"]);
}
