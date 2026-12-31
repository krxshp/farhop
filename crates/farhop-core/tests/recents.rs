use farhop_core::launcher::LaunchTarget;
use farhop_core::model::{Protocol, RecentLaunch};
use farhop_core::protocols::detect_direct_query;
use farhop_core::recents::{
    recent_direct_query, recent_payload_json, recent_query_for_target, recent_recorded_destination,
};

fn sample_target(protocol: Protocol, host: &str, port: Option<u16>) -> LaunchTarget {
    LaunchTarget {
        label: host.to_string(),
        protocol,
        host: Some(host.to_string()),
        port,
        username: None,
        rdp_file: None,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: None,
    }
}

fn recent_from_target(target: &LaunchTarget, device_id: Option<&str>) -> RecentLaunch {
    RecentLaunch {
        id: "recent-1".to_string(),
        device_id: device_id.map(ToOwned::to_owned),
        label: target.label.clone(),
        protocol: target.protocol,
        target_key: format!(
            "{}:{}",
            match target.protocol {
                Protocol::Rdp => "rdp",
                Protocol::Ssh => "ssh",
                Protocol::Vnc => "vnc",
                Protocol::RustDesk => "rustdesk",
                Protocol::AnyDesk => "anydesk",
                Protocol::Url => "url",
            },
            target.host.clone().unwrap_or_else(|| target.label.clone())
        ),
        payload_json: recent_payload_json(target),
        launched_at: 1,
    }
}

#[test]
fn payload_query_replays_host_port_with_recorded_protocol() {
    let target = sample_target(Protocol::Rdp, "lab-node.example.ts.net", Some(3390));
    let query = recent_query_for_target(&target);
    assert_eq!(query, "lab-node.example.ts.net:3390");
    assert!(detect_direct_query(&query, Some(Protocol::Rdp)).is_some());
    assert!(detect_direct_query(&query, None).is_none());

    let recent = recent_from_target(&target, None);
    assert_eq!(recent_direct_query(&recent), "lab-node.example.ts.net:3390");
    assert_eq!(
        recent_recorded_destination(&recent).as_deref(),
        Some("lab-node.example.ts.net")
    );
}

#[test]
fn direct_query_prefers_payload_over_unusable_label() {
    let recent = RecentLaunch {
        id: "recent-direct".to_string(),
        device_id: None,
        label: "Lab jump host".to_string(),
        protocol: Protocol::Ssh,
        target_key: "ssh:192.0.2.10".to_string(),
        payload_json: recent_payload_json(&LaunchTarget {
            label: "Lab jump host".to_string(),
            protocol: Protocol::Ssh,
            host: Some("192.0.2.10".to_string()),
            port: Some(2222),
            username: Some("demo".to_string()),
            rdp_file: None,
            rustdesk_id: None,
            anydesk_id: None,
            custom_url: None,
            ssh_alias: None,
        }),
        launched_at: 1,
    };
    let query = recent_direct_query(&recent);
    assert_eq!(query, "demo@192.0.2.10:2222");
    assert!(detect_direct_query(&query, Some(Protocol::Ssh)).is_some());
}

#[test]
fn target_key_is_used_when_payload_and_label_are_not_queries() {
    let recent = RecentLaunch {
        id: "recent-key".to_string(),
        device_id: Some("discovered:mdns:office-nas.local".to_string()),
        label: "Office NAS".to_string(),
        protocol: Protocol::Ssh,
        target_key: "ssh:100.64.0.10".to_string(),
        payload_json: "{}".to_string(),
        launched_at: 1,
    };
    assert_eq!(recent_direct_query(&recent), "100.64.0.10");
    assert_eq!(
        recent_recorded_destination(&recent).as_deref(),
        Some("100.64.0.10")
    );
}
