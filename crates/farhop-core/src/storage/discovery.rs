//! Discovery cache persistence.

use std::collections::HashSet;

use rusqlite::{params, Connection};

use crate::model::{DeviceSource, DiscoveryRecord};

use super::convert::{os_hint_from_str, os_hint_to_str, source_from_str, source_to_str};
use super::error::StorageError;

pub(crate) fn replace_discovery_cache(
    conn: &Connection,
    source: DeviceSource,
    records: &[DiscoveryRecord],
) -> Result<(), StorageError> {
    let mut seen = HashSet::new();
    for record in records {
        if record.source != source {
            return Err(StorageError::DiscoverySourceMismatch {
                expected: source_to_str(source).to_string(),
                found: source_to_str(record.source).to_string(),
            });
        }
        if record.source_key.trim().is_empty() {
            return Err(StorageError::CorruptRecord(
                "discovery source_key cannot be empty".to_string(),
            ));
        }
        if !seen.insert(record.source_key.clone()) {
            return Err(StorageError::DuplicateDiscoveryKey(
                record.source_key.clone(),
            ));
        }
    }

    conn.execute(
        "DELETE FROM discovery_cache WHERE source = ?1",
        params![source_to_str(source)],
    )?;
    for record in records {
        conn.execute(
            "INSERT INTO discovery_cache (
                source, source_key, device_id, hostname, dns_name, ips_json, os_hint,
                online, last_seen_at, services_json, ports_json, tags_json, username
            ) VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)",
            params![
                source_to_str(record.source),
                record.source_key,
                record.hostname.as_deref(),
                record.dns_name.as_deref(),
                serde_json::to_string(&record.ip_addresses)?,
                record.os_hint.map(os_hint_to_str),
                i64::from(record.online),
                record.last_seen_at,
                serde_json::to_string(&record.services)?,
                serde_json::to_string(&record.ports)?,
                serde_json::to_string(&record.tags)?,
                record.username.as_deref(),
            ],
        )?;
    }
    Ok(())
}

pub(crate) fn list_discovery_cache(
    conn: &Connection,
    source: Option<DeviceSource>,
) -> Result<Vec<DiscoveryRecord>, StorageError> {
    let mut records = Vec::new();
    if let Some(source) = source {
        let mut stmt = conn.prepare(
            "SELECT source, source_key, hostname, dns_name, ips_json, os_hint, online,
                    last_seen_at, services_json, ports_json, tags_json, username
             FROM discovery_cache
             WHERE source = ?1
             ORDER BY source ASC, source_key ASC",
        )?;
        let rows = stmt.query_map(params![source_to_str(source)], map_discovery_row)?;
        for row in rows {
            records.push(decode_discovery_row(row?)?);
        }
    } else {
        let mut stmt = conn.prepare(
            "SELECT source, source_key, hostname, dns_name, ips_json, os_hint, online,
                    last_seen_at, services_json, ports_json, tags_json, username
             FROM discovery_cache
             ORDER BY source ASC, source_key ASC",
        )?;
        let rows = stmt.query_map([], map_discovery_row)?;
        for row in rows {
            records.push(decode_discovery_row(row?)?);
        }
    }
    Ok(records)
}

type DiscoveryRow = (
    String,
    String,
    Option<String>,
    Option<String>,
    String,
    Option<String>,
    i64,
    Option<i64>,
    String,
    String,
    String,
    Option<String>,
);

fn map_discovery_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<DiscoveryRow> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
        row.get(5)?,
        row.get(6)?,
        row.get(7)?,
        row.get(8)?,
        row.get(9)?,
        row.get(10)?,
        row.get(11)?,
    ))
}

fn decode_discovery_row(row: DiscoveryRow) -> Result<DiscoveryRecord, StorageError> {
    let (
        source,
        source_key,
        hostname,
        dns_name,
        ips_json,
        os_hint,
        online,
        last_seen_at,
        services_json,
        ports_json,
        tags_json,
        username,
    ) = row;
    Ok(DiscoveryRecord {
        source: source_from_str(&source)?,
        source_key,
        hostname,
        dns_name,
        ip_addresses: serde_json::from_str(&ips_json)?,
        os_hint: match os_hint {
            Some(value) => Some(os_hint_from_str(&value)?),
            None => None,
        },
        online: online != 0,
        last_seen_at,
        services: serde_json::from_str(&services_json)?,
        ports: serde_json::from_str(&ports_json)?,
        tags: serde_json::from_str(&tags_json)?,
        username,
    })
}
