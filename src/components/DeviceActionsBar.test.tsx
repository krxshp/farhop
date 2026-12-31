import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import * as ipc from "../lib/ipc";
import {
  getSettings,
  listDevices,
  resetMockBackend,
  saveSettings,
} from "../lib/ipc";
import type { Device } from "../lib/types";
import DeviceActionsBar from "./DeviceActionsBar";

afterEach(() => {
  resetMockBackend();
  vi.restoreAllMocks();
});

async function enablePortProbing() {
  const settings = await getSettings();
  await saveSettings({ ...settings, port_probing_enabled: true });
}

function wolDevice(base: Device): Device {
  return {
    ...base,
    mac_address: "02:00:00:00:00:01",
    wol_broadcast: "192.0.2.255",
    ip_addresses: ["192.0.2.10"],
    endpoints: base.endpoints.map((endpoint) => ({
      ...endpoint,
      host: "192.0.2.10",
    })),
    online_status: "unknown",
  };
}

describe("DeviceActionsBar", () => {
  it("launches with a protocol override", async () => {
    const devices = await listDevices();
    const device = devices[0]!;
    const launch = vi.spyOn(ipc, "launchDevice");
    render(<DeviceActionsBar device={device} />);

    fireEvent.click(screen.getByRole("button", { name: "SSH" }));
    await waitFor(() => {
      expect(launch).toHaveBeenCalledWith(device.id, "ssh", null);
    });
    expect(await screen.findByText("Launched with SSH.")).toBeInTheDocument();
  });

  it("passes a host override when an address pill is selected", async () => {
    const devices = await listDevices();
    const device = {
      ...devices[0]!,
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
    };
    const launch = vi.spyOn(ipc, "launchDevice");
    render(<DeviceActionsBar device={device} />);

    fireEvent.click(screen.getByRole("button", { name: "192.0.2.10" }));
    fireEvent.click(screen.getByRole("button", { name: "Launch" }));
    await waitFor(() => {
      expect(launch).toHaveBeenCalledWith(device.id, null, "192.0.2.10");
    });
  });

  it("copies the selected address instead of the Tailscale host", async () => {
    const devices = await listDevices();
    const device = {
      ...devices[2]!,
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      endpoints: devices[2]!.endpoints.map((endpoint) => ({
        ...endpoint,
        host: "100.64.0.10",
        ssh_alias: "lab-box",
      })),
    };
    const copy = vi.spyOn(ipc, "copySshCommand");
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    render(<DeviceActionsBar device={device} />);

    fireEvent.click(screen.getByRole("button", { name: "192.0.2.10" }));
    fireEvent.click(screen.getByRole("button", { name: "Copy SSH Command" }));
    await waitFor(() => {
      expect(copy).toHaveBeenCalledWith(device.id, "192.0.2.10");
    });
  });

  it("keeps alias copy and preferred-route probe when no address is selected", async () => {
    const devices = await listDevices();
    const device = {
      ...devices[2]!,
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      endpoints: devices[2]!.endpoints.map((endpoint) => ({
        ...endpoint,
        host: "100.64.0.10",
      })),
    };
    await enablePortProbing();
    const copy = vi.spyOn(ipc, "copySshCommand");
    const probe = vi.spyOn(ipc, "probeDevicePorts");
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });
    render(<DeviceActionsBar device={device} />);

    fireEvent.click(screen.getByRole("button", { name: "Copy SSH Command" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Detect Ports" }),
    );
    await waitFor(() => {
      expect(copy).toHaveBeenCalledWith(device.id, null);
      expect(probe).toHaveBeenCalledWith(device.id, null);
    });
  });

  it("probes the selected address when Detect Ports is used", async () => {
    const devices = await listDevices();
    const device = {
      ...devices[2]!,
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      endpoints: devices[2]!.endpoints.map((endpoint) => ({
        ...endpoint,
        host: "100.64.0.10",
      })),
    };
    await enablePortProbing();
    const probe = vi.spyOn(ipc, "probeDevicePorts");
    render(<DeviceActionsBar device={device} />);

    fireEvent.click(screen.getByRole("button", { name: "192.0.2.10" }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Detect Ports" }),
    );
    await waitFor(() => {
      expect(probe).toHaveBeenCalledWith(device.id, "192.0.2.10");
    });
  });

  it("keeps Wait and Connect on the selected address", async () => {
    const devices = await listDevices();
    const device = {
      ...wolDevice(devices[2]!),
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
    };
    vi.spyOn(ipc, "sendWol").mockResolvedValue(undefined);
    const wait = vi
      .spyOn(ipc, "waitUntilDeviceReachable")
      .mockResolvedValue(true);
    vi.spyOn(ipc, "refreshDiscovery").mockResolvedValue(undefined);
    vi.spyOn(ipc, "listDevices").mockResolvedValue([device]);
    const launch = vi.spyOn(ipc, "launchDevice").mockResolvedValue({
      kind: "command",
      program: "ssh",
      args: ["192.0.2.10"],
      generated_rdp_file: null,
    });

    render(
      <DeviceActionsBar
        device={device}
        pollIntervalMs={30}
        waitTimeoutMs={5000}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "192.0.2.10" }));
    fireEvent.click(screen.getByLabelText("Wait and Connect"));
    fireEvent.click(screen.getByRole("button", { name: "Wake-on-LAN" }));

    expect(
      await screen.findByText("Device is reachable. Connecting."),
    ).toBeInTheDocument();
    expect(wait).toHaveBeenCalledWith(device.id, "192.0.2.10", 30, 30);
    expect(launch).toHaveBeenCalledWith(device.id, null, "192.0.2.10");
  });

  it("copies an SSH command and shows Copied feedback", async () => {
    const devices = await listDevices();
    const device = devices.find((item) => item.default_protocol === "ssh")!;
    const writeText = vi.fn().mockResolvedValue(undefined);
    Object.assign(navigator, { clipboard: { writeText } });

    render(<DeviceActionsBar device={device} />);
    fireEvent.click(screen.getByRole("button", { name: "Copy SSH Command" }));

    expect(
      await screen.findByRole("button", { name: "Copied!" }),
    ).toBeInTheDocument();
    expect(writeText).toHaveBeenCalledWith("ssh demo@192.0.2.40");
  });

  it("hides Copy SSH Command when the device has no SSH target", async () => {
    const devices = await listDevices();
    render(<DeviceActionsBar device={devices[0]!} />);
    expect(
      screen.queryByRole("button", { name: "Copy SSH Command" }),
    ).not.toBeInTheDocument();
  });

  it("sends Wake-on-LAN and can cancel Wait and Connect", async () => {
    const devices = await listDevices();
    const device = wolDevice(devices[2]!);
    const sendWol = vi.spyOn(ipc, "sendWol").mockResolvedValue(undefined);
    vi.spyOn(ipc, "waitUntilDeviceReachable").mockResolvedValue(false);
    vi.spyOn(ipc, "refreshDiscovery").mockResolvedValue(undefined);
    vi.spyOn(ipc, "listDevices").mockResolvedValue([device]);
    const launch = vi.spyOn(ipc, "launchDevice");

    render(
      <DeviceActionsBar
        device={device}
        pollIntervalMs={30}
        waitTimeoutMs={5000}
      />,
    );

    fireEvent.click(screen.getByLabelText("Wait and Connect"));
    fireEvent.click(screen.getByRole("button", { name: "Wake-on-LAN" }));

    expect(
      await screen.findByRole("button", { name: "Cancel Wait" }),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Cancel Wait" }));
    expect(
      await screen.findByText("Wait and Connect cancelled."),
    ).toBeInTheDocument();
    expect(sendWol).toHaveBeenCalledWith(device.id);
    expect(launch).not.toHaveBeenCalled();
  });

  it("connects when Wait and Connect sees a reachable host with unknown status", async () => {
    const devices = await listDevices();
    const device = wolDevice(devices[2]!);
    vi.spyOn(ipc, "sendWol").mockResolvedValue(undefined);
    vi.spyOn(ipc, "waitUntilDeviceReachable").mockResolvedValue(true);
    vi.spyOn(ipc, "refreshDiscovery").mockResolvedValue(undefined);
    vi.spyOn(ipc, "listDevices").mockResolvedValue([device]);
    const launch = vi.spyOn(ipc, "launchDevice").mockResolvedValue({
      kind: "command",
      program: "ssh",
      args: ["192.0.2.10"],
      generated_rdp_file: null,
    });

    render(
      <DeviceActionsBar
        device={device}
        pollIntervalMs={30}
        waitTimeoutMs={5000}
      />,
    );

    fireEvent.click(screen.getByLabelText("Wait and Connect"));
    fireEvent.click(screen.getByRole("button", { name: "Wake-on-LAN" }));

    expect(
      await screen.findByText("Device is reachable. Connecting."),
    ).toBeInTheDocument();
    expect(launch).toHaveBeenCalledWith(device.id, null, null);
    expect(device.online_status).toBe("unknown");
    expect(device.mac_address).toBe("02:00:00:00:00:01");
    expect(device.ip_addresses).toEqual(["192.0.2.10"]);
  });

  it("shows detected ports from a single-host probe", async () => {
    await enablePortProbing();
    const devices = await listDevices();
    const device = {
      ...devices[2]!,
      ip_addresses: ["192.0.2.10"],
    };
    render(<DeviceActionsBar device={device} />);
    fireEvent.click(
      await screen.findByRole("button", { name: "Detect Ports" }),
    );
    expect(await screen.findByText("SSH on port 22")).toBeInTheDocument();
  });

  it("hides Detect Ports and does not scan when LAN port probing is off", async () => {
    const devices = await listDevices();
    const device = {
      ...devices[2]!,
      ip_addresses: ["192.0.2.10"],
    };
    const probe = vi.spyOn(ipc, "probeDevicePorts");
    render(<DeviceActionsBar device={device} />);

    expect(
      screen.queryByRole("button", { name: "Detect Ports" }),
    ).not.toBeInTheDocument();
    await waitFor(() => {
      expect(
        screen.queryByRole("button", { name: "Detect Ports" }),
      ).not.toBeInTheDocument();
    });
    expect(probe).not.toHaveBeenCalled();
    expect(
      screen.queryByText("No remote ports were detected."),
    ).not.toBeInTheDocument();
    expect(screen.queryByText(/Found \d+ open port/)).not.toBeInTheDocument();
  });

  it("toggles pin and fires save and edit callbacks", async () => {
    const devices = await listDevices();
    const device = devices[2]!;
    const onSave = vi.fn();
    const onEdit = vi.fn();
    const onDeviceChange = vi.fn();
    render(
      <DeviceActionsBar
        device={device}
        onSave={onSave}
        onEdit={onEdit}
        onDeviceChange={onDeviceChange}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Pin" }));
    await waitFor(() => {
      expect(onDeviceChange).toHaveBeenCalledWith(
        expect.objectContaining({ id: device.id, pinned: true }),
      );
    });
    fireEvent.click(screen.getByRole("button", { name: "Save" }));
    fireEvent.click(screen.getByRole("button", { name: "Edit" }));
    expect(onSave).toHaveBeenCalledWith(device);
    expect(onEdit).toHaveBeenCalledWith(device);
  });
});
