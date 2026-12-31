//! Optional Tailscale REST API discovery.
//!
//! The provider is off by default. When enabled, it reads the API token only
//! from [`crate::secrets::SecretStore`] and never from config or SQLite.

use std::fmt;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Deserialize;

use crate::model::{DeviceSource, DiscoveryRecord, OsHint, ProviderStatus};
use crate::secrets::{SecretStore, REDACTED_SECRET, TAILSCALE_API_TOKEN_KEY};

/// Default Tailscale API host.
pub const TAILSCALE_API_BASE: &str = "https://api.tailscale.com";

/// Default tailnet path segment meaning "the token's default tailnet".
pub const DEFAULT_TAILNET: &str = "-";

/// HTTP timeout for Tailscale API calls.
pub const TAILSCALE_API_TIMEOUT: Duration = Duration::from_secs(10);

/// Failures while talking to the Tailscale API or parsing its payload.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum TailscaleApiError {
    /// Tailnet path failed validation.
    #[error("invalid tailnet")]
    InvalidTailnet,
    /// The HTTP client could not reach the API.
    #[error("Tailscale API is unreachable")]
    Network,
    /// The API returned a non-success status.
    #[error("Tailscale API request failed with status {0}")]
    HttpStatus(u16),
    /// The response body was not valid Tailscale devices JSON.
    #[error("Tailscale API response was invalid")]
    InvalidJson,
    /// The secret store failed.
    #[error("credential store error")]
    SecretStore,
}

/// Successful or unsuccessful HTTP response from the Tailscale API.
#[derive(Clone, PartialEq, Eq)]
pub struct HttpResponse {
    /// HTTP status code.
    pub status: u16,
    /// Response body as UTF-8 text.
    pub body: String,
}

impl fmt::Debug for HttpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("HttpResponse")
            .field("status", &self.status)
            .field("body_len", &self.body.len())
            .finish()
    }
}

impl fmt::Display for HttpResponse {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HttpResponse {{ status: {} }}", self.status)
    }
}

/// Minimal HTTP client used by Tailscale API discovery.
pub trait TailscaleApiHttpClient: Send + Sync {
    /// GETs `url` with a bearer token and returns status plus body.
    fn get_devices_json(
        &self,
        url: &str,
        bearer_token: &str,
    ) -> Result<HttpResponse, TailscaleApiError>;
}

/// Real Tailscale API client using `reqwest` with rustls (no OpenSSL).
pub struct ReqwestTailscaleApiClient {
    client: reqwest::blocking::Client,
}

impl ReqwestTailscaleApiClient {
    /// Builds a blocking rustls HTTP client with a 10-second timeout.
    pub fn new() -> Result<Self, TailscaleApiError> {
        let client = reqwest::blocking::Client::builder()
            .use_rustls_tls()
            .timeout(TAILSCALE_API_TIMEOUT)
            .user_agent(concat!("Farhop/", env!("CARGO_PKG_VERSION")))
            .build()
            .map_err(|_| TailscaleApiError::Network)?;
        Ok(Self { client })
    }
}

impl fmt::Debug for ReqwestTailscaleApiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ReqwestTailscaleApiClient")
            .finish_non_exhaustive()
    }
}

impl TailscaleApiHttpClient for ReqwestTailscaleApiClient {
    fn get_devices_json(
        &self,
        url: &str,
        bearer_token: &str,
    ) -> Result<HttpResponse, TailscaleApiError> {
        let response = self
            .client
            .get(url)
            .bearer_auth(bearer_token)
            .send()
            .map_err(|_| TailscaleApiError::Network)?;
        let status = response.status().as_u16();
        let body = response.text().map_err(|_| TailscaleApiError::Network)?;
        Ok(HttpResponse { status, body })
    }
}

/// Canned HTTP client for headless tests. Never talks to the network.
pub struct MockTailscaleApiClient {
    result: Mutex<Result<HttpResponse, TailscaleApiError>>,
    calls: Mutex<Vec<MockHttpCall>>,
}

/// One recorded mock HTTP call. The bearer token is never exposed.
#[derive(Clone, PartialEq, Eq)]
pub struct MockHttpCall {
    /// Requested URL.
    pub url: String,
    token_present: bool,
}

impl fmt::Debug for MockHttpCall {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MockHttpCall")
            .field("url", &self.url)
            .field("bearer_token", &REDACTED_SECRET)
            .field("token_present", &self.token_present)
            .finish()
    }
}

impl MockTailscaleApiClient {
    /// Returns `response` for every call.
    pub fn with_response(response: HttpResponse) -> Self {
        Self {
            result: Mutex::new(Ok(response)),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Returns `error` for every call.
    pub fn with_error(error: TailscaleApiError) -> Self {
        Self {
            result: Mutex::new(Err(error)),
            calls: Mutex::new(Vec::new()),
        }
    }

    /// Number of HTTP calls recorded so far.
    pub fn call_count(&self) -> usize {
        self.calls.lock().map(|guard| guard.len()).unwrap_or(0)
    }

    /// Recorded calls with redacted tokens.
    pub fn calls(&self) -> Vec<MockHttpCall> {
        self.calls
            .lock()
            .map(|guard| guard.clone())
            .unwrap_or_default()
    }
}

impl fmt::Debug for MockTailscaleApiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MockTailscaleApiClient")
            .field("calls", &self.call_count())
            .finish()
    }
}

impl TailscaleApiHttpClient for MockTailscaleApiClient {
    fn get_devices_json(
        &self,
        url: &str,
        bearer_token: &str,
    ) -> Result<HttpResponse, TailscaleApiError> {
        if let Ok(mut calls) = self.calls.lock() {
            calls.push(MockHttpCall {
                url: url.to_string(),
                token_present: !bearer_token.is_empty(),
            });
        }
        self.result
            .lock()
            .map_err(|_| TailscaleApiError::Network)?
            .clone()
    }
}

/// User-controlled Tailscale API discovery settings. Tokens are not stored here.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TailscaleApiConfig {
    /// When false, discovery returns immediately with no network calls.
    pub enabled: bool,
    /// Tailnet id, domain, or `None` to use [`DEFAULT_TAILNET`].
    pub tailnet: Option<String>,
    /// When false, iOS and Android peers are omitted.
    pub show_mobile_peers: bool,
}

impl TailscaleApiConfig {
    /// Resolves and validates the tailnet path segment.
    pub fn resolved_tailnet(&self) -> Result<String, TailscaleApiError> {
        let raw = self
            .tailnet
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(DEFAULT_TAILNET);
        validate_tailnet(raw)?;
        Ok(raw.to_string())
    }

    /// Builds `GET /api/v2/tailnet/{tailnet}/devices`.
    pub fn devices_url(&self) -> Result<String, TailscaleApiError> {
        let tailnet = self.resolved_tailnet()?;
        Ok(format!(
            "{TAILSCALE_API_BASE}/api/v2/tailnet/{tailnet}/devices"
        ))
    }
}

/// Rejects path traversal, whitespace, and control characters in a tailnet id.
pub fn validate_tailnet(tailnet: &str) -> Result<(), TailscaleApiError> {
    if tailnet.is_empty() {
        return Err(TailscaleApiError::InvalidTailnet);
    }
    if tailnet
        .chars()
        .any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return Err(TailscaleApiError::InvalidTailnet);
    }
    if tailnet.contains("..")
        || tailnet.contains('/')
        || tailnet.contains('\\')
        || tailnet.contains('%')
        || tailnet.contains('?')
        || tailnet.contains('#')
        || tailnet.contains('@')
        || tailnet.contains(':')
    {
        return Err(TailscaleApiError::InvalidTailnet);
    }
    if tailnet == DEFAULT_TAILNET {
        return Ok(());
    }
    let valid = tailnet
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-' || ch == '_');
    if !valid || tailnet.starts_with('.') || tailnet.ends_with('.') {
        return Err(TailscaleApiError::InvalidTailnet);
    }
    Ok(())
}

#[derive(Debug, Deserialize)]
struct DevicesResponse {
    devices: Option<Vec<ApiDevice>>,
}

#[derive(Debug, Deserialize)]
struct ApiDevice {
    id: Option<String>,
    #[serde(rename = "nodeId")]
    node_id: Option<String>,
    hostname: Option<String>,
    name: Option<String>,
    os: Option<String>,
    addresses: Option<Vec<String>>,
    #[serde(rename = "lastSeen")]
    last_seen: Option<String>,
    #[serde(rename = "connectedToControl")]
    connected_to_control: Option<bool>,
    tags: Option<Vec<String>>,
    #[allow(dead_code)]
    authorized: Option<bool>,
}

/// Parses a Tailscale v2 `devices` payload into discovery records.
pub fn parse_tailscale_api_devices_json(
    json: &str,
    show_mobile_peers: bool,
) -> Result<Vec<DiscoveryRecord>, TailscaleApiError> {
    let parsed: DevicesResponse =
        serde_json::from_str(json).map_err(|_| TailscaleApiError::InvalidJson)?;
    let devices = parsed.devices.ok_or(TailscaleApiError::InvalidJson)?;
    let mut records = Vec::new();
    for device in devices {
        if let Some(record) = map_device(device, show_mobile_peers) {
            records.push(record);
        }
    }
    Ok(records)
}

fn map_device(device: ApiDevice, show_mobile_peers: bool) -> Option<DiscoveryRecord> {
    let source_key = device
        .node_id
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .or_else(|| {
            device
                .id
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })?
        .to_string();

    let os_raw = device.os.as_deref().unwrap_or("").trim();
    if !show_mobile_peers && is_mobile_os(os_raw) {
        return None;
    }

    let hostname = nonempty(device.hostname);
    let dns_name = nonempty(device.name);
    let ip_addresses = device
        .addresses
        .unwrap_or_default()
        .into_iter()
        .map(|ip| ip.trim().to_string())
        .filter(|ip| !ip.is_empty())
        .collect();
    let tags = device
        .tags
        .unwrap_or_default()
        .into_iter()
        .map(|tag| tag.trim().to_string())
        .filter(|tag| !tag.is_empty())
        .collect();
    let online = device.connected_to_control.unwrap_or(false);
    let last_seen_at = device
        .last_seen
        .as_deref()
        .and_then(parse_rfc3339_to_epoch_ms);

    Some(DiscoveryRecord {
        source: DeviceSource::Tailscale,
        source_key,
        hostname,
        dns_name,
        ip_addresses,
        os_hint: os_hint_from_tailscale(os_raw),
        online,
        last_seen_at,
        services: Vec::new(),
        ports: Vec::new(),
        tags,
        username: None,
    })
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.and_then(|text| {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        }
    })
}

fn is_mobile_os(os: &str) -> bool {
    matches!(os.to_ascii_lowercase().as_str(), "ios" | "android")
}

fn os_hint_from_tailscale(os: &str) -> Option<OsHint> {
    match os.to_ascii_lowercase().as_str() {
        "" => None,
        "windows" => Some(OsHint::Windows),
        "macos" | "darwin" => Some(OsHint::MacOs),
        "linux" | "freebsd" | "openbsd" => Some(OsHint::Linux),
        _ => Some(OsHint::Other),
    }
}

/// Discovers tailnet devices through the optional Tailscale API.
///
/// When `config.enabled` is false, this returns immediately and does not call
/// `http_client` or `secret_store`.
pub fn discover_tailscale_api<S, C>(
    config: &TailscaleApiConfig,
    secret_store: &S,
    http_client: &C,
) -> (Vec<DiscoveryRecord>, ProviderStatus)
where
    S: SecretStore,
    C: TailscaleApiHttpClient + ?Sized,
{
    if !config.enabled {
        return (Vec::new(), disabled_status());
    }

    let url = match config.devices_url() {
        Ok(url) => url,
        Err(_) => {
            return (Vec::new(), error_status("Tailscale API tailnet is invalid"));
        }
    };

    let token = match secret_store.get_secret(TAILSCALE_API_TOKEN_KEY) {
        Ok(Some(token)) if !token.trim().is_empty() => token,
        Ok(_) => {
            return (Vec::new(), error_status("Tailscale API token is not set"));
        }
        Err(_) => {
            return (Vec::new(), error_status("credential store error"));
        }
    };

    match http_client.get_devices_json(&url, token.trim()) {
        Ok(response) => handle_http_response(config, response),
        Err(TailscaleApiError::Network) => {
            (Vec::new(), error_status("Tailscale API is unreachable"))
        }
        Err(_) => (Vec::new(), error_status("Tailscale API request failed")),
    }
}

fn handle_http_response(
    config: &TailscaleApiConfig,
    response: HttpResponse,
) -> (Vec<DiscoveryRecord>, ProviderStatus) {
    match response.status {
        200 => match parse_tailscale_api_devices_json(&response.body, config.show_mobile_peers) {
            Ok(records) => {
                let count = records.len() as u32;
                (
                    records,
                    ProviderStatus {
                        source: DeviceSource::Tailscale,
                        available: true,
                        enabled: true,
                        device_count: count,
                        message: None,
                        last_refreshed_at: Some(now_ms()),
                    },
                )
            }
            Err(_) => (
                Vec::new(),
                error_status("Tailscale API response was invalid"),
            ),
        },
        401 | 403 => (
            Vec::new(),
            error_status("Tailscale API token is invalid or unauthorized"),
        ),
        429 => (Vec::new(), error_status("Tailscale API rate limited")),
        _ => (Vec::new(), error_status("Tailscale API request failed")),
    }
}

fn disabled_status() -> ProviderStatus {
    ProviderStatus {
        source: DeviceSource::Tailscale,
        available: false,
        enabled: false,
        device_count: 0,
        message: Some("Tailscale API discovery is disabled".to_string()),
        last_refreshed_at: None,
    }
}

fn error_status(message: &str) -> ProviderStatus {
    ProviderStatus {
        source: DeviceSource::Tailscale,
        available: false,
        enabled: true,
        device_count: 0,
        message: Some(message.to_string()),
        last_refreshed_at: Some(now_ms()),
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

/// Parses RFC 3339 timestamps used by Tailscale `lastSeen` into epoch ms.
fn parse_rfc3339_to_epoch_ms(value: &str) -> Option<i64> {
    let value = value.trim();
    if value.len() < 20 {
        return None;
    }
    let bytes = value.as_bytes();
    if bytes.get(4) != Some(&b'-')
        || bytes.get(7) != Some(&b'-')
        || bytes.get(10) != Some(&b'T')
        || bytes.get(13) != Some(&b':')
        || bytes.get(16) != Some(&b':')
    {
        return None;
    }

    let year: i32 = value.get(0..4)?.parse().ok()?;
    let month: u32 = value.get(5..7)?.parse().ok()?;
    let day: u32 = value.get(8..10)?.parse().ok()?;
    let hour: u32 = value.get(11..13)?.parse().ok()?;
    let minute: u32 = value.get(14..16)?.parse().ok()?;
    let second: u32 = value.get(17..19)?.parse().ok()?;
    if !(1..=12).contains(&month)
        || !(1..=31).contains(&day)
        || hour > 23
        || minute > 59
        || second > 60
    {
        return None;
    }

    let mut rest = value.get(19..)?;
    let mut millis: i64 = 0;
    if let Some(stripped) = rest.strip_prefix('.') {
        let digits: String = stripped
            .chars()
            .take_while(|ch| ch.is_ascii_digit())
            .collect();
        if digits.is_empty() {
            return None;
        }
        let mut frac = digits;
        if frac.len() > 3 {
            frac.truncate(3);
        }
        while frac.len() < 3 {
            frac.push('0');
        }
        millis = frac.parse().ok()?;
        rest = stripped.get(digits_len(stripped)..)?;
    }

    let offset_minutes = parse_tz_offset(rest)?;
    let days = days_from_civil(year, month, day)?;
    let seconds = days
        .checked_mul(86_400)?
        .checked_add(i64::from(hour) * 3600)?
        .checked_add(i64::from(minute) * 60)?
        .checked_add(i64::from(second))?
        .checked_sub(i64::from(offset_minutes) * 60)?;
    seconds.checked_mul(1000)?.checked_add(millis)
}

fn digits_len(value: &str) -> usize {
    value.chars().take_while(|ch| ch.is_ascii_digit()).count()
}

fn parse_tz_offset(value: &str) -> Option<i32> {
    if value == "Z" || value == "z" {
        return Some(0);
    }
    let bytes = value.as_bytes();
    if bytes.len() != 6 {
        return None;
    }
    let sign = match bytes[0] {
        b'+' => 1,
        b'-' => -1,
        _ => return None,
    };
    if bytes[3] != b':' {
        return None;
    }
    let hours: i32 = value.get(1..3)?.parse().ok()?;
    let minutes: i32 = value.get(4..6)?.parse().ok()?;
    if hours > 23 || minutes > 59 {
        return None;
    }
    Some(sign * (hours * 60 + minutes))
}

fn days_from_civil(year: i32, month: u32, day: u32) -> Option<i64> {
    let max_day = days_in_month(year, month)?;
    if day == 0 || day > max_day {
        return None;
    }
    let mut y = i64::from(year);
    let m = i64::from(month);
    let d = i64::from(day);
    y -= i64::from(m <= 2);
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

fn days_in_month(year: i32, month: u32) -> Option<u32> {
    Some(match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => return None,
    })
}

fn is_leap_year(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}
