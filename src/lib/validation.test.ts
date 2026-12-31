import { afterEach, describe, expect, it } from "vitest";
import type { Device, RecentLaunch } from "./types";
import {
  customUrlHasEmbeddedSecretWarning,
  deviceCanCopySsh,
  isValidHost,
  isValidIpv4,
  isValidIpv6,
  normalizeMacAddress,
  normalizeTags,
  seedDraftFromDevice,
  seedDraftFromRecent,
  splitHostAndPort,
  validateAnydeskTarget,
  validateCustomUrl,
  validateHost,
  validateMacAddress,
  validateNickname,
  validatePort,
  validateRdpFilePath,
  validateRustdeskTarget,
  validateUsername,
} from "./validation";

const sampleDevice: Device = {
  id: "dev-lab-box",
  nickname: "lab-box",
  display_name: "Lab Box",
  os_hint: "linux",
  default_protocol: "ssh",
  pinned: true,
  hidden: false,
  mac_address: "aa:bb:cc:dd:ee:ff",
  wol_broadcast: "192.0.2.255",
  notes: "Synthetic fixture",
  endpoints: [
    {
      id: "ep-ssh",
      device_id: "dev-lab-box",
      protocol: "ssh",
      host: "192.0.2.40",
      port: 22,
      username: "demo",
      rdp_file_path: null,
      rustdesk_id: null,
      anydesk_id: null,
      custom_url: null,
      ssh_alias: "lab-box",
      source: "tailscale",
      source_key: "node-lab-box",
      is_primary: true,
    },
  ],
  tags: ["lab"],
  online_status: "online",
  ip_addresses: ["192.0.2.40"],
  created_at: 1,
  updated_at: 1,
};

describe("nickname validation", () => {
  it("normalizes lowercase shortcuts and rejects invalid charset", () => {
    expect(validateNickname("  Lab   Box ")).toEqual({
      ok: true,
      value: "lab box",
    });
    expect(validateNickname("lab-box_1.example:rdp").ok).toBe(true);
    expect(validateNickname("-lab").ok).toBe(false);
    expect(validateNickname("lab/box").ok).toBe(false);
    expect(validateNickname("a".repeat(41)).ok).toBe(false);
  });

  it("rejects a nickname that is already used", () => {
    const result = validateNickname("lab-box", ["lab-box"]);
    expect(result.ok).toBe(false);
  });
});

describe("host, port, and username validation", () => {
  it("accepts RFC example IPv4, IPv6, and hostnames", () => {
    expect(isValidIpv4("192.0.2.50")).toBe(true);
    expect(isValidIpv6("2001:db8::1")).toBe(true);
    expect(isValidHost("lab-box.example.test")).toBe(true);
    expect(splitHostAndPort("100.64.0.10:3389")).toEqual({
      host: "100.64.0.10",
      port: 3389,
    });
    expect(splitHostAndPort("[2001:db8::1]:3389")).toEqual({
      host: "2001:db8::1",
      port: 3389,
    });
    expect(validateHost("999.0.2.50").ok).toBe(false);
    expect(validateHost("-lab.example.test").ok).toBe(false);
  });

  it("accepts ports 1 through 65535 only", () => {
    expect(validatePort("1")).toEqual({ ok: true, value: 1 });
    expect(validatePort("65535")).toEqual({ ok: true, value: 65535 });
    expect(validatePort("0").ok).toBe(false);
    expect(validatePort("65536").ok).toBe(false);
    expect(validatePort("12a").ok).toBe(false);
  });

  it("rejects usernames with control characters", () => {
    expect(validateUsername("  alex  ")).toEqual({ ok: true, value: "alex" });
    expect(validateUsername("al\nex").ok).toBe(false);
  });
});

describe("protocol target validation", () => {
  it("accepts RustDesk IDs and hosts, and rejects short IDs", () => {
    expect(validateRustdeskTarget("123 456 789")).toEqual({
      ok: true,
      value: "123456789",
    });
    expect(validateRustdeskTarget("192.0.2.50").ok).toBe(true);
    expect(validateRustdeskTarget("12345").ok).toBe(false);
  });

  it("accepts AnyDesk IDs and aliases, and rejects hosts", () => {
    expect(validateAnydeskTarget("987 654 321")).toEqual({
      ok: true,
      value: "987654321",
    });
    expect(validateAnydeskTarget("lab-pc@ad").ok).toBe(true);
    expect(validateAnydeskTarget("192.0.2.50").ok).toBe(false);
  });

  it("requires .rdp or .rdpw profile paths", () => {
    expect(validateRdpFilePath("C:\\Profiles\\lab-box.rdp").ok).toBe(true);
    expect(validateRdpFilePath("/profiles/lab-box.RDPW").ok).toBe(true);
    expect(validateRdpFilePath("notes.md").ok).toBe(false);
  });
});

describe("custom URL validation", () => {
  it("blocks unsafe schemes", () => {
    expect(validateCustomUrl("parsec://peer-lab").ok).toBe(true);
    expect(validateCustomUrl("https://console.example.test").ok).toBe(true);
    expect(validateCustomUrl("javascript:alert(1)").ok).toBe(false);
    expect(validateCustomUrl("data:text/html,hi").ok).toBe(false);
    expect(validateCustomUrl("vbscript:msgbox").ok).toBe(false);
    expect(validateCustomUrl("file:///tmp/lab.rdp").ok).toBe(false);
  });

  it("warns when a URL embeds credentials or query tokens", () => {
    expect(
      customUrlHasEmbeddedSecretWarning(
        "https://alex:secret@console.example.test",
      ),
    ).toBe(true);
    expect(
      customUrlHasEmbeddedSecretWarning(
        "https://console.example.test/?password=hidden",
      ),
    ).toBe(true);
    expect(customUrlHasEmbeddedSecretWarning("parsec://peer?token=abc")).toBe(
      true,
    );
    expect(
      customUrlHasEmbeddedSecretWarning(
        "https://console.example.test/?apiKey=abc",
      ),
    ).toBe(true);
    expect(
      customUrlHasEmbeddedSecretWarning("https://alex@console.example.test"),
    ).toBe(false);
    expect(
      customUrlHasEmbeddedSecretWarning("https://console.example.test/path"),
    ).toBe(false);
  });
});

describe("MAC and tag helpers", () => {
  it("normalizes MAC addresses to uppercase colon form", () => {
    expect(normalizeMacAddress("aa:bb:cc:dd:ee:ff")).toBe("AA:BB:CC:DD:EE:FF");
    expect(normalizeMacAddress("AA-BB-CC-DD-EE-FF")).toBe("AA:BB:CC:DD:EE:FF");
    expect(normalizeMacAddress("aabbccddeeff")).toBe("AA:BB:CC:DD:EE:FF");
    expect(validateMacAddress("aa:bb:cc:dd:ee").ok).toBe(false);
    expect(validateMacAddress("gg:bb:cc:dd:ee:ff").ok).toBe(false);
  });

  it("normalizes tags, enforces max length, and deduplicates", () => {
    expect(normalizeTags(["  Home   Lab ", "home lab", "gpu"])).toEqual({
      ok: true,
      value: ["Home Lab", "gpu"],
    });
    expect(normalizeTags(["t".repeat(25)]).ok).toBe(false);
  });
});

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

function joinPath(...parts: string[]): string {
  return parts.join("/").replace(/\\/g, "/");
}

describe("save as device seeding", () => {
  const tempDirs: string[] = [];
  const fs = nodeBuiltin<NodeFs>("node:fs");
  const tmpdir = nodeBuiltin<{ tmpdir: () => string }>("node:os").tmpdir();

  afterEach(() => {
    while (tempDirs.length > 0) {
      const dir = tempDirs.pop();
      if (dir) {
        fs.rmSync(dir, { recursive: true, force: true });
      }
    }
  });

  function writeGeneratedRdp(contents: string): string {
    const dir = fs.mkdtempSync(joinPath(tmpdir, "farhop-rdp-"));
    tempDirs.push(dir);
    const cacheDir = joinPath(dir, "rdp-cache");
    fs.mkdirSync(cacheDir);
    const path = joinPath(cacheDir, "office-pc.rdp");
    fs.writeFileSync(path, contents, "utf8");
    return path;
  }

  it("pre-fills a draft from a discovered device", () => {
    const draft = seedDraftFromDevice(sampleDevice);
    expect(draft.display_name).toBe("Lab Box");
    expect(draft.nickname).toBe("lab-box");
    expect(draft.default_protocol).toBe("ssh");
    expect(draft.endpoints[0]?.host).toBe("192.0.2.40");
    expect(draft.endpoints[0]?.source).toBe("tailscale");
    expect(draft.endpoints[0]?.username).toBe("demo");
    expect(draft.mac_address).toBe("aa:bb:cc:dd:ee:ff");
  });

  it("seeds a VNC recent from the recorded label, protocol, and target", () => {
    const recent: RecentLaunch = {
      id: "recent-lab",
      device_id: null,
      label: "Studio Mac",
      protocol: "vnc",
      target_key: "vnc:192.0.2.25",
      payload_json: JSON.stringify({
        kind: "open_uri",
        uri: "vnc://192.0.2.25",
        app: null,
        host: "should-not-use.example.test",
        username: "demo",
        os_hint: "macos",
      }),
      launched_at: 2,
    };
    const draft = seedDraftFromRecent(recent);
    expect(draft.display_name).toBe("Studio Mac");
    expect(draft.default_protocol).toBe("vnc");
    expect(draft.os_hint).toBe("");
    expect(draft.endpoints[0]?.protocol).toBe("vnc");
    expect(draft.endpoints[0]?.host).toBe("192.0.2.25");
    expect(draft.endpoints[0]?.username).toBe("");
    expect(draft.ip_addresses).toEqual(["192.0.2.25"]);
  });

  it("seeds SSH, RDP, RustDesk, AnyDesk, and URL recents into the matching fields", () => {
    const sshHost = seedDraftFromRecent({
      id: "recent-ssh-host",
      device_id: null,
      label: "Lab SSH",
      protocol: "ssh",
      target_key: "ssh:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "ssh",
        args: ["192.0.2.10"],
        generated_rdp_file: null,
      }),
      launched_at: 3,
    });
    expect(sshHost.display_name).toBe("Lab SSH");
    expect(sshHost.default_protocol).toBe("ssh");
    expect(sshHost.endpoints[0]?.host).toBe("192.0.2.10");
    expect(sshHost.endpoints[0]?.ssh_alias).toBe("");

    const sshAlias = seedDraftFromRecent({
      id: "recent-ssh-alias",
      device_id: null,
      label: "Jump Box",
      protocol: "ssh",
      target_key: "ssh:lab_jump",
      payload_json: JSON.stringify({
        kind: "command",
        program: "ssh",
        args: ["lab_jump"],
        generated_rdp_file: null,
      }),
      launched_at: 4,
    });
    expect(sshAlias.endpoints[0]?.ssh_alias).toBe("lab_jump");
    expect(sshAlias.endpoints[0]?.host).toBe("");

    const rdpHost = seedDraftFromRecent({
      id: "recent-rdp-host",
      device_id: null,
      label: "Office PC",
      protocol: "rdp",
      target_key: "rdp:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "mstsc.exe",
        args: [
          "C:\\Users\\demo\\AppData\\Local\\Farhop\\rdp-cache\\office-pc.rdp",
        ],
        generated_rdp_file:
          "C:\\Users\\demo\\AppData\\Local\\Farhop\\rdp-cache\\office-pc.rdp",
      }),
      launched_at: 5,
    });
    expect(rdpHost.endpoints[0]?.host).toBe("192.0.2.10");
    expect(rdpHost.endpoints[0]?.rdp_file_path).toBe("");

    const rdpProfile = seedDraftFromRecent({
      id: "recent-rdp-profile",
      device_id: null,
      label: "Lab Profile",
      protocol: "rdp",
      target_key: "rdp:C:\\Profiles\\lab-box.rdp",
      payload_json: JSON.stringify({
        kind: "open_file",
        path: "C:\\Profiles\\lab-box.rdp",
        app: "Windows App",
      }),
      launched_at: 6,
    });
    expect(rdpProfile.endpoints[0]?.rdp_file_path).toBe(
      "C:\\Profiles\\lab-box.rdp",
    );
    expect(rdpProfile.endpoints[0]?.host).toBe("");

    const rustdesk = seedDraftFromRecent({
      id: "recent-rustdesk",
      device_id: null,
      label: "Media Box",
      protocol: "rustdesk",
      target_key: "rustdesk:123456789",
      payload_json: JSON.stringify({
        kind: "open_uri",
        uri: "rustdesk://connection/new/123456789",
        app: null,
      }),
      launched_at: 7,
    });
    expect(rustdesk.endpoints[0]?.rustdesk_id).toBe("123456789");
    expect(rustdesk.endpoints[0]?.host).toBe("");

    const anydesk = seedDraftFromRecent({
      id: "recent-anydesk",
      device_id: null,
      label: "Render Node",
      protocol: "anydesk",
      target_key: "anydesk:123456789",
      payload_json: JSON.stringify({
        kind: "open_uri",
        uri: "anydesk:123456789",
        app: null,
      }),
      launched_at: 8,
    });
    expect(anydesk.endpoints[0]?.anydesk_id).toBe("123456789");
    expect(anydesk.endpoints[0]?.host).toBe("");

    const customUrl = seedDraftFromRecent({
      id: "recent-url",
      device_id: null,
      label: "Lab Console",
      protocol: "url",
      target_key: "url:https://console.example.test/",
      payload_json: JSON.stringify({
        kind: "open_uri",
        uri: "https://console.example.test/",
        app: null,
      }),
      launched_at: 9,
    });
    expect(customUrl.endpoints[0]?.custom_url).toBe(
      "https://console.example.test/",
    );
    expect(customUrl.endpoints[0]?.host).toBe("");
  });

  it("does not copy a generated RDP cache path into a saved device", () => {
    const draft = seedDraftFromRecent({
      id: "recent-rdp-cache",
      device_id: null,
      label: "Cache Path",
      protocol: "rdp",
      target_key:
        "rdp:C:\\Users\\demo\\AppData\\Local\\Farhop\\rdp-cache\\office-pc.rdp",
      payload_json: JSON.stringify({
        kind: "command",
        program: "mstsc.exe",
        args: [
          "C:\\Users\\demo\\AppData\\Local\\Farhop\\rdp-cache\\office-pc.rdp",
        ],
        generated_rdp_file:
          "C:\\Users\\demo\\AppData\\Local\\Farhop\\rdp-cache\\office-pc.rdp",
      }),
      launched_at: 10,
    });
    expect(draft.endpoints[0]?.rdp_file_path).toBe("");
    expect(draft.endpoints[0]?.host).toBe("");
  });

  it("keeps a custom URL that embeds credentials so the form can warn", () => {
    const draft = seedDraftFromRecent({
      id: "recent-url-secret",
      device_id: null,
      label: "Console",
      protocol: "url",
      target_key: "url:https://alex:secret@console.example.test/",
      payload_json: JSON.stringify({
        kind: "open_uri",
        uri: "https://alex:secret@console.example.test/",
        app: null,
      }),
      launched_at: 11,
    });
    expect(draft.endpoints[0]?.custom_url).toBe(
      "https://alex:secret@console.example.test/",
    );
    expect(
      customUrlHasEmbeddedSecretWarning(draft.endpoints[0]?.custom_url ?? ""),
    ).toBe(true);
  });

  it("seeds SSH port and username from a stored RecentPayload", () => {
    const draft = seedDraftFromRecent({
      id: "recent-ssh-payload",
      device_id: null,
      label: "Lab SSH",
      protocol: "ssh",
      target_key: "ssh:192.0.2.10",
      payload_json: JSON.stringify({
        label: "Lab SSH",
        protocol: "ssh",
        host: "192.0.2.10",
        port: 2222,
        username: "alex",
        rdp_file: null,
        rdp_file_path: null,
        rustdesk_id: null,
        anydesk_id: null,
        custom_url: null,
        ssh_alias: null,
        query: "alex@192.0.2.10:2222",
      }),
      launched_at: 12,
    });
    expect(draft.endpoints[0]?.host).toBe("192.0.2.10");
    expect(draft.endpoints[0]?.port).toBe("2222");
    expect(draft.endpoints[0]?.username).toBe("alex");
    expect(draft.endpoints[0]?.ssh_alias).toBe("");
    expect(JSON.stringify(draft)).not.toMatch(/password/i);
  });

  it("seeds an RDP file, host, and username from a stored RecentPayload", () => {
    const draft = seedDraftFromRecent({
      id: "recent-rdp-payload",
      device_id: null,
      label: "Office PC",
      protocol: "rdp",
      target_key: "rdp:C:\\Profiles\\lab-box.rdp",
      payload_json: JSON.stringify({
        label: "Office PC",
        protocol: "rdp",
        host: "192.0.2.20",
        port: 3390,
        username: "alex",
        rdp_file: "C:\\Profiles\\lab-box.rdp",
        rdp_file_path: "C:\\Profiles\\lab-box.rdp",
        rustdesk_id: null,
        anydesk_id: null,
        custom_url: null,
        ssh_alias: null,
        query: "192.0.2.20:3390",
      }),
      launched_at: 13,
    });
    expect(draft.endpoints[0]?.rdp_file_path).toBe("C:\\Profiles\\lab-box.rdp");
    expect(draft.endpoints[0]?.host).toBe("192.0.2.20");
    expect(draft.endpoints[0]?.port).toBe("3390");
    expect(draft.endpoints[0]?.username).toBe("alex");
  });

  it("seeds SSH alias, RustDesk, AnyDesk, URL, and VNC fields from RecentPayload", () => {
    const sshAlias = seedDraftFromRecent({
      id: "recent-ssh-alias-payload",
      device_id: null,
      label: "Jump Box",
      protocol: "ssh",
      target_key: "ssh:lab_jump",
      payload_json: JSON.stringify({
        host: null,
        port: 22,
        username: "alex",
        ssh_alias: "lab_jump",
        query: "lab_jump",
      }),
      launched_at: 14,
    });
    expect(sshAlias.endpoints[0]?.ssh_alias).toBe("lab_jump");
    expect(sshAlias.endpoints[0]?.host).toBe("");
    expect(sshAlias.endpoints[0]?.username).toBe("alex");

    const vnc = seedDraftFromRecent({
      id: "recent-vnc-payload",
      device_id: null,
      label: "Studio Mac",
      protocol: "vnc",
      target_key: "vnc:192.0.2.25",
      payload_json: JSON.stringify({
        host: "192.0.2.25",
        port: 5901,
        username: "alex",
        query: "192.0.2.25:5901",
      }),
      launched_at: 15,
    });
    expect(vnc.endpoints[0]?.host).toBe("192.0.2.25");
    expect(vnc.endpoints[0]?.port).toBe("5901");
    expect(vnc.endpoints[0]?.username).toBe("alex");

    const rustdesk = seedDraftFromRecent({
      id: "recent-rustdesk-payload",
      device_id: null,
      label: "Media Box",
      protocol: "rustdesk",
      target_key: "rustdesk:192.0.2.30",
      payload_json: JSON.stringify({
        host: "192.0.2.30",
        rustdesk_id: "123456789",
        query: "123456789",
      }),
      launched_at: 16,
    });
    expect(rustdesk.endpoints[0]?.rustdesk_id).toBe("123456789");
    expect(rustdesk.endpoints[0]?.host).toBe("192.0.2.30");

    const anydesk = seedDraftFromRecent({
      id: "recent-anydesk-payload",
      device_id: null,
      label: "Render Node",
      protocol: "anydesk",
      target_key: "anydesk:lab-pc@ad",
      payload_json: JSON.stringify({
        anydesk_id: "lab-pc@ad",
        query: "lab-pc@ad",
      }),
      launched_at: 17,
    });
    expect(anydesk.endpoints[0]?.anydesk_id).toBe("lab-pc@ad");

    const customUrl = seedDraftFromRecent({
      id: "recent-url-payload",
      device_id: null,
      label: "Lab Console",
      protocol: "url",
      target_key: "url:https://console.example.test/",
      payload_json: JSON.stringify({
        custom_url: "https://console.example.test/",
        query: "https://console.example.test/",
      }),
      launched_at: 18,
    });
    expect(customUrl.endpoints[0]?.custom_url).toBe(
      "https://console.example.test/",
    );
  });

  it("seeds Host, Port, and Username from a legacy SSH LaunchPlan command", () => {
    const draft = seedDraftFromRecent({
      id: "recent-legacy-ssh",
      device_id: null,
      label: "Legacy SSH",
      protocol: "ssh",
      target_key: "ssh:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "ssh",
        args: ["-p", "2222", "alex@192.0.2.10"],
        generated_rdp_file: null,
        host: "should-not-use.example.test",
        username: "demo",
        port: 3390,
      }),
      launched_at: 19,
    });
    expect(draft.endpoints[0]?.host).toBe("192.0.2.10");
    expect(draft.endpoints[0]?.port).toBe("2222");
    expect(draft.endpoints[0]?.username).toBe("alex");
    expect(draft.endpoints[0]?.ssh_alias).toBe("");
  });

  it("seeds Host, Port, and Username from wrapped Windows SSH LaunchPlan args", () => {
    const draft = seedDraftFromRecent({
      id: "recent-legacy-ssh-wt",
      device_id: null,
      label: "Legacy SSH",
      protocol: "ssh",
      target_key: "ssh:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "wt.exe",
        args: ["new-tab", "--", "ssh", "-p", "2222", "alex@192.0.2.10"],
        generated_rdp_file: null,
        host: "should-not-use.example.test",
        username: "demo",
      }),
      launched_at: 20,
    });
    expect(draft.endpoints[0]?.host).toBe("192.0.2.10");
    expect(draft.endpoints[0]?.port).toBe("2222");
    expect(draft.endpoints[0]?.username).toBe("alex");
  });

  it("still ignores extra LaunchPlan username fields when command args have no user", () => {
    const draft = seedDraftFromRecent({
      id: "recent-legacy-ssh-host-only",
      device_id: null,
      label: "Legacy SSH",
      protocol: "ssh",
      target_key: "ssh:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "ssh",
        args: ["192.0.2.10"],
        generated_rdp_file: null,
        host: "should-not-use.example.test",
        username: "demo",
        port: 2222,
      }),
      launched_at: 21,
    });
    expect(draft.endpoints[0]?.host).toBe("192.0.2.10");
    expect(draft.endpoints[0]?.port).toBe("22");
    expect(draft.endpoints[0]?.username).toBe("");
  });

  it("seeds Host, Port, and Username from a legacy RDP LaunchPlan generated file", () => {
    const generated = writeGeneratedRdp(
      "full address:s:192.0.2.10:3390\r\nusername:s:alex\r\nprompt for credentials:i:1\r\n",
    );
    const draft = seedDraftFromRecent({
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
        host: "should-not-use.example.test",
        username: "demo",
        port: 3389,
      }),
      launched_at: 22,
    });
    expect(draft.endpoints[0]?.host).toBe("192.0.2.10");
    expect(draft.endpoints[0]?.port).toBe("3390");
    expect(draft.endpoints[0]?.username).toBe("alex");
    expect(draft.endpoints[0]?.rdp_file_path).toBe("");
    expect(JSON.stringify(draft)).not.toMatch(/password/i);
  });

  it("still seeds the recorded host when a legacy RDP generated file is gone", () => {
    const missing = joinPath(
      tmpdir,
      "farhop-rdp-missing",
      "rdp-cache",
      "office-pc.rdp",
    );
    const draft = seedDraftFromRecent({
      id: "recent-legacy-rdp-missing",
      device_id: null,
      label: "Office PC",
      protocol: "rdp",
      target_key: "rdp:192.0.2.10",
      payload_json: JSON.stringify({
        kind: "command",
        program: "mstsc.exe",
        args: [missing],
        generated_rdp_file: missing,
        host: "should-not-use.example.test",
        username: "demo",
      }),
      launched_at: 23,
    });
    expect(draft.endpoints[0]?.host).toBe("192.0.2.10");
    expect(draft.endpoints[0]?.port).toBe("3389");
    expect(draft.endpoints[0]?.username).toBe("");
    expect(draft.endpoints[0]?.rdp_file_path).toBe("");
  });

  it("does not copy a password from a legacy RDP generated file", () => {
    const generated = writeGeneratedRdp(
      "full address:s:192.0.2.10\r\nusername:s:alex\r\npassword 51:b:01000000\r\nprompt for credentials:i:1\r\n",
    );
    const draft = seedDraftFromRecent({
      id: "recent-legacy-rdp-secret",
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
      launched_at: 24,
    });
    expect(draft.endpoints[0]?.username).toBe("alex");
    expect(JSON.stringify(draft)).not.toMatch(/password/i);
    expect(JSON.stringify(draft)).not.toContain("01000000");
  });
});

describe("deviceCanCopySsh", () => {
  it("allows Copy SSH when the machine has an SSH alias or host", () => {
    expect(deviceCanCopySsh(sampleDevice)).toBe(true);
    expect(
      deviceCanCopySsh({
        ...sampleDevice,
        endpoints: sampleDevice.endpoints.map((endpoint) => ({
          ...endpoint,
          ssh_alias: null,
          host: "192.0.2.10",
        })),
      }),
    ).toBe(true);
  });

  it("rejects Copy SSH when the machine has no SSH endpoint", () => {
    const rdpOnly: Device = {
      ...sampleDevice,
      id: "dev-workstation",
      nickname: "workstation",
      display_name: "workstation",
      os_hint: "windows",
      default_protocol: "rdp",
      endpoints: [
        {
          ...sampleDevice.endpoints[0]!,
          id: "dev-workstation-rdp",
          device_id: "dev-workstation",
          protocol: "rdp",
          host: "100.64.0.10",
          port: 3389,
          username: null,
          ssh_alias: null,
        },
      ],
      ip_addresses: ["100.64.0.10", "192.0.2.10"],
    };
    expect(deviceCanCopySsh(rdpOnly)).toBe(false);

    const vncOnly: Device = {
      ...rdpOnly,
      id: "dev-mac-studio",
      nickname: "mac-studio",
      display_name: "mac-studio",
      os_hint: "macos",
      default_protocol: "vnc",
      endpoints: [
        {
          ...rdpOnly.endpoints[0]!,
          id: "dev-mac-studio-vnc",
          device_id: "dev-mac-studio",
          protocol: "vnc",
          host: "192.0.2.25",
          port: 5900,
        },
      ],
      ip_addresses: ["192.0.2.25"],
    };
    expect(deviceCanCopySsh(vncOnly)).toBe(false);
  });
});
