import type {
  AppSettings,
  AppSnapshot,
  DetectedClient,
  Device,
  DeviceSource,
  ImportMode,
  LaunchPlan,
  PingResponse,
  PortProbeResult,
  Protocol,
  RecentLaunch,
  UpdateCheckResult,
} from "./types";
import { dispatchMockAppEvent } from "./events";
import {
  queryIsDirectAddressOrUrl,
  queryMatchesHiddenDeviceName,
} from "./search";

export type { PingResponse } from "./types";

export const MOCK_PING: PingResponse = {
  appVersion: "0.1.0",
  coreVersion: "0.1.0",
};

export const DEFAULT_SETTINGS: AppSettings = {
  preferred_apps: {
    rdp: null,
    ssh: null,
    vnc: null,
    rustdesk: null,
    anydesk: null,
    url: null,
  },
  global_hotkey: "Alt+Space",
  rustdesk_uri_style: "connection_new",
  tailscale_cli_enabled: true,
  tailscale_api_enabled: false,
  tailscale_tailnet: null,
  show_mobile_peers: false,
  mdns_enabled: true,
  online_status_enabled: true,
  port_probing_enabled: false,
  ssh_config_enabled: true,
  rdp_folders: [],
  rdp_folders_recursive: false,
  preferred_route: "auto",
  theme: "system",
  launch_at_login: false,
  minimize_to_tray: true,
  auto_update_enabled: true,
};

function endpoint(
  deviceId: string,
  protocol: Protocol,
  host: string,
  port: number | null,
  source: Device["endpoints"][number]["source"] = "manual",
  sourceKey: string | null = null,
): Device["endpoints"][number] {
  return {
    id: `${deviceId}-${protocol}`,
    device_id: deviceId,
    protocol,
    host,
    port,
    username: protocol === "ssh" ? "demo" : null,
    rdp_file_path: null,
    rustdesk_id: null,
    anydesk_id: null,
    custom_url: null,
    ssh_alias: null,
    source,
    source_key: sourceKey,
    is_primary: true,
  };
}

function device(
  id: string,
  name: string,
  os: Device["os_hint"],
  protocol: Protocol,
  host: string,
  pinned: boolean,
  status: Device["online_status"],
  source: Device["endpoints"][number]["source"] = "manual",
  sourceKey: string | null = null,
  tags: string[] = ["lab"],
): Device {
  const port = protocol === "rdp" ? 3389 : protocol === "vnc" ? 5900 : 22;
  return {
    id,
    nickname: name,
    display_name: name,
    os_hint: os,
    default_protocol: protocol,
    pinned,
    hidden: false,
    mac_address: null,
    wol_broadcast: null,
    notes: null,
    endpoints: [endpoint(id, protocol, host, port, source, sourceKey)],
    tags,
    online_status: status,
    ip_addresses: [host],
    created_at: 1,
    updated_at: 1,
    saved: true,
  };
}

const MOCK_DEVICES: Device[] = [
  device(
    "dev-workstation",
    "workstation",
    "windows",
    "rdp",
    "100.64.0.10",
    true,
    "online",
  ),
  device(
    "dev-mac-studio",
    "mac-studio",
    "macos",
    "vnc",
    "192.0.2.25",
    true,
    "online",
    "manual",
    null,
    ["lab", "gpu"],
  ),
  device(
    "dev-homelab-vm",
    "homelab-vm",
    "linux",
    "ssh",
    "192.0.2.40",
    false,
    "unknown",
  ),
];

MOCK_DEVICES[0]?.endpoints.push(
  endpoint(
    "dev-workstation",
    "rdp",
    "100.64.0.10",
    3389,
    "tailscale",
    "node-workstation",
  ),
);
if (MOCK_DEVICES[0]?.endpoints[1]) {
  MOCK_DEVICES[0].endpoints[1].id = "dev-workstation-tailscale";
  MOCK_DEVICES[0].endpoints[1].is_primary = false;
}

type MockStore = {
  devices: Device[];
  recents: RecentLaunch[];
  settings: AppSettings;
  tokenSet: boolean;
  hotkeyError: string | null;
  updateCheck: UpdateCheckResult;
};

const MOCK_UPDATE_UP_TO_DATE: UpdateCheckResult = {
  status: "up_to_date",
  current_version: "0.1.0",
  available_version: null,
  notes: null,
  message: "Farhop 0.1.0 is up to date.",
};

function createMockStore(): MockStore {
  return {
    devices: MOCK_DEVICES.map((item) => ({
      ...item,
      endpoints: item.endpoints.map((entry) => ({ ...entry })),
      tags: [...item.tags],
      ip_addresses: [...item.ip_addresses],
    })),
    recents: [
      {
        id: "recent-1",
        device_id: "dev-workstation",
        label: "workstation",
        protocol: "rdp",
        target_key: "rdp:100.64.0.10",
        payload_json: "{}",
        launched_at: 2,
      },
    ],
    settings: {
      ...DEFAULT_SETTINGS,
      preferred_apps: { ...DEFAULT_SETTINGS.preferred_apps },
    },
    tokenSet: false,
    hotkeyError: null,
    updateCheck: { ...MOCK_UPDATE_UP_TO_DATE },
  };
}

let mockStore = createMockStore();

export function resetMockBackend(): void {
  mockStore = createMockStore();
}

const MOCK_API_ONLY_DEVICE_ID = "dev-lab-jump";

function mockApiOnlyDevice(): Device {
  return device(
    MOCK_API_ONLY_DEVICE_ID,
    "lab-jump",
    "linux",
    "ssh",
    "192.0.2.10",
    false,
    "online",
    "tailscale",
    "nLabJump01CNTRL",
  );
}

function cloneMockDevices(): Device[] {
  return mockStore.devices.map((item) => ({
    ...item,
    endpoints: item.endpoints.map((entry) => ({ ...entry })),
    tags: [...item.tags],
    ip_addresses: [...item.ip_addresses],
  }));
}

function syncMockTailscaleApiInventory(): boolean {
  const shouldShow =
    mockStore.settings.tailscale_api_enabled && mockStore.tokenSet;
  const hasApiOnly = mockStore.devices.some(
    (item) => item.id === MOCK_API_ONLY_DEVICE_ID,
  );
  if (shouldShow && !hasApiOnly) {
    mockStore.devices = [...mockStore.devices, mockApiOnlyDevice()];
    return true;
  }
  if (!shouldShow && hasApiOnly) {
    mockStore.devices = mockStore.devices.filter(
      (item) => item.id !== MOCK_API_ONLY_DEVICE_ID,
    );
    return true;
  }
  return false;
}

function emitMockInventoryIfChanged(changed: boolean): void {
  if (!changed) {
    return;
  }
  dispatchMockAppEvent("farhop://devices-updated", cloneMockDevices());
}

export function seedMockDevice(deviceRecord: Device): void {
  const next: Device = {
    ...deviceRecord,
    endpoints: deviceRecord.endpoints.map((entry) => ({ ...entry })),
    tags: [...deviceRecord.tags],
    ip_addresses: [...deviceRecord.ip_addresses],
  };
  const index = mockStore.devices.findIndex((item) => item.id === next.id);
  if (index >= 0) {
    mockStore.devices[index] = next;
  } else {
    mockStore.devices.push(next);
  }
}

export function setMockHotkeyError(error: string | null): void {
  mockStore.hotkeyError = error;
}

export function setMockUpdateCheckResult(result: UpdateCheckResult): void {
  mockStore.updateCheck = result;
}

function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

async function invokeCommand<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

function findDevice(deviceId: string): Device {
  const found = mockStore.devices.find((item) => item.id === deviceId);
  if (!found) {
    throw new Error(`Device '${deviceId}' was not found.`);
  }
  return found;
}

function recordRecent(
  device: Device,
  protocol: Protocol,
  hostOverride?: string | null,
): void {
  const host = hostOverride?.trim() || device.ip_addresses[0] || device.id;
  mockStore.recents = [
    {
      id: `recent-${Date.now()}`,
      device_id: device.id,
      label: device.display_name,
      protocol,
      target_key: `${protocol}:${host}`,
      payload_json: JSON.stringify({ host, query: host }),
      launched_at: Date.now(),
    },
    ...mockStore.recents,
  ].slice(0, 50);
}

function mockLaunchPlan(device: Device, protocol: Protocol): LaunchPlan {
  const host = device.ip_addresses[0] ?? "192.0.2.10";
  if (protocol === "ssh") {
    return {
      kind: "command",
      program: "ssh",
      args: [host],
      generated_rdp_file: null,
    };
  }
  if (protocol === "rdp") {
    return {
      kind: "command",
      program: "mstsc.exe",
      args: [`${device.display_name}.rdp`],
      generated_rdp_file: `${device.display_name}.rdp`,
    };
  }
  return {
    kind: "open_uri",
    uri: `${protocol}://${host}`,
    app: null,
  };
}

export async function ping(): Promise<PingResponse> {
  if (!isTauriRuntime()) {
    return MOCK_PING;
  }
  return invokeCommand<PingResponse>("ping");
}

export async function getSnapshot(): Promise<AppSnapshot> {
  if (!isTauriRuntime()) {
    return {
      devices: mockStore.devices,
      recents: mockStore.recents,
      providers: [
        {
          source: "tailscale",
          available: true,
          enabled: true,
          device_count: 1,
          message: null,
          last_refreshed_at: 1,
        },
        {
          source: "mdns",
          available: true,
          enabled: true,
          device_count: 1,
          message: null,
          last_refreshed_at: 1,
        },
      ],
      settings: mockStore.settings,
      hotkeyError: mockStore.hotkeyError,
      hasTailscaleApiToken: mockStore.tokenSet,
    };
  }
  return invokeCommand<AppSnapshot>("get_snapshot");
}

export async function listDevices(): Promise<Device[]> {
  if (!isTauriRuntime()) {
    return mockStore.devices;
  }
  return invokeCommand<Device[]>("list_devices");
}

export async function upsertDevice(deviceRecord: Device): Promise<void> {
  if (!isTauriRuntime()) {
    const index = mockStore.devices.findIndex(
      (item) => item.id === deviceRecord.id,
    );
    const savedRecord = { ...deviceRecord, saved: true };
    if (index >= 0) {
      mockStore.devices[index] = savedRecord;
    } else {
      mockStore.devices.push(savedRecord);
    }
    return;
  }
  await invokeCommand("upsert_device", { device: deviceRecord });
}

export async function deleteDevice(deviceId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    const before = mockStore.devices.length;
    mockStore.devices = mockStore.devices.filter(
      (item) => item.id !== deviceId,
    );
    return mockStore.devices.length !== before;
  }
  return invokeCommand<boolean>("delete_device", { deviceId });
}

export async function setDevicePinned(
  deviceId: string,
  pinned: boolean,
): Promise<boolean> {
  if (!isTauriRuntime()) {
    const device = findDevice(deviceId);
    device.pinned = pinned;
    device.saved = true;
    return true;
  }
  return invokeCommand<boolean>("set_device_pinned", { deviceId, pinned });
}

export async function setDeviceHidden(
  deviceId: string,
  hidden: boolean,
): Promise<boolean> {
  if (!isTauriRuntime()) {
    const device = findDevice(deviceId);
    device.hidden = hidden;
    device.saved = true;
    return true;
  }
  return invokeCommand<boolean>("set_device_hidden", { deviceId, hidden });
}

export type GeneratedRdpLaunchFields = {
  host: string | null;
  port: number | null;
  username: string | null;
};

export async function readGeneratedRdpFields(
  path: string,
): Promise<GeneratedRdpLaunchFields | null> {
  const trimmed = path.trim();
  if (!trimmed) {
    return null;
  }
  if (!isTauriRuntime()) {
    return null;
  }
  return invokeCommand<GeneratedRdpLaunchFields | null>(
    "read_generated_rdp_fields",
    { path: trimmed },
  );
}

export async function listRecents(): Promise<RecentLaunch[]> {
  if (!isTauriRuntime()) {
    return mockStore.recents;
  }
  return invokeCommand<RecentLaunch[]>("list_recents");
}

export async function removeRecent(recentId: string): Promise<boolean> {
  if (!isTauriRuntime()) {
    const before = mockStore.recents.length;
    mockStore.recents = mockStore.recents.filter(
      (item) => item.id !== recentId,
    );
    return mockStore.recents.length !== before;
  }
  return invokeCommand<boolean>("remove_recent", { recentId });
}

export async function clearRecents(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.recents = [];
    return;
  }
  await invokeCommand("clear_recents");
}

export async function launchDevice(
  deviceId: string,
  protocolOverride?: Protocol | null,
  hostOverride?: string | null,
): Promise<LaunchPlan> {
  if (!isTauriRuntime()) {
    const found = findDevice(deviceId);
    const protocol = protocolOverride ?? found.default_protocol;
    recordRecent(found, protocol, hostOverride);
    const plan = mockLaunchPlan(found, protocol);
    if (hostOverride && plan.kind === "command") {
      plan.args = [hostOverride];
    }
    return plan;
  }
  return invokeCommand<LaunchPlan>("launch_device", {
    deviceId,
    protocolOverride: protocolOverride ?? null,
    hostOverride: hostOverride ?? null,
  });
}

function recentDestination(recent: RecentLaunch): string {
  const prefix = `${recent.protocol}:`;
  if (recent.target_key.startsWith(prefix)) {
    return recent.target_key.slice(prefix.length);
  }
  return recent.target_key;
}

function recentDirectQuery(recent: RecentLaunch): string {
  try {
    const payload = JSON.parse(recent.payload_json) as {
      query?: string;
      host?: string;
      port?: number;
      username?: string;
    };
    if (payload.query?.trim()) {
      return payload.query.trim();
    }
    if (payload.host?.trim()) {
      const host = payload.host.trim();
      const withPort = payload.port ? `${host}:${payload.port}` : host;
      return payload.username?.trim()
        ? `${payload.username.trim()}@${withPort}`
        : withPort;
    }
  } catch {
    // Fall through to the recorded target key or label.
  }
  return recentDestination(recent) || recent.label;
}

export async function launchRecent(recentId: string): Promise<LaunchPlan> {
  if (!isTauriRuntime()) {
    const recent = mockStore.recents.find((item) => item.id === recentId);
    if (!recent) {
      throw new Error(`Recent launch '${recentId}' was not found.`);
    }
    if (recent.device_id) {
      const destination = recentDestination(recent);
      const device = mockStore.devices.find(
        (item) => item.id === recent.device_id,
      );
      const hostOverride =
        device &&
        (device.ip_addresses.includes(destination) ||
          device.endpoints.some((endpoint) => endpoint.host === destination))
          ? destination
          : null;
      return launchDevice(recent.device_id, recent.protocol, hostOverride);
    }
    return launchDirectQuery(recentDirectQuery(recent), recent.protocol);
  }
  return invokeCommand<LaunchPlan>("launch_recent", { recentId });
}

export async function launchDirectQuery(
  query: string,
  protocolOverride?: Protocol | null,
): Promise<LaunchPlan> {
  if (!isTauriRuntime()) {
    const needle = query.trim().toLowerCase();
    const found = mockStore.devices.find(
      (item) =>
        !item.hidden &&
        (item.id.toLowerCase() === needle ||
          item.nickname?.toLowerCase() === needle ||
          item.display_name.toLowerCase() === needle ||
          item.endpoints.some(
            (endpoint) => endpoint.ssh_alias?.trim().toLowerCase() === needle,
          )),
    );
    if (found) {
      return launchDevice(found.id, protocolOverride ?? null, null);
    }
    if (
      queryMatchesHiddenDeviceName(mockStore.devices, query) &&
      !queryIsDirectAddressOrUrl(query)
    ) {
      throw new Error("That query is not a known device or connection target.");
    }
    const protocol = protocolOverride ?? "ssh";
    mockStore.recents = [
      {
        id: `recent-${Date.now()}`,
        device_id: null,
        label: query,
        protocol,
        target_key: `${protocol}:${query}`,
        payload_json: JSON.stringify({ query, host: query }),
        launched_at: Date.now(),
      },
      ...mockStore.recents,
    ].slice(0, 50);
    return {
      kind: "command",
      program: protocol,
      args: [query],
      generated_rdp_file: null,
    };
  }
  return invokeCommand<LaunchPlan>("launch_direct_query", {
    query,
    protocolOverride: protocolOverride ?? null,
  });
}

export async function copySshCommand(
  deviceId: string,
  hostOverride?: string | null,
): Promise<string | null> {
  if (!isTauriRuntime()) {
    const found = findDevice(deviceId);
    const ssh = found.endpoints.find((item) => item.protocol === "ssh");
    const selected = hostOverride?.trim() || null;
    if (!ssh?.host && !ssh?.ssh_alias) {
      return null;
    }
    const host = selected || ssh?.ssh_alias?.trim() || ssh?.host;
    if (!host) {
      return null;
    }
    return ssh?.username ? `ssh ${ssh.username}@${host}` : `ssh ${host}`;
  }
  return invokeCommand<string | null>("copy_ssh_command", {
    deviceId,
    hostOverride: hostOverride ?? null,
  });
}

export async function sendWol(deviceId: string): Promise<void> {
  if (!isTauriRuntime()) {
    findDevice(deviceId);
    return;
  }
  await invokeCommand("send_wol", { deviceId });
}

export async function waitUntilDeviceReachable(
  deviceId: string,
  hostOverride?: string | null,
  timeoutMs?: number,
  pollIntervalMs?: number,
): Promise<boolean> {
  if (!isTauriRuntime()) {
    const found = findDevice(deviceId);
    return found.online_status === "online";
  }
  return invokeCommand<boolean>("wait_until_device_reachable", {
    deviceId,
    hostOverride: hostOverride ?? null,
    timeoutMs: timeoutMs ?? null,
    pollIntervalMs: pollIntervalMs ?? null,
  });
}

export async function probeDevicePorts(
  deviceId: string,
  hostOverride?: string | null,
): Promise<PortProbeResult[]> {
  if (!isTauriRuntime()) {
    if (!mockStore.settings.port_probing_enabled) {
      throw new Error(
        "Port probing is off. Turn on Opt-in LAN Port Probing in Settings to detect ports.",
      );
    }
    const found = findDevice(deviceId);
    return [
      {
        port: found.endpoints[0]?.port ?? 22,
        protocol: found.default_protocol,
      },
    ];
  }
  return invokeCommand<PortProbeResult[]>("probe_device_ports", {
    deviceId,
    hostOverride: hostOverride ?? null,
  });
}

export async function splitMergedDevice(
  deviceId: string,
  source: DeviceSource,
  sourceKey: string,
): Promise<void> {
  if (!isTauriRuntime()) {
    findDevice(deviceId);
    if (!sourceKey.trim()) {
      throw new Error("That source is not merged into this device.");
    }
    return;
  }
  await invokeCommand("split_merged_device", { deviceId, source, sourceKey });
}

export async function refreshDiscovery(): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invokeCommand("refresh_discovery");
}

export async function getSettings(): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    return mockStore.settings;
  }
  return invokeCommand<AppSettings>("get_settings");
}

export async function saveSettings(
  settings: AppSettings,
): Promise<AppSettings> {
  if (!isTauriRuntime()) {
    mockStore.settings = settings;
    emitMockInventoryIfChanged(syncMockTailscaleApiInventory());
    return settings;
  }
  return invokeCommand<AppSettings>("save_settings", { settings });
}

export async function setTailscaleApiToken(token: string): Promise<void> {
  if (!isTauriRuntime()) {
    if (!token.trim()) {
      throw new Error("Tailscale API token cannot be empty.");
    }
    mockStore.tokenSet = true;
    emitMockInventoryIfChanged(syncMockTailscaleApiInventory());
    return;
  }
  await invokeCommand("set_tailscale_api_token", { token });
}

export async function clearTailscaleApiToken(): Promise<void> {
  if (!isTauriRuntime()) {
    mockStore.tokenSet = false;
    emitMockInventoryIfChanged(syncMockTailscaleApiInventory());
    return;
  }
  await invokeCommand("clear_tailscale_api_token");
}

export async function hasTailscaleApiToken(): Promise<boolean> {
  if (!isTauriRuntime()) {
    return mockStore.tokenSet;
  }
  return invokeCommand<boolean>("has_tailscale_api_token");
}

export async function detectInstalledClients(): Promise<DetectedClient[]> {
  if (!isTauriRuntime()) {
    return [
      {
        protocol: "rdp",
        name: "Remote Desktop Connection",
        path: "mstsc.exe",
        installed: true,
      },
      {
        protocol: "ssh",
        name: "Windows Terminal",
        path: "wt.exe",
        installed: true,
      },
      {
        protocol: "vnc",
        name: "Screen Sharing",
        path: null,
        installed: false,
      },
    ];
  }
  return invokeCommand<DetectedClient[]>("detect_installed_clients");
}

export async function exportBackupJson(): Promise<string> {
  if (!isTauriRuntime()) {
    return JSON.stringify(
      {
        version: 1,
        exported_at: 1,
        devices: mockStore.devices,
        settings: mockStore.settings,
      },
      null,
      2,
    );
  }
  return invokeCommand<string>("export_backup_json");
}

export async function importBackupJson(
  json: string,
  mode: ImportMode,
): Promise<void> {
  if (!isTauriRuntime()) {
    const payload = JSON.parse(json) as {
      devices?: Device[];
      settings?: AppSettings;
    };
    if (mode === "replace") {
      mockStore.devices = payload.devices ?? [];
    } else if (payload.devices) {
      for (const item of payload.devices) {
        await upsertDevice(item);
      }
    }
    if (payload.settings) {
      mockStore.settings = payload.settings;
    }
    return;
  }
  await invokeCommand("import_backup_json", { json, mode });
}

export async function hideQuickSwitcher(): Promise<void> {
  if (!isTauriRuntime()) {
    if (typeof document !== "undefined") {
      document.documentElement.dataset.quickSwitcherHidden = "true";
    }
    return;
  }
  await invokeCommand("hide_quick_switcher");
}

export async function showMainWindow(section?: string | null): Promise<void> {
  if (!isTauriRuntime()) {
    return;
  }
  await invokeCommand("show_main_window", { section: section ?? null });
}

export async function checkForUpdates(
  manual = true,
): Promise<UpdateCheckResult> {
  if (!isTauriRuntime()) {
    if (!manual && !mockStore.settings.auto_update_enabled) {
      return {
        status: "disabled",
        current_version: "0.1.0",
        available_version: null,
        notes: null,
        message: "Automatic update checks are disabled.",
      };
    }
    return mockStore.updateCheck;
  }
  return invokeCommand<UpdateCheckResult>("check_for_updates", { manual });
}

export async function installUpdate(): Promise<UpdateCheckResult> {
  if (!isTauriRuntime()) {
    if (mockStore.updateCheck.status !== "available") {
      return mockStore.updateCheck;
    }
    return {
      ...mockStore.updateCheck,
      message: `Farhop ${mockStore.updateCheck.available_version ?? "update"} was installed. Restart Farhop to finish updating.`,
    };
  }
  return invokeCommand<UpdateCheckResult>("install_update");
}
