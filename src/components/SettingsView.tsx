import { useEffect, useMemo, useState, type KeyboardEvent } from "react";
import {
  checkForUpdates,
  clearTailscaleApiToken,
  DEFAULT_SETTINGS,
  detectInstalledClients,
  exportBackupJson,
  getSnapshot,
  hasTailscaleApiToken,
  importBackupJson,
  installUpdate,
  refreshDiscovery,
  saveSettings,
  setTailscaleApiToken,
} from "../lib/ipc";
import { useThemeEffect } from "../lib/theme";
import type {
  AppSettings,
  DetectedClient,
  ImportMode,
  NetworkRoutePreference,
  Protocol,
  ProviderStatus,
  RustDeskUriStyle,
  UpdateCheckResult,
} from "../lib/types";

export type SettingsViewProps = {
  onSettingsChanged?: (next: AppSettings) => void;
};

type SaveState = "idle" | "saving" | "saved" | "error";

const PROTOCOLS: Array<{ id: Protocol; label: string }> = [
  { id: "rdp", label: "RDP" },
  { id: "ssh", label: "SSH" },
  { id: "vnc", label: "VNC" },
  { id: "rustdesk", label: "RustDesk" },
  { id: "anydesk", label: "AnyDesk" },
  { id: "url", label: "Custom URL" },
];

const MODIFIER_KEYS = new Set(["Control", "Alt", "Shift", "Meta"]);

function cloneSettings(settings: AppSettings): AppSettings {
  return {
    ...settings,
    preferred_apps: { ...settings.preferred_apps },
    rdp_folders: [...settings.rdp_folders],
  };
}

function errorMessage(err: unknown, fallback: string): string {
  return err instanceof Error ? err.message : fallback;
}

function formatHotkeyEvent(event: KeyboardEvent<HTMLElement>): string | null {
  if (MODIFIER_KEYS.has(event.key)) {
    return null;
  }
  const parts: string[] = [];
  if (event.ctrlKey) {
    parts.push("Ctrl");
  }
  if (event.altKey) {
    parts.push("Alt");
  }
  if (event.shiftKey) {
    parts.push("Shift");
  }
  if (event.metaKey) {
    parts.push("Cmd");
  }
  const key =
    event.key === " " || event.key === "Spacebar"
      ? "Space"
      : event.key.length === 1
        ? event.key.toUpperCase()
        : event.key;
  parts.push(key);
  return parts.join("+");
}

function providerFor(
  providers: ProviderStatus[],
  source: ProviderStatus["source"],
): ProviderStatus | undefined {
  return providers.find((item) => item.source === source);
}

function downloadJsonFile(filename: string, json: string): boolean {
  if (
    typeof URL.createObjectURL !== "function" ||
    typeof URL.revokeObjectURL !== "function"
  ) {
    return false;
  }
  const blob = new Blob([json], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const anchor = document.createElement("a");
  anchor.href = url;
  anchor.download = filename;
  anchor.click();
  URL.revokeObjectURL(url);
  return true;
}

function backupSummary(json: string): string {
  try {
    const payload = JSON.parse(json) as {
      devices?: unknown[];
      settings?: unknown;
    };
    const deviceCount = Array.isArray(payload.devices)
      ? payload.devices.length
      : 0;
    return `Exported backup with ${deviceCount} device${deviceCount === 1 ? "" : "s"}.`;
  } catch {
    return "Exported backup JSON.";
  }
}

function StatusPill({ status }: { status: ProviderStatus | undefined }) {
  if (!status) {
    return (
      <span className="rounded-full bg-slate-700 px-2 py-0.5 text-xs text-slate-300">
        Status unknown
      </span>
    );
  }
  const tone = status.available
    ? "bg-teal-500/20 text-teal-200"
    : "bg-amber-500/20 text-amber-200";
  const label = status.available ? "Available" : "Unavailable";
  const detail = [
    `${status.device_count} device${status.device_count === 1 ? "" : "s"}`,
    status.message,
  ]
    .filter(Boolean)
    .join(". ");
  return (
    <span
      className={`rounded-full px-2 py-0.5 text-xs ${tone}`}
      data-testid={`provider-status-${status.source}`}
      title={detail}
    >
      {label}
      {detail ? ` · ${detail}` : ""}
    </span>
  );
}

function ToggleRow({
  id,
  label,
  description,
  checked,
  onChange,
}: {
  id: string;
  label: string;
  description?: string;
  checked: boolean;
  onChange: (next: boolean) => void;
}) {
  return (
    <label className="flex items-start justify-between gap-4 py-2" htmlFor={id}>
      <span>
        <span className="block text-sm font-medium text-slate-100">
          {label}
        </span>
        {description ? (
          <span className="mt-1 block text-xs text-slate-400">
            {description}
          </span>
        ) : null}
      </span>
      <input
        id={id}
        type="checkbox"
        aria-label={label}
        className="mt-1 h-4 w-4 accent-teal-400"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
      />
    </label>
  );
}

export default function SettingsView({ onSettingsChanged }: SettingsViewProps) {
  const [settings, setSettings] = useState<AppSettings | null>(null);
  const [providers, setProviders] = useState<ProviderStatus[]>([]);
  const [clients, setClients] = useState<DetectedClient[]>([]);
  const [hotkeyError, setHotkeyError] = useState<string | null>(null);
  const [tokenSaved, setTokenSaved] = useState(false);
  const [tokenDraft, setTokenDraft] = useState("");
  const [folderDraft, setFolderDraft] = useState("");
  const [importDraft, setImportDraft] = useState("");
  const [importMode, setImportMode] = useState<ImportMode>("merge");
  const [backupNote, setBackupNote] = useState<string | null>(null);
  const [recordingHotkey, setRecordingHotkey] = useState(false);
  const [saveState, setSaveState] = useState<SaveState>("idle");
  const [saveError, setSaveError] = useState<string | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [updateResult, setUpdateResult] = useState<UpdateCheckResult | null>(
    null,
  );
  const [updateBusy, setUpdateBusy] = useState(false);

  useThemeEffect(settings?.theme ?? DEFAULT_SETTINGS.theme);

  const tailscaleStatus = useMemo(
    () => providerFor(providers, "tailscale"),
    [providers],
  );
  const mdnsStatus = useMemo(() => providerFor(providers, "mdns"), [providers]);

  async function reloadRuntimeState(): Promise<void> {
    const [snapshot, detected, tokenPresent] = await Promise.all([
      getSnapshot(),
      detectInstalledClients(),
      hasTailscaleApiToken(),
    ]);
    setProviders(snapshot.providers);
    setHotkeyError(snapshot.hotkeyError);
    setTokenSaved(tokenPresent || snapshot.hasTailscaleApiToken);
    setClients(detected);
    setSettings(cloneSettings(snapshot.settings));
  }

  useEffect(() => {
    let cancelled = false;
    Promise.all([
      getSnapshot(),
      detectInstalledClients(),
      hasTailscaleApiToken(),
    ])
      .then(([snapshot, detected, tokenPresent]) => {
        if (cancelled) {
          return;
        }
        setProviders(snapshot.providers);
        setHotkeyError(snapshot.hotkeyError);
        setTokenSaved(tokenPresent || snapshot.hasTailscaleApiToken);
        setClients(detected);
        setSettings(cloneSettings(snapshot.settings));
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setLoadError(errorMessage(err, "Could not load settings"));
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  async function persist(next: AppSettings): Promise<void> {
    setSettings(next);
    setSaveState("saving");
    setSaveError(null);
    try {
      const saved = await saveSettings(next);
      const snapshot = await getSnapshot();
      setSettings(cloneSettings(saved));
      setProviders(snapshot.providers);
      setHotkeyError(snapshot.hotkeyError);
      setTokenSaved(snapshot.hasTailscaleApiToken);
      setSaveState("saved");
      onSettingsChanged?.(saved);
    } catch (err: unknown) {
      setSaveState("error");
      setSaveError(errorMessage(err, "Could not save settings"));
    }
  }

  function updateSettings(patch: Partial<AppSettings>): void {
    if (!settings) {
      return;
    }
    void persist({ ...cloneSettings(settings), ...patch });
  }

  if (loadError) {
    return (
      <section className="p-6 text-rose-300" role="alert">
        {loadError}
      </section>
    );
  }

  if (!settings) {
    return (
      <section className="p-6 text-slate-300" data-testid="settings-loading">
        Loading settings...
      </section>
    );
  }

  const tailnetValue = settings.tailscale_tailnet ?? "-";

  return (
    <section
      className="mx-auto flex max-w-4xl flex-col gap-6 p-6 text-slate-100"
      data-testid="settings-view"
    >
      <header className="flex flex-wrap items-end justify-between gap-3">
        <div>
          <p className="text-xs uppercase tracking-[0.2em] text-teal-300">
            Farhop
          </p>
          <h1 className="mt-1 text-2xl font-semibold">Settings</h1>
        </div>
        <p className="text-sm" data-testid="settings-save-status" role="status">
          {saveState === "saving"
            ? "Saving..."
            : saveState === "saved"
              ? "Saved"
              : saveState === "error"
                ? `Could not save: ${saveError}`
                : "Ready"}
        </p>
      </header>

      <section
        className="rounded-2xl border border-slate-700 bg-slate-900 p-5"
        aria-labelledby="settings-apps"
      >
        <h2 id="settings-apps" className="text-lg font-semibold">
          Preferred Apps
        </h2>
        <p className="mt-1 text-sm text-slate-400">
          Farhop opens machines in the clients already installed on this
          computer. Leave a field blank to auto-detect.
        </p>
        <div className="mt-4 space-y-4">
          {PROTOCOLS.map((protocol) => {
            const detected = clients.filter(
              (client) => client.protocol === protocol.id,
            );
            return (
              <div
                key={protocol.id}
                className="rounded-xl border border-slate-800 p-3"
                data-testid={`preferred-app-${protocol.id}`}
              >
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <h3 className="text-sm font-medium">{protocol.label}</h3>
                  <div className="flex flex-wrap gap-1">
                    {detected.length === 0 ? (
                      <span className="rounded-full bg-slate-700 px-2 py-0.5 text-xs text-slate-300">
                        Not found
                      </span>
                    ) : (
                      detected.map((client) => (
                        <span
                          key={`${client.protocol}-${client.name}`}
                          className={
                            client.installed
                              ? "rounded-full bg-teal-500/20 px-2 py-0.5 text-xs text-teal-200"
                              : "rounded-full bg-slate-700 px-2 py-0.5 text-xs text-slate-300"
                          }
                        >
                          {client.name}:{" "}
                          {client.installed ? "Installed" : "Not found"}
                        </span>
                      ))
                    )}
                  </div>
                </div>
                <label
                  className="mt-2 block text-xs text-slate-400"
                  htmlFor={`preferred-app-input-${protocol.id}`}
                >
                  Custom app name or path
                </label>
                <input
                  id={`preferred-app-input-${protocol.id}`}
                  className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
                  value={settings.preferred_apps[protocol.id] ?? ""}
                  placeholder={
                    detected.find((client) => client.installed)?.path ??
                    "Auto-detect"
                  }
                  onChange={(event) => {
                    const value = event.target.value.trim()
                      ? event.target.value
                      : null;
                    setSettings({
                      ...cloneSettings(settings),
                      preferred_apps: {
                        ...settings.preferred_apps,
                        [protocol.id]: value,
                      },
                    });
                  }}
                  onBlur={(event) => {
                    const value = event.target.value.trim()
                      ? event.target.value
                      : null;
                    void persist({
                      ...cloneSettings(settings),
                      preferred_apps: {
                        ...settings.preferred_apps,
                        [protocol.id]: value,
                      },
                    });
                  }}
                />
              </div>
            );
          })}
        </div>

        <label
          className="mt-4 block text-sm font-medium"
          htmlFor="rustdesk-uri-style"
        >
          RustDesk URI Style
        </label>
        <select
          id="rustdesk-uri-style"
          className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
          value={settings.rustdesk_uri_style}
          onChange={(event) =>
            updateSettings({
              rustdesk_uri_style: event.target.value as RustDeskUriStyle,
            })
          }
        >
          <option value="connection_new">
            rustdesk://connection/new/&lt;target&gt;
          </option>
          <option value="direct">rustdesk://&lt;target&gt;</option>
        </select>
      </section>

      <section
        className="rounded-2xl border border-slate-700 bg-slate-900 p-5"
        aria-labelledby="settings-discovery"
      >
        <h2 id="settings-discovery" className="text-lg font-semibold">
          Discovery
        </h2>
        <div className="mt-3 flex flex-wrap items-center justify-between gap-2">
          <ToggleRow
            id="tailscale-cli-enabled"
            label="Tailscale Local CLI"
            description="Uses tailscale status on this computer. No API token required."
            checked={settings.tailscale_cli_enabled}
            onChange={(checked) =>
              updateSettings({ tailscale_cli_enabled: checked })
            }
          />
          <StatusPill status={tailscaleStatus} />
        </div>

        <div className="mt-4 rounded-xl border border-slate-800 p-3">
          <ToggleRow
            id="tailscale-api-enabled"
            label="Optional Tailscale API"
            description="Stores the token in the OS credential store. Farhop never shows a saved token back."
            checked={settings.tailscale_api_enabled}
            onChange={(checked) =>
              updateSettings({ tailscale_api_enabled: checked })
            }
          />
          <label
            className="mt-2 block text-xs text-slate-400"
            htmlFor="tailscale-tailnet"
          >
            Tailnet
          </label>
          <input
            id="tailscale-tailnet"
            className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
            value={tailnetValue}
            onChange={(event) => {
              setSettings({
                ...cloneSettings(settings),
                tailscale_tailnet: event.target.value,
              });
            }}
            onBlur={(event) => {
              const value = event.target.value.trim() || "-";
              void persist({
                ...cloneSettings(settings),
                tailscale_tailnet: value,
              });
            }}
          />
          <div className="mt-3 flex flex-wrap items-center gap-2">
            <span
              className={
                tokenSaved
                  ? "rounded-full bg-teal-500/20 px-2 py-0.5 text-xs text-teal-200"
                  : "rounded-full bg-slate-700 px-2 py-0.5 text-xs text-slate-300"
              }
              data-testid="tailscale-token-status"
            >
              {tokenSaved ? "Token saved in OS keychain" : "No token saved"}
            </span>
          </div>
          <label
            className="mt-3 block text-xs text-slate-400"
            htmlFor="tailscale-api-token"
          >
            Tailscale API token
          </label>
          <input
            id="tailscale-api-token"
            type="password"
            autoComplete="off"
            className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
            value={tokenDraft}
            onChange={(event) => setTokenDraft(event.target.value)}
          />
          <div className="mt-2 flex flex-wrap gap-2">
            <button
              type="button"
              className="rounded-lg bg-teal-500 px-3 py-1.5 text-sm font-medium text-slate-950"
              onClick={() => {
                void (async () => {
                  try {
                    await setTailscaleApiToken(tokenDraft);
                    setTokenDraft("");
                    setTokenSaved(await hasTailscaleApiToken());
                    setSaveState("saved");
                    setSaveError(null);
                  } catch (err: unknown) {
                    setSaveState("error");
                    setSaveError(errorMessage(err, "Could not save token"));
                  }
                })();
              }}
            >
              Save Token
            </button>
            <button
              type="button"
              className="rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
              onClick={() => {
                void (async () => {
                  try {
                    await clearTailscaleApiToken();
                    setTokenDraft("");
                    setTokenSaved(await hasTailscaleApiToken());
                    setSaveState("saved");
                    setSaveError(null);
                  } catch (err: unknown) {
                    setSaveState("error");
                    setSaveError(errorMessage(err, "Could not clear token"));
                  }
                })();
              }}
            >
              Clear Token
            </button>
          </div>
        </div>

        <ToggleRow
          id="show-mobile-peers"
          label="Show mobile Tailscale peers"
          description="Include phones and tablets in the machine list."
          checked={settings.show_mobile_peers}
          onChange={(checked) => updateSettings({ show_mobile_peers: checked })}
        />

        <div className="flex flex-wrap items-center justify-between gap-2">
          <ToggleRow
            id="mdns-enabled"
            label="Local Network mDNS / Bonjour"
            description="Discover SSH, VNC, RDP, and workstation services on the LAN."
            checked={settings.mdns_enabled}
            onChange={(checked) => updateSettings({ mdns_enabled: checked })}
          />
          <StatusPill status={mdnsStatus} />
        </div>

        <ToggleRow
          id="online-status-enabled"
          label="Online Status Checks"
          description="Show a live online or offline dot for LAN and saved machines."
          checked={settings.online_status_enabled}
          onChange={(checked) =>
            updateSettings({ online_status_enabled: checked })
          }
        />

        <ToggleRow
          id="port-probing-enabled"
          label="Opt-in LAN Port Probing"
          description="Off by default. When enabled, Farhop probes common remote ports only on already discovered hosts. It never runs unsolicited subnet scans."
          checked={settings.port_probing_enabled}
          onChange={(checked) =>
            updateSettings({ port_probing_enabled: checked })
          }
        />

        <label
          className="mt-3 block text-sm font-medium"
          htmlFor="preferred-route"
        >
          Preferred Network Route
        </label>
        <select
          id="preferred-route"
          className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
          value={settings.preferred_route}
          onChange={(event) =>
            updateSettings({
              preferred_route: event.target.value as NetworkRoutePreference,
            })
          }
        >
          <option value="auto">Auto</option>
          <option value="tailscale">Tailscale</option>
          <option value="lan">LAN</option>
        </select>
      </section>

      <section
        className="rounded-2xl border border-slate-700 bg-slate-900 p-5"
        aria-labelledby="settings-importers"
      >
        <h2 id="settings-importers" className="text-lg font-semibold">
          Importers & Backup
        </h2>
        <ToggleRow
          id="ssh-config-enabled"
          label="Read-only ~/.ssh/config hosts"
          description="Farhop reads SSH hosts and never writes this file."
          checked={settings.ssh_config_enabled}
          onChange={(checked) =>
            updateSettings({ ssh_config_enabled: checked })
          }
        />

        <h3 className="mt-3 text-sm font-medium">.rdp / .rdpw Folders</h3>
        <ul className="mt-2 space-y-2" data-testid="rdp-folder-list">
          {settings.rdp_folders.length === 0 ? (
            <li className="text-sm text-slate-400">No folders added yet.</li>
          ) : (
            settings.rdp_folders.map((folder) => (
              <li
                key={folder}
                className="flex items-center justify-between gap-2 rounded-lg border border-slate-800 px-3 py-2 text-sm"
              >
                <span>{folder}</span>
                <button
                  type="button"
                  className="text-xs text-rose-300"
                  onClick={() =>
                    updateSettings({
                      rdp_folders: settings.rdp_folders.filter(
                        (item) => item !== folder,
                      ),
                    })
                  }
                >
                  Remove
                </button>
              </li>
            ))
          )}
        </ul>
        <div className="mt-2 flex flex-wrap gap-2">
          <input
            aria-label="Add .rdp folder path"
            className="min-w-[16rem] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
            value={folderDraft}
            onChange={(event) => setFolderDraft(event.target.value)}
            placeholder="C:\Users\demo\Documents\RDP"
          />
          <button
            type="button"
            className="rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
            onClick={() => {
              const nextFolder = folderDraft.trim();
              if (!nextFolder || settings.rdp_folders.includes(nextFolder)) {
                return;
              }
              setFolderDraft("");
              updateSettings({
                rdp_folders: [...settings.rdp_folders, nextFolder],
              });
            }}
          >
            Add Folder
          </button>
        </div>
        <ToggleRow
          id="rdp-folders-recursive"
          label="Scan .rdp folders recursively"
          checked={settings.rdp_folders_recursive}
          onChange={(checked) =>
            updateSettings({ rdp_folders_recursive: checked })
          }
        />
        <button
          type="button"
          className="mt-2 rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
          onClick={() => {
            void (async () => {
              try {
                await refreshDiscovery();
                await reloadRuntimeState();
                setSaveState("saved");
              } catch (err: unknown) {
                setSaveState("error");
                setSaveError(errorMessage(err, "Could not refresh discovery"));
              }
            })();
          }}
        >
          Refresh Discovery
        </button>

        <h3 className="mt-5 text-sm font-medium">Portable JSON Backup</h3>
        <p className="mt-1 text-xs text-slate-400">
          Backups include saved devices and non-sensitive settings. Keychain
          tokens are never exported.
        </p>
        <div className="mt-2 flex flex-wrap gap-2">
          <button
            type="button"
            className="rounded-lg bg-teal-500 px-3 py-1.5 text-sm font-medium text-slate-950"
            onClick={() => {
              void (async () => {
                try {
                  const json = await exportBackupJson();
                  downloadJsonFile("farhop-backup.json", json);
                  setBackupNote(backupSummary(json));
                  setSaveState("saved");
                } catch (err: unknown) {
                  setSaveState("error");
                  setSaveError(errorMessage(err, "Could not export backup"));
                }
              })();
            }}
          >
            Export Backup
          </button>
        </div>
        {backupNote ? (
          <p
            className="mt-2 text-sm text-slate-300"
            data-testid="backup-summary"
          >
            {backupNote}
          </p>
        ) : null}

        <label
          className="mt-3 block text-xs text-slate-400"
          htmlFor="import-backup-json"
        >
          Import Backup JSON
        </label>
        <textarea
          id="import-backup-json"
          className="mt-1 min-h-28 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
          value={importDraft}
          onChange={(event) => setImportDraft(event.target.value)}
        />
        <input
          aria-label="Choose backup JSON file"
          className="mt-2 block text-sm"
          type="file"
          accept="application/json,.json"
          onChange={(event) => {
            const file = event.target.files?.[0];
            if (!file) {
              return;
            }
            void file.text().then((text) => setImportDraft(text));
          }}
        />
        <fieldset className="mt-2 flex gap-4 text-sm">
          <legend className="sr-only">Import mode</legend>
          <label className="flex items-center gap-2">
            <input
              type="radio"
              name="import-mode"
              checked={importMode === "merge"}
              onChange={() => setImportMode("merge")}
            />
            Merge
          </label>
          <label className="flex items-center gap-2">
            <input
              type="radio"
              name="import-mode"
              checked={importMode === "replace"}
              onChange={() => setImportMode("replace")}
            />
            Replace
          </label>
        </fieldset>
        <button
          type="button"
          className="mt-2 rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
          onClick={() => {
            void (async () => {
              try {
                await importBackupJson(importDraft, importMode);
                await reloadRuntimeState();
                const snapshot = await getSnapshot();
                onSettingsChanged?.(snapshot.settings);
                setBackupNote(
                  importMode === "replace"
                    ? "Imported backup and replaced local data."
                    : "Imported backup and merged with local data.",
                );
                setSaveState("saved");
              } catch (err: unknown) {
                setSaveState("error");
                setSaveError(errorMessage(err, "Could not import backup"));
              }
            })();
          }}
        >
          Import Backup
        </button>
      </section>

      <section
        className="rounded-2xl border border-slate-700 bg-slate-900 p-5"
        aria-labelledby="settings-general"
      >
        <h2 id="settings-general" className="text-lg font-semibold">
          General & Shortcuts
        </h2>
        {hotkeyError ? (
          <p
            className="mt-3 rounded-lg border border-rose-500/40 bg-rose-500/10 px-3 py-2 text-sm text-rose-200"
            role="alert"
            data-testid="hotkey-error-banner"
          >
            {hotkeyError}
          </p>
        ) : null}
        <label
          className="mt-3 block text-sm font-medium"
          htmlFor="global-hotkey"
        >
          Global Hotkey
        </label>
        <div className="mt-1 flex flex-wrap gap-2">
          <input
            id="global-hotkey"
            className="min-w-[14rem] flex-1 rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
            value={settings.global_hotkey}
            onChange={(event) => {
              setSettings({
                ...cloneSettings(settings),
                global_hotkey: event.target.value,
              });
            }}
            onBlur={(event) => {
              void persist({
                ...cloneSettings(settings),
                global_hotkey:
                  event.target.value.trim() || DEFAULT_SETTINGS.global_hotkey,
              });
            }}
            onKeyDown={(event) => {
              if (!recordingHotkey) {
                return;
              }
              event.preventDefault();
              const combo = formatHotkeyEvent(event);
              if (!combo) {
                return;
              }
              setRecordingHotkey(false);
              void persist({
                ...cloneSettings(settings),
                global_hotkey: combo,
              });
            }}
          />
          <button
            type="button"
            className="rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
            onClick={() => setRecordingHotkey(true)}
          >
            {recordingHotkey ? "Press keys..." : "Record Hotkey"}
          </button>
          <button
            type="button"
            className="rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
            onClick={() => {
              setRecordingHotkey(false);
              updateSettings({
                global_hotkey: DEFAULT_SETTINGS.global_hotkey,
              });
            }}
          >
            Reset to default
          </button>
        </div>

        <label className="mt-4 block text-sm font-medium" htmlFor="theme">
          Theme
        </label>
        <select
          id="theme"
          className="mt-1 w-full rounded-lg border border-slate-700 bg-slate-950 px-3 py-2 text-sm"
          value={settings.theme}
          onChange={(event) => updateSettings({ theme: event.target.value })}
        >
          <option value="system">System</option>
          <option value="light">Light</option>
          <option value="dark">Dark</option>
        </select>

        <ToggleRow
          id="launch-at-login"
          label="Launch at Login"
          checked={settings.launch_at_login}
          onChange={(checked) => updateSettings({ launch_at_login: checked })}
        />
        <ToggleRow
          id="minimize-to-tray"
          label="Minimize to Tray"
          checked={settings.minimize_to_tray}
          onChange={(checked) => updateSettings({ minimize_to_tray: checked })}
        />
        <ToggleRow
          id="auto-update-enabled"
          label="Auto-Update checks"
          description="When enabled, Farhop quietly checks GitHub Releases after launch. It never installs or restarts on its own."
          checked={settings.auto_update_enabled}
          onChange={(checked) =>
            updateSettings({ auto_update_enabled: checked })
          }
        />
        <div className="mt-3 flex flex-wrap items-center gap-2">
          <button
            type="button"
            className="rounded-lg bg-teal-500 px-3 py-1.5 text-sm font-medium text-slate-950"
            disabled={updateBusy}
            onClick={() => {
              void (async () => {
                setUpdateBusy(true);
                try {
                  setUpdateResult(await checkForUpdates(true));
                } catch (err: unknown) {
                  setUpdateResult({
                    status: "error",
                    current_version: "unknown",
                    available_version: null,
                    notes: null,
                    message: errorMessage(err, "Could not check for updates"),
                  });
                } finally {
                  setUpdateBusy(false);
                }
              })();
            }}
          >
            {updateBusy ? "Checking..." : "Check for Updates"}
          </button>
          {updateResult?.status === "available" ? (
            <button
              type="button"
              className="rounded-lg border border-slate-600 px-3 py-1.5 text-sm"
              disabled={updateBusy}
              onClick={() => {
                void (async () => {
                  setUpdateBusy(true);
                  try {
                    setUpdateResult(await installUpdate());
                  } catch (err: unknown) {
                    setUpdateResult({
                      status: "error",
                      current_version:
                        updateResult.current_version ?? "unknown",
                      available_version: updateResult.available_version,
                      notes: updateResult.notes,
                      message: errorMessage(err, "Could not install update"),
                    });
                  } finally {
                    setUpdateBusy(false);
                  }
                })();
              }}
            >
              Install Update
            </button>
          ) : null}
        </div>
        <p
          className="mt-2 text-sm text-slate-300"
          data-testid="update-status"
          role="status"
        >
          {updateResult
            ? updateResult.message
            : "Updates install only when you choose. Restart Farhop after an install to finish."}
        </p>
        {updateResult?.notes ? (
          <p className="mt-1 text-xs text-slate-400" data-testid="update-notes">
            {updateResult.notes}
          </p>
        ) : null}
      </section>
    </section>
  );
}
