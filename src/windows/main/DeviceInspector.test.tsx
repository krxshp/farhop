import { render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { resetMockBackend } from "../../lib/ipc";
import type { Device, DeviceEndpoint } from "../../lib/types";
import DeviceInspector from "./DeviceInspector";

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
    online_status: "online",
    ip_addresses: [],
    created_at: 1,
    updated_at: 1,
    ...overrides,
  };
}

function renderInspector(device: Device) {
  const noop = vi.fn();
  render(
    <DeviceInspector
      device={device}
      onClose={noop}
      onEdit={noop}
      onSave={noop}
      onDeviceChange={noop}
      onLaunchAddress={noop}
      onLaunchEndpoint={noop}
      onCopyAddress={noop}
      onSplit={noop}
      onToggleHidden={noop}
      onDelete={noop}
    />,
  );
}

beforeEach(() => {
  resetMockBackend();
});

afterEach(() => {
  resetMockBackend();
});

describe("DeviceInspector", () => {
  it("offers Edit and Delete for a persisted Tailscale-only device", () => {
    renderInspector(
      discoveredDevice({
        id: "dev-lab-box",
        display_name: "lab-box",
        os_hint: "windows",
        default_protocol: "rdp",
        saved: true,
        pinned: true,
        ip_addresses: ["100.64.0.22"],
        endpoints: [endpoint("dev-lab-box", "tailscale", "100.64.0.22")],
      }),
    );

    expect(screen.getByRole("button", { name: "Edit" })).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Edit Device" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Save" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Save as Device" }),
    ).not.toBeInTheDocument();
  });

  it("offers Edit and Delete for a persisted mDNS-only device", () => {
    renderInspector(
      discoveredDevice({
        id: "dev-lab-nas",
        display_name: "lab-nas",
        saved: true,
        hidden: true,
        ip_addresses: ["192.0.2.80"],
        endpoints: [endpoint("dev-lab-nas", "mdns", "192.0.2.80")],
      }),
    );

    expect(
      screen.getByRole("button", { name: "Edit Device" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Save as Device" }),
    ).not.toBeInTheDocument();
  });

  it("keeps Save for an unsaved discovered machine", () => {
    renderInspector(
      discoveredDevice({
        id: "dev-discovered-box",
        display_name: "discovered-box",
        saved: false,
        ip_addresses: ["100.64.0.40"],
        endpoints: [endpoint("dev-discovered-box", "tailscale", "100.64.0.40")],
      }),
    );

    expect(screen.getByRole("button", { name: "Save" })).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Save as Device" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Edit Device" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Delete" }),
    ).not.toBeInTheDocument();
  });
});
