//! Device, endpoint, and tag persistence.

use rusqlite::{params, Connection, OptionalExtension};

use crate::model::{Device, DeviceEndpoint, OnlineStatus};

use super::convert::{
    bool_from_i64, bool_to_i64, os_hint_from_str, os_hint_to_str, port_from_i64, port_to_i64,
    protocol_from_str, protocol_to_str, source_from_str, source_to_str,
};
use super::error::StorageError;
use super::normalize::{ensure_id, normalize_nickname, normalize_tags};

pub(crate) fn upsert_device(conn: &Connection, device: &Device) -> Result<(), StorageError> {
    if device.display_name.trim().is_empty() {
        return Err(StorageError::InvalidDevice(
            "display_name cannot be empty".to_string(),
        ));
    }
    let id = ensure_id(&device.id);
    let nickname = normalize_nickname(device.nickname.as_deref())?;
    let tags = normalize_tags(&device.tags)?;
    if let Some(nickname) = nickname.as_deref() {
        if nickname_taken(conn, nickname, &id)? {
            return Err(StorageError::DuplicateNickname(nickname.to_string()));
        }
    }

    conn.execute(
        "INSERT INTO devices (
            id, nickname, display_name, os_hint, default_protocol, pinned, hidden,
            mac_address, wol_broadcast, notes, created_at, updated_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
        ON CONFLICT(id) DO UPDATE SET
            nickname = excluded.nickname,
            display_name = excluded.display_name,
            os_hint = excluded.os_hint,
            default_protocol = excluded.default_protocol,
            pinned = excluded.pinned,
            hidden = excluded.hidden,
            mac_address = excluded.mac_address,
            wol_broadcast = excluded.wol_broadcast,
            notes = excluded.notes,
            updated_at = excluded.updated_at",
        params![
            id,
            nickname,
            device.display_name.trim(),
            device.os_hint.map(os_hint_to_str),
            protocol_to_str(device.default_protocol),
            bool_to_i64(device.pinned),
            bool_to_i64(device.hidden),
            device.mac_address.as_deref(),
            device.wol_broadcast.as_deref(),
            device.notes.as_deref(),
            device.created_at,
            device.updated_at,
        ],
    )?;

    conn.execute(
        "DELETE FROM device_endpoints WHERE device_id = ?1",
        params![id],
    )?;
    for endpoint in &device.endpoints {
        insert_endpoint(conn, &id, endpoint)?;
    }

    conn.execute("DELETE FROM device_tags WHERE device_id = ?1", params![id])?;
    for tag in &tags {
        conn.execute(
            "INSERT INTO tags (name) VALUES (?1) ON CONFLICT(name) DO NOTHING",
            params![tag],
        )?;
        let tag_id: i64 =
            conn.query_row("SELECT id FROM tags WHERE name = ?1", params![tag], |row| {
                row.get(0)
            })?;
        conn.execute(
            "INSERT INTO device_tags (device_id, tag_id) VALUES (?1, ?2)",
            params![id, tag_id],
        )?;
    }
    prune_unused_tags(conn)?;
    Ok(())
}

pub(crate) fn get_device(conn: &Connection, id: &str) -> Result<Option<Device>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, nickname, display_name, os_hint, default_protocol, pinned, hidden,
                mac_address, wol_broadcast, notes, created_at, updated_at
         FROM devices WHERE id = ?1",
    )?;
    let row = stmt.query_row(params![id], map_device_row).optional()?;
    match row {
        Some(raw) => Ok(Some(decode_device(conn, raw)?)),
        None => Ok(None),
    }
}

pub(crate) fn find_device_by_nickname(
    conn: &Connection,
    nickname: &str,
) -> Result<Option<Device>, StorageError> {
    let Some(normalized) = normalize_nickname(Some(nickname))? else {
        return Ok(None);
    };
    let mut stmt = conn.prepare(
        "SELECT id, nickname, display_name, os_hint, default_protocol, pinned, hidden,
                mac_address, wol_broadcast, notes, created_at, updated_at
         FROM devices WHERE nickname = ?1",
    )?;
    let row = stmt
        .query_row(params![normalized], map_device_row)
        .optional()?;
    match row {
        Some(raw) => Ok(Some(decode_device(conn, raw)?)),
        None => Ok(None),
    }
}

pub(crate) fn list_devices(
    conn: &Connection,
    include_hidden: bool,
) -> Result<Vec<Device>, StorageError> {
    let sql = if include_hidden {
        "SELECT id, nickname, display_name, os_hint, default_protocol, pinned, hidden,
                mac_address, wol_broadcast, notes, created_at, updated_at
         FROM devices
         ORDER BY pinned DESC,
                  LOWER(COALESCE(nickname, display_name)) ASC,
                  LOWER(display_name) ASC,
                  id ASC"
    } else {
        "SELECT id, nickname, display_name, os_hint, default_protocol, pinned, hidden,
                mac_address, wol_broadcast, notes, created_at, updated_at
         FROM devices
         WHERE hidden = 0
         ORDER BY pinned DESC,
                  LOWER(COALESCE(nickname, display_name)) ASC,
                  LOWER(display_name) ASC,
                  id ASC"
    };
    let mut stmt = conn.prepare(sql)?;
    let rows = stmt.query_map([], map_device_row)?;
    let mut devices = Vec::new();
    for row in rows {
        devices.push(decode_device(conn, row?)?);
    }
    Ok(devices)
}

pub(crate) fn set_device_pinned(
    conn: &Connection,
    id: &str,
    pinned: bool,
) -> Result<bool, StorageError> {
    let changed = conn.execute(
        "UPDATE devices SET pinned = ?1, updated_at = ?2 WHERE id = ?3",
        params![bool_to_i64(pinned), super::normalize::now_ms(), id],
    )?;
    Ok(changed > 0)
}

pub(crate) fn set_device_hidden(
    conn: &Connection,
    id: &str,
    hidden: bool,
) -> Result<bool, StorageError> {
    let changed = conn.execute(
        "UPDATE devices SET hidden = ?1, updated_at = ?2 WHERE id = ?3",
        params![bool_to_i64(hidden), super::normalize::now_ms(), id],
    )?;
    Ok(changed > 0)
}

pub(crate) fn delete_device(conn: &Connection, id: &str) -> Result<bool, StorageError> {
    let changed = conn.execute("DELETE FROM devices WHERE id = ?1", params![id])?;
    prune_unused_tags(conn)?;
    Ok(changed > 0)
}

pub(crate) fn list_tags(conn: &Connection) -> Result<Vec<String>, StorageError> {
    let mut stmt = conn.prepare("SELECT name FROM tags ORDER BY name COLLATE NOCASE ASC")?;
    let rows = stmt.query_map([], |row| row.get(0))?;
    let mut tags = Vec::new();
    for row in rows {
        tags.push(row?);
    }
    Ok(tags)
}

pub(crate) fn delete_all_devices(conn: &Connection) -> Result<(), StorageError> {
    conn.execute("DELETE FROM devices", [])?;
    prune_unused_tags(conn)?;
    Ok(())
}

fn nickname_taken(conn: &Connection, nickname: &str, id: &str) -> Result<bool, StorageError> {
    let existing: Option<String> = conn
        .query_row(
            "SELECT id FROM devices WHERE nickname = ?1 AND id != ?2",
            params![nickname, id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(existing.is_some())
}

fn insert_endpoint(
    conn: &Connection,
    device_id: &str,
    endpoint: &DeviceEndpoint,
) -> Result<(), StorageError> {
    let endpoint_id = ensure_id(&endpoint.id);
    conn.execute(
        "INSERT INTO device_endpoints (
            id, device_id, protocol, host, port, username, rdp_file_path, rustdesk_id,
            anydesk_id, custom_url, ssh_alias, source, source_key, is_primary
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
        params![
            endpoint_id,
            device_id,
            protocol_to_str(endpoint.protocol),
            endpoint.host.as_deref(),
            port_to_i64(endpoint.port)?,
            endpoint.username.as_deref(),
            endpoint.rdp_file_path.as_deref(),
            endpoint.rustdesk_id.as_deref(),
            endpoint.anydesk_id.as_deref(),
            endpoint.custom_url.as_deref(),
            endpoint.ssh_alias.as_deref(),
            source_to_str(endpoint.source),
            endpoint.source_key.as_deref(),
            bool_to_i64(endpoint.is_primary),
        ],
    )?;
    Ok(())
}

fn decode_device(conn: &Connection, raw: DeviceRow) -> Result<Device, StorageError> {
    let os_hint = match raw.os_hint {
        Some(value) => Some(os_hint_from_str(&value)?),
        None => None,
    };
    Ok(Device {
        id: raw.id.clone(),
        nickname: raw.nickname,
        display_name: raw.display_name,
        os_hint,
        default_protocol: protocol_from_str(&raw.default_protocol)?,
        pinned: bool_from_i64(raw.pinned),
        hidden: bool_from_i64(raw.hidden),
        mac_address: raw.mac_address,
        wol_broadcast: raw.wol_broadcast,
        notes: raw.notes,
        endpoints: load_endpoints(conn, &raw.id)?,
        tags: load_tags(conn, &raw.id)?,
        online_status: OnlineStatus::Unknown,
        ip_addresses: Vec::new(),
        created_at: raw.created_at,
        updated_at: raw.updated_at,
        saved: true,
    })
}

fn load_endpoints(conn: &Connection, device_id: &str) -> Result<Vec<DeviceEndpoint>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, device_id, protocol, host, port, username, rdp_file_path, rustdesk_id,
                anydesk_id, custom_url, ssh_alias, source, source_key, is_primary
         FROM device_endpoints
         WHERE device_id = ?1
         ORDER BY rowid ASC",
    )?;
    let rows = stmt.query_map(params![device_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, Option<String>>(3)?,
            row.get::<_, Option<i64>>(4)?,
            row.get::<_, Option<String>>(5)?,
            row.get::<_, Option<String>>(6)?,
            row.get::<_, Option<String>>(7)?,
            row.get::<_, Option<String>>(8)?,
            row.get::<_, Option<String>>(9)?,
            row.get::<_, Option<String>>(10)?,
            row.get::<_, String>(11)?,
            row.get::<_, Option<String>>(12)?,
            row.get::<_, i64>(13)?,
        ))
    })?;
    let mut endpoints = Vec::new();
    for row in rows {
        let (
            id,
            endpoint_device_id,
            protocol,
            host,
            port,
            username,
            rdp_file_path,
            rustdesk_id,
            anydesk_id,
            custom_url,
            ssh_alias,
            source,
            source_key,
            is_primary,
        ) = row?;
        endpoints.push(DeviceEndpoint {
            id,
            device_id: endpoint_device_id,
            protocol: protocol_from_str(&protocol)?,
            host,
            port: port_from_i64(port)?,
            username,
            rdp_file_path,
            rustdesk_id,
            anydesk_id,
            custom_url,
            ssh_alias,
            source: source_from_str(&source)?,
            source_key,
            is_primary: bool_from_i64(is_primary),
        });
    }
    Ok(endpoints)
}

fn load_tags(conn: &Connection, device_id: &str) -> Result<Vec<String>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT tags.name
         FROM device_tags
         JOIN tags ON tags.id = device_tags.tag_id
         WHERE device_tags.device_id = ?1
         ORDER BY tags.name COLLATE NOCASE ASC",
    )?;
    let rows = stmt.query_map(params![device_id], |row| row.get(0))?;
    let mut tags = Vec::new();
    for row in rows {
        tags.push(row?);
    }
    Ok(tags)
}

struct DeviceRow {
    id: String,
    nickname: Option<String>,
    display_name: String,
    os_hint: Option<String>,
    default_protocol: String,
    pinned: i64,
    hidden: i64,
    mac_address: Option<String>,
    wol_broadcast: Option<String>,
    notes: Option<String>,
    created_at: i64,
    updated_at: i64,
}

fn map_device_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DeviceRow> {
    Ok(DeviceRow {
        id: row.get(0)?,
        nickname: row.get(1)?,
        display_name: row.get(2)?,
        os_hint: row.get(3)?,
        default_protocol: row.get(4)?,
        pinned: row.get(5)?,
        hidden: row.get(6)?,
        mac_address: row.get(7)?,
        wol_broadcast: row.get(8)?,
        notes: row.get(9)?,
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

fn prune_unused_tags(conn: &Connection) -> Result<(), StorageError> {
    conn.execute(
        "DELETE FROM tags WHERE id NOT IN (SELECT DISTINCT tag_id FROM device_tags)",
        [],
    )?;
    Ok(())
}
