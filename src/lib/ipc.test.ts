import { afterEach, describe, expect, it } from "vitest";
import { dispatchMockAppEvent, subscribeAppEvents } from "./events";
import {
  getSettings,
  getSnapshot,
  launchDevice,
  launchDirectQuery,
  launchRecent,
  listDevices,
  MOCK_PING,
  ping,
  resetMockBackend,
  saveSettings,
  setTailscaleApiToken,
  clearTailscaleApiToken,
  hasTailscaleApiToken,
  checkForUpdates,
  installUpdate,
  setMockUpdateCheckResult,
  upsertDevice,
  copySshCommand,
  probeDevicePorts,
  seedMockDevice,
} from "./ipc";
import type { Device } from "./types";

afterEach(() => {
  resetMockBackend();
});

describe("ping", () => {
  it("returns a deterministic mock outside Tauri", async () => {
    await expect(ping()).resolves.toEqual(MOCK_PING);
  });
});

describe("mock backend", () => {
  it("returns synthetic devices with RFC example addresses", async () => {
    const devices = await listDevices();
    expect(devices.map((item) => item.display_name)).toEqual([
      "workstation",
      "mac-studio",
      "homelab-vm",
    ]);
    expect(devices[0]?.ip_addresses).toEqual(["100.64.0.10"]);
    expect(devices[1]?.ip_addresses).toEqual(["192.0.2.25"]);
  });

  it("copies and probes the selected synthetic address", async () => {
    const devices = await listDevices();
    const base = devices[2]!;
    seedMockDevice({
      ...base,
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      endpoints: base.endpoints.map((endpoint) => ({
        ...endpoint,
        host: "100.64.0.10",
        ssh_alias: "lab-box",
      })),
    });

    await expect(copySshCommand(base.id)).resolves.toBe("ssh demo@lab-box");
    await expect(copySshCommand(base.id, "192.0.2.10")).resolves.toBe(
      "ssh demo@192.0.2.10",
    );
    await expect(copySshCommand(base.id, "100.64.0.10")).resolves.toBe(
      "ssh demo@100.64.0.10",
    );
    await expect(probeDevicePorts(base.id, "192.0.2.10")).rejects.toThrow(
      "Port probing is off",
    );
    const settings = await getSettings();
    await saveSettings({ ...settings, port_probing_enabled: true });
    await expect(probeDevicePorts(base.id, "192.0.2.10")).resolves.toEqual([
      { port: 22, protocol: "ssh" },
    ]);
  });

  it("returns no SSH command when the machine has no SSH endpoint", async () => {
    const devices = await listDevices();
    const workstation = devices[0]!;
    await expect(copySshCommand(workstation.id)).resolves.toBeNull();
    await expect(
      copySshCommand(workstation.id, "192.0.2.10"),
    ).resolves.toBeNull();
    await expect(copySshCommand(devices[1]!.id)).resolves.toBeNull();
  });

  it("returns a snapshot and records a dry-run launch", async () => {
    const snapshot = await getSnapshot();
    expect(snapshot.devices).toHaveLength(3);
    expect(snapshot.hasTailscaleApiToken).toBe(false);

    const plan = await launchDevice("dev-workstation");
    expect(plan.kind).toBe("command");
    const after = await getSnapshot();
    expect(after.recents[0]?.device_id).toBe("dev-workstation");
  });

  it("does not launch a hidden machine from an exact name query", async () => {
    const hidden: Device = {
      id: "dev-hidden-peer",
      nickname: "hidden-peer",
      display_name: "hidden-peer",
      os_hint: "linux",
      default_protocol: "ssh",
      pinned: false,
      hidden: true,
      mac_address: null,
      wol_broadcast: null,
      notes: null,
      endpoints: [
        {
          id: "dev-hidden-peer-ssh",
          device_id: "dev-hidden-peer",
          protocol: "ssh",
          host: "192.0.2.10",
          port: 22,
          username: "demo",
          rdp_file_path: null,
          rustdesk_id: null,
          anydesk_id: null,
          custom_url: null,
          ssh_alias: "hidden-peer-ssh",
          source: "manual",
          source_key: null,
          is_primary: true,
        },
      ],
      tags: ["lab"],
      online_status: "unknown",
      ip_addresses: ["192.0.2.10"],
      created_at: 1,
      updated_at: 1,
    };
    await upsertDevice(hidden);
    await expect(launchDirectQuery("hidden-peer", "ssh")).rejects.toThrow(
      "That query is not a known device or connection target.",
    );
    await expect(launchDirectQuery("hidden-peer-ssh", "ssh")).rejects.toThrow(
      "That query is not a known device or connection target.",
    );
    const snapshot = await getSnapshot();
    expect(snapshot.recents.map((item) => item.device_id)).toEqual([
      "dev-workstation",
    ]);
    expect(snapshot.recents[0]?.label).toBe("workstation");

    await launchDirectQuery("192.0.2.10", "ssh");
    const afterAddress = await getSnapshot();
    expect(afterAddress.recents[0]?.device_id).toBeNull();
    expect(afterAddress.recents[0]?.label).toBe("192.0.2.10");

    await launchDirectQuery("ssh://alex@192.0.2.10");
    const afterUrl = await getSnapshot();
    expect(afterUrl.recents[0]?.device_id).toBeNull();
    expect(afterUrl.recents[0]?.label).toBe("ssh://alex@192.0.2.10");
  });

  it("launches a visible machine from an SSH alias query", async () => {
    const visible: Device = {
      id: "dev-lab-jump",
      nickname: "jump-box",
      display_name: "Jump Box",
      os_hint: "linux",
      default_protocol: "ssh",
      pinned: false,
      hidden: false,
      mac_address: null,
      wol_broadcast: null,
      notes: null,
      endpoints: [
        {
          id: "dev-lab-jump-ssh",
          device_id: "dev-lab-jump",
          protocol: "ssh",
          host: "192.0.2.20",
          port: 22,
          username: "demo",
          rdp_file_path: null,
          rustdesk_id: null,
          anydesk_id: null,
          custom_url: null,
          ssh_alias: "lab-jump",
          source: "ssh_config",
          source_key: "lab-jump",
          is_primary: true,
        },
      ],
      tags: ["lab"],
      online_status: "unknown",
      ip_addresses: ["192.0.2.20"],
      created_at: 1,
      updated_at: 1,
    };
    await upsertDevice(visible);
    await launchDirectQuery("lab-jump", "ssh");
    const snapshot = await getSnapshot();
    expect(snapshot.recents[0]?.device_id).toBe("dev-lab-jump");
    expect(snapshot.recents[0]?.label).toBe("Jump Box");
  });

  it("relaunches a recorded recent by id", async () => {
    await launchDevice("dev-workstation", "rdp", "100.64.0.10");
    const snapshot = await getSnapshot();
    const recentId = snapshot.recents[0]?.id;
    expect(recentId).toBeTruthy();
    await expect(launchRecent(recentId!)).resolves.toMatchObject({
      kind: "command",
    });
  });

  it("stores a token flag without exposing the token", async () => {
    await setTailscaleApiToken("tskey-example");
    await expect(hasTailscaleApiToken()).resolves.toBe(true);
    const snapshot = await getSnapshot();
    expect(snapshot.hasTailscaleApiToken).toBe(true);
    expect(JSON.stringify(snapshot)).not.toContain("tskey-example");
  });

  it("adds and removes the synthetic API machine when the token changes", async () => {
    const settings = await getSnapshot().then((item) => item.settings);
    await saveSettings({ ...settings, tailscale_api_enabled: true });
    await setTailscaleApiToken("tskey-example");
    const withToken = await listDevices();
    expect(withToken.map((item) => item.display_name)).toContain("lab-jump");
    expect(
      withToken.find((item) => item.display_name === "lab-jump")?.ip_addresses,
    ).toEqual(["192.0.2.10"]);

    await clearTailscaleApiToken();
    const afterClear = await listDevices();
    expect(afterClear.map((item) => item.display_name)).not.toContain(
      "lab-jump",
    );
  });

  it("persists settings in the mock store", async () => {
    const settings = await getSnapshot().then((item) => item.settings);
    const saved = await saveSettings({ ...settings, theme: "dark" });
    expect(saved.theme).toBe("dark");
  });

  it("returns deterministic update results outside Tauri", async () => {
    await expect(checkForUpdates(true)).resolves.toMatchObject({
      status: "up_to_date",
      current_version: "0.1.0",
    });

    const settings = await getSnapshot().then((item) => item.settings);
    await saveSettings({ ...settings, auto_update_enabled: false });
    await expect(checkForUpdates(false)).resolves.toMatchObject({
      status: "disabled",
    });
    await expect(checkForUpdates(true)).resolves.toMatchObject({
      status: "up_to_date",
    });

    setMockUpdateCheckResult({
      status: "available",
      current_version: "0.1.0",
      available_version: "0.2.0",
      notes: "Demo notes",
      message: "Farhop 0.2.0 is available.",
    });
    await expect(installUpdate()).resolves.toMatchObject({
      status: "available",
      available_version: "0.2.0",
    });
  });
});

describe("subscribeAppEvents", () => {
  it("dispatches mock events outside Tauri", async () => {
    const seen: string[] = [];
    const unsubscribe = await subscribeAppEvents({
      "farhop://navigate": (section) => {
        seen.push(section);
      },
    });
    dispatchMockAppEvent("farhop://navigate", "settings");
    unsubscribe();
    dispatchMockAppEvent("farhop://navigate", "devices");
    expect(seen).toEqual(["settings"]);
  });
});
