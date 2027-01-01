//! Read-only `~/.ssh/config` parser and `.rdp` / `.rdpw` folder scanner.

use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::net::IpAddr;
use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use uuid::Uuid;

use crate::model::{DeviceEndpoint, DeviceSource, DiscoveryRecord, Protocol};
use crate::protocols::{
    normalize_host, normalize_port, normalize_ssh_destination, normalize_username,
    parse_rdp_file_bytes, split_host_and_port,
};

/// Maximum nested `Include` depth while flattening SSH config files.
pub const MAX_SSH_INCLUDE_DEPTH: usize = 16;

/// Maximum SSH config file size in bytes. Larger files are skipped.
pub const MAX_SSH_CONFIG_BYTES: u64 = 1_000_000;

/// Maximum directory depth when recursively scanning `.rdp` folders.
pub const MAX_RDP_SCAN_DEPTH: usize = 8;

/// A concrete host entry imported from `~/.ssh/config`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SshConfigHost {
    pub alias: String,
    pub host: String,
    pub port: Option<u16>,
    pub username: Option<String>,
}

/// An `.rdp` or `.rdpw` profile discovered in a user-configured folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RdpProfile {
    pub name: String,
    pub file_path: PathBuf,
    pub host: Option<String>,
    pub port: Option<u16>,
    pub username: Option<String>,
}

/// Per-folder error collected while scanning `.rdp` directories.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderScanError {
    pub folder: PathBuf,
    pub message: String,
}

/// Profiles and isolated errors from one or more `.rdp` folder scans.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FolderScanResult {
    pub profiles: Vec<RdpProfile>,
    pub errors: Vec<FolderScanError>,
}

impl SshConfigHost {
    /// Builds a discovery cache record keyed by the SSH alias.
    pub fn to_discovery_record(&self) -> DiscoveryRecord {
        DiscoveryRecord {
            source: DeviceSource::SshConfig,
            source_key: self.alias.clone(),
            hostname: Some(self.host.clone()),
            dns_name: None,
            ip_addresses: ip_addresses_for_host(&self.host),
            os_hint: None,
            online: false,
            last_seen_at: None,
            services: vec!["ssh".to_string()],
            ports: self.port.into_iter().collect(),
            tags: Vec::new(),
            username: self.username.clone(),
        }
    }

    /// Builds an SSH endpoint that keeps the config alias as the launch target.
    pub fn to_device_endpoint(&self) -> DeviceEndpoint {
        DeviceEndpoint {
            id: Uuid::new_v4().to_string(),
            device_id: String::new(),
            protocol: Protocol::Ssh,
            host: Some(self.host.clone()),
            port: self.port,
            username: self.username.clone(),
            rdp_file_path: None,
            rustdesk_id: None,
            anydesk_id: None,
            custom_url: None,
            ssh_alias: Some(self.alias.clone()),
            source: DeviceSource::SshConfig,
            source_key: Some(self.alias.clone()),
            is_primary: true,
        }
    }
}

impl RdpProfile {
    /// Builds a discovery cache record keyed by the profile file path.
    pub fn to_discovery_record(&self) -> DiscoveryRecord {
        let source_key = path_to_source_key(&self.file_path);
        DiscoveryRecord {
            source: DeviceSource::RdpFile,
            source_key,
            hostname: self.host.clone().or_else(|| Some(self.name.clone())),
            dns_name: None,
            ip_addresses: self
                .host
                .as_deref()
                .map(ip_addresses_for_host)
                .unwrap_or_default(),
            os_hint: None,
            online: false,
            last_seen_at: None,
            services: vec!["rdp".to_string()],
            ports: self.port.into_iter().collect(),
            tags: Vec::new(),
            username: self.username.clone(),
        }
    }

    /// Builds an RDP endpoint that opens the original profile file.
    pub fn to_device_endpoint(&self) -> DeviceEndpoint {
        let source_key = path_to_source_key(&self.file_path);
        DeviceEndpoint {
            id: Uuid::new_v4().to_string(),
            device_id: String::new(),
            protocol: Protocol::Rdp,
            host: self.host.clone(),
            port: self.port,
            username: self.username.clone(),
            rdp_file_path: Some(source_key.clone()),
            rustdesk_id: None,
            anydesk_id: None,
            custom_url: None,
            ssh_alias: None,
            source: DeviceSource::RdpFile,
            source_key: Some(source_key),
            is_primary: true,
        }
    }
}

#[derive(Debug, Clone)]
struct MutableSshEntry {
    alias: String,
    host_name: Option<String>,
    port: Option<u16>,
    username: Option<String>,
}

struct Directive {
    key: String,
    value: String,
}

/// Parses flattened SSH config text into concrete hosts, sorted by alias.
pub fn parse_ssh_config(content: &str) -> Vec<SshConfigHost> {
    let mut entries: HashMap<String, MutableSshEntry> = HashMap::new();
    let mut current_aliases: Vec<String> = Vec::new();

    for raw_line in content.split('\n') {
        let cleaned = strip_comment(raw_line.trim_end_matches('\r'));
        let Some(directive) = split_directive(&cleaned) else {
            continue;
        };

        if directive.key == "host" {
            current_aliases = directive
                .value
                .split_whitespace()
                .filter_map(normalize_ssh_destination)
                .collect();
            for alias in &current_aliases {
                entries
                    .entry(alias.clone())
                    .or_insert_with(|| MutableSshEntry {
                        alias: alias.clone(),
                        host_name: None,
                        port: None,
                        username: None,
                    });
            }
            continue;
        }

        if directive.key == "match" {
            current_aliases.clear();
            continue;
        }

        if current_aliases.is_empty() {
            continue;
        }

        if directive.key == "hostname" {
            let raw_host = strip_ipv6_brackets(&directive.value);
            let Some(normalized) = normalize_host(raw_host) else {
                continue;
            };
            for alias in &current_aliases {
                if let Some(entry) = entries.get_mut(alias) {
                    if entry.host_name.is_none() {
                        entry.host_name = Some(normalized.clone());
                    }
                }
            }
        } else if directive.key == "user" {
            let Some(normalized) = normalize_username(&directive.value) else {
                continue;
            };
            for alias in &current_aliases {
                if let Some(entry) = entries.get_mut(alias) {
                    if entry.username.is_none() {
                        entry.username = Some(normalized.clone());
                    }
                }
            }
        } else if directive.key == "port" {
            let Some(normalized) = normalize_port(directive.value.as_str()) else {
                continue;
            };
            for alias in &current_aliases {
                if let Some(entry) = entries.get_mut(alias) {
                    if entry.port.is_none() {
                        entry.port = Some(normalized);
                    }
                }
            }
        }
    }

    let mut hosts = Vec::new();
    for entry in entries.into_values() {
        let resolved_host = match entry.host_name {
            Some(host) => host,
            None => match normalize_host(&entry.alias) {
                Some(host) => host,
                None => continue,
            },
        };
        hosts.push(SshConfigHost {
            alias: entry.alias,
            host: resolved_host,
            port: entry.port,
            username: entry.username,
        });
    }
    hosts.sort_by(|left, right| left.alias.cmp(&right.alias));
    hosts
}

/// Flattens `Include` directives in `config_path`, resolving relative paths
/// against the config file's parent directory.
pub fn flatten_ssh_config(config_path: &Path) -> String {
    let ssh_dir = config_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let mut seen = HashSet::new();
    flatten_ssh_config_inner(config_path, &ssh_dir, &mut seen, 0)
}

/// Reads hosts from `~/.ssh/config`. A missing file returns an empty list.
pub fn read_ssh_config_hosts() -> io::Result<Vec<SshConfigHost>> {
    let Some(home) = home_dir() else {
        return Ok(Vec::new());
    };
    read_ssh_config_hosts_from_path(&home.join(".ssh").join("config"))
}

/// Reads hosts from `config_path`. A missing file returns an empty list.
pub fn read_ssh_config_hosts_from_path(config_path: &Path) -> io::Result<Vec<SshConfigHost>> {
    if !config_path.exists() {
        return Ok(Vec::new());
    }
    Ok(parse_ssh_config(&flatten_ssh_config(config_path)))
}

/// Scans one `.rdp` folder. Missing or unreadable folders return a structured error.
pub fn scan_rdp_folder(folder: impl AsRef<Path>, recursive: bool) -> FolderScanResult {
    scan_rdp_folders(&[folder.as_ref().to_path_buf()], recursive)
}

/// Scans one or more `.rdp` folders and isolates errors per folder.
pub fn scan_rdp_folders(folders: &[PathBuf], recursive: bool) -> FolderScanResult {
    let mut result = FolderScanResult::default();
    for folder in folders {
        let expanded = expand_home(&folder.to_string_lossy());
        match scan_one_rdp_folder(&expanded, recursive) {
            Ok(mut profiles) => result.profiles.append(&mut profiles),
            Err(error) => result.errors.push(FolderScanError {
                folder: expanded,
                message: error.to_string(),
            }),
        }
    }
    result.profiles.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.file_path.cmp(&right.file_path))
    });
    result
}

fn scan_one_rdp_folder(folder: &Path, recursive: bool) -> io::Result<Vec<RdpProfile>> {
    let mut profiles = Vec::new();
    let mut visited = HashSet::new();
    collect_rdp_profiles(folder, recursive, 0, &mut visited, &mut profiles, true)?;
    profiles.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then_with(|| left.file_path.cmp(&right.file_path))
    });
    Ok(profiles)
}

fn collect_rdp_profiles(
    folder: &Path,
    recursive: bool,
    depth: usize,
    visited: &mut HashSet<PathBuf>,
    profiles: &mut Vec<RdpProfile>,
    is_root: bool,
) -> io::Result<()> {
    let identity = match fs::canonicalize(folder) {
        Ok(path) => path,
        Err(error) if is_root => return Err(error),
        Err(_) => return Ok(()),
    };
    if !visited.insert(identity) {
        return Ok(());
    }

    let entries = match fs::read_dir(folder) {
        Ok(entries) => entries,
        Err(error) if is_root => return Err(error),
        Err(_) => return Ok(()),
    };

    let mut listed: Vec<_> = entries.filter_map(Result::ok).collect();
    listed.sort_by_key(|entry| entry.file_name());

    for entry in listed {
        let file_name = entry.file_name();
        let path = entry.path();
        let file_type = match entry.file_type() {
            Ok(file_type) => file_type,
            Err(_) => continue,
        };

        if file_type.is_dir() || (file_type.is_symlink() && path.is_dir()) {
            if recursive && depth < MAX_RDP_SCAN_DEPTH {
                let _ = collect_rdp_profiles(&path, recursive, depth + 1, visited, profiles, false);
            }
            continue;
        }

        if !is_rdp_profile_file_name(&file_name) {
            continue;
        }
        if !file_type.is_file() && !file_type.is_symlink() {
            continue;
        }
        let metadata = match fs::metadata(&path) {
            Ok(metadata) => metadata,
            Err(_) => continue,
        };
        if !metadata.is_file() {
            continue;
        }

        let name = profile_name(&file_name);
        let parsed = match fs::read(&path) {
            Ok(bytes) => parse_rdp_file_bytes(&bytes),
            Err(_) => Default::default(),
        };
        profiles.push(RdpProfile {
            name,
            file_path: path,
            host: parsed.host,
            port: parsed.port,
            username: parsed.username,
        });
    }
    Ok(())
}

fn flatten_ssh_config_inner(
    config_path: &Path,
    ssh_dir: &Path,
    seen: &mut HashSet<PathBuf>,
    depth: usize,
) -> String {
    if depth > MAX_SSH_INCLUDE_DEPTH {
        return String::new();
    }

    let identity = match fs::canonicalize(config_path) {
        Ok(path) => path,
        Err(_) => return String::new(),
    };
    if !seen.insert(identity) {
        return String::new();
    }

    let Some(content) = read_ssh_config_file(config_path) else {
        return String::new();
    };

    let mut chunks = Vec::new();
    for line in content.split('\n') {
        let line = line.trim_end_matches('\r');
        let Some(patterns) = include_patterns(line) else {
            chunks.push(line.to_string());
            continue;
        };
        for pattern in patterns {
            for include_path in matching_include_files(&pattern, ssh_dir) {
                chunks.push(flatten_ssh_config_inner(
                    &include_path,
                    ssh_dir,
                    seen,
                    depth + 1,
                ));
            }
        }
    }
    chunks.join("\n")
}

fn read_ssh_config_file(path: &Path) -> Option<String> {
    let metadata = fs::metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_SSH_CONFIG_BYTES {
        return None;
    }
    fs::read_to_string(path).ok()
}

fn include_patterns(line: &str) -> Option<Vec<String>> {
    let cleaned = strip_comment(line);
    let trimmed = cleaned.trim();
    let rest = strip_include_prefix(trimmed)?;
    let patterns = tokenize_include_patterns(rest);
    if patterns.is_empty() {
        None
    } else {
        Some(patterns)
    }
}

fn strip_include_prefix(line: &str) -> Option<&str> {
    let bytes = line.as_bytes();
    if bytes.len() < 7 || !line[..7].eq_ignore_ascii_case("include") {
        return None;
    }
    directive_value_after_key(&line[7..])
}

fn tokenize_include_patterns(value: &str) -> Vec<String> {
    let mut patterns = Vec::new();
    let chars: Vec<char> = value.chars().collect();
    let mut index = 0;
    while index < chars.len() {
        while index < chars.len() && chars[index].is_whitespace() {
            index += 1;
        }
        if index >= chars.len() {
            break;
        }
        let quote = chars[index];
        if quote == '"' || quote == '\'' {
            index += 1;
            let start = index;
            while index < chars.len() && chars[index] != quote {
                index += 1;
            }
            let token: String = chars[start..index].iter().collect();
            if !token.is_empty() {
                patterns.push(token);
            }
            if index < chars.len() {
                index += 1;
            }
        } else {
            let start = index;
            while index < chars.len() && !chars[index].is_whitespace() {
                index += 1;
            }
            let token: String = chars[start..index].iter().collect();
            if !token.is_empty() {
                patterns.push(token);
            }
        }
    }
    patterns
}

fn matching_include_files(pattern: &str, ssh_dir: &Path) -> Vec<PathBuf> {
    let resolved = resolve_include_pattern(pattern, ssh_dir);
    if !has_glob_magic(&resolved) {
        return vec![resolved];
    }

    let (root, parts) = split_path_root_and_parts(&resolved);
    let mut matches = Vec::new();
    walk_include_glob(&root, &parts, 0, &mut matches);
    matches
}

fn walk_include_glob(current: &Path, parts: &[String], index: usize, matches: &mut Vec<PathBuf>) {
    if index >= parts.len() {
        matches.push(current.to_path_buf());
        return;
    }

    let part = &parts[index];
    if !has_glob_magic_str(part) {
        walk_include_glob(&current.join(part), parts, index + 1, matches);
        return;
    }

    let Ok(entries) = fs::read_dir(current) else {
        return;
    };
    let mut names: Vec<_> = entries
        .filter_map(Result::ok)
        .map(|entry| entry.file_name())
        .collect();
    names.sort();

    for name in names {
        let name_str = name.to_string_lossy();
        if name_str.starts_with('.') && !part.starts_with('.') {
            continue;
        }
        if !glob_segment_match(part, &name_str) {
            continue;
        }
        walk_include_glob(&current.join(&name), parts, index + 1, matches);
    }
}

fn resolve_include_pattern(pattern: &str, ssh_dir: &Path) -> PathBuf {
    let expanded = expand_home(pattern);
    if expanded.is_absolute() {
        expanded
    } else {
        ssh_dir.join(expanded)
    }
}

fn split_path_root_and_parts(path: &Path) -> (PathBuf, Vec<String>) {
    let mut root = PathBuf::new();
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Prefix(prefix) => root.push(prefix.as_os_str()),
            Component::RootDir => root.push(component.as_os_str()),
            Component::CurDir => {}
            Component::ParentDir => parts.push("..".to_string()),
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
        }
    }
    if root.as_os_str().is_empty() {
        root.push(".");
    }
    (root, parts)
}

fn has_glob_magic(path: &Path) -> bool {
    has_glob_magic_str(&path.to_string_lossy())
}

fn has_glob_magic_str(value: &str) -> bool {
    value.contains('*') || value.contains('?')
}

fn glob_segment_match(pattern: &str, name: &str) -> bool {
    glob_segment_match_chars(
        &pattern.chars().collect::<Vec<_>>(),
        &name.chars().collect::<Vec<_>>(),
    )
}

fn glob_segment_match_chars(pattern: &[char], name: &[char]) -> bool {
    match (pattern.first(), name.first()) {
        (None, None) => true,
        (Some('*'), _) => {
            glob_segment_match_chars(&pattern[1..], name)
                || (!name.is_empty() && glob_segment_match_chars(pattern, &name[1..]))
        }
        (Some('?'), Some(_)) => glob_segment_match_chars(&pattern[1..], &name[1..]),
        (Some(expected), Some(actual)) if expected == actual => {
            glob_segment_match_chars(&pattern[1..], &name[1..])
        }
        _ => false,
    }
}

fn split_directive(line: &str) -> Option<Directive> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    let mut chars = trimmed.char_indices();
    let (_, first) = chars.next()?;
    if !first.is_ascii_alphabetic() {
        return None;
    }
    let mut key_end = first.len_utf8();
    for (index, ch) in chars {
        if ch.is_ascii_alphanumeric() {
            key_end = index + ch.len_utf8();
        } else {
            break;
        }
    }
    let key = trimmed[..key_end].to_ascii_lowercase();
    let value_src = directive_value_after_key(&trimmed[key_end..])?;

    let mut value = value_src.to_string();
    if value.len() >= 2 {
        let starts_double = value.starts_with('"') && value.ends_with('"');
        let starts_single = value.starts_with('\'') && value.ends_with('\'');
        if starts_double || starts_single {
            value = value[1..value.len() - 1].trim().to_string();
        }
    }
    if value.is_empty() {
        None
    } else {
        Some(Directive { key, value })
    }
}

fn directive_value_after_key(rest: &str) -> Option<&str> {
    if rest.is_empty() {
        return None;
    }
    let after_space = rest.trim_start();
    let had_space = after_space.len() != rest.len();
    if let Some(after_eq) = after_space.strip_prefix('=') {
        let value = after_eq.trim();
        if value.is_empty() {
            None
        } else {
            Some(value)
        }
    } else if had_space && !after_space.is_empty() {
        Some(after_space)
    } else {
        None
    }
}

fn strip_comment(line: &str) -> String {
    match line.find('#') {
        Some(index) => line[..index].to_string(),
        None => line.to_string(),
    }
}

fn strip_ipv6_brackets(value: &str) -> &str {
    value
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(value)
}

fn expand_home(input: &str) -> PathBuf {
    if input == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from(input));
    }
    if let Some(rest) = input
        .strip_prefix("~/")
        .or_else(|| input.strip_prefix("~\\"))
    {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(input)
}

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("USERPROFILE").map(PathBuf::from)
    }
    #[cfg(not(windows))]
    {
        std::env::var_os("HOME").map(PathBuf::from)
    }
}

fn is_rdp_profile_file_name(name: &OsStr) -> bool {
    let lower = name.to_string_lossy().to_ascii_lowercase();
    lower.ends_with(".rdp") || lower.ends_with(".rdpw")
}

fn profile_name(name: &OsStr) -> String {
    let raw = name.to_string_lossy();
    match raw.rsplit_once('.') {
        Some((stem, _)) if !stem.is_empty() => stem.to_string(),
        _ => raw.into_owned(),
    }
}

fn path_to_source_key(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn ip_addresses_for_host(host: &str) -> Vec<String> {
    let bare = split_host_and_port(host)
        .map(|(parsed, _)| parsed)
        .unwrap_or_else(|| host.to_string());
    if bare.parse::<IpAddr>().is_ok() {
        vec![bare]
    } else {
        Vec::new()
    }
}
