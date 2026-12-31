import type {
  Device,
  DeviceEndpoint,
  DeviceSource,
  OsHint,
  Protocol,
  RecentLaunch,
} from "./types";

const PROTOCOLS: Protocol[] = [
  "rdp",
  "ssh",
  "vnc",
  "rustdesk",
  "anydesk",
  "url",
];

const OS_HINTS: OsHint[] = ["windows", "macos", "linux", "other"];

const DEVICE_SOURCES: DeviceSource[] = [
  "manual",
  "tailscale",
  "mdns",
  "ssh_config",
  "rdp_file",
];

const BLOCKED_SCHEMES = ["javascript:", "data:", "vbscript:", "file:"];

const SECRET_QUERY_KEYS = [
  "password",
  "passwd",
  "pass",
  "token",
  "apikey",
  "api_key",
  "api-key",
  "secret",
];

export type ValidationResult<T> =
  { ok: true; value: T } | { ok: false; error: string };

export type EndpointDraft = {
  id: string;
  protocol: Protocol;
  host: string;
  port: string;
  username: string;
  rdp_file_path: string;
  rustdesk_id: string;
  anydesk_id: string;
  custom_url: string;
  ssh_alias: string;
  source: DeviceSource;
  source_key: string | null;
  is_primary: boolean;
};

export type DeviceFormDraft = {
  id: string;
  display_name: string;
  nickname: string;
  os_hint: OsHint | "";
  default_protocol: Protocol;
  pinned: boolean;
  hidden: boolean;
  mac_address: string;
  wol_broadcast: string;
  notes: string;
  tags: string[];
  endpoints: EndpointDraft[];
  online_status: Device["online_status"];
  ip_addresses: string[];
  created_at: number;
  updated_at: number;
};

export type DeviceFormErrors = {
  display_name?: string;
  nickname?: string;
  mac_address?: string;
  wol_broadcast?: string;
  tags?: string;
  endpoints?: string;
  endpointErrors: Record<string, Partial<Record<keyof EndpointDraft, string>>>;
};

function ok<T>(value: T): ValidationResult<T> {
  return { ok: true, value };
}

function fail<T>(error: string): ValidationResult<T> {
  return { ok: false, error };
}

export function protocolLabel(protocol: Protocol): string {
  switch (protocol) {
    case "rdp":
      return "RDP";
    case "ssh":
      return "SSH";
    case "vnc":
      return "VNC";
    case "rustdesk":
      return "RustDesk";
    case "anydesk":
      return "AnyDesk";
    case "url":
      return "URL";
  }
}

export function defaultPortForProtocol(protocol: Protocol): number | null {
  if (protocol === "rdp") {
    return 3389;
  }
  if (protocol === "ssh") {
    return 22;
  }
  if (protocol === "vnc") {
    return 5900;
  }
  return null;
}

export function hasControlChar(value: string): boolean {
  for (const char of value) {
    const code = char.charCodeAt(0);
    if (code < 0x20 || code === 0x7f) {
      return true;
    }
  }
  return false;
}

function collapseWhitespace(value: string): string {
  return value.trim().split(/\s+/).filter(Boolean).join(" ");
}

function isNicknameChar(char: string): boolean {
  return /[A-Za-z0-9 ._:-]/.test(char);
}

function createId(): string {
  if (typeof crypto !== "undefined" && "randomUUID" in crypto) {
    return crypto.randomUUID();
  }
  return `id-${Date.now()}-${Math.random().toString(16).slice(2)}`;
}

function containsWhitespace(value: string): boolean {
  return /\s/.test(value);
}

function isAsciiDigit(value: string): boolean {
  return /^[0-9]+$/.test(value);
}

function isAsciiHex(value: string): boolean {
  return /^[0-9a-fA-F]+$/.test(value);
}

function isAsciiAlphanumeric(value: string): boolean {
  return /^[A-Za-z0-9]$/.test(value);
}

export function isValidIpv4(value: string): boolean {
  const parts = value.split(".");
  if (parts.length !== 4) {
    return false;
  }
  return parts.every((part) => {
    if (!part || part.length > 3 || !isAsciiDigit(part)) {
      return false;
    }
    const number = Number.parseInt(part, 10);
    return number <= 255;
  });
}

export function isValidIpv6(value: string): boolean {
  if (!value.includes(":") || value.includes(":::")) {
    return false;
  }
  if (![...value].every((char) => /[0-9a-fA-F:.]/.test(char))) {
    return false;
  }
  try {
    const parsed = new URL(`http://[${value}]/`);
    return Boolean(parsed.hostname);
  } catch {
    return false;
  }
}

function isHostnameLabel(label: string): boolean {
  if (!label || label.length > 63) {
    return false;
  }
  const first = label[0] ?? "";
  const last = label[label.length - 1] ?? "";
  if (!isAsciiAlphanumeric(first) || !isAsciiAlphanumeric(last)) {
    return false;
  }
  return [...label].every((char) => isAsciiAlphanumeric(char) || char === "-");
}

export function isValidHostname(value: string): boolean {
  if (!value || value.length > 253 || value.endsWith(".")) {
    return false;
  }
  const labels = value.split(".");
  if (labels.every((label) => label.length > 0 && isAsciiDigit(label))) {
    return isValidIpv4(value);
  }
  return labels.every((label) => isHostnameLabel(label));
}

export function normalizePort(value: string | number): number | null {
  if (typeof value === "number") {
    if (!Number.isInteger(value) || value < 1 || value > 65535) {
      return null;
    }
    return value;
  }
  const raw = value.trim();
  if (!raw || raw.length > 5 || !isAsciiDigit(raw)) {
    return null;
  }
  const parsed = Number.parseInt(raw, 10);
  if (parsed < 1 || parsed > 65535) {
    return null;
  }
  return parsed;
}

export function splitHostAndPort(
  value: string,
): { host: string; port: number | null } | null {
  const raw = value.trim();
  if (
    !raw ||
    containsWhitespace(raw) ||
    hasControlChar(raw) ||
    raw.startsWith("-")
  ) {
    return null;
  }

  if (raw.startsWith("[")) {
    const end = raw.indexOf("]");
    if (end <= 1) {
      return null;
    }
    const ipv6 = raw.slice(1, end);
    if (!isValidIpv6(ipv6)) {
      return null;
    }
    const rest = raw.slice(end + 1);
    if (!rest) {
      return { host: ipv6, port: null };
    }
    if (!rest.startsWith(":")) {
      return null;
    }
    const port = normalizePort(rest.slice(1));
    if (port === null) {
      return null;
    }
    return { host: ipv6, port };
  }

  const firstColon = raw.indexOf(":");
  const lastColon = raw.lastIndexOf(":");
  if (firstColon !== -1 && firstColon !== lastColon) {
    return isValidIpv6(raw) ? { host: raw, port: null } : null;
  }

  if (firstColon !== -1) {
    const host = raw.slice(0, firstColon);
    const port = normalizePort(raw.slice(firstColon + 1));
    if (port === null || (!isValidIpv4(host) && !isValidHostname(host))) {
      return null;
    }
    return { host, port };
  }

  if (isValidIpv4(raw) || isValidHostname(raw)) {
    return { host: raw, port: null };
  }
  return null;
}

export function isValidHost(value: string): boolean {
  return splitHostAndPort(value) !== null;
}

export function normalizeHost(value: string): string | null {
  const raw = value.trim();
  if (!raw || !isValidHost(raw)) {
    return null;
  }
  return raw;
}

function isSshAlias(value: string): boolean {
  if (!value || value.length > 253) {
    return false;
  }
  const isEdge = (char: string) => /[A-Za-z0-9_]/.test(char);
  const isMid = (char: string) => isEdge(char) || char === "." || char === "-";
  if (value.length === 1) {
    return isEdge(value);
  }
  return (
    isEdge(value[0] ?? "") &&
    isEdge(value[value.length - 1] ?? "") &&
    [...value.slice(1, -1)].every((char) => isMid(char))
  );
}

export function normalizeSshDestination(value: string): string | null {
  const raw = value.trim();
  if (
    !raw ||
    containsWhitespace(raw) ||
    hasControlChar(raw) ||
    raw.startsWith("-")
  ) {
    return null;
  }
  if (splitHostAndPort(raw)) {
    return raw;
  }
  if (isSshAlias(raw) && !raw.includes("..")) {
    return raw;
  }
  return null;
}

export function normalizeNickname(value: string): string | null {
  const nickname = collapseWhitespace(value).toLowerCase();
  if (!nickname || nickname.length > 40) {
    return null;
  }
  const first = nickname[0] ?? "";
  if (!/[a-z0-9]/.test(first)) {
    return null;
  }
  if (![...nickname].every((char) => isNicknameChar(char))) {
    return null;
  }
  return nickname;
}

export function validateNickname(
  value: string,
  existingNicknames: string[] = [],
  currentNickname?: string | null,
): ValidationResult<string | null> {
  const raw = value.trim();
  if (!raw) {
    return ok(null);
  }
  const nickname = normalizeNickname(raw);
  if (!nickname) {
    return fail(
      "Nickname must start with a letter or number, use only letters, numbers, spaces, dots, underscores, colons, or hyphens, and be at most 40 characters.",
    );
  }
  const current = currentNickname ? normalizeNickname(currentNickname) : null;
  const taken = existingNicknames
    .map((item) => normalizeNickname(item))
    .filter((item): item is string => Boolean(item));
  if (taken.includes(nickname) && nickname !== current) {
    return fail("That nickname is already in use.");
  }
  return ok(nickname);
}

export function validateDisplayName(value: string): ValidationResult<string> {
  const raw = value.trim();
  if (!raw) {
    return fail("Display name is required.");
  }
  if (hasControlChar(raw)) {
    return fail("Display name cannot contain control characters.");
  }
  return ok(raw);
}

export function normalizeUsername(value: string): string | null {
  const raw = value.trim();
  if (!raw || raw.length > 64 || hasControlChar(raw)) {
    return null;
  }
  return raw;
}

export function validateUsername(
  value: string,
): ValidationResult<string | null> {
  const raw = value.trim();
  if (!raw) {
    return ok(null);
  }
  const username = normalizeUsername(raw);
  if (!username) {
    return fail(
      "Username cannot contain control characters or exceed 64 characters.",
    );
  }
  return ok(username);
}

export function validatePort(
  value: string,
  required = false,
): ValidationResult<number | null> {
  const raw = value.trim();
  if (!raw) {
    return required ? fail("Port is required.") : ok(null);
  }
  const port = normalizePort(raw);
  if (port === null) {
    return fail("Port must be a number from 1 to 65535.");
  }
  return ok(port);
}

export function validateHost(
  value: string,
  options: { required?: boolean; allowSshAlias?: boolean } = {},
): ValidationResult<string | null> {
  const raw = value.trim();
  if (!raw) {
    return options.required ? fail("Host is required.") : ok(null);
  }
  const host = options.allowSshAlias
    ? normalizeSshDestination(raw)
    : normalizeHost(raw);
  if (!host) {
    return fail(
      options.allowSshAlias
        ? "Enter a valid host, IP address, or SSH alias."
        : "Enter a valid hostname, IPv4 address, or IPv6 address.",
    );
  }
  return ok(host);
}

function stripSpaces(value: string): string {
  return [...value].filter((char) => !/\s/.test(char)).join("");
}

function isNumericId(value: string): boolean {
  return /^[0-9]{6,12}$/.test(value);
}

export function normalizeRustdeskTarget(value: string): string | null {
  const raw = value.trim();
  if (!raw || hasControlChar(raw)) {
    return null;
  }
  const compact = stripSpaces(raw);
  if (isNumericId(compact)) {
    return compact;
  }
  return normalizeHost(raw);
}

export function validateRustdeskTarget(
  value: string,
): ValidationResult<string> {
  const target = normalizeRustdeskTarget(value);
  if (!target) {
    return fail(
      "RustDesk target must be a 6-12 digit ID or a valid host or IP.",
    );
  }
  return ok(target);
}

function isAnydeskAlias(value: string): boolean {
  const at = value.indexOf("@");
  if (at <= 0) {
    return false;
  }
  const name = value.slice(0, at);
  const namespace = value.slice(at + 1);
  if (!name || !namespace || namespace.includes("@")) {
    return false;
  }
  const validPart = (part: string) => {
    if (!part || part.length > 64) {
      return false;
    }
    if (!isAsciiAlphanumeric(part[0] ?? "")) {
      return false;
    }
    return [...part].every(
      (char) => isAsciiAlphanumeric(char) || "._-".includes(char),
    );
  };
  return validPart(name) && validPart(namespace);
}

export function normalizeAnydeskTarget(value: string): string | null {
  const raw = value.trim();
  if (!raw || hasControlChar(raw)) {
    return null;
  }
  const compact = stripSpaces(raw);
  if (isNumericId(compact)) {
    return compact;
  }
  if (!containsWhitespace(raw) && isAnydeskAlias(raw)) {
    return raw;
  }
  return null;
}

export function validateAnydeskTarget(value: string): ValidationResult<string> {
  const target = normalizeAnydeskTarget(value);
  if (!target) {
    return fail(
      "AnyDesk target must be a 6-12 digit ID or a name@namespace alias.",
    );
  }
  return ok(target);
}

export function isRdpProfilePath(value: string): boolean {
  const raw = value.trim();
  const lower = raw.toLowerCase();
  return (
    Boolean(raw) &&
    !hasControlChar(raw) &&
    (lower.endsWith(".rdp") || lower.endsWith(".rdpw"))
  );
}

export function validateRdpFilePath(value: string): ValidationResult<string> {
  const raw = value.trim();
  if (!isRdpProfilePath(raw)) {
    return fail("RDP profile path must end with .rdp or .rdpw.");
  }
  return ok(raw);
}

function schemePrefix(value: string): string | null {
  if (!value || !/[A-Za-z]/.test(value[0] ?? "")) {
    return null;
  }
  for (let index = 1; index < value.length; index += 1) {
    const char = value[index] ?? "";
    if (char === ":") {
      return value.slice(0, index + 1);
    }
    if (!/[A-Za-z0-9+.-]/.test(char)) {
      return null;
    }
  }
  return null;
}

function isBlockedScheme(scheme: string): boolean {
  return BLOCKED_SCHEMES.includes(scheme.toLowerCase());
}

export function normalizeCustomUrl(value: string): string | null {
  const raw = value.trim();
  if (!raw || containsWhitespace(raw) || hasControlChar(raw)) {
    return null;
  }
  const scheme = schemePrefix(raw);
  if (!scheme || isBlockedScheme(scheme)) {
    return null;
  }
  return raw;
}

export function validateCustomUrl(value: string): ValidationResult<string> {
  const raw = value.trim();
  if (!raw) {
    return fail("Custom URL is required.");
  }
  const url = normalizeCustomUrl(raw);
  if (!url) {
    return fail(
      "Custom URL needs a scheme and cannot use javascript:, data:, vbscript:, or file:.",
    );
  }
  return ok(url);
}

function queryHasSecretParam(query: string): boolean {
  return query.split("&").some((pair) => {
    const key = (pair.split("=")[0] ?? "").trim().toLowerCase();
    return SECRET_QUERY_KEYS.includes(key);
  });
}

export function customUrlHasEmbeddedSecretWarning(url: string): boolean {
  const raw = url.trim();
  if (!raw) {
    return false;
  }

  try {
    const parsed = new URL(raw);
    if (parsed.username && parsed.password) {
      return true;
    }
    if (parsed.search && queryHasSecretParam(parsed.search.slice(1))) {
      return true;
    }
  } catch {
    // Custom schemes may fail URL parsing; fall through to manual checks.
  }

  const schemeEnd = raw.indexOf("://");
  if (schemeEnd !== -1) {
    const rest = raw.slice(schemeEnd + 3);
    const authority = rest.split(/[/?#]/)[0] ?? "";
    const at = authority.lastIndexOf("@");
    if (at !== -1 && authority.slice(0, at).includes(":")) {
      return true;
    }
  } else {
    const at = raw.indexOf("@");
    const scheme = schemePrefix(raw);
    if (at !== -1 && scheme) {
      const userinfo = raw.slice(scheme.length, at);
      if (userinfo.includes(":") && !userinfo.includes("/")) {
        return true;
      }
    }
  }

  const queryStart = raw.indexOf("?");
  if (queryStart !== -1) {
    const query = (raw.slice(queryStart + 1).split("#")[0] ?? "").trim();
    if (queryHasSecretParam(query)) {
      return true;
    }
  }

  return false;
}

function isMacHexPair(pair: string): boolean {
  return pair.length === 2 && isAsciiHex(pair);
}

export function normalizeMacAddress(value: string): string | null {
  const raw = value.trim();
  if (!raw || hasControlChar(raw)) {
    return null;
  }

  let hex: string;
  if (raw.includes(":") || raw.includes("-")) {
    const separator = raw.includes(":") ? ":" : "-";
    if (raw.includes(separator === ":" ? "-" : ":")) {
      return null;
    }
    const parts = raw.split(separator);
    if (parts.length !== 6 || !parts.every((part) => isMacHexPair(part))) {
      return null;
    }
    hex = parts.join("");
  } else if (raw.length === 12 && isAsciiHex(raw)) {
    hex = raw;
  } else {
    return null;
  }

  const upper = hex.toUpperCase();
  return `${upper.slice(0, 2)}:${upper.slice(2, 4)}:${upper.slice(4, 6)}:${upper.slice(6, 8)}:${upper.slice(8, 10)}:${upper.slice(10, 12)}`;
}

export function validateMacAddress(
  value: string,
): ValidationResult<string | null> {
  const raw = value.trim();
  if (!raw) {
    return ok(null);
  }
  const mac = normalizeMacAddress(raw);
  if (!mac) {
    return fail("MAC address must look like AA:BB:CC:DD:EE:FF.");
  }
  return ok(mac);
}

export function validateWolBroadcast(
  value: string,
): ValidationResult<string | null> {
  const raw = value.trim();
  if (!raw) {
    return ok(null);
  }
  if (hasControlChar(raw) || raw.startsWith("-")) {
    return fail("Broadcast address must be a valid IPv4 or IPv6 address.");
  }
  if (!isValidIpv4(raw) && !isValidIpv6(raw)) {
    return fail("Broadcast address must be a valid IPv4 or IPv6 address.");
  }
  return ok(raw);
}

export function normalizeTag(value: string): string | null {
  const tag = collapseWhitespace(value);
  if (!tag || tag.length > 24 || hasControlChar(tag)) {
    return null;
  }
  return tag;
}

export function normalizeTags(values: string[]): ValidationResult<string[]> {
  const tags: string[] = [];
  const seen = new Set<string>();
  for (const value of values) {
    const parts = value.split(",");
    for (const part of parts) {
      if (!part.trim()) {
        continue;
      }
      const tag = normalizeTag(part);
      if (!tag) {
        return fail(
          "Tags must be 1 to 24 characters and cannot contain control characters.",
        );
      }
      const key = tag.toLowerCase();
      if (!seen.has(key)) {
        seen.add(key);
        tags.push(tag);
      }
    }
  }
  return ok(tags);
}

export function emptyEndpointDraft(protocol: Protocol = "rdp"): EndpointDraft {
  return {
    id: createId(),
    protocol,
    host: "",
    port: defaultPortForProtocol(protocol)?.toString() ?? "",
    username: "",
    rdp_file_path: "",
    rustdesk_id: "",
    anydesk_id: "",
    custom_url: "",
    ssh_alias: "",
    source: "manual",
    source_key: null,
    is_primary: true,
  };
}

function endpointToDraft(endpoint: DeviceEndpoint): EndpointDraft {
  return {
    id: endpoint.id || createId(),
    protocol: endpoint.protocol,
    host: endpoint.host ?? "",
    port: endpoint.port?.toString() ?? "",
    username: endpoint.username ?? "",
    rdp_file_path: endpoint.rdp_file_path ?? "",
    rustdesk_id: endpoint.rustdesk_id ?? "",
    anydesk_id: endpoint.anydesk_id ?? "",
    custom_url: endpoint.custom_url ?? "",
    ssh_alias: endpoint.ssh_alias ?? "",
    source: endpoint.source,
    source_key: endpoint.source_key,
    is_primary: endpoint.is_primary,
  };
}

export function emptyDeviceDraft(): DeviceFormDraft {
  const now = Date.now();
  return {
    id: createId(),
    display_name: "",
    nickname: "",
    os_hint: "",
    default_protocol: "rdp",
    pinned: false,
    hidden: false,
    mac_address: "",
    wol_broadcast: "",
    notes: "",
    tags: [],
    endpoints: [emptyEndpointDraft("rdp")],
    online_status: "unknown",
    ip_addresses: [],
    created_at: now,
    updated_at: now,
  };
}

export function seedDraftFromDevice(device: Device): DeviceFormDraft {
  const endpoints =
    device.endpoints.length > 0
      ? device.endpoints.map(endpointToDraft)
      : [
          {
            ...emptyEndpointDraft(device.default_protocol),
            host: device.ip_addresses[0] ?? "",
            source: device.endpoints[0]?.source ?? "manual",
          },
        ];
  if (!endpoints.some((endpoint) => endpoint.is_primary) && endpoints[0]) {
    endpoints[0].is_primary = true;
  }
  return {
    id: device.id || createId(),
    display_name: device.display_name,
    nickname: device.nickname ?? "",
    os_hint: device.os_hint ?? "",
    default_protocol: device.default_protocol,
    pinned: device.pinned,
    hidden: device.hidden,
    mac_address: device.mac_address ?? "",
    wol_broadcast: device.wol_broadcast ?? "",
    notes: device.notes ?? "",
    tags: [...device.tags],
    endpoints,
    online_status: device.online_status,
    ip_addresses: [...device.ip_addresses],
    created_at: device.created_at || Date.now(),
    updated_at: Date.now(),
  };
}

function asRecord(value: unknown): Record<string, unknown> | null {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }
  return value as Record<string, unknown>;
}

function asString(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function asNumber(value: unknown): number | null {
  return typeof value === "number" && Number.isFinite(value) ? value : null;
}

function asProtocol(value: unknown, fallback: Protocol): Protocol {
  return typeof value === "string" && PROTOCOLS.includes(value as Protocol)
    ? (value as Protocol)
    : fallback;
}

function asOsHint(value: unknown): OsHint | "" {
  return typeof value === "string" && OS_HINTS.includes(value as OsHint)
    ? (value as OsHint)
    : "";
}

function asSource(value: unknown): DeviceSource {
  return typeof value === "string" &&
    DEVICE_SOURCES.includes(value as DeviceSource)
    ? (value as DeviceSource)
    : "manual";
}

function targetFromRecent(recent: RecentLaunch): string {
  const prefix = `${recent.protocol}:`;
  if (recent.target_key.startsWith(prefix)) {
    return recent.target_key.slice(prefix.length);
  }
  return recent.target_key;
}

export function isRecentLaunch(value: unknown): value is RecentLaunch {
  const record = asRecord(value);
  return Boolean(
    record &&
    typeof record.payload_json === "string" &&
    typeof record.target_key === "string" &&
    typeof record.label === "string" &&
    typeof record.protocol === "string",
  );
}

export function seedDraftFromRecent(recent: RecentLaunch): DeviceFormDraft {
  const draft = emptyDeviceDraft();
  draft.display_name = recent.label;
  draft.default_protocol = recent.protocol;
  draft.id = createId();

  let payload: Record<string, unknown> | null;
  try {
    payload = asRecord(JSON.parse(recent.payload_json) as unknown);
  } catch {
    payload = null;
  }

  if (payload) {
    draft.display_name =
      asString(payload.display_name) || asString(payload.label) || recent.label;
    draft.nickname = asString(payload.nickname);
    draft.os_hint = asOsHint(payload.os_hint);
    draft.default_protocol = asProtocol(payload.protocol, recent.protocol);
    if (Array.isArray(payload.tags)) {
      draft.tags = payload.tags.filter(
        (item): item is string => typeof item === "string",
      );
    }
    draft.mac_address = asString(payload.mac_address);
    draft.wol_broadcast = asString(payload.wol_broadcast);
    draft.notes = asString(payload.notes);
    if (Array.isArray(payload.ip_addresses)) {
      draft.ip_addresses = payload.ip_addresses.filter(
        (item): item is string => typeof item === "string",
      );
    }
  }

  const target = targetFromRecent(recent);
  const endpoint = emptyEndpointDraft(recent.protocol);
  endpoint.is_primary = true;
  if (payload) {
    endpoint.host = asString(payload.host) || target;
    endpoint.port =
      asNumber(payload.port)?.toString() ||
      defaultPortForProtocol(recent.protocol)?.toString() ||
      "";
    endpoint.username = asString(payload.username);
    endpoint.rdp_file_path = asString(payload.rdp_file_path);
    endpoint.rustdesk_id = asString(payload.rustdesk_id);
    endpoint.anydesk_id = asString(payload.anydesk_id);
    endpoint.custom_url = asString(payload.custom_url);
    endpoint.ssh_alias = asString(payload.ssh_alias) || asString(payload.alias);
    endpoint.source = asSource(payload.source);
    endpoint.source_key = asString(payload.source_key) || null;
  } else if (recent.protocol === "url") {
    endpoint.custom_url = target;
  } else if (recent.protocol === "rustdesk") {
    endpoint.rustdesk_id = target;
    endpoint.host = normalizeHost(target) ?? "";
  } else if (recent.protocol === "anydesk") {
    endpoint.anydesk_id = target;
  } else if (recent.protocol === "rdp" && isRdpProfilePath(target)) {
    endpoint.rdp_file_path = target;
  } else if (recent.protocol === "ssh") {
    if (normalizeSshDestination(target) && !normalizeHost(target)) {
      endpoint.ssh_alias = target;
    } else {
      endpoint.host = target;
    }
  } else {
    endpoint.host = target;
  }

  if (!draft.ip_addresses.length && endpoint.host) {
    const parsed = splitHostAndPort(endpoint.host);
    if (parsed && (isValidIpv4(parsed.host) || isValidIpv6(parsed.host))) {
      draft.ip_addresses = [parsed.host];
    }
  }

  draft.endpoints = [endpoint];
  return draft;
}

function validateEndpointDraft(
  endpoint: EndpointDraft,
): Partial<Record<keyof EndpointDraft, string>> {
  const errors: Partial<Record<keyof EndpointDraft, string>> = {};
  const username = validateUsername(endpoint.username);
  if (!username.ok) {
    errors.username = username.error;
  }
  const port = validatePort(endpoint.port);
  if (!port.ok) {
    errors.port = port.error;
  }

  switch (endpoint.protocol) {
    case "rdp": {
      const hasFile = Boolean(endpoint.rdp_file_path.trim());
      const hasHost = Boolean(endpoint.host.trim());
      if (!hasFile && !hasHost) {
        errors.host = "Enter an RDP host or an .rdp/.rdpw file path.";
      }
      if (hasHost) {
        const host = validateHost(endpoint.host, { required: true });
        if (!host.ok) {
          errors.host = host.error;
        }
      }
      if (hasFile) {
        const path = validateRdpFilePath(endpoint.rdp_file_path);
        if (!path.ok) {
          errors.rdp_file_path = path.error;
        }
      }
      break;
    }
    case "ssh": {
      const hasAlias = Boolean(endpoint.ssh_alias.trim());
      const hasHost = Boolean(endpoint.host.trim());
      if (!hasAlias && !hasHost) {
        errors.host = "Enter an SSH host or an SSH config alias.";
      }
      if (hasHost) {
        const host = validateHost(endpoint.host, {
          required: true,
          allowSshAlias: true,
        });
        if (!host.ok) {
          errors.host = host.error;
        }
      }
      if (hasAlias && !normalizeSshDestination(endpoint.ssh_alias)) {
        errors.ssh_alias =
          "SSH alias cannot start with a hyphen or contain spaces.";
      }
      break;
    }
    case "vnc": {
      const host = validateHost(endpoint.host, { required: true });
      if (!host.ok) {
        errors.host = host.error;
      }
      break;
    }
    case "rustdesk": {
      const target = endpoint.rustdesk_id.trim() || endpoint.host.trim();
      const result = validateRustdeskTarget(target);
      if (!result.ok) {
        errors.rustdesk_id = result.error;
      }
      break;
    }
    case "anydesk": {
      const result = validateAnydeskTarget(endpoint.anydesk_id);
      if (!result.ok) {
        errors.anydesk_id = result.error;
      }
      break;
    }
    case "url": {
      const result = validateCustomUrl(endpoint.custom_url);
      if (!result.ok) {
        errors.custom_url = result.error;
      }
      break;
    }
  }
  return errors;
}

export function validateDeviceDraft(
  draft: DeviceFormDraft,
  existingNicknames: string[] = [],
  currentNickname?: string | null,
): DeviceFormErrors {
  const errors: DeviceFormErrors = { endpointErrors: {} };
  const displayName = validateDisplayName(draft.display_name);
  if (!displayName.ok) {
    errors.display_name = displayName.error;
  }
  const nickname = validateNickname(
    draft.nickname,
    existingNicknames,
    currentNickname,
  );
  if (!nickname.ok) {
    errors.nickname = nickname.error;
  }
  const mac = validateMacAddress(draft.mac_address);
  if (!mac.ok) {
    errors.mac_address = mac.error;
  }
  const broadcast = validateWolBroadcast(draft.wol_broadcast);
  if (!broadcast.ok) {
    errors.wol_broadcast = broadcast.error;
  }
  const tags = normalizeTags(draft.tags);
  if (!tags.ok) {
    errors.tags = tags.error;
  }
  if (draft.endpoints.length === 0) {
    errors.endpoints = "Add at least one endpoint.";
  }
  for (const endpoint of draft.endpoints) {
    const endpointErrors = validateEndpointDraft(endpoint);
    if (Object.keys(endpointErrors).length > 0) {
      errors.endpointErrors[endpoint.id] = endpointErrors;
    }
  }
  return errors;
}

export function deviceFormHasErrors(errors: DeviceFormErrors): boolean {
  return Boolean(
    errors.display_name ||
    errors.nickname ||
    errors.mac_address ||
    errors.wol_broadcast ||
    errors.tags ||
    errors.endpoints ||
    Object.keys(errors.endpointErrors).length > 0,
  );
}

function emptyToNull(value: string): string | null {
  const trimmed = value.trim();
  return trimmed ? trimmed : null;
}

export function draftToDevice(draft: DeviceFormDraft): Device {
  const nickname = validateNickname(draft.nickname);
  const mac = validateMacAddress(draft.mac_address);
  const broadcast = validateWolBroadcast(draft.wol_broadcast);
  const tags = normalizeTags(draft.tags);
  const now = Date.now();
  const endpoints: DeviceEndpoint[] = draft.endpoints.map((endpoint, index) => {
    const port = validatePort(endpoint.port);
    const username = validateUsername(endpoint.username);
    const rustdesk =
      endpoint.protocol === "rustdesk"
        ? normalizeRustdeskTarget(
            endpoint.rustdesk_id.trim() || endpoint.host.trim(),
          )
        : emptyToNull(endpoint.rustdesk_id);
    const anydesk =
      endpoint.protocol === "anydesk"
        ? normalizeAnydeskTarget(endpoint.anydesk_id)
        : emptyToNull(endpoint.anydesk_id);
    const host =
      endpoint.protocol === "ssh"
        ? endpoint.host.trim()
          ? normalizeSshDestination(endpoint.host)
          : null
        : endpoint.host.trim()
          ? (normalizeHost(endpoint.host) ?? endpoint.host.trim())
          : null;
    return {
      id: endpoint.id || createId(),
      device_id: draft.id,
      protocol: endpoint.protocol,
      host,
      port: port.ok ? port.value : null,
      username: username.ok ? username.value : null,
      rdp_file_path: emptyToNull(endpoint.rdp_file_path),
      rustdesk_id: rustdesk,
      anydesk_id: anydesk,
      custom_url:
        endpoint.protocol === "url"
          ? normalizeCustomUrl(endpoint.custom_url)
          : emptyToNull(endpoint.custom_url),
      ssh_alias: emptyToNull(endpoint.ssh_alias),
      source: endpoint.source,
      source_key: endpoint.source_key,
      is_primary: endpoint.is_primary || index === 0,
    };
  });
  if (!endpoints.some((endpoint) => endpoint.is_primary) && endpoints[0]) {
    endpoints[0].is_primary = true;
  }
  const ipAddresses = [
    ...new Set(
      [
        ...draft.ip_addresses,
        ...endpoints
          .map((endpoint) => endpoint.host)
          .filter((host): host is string => Boolean(host)),
      ].filter((host) => isValidIpv4(host) || isValidIpv6(host)),
    ),
  ];
  return {
    id: draft.id,
    nickname: nickname.ok ? nickname.value : null,
    display_name: draft.display_name.trim(),
    os_hint: draft.os_hint || null,
    default_protocol: draft.default_protocol,
    pinned: draft.pinned,
    hidden: draft.hidden,
    mac_address: mac.ok ? mac.value : null,
    wol_broadcast: broadcast.ok ? broadcast.value : null,
    notes: emptyToNull(draft.notes),
    endpoints,
    tags: tags.ok ? tags.value : draft.tags,
    online_status: draft.online_status,
    ip_addresses: ipAddresses,
    created_at: draft.created_at || now,
    updated_at: now,
  };
}

export function deviceCanCopySsh(device: Device): boolean {
  const ssh =
    device.endpoints.find((endpoint) => endpoint.protocol === "ssh") ??
    (device.default_protocol === "ssh"
      ? device.endpoints.find((endpoint) => endpoint.is_primary)
      : undefined);
  if (!ssh) {
    return false;
  }
  const host = (ssh.ssh_alias || ssh.host || "").trim();
  return Boolean(host);
}
