//! Headless GUI smoke checks for Windows and Linux test hosts.

use std::time::Duration;

use tauri::{AppHandle, Manager, Runtime};

use crate::state::{dry_run_launch, AppState};
use crate::tray::TRAY_ID;

/// Environment flag that runs startup checks and then exits.
pub const SMOKE_TEST_ENV: &str = "FARHOP_SMOKE_TEST";

/// Returns true when the process should run the GUI smoke sequence.
pub fn smoke_test_enabled() -> bool {
    matches!(
        std::env::var(SMOKE_TEST_ENV).ok().as_deref(),
        Some("1") | Some("true") | Some("TRUE")
    )
}

/// Hides both windows so the smoke run stays off the interactive desktop.
pub fn hide_windows_for_smoke<R: Runtime>(app: &AppHandle<R>) {
    for label in ["main", "quick-switcher"] {
        if let Some(window) = app.get_webview_window(label) {
            let _ = window.hide();
        }
    }
}

/// Starts the smoke sequence on a background thread and exits when it finishes.
pub fn spawn_smoke_exit<R: Runtime>(app: AppHandle<R>) {
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(500));
        match run_smoke_checks(&app) {
            Ok(()) => {
                eprintln!("Farhop smoke test passed.");
                app.exit(0);
            }
            Err(err) => {
                eprintln!("Farhop smoke test failed: {err}");
                app.exit(1);
            }
        }
    });
}

/// Verifies data dir, SQLite, tray, windows, and a dry-run protocol launch.
pub fn run_smoke_checks<R: Runtime>(app: &AppHandle<R>) -> Result<(), String> {
    let state = app
        .try_state::<AppState>()
        .ok_or_else(|| "AppState was not initialized.".to_string())?;
    let db_path = state.data_dir.join("farhop.db");
    if !db_path.is_file() {
        return Err(format!(
            "SQLite database was not created at {}.",
            db_path.display()
        ));
    }
    if app.tray_by_id(TRAY_ID).is_none() {
        return Err("System tray was not initialized.".to_string());
    }
    if app.get_webview_window("main").is_none() {
        return Err("Main window was not created.".to_string());
    }
    if app.get_webview_window("quick-switcher").is_none() {
        return Err("Quick Switcher window was not created.".to_string());
    }
    if !dry_run_launch() {
        return Err("FARHOP_DRY_RUN_LAUNCH must be enabled for smoke tests.".to_string());
    }
    state.launch_direct_query("ssh://alex@192.0.2.50", None)?;
    let recents = state
        .storage
        .list_recents(10)
        .map_err(|err| err.to_string())?;
    if recents.is_empty() {
        return Err("Dry-run launch did not record a recent connection.".to_string());
    }
    std::fs::write(state.data_dir.join("smoke-ok.txt"), "ok\n").map_err(|err| err.to_string())?;
    Ok(())
}
