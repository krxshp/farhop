use std::time::Duration;

use farhop_core::model::OnlineStatus;
use farhop_core::status::{
    probe_host_ports, probe_ports, probe_single_host_ports, StatusChecker, StatusQuery,
    DEFAULT_PROBE_TIMEOUT, REMOTE_PROBE_PORTS,
};
use farhop_core::wol::{
    build_magic_packet, parse_mac_bytes, send_magic_packet, send_magic_packet_to_socket_addr,
    wait_until_online, WolError, DEFAULT_WOL_PORT, MAGIC_PACKET_LEN,
};
use farhop_core::Protocol;
use tokio::net::{TcpListener, UdpSocket};

const SYNTHETIC_MAC: &str = "AA:BB:CC:DD:EE:FF";
const SYNTHETIC_MAC_BYTES: [u8; 6] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF];

#[test]
fn magic_packet_is_102_bytes_of_ff_prefix_and_mac_repeats() {
    let packet = build_magic_packet(SYNTHETIC_MAC_BYTES);
    assert_eq!(packet.len(), MAGIC_PACKET_LEN);
    assert_eq!(&packet[..6], &[0xFF; 6]);
    for copy in 0..16 {
        let start = 6 + copy * 6;
        assert_eq!(&packet[start..start + 6], &SYNTHETIC_MAC_BYTES);
    }
}

#[test]
fn parse_mac_bytes_accepts_normalized_forms_and_rejects_invalid() {
    assert_eq!(parse_mac_bytes(SYNTHETIC_MAC).unwrap(), SYNTHETIC_MAC_BYTES);
    assert_eq!(
        parse_mac_bytes("aa-bb-cc-dd-ee-ff").unwrap(),
        SYNTHETIC_MAC_BYTES
    );
    assert_eq!(
        parse_mac_bytes("aabbccddeeff").unwrap(),
        SYNTHETIC_MAC_BYTES
    );
    assert!(matches!(
        parse_mac_bytes("aa:bb:cc:dd:ee"),
        Err(WolError::InvalidMacAddress)
    ));
    assert!(matches!(
        parse_mac_bytes("gg:bb:cc:dd:ee:ff"),
        Err(WolError::InvalidMacAddress)
    ));
    assert!(matches!(
        parse_mac_bytes(""),
        Err(WolError::InvalidMacAddress)
    ));
}

#[test]
fn send_magic_packet_rejects_invalid_mac_and_broadcast() {
    assert!(matches!(
        send_magic_packet("not-a-mac", None, None),
        Err(WolError::InvalidMacAddress)
    ));
    assert!(matches!(
        send_magic_packet(SYNTHETIC_MAC, Some("not-an-ip"), None),
        Err(WolError::InvalidBroadcastAddress)
    ));
    assert!(matches!(
        send_magic_packet(SYNTHETIC_MAC, Some(""), None),
        Err(WolError::InvalidBroadcastAddress)
    ));
    assert!(matches!(
        send_magic_packet(SYNTHETIC_MAC, None, Some(0)),
        Err(WolError::InvalidPort)
    ));
    assert_eq!(DEFAULT_WOL_PORT, 9);
}

#[tokio::test]
async fn loopback_udp_receives_exact_magic_packet() {
    let receiver = UdpSocket::bind("127.0.0.1:0")
        .await
        .expect("bind loopback udp");
    let target = receiver.local_addr().expect("loopback addr");
    send_magic_packet_to_socket_addr(SYNTHETIC_MAC_BYTES, target).expect("send magic packet");

    let mut buf = [0u8; 128];
    let (len, from) = tokio::time::timeout(Duration::from_secs(2), receiver.recv_from(&mut buf))
        .await
        .expect("recv timed out")
        .expect("recv magic packet");
    assert_eq!(len, MAGIC_PACKET_LEN);
    assert_eq!(&buf[..len], &build_magic_packet(SYNTHETIC_MAC_BYTES));
    assert_eq!(from.ip().to_string(), "127.0.0.1");
}

fn lan_query(device_id: &str, host: &str, port: u16) -> StatusQuery {
    StatusQuery {
        device_id: device_id.to_string(),
        tailscale_only: false,
        tailscale_online: None,
        host: Some(host.to_string()),
        port: Some(port),
    }
}

fn unused_loopback_port() -> u16 {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("bind unused port");
    let port = listener.local_addr().expect("unused addr").port();
    drop(listener);
    port
}

#[tokio::test]
async fn status_checker_marks_listening_port_online_and_closed_port_offline() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind status listener");
    let open_port = listener.local_addr().expect("listener addr").port();
    let closed_port = unused_loopback_port();

    let checker = StatusChecker::new();
    let results = checker
        .check_devices(
            &[
                lan_query("dev-online", "127.0.0.1", open_port),
                lan_query("dev-offline", "127.0.0.1", closed_port),
            ],
            true,
        )
        .await;

    assert_eq!(results.get("dev-online"), Some(&OnlineStatus::Online));
    assert_eq!(results.get("dev-offline"), Some(&OnlineStatus::Offline));
}

#[tokio::test]
async fn status_checker_respects_ttl_cache() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind cache listener");
    let port = listener.local_addr().expect("cache addr").port();
    let checker = StatusChecker::with_config(DEFAULT_PROBE_TIMEOUT, Duration::from_millis(250), 16);

    let first = checker
        .check_devices(&[lan_query("dev-cache", "127.0.0.1", port)], true)
        .await;
    assert_eq!(first.get("dev-cache"), Some(&OnlineStatus::Online));

    drop(listener);

    let cached = checker
        .check_devices(&[lan_query("dev-cache", "127.0.0.1", port)], true)
        .await;
    assert_eq!(cached.get("dev-cache"), Some(&OnlineStatus::Online));

    tokio::time::sleep(Duration::from_millis(300)).await;

    let expired = checker
        .check_devices(&[lan_query("dev-cache", "127.0.0.1", port)], true)
        .await;
    assert_eq!(expired.get("dev-cache"), Some(&OnlineStatus::Offline));
}

#[tokio::test]
async fn status_checker_skips_tcp_for_tailscale_peers_with_online_state() {
    let closed_port = unused_loopback_port();
    let checker = StatusChecker::new();
    let results = checker
        .check_devices(
            &[StatusQuery {
                device_id: "ts-peer".to_string(),
                tailscale_only: true,
                tailscale_online: Some(true),
                host: Some("127.0.0.1".to_string()),
                port: Some(closed_port),
            }],
            true,
        )
        .await;

    // A TCP probe of the closed port would report Offline. Tailscale said Online.
    assert_eq!(results.get("ts-peer"), Some(&OnlineStatus::Online));

    let offline = checker
        .check_devices(
            &[StatusQuery {
                device_id: "ts-offline".to_string(),
                tailscale_only: true,
                tailscale_online: Some(false),
                host: Some("127.0.0.1".to_string()),
                port: Some(closed_port),
            }],
            true,
        )
        .await;
    assert_eq!(offline.get("ts-offline"), Some(&OnlineStatus::Offline));
}

#[tokio::test]
async fn status_checker_returns_unknown_when_lan_status_disabled() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind disabled listener");
    let port = listener.local_addr().expect("disabled addr").port();
    let checker = StatusChecker::new();
    let results = checker
        .check_devices(&[lan_query("dev-disabled", "127.0.0.1", port)], false)
        .await;
    assert_eq!(results.get("dev-disabled"), Some(&OnlineStatus::Unknown));
}

#[tokio::test]
async fn probe_host_ports_is_opt_in_and_single_host_detects_open_ports() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind probe listener");
    let open_port = listener.local_addr().expect("probe addr").port();

    let disabled = probe_host_ports("127.0.0.1", false).await;
    assert!(disabled.is_empty());

    let custom = probe_ports(
        "127.0.0.1",
        &[
            (open_port, Protocol::Ssh),
            (unused_loopback_port(), Protocol::Rdp),
        ],
        DEFAULT_PROBE_TIMEOUT,
    )
    .await;
    assert_eq!(custom, vec![(open_port, Protocol::Ssh)]);

    let closed_host = probe_single_host_ports("192.0.2.1").await;
    assert!(closed_host.is_empty());

    assert_eq!(
        REMOTE_PROBE_PORTS,
        [
            (3389, Protocol::Rdp),
            (22, Protocol::Ssh),
            (5900, Protocol::Vnc),
            (21118, Protocol::RustDesk),
        ]
    );
}

#[tokio::test]
async fn wait_until_online_detects_listener_and_times_out_when_closed() {
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .expect("bind wait listener");
    let open_port = listener.local_addr().expect("wait addr").port();
    assert!(
        wait_until_online(
            "127.0.0.1",
            open_port,
            Duration::from_secs(2),
            Duration::from_millis(50),
        )
        .await
    );

    let closed_port = unused_loopback_port();
    assert!(
        !wait_until_online(
            "127.0.0.1",
            closed_port,
            Duration::from_millis(250),
            Duration::from_millis(50),
        )
        .await
    );
}
