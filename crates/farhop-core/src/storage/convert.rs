//! Conversions between domain enums and SQLite text columns.

use crate::model::{DeviceSource, OsHint, Protocol};

use super::error::StorageError;

pub(crate) fn protocol_to_str(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rdp => "rdp",
        Protocol::Ssh => "ssh",
        Protocol::Vnc => "vnc",
        Protocol::RustDesk => "rustdesk",
        Protocol::AnyDesk => "anydesk",
        Protocol::Url => "url",
    }
}

pub(crate) fn protocol_from_str(value: &str) -> Result<Protocol, StorageError> {
    match value {
        "rdp" => Ok(Protocol::Rdp),
        "ssh" => Ok(Protocol::Ssh),
        "vnc" => Ok(Protocol::Vnc),
        "rustdesk" => Ok(Protocol::RustDesk),
        "anydesk" => Ok(Protocol::AnyDesk),
        "url" => Ok(Protocol::Url),
        other => Err(StorageError::CorruptRecord(format!(
            "unknown protocol '{other}'"
        ))),
    }
}

pub(crate) fn os_hint_to_str(os_hint: OsHint) -> &'static str {
    match os_hint {
        OsHint::Windows => "windows",
        OsHint::MacOs => "macos",
        OsHint::Linux => "linux",
        OsHint::Other => "other",
    }
}

pub(crate) fn os_hint_from_str(value: &str) -> Result<OsHint, StorageError> {
    match value {
        "windows" => Ok(OsHint::Windows),
        "macos" => Ok(OsHint::MacOs),
        "linux" => Ok(OsHint::Linux),
        "other" => Ok(OsHint::Other),
        other => Err(StorageError::CorruptRecord(format!(
            "unknown os_hint '{other}'"
        ))),
    }
}

pub(crate) fn source_to_str(source: DeviceSource) -> &'static str {
    match source {
        DeviceSource::Manual => "manual",
        DeviceSource::Tailscale => "tailscale",
        DeviceSource::Mdns => "mdns",
        DeviceSource::SshConfig => "ssh_config",
        DeviceSource::RdpFile => "rdp_file",
    }
}

pub(crate) fn source_from_str(value: &str) -> Result<DeviceSource, StorageError> {
    match value {
        "manual" => Ok(DeviceSource::Manual),
        "tailscale" => Ok(DeviceSource::Tailscale),
        "mdns" => Ok(DeviceSource::Mdns),
        "ssh_config" => Ok(DeviceSource::SshConfig),
        "rdp_file" => Ok(DeviceSource::RdpFile),
        other => Err(StorageError::CorruptRecord(format!(
            "unknown source '{other}'"
        ))),
    }
}

pub(crate) fn bool_to_i64(value: bool) -> i64 {
    i64::from(value)
}

pub(crate) fn bool_from_i64(value: i64) -> bool {
    value != 0
}

pub(crate) fn port_to_i64(port: Option<u16>) -> Result<Option<i64>, StorageError> {
    match port {
        None => Ok(None),
        Some(0) => Err(StorageError::InvalidDevice(
            "endpoint port must be between 1 and 65535".to_string(),
        )),
        Some(port) => Ok(Some(i64::from(port))),
    }
}

pub(crate) fn port_from_i64(port: Option<i64>) -> Result<Option<u16>, StorageError> {
    match port {
        None => Ok(None),
        Some(value) if (1..=65535).contains(&value) => Ok(Some(value as u16)),
        Some(value) => Err(StorageError::CorruptRecord(format!(
            "endpoint port {value} is out of range"
        ))),
    }
}
