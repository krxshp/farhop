import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import { listDevices, resetMockBackend } from "../lib/ipc";
import type { Device, RecentLaunch } from "../lib/types";
import DeviceFormModal from "./DeviceFormModal";

type NodeFs = {
  mkdtempSync: (prefix: string) => string;
  mkdirSync: (path: string) => void;
  writeFileSync: (path: string, data: string, encoding: string) => void;
  rmSync: (
    path: string,
    options: { recursive: boolean; force: boolean },
  ) => void;
};

function nodeBuiltin<T>(id: string): T {
  const runtime = globalThis as typeof globalThis & {
    process: { getBuiltinModule: (moduleId: string) => T };
  };
  return runtime.process.getBuiltinModule(id);
}

const tempDirs: string[] = [];
const fs = nodeBuiltin<NodeFs>("node:fs");
const tmpdir = nodeBuiltin<{ tmpdir: () => string }>("node:os").tmpdir();

afterEach(() => {
  resetMockBackend();
  while (tempDirs.length > 0) {
    const dir = tempDirs.pop();
    if (dir) {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  }
});

const discovered: Device = {
  id: "dev-discovered-nas",
  nickname: null,
  display_name: "lab-nas",
  os_hint: "linux",
  default_protocol: "ssh",
  pinned: false,
  hidden: false,
  mac_address: null,
  wol_broadcast: null,
  notes: null,
  endpoints: [
    {
      id: "ep-nas-ssh",
      device_id: "dev-discovered-nas",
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
  tags: ["nas"],
  online_status: "online",
  ip_addresses: ["192.0.2.80"],
  created_at: 1,
  updated_at: 1,
};

const recent: RecentLaunch = {
  id: "recent-studio",
  device_id: null,
  label: "Studio Mac",
  protocol: "vnc",
  target_key: "vnc:192.0.2.25",
  payload_json: JSON.stringify({
    kind: "open_uri",
    uri: "vnc://192.0.2.25",
    app: null,
  }),
  launched_at: 2,
};

describe("DeviceFormModal", () => {
  it("closes on Escape", () => {
    const onClose = vi.fn();
    render(<DeviceFormModal mode="add" onSaved={vi.fn()} onClose={onClose} />);
    expect(screen.getByRole("dialog")).toHaveAttribute("aria-modal", "true");
    fireEvent.keyDown(window, { key: "Escape" });
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  it("shows inline errors and does not save an empty form", async () => {
    const onSaved = vi.fn();
    render(<DeviceFormModal mode="add" onSaved={onSaved} onClose={vi.fn()} />);
    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));
    expect(
      await screen.findByText("Display name is required."),
    ).toBeInTheDocument();
    expect(onSaved).not.toHaveBeenCalled();
  });

  it("adds a multi-endpoint device through upsertDevice", async () => {
    const onSaved = vi.fn();
    render(<DeviceFormModal mode="add" onSaved={onSaved} onClose={vi.fn()} />);

    fireEvent.change(screen.getByLabelText("Display Name"), {
      target: { value: "Lab Workstation" },
    });
    fireEvent.change(screen.getByLabelText("Nickname"), {
      target: { value: "Lab Box" },
    });
    fireEvent.change(screen.getByLabelText("OS Hint"), {
      target: { value: "windows" },
    });
    fireEvent.change(screen.getByLabelText("RDP Host"), {
      target: { value: "192.0.2.10" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Add Endpoint" }));

    const protocols = screen.getAllByLabelText("Protocol");
    fireEvent.change(protocols[1]!, { target: { value: "ssh" } });
    fireEvent.change(screen.getByLabelText("SSH Host"), {
      target: { value: "192.0.2.10" },
    });
    fireEvent.change(screen.getByLabelText("SSH Username"), {
      target: { value: "demo" },
    });

    fireEvent.change(screen.getByLabelText("Tags"), {
      target: { value: "homelab, gpu" },
    });
    fireEvent.blur(screen.getByLabelText("Tags"));
    fireEvent.change(screen.getByLabelText("Wake-on-LAN MAC Address"), {
      target: { value: "aa-bb-cc-dd-ee-ff" },
    });

    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));

    await waitFor(() => {
      expect(onSaved).toHaveBeenCalledTimes(1);
    });
    const saved = onSaved.mock.calls[0]?.[0] as Device;
    expect(saved.display_name).toBe("Lab Workstation");
    expect(saved.nickname).toBe("lab box");
    expect(saved.mac_address).toBe("AA:BB:CC:DD:EE:FF");
    expect(saved.endpoints).toHaveLength(2);
    expect(saved.endpoints.map((item) => item.protocol)).toEqual([
      "rdp",
      "ssh",
    ]);
    const devices = await listDevices();
    expect(devices.some((item) => item.id === saved.id)).toBe(true);
  });

  it("edits an existing device", async () => {
    const devices = await listDevices();
    const existing = devices[0]!;
    const onSaved = vi.fn();
    render(
      <DeviceFormModal
        mode="edit"
        device={existing}
        onSaved={onSaved}
        onClose={vi.fn()}
      />,
    );

    expect(
      screen.getByRole("heading", { name: "Edit Device" }),
    ).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText("Display Name"), {
      target: { value: "Renamed Workstation" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));

    await waitFor(() => {
      expect(onSaved).toHaveBeenCalledTimes(1);
    });
    const saved = onSaved.mock.calls[0]?.[0] as Device;
    expect(saved.id).toBe(existing.id);
    expect(saved.display_name).toBe("Renamed Workstation");
  });

  it("pre-fills Save as Device from a discovered machine", async () => {
    const onSaved = vi.fn();
    render(
      <DeviceFormModal
        mode="add"
        seed={discovered}
        onSaved={onSaved}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByLabelText("Display Name")).toHaveValue("lab-nas");
    expect(screen.getByLabelText("SSH Host")).toHaveValue("192.0.2.80");
    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));
    await waitFor(() => {
      expect(onSaved).toHaveBeenCalledTimes(1);
    });
    expect((onSaved.mock.calls[0]?.[0] as Device).id).toBe(discovered.id);
  });

  it("pre-fills Save as Device from a recent launch", () => {
    render(
      <DeviceFormModal
        mode="add"
        seed={recent}
        onSaved={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByLabelText("Display Name")).toHaveValue("Studio Mac");
    expect(screen.getByLabelText("VNC Host")).toHaveValue("192.0.2.25");
    expect(screen.getByLabelText("VNC Username")).toHaveValue("");
  });

  it("pre-fills Save as Device from a legacy RDP recent generated file", () => {
    const dir = fs.mkdtempSync(`${tmpdir.replace(/\\/g, "/")}/farhop-rdp-`);
    tempDirs.push(dir);
    const cacheDir = `${dir.replace(/\\/g, "/")}/rdp-cache`;
    fs.mkdirSync(cacheDir);
    const generated = `${cacheDir}/office-pc.rdp`;
    fs.writeFileSync(
      generated,
      "full address:s:192.0.2.10\r\nusername:s:alex\r\nprompt for credentials:i:1\r\n",
      "utf8",
    );
    const legacyRdp: RecentLaunch = {
      id: "recent-legacy-rdp",
      device_id: null,
      label: "Office PC",
      protocol: "rdp",
      target_key: "rdp:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "mstsc.exe",
        args: [generated],
        generated_rdp_file: generated,
      }),
      launched_at: 3,
    };
    render(
      <DeviceFormModal
        mode="add"
        seed={legacyRdp}
        onSaved={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    expect(screen.getByLabelText("Display Name")).toHaveValue("Office PC");
    expect(screen.getByLabelText("RDP Host")).toHaveValue("192.0.2.10");
    expect(screen.getByLabelText("RDP Port")).toHaveValue("3389");
    expect(screen.getByLabelText("RDP Username")).toHaveValue("alex");
  });

  it("shows a non-blocking secret warning for custom URLs", () => {
    render(<DeviceFormModal mode="add" onSaved={vi.fn()} onClose={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Protocol"), {
      target: { value: "url" },
    });
    fireEvent.change(screen.getByLabelText("Custom URL"), {
      target: {
        value: "https://alex:secret@console.example.test/?token=abc",
      },
    });
    expect(
      screen.getByText(/looks like it contains a password or token/i),
    ).toBeInTheDocument();
  });

  it("blocks unsafe custom URL schemes before save", async () => {
    const onSaved = vi.fn();
    render(<DeviceFormModal mode="add" onSaved={onSaved} onClose={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Display Name"), {
      target: { value: "Console" },
    });
    fireEvent.change(screen.getByLabelText("Protocol"), {
      target: { value: "url" },
    });
    fireEvent.change(screen.getByLabelText("Custom URL"), {
      target: { value: "javascript:alert(1)" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Save Device" }));
    expect(
      await screen.findByText(/cannot use javascript:/i),
    ).toBeInTheDocument();
    expect(onSaved).not.toHaveBeenCalled();
  });
});
