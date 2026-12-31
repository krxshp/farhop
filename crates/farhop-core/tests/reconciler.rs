use farhop_core::reconciler::{
    preferred_address_for_device, reconcile_devices, split_merged_device, Reconciler, SplitRule,
    SplitTarget,
};
use farhop_core::{
    Device, DeviceEndpoint, DeviceSource, DiscoveryRecord, NetworkRoutePreference, OnlineStatus,
    OsHint, Protocol,
};

fn saved_endpoint(
    id: &str,
    device_id: &str,
    protocol: Protocol,
    host: &str,
    source: DeviceSource,
    source_key: Option<&str>,
) -> DeviceEndpoint {
    DeviceEndpoint {
        id: id.to_string(),
        device_id: device_id.to_string(),
        protocol,
        host: Some(host.to_string()),
        port: match protocol {
            Protocol::Rdp => Some(3389),
            Protocol::Ssh => Some(22),
            Protocol::Vnc => Some(5900),
            Protocol::RustDesk => Some(21118),
            Protocol::AnyDesk | Protocol::Url => None,
        },
        username: Some("alex".to_string()),
        rdp_file_path: None,
        rustdesk_id: if protocol == Protocol::RustDesk {
            Some("123456789".to_string())
        } else {
            None
        },
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
        source,
        source_key: source_key.map(str::to_string),
        is_primary: protocol == Protocol::RustDesk,
    }
}

fn saved_studio() -> Device {
    Device {
        id: "saved-studio".to_string(),
        nickname: Some("studio".to_string()),
        display_name: "Studio PC".to_string(),
        os_hint: Some(OsHint::Windows),
        default_protocol: Protocol::RustDesk,
        pinned: true,
        hidden: false,
        mac_address: Some("02:00:00:00:00:10".to_string()),
        wol_broadcast: Some("192.0.2.255".to_string()),
        notes: Some("Synthetic saved fixture".to_string()),
        endpoints: vec![
            saved_endpoint(
                "ep-ts",
                "saved-studio",
                Protocol::Ssh,
                "studio-win.example.ts.net",
                DeviceSource::Tailscale,
                Some("nSTUDIO00001"),
            ),
            saved_endpoint(
                "ep-rd",
                "saved-studio",
                Protocol::RustDesk,
                "studio-win",
                DeviceSource::Manual,
                Some("rustdesk-studio"),
            ),
        ],
        tags: vec!["office".to_string(), "gpu".to_string()],
        online_status: OnlineStatus::Unknown,
        ip_addresses: vec!["100.64.0.10".to_string()],
        created_at: 1_704_067_200_000,
        updated_at: 1_704_067_200_000,
        saved: true,
    }
}

fn discovery(source: DeviceSource, source_key: &str, hostname: &str) -> DiscoveryRecord {
    DiscoveryRecord {
        source,
        source_key: source_key.to_string(),
        hostname: Some(hostname.to_string()),
        dns_name: None,
        ip_addresses: Vec::new(),
        os_hint: None,
        online: false,
        last_seen_at: Some(1_704_067_200_000),
        services: Vec::new(),
        ports: Vec::new(),
        tags: Vec::new(),
        username: None,
    }
}

fn with_username(mut record: DiscoveryRecord, username: &str) -> DiscoveryRecord {
    record.username = Some(username.to_string());
    record
}

fn with_dns(mut record: DiscoveryRecord, dns_name: &str) -> DiscoveryRecord {
    record.dns_name = Some(dns_name.to_string());
    record
}

fn with_ips(mut record: DiscoveryRecord, ips: &[&str]) -> DiscoveryRecord {
    record.ip_addresses = ips.iter().map(|ip| (*ip).to_string()).collect();
    record
}

fn with_os(mut record: DiscoveryRecord, os_hint: OsHint) -> DiscoveryRecord {
    record.os_hint = Some(os_hint);
    record
}

fn with_online(mut record: DiscoveryRecord, online: bool) -> DiscoveryRecord {
    record.online = online;
    record
}

fn with_services(mut record: DiscoveryRecord, services: &[&str], ports: &[u16]) -> DiscoveryRecord {
    record.services = services
        .iter()
        .map(|service| (*service).to_string())
        .collect();
    record.ports = ports.to_vec();
    record
}

fn find_by_id<'a>(devices: &'a [Device], id: &str) -> &'a Device {
    devices
        .iter()
        .find(|device| device.id == id)
        .unwrap_or_else(|| panic!("missing device {id}"))
}

#[test]
fn merges_tailscale_mdns_ssh_config_and_saved_device() {
    let saved = saved_studio();
    let discovered = vec![
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Tailscale, "nSTUDIO00001", "studio-win"),
                            "studio-win.example.ts.net",
                        ),
                        &["100.64.0.10"],
                    ),
                    OsHint::Windows,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Mdns, "studio-win.local", "studio-win"),
                            "studio-win.local",
                        ),
                        &["192.0.2.50"],
                    ),
                    OsHint::Windows,
                ),
                true,
            ),
            &["vnc", "rdp"],
            &[5900, 3389],
        ),
        with_services(
            discovery(
                DeviceSource::SshConfig,
                "studio-win",
                "studio-win.example.ts.net",
            ),
            &["ssh"],
            &[22],
        ),
        with_services(
            with_ips(
                discovery(
                    DeviceSource::RdpFile,
                    "C:\\Profiles\\studio-win.rdp",
                    "192.0.2.50",
                ),
                &["192.0.2.50"],
            ),
            &["rdp"],
            &[3389],
        ),
    ];

    let devices = reconcile_devices(
        std::slice::from_ref(&saved),
        &discovered,
        &[],
        NetworkRoutePreference::Tailscale,
    );

    assert_eq!(devices.len(), 1);
    let merged = &devices[0];
    assert_eq!(merged.id, "saved-studio");
    assert!(merged.saved);
    assert!(merged.ip_addresses.contains(&"100.64.0.10".to_string()));
    assert!(merged.ip_addresses.contains(&"192.0.2.50".to_string()));
    assert!(merged.endpoints.iter().any(|endpoint| {
        endpoint.protocol == Protocol::Ssh && endpoint.source == DeviceSource::Tailscale
    }));
    assert!(merged.endpoints.iter().any(|endpoint| {
        endpoint.protocol == Protocol::Vnc && endpoint.source == DeviceSource::Mdns
    }));
    assert!(merged.endpoints.iter().any(|endpoint| {
        endpoint.protocol == Protocol::Rdp && endpoint.source == DeviceSource::RdpFile
    }));
    assert!(merged.endpoints.iter().any(|endpoint| {
        endpoint.protocol == Protocol::Ssh
            && endpoint.ssh_alias.as_deref() == Some("studio-win")
            && endpoint.source == DeviceSource::SshConfig
    }));
    assert!(merged
        .endpoints
        .iter()
        .any(|endpoint| endpoint.protocol == Protocol::RustDesk));
    assert_eq!(merged.online_status, OnlineStatus::Online);
}

#[test]
fn preserves_saved_nickname_pin_tags_notes_and_protocol_override() {
    let saved = saved_studio();
    let discovered = vec![with_online(
        with_os(
            with_ips(
                with_dns(
                    discovery(DeviceSource::Tailscale, "nSTUDIO00001", "studio-win"),
                    "studio-win.example.ts.net",
                ),
                &["100.64.0.10"],
            ),
            OsHint::Windows,
        ),
        true,
    )];

    let devices = reconcile_devices(
        std::slice::from_ref(&saved),
        &discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    let merged = find_by_id(&devices, "saved-studio");
    assert_eq!(merged.nickname.as_deref(), Some("studio"));
    assert_eq!(merged.display_name, "Studio PC");
    assert!(merged.pinned);
    assert!(!merged.hidden);
    assert_eq!(merged.notes.as_deref(), Some("Synthetic saved fixture"));
    assert_eq!(merged.mac_address.as_deref(), Some("02:00:00:00:00:10"));
    assert_eq!(merged.wol_broadcast.as_deref(), Some("192.0.2.255"));
    assert_eq!(merged.tags, vec!["office".to_string(), "gpu".to_string()]);
    assert_eq!(merged.default_protocol, Protocol::RustDesk);
}

#[test]
fn split_rule_keeps_same_hostname_machines_separate() {
    let discovered = vec![
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Tailscale, "nSHAREDA0001", "shared-box"),
                            "shared-box.example.ts.net",
                        ),
                        &["100.64.0.10"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Mdns, "shared-box.local", "shared-box"),
                            "shared-box.local",
                        ),
                        &["192.0.2.50"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
    ];

    let merged = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(merged.len(), 1);

    let split_rules = vec![SplitRule {
        left: SplitTarget::Source {
            source: DeviceSource::Tailscale,
            source_key: "nSHAREDA0001".to_string(),
        },
        right: SplitTarget::Source {
            source: DeviceSource::Mdns,
            source_key: "shared-box.local".to_string(),
        },
    }];
    let split = reconcile_devices(&[], &discovered, &split_rules, NetworkRoutePreference::Auto);
    assert_eq!(split.len(), 2);
    assert!(split
        .iter()
        .any(|device| device.id == "discovered:tailscale:nSHAREDA0001"));
    assert!(split
        .iter()
        .any(|device| device.id == "discovered:mdns:shared-box.local"));
}

#[test]
fn split_merged_device_helper_round_trips() {
    let saved = saved_studio();
    let discovered = vec![
        with_online(
            with_os(
                with_ips(
                    with_dns(
                        discovery(DeviceSource::Tailscale, "nSTUDIO00001", "studio-win"),
                        "studio-win.example.ts.net",
                    ),
                    &["100.64.0.10"],
                ),
                OsHint::Windows,
            ),
            true,
        ),
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Mdns, "studio-win.local", "studio-win"),
                            "studio-win.local",
                        ),
                        &["192.0.2.50"],
                    ),
                    OsHint::Windows,
                ),
                true,
            ),
            &["rdp"],
            &[3389],
        ),
    ];
    let merged = reconcile_devices(
        std::slice::from_ref(&saved),
        &discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    assert_eq!(merged.len(), 1);
    let rule = split_merged_device(&merged[0], DeviceSource::Mdns, "studio-win.local")
        .expect("split rule");
    let json = serde_json::to_string(&rule).expect("serialize split rule");
    let decoded: SplitRule = serde_json::from_str(&json).expect("deserialize split rule");
    assert_eq!(decoded, rule);

    let split = Reconciler::new(vec![rule], NetworkRoutePreference::Auto)
        .reconcile(std::slice::from_ref(&saved), &discovered);
    assert_eq!(split.len(), 2);
    assert_eq!(split[0].id, "saved-studio");
    assert!(split
        .iter()
        .any(|device| device.id == "discovered:mdns:studio-win.local"));
}

#[test]
fn offline_transition_when_live_source_goes_offline() {
    let online = vec![with_services(
        with_online(
            with_os(
                with_ips(
                    with_dns(
                        discovery(DeviceSource::Tailscale, "nLINUX000001", "linux-box"),
                        "linux-box.example.ts.net",
                    ),
                    &["100.64.0.12"],
                ),
                OsHint::Linux,
            ),
            true,
        ),
        &["ssh"],
        &[22],
    )];
    let devices = reconcile_devices(&[], &online, &[], NetworkRoutePreference::Auto);
    assert_eq!(devices[0].online_status, OnlineStatus::Online);

    let offline = vec![with_services(
        with_os(
            with_ips(
                with_dns(
                    discovery(DeviceSource::Tailscale, "nLINUX000001", "linux-box"),
                    "linux-box.example.ts.net",
                ),
                &["100.64.0.12"],
            ),
            OsHint::Linux,
        ),
        &["ssh"],
        &[22],
    )];
    let devices = reconcile_devices(&[], &offline, &[], NetworkRoutePreference::Auto);
    assert_eq!(devices[0].online_status, OnlineStatus::Offline);
    assert_eq!(devices[0].id, "discovered:tailscale:nLINUX000001");
    assert!(!devices[0].saved);
}

#[test]
fn ssh_config_only_device_has_unknown_online_status() {
    let discovered = vec![with_services(
        with_ips(
            discovery(DeviceSource::SshConfig, "office-nas", "office-nas.local"),
            &["198.51.100.20"],
        ),
        &["ssh"],
        &[22],
    )];
    let devices = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].online_status, OnlineStatus::Unknown);
}

#[test]
fn ssh_config_reconcile_leaves_empty_port_unset() {
    let discovered = vec![
        with_username(
            with_ips(
                discovery(DeviceSource::SshConfig, "lab-jump", "192.0.2.10"),
                &["192.0.2.10"],
            ),
            "alex",
        ),
        with_username(
            with_services(
                with_ips(
                    discovery(DeviceSource::SshConfig, "lab-box", "192.0.2.11"),
                    &["192.0.2.11"],
                ),
                &["ssh"],
                &[2222],
            ),
            "alex",
        ),
        with_username(
            with_ips(
                discovery(DeviceSource::RdpFile, "C:/rdp/office.rdp", "192.0.2.20"),
                &["192.0.2.20"],
            ),
            "alex",
        ),
    ];
    let devices = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);

    let jump = find_by_id(&devices, "discovered:ssh_config:lab-jump");
    let jump_endpoint = jump
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Ssh)
        .expect("ssh endpoint");
    assert_eq!(jump_endpoint.ssh_alias.as_deref(), Some("lab-jump"));
    assert_eq!(jump_endpoint.port, None);

    let custom = find_by_id(&devices, "discovered:ssh_config:lab-box");
    let custom_endpoint = custom
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Ssh)
        .expect("ssh endpoint");
    assert_eq!(custom_endpoint.port, Some(2222));

    let rdp = find_by_id(&devices, "discovered:rdp_file:C:/rdp/office.rdp");
    let rdp_endpoint = rdp
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Rdp)
        .expect("rdp endpoint");
    assert_eq!(rdp_endpoint.port, Some(3389));
}

#[test]
fn preferred_route_orders_tailscale_lan_and_auto() {
    let discovered = vec![
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Tailscale, "nROUTE000001", "route-box"),
                            "route-box.example.ts.net",
                        ),
                        &["100.64.0.10"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Mdns, "route-box.local", "route-box"),
                            "route-box.local",
                        ),
                        &["192.0.2.50", "198.51.100.20"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
    ];

    let tailscale = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Tailscale);
    assert_eq!(
        tailscale[0].ip_addresses.first().map(String::as_str),
        Some("100.64.0.10")
    );
    assert_eq!(
        preferred_address_for_device(&tailscale[0], NetworkRoutePreference::Tailscale).as_deref(),
        Some("100.64.0.10")
    );

    let lan = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Lan);
    assert_eq!(
        lan[0].ip_addresses.first().map(String::as_str),
        Some("192.0.2.50")
    );
    assert_eq!(
        preferred_address_for_device(&lan[0], NetworkRoutePreference::Lan).as_deref(),
        Some("192.0.2.50")
    );

    let auto = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(
        auto[0].ip_addresses.first().map(String::as_str),
        Some("100.64.0.10")
    );
}

#[test]
fn auto_route_prefers_lan_when_tailscale_is_offline() {
    let discovered = vec![
        with_services(
            with_os(
                with_ips(
                    with_dns(
                        discovery(DeviceSource::Tailscale, "nROUTE000001", "route-box"),
                        "route-box.example.ts.net",
                    ),
                    &["100.64.0.10"],
                ),
                OsHint::Linux,
            ),
            &["ssh"],
            &[22],
        ),
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Mdns, "route-box.local", "route-box"),
                            "route-box.local",
                        ),
                        &["192.0.2.50"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
    ];
    let auto = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(auto.len(), 1);
    assert_eq!(
        auto[0].ip_addresses.first().map(String::as_str),
        Some("192.0.2.50")
    );
    assert_eq!(auto[0].online_status, OnlineStatus::Online);
}

#[test]
fn os_to_protocol_fallback_for_discovered_devices() {
    let windows = reconcile_devices(
        &[],
        &[with_online(
            with_os(
                with_ips(
                    with_dns(
                        discovery(DeviceSource::Tailscale, "nWINEXAMPLE01", "win-workstation"),
                        "win-workstation.example.ts.net",
                    ),
                    &["100.64.0.10"],
                ),
                OsHint::Windows,
            ),
            true,
        )],
        &[],
        NetworkRoutePreference::Auto,
    );
    assert_eq!(windows[0].default_protocol, Protocol::Rdp);
    assert!(windows[0]
        .endpoints
        .iter()
        .any(|endpoint| endpoint.protocol == Protocol::Rdp));

    let macos = reconcile_devices(
        &[],
        &[with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Tailscale, "nMACEXAMPLE01", "mac-mini"),
                            "mac-mini.example.ts.net",
                        ),
                        &["100.64.0.11"],
                    ),
                    OsHint::MacOs,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        )],
        &[],
        NetworkRoutePreference::Auto,
    );
    assert_eq!(macos[0].default_protocol, Protocol::Vnc);
    assert!(macos[0]
        .endpoints
        .iter()
        .any(|endpoint| endpoint.protocol == Protocol::Vnc));
    assert!(macos[0]
        .endpoints
        .iter()
        .any(|endpoint| endpoint.protocol == Protocol::Ssh));

    let linux = reconcile_devices(
        &[],
        &[with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Tailscale, "nLINUXSSH0001", "linux-box"),
                            "linux-box.example.ts.net",
                        ),
                        &["100.64.0.12"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        )],
        &[],
        NetworkRoutePreference::Auto,
    );
    assert_eq!(linux[0].default_protocol, Protocol::Ssh);
}

#[test]
fn discovered_ids_stay_stable_across_refreshes() {
    let discovered = vec![with_services(
        with_online(
            with_os(
                with_ips(
                    with_dns(
                        discovery(DeviceSource::Mdns, "mac-mini.local", "mac-mini"),
                        "mac-mini.local",
                    ),
                    &["192.0.2.50"],
                ),
                OsHint::MacOs,
            ),
            true,
        ),
        &["vnc"],
        &[5900],
    )];
    let first = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    let second = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(first[0].id, "discovered:mdns:mac-mini.local");
    assert_eq!(first[0].id, second[0].id);
    assert_eq!(first[0].default_protocol, Protocol::Vnc);
    assert!(!first[0].saved);
}

#[test]
fn source_key_match_joins_saved_device_when_hostnames_differ() {
    let saved = saved_studio();
    let discovered = vec![with_online(
        with_os(
            with_ips(
                with_dns(
                    discovery(DeviceSource::Tailscale, "nSTUDIO00001", "renamed-studio"),
                    "renamed-studio.example.ts.net",
                ),
                &["100.64.0.99"],
            ),
            OsHint::Windows,
        ),
        true,
    )];
    let devices = reconcile_devices(
        std::slice::from_ref(&saved),
        &discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    assert_eq!(devices.len(), 1);
    assert_eq!(devices[0].id, "saved-studio");
    assert!(devices[0].ip_addresses.contains(&"100.64.0.99".to_string()));
}

#[test]
fn overlapping_ip_merges_without_shared_hostname() {
    let discovered = vec![
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Tailscale, "nIPMERGE0001", "alpha-host"),
                            "alpha-host.example.ts.net",
                        ),
                        &["192.0.2.50"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
        with_services(
            with_online(
                with_os(
                    with_ips(
                        with_dns(
                            discovery(DeviceSource::Mdns, "beta-host.local", "beta-host"),
                            "beta-host.local",
                        ),
                        &["192.0.2.50"],
                    ),
                    OsHint::Linux,
                ),
                true,
            ),
            &["ssh"],
            &[22],
        ),
    ];
    let devices = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(devices.len(), 1);
    assert!(devices[0].ip_addresses.contains(&"192.0.2.50".to_string()));
}

#[test]
fn discovered_ssh_and_rdp_keep_usernames_on_reconciled_endpoints() {
    let discovered = vec![
        with_username(
            with_services(
                with_ips(
                    discovery(DeviceSource::SshConfig, "lab-jump", "192.0.2.15"),
                    &["192.0.2.15"],
                ),
                &["ssh"],
                &[2222],
            ),
            "alex",
        ),
        with_username(
            with_services(
                with_ips(
                    discovery(DeviceSource::RdpFile, "C:/rdp/office.rdp", "192.0.2.64"),
                    &["192.0.2.64"],
                ),
                &["rdp"],
                &[3389],
            ),
            "lab-jump",
        ),
    ];

    let devices = reconcile_devices(&[], &discovered, &[], NetworkRoutePreference::Auto);
    assert_eq!(devices.len(), 2);

    let ssh = find_by_id(&devices, "discovered:ssh_config:lab-jump");
    let ssh_endpoint = ssh
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Ssh)
        .expect("ssh endpoint");
    assert_eq!(ssh_endpoint.username.as_deref(), Some("alex"));
    assert_eq!(ssh_endpoint.ssh_alias.as_deref(), Some("lab-jump"));

    let rdp = find_by_id(&devices, "discovered:rdp_file:C:/rdp/office.rdp");
    let rdp_endpoint = rdp
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Rdp)
        .expect("rdp endpoint");
    assert_eq!(rdp_endpoint.username.as_deref(), Some("lab-jump"));
}

struct SavedLabEndpoint<'a> {
    id: &'a str,
    protocol: Protocol,
    host: &'a str,
    port: u16,
    username: Option<&'a str>,
    source: DeviceSource,
    source_key: &'a str,
    ssh_alias: Option<&'a str>,
    rdp_file_path: Option<&'a str>,
}

fn saved_lab_endpoint(spec: SavedLabEndpoint<'_>) -> DeviceEndpoint {
    DeviceEndpoint {
        id: spec.id.to_string(),
        device_id: "saved-lab-jump".to_string(),
        protocol: spec.protocol,
        host: Some(spec.host.to_string()),
        port: Some(spec.port),
        username: spec.username.map(str::to_string),
        rdp_file_path: spec.rdp_file_path.map(str::to_string),
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: spec.ssh_alias.map(str::to_string),
        source: spec.source,
        source_key: Some(spec.source_key.to_string()),
        is_primary: true,
    }
}

fn saved_lab_device(endpoint: DeviceEndpoint, protocol: Protocol) -> Device {
    Device {
        id: "saved-lab-jump".to_string(),
        nickname: None,
        display_name: "lab-jump".to_string(),
        os_hint: Some(OsHint::Linux),
        default_protocol: protocol,
        pinned: false,
        hidden: false,
        mac_address: None,
        wol_broadcast: None,
        notes: None,
        endpoints: vec![endpoint],
        tags: Vec::new(),
        online_status: OnlineStatus::Unknown,
        ip_addresses: vec!["192.0.2.15".to_string()],
        created_at: 1_704_067_200_000,
        updated_at: 1_704_067_200_000,
        saved: true,
    }
}

#[test]
fn rediscovery_fills_empty_saved_ssh_username() {
    let saved = saved_lab_device(
        saved_lab_endpoint(SavedLabEndpoint {
            id: "ep-ssh",
            protocol: Protocol::Ssh,
            host: "192.0.2.15",
            port: 22,
            username: None,
            source: DeviceSource::SshConfig,
            source_key: "lab-jump",
            ssh_alias: Some("lab-jump"),
            rdp_file_path: None,
        }),
        Protocol::Ssh,
    );
    let discovered = vec![with_username(
        with_services(
            with_ips(
                discovery(DeviceSource::SshConfig, "lab-jump", "192.0.2.15"),
                &["192.0.2.15"],
            ),
            &["ssh"],
            &[22],
        ),
        "alex",
    )];

    let devices = reconcile_devices(
        std::slice::from_ref(&saved),
        &discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    let merged = find_by_id(&devices, "saved-lab-jump");
    let ssh_endpoint = merged
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Ssh)
        .expect("ssh endpoint");
    assert_eq!(merged.endpoints.len(), 1);
    assert_eq!(ssh_endpoint.username.as_deref(), Some("alex"));
    assert_eq!(ssh_endpoint.ssh_alias.as_deref(), Some("lab-jump"));
    assert_eq!(ssh_endpoint.host.as_deref(), Some("192.0.2.15"));
}

#[test]
fn rediscovery_fills_empty_saved_rdp_username() {
    let saved = saved_lab_device(
        saved_lab_endpoint(SavedLabEndpoint {
            id: "ep-rdp",
            protocol: Protocol::Rdp,
            host: "192.0.2.15",
            port: 3389,
            username: None,
            source: DeviceSource::RdpFile,
            source_key: "C:/rdp/lab-jump.rdp",
            ssh_alias: None,
            rdp_file_path: Some("C:/rdp/lab-jump.rdp"),
        }),
        Protocol::Rdp,
    );
    let discovered = vec![with_username(
        with_services(
            with_ips(
                discovery(DeviceSource::RdpFile, "C:/rdp/lab-jump.rdp", "192.0.2.15"),
                &["192.0.2.15"],
            ),
            &["rdp"],
            &[3389],
        ),
        "alex",
    )];

    let devices = reconcile_devices(
        std::slice::from_ref(&saved),
        &discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    let merged = find_by_id(&devices, "saved-lab-jump");
    let rdp_endpoint = merged
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Rdp)
        .expect("rdp endpoint");
    assert_eq!(merged.endpoints.len(), 1);
    assert_eq!(rdp_endpoint.username.as_deref(), Some("alex"));
    assert_eq!(
        rdp_endpoint.rdp_file_path.as_deref(),
        Some("C:/rdp/lab-jump.rdp")
    );
    assert_eq!(rdp_endpoint.host.as_deref(), Some("192.0.2.15"));
}

#[test]
fn rediscovery_keeps_saved_ssh_and_rdp_usernames() {
    let saved_ssh = saved_lab_device(
        saved_lab_endpoint(SavedLabEndpoint {
            id: "ep-ssh",
            protocol: Protocol::Ssh,
            host: "192.0.2.15",
            port: 22,
            username: Some("sam"),
            source: DeviceSource::SshConfig,
            source_key: "lab-jump",
            ssh_alias: Some("lab-jump"),
            rdp_file_path: None,
        }),
        Protocol::Ssh,
    );
    let ssh_discovered = vec![with_username(
        with_services(
            with_ips(
                discovery(DeviceSource::SshConfig, "lab-jump", "192.0.2.15"),
                &["192.0.2.15"],
            ),
            &["ssh"],
            &[22],
        ),
        "alex",
    )];
    let ssh_devices = reconcile_devices(
        std::slice::from_ref(&saved_ssh),
        &ssh_discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    let ssh_merged = find_by_id(&ssh_devices, "saved-lab-jump");
    let ssh_endpoint = ssh_merged
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Ssh)
        .expect("ssh endpoint");
    assert_eq!(ssh_endpoint.username.as_deref(), Some("sam"));

    let saved_rdp = saved_lab_device(
        saved_lab_endpoint(SavedLabEndpoint {
            id: "ep-rdp",
            protocol: Protocol::Rdp,
            host: "192.0.2.15",
            port: 3389,
            username: Some("sam"),
            source: DeviceSource::RdpFile,
            source_key: "C:/rdp/lab-jump.rdp",
            ssh_alias: None,
            rdp_file_path: Some("C:/rdp/lab-jump.rdp"),
        }),
        Protocol::Rdp,
    );
    let rdp_discovered = vec![with_username(
        with_services(
            with_ips(
                discovery(DeviceSource::RdpFile, "C:/rdp/lab-jump.rdp", "192.0.2.15"),
                &["192.0.2.15"],
            ),
            &["rdp"],
            &[3389],
        ),
        "alex",
    )];
    let rdp_devices = reconcile_devices(
        std::slice::from_ref(&saved_rdp),
        &rdp_discovered,
        &[],
        NetworkRoutePreference::Auto,
    );
    let rdp_merged = find_by_id(&rdp_devices, "saved-lab-jump");
    let rdp_endpoint = rdp_merged
        .endpoints
        .iter()
        .find(|endpoint| endpoint.protocol == Protocol::Rdp)
        .expect("rdp endpoint");
    assert_eq!(rdp_endpoint.username.as_deref(), Some("sam"));
}
