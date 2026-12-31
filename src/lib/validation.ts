import type {
  Device,
  DeviceEndpoint,
  DeviceSource,
  OsHint,
  Protocol,
  RecentLaunch,
} from "./types";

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

function targetFromRecent(recent: RecentLaunch): string {
  const prefix = `${recent.protocol}:`;
  if (recent.target_key.startsWith(prefix)) {
    return recent.target_key.slice(prefix.length);
  }
  return recent.target_key;
}

function parseLaunchPlan(payloadJson: string): Record<string, unknown> | null {
  try {
    const record = asRecord(JSON.parse(payloadJson) as unknown);
    if (!record) {
      return null;
    }
    const kind = record.kind;
    if (kind === "command" || kind === "open_uri" || kind === "open_file") {
      return record;
    }
    return null;
  } catch {
    return null;
  }
}

function parseRecentPayload(
  payloadJson: string,
): Record<string, unknown> | null {
  try {
    const record = asRecord(JSON.parse(payloadJson) as unknown);
    if (!record) {
      return null;
    }
    const kind = record.kind;
    if (kind === "command" || kind === "open_uri" || kind === "open_file") {
      return null;
    }
    return record;
  } catch {
    return null;
  }
}

function payloadString(value: unknown): string {
  return typeof value === "string" ? value.trim() : "";
}

function payloadPort(value: unknown): string {
  if (typeof value === "number") {
    const port = normalizePort(value);
    return port === null ? "" : String(port);
  }
  if (typeof value === "string") {
    const port = normalizePort(value);
    return port === null ? "" : String(port);
  }
  return "";
}

function applyRecentPayload(
  endpoint: EndpointDraft,
  protocol: Protocol,
  payload: Record<string, unknown>,
): void {
  const username = payloadString(payload.username);
  if (username) {
    endpoint.username = username;
  }
  const port = payloadPort(payload.port);
  if (port) {
    endpoint.port = port;
  }

  const host = payloadString(payload.host);
  if (protocol === "ssh") {
    const alias =
      payloadString(payload.ssh_alias) || payloadString(payload.alias);
    if (alias) {
      endpoint.ssh_alias = alias;
    }
    if (host) {
      applyHostAndOptionalPort(endpoint, host);
      if (port) {
        endpoint.port = port;
      }
    }
    return;
  }
  if (protocol === "rdp") {
    if (host) {
      applyHostAndOptionalPort(endpoint, host);
      if (port) {
        endpoint.port = port;
      }
    }
    const rdpFile =
      payloadString(payload.rdp_file) || payloadString(payload.rdp_file_path);
    if (
      rdpFile &&
      isRdpProfilePath(rdpFile) &&
      !isGeneratedRdpCachePath(rdpFile, null)
    ) {
      endpoint.rdp_file_path = rdpFile;
    }
    return;
  }
  if (protocol === "vnc") {
    if (host) {
      applyHostAndOptionalPort(endpoint, host);
      if (port) {
        endpoint.port = port;
      }
    }
    return;
  }
  if (protocol === "rustdesk") {
    const rustdeskId = payloadString(payload.rustdesk_id);
    if (rustdeskId) {
      endpoint.rustdesk_id = rustdeskId;
    }
    if (host) {
      endpoint.host = host;
    } else if (rustdeskId) {
      const compact = rustdeskId.replace(/\s/g, "");
      if (!/^[0-9]{6,12}$/.test(compact)) {
        const normalized = normalizeHost(rustdeskId);
        if (normalized) {
          endpoint.host = normalized;
        }
      }
    }
    return;
  }
  if (protocol === "anydesk") {
    const anydeskId = payloadString(payload.anydesk_id);
    if (anydeskId) {
      endpoint.anydesk_id = anydeskId;
    }
    return;
  }
  const customUrl = payloadString(payload.custom_url);
  if (customUrl) {
    endpoint.custom_url = customUrl;
  }
}

function endpointHasRecentDestination(
  endpoint: EndpointDraft,
  protocol: Protocol,
): boolean {
  if (protocol === "url") {
    return Boolean(endpoint.custom_url.trim());
  }
  if (protocol === "rustdesk") {
    return Boolean(endpoint.rustdesk_id.trim() || endpoint.host.trim());
  }
  if (protocol === "anydesk") {
    return Boolean(endpoint.anydesk_id.trim());
  }
  if (protocol === "rdp") {
    return Boolean(endpoint.rdp_file_path.trim() || endpoint.host.trim());
  }
  if (protocol === "ssh") {
    return Boolean(endpoint.ssh_alias.trim() || endpoint.host.trim());
  }
  return Boolean(endpoint.host.trim());
}

function normalizePathKey(value: string): string {
  return value.trim().replace(/\\/g, "/").toLowerCase();
}

function isGeneratedRdpCachePath(
  path: string,
  plan: Record<string, unknown> | null,
): boolean {
  const normalized = normalizePathKey(path);
  if (!normalized) {
    return false;
  }
  if (normalized.includes("/rdp-cache/") || normalized.endsWith("/rdp-cache")) {
    return true;
  }
  if (plan?.kind === "command") {
    const generated = asString(plan.generated_rdp_file);
    if (generated && normalizePathKey(generated) === normalized) {
      return true;
    }
  }
  return false;
}

function originalRdpPathFromPlan(plan: Record<string, unknown> | null): string {
  if (!plan) {
    return "";
  }
  if (plan.kind === "open_file") {
    const path = asString(plan.path);
    if (isRdpProfilePath(path) && !isGeneratedRdpCachePath(path, plan)) {
      return path.trim();
    }
    return "";
  }
  if (plan.kind !== "command" || asString(plan.generated_rdp_file)) {
    return "";
  }
  const args = Array.isArray(plan.args) ? plan.args : [];
  for (const arg of args) {
    const value = asString(arg);
    if (isRdpProfilePath(value) && !isGeneratedRdpCachePath(value, plan)) {
      return value.trim();
    }
  }
  return "";
}

function destinationFromLaunchUri(protocol: Protocol, uri: string): string {
  const raw = uri.trim();
  if (!raw) {
    return "";
  }
  if (protocol === "url") {
    return raw;
  }
  const lower = raw.toLowerCase();
  if (protocol === "rustdesk") {
    const connectionPrefix = "rustdesk://connection/new/";
    if (lower.startsWith(connectionPrefix)) {
      return raw.slice(connectionPrefix.length);
    }
    if (lower.startsWith("rustdesk://")) {
      return raw.slice("rustdesk://".length);
    }
  }
  if (protocol === "anydesk" && lower.startsWith("anydesk:")) {
    return raw.slice("anydesk:".length).replace(/^\/\//, "");
  }
  const scheme =
    protocol === "vnc"
      ? "vnc://"
      : protocol === "ssh"
        ? "ssh://"
        : protocol === "rdp"
          ? "rdp://"
          : "";
  if (scheme && lower.startsWith(scheme)) {
    let rest = raw.slice(scheme.length);
    const at = rest.lastIndexOf("@");
    if (at !== -1) {
      rest = rest.slice(at + 1);
    }
    return rest.replace(/\/$/, "");
  }
  return raw;
}

function programBasename(program: string): string {
  const normalized = program.trim().replace(/\\/g, "/");
  const slash = normalized.lastIndexOf("/");
  return (
    slash === -1 ? normalized : normalized.slice(slash + 1)
  ).toLowerCase();
}

function isSshProgram(program: string): boolean {
  const name = programBasename(program);
  return name === "ssh" || name === "ssh.exe";
}

function sshArgsFromLaunchPlan(plan: Record<string, unknown>): string[] | null {
  if (plan.kind !== "command") {
    return null;
  }
  const args = Array.isArray(plan.args) ? plan.args.map(asString) : [];
  if (isSshProgram(asString(plan.program))) {
    return args;
  }
  const sshIndex = args.findIndex((arg) => isSshProgram(arg));
  if (sshIndex === -1) {
    return null;
  }
  return args.slice(sshIndex + 1);
}

function splitSshUserAndHost(destination: string): {
  username: string;
  host: string;
} {
  const raw = destination.trim();
  const at = raw.lastIndexOf("@");
  if (at <= 0) {
    return { username: "", host: raw };
  }
  return { username: raw.slice(0, at), host: raw.slice(at + 1) };
}

function sshFieldsFromCliArgs(args: string[]): {
  username: string;
  host: string;
  port: string;
} {
  let username = "";
  let port = "";
  let destination = "";
  for (let i = 0; i < args.length; i += 1) {
    const arg = args[i] ?? "";
    if (!arg) {
      continue;
    }
    if (arg === "-p" || arg === "-P") {
      const normalized = normalizePort(args[i + 1] ?? "");
      if (normalized !== null) {
        port = String(normalized);
      }
      i += 1;
      continue;
    }
    if ((arg.startsWith("-p") || arg.startsWith("-P")) && arg.length > 2) {
      const normalized = normalizePort(arg.slice(2));
      if (normalized !== null) {
        port = String(normalized);
      }
      continue;
    }
    if (arg === "-l") {
      const user = normalizeUsername(args[i + 1] ?? "");
      if (user) {
        username = user;
      }
      i += 1;
      continue;
    }
    if (arg.startsWith("-")) {
      continue;
    }
    destination = arg;
    break;
  }
  const split = splitSshUserAndHost(destination);
  return {
    username: normalizeUsername(split.username) || username,
    host: split.host,
    port,
  };
}

function sshFieldsFromUri(uri: string): {
  username: string;
  host: string;
  port: string;
} | null {
  const raw = uri.trim();
  if (!raw.toLowerCase().startsWith("ssh://")) {
    return null;
  }
  let rest = raw.slice("ssh://".length).replace(/\/$/, "");
  let username = "";
  const at = rest.lastIndexOf("@");
  if (at !== -1) {
    username = rest.slice(0, at);
    rest = rest.slice(at + 1);
  }
  const split = splitHostAndPort(rest);
  return {
    username: normalizeUsername(username) ?? "",
    host: split?.host ?? rest,
    port:
      split?.port !== null && split?.port !== undefined
        ? String(split.port)
        : "",
  };
}

export type GeneratedRdpLaunchFields = {
  host: string;
  port: string;
  username: string;
};

function generatedRdpPathFromPlan(
  plan: Record<string, unknown> | null,
): string {
  if (!plan) {
    return "";
  }
  if (plan.kind === "command") {
    const generated = asString(plan.generated_rdp_file).trim();
    if (generated && isRdpProfilePath(generated)) {
      return generated;
    }
    return "";
  }
  if (plan.kind === "open_file") {
    const path = asString(plan.path).trim();
    if (isRdpProfilePath(path) && isGeneratedRdpCachePath(path, plan)) {
      return path;
    }
  }
  return "";
}

export function generatedRdpCachePathFromRecent(recent: RecentLaunch): string {
  if (recent.protocol !== "rdp") {
    return "";
  }
  return generatedRdpPathFromPlan(parseLaunchPlan(recent.payload_json));
}

function decodeUtf16(bytes: Uint8Array, littleEndian: boolean): string {
  const units: number[] = [];
  for (let index = 0; index + 1 < bytes.length; index += 2) {
    const first = bytes[index] ?? 0;
    const second = bytes[index + 1] ?? 0;
    units.push(littleEndian ? first | (second << 8) : (first << 8) | second);
  }
  return String.fromCharCode(...units);
}

function decodeRdpBytes(bytes: Uint8Array): string {
  if (bytes.length >= 2 && bytes[0] === 0xff && bytes[1] === 0xfe) {
    return decodeUtf16(bytes.subarray(2), true);
  }
  if (bytes.length >= 2 && bytes[0] === 0xfe && bytes[1] === 0xff) {
    return decodeUtf16(bytes.subarray(2), false);
  }
  const start =
    bytes.length >= 3 &&
    bytes[0] === 0xef &&
    bytes[1] === 0xbb &&
    bytes[2] === 0xbf
      ? 3
      : 0;
  return new TextDecoder("utf-8").decode(bytes.subarray(start));
}

export function parseGeneratedRdpLaunchFields(
  content: string,
): GeneratedRdpLaunchFields {
  let host = "";
  let port = "";
  let username = "";
  for (const rawLine of content.split("\n")) {
    const line = rawLine.replace(/\r$/, "").trim();
    if (!line) {
      continue;
    }
    const lower = line.toLowerCase();
    if (lower.startsWith("full address:s:")) {
      const value = line.slice("full address:s:".length).trim();
      const split = splitHostAndPort(value);
      if (split) {
        host = split.host;
        if (split.port !== null) {
          port = String(split.port);
        }
      }
      continue;
    }
    if (lower.startsWith("server port:i:") && !port) {
      const parsed = normalizePort(line.slice("server port:i:".length).trim());
      if (parsed !== null) {
        port = String(parsed);
      }
      continue;
    }
    if (lower.startsWith("username:s:")) {
      username =
        normalizeUsername(line.slice("username:s:".length).trim()) ?? "";
    }
  }
  return { host, port, username };
}

function readGeneratedRdpFileBytes(path: string): Uint8Array | null {
  try {
    const runtime = globalThis as typeof globalThis & {
      process?: {
        getBuiltinModule?: (id: string) => {
          readFileSync?: (file: string) => Uint8Array;
        };
      };
    };
    const fs = runtime.process?.getBuiltinModule?.("node:fs");
    if (!fs?.readFileSync) {
      return null;
    }
    return fs.readFileSync(path);
  } catch {
    return null;
  }
}

export function applyGeneratedRdpLaunchFields(
  endpoint: EndpointDraft,
  fields: GeneratedRdpLaunchFields,
): void {
  if (fields.host && !endpoint.host.trim()) {
    applyHostAndOptionalPort(endpoint, fields.host);
  }
  if (fields.port) {
    endpoint.port = fields.port;
  }
  if (fields.username && !endpoint.username.trim()) {
    endpoint.username = fields.username;
  }
}

function applyRdpLaunchPlanFields(
  endpoint: EndpointDraft,
  plan: Record<string, unknown> | null,
): void {
  const path = generatedRdpPathFromPlan(plan);
  if (!path) {
    return;
  }
  const bytes = readGeneratedRdpFileBytes(path);
  if (!bytes) {
    return;
  }
  applyGeneratedRdpLaunchFields(
    endpoint,
    parseGeneratedRdpLaunchFields(decodeRdpBytes(bytes)),
  );
}

function applySshLaunchPlanFields(
  endpoint: EndpointDraft,
  plan: Record<string, unknown> | null,
): void {
  if (!plan) {
    return;
  }
  const fields =
    plan.kind === "open_uri"
      ? sshFieldsFromUri(asString(plan.uri))
      : (() => {
          const args = sshArgsFromLaunchPlan(plan);
          return args ? sshFieldsFromCliArgs(args) : null;
        })();
  if (!fields) {
    return;
  }
  if (fields.username && !endpoint.username.trim()) {
    endpoint.username = fields.username;
  }
  if (fields.port) {
    endpoint.port = fields.port;
  }
  if (!endpoint.host.trim() && !endpoint.ssh_alias.trim() && fields.host) {
    applyRecentDestination(endpoint, "ssh", fields.host, plan);
  }
}

function destinationFromLaunchPlan(
  protocol: Protocol,
  plan: Record<string, unknown> | null,
): string {
  if (!plan) {
    return "";
  }
  if (plan.kind === "open_uri") {
    return destinationFromLaunchUri(protocol, asString(plan.uri));
  }
  if (protocol === "rdp") {
    return originalRdpPathFromPlan(plan);
  }
  if (protocol === "url" && plan.kind === "open_file") {
    return asString(plan.path);
  }
  return "";
}

function applyHostAndOptionalPort(
  endpoint: EndpointDraft,
  target: string,
): void {
  const split = splitHostAndPort(target);
  if (split) {
    endpoint.host = split.host;
    if (split.port !== null) {
      endpoint.port = String(split.port);
    }
    return;
  }
  endpoint.host = target;
}

function applyRecentDestination(
  endpoint: EndpointDraft,
  protocol: Protocol,
  target: string,
  plan: Record<string, unknown> | null,
): void {
  const destination = target.trim();
  if (!destination) {
    return;
  }

  if (protocol === "url") {
    endpoint.custom_url = destination;
    return;
  }
  if (protocol === "rustdesk") {
    const rustdesk = destinationFromLaunchUri("rustdesk", destination);
    endpoint.rustdesk_id = rustdesk;
    const compact = rustdesk.replace(/\s/g, "");
    if (!/^[0-9]{6,12}$/.test(compact)) {
      const host = normalizeHost(rustdesk);
      if (host) {
        endpoint.host = host;
      }
    }
    return;
  }
  if (protocol === "anydesk") {
    endpoint.anydesk_id = destinationFromLaunchUri("anydesk", destination);
    return;
  }
  if (protocol === "rdp") {
    if (isRdpProfilePath(destination)) {
      if (!isGeneratedRdpCachePath(destination, plan)) {
        endpoint.rdp_file_path = destination;
      }
      return;
    }
    applyHostAndOptionalPort(
      endpoint,
      destinationFromLaunchUri("rdp", destination),
    );
    return;
  }
  if (protocol === "ssh") {
    const sshTarget = destinationFromLaunchUri("ssh", destination);
    if (
      normalizeSshDestination(sshTarget) &&
      !normalizeHost(sshTarget) &&
      !splitHostAndPort(sshTarget)
    ) {
      endpoint.ssh_alias = sshTarget;
      return;
    }
    if (splitHostAndPort(sshTarget)) {
      applyHostAndOptionalPort(endpoint, sshTarget);
      return;
    }
    endpoint.host = sshTarget;
    return;
  }
  applyHostAndOptionalPort(
    endpoint,
    destinationFromLaunchUri("vnc", destination),
  );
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

  const plan = parseLaunchPlan(recent.payload_json);
  const payload = parseRecentPayload(recent.payload_json);
  const endpoint = emptyEndpointDraft(recent.protocol);
  endpoint.is_primary = true;
  if (payload) {
    applyRecentPayload(endpoint, recent.protocol, payload);
  }
  if (!endpointHasRecentDestination(endpoint, recent.protocol)) {
    const target =
      targetFromRecent(recent).trim() ||
      destinationFromLaunchPlan(recent.protocol, plan);
    applyRecentDestination(endpoint, recent.protocol, target, plan);
  }
  if (recent.protocol === "ssh") {
    applySshLaunchPlanFields(endpoint, plan);
  }
  if (recent.protocol === "rdp") {
    applyRdpLaunchPlanFields(endpoint, plan);
  }

  if (recent.protocol === "rdp" && !endpoint.rdp_file_path && !endpoint.host) {
    const originalPath = originalRdpPathFromPlan(plan);
    if (originalPath) {
      endpoint.rdp_file_path = originalPath;
    }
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
    saved: true,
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
