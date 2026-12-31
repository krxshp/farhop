import {
  deviceTitle,
  matchQuality,
  protocolLabel,
  recentLaunchMap,
} from "../../lib/search";
import type {
  Device,
  DeviceSource,
  ProviderStatus,
  RecentLaunch,
} from "../../lib/types";

export type SidebarView =
  | { kind: "all" }
  | { kind: "pinned" }
  | { kind: "recents" }
  | { kind: "source"; source: DeviceSource }
  | { kind: "tag"; tag: string }
  | { kind: "settings" };

export type SortMode = "default" | "name" | "online";

export const SOURCE_FILTERS: Array<{
  source: DeviceSource;
  label: string;
}> = [
  { source: "tailscale", label: "Tailscale" },
  { source: "mdns", label: "Local Network (mDNS)" },
  { source: "ssh_config", label: "SSH Config" },
  { source: "rdp_file", label: ".rdp Files" },
  { source: "manual", label: "Saved (Manual)" },
];

export function isSavedDevice(device: Device): boolean {
  if (typeof device.saved === "boolean") {
    return device.saved;
  }
  return (
    device.endpoints.length === 0 ||
    device.endpoints.some((endpoint) => endpoint.source === "manual")
  );
}

export function deviceHasSource(device: Device, source: DeviceSource): boolean {
  if (source === "manual") {
    return (
      device.endpoints.length === 0 ||
      device.endpoints.some((endpoint) => endpoint.source === "manual")
    );
  }
  return device.endpoints.some((endpoint) => endpoint.source === source);
}

export function uniqueDeviceSources(
  device: Device,
): Array<{ source: DeviceSource; source_key: string | null }> {
  const seen = new Set<string>();
  const sources: Array<{ source: DeviceSource; source_key: string | null }> =
    [];
  for (const endpoint of device.endpoints) {
    const key = `${endpoint.source}:${endpoint.source_key ?? ""}`;
    if (seen.has(key)) {
      continue;
    }
    seen.add(key);
    sources.push({
      source: endpoint.source,
      source_key: endpoint.source_key,
    });
  }
  return sources;
}

export function collectTags(devices: Device[]): string[] {
  const tags = new Set<string>();
  for (const device of devices) {
    if (device.hidden) {
      continue;
    }
    for (const tag of device.tags) {
      const trimmed = tag.trim();
      if (trimmed) {
        tags.add(trimmed);
      }
    }
  }
  return [...tags].sort((left, right) => left.localeCompare(right));
}

export function visibleDevices(
  devices: Device[],
  showHidden: boolean,
): Device[] {
  if (showHidden) {
    return devices;
  }
  return devices.filter((device) => !device.hidden);
}

export function visibleRecents(
  recents: RecentLaunch[],
  devices: Device[],
  showHidden: boolean,
): RecentLaunch[] {
  if (showHidden) {
    return recents;
  }
  const hiddenIds = new Set(
    devices.filter((device) => device.hidden).map((device) => device.id),
  );
  return recents.filter(
    (recent) => !recent.device_id || !hiddenIds.has(recent.device_id),
  );
}

export function countOnline(devices: Device[]): {
  online: number;
  total: number;
} {
  const visible = devices.filter((device) => !device.hidden);
  return {
    online: visible.filter((device) => device.online_status === "online")
      .length,
    total: visible.length,
  };
}

export function sourceCount(
  devices: Device[],
  providers: ProviderStatus[],
  source: DeviceSource,
): number {
  const provider = providers.find((item) => item.source === source);
  if (provider) {
    return provider.device_count;
  }
  return devices.filter(
    (device) => !device.hidden && deviceHasSource(device, source),
  ).length;
}

export function providerForSource(
  providers: ProviderStatus[],
  source: DeviceSource,
): ProviderStatus | undefined {
  return providers.find((item) => item.source === source);
}

function matchesView(device: Device, view: SidebarView): boolean {
  if (view.kind === "all" || view.kind === "settings") {
    return true;
  }
  if (view.kind === "pinned") {
    return device.pinned;
  }
  if (view.kind === "recents") {
    return true;
  }
  if (view.kind === "source") {
    return deviceHasSource(device, view.source);
  }
  if (view.kind === "tag") {
    return device.tags.includes(view.tag);
  }
  return true;
}

const ONLINE_ORDER: Record<Device["online_status"], number> = {
  online: 0,
  unknown: 1,
  offline: 2,
};

export function filterAndSortDevices(
  devices: Device[],
  view: SidebarView,
  query: string,
  recents: RecentLaunch[],
  sort: SortMode,
  showHidden: boolean,
): Device[] {
  const needle = query.trim();
  const recency = recentLaunchMap(recents);
  const filtered = visibleDevices(devices, showHidden).filter((device) => {
    if (!matchesView(device, view)) {
      return false;
    }
    if (!needle) {
      return true;
    }
    return matchQuality(device, needle) !== null;
  });

  filtered.sort((left, right) => {
    if (sort === "name") {
      return deviceTitle(left).localeCompare(deviceTitle(right));
    }
    if (sort === "online") {
      const byStatus =
        ONLINE_ORDER[left.online_status] - ONLINE_ORDER[right.online_status];
      if (byStatus !== 0) {
        return byStatus;
      }
      return deviceTitle(left).localeCompare(deviceTitle(right));
    }
    if (left.pinned !== right.pinned) {
      return left.pinned ? -1 : 1;
    }
    if (needle) {
      const leftQuality = matchQuality(left, needle);
      const rightQuality = matchQuality(right, needle);
      if (leftQuality && rightQuality && leftQuality !== rightQuality) {
        const order = {
          exact: 1,
          prefix: 2,
          substring: 3,
          fuzzy: 4,
        } as const;
        return order[leftQuality] - order[rightQuality];
      }
    }
    const leftRecent = recency.get(left.id) ?? 0;
    const rightRecent = recency.get(right.id) ?? 0;
    if (leftRecent !== rightRecent) {
      return rightRecent - leftRecent;
    }
    return deviceTitle(left).localeCompare(deviceTitle(right));
  });

  return filtered;
}

function parseIpv4Octets(
  address: string,
): [number, number, number, number] | null {
  const parts = address.split(".");
  if (parts.length !== 4) {
    return null;
  }
  const octets: number[] = [];
  for (const part of parts) {
    if (!/^(0|[1-9]\d{0,2})$/.test(part)) {
      return null;
    }
    const value = Number(part);
    if (value > 255) {
      return null;
    }
    octets.push(value);
  }
  return [octets[0], octets[1], octets[2], octets[3]];
}

function isTailscaleCgnatIpv4(address: string): boolean {
  const octets = parseIpv4Octets(address);
  if (!octets) {
    return false;
  }
  return octets[0] === 100 && octets[1] >= 64 && octets[1] <= 127;
}

function pushSearchValue(values: string[], value: string | null | undefined) {
  const trimmed = value?.trim();
  if (!trimmed || values.includes(trimmed)) {
    return;
  }
  values.push(trimmed);
}

function payloadField(
  payload: Record<string, unknown>,
  key: string,
): string | null {
  const value = payload[key];
  return typeof value === "string" && value.trim() ? value.trim() : null;
}

function parseRecentPayload(
  payloadJson: string,
): Record<string, unknown> | null {
  try {
    const parsed = JSON.parse(payloadJson) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return null;
    }
    return parsed as Record<string, unknown>;
  } catch {
    return null;
  }
}

function recentTargetDestination(recent: RecentLaunch): string | null {
  const key = recent.target_key.trim();
  if (!key) {
    return null;
  }
  const prefix = `${recent.protocol}:`;
  if (key.startsWith(prefix)) {
    const destination = key.slice(prefix.length).trim();
    return destination || null;
  }
  const splitAt = key.indexOf(":");
  if (splitAt >= 0) {
    const destination = key.slice(splitAt + 1).trim();
    return destination || null;
  }
  return key;
}

export function recordedRecentHosts(recent: RecentLaunch): string[] {
  const hosts: string[] = [];
  const payload = parseRecentPayload(recent.payload_json);
  if (payload) {
    pushSearchValue(hosts, payloadField(payload, "host"));
    pushSearchValue(hosts, payloadField(payload, "query"));
    pushSearchValue(hosts, payloadField(payload, "ssh_alias"));
    pushSearchValue(hosts, payloadField(payload, "alias"));
    pushSearchValue(hosts, payloadField(payload, "rustdesk_id"));
    pushSearchValue(hosts, payloadField(payload, "anydesk_id"));
    pushSearchValue(hosts, payloadField(payload, "custom_url"));
    pushSearchValue(hosts, payloadField(payload, "rdp_file"));
    pushSearchValue(hosts, payloadField(payload, "rdp_file_path"));
  }
  pushSearchValue(hosts, recentTargetDestination(recent));
  return hosts;
}

export function recentMatchesQuery(
  recent: RecentLaunch,
  query: string,
): boolean {
  const needle = query.trim().toLowerCase();
  if (!needle) {
    return true;
  }
  const fields = [
    recent.label,
    recent.protocol,
    protocolLabel(recent.protocol),
    ...recordedRecentHosts(recent),
  ];
  return fields.some((field) => field.trim().toLowerCase().includes(needle));
}

export function filterRecents(
  recents: RecentLaunch[],
  query: string,
): RecentLaunch[] {
  if (!query.trim()) {
    return recents;
  }
  return recents.filter((recent) => recentMatchesQuery(recent, query));
}

export function addressKind(address: string): "Tailscale" | "LAN" {
  const trimmed = address.trim();
  if (isTailscaleCgnatIpv4(trimmed)) {
    return "Tailscale";
  }
  if (trimmed.toLowerCase().startsWith("fd7a:115c:a1e0:")) {
    return "Tailscale";
  }
  return "LAN";
}

export function parseNavigateSection(section: string): {
  view: SidebarView;
  deviceId: string | null;
  openAdd: boolean;
} {
  const value = section.trim();
  if (value === "settings") {
    return { view: { kind: "settings" }, deviceId: null, openAdd: false };
  }
  if (value === "add") {
    return { view: { kind: "all" }, deviceId: null, openAdd: true };
  }
  if (value.startsWith("device:")) {
    const deviceId = value.slice("device:".length).trim();
    return {
      view: { kind: "all" },
      deviceId: deviceId || null,
      openAdd: false,
    };
  }
  return { view: { kind: "all" }, deviceId: null, openAdd: false };
}
