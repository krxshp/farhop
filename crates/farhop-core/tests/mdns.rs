use std::collections::HashMap;
use std::net::IpAddr;

use farhop_core::mdns::{MdnsRegistry, MdnsServiceEvent, MdnsServiceInfo, MDNS_SERVICE_TYPES};
use farhop_core::{DeviceSource, OsHint};

fn txt(pairs: &[(&str, &str)]) -> HashMap<String, String> {
    pairs
        .iter()
        .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
        .collect()
}

fn resolved(
    fullname: &str,
    service_type: &str,
    hostname: &str,
    addresses: &[&str],
    port: u16,
    txt_properties: HashMap<String, String>,
    seen_at_ms: i64,
) -> MdnsServiceEvent {
    MdnsServiceEvent::Resolved(MdnsServiceInfo {
        fullname: fullname.to_string(),
        service_type: service_type.to_string(),
        hostname: hostname.to_string(),
        addresses: addresses
            .iter()
            .map(|value| value.parse::<IpAddr>().expect("synthetic test address"))
            .collect(),
        port,
        txt_properties,
        seen_at_ms,
    })
}

fn removed(fullname: &str, service_type: &str) -> MdnsServiceEvent {
    MdnsServiceEvent::Removed {
        fullname: fullname.to_string(),
        service_type: service_type.to_string(),
    }
}

fn record_for<'a>(
    records: &'a [farhop_core::DiscoveryRecord],
    source_key: &str,
) -> &'a farhop_core::DiscoveryRecord {
    records
        .iter()
        .find(|record| record.source_key == source_key)
        .unwrap_or_else(|| panic!("missing discovery record for {source_key}"))
}

#[test]
fn browses_plan_service_types() {
    assert_eq!(
        MDNS_SERVICE_TYPES,
        [
            "_ssh._tcp.local.",
            "_sftp-ssh._tcp.local.",
            "_rfb._tcp.local.",
            "_rdp._tcp.local.",
            "_smb._tcp.local.",
            "_workstation._tcp.local.",
            "_device-info._tcp.local.",
        ]
    );
}

#[test]
fn aggregates_multiple_services_on_one_host() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Studio._ssh._tcp.local.",
        "_ssh._tcp.local.",
        "Studio.local.",
        &["192.0.2.10"],
        22,
        HashMap::new(),
        1_000,
    ));
    registry.apply(resolved(
        "Studio._rfb._tcp.local.",
        "_rfb._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        5900,
        HashMap::new(),
        1_100,
    ));
    registry.apply(resolved(
        "Studio._smb._tcp.local.",
        "_smb._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        445,
        HashMap::new(),
        1_200,
    ));
    registry.apply(resolved(
        "Studio._device-info._tcp.local.",
        "_device-info._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        0,
        txt(&[("model", "MacStudio10,1")]),
        1_300,
    ));

    let records = registry.snapshot();
    assert_eq!(records.len(), 1);
    let record = record_for(&records, "studio.local");
    assert_eq!(record.source, DeviceSource::Mdns);
    assert_eq!(record.hostname.as_deref(), Some("studio"));
    assert_eq!(record.dns_name.as_deref(), Some("studio.local"));
    assert_eq!(record.services, vec!["ssh", "vnc", "smb"]);
    assert_eq!(record.ports, vec![22, 445, 5900]);
    assert_eq!(record.os_hint, Some(OsHint::MacOs));
    assert!(record.online);
    assert_eq!(record.last_seen_at, Some(1_300));
    assert_eq!(record.ip_addresses, vec!["192.0.2.10"]);
}

#[test]
fn prefers_ipv4_and_drops_link_local_ipv6() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Homelab._ssh._tcp.local.",
        "_ssh._tcp.local.",
        "homelab.local",
        &[
            "2001:db8::20",
            "fe80::1",
            "198.51.100.20",
            "192.0.2.10",
            "2001:db8::10",
        ],
        22,
        HashMap::new(),
        2_000,
    ));

    let records = registry.snapshot();
    let record = record_for(&records, "homelab.local");
    assert_eq!(
        record.ip_addresses,
        vec![
            "192.0.2.10",
            "198.51.100.20",
            "2001:db8::10",
            "2001:db8::20"
        ]
    );
}

#[test]
fn infers_macos_from_apple_model_txt() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Studio._device-info._tcp.local.",
        "_device-info._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        0,
        txt(&[("model", "MacBookPro18,3")]),
        3_000,
    ));
    registry.apply(resolved(
        "Studio._rfb._tcp.local.",
        "_rfb._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        5900,
        HashMap::new(),
        3_100,
    ));

    let records = registry.snapshot();
    assert_eq!(
        record_for(&records, "studio.local").os_hint,
        Some(OsHint::MacOs)
    );
}

#[test]
fn infers_linux_from_avahi_workstation() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Homelab._workstation._tcp.local.",
        "_workstation._tcp.local.",
        "homelab.local",
        &["198.51.100.20"],
        9,
        HashMap::new(),
        4_000,
    ));
    registry.apply(resolved(
        "Homelab._ssh._tcp.local.",
        "_ssh._tcp.local.",
        "homelab.local",
        &["198.51.100.20"],
        22,
        HashMap::new(),
        4_100,
    ));

    let records = registry.snapshot();
    let record = record_for(&records, "homelab.local");
    assert_eq!(record.os_hint, Some(OsHint::Linux));
    assert_eq!(record.services, vec!["ssh", "workstation"]);
}

#[test]
fn infers_windows_from_rdp() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Workstation._rdp._tcp.local.",
        "_rdp._tcp.local.",
        "workstation.local",
        &["192.0.2.10"],
        3389,
        HashMap::new(),
        5_000,
    ));

    let records = registry.snapshot();
    let record = record_for(&records, "workstation.local");
    assert_eq!(record.os_hint, Some(OsHint::Windows));
    assert_eq!(record.services, vec!["rdp"]);
    assert_eq!(record.ports, vec![3389]);
}

#[test]
fn rfb_without_linux_hint_maps_to_macos() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Studio._rfb._tcp.local.",
        "_rfb._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        5900,
        HashMap::new(),
        6_000,
    ));

    let records = registry.snapshot();
    assert_eq!(
        record_for(&records, "studio.local").os_hint,
        Some(OsHint::MacOs)
    );
}

#[test]
fn workstation_hint_beats_rfb_macos_fallback() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Homelab._workstation._tcp.local.",
        "_workstation._tcp.local.",
        "homelab.local",
        &["198.51.100.20"],
        9,
        HashMap::new(),
        7_000,
    ));
    registry.apply(resolved(
        "Homelab._rfb._tcp.local.",
        "_rfb._tcp.local.",
        "homelab.local",
        &["198.51.100.20"],
        5900,
        HashMap::new(),
        7_100,
    ));

    let records = registry.snapshot();
    assert_eq!(
        record_for(&records, "homelab.local").os_hint,
        Some(OsHint::Linux)
    );
}

#[test]
fn service_removal_marks_host_offline_without_dropping_it() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Studio._ssh._tcp.local.",
        "_ssh._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        22,
        HashMap::new(),
        8_000,
    ));
    registry.apply(resolved(
        "Studio._rfb._tcp.local.",
        "_rfb._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        5900,
        HashMap::new(),
        8_100,
    ));

    registry.apply(removed("Studio._ssh._tcp.local.", "_ssh._tcp.local."));
    let records = registry.snapshot();
    let record = record_for(&records, "studio.local");
    assert!(record.online);
    assert_eq!(record.services, vec!["vnc"]);
    assert_eq!(record.ports, vec![5900]);

    registry.apply(removed("Studio._rfb._tcp.local.", "_rfb._tcp.local."));
    let records = registry.snapshot();
    assert_eq!(records.len(), 1);
    let record = record_for(&records, "studio.local");
    assert!(!record.online);
    assert_eq!(record.hostname.as_deref(), Some("studio"));
    assert_eq!(record.ip_addresses, vec!["192.0.2.10"]);
}

#[test]
fn stale_ttl_marks_host_offline() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Workstation._rdp._tcp.local.",
        "_rdp._tcp.local.",
        "workstation.local",
        &["192.0.2.10"],
        3389,
        HashMap::new(),
        9_000,
    ));
    registry.apply(resolved(
        "Homelab._ssh._tcp.local.",
        "_ssh._tcp.local.",
        "homelab.local",
        &["198.51.100.20"],
        22,
        HashMap::new(),
        9_500,
    ));

    registry.mark_stale_before(9_200);
    let records = registry.snapshot();
    let workstation = record_for(&records, "workstation.local");
    let homelab = record_for(&records, "homelab.local");
    assert!(!workstation.online);
    assert!(homelab.online);
    assert_eq!(records.len(), 2);

    registry.mark_stale_before(10_000);
    let records = registry.snapshot();
    assert!(records.iter().all(|record| !record.online));
    assert_eq!(records.len(), 2);
}

#[test]
fn apple_model_hint_outranks_rdp_windows_guess() {
    let mut registry = MdnsRegistry::new();
    registry.apply(resolved(
        "Studio._device-info._tcp.local.",
        "_device-info._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        0,
        txt(&[("model", "iMac21,1")]),
        11_000,
    ));
    registry.apply(resolved(
        "Studio._rdp._tcp.local.",
        "_rdp._tcp.local.",
        "studio.local",
        &["192.0.2.10"],
        3389,
        HashMap::new(),
        11_100,
    ));

    let records = registry.snapshot();
    assert_eq!(
        record_for(&records, "studio.local").os_hint,
        Some(OsHint::MacOs)
    );
}
