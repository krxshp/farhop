//! Protocol validators, URI builders, `.rdp` codec, and direct-query parsing.

use crate::model::{Protocol, RustDeskUriStyle};

/// Typed protocol validation and build errors with user-facing messages.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ProtocolError {
    #[error("Invalid port")]
    InvalidPort,
    #[error("Invalid SSH host")]
    InvalidSshHost,
    #[error("Invalid SSH username")]
    InvalidSshUsername,
    #[error("Invalid VNC host")]
    InvalidVncHost,
    #[error("Invalid VNC username")]
    InvalidVncUsername,
    #[error("Invalid RDP host")]
    InvalidRdpHost,
    #[error("Invalid RDP port")]
    InvalidRdpPort,
    #[error("Invalid RDP username")]
    InvalidRdpUsername,
    #[error("Invalid RustDesk target")]
    InvalidRustDeskTarget,
    #[error("Invalid AnyDesk ID or alias")]
    InvalidAnyDeskTarget,
    #[error("SSH username is not shell-safe")]
    UnsafeSshUsername,
}

/// A target typed or pasted into the Quick Switcher.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectConnection {
    pub label: String,
    pub protocol: Protocol,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
    pub rustdesk_id: Option<String>,
    pub anydesk_id: Option<String>,
    pub custom_url: Option<String>,
}

/// Fields extracted from an `.rdp` or `.rdpw` profile.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RdpFileFields {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
}

impl DirectConnection {
    fn new(label: impl Into<String>, protocol: Protocol) -> Self {
        Self {
            label: label.into(),
            protocol,
            host: None,
            port: None,
            username: None,
            rustdesk_id: None,
            anydesk_id: None,
            custom_url: None,
        }
    }
}

/// Returns true when `value` contains a C0 control character or DEL.
pub fn has_control_char(value: &str) -> bool {
    value.chars().any(|ch| {
        let code = ch as u32;
        code < 0x20 || code == 0x7f
    })
}

/// Maps protocol aliases such as `windows`, `rd`, and `screen` to a [`Protocol`].
pub fn normalize_protocol(value: &str) -> Option<Protocol> {
    let raw = value.trim().to_ascii_lowercase();
    if raw.is_empty() {
        return None;
    }
    match raw.as_str() {
        "rdp" | "windows" | "mstsc" => Some(Protocol::Rdp),
        "rustdesk" | "rd" => Some(Protocol::RustDesk),
        "anydesk" | "ad" => Some(Protocol::AnyDesk),
        "ssh" => Some(Protocol::Ssh),
        "vnc" | "screen" | "screensharing" => Some(Protocol::Vnc),
        "url" | "custom" => Some(Protocol::Url),
        _ => None,
    }
}

/// Human-readable protocol name used in labels and badges.
pub fn protocol_label(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rdp => "RDP",
        Protocol::RustDesk => "RustDesk",
        Protocol::AnyDesk => "AnyDesk",
        Protocol::Ssh => "SSH",
        Protocol::Vnc => "VNC",
        Protocol::Url => "URL",
    }
}

/// Input accepted by [`normalize_port`].
pub trait PortInput {
    fn normalize_port_value(self) -> Option<u16>;
}

impl PortInput for u16 {
    fn normalize_port_value(self) -> Option<u16> {
        if self == 0 {
            None
        } else {
            Some(self)
        }
    }
}

impl PortInput for u32 {
    fn normalize_port_value(self) -> Option<u16> {
        if (1..=65535).contains(&self) {
            Some(self as u16)
        } else {
            None
        }
    }
}

impl PortInput for i32 {
    fn normalize_port_value(self) -> Option<u16> {
        u32::try_from(self)
            .ok()
            .and_then(PortInput::normalize_port_value)
    }
}

impl PortInput for &str {
    fn normalize_port_value(self) -> Option<u16> {
        let raw = self.trim();
        if raw.is_empty() || raw.len() > 5 || !raw.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        raw.parse::<u32>()
            .ok()
            .and_then(PortInput::normalize_port_value)
    }
}

impl PortInput for String {
    fn normalize_port_value(self) -> Option<u16> {
        self.as_str().normalize_port_value()
    }
}

/// Normalizes a TCP/UDP port from a `u16` or decimal string. Valid range is 1..=65535.
pub fn normalize_port(value: impl PortInput) -> Option<u16> {
    value.normalize_port_value()
}

/// Trims a username and rejects empty, overlong, or control-character values.
pub fn normalize_username(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || raw.chars().count() > 64 || has_control_char(raw) {
        return None;
    }
    Some(raw.to_string())
}

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn is_nickname_char(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '.' | '_' | ':' | '-')
}

/// Trims, collapses whitespace, and lowercases a nickname (1..=40 chars).
pub fn normalize_nickname(value: &str) -> Option<String> {
    let nickname = collapse_whitespace(value.trim()).to_ascii_lowercase();
    if nickname.is_empty() || nickname.chars().count() > 40 {
        return None;
    }
    let mut chars = nickname.chars();
    let first = chars.next()?;
    if !first.is_ascii_alphanumeric() {
        return None;
    }
    if !nickname.chars().all(is_nickname_char) {
        return None;
    }
    Some(nickname)
}

/// Trims and collapses whitespace in a tag (1..=24 chars, no control characters).
pub fn normalize_tag(value: &str) -> Option<String> {
    let tag = collapse_whitespace(value.trim());
    if tag.is_empty() || tag.chars().count() > 24 || has_control_char(&tag) {
        return None;
    }
    Some(tag)
}

fn is_valid_ipv4(value: &str) -> bool {
    let parts: Vec<&str> = value.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|part| {
        if part.is_empty() || part.len() > 3 || !part.bytes().all(|b| b.is_ascii_digit()) {
            return false;
        }
        part.parse::<u16>().map(|n| n <= 255).unwrap_or(false)
    })
}

fn is_valid_ipv6(value: &str) -> bool {
    if !value.contains(':') || value.contains(":::") {
        return false;
    }
    if !value
        .chars()
        .all(|ch| ch.is_ascii_hexdigit() || ch == ':' || ch == '.')
    {
        return false;
    }
    url::Url::parse(&format!("http://[{value}]/")).is_ok()
}

fn is_hostname_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    if bytes.is_empty() || bytes.len() > 63 {
        return false;
    }
    let first = bytes[0];
    let last = bytes[bytes.len() - 1];
    if !first.is_ascii_alphanumeric() || !last.is_ascii_alphanumeric() {
        return false;
    }
    bytes
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || *b == b'-')
}

fn is_valid_hostname(value: &str) -> bool {
    if value.is_empty() || value.len() > 253 || value.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = value.split('.').collect();
    if labels
        .iter()
        .all(|label| !label.is_empty() && label.bytes().all(|b| b.is_ascii_digit()))
    {
        return is_valid_ipv4(value);
    }
    labels.iter().all(|label| is_hostname_label(label))
}

fn contains_whitespace(value: &str) -> bool {
    value.chars().any(char::is_whitespace)
}

/// Splits `host`, `host:port`, `[ipv6]`, or `[ipv6]:port` into a host and optional port.
pub fn split_host_and_port(value: &str) -> Option<(String, Option<u16>)> {
    let raw = value.trim();
    if raw.is_empty() || contains_whitespace(raw) || has_control_char(raw) || raw.starts_with('-') {
        return None;
    }

    if raw.starts_with('[') {
        let end = raw.find(']')?;
        if end <= 1 {
            return None;
        }
        let ipv6 = &raw[1..end];
        if !is_valid_ipv6(ipv6) {
            return None;
        }
        let rest = &raw[end + 1..];
        if rest.is_empty() {
            return Some((ipv6.to_string(), None));
        }
        if !rest.starts_with(':') {
            return None;
        }
        let port = normalize_port(&rest[1..])?;
        return Some((ipv6.to_string(), Some(port)));
    }

    let first_colon = raw.find(':');
    let last_colon = raw.rfind(':');
    if first_colon.is_some() && first_colon != last_colon {
        return if is_valid_ipv6(raw) {
            Some((raw.to_string(), None))
        } else {
            None
        };
    }

    if let Some(colon) = first_colon {
        let host = &raw[..colon];
        let port = normalize_port(&raw[colon + 1..])?;
        if !is_valid_ipv4(host) && !is_valid_hostname(host) {
            return None;
        }
        return Some((host.to_string(), Some(port)));
    }

    if is_valid_ipv4(raw) || is_valid_hostname(raw) {
        Some((raw.to_string(), None))
    } else {
        None
    }
}

/// Returns true when [`split_host_and_port`] accepts the value.
pub fn is_valid_host(value: &str) -> bool {
    split_host_and_port(value).is_some()
}

/// Trims a host or `host:port` value and returns it when valid.
pub fn normalize_host(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() {
        return None;
    }
    if is_valid_host(raw) {
        Some(raw.to_string())
    } else {
        None
    }
}

fn is_ssh_alias(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty() || bytes.len() > 253 {
        return false;
    }
    let is_edge = |b: u8| b.is_ascii_alphanumeric() || b == b'_';
    let is_mid = |b: u8| is_edge(b) || b == b'.' || b == b'-';
    if bytes.len() == 1 {
        return is_edge(bytes[0]);
    }
    is_edge(bytes[0])
        && is_edge(bytes[bytes.len() - 1])
        && bytes[1..bytes.len() - 1].iter().all(|b| is_mid(*b))
}

/// Accepts a valid host or an SSH config alias without `..` or a leading `-`.
pub fn normalize_ssh_destination(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || contains_whitespace(raw) || has_control_char(raw) || raw.starts_with('-') {
        return None;
    }
    if split_host_and_port(raw).is_some() {
        return Some(raw.to_string());
    }
    if is_ssh_alias(raw) && !raw.contains("..") {
        return Some(raw.to_string());
    }
    None
}

fn strip_ascii_spaces(value: &str) -> String {
    value.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn is_numeric_id(value: &str) -> bool {
    let len = value.len();
    (6..=12).contains(&len) && value.bytes().all(|b| b.is_ascii_digit())
}

/// Accepts a 6-12 digit RustDesk ID (spaces ignored) or a valid host/IP.
pub fn normalize_rustdesk_target(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || has_control_char(raw) {
        return None;
    }
    let compact = strip_ascii_spaces(raw);
    if is_numeric_id(&compact) {
        return Some(compact);
    }
    normalize_host(raw)
}

fn is_anydesk_alias(value: &str) -> bool {
    let Some((name, namespace)) = value.split_once('@') else {
        return false;
    };
    if name.is_empty() || namespace.is_empty() || namespace.contains('@') {
        return false;
    }
    let valid_part = |part: &str| {
        let bytes = part.as_bytes();
        if bytes.is_empty() || bytes.len() > 64 {
            return false;
        }
        if !bytes[0].is_ascii_alphanumeric() {
            return false;
        }
        bytes
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'.' | b'_' | b'-'))
    };
    valid_part(name) && valid_part(namespace)
}

/// Accepts a 6-12 digit AnyDesk ID (spaces ignored) or a `name@namespace` alias.
pub fn normalize_anydesk_target(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || has_control_char(raw) {
        return None;
    }
    let compact = strip_ascii_spaces(raw);
    if is_numeric_id(&compact) {
        return Some(compact);
    }
    if !contains_whitespace(raw) && is_anydesk_alias(raw) {
        return Some(raw.to_string());
    }
    None
}

fn rdp_profile_extension(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    lower.ends_with(".rdp") || lower.ends_with(".rdpw")
}

/// Returns true when `value` is a `.rdp` or `.rdpw` path with no control characters.
pub fn is_rdp_profile_path(value: &str) -> bool {
    let raw = value.trim();
    !raw.is_empty() && !has_control_char(raw) && rdp_profile_extension(raw)
}

/// Trims an `.rdp`/`.rdpw` profile path when it is valid.
pub fn normalize_rdp_profile_path(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || !is_rdp_profile_path(raw) {
        return None;
    }
    Some(raw.to_string())
}

fn scheme_prefix(value: &str) -> Option<&str> {
    let bytes = value.as_bytes();
    if bytes.is_empty() || !bytes[0].is_ascii_alphabetic() {
        return None;
    }
    let mut i = 1;
    while i < bytes.len() {
        let b = bytes[i];
        if b == b':' {
            return Some(&value[..=i]);
        }
        if !(b.is_ascii_alphanumeric() || matches!(b, b'+' | b'.' | b'-')) {
            return None;
        }
        i += 1;
    }
    None
}

fn is_blocked_scheme(scheme: &str) -> bool {
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "javascript:" | "data:" | "vbscript:" | "file:"
    )
}

/// Accepts a custom remote URL with a scheme, blocking unsafe schemes.
pub fn normalize_custom_url(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || contains_whitespace(raw) || has_control_char(raw) {
        return None;
    }
    let scheme = scheme_prefix(raw)?;
    if is_blocked_scheme(scheme) {
        return None;
    }
    Some(raw.to_string())
}

fn query_has_secret_param(query: &str) -> bool {
    query.split('&').any(|pair| {
        let key = pair
            .split('=')
            .next()
            .unwrap_or("")
            .trim()
            .to_ascii_lowercase();
        matches!(
            key.as_str(),
            "password" | "passwd" | "pass" | "token" | "apikey" | "api_key" | "api-key" | "secret"
        )
    })
}

/// Returns true when a custom URL appears to embed a password or token.
///
/// This is a non-blocking warning for the UI. Farhop still refuses to store passwords.
pub fn custom_url_has_embedded_secret_warning(value: &str) -> bool {
    let raw = value.trim();
    if raw.is_empty() {
        return false;
    }

    if let Ok(parsed) = url::Url::parse(raw) {
        if !parsed.username().is_empty() && parsed.password().is_some() {
            return true;
        }
        if let Some(query) = parsed.query() {
            if query_has_secret_param(query) {
                return true;
            }
        }
    }

    if let Some(scheme_end) = raw.find("://") {
        let rest = &raw[scheme_end + 3..];
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if let Some(at) = authority.rfind('@') {
            if authority[..at].contains(':') {
                return true;
            }
        }
    } else if let Some(at) = raw.find('@') {
        if let Some(scheme) = scheme_prefix(raw) {
            let userinfo = &raw[scheme.len()..at];
            if userinfo.contains(':') && !userinfo.contains('/') {
                return true;
            }
        }
    }

    if let Some(query_start) = raw.find('?') {
        let query = raw[query_start + 1..].split('#').next().unwrap_or("");
        if query_has_secret_param(query) {
            return true;
        }
    }

    false
}

fn is_mac_hex_pair(pair: &str) -> bool {
    pair.len() == 2 && pair.bytes().all(|b| b.is_ascii_hexdigit())
}

/// Normalizes a MAC address to canonical uppercase colon-separated form.
pub fn normalize_mac_address(value: &str) -> Option<String> {
    let raw = value.trim();
    if raw.is_empty() || has_control_char(raw) {
        return None;
    }

    let hex = if raw.contains(':') || raw.contains('-') {
        let sep = if raw.contains(':') { ':' } else { '-' };
        if raw.contains(if sep == ':' { '-' } else { ':' }) {
            return None;
        }
        let parts: Vec<&str> = raw.split(sep).collect();
        if parts.len() != 6 || !parts.iter().all(|part| is_mac_hex_pair(part)) {
            return None;
        }
        parts.concat()
    } else if raw.len() == 12 && raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        raw.to_string()
    } else {
        return None;
    };

    let upper = hex.to_ascii_uppercase();
    Some(format!(
        "{}:{}:{}:{}:{}:{}",
        &upper[0..2],
        &upper[2..4],
        &upper[4..6],
        &upper[6..8],
        &upper[8..10],
        &upper[10..12]
    ))
}

/// Formats a host and optional port for a URI authority, bracketing IPv6.
pub fn format_host_for_authority(host: &str, port: Option<u16>) -> String {
    let parsed = split_host_and_port(host);
    let bare_host = parsed.as_ref().map(|(h, _)| h.as_str()).unwrap_or(host);
    let effective_port = port.or_else(|| parsed.as_ref().and_then(|(_, p)| *p));
    let bracketed = if bare_host.contains(':') {
        format!("[{bare_host}]")
    } else {
        bare_host.to_string()
    };
    match effective_port {
        Some(port) => format!("{bracketed}:{port}"),
        None => bracketed,
    }
}

/// Resolves a RustDesk launch target from an ID and optional host/port.
pub fn rustdesk_launch_target(
    rustdesk_id: Option<&str>,
    host: Option<&str>,
    port: Option<u16>,
) -> Option<String> {
    let base = rustdesk_id
        .and_then(normalize_rustdesk_target)
        .or_else(|| host.and_then(normalize_rustdesk_target))?;
    if is_numeric_id(&base) {
        return Some(base);
    }
    let Some((parsed_host, parsed_port)) = split_host_and_port(&base) else {
        return Some(base);
    };
    let effective = port.or(parsed_port);
    Some(match effective {
        Some(port) => format_host_for_authority(&parsed_host, Some(port)),
        None => parsed_host,
    })
}

/// Builds a `rustdesk://` URL in the requested URI style.
pub fn build_rustdesk_url(target: &str, style: RustDeskUriStyle) -> Result<String, ProtocolError> {
    let normalized =
        normalize_rustdesk_target(target).ok_or(ProtocolError::InvalidRustDeskTarget)?;
    Ok(match style {
        RustDeskUriStyle::Direct => format!("rustdesk://{normalized}"),
        RustDeskUriStyle::ConnectionNew => format!("rustdesk://connection/new/{normalized}"),
    })
}

/// Builds an `anydesk:` URL from an ID or alias.
pub fn build_anydesk_url(target: &str) -> Result<String, ProtocolError> {
    let normalized = normalize_anydesk_target(target).ok_or(ProtocolError::InvalidAnyDeskTarget)?;
    Ok(format!("anydesk:{normalized}"))
}

fn parse_ssh_destination(host: &str) -> Result<(String, Option<u16>), ProtocolError> {
    let destination = normalize_ssh_destination(host).ok_or(ProtocolError::InvalidSshHost)?;
    Ok(split_host_and_port(&destination).unwrap_or((destination, None)))
}

fn encode_uri_component(value: &str) -> String {
    let mut out = String::new();
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z'
            | b'a'..=b'z'
            | b'0'..=b'9'
            | b'-'
            | b'_'
            | b'.'
            | b'!'
            | b'~'
            | b'*'
            | b'\''
            | b'('
            | b')' => out.push(*byte as char),
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

fn decode_uri_component(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return None;
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).ok()?;
            let decoded = u8::from_str_radix(hex, 16).ok()?;
            out.push(decoded);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// OpenSSH default port. Farhop leaves this omitted so aliases keep SSH config.
pub const DEFAULT_SSH_PORT: u16 = 22;

/// Returns a port only when launch or copy should pass it to OpenSSH.
///
/// Default port 22 stays omitted so `ssh lab-jump` can keep Host, User,
/// IdentityFile, ProxyJump, and Port from SSH config. A custom port such as
/// 2222 is still returned.
pub fn ssh_port_for_cli(port: Option<u16>) -> Option<u16> {
    match port {
        Some(DEFAULT_SSH_PORT) | None => None,
        other => other,
    }
}

/// Builds an `ssh://` URL. Usernames are percent-encoded.
pub fn build_ssh_url(
    host: &str,
    username: Option<&str>,
    port: Option<u16>,
) -> Result<String, ProtocolError> {
    let (parsed_host, parsed_port) = parse_ssh_destination(host)?;
    let username = match username {
        Some(value) if !value.is_empty() => {
            Some(normalize_username(value).ok_or(ProtocolError::InvalidSshUsername)?)
        }
        _ => None,
    };
    let auth = username
        .as_deref()
        .map(|user| format!("{}@", encode_uri_component(user)))
        .unwrap_or_default();
    let effective_port = port.or(parsed_port);
    if let Some(port) = effective_port {
        normalize_port(port).ok_or(ProtocolError::InvalidPort)?;
    }
    Ok(format!(
        "ssh://{auth}{}",
        format_host_for_authority(&parsed_host, ssh_port_for_cli(effective_port))
    ))
}

fn is_shell_safe_username(username: &str) -> bool {
    let bytes = username.as_bytes();
    if bytes.is_empty() {
        return false;
    }
    let first = bytes[0];
    if !(first.is_ascii_alphanumeric() || first == b'_') {
        return false;
    }
    bytes[1..]
        .iter()
        .all(|b| b.is_ascii_alphanumeric() || matches!(*b, b'_' | b'.' | b'-'))
}

/// Builds a copyable `ssh` command when the username is absent or shell-safe.
pub fn build_ssh_command(
    host: &str,
    username: Option<&str>,
    port: Option<u16>,
) -> Result<String, ProtocolError> {
    let (parsed_host, parsed_port) = parse_ssh_destination(host)?;
    let username = match username {
        Some(value) if !value.is_empty() => {
            let normalized = normalize_username(value).ok_or(ProtocolError::InvalidSshUsername)?;
            if !is_shell_safe_username(&normalized) {
                return Err(ProtocolError::UnsafeSshUsername);
            }
            Some(normalized)
        }
        _ => None,
    };
    let effective_port = port.or(parsed_port);
    if let Some(port) = effective_port {
        normalize_port(port).ok_or(ProtocolError::InvalidPort)?;
    }
    let target = match username {
        Some(user) => format!("{user}@{parsed_host}"),
        None => parsed_host,
    };
    Ok(match ssh_port_for_cli(effective_port) {
        Some(port) => format!("ssh -p {port} {target}"),
        None => format!("ssh {target}"),
    })
}

/// Builds a `vnc://` URL. Usernames are percent-encoded.
pub fn build_vnc_url(
    host: &str,
    username: Option<&str>,
    port: Option<u16>,
) -> Result<String, ProtocolError> {
    let (parsed_host, parsed_port) =
        split_host_and_port(host).ok_or(ProtocolError::InvalidVncHost)?;
    let username = match username {
        Some(value) if !value.is_empty() => {
            Some(normalize_username(value).ok_or(ProtocolError::InvalidVncUsername)?)
        }
        _ => None,
    };
    let auth = username
        .as_deref()
        .map(|user| format!("{}@", encode_uri_component(user)))
        .unwrap_or_default();
    let effective_port = port.or(parsed_port);
    if let Some(port) = effective_port {
        normalize_port(port).ok_or(ProtocolError::InvalidPort)?;
    }
    Ok(format!(
        "vnc://{auth}{}",
        format_host_for_authority(&parsed_host, effective_port)
    ))
}

/// Builds `.rdp` file contents. Never writes a password.
pub fn build_rdp_file_content(
    host: &str,
    port: Option<u16>,
    username: Option<&str>,
) -> Result<String, ProtocolError> {
    let (parsed_host, parsed_port) =
        split_host_and_port(host).ok_or(ProtocolError::InvalidRdpHost)?;
    let effective_port = match port {
        Some(value) => Some(normalize_port(value).ok_or(ProtocolError::InvalidRdpPort)?),
        None => parsed_port,
    };
    let username = match username {
        Some("") | None => None,
        Some(value) => Some(normalize_username(value).ok_or(ProtocolError::InvalidRdpUsername)?),
    };

    let mut lines = vec![format!(
        "full address:s:{}",
        format_host_for_authority(&parsed_host, effective_port)
    )];
    if let Some(user) = username {
        lines.push(format!("username:s:{user}"));
    }
    lines.push("prompt for credentials:i:1".to_string());
    lines.push("audiomode:i:0".to_string());
    lines.push("redirectclipboard:i:1".to_string());
    Ok(format!("{}\r\n", lines.join("\r\n")))
}

fn decode_utf16(bytes: &[u8], little_endian: bool) -> String {
    let mut units = Vec::with_capacity(bytes.len() / 2);
    for chunk in bytes.as_chunks::<2>().0 {
        let unit = if little_endian {
            u16::from_le_bytes(*chunk)
        } else {
            u16::from_be_bytes(*chunk)
        };
        units.push(unit);
    }
    String::from_utf16_lossy(&units)
}

fn decode_rdp_bytes(bytes: &[u8]) -> String {
    if bytes.starts_with(&[0xFF, 0xFE]) {
        decode_utf16(&bytes[2..], true)
    } else if bytes.starts_with(&[0xFE, 0xFF]) {
        decode_utf16(&bytes[2..], false)
    } else if bytes.starts_with(&[0xEF, 0xBB, 0xBF]) {
        String::from_utf8_lossy(&bytes[3..]).into_owned()
    } else {
        String::from_utf8_lossy(bytes).into_owned()
    }
}

fn parse_rdp_file_content(content: &str) -> RdpFileFields {
    let mut fields = RdpFileFields::default();
    for raw_line in content.split('\n') {
        let line = raw_line.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("full address:s:") {
            let value = line["full address:s:".len()..].trim();
            if let Some((host, port)) = split_host_and_port(value) {
                fields.host = Some(host);
                if port.is_some() {
                    fields.port = port;
                }
            }
        } else if lower.starts_with("server port:i:") {
            if fields.port.is_none() {
                fields.port = normalize_port(line["server port:i:".len()..].trim());
            }
        } else if lower.starts_with("username:s:") {
            fields.username = normalize_username(line["username:s:".len()..].trim());
        }
    }
    fields
}

/// Parses `.rdp` bytes encoded as UTF-8, UTF-16LE, or UTF-16BE.
pub fn parse_rdp_file_bytes(bytes: &[u8]) -> RdpFileFields {
    parse_rdp_file_content(&decode_rdp_bytes(bytes))
}

struct AuthorityParts {
    host: String,
    port: Option<u16>,
    username: Option<String>,
}

fn strip_ipv6_brackets(hostname: &str) -> &str {
    hostname
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(hostname)
}

fn parse_authority_url(raw: &str) -> Option<AuthorityParts> {
    let parsed = url::Url::parse(raw).ok()?;
    let host_str = parsed.host_str()?;
    if host_str.is_empty() {
        return None;
    }
    let hostname = strip_ipv6_brackets(host_str).to_string();
    let host_ok = if parsed.scheme().eq_ignore_ascii_case("ssh") {
        normalize_ssh_destination(&hostname).is_some()
    } else {
        is_valid_host(&hostname)
    };
    if !host_ok {
        return None;
    }
    let port = match parsed.port() {
        Some(port) => Some(normalize_port(port)?),
        None => None,
    };
    let username = if parsed.username().is_empty() {
        None
    } else {
        let decoded = decode_uri_component(parsed.username())?;
        normalize_username(&decoded)
    };
    Some(AuthorityParts {
        host: hostname,
        port,
        username,
    })
}

fn is_phone_link(raw: &str) -> bool {
    let Some((scheme, rest)) = raw.split_once(':') else {
        return false;
    };
    matches!(
        scheme.to_ascii_lowercase().as_str(),
        "tel" | "sms" | "callto" | "facetime" | "facetime-audio"
    ) && !rest.is_empty()
        && rest.bytes().all(|b| b.is_ascii_digit())
}

fn strip_prefix_ignore_ascii_case<'a>(value: &'a str, prefix: &str) -> Option<&'a str> {
    let head = value.get(..prefix.len())?;
    if head.eq_ignore_ascii_case(prefix) {
        value.get(prefix.len()..)
    } else {
        None
    }
}

fn rustdesk_query_target(raw: &str) -> Option<&str> {
    let rest = strip_prefix_ignore_ascii_case(raw, "rustdesk://")?;
    let rest = strip_prefix_ignore_ascii_case(rest, "connection/new/").unwrap_or(rest);
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let target = &rest[..end];
    if target.is_empty() {
        None
    } else {
        Some(target)
    }
}

fn anydesk_query_target(raw: &str) -> Option<&str> {
    let mut rest = strip_prefix_ignore_ascii_case(raw, "anydesk:")?;
    if let Some(stripped) = rest.strip_prefix("//") {
        rest = stripped;
    }
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let target = &rest[..end];
    if target.is_empty() {
        None
    } else {
        Some(target)
    }
}

fn looks_like_host_with_digits_port(raw: &str) -> bool {
    let Some((host, port)) = raw.rsplit_once(':') else {
        return false;
    };
    !host.is_empty()
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'.' || b == b'-')
        && !port.is_empty()
        && port.bytes().all(|b| b.is_ascii_digit())
}

fn custom_url_connection(raw: &str) -> Option<DirectConnection> {
    let custom_url = normalize_custom_url(raw)?;
    let mut connection = DirectConnection::new(&custom_url, Protocol::Url);
    connection.custom_url = Some(custom_url);
    Some(connection)
}

fn rustdesk_connection(target: &str, protocol: Protocol) -> Option<DirectConnection> {
    let normalized = normalize_rustdesk_target(target)?;
    let mut connection = DirectConnection::new(&normalized, protocol);
    connection.rustdesk_id = Some(normalized.clone());
    connection.host = normalize_host(&normalized);
    Some(connection)
}

fn anydesk_connection(target: &str, protocol: Protocol) -> Option<DirectConnection> {
    let normalized = normalize_anydesk_target(target)?;
    let mut connection = DirectConnection::new(&normalized, protocol);
    connection.anydesk_id = Some(normalized);
    Some(connection)
}

/// Parses a Quick Switcher query into a direct connection.
///
/// Precedence matches `raycast-remote-devices`: phone links, `rustdesk://`,
/// `anydesk:`, `ssh://`, `vnc://`, `rdp://`, `user@host[:port]`, then `host:port`
/// before generic schemes so `workstation.local:3390` is never treated as a
/// custom URL.
pub fn detect_direct_query(
    query: &str,
    protocol_override: Option<Protocol>,
) -> Option<DirectConnection> {
    let raw = query.trim();
    if raw.is_empty() || has_control_char(raw) {
        return None;
    }

    let phone_link = is_phone_link(raw);
    if protocol_override == Some(Protocol::Url) || (protocol_override.is_none() && phone_link) {
        return custom_url_connection(raw);
    }

    if let Some(target) = rustdesk_query_target(raw) {
        return rustdesk_connection(target, protocol_override.unwrap_or(Protocol::RustDesk));
    }

    if let Some(target) = anydesk_query_target(raw) {
        return anydesk_connection(target, protocol_override.unwrap_or(Protocol::AnyDesk));
    }

    if strip_prefix_ignore_ascii_case(raw, "ssh://").is_some() {
        let parsed = parse_authority_url(raw)?;
        let label = match &parsed.username {
            Some(user) => format!("{user}@{}", parsed.host),
            None => parsed.host.clone(),
        };
        let mut connection = DirectConnection::new(label, Protocol::Ssh);
        connection.host = Some(parsed.host);
        connection.port = parsed.port;
        connection.username = parsed.username;
        return Some(connection);
    }

    if strip_prefix_ignore_ascii_case(raw, "vnc://").is_some() {
        let parsed = parse_authority_url(raw)?;
        let mut connection =
            DirectConnection::new(&parsed.host, protocol_override.unwrap_or(Protocol::Vnc));
        connection.host = Some(parsed.host);
        connection.port = parsed.port;
        connection.username = parsed.username;
        return Some(connection);
    }

    if strip_prefix_ignore_ascii_case(raw, "rdp://").is_some() {
        let parsed = parse_authority_url(raw)?;
        let label = match &parsed.username {
            Some(user) => format!("{user}@{}", parsed.host),
            None => parsed.host.clone(),
        };
        let mut connection = DirectConnection::new(label, Protocol::Rdp);
        connection.host = Some(parsed.host);
        connection.port = parsed.port;
        connection.username = parsed.username;
        return Some(connection);
    }

    if protocol_override == Some(Protocol::AnyDesk) {
        return anydesk_connection(raw, Protocol::AnyDesk);
    }

    let has_scheme = scheme_prefix(raw).is_some();
    if !has_scheme {
        if let Some(at) = raw.find('@') {
            if at > 0 && raw[at + 1..].find('@').is_none() {
                if let (Some(username), Some((host, port))) = (
                    normalize_username(&raw[..at]),
                    split_host_and_port(&raw[at + 1..]),
                ) {
                    let mut connection = DirectConnection::new(
                        format!("{username}@{host}"),
                        protocol_override.unwrap_or(Protocol::Ssh),
                    );
                    connection.host = Some(host);
                    connection.port = port;
                    connection.username = Some(username);
                    return Some(connection);
                }
            }
        }
    }

    if protocol_override == Some(Protocol::RustDesk) {
        return rustdesk_connection(raw, Protocol::RustDesk);
    }

    if let Some((host, port)) = split_host_and_port(raw) {
        let protocol = protocol_override?;
        let mut connection = DirectConnection::new(&host, protocol);
        connection.host = Some(host);
        connection.port = port;
        return Some(connection);
    }

    if looks_like_host_with_digits_port(raw) {
        return None;
    }

    if has_scheme {
        return custom_url_connection(raw);
    }

    None
}
