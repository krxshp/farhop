use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use farhop_core::reconciler::reconcile_devices;
use farhop_core::storage::{ImportMode, Storage, StorageError};
use farhop_core::{
    AppSettings, Device, DeviceEndpoint, DeviceSource, DiscoveryRecord, NetworkRoutePreference,
    OnlineStatus, OsHint, Protocol, RecentLaunch,
};
use rusqlite::Connection;

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

struct TempDb {
    path: PathBuf,
}

impl TempDb {
    fn new() -> Self {
        let n = TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("farhop-storage-test-{}-{n}.db", std::process::id()));
        remove_db_files(&path);
        Self { path }
    }
}

impl Drop for TempDb {
    fn drop(&mut self) {
        remove_db_files(&self.path);
    }
}

fn remove_db_files(path: &Path) {
    let _ = std::fs::remove_file(path);
    let _ = std::fs::remove_file(path.with_extension("db-wal"));
    let _ = std::fs::remove_file(path.with_extension("db-shm"));
    let wal = PathBuf::from(format!("{}-wal", path.display()));
    let shm = PathBuf::from(format!("{}-shm", path.display()));
    let _ = std::fs::remove_file(wal);
    let _ = std::fs::remove_file(shm);
}

fn sample_endpoint(id: &str, device_id: &str, protocol: Protocol, host: &str) -> DeviceEndpoint {
    DeviceEndpoint {
        id: id.to_string(),
        device_id: device_id.to_string(),
        protocol,
        host: Some(host.to_string()),
        port: Some(if protocol == Protocol::Rdp { 3389 } else { 22 }),
        username: Some("alex".to_string()),
        rdp_file_path: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: if protocol == Protocol::Ssh {
            Some("lab-box".to_string())
        } else {
            None
        },
        source: DeviceSource::Manual,
        source_key: Some(format!("{id}-source")),
        is_primary: protocol == Protocol::Ssh,
    }
}

fn sample_device(id: &str, nickname: Option<&str>, display_name: &str) -> Device {
    Device {
        id: id.to_string(),
        nickname: nickname.map(str::to_string),
        display_name: display_name.to_string(),
        os_hint: Some(OsHint::Linux),
        default_protocol: Protocol::Ssh,
        pinned: false,
        hidden: false,
        mac_address: Some("02:00:00:00:00:01".to_string()),
        wol_broadcast: Some("255.255.255.255".to_string()),
        notes: Some("Synthetic fixture".to_string()),
        endpoints: vec![sample_endpoint(
            &format!("{id}-ssh"),
            id,
            Protocol::Ssh,
            "workstation.example.ts.net",
        )],
        tags: vec!["homelab".to_string()],
        online_status: OnlineStatus::Online,
        ip_addresses: vec!["100.64.0.10".to_string(), "192.0.2.10".to_string()],
        created_at: 1_704_067_200_000,
        updated_at: 1_704_067_200_000,
        saved: false,
    }
}

fn persisted(device: &Device) -> Device {
    let mut copy = device.clone();
    copy.nickname = copy
        .nickname
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_lowercase);
    copy.tags = {
        let mut tags: Vec<String> = copy
            .tags
            .iter()
            .map(|tag| tag.trim().to_lowercase())
            .collect();
        tags.sort();
        tags.dedup();
        tags
    };
    copy.display_name = copy.display_name.trim().to_string();
    copy.online_status = OnlineStatus::Unknown;
    copy.ip_addresses.clear();
    copy.saved = true;
    copy
}

fn sample_recent(id: &str, protocol: Protocol, target_key: &str, launched_at: i64) -> RecentLaunch {
    RecentLaunch {
        id: id.to_string(),
        device_id: Some("dev-lab".to_string()),
        label: "Lab Workstation".to_string(),
        protocol,
        target_key: target_key.to_string(),
        payload_json: "{\"alias\":\"lab-box\"}".to_string(),
        launched_at,
    }
}

fn sample_discovery(source: DeviceSource, source_key: &str, hostname: &str) -> DiscoveryRecord {
    DiscoveryRecord {
        source,
        source_key: source_key.to_string(),
        hostname: Some(hostname.to_string()),
        dns_name: Some(format!("{hostname}.local")),
        ip_addresses: vec!["192.0.2.20".to_string()],
        os_hint: Some(OsHint::Linux),
        online: true,
        last_seen_at: Some(1_704_067_200_000),
        services: vec!["_ssh._tcp.local.".to_string()],
        ports: vec![22],
        tags: vec!["lan".to_string()],
        username: None,
    }
}

#[test]
fn memory_and_file_databases_open_and_migrate() {
    let memory = Storage::open_in_memory().expect("open memory db");
    assert!(memory.list_devices(true).unwrap().is_empty());
    assert_eq!(memory.get_settings().unwrap(), AppSettings::default());

    let temp = TempDb::new();
    {
        let storage = Storage::open(&temp.path).expect("open file db");
        storage
            .upsert_device(&sample_device(
                "dev-lab",
                Some("lab-box"),
                "Lab Workstation",
            ))
            .unwrap();
    }

    let conn = Connection::open(&temp.path).expect("reopen for pragma");
    let journal: String = conn
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(journal.to_lowercase(), "wal");
    let version: i32 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 3);
    drop(conn);

    let reopened = Storage::open(&temp.path).expect("reopen migrated db");
    let loaded = reopened
        .get_device("dev-lab")
        .unwrap()
        .expect("device survived reopen");
    assert_eq!(loaded.nickname.as_deref(), Some("lab-box"));
    let version_again: i32 = Connection::open(&temp.path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version_again, 3);
}

#[test]
fn device_round_trip_covers_endpoints_tags_and_nickname_lookup() {
    let storage = Storage::open_in_memory().unwrap();
    let mut device = sample_device("dev-lab", Some(" Lab-Box "), "Lab Workstation");
    device.endpoints.push(sample_endpoint(
        "dev-lab-rdp",
        "dev-lab",
        Protocol::Rdp,
        "192.0.2.10",
    ));
    device.tags = vec![
        "Homelab".to_string(),
        "gpu".to_string(),
        "homelab".to_string(),
    ];
    storage.upsert_device(&device).unwrap();

    let loaded = storage.get_device("dev-lab").unwrap().unwrap();
    assert_eq!(loaded, persisted(&device));
    assert!(loaded.saved);
    assert_eq!(loaded.endpoints.len(), 2);
    assert_eq!(loaded.tags, vec!["gpu".to_string(), "homelab".to_string()]);

    let by_nickname = storage
        .find_device_by_nickname("LAB-BOX")
        .unwrap()
        .expect("nickname lookup");
    assert_eq!(by_nickname.id, "dev-lab");
    assert!(storage.list_tags().unwrap().contains(&"gpu".to_string()));
}

#[test]
fn nickname_uniqueness_is_enforced_after_normalization() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .upsert_device(&sample_device("dev-a", Some("lab-box"), "Alpha"))
        .unwrap();
    let err = storage
        .upsert_device(&sample_device("dev-b", Some("LAB-BOX"), "Beta"))
        .unwrap_err();
    match err {
        StorageError::DuplicateNickname(name) => assert_eq!(name, "lab-box"),
        other => panic!("expected duplicate nickname, got {other}"),
    }

    let too_long = "a".repeat(41);
    let err = storage
        .upsert_device(&sample_device("dev-c", Some(&too_long), "Gamma"))
        .unwrap_err();
    match err {
        StorageError::InvalidNickname(_) => {}
        other => panic!("expected invalid nickname, got {other}"),
    }
}

#[test]
fn list_devices_sorts_pinned_then_name_and_can_hide() {
    let storage = Storage::open_in_memory().unwrap();
    let mut zeta = sample_device("dev-z", Some("zeta"), "Zeta Node");
    zeta.pinned = true;
    let alpha = sample_device("dev-a", None, "Alpha Node");
    let mut hidden = sample_device("dev-h", Some("hidden-box"), "Hidden Node");
    hidden.hidden = true;
    storage.upsert_device(&zeta).unwrap();
    storage.upsert_device(&alpha).unwrap();
    storage.upsert_device(&hidden).unwrap();

    let visible = storage.list_devices(false).unwrap();
    let visible_ids: Vec<_> = visible.iter().map(|device| device.id.as_str()).collect();
    assert_eq!(visible_ids, vec!["dev-z", "dev-a"]);

    let all = storage.list_devices(true).unwrap();
    let all_ids: Vec<_> = all.iter().map(|device| device.id.as_str()).collect();
    assert_eq!(all_ids, vec!["dev-z", "dev-a", "dev-h"]);

    assert!(storage.set_device_pinned("dev-a", true).unwrap());
    assert!(storage.set_device_hidden("dev-a", true).unwrap());
    assert!(!storage.set_device_pinned("missing", true).unwrap());
    let pinned_hidden = storage.get_device("dev-a").unwrap().unwrap();
    assert!(pinned_hidden.pinned);
    assert!(pinned_hidden.hidden);
}

#[test]
fn delete_device_cascades_endpoints_and_tags() {
    let storage = Storage::open_in_memory().unwrap();
    let mut device = sample_device("dev-lab", Some("lab-box"), "Lab Workstation");
    device.endpoints.push(sample_endpoint(
        "dev-lab-rdp",
        "dev-lab",
        Protocol::Rdp,
        "192.0.2.10",
    ));
    storage.upsert_device(&device).unwrap();
    assert!(storage.delete_device("dev-lab").unwrap());
    assert!(storage.get_device("dev-lab").unwrap().is_none());
    assert!(storage.list_tags().unwrap().is_empty());
    assert!(!storage.delete_device("dev-lab").unwrap());

    let temp = TempDb::new();
    let storage = Storage::open(&temp.path).unwrap();
    storage.upsert_device(&device).unwrap();
    assert!(storage.delete_device("dev-lab").unwrap());
    drop(storage);

    let conn = Connection::open(&temp.path).unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    let endpoints: i64 = conn
        .query_row("SELECT COUNT(*) FROM device_endpoints", [], |row| {
            row.get(0)
        })
        .unwrap();
    let links: i64 = conn
        .query_row("SELECT COUNT(*) FROM device_tags", [], |row| row.get(0))
        .unwrap();
    assert_eq!(endpoints, 0);
    assert_eq!(links, 0);
}

#[test]
fn recents_deduplicate_and_prune_to_latest_fifty() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .upsert_device(&sample_device(
            "dev-lab",
            Some("lab-box"),
            "Lab Workstation",
        ))
        .unwrap();

    storage
        .record_recent(&sample_recent("recent-1", Protocol::Ssh, "ssh:lab-box", 10))
        .unwrap();
    storage
        .record_recent(&sample_recent("recent-2", Protocol::Ssh, "ssh:lab-box", 20))
        .unwrap();
    let recents = storage.list_recents(10).unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].id, "recent-2");
    assert_eq!(recents[0].launched_at, 20);

    for index in 0..55 {
        let recent = RecentLaunch {
            id: format!("recent-bulk-{index}"),
            device_id: Some("dev-lab".to_string()),
            label: format!("Target {index}"),
            protocol: Protocol::Rdp,
            target_key: format!("rdp:192.0.2.{index}"),
            payload_json: "{}".to_string(),
            launched_at: 1_000 + index,
        };
        storage.record_recent(&recent).unwrap();
    }

    let stored = storage.list_recents(100).unwrap();
    assert_eq!(stored.len(), 50);
    assert_eq!(stored[0].target_key, "rdp:192.0.2.54");
    assert!(storage
        .list_recents(50)
        .unwrap()
        .iter()
        .all(|recent| recent.target_key != "ssh:lab-box"));

    assert!(storage.remove_recent(&stored[0].id).unwrap());
    assert_eq!(storage.list_recents(100).unwrap().len(), 49);
    storage.clear_recents().unwrap();
    assert!(storage.list_recents(10).unwrap().is_empty());
}

#[test]
fn recents_keep_discovered_device_ids_absent_from_saved_devices() {
    let storage = Storage::open_in_memory().unwrap();
    let recent = RecentLaunch {
        id: "recent-discovered".to_string(),
        device_id: Some("discovered:tailscale:node-lab".to_string()),
        label: "lab-node".to_string(),
        protocol: Protocol::Ssh,
        target_key: "ssh:lab-node.example.ts.net".to_string(),
        payload_json:
            "{\"host\":\"lab-node.example.ts.net\",\"query\":\"lab-node.example.ts.net\"}"
                .to_string(),
        launched_at: 42,
    };
    storage.record_recent(&recent).unwrap();
    let stored = storage.list_recents(10).unwrap();
    assert_eq!(stored.len(), 1);
    assert_eq!(
        stored[0].device_id.as_deref(),
        Some("discovered:tailscale:node-lab")
    );
    assert_eq!(stored[0].target_key, "ssh:lab-node.example.ts.net");
}

#[test]
fn recents_drop_blank_device_ids_only() {
    let storage = Storage::open_in_memory().unwrap();
    let recent = RecentLaunch {
        id: "recent-blank".to_string(),
        device_id: Some("   ".to_string()),
        label: "192.0.2.10".to_string(),
        protocol: Protocol::Rdp,
        target_key: "rdp:192.0.2.10".to_string(),
        payload_json: "{}".to_string(),
        launched_at: 7,
    };
    storage.record_recent(&recent).unwrap();
    let stored = storage.list_recents(1).unwrap();
    assert_eq!(stored[0].device_id, None);
}

#[test]
fn discovery_cache_replaces_one_source_at_a_time() {
    let storage = Storage::open_in_memory().unwrap();
    storage
        .replace_discovery_cache(
            DeviceSource::Mdns,
            &[
                sample_discovery(DeviceSource::Mdns, "workstation.local", "workstation"),
                sample_discovery(DeviceSource::Mdns, "nas.local", "nas"),
            ],
        )
        .unwrap();
    storage
        .replace_discovery_cache(
            DeviceSource::Tailscale,
            &[sample_discovery(
                DeviceSource::Tailscale,
                "node-example-1",
                "lab-box",
            )],
        )
        .unwrap();

    assert_eq!(
        storage
            .list_discovery_cache(Some(DeviceSource::Mdns))
            .unwrap()
            .len(),
        2
    );
    assert_eq!(storage.list_discovery_cache(None).unwrap().len(), 3);

    storage
        .replace_discovery_cache(
            DeviceSource::Mdns,
            &[sample_discovery(
                DeviceSource::Mdns,
                "printer.local",
                "printer",
            )],
        )
        .unwrap();
    let mdns = storage
        .list_discovery_cache(Some(DeviceSource::Mdns))
        .unwrap();
    assert_eq!(mdns.len(), 1);
    assert_eq!(mdns[0].source_key, "printer.local");
    assert_eq!(
        storage
            .list_discovery_cache(Some(DeviceSource::Tailscale))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn settings_round_trip_and_default_when_unset() {
    let storage = Storage::open_in_memory().unwrap();
    assert_eq!(storage.get_settings().unwrap(), AppSettings::default());

    let mut settings = AppSettings {
        theme: "dark".to_string(),
        preferred_route: NetworkRoutePreference::Tailscale,
        port_probing_enabled: true,
        ..AppSettings::default()
    };
    settings.preferred_apps.ssh = Some("Windows Terminal".to_string());
    storage.save_settings(&settings).unwrap();
    assert_eq!(storage.get_settings().unwrap(), settings);
}

#[test]
fn json_backup_exports_devices_and_settings_without_transients() {
    let storage = Storage::open_in_memory().unwrap();
    let device = sample_device("dev-lab", Some("lab-box"), "Lab Workstation");
    storage.upsert_device(&device).unwrap();
    storage
        .record_recent(&sample_recent("recent-1", Protocol::Ssh, "ssh:lab-box", 10))
        .unwrap();
    storage
        .replace_discovery_cache(
            DeviceSource::Mdns,
            &[sample_discovery(
                DeviceSource::Mdns,
                "workstation.local",
                "workstation",
            )],
        )
        .unwrap();
    let settings = AppSettings {
        theme: "light".to_string(),
        ..AppSettings::default()
    };
    storage.save_settings(&settings).unwrap();

    let json = storage.export_backup_json().unwrap();
    assert!(json.contains("\"version\": 1"));
    assert!(json.contains("lab-box"));
    assert!(json.contains("\"theme\": \"light\""));
    assert!(!json.contains("recent-1"));
    assert!(!json.contains("ssh:lab-box"));
    assert!(!json.contains("workstation.local"));
    assert!(!json.to_lowercase().contains("password"));
    assert!(!json.to_lowercase().contains("credential"));
    assert!(!json.to_lowercase().contains("token"));
}

#[test]
fn json_import_merge_and_replace_round_trip() {
    let source = Storage::open_in_memory().unwrap();
    let mut first = sample_device("dev-lab", Some("lab-box"), "Lab Workstation");
    first.pinned = true;
    source.upsert_device(&first).unwrap();
    let settings = AppSettings {
        theme: "dark".to_string(),
        ..AppSettings::default()
    };
    source.save_settings(&settings).unwrap();
    let backup = source.export_backup_json().unwrap();

    let merge_target = Storage::open_in_memory().unwrap();
    merge_target
        .upsert_device(&sample_device("dev-nas", Some("nas-01"), "NAS"))
        .unwrap();
    merge_target
        .import_backup_json(&backup, ImportMode::Merge)
        .unwrap();
    assert!(merge_target.get_device("dev-nas").unwrap().is_some());
    let merged = merge_target.get_device("dev-lab").unwrap().unwrap();
    assert!(merged.pinned);
    assert_eq!(merge_target.get_settings().unwrap().theme, "dark");

    let replace_target = Storage::open_in_memory().unwrap();
    replace_target
        .upsert_device(&sample_device("dev-nas", Some("nas-01"), "NAS"))
        .unwrap();
    replace_target
        .import_backup_json(&backup, ImportMode::Replace)
        .unwrap();
    assert!(replace_target.get_device("dev-nas").unwrap().is_none());
    assert!(replace_target.get_device("dev-lab").unwrap().is_some());
    assert_eq!(replace_target.list_devices(true).unwrap().len(), 1);
}

#[test]
fn json_import_rejects_corrupt_and_unsupported_payloads() {
    let storage = Storage::open_in_memory().unwrap();
    match storage.import_backup_json("{not-json", ImportMode::Merge) {
        Err(StorageError::CorruptBackup(_)) => {}
        other => panic!("expected corrupt backup, got {other:?}"),
    }
    match storage.import_backup_json(
        r#"{"exported_at":1,"devices":[],"settings":{}}"#,
        ImportMode::Merge,
    ) {
        Err(StorageError::CorruptBackup(_)) => {}
        other => panic!("expected missing version error, got {other:?}"),
    }
    match storage.import_backup_json(
        r#"{"version":99,"exported_at":1,"devices":[],"settings":{}}"#,
        ImportMode::Replace,
    ) {
        Err(StorageError::UnsupportedBackupVersion(99)) => {}
        other => panic!("expected unsupported version, got {other:?}"),
    }
}

#[test]
fn file_backed_round_trip_survives_reopen() {
    let temp = TempDb::new();
    {
        let storage = Storage::open(&temp.path).unwrap();
        storage
            .upsert_device(&sample_device(
                "dev-lab",
                Some("lab-box"),
                "Lab Workstation",
            ))
            .unwrap();
        let settings = AppSettings {
            theme: "dark".to_string(),
            ..AppSettings::default()
        };
        storage.save_settings(&settings).unwrap();
    }
    let storage = Storage::open(&temp.path).unwrap();
    assert_eq!(
        storage.get_device("dev-lab").unwrap().unwrap().display_name,
        "Lab Workstation"
    );
    assert_eq!(storage.get_settings().unwrap().theme, "dark");
}

#[test]
fn discovery_cache_round_trips_usernames() {
    let storage = Storage::open_in_memory().unwrap();
    let mut ssh = sample_discovery(DeviceSource::SshConfig, "lab-jump", "192.0.2.15");
    ssh.username = Some("alex".to_string());
    ssh.dns_name = None;
    ssh.services = vec!["ssh".to_string()];
    ssh.ports = vec![2222];
    let mut rdp = sample_discovery(DeviceSource::RdpFile, "C:/rdp/office.rdp", "192.0.2.64");
    rdp.username = Some("lab-jump".to_string());
    rdp.dns_name = None;
    rdp.services = vec!["rdp".to_string()];
    rdp.ports = vec![3389];

    storage
        .replace_discovery_cache(DeviceSource::SshConfig, &[ssh.clone()])
        .unwrap();
    storage
        .replace_discovery_cache(DeviceSource::RdpFile, &[rdp.clone()])
        .unwrap();

    let cached_ssh = storage
        .list_discovery_cache(Some(DeviceSource::SshConfig))
        .unwrap();
    let cached_rdp = storage
        .list_discovery_cache(Some(DeviceSource::RdpFile))
        .unwrap();
    assert_eq!(cached_ssh, vec![ssh]);
    assert_eq!(cached_rdp, vec![rdp]);
}

#[test]
fn schema_v2_migrates_discovery_username_column() {
    let temp = TempDb::new();
    {
        let conn = Connection::open(&temp.path).unwrap();
        conn.execute_batch(
            "CREATE TABLE discovery_cache (
                source TEXT NOT NULL,
                source_key TEXT NOT NULL,
                device_id TEXT,
                hostname TEXT,
                dns_name TEXT,
                ips_json TEXT NOT NULL,
                os_hint TEXT,
                online INTEGER NOT NULL DEFAULT 0,
                last_seen_at INTEGER,
                services_json TEXT NOT NULL,
                ports_json TEXT NOT NULL DEFAULT '[]',
                tags_json TEXT NOT NULL DEFAULT '[]',
                PRIMARY KEY (source, source_key)
            );
            INSERT INTO discovery_cache (
                source, source_key, hostname, ips_json, services_json, ports_json, tags_json
            ) VALUES (
                'ssh_config', 'lab-jump', '192.0.2.15', '[]', '[\"ssh\"]', '[2222]', '[]'
            );
            ",
        )
        .unwrap();
        conn.pragma_update(None, "user_version", 2).unwrap();
    }

    let storage = Storage::open(&temp.path).unwrap();
    let version: i32 = Connection::open(&temp.path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 3);

    let cached = storage
        .list_discovery_cache(Some(DeviceSource::SshConfig))
        .unwrap();
    assert_eq!(cached.len(), 1);
    assert_eq!(cached[0].source_key, "lab-jump");
    assert_eq!(cached[0].username, None);

    let mut updated = cached[0].clone();
    updated.username = Some("alex".to_string());
    storage
        .replace_discovery_cache(DeviceSource::SshConfig, &[updated])
        .unwrap();
    assert_eq!(
        storage
            .list_discovery_cache(Some(DeviceSource::SshConfig))
            .unwrap()[0]
            .username
            .as_deref(),
        Some("alex")
    );
}

#[test]
fn save_as_device_keeps_discovered_usernames() {
    let storage = Storage::open_in_memory().unwrap();
    let mut ssh = sample_discovery(DeviceSource::SshConfig, "lab-jump", "192.0.2.15");
    ssh.username = Some("alex".to_string());
    ssh.dns_name = None;
    ssh.ip_addresses = vec!["192.0.2.15".to_string()];
    ssh.services = vec!["ssh".to_string()];
    ssh.ports = vec![2222];
    let mut rdp = sample_discovery(DeviceSource::RdpFile, "office.rdp", "192.0.2.64");
    rdp.username = Some("lab-jump".to_string());
    rdp.dns_name = None;
    rdp.ip_addresses = vec!["192.0.2.64".to_string()];
    rdp.services = vec!["rdp".to_string()];
    rdp.ports = vec![3389];

    storage
        .replace_discovery_cache(DeviceSource::SshConfig, std::slice::from_ref(&ssh))
        .unwrap();
    storage
        .replace_discovery_cache(DeviceSource::RdpFile, std::slice::from_ref(&rdp))
        .unwrap();

    let cached = storage.list_discovery_cache(None).unwrap();
    let devices = reconcile_devices(&[], &cached, &[], NetworkRoutePreference::Auto);
    assert_eq!(devices.len(), 2);
    for device in &devices {
        storage.upsert_device(device).unwrap();
    }

    let saved_ssh = storage
        .get_device("discovered:ssh_config:lab-jump")
        .unwrap()
        .expect("saved ssh device");
    let ssh_endpoint = saved_ssh
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Ssh)
        .expect("saved ssh endpoint");
    assert_eq!(ssh_endpoint.username.as_deref(), Some("alex"));
    let saved_rdp = storage
        .get_device("discovered:rdp_file:office.rdp")
        .unwrap()
        .expect("saved rdp device");
    let rdp_endpoint = saved_rdp
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Rdp)
        .expect("saved rdp endpoint");
    assert_eq!(rdp_endpoint.username.as_deref(), Some("lab-jump"));
}

#[test]
fn open_read_only_reads_existing_inventory_without_creating_a_database() {
    let temp = TempDb::new();
    let missing = Storage::open_read_only(&temp.path);
    assert!(missing.is_err());
    assert!(!temp.path.exists());

    {
        let storage = Storage::open(&temp.path).expect("create db");
        storage
            .upsert_device(&sample_device("dev-lab", Some("lab-box"), "Lab Box"))
            .unwrap();
        storage
            .record_recent(&sample_recent("recent-1", Protocol::Ssh, "ssh:lab-box", 10))
            .unwrap();
    }

    let storage = Storage::open_read_only(&temp.path).expect("read-only db");
    let devices = storage.list_devices(true).unwrap();
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].display_name, "Lab Box");
    let recents = storage.list_recents(10).unwrap();
    assert_eq!(recents.len(), 1);
    assert_eq!(recents[0].target_key, "ssh:lab-box");
    assert!(storage
        .upsert_device(&sample_device("dev-other", Some("other"), "Other"))
        .is_err());
}

#[test]
fn merge_saved_inventory_is_atomic_and_keeps_newer_recents() {
    let storage = Storage::open_in_memory().expect("memory db");
    storage
        .upsert_device(&sample_device("dev-lab", Some("lab-box"), "Lab Box"))
        .unwrap();
    storage
        .record_recent(&sample_recent(
            "recent-new",
            Protocol::Ssh,
            "ssh:lab-box",
            200,
        ))
        .unwrap();

    let older = sample_recent("recent-old", Protocol::Ssh, "ssh:lab-box", 50);
    let kept = storage
        .merge_saved_inventory(&[], &[older])
        .expect("merge older recent");
    assert_eq!(kept.recents_written, 0);
    assert_eq!(kept.recents_kept, 1);
    let recents = storage.list_recents(10).unwrap();
    assert_eq!(recents[0].id, "recent-new");
    assert_eq!(recents[0].launched_at, 200);

    let duplicate = sample_device("dev-dup", Some("lab-box"), "Duplicate");
    let failed = storage.merge_saved_inventory(
        &[
            sample_device("dev-office", Some("office-pc"), "Office"),
            duplicate,
        ],
        &[sample_recent(
            "recent-rdp",
            Protocol::Rdp,
            "rdp:192.0.2.10",
            300,
        )],
    );
    assert!(failed.is_err());
    assert!(storage.get_device("dev-office").unwrap().is_none());
    assert!(storage
        .list_recents(10)
        .unwrap()
        .iter()
        .all(|recent| recent.target_key != "rdp:192.0.2.10"));
}
