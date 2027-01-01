//! Sequential SQLite schema migrations tracked with `PRAGMA user_version`.

use rusqlite::Connection;

use super::error::StorageError;

const SCHEMA_VERSION: i32 = 3;

const MIGRATION_V1: &str = r#"
CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    nickname TEXT UNIQUE,
    display_name TEXT NOT NULL,
    os_hint TEXT,
    default_protocol TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0,
    hidden INTEGER NOT NULL DEFAULT 0,
    mac_address TEXT,
    wol_broadcast TEXT,
    notes TEXT,
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    CHECK (nickname IS NULL OR length(nickname) BETWEEN 1 AND 40)
);

CREATE INDEX idx_devices_pinned_name ON devices (pinned DESC, display_name COLLATE NOCASE);

CREATE TABLE device_endpoints (
    id TEXT PRIMARY KEY,
    device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    protocol TEXT NOT NULL,
    host TEXT,
    port INTEGER,
    username TEXT,
    rdp_file_path TEXT,
    rustdesk_id TEXT,
    anydesk_id TEXT,
    custom_url TEXT,
    ssh_alias TEXT,
    source TEXT NOT NULL,
    source_key TEXT,
    is_primary INTEGER NOT NULL DEFAULT 0,
    CHECK (port IS NULL OR (port >= 1 AND port <= 65535))
);

CREATE INDEX idx_device_endpoints_device_id ON device_endpoints (device_id);
CREATE INDEX idx_device_endpoints_source_key ON device_endpoints (source, source_key);

CREATE TABLE tags (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL UNIQUE,
    CHECK (length(name) BETWEEN 1 AND 24)
);

CREATE TABLE device_tags (
    device_id TEXT NOT NULL REFERENCES devices(id) ON DELETE CASCADE,
    tag_id INTEGER NOT NULL REFERENCES tags(id) ON DELETE CASCADE,
    PRIMARY KEY (device_id, tag_id)
);

CREATE INDEX idx_device_tags_tag_id ON device_tags (tag_id);

CREATE TABLE recent_launches (
    id TEXT PRIMARY KEY,
    device_id TEXT,
    label TEXT NOT NULL,
    protocol TEXT NOT NULL,
    target_key TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    launched_at INTEGER NOT NULL,
    UNIQUE (protocol, target_key)
);

CREATE INDEX idx_recent_launches_launched_at ON recent_launches (launched_at DESC);

CREATE TABLE discovery_cache (
    source TEXT NOT NULL,
    source_key TEXT NOT NULL,
    device_id TEXT REFERENCES devices(id) ON DELETE SET NULL,
    hostname TEXT,
    dns_name TEXT,
    ips_json TEXT NOT NULL,
    os_hint TEXT,
    online INTEGER NOT NULL DEFAULT 0,
    last_seen_at INTEGER,
    services_json TEXT NOT NULL,
    ports_json TEXT NOT NULL DEFAULT '[]',
    tags_json TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (source, source_key)
);

CREATE INDEX idx_discovery_cache_source ON discovery_cache (source);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
);
"#;

/// Recents keep inventory ids for discovered machines that are not in `devices`.
/// The original foreign key rejected those ids, so v2 stores `device_id` as plain text.
const MIGRATION_V2: &str = r#"
CREATE TABLE recent_launches_v2 (
    id TEXT PRIMARY KEY,
    device_id TEXT,
    label TEXT NOT NULL,
    protocol TEXT NOT NULL,
    target_key TEXT NOT NULL,
    payload_json TEXT NOT NULL,
    launched_at INTEGER NOT NULL,
    UNIQUE (protocol, target_key)
);

INSERT INTO recent_launches_v2 (
    id, device_id, label, protocol, target_key, payload_json, launched_at
)
SELECT id, device_id, label, protocol, target_key, payload_json, launched_at
FROM recent_launches;

DROP TABLE recent_launches;
ALTER TABLE recent_launches_v2 RENAME TO recent_launches;

CREATE INDEX IF NOT EXISTS idx_recent_launches_launched_at
    ON recent_launches (launched_at DESC);
"#;

/// SSH config and RDP profiles can carry a username. Persist it with the rest of
/// the discovery snapshot so host-override launches and Save as Device keep it.
const MIGRATION_V3: &str = r#"
ALTER TABLE discovery_cache ADD COLUMN username TEXT;
"#;

pub(crate) fn user_version(conn: &Connection) -> Result<i32, StorageError> {
    Ok(conn.pragma_query_value(None, "user_version", |row| row.get(0))?)
}

/// Confirms a database already matches this build without writing migrations.
pub(crate) fn require_current(conn: &Connection) -> Result<(), StorageError> {
    let version = user_version(conn)?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion(version));
    }
    if version != SCHEMA_VERSION {
        return Err(StorageError::OutdatedSchema {
            found: version,
            expected: SCHEMA_VERSION,
        });
    }
    Ok(())
}

pub(crate) fn migrate(conn: &Connection) -> Result<(), StorageError> {
    let mut version = user_version(conn)?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion(version));
    }
    if version < 1 {
        conn.execute_batch(MIGRATION_V1)?;
        conn.pragma_update(None, "user_version", 1)?;
        version = 1;
    }
    if version < 2 {
        conn.execute_batch(MIGRATION_V2)?;
        conn.pragma_update(None, "user_version", 2)?;
        version = 2;
    }
    if version < 3 {
        conn.execute_batch(MIGRATION_V3)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(())
}
