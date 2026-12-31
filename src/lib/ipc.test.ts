import { afterEach, describe, expect, it } from "vitest";
import { dispatchMockAppEvent, subscribeAppEvents } from "./events";
import {
  getSnapshot,
  launchDevice,
  launchRecent,
  listDevices,
  MOCK_PING,
  ping,
  resetMockBackend,
  saveSettings,
  setTailscaleApiToken,
  hasTailscaleApiToken,
  checkForUpdates,
  installUpdate,
  setMockUpdateCheckResult,
} from "./ipc";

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

  it("returns a snapshot and records a dry-run launch", async () => {
    const snapshot = await getSnapshot();
    expect(snapshot.devices).toHaveLength(3);
    expect(snapshot.hasTailscaleApiToken).toBe(false);

    const plan = await launchDevice("dev-workstation");
    expect(plan.kind).toBe("command");
    const after = await getSnapshot();
    expect(after.recents[0]?.device_id).toBe("dev-workstation");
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
