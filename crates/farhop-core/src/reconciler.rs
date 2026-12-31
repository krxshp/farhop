//! Cross-source device reconciliation, deduplication, and address merging.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

use serde::{Deserialize, Serialize};

use crate::model::{
    Device, DeviceEndpoint, DeviceSource, DiscoveryRecord, NetworkRoutePreference, OnlineStatus,
    OsHint, Protocol,
};
use crate::tailscale_cli::{default_port_for_protocol, default_protocol_for_device};

/// One side of an Unlink / Split override.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SplitTarget {
    /// A saved or previously reconciled device id.
    Device {
        /// Device identifier.
        device_id: String,
    },
    /// A discovery source identity.
    Source {
        /// Discovery origin.
        source: DeviceSource,
        /// Stable key from that source.
        source_key: String,
    },
}

/// Explicit user override that keeps two identities from merging by hostname.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SplitRule {
    /// First identity that must stay separate.
    pub left: SplitTarget,
    /// Second identity that must stay separate.
    pub right: SplitTarget,
}

/// Builds a hostname split rule that unlinks one source from a merged device.
pub fn split_merged_device(
    device: &Device,
    source: DeviceSource,
    source_key: &str,
) -> Option<SplitRule> {
    let source_key = source_key.trim();
    if source_key.is_empty() {
        return None;
    }
    let present = device.endpoints.iter().any(|endpoint| {
        endpoint.source == source && endpoint.source_key.as_deref() == Some(source_key)
    });
    if !present {
        return None;
    }
    Some(SplitRule {
        left: SplitTarget::Device {
            device_id: device.id.clone(),
        },
        right: SplitTarget::Source {
            source,
            source_key: source_key.to_string(),
        },
    })
}

/// Returns the preferred reachable address for a device.
pub fn preferred_address_for_device(
    device: &Device,
    pref: NetworkRoutePreference,
) -> Option<String> {
    order_ip_addresses(
        &device.ip_addresses,
        pref,
        AutoRouteHint::from_device(device),
    )
    .into_iter()
    .next()
}

/// Stateful helper around [`reconcile_devices`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reconciler {
    split_rules: Vec<SplitRule>,
    preferred_route: NetworkRoutePreference,
}

impl Reconciler {
    /// Creates a reconciler with persisted split rules and route preference.
    pub fn new(split_rules: Vec<SplitRule>, preferred_route: NetworkRoutePreference) -> Self {
        Self {
            split_rules,
            preferred_route,
        }
    }

    /// Reconciles saved devices with the latest discovery snapshot.
    pub fn reconcile(
        &self,
        saved_devices: &[Device],
        discovered: &[DiscoveryRecord],
    ) -> Vec<Device> {
        reconcile_devices(
            saved_devices,
            discovered,
            &self.split_rules,
            self.preferred_route,
        )
    }
}

/// Merges saved devices and discovery records into one inventory.
pub fn reconcile_devices(
    saved_devices: &[Device],
    discovered: &[DiscoveryRecord],
    split_rules: &[SplitRule],
    preferred_route: NetworkRoutePreference,
) -> Vec<Device> {
    let items = bind_item_indexes(saved_devices, discovered);
    let discovered_offset = saved_devices.len();

    let mut uf = UnionFind::new(items.len(), discovered_offset);
    match_by_source_key(&items, &mut uf);
    match_by_ip(&items, &mut uf);
    match_by_hostname(&items, &mut uf, split_rules);

    let mut clusters: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..items.len() {
        clusters.entry(uf.find(index)).or_default().push(index);
    }

    let mut saved_order: Vec<(usize, usize)> = Vec::new();
    let mut discovered_only: Vec<(String, usize)> = Vec::new();
    for (root, members) in &clusters {
        if let Some(saved_index) = members
            .iter()
            .copied()
            .filter(|index| *index < discovered_offset)
            .min()
        {
            saved_order.push((saved_index, *root));
        } else {
            let id = primary_discovered_id(&items, members);
            discovered_only.push((id, *root));
        }
    }
    saved_order.sort_by_key(|(saved_index, _)| *saved_index);
    discovered_only.sort_by(|left, right| left.0.cmp(&right.0));

    let mut devices = Vec::new();
    for (_, root) in saved_order {
        let members = clusters.get(&root).expect("cluster members");
        devices.push(build_device(
            &items,
            members,
            saved_devices,
            discovered,
            preferred_route,
        ));
    }
    for (_, root) in discovered_only {
        let members = clusters.get(&root).expect("cluster members");
        devices.push(build_device(
            &items,
            members,
            saved_devices,
            discovered,
            preferred_route,
        ));
    }
    devices
}

#[derive(Debug, Clone)]
struct Item {
    saved_index: Option<usize>,
    discovered_index: Option<usize>,
    device_id: Option<String>,
    source_keys: BTreeSet<(SourceOrd, String)>,
    ip_addresses: BTreeSet<String>,
    hostnames: BTreeSet<String>,
}

impl Item {
    fn from_saved(index: usize, device: &Device) -> Self {
        let mut source_keys = BTreeSet::new();
        let mut ip_addresses = BTreeSet::new();
        let mut hostnames = BTreeSet::new();

        if let Some(normalized) = normalize_short_hostname(&device.display_name) {
            hostnames.insert(normalized);
        }
        if let Some(nickname) = device.nickname.as_deref() {
            if let Some(normalized) = normalize_short_hostname(nickname) {
                hostnames.insert(normalized);
            }
        }
        for ip in &device.ip_addresses {
            if let Some(normalized) = normalize_ip(ip) {
                ip_addresses.insert(normalized);
            }
        }
        for endpoint in &device.endpoints {
            if let (Some(source_key), source) = (endpoint.source_key.as_deref(), endpoint.source) {
                let source_key = source_key.trim();
                if !source_key.is_empty() {
                    source_keys.insert((SourceOrd::from(source), source_key.to_string()));
                }
            }
            if let Some(host) = endpoint.host.as_deref() {
                collect_host_identity(host, &mut ip_addresses, &mut hostnames);
            }
            if let Some(alias) = endpoint.ssh_alias.as_deref() {
                if let Some(normalized) = normalize_short_hostname(alias) {
                    hostnames.insert(normalized);
                }
            }
        }

        Self {
            saved_index: Some(index),
            discovered_index: None,
            device_id: Some(device.id.clone()),
            source_keys,
            ip_addresses,
            hostnames,
        }
    }

    fn from_discovered(index: usize, record: &DiscoveryRecord) -> Self {
        let mut source_keys = BTreeSet::new();
        let mut ip_addresses = BTreeSet::new();
        let mut hostnames = BTreeSet::new();
        let source_key = record.source_key.trim().to_string();
        source_keys.insert((SourceOrd::from(record.source), source_key.clone()));

        for ip in &record.ip_addresses {
            if let Some(normalized) = normalize_ip(ip) {
                ip_addresses.insert(normalized);
            }
        }
        if let Some(hostname) = record.hostname.as_deref() {
            collect_host_identity(hostname, &mut ip_addresses, &mut hostnames);
        }
        if let Some(dns_name) = record.dns_name.as_deref() {
            collect_host_identity(dns_name, &mut ip_addresses, &mut hostnames);
        }
        if record.source != DeviceSource::RdpFile {
            collect_host_identity(&source_key, &mut ip_addresses, &mut hostnames);
        }

        Self {
            saved_index: None,
            discovered_index: Some(index),
            device_id: None,
            source_keys,
            ip_addresses,
            hostnames,
        }
    }

    fn sort_key(&self) -> (SourceOrd, String) {
        self.source_keys
            .iter()
            .next()
            .cloned()
            .unwrap_or((SourceOrd::Manual, String::new()))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
enum SourceOrd {
    Tailscale,
    Mdns,
    SshConfig,
    RdpFile,
    Manual,
}

impl From<DeviceSource> for SourceOrd {
    fn from(source: DeviceSource) -> Self {
        match source {
            DeviceSource::Tailscale => Self::Tailscale,
            DeviceSource::Mdns => Self::Mdns,
            DeviceSource::SshConfig => Self::SshConfig,
            DeviceSource::RdpFile => Self::RdpFile,
            DeviceSource::Manual => Self::Manual,
        }
    }
}

struct UnionFind {
    parent: Vec<usize>,
    saved_owner: Vec<Option<usize>>,
}

impl UnionFind {
    fn new(len: usize, discovered_offset: usize) -> Self {
        let mut saved_owner = vec![None; len];
        for (index, owner) in saved_owner.iter_mut().enumerate().take(discovered_offset) {
            *owner = Some(index);
        }
        Self {
            parent: (0..len).collect(),
            saved_owner,
        }
    }

    fn find(&mut self, index: usize) -> usize {
        let parent = self.parent[index];
        if parent != index {
            let root = self.find(parent);
            self.parent[index] = root;
            root
        } else {
            index
        }
    }

    fn union(&mut self, left: usize, right: usize) -> bool {
        let left_root = self.find(left);
        let right_root = self.find(right);
        if left_root == right_root {
            return false;
        }
        match (self.saved_owner[left_root], self.saved_owner[right_root]) {
            (Some(left_saved), Some(right_saved)) if left_saved != right_saved => return false,
            _ => {}
        }
        let (keep, drop) = if left_root < right_root {
            (left_root, right_root)
        } else {
            (right_root, left_root)
        };
        self.parent[drop] = keep;
        if self.saved_owner[keep].is_none() {
            self.saved_owner[keep] = self.saved_owner[drop];
        }
        true
    }

    fn members_of(&mut self, index: usize, len: usize) -> Vec<usize> {
        let root = self.find(index);
        (0..len)
            .filter(|candidate| self.find(*candidate) == root)
            .collect()
    }
}

fn match_by_source_key(items: &[Item], uf: &mut UnionFind) {
    let mut owners: HashMap<(SourceOrd, String), usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        for key in &item.source_keys {
            if let Some(existing) = owners.get(key).copied() {
                uf.union(existing, index);
            } else {
                owners.insert(key.clone(), index);
            }
        }
    }
}

fn match_by_ip(items: &[Item], uf: &mut UnionFind) {
    let mut owners: HashMap<String, usize> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        for ip in &item.ip_addresses {
            if let Some(existing) = owners.get(ip).copied() {
                uf.union(existing, index);
            } else {
                owners.insert(ip.clone(), index);
            }
        }
    }
}

fn match_by_hostname(items: &[Item], uf: &mut UnionFind, split_rules: &[SplitRule]) {
    let mut groups: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, item) in items.iter().enumerate() {
        for hostname in &item.hostnames {
            groups.entry(hostname.clone()).or_default().push(index);
        }
    }
    let mut hostnames: Vec<String> = groups.keys().cloned().collect();
    hostnames.sort();
    for hostname in hostnames {
        let mut indexes = groups.remove(&hostname).unwrap_or_default();
        indexes.sort_unstable();
        indexes.dedup();
        for left_pos in 0..indexes.len() {
            for right_pos in (left_pos + 1)..indexes.len() {
                let left = indexes[left_pos];
                let right = indexes[right_pos];
                if split_blocks(items, uf, left, right, split_rules) {
                    continue;
                }
                uf.union(left, right);
            }
        }
    }
}

fn split_blocks(
    items: &[Item],
    uf: &mut UnionFind,
    left: usize,
    right: usize,
    split_rules: &[SplitRule],
) -> bool {
    if split_rules.is_empty() {
        return false;
    }
    let left_members = uf.members_of(left, items.len());
    let right_members = uf.members_of(right, items.len());
    let mut combined = left_members;
    combined.extend(right_members);
    combined.sort_unstable();
    combined.dedup();
    split_rules.iter().any(|rule| {
        cluster_contains_target(items, &combined, &rule.left)
            && cluster_contains_target(items, &combined, &rule.right)
    })
}

fn cluster_contains_target(items: &[Item], members: &[usize], target: &SplitTarget) -> bool {
    members
        .iter()
        .any(|index| item_matches_target(&items[*index], target))
}

fn item_matches_target(item: &Item, target: &SplitTarget) -> bool {
    match target {
        SplitTarget::Device { device_id } => item.device_id.as_deref() == Some(device_id.as_str()),
        SplitTarget::Source { source, source_key } => item
            .source_keys
            .contains(&(SourceOrd::from(*source), source_key.trim().to_string())),
    }
}

fn primary_discovered_id(items: &[Item], members: &[usize]) -> String {
    let mut keys: Vec<(SourceOrd, String)> = members
        .iter()
        .flat_map(|index| items[*index].source_keys.iter().cloned())
        .collect();
    keys.sort();
    match keys.first() {
        Some((source, source_key)) => discovered_device_id(*source, source_key),
        None => "discovered:unknown".to_string(),
    }
}

fn discovered_device_id(source: SourceOrd, source_key: &str) -> String {
    format!("discovered:{}:{source_key}", source.as_str())
}

impl SourceOrd {
    fn as_str(self) -> &'static str {
        match self {
            Self::Tailscale => "tailscale",
            Self::Mdns => "mdns",
            Self::SshConfig => "ssh_config",
            Self::RdpFile => "rdp_file",
            Self::Manual => "manual",
        }
    }
}

fn build_device(
    items: &[Item],
    members: &[usize],
    saved_devices: &[Device],
    discovered: &[DiscoveryRecord],
    preferred_route: NetworkRoutePreference,
) -> Device {
    let saved = members.iter().find_map(|index| {
        items[*index]
            .saved_index
            .and_then(|saved_index| saved_devices.get(saved_index))
    });
    let mut records: Vec<&DiscoveryRecord> = members
        .iter()
        .filter_map(|index| {
            items[*index]
                .discovered_index
                .and_then(|discovered_index| discovered.get(discovered_index))
        })
        .collect();
    records.sort_by(|left, right| {
        SourceOrd::from(left.source)
            .cmp(&SourceOrd::from(right.source))
            .then_with(|| left.source_key.cmp(&right.source_key))
    });

    if let Some(saved) = saved {
        merge_saved_device(saved, &records, preferred_route)
    } else {
        build_discovered_device(&records, preferred_route)
    }
}

fn merge_saved_device(
    saved: &Device,
    records: &[&DiscoveryRecord],
    preferred_route: NetworkRoutePreference,
) -> Device {
    let mut device = saved.clone();
    device.saved = true;
    if device.os_hint.is_none() {
        device.os_hint = first_os_hint(records);
    }

    let mut ips = saved.ip_addresses.clone();
    for record in records {
        ips.extend(record.ip_addresses.iter().cloned());
        for host in record_hosts(record) {
            if normalize_ip(&host).is_some() {
                ips.push(host);
            }
        }
    }
    let hint = auto_route_hint(records, preferred_route);
    device.ip_addresses = order_ip_addresses(&ips, preferred_route, hint);

    let mut endpoints = saved.endpoints.clone();
    for endpoint in discovered_endpoints(records, &device.id, preferred_route, &device.ip_addresses)
    {
        fill_matching_empty_username(&mut endpoints, &endpoint);
        push_endpoint(&mut endpoints, endpoint);
    }
    mark_primary_endpoint(&mut endpoints, device.default_protocol);
    device.endpoints = endpoints;
    device.online_status = merged_online_status(Some(saved.online_status), records);
    if let Some(updated) = records
        .iter()
        .filter_map(|record| record.last_seen_at)
        .max()
    {
        device.updated_at = device.updated_at.max(updated);
    }
    device
}

fn build_discovered_device(
    records: &[&DiscoveryRecord],
    preferred_route: NetworkRoutePreference,
) -> Device {
    let mut keys: Vec<(SourceOrd, String)> = records
        .iter()
        .map(|record| {
            (
                SourceOrd::from(record.source),
                record.source_key.trim().to_string(),
            )
        })
        .collect();
    keys.sort();
    let (source, source_key) = keys
        .first()
        .cloned()
        .unwrap_or((SourceOrd::Manual, "unknown".to_string()));
    let id = discovered_device_id(source, &source_key);
    let os_hint = first_os_hint(records);
    let mut ips = Vec::new();
    for record in records {
        ips.extend(record.ip_addresses.iter().cloned());
        for host in record_hosts(record) {
            if normalize_ip(&host).is_some() {
                ips.push(host);
            }
        }
    }
    let hint = auto_route_hint(records, preferred_route);
    let ip_addresses = order_ip_addresses(&ips, preferred_route, hint);
    let mut endpoints = discovered_endpoints(records, &id, preferred_route, &ip_addresses);
    let advertised = advertised_protocols(&endpoints);
    let has_ssh = endpoints
        .iter()
        .any(|endpoint| endpoint.protocol == Protocol::Ssh)
        || records.iter().any(|record| record.ports.contains(&22));
    let default_protocol = default_protocol_for_device(None, &advertised, os_hint, has_ssh);
    if !endpoints
        .iter()
        .any(|endpoint| endpoint.protocol == default_protocol)
    {
        if let Some(endpoint) = os_default_endpoint(
            default_protocol,
            records,
            &id,
            preferred_route,
            &ip_addresses,
        ) {
            push_endpoint(&mut endpoints, endpoint);
        }
    }
    mark_primary_endpoint(&mut endpoints, default_protocol);
    let last_seen = records
        .iter()
        .filter_map(|record| record.last_seen_at)
        .max();
    Device {
        id,
        nickname: None,
        display_name: discovered_display_name(records),
        os_hint,
        default_protocol,
        pinned: false,
        hidden: false,
        mac_address: None,
        wol_broadcast: None,
        notes: None,
        endpoints,
        tags: Vec::new(),
        online_status: merged_online_status(None, records),
        ip_addresses,
        created_at: last_seen.unwrap_or(0),
        updated_at: last_seen.unwrap_or(0),
        saved: false,
    }
}

fn discovered_endpoints(
    records: &[&DiscoveryRecord],
    device_id: &str,
    preferred_route: NetworkRoutePreference,
    ip_addresses: &[String],
) -> Vec<DeviceEndpoint> {
    let mut endpoints = Vec::new();
    for record in records {
        for endpoint in endpoints_from_record(record, device_id, preferred_route, ip_addresses) {
            push_endpoint(&mut endpoints, endpoint);
        }
    }
    endpoints
}

fn endpoints_from_record(
    record: &DiscoveryRecord,
    device_id: &str,
    preferred_route: NetworkRoutePreference,
    ip_addresses: &[String],
) -> Vec<DeviceEndpoint> {
    let host = endpoint_host(record, preferred_route, ip_addresses);
    let mut endpoints = Vec::new();
    match record.source {
        DeviceSource::SshConfig => {
            endpoints.push(make_endpoint(
                device_id,
                EndpointDraft {
                    protocol: Protocol::Ssh,
                    host: host.or_else(|| record.hostname.clone()),
                    port: record.ports.first().copied().or(Some(22)),
                    username: record.username.clone(),
                    ssh_alias: Some(record.source_key.clone()),
                    rdp_file_path: None,
                },
                record,
            ));
        }
        DeviceSource::RdpFile => {
            endpoints.push(make_endpoint(
                device_id,
                EndpointDraft {
                    protocol: Protocol::Rdp,
                    host: host.or_else(|| record.hostname.clone()),
                    port: record.ports.first().copied().or(Some(3389)),
                    username: record.username.clone(),
                    ssh_alias: None,
                    rdp_file_path: Some(record.source_key.clone()),
                },
                record,
            ));
        }
        DeviceSource::Tailscale | DeviceSource::Mdns | DeviceSource::Manual => {
            let protocols = protocols_from_record(record);
            for protocol in protocols {
                let port = port_for_protocol(record, protocol);
                endpoints.push(make_endpoint(
                    device_id,
                    EndpointDraft {
                        protocol,
                        host: host.clone(),
                        port,
                        username: None,
                        ssh_alias: None,
                        rdp_file_path: None,
                    },
                    record,
                ));
            }
            if let Some(os_protocol) = os_hint_protocol(record.os_hint) {
                if !endpoints
                    .iter()
                    .any(|endpoint| endpoint.protocol == os_protocol)
                {
                    endpoints.push(make_endpoint(
                        device_id,
                        EndpointDraft {
                            protocol: os_protocol,
                            host,
                            port: default_port_for_protocol(os_protocol),
                            username: None,
                            ssh_alias: None,
                            rdp_file_path: None,
                        },
                        record,
                    ));
                }
            }
        }
    }
    endpoints
}

fn os_default_endpoint(
    protocol: Protocol,
    records: &[&DiscoveryRecord],
    device_id: &str,
    preferred_route: NetworkRoutePreference,
    ip_addresses: &[String],
) -> Option<DeviceEndpoint> {
    let record = records.first()?;
    let host = endpoint_host(record, preferred_route, ip_addresses)
        .or_else(|| ip_addresses.first().cloned())
        .or_else(|| record.hostname.clone())
        .or_else(|| record.dns_name.clone());
    Some(make_endpoint(
        device_id,
        EndpointDraft {
            protocol,
            host,
            port: default_port_for_protocol(protocol),
            username: None,
            ssh_alias: None,
            rdp_file_path: None,
        },
        record,
    ))
}

struct EndpointDraft {
    protocol: Protocol,
    host: Option<String>,
    port: Option<u16>,
    username: Option<String>,
    ssh_alias: Option<String>,
    rdp_file_path: Option<String>,
}

fn make_endpoint(
    device_id: &str,
    draft: EndpointDraft,
    record: &DiscoveryRecord,
) -> DeviceEndpoint {
    let source_key = record.source_key.trim().to_string();
    DeviceEndpoint {
        id: format!(
            "{device_id}:{}:{source_key}:{}",
            source_token(record.source),
            protocol_token(draft.protocol)
        ),
        device_id: device_id.to_string(),
        protocol: draft.protocol,
        host: draft.host,
        port: draft.port,
        username: draft.username,
        rdp_file_path: draft.rdp_file_path,
        rustdesk_id: None,
        anydesk_id: None,
        custom_url: None,
        ssh_alias: draft.ssh_alias,
        source: record.source,
        source_key: Some(source_key),
        is_primary: false,
    }
}

fn push_endpoint(endpoints: &mut Vec<DeviceEndpoint>, candidate: DeviceEndpoint) {
    if endpoints
        .iter()
        .any(|existing| endpoint_identity(existing) == endpoint_identity(&candidate))
    {
        return;
    }
    endpoints.push(candidate);
}

/// Copies a rediscovered SSH or RDP username onto a matching saved endpoint
/// only when the saved username is missing. A username the user already saved
/// stays unchanged.
fn fill_matching_empty_username(endpoints: &mut [DeviceEndpoint], discovered: &DeviceEndpoint) {
    let Some(discovered_username) = nonempty_username(discovered.username.as_deref()) else {
        return;
    };
    let identity = endpoint_identity(discovered);
    for existing in endpoints.iter_mut() {
        if endpoint_identity(existing) == identity
            && nonempty_username(existing.username.as_deref()).is_none()
        {
            existing.username = Some(discovered_username.to_string());
        }
    }
}

fn nonempty_username(username: Option<&str>) -> Option<&str> {
    username.map(str::trim).filter(|value| !value.is_empty())
}

fn endpoint_identity(
    endpoint: &DeviceEndpoint,
) -> (
    Protocol,
    Option<String>,
    Option<u16>,
    Option<String>,
    Option<String>,
) {
    (
        endpoint.protocol,
        endpoint
            .host
            .as_ref()
            .map(|host| host.trim().to_ascii_lowercase()),
        endpoint.port,
        endpoint
            .ssh_alias
            .as_ref()
            .map(|alias| alias.trim().to_string()),
        endpoint
            .rdp_file_path
            .as_ref()
            .map(|path| path.trim().to_string()),
    )
}

fn mark_primary_endpoint(endpoints: &mut [DeviceEndpoint], default_protocol: Protocol) {
    if endpoints.iter().any(|endpoint| endpoint.is_primary) {
        return;
    }
    if let Some(endpoint) = endpoints
        .iter_mut()
        .find(|endpoint| endpoint.protocol == default_protocol)
    {
        endpoint.is_primary = true;
        return;
    }
    if let Some(endpoint) = endpoints.first_mut() {
        endpoint.is_primary = true;
    }
}

fn protocols_from_record(record: &DiscoveryRecord) -> Vec<Protocol> {
    let mut protocols = Vec::new();
    for service in &record.services {
        if let Some(protocol) = protocol_from_service(service) {
            if !protocols.contains(&protocol) {
                protocols.push(protocol);
            }
        }
    }
    for port in &record.ports {
        let protocol = match *port {
            22 => Some(Protocol::Ssh),
            3389 => Some(Protocol::Rdp),
            5900 => Some(Protocol::Vnc),
            21118 => Some(Protocol::RustDesk),
            _ => None,
        };
        if let Some(protocol) = protocol {
            if !protocols.contains(&protocol) {
                protocols.push(protocol);
            }
        }
    }
    protocols
}

fn protocol_from_service(service: &str) -> Option<Protocol> {
    let normalized = service.trim().trim_end_matches('.').to_ascii_lowercase();
    match normalized.as_str() {
        "ssh" | "sftp" | "_ssh._tcp.local" | "_sftp-ssh._tcp.local" => Some(Protocol::Ssh),
        "vnc" | "rfb" | "_rfb._tcp.local" => Some(Protocol::Vnc),
        "rdp" | "_rdp._tcp.local" => Some(Protocol::Rdp),
        "rustdesk" => Some(Protocol::RustDesk),
        "anydesk" => Some(Protocol::AnyDesk),
        _ => None,
    }
}

fn os_hint_protocol(os_hint: Option<OsHint>) -> Option<Protocol> {
    match os_hint {
        Some(OsHint::Windows) => Some(Protocol::Rdp),
        Some(OsHint::MacOs) => Some(Protocol::Vnc),
        Some(OsHint::Linux) => Some(Protocol::Ssh),
        Some(OsHint::Other) | None => None,
    }
}

fn port_for_protocol(record: &DiscoveryRecord, protocol: Protocol) -> Option<u16> {
    let default = default_port_for_protocol(protocol);
    if let Some(default) = default {
        if record.ports.contains(&default) {
            return Some(default);
        }
    }
    if record.ports.len() == 1 && protocols_from_record(record).len() <= 1 {
        return record.ports.first().copied();
    }
    default
}

fn advertised_protocols(endpoints: &[DeviceEndpoint]) -> Vec<Protocol> {
    let mut protocols = Vec::new();
    for endpoint in endpoints {
        if !protocols.contains(&endpoint.protocol) {
            protocols.push(endpoint.protocol);
        }
    }
    protocols
}

fn first_os_hint(records: &[&DiscoveryRecord]) -> Option<OsHint> {
    records.iter().find_map(|record| record.os_hint)
}

fn discovered_display_name(records: &[&DiscoveryRecord]) -> String {
    for record in records {
        if let Some(hostname) = record
            .hostname
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return hostname.to_string();
        }
    }
    for record in records {
        if let Some(dns_name) = record
            .dns_name
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            return dns_name.trim_end_matches('.').to_string();
        }
    }
    records
        .first()
        .map(|record| record.source_key.clone())
        .unwrap_or_else(|| "unknown".to_string())
}

fn endpoint_host(
    record: &DiscoveryRecord,
    preferred_route: NetworkRoutePreference,
    ip_addresses: &[String],
) -> Option<String> {
    if let Some(dns_name) = record
        .dns_name
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(dns_name.trim_end_matches('.').to_string());
    }
    if let Some(hostname) = record
        .hostname
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        return Some(hostname.to_string());
    }
    let hint = auto_route_hint(&[record], preferred_route);
    order_ip_addresses(&record.ip_addresses, preferred_route, hint)
        .into_iter()
        .next()
        .or_else(|| ip_addresses.first().cloned())
}

fn record_hosts(record: &DiscoveryRecord) -> Vec<String> {
    let mut hosts = Vec::new();
    if let Some(hostname) = record.hostname.clone() {
        hosts.push(hostname);
    }
    if let Some(dns_name) = record.dns_name.clone() {
        hosts.push(dns_name);
    }
    hosts
}

fn merged_online_status(saved: Option<OnlineStatus>, records: &[&DiscoveryRecord]) -> OnlineStatus {
    let mut saw_online = false;
    let mut saw_offline = false;
    for record in records {
        if !source_has_online_signal(record.source) {
            continue;
        }
        if record.online {
            saw_online = true;
        } else {
            saw_offline = true;
        }
    }
    if saw_online {
        OnlineStatus::Online
    } else if saw_offline {
        OnlineStatus::Offline
    } else {
        saved.unwrap_or(OnlineStatus::Unknown)
    }
}

fn source_has_online_signal(source: DeviceSource) -> bool {
    matches!(source, DeviceSource::Tailscale | DeviceSource::Mdns)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AutoRouteHint {
    Tailscale,
    Lan,
}

impl AutoRouteHint {
    fn from_device(device: &Device) -> Self {
        if device.ip_addresses.iter().any(|ip| {
            matches!(
                classify_ip(ip),
                AddressClass::TailscaleV4 | AddressClass::TailscaleV6
            )
        }) {
            Self::Tailscale
        } else {
            Self::Lan
        }
    }
}

fn auto_route_hint(
    records: &[&DiscoveryRecord],
    preferred_route: NetworkRoutePreference,
) -> AutoRouteHint {
    if preferred_route != NetworkRoutePreference::Auto {
        return AutoRouteHint::Tailscale;
    }
    let tailscale_online = records
        .iter()
        .any(|record| record.source == DeviceSource::Tailscale && record.online);
    let lan_online = records
        .iter()
        .any(|record| record.source == DeviceSource::Mdns && record.online);
    if tailscale_online {
        AutoRouteHint::Tailscale
    } else if lan_online {
        AutoRouteHint::Lan
    } else if records
        .iter()
        .any(|record| record.source == DeviceSource::Tailscale)
    {
        AutoRouteHint::Tailscale
    } else {
        AutoRouteHint::Lan
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum AddressClass {
    TailscaleV4,
    TailscaleV6,
    LanV4,
    LanV6,
    Other,
}

fn classify_ip(value: &str) -> AddressClass {
    match value.parse::<IpAddr>() {
        Ok(IpAddr::V4(addr)) if is_tailscale_ipv4(addr) => AddressClass::TailscaleV4,
        Ok(IpAddr::V4(_)) => AddressClass::LanV4,
        Ok(IpAddr::V6(addr)) if is_tailscale_ipv6(addr) => AddressClass::TailscaleV6,
        Ok(IpAddr::V6(_)) => AddressClass::LanV6,
        Err(_) => AddressClass::Other,
    }
}

fn is_tailscale_ipv4(addr: Ipv4Addr) -> bool {
    let octets = addr.octets();
    octets[0] == 100 && (64..=127).contains(&octets[1])
}

fn is_tailscale_ipv6(addr: Ipv6Addr) -> bool {
    let segments = addr.segments();
    segments[0] == 0xfd7a && segments[1] == 0x115c && segments[2] == 0xa1e0
}

fn order_ip_addresses(
    addresses: &[String],
    pref: NetworkRoutePreference,
    auto_hint: AutoRouteHint,
) -> Vec<String> {
    let mut unique = Vec::new();
    let mut seen = HashSet::new();
    for address in addresses {
        let Some(normalized) = normalize_ip(address) else {
            let trimmed = address.trim();
            if !trimmed.is_empty() && seen.insert(trimmed.to_ascii_lowercase()) {
                unique.push(trimmed.to_string());
            }
            continue;
        };
        if seen.insert(normalized.clone()) {
            unique.push(normalized);
        }
    }

    unique.sort_by(|left, right| {
        address_rank(left, pref, auto_hint)
            .cmp(&address_rank(right, pref, auto_hint))
            .then_with(|| left.cmp(right))
    });
    unique
}

fn address_rank(address: &str, pref: NetworkRoutePreference, auto_hint: AutoRouteHint) -> u8 {
    let class = classify_ip(address);
    let prefer_tailscale = match pref {
        NetworkRoutePreference::Tailscale => true,
        NetworkRoutePreference::Lan => false,
        NetworkRoutePreference::Auto => auto_hint == AutoRouteHint::Tailscale,
    };
    match (prefer_tailscale, class) {
        (true, AddressClass::TailscaleV4) => 0,
        (true, AddressClass::TailscaleV6) => 1,
        (true, AddressClass::LanV4) => 2,
        (true, AddressClass::LanV6) => 3,
        (false, AddressClass::LanV4) => 0,
        (false, AddressClass::LanV6) => 1,
        (false, AddressClass::TailscaleV4) => 2,
        (false, AddressClass::TailscaleV6) => 3,
        (_, AddressClass::Other) => 4,
    }
}

fn collect_host_identity(
    raw: &str,
    ip_addresses: &mut BTreeSet<String>,
    hostnames: &mut BTreeSet<String>,
) {
    if let Some(ip) = normalize_ip(raw) {
        ip_addresses.insert(ip);
        return;
    }
    if let Some(hostname) = normalize_short_hostname(raw) {
        hostnames.insert(hostname);
    }
}

/// Normalizes a hostname to a lowercase short name for matching.
pub fn normalize_short_hostname(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_end_matches('.').to_ascii_lowercase();
    if trimmed.is_empty() || trimmed.parse::<IpAddr>().is_ok() {
        return None;
    }
    if trimmed.contains(['/', '\\', ' ']) {
        return None;
    }
    let without_local = trimmed.strip_suffix(".local").unwrap_or(&trimmed);
    let short = if without_local.contains('.') {
        without_local.split('.').next().unwrap_or(without_local)
    } else {
        without_local
    };
    let short = short.trim();
    if short.is_empty() {
        None
    } else {
        Some(short.to_string())
    }
}

fn normalize_ip(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    let bare = trimmed
        .strip_prefix('[')
        .and_then(|rest| rest.strip_suffix(']'))
        .unwrap_or(trimmed);
    bare.parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

fn source_token(source: DeviceSource) -> &'static str {
    match source {
        DeviceSource::Manual => "manual",
        DeviceSource::Tailscale => "tailscale",
        DeviceSource::Mdns => "mdns",
        DeviceSource::SshConfig => "ssh_config",
        DeviceSource::RdpFile => "rdp_file",
    }
}

fn protocol_token(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Rdp => "rdp",
        Protocol::Ssh => "ssh",
        Protocol::Vnc => "vnc",
        Protocol::RustDesk => "rustdesk",
        Protocol::AnyDesk => "anydesk",
        Protocol::Url => "url",
    }
}

/// Binds saved and discovered indexes after items are constructed.
fn bind_item_indexes(saved_devices: &[Device], discovered: &[DiscoveryRecord]) -> Vec<Item> {
    let mut items = Vec::new();
    for (index, device) in saved_devices.iter().enumerate() {
        items.push(Item::from_saved(index, device));
    }
    let mut discovered_items: Vec<(usize, Item)> = discovered
        .iter()
        .enumerate()
        .filter(|(_, record)| !record.source_key.trim().is_empty())
        .map(|(index, record)| (index, Item::from_discovered(index, record)))
        .collect();
    discovered_items.sort_by_key(|left| left.1.sort_key());
    items.extend(discovered_items.into_iter().map(|(_, item)| item));
    items
}
