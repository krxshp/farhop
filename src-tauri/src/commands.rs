//! Typed Tauri commands that delegate to `farhop-core` and shell state.

use std::fs;
use std::path::{Path, PathBuf};

use farhop_core::launcher::LaunchPlan;
use farhop_core::model::{AppSettings, Device, DeviceSource, RecentLaunch};
use farhop_core::protocols::parse_rdp_file_bytes;
use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_autostart::ManagerExt;

use crate::hotkey;
use crate::state::{
    detect_installed_clients as detect_clients, parse_import_mode, AppSnapshot, AppState,
    DetectedClient, PortProbeResult,
};
use crate::tray;
use crate::updater::{self, UpdateCheckResult};
use crate::windows;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PingResponse {
    pub app_version: String,
    pub core_version: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedRdpLaunchFields {
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
}

fn has_rdp_profile_extension(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("rdp") || ext.eq_ignore_ascii_case("rdpw"))
}

fn canonical_file_inside_dir(path: &Path, dir: &Path) -> Option<PathBuf> {
    let canonical_dir = fs::canonicalize(dir).ok()?;
    let canonical_file = fs::canonicalize(path).ok()?;
    if !canonical_file.is_file() {
        return None;
    }
    if canonical_file == canonical_dir || !canonical_file.starts_with(&canonical_dir) {
        return None;
    }
    Some(canonical_file)
}

pub(crate) fn read_generated_rdp_fields_from_dir(
    path: &str,
    cache_dir: &Path,
) -> Option<GeneratedRdpLaunchFields> {
    let requested = Path::new(path.trim());
    if path.trim().is_empty() || !has_rdp_profile_extension(requested) {
        return None;
    }
    let canonical_file = canonical_file_inside_dir(requested, cache_dir)?;
    if !has_rdp_profile_extension(&canonical_file) {
        return None;
    }
    let bytes = fs::read(&canonical_file).ok()?;
    let fields = parse_rdp_file_bytes(&bytes);
    Some(GeneratedRdpLaunchFields {
        host: fields.host,
        port: fields.port,
        username: fields.username,
    })
}

#[tauri::command]
pub fn read_generated_rdp_fields(
    state: State<'_, AppState>,
    path: String,
) -> Option<GeneratedRdpLaunchFields> {
    read_generated_rdp_fields_from_dir(&path, &state.rdp_cache_dir)
}

#[tauri::command]
pub fn ping() -> PingResponse {
    PingResponse {
        app_version: env!("CARGO_PKG_VERSION").to_string(),
        core_version: farhop_core::core_version().to_string(),
    }
}

#[tauri::command]
pub fn get_snapshot(state: State<'_, AppState>) -> Result<AppSnapshot, String> {
    state.snapshot()
}

#[tauri::command]
pub fn list_devices(state: State<'_, AppState>) -> Result<Vec<Device>, String> {
    Ok(state.cached_devices())
}

#[tauri::command]
pub fn upsert_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device: Device,
) -> Result<(), String> {
    state
        .storage
        .upsert_device(&device)
        .map_err(|err| err.to_string())?;
    state.rebuild_from_storage()?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(())
}

#[tauri::command]
pub fn delete_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
) -> Result<bool, String> {
    let deleted = state
        .storage
        .delete_device(&device_id)
        .map_err(|err| err.to_string())?;
    state.rebuild_from_storage()?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(deleted)
}

#[tauri::command]
pub fn set_device_pinned(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
    pinned: bool,
) -> Result<bool, String> {
    let updated = state
        .storage
        .set_device_pinned(&device_id, pinned)
        .map_err(|err| err.to_string())?;
    if !updated {
        persist_cached_flag(&state, &device_id, Some(pinned), None)?;
    }
    state.rebuild_from_storage()?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(true)
}

#[tauri::command]
pub fn set_device_hidden(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
    hidden: bool,
) -> Result<bool, String> {
    let updated = state
        .storage
        .set_device_hidden(&device_id, hidden)
        .map_err(|err| err.to_string())?;
    if !updated {
        persist_cached_flag(&state, &device_id, None, Some(hidden))?;
    }
    state.rebuild_from_storage()?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(true)
}

#[tauri::command]
pub fn list_recents(state: State<'_, AppState>) -> Result<Vec<RecentLaunch>, String> {
    state
        .storage
        .list_recents(50)
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn remove_recent(
    app: AppHandle,
    state: State<'_, AppState>,
    recent_id: String,
) -> Result<bool, String> {
    let removed = state
        .storage
        .remove_recent(&recent_id)
        .map_err(|err| err.to_string())?;
    tray::rebuild_tray_menu(&app, &state)?;
    Ok(removed)
}

#[tauri::command]
pub fn clear_recents(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state
        .storage
        .clear_recents()
        .map_err(|err| err.to_string())?;
    tray::rebuild_tray_menu(&app, &state)?;
    Ok(())
}

#[tauri::command]
pub fn launch_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
    protocol_override: Option<String>,
    host_override: Option<String>,
) -> Result<LaunchPlan, String> {
    let plan = state.launch_device(
        &device_id,
        protocol_override.as_deref(),
        host_override.as_deref(),
    )?;
    let _ = windows::hide_quick_switcher(&app);
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(plan)
}

#[tauri::command]
pub fn launch_recent(
    app: AppHandle,
    state: State<'_, AppState>,
    recent_id: String,
) -> Result<LaunchPlan, String> {
    let plan = state.launch_recent(&recent_id)?;
    let _ = windows::hide_quick_switcher(&app);
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(plan)
}

#[tauri::command]
pub fn launch_direct_query(
    app: AppHandle,
    state: State<'_, AppState>,
    query: String,
    protocol_override: Option<String>,
) -> Result<LaunchPlan, String> {
    let plan = state.launch_direct_query(&query, protocol_override.as_deref())?;
    let _ = windows::hide_quick_switcher(&app);
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(plan)
}

#[tauri::command]
pub fn copy_ssh_command(
    state: State<'_, AppState>,
    device_id: String,
    host_override: Option<String>,
) -> Result<Option<String>, String> {
    state.copy_ssh_command(&device_id, host_override.as_deref())
}

#[tauri::command]
pub fn send_wol(state: State<'_, AppState>, device_id: String) -> Result<(), String> {
    state.send_wol(&device_id)
}

#[tauri::command]
pub async fn wait_until_device_reachable(
    state: State<'_, AppState>,
    device_id: String,
    host_override: Option<String>,
    timeout_ms: Option<u64>,
    poll_interval_ms: Option<u64>,
) -> Result<bool, String> {
    state
        .wait_until_device_reachable(
            &device_id,
            host_override.as_deref(),
            timeout_ms.unwrap_or(2_000),
            poll_interval_ms.unwrap_or(250),
        )
        .await
}

#[tauri::command]
pub async fn probe_device_ports(
    state: State<'_, AppState>,
    device_id: String,
    host_override: Option<String>,
) -> Result<Vec<PortProbeResult>, String> {
    state
        .probe_device_ports(&device_id, host_override.as_deref())
        .await
}

#[tauri::command]
pub fn split_merged_device(
    app: AppHandle,
    state: State<'_, AppState>,
    device_id: String,
    source: String,
    source_key: String,
) -> Result<(), String> {
    let source = parse_device_source(&source)?;
    state.split_device(&device_id, source, &source_key)?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(())
}

#[tauri::command]
pub async fn refresh_discovery(app: AppHandle, state: State<'_, AppState>) -> Result<(), String> {
    state.refresh_all().await?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(())
}

#[tauri::command]
pub fn get_settings(state: State<'_, AppState>) -> Result<AppSettings, String> {
    state.settings()
}

#[tauri::command]
pub async fn save_settings(
    app: AppHandle,
    state: State<'_, AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let previous = state.save_settings(&settings)?;
    hotkey::update_hotkey(&app, &settings.global_hotkey);
    apply_autostart(&app, settings.launch_at_login);
    let refreshed = state
        .refresh_inventory_after_settings(&previous, &settings)
        .await?;
    tray::rebuild_tray_menu(&app, &state)?;
    if refreshed {
        tray::emit_inventory_events(&app, &state);
    }
    Ok(settings)
}

#[tauri::command]
pub async fn set_tailscale_api_token(
    app: AppHandle,
    state: State<'_, AppState>,
    token: String,
) -> Result<(), String> {
    state.set_tailscale_api_token(&token)?;
    refresh_inventory_after_token_change(&app, &state).await
}

#[tauri::command]
pub async fn clear_tailscale_api_token(
    app: AppHandle,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.clear_tailscale_api_token()?;
    refresh_inventory_after_token_change(&app, &state).await
}

#[tauri::command]
pub fn has_tailscale_api_token(state: State<'_, AppState>) -> Result<bool, String> {
    state.has_tailscale_api_token()
}

#[tauri::command]
pub fn detect_installed_clients() -> Vec<DetectedClient> {
    detect_clients()
}

#[tauri::command]
pub fn export_backup_json(state: State<'_, AppState>) -> Result<String, String> {
    state
        .storage
        .export_backup_json()
        .map_err(|err| err.to_string())
}

#[tauri::command]
pub fn import_backup_json(
    app: AppHandle,
    state: State<'_, AppState>,
    json: String,
    mode: String,
) -> Result<(), String> {
    let mode = parse_import_mode(&mode)?;
    state.import_backup_json(&json, mode)?;
    tray::rebuild_tray_menu(&app, &state)?;
    tray::emit_inventory_events(&app, &state);
    Ok(())
}

#[tauri::command]
pub fn hide_quick_switcher(app: AppHandle) -> Result<(), String> {
    windows::hide_quick_switcher(&app)
}

#[tauri::command]
pub fn show_main_window(app: AppHandle, section: Option<String>) -> Result<(), String> {
    windows::show_main_window(&app, section.as_deref())
}

#[tauri::command]
pub async fn check_for_updates(
    app: AppHandle,
    state: State<'_, AppState>,
    manual: Option<bool>,
) -> Result<UpdateCheckResult, String> {
    let settings = state.settings()?;
    Ok(
        updater::check_for_updates(&app, settings.auto_update_enabled, manual.unwrap_or(true))
            .await,
    )
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<UpdateCheckResult, String> {
    Ok(updater::install_update(&app).await)
}

async fn refresh_inventory_after_token_change(
    app: &AppHandle,
    state: &AppState,
) -> Result<(), String> {
    let refreshed = state
        .refresh_inventory_after_tailscale_token_change()
        .await?;
    if refreshed {
        tray::rebuild_tray_menu(app, state)?;
        tray::emit_inventory_events(app, state);
    }
    Ok(())
}

fn persist_cached_flag(
    state: &AppState,
    device_id: &str,
    pinned: Option<bool>,
    hidden: Option<bool>,
) -> Result<(), String> {
    let mut device = state.find_device(device_id)?;
    if let Some(pinned) = pinned {
        device.pinned = pinned;
    }
    if let Some(hidden) = hidden {
        device.hidden = hidden;
    }
    state
        .storage
        .upsert_device(&device)
        .map_err(|err| err.to_string())
}

fn parse_device_source(value: &str) -> Result<DeviceSource, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "manual" => Ok(DeviceSource::Manual),
        "tailscale" => Ok(DeviceSource::Tailscale),
        "mdns" => Ok(DeviceSource::Mdns),
        "ssh_config" | "ssh-config" => Ok(DeviceSource::SshConfig),
        "rdp_file" | "rdp-file" => Ok(DeviceSource::RdpFile),
        other => Err(format!("Unknown device source '{other}'.")),
    }
}

fn apply_autostart(app: &AppHandle, enabled: bool) {
    let manager = app.autolaunch();
    let _ = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TempTree {
        root: PathBuf,
        cache: PathBuf,
    }

    impl Drop for TempTree {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn temp_tree() -> TempTree {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let root = std::env::temp_dir().join(format!("farhop-rdp-fields-{nanos}"));
        let cache = root.join("Farhop").join("rdp-cache");
        fs::create_dir_all(&cache).expect("cache dir");
        TempTree { root, cache }
    }

    fn write_office_pc_rdp(path: &Path) {
        fs::write(
            path,
            "full address:s:192.0.2.10:3390\r\nusername:s:alex\r\nprompt for credentials:i:1\r\n",
        )
        .expect("write rdp");
    }

    #[test]
    fn read_generated_rdp_fields_returns_fields_from_farhop_cache() {
        let tree = temp_tree();
        let generated = tree.cache.join("office-pc.rdp");
        write_office_pc_rdp(&generated);

        let fields = read_generated_rdp_fields_from_dir(
            generated.to_str().expect("utf-8 path"),
            &tree.cache,
        )
        .expect("generated cache file");

        assert_eq!(fields.host.as_deref(), Some("192.0.2.10"));
        assert_eq!(fields.port, Some(3390));
        assert_eq!(fields.username.as_deref(), Some("alex"));
    }

    #[test]
    fn path_that_only_contains_rdp_cache_text_elsewhere_is_rejected() {
        let tree = temp_tree();
        let outsider_dir = tree.root.join("other").join("rdp-cache");
        fs::create_dir_all(&outsider_dir).expect("outsider dir");
        let outsider = outsider_dir.join("office-pc.rdp");
        write_office_pc_rdp(&outsider);

        assert!(read_generated_rdp_fields_from_dir(
            outsider.to_str().expect("utf-8 path"),
            &tree.cache,
        )
        .is_none());
    }

    #[test]
    fn cache_path_that_escapes_the_directory_returns_no_fields() {
        let tree = temp_tree();
        let escaped = tree.root.join("Farhop").join("office-pc.rdp");
        write_office_pc_rdp(&escaped);
        let traversal = tree.cache.join("..").join("office-pc.rdp");

        assert!(read_generated_rdp_fields_from_dir(
            traversal.to_str().expect("utf-8 path"),
            &tree.cache,
        )
        .is_none());
    }
}
