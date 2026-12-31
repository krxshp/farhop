use farhop_core::tailscale_cli::{
    default_port_for_protocol, default_protocol_for_device, discover_tailscale_cli,
    find_tailscale_binary, is_mobile_os, parse_os_hint, parse_tailscale_status_json,
    parse_tailscale_status_json_with_options, TailscaleParseOptions,
};
use farhop_core::{DeviceSource, OsHint, Protocol};

const RUNNING_PEERS_JSON: &str = r#"
{
  "BackendState": "Running",
  "Self": {
    "ID": "nSELFEXAMPLE1",
    "HostName": "local-pc",
    "DNSName": "local-pc.example.ts.net.",
    "OS": "windows",
    "TailscaleIPs": ["100.64.0.2", "2001:db8::2"],
    "Online": true,
    "Active": true,
    "LastSeen": "0001-01-01T00:00:00Z"
  },
  "Peer": {
    "nodekey:win": {
      "ID": "nWINEXAMPLE01",
      "HostName": "win-workstation",
      "DNSName": "win-workstation.example.ts.net.",
      "OS": "windows",
      "TailscaleIPs": ["100.64.0.10", "2001:db8::10"],
      "Online": true,
      "Active": false,
      "LastSeen": "0001-01-01T00:00:00Z",
      "Tags": ["tag:office"]
    },
    "nodekey:mac": {
      "ID": "nMACEXAMPLE01",
      "HostName": "mac-mini",
      "DNSName": "mac-mini.example.ts.net.",
      "OS": "macOS",
      "TailscaleIPs": ["2001:db8::11", "100.64.0.11"],
      "Online": true,
      "Active": true,
      "LastSeen": "0001-01-01T00:00:00Z"
    },
    "nodekey:linux": {
      "StableID": "nLINUXSSH0001",
      "ID": "nLINUXOLD0001",
      "HostName": "linux-box",
      "DNSName": "linux-box.example.ts.net.",
      "OS": "linux",
      "TailscaleIPs": ["100.64.0.12"],
      "Online": true,
      "Active": true,
      "LastSeen": "0001-01-01T00:00:00Z",
      "sshHostKeys": ["ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIExampleSyntheticKey"]
    },
    "nodekey:offline": {
      "ID": "nOFFLINE00001",
      "HostName": "offline-nas",
      "DNSName": "offline-nas.example.ts.net.",
      "OS": "linux",
      "TailscaleIPs": ["100.64.0.13"],
      "Online": false,
      "Active": false,
      "LastSeen": "2024-01-15T12:00:00Z"
    },
    "nodekey:ios": {
      "ID": "nIOSEXAMPLE01",
      "HostName": "iphone",
      "DNSName": "iphone.example.ts.net.",
      "OS": "iOS",
      "TailscaleIPs": ["100.64.0.14"],
      "Online": true,
      "Active": false,
      "LastSeen": "0001-01-01T00:00:00Z"
    },
    "nodekey:android": {
      "ID": "nANDROID00001",
      "HostName": "pixel",
      "DNSName": "pixel.example.ts.net.",
      "OS": "android",
      "TailscaleIPs": ["100.64.0.15"],
      "Online": false,
      "Active": false,
      "LastSeen": "2024-06-01T08:30:00.250Z"
    },
    "nodekey:bsd": {
      "ID": "nBSDSAMPLE001",
      "HostName": "bsd-host",
      "DNSName": "bsd-host.example.ts.net.",
      "OS": "freebsd",
      "TailscaleIPs": ["100.64.0.16", "100.64.0.17"],
      "Online": true,
      "Active": false,
      "LastSeen": "0001-01-01T00:00:00Z",
      "SSHHostKeys": ["ssh-rsa AAAAB3NzaC1yc2EAAAADAQABAAABgExample"]
    }
  }
}
"#;

fn record_by_key<'a>(
    records: &'a [farhop_core::DiscoveryRecord],
    key: &str,
) -> &'a farhop_core::DiscoveryRecord {
    records
        .iter()
        .find(|record| record.source_key == key)
        .unwrap_or_else(|| panic!("missing record {key}"))
}

#[test]
fn parse_os_hint_maps_desktop_and_unix_names() {
    assert_eq!(parse_os_hint("windows"), Some(OsHint::Windows));
    assert_eq!(parse_os_hint("Windows"), Some(OsHint::Windows));
    assert_eq!(parse_os_hint("macos"), Some(OsHint::MacOs));
    assert_eq!(parse_os_hint("macOS"), Some(OsHint::MacOs));
    assert_eq!(parse_os_hint("darwin"), Some(OsHint::MacOs));
    assert_eq!(parse_os_hint("linux"), Some(OsHint::Linux));
    assert_eq!(parse_os_hint("freebsd"), Some(OsHint::Linux));
    assert_eq!(parse_os_hint("openbsd"), Some(OsHint::Linux));
    assert_eq!(parse_os_hint("unix"), Some(OsHint::Linux));
    assert_eq!(parse_os_hint("iOS"), Some(OsHint::Other));
    assert_eq!(parse_os_hint("android"), Some(OsHint::Other));
    assert_eq!(parse_os_hint(""), None);
    assert_eq!(parse_os_hint("   "), None);
}

#[test]
fn is_mobile_os_detects_phones_and_tablets() {
    assert!(is_mobile_os("ios"));
    assert!(is_mobile_os("iOS"));
    assert!(is_mobile_os("iPadOS"));
    assert!(is_mobile_os("android"));
    assert!(!is_mobile_os("windows"));
    assert!(!is_mobile_os("macOS"));
    assert!(!is_mobile_os("linux"));
    assert!(!is_mobile_os(""));
}

#[test]
fn default_protocol_follows_plan_priority() {
    assert_eq!(
        default_protocol_for_device(
            Some(Protocol::RustDesk),
            &[Protocol::Ssh],
            Some(OsHint::Windows),
            true
        ),
        Protocol::RustDesk
    );
    assert_eq!(
        default_protocol_for_device(None, &[Protocol::Vnc], Some(OsHint::Windows), false),
        Protocol::Vnc
    );
    assert_eq!(
        default_protocol_for_device(
            None,
            &[Protocol::Ssh, Protocol::Vnc],
            Some(OsHint::MacOs),
            true
        ),
        Protocol::Vnc
    );
    assert_eq!(
        default_protocol_for_device(None, &[], Some(OsHint::Windows), false),
        Protocol::Rdp
    );
    assert_eq!(
        default_protocol_for_device(None, &[], Some(OsHint::MacOs), true),
        Protocol::Vnc
    );
    assert_eq!(
        default_protocol_for_device(None, &[], Some(OsHint::Linux), false),
        Protocol::Ssh
    );
    assert_eq!(
        default_protocol_for_device(None, &[], None, true),
        Protocol::Ssh
    );
    assert_eq!(
        default_protocol_for_device(None, &[], Some(OsHint::Other), false),
        Protocol::Ssh
    );
}

#[test]
fn default_ports_match_known_protocols() {
    assert_eq!(default_port_for_protocol(Protocol::Rdp), Some(3389));
    assert_eq!(default_port_for_protocol(Protocol::Ssh), Some(22));
    assert_eq!(default_port_for_protocol(Protocol::Vnc), Some(5900));
    assert_eq!(default_port_for_protocol(Protocol::RustDesk), Some(21118));
    assert_eq!(default_port_for_protocol(Protocol::AnyDesk), None);
    assert_eq!(default_port_for_protocol(Protocol::Url), None);
}

#[test]
fn parser_extracts_windows_macos_linux_and_hides_self_and_mobile() {
    let (records, status) = parse_tailscale_status_json(RUNNING_PEERS_JSON, false);

    assert_eq!(status.source, DeviceSource::Tailscale);
    assert!(status.available);
    assert!(status.enabled);
    assert_eq!(status.device_count, 5);
    assert!(status.message.is_none());
    assert_eq!(records.len(), 5);
    assert!(records
        .iter()
        .all(|record| record.source == DeviceSource::Tailscale));
    assert!(records
        .iter()
        .all(|record| record.source_key != "nSELFEXAMPLE1"));
    assert!(records
        .iter()
        .all(|record| record.source_key != "nIOSEXAMPLE01"));
    assert!(records
        .iter()
        .all(|record| record.source_key != "nANDROID00001"));

    let windows = record_by_key(&records, "nWINEXAMPLE01");
    assert_eq!(windows.hostname.as_deref(), Some("win-workstation"));
    assert_eq!(
        windows.dns_name.as_deref(),
        Some("win-workstation.example.ts.net")
    );
    assert_eq!(windows.os_hint, Some(OsHint::Windows));
    assert_eq!(
        windows.ip_addresses,
        vec!["100.64.0.10".to_string(), "2001:db8::10".to_string()]
    );
    assert!(windows.online);
    assert!(windows.last_seen_at.is_none());
    assert_eq!(windows.tags, vec!["tag:office".to_string()]);
    assert!(windows.services.is_empty());
    assert_eq!(
        default_protocol_for_device(None, &[], windows.os_hint, false),
        Protocol::Rdp
    );

    let mac = record_by_key(&records, "nMACEXAMPLE01");
    assert_eq!(mac.os_hint, Some(OsHint::MacOs));
    assert_eq!(
        mac.ip_addresses,
        vec!["100.64.0.11".to_string(), "2001:db8::11".to_string()]
    );
    assert_eq!(
        default_protocol_for_device(None, &[], mac.os_hint, false),
        Protocol::Vnc
    );

    let linux = record_by_key(&records, "nLINUXSSH0001");
    assert_eq!(linux.hostname.as_deref(), Some("linux-box"));
    assert_eq!(linux.os_hint, Some(OsHint::Linux));
    assert_eq!(linux.services, vec!["ssh".to_string()]);
    assert_eq!(linux.ports, vec![22]);
    assert_eq!(
        default_protocol_for_device(None, &[], linux.os_hint, true),
        Protocol::Ssh
    );

    let offline = record_by_key(&records, "nOFFLINE00001");
    assert!(!offline.online);
    assert_eq!(offline.last_seen_at, Some(1_705_320_000_000));

    let bsd = record_by_key(&records, "nBSDSAMPLE001");
    assert_eq!(bsd.os_hint, Some(OsHint::Linux));
    assert_eq!(bsd.services, vec!["ssh".to_string()]);
    assert_eq!(bsd.ports, vec![22]);
}

#[test]
fn parser_can_include_mobile_peers_and_self() {
    let (records, status) = parse_tailscale_status_json_with_options(
        RUNNING_PEERS_JSON,
        TailscaleParseOptions {
            show_mobile_peers: true,
            include_self: true,
        },
    );

    assert_eq!(status.device_count, 8);
    assert_eq!(records.len(), 8);

    let self_peer = record_by_key(&records, "nSELFEXAMPLE1");
    assert_eq!(self_peer.hostname.as_deref(), Some("local-pc"));
    assert!(self_peer.services.iter().any(|service| service == "self"));

    let ios = record_by_key(&records, "nIOSEXAMPLE01");
    assert_eq!(ios.os_hint, Some(OsHint::Other));
    assert_eq!(ios.dns_name.as_deref(), Some("iphone.example.ts.net"));

    let android = record_by_key(&records, "nANDROID00001");
    assert!(!android.online);
    assert_eq!(android.last_seen_at, Some(1_717_230_600_250));
}

#[test]
fn parser_reports_logged_out_and_stopped_states() {
    let needs_login = r#"{
      "BackendState": "NeedsLogin",
      "AuthURL": "https://login.example.com/oauth",
      "Peer": {}
    }"#;
    let (records, status) = parse_tailscale_status_json(needs_login, false);
    assert!(records.is_empty());
    assert!(!status.available);
    assert_eq!(status.device_count, 0);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale is installed but needs login.")
    );

    let stopped = r#"{ "BackendState": "Stopped" }"#;
    let (records, status) = parse_tailscale_status_json(stopped, false);
    assert!(records.is_empty());
    assert!(!status.available);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale is installed but stopped.")
    );

    let no_state = r#"{ "BackendState": "NoState" }"#;
    let (records, status) = parse_tailscale_status_json(no_state, true);
    assert!(records.is_empty());
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale is installed but has no backend state.")
    );
}

#[test]
fn parser_handles_invalid_json_without_panicking() {
    let (records, status) = parse_tailscale_status_json("{not-json", false);
    assert!(records.is_empty());
    assert!(!status.available);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale status JSON could not be parsed.")
    );
}

#[test]
fn find_tailscale_binary_returns_existing_file_when_present() {
    if let Some(path) = find_tailscale_binary() {
        assert!(path.is_file(), "lookup returned a missing path");
    }
}

#[tokio::test]
async fn discover_tailscale_cli_never_panics() {
    let (records, status) = discover_tailscale_cli(false).await;
    assert_eq!(status.source, DeviceSource::Tailscale);
    assert_eq!(status.device_count, records.len() as u32);
    for record in &records {
        assert_eq!(record.source, DeviceSource::Tailscale);
        assert!(!record.source_key.is_empty());
    }
}
