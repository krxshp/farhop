import { describe, expect, it } from "vitest";
import {
  deviceSources,
  deviceSubtitle,
  matchQuality,
  parseDirectConnectPreview,
  protocolLabel,
  queryIsDirectAddressOrUrl,
  queryMatchesHiddenDeviceName,
  rankDevices,
  sourceLabel,
  statusDotTone,
} from "./search";
import type { Device, DeviceEndpoint, Protocol, RecentLaunch } from "./types";

function endpoint(
  deviceId: string,
  protocol: Protocol,
  extras: Partial<DeviceEndpoint> = {},
): DeviceEndpoint {
  return {
    id: `${deviceId}-${protocol}`,
    device_id: deviceId,
    protocol,
    host: extras.host ?? "192.0.2.10",
    port: extras.port ?? null,
    username: extras.username ?? null,
    rdp_file_path: extras.rdp_file_path ?? null,
    rustdesk_id: extras.rustdesk_id ?? null,
    anydesk_id: extras.anydesk_id ?? null,
    custom_url: extras.custom_url ?? null,
    ssh_alias: extras.ssh_alias ?? null,
    source: extras.source ?? "manual",
    source_key: extras.source_key ?? null,
    is_primary: extras.is_primary ?? true,
  };
}

function makeDevice(
  id: string,
  extras: Partial<Device> & { protocol?: Protocol } = {},
): Device {
  const protocol = extras.protocol ?? extras.default_protocol ?? "ssh";
  return {
    id,
    nickname: extras.nickname ?? id,
    display_name: extras.display_name ?? extras.nickname ?? id,
    os_hint: extras.os_hint ?? "linux",
    default_protocol: extras.default_protocol ?? protocol,
    pinned: extras.pinned ?? false,
    hidden: extras.hidden ?? false,
    mac_address: extras.mac_address ?? null,
    wol_broadcast: extras.wol_broadcast ?? null,
    notes: extras.notes ?? null,
    endpoints: extras.endpoints ?? [
      endpoint(id, protocol, {
        host: extras.ip_addresses?.[0] ?? "192.0.2.10",
      }),
    ],
    tags: extras.tags ?? [],
    online_status: extras.online_status ?? "unknown",
    ip_addresses: extras.ip_addresses ?? ["192.0.2.10"],
    created_at: extras.created_at ?? 1,
    updated_at: extras.updated_at ?? 1,
  };
}

function recent(deviceId: string, launchedAt: number): RecentLaunch {
  return {
    id: `recent-${deviceId}-${launchedAt}`,
    device_id: deviceId,
    label: deviceId,
    protocol: "ssh",
    target_key: `ssh:${deviceId}`,
    payload_json: "{}",
    launched_at: launchedAt,
  };
}

describe("rankDevices", () => {
  it("ranks pinned devices ahead of recency when the query is empty", () => {
    const devices = [
      makeDevice("older-pin", { pinned: true, nickname: "older-pin" }),
      makeDevice("fresh", { pinned: false, nickname: "fresh" }),
      makeDevice("newer-pin", { pinned: true, nickname: "newer-pin" }),
    ];
    const recents = [recent("fresh", 30), recent("newer-pin", 20)];
    expect(
      rankDevices(devices, "", recents).map((item) => item.device.id),
    ).toEqual(["newer-pin", "older-pin", "fresh"]);
  });

  it("ranks pinned matches above exact nickname matches", () => {
    const devices = [
      makeDevice("exact", { nickname: "lab", pinned: false }),
      makeDevice("pinned-fuzzy", { nickname: "lab-box", pinned: true }),
    ];
    expect(rankDevices(devices, "lab").map((item) => item.device.id)).toEqual([
      "pinned-fuzzy",
      "exact",
    ]);
  });

  it("ranks exact nickname or alias above prefix, then substring, then fuzzy", () => {
    const devices = [
      makeDevice("fuzzy", { nickname: "workstation", pinned: false }),
      makeDevice("prefix", { nickname: "wk-nas", pinned: false }),
      makeDevice("exact", { nickname: "wk", pinned: false }),
      makeDevice("substring", {
        nickname: "alpha",
        display_name: "office-wk-node",
        pinned: false,
      }),
      makeDevice("alias", {
        nickname: "jump",
        pinned: false,
        endpoints: [
          endpoint("alias", "ssh", { ssh_alias: "wk", host: "192.0.2.40" }),
        ],
      }),
    ];
    expect(rankDevices(devices, "wk").map((item) => item.device.id)).toEqual([
      "alias",
      "exact",
      "prefix",
      "substring",
      "fuzzy",
    ]);
  });

  it("uses recency as a tie-breaker within the same match quality", () => {
    const devices = [
      makeDevice("older", { nickname: "nas-old", pinned: false }),
      makeDevice("newer", { nickname: "nas-new", pinned: false }),
    ];
    const recents = [recent("newer", 50), recent("older", 10)];
    expect(
      rankDevices(devices, "nas", recents).map((item) => item.device.id),
    ).toEqual(["newer", "older"]);
  });

  it("ranks discovered devices by recents that keep inventory ids", () => {
    const devices = [
      makeDevice("discovered:mdns:office-nas.local", {
        nickname: "office-nas",
        ip_addresses: ["192.0.2.10"],
      }),
      makeDevice("discovered:tailscale:node-lab", {
        nickname: "lab-node",
        ip_addresses: ["100.64.0.10"],
      }),
    ];
    const recents = [
      recent("discovered:tailscale:node-lab", 80),
      recent("discovered:mdns:office-nas.local", 20),
    ];
    expect(
      rankDevices(devices, "", recents).map((item) => item.device.id),
    ).toEqual([
      "discovered:tailscale:node-lab",
      "discovered:mdns:office-nas.local",
    ]);
  });

  it("matches hostname, IP, OS, protocol, tags, source, IDs, alias, and rdp path", () => {
    const device = makeDevice("rich", {
      nickname: "studio",
      display_name: "Studio Box",
      os_hint: "macos",
      default_protocol: "vnc",
      tags: ["gpu"],
      ip_addresses: ["100.64.0.25"],
      endpoints: [
        endpoint("rich", "vnc", {
          host: "mac-studio.local",
          source: "mdns",
        }),
        endpoint("rich", "rdp", {
          host: "100.64.0.25",
          rdp_file_path: "C:/profiles/studio-box.rdp",
          source: "rdp_file",
          is_primary: false,
        }),
        endpoint("rich", "ssh", {
          host: "100.64.0.25",
          ssh_alias: "studio-ssh",
          source: "ssh_config",
          is_primary: false,
        }),
        endpoint("rich", "rustdesk", {
          host: null,
          rustdesk_id: "123456789",
          source: "manual",
          is_primary: false,
        }),
        endpoint("rich", "anydesk", {
          host: null,
          anydesk_id: "lab-mac@ad",
          source: "manual",
          is_primary: false,
        }),
      ],
    });

    for (const query of [
      "mac-studio.local",
      "100.64.0.25",
      "macos",
      "vnc",
      "gpu",
      "LAN",
      "123456789",
      "lab-mac@ad",
      "studio-ssh",
      "studio-box.rdp",
      "Tailscale",
    ]) {
      const haystack =
        query === "Tailscale"
          ? {
              ...device,
              endpoints: [
                ...device.endpoints,
                endpoint("rich", "ssh", {
                  host: "100.64.0.25",
                  source: "tailscale",
                  is_primary: false,
                }),
              ],
            }
          : device;
      expect(matchQuality(haystack, query)).not.toBeNull();
    }
  });

  it("skips hidden devices", () => {
    const devices = [
      makeDevice("visible", { nickname: "visible" }),
      makeDevice("hidden", { nickname: "hidden", hidden: true }),
    ];
    expect(rankDevices(devices, "").map((item) => item.device.id)).toEqual([
      "visible",
    ]);
  });

  it("skips a hidden machine on an exact hidden-peer query", () => {
    const devices = [
      makeDevice("visible", { nickname: "workstation" }),
      makeDevice("dev-hidden-peer", {
        nickname: "hidden-peer",
        display_name: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.10"],
      }),
    ];
    expect(rankDevices(devices, "hidden-peer")).toEqual([]);
    expect(queryMatchesHiddenDeviceName(devices, "hidden-peer")).toBe(true);
    expect(queryIsDirectAddressOrUrl("hidden-peer")).toBe(false);
  });

  it("treats a hidden machine SSH alias as a hidden name", () => {
    const devices = [
      makeDevice("visible", { nickname: "workstation" }),
      makeDevice("dev-hidden-peer", {
        nickname: "hidden-peer",
        display_name: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          endpoint("dev-hidden-peer", "ssh", {
            host: "192.0.2.10",
            ssh_alias: "hidden-peer-ssh",
          }),
        ],
      }),
      makeDevice("dev-lab-jump", {
        nickname: "jump-box",
        display_name: "Jump Box",
        endpoints: [
          endpoint("dev-lab-jump", "ssh", {
            host: "192.0.2.20",
            ssh_alias: "lab-jump",
          }),
        ],
      }),
    ];
    expect(rankDevices(devices, "hidden-peer-ssh")).toEqual([]);
    expect(queryMatchesHiddenDeviceName(devices, "hidden-peer-ssh")).toBe(true);
    expect(queryIsDirectAddressOrUrl("hidden-peer-ssh")).toBe(false);
    expect(queryMatchesHiddenDeviceName(devices, "hidden-peer")).toBe(true);
    expect(
      rankDevices(devices, "lab-jump").map((item) => item.device.id),
    ).toEqual(["dev-lab-jump"]);
    expect(queryIsDirectAddressOrUrl("192.0.2.10")).toBe(true);
  });
});

describe("parseDirectConnectPreview", () => {
  it("recognizes protocol URLs, user@host, and safe custom URLs", () => {
    expect(
      parseDirectConnectPreview("ssh://alex@workstation.local:2222"),
    ).toEqual(
      expect.objectContaining({
        kind: "ssh",
        protocol: "ssh",
        host: "workstation.local",
        port: 2222,
        username: "alex",
        needsProtocolPick: false,
      }),
    );
    expect(
      parseDirectConnectPreview("rustdesk://connection/new/123456789"),
    ).toEqual(
      expect.objectContaining({
        kind: "rustdesk",
        protocol: "rustdesk",
        label: "123456789",
      }),
    );
    expect(parseDirectConnectPreview("anydesk:lab-pc@ad")).toEqual(
      expect.objectContaining({
        kind: "anydesk",
        protocol: "anydesk",
        label: "lab-pc@ad",
      }),
    );
    expect(parseDirectConnectPreview("vnc://[2001:db8::1]:5900")).toEqual(
      expect.objectContaining({
        kind: "vnc",
        protocol: "vnc",
        host: "2001:db8::1",
        port: 5900,
      }),
    );
    expect(parseDirectConnectPreview("rdp://192.0.2.10")).toEqual(
      expect.objectContaining({
        kind: "rdp",
        protocol: "rdp",
        host: "192.0.2.10",
        port: null,
        username: null,
        needsProtocolPick: false,
      }),
    );
    expect(parseDirectConnectPreview("rdp://alex@192.0.2.10")).toEqual(
      expect.objectContaining({
        kind: "rdp",
        protocol: "rdp",
        host: "192.0.2.10",
        username: "alex",
        label: "alex@192.0.2.10",
      }),
    );
    expect(parseDirectConnectPreview("rdp://192.0.2.10:3389")).toEqual(
      expect.objectContaining({
        kind: "rdp",
        protocol: "rdp",
        host: "192.0.2.10",
        port: 3389,
      }),
    );
    expect(parseDirectConnectPreview("alex@192.0.2.50:2222")).toEqual(
      expect.objectContaining({
        kind: "userhost",
        protocol: "ssh",
        username: "alex",
        host: "192.0.2.50",
        port: 2222,
      }),
    );
    expect(parseDirectConnectPreview("parsec://peer-lab")).toEqual(
      expect.objectContaining({
        kind: "url",
        protocol: "url",
        needsProtocolPick: false,
      }),
    );
  });

  it("treats a bare host or IP as a protocol picker target", () => {
    expect(parseDirectConnectPreview("192.0.2.80")).toEqual(
      expect.objectContaining({
        kind: "host",
        host: "192.0.2.80",
        protocol: null,
        needsProtocolPick: true,
      }),
    );
    expect(parseDirectConnectPreview("workstation.local:3390")).toEqual(
      expect.objectContaining({
        kind: "host",
        host: "workstation.local",
        port: 3390,
        needsProtocolPick: true,
      }),
    );
    expect(parseDirectConnectPreview("hidden-peer")).toEqual(
      expect.objectContaining({
        kind: "host",
        host: "hidden-peer",
        needsProtocolPick: true,
      }),
    );
  });

  it("treats IPs and URLs as direct-connect targets, not hidden names", () => {
    expect(queryIsDirectAddressOrUrl("192.0.2.10")).toBe(true);
    expect(queryIsDirectAddressOrUrl("ssh://alex@192.0.2.10")).toBe(true);
    expect(queryIsDirectAddressOrUrl("rdp://192.0.2.10")).toBe(true);
    expect(queryIsDirectAddressOrUrl("hidden-peer")).toBe(false);
  });

  it("blocks unsafe URL schemes and control characters", () => {
    expect(parseDirectConnectPreview("javascript:alert(1)")).toBeNull();
    expect(parseDirectConnectPreview("data:text/html,hi")).toBeNull();
    expect(parseDirectConnectPreview("vbscript:msgbox")).toBeNull();
    expect(
      parseDirectConnectPreview("file:///C:/Windows/notepad.exe"),
    ).toBeNull();
    expect(parseDirectConnectPreview("work\nstation.local")).toBeNull();
  });
});

describe("formatting helpers", () => {
  it("builds subtitles, source badges, protocol labels, and status tones", () => {
    const device = makeDevice("row", {
      nickname: "nas",
      ip_addresses: ["100.64.0.10"],
      endpoints: [
        endpoint("row", "ssh", {
          host: "100.64.0.10",
          username: "demo",
          source: "tailscale",
        }),
        endpoint("row", "rdp", {
          host: "192.0.2.10",
          source: "mdns",
          is_primary: false,
        }),
      ],
    });
    expect(deviceSubtitle(device)).toBe("demo@100.64.0.10");
    expect(deviceSources(device)).toEqual(["Tailscale", "LAN"]);
    expect(protocolLabel("rustdesk")).toBe("RustDesk");
    expect(sourceLabel("rdp_file")).toBe(".rdp");
    expect(statusDotTone("online")).toBe("online");
    expect(statusDotTone("offline")).toBe("offline");
    expect(statusDotTone("unknown")).toBe("unknown");
  });
});
