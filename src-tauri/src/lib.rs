mod commands;
#[cfg(test)]
mod headless_tests;
mod hotkey;
pub mod smoke;
pub mod state;
pub mod tray;
pub mod updater;
mod windows;

use std::time::Duration;

use tauri::Manager;
use tauri_plugin_autostart::MacosLauncher;

use crate::state::{resolve_data_dir, AppState};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            None,
        ))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .invoke_handler(tauri::generate_handler![
            commands::ping,
            commands::read_generated_rdp_fields,
            commands::get_snapshot,
            commands::list_devices,
            commands::upsert_device,
            commands::delete_device,
            commands::set_device_pinned,
            commands::set_device_hidden,
            commands::list_recents,
            commands::remove_recent,
            commands::clear_recents,
            commands::launch_device,
            commands::launch_direct_query,
            commands::launch_recent,
            commands::copy_ssh_command,
            commands::send_wol,
            commands::wait_until_device_reachable,
            commands::probe_device_ports,
            commands::split_merged_device,
            commands::refresh_discovery,
            commands::get_settings,
            commands::save_settings,
            commands::set_tailscale_api_token,
            commands::clear_tailscale_api_token,
            commands::has_tailscale_api_token,
            commands::detect_installed_clients,
            commands::export_backup_json,
            commands::import_backup_json,
            commands::hide_quick_switcher,
            commands::show_main_window,
            commands::check_for_updates,
            commands::install_update
        ])
        .setup(|app| {
            let default_dir = app.path().app_data_dir().ok();
            let data_dir = resolve_data_dir(default_dir);
            let state = AppState::open(data_dir).map_err(std::io::Error::other)?;
            let settings = state.settings().map_err(std::io::Error::other)?;
            app.manage(state);

            if let Some(managed) = app.try_state::<AppState>() {
                let handle = app.handle().clone();
                managed.set_mdns_update_handler(move |records| {
                    if let Some(state) = handle.try_state::<AppState>() {
                        if state.apply_mdns_records(&records).is_ok() {
                            let _ = tray::rebuild_tray_menu(&handle, &state);
                            tray::emit_inventory_events(&handle, &state);
                        }
                    }
                });
                managed.sync_mdns(settings.mdns_enabled);
                tray::setup_tray(app.handle(), &managed).map_err(std::io::Error::other)?;
            }

            if smoke::smoke_test_enabled() {
                smoke::hide_windows_for_smoke(app.handle());
            }

            if let Some(managed) = app.try_state::<AppState>() {
                if !smoke::smoke_test_enabled() {
                    hotkey::register_hotkey(app.handle(), &settings.global_hotkey);
                    apply_startup_autostart(app.handle(), settings.launch_at_login);
                }
                if !smoke::smoke_test_enabled() {
                    let handle = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        if let Some(state) = handle.try_state::<AppState>() {
                            let _ = state.refresh_all().await;
                            let _ = tray::rebuild_tray_menu(&handle, &state);
                            tray::emit_inventory_events(&handle, &state);
                        }
                    });
                }
                let _ = managed;
            }

            if settings.auto_update_enabled && !smoke::smoke_test_enabled() {
                let update_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    if let Some(state) = update_handle.try_state::<AppState>() {
                        let enabled = state
                            .settings()
                            .map(|item| item.auto_update_enabled)
                            .unwrap_or(false);
                        let _ = updater::check_for_updates(&update_handle, enabled, false).await;
                    }
                });
            }

            if !smoke::smoke_test_enabled() {
                let refresh_handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    loop {
                        tokio::time::sleep(Duration::from_secs(30)).await;
                        if let Some(state) = refresh_handle.try_state::<AppState>() {
                            let _ = state.refresh_all().await;
                            let _ = tray::rebuild_tray_menu(&refresh_handle, &state);
                            tray::emit_inventory_events(&refresh_handle, &state);
                        }
                    }
                });
            } else {
                smoke::spawn_smoke_exit(app.handle().clone());
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            windows::handle_window_event(window, event);
        })
        .run(tauri::generate_context!())
        .expect("error while running Farhop");
}

fn apply_startup_autostart(app: &tauri::AppHandle, enabled: bool) {
    use tauri_plugin_autostart::ManagerExt;
    let manager = app.autolaunch();
    let _ = if enabled {
        manager.enable()
    } else {
        manager.disable()
    };
}

#[cfg(test)]
mod tests {
    #[test]
    fn ping_reports_versions() {
        let response = super::commands::ping();
        assert_eq!(response.app_version, env!("CARGO_PKG_VERSION"));
        assert_eq!(response.core_version, farhop_core::core_version());
    }
}
