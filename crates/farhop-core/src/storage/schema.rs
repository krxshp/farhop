//! Sequential SQLite schema migrations tracked with `PRAGMA user_version`.

use rusqlite::Connection;

use super::error::StorageError;

const SCHEMA_VERSION: i32 = 1;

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
    device_id TEXT REFERENCES devices(id) ON DELETE SET NULL,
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

pub(crate) fn migrate(conn: &Connection) -> Result<(), StorageError> {
    let version: i32 = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if version > SCHEMA_VERSION {
        return Err(StorageError::UnsupportedSchemaVersion(version));
    }
    if version < 1 {
        conn.execute_batch(MIGRATION_V1)?;
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
    }
    Ok(())
}
