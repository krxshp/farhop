use farhop_core::secrets::{
    MemorySecretStore, SecretStore, FARHOP_KEYRING_SERVICE, REDACTED_SECRET,
    TAILSCALE_API_TOKEN_KEY,
};
use farhop_core::tailscale_api::{
    discover_tailscale_api, parse_tailscale_api_devices_json, validate_tailnet, HttpResponse,
    MockTailscaleApiClient, TailscaleApiConfig, TailscaleApiError, TailscaleApiHttpClient,
    DEFAULT_TAILNET,
};
use farhop_core::{DeviceSource, OsHint};

const SYNTHETIC_TOKEN: &str = "tskey-api-synthetic-test-token";

fn sample_devices_json() -> &'static str {
    r#"{
      "devices": [
        {
          "id": "1001",
          "nodeId": "nWinLab01CNTRL",
          "hostname": "win-lab",
          "name": "win-lab.example.ts.net",
          "os": "windows",
          "addresses": ["100.64.0.11"],
          "lastSeen": "2024-01-15T12:00:00Z",
          "connectedToControl": true,
          "tags": ["tag:lab"],
          "authorized": true
        },
        {
          "id": "1002",
          "nodeId": "nMacLab02CNTRL",
          "hostname": "mac-lab",
          "name": "mac-lab.example.ts.net",
          "os": "macOS",
          "addresses": ["100.64.0.12"],
          "lastSeen": "2024-01-14T08:30:00Z",
          "connectedToControl": false,
          "tags": [],
          "authorized": true
        },
        {
          "id": "1003",
          "nodeId": "nLinuxLab03CNTRL",
          "hostname": "linux-lab",
          "name": "linux-lab.example.ts.net",
          "os": "linux",
          "addresses": ["100.64.0.13"],
          "connectedToControl": true,
          "tags": ["tag:server"],
          "authorized": true
        },
        {
          "id": "1004",
          "nodeId": "nPhoneLab04CNTRL",
          "hostname": "phone-lab",
          "name": "phone-lab.example.ts.net",
          "os": "iOS",
          "addresses": ["100.64.0.14"],
          "lastSeen": "2024-01-10T01:02:03Z",
          "connectedToControl": false,
          "authorized": true
        },
        {
          "id": "1005",
          "nodeId": "nDroidLab05CNTRL",
          "hostname": "droid-lab",
          "name": "droid-lab.example.ts.net",
          "os": "android",
          "addresses": ["100.64.0.15"],
          "lastSeen": "2024-01-10T01:02:03.250Z",
          "connectedToControl": true,
          "authorized": true
        },
        {
          "id": "1006",
          "hostname": "offline-lab",
          "name": "offline-lab.example.ts.net",
          "os": "linux",
          "addresses": ["100.64.0.16"],
          "lastSeen": "2023-12-01T00:00:00+00:00",
          "connectedToControl": false,
          "authorized": true
        }
      ]
    }"#
}

fn enabled_config() -> TailscaleApiConfig {
    TailscaleApiConfig {
        enabled: true,
        tailnet: None,
        show_mobile_peers: false,
    }
}

fn store_with_token() -> MemorySecretStore {
    let store = MemorySecretStore::new();
    store
        .set_secret(TAILSCALE_API_TOKEN_KEY, SYNTHETIC_TOKEN)
        .expect("store token");
    store
}

fn ok_client(body: &str) -> MockTailscaleApiClient {
    MockTailscaleApiClient::with_response(HttpResponse {
        status: 200,
        body: body.to_string(),
    })
}

fn status_client(status: u16) -> MockTailscaleApiClient {
    MockTailscaleApiClient::with_response(HttpResponse {
        status,
        body: format!("error body must not leak {SYNTHETIC_TOKEN}"),
    })
}

fn assert_no_secret_leak(text: &str) {
    assert!(
        !text.contains(SYNTHETIC_TOKEN),
        "secret leaked in output: {text}"
    );
}

#[test]
fn memory_secret_store_round_trip_and_delete() {
    let store = MemorySecretStore::new();
    assert!(!store.has_secret(TAILSCALE_API_TOKEN_KEY).unwrap());
    assert_eq!(store.get_secret(TAILSCALE_API_TOKEN_KEY).unwrap(), None);

    store
        .set_secret(TAILSCALE_API_TOKEN_KEY, SYNTHETIC_TOKEN)
        .unwrap();
    assert!(store.has_secret(TAILSCALE_API_TOKEN_KEY).unwrap());
    assert_eq!(
        store
            .get_secret(TAILSCALE_API_TOKEN_KEY)
            .unwrap()
            .as_deref(),
        Some(SYNTHETIC_TOKEN)
    );

    store.delete_secret(TAILSCALE_API_TOKEN_KEY).unwrap();
    assert!(!store.has_secret(TAILSCALE_API_TOKEN_KEY).unwrap());
    store
        .delete_secret(TAILSCALE_API_TOKEN_KEY)
        .expect("deleting a missing key is fine");
}

#[test]
fn memory_secret_store_rejects_invalid_keys() {
    let store = MemorySecretStore::new();
    assert!(store.set_secret("", SYNTHETIC_TOKEN).is_err());
    assert!(store.set_secret("bad\nkey", SYNTHETIC_TOKEN).is_err());
}

#[test]
fn secret_store_debug_and_display_redact_values() {
    let store = store_with_token();
    let debug = format!("{store:?}");
    let display = format!("{store}");
    assert_no_secret_leak(&debug);
    assert_no_secret_leak(&display);
    assert!(debug.contains(REDACTED_SECRET));
    assert!(display.contains(REDACTED_SECRET));
    assert!(debug.contains(TAILSCALE_API_TOKEN_KEY));
}

#[test]
fn keyring_store_debug_does_not_print_secrets() {
    let store = farhop_core::secrets::KeyringSecretStore::new();
    let debug = format!("{store:?}");
    let display = format!("{store}");
    assert!(debug.contains(FARHOP_KEYRING_SERVICE));
    assert!(!debug.contains(SYNTHETIC_TOKEN));
    assert!(display.contains(REDACTED_SECRET));
}

#[test]
fn parse_valid_v2_devices_hides_mobile_by_default() {
    let records = parse_tailscale_api_devices_json(sample_devices_json(), false).unwrap();
    let keys: Vec<&str> = records.iter().map(|row| row.source_key.as_str()).collect();
    assert_eq!(
        keys,
        vec![
            "nWinLab01CNTRL",
            "nMacLab02CNTRL",
            "nLinuxLab03CNTRL",
            "1006"
        ]
    );

    let windows = &records[0];
    assert_eq!(windows.source, DeviceSource::Tailscale);
    assert_eq!(windows.hostname.as_deref(), Some("win-lab"));
    assert_eq!(windows.dns_name.as_deref(), Some("win-lab.example.ts.net"));
    assert_eq!(windows.os_hint, Some(OsHint::Windows));
    assert_eq!(windows.ip_addresses, vec!["100.64.0.11"]);
    assert!(windows.online);
    assert_eq!(windows.tags, vec!["tag:lab"]);
    assert_eq!(windows.last_seen_at, Some(1_705_320_000_000));

    let mac = &records[1];
    assert_eq!(mac.os_hint, Some(OsHint::MacOs));
    assert!(!mac.online);

    let linux = &records[2];
    assert_eq!(linux.os_hint, Some(OsHint::Linux));
    assert!(linux.online);
    assert_eq!(linux.last_seen_at, None);

    let offline = &records[3];
    assert_eq!(offline.hostname.as_deref(), Some("offline-lab"));
    assert!(!offline.online);
    assert_eq!(offline.last_seen_at, Some(1_701_388_800_000));
}

#[test]
fn parse_includes_mobile_peers_when_enabled() {
    let records = parse_tailscale_api_devices_json(sample_devices_json(), true).unwrap();
    assert_eq!(records.len(), 6);
    let phone = records
        .iter()
        .find(|row| row.hostname.as_deref() == Some("phone-lab"))
        .unwrap();
    assert_eq!(phone.os_hint, Some(OsHint::Other));
    assert!(!phone.online);

    let droid = records
        .iter()
        .find(|row| row.hostname.as_deref() == Some("droid-lab"))
        .unwrap();
    assert!(droid.online);
    assert_eq!(droid.last_seen_at, Some(1_704_848_523_250));
}

#[test]
fn parse_rejects_invalid_json() {
    let err = parse_tailscale_api_devices_json("{not json", false).unwrap_err();
    assert_eq!(err, TailscaleApiError::InvalidJson);
    let err = parse_tailscale_api_devices_json("{}", false).unwrap_err();
    assert_eq!(err, TailscaleApiError::InvalidJson);
}

#[test]
fn disabled_discovery_makes_zero_network_or_secret_calls() {
    struct PanicStore;
    impl SecretStore for PanicStore {
        fn get_secret(
            &self,
            _key: &str,
        ) -> Result<Option<String>, farhop_core::secrets::SecretError> {
            panic!("secret store must not be read when API discovery is disabled");
        }
        fn set_secret(
            &self,
            _key: &str,
            _value: &str,
        ) -> Result<(), farhop_core::secrets::SecretError> {
            panic!("secret store must not be written when API discovery is disabled");
        }
        fn delete_secret(&self, _key: &str) -> Result<(), farhop_core::secrets::SecretError> {
            panic!("secret store must not be deleted when API discovery is disabled");
        }
        fn has_secret(&self, _key: &str) -> Result<bool, farhop_core::secrets::SecretError> {
            panic!("secret store must not be queried when API discovery is disabled");
        }
    }

    struct PanicClient;
    impl TailscaleApiHttpClient for PanicClient {
        fn get_devices_json(
            &self,
            _url: &str,
            _bearer_token: &str,
        ) -> Result<HttpResponse, TailscaleApiError> {
            panic!("HTTP client must not be called when API discovery is disabled");
        }
    }

    let (records, status) =
        discover_tailscale_api(&TailscaleApiConfig::default(), &PanicStore, &PanicClient);
    assert!(records.is_empty());
    assert!(!status.enabled);
    assert!(!status.available);
    assert_eq!(status.device_count, 0);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API discovery is disabled")
    );
}

#[test]
fn missing_token_does_not_call_http() {
    let store = MemorySecretStore::new();
    let client = ok_client(sample_devices_json());
    let (records, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert!(records.is_empty());
    assert_eq!(client.call_count(), 0);
    assert!(status.enabled);
    assert!(!status.available);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API token is not set")
    );
}

#[test]
fn empty_token_is_treated_as_missing() {
    let store = MemorySecretStore::new();
    store.set_secret(TAILSCALE_API_TOKEN_KEY, "   ").unwrap();
    let client = ok_client(sample_devices_json());
    let (_, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert_eq!(client.call_count(), 0);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API token is not set")
    );
}

#[test]
fn boxed_dyn_http_client_is_accepted_by_discovery() {
    let store = store_with_token();
    let client: Box<dyn TailscaleApiHttpClient> = Box::new(ok_client(
        r#"{
          "devices": [
            {
              "id": "2001",
              "nodeId": "nLabJump01CNTRL",
              "hostname": "lab-jump",
              "name": "lab-jump.example.ts.net",
              "os": "linux",
              "addresses": ["192.0.2.10"],
              "connectedToControl": true,
              "authorized": true
            }
          ]
        }"#,
    ));
    let (records, status) = discover_tailscale_api(&enabled_config(), &store, client.as_ref());
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].hostname.as_deref(), Some("lab-jump"));
    assert!(records[0]
        .ip_addresses
        .iter()
        .any(|address| address == "192.0.2.10"));
    assert!(status.available);
    assert!(status.enabled);
    assert_eq!(status.device_count, 1);
}

#[test]
fn successful_discovery_uses_default_tailnet_and_hides_mobile() {
    let store = store_with_token();
    let client = ok_client(sample_devices_json());
    let (records, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert_eq!(records.len(), 4);
    assert!(status.available);
    assert!(status.enabled);
    assert_eq!(status.device_count, 4);
    assert_eq!(status.message, None);
    assert_eq!(client.call_count(), 1);
    assert_eq!(
        client.calls()[0].url,
        "https://api.tailscale.com/api/v2/tailnet/-/devices"
    );
    let debug = format!("{:?}", client.calls());
    assert_no_secret_leak(&debug);
    assert!(debug.contains(REDACTED_SECRET));
}

#[test]
fn custom_tailnet_is_used_in_the_request_url() {
    let store = store_with_token();
    let client = ok_client(r#"{"devices":[]}"#);
    let config = TailscaleApiConfig {
        enabled: true,
        tailnet: Some("example.com".to_string()),
        show_mobile_peers: false,
    };
    let (records, status) = discover_tailscale_api(&config, &store, &client);
    assert!(records.is_empty());
    assert!(status.available);
    assert_eq!(
        client.calls()[0].url,
        "https://api.tailscale.com/api/v2/tailnet/example.com/devices"
    );
}

#[test]
fn unauthorized_and_rate_limit_and_server_errors_are_clean() {
    let store = store_with_token();

    for status_code in [401, 403] {
        let client = status_client(status_code);
        let (records, status) = discover_tailscale_api(&enabled_config(), &store, &client);
        assert!(records.is_empty());
        assert_eq!(
            status.message.as_deref(),
            Some("Tailscale API token is invalid or unauthorized")
        );
        assert_no_secret_leak(status.message.as_deref().unwrap_or(""));
        assert_no_secret_leak(&format!("{status:?}"));
    }

    let client = status_client(429);
    let (_, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API rate limited")
    );
    assert_no_secret_leak(&format!("{status:?}"));

    let client = status_client(500);
    let (_, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API request failed")
    );
    assert_no_secret_leak(&format!("{status:?}"));
}

#[test]
fn network_errors_are_reported_without_leaking_the_token() {
    let store = store_with_token();
    let client = MockTailscaleApiClient::with_error(TailscaleApiError::Network);
    let (records, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert!(records.is_empty());
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API is unreachable")
    );
    assert_no_secret_leak(&format!("{status:?}"));
    assert_no_secret_leak(&format!("{:?}", TailscaleApiError::Network));
}

#[test]
fn invalid_json_from_api_is_reported() {
    let store = store_with_token();
    let client = ok_client("not-json");
    let (records, status) = discover_tailscale_api(&enabled_config(), &store, &client);
    assert!(records.is_empty());
    assert_eq!(
        status.message.as_deref(),
        Some("Tailscale API response was invalid")
    );
}

#[test]
fn invalid_tailnet_values_are_rejected_without_network_calls() {
    let store = store_with_token();
    let bad = [
        "../admin",
        "foo/bar",
        "foo\\bar",
        "foo bar",
        "foo\nbar",
        "foo%2e%2e",
        "user@host",
        "host:443",
        ".example.com",
        "example.com.",
        "foo?x=1",
        "foo#frag",
    ];

    for tailnet in bad {
        assert_eq!(
            validate_tailnet(tailnet),
            Err(TailscaleApiError::InvalidTailnet),
            "expected {tailnet:?} to be rejected"
        );
        let client = ok_client(sample_devices_json());
        let config = TailscaleApiConfig {
            enabled: true,
            tailnet: Some(tailnet.to_string()),
            show_mobile_peers: false,
        };
        let (records, status) = discover_tailscale_api(&config, &store, &client);
        assert!(records.is_empty());
        assert_eq!(client.call_count(), 0);
        assert_eq!(
            status.message.as_deref(),
            Some("Tailscale API tailnet is invalid")
        );
    }

    assert!(validate_tailnet(DEFAULT_TAILNET).is_ok());
    assert!(validate_tailnet("example.com").is_ok());
    assert!(validate_tailnet("T1234CNTRL").is_ok());
}

#[test]
fn default_config_is_disabled_with_default_tailnet() {
    let config = TailscaleApiConfig::default();
    assert!(!config.enabled);
    assert!(!config.show_mobile_peers);
    assert_eq!(config.resolved_tailnet().unwrap(), DEFAULT_TAILNET);
    assert_eq!(
        config.devices_url().unwrap(),
        "https://api.tailscale.com/api/v2/tailnet/-/devices"
    );
}

#[test]
fn http_response_debug_omits_body() {
    let response = HttpResponse {
        status: 401,
        body: format!("token={SYNTHETIC_TOKEN}"),
    };
    let debug = format!("{response:?}");
    assert_no_secret_leak(&debug);
    assert!(debug.contains("401"));
}
