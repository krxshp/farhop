//! Headless JSON CLI that reads and writes the same SQLite inventory as the desktop app.

mod connections;
mod import_raycast;
mod validate;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use farhop_core::importers::read_ssh_config_hosts;
use farhop_core::launcher::{NativeOsLauncher, OsLauncher};
use farhop_core::model::{Device, RecentLaunch};
use farhop_core::reconciler::{reconcile_devices, SplitRule};
use farhop_core::storage::Storage;
use serde::Serialize;
use validate::{
    parse_json, parse_optional_object, require_id, validate_device, validate_recent, DeviceIdInput,
    DeviceInput, RecentIdInput, RecentInput, SetPinnedInput,
};

/// Environment override for the Farhop data directory.
pub const DATA_DIR_ENV: &str = "FARHOP_DATA_DIR";

/// Desktop app identifier used for the default data directory.
pub const APP_IDENTIFIER: &str = "app.farhop.desktop";

const DB_FILE: &str = "farhop.db";
const SPLIT_RULES_FILE: &str = "split-rules.json";
const RECENTS_LIMIT: usize = 50;

const USAGE: &str = "Usage: farhop-cli <ping|list-devices|list-recents|upsert-device|delete-device|set-pinned|record-recent|remove-recent|clear-recents|import-raycast|import-raycast-tolerant|list-ssh-hosts|list-rdp-profiles|connect|plan-connection|ssh-command>";
const MAX_STDIN_BYTES: u64 = 1_048_576;

/// Looks up an environment variable. Tests can inject a fake map.
pub type EnvLookup<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Ping payload written to stdout.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct PingResponse {
    pub ok: bool,
    pub app_version: String,
    pub core_version: String,
    pub capabilities: Vec<&'static str>,
}

/// Runs one CLI command. Success JSON goes to stdout. Errors go to stderr.
/// Write commands read one JSON document from stdin.
pub fn run<R: Read, W: Write, E: Write>(
    args: &[String],
    stdin: &mut R,
    stdout: &mut W,
    stderr: &mut E,
    env: EnvLookup<'_>,
) -> i32 {
    match dispatch(args, stdin, env) {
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

fn dispatch<R: Read>(
    args: &[String],
    stdin: &mut R,
    env: EnvLookup<'_>,
) -> Result<String, CliError> {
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
            capabilities: vec!["connect", "import-raycast-tolerant"],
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
        "upsert-device" => upsert_device_command(env, &read_stdin(stdin)?),
        "delete-device" => delete_device_command(env, &read_stdin(stdin)?),
        "set-pinned" => set_pinned_command(env, &read_stdin(stdin)?),
        "record-recent" => record_recent_command(env, &read_stdin(stdin)?),
        "remove-recent" => remove_recent_command(env, &read_stdin(stdin)?),
        "clear-recents" => clear_recents_command(env, &read_stdin(stdin)?),
        "import-raycast" | "import-raycast-tolerant" => import_raycast_command(
            env,
            &read_stdin(stdin)?,
            command == "import-raycast-tolerant",
        ),
        "list-ssh-hosts" => {
            to_json(&read_ssh_config_hosts().map_err(|error| CliError::Message(error.to_string()))?)
        }
        "list-rdp-profiles" => {
            let input: connections::FolderInput =
                parse_json(&read_stdin(stdin)?).map_err(CliError::Message)?;
            to_json(&connections::rdp_profiles(&input.folder)?)
        }
        "ssh-command" => to_json(&connections::ssh_command(&read_stdin(stdin)?)?),
        "connect" | "plan-connection" => {
            let data_dir = resolve_data_dir(env);
            let storage = open_inventory_write(&data_dir)?;
            let launcher = if command == "connect" {
                Some(&NativeOsLauncher as &dyn OsLauncher)
            } else {
                None
            };
            to_json(&connections::connection(
                &storage,
                &data_dir,
                &read_stdin(stdin)?,
                launcher,
            )?)
        }
        other => Err(CliError::Message(format!(
            "unknown command '{other}'. {USAGE}"
        ))),
    }
}

fn load_devices(env: EnvLookup<'_>) -> Result<Vec<Device>, CliError> {
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory(&data_dir)?;
    load_devices_from(&storage, &data_dir)
}

fn load_devices_from(storage: &Storage, data_dir: &Path) -> Result<Vec<Device>, CliError> {
    let settings = storage
        .get_settings()
        .map_err(|err| CliError::Message(err.to_string()))?;
    let saved = storage
        .list_devices(true)
        .map_err(|err| CliError::Message(err.to_string()))?;
    let cached = storage
        .list_discovery_cache(None)
        .map_err(|err| CliError::Message(err.to_string()))?;
    let split_rules = load_split_rules(data_dir);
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
        .list_visible_recents(RECENTS_LIMIT)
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

fn open_inventory_write(data_dir: &Path) -> Result<Storage, CliError> {
    let db_path = data_dir.join(DB_FILE);
    Storage::open(&db_path).map_err(|err| {
        CliError::Message(format!(
            "could not write inventory at {}: {err}",
            db_path.display()
        ))
    })
}

fn read_stdin<R: Read>(stdin: &mut R) -> Result<String, CliError> {
    let mut limited = stdin.take(MAX_STDIN_BYTES + 1);
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|err| CliError::Message(format!("could not read stdin: {err}")))?;
    if buf.len() as u64 > MAX_STDIN_BYTES {
        return Err(CliError::Message("stdin JSON exceeds 1 MiB".to_string()));
    }
    String::from_utf8(buf).map_err(|_| CliError::Message("stdin must be UTF-8 JSON".to_string()))
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn to_json<T: Serialize>(value: &T) -> Result<String, CliError> {
    serde_json::to_string(value).map_err(|err| CliError::Message(err.to_string()))
}

fn upsert_device_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    let input: DeviceInput = parse_json(stdin).map_err(CliError::Message)?;
    let device = validate_device(input, now_ms()).map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    storage
        .upsert_device(&device)
        .map_err(|err| CliError::Message(err.to_string()))?;
    let saved = storage
        .get_device(&device.id)
        .map_err(|err| CliError::Message(err.to_string()))?
        .ok_or_else(|| CliError::Message("saved device could not be reloaded".to_string()))?;
    to_json(&saved)
}

fn delete_device_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    let input: DeviceIdInput = parse_json(stdin).map_err(CliError::Message)?;
    let device_id = require_id(&input.device_id, "device_id").map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    let deleted = storage
        .delete_device(&device_id)
        .map_err(|err| CliError::Message(err.to_string()))?;
    to_json(&DeleteDeviceResponse { deleted })
}

fn set_pinned_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    let input: SetPinnedInput = parse_json(stdin).map_err(CliError::Message)?;
    let device_id = require_id(&input.device_id, "device_id").map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    let updated = storage
        .set_device_pinned(&device_id, input.pinned)
        .map_err(|err| CliError::Message(err.to_string()))?;
    if !updated {
        persist_cached_pin(&storage, &data_dir, &device_id, input.pinned)?;
    }
    to_json(&SetPinnedResponse {
        updated: true,
        device_id,
        pinned: input.pinned,
    })
}

fn persist_cached_pin(
    storage: &Storage,
    data_dir: &Path,
    device_id: &str,
    pinned: bool,
) -> Result<(), CliError> {
    let mut device = load_devices_from(storage, data_dir)?
        .into_iter()
        .find(|device| device.id == device_id)
        .ok_or_else(|| CliError::Message(format!("Device '{device_id}' was not found.")))?;
    device.pinned = pinned;
    storage
        .upsert_device(&device)
        .map_err(|err| CliError::Message(err.to_string()))
}

fn record_recent_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    let input: RecentInput = parse_json(stdin).map_err(CliError::Message)?;
    let recent = validate_recent(input, now_ms()).map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    storage
        .record_recent(&recent)
        .map_err(|err| CliError::Message(err.to_string()))?;
    to_json(&recent)
}

fn remove_recent_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    let input: RecentIdInput = parse_json(stdin).map_err(CliError::Message)?;
    let recent_id = require_id(&input.recent_id, "recent_id").map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    let removed = storage
        .remove_recent(&recent_id)
        .map_err(|err| CliError::Message(err.to_string()))?;
    to_json(&RemoveRecentResponse { removed })
}

fn import_raycast_command(
    env: EnvLookup<'_>,
    stdin: &str,
    skip_invalid: bool,
) -> Result<String, CliError> {
    let dump = import_raycast::parse_dump(stdin, skip_invalid).map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    let summary =
        import_raycast::import_raycast(&storage, dump, now_ms()).map_err(CliError::Message)?;
    to_json(&summary)
}

fn clear_recents_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    parse_optional_object(stdin).map_err(CliError::Message)?;
    let data_dir = resolve_data_dir(env);
    let storage = open_inventory_write(&data_dir)?;
    storage
        .clear_recents()
        .map_err(|err| CliError::Message(err.to_string()))?;
    to_json(&OkResponse { ok: true })
}

#[derive(Serialize)]
struct DeleteDeviceResponse {
    deleted: bool,
}

#[derive(Serialize)]
struct SetPinnedResponse {
    updated: bool,
    device_id: String,
    pinned: bool,
}

#[derive(Serialize)]
struct RemoveRecentResponse {
    removed: bool,
}

#[derive(Serialize)]
struct OkResponse {
    ok: bool,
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
        run_with_input(args, map, "")
    }

    fn run_with_input(
        args: &[&str],
        map: &HashMap<String, String>,
        stdin: &str,
    ) -> (i32, String, String) {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        let mut stdin = std::io::Cursor::new(stdin.as_bytes().to_vec());
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        let lookup = lookup(map);
        let code = run(&args, &mut stdin, &mut stdout, &mut stderr, &lookup);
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
            &mut std::io::empty(),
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

    #[test]
    fn list_recents_hides_linked_hidden_devices_and_keeps_unlinked_history() {
        let dir = TempDir::new();
        let storage = Storage::open(dir.path.join(DB_FILE)).unwrap();
        let mut hidden = sample_device("dev-hidden", "hidden-box", "192.0.2.51");
        hidden.hidden = true;
        storage.upsert_device(&hidden).unwrap();
        storage
            .upsert_device(&sample_device("dev-lab", "lab-box", "192.0.2.50"))
            .unwrap();
        storage
            .record_recent(&RecentLaunch {
                id: "recent-hidden".to_string(),
                device_id: Some("dev-hidden".to_string()),
                label: "hidden-box".to_string(),
                protocol: Protocol::Ssh,
                target_key: "ssh:192.0.2.51".to_string(),
                payload_json: "{\"host\":\"192.0.2.51\"}".to_string(),
                launched_at: 3,
            })
            .unwrap();
        storage
            .record_recent(&RecentLaunch {
                id: "recent-direct".to_string(),
                device_id: None,
                label: "192.0.2.52".to_string(),
                protocol: Protocol::Ssh,
                target_key: "ssh:192.0.2.52".to_string(),
                payload_json: "{\"host\":\"192.0.2.52\"}".to_string(),
                launched_at: 2,
            })
            .unwrap();
        storage.record_recent(&sample_recent()).unwrap();
        drop(storage);

        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        let recents: Vec<RecentLaunch> = serde_json::from_str(stdout.trim()).unwrap();
        let ids: Vec<&str> = recents.iter().map(|recent| recent.id.as_str()).collect();
        assert!(ids.contains(&"recent-direct"));
        assert!(ids.contains(&"recent-1"));
        assert!(!ids.contains(&"recent-hidden"));

        let storage = Storage::open(dir.path.join(DB_FILE)).unwrap();
        storage.set_device_hidden("dev-hidden", false).unwrap();
        drop(storage);
        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        let recents: Vec<RecentLaunch> = serde_json::from_str(stdout.trim()).unwrap();
        assert!(recents.iter().any(|recent| recent.id == "recent-hidden"));
    }

    #[test]
    fn upsert_device_saves_and_returns_normalized_json() {
        let dir = TempDir::new();
        Storage::open(dir.path.join(DB_FILE)).unwrap();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let mut device = sample_device("dev-new", " Lab-Box ", "192.0.2.60");
        device.tags = vec![" Homelab ".to_string(), "gpu".to_string()];
        let stdin = serde_json::to_string(&device).unwrap();

        let (code, stdout, stderr) = run_with_input(&["upsert-device"], &map, &stdin);
        assert_eq!(code, 0, "{stderr}");
        assert!(stderr.is_empty());
        let saved: Device = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(saved.id, "dev-new");
        assert_eq!(saved.nickname.as_deref(), Some("lab-box"));
        assert_eq!(saved.tags, vec!["gpu".to_string(), "homelab".to_string()]);
        assert!(saved.saved);

        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 0, "{stderr}");
        let devices: Vec<Device> = serde_json::from_str(stdout.trim()).unwrap();
        assert!(devices.iter().any(|item| item.id == "dev-new"));
    }

    #[test]
    fn upsert_device_generates_empty_ids() {
        let dir = TempDir::new();
        Storage::open(dir.path.join(DB_FILE)).unwrap();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let mut device = sample_device("", "office-pc", "192.0.2.61");
        device.endpoints[0].id.clear();
        let stdin = serde_json::to_string(&device).unwrap();

        let (code, stdout, stderr) = run_with_input(&["upsert-device"], &map, &stdin);
        assert_eq!(code, 0, "{stderr}");
        let saved: Device = serde_json::from_str(stdout.trim()).unwrap();
        assert!(!saved.id.trim().is_empty());
        assert!(!saved.endpoints[0].id.trim().is_empty());
        assert_eq!(saved.endpoints[0].device_id, saved.id);
    }

    #[test]
    fn upsert_device_rejects_duplicate_nickname_and_invalid_host() {
        let dir = TempDir::new();
        seed_inventory(&dir.path);
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);

        let duplicate = sample_device("dev-other", "LAB-BOX", "192.0.2.62");
        let (code, stdout, stderr) = run_with_input(
            &["upsert-device"],
            &map,
            &serde_json::to_string(&duplicate).unwrap(),
        );
        assert_eq!(code, 1);
        assert!(stdout.is_empty());
        assert!(stderr.contains("duplicate nickname"));

        let mut invalid = sample_device("dev-bad", "bad-host", "not a host");
        invalid.endpoints[0].host = Some("not a host".to_string());
        let (code, stdout, stderr) = run_with_input(
            &["upsert-device"],
            &map,
            &serde_json::to_string(&invalid).unwrap(),
        );
        assert_eq!(code, 1);
        assert!(stdout.is_empty());
        assert!(stderr.contains("farhop-cli:"));
        assert!(stderr.to_lowercase().contains("host"));
    }

    #[test]
    fn delete_device_and_set_pinned_update_inventory() {
        let dir = TempDir::new();
        seed_inventory(&dir.path);
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);

        let (code, stdout, stderr) = run_with_input(
            &["set-pinned"],
            &map,
            r#"{"device_id":"dev-lab","pinned":true}"#,
        );
        assert_eq!(code, 0, "{stderr}");
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(payload["pinned"], true);
        assert_eq!(payload["updated"], true);

        let storage = Storage::open_read_only(dir.path.join(DB_FILE)).unwrap();
        assert!(storage.get_device("dev-lab").unwrap().unwrap().pinned);
        drop(storage);

        let (code, stdout, stderr) =
            run_with_input(&["delete-device"], &map, r#"{"device_id":"dev-lab"}"#);
        assert_eq!(code, 0, "{stderr}");
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(payload["deleted"], true);

        let storage = Storage::open_read_only(dir.path.join(DB_FILE)).unwrap();
        assert!(storage.get_device("dev-lab").unwrap().is_none());
    }

    #[test]
    fn set_pinned_persists_discovered_device() {
        let dir = TempDir::new();
        seed_inventory(&dir.path);
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);

        let (code, stdout, stderr) = run_with_input(
            &["set-pinned"],
            &map,
            r#"{"device_id":"discovered:tailscale:node-nas","pinned":true}"#,
        );
        assert_eq!(code, 0, "{stderr}");
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(payload["pinned"], true);

        let storage = Storage::open_read_only(dir.path.join(DB_FILE)).unwrap();
        let saved = storage
            .get_device("discovered:tailscale:node-nas")
            .unwrap()
            .expect("discovered device saved");
        assert!(saved.pinned);
        assert_eq!(saved.display_name, "nas");
    }

    #[test]
    fn recents_write_commands_dedupe_remove_and_clear() {
        let dir = TempDir::new();
        Storage::open(dir.path.join(DB_FILE)).unwrap();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let first = sample_recent();
        let mut second = sample_recent();
        second.id = "recent-2".to_string();
        second.launched_at = 20;

        let (code, stdout, stderr) = run_with_input(
            &["record-recent"],
            &map,
            &serde_json::to_string(&first).unwrap(),
        );
        assert_eq!(code, 0, "{stderr}");
        let recorded: RecentLaunch = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(recorded.target_key, "ssh:lab-box");

        let (code, _, stderr) = run_with_input(
            &["record-recent"],
            &map,
            &serde_json::to_string(&second).unwrap(),
        );
        assert_eq!(code, 0, "{stderr}");

        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        let recents: Vec<RecentLaunch> = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(recents.len(), 1);
        assert_eq!(recents[0].id, "recent-2");

        let (code, stdout, stderr) =
            run_with_input(&["remove-recent"], &map, r#"{"recent_id":"recent-2"}"#);
        assert_eq!(code, 0, "{stderr}");
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(payload["removed"], true);

        run_with_input(
            &["record-recent"],
            &map,
            &serde_json::to_string(&first).unwrap(),
        );
        let (code, stdout, stderr) = run_with_input(&["clear-recents"], &map, "{}");
        assert_eq!(code, 0, "{stderr}");
        let payload: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(payload["ok"], true);

        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        assert_eq!(stdout.trim(), "[]");
    }

    #[test]
    fn recents_are_pruned_to_latest_fifty() {
        let dir = TempDir::new();
        Storage::open(dir.path.join(DB_FILE)).unwrap();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        for index in 0..55 {
            let recent = RecentLaunch {
                id: format!("recent-bulk-{index}"),
                device_id: Some("dev-lab".to_string()),
                label: format!("Target {index}"),
                protocol: farhop_core::model::Protocol::Rdp,
                target_key: format!("rdp:192.0.2.{index}"),
                payload_json: "{}".to_string(),
                launched_at: 1_000 + index,
            };
            let (code, _, stderr) = run_with_input(
                &["record-recent"],
                &map,
                &serde_json::to_string(&recent).unwrap(),
            );
            assert_eq!(code, 0, "{stderr}");
        }

        let (code, stdout, stderr) = run_with(&["list-recents"], &map);
        assert_eq!(code, 0, "{stderr}");
        let recents: Vec<RecentLaunch> = serde_json::from_str(stdout.trim()).unwrap();
        assert_eq!(recents.len(), 50);
        assert_eq!(recents[0].target_key, "rdp:192.0.2.54");
    }

    #[test]
    fn write_commands_reject_credentials_in_urls() {
        let dir = TempDir::new();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let url = "https://example.test/?password=placeholder";
        let device = serde_json::json!({
            "display_name": "Example",
            "default_protocol": "url",
            "endpoints": [{"protocol": "url", "custom_url": url}]
        });
        let recent = serde_json::json!({
            "protocol": "url",
            "target_key": format!("url:{url}")
        });

        for (command, input) in [("upsert-device", device), ("record-recent", recent)] {
            let (code, stdout, stderr) = run_with_input(&[command], &map, &input.to_string());
            assert_eq!(code, 1);
            assert!(stdout.is_empty());
            assert!(stderr.contains("embedded credentials"));
            assert!(!stderr.contains("placeholder"));
        }
        assert!(!dir.path.join(DB_FILE).exists());
    }

    #[test]
    fn write_command_rejects_invalid_json_without_creating_on_read() {
        let dir = TempDir::new();
        let map = env_map(&[(DATA_DIR_ENV, dir.path.to_str().unwrap())]);
        let (code, stdout, stderr) = run_with_input(&["upsert-device"], &map, "{");
        assert_eq!(code, 1);
        assert!(stdout.is_empty());
        assert!(stderr.contains("farhop-cli:"));

        let (code, stdout, stderr) = run_with(&["list-devices"], &map);
        assert_eq!(code, 1);
        assert!(stdout.is_empty());
        assert!(stderr.contains("could not read inventory"));
        assert!(!dir.path.join(DB_FILE).exists());
    }
}
