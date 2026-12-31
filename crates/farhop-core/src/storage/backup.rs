//! Portable JSON backup export and import.

use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use crate::model::{AppSettings, Device};

use super::error::StorageError;
use super::normalize::{normalize_nickname, now_ms};

/// Versioned portable backup of saved devices and non-sensitive settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BackupPayload {
    /// Backup schema version. Current version is `1`.
    pub version: u32,
    /// Export timestamp in Unix epoch milliseconds.
    pub exported_at: i64,
    /// Saved devices, including endpoints, tags, pins, and hidden flags.
    pub devices: Vec<Device>,
    /// Non-sensitive application settings.
    pub settings: AppSettings,
}

/// How an imported backup should be applied.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportMode {
    /// Upsert imported devices and overwrite settings.
    Merge,
    /// Delete existing devices, then insert the backup set and settings.
    Replace,
}

pub(crate) const BACKUP_VERSION: u32 = 1;

pub(crate) fn parse_backup(json: &str) -> Result<BackupPayload, StorageError> {
    let value: serde_json::Value = serde_json::from_str(json)
        .map_err(|err| StorageError::CorruptBackup(format!("JSON is invalid: {err}")))?;
    let version = value
        .get("version")
        .and_then(serde_json::Value::as_u64)
        .ok_or_else(|| StorageError::CorruptBackup("missing backup version".to_string()))?;
    if version != u64::from(BACKUP_VERSION) {
        return Err(StorageError::UnsupportedBackupVersion(version));
    }
    let payload: BackupPayload = serde_json::from_value(value)
        .map_err(|err| StorageError::CorruptBackup(format!("backup payload is invalid: {err}")))?;
    validate_payload(&payload)?;
    Ok(payload)
}

pub(crate) fn build_payload(devices: Vec<Device>, settings: AppSettings) -> BackupPayload {
    BackupPayload {
        version: BACKUP_VERSION,
        exported_at: now_ms(),
        devices,
        settings,
    }
}

fn validate_payload(payload: &BackupPayload) -> Result<(), StorageError> {
    let mut ids = HashSet::new();
    let mut nicknames = HashSet::new();
    for device in &payload.devices {
        if device.id.trim().is_empty() {
            return Err(StorageError::CorruptBackup(
                "device id cannot be empty".to_string(),
            ));
        }
        if !ids.insert(device.id.clone()) {
            return Err(StorageError::CorruptBackup(format!(
                "duplicate device id '{}'",
                device.id
            )));
        }
        if device.display_name.trim().is_empty() {
            return Err(StorageError::CorruptBackup(format!(
                "device '{}' is missing a display name",
                device.id
            )));
        }
        if let Some(nickname) = normalize_nickname(device.nickname.as_deref()).map_err(|err| {
            StorageError::CorruptBackup(format!(
                "device '{}' has an invalid nickname: {err}",
                device.id
            ))
        })? {
            if !nicknames.insert(nickname.clone()) {
                return Err(StorageError::CorruptBackup(format!(
                    "duplicate nickname '{nickname}'"
                )));
            }
        }
        for endpoint in &device.endpoints {
            if endpoint.port == Some(0) {
                return Err(StorageError::CorruptBackup(format!(
                    "device '{}' has an endpoint port of 0",
                    device.id
                )));
            }
        }
    }
    Ok(())
}
