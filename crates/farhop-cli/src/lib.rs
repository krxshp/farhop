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

const USAGE: &str = "Usage: farhop-cli <ping|list-devices|list-recents|upsert-device|delete-device|set-pinned|record-recent|remove-recent|clear-recents|import-raycast|list-ssh-hosts|list-rdp-profiles|connect|plan-connection|ssh-command>";
const MAX_STDIN_BYTES: u64 = 1_048_576;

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
        "import-raycast" => import_raycast_command(env, &read_stdin(stdin)?),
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

fn import_raycast_command(env: EnvLookup<'_>, stdin: &str) -> Result<String, CliError> {
    let dump = import_raycast::parse_dump(stdin).map_err(CliError::Message)?;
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
