//! System tray / menu bar icon and dynamic native menu.

use farhop_core::model::{Device, OnlineStatus, RecentLaunch};
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{AppHandle, Emitter, Manager, Runtime};

use crate::state::AppState;
use crate::windows;

/// Stable tray icon id used when rebuilding the menu.
pub const TRAY_ID: &str = "main-tray";

#[cfg(target_os = "macos")]
const TRAY_ICON_PNG: &[u8] = include_bytes!("../icons/tray@2x.png");
#[cfg(not(target_os = "macos"))]
const TRAY_ICON_PNG: &[u8] = include_bytes!("../icons/tray-windows@2x.png");

/// Pure tray menu model used by the native menu and headless tests.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuModel {
    pub open_quick_switcher: String,
    pub pinned: Vec<TrayLaunchItem>,
    pub recents: Vec<TrayLaunchItem>,
    pub refresh_label: String,
}

/// One pinned or recent tray row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayLaunchItem {
    pub id: String,
    pub label: String,
    pub device_id: Option<String>,
}

/// Builds tray menu labels from the current inventory.
pub fn build_tray_menu_model(
    hotkey: &str,
    devices: &[Device],
    recents: &[RecentLaunch],
) -> TrayMenuModel {
    let pinned = devices
        .iter()
        .filter(|device| device.pinned && !device.hidden)
        .take(5)
        .map(|device| TrayLaunchItem {
            id: format!("pinned:{}", device.id),
            label: device_label(device),
            device_id: Some(device.id.clone()),
        })
        .collect();
    let recents = recents
        .iter()
        .filter(|recent| !recent_is_from_hidden_device(recent, devices))
        .take(5)
        .map(|recent| TrayLaunchItem {
            id: format!("recent:{}", recent.id),
            label: recent.label.clone(),
            device_id: recent.device_id.clone(),
        })
        .collect();
    let online = devices
        .iter()
        .filter(|device| !device.hidden && device.online_status == OnlineStatus::Online)
        .count();
    TrayMenuModel {
        open_quick_switcher: format!("Open Quick Switcher ({hotkey})"),
        pinned,
        recents,
        refresh_label: format!("Refresh Discovery ({online} online)"),
    }
}

/// Returns true when a recent belongs to a hidden machine.
pub fn recent_is_from_hidden_device(recent: &RecentLaunch, devices: &[Device]) -> bool {
    recent.device_id.as_ref().is_some_and(|device_id| {
        devices
            .iter()
            .any(|device| device.id == *device_id && device.hidden)
    })
}

/// Returns true when a tray recent row may still be launched.
pub fn tray_recent_can_launch(
    recent_id: &str,
    devices: &[Device],
    recents: &[RecentLaunch],
) -> bool {
    recents
        .iter()
        .find(|recent| recent.id == recent_id)
        .is_some_and(|recent| !recent_is_from_hidden_device(recent, devices))
}

fn device_label(device: &Device) -> String {
    device
        .nickname
        .clone()
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| device.display_name.clone())
}

/// Creates the tray icon and attaches the first menu.
pub fn setup_tray<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> Result<(), String> {
    let menu = build_native_menu(app, state)?;
    let icon = Image::from_bytes(TRAY_ICON_PNG).map_err(|err| err.to_string())?;
    let tray = TrayIconBuilder::with_id(TRAY_ID);
    #[cfg(target_os = "macos")]
    let tray = tray.icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let tray = tray.icon(icon);
    tray.tooltip("Farhop")
        .menu(&menu)
        .show_menu_on_left_click(true)
        .on_menu_event(|app, event| {
            handle_menu_event(app, event.id().as_ref());
        })
        .build(app)
        .map_err(|err| err.to_string())?;
    Ok(())
}

/// Rebuilds the native tray menu after inventory, recents, or hotkey changes.
pub fn rebuild_tray_menu<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> Result<(), String> {
    let Some(tray) = app.tray_by_id(TRAY_ID) else {
        return Ok(());
    };
    let menu = build_native_menu(app, state)?;
    tray.set_menu(Some(menu)).map_err(|err| err.to_string())
}

fn build_native_menu<R: Runtime>(app: &AppHandle<R>, state: &AppState) -> Result<Menu<R>, String> {
    let settings = state.settings()?;
    let devices = state.cached_devices();
    let recents = state
        .storage
        .list_recents(50)
        .map_err(|err| err.to_string())?;
    let model = build_tray_menu_model(&settings.global_hotkey, &devices, &recents);

    let open_switcher = MenuItem::with_id(
        app,
        "open-quick-switcher",
        &model.open_quick_switcher,
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let separator_top = PredefinedMenuItem::separator(app).map_err(|err| err.to_string())?;
    let pinned_header = MenuItem::with_id(app, "pinned-header", "Pinned", false, None::<&str>)
        .map_err(|err| err.to_string())?;
    let recent_header = MenuItem::with_id(app, "recent-header", "Recent", false, None::<&str>)
        .map_err(|err| err.to_string())?;
    let separator_bottom = PredefinedMenuItem::separator(app).map_err(|err| err.to_string())?;
    let refresh = MenuItem::with_id(
        app,
        "refresh-discovery",
        &model.refresh_label,
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let open_app = MenuItem::with_id(app, "open-farhop", "Open Farhop", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let settings_item = MenuItem::with_id(app, "settings", "Settings...", true, None::<&str>)
        .map_err(|err| err.to_string())?;
    let updates_item = MenuItem::with_id(
        app,
        "check-for-updates",
        "Check for Updates...",
        true,
        None::<&str>,
    )
    .map_err(|err| err.to_string())?;
    let quit = MenuItem::with_id(app, "quit", "Quit Farhop", true, None::<&str>)
        .map_err(|err| err.to_string())?;

    let mut pinned_items = Vec::new();
    if model.pinned.is_empty() {
        pinned_items.push(
            MenuItem::with_id(
                app,
                "pinned-empty",
                "No pinned devices",
                false,
                None::<&str>,
            )
            .map_err(|err| err.to_string())?,
        );
    } else {
        for item in &model.pinned {
            pinned_items.push(
                MenuItem::with_id(app, &item.id, &item.label, true, None::<&str>)
                    .map_err(|err| err.to_string())?,
            );
        }
    }

    let mut recent_items = Vec::new();
    if model.recents.is_empty() {
        recent_items.push(
            MenuItem::with_id(
                app,
                "recent-empty",
                "No recent connections",
                false,
                None::<&str>,
            )
            .map_err(|err| err.to_string())?,
        );
    } else {
        for item in &model.recents {
            recent_items.push(
                MenuItem::with_id(app, &item.id, &item.label, true, None::<&str>)
                    .map_err(|err| err.to_string())?,
            );
        }
    }

    let mut items: Vec<&dyn tauri::menu::IsMenuItem<R>> =
        vec![&open_switcher, &separator_top, &pinned_header];
    for item in &pinned_items {
        items.push(item);
    }
    items.push(&recent_header);
    for item in &recent_items {
        items.push(item);
    }
    items.extend_from_slice(&[
        &separator_bottom as &dyn tauri::menu::IsMenuItem<R>,
        &refresh,
        &open_app,
        &settings_item,
        &updates_item,
        &quit,
    ]);

    Menu::with_items(app, &items).map_err(|err| err.to_string())
}

fn handle_menu_event<R: Runtime>(app: &AppHandle<R>, id: &str) {
    match id {
        "open-quick-switcher" => {
            let _ = windows::show_quick_switcher(app);
        }
        "refresh-discovery" => {
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(state) = app.try_state::<AppState>() {
                    let _ = state.refresh_all().await;
                    let _ = rebuild_tray_menu(&app, &state);
                    emit_inventory_events(&app, &state);
                }
            });
        }
        "open-farhop" => {
            let _ = windows::show_main_window(app, None);
        }
        "settings" => {
            let _ = windows::show_main_window(app, Some("settings"));
        }
        "check-for-updates" => {
            let _ = windows::show_main_window(app, Some("settings"));
        }
        "quit" => {
            app.exit(0);
        }
        other => {
            if let Some(device_id) = other.strip_prefix("pinned:") {
                launch_from_tray(app, device_id, None);
            } else if let Some(recent_id) = other.strip_prefix("recent:") {
                launch_recent_from_tray(app, recent_id);
            }
        }
    }
}

fn launch_recent_from_tray<R: Runtime>(app: &AppHandle<R>, recent_id: &str) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let recents = state.storage.list_recents(50).unwrap_or_default();
    let devices = state.cached_devices();
    if tray_recent_can_launch(recent_id, &devices, &recents) {
        let _ = state.launch_recent(recent_id);
        let _ = windows::hide_quick_switcher(app);
        let _ = rebuild_tray_menu(app, &state);
        emit_inventory_events(app, &state);
    }
}

fn launch_from_tray<R: Runtime>(app: &AppHandle<R>, device_id: &str, protocol: Option<&str>) {
    let Some(state) = app.try_state::<AppState>() else {
        return;
    };
    let _ = state.launch_device(device_id, protocol, None);
    let _ = windows::hide_quick_switcher(app);
    let _ = rebuild_tray_menu(app, &state);
    emit_inventory_events(app, &state);
}

/// Emits device and status events after inventory changes.
pub fn emit_inventory_events<R: Runtime>(app: &AppHandle<R>, state: &AppState) {
    if let Ok(snapshot) = state.snapshot() {
        let _ = app.emit("farhop://devices-updated", &snapshot.devices);
        let _ = app.emit("farhop://status-updated", &snapshot.providers);
    }
}
