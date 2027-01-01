//! SQLite persistence, migrations, and portable JSON backup.

mod backup;
mod convert;
mod devices;
mod discovery;
mod error;
mod normalize;
mod recents;
mod schema;
mod settings;

use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use rusqlite::{Connection, OpenFlags};

use crate::model::{AppSettings, Device, DeviceSource, DiscoveryRecord, RecentLaunch};

pub use backup::{BackupPayload, ImportMode};
pub use error::StorageError;

/// Counts from an atomic inventory merge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct MergeInventoryResult {
    /// Incoming recents that replaced a missing or older stored launch.
    pub recents_written: usize,
    /// Incoming recents skipped because a stored launch was the same age or newer.
    pub recents_kept: usize,
}

/// Local SQLite store for devices, recents, discovery cache, and settings.
pub struct Storage {
    conn: Mutex<Connection>,
}

impl Storage {
    /// Opens or creates a file-backed database and applies migrations.
    pub fn open(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        Self::from_connection(conn, true)
    }

    /// Opens a private in-memory database for tests and ephemeral use.
    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn, false)
    }

    /// Opens an existing file-backed database for reads only.
    ///
    /// The file must already exist and match the current schema. This path does
    /// not create directories, databases, or migrations.
    pub fn open_read_only(path: impl AsRef<Path>) -> Result<Self, StorageError> {
        let path = path.as_ref();
        if !path.is_file() {
            return Err(StorageError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("database not found: {}", path.display()),
            )));
        }
        let conn = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        conn.pragma_update(None, "foreign_keys", true)?;
        schema::require_current(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn from_connection(conn: Connection, file_backed: bool) -> Result<Self, StorageError> {
        conn.pragma_update(None, "foreign_keys", true)?;
        if file_backed {
            conn.pragma_update(None, "journal_mode", "WAL")?;
        }
        schema::migrate(&conn)?;
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    fn lock(&self) -> Result<MutexGuard<'_, Connection>, StorageError> {
        self.conn.lock().map_err(|_| StorageError::Poisoned)
    }

    /// Inserts or updates a device, replacing its endpoints and tags.
    pub fn upsert_device(&self, device: &Device) -> Result<(), StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        devices::upsert_device(&tx, device)?;
        tx.commit()?;
        Ok(())
    }

    /// Loads one device by id.
    pub fn get_device(&self, id: &str) -> Result<Option<Device>, StorageError> {
        let conn = self.lock()?;
        devices::get_device(&conn, id)
    }

    /// Loads one device by normalized nickname.
    pub fn find_device_by_nickname(&self, nickname: &str) -> Result<Option<Device>, StorageError> {
        let conn = self.lock()?;
        devices::find_device_by_nickname(&conn, nickname)
    }

    /// Lists devices with pinned entries first, then case-insensitive name.
    pub fn list_devices(&self, include_hidden: bool) -> Result<Vec<Device>, StorageError> {
        let conn = self.lock()?;
        devices::list_devices(&conn, include_hidden)
    }

    /// Sets the pinned flag. Returns `false` when the device does not exist.
    pub fn set_device_pinned(&self, id: &str, pinned: bool) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        devices::set_device_pinned(&conn, id, pinned)
    }

    /// Sets the hidden flag. Returns `false` when the device does not exist.
    pub fn set_device_hidden(&self, id: &str, hidden: bool) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        devices::set_device_hidden(&conn, id, hidden)
    }

    /// Deletes a device and cascaded endpoints and tag links.
    pub fn delete_device(&self, id: &str) -> Result<bool, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        let deleted = devices::delete_device(&tx, id)?;
        tx.commit()?;
        Ok(deleted)
    }

    /// Returns every stored tag name.
    pub fn list_tags(&self) -> Result<Vec<String>, StorageError> {
        let conn = self.lock()?;
        devices::list_tags(&conn)
    }

    /// Records a launch, replacing any older row with the same protocol and target.
    pub fn record_recent(&self, recent: &RecentLaunch) -> Result<(), StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        recents::record_recent(&tx, recent)?;
        tx.commit()?;
        Ok(())
    }

    /// Lists recent launches, most recent first.
    pub fn list_recents(&self, limit: usize) -> Result<Vec<RecentLaunch>, StorageError> {
        let conn = self.lock()?;
        recents::list_recents(&conn, limit, true)
    }

    /// Lists recent launches, excluding those linked to a hidden saved device.
    pub fn list_visible_recents(&self, limit: usize) -> Result<Vec<RecentLaunch>, StorageError> {
        let conn = self.lock()?;
        recents::list_recents(&conn, limit, false)
    }

    /// Removes one recent launch. Returns `false` when the id is missing.
    pub fn remove_recent(&self, id: &str) -> Result<bool, StorageError> {
        let conn = self.lock()?;
        recents::remove_recent(&conn, id)
    }

    /// Deletes every recent launch.
    pub fn clear_recents(&self) -> Result<(), StorageError> {
        let conn = self.lock()?;
        recents::clear_recents(&conn)
    }

    /// Replaces cached discovery rows for one source.
    pub fn replace_discovery_cache(
        &self,
        source: DeviceSource,
        records: &[DiscoveryRecord],
    ) -> Result<(), StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        discovery::replace_discovery_cache(&tx, source, records)?;
        tx.commit()?;
        Ok(())
    }

    /// Lists cached discovery rows, optionally filtered by source.
    pub fn list_discovery_cache(
        &self,
        source: Option<DeviceSource>,
    ) -> Result<Vec<DiscoveryRecord>, StorageError> {
        let conn = self.lock()?;
        discovery::list_discovery_cache(&conn, source)
    }

    /// Loads settings, returning defaults when none have been saved.
    pub fn get_settings(&self) -> Result<AppSettings, StorageError> {
        let conn = self.lock()?;
        settings::get_settings(&conn)
    }

    /// Persists the full settings document.
    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        let conn = self.lock()?;
        settings::save_settings(&conn, settings)
    }

    /// Exports saved devices and non-sensitive settings as versioned JSON.
    pub fn export_backup_json(&self) -> Result<String, StorageError> {
        let devices = self.list_devices(true)?;
        let settings = self.get_settings()?;
        let payload = backup::build_payload(devices, settings);
        Ok(serde_json::to_string_pretty(&payload)?)
    }

    /// Inserts new devices and records newer recents in one transaction.
    ///
    /// Existing recents stay in place when their `launched_at` is greater than
    /// or equal to the incoming launch. Any failure rolls the whole merge back.
    pub fn merge_saved_inventory(
        &self,
        devices_to_insert: &[Device],
        recents: &[RecentLaunch],
    ) -> Result<MergeInventoryResult, StorageError> {
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        for device in devices_to_insert {
            devices::upsert_device(&tx, device)?;
        }
        let mut recents_written = 0usize;
        let mut recents_kept = 0usize;
        for recent in recents {
            if recents::record_recent_if_newer(&tx, recent)? {
                recents_written += 1;
            } else {
                recents_kept += 1;
            }
        }
        tx.commit()?;
        Ok(MergeInventoryResult {
            recents_written,
            recents_kept,
        })
    }

    /// Imports a versioned backup using merge or replace semantics.
    pub fn import_backup_json(&self, json: &str, mode: ImportMode) -> Result<(), StorageError> {
        let payload = backup::parse_backup(json)?;
        let mut conn = self.lock()?;
        let tx = conn.transaction()?;
        if mode == ImportMode::Replace {
            devices::delete_all_devices(&tx)?;
        }
        for device in &payload.devices {
            devices::upsert_device(&tx, device)?;
        }
        settings::save_settings(&tx, &payload.settings)?;
        tx.commit()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn open_enables_foreign_keys_and_wal_for_file_databases() {
        let memory = Storage::open_in_memory().expect("memory db");
        let memory_fk: i64 = memory
            .lock()
            .unwrap()
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        assert_eq!(memory_fk, 1);

        let path =
            std::env::temp_dir().join(format!("farhop-storage-pragma-{}.db", uuid::Uuid::new_v4()));
        let storage = Storage::open(&path).expect("file db");
        let conn = storage.lock().unwrap();
        let file_fk: i64 = conn
            .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
            .unwrap();
        let journal: String = conn
            .query_row("PRAGMA journal_mode", [], |row| row.get(0))
            .unwrap();
        drop(conn);
        drop(storage);
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_file(format!("{}-wal", path.display()));
        let _ = std::fs::remove_file(format!("{}-shm", path.display()));
        assert_eq!(file_fk, 1);
        assert_eq!(journal.to_lowercase(), "wal");
    }
}
