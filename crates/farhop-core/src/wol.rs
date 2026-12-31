//! Wake-on-LAN magic packet sender and wait-until-online helper.

use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use tokio::net::TcpStream;
use tokio::time::{sleep, timeout};

use crate::protocols::{has_control_char, normalize_mac_address};

/// Default Wake-on-LAN UDP port.
pub const DEFAULT_WOL_PORT: u16 = 9;

/// Default Wake-on-LAN limited broadcast address.
pub const DEFAULT_WOL_BROADCAST: &str = "255.255.255.255";

/// Length of a standard Wake-on-LAN magic packet.
pub const MAGIC_PACKET_LEN: usize = 102;

/// Failures while parsing a MAC address or sending a magic packet.
#[derive(Debug, thiserror::Error)]
pub enum WolError {
    /// MAC address failed Farhop normalization.
    #[error("invalid MAC address")]
    InvalidMacAddress,
    /// Broadcast or target address is not a valid IP.
    #[error("invalid broadcast address")]
    InvalidBroadcastAddress,
    /// UDP port is zero or otherwise unusable.
    #[error("invalid Wake-on-LAN port")]
    InvalidPort,
    /// Underlying UDP socket failure.
    #[error("wake-on-lan io error: {0}")]
    Io(#[from] std::io::Error),
    /// The UDP datagram was not sent in full.
    #[error("incomplete Wake-on-LAN send")]
    IncompleteSend,
}

/// Parses a MAC address into six bytes using [`normalize_mac_address`].
pub fn parse_mac_bytes(value: &str) -> Result<[u8; 6], WolError> {
    let normalized = normalize_mac_address(value).ok_or(WolError::InvalidMacAddress)?;
    let mut bytes = [0u8; 6];
    for (index, part) in normalized.split(':').enumerate() {
        bytes[index] = u8::from_str_radix(part, 16).map_err(|_| WolError::InvalidMacAddress)?;
    }
    Ok(bytes)
}

/// Builds a 102-byte magic packet: 6 bytes of `0xFF` plus 16 copies of `mac`.
pub fn build_magic_packet(mac: [u8; 6]) -> [u8; MAGIC_PACKET_LEN] {
    let mut packet = [0u8; MAGIC_PACKET_LEN];
    packet[..6].fill(0xFF);
    for copy in 0..16 {
        let start = 6 + copy * 6;
        packet[start..start + 6].copy_from_slice(&mac);
    }
    packet
}

/// Sends a magic packet to `broadcast_addr:port`.
///
/// Defaults are `255.255.255.255` and UDP port 9. The broadcast address must
/// parse as an IP. The socket enables `SO_BROADCAST` before sending.
pub fn send_magic_packet(
    mac: &str,
    broadcast_addr: Option<&str>,
    port: Option<u16>,
) -> Result<(), WolError> {
    let mac_bytes = parse_mac_bytes(mac)?;
    let target = resolve_wol_target(broadcast_addr, port)?;
    send_magic_packet_to_socket_addr(mac_bytes, target)
}

/// Sends a magic packet to an exact [`SocketAddr`].
///
/// This helper is intended for deterministic loopback tests and directed sends.
pub fn send_magic_packet_to_socket_addr(mac: [u8; 6], target: SocketAddr) -> Result<(), WolError> {
    if target.port() == 0 {
        return Err(WolError::InvalidPort);
    }
    let packet = build_magic_packet(mac);
    let bind_addr = if target.is_ipv4() {
        "0.0.0.0:0"
    } else {
        "[::]:0"
    };
    let socket = UdpSocket::bind(bind_addr)?;
    socket.set_broadcast(true)?;
    let sent = socket.send_to(&packet, target)?;
    if sent != MAGIC_PACKET_LEN {
        return Err(WolError::IncompleteSend);
    }
    Ok(())
}

/// Polls a TCP port until it accepts a connection or `timeout` elapses.
///
/// Used by optional "Wait and Connect" after Wake-on-LAN.
pub async fn wait_until_online(
    host: &str,
    port: u16,
    timeout_duration: Duration,
    poll_interval: Duration,
) -> bool {
    if port == 0 || host.trim().is_empty() || has_control_char(host) {
        return false;
    }
    let deadline = Instant::now() + timeout_duration;
    let interval = if poll_interval.is_zero() {
        Duration::from_millis(50)
    } else {
        poll_interval
    };
    let connect_timeout = interval.min(Duration::from_millis(1500));

    loop {
        if tcp_port_open(host, port, connect_timeout).await {
            return true;
        }
        let now = Instant::now();
        if now >= deadline {
            return false;
        }
        let remaining = deadline.saturating_duration_since(now);
        sleep(interval.min(remaining)).await;
        if Instant::now() >= deadline {
            return false;
        }
    }
}

fn resolve_wol_target(
    broadcast_addr: Option<&str>,
    port: Option<u16>,
) -> Result<SocketAddr, WolError> {
    let raw = broadcast_addr.unwrap_or(DEFAULT_WOL_BROADCAST).trim();
    if raw.is_empty() || has_control_char(raw) || raw.starts_with('-') {
        return Err(WolError::InvalidBroadcastAddress);
    }
    let ip: IpAddr = raw.parse().map_err(|_| WolError::InvalidBroadcastAddress)?;
    let port = match port {
        Some(0) => return Err(WolError::InvalidPort),
        Some(value) => value,
        None => DEFAULT_WOL_PORT,
    };
    Ok(SocketAddr::new(ip, port))
}

async fn tcp_port_open(host: &str, port: u16, connect_timeout: Duration) -> bool {
    let target = crate::protocols::format_host_for_authority(host, Some(port));
    matches!(
        timeout(connect_timeout, TcpStream::connect(target)).await,
        Ok(Ok(_))
    )
}
