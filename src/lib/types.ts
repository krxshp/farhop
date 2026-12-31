export type Protocol = "rdp" | "ssh" | "vnc" | "rustdesk" | "anydesk" | "url";

export type RustDeskUriStyle = "connection_new" | "direct";

export type OsHint = "windows" | "macos" | "linux" | "other";

export type DeviceSource =
  "manual" | "tailscale" | "mdns" | "ssh_config" | "rdp_file";

export type NetworkRoutePreference = "tailscale" | "lan" | "auto";

export type OnlineStatus = "online" | "offline" | "unknown";

export type ImportMode = "merge" | "replace";

export type DeviceEndpoint = {
  id: string;
  device_id: string;
  protocol: Protocol;
  host: string | null;
  port: number | null;
  username: string | null;
  rdp_file_path: string | null;
  rustdesk_id: string | null;
  anydesk_id: string | null;
  custom_url: string | null;
  ssh_alias: string | null;
  source: DeviceSource;
  source_key: string | null;
  is_primary: boolean;
};

export type Device = {
  id: string;
  nickname: string | null;
  display_name: string;
  os_hint: OsHint | null;
  default_protocol: Protocol;
  pinned: boolean;
  hidden: boolean;
  mac_address: string | null;
  wol_broadcast: string | null;
  notes: string | null;
  endpoints: DeviceEndpoint[];
  tags: string[];
  online_status: OnlineStatus;
  ip_addresses: string[];
  created_at: number;
  updated_at: number;
  saved?: boolean;
};

export type RecentLaunch = {
  id: string;
  device_id: string | null;
  label: string;
  protocol: Protocol;
  target_key: string;
  payload_json: string;
  launched_at: number;
};

export type DiscoveryRecord = {
  source: DeviceSource;
  source_key: string;
  hostname: string | null;
  dns_name: string | null;
  ip_addresses: string[];
  os_hint: OsHint | null;
  online: boolean;
  last_seen_at: number | null;
  services: string[];
  ports: number[];
  tags: string[];
  username: string | null;
};

export type ProviderStatus = {
  source: DeviceSource;
  available: boolean;
  enabled: boolean;
  device_count: number;
  message: string | null;
  last_refreshed_at: number | null;
};

export type PreferredApps = {
  rdp: string | null;
  ssh: string | null;
  vnc: string | null;
  rustdesk: string | null;
  anydesk: string | null;
  url: string | null;
};

export type AppSettings = {
  preferred_apps: PreferredApps;
  global_hotkey: string;
  rustdesk_uri_style: RustDeskUriStyle;
  tailscale_cli_enabled: boolean;
  tailscale_api_enabled: boolean;
  tailscale_tailnet: string | null;
  show_mobile_peers: boolean;
  mdns_enabled: boolean;
  online_status_enabled: boolean;
  port_probing_enabled: boolean;
  ssh_config_enabled: boolean;
  rdp_folders: string[];
  rdp_folders_recursive: boolean;
  preferred_route: NetworkRoutePreference;
  theme: string;
  launch_at_login: boolean;
  minimize_to_tray: boolean;
  auto_update_enabled: boolean;
};

export type PingResponse = {
  appVersion: string;
  coreVersion: string;
};

export type AppSnapshot = {
  devices: Device[];
  recents: RecentLaunch[];
  providers: ProviderStatus[];
  settings: AppSettings;
  hotkeyError: string | null;
  hasTailscaleApiToken: boolean;
};

export type DetectedClient = {
  protocol: string;
  name: string;
  path: string | null;
  installed: boolean;
};

export type PortProbeResult = {
  port: number;
  protocol: Protocol;
};

export type LaunchPlan =
  | {
      kind: "command";
      program: string;
      args: string[];
      generated_rdp_file: string | null;
    }
  | {
      kind: "open_uri";
      uri: string;
      app: string | null;
    }
  | {
      kind: "open_file";
      path: string;
      app: string | null;
    };

export type AppEventMap = {
  "farhop://devices-updated": Device[];
  "farhop://status-updated": ProviderStatus[];
  "farhop://navigate": string;
  "farhop://quick-switcher-opened": null;
};

export type UpdateCheckStatus =
  "up_to_date" | "available" | "disabled" | "unconfigured" | "error";

export type UpdateCheckResult = {
  status: UpdateCheckStatus;
  current_version: string;
  available_version: string | null;
  notes: string | null;
  message: string;
};
