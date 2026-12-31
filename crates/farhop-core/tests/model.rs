use farhop_core::{
    core_version, AppSettings, Device, DeviceEndpoint, DeviceSource, DiscoveryRecord,
    NetworkRoutePreference, OnlineStatus, OsHint, Protocol, ProviderStatus, RecentLaunch,
    RustDeskUriStyle,
};

#[test]
fn core_version_is_present() {
    assert!(!core_version().is_empty());
    assert_eq!(core_version(), "0.1.0");
}

fn round_trip<T>(value: &T)
where
    T: serde::Serialize + serde::de::DeserializeOwned + PartialEq + std::fmt::Debug,
{
    let json = serde_json::to_string(value).expect("serialize");
    let decoded: T = serde_json::from_str(&json).expect("deserialize");
    assert_eq!(&decoded, value);
}

#[test]
fn protocol_serializes_lowercase() {
    assert_eq!(serde_json::to_string(&Protocol::Rdp).unwrap(), "\"rdp\"");
    assert_eq!(serde_json::to_string(&Protocol::Ssh).unwrap(), "\"ssh\"");
    assert_eq!(serde_json::to_string(&Protocol::Vnc).unwrap(), "\"vnc\"");
    assert_eq!(
        serde_json::to_string(&Protocol::RustDesk).unwrap(),
        "\"rustdesk\""
    );
    assert_eq!(
        serde_json::to_string(&Protocol::AnyDesk).unwrap(),
        "\"anydesk\""
    );
    assert_eq!(serde_json::to_string(&Protocol::Url).unwrap(), "\"url\"");
    round_trip(&Protocol::RustDesk);
}

#[test]
fn supporting_enums_round_trip() {
    round_trip(&RustDeskUriStyle::ConnectionNew);
    round_trip(&RustDeskUriStyle::Direct);
    round_trip(&OsHint::Windows);
    round_trip(&OsHint::MacOs);
    round_trip(&OsHint::Linux);
    round_trip(&OsHint::Other);
    round_trip(&DeviceSource::Manual);
    round_trip(&DeviceSource::Tailscale);
    round_trip(&DeviceSource::Mdns);
    round_trip(&DeviceSource::SshConfig);
    round_trip(&DeviceSource::RdpFile);
    round_trip(&NetworkRoutePreference::Tailscale);
    round_trip(&NetworkRoutePreference::Lan);
    round_trip(&NetworkRoutePreference::Auto);
    round_trip(&OnlineStatus::Online);
    round_trip(&OnlineStatus::Offline);
    round_trip(&OnlineStatus::Unknown);

    assert_eq!(serde_json::to_string(&OsHint::MacOs).unwrap(), "\"macos\"");
    assert_eq!(
        serde_json::to_string(&DeviceSource::SshConfig).unwrap(),
        "\"ssh_config\""
    );
    assert_eq!(
        serde_json::to_string(&DeviceSource::RdpFile).unwrap(),
        "\"rdp_file\""
    );
}

fn sample_endpoint() -> DeviceEndpoint {
    DeviceEndpoint {
        id: "ep-1".to_string(),
        device_id: "dev-1".to_string(),
        protocol: Protocol::Ssh,
        host: Some("workstation.example.ts.net".to_string()),
        port: Some(22),
        username: Some("alex".to_string()),
        rdp_file_path: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: Some("lab-box".to_string()),
        source: DeviceSource::Tailscale,
        source_key: Some("node-example-1".to_string()),
        is_primary: true,
    }
}

fn sample_device() -> Device {
    Device {
        id: "dev-1".to_string(),
        nickname: Some("lab-box".to_string()),
        display_name: "Lab Workstation".to_string(),
        os_hint: Some(OsHint::Linux),
        default_protocol: Protocol::Ssh,
        pinned: true,
        hidden: false,
        mac_address: Some("02:00:00:00:00:01".to_string()),
        wol_broadcast: Some("255.255.255.255".to_string()),
        notes: Some("Synthetic fixture".to_string()),
        endpoints: vec![sample_endpoint()],
        tags: vec!["homelab".to_string()],
        online_status: OnlineStatus::Online,
        ip_addresses: vec!["100.64.0.10".to_string(), "192.0.2.10".to_string()],
        created_at: 1_704_067_200_000,
        updated_at: 1_704_067_200_000,
        saved: true,
    }
}

#[test]
fn device_and_related_records_round_trip() {
    round_trip(&sample_endpoint());
    round_trip(&sample_device());
    round_trip(&RecentLaunch {
        id: "launch-1".to_string(),
        device_id: Some("dev-1".to_string()),
        label: "Lab Workstation".to_string(),
        protocol: Protocol::Ssh,
        target_key: "ssh:lab-box".to_string(),
        payload_json: "{\"alias\":\"lab-box\"}".to_string(),
        launched_at: 1_704_067_200_000,
    });
    round_trip(&DiscoveryRecord {
        source: DeviceSource::Mdns,
        source_key: "workstation.local".to_string(),
        hostname: Some("workstation".to_string()),
        dns_name: Some("workstation.local".to_string()),
        ip_addresses: vec!["192.0.2.10".to_string()],
        os_hint: Some(OsHint::Linux),
        online: true,
        last_seen_at: Some(1_704_067_200_000),
        services: vec!["_ssh._tcp.local.".to_string()],
        ports: vec![22],
        tags: vec!["lan".to_string()],
        username: None,
    });
    round_trip(&DiscoveryRecord {
        source: DeviceSource::SshConfig,
        source_key: "lab-jump".to_string(),
        hostname: Some("192.0.2.15".to_string()),
        dns_name: None,
        ip_addresses: vec!["192.0.2.15".to_string()],
        os_hint: None,
        online: false,
        last_seen_at: None,
        services: vec!["ssh".to_string()],
        ports: vec![2222],
        tags: Vec::new(),
        username: Some("alex".to_string()),
    });
    round_trip(&ProviderStatus {
        source: DeviceSource::Tailscale,
        available: true,
        enabled: true,
        device_count: 2,
        message: None,
        last_refreshed_at: Some(1_704_067_200_000),
    });
}

#[test]
fn discovery_record_defaults_missing_username() {
    let decoded: DiscoveryRecord = serde_json::from_str(
        r#"{
            "source": "ssh_config",
            "source_key": "lab-jump",
            "hostname": "192.0.2.15",
            "dns_name": null,
            "ip_addresses": ["192.0.2.15"],
            "os_hint": null,
            "online": false,
            "last_seen_at": null,
            "services": ["ssh"],
            "ports": [2222],
            "tags": []
        }"#,
    )
    .expect("legacy discovery json");
    assert_eq!(decoded.username, None);
}

#[test]
fn app_settings_default_matches_plan() {
    let settings = AppSettings::default();
    round_trip(&settings);

    assert_eq!(settings.rustdesk_uri_style, RustDeskUriStyle::ConnectionNew);
    assert!(settings.tailscale_cli_enabled);
    assert!(!settings.tailscale_api_enabled);
    assert!(settings.tailscale_tailnet.is_none());
    assert!(!settings.show_mobile_peers);
    assert!(settings.mdns_enabled);
    assert!(settings.online_status_enabled);
    assert!(!settings.port_probing_enabled);
    assert!(settings.ssh_config_enabled);
    assert!(settings.rdp_folders.is_empty());
    assert!(!settings.rdp_folders_recursive);
    assert_eq!(settings.preferred_route, NetworkRoutePreference::Auto);
    assert_eq!(settings.theme, "system");
    assert!(!settings.launch_at_login);
    assert!(settings.minimize_to_tray);
    assert!(settings.auto_update_enabled);
    assert!(settings.preferred_apps.rdp.is_none());

    #[cfg(target_os = "macos")]
    assert_eq!(settings.global_hotkey, "Option+Space");
    #[cfg(not(target_os = "macos"))]
    assert_eq!(settings.global_hotkey, "Alt+Space");
}

#[test]
fn device_saved_defaults_to_false_when_missing_from_json() {
    let mut value = serde_json::to_value(sample_device()).unwrap();
    value.as_object_mut().unwrap().remove("saved");
    let decoded: Device = serde_json::from_value(value).unwrap();
    assert!(!decoded.saved);
}
