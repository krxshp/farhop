import {
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dispatchMockAppEvent } from "../../lib/events";
import {
  getSettings,
  getSnapshot,
  hasTailscaleApiToken,
  launchDevice,
  listDevices,
  resetMockBackend,
  seedMockDevice,
  upsertDevice,
} from "../../lib/ipc";
import { persistOnboardingDismissed } from "../../lib/onboarding";
import type { Device } from "../../lib/types";
import MainWindow from "./MainWindow";

async function waitForDistinctRecentIds(): Promise<void> {
  await new Promise((resolve) => {
    setTimeout(resolve, 2);
  });
}

function extraDevice(overrides: Partial<Device> & Pick<Device, "id">): Device {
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

async function renderMainWindow() {
  render(<MainWindow />);
  await screen.findByTestId("main-window");
  await screen.findByText("workstation");
}

beforeEach(() => {
  resetMockBackend();
  persistOnboardingDismissed();
  Object.assign(navigator, {
    clipboard: {
      writeText: vi.fn().mockResolvedValue(undefined),
    },
  });
  vi.spyOn(window, "confirm").mockReturnValue(true);
});

afterEach(() => {
  resetMockBackend();
  window.localStorage.clear();
  vi.restoreAllMocks();
});

describe("MainWindow", () => {
  it("exposes accessible landmarks for the library, list, and inspector", async () => {
    await renderMainWindow();

    expect(
      screen.getByRole("navigation", { name: "Machine library" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("main")).toBeInTheDocument();
    expect(
      screen.getByRole("listbox", { name: "Devices" }),
    ).toBeInTheDocument();
    expect(screen.getAllByRole("option").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("option", { name: /workstation/i }));
    expect(
      await screen.findByRole("complementary", { name: "Device inspector" }),
    ).toBeInTheDocument();
  });

  it("filters the list from sidebar views, sources, and tags", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-office-nas",
        display_name: "office-nas",
        tags: ["nas"],
        endpoints: [
          {
            id: "ep-nas-ssh",
            device_id: "dev-office-nas",
            protocol: "ssh",
            host: "192.0.2.80",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "office-nas.local",
            is_primary: true,
          },
        ],
        ip_addresses: ["192.0.2.80"],
        online_status: "online",
      }),
    );
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Pinned" }));
    expect(screen.getByText("workstation")).toBeInTheDocument();
    expect(screen.getByText("mac-studio")).toBeInTheDocument();
    expect(screen.queryByText("homelab-vm")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "All Machines" }));
    fireEvent.click(
      screen.getByRole("button", { name: "Local Network (mDNS)" }),
    );
    expect(await screen.findByText("office-nas")).toBeInTheDocument();
    expect(screen.queryByText("workstation")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "nas" }));
    expect(screen.getByText("office-nas")).toBeInTheDocument();
    expect(screen.queryByText("mac-studio")).not.toBeInTheDocument();
  });

  it("hides recents for hidden machines unless Show hidden machines is on", async () => {
    const { launchDevice, launchDirectQuery } = await import("../../lib/ipc");
    await upsertDevice(
      extraDevice({
        id: "dev-hidden-peer",
        display_name: "hidden-peer",
        nickname: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-hidden-peer-ssh",
            device_id: "dev-hidden-peer",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "hidden-peer.local",
            is_primary: true,
          },
        ],
      }),
    );
    await launchDevice("dev-hidden-peer", "ssh");
    await launchDirectQuery("192.0.2.10", "ssh");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    expect(await screen.findByTestId("recents-list")).toBeInTheDocument();
    expect(screen.getByTestId("sidebar-recents")).toBeInTheDocument();
    expect(screen.queryByText("hidden-peer")).not.toBeInTheDocument();
    expect(screen.getAllByText("192.0.2.10").length).toBeGreaterThan(0);

    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    expect(screen.getAllByText("hidden-peer").length).toBeGreaterThan(0);
    expect(screen.getAllByText("192.0.2.10").length).toBeGreaterThan(0);
  });

  it("reloads recents after a Quick Switcher or tray launch", async () => {
    const { launchDevice, launchDirectQuery, launchRecent } =
      await import("../../lib/ipc");
    await upsertDevice(
      extraDevice({
        id: "dev-lab-jump",
        display_name: "lab-jump",
        nickname: "lab-jump",
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-jump-ssh",
            device_id: "dev-lab-jump",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "alex",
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
      }),
    );
    await renderMainWindow();
    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    expect(await screen.findByTestId("recents-list")).toBeInTheDocument();
    expect(screen.queryByText("lab-jump")).not.toBeInTheDocument();

    await launchDevice("dev-lab-jump", "ssh");
    expect(screen.queryByText("lab-jump")).not.toBeInTheDocument();

    let snapshot = await getSnapshot();
    dispatchMockAppEvent("farhop://devices-updated", snapshot.devices);
    dispatchMockAppEvent("farhop://status-updated", snapshot.providers);
    expect((await screen.findAllByText("lab-jump")).length).toBeGreaterThan(0);

    await waitForDistinctRecentIds();
    await launchDirectQuery("192.0.2.10", "ssh");
    snapshot = await getSnapshot();
    dispatchMockAppEvent("farhop://devices-updated", snapshot.devices);
    dispatchMockAppEvent("farhop://status-updated", snapshot.providers);
    await waitFor(() => {
      expect(screen.getAllByText("192.0.2.10").length).toBeGreaterThan(0);
    });

    await waitForDistinctRecentIds();
    await launchRecent(snapshot.recents[0]!.id);
    snapshot = await getSnapshot();
    dispatchMockAppEvent("farhop://devices-updated", snapshot.devices);
    expect((await screen.findAllByText("lab-jump")).length).toBeGreaterThan(0);
    expect(screen.getAllByText("192.0.2.10").length).toBeGreaterThan(0);
  });

  it("keeps hidden recents hidden after a launch refresh unless Show hidden machines is on", async () => {
    const { launchDevice, launchDirectQuery } = await import("../../lib/ipc");
    await upsertDevice(
      extraDevice({
        id: "dev-lab-jump",
        display_name: "lab-jump",
        nickname: "lab-jump",
        hidden: true,
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-jump-ssh",
            device_id: "dev-lab-jump",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "alex",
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
      }),
    );
    await renderMainWindow();
    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    expect(await screen.findByTestId("recents-list")).toBeInTheDocument();

    await launchDevice("dev-lab-jump", "ssh");
    await waitForDistinctRecentIds();
    await launchDirectQuery("192.0.2.10", "ssh");
    const snapshot = await getSnapshot();
    dispatchMockAppEvent("farhop://devices-updated", snapshot.devices);
    dispatchMockAppEvent("farhop://status-updated", snapshot.providers);

    await waitFor(() => {
      expect(screen.getAllByText("192.0.2.10").length).toBeGreaterThan(0);
    });
    expect(screen.queryByText("lab-jump")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    expect((await screen.findAllByText("lab-jump")).length).toBeGreaterThan(0);
    expect(screen.getAllByText("192.0.2.10").length).toBeGreaterThan(0);
  });

  it("shows recents with launch, save, remove, and clear actions", async () => {
    await renderMainWindow();
    fireEvent.click(screen.getByRole("button", { name: "Recents" }));

    expect(await screen.findByTestId("recents-list")).toBeInTheDocument();
    expect(screen.getAllByText("workstation").length).toBeGreaterThan(0);
    expect(screen.getByTestId("sidebar-recents")).toBeInTheDocument();

    fireEvent.click(screen.getAllByRole("button", { name: "Remove" })[0]!);
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents).toHaveLength(0);
    });
  });

  it("relaunches a discovered recent through the recorded target", async () => {
    await upsertDevice(
      extraDevice({
        id: "discovered:tailscale:node-lab",
        display_name: "lab-node",
        nickname: "lab-node",
        default_protocol: "ssh",
        ip_addresses: ["100.64.0.10", "192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-node-ssh",
            device_id: "discovered:tailscale:node-lab",
            protocol: "ssh",
            host: "100.64.0.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-lab",
            is_primary: true,
          },
        ],
      }),
    );
    const { launchDevice, launchRecent } = await import("../../lib/ipc");
    await launchDevice("discovered:tailscale:node-lab", "ssh", "192.0.2.10");
    const launched = await getSnapshot();
    expect(launched.recents[0]?.device_id).toBe(
      "discovered:tailscale:node-lab",
    );
    expect(launched.recents[0]?.target_key).toBe("ssh:192.0.2.10");
    await launchRecent(launched.recents[0]!.id);
    await renderMainWindow();
    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    expect(await screen.findByTestId("recents-list")).toBeInTheDocument();
    expect(screen.getAllByText("lab-node").length).toBeGreaterThan(0);
  });

  it("filters Recents from the Search machines box", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        default_protocol: "ssh",
        ip_addresses: ["100.64.0.22"],
        endpoints: [
          {
            id: "ep-lab-box-ssh",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "100.64.0.22",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await upsertDevice(
      extraDevice({
        id: "dev-office-nas",
        nickname: "office-nas",
        display_name: "office-nas",
        default_protocol: "rdp",
        os_hint: "windows",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-office-nas-rdp",
            device_id: "dev-office-nas",
            protocol: "rdp",
            host: "192.0.2.10",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await launchDevice("dev-lab-box");
    await launchDevice("dev-office-nas");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    const recentsList = await screen.findByTestId("recents-list");
    const sidebarRecents = await screen.findByTestId("sidebar-recents");
    expect(recentsList).toHaveTextContent("lab-box");
    expect(recentsList).toHaveTextContent("office-nas");
    expect(recentsList).toHaveTextContent("workstation");
    expect(sidebarRecents).toHaveTextContent("lab-box");
    expect(sidebarRecents).toHaveTextContent("office-nas");
    expect(sidebarRecents).toHaveTextContent("workstation");

    const search = screen.getByRole("searchbox", { name: "Search machines" });
    fireEvent.change(search, { target: { value: "lab-box" } });
    expect(recentsList).toHaveTextContent("lab-box");
    expect(recentsList).not.toHaveTextContent("office-nas");
    expect(recentsList).not.toHaveTextContent("workstation");
    expect(sidebarRecents).toHaveTextContent("lab-box");
    expect(sidebarRecents).not.toHaveTextContent("office-nas");
    expect(sidebarRecents).not.toHaveTextContent("workstation");

    fireEvent.change(search, { target: { value: "192.0.2.10" } });
    expect(recentsList).toHaveTextContent("office-nas");
    expect(recentsList).not.toHaveTextContent("lab-box");
    expect(sidebarRecents).toHaveTextContent("office-nas");
    expect(sidebarRecents).not.toHaveTextContent("lab-box");

    fireEvent.change(search, { target: { value: "RDP" } });
    expect(recentsList).toHaveTextContent("workstation");
    expect(recentsList).toHaveTextContent("office-nas");
    expect(recentsList).not.toHaveTextContent("lab-box");

    fireEvent.change(search, { target: { value: "" } });
    expect(recentsList).toHaveTextContent("lab-box");
    expect(recentsList).toHaveTextContent("office-nas");
    expect(recentsList).toHaveTextContent("workstation");
    expect(sidebarRecents).toHaveTextContent("lab-box");
    expect(sidebarRecents).toHaveTextContent("office-nas");
    expect(sidebarRecents).toHaveTextContent("workstation");
  });

  it("keeps hidden recents hidden while Search machines filters Recents", async () => {
    const { launchDirectQuery } = await import("../../lib/ipc");
    await upsertDevice(
      extraDevice({
        id: "dev-hidden-peer",
        display_name: "hidden-peer",
        nickname: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-hidden-peer-ssh",
            device_id: "dev-hidden-peer",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "hidden-peer.local",
            is_primary: true,
          },
        ],
      }),
    );
    await launchDevice("dev-hidden-peer", "ssh");
    await launchDirectQuery("192.0.2.10", "ssh");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    const recentsList = await screen.findByTestId("recents-list");
    const sidebarRecents = await screen.findByTestId("sidebar-recents");
    const search = screen.getByRole("searchbox", { name: "Search machines" });

    expect(recentsList).not.toHaveTextContent("hidden-peer");
    expect(recentsList).toHaveTextContent("192.0.2.10");
    expect(sidebarRecents).not.toHaveTextContent("hidden-peer");
    expect(sidebarRecents).toHaveTextContent("192.0.2.10");

    fireEvent.change(search, { target: { value: "192.0.2.10" } });
    expect(recentsList).not.toHaveTextContent("hidden-peer");
    expect(recentsList).toHaveTextContent("192.0.2.10");
    expect(sidebarRecents).not.toHaveTextContent("hidden-peer");
    expect(sidebarRecents).toHaveTextContent("192.0.2.10");

    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    fireEvent.change(search, { target: { value: "hidden-peer" } });
    expect(recentsList).toHaveTextContent("hidden-peer");
    expect(sidebarRecents).toHaveTextContent("hidden-peer");
  });

  it("moves through visible recents with arrows and relaunches with Enter", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-box-ssh",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await upsertDevice(
      extraDevice({
        id: "dev-office-nas",
        nickname: "office-nas",
        display_name: "office-nas",
        default_protocol: "rdp",
        os_hint: "windows",
        ip_addresses: ["192.0.2.20"],
        endpoints: [
          {
            id: "ep-office-nas-rdp",
            device_id: "dev-office-nas",
            protocol: "rdp",
            host: "192.0.2.20",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await launchDevice("dev-lab-box");
    await waitForDistinctRecentIds();
    await launchDevice("dev-office-nas");
    const ipc = await import("../../lib/ipc");
    const relaunch = vi.spyOn(ipc, "launchRecent");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    const recentsList = await screen.findByTestId("recents-list");
    const shell = screen.getByTestId("main-window");
    const labRecent = (await getSnapshot()).recents.find(
      (item) => item.device_id === "dev-lab-box",
    );
    expect(labRecent?.target_key).toBe("ssh:192.0.2.10");

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    expect(
      within(recentsList).getByRole("option", { name: /office-nas/i }),
    ).toHaveAttribute("aria-selected", "true");

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    expect(
      within(recentsList).getByRole("option", { name: /lab-box/i }),
    ).toHaveAttribute("aria-selected", "true");

    fireEvent.keyDown(shell, { key: "ArrowUp" });
    expect(
      within(recentsList).getByRole("option", { name: /office-nas/i }),
    ).toHaveAttribute("aria-selected", "true");

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    fireEvent.keyDown(shell, { key: "Enter" });
    await waitFor(() => {
      expect(relaunch).toHaveBeenCalledWith(labRecent!.id);
    });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBe("dev-lab-box");
      expect(snapshot.recents[0]?.target_key).toBe("ssh:192.0.2.10");
    });
  });

  it("keeps Recents arrows and Enter on the Search machines filter", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-box-ssh",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await upsertDevice(
      extraDevice({
        id: "dev-office-nas",
        nickname: "office-nas",
        display_name: "office-nas",
        default_protocol: "rdp",
        os_hint: "windows",
        ip_addresses: ["192.0.2.20"],
        endpoints: [
          {
            id: "ep-office-nas-rdp",
            device_id: "dev-office-nas",
            protocol: "rdp",
            host: "192.0.2.20",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await launchDevice("dev-lab-box");
    await waitForDistinctRecentIds();
    await launchDevice("dev-office-nas");
    const ipc = await import("../../lib/ipc");
    const relaunch = vi.spyOn(ipc, "launchRecent");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    const recentsList = await screen.findByTestId("recents-list");
    const shell = screen.getByTestId("main-window");
    const search = screen.getByRole("searchbox", { name: "Search machines" });
    const labRecent = (await getSnapshot()).recents.find(
      (item) => item.device_id === "dev-lab-box",
    );

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    expect(
      within(recentsList).getByRole("option", { name: /office-nas/i }),
    ).toHaveAttribute("aria-selected", "true");

    fireEvent.change(search, { target: { value: "lab-box" } });
    expect(recentsList).toHaveTextContent("lab-box");
    expect(recentsList).not.toHaveTextContent("office-nas");
    expect(
      within(recentsList).queryByRole("option", { name: /office-nas/i }),
    ).not.toBeInTheDocument();

    const before = await getSnapshot();
    fireEvent.keyDown(shell, { key: "Enter" });
    await Promise.resolve();
    await Promise.resolve();
    expect(relaunch).not.toHaveBeenCalled();
    expect((await getSnapshot()).recents[0]?.device_id).toBe(
      before.recents[0]?.device_id,
    );

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    expect(
      within(recentsList).getByRole("option", { name: /lab-box/i }),
    ).toHaveAttribute("aria-selected", "true");
    fireEvent.keyDown(search, { key: "Enter" });
    await waitFor(() => {
      expect(relaunch).toHaveBeenCalledWith(labRecent!.id);
    });
  });

  it("skips hidden recents with arrows unless Show hidden machines is on", async () => {
    const { launchDirectQuery } = await import("../../lib/ipc");
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-box-ssh",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "manual",
            source_key: null,
            is_primary: true,
          },
        ],
      }),
    );
    await upsertDevice(
      extraDevice({
        id: "dev-hidden-peer",
        display_name: "hidden-peer",
        nickname: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.30"],
        endpoints: [
          {
            id: "ep-hidden-peer-ssh",
            device_id: "dev-hidden-peer",
            protocol: "ssh",
            host: "192.0.2.30",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "hidden-peer.local",
            is_primary: true,
          },
        ],
      }),
    );
    await launchDevice("dev-lab-box");
    await waitForDistinctRecentIds();
    await launchDevice("dev-hidden-peer", "ssh");
    await waitForDistinctRecentIds();
    await launchDirectQuery("192.0.2.10", "ssh");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "Recents" }));
    const recentsList = await screen.findByTestId("recents-list");
    const shell = screen.getByTestId("main-window");
    expect(recentsList).not.toHaveTextContent("hidden-peer");

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    const firstVisible = within(recentsList)
      .getAllByRole("option")
      .find((item) => item.getAttribute("aria-selected") === "true");
    expect(firstVisible).toBeTruthy();
    expect(firstVisible).not.toHaveTextContent("hidden-peer");

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    fireEvent.keyDown(shell, { key: "ArrowDown" });
    fireEvent.keyDown(shell, { key: "ArrowDown" });
    const afterWrap = within(recentsList)
      .getAllByRole("option")
      .find((item) => item.getAttribute("aria-selected") === "true");
    expect(afterWrap).toBeTruthy();
    expect(afterWrap).not.toHaveTextContent("hidden-peer");
    expect(
      within(recentsList).queryByRole("option", { name: /hidden-peer/i }),
    ).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    expect(
      await within(recentsList).findByRole("option", { name: /hidden-peer/i }),
    ).toBeInTheDocument();
    fireEvent.keyDown(shell, { key: "ArrowUp" });
    const selectedAfterShow = within(recentsList)
      .getAllByRole("option")
      .find((item) => item.getAttribute("aria-selected") === "true");
    expect(selectedAfterShow).toBeTruthy();
  });

  it("filters with search and inspects addresses and endpoints", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        os_hint: "windows",
        default_protocol: "rdp",
        tags: ["lab"],
        ip_addresses: ["100.64.0.22", "192.0.2.22"],
        endpoints: [
          {
            id: "ep-lab-rdp",
            device_id: "dev-lab-box",
            protocol: "rdp",
            host: "100.64.0.22",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-lab-box",
            is_primary: true,
          },
          {
            id: "ep-lab-ssh",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "192.0.2.22",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "lab-box.local",
            is_primary: false,
          },
        ],
        notes: "Synthetic lab machine",
        online_status: "online",
      }),
    );
    await renderMainWindow();

    fireEvent.change(
      screen.getByRole("searchbox", { name: "Search machines" }),
      {
        target: { value: "lab-box" },
      },
    );
    expect(screen.getByText("lab-box")).toBeInTheDocument();
    expect(screen.queryByText("workstation")).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("option", { name: /lab-box/i }));
    const inspector = await screen.findByRole("complementary", {
      name: "Device inspector",
    });
    expect(inspector).toHaveTextContent("100.64.0.22");
    expect(inspector).toHaveTextContent("192.0.2.22");
    expect(inspector).toHaveTextContent("Tailscale");
    expect(inspector).toHaveTextContent("LAN");
    expect(inspector).toHaveTextContent("RDP");
    expect(inspector).toHaveTextContent("SSH");
    expect(inspector).toHaveTextContent("Synthetic lab machine");
  });

  it("opens the add and edit device modals and saves a device", async () => {
    await renderMainWindow();

    fireEvent.click(screen.getByRole("button", { name: "+ Add Device" }));
    expect(
      await screen.findByRole("heading", { name: "Add Device" }),
    ).toBeInTheDocument();

    fireEvent.change(screen.getByLabelText("Display Name"), {
      target: { value: "Lab Printer" },
    });
    fireEvent.change(screen.getByLabelText("Nickname"), {
      target: { value: "printer" },
    });
    fireEvent.change(screen.getByLabelText("RDP Host"), {
      target: { value: "192.0.2.55" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));

    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(await screen.findByText("printer")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("option", { name: /workstation/i }));
    fireEvent.click(await screen.findByRole("button", { name: "Edit Device" }));
    expect(
      await screen.findByRole("heading", { name: "Edit Device" }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Display Name"), {
      target: { value: "Renamed Workstation" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));
    await waitFor(() => {
      expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    });
    expect(await screen.findByText("Renamed Workstation")).toBeInTheDocument();
  });

  it("launches, pins, hides, splits, and navigates from app events", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-merged-node",
        display_name: "merged-node",
        nickname: "merged-node",
        tags: ["lab"],
        ip_addresses: ["100.64.0.30", "192.0.2.30"],
        endpoints: [
          {
            id: "ep-merged-ts",
            device_id: "dev-merged-node",
            protocol: "ssh",
            host: "100.64.0.30",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-merged",
            is_primary: true,
          },
          {
            id: "ep-merged-mdns",
            device_id: "dev-merged-node",
            protocol: "ssh",
            host: "192.0.2.30",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "merged-node.local",
            is_primary: false,
          },
        ],
        online_status: "online",
      }),
    );
    await upsertDevice(
      extraDevice({
        id: "dev-hidden-peer",
        display_name: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.90"],
        endpoints: [
          {
            id: "ep-hidden",
            device_id: "dev-hidden-peer",
            protocol: "ssh",
            host: "192.0.2.90",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "hidden-peer.local",
            is_primary: true,
          },
        ],
      }),
    );
    await renderMainWindow();

    fireEvent.click(screen.getByRole("option", { name: /workstation/i }));
    fireEvent.click(screen.getAllByRole("button", { name: "Connect" })[0]!);
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBe("dev-workstation");
    });

    fireEvent.click(await screen.findByRole("button", { name: "Unpin" }));
    await waitFor(async () => {
      const devices = await listDevices();
      expect(
        devices.find((item) => item.id === "dev-workstation")?.pinned,
      ).toBe(false);
    });

    fireEvent.click(screen.getByRole("option", { name: /homelab-vm/i }));
    fireEvent.click(await screen.findByRole("button", { name: "Hide" }));
    await waitFor(() => {
      expect(
        screen.queryByRole("option", { name: /homelab-vm/i }),
      ).not.toBeInTheDocument();
    });

    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    expect(await screen.findByText("hidden-peer")).toBeInTheDocument();
    expect(screen.getAllByText("homelab-vm").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("option", { name: /merged-node/i }));
    fireEvent.click(
      await screen.findByRole("button", { name: "Unlink / Split LAN" }),
    );
    expect(
      await screen.findByText("Split the merged source from this device."),
    ).toBeInTheDocument();

    dispatchMockAppEvent("farhop://navigate", "settings");
    expect(await screen.findByTestId("settings-view")).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "Back to Machines" }),
    ).toBeInTheDocument();

    dispatchMockAppEvent("farhop://navigate", "device:dev-mac-studio");
    expect(
      await screen.findByRole("complementary", { name: "Device inspector" }),
    ).toHaveTextContent("mac-studio");

    dispatchMockAppEvent("farhop://navigate", "add");
    expect(
      await screen.findByRole("heading", { name: "Add Device" }),
    ).toBeInTheDocument();
  });

  it("does not connect a machine after search filters it out of the list", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        os_hint: "windows",
        default_protocol: "rdp",
        ip_addresses: ["100.64.0.22"],
        endpoints: [
          {
            id: "ep-lab-rdp",
            device_id: "dev-lab-box",
            protocol: "rdp",
            host: "100.64.0.22",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-lab-box",
            is_primary: true,
          },
        ],
        online_status: "online",
      }),
    );
    await renderMainWindow();
    const shell = screen.getByTestId("main-window");

    fireEvent.change(
      screen.getByRole("searchbox", { name: "Search machines" }),
      { target: { value: "lab-box" } },
    );
    fireEvent.click(screen.getByRole("option", { name: /lab-box/i }));
    expect(
      await screen.findByRole("complementary", { name: "Device inspector" }),
    ).toHaveTextContent("lab-box");

    fireEvent.change(
      screen.getByRole("searchbox", { name: "Search machines" }),
      { target: { value: "no-such-machine" } },
    );
    await waitFor(() => {
      expect(
        screen.queryByRole("complementary", { name: "Device inspector" }),
      ).not.toBeInTheDocument();
    });
    expect(
      screen.queryByRole("option", { name: /lab-box/i }),
    ).not.toBeInTheDocument();

    const before = await getSnapshot();
    fireEvent.keyDown(shell, { key: "Enter" });
    fireEvent.keyDown(
      screen.getByRole("searchbox", { name: "Search machines" }),
      {
        key: "Enter",
      },
    );
    await Promise.resolve();
    await Promise.resolve();
    const after = await getSnapshot();
    expect(after.recents[0]?.device_id).toBe(before.recents[0]?.device_id);
    expect(after.recents[0]?.launched_at).toBe(before.recents[0]?.launched_at);
    expect(
      after.recents.some((recent) => recent.device_id === "dev-lab-box"),
    ).toBe(false);
  });

  it("does not connect a hidden machine that left the visible list", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-hidden-peer",
        display_name: "hidden-peer",
        nickname: "hidden-peer",
        ip_addresses: ["192.0.2.90"],
        endpoints: [
          {
            id: "ep-hidden",
            device_id: "dev-hidden-peer",
            protocol: "ssh",
            host: "192.0.2.90",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "hidden-peer.local",
            is_primary: true,
          },
        ],
      }),
    );
    await renderMainWindow();
    const shell = screen.getByTestId("main-window");

    fireEvent.click(screen.getByRole("option", { name: /hidden-peer/i }));
    expect(
      await screen.findByRole("complementary", { name: "Device inspector" }),
    ).toHaveTextContent("hidden-peer");

    fireEvent.click(await screen.findByRole("button", { name: "Hide" }));
    await waitFor(() => {
      expect(
        screen.queryByRole("option", { name: /hidden-peer/i }),
      ).not.toBeInTheDocument();
    });
    await waitFor(() => {
      expect(
        screen.queryByRole("complementary", { name: "Device inspector" }),
      ).not.toBeInTheDocument();
    });

    const before = await getSnapshot();
    fireEvent.keyDown(shell, { key: "Enter" });
    await Promise.resolve();
    await Promise.resolve();
    const after = await getSnapshot();
    expect(after.recents[0]?.device_id).toBe(before.recents[0]?.device_id);
    expect(
      after.recents.some((recent) => recent.device_id === "dev-hidden-peer"),
    ).toBe(false);
  });

  it("connects the selected visible machine with Enter", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        nickname: "lab-box",
        display_name: "lab-box",
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.22"],
        endpoints: [
          {
            id: "ep-lab-ssh",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "192.0.2.22",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "lab-box.local",
            is_primary: true,
          },
        ],
      }),
    );
    await renderMainWindow();
    const shell = screen.getByTestId("main-window");

    fireEvent.click(screen.getByRole("option", { name: /lab-box/i }));
    expect(
      await screen.findByRole("complementary", { name: "Device inspector" }),
    ).toBeInTheDocument();

    fireEvent.keyDown(shell, { key: "Enter" });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBe("dev-lab-box");
    });
  });

  it("shows sidebar source counts for reconciled machines, not provider totals", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-box",
        display_name: "lab-box",
        os_hint: "windows",
        default_protocol: "rdp",
        ip_addresses: ["100.64.0.22", "192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-box-ts",
            device_id: "dev-lab-box",
            protocol: "rdp",
            host: "100.64.0.22",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-lab-box",
            is_primary: true,
          },
          {
            id: "ep-lab-box-mdns",
            device_id: "dev-lab-box",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "lab-box.local",
            is_primary: false,
          },
        ],
      }),
    );
    await upsertDevice(
      extraDevice({
        id: "dev-hidden-peer",
        display_name: "hidden-peer",
        hidden: true,
        ip_addresses: ["192.0.2.90"],
        endpoints: [
          {
            id: "ep-hidden-peer-ts",
            device_id: "dev-hidden-peer",
            protocol: "ssh",
            host: "192.0.2.90",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-hidden-peer",
            is_primary: true,
          },
        ],
      }),
    );
    await renderMainWindow();

    const tailscale = screen.getByRole("button", { name: "Tailscale" });
    const mdns = screen.getByRole("button", { name: "Local Network (mDNS)" });
    const saved = screen.getByRole("button", { name: "Saved (Manual)" });

    expect(tailscale).toHaveTextContent("2");
    expect(mdns).toHaveTextContent("1");
    expect(saved).toHaveTextContent("3");
    expect(tailscale.querySelector("span.h-2")).not.toBeNull();

    fireEvent.click(tailscale);
    expect(await screen.findByText("lab-box")).toBeInTheDocument();
    expect(screen.getByText("workstation")).toBeInTheDocument();
    expect(screen.queryByText("hidden-peer")).not.toBeInTheDocument();

    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    expect(tailscale).toHaveTextContent("3");
    expect(await screen.findByText("hidden-peer")).toBeInTheDocument();
  });

  it("supports keyboard search, selection, connect, and add shortcuts", async () => {
    await renderMainWindow();
    const shell = screen.getByTestId("main-window");

    fireEvent.keyDown(shell, { key: "/" });
    expect(
      screen.getByRole("searchbox", { name: "Search machines" }),
    ).toHaveFocus();

    fireEvent.keyDown(shell, { key: "ArrowDown" });
    const selected = screen
      .getAllByRole("option")
      .find((item) => item.getAttribute("aria-selected") === "true");
    expect(selected).toBeTruthy();

    fireEvent.keyDown(shell, { key: "Enter" });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBeTruthy();
    });

    fireEvent.keyDown(shell, { key: "n", ctrlKey: true });
    expect(
      await screen.findByRole("heading", { name: "Add Device" }),
    ).toBeInTheDocument();
  });

  it("renders the dismissible onboarding card until it is dismissed", async () => {
    window.localStorage.clear();
    render(<MainWindow />);
    expect(await screen.findByTestId("onboarding-card")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Dismiss" }));
    await waitFor(() => {
      expect(screen.queryByTestId("onboarding-card")).not.toBeInTheDocument();
    });
  });

  it("opens Settings from the sidebar", async () => {
    await renderMainWindow();
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(await screen.findByTestId("settings-view")).toBeInTheDocument();
  });

  it("offers Edit and Delete after pinning a discovered Tailscale machine", async () => {
    seedMockDevice(
      extraDevice({
        id: "dev-discovered-box",
        display_name: "discovered-box",
        os_hint: "windows",
        default_protocol: "rdp",
        saved: false,
        ip_addresses: ["100.64.0.40"],
        endpoints: [
          {
            id: "ep-discovered-rdp",
            device_id: "dev-discovered-box",
            protocol: "rdp",
            host: "100.64.0.40",
            port: 3389,
            username: null,
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "tailscale",
            source_key: "node-discovered-box",
            is_primary: true,
          },
        ],
      }),
    );
    await renderMainWindow();

    fireEvent.click(screen.getByRole("option", { name: /discovered-box/i }));
    expect(
      await screen.findByRole("button", { name: "Save as Device" }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Delete" }),
    ).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Pin" }));
    expect(
      await screen.findByRole("button", { name: "Edit Device" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete" })).toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "Save as Device" }),
    ).not.toBeInTheDocument();
  });

  it("offers Edit and Delete after hiding a discovered mDNS machine", async () => {
    seedMockDevice(
      extraDevice({
        id: "dev-lab-nas",
        display_name: "lab-nas",
        saved: false,
        ip_addresses: ["192.0.2.80"],
        endpoints: [
          {
            id: "ep-lab-nas-ssh",
            device_id: "dev-lab-nas",
            protocol: "ssh",
            host: "192.0.2.80",
            port: 22,
            username: "demo",
            rdp_file_path: null,
            rustdesk_id: null,
            anydesk_id: null,
            custom_url: null,
            ssh_alias: null,
            source: "mdns",
            source_key: "lab-nas.local",
            is_primary: true,
          },
        ],
      }),
    );
    await renderMainWindow();

    fireEvent.click(screen.getByRole("option", { name: /lab-nas/i }));
    expect(
      await screen.findByRole("button", { name: "Save as Device" }),
    ).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Hide" }));
    fireEvent.click(
      screen.getByRole("checkbox", { name: "Show hidden machines" }),
    );
    fireEvent.click(await screen.findByRole("option", { name: /lab-nas/i }));
    expect(
      await screen.findByRole("button", { name: "Edit Device" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Delete" })).toBeInTheDocument();
  });

  it("keeps the SSH alias when launching an inspector endpoint by its own host", async () => {
    await upsertDevice(
      extraDevice({
        id: "dev-lab-jump",
        display_name: "lab-jump",
        nickname: "lab-jump",
        default_protocol: "ssh",
        ip_addresses: ["192.0.2.10"],
        endpoints: [
          {
            id: "ep-lab-jump-ssh",
            device_id: "dev-lab-jump",
            protocol: "ssh",
            host: "192.0.2.10",
            port: 22,
            username: "alex",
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
      }),
    );
    const ipc = await import("../../lib/ipc");
    const launch = vi.spyOn(ipc, "launchDevice");
    await renderMainWindow();

    fireEvent.click(screen.getByRole("option", { name: /lab-jump/i }));
    const inspector = await screen.findByRole("complementary", {
      name: "Device inspector",
    });
    fireEvent.click(
      within(
        within(inspector).getByRole("region", { name: "Endpoints" }),
      ).getByRole("button", { name: "Launch" }),
    );
    await waitFor(() => {
      expect(launch).toHaveBeenCalledWith("dev-lab-jump", "ssh", null);
    });

    fireEvent.click(
      within(inspector).getAllByRole("button", {
        name: "Connect via this IP",
      })[0]!,
    );
    await waitFor(() => {
      expect(launch).toHaveBeenCalledWith("dev-lab-jump", null, "192.0.2.10");
    });
  });

  it("updates the visible machine list after saving or clearing a Tailscale API token", async () => {
    await renderMainWindow();
    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(await screen.findByTestId("settings-view")).toBeInTheDocument();

    fireEvent.click(screen.getByLabelText("Optional Tailscale API"));
    await waitFor(async () => {
      expect((await getSettings()).tailscale_api_enabled).toBe(true);
    });

    fireEvent.change(screen.getByLabelText("Tailscale API token"), {
      target: { value: "tskey-example-token" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Token" }));
    await waitFor(async () => {
      expect(await hasTailscaleApiToken()).toBe(true);
    });

    fireEvent.click(screen.getByRole("button", { name: "Back to Machines" }));
    expect(await screen.findByText("lab-jump")).toBeInTheDocument();
    expect(screen.getByText("demo@192.0.2.10")).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Settings" }));
    expect(await screen.findByTestId("settings-view")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Clear Token" }));
    await waitFor(async () => {
      expect(await hasTailscaleApiToken()).toBe(false);
    });

    fireEvent.click(screen.getByRole("button", { name: "Back to Machines" }));
    await waitFor(() => {
      expect(screen.queryByText("lab-jump")).not.toBeInTheDocument();
    });
  });
});
