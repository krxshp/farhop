//! Quick Switcher and Main Window lifecycle helpers.

use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, Runtime, WebviewWindow, Window, WindowEvent,
};

use crate::state::AppState;

const QUICK_SWITCHER: &str = "quick-switcher";
const MAIN_WINDOW: &str = "main";

/// Shows the pre-warmed Quick Switcher in the upper third of the active monitor.
pub fn show_quick_switcher<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let window = app
        .get_webview_window(QUICK_SWITCHER)
        .ok_or_else(|| "Quick Switcher window is missing.".to_string())?;
    position_quick_switcher(&window)?;
    window.show().map_err(|err| err.to_string())?;
    window.set_focus().map_err(|err| err.to_string())?;
    app.emit("farhop://quick-switcher-opened", ())
        .map_err(|err| err.to_string())?;
    Ok(())
}

/// Hides the Quick Switcher window.
pub fn hide_quick_switcher<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    if let Some(window) = app.get_webview_window(QUICK_SWITCHER) {
        window.hide().map_err(|err| err.to_string())?;
    }
    Ok(())
}

/// Toggles Quick Switcher visibility.
pub fn toggle_quick_switcher<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let window = app
        .get_webview_window(QUICK_SWITCHER)
        .ok_or_else(|| "Quick Switcher window is missing.".to_string())?;
    if window.is_visible().map_err(|err| err.to_string())? {
        hide_quick_switcher(app)
    } else {
        show_quick_switcher(app)
    }
}

/// Shows, unminimizes, and focuses the Main Window, optionally navigating.
pub fn show_main_window<R: Runtime>(
    app: &AppHandle<R>,
    section: Option<&str>,
) -> Result<(), String> {
    let window = app
        .get_webview_window(MAIN_WINDOW)
        .ok_or_else(|| "Main window is missing.".to_string())?;
    window.unminimize().map_err(|err| err.to_string())?;
    window.show().map_err(|err| err.to_string())?;
    window.set_focus().map_err(|err| err.to_string())?;
    if let Some(section) = section {
        app.emit("farhop://navigate", section)
            .map_err(|err| err.to_string())?;
    }
    Ok(())
}

fn position_quick_switcher<R: Runtime>(window: &WebviewWindow<R>) -> Result<(), String> {
    let monitor = window
        .cursor_position()
        .ok()
        .and_then(|cursor| window.monitor_from_point(cursor.x, cursor.y).ok().flatten())
        .or_else(|| window.current_monitor().ok().flatten())
        .or_else(|| window.primary_monitor().ok().flatten());
    let Some(monitor) = monitor else {
        let _ = window.center();
        return Ok(());
    };
    let monitor_pos = monitor.position();
    let monitor_size = monitor.size();
    let window_size = window.outer_size().map_err(|err| err.to_string())?;
    let x = monitor_pos.x + ((monitor_size.width as i32 - window_size.width as i32) / 2);
    let y = monitor_pos.y + (monitor_size.height as i32 / 6);
    window
        .set_position(PhysicalPosition::new(x, y))
        .map_err(|err| err.to_string())?;
    Ok(())
}

/// Handles blur-to-hide and minimize-to-tray window events.
pub fn handle_window_event<R: Runtime>(window: &Window<R>, event: &WindowEvent) {
    match event {
        WindowEvent::Focused(false) if window.label() == QUICK_SWITCHER => {
            let _ = window.hide();
        }
        WindowEvent::CloseRequested { api, .. } if window.label() == MAIN_WINDOW => {
            let minimize = window
                .app_handle()
                .try_state::<AppState>()
                .and_then(|state| state.settings().ok())
                .map(|settings| settings.minimize_to_tray)
                .unwrap_or(true);
            if minimize {
                api.prevent_close();
                let _ = window.hide();
            }
        }
        _ => {}
    }
}
