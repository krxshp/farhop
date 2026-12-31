import { describe, expect, it } from "vitest";
import type {
  Device,
  DeviceEndpoint,
  DeviceSource,
  RecentLaunch,
} from "../../lib/types";
import {
  addressKind,
  deviceHasSource,
  filterAndSortDevices,
  isSavedDevice,
  sourceCount,
  visibleRecents,
} from "./filters";

function endpoint(
  deviceId: string,
  source: DeviceEndpoint["source"],
  host: string,
): DeviceEndpoint {
  return {
    id: `${deviceId}-${source}`,
    device_id: deviceId,
    protocol: source === "mdns" ? "ssh" : "rdp",
    host,
    port: source === "mdns" ? 22 : 3389,
    username: source === "mdns" ? "demo" : null,
    rdp_file_path: null,
    rustdesk_id: null,
    anydesk_id: null,
    custom_url: null,
    ssh_alias: null,
    source,
    source_key: source === "mdns" ? "lab-nas.local" : "node-lab-box",
    is_primary: true,
  };
}

function discoveredDevice(
  overrides: Partial<Device> & Pick<Device, "id">,
): Device {
  return {
    nickname: null,
    display_name: overrides.display_name ?? overrides.id,
    os_hint: "linux",
    default_protocol: "ssh",
    pinned: false,
    hidden: false,
    mac_address: null,
    wol_broadcast: null,
    notes: null,
    endpoints: [],
    tags: [],
    online_status: "unknown",
    ip_addresses: [],
    created_at: 1,
    updated_at: 1,
    ...overrides,
  };
}

describe("isSavedDevice", () => {
  it("treats a persisted discovered device with only a Tailscale endpoint as saved", () => {
    const device = discoveredDevice({
      id: "dev-lab-box",
      display_name: "lab-box",
      os_hint: "windows",
      default_protocol: "rdp",
      saved: true,
      pinned: true,
      ip_addresses: ["100.64.0.22"],
      endpoints: [endpoint("dev-lab-box", "tailscale", "100.64.0.22")],
    });

    expect(isSavedDevice(device)).toBe(true);
  });

  it("treats a persisted discovered device with only an mDNS endpoint as saved", () => {
    const device = discoveredDevice({
      id: "dev-lab-nas",
      display_name: "lab-nas",
      saved: true,
      hidden: true,
      ip_addresses: ["192.0.2.80"],
      endpoints: [endpoint("dev-lab-nas", "mdns", "192.0.2.80")],
    });

    expect(isSavedDevice(device)).toBe(true);
  });

  it("does not treat an unsaved discovered Tailscale machine as saved", () => {
    const device = discoveredDevice({
      id: "dev-discovered-box",
      display_name: "discovered-box",
      saved: false,
      ip_addresses: ["100.64.0.40"],
      endpoints: [endpoint("dev-discovered-box", "tailscale", "100.64.0.40")],
    });

    expect(isSavedDevice(device)).toBe(false);
  });
});

function recent(
  overrides: Partial<RecentLaunch> & Pick<RecentLaunch, "id" | "label">,
): RecentLaunch {
  return {
    device_id: null,
    protocol: "ssh",
    target_key: `ssh:${overrides.label}`,
    payload_json: "{}",
    launched_at: 1,
    ...overrides,
  };
}

describe("visibleRecents", () => {
  const hiddenPeer = discoveredDevice({
    id: "dev-hidden-peer",
    display_name: "hidden-peer",
    hidden: true,
    ip_addresses: ["192.0.2.10"],
  });
  const workstation = discoveredDevice({
    id: "dev-workstation",
    display_name: "workstation",
  });
  const recents = [
    recent({
      id: "recent-hidden",
      device_id: "dev-hidden-peer",
      label: "hidden-peer",
    }),
    recent({
      id: "recent-direct",
      device_id: null,
      label: "192.0.2.10",
    }),
    recent({
      id: "recent-workstation",
      device_id: "dev-workstation",
      label: "workstation",
    }),
  ];

  it("skips recents for hidden machines and keeps direct recents", () => {
    expect(
      visibleRecents(recents, [hiddenPeer, workstation], false).map(
        (item) => item.label,
      ),
    ).toEqual(["192.0.2.10", "workstation"]);
  });

  it("shows recents for hidden machines when Show hidden machines is on", () => {
    expect(
      visibleRecents(recents, [hiddenPeer, workstation], true).map(
        (item) => item.label,
      ),
    ).toEqual(["hidden-peer", "192.0.2.10", "workstation"]);
  });
});

describe("deviceHasSource", () => {
  it("keeps Saved (Manual) tied to a manual endpoint", () => {
    const persistedDiscovered = discoveredDevice({
      id: "dev-lab-box",
      display_name: "lab-box",
      saved: true,
      ip_addresses: ["100.64.0.22"],
      endpoints: [endpoint("dev-lab-box", "tailscale", "100.64.0.22")],
    });
    const manual = discoveredDevice({
      id: "dev-manual-box",
      display_name: "manual-box",
      saved: true,
      ip_addresses: ["192.0.2.25"],
      endpoints: [endpoint("dev-manual-box", "manual", "192.0.2.25")],
    });

    expect(deviceHasSource(persistedDiscovered, "manual")).toBe(false);
    expect(deviceHasSource(persistedDiscovered, "tailscale")).toBe(true);
    expect(deviceHasSource(manual, "manual")).toBe(true);
  });
});

function sourceEndpoint(
  deviceId: string,
  source: DeviceSource,
  host: string,
): DeviceEndpoint {
  return {
    id: `${deviceId}-${source}-${host}`,
    device_id: deviceId,
    protocol: source === "rdp_file" ? "rdp" : "ssh",
    host,
    port: source === "rdp_file" ? 3389 : 22,
    username: source === "rdp_file" ? null : "demo",
    rdp_file_path: source === "rdp_file" ? "C:\\\\lab\\\\lab-box.rdp" : null,
    rustdesk_id: null,
    anydesk_id: null,
    custom_url: null,
    ssh_alias: source === "ssh_config" ? "lab-box" : null,
    source,
    source_key: `${source}:${host}`,
    is_primary: true,
  };
}

describe("sourceCount", () => {
  const labBox = discoveredDevice({
    id: "dev-lab-box",
    display_name: "lab-box",
    ip_addresses: ["100.64.0.22", "192.0.2.10"],
    endpoints: [
      sourceEndpoint("dev-lab-box", "tailscale", "100.64.0.22"),
      sourceEndpoint("dev-lab-box", "mdns", "192.0.2.10"),
      sourceEndpoint("dev-lab-box", "ssh_config", "192.0.2.10"),
    ],
  });
  const hiddenPeer = discoveredDevice({
    id: "dev-hidden-peer",
    display_name: "hidden-peer",
    hidden: true,
    ip_addresses: ["192.0.2.90"],
    endpoints: [
      sourceEndpoint("dev-hidden-peer", "tailscale", "192.0.2.90"),
      sourceEndpoint("dev-hidden-peer", "mdns", "192.0.2.90"),
    ],
  });
  const savedBox = discoveredDevice({
    id: "dev-saved-box",
    display_name: "saved-box",
    ip_addresses: ["192.0.2.25"],
    endpoints: [sourceEndpoint("dev-saved-box", "manual", "192.0.2.25")],
  });
  const hiddenSaved = discoveredDevice({
    id: "dev-hidden-saved",
    display_name: "hidden-saved",
    hidden: true,
    ip_addresses: ["192.0.2.26"],
    endpoints: [sourceEndpoint("dev-hidden-saved", "manual", "192.0.2.26")],
  });
  const devices = [labBox, hiddenPeer, savedBox, hiddenSaved];

  it("counts reconciled machines for a source instead of raw provider totals", () => {
    expect(sourceCount(devices, "tailscale")).toBe(1);
    expect(sourceCount(devices, "mdns")).toBe(1);
    expect(sourceCount(devices, "ssh_config")).toBe(1);
    expect(sourceCount(devices, "manual")).toBe(1);
    expect(
      filterAndSortDevices(
        devices,
        { kind: "source", source: "tailscale" },
        "",
        [],
        "default",
        false,
      ),
    ).toHaveLength(sourceCount(devices, "tailscale"));
  });

  it("excludes hidden-peer unless Show hidden machines is on", () => {
    expect(sourceCount(devices, "tailscale", false)).toBe(1);
    expect(sourceCount(devices, "mdns", false)).toBe(1);
    expect(sourceCount(devices, "manual", false)).toBe(1);

    expect(sourceCount(devices, "tailscale", true)).toBe(2);
    expect(sourceCount(devices, "mdns", true)).toBe(2);
    expect(sourceCount(devices, "manual", true)).toBe(2);
    expect(
      filterAndSortDevices(
        devices,
        { kind: "source", source: "tailscale" },
        "",
        [],
        "default",
        true,
      ),
    ).toHaveLength(sourceCount(devices, "tailscale", true));
  });

  it("counts a merged lab-box once for each source it belongs to", () => {
    expect(sourceCount([labBox], "tailscale")).toBe(1);
    expect(sourceCount([labBox], "mdns")).toBe(1);
    expect(sourceCount([labBox], "ssh_config")).toBe(1);
    expect(sourceCount([labBox], "rdp_file")).toBe(0);
    expect(sourceCount([labBox], "manual")).toBe(0);
  });
});

describe("addressKind", () => {
  it("labels Tailscale CGNAT IPv4 addresses as Tailscale", () => {
    expect(addressKind("100.64.0.10")).toBe("Tailscale");
    expect(addressKind("100.127.255.255")).toBe("Tailscale");
  });

  it("labels other 100. IPv4 addresses and RFC 5737 addresses as LAN", () => {
    expect(addressKind("100.1.2.3")).toBe("LAN");
    expect(addressKind("100.63.255.255")).toBe("LAN");
    expect(addressKind("100.128.0.10")).toBe("LAN");
    expect(addressKind("192.0.2.10")).toBe("LAN");
  });

  it("keeps the Tailscale IPv6 prefix as Tailscale", () => {
    expect(addressKind("fd7a:115c:a1e0:ab12::10")).toBe("Tailscale");
    expect(addressKind("FD7A:115C:A1E0:ab12::10")).toBe("Tailscale");
  });
});
