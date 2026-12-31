//! Application settings persistence.

use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;

use crate::model::AppSettings;

use super::error::StorageError;

const SETTINGS_KEY: &str = "app";

pub(crate) fn get_settings(conn: &Connection) -> Result<AppSettings, StorageError> {
    let stored: Option<String> = conn
        .query_row(
            "SELECT value FROM settings WHERE key = ?1",
            params![SETTINGS_KEY],
            |row| row.get(0),
        )
        .optional()?;
    match stored {
        None => Ok(AppSettings::default()),
        Some(json) => merge_settings(&json),
    }
}

pub(crate) fn save_settings(conn: &Connection, settings: &AppSettings) -> Result<(), StorageError> {
    let json = serde_json::to_string(settings)?;
    conn.execute(
        "INSERT INTO settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![SETTINGS_KEY, json],
    )?;
    Ok(())
}

fn merge_settings(json: &str) -> Result<AppSettings, StorageError> {
    let stored: Value = serde_json::from_str(json)
        .map_err(|err| StorageError::CorruptRecord(format!("settings JSON is invalid: {err}")))?;
    let mut merged = serde_json::to_value(AppSettings::default())?;
    merge_json(&mut merged, stored);
    serde_json::from_value(merged).map_err(|err| {
        StorageError::CorruptRecord(format!("settings JSON could not be decoded: {err}"))
    })
}

fn merge_json(base: &mut Value, overlay: Value) {
    match (base, overlay) {
        (Value::Object(base_map), Value::Object(overlay_map)) => {
            for (key, value) in overlay_map {
                match base_map.get_mut(&key) {
                    Some(existing) => merge_json(existing, value),
                    None => {
                        base_map.insert(key, value);
                    }
                }
            }
        }
        (base, overlay) => *base = overlay,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::NetworkRoutePreference;

    #[test]
    fn merge_fills_missing_fields_from_defaults() {
        let merged =
            merge_settings(r#"{"theme":"dark","preferred_apps":{"ssh":"Windows Terminal"}}"#)
                .expect("merge settings");
        let defaults = AppSettings::default();
        assert_eq!(merged.theme, "dark");
        assert_eq!(
            merged.preferred_apps.ssh.as_deref(),
            Some("Windows Terminal")
        );
        assert!(merged.preferred_apps.rdp.is_none());
        assert_eq!(merged.global_hotkey, defaults.global_hotkey);
        assert_eq!(merged.preferred_route, NetworkRoutePreference::Auto);
        assert!(merged.tailscale_cli_enabled);
        assert!(merged.minimize_to_tray);
    }
}
