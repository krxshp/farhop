import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import { subscribeAppEvents } from "../../lib/events";
import {
  copySshCommand,
  getSnapshot,
  hideQuickSwitcher,
  launchDevice,
  launchDirectQuery,
  listDevices,
  listRecents,
  sendWol,
  setDevicePinned,
  showMainWindow,
} from "../../lib/ipc";
import {
  BARE_HOST_PROTOCOLS,
  deviceSources,
  deviceSubtitle,
  deviceTitle,
  parseDirectConnectPreview,
  protocolLabel,
  queryIsDirectAddressOrUrl,
  queryMatchesHiddenDeviceName,
  rankDevices,
  statusDotTone,
  type DirectConnectPreview,
} from "../../lib/search";
import type { Device, Protocol, RecentLaunch } from "../../lib/types";
import { deviceCanCopySsh } from "../../lib/validation";
import { ActionPalette, type PaletteAction } from "./ActionPalette";
import { OsIcon, PinIcon, ProtocolIcon } from "./icons";

type SwitcherItem =
  | { kind: "device"; id: string; device: Device }
  | { kind: "direct"; id: string; preview: DirectConnectPreview };

type Toast = {
  tone: "ok" | "error";
  message: string;
};

function isMacPlatform(): boolean {
  return /Mac|iPhone|iPad/.test(navigator.platform);
}

function shortcutModLabel(): string {
  return isMacPlatform() ? "Cmd" : "Ctrl";
}

function clampIndex(index: number, length: number): number {
  if (length <= 0) {
    return 0;
  }
  if (index < 0) {
    return length - 1;
  }
  if (index >= length) {
    return 0;
  }
  return index;
}

function uniqueProtocols(device: Device): Protocol[] {
  const seen = new Set<Protocol>();
  const protocols: Protocol[] = [];
  for (const endpoint of device.endpoints) {
    if (!seen.has(endpoint.protocol)) {
      seen.add(endpoint.protocol);
      protocols.push(endpoint.protocol);
    }
  }
  if (!seen.has(device.default_protocol)) {
    protocols.unshift(device.default_protocol);
  }
  return protocols;
}

function uniqueAddresses(device: Device): string[] {
  const seen = new Set<string>();
  const addresses: string[] = [];
  for (const address of device.ip_addresses) {
    if (address && !seen.has(address)) {
      seen.add(address);
      addresses.push(address);
    }
  }
  for (const endpoint of device.endpoints) {
    if (endpoint.host && !seen.has(endpoint.host)) {
      seen.add(endpoint.host);
      addresses.push(endpoint.host);
    }
  }
  return addresses;
}

function StatusDot({ status }: { status: Device["online_status"] }) {
  const tone = statusDotTone(status);
  const className =
    tone === "online"
      ? "bg-emerald-500"
      : tone === "offline"
        ? "bg-slate-400"
        : "border border-slate-400 bg-transparent";
  return (
    <span
      className={`inline-block h-2 w-2 shrink-0 rounded-full ${className}`}
      title={tone}
      aria-label={tone}
    />
  );
}

export default function QuickSwitcher() {
  const inputRef = useRef<HTMLInputElement>(null);
  const [query, setQuery] = useState("");
  const [devices, setDevices] = useState<Device[]>([]);
  const [recents, setRecents] = useState<RecentLaunch[]>([]);
  const [selectedIndex, setSelectedIndex] = useState(0);
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [paletteIndex, setPaletteIndex] = useState(0);
  const [toast, setToast] = useState<Toast | null>(null);
  const [busy, setBusy] = useState(false);

  const focusSearch = useCallback(() => {
    inputRef.current?.focus();
    inputRef.current?.select();
  }, []);

  const showToast = useCallback((next: Toast) => {
    setToast(next);
  }, []);

  const reload = useCallback(async () => {
    const [nextDevices, nextRecents] = await Promise.all([
      listDevices(),
      listRecents(),
    ]);
    setDevices(nextDevices);
    setRecents(nextRecents);
  }, []);

  useEffect(() => {
    let cancelled = false;
    void Promise.all([listDevices(), listRecents()]).then(
      ([nextDevices, nextRecents]) => {
        if (!cancelled) {
          setDevices(nextDevices);
          setRecents(nextRecents);
        }
      },
    );
    focusSearch();
    return () => {
      cancelled = true;
    };
  }, [focusSearch]);

  useEffect(() => {
    let cancelled = false;
    let unsubscribe: (() => void) | undefined;
    void subscribeAppEvents({
      "farhop://quick-switcher-opened": () => {
        setQuery("");
        setSelectedIndex(0);
        setPaletteOpen(false);
        setPaletteIndex(0);
        setToast(null);
        void reload();
        focusSearch();
      },
      "farhop://devices-updated": (nextDevices) => {
        setDevices(nextDevices);
      },
      "farhop://status-updated": () => {
        void listDevices().then((nextDevices) => {
          if (!cancelled) {
            setDevices(nextDevices);
          }
        });
      },
    }).then((stop) => {
      if (cancelled) {
        stop();
        return;
      }
      unsubscribe = stop;
    });
    return () => {
      cancelled = true;
      unsubscribe?.();
    };
  }, [focusSearch, reload]);

  useEffect(() => {
    if (!toast) {
      return;
    }
    const timer = window.setTimeout(() => setToast(null), 2200);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const ranked = useMemo(
    () => rankDevices(devices, query, recents),
    [devices, query, recents],
  );
  const preview = useMemo(() => parseDirectConnectPreview(query), [query]);
  const items = useMemo<SwitcherItem[]>(() => {
    const next: SwitcherItem[] = [];
    const exactMatch = ranked.some((item) => {
      const title = deviceTitle(item.device).toLowerCase();
      const display = item.device.display_name.toLowerCase();
      const needle = query.trim().toLowerCase();
      return needle !== "" && (title === needle || display === needle);
    });
    const hiddenNameBlocksDirect =
      queryMatchesHiddenDeviceName(devices, query) &&
      !queryIsDirectAddressOrUrl(query);
    const directItem =
      preview &&
      !(preview.kind === "host" && exactMatch) &&
      !hiddenNameBlocksDirect
        ? ({
            kind: "direct",
            id: `direct:${preview.query}`,
            preview,
          } satisfies SwitcherItem)
        : null;
    if (directItem && preview && preview.kind !== "host") {
      next.push(directItem);
    }
    for (const item of ranked) {
      next.push({
        kind: "device",
        id: item.device.id,
        device: item.device,
      });
    }
    if (directItem && preview?.kind === "host") {
      next.push(directItem);
    }
    return next;
  }, [devices, preview, query, ranked]);

  const currentIndex =
    items.length === 0 ? 0 : Math.min(selectedIndex, items.length - 1);
  const selected = items[currentIndex] ?? null;

  const paletteActions = useMemo<PaletteAction[]>(() => {
    if (!selected) {
      return [];
    }
    if (selected.kind === "direct") {
      if (selected.preview.needsProtocolPick) {
        return BARE_HOST_PROTOCOLS.map((protocol) => ({
          id: `direct-${protocol}`,
          label: `Connect via ${protocolLabel(protocol)}`,
        }));
      }
      return [
        {
          id: "direct-connect",
          label: `Connect via ${protocolLabel(selected.preview.protocol ?? "ssh")}`,
        },
        { id: "direct-copy", label: "Copy Address" },
      ];
    }

    const device = selected.device;
    const actions: PaletteAction[] = [];
    for (const protocol of uniqueProtocols(device)) {
      if (protocol === device.default_protocol) {
        continue;
      }
      actions.push({
        id: `protocol-${protocol}`,
        label: `Connect via ${protocolLabel(protocol)}`,
      });
    }
    const addresses = uniqueAddresses(device);
    if (addresses.length > 1) {
      for (const address of addresses) {
        actions.push({
          id: `address-${address}`,
          label: `Use ${address}`,
          hint: "Address",
        });
      }
    }
    if (device.mac_address) {
      actions.push({ id: "wol", label: "Wake-on-LAN" });
    }
    if (addresses.length > 1) {
      for (const address of addresses) {
        actions.push({
          id: `copy-address-${address}`,
          label: `Copy ${address}`,
          hint: "Copy",
        });
      }
    } else {
      actions.push({ id: "copy-address", label: "Copy Address" });
    }
    if (deviceCanCopySsh(device)) {
      actions.push({ id: "copy-ssh", label: "Copy SSH Command" });
      if (addresses.length > 1) {
        for (const address of addresses) {
          actions.push({
            id: `copy-ssh-${address}`,
            label: `Copy SSH ${address}`,
            hint: "SSH",
          });
        }
      }
    }
    actions.push({
      id: "pin",
      label: device.pinned ? "Unpin" : "Pin",
    });
    actions.push({ id: "edit", label: "Open in Main Window" });
    return actions;
  }, [selected]);

  const currentPaletteIndex =
    paletteActions.length === 0
      ? 0
      : Math.min(paletteIndex, paletteActions.length - 1);

  const hideAfterLaunch = useCallback(async () => {
    await hideQuickSwitcher();
  }, []);

  const launchSelectedDevice = useCallback(
    async (
      device: Device,
      protocolOverride?: Protocol | null,
      hostOverride?: string | null,
    ) => {
      setBusy(true);
      try {
        await launchDevice(
          device.id,
          protocolOverride ?? null,
          hostOverride ?? null,
        );
        await hideAfterLaunch();
      } catch (error) {
        showToast({
          tone: "error",
          message:
            error instanceof Error ? error.message : "Could not launch device",
        });
      } finally {
        setBusy(false);
      }
    },
    [hideAfterLaunch, showToast],
  );

  const launchDirect = useCallback(
    async (
      target: DirectConnectPreview,
      protocolOverride?: Protocol | null,
    ) => {
      if (target.needsProtocolPick && !protocolOverride) {
        setPaletteOpen(true);
        setPaletteIndex(0);
        return;
      }
      setBusy(true);
      try {
        await launchDirectQuery(
          target.query,
          protocolOverride ?? target.protocol,
        );
        await hideAfterLaunch();
      } catch (error) {
        showToast({
          tone: "error",
          message:
            error instanceof Error
              ? error.message
              : "Could not launch that target",
        });
      } finally {
        setBusy(false);
      }
    },
    [hideAfterLaunch, showToast],
  );

  const activateItem = useCallback(
    async (item: SwitcherItem | null) => {
      if (!item || busy) {
        return;
      }
      if (item.kind === "device") {
        await launchSelectedDevice(item.device);
        return;
      }
      await launchDirect(item.preview);
    },
    [busy, launchDirect, launchSelectedDevice],
  );

  const copyText = useCallback(
    async (value: string, okMessage: string) => {
      try {
        await navigator.clipboard.writeText(value);
        showToast({ tone: "ok", message: okMessage });
      } catch {
        showToast({
          tone: "error",
          message: "Could not copy to the clipboard",
        });
      }
    },
    [showToast],
  );

  const runPaletteAction = useCallback(
    async (action: PaletteAction) => {
      if (!selected) {
        return;
      }
      if (selected.kind === "direct") {
        if (action.id.startsWith("direct-") && action.id !== "direct-copy") {
          const protocol = action.id.replace("direct-", "") as
            Protocol | "connect";
          await launchDirect(
            selected.preview,
            protocol === "connect" ? selected.preview.protocol : protocol,
          );
          return;
        }
        if (action.id === "direct-copy") {
          await copyText(
            selected.preview.host ?? selected.preview.label,
            "Address copied",
          );
        }
        return;
      }

      const device = selected.device;
      if (action.id.startsWith("protocol-")) {
        const protocol = action.id.replace("protocol-", "") as Protocol;
        await launchSelectedDevice(device, protocol);
        return;
      }
      if (action.id.startsWith("address-")) {
        const host = action.id.slice("address-".length);
        await launchSelectedDevice(device, device.default_protocol, host);
        return;
      }
      if (action.id === "wol") {
        try {
          await sendWol(device.id);
          showToast({ tone: "ok", message: "Wake-on-LAN packet sent" });
        } catch (error) {
          showToast({
            tone: "error",
            message:
              error instanceof Error ? error.message : "Wake-on-LAN failed",
          });
        }
        return;
      }
      if (action.id.startsWith("copy-address-")) {
        const address = action.id.slice("copy-address-".length);
        await copyText(address, "Address copied");
        return;
      }
      if (action.id === "copy-address") {
        const address =
          uniqueAddresses(device)[0] ??
          deviceSubtitle(device) ??
          deviceTitle(device);
        await copyText(address, "Address copied");
        return;
      }
      if (action.id === "copy-ssh" || action.id.startsWith("copy-ssh-")) {
        const hostOverride = action.id.startsWith("copy-ssh-")
          ? action.id.slice("copy-ssh-".length)
          : null;
        try {
          const command = await copySshCommand(device.id, hostOverride);
          if (!command) {
            showToast({
              tone: "error",
              message: "No SSH command is available for this device",
            });
            return;
          }
          await copyText(command, "SSH command copied");
        } catch (error) {
          showToast({
            tone: "error",
            message:
              error instanceof Error
                ? error.message
                : "Could not copy the SSH command",
          });
        }
        return;
      }
      if (action.id === "pin") {
        try {
          const nextPinned = !device.pinned;
          await setDevicePinned(device.id, nextPinned);
          await reload();
          const snapshot = await getSnapshot();
          setDevices(snapshot.devices);
          showToast({
            tone: "ok",
            message: nextPinned ? "Device pinned" : "Device unpinned",
          });
        } catch (error) {
          showToast({
            tone: "error",
            message:
              error instanceof Error ? error.message : "Could not update pin",
          });
        }
        return;
      }
      if (action.id === "edit") {
        await showMainWindow(`device:${device.id}`);
        await hideAfterLaunch();
      }
    },
    [
      copyText,
      hideAfterLaunch,
      launchDirect,
      launchSelectedDevice,
      reload,
      selected,
      showToast,
    ],
  );

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const key = event.key;
    const mod = event.metaKey || event.ctrlKey;

    if (key === "Escape") {
      event.preventDefault();
      if (paletteOpen) {
        setPaletteOpen(false);
        return;
      }
      if (query) {
        setQuery("");
        setSelectedIndex(0);
        return;
      }
      void hideQuickSwitcher();
      return;
    }

    if ((mod && key.toLowerCase() === "k") || key === "Tab") {
      event.preventDefault();
      if (!selected) {
        return;
      }
      setPaletteOpen((open) => !open);
      setPaletteIndex(0);
      return;
    }

    if (mod && /^[1-9]$/.test(key)) {
      event.preventDefault();
      const item = items[Number(key) - 1];
      void activateItem(item ?? null);
      return;
    }

    if (key === "ArrowDown" || (event.ctrlKey && key.toLowerCase() === "n")) {
      event.preventDefault();
      if (paletteOpen) {
        setPaletteIndex(
          clampIndex(currentPaletteIndex + 1, paletteActions.length),
        );
        return;
      }
      setSelectedIndex(clampIndex(currentIndex + 1, items.length));
      return;
    }

    if (key === "ArrowUp" || (event.ctrlKey && key.toLowerCase() === "p")) {
      event.preventDefault();
      if (paletteOpen) {
        setPaletteIndex(
          clampIndex(currentPaletteIndex - 1, paletteActions.length),
        );
        return;
      }
      setSelectedIndex(clampIndex(currentIndex - 1, items.length));
      return;
    }

    if (key === "Enter") {
      event.preventDefault();
      if (paletteOpen) {
        const action = paletteActions[currentPaletteIndex];
        if (action) {
          void runPaletteAction(action);
        }
        return;
      }
      void activateItem(selected);
    }
  };

  const activeDescendant = paletteOpen
    ? paletteActions[currentPaletteIndex]
      ? `palette-action-${paletteActions[currentPaletteIndex]?.id}`
      : undefined
    : selected
      ? `switcher-item-${selected.id}`
      : undefined;

  return (
    <div
      className="flex min-h-screen items-start justify-center bg-transparent p-0 text-slate-900 dark:text-slate-100"
      onKeyDown={onKeyDown}
    >
      <section
        className="flex h-screen w-full max-w-[640px] flex-col overflow-hidden rounded-2xl border border-slate-200/80 bg-white/95 shadow-2xl shadow-slate-900/10 backdrop-blur dark:border-white/10 dark:bg-slate-950/95 dark:shadow-black/40"
        aria-label="Quick Switcher"
      >
        <div className="border-b border-slate-200/80 px-4 py-3 dark:border-white/10">
          <input
            ref={inputRef}
            value={query}
            onChange={(event) => {
              setQuery(event.target.value);
              setSelectedIndex(0);
              setPaletteOpen(false);
            }}
            role="combobox"
            aria-expanded={items.length > 0}
            aria-controls="quick-switcher-list"
            aria-activedescendant={activeDescendant}
            aria-autocomplete="list"
            aria-label="Search devices or enter a connection target"
            placeholder="Search machines or type a host"
            className="w-full bg-transparent text-[17px] outline-none placeholder:text-slate-400 dark:placeholder:text-slate-500"
            autoFocus
          />
        </div>

        <ul
          id="quick-switcher-list"
          role="listbox"
          aria-label="Matching devices"
          className="min-h-0 flex-1 overflow-y-auto px-2 py-2"
        >
          {items.length === 0 ? (
            <li className="px-3 py-8 text-center text-sm text-slate-500">
              No matching machines
            </li>
          ) : (
            items.map((item, index) => {
              const selectedRow = index === currentIndex;
              const shortcut = index < 9 ? String(index + 1) : null;
              if (item.kind === "direct") {
                return (
                  <li
                    key={item.id}
                    id={`switcher-item-${item.id}`}
                    role="option"
                    aria-selected={selectedRow}
                    className={`flex cursor-pointer items-center gap-3 rounded-xl px-3 py-2 ${
                      selectedRow
                        ? "bg-teal-600 text-white"
                        : "hover:bg-slate-100 dark:hover:bg-white/5"
                    }`}
                    onMouseEnter={() => setSelectedIndex(index)}
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={() => void activateItem(item)}
                  >
                    <ProtocolIcon
                      protocol={item.preview.protocol ?? "ssh"}
                      className="h-4 w-4 shrink-0"
                    />
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-sm font-medium">
                        Connect to {item.preview.label}
                      </p>
                      <p
                        className={`truncate text-xs ${
                          selectedRow
                            ? "text-teal-50"
                            : "text-slate-500 dark:text-slate-400"
                        }`}
                      >
                        {item.preview.needsProtocolPick
                          ? "Pick RDP, SSH, VNC, or RustDesk"
                          : protocolLabel(item.preview.protocol ?? "url")}
                      </p>
                    </div>
                    {shortcut ? (
                      <kbd
                        className={`rounded-md px-1.5 py-0.5 text-[10px] ${
                          selectedRow
                            ? "bg-white/15 text-white"
                            : "bg-slate-100 text-slate-500 dark:bg-white/10 dark:text-slate-300"
                        }`}
                      >
                        {shortcut}
                      </kbd>
                    ) : null}
                  </li>
                );
              }

              const device = item.device;
              const sources = deviceSources(device);
              return (
                <li
                  key={item.id}
                  id={`switcher-item-${item.id}`}
                  role="option"
                  aria-selected={selectedRow}
                  className={`flex cursor-pointer items-center gap-3 rounded-xl px-3 py-2 ${
                    selectedRow
                      ? "bg-teal-600 text-white"
                      : "hover:bg-slate-100 dark:hover:bg-white/5"
                  }`}
                  onMouseEnter={() => setSelectedIndex(index)}
                  onMouseDown={(event) => event.preventDefault()}
                  onClick={() => void activateItem(item)}
                >
                  <StatusDot status={device.online_status} />
                  <span
                    className={
                      selectedRow
                        ? "text-white"
                        : "text-slate-500 dark:text-slate-300"
                    }
                  >
                    <OsIcon os={device.os_hint} />
                  </span>
                  <div className="min-w-0 flex-1">
                    <p className="truncate text-sm font-medium">
                      {deviceTitle(device)}
                    </p>
                    <p
                      className={`truncate text-xs ${
                        selectedRow
                          ? "text-teal-50"
                          : "text-slate-500 dark:text-slate-400"
                      }`}
                    >
                      {deviceSubtitle(device)}
                    </p>
                  </div>
                  <div className="flex shrink-0 items-center gap-1.5">
                    {sources[0] ? (
                      <span
                        className={`rounded-full px-1.5 py-0.5 text-[10px] ${
                          selectedRow
                            ? "bg-white/15 text-white"
                            : "bg-slate-100 text-slate-600 dark:bg-white/10 dark:text-slate-300"
                        }`}
                      >
                        {sources[0]}
                      </span>
                    ) : null}
                    <span
                      className={`rounded-full px-1.5 py-0.5 text-[10px] ${
                        selectedRow
                          ? "bg-white/15 text-white"
                          : "bg-teal-50 text-teal-700 dark:bg-teal-500/15 dark:text-teal-200"
                      }`}
                    >
                      {protocolLabel(device.default_protocol)}
                    </span>
                    {device.pinned ? <PinIcon className="h-3.5 w-3.5" /> : null}
                    {shortcut ? (
                      <kbd
                        className={`rounded-md px-1.5 py-0.5 text-[10px] ${
                          selectedRow
                            ? "bg-white/15 text-white"
                            : "bg-slate-100 text-slate-500 dark:bg-white/10 dark:text-slate-300"
                        }`}
                      >
                        {shortcut}
                      </kbd>
                    ) : null}
                  </div>
                </li>
              );
            })
          )}
        </ul>

        {paletteOpen ? (
          <ActionPalette
            actions={paletteActions}
            selectedIndex={currentPaletteIndex}
            onHover={setPaletteIndex}
            onRun={(action) => void runPaletteAction(action)}
          />
        ) : null}

        <footer className="flex items-center justify-between gap-3 border-t border-slate-200/80 px-4 py-2 text-[11px] text-slate-500 dark:border-white/10 dark:text-slate-400">
          <div className="flex flex-wrap gap-3">
            <span>Enter Connect</span>
            <span>{shortcutModLabel()}+K Actions</span>
            <span>Esc Close</span>
          </div>
          {toast ? (
            <p
              role="status"
              data-testid="switcher-toast"
              className={
                toast.tone === "error"
                  ? "text-rose-600 dark:text-rose-300"
                  : "text-teal-700 dark:text-teal-300"
              }
            >
              {toast.message}
            </p>
          ) : (
            <p className="text-slate-400">{items.length} shown</p>
          )}
        </footer>
      </section>
    </div>
  );
}
