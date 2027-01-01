//! Headless JSON CLI that reads the same SQLite inventory as the desktop app.

use std::io::Write;
use std::path::{Path, PathBuf};

use farhop_core::model::{Device, RecentLaunch};
use farhop_core::reconciler::{reconcile_devices, SplitRule};
use farhop_core::storage::Storage;
use serde::Serialize;

/// Environment override for the Farhop data directory.
pub const DATA_DIR_ENV: &str = "FARHOP_DATA_DIR";

/// Desktop app identifier used for the default data directory.
pub const APP_IDENTIFIER: &str = "app.farhop.desktop";

const DB_FILE: &str = "farhop.db";
const SPLIT_RULES_FILE: &str = "split-rules.json";
const RECENTS_LIMIT: usize = 50;

const USAGE: &str = "Usage: farhop-cli <ping|list-devices|list-recents>";

/// Looks up an environment variable. Tests can inject a fake map.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Ping payload written to stdout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PingResponse {
    pub ok: bool,
    pub app_version: String,
    pub core_version: String,
}

/// Runs one CLI command. Success JSON goes to stdout. Errors go to stderr.
pub fn run<W: Write, E: Write>(
    args: &[String],
    stdout: &mut W,
    stderr: &mut E,
    env: EnvLookup<'_>,
) -> i32 {
    match dispatch(args, env) {
        Ok(json) => {
            if writeln!(stdout, "{json}").is_err() {
                let _ = writeln!(stderr, "farhop-cli: failed to write stdout");
                return 1;
            }
            0
        }
        Err(CliError::Help) => {
            let _ = writeln!(stdout, "{USAGE}");
            0
        }
        Err(error) => {
            let _ = writeln!(stderr, "farhop-cli: {error}");
            1
        }
    }
}

fn dispatch(args: &[String], env: EnvLookup<'_>) -> Result<String, CliError> {
    let command = match args {
        [] => return Err(CliError::Usage),
        [flag] if flag == "-h" || flag == "--help" => return Err(CliError::Help),
        [command] => command.as_str(),
        [command, extra, ..] => {
            return Err(CliError::Message(format!(
                "unexpected argument '{extra}' for '{command}'. {USAGE}"
            )));
        }
    };

    match command {
        "ping" => serde_json::to_string(&PingResponse {
            ok: true,
            app_version: env!("CARGO_PKG_VERSION").to_string(),
            core_version: farhop_core::core_version().to_string(),
        })
        .map_err(|err| CliError::Message(err.to_string())),
        "list-devices" => {
            let devices = load_devices(env)?;
            serde_json::to_string(&devices).map_err(|err| CliError::Message(err.to_string()))
        }
        "list-recents" => {
            let recents = load_recents(env)?;
            serde_json::to_string(&recents).map_err(|err| CliError::Message(err.to_string()))
        }
        other => Err(CliError::Message(format!(
            "unknown command '{other}'. {USAGE}"
        ))),
    }
}

fn load_devices(env: EnvLookup<'_>) -> Result<Vec<Device>, CliError> {
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory(&data_dir)?;
    let settings = storage
        .get_settings()
        .map_err(|err| CliError::Message(err.to_string()))?;
    let saved = storage
        .list_devices(true)
        .map_err(|err| CliError::Message(err.to_string()))?;
    let cached = storage
        .list_discovery_cache(None)
        .map_err(|err| CliError::Message(err.to_string()))?;
    let split_rules = load_split_rules(&data_dir);
    Ok(reconcile_devices(
        &saved,
        &cached,
        &split_rules,
        settings.preferred_route,
    ))
}

fn load_recents(env: EnvLookup<'_>) -> Result<Vec<RecentLaunch>, CliError> {
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory(&data_dir)?;
    storage
        .list_recents(RECENTS_LIMIT)
        .map_err(|err| CliError::Message(err.to_string()))
}

fn open_inventory(data_dir: &Path) -> Result<Storage, CliError> {
    let db_path = data_dir.join(DB_FILE);
    Storage::open_read_only(&db_path).map_err(|err| {
        CliError::Message(format!(
            "could not read inventory at {}: {err}",
            db_path.display()
        ))
    })
}

/// Resolves the data directory, honoring `FARHOP_DATA_DIR` when set.
pub fn resolve_data_dir(env: EnvLookup<'_>) -> PathBuf {
    if let Some(value) = env(DATA_DIR_ENV) {
        let trimmed = value.trim();
        if !trimmed.is_empty() {
            return PathBuf::from(trimmed);
        }
    }
    default_data_dir().unwrap_or_else(|| std::env::temp_dir().join("farhop"))
}

/// Default desktop data directory for the current OS.
fn default_data_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|dir| dir.join(APP_IDENTIFIER))
}

fn load_split_rules(data_dir: &Path) -> Vec<SplitRule> {
    let path = data_dir.join(SPLIT_RULES_FILE);
    std::fs::read_to_string(path)
        .ok()
        .and_then(|json| serde_json::from_str(&json).ok())
        .unwrap_or_default()
}

#[derive(Debug)]
enum CliError {
    Help,
    Usage,
    Message(String),
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Help => write!(f, "{USAGE}"),
            Self::Usage => write!(f, "{USAGE}"),
            Self::Message(message) => write!(f, "{message}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use farhop_core::model::{
        DeviceEndpoint, DeviceSource, DiscoveryRecord, OnlineStatus, OsHint, Protocol,
    };
    use std::collections::HashMap;
    use std::sync::{Mutex, MutexGuard};
    use uuid::Uuid;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn lock_env() -> MutexGuard<'static, ()> {
        ENV_LOCK
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("farhop-cli-{}", Uuid::new_v4()));
            std::fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.path);
        }
    }

    fn env_map(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(key, value)| ((*key).to_string(), (*value).to_string()))
            .collect()
    }

    fn lookup<'a>(map: &'a HashMap<String, String>) -> impl Fn(&str) -> Option<String> + 'a {
        move |key| map.get(key).cloned()
    }

    fn run_with(args: &[&str], map: &HashMap<String, String>) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let lookup = lookup(map);
        let code = run(&args, &mut stdout, &mut stderr, &lookup);
        (
            code,
            String::from_utf8(stdout).unwrap(),
            String::from_utf8(stderr).unwrap(),
        )
    }

    fn sample_device(id: &str, name: &str, host: &str) -> Device {
        Device {
            id: id.to_string(),
            nickname: Some(name.to_string()),
            display_name: name.to_string(),
            os_hint: Some(OsHint::Linux),
            default_protocol: Protocol::Ssh,
            pinned: false,
            hidden: false,
            mac_address: Some("02:00:00:00:00:01".to_string()),
            wol_broadcast: None,
            notes: None,
            endpoints: vec![DeviceEndpoint {
                id: format!("{id}-ssh"),
                device_id: id.to_string(),
                protocol: Protocol::Ssh,
                host: Some(host.to_string()),
                port: Some(22),
                username: Some("alex".to_string()),
                rdp_file_path: None,
                rustdesk_id: None,
                anydesk_id: None,
                custom_url: None,
                ssh_alias: None,
                source: DeviceSource::Manual,
                source_key: None,
                is_primary: true,
            }],
            tags: vec!["lab".to_string()],
            online_status: OnlineStatus::Unknown,
            ip_addresses: vec![host.to_string()],
            created_at: 1,
            updated_at: 1,
            saved: true,
        }
    }

    fn sample_recent() -> RecentLaunch {
        RecentLaunch {
            id: "recent-1".to_string(),
            device_id: Some("dev-lab".to_string()),
            label: "lab-box".to_string(),
            protocol: Protocol::Ssh,
            target_key: "ssh:lab-box".to_string(),
            payload_json: "{\"host\":\"192.0.2.50\",\"username\":\"alex\"}".to_string(),
            launched_at: 10,
        }
    }

    fn seed_inventory(dir: &Path) {
        let storage = Storage::open(dir.join(DB_FILE)).unwrap();
        storage
            .upsert_device(&sample_device("dev-lab", "lab-box", "192.0.2.50"))
            .unwrap();
        storage.record_recent(&sample_recent()).unwrap();
        storage
            .replace_discovery_cache(
                DeviceSource::Tailscale,
                &[DiscoveryRecord {
                    source: DeviceSource::Tailscale,
                    source_key: "node-nas".to_string(),
                    hostname: Some("nas".to_string()),
                    dns_name: Some("nas.example.ts.net".to_string()),
                    ip_addresses: vec!["100.64.0.10".to_string()],
                    os_hint: Some(OsHint::Linux),
                    online: true,
                    last_seen_at: Some(1),
                    services: vec!["ssh".to_string()],
                    ports: vec![22],
                    tags: Vec::new(),
                    username: None,
                }],
            )
            .unwrap();
    }

    #[test]
    fn ping_writes_json_to_stdout() {
        let map = env_map(&[]);
        let (code, stdout, stderr) = run_with(&["ping"], &map);
        assert_eq!(code, 0);
        assert!(stderr.is_empty());
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(payload["ok"], true);
        assert_eq!(payload["app_version"], env!("CARGO_PKG_VERSION"));
        assert_eq!(payload["core_version"], farhop_core::core_version());
    }

    #[test]
    fn list_devices_and_recents_read_temp_database() {
        let dir = TempDir::new();
        seed_inventory(&dir.path);
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);

        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 0, "{stderr}");
        assert!(stderr.is_empty());
        let devices: Vec<Device> = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(devices.len(), 2);
        assert!(devices
            .iter()
            .any(|device| device.display_name == "lab-box"));
        assert!(devices.iter().any(|device| {
            device
                .ip_addresses
                .iter()
                .any(|address| address == "100.64.0.10")
                || device.display_name == "nas"
        }));

        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        assert!(stderr.is_empty());
        let recents: Vec<RecentLaunch> = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(recents.len(), 1);
        assert_eq!(recents[0].label, "lab-box");
        assert_eq!(recents[0].target_key, "ssh:lab-box");
    }

    #[test]
    fn empty_inventory_returns_empty_json_arrays() {
        let dir = TempDir::new();
        Storage::open(dir.path.join(DB_FILE)).unwrap();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);

        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 0, "{stderr}");
        assert_eq!(stdout.trim(), "[]");

        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        assert_eq!(stdout.trim(), "[]");
    }

    #[test]
    fn missing_database_writes_stderr_and_exits_nonzero() {
        let dir = TempDir::new();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 1);
        assert!(stdout.is_empty());
        assert!(stderr.contains("farhop-cli:"));
        assert!(stderr.contains("could not read inventory"));
        assert!(!dir.path.join(DB_FILE).exists());
    }

    #[test]
    fn unknown_command_writes_stderr_and_exits_nonzero() {
        let map = env_map(&[]);
        let (code, stdout, stderr) = run_with(&["launch"], &map);
        assert_eq!(code, 1);
        assert!(stdout.is_empty());
        assert!(stderr.contains("unknown command"));
    }

    #[test]
    fn override_dir_is_used_instead_of_default() {
        let dir = TempDir::new();
        seed_inventory(&dir.path);
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let resolved = resolve_data_dir(&lookup(&map));
        assert_eq!(resolved, dir.path);

        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 0, "{stderr}");
        let devices: Vec<Device> = serde_json::from_str(stdout.trim()).unwrap();
        assert!(devices
            .iter()
            .any(|device| device.display_name == "lab-box"));
    }

    #[test]
    fn blank_override_falls_back_to_default_path() {
        let map = env_map(&[(DATA_DIR_ENV, "   ")]);
        assert_eq!(resolve_data_dir(&lookup(&map)), resolve_data_dir(&|_| None));
    }

    #[test]
    fn process_env_override_is_honored() {
        let _guard = lock_env();
        let dir = TempDir::new();
        seed_inventory(&dir.path);
        std::env::set_var(DATA_DIR_ENV, &dir.path);
        let resolved = resolve_data_dir(&|key| std::env::var(key).ok());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let code = run(
            &["list-recents".to_string()],
            &mut stdout,
            &mut stderr,
            &|key| std::env::var(key).ok(),
        );
        std::env::remove_var(DATA_DIR_ENV);
        assert_eq!(resolved, dir.path);
        assert_eq!(code, 0, "{}", String::from_utf8_lossy(&stderr));
        let recents: Vec<RecentLaunch> =
            serde_json::from_str(String::from_utf8(stdout).unwrap().trim()).unwrap();
        assert_eq!(recents[0].label, "lab-box");
    }

    #[test]
    fn hidden_saved_device_is_included() {
        let dir = TempDir::new();
        let storage = Storage::open(dir.path.join(DB_FILE)).unwrap();
        let mut device = sample_device("dev-hidden", "hidden-box", "192.0.2.51");
        device.hidden = true;
        storage.upsert_device(&device).unwrap();
        drop(storage);

        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 0, "{stderr}");
        let devices: Vec<Device> = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(devices.len(), 1);
        assert!(devices[0].hidden);
    }
}
