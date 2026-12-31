import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { dispatchMockAppEvent } from "../../lib/events";
import {
  getSnapshot,
  listDevices,
  resetMockBackend,
  upsertDevice,
} from "../../lib/ipc";
import type { Device } from "../../lib/types";
import QuickSwitcher from "./QuickSwitcher";

async function renderSwitcher() {
  render(<QuickSwitcher />);
  const input = await screen.findByRole("combobox", {
    name: "Search devices or enter a connection target",
  });
  await screen.findByText("workstation");
  return input;
}

function optionNames(): string[] {
  return screen.getAllByRole("option").map((item) => item.textContent ?? "");
}

beforeEach(() => {
  resetMockBackend();
  Object.assign(navigator, {
    clipboard: {
      writeText: vi.fn().mockResolvedValue(undefined),
    },
  });
});

afterEach(() => {
  resetMockBackend();
});

describe("QuickSwitcher", () => {
  it("focuses the search input and lists mock devices", async () => {
    const input = await renderSwitcher();
    expect(input).toHaveFocus();
    expect(screen.getByText("mac-studio")).toBeInTheDocument();
    expect(screen.getByText("homelab-vm")).toBeInTheDocument();
    expect(screen.getByText("Enter Connect")).toBeInTheDocument();
  });

  it("filters devices as the query changes", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "mac" } });
    expect(screen.getByText("mac-studio")).toBeInTheDocument();
    expect(screen.queryByText("workstation")).not.toBeInTheDocument();
  });

  it("moves selection with arrows and Ctrl+N / Ctrl+P", async () => {
    const input = await renderSwitcher();
    const options = screen.getAllByRole("option");
    expect(options[0]).toHaveAttribute("aria-selected", "true");

    fireEvent.keyDown(input, { key: "ArrowDown" });
    expect(screen.getAllByRole("option")[1]).toHaveAttribute(
      "aria-selected",
      "true",
    );

    fireEvent.keyDown(input, { key: "n", ctrlKey: true });
    expect(screen.getAllByRole("option")[2]).toHaveAttribute(
      "aria-selected",
      "true",
    );

    fireEvent.keyDown(input, { key: "p", ctrlKey: true });
    expect(screen.getAllByRole("option")[1]).toHaveAttribute(
      "aria-selected",
      "true",
    );

    fireEvent.keyDown(input, { key: "ArrowUp" });
    expect(screen.getAllByRole("option")[0]).toHaveAttribute(
      "aria-selected",
      "true",
    );
  });

  it("launches the selected device on Enter", async () => {
    const input = await renderSwitcher();
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBe("dev-workstation");
    });
  });

  it("launches a numbered row with Ctrl+1..9", async () => {
    const extras: Device[] = [];
    for (let index = 0; index < 7; index += 1) {
      extras.push({
        id: `dev-extra-${index}`,
        nickname: `extra-${index}`,
        display_name: `extra-${index}`,
        os_hint: "linux",
        default_protocol: "ssh",
        pinned: false,
        hidden: false,
        mac_address: null,
        wol_broadcast: null,
        notes: null,
        endpoints: [
          {
            id: `dev-extra-${index}-ssh`,
            device_id: `dev-extra-${index}`,
            protocol: "ssh",
            host: `192.0.2.${50 + index}`,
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
        tags: ["lab"],
        online_status: "unknown",
        ip_addresses: [`192.0.2.${50 + index}`],
        created_at: 1,
        updated_at: 1,
      });
    }
    for (const device of extras) {
      await upsertDevice(device);
    }
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    await waitFor(() => {
      expect(screen.getAllByRole("option").length).toBeGreaterThanOrEqual(9);
    });
    const ninth = screen.getAllByRole("option")[8];
    const ninthName = ninth?.textContent ?? "";
    fireEvent.keyDown(input, { key: "9", ctrlKey: true });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(ninthName).toContain(snapshot.recents[0]?.label ?? "missing");
    });
  });

  it("clears the query on Escape before hiding", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "mac" } });
    expect(input).toHaveValue("mac");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(input).toHaveValue("");
    expect(screen.getByText("workstation")).toBeInTheDocument();
  });

  it("opens the Action Palette with Ctrl+K and closes it with Escape", async () => {
    const input = await renderSwitcher();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByTestId("action-palette")).toBeInTheDocument();
    expect(screen.getByText("Copy Address")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByTestId("action-palette")).not.toBeInTheDocument();
    expect(input).toHaveValue("");
  });

  it("pins a device from the Action Palette", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "homelab-vm" } });
    expect(await screen.findByText("homelab-vm")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    fireEvent.click(await screen.findByRole("option", { name: "Pin" }));
    await waitFor(async () => {
      const devices = await listDevices();
      expect(devices.find((item) => item.id === "dev-homelab-vm")?.pinned).toBe(
        true,
      );
    });
    expect(await screen.findByTestId("switcher-toast")).toHaveTextContent(
      "Device pinned",
    );
  });

  it("copies the selected address from the Action Palette", async () => {
    const input = await renderSwitcher();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    fireEvent.click(await screen.findByText("Copy Address"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith("100.64.0.10");
    });
    expect(await screen.findByTestId("switcher-toast")).toHaveTextContent(
      "Address copied",
    );
  });

  it("copies each unique address for a merged machine", async () => {
    await upsertDevice({
      id: "dev-lab-box",
      nickname: "lab-box",
      display_name: "lab-box",
      os_hint: "linux",
      default_protocol: "ssh",
      pinned: false,
      hidden: false,
      mac_address: null,
      wol_broadcast: null,
      notes: null,
      endpoints: [
        {
          id: "dev-lab-box-tailscale",
          device_id: "dev-lab-box",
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
          source_key: "node-lab-box",
          is_primary: true,
        },
        {
          id: "dev-lab-box-lan",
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
      tags: ["lab"],
      online_status: "online",
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      created_at: 1,
      updated_at: 1,
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "lab-box" } });
    expect(await screen.findByText("lab-box")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Use 100.64.0.10")).toBeInTheDocument();
    expect(screen.getByText("Use 192.0.2.10")).toBeInTheDocument();
    expect(screen.getByText("Copy 100.64.0.10")).toBeInTheDocument();
    expect(screen.getByText("Copy 192.0.2.10")).toBeInTheDocument();
    expect(screen.queryByText("Copy Address")).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("Copy 192.0.2.10"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith("192.0.2.10");
    });
    expect(await screen.findByTestId("switcher-toast")).toHaveTextContent(
      "Address copied",
    );

    fireEvent.click(screen.getByText("Copy 100.64.0.10"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith("100.64.0.10");
    });
  });

  it("copies an SSH command for a chosen merged-machine address", async () => {
    await upsertDevice({
      id: "dev-lab-jump",
      nickname: "lab-jump",
      display_name: "lab-jump",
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
          host: "100.64.0.10",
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
        {
          id: "dev-lab-jump-lan",
          device_id: "dev-lab-jump",
          protocol: "ssh",
          host: "192.0.2.10",
          port: 22,
          username: "demo",
          rdp_file_path: null,
          rustdesk_id: null,
          anydesk_id: null,
          custom_url: null,
          ssh_alias: "lab-jump",
          source: "mdns",
          source_key: "lab-jump.local",
          is_primary: false,
        },
      ],
      tags: ["lab"],
      online_status: "online",
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      created_at: 1,
      updated_at: 1,
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "lab-jump" } });
    expect(await screen.findByText("lab-jump")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Copy 100.64.0.10")).toBeInTheDocument();
    expect(screen.getByText("Copy 192.0.2.10")).toBeInTheDocument();
    expect(screen.getByText("Copy SSH Command")).toBeInTheDocument();
    expect(screen.getByText("Copy SSH 100.64.0.10")).toBeInTheDocument();
    expect(screen.getByText("Copy SSH 192.0.2.10")).toBeInTheDocument();

    fireEvent.click(screen.getByText("Copy SSH Command"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
        "ssh demo@lab-jump",
      );
    });
    expect(await screen.findByTestId("switcher-toast")).toHaveTextContent(
      "SSH command copied",
    );

    fireEvent.click(screen.getByText("Copy SSH 192.0.2.10"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
        "ssh demo@192.0.2.10",
      );
    });

    fireEvent.click(screen.getByText("Copy SSH 100.64.0.10"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
        "ssh demo@100.64.0.10",
      );
    });
  });

  it("keeps alias SSH copy when a machine has one address", async () => {
    await upsertDevice({
      id: "dev-lab-jump",
      nickname: "lab-jump",
      display_name: "lab-jump",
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
          host: "192.0.2.10",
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
      online_status: "online",
      ip_addresses: ["192.0.2.10"],
      created_at: 1,
      updated_at: 1,
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "lab-jump" } });
    expect(await screen.findByText("lab-jump")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Copy SSH Command")).toBeInTheDocument();
    expect(screen.queryByText("Copy SSH 192.0.2.10")).not.toBeInTheDocument();

    fireEvent.click(screen.getByText("Copy SSH Command"));
    await waitFor(() => {
      expect(navigator.clipboard.writeText).toHaveBeenCalledWith(
        "ssh demo@lab-jump",
      );
    });
  });

  it("hides Copy SSH actions when an RDP-only machine has no SSH target", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "workstation" } });
    expect(await screen.findByText("workstation")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Copy Address")).toBeInTheDocument();
    expect(screen.queryByText("Copy SSH Command")).not.toBeInTheDocument();
    expect(screen.queryByText("Copy SSH 100.64.0.10")).not.toBeInTheDocument();
  });

  it("hides Copy SSH rows for a multi-address RDP-only machine", async () => {
    await upsertDevice({
      id: "dev-workstation",
      nickname: "workstation",
      display_name: "workstation",
      os_hint: "windows",
      default_protocol: "rdp",
      pinned: true,
      hidden: false,
      mac_address: null,
      wol_broadcast: null,
      notes: null,
      endpoints: [
        {
          id: "dev-workstation-rdp",
          device_id: "dev-workstation",
          protocol: "rdp",
          host: "100.64.0.10",
          port: 3389,
          username: null,
          rdp_file_path: null,
          rustdesk_id: null,
          anydesk_id: null,
          custom_url: null,
          ssh_alias: null,
          source: "tailscale",
          source_key: "node-workstation",
          is_primary: true,
        },
        {
          id: "dev-workstation-rdp-lan",
          device_id: "dev-workstation",
          protocol: "rdp",
          host: "192.0.2.10",
          port: 3389,
          username: null,
          rdp_file_path: null,
          rustdesk_id: null,
          anydesk_id: null,
          custom_url: null,
          ssh_alias: null,
          source: "mdns",
          source_key: "workstation.local",
          is_primary: false,
        },
      ],
      tags: ["lab"],
      online_status: "online",
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
      created_at: 1,
      updated_at: 1,
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "workstation" } });
    expect(await screen.findByText("workstation")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Copy 100.64.0.10")).toBeInTheDocument();
    expect(screen.getByText("Copy 192.0.2.10")).toBeInTheDocument();
    expect(screen.queryByText("Copy SSH Command")).not.toBeInTheDocument();
    expect(screen.queryByText("Copy SSH 100.64.0.10")).not.toBeInTheDocument();
    expect(screen.queryByText("Copy SSH 192.0.2.10")).not.toBeInTheDocument();
  });

  it("hides Copy SSH Command when a VNC-only machine has no SSH target", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "mac-studio" } });
    expect(await screen.findByText("mac-studio")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    expect(await screen.findByText("Copy Address")).toBeInTheDocument();
    expect(screen.queryByText("Copy SSH Command")).not.toBeInTheDocument();
    expect(screen.queryByText("Copy SSH 192.0.2.25")).not.toBeInTheDocument();
  });

  it("sends Wake-on-LAN when a MAC address is present", async () => {
    const devices = await listDevices();
    const workstation = devices.find((item) => item.id === "dev-workstation");
    expect(workstation).toBeTruthy();
    await upsertDevice({
      ...workstation!,
      mac_address: "02:00:00:00:00:10",
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());
    const input = await renderSwitcher();
    fireEvent.keyDown(input, { key: "k", ctrlKey: true });
    fireEvent.click(await screen.findByText("Wake-on-LAN"));
    expect(await screen.findByTestId("switcher-toast")).toHaveTextContent(
      "Wake-on-LAN packet sent",
    );
  });

  it("shows a direct-connect row and launches an ssh URL", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, {
      target: { value: "ssh://alex@192.0.2.77" },
    });
    expect(
      await screen.findByText("Connect to alex@192.0.2.77"),
    ).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.label).toBe("ssh://alex@192.0.2.77");
    });
  });

  it("shows a direct-connect row and launches an rdp URL", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, {
      target: { value: "rdp://alex@192.0.2.10" },
    });
    expect(
      await screen.findByText("Connect to alex@192.0.2.10"),
    ).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.label).toBe("rdp://alex@192.0.2.10");
      expect(snapshot.recents[0]?.protocol).toBe("rdp");
    });
  });

  it("does not launch a hidden machine from an exact name query", async () => {
    await upsertDevice({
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
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "hidden-peer" } });
    expect(screen.queryByText("hidden-peer")).not.toBeInTheDocument();
    expect(
      screen.queryByText("Connect to hidden-peer"),
    ).not.toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    const afterName = await getSnapshot();
    expect(afterName.recents.map((item) => item.device_id)).toEqual([
      "dev-workstation",
    ]);
    expect(afterName.recents[0]?.label).toBe("workstation");

    fireEvent.change(input, { target: { value: "hidden-peer-ssh" } });
    expect(screen.queryByText("hidden-peer")).not.toBeInTheDocument();
    expect(
      screen.queryByText("Connect to hidden-peer-ssh"),
    ).not.toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    const afterAlias = await getSnapshot();
    expect(afterAlias.recents.map((item) => item.device_id)).toEqual([
      "dev-workstation",
    ]);
    expect(afterAlias.recents[0]?.label).toBe("workstation");

    fireEvent.change(input, { target: { value: "192.0.2.10" } });
    expect(
      await screen.findByText("Connect to 192.0.2.10"),
    ).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.click(await screen.findByText("Connect via SSH"));
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBeNull();
      expect(snapshot.recents[0]?.label).toBe("192.0.2.10");
    });
  });

  it("launches a visible machine from an SSH alias query", async () => {
    await upsertDevice({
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
    });
    dispatchMockAppEvent("farhop://devices-updated", await listDevices());

    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "lab-jump" } });
    expect(await screen.findByText("jump-box")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.device_id).toBe("dev-lab-jump");
    });
  });

  it("asks for a protocol when the query is a bare host", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "192.0.2.88" } });
    expect(
      await screen.findByText("Connect to 192.0.2.88"),
    ).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByTestId("action-palette")).toBeInTheDocument();
    expect(screen.getByText("Connect via RDP")).toBeInTheDocument();
    fireEvent.click(screen.getByText("Connect via SSH"));
    await waitFor(async () => {
      const snapshot = await getSnapshot();
      expect(snapshot.recents[0]?.label).toBe("192.0.2.88");
      expect(snapshot.recents[0]?.protocol).toBe("ssh");
    });
  });

  it("refocuses and resets when the switcher is opened again", async () => {
    const input = await renderSwitcher();
    fireEvent.change(input, { target: { value: "mac" } });
    input.blur();
    dispatchMockAppEvent("farhop://quick-switcher-opened", null);
    await waitFor(() => {
      expect(input).toHaveFocus();
      expect(input).toHaveValue("");
    });
  });

  it("refreshes rows when devices are updated", async () => {
    await renderSwitcher();
    const devices = await listDevices();
    dispatchMockAppEvent("farhop://devices-updated", [
      ...devices,
      {
        id: "dev-new-box",
        nickname: "render-node",
        display_name: "render-node",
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
        ip_addresses: ["192.0.2.90"],
        created_at: 1,
        updated_at: 1,
      },
    ]);
    expect(await screen.findByText("render-node")).toBeInTheDocument();
  });

  it("exposes combobox and listbox accessibility roles", async () => {
    const input = await renderSwitcher();
    expect(input).toHaveAttribute("aria-controls", "quick-switcher-list");
    expect(
      screen.getByRole("listbox", { name: "Matching devices" }),
    ).toBeInTheDocument();
    expect(optionNames().length).toBeGreaterThan(0);
  });
});
