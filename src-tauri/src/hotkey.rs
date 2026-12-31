//! Global Quick Switcher hotkey registration and conflict reporting.

use tauri::{AppHandle, Manager, Runtime};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, ShortcutState};

use crate::state::AppState;
use crate::tray;
use crate::windows;

/// Registers the configured hotkey, replacing any previous registration.
pub fn register_hotkey<R: Runtime>(app: &AppHandle<R>, hotkey: &str) -> Option<String> {
    let shortcuts = app.global_shortcut();
    let _ = shortcuts.unregister_all();
    match shortcuts.on_shortcut(hotkey, |app, _shortcut, event| {
        if event.state == ShortcutState::Pressed {
            let _ = windows::toggle_quick_switcher(app);
        }
    }) {
        Ok(()) => {
            set_hotkey_error(app, None);
            None
        }
        Err(err) => {
            let message = format!("Could not register hotkey {hotkey}: {err}");
            set_hotkey_error(app, Some(message.clone()));
            Some(message)
        }
    }
}

/// Re-registers the hotkey after Settings changes and refreshes the tray label.
pub fn update_hotkey<R: Runtime>(app: &AppHandle<R>, hotkey: &str) {
    register_hotkey(app, hotkey);
    if let Some(state) = app.try_state::<AppState>() {
        let _ = tray::rebuild_tray_menu(app, &state);
    }
}

fn set_hotkey_error<R: Runtime>(app: &AppHandle<R>, error: Option<String>) {
    if let Some(state) = app.try_state::<AppState>() {
        *state
            .hotkey_error
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = error;
    }
}
