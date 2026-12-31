import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import {
  getSettings,
  hasTailscaleApiToken,
  listDevices,
  resetMockBackend,
  saveSettings,
  setMockHotkeyError,
  setMockUpdateCheckResult,
} from "../lib/ipc";
import SettingsView from "./SettingsView";

beforeEach(() => {
  window.matchMedia = vi.fn().mockReturnValue({
    matches: false,
    media: "(prefers-color-scheme: dark)",
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
    addListener: vi.fn(),
    removeListener: vi.fn(),
    dispatchEvent: vi.fn(),
  });
  URL.createObjectURL = vi.fn(() => "blob:farhop-backup");
  URL.revokeObjectURL = vi.fn();
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
});

afterEach(() => {
  resetMockBackend();
  vi.restoreAllMocks();
});

async function renderSettings() {
  const onSettingsChanged = vi.fn();
  render(<SettingsView onSettingsChanged={onSettingsChanged} />);
  await screen.findByTestId("settings-view");
  return { onSettingsChanged };
}

describe("SettingsView", () => {
  it("loads saved settings and detected clients", async () => {
    await renderSettings();

    expect(
      screen.getByRole("heading", { name: "Settings" }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Tailscale Local CLI")).toBeChecked();
    expect(screen.getByLabelText("Local Network mDNS / Bonjour")).toBeChecked();
    expect(screen.getByLabelText("Opt-in LAN Port Probing")).not.toBeChecked();
    expect(screen.getByLabelText("Tailnet")).toHaveValue("-");
    expect(
      screen.getByText("Remote Desktop Connection: Installed"),
    ).toBeInTheDocument();
    expect(screen.getByText("Screen Sharing: Not found")).toBeInTheDocument();
    expect(screen.getByTestId("provider-status-tailscale")).toHaveTextContent(
      "Available",
    );
    expect(screen.getByTestId("provider-status-mdns")).toHaveTextContent(
      "1 device",
    );
    expect(screen.getByTestId("tailscale-token-status")).toHaveTextContent(
      "No token saved",
    );
  });

  it("persists discovery, importer, and general toggles", async () => {
    const { onSettingsChanged } = await renderSettings();

    fireEvent.click(screen.getByLabelText("Show mobile Tailscale peers"));
    await waitFor(async () => {
      expect((await getSettings()).show_mobile_peers).toBe(true);
    });

    fireEvent.click(screen.getByLabelText("Read-only ~/.ssh/config hosts"));
    fireEvent.click(screen.getByLabelText("Launch at Login"));
    fireEvent.click(screen.getByLabelText("Minimize to Tray"));
    fireEvent.click(screen.getByLabelText("Auto-Update checks"));
    fireEvent.change(screen.getByLabelText("Preferred Network Route"), {
      target: { value: "lan" },
    });
    fireEvent.change(screen.getByLabelText("Theme"), {
      target: { value: "dark" },
    });
    fireEvent.change(screen.getByLabelText("RustDesk URI Style"), {
      target: { value: "direct" },
    });

    await waitFor(async () => {
      const settings = await getSettings();
      expect(settings.ssh_config_enabled).toBe(false);
      expect(settings.launch_at_login).toBe(true);
      expect(settings.minimize_to_tray).toBe(false);
      expect(settings.auto_update_enabled).toBe(false);
      expect(settings.preferred_route).toBe("lan");
      expect(settings.theme).toBe("dark");
      expect(settings.rustdesk_uri_style).toBe("direct");
    });
    expect(onSettingsChanged).toHaveBeenCalled();
    expect(screen.getByTestId("settings-save-status")).toHaveTextContent(
      "Saved",
    );
  });

  it("adds and removes .rdp folders", async () => {
    await renderSettings();

    fireEvent.change(screen.getByLabelText("Add .rdp folder path"), {
      target: { value: "C:\\Users\\demo\\Documents\\RDP" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add Folder" }));

    expect(
      await screen.findByText("C:\\Users\\demo\\Documents\\RDP"),
    ).toBeInTheDocument();
    await waitFor(async () => {
      expect((await getSettings()).rdp_folders).toEqual([
        "C:\\Users\\demo\\Documents\\RDP",
      ]);
    });

    fireEvent.click(screen.getByRole("button", { name: "Remove" }));
    await waitFor(async () => {
      expect((await getSettings()).rdp_folders).toEqual([]);
    });
    expect(screen.getByText("No folders added yet.")).toBeInTheDocument();
  });

  it("records a hotkey combo and shows a conflict banner", async () => {
    setMockHotkeyError("Could not register hotkey Ctrl+Alt+K: already in use");
    await renderSettings();

    expect(await screen.findByTestId("hotkey-error-banner")).toHaveTextContent(
      "already in use",
    );

    fireEvent.click(screen.getByRole("button", { name: "Record Hotkey" }));
    fireEvent.keyDown(screen.getByLabelText("Global Hotkey"), {
      key: "k",
      ctrlKey: true,
      altKey: true,
    });

    await waitFor(async () => {
      expect((await getSettings()).global_hotkey).toBe("Ctrl+Alt+K");
    });
    expect(screen.getByTestId("hotkey-error-banner")).toHaveTextContent(
      "already in use",
    );
  });

  it("saves and clears a Tailscale API token without echoing it", async () => {
    await renderSettings();
    const tokenInput = screen.getByLabelText("Tailscale API token");
    expect(tokenInput).toHaveAttribute("type", "password");

    fireEvent.change(tokenInput, { target: { value: "tskey-example-token" } });
    fireEvent.click(screen.getByRole("button", { name: "Save Token" }));

    await waitFor(async () => {
      expect(await hasTailscaleApiToken()).toBe(true);
    });
    expect(tokenInput).toHaveValue("");
    expect(screen.getByTestId("tailscale-token-status")).toHaveTextContent(
      "Token saved in OS keychain",
    );
    expect(document.body.textContent).not.toContain("tskey-example-token");

    fireEvent.click(screen.getByRole("button", { name: "Clear Token" }));
    await waitFor(async () => {
      expect(await hasTailscaleApiToken()).toBe(false);
    });
    expect(screen.getByTestId("tailscale-token-status")).toHaveTextContent(
      "No token saved",
    );
  });

  it("refreshes inventory after saving or clearing a token when the API is on", async () => {
    await renderSettings();
    fireEvent.click(screen.getByLabelText("Optional Tailscale API"));
    await waitFor(async () => {
      expect((await getSettings()).tailscale_api_enabled).toBe(true);
    });

    fireEvent.change(screen.getByLabelText("Tailscale API token"), {
      target: { value: "tskey-example-token" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Token" }));

    await waitFor(async () => {
      const devices = await listDevices();
      expect(devices.map((item) => item.display_name)).toContain("lab-jump");
      expect(
        devices.find((item) => item.display_name === "lab-jump")?.ip_addresses,
      ).toEqual(["192.0.2.10"]);
    });
    expect(document.body.textContent).not.toContain("tskey-example-token");

    fireEvent.click(screen.getByRole("button", { name: "Clear Token" }));
    await waitFor(async () => {
      const devices = await listDevices();
      expect(devices.map((item) => item.display_name)).not.toContain(
        "lab-jump",
      );
    });
  });

  it("exports and imports a JSON backup", async () => {
    await renderSettings();
    await saveSettings({
      ...(await getSettings()),
      theme: "light",
    });

    fireEvent.click(screen.getByRole("button", { name: "Export Backup" }));
    expect(await screen.findByTestId("backup-summary")).toHaveTextContent(
      "Exported backup with 3 devices.",
    );

    const backup = JSON.stringify({
      devices: [],
      settings: {
        ...(await getSettings()),
        theme: "dark",
        preferred_apps: {
          rdp: "Windows App",
          ssh: null,
          vnc: null,
          rustdesk: null,
          anydesk: null,
          url: null,
        },
      },
    });
    fireEvent.change(screen.getByLabelText("Import Backup JSON"), {
      target: { value: backup },
    });
    fireEvent.click(screen.getByLabelText("Replace"));
    fireEvent.click(screen.getByRole("button", { name: "Import Backup" }));

    await waitFor(async () => {
      expect(await listDevices()).toEqual([]);
      expect((await getSettings()).theme).toBe("dark");
    });
    expect(screen.getByTestId("backup-summary")).toHaveTextContent(
      "replaced local data",
    );
  });

  it("checks for updates and can install an available build", async () => {
    await renderSettings();

    expect(screen.getByTestId("update-status")).toHaveTextContent(
      "Updates install only when you choose",
    );

    fireEvent.click(screen.getByRole("button", { name: "Check for Updates" }));
    expect(await screen.findByTestId("update-status")).toHaveTextContent(
      "Farhop 0.1.0 is up to date.",
    );

    setMockUpdateCheckResult({
      status: "available",
      current_version: "0.1.0",
      available_version: "0.2.0",
      notes: "Synthetic changelog for workstation.example.ts.net",
      message:
        "Farhop 0.2.0 is available. Install it when you are ready to restart.",
    });
    fireEvent.click(screen.getByRole("button", { name: "Check for Updates" }));
    expect(await screen.findByTestId("update-notes")).toHaveTextContent(
      "Synthetic changelog",
    );
    fireEvent.click(screen.getByRole("button", { name: "Install Update" }));
    expect(await screen.findByTestId("update-status")).toHaveTextContent(
      "Restart Farhop to finish updating",
    );
  });
});
