import type {
  Device,
  DeviceEndpoint,
  DeviceSource,
  OnlineStatus,
  Protocol,
  RecentLaunch,
} from "./types";

export type MatchQuality = "exact" | "prefix" | "substring" | "fuzzy";

export type DirectConnectKind =
  "rdp" | "ssh" | "rustdesk" | "anydesk" | "vnc" | "userhost" | "url" | "host";

export type DirectConnectPreview = {
  query: string;
  label: string;
  protocol: Protocol | null;
  host: string | null;
  port: number | null;
  username: string | null;
  needsProtocolPick: boolean;
  kind: DirectConnectKind;
};

export type RankedDevice = {
  device: Device;
  quality: MatchQuality | "empty";
  recentLaunchedAt: number;
};

const SOURCE_LABELS: Record<DeviceSource, string> = {
  manual: "Saved",
  tailscale: "Tailscale",
  mdns: "LAN",
  ssh_config: "SSH",
  rdp_file: ".rdp",
};

const PROTOCOL_LABELS: Record<Protocol, string> = {
  rdp: "RDP",
  ssh: "SSH",
  vnc: "VNC",
  rustdesk: "RustDesk",
  anydesk: "AnyDesk",
  url: "URL",
};

const BLOCKED_SCHEMES = new Set(["javascript:", "data:", "vbscript:", "file:"]);

const MATCH_ORDER: Record<MatchQuality | "empty", number> = {
  empty: 0,
  exact: 1,
  prefix: 2,
  substring: 3,
  fuzzy: 4,
};

export const BARE_HOST_PROTOCOLS: Protocol[] = [
  "rdp",
  "ssh",
  "vnc",
  "rustdesk",
];

export function protocolLabel(protocol: Protocol): string {
  return PROTOCOL_LABELS[protocol];
}

export function sourceLabel(source: DeviceSource): string {
  return SOURCE_LABELS[source];
}

export function statusDotTone(
  status: OnlineStatus,
): "online" | "offline" | "unknown" {
  return status;
}

export function deviceTitle(device: Device): string {
  const nickname = device.nickname?.trim();
  return nickname ? nickname : device.display_name;
}

export function primaryEndpoint(device: Device): DeviceEndpoint | undefined {
  return (
    device.endpoints.find((endpoint) => endpoint.is_primary) ??
    device.endpoints[0]
  );
}

export function deviceAddresses(device: Device): string[] {
  const seen = new Set<string>();
  const addresses: string[] = [];
  const push = (value: string | null | undefined) => {
    const trimmed = value?.trim();
    if (!trimmed || seen.has(trimmed)) {
      return;
    }
    seen.add(trimmed);
    addresses.push(trimmed);
  };
  for (const address of device.ip_addresses) {
    push(address);
  }
  for (const endpoint of device.endpoints) {
    push(endpoint.host);
    push(endpoint.ssh_alias);
  }
  return addresses;
}

export function deviceSubtitle(
  device: Device,
  hostOverride?: string | null,
): string {
  const endpoint = primaryEndpoint(device);
  const host =
    hostOverride?.trim() ||
    endpoint?.ssh_alias ||
    endpoint?.host ||
    device.ip_addresses[0] ||
    endpoint?.rdp_file_path ||
    endpoint?.rustdesk_id ||
    endpoint?.anydesk_id ||
    endpoint?.custom_url ||
    "";
  const username = endpoint?.username?.trim();
  if (username && host) {
    return `${username}@${host}`;
  }
  return host || device.display_name;
}

export function deviceSources(device: Device): string[] {
  const seen = new Set<string>();
  const labels: string[] = [];
  for (const endpoint of device.endpoints) {
    const label = sourceLabel(endpoint.source);
    if (!seen.has(label)) {
      seen.add(label);
      labels.push(label);
    }
  }
  return labels.length > 0 ? labels : ["Saved"];
}

function normalize(value: string): string {
  return value.trim().toLowerCase();
}

function hasControlChar(value: string): boolean {
  for (const char of value) {
    const code = char.charCodeAt(0);
    if (code < 0x20 || code === 0x7f) {
      return true;
    }
  }
  return false;
}

function isSubsequence(needle: string, haystack: string): boolean {
  if (!needle) {
    return true;
  }
  let index = 0;
  for (const char of haystack) {
    if (char === needle[index]) {
      index += 1;
      if (index === needle.length) {
        return true;
      }
    }
  }
  return false;
}

function searchableFields(device: Device): string[] {
  const fields: string[] = [];
  const push = (value: string | null | undefined) => {
    if (value && value.trim()) {
      fields.push(value);
    }
  };
  push(device.nickname);
  push(device.display_name);
  push(device.os_hint);
  push(device.default_protocol);
  push(protocolLabel(device.default_protocol));
  for (const tag of device.tags) {
    push(tag);
  }
  for (const address of device.ip_addresses) {
    push(address);
  }
  for (const endpoint of device.endpoints) {
    push(endpoint.protocol);
    push(protocolLabel(endpoint.protocol));
    push(endpoint.source);
    push(sourceLabel(endpoint.source));
    push(endpoint.host);
    push(endpoint.username);
    push(endpoint.rdp_file_path);
    push(endpoint.rustdesk_id);
    push(endpoint.anydesk_id);
    push(endpoint.custom_url);
    push(endpoint.ssh_alias);
    push(endpoint.source_key);
  }
  return fields;
}

function aliasValues(device: Device): string[] {
  const aliases: string[] = [];
  if (device.nickname?.trim()) {
    aliases.push(device.nickname);
  }
  aliases.push(device.display_name);
  for (const endpoint of device.endpoints) {
    if (endpoint.ssh_alias?.trim()) {
      aliases.push(endpoint.ssh_alias);
    }
  }
  return aliases;
}

export function matchQuality(
  device: Device,
  query: string,
): MatchQuality | null {
  const needle = normalize(query);
  if (!needle) {
    return null;
  }
  if (aliasValues(device).some((alias) => normalize(alias) === needle)) {
    return "exact";
  }
  const fields = searchableFields(device).map(normalize);
  if (fields.some((field) => field.startsWith(needle))) {
    return "prefix";
  }
  if (fields.some((field) => field.includes(needle))) {
    return "substring";
  }
  if (fields.some((field) => isSubsequence(needle, field))) {
    return "fuzzy";
  }
  return null;
}

export function recentLaunchMap(recents: RecentLaunch[]): Map<string, number> {
  const map = new Map<string, number>();
  for (const recent of recents) {
    if (!recent.device_id) {
      continue;
    }
    const previous = map.get(recent.device_id) ?? 0;
    if (recent.launched_at > previous) {
      map.set(recent.device_id, recent.launched_at);
    }
  }
  return map;
}

function deviceExactNames(device: Device): string[] {
  const names = [device.id, device.display_name];
  if (device.nickname?.trim()) {
    names.push(device.nickname);
  }
  for (const endpoint of device.endpoints) {
    if (endpoint.ssh_alias?.trim()) {
      names.push(endpoint.ssh_alias);
    }
  }
  return names;
}

export function queryMatchesHiddenDeviceName(
  devices: Device[],
  query: string,
): boolean {
  const needle = normalize(query);
  if (!needle) {
    return false;
  }
  return devices.some(
    (device) =>
      device.hidden &&
      deviceExactNames(device).some((name) => normalize(name) === needle),
  );
}

export function queryIsDirectAddressOrUrl(query: string): boolean {
  const preview = parseDirectConnectPreview(query);
  if (!preview) {
    return false;
  }
  if (preview.kind !== "host") {
    return true;
  }
  const host = preview.host?.trim() ?? "";
  return isValidIpv4(host) || isValidIpv6(host);
}

export function rankDevices(
  devices: Device[],
  query: string,
  recents: RecentLaunch[] = [],
): RankedDevice[] {
  const needle = query.trim();
  const recency = recentLaunchMap(recents);
  const ranked: RankedDevice[] = [];

  for (const device of devices) {
    if (device.hidden) {
      continue;
    }
    const quality = needle ? matchQuality(device, needle) : "empty";
    if (!quality) {
      continue;
    }
    ranked.push({
      device,
      quality,
      recentLaunchedAt: recency.get(device.id) ?? 0,
    });
  }

  ranked.sort((left, right) => {
    if (left.device.pinned !== right.device.pinned) {
      return left.device.pinned ? -1 : 1;
    }
    if (needle && left.quality !== right.quality) {
      return MATCH_ORDER[left.quality] - MATCH_ORDER[right.quality];
    }
    if (left.recentLaunchedAt !== right.recentLaunchedAt) {
      return right.recentLaunchedAt - left.recentLaunchedAt;
    }
    return deviceTitle(left.device).localeCompare(deviceTitle(right.device));
  });

  return ranked;
}

function schemePrefix(raw: string): string | null {
  const match = raw.match(/^([A-Za-z][A-Za-z0-9+.-]*):/);
  return match ? `${match[1].toLowerCase()}:` : null;
}

function stripPrefixIgnoreCase(value: string, prefix: string): string | null {
  if (value.length < prefix.length) {
    return null;
  }
  if (value.slice(0, prefix.length).toLowerCase() !== prefix.toLowerCase()) {
    return null;
  }
  return value.slice(prefix.length);
}

function parsePort(value: string): number | null {
  if (!/^\d+$/.test(value)) {
    return null;
  }
  const port = Number(value);
  if (!Number.isInteger(port) || port < 1 || port > 65535) {
    return null;
  }
  return port;
}

function isValidIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) {
    return false;
  }
  return parts.every((part) => {
    if (!/^\d{1,3}$/.test(part)) {
      return false;
    }
    const octet = Number(part);
    return octet >= 0 && octet <= 255;
  });
}

function isValidIpv6(value: string): boolean {
  const host =
    value.startsWith("[") && value.endsWith("]") ? value.slice(1, -1) : value;
  if (!host.includes(":")) {
    return false;
  }
  return /^[0-9A-Fa-f:]+$/.test(host) && host.split(":").length >= 3;
}

function isValidHostname(value: string): boolean {
  if (!value || value.startsWith("-") || value.endsWith("-")) {
    return false;
  }
  if (value.includes("..") || value.includes(" ")) {
    return false;
  }
  return /^(?=.{1,253}$)[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?(?:\.[A-Za-z0-9](?:[A-Za-z0-9-]{0,61}[A-Za-z0-9])?)*$/.test(
    value,
  );
}

function isValidHost(value: string): boolean {
  return isValidIpv4(value) || isValidIpv6(value) || isValidHostname(value);
}

function splitHostAndPort(
  raw: string,
): { host: string; port: number | null } | null {
  const value = raw.trim();
  if (!value) {
    return null;
  }
  if (value.startsWith("[")) {
    const close = value.indexOf("]");
    if (close <= 1) {
      return null;
    }
    const host = value.slice(1, close);
    if (!isValidIpv6(host)) {
      return null;
    }
    const rest = value.slice(close + 1);
    if (!rest) {
      return { host, port: null };
    }
    if (!rest.startsWith(":")) {
      return null;
    }
    const port = parsePort(rest.slice(1));
    return port ? { host, port } : null;
  }

  const colonCount = (value.match(/:/g) ?? []).length;
  if (colonCount === 0) {
    return isValidHost(value) ? { host: value, port: null } : null;
  }
  if (colonCount === 1) {
    const [host, portText] = value.split(":");
    if (!host || !isValidHost(host)) {
      return null;
    }
    if (!portText) {
      return { host, port: null };
    }
    const port = parsePort(portText);
    return port ? { host, port } : null;
  }
  return isValidIpv6(value) ? { host: value, port: null } : null;
}

function normalizeUsername(value: string): string | null {
  const username = value.trim();
  if (!username || username.startsWith("-") || hasControlChar(username)) {
    return null;
  }
  if (!/^[A-Za-z0-9._-]+$/.test(username)) {
    return null;
  }
  return username;
}

function parseAuthority(
  raw: string,
): { host: string; port: number | null; username: string | null } | null {
  try {
    const parsed = new URL(raw);
    const host = parsed.hostname.replace(/^\[|\]$/g, "");
    if (!host || !isValidHost(host) || host.startsWith("-")) {
      return null;
    }
    const username = parsed.username
      ? normalizeUsername(decodeURIComponent(parsed.username))
      : null;
    if (parsed.username && !username) {
      return null;
    }
    const port = parsed.port ? parsePort(parsed.port) : null;
    if (parsed.port && port === null) {
      return null;
    }
    return { host, port, username };
  } catch {
    return null;
  }
}

function rustdeskTarget(raw: string): string | null {
  const rest = stripPrefixIgnoreCase(raw, "rustdesk://");
  if (rest === null) {
    return null;
  }
  const withoutPath = stripPrefixIgnoreCase(rest, "connection/new/") ?? rest;
  const target = withoutPath.split(/[/?#]/)[0]?.trim() ?? "";
  return target || null;
}

function anydeskTarget(raw: string): string | null {
  let rest = stripPrefixIgnoreCase(raw, "anydesk:");
  if (rest === null) {
    return null;
  }
  if (rest.startsWith("//")) {
    rest = rest.slice(2);
  }
  const target = rest.split(/[/?#]/)[0]?.trim() ?? "";
  return target || null;
}

function preview(
  partial: Omit<DirectConnectPreview, "query"> & { query: string },
): DirectConnectPreview {
  return partial;
}

export function parseDirectConnectPreview(
  query: string,
): DirectConnectPreview | null {
  const raw = query.trim();
  if (!raw || hasControlChar(raw)) {
    return null;
  }

  const scheme = schemePrefix(raw);
  if (scheme && BLOCKED_SCHEMES.has(scheme)) {
    return null;
  }

  const rustdesk = rustdeskTarget(raw);
  if (rustdesk) {
    return preview({
      query: raw,
      label: rustdesk,
      protocol: "rustdesk",
      host: isValidHost(rustdesk) ? rustdesk : null,
      port: null,
      username: null,
      needsProtocolPick: false,
      kind: "rustdesk",
    });
  }

  const anydesk = anydeskTarget(raw);
  if (anydesk) {
    return preview({
      query: raw,
      label: anydesk,
      protocol: "anydesk",
      host: null,
      port: null,
      username: null,
      needsProtocolPick: false,
      kind: "anydesk",
    });
  }

  if (stripPrefixIgnoreCase(raw, "ssh://") !== null) {
    const parsed = parseAuthority(raw);
    if (!parsed) {
      return null;
    }
    const label = parsed.username
      ? `${parsed.username}@${parsed.host}`
      : parsed.host;
    return preview({
      query: raw,
      label,
      protocol: "ssh",
      host: parsed.host,
      port: parsed.port,
      username: parsed.username,
      needsProtocolPick: false,
      kind: "ssh",
    });
  }

  if (stripPrefixIgnoreCase(raw, "vnc://") !== null) {
    const parsed = parseAuthority(raw);
    if (!parsed) {
      return null;
    }
    return preview({
      query: raw,
      label: parsed.host,
      protocol: "vnc",
      host: parsed.host,
      port: parsed.port,
      username: parsed.username,
      needsProtocolPick: false,
      kind: "vnc",
    });
  }

  if (stripPrefixIgnoreCase(raw, "rdp://") !== null) {
    const parsed = parseAuthority(raw);
    if (!parsed) {
      return null;
    }
    const label = parsed.username
      ? `${parsed.username}@${parsed.host}`
      : parsed.host;
    return preview({
      query: raw,
      label,
      protocol: "rdp",
      host: parsed.host,
      port: parsed.port,
      username: parsed.username,
      needsProtocolPick: false,
      kind: "rdp",
    });
  }

  const hostPort = splitHostAndPort(raw);
  const at = raw.indexOf("@");
  if (at > 0 && raw.indexOf("@", at + 1) === -1 && !raw.includes("://")) {
    const username = normalizeUsername(raw.slice(0, at));
    const userHost = splitHostAndPort(raw.slice(at + 1));
    if (username && userHost) {
      return preview({
        query: raw,
        label: `${username}@${userHost.host}`,
        protocol: "ssh",
        host: userHost.host,
        port: userHost.port,
        username,
        needsProtocolPick: false,
        kind: "userhost",
      });
    }
  }

  if (hostPort) {
    return preview({
      query: raw,
      label: hostPort.port
        ? `${hostPort.host}:${hostPort.port}`
        : hostPort.host,
      protocol: null,
      host: hostPort.host,
      port: hostPort.port,
      username: null,
      needsProtocolPick: true,
      kind: "host",
    });
  }

  if (scheme && !BLOCKED_SCHEMES.has(scheme)) {
    if (/\s/.test(raw)) {
      return null;
    }
    return preview({
      query: raw,
      label: raw,
      protocol: "url",
      host: null,
      port: null,
      username: null,
      needsProtocolPick: false,
      kind: "url",
    });
  }

  return null;
}
