//! Recent launch recording, listing, and pruning.

use rusqlite::{params, Connection};

use crate::model::RecentLaunch;

use super::convert::{protocol_from_str, protocol_to_str};
use super::error::StorageError;
use super::normalize::ensure_id;

const MAX_RECENTS: i64 = 50;

pub(crate) fn record_recent(conn: &Connection, recent: &RecentLaunch) -> Result<(), StorageError> {
    if recent.target_key.trim().is_empty() {
        return Err(StorageError::InvalidDevice(
            "recent target_key cannot be empty".to_string(),
        ));
    }
    let id = ensure_id(&recent.id);
    conn.execute(
        "DELETE FROM recent_launches WHERE protocol = ?1 AND target_key = ?2",
        params![protocol_to_str(recent.protocol), recent.target_key],
    )?;
    let device_id = match recent.device_id.as_deref() {
        Some(device_id) if device_exists(conn, device_id)? => Some(device_id.to_string()),
        _ => None,
    };
    conn.execute(
        "INSERT INTO recent_launches (
            id, device_id, label, protocol, target_key, payload_json, launched_at
        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![
            id,
            device_id,
            recent.label,
            protocol_to_str(recent.protocol),
            recent.target_key,
            recent.payload_json,
            recent.launched_at,
        ],
    )?;
    conn.execute(
        "DELETE FROM recent_launches
         WHERE id NOT IN (
            SELECT id FROM recent_launches
            ORDER BY launched_at DESC, id DESC
            LIMIT ?1
         )",
        params![MAX_RECENTS],
    )?;
    Ok(())
}

pub(crate) fn list_recents(
    conn: &Connection,
    limit: usize,
) -> Result<Vec<RecentLaunch>, StorageError> {
    let mut stmt = conn.prepare(
        "SELECT id, device_id, label, protocol, target_key, payload_json, launched_at
         FROM recent_launches
         ORDER BY launched_at DESC, id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit as i64], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, Option<String>>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, i64>(6)?,
        ))
    })?;
    let mut recents = Vec::new();
    for row in rows {
        let (id, device_id, label, protocol, target_key, payload_json, launched_at) = row?;
        recents.push(RecentLaunch {
            id,
            device_id,
            label,
            protocol: protocol_from_str(&protocol)?,
            target_key,
            payload_json,
            launched_at,
        });
    }
    Ok(recents)
}

pub(crate) fn remove_recent(conn: &Connection, id: &str) -> Result<bool, StorageError> {
    let changed = conn.execute("DELETE FROM recent_launches WHERE id = ?1", params![id])?;
    Ok(changed > 0)
}

pub(crate) fn clear_recents(conn: &Connection) -> Result<(), StorageError> {
    conn.execute("DELETE FROM recent_launches", [])?;
    Ok(())
}

fn device_exists(conn: &Connection, id: &str) -> Result<bool, StorageError> {
    let count: i64 = conn.query_row(
        "SELECT COUNT(*) FROM devices WHERE id = ?1",
        params![id],
        |row| row.get(0),
    )?;
    Ok(count > 0)
}
