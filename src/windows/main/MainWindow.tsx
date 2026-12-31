import {
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from "react";
import DeviceFormModal, {
  type DeviceFormSeed,
} from "../../components/DeviceFormModal";
import SettingsView from "../../components/SettingsView";
import { subscribeAppEvents } from "../../lib/events";
import {
  clearRecents,
  deleteDevice,
  getSnapshot,
  launchDevice,
  launchRecent as relaunchRecent,
  refreshDiscovery,
  removeRecent,
  setDeviceHidden,
  splitMergedDevice,
} from "../../lib/ipc";
import { useThemeEffect } from "../../lib/theme";
import type { AppSnapshot, Device, RecentLaunch } from "../../lib/types";
import { isOnboardingDismissed } from "../../lib/onboarding";
import DeviceInspector from "./DeviceInspector";
import DeviceList from "./DeviceList";
import {
  filterAndSortDevices,
  filterRecents,
  parseNavigateSection,
  visibleRecents,
  type SidebarView,
  type SortMode,
} from "./filters";
import Sidebar from "./Sidebar";

type FormState =
  | { mode: "add"; device: null; seed: DeviceFormSeed | null }
  | { mode: "edit"; device: Device; seed: null };

function errorMessage(err: unknown, fallback: string): string {
  return err instanceof Error ? err.message : fallback;
}

function cloneDevice(device: Device): Device {
  return {
    ...device,
    endpoints: device.endpoints.map((endpoint) => ({ ...endpoint })),
    tags: [...device.tags],
    ip_addresses: [...device.ip_addresses],
  };
}

function cloneSnapshot(snapshot: AppSnapshot): AppSnapshot {
  return {
    ...snapshot,
    devices: snapshot.devices.map(cloneDevice),
    recents: snapshot.recents.map((recent) => ({ ...recent })),
    providers: snapshot.providers.map((provider) => ({ ...provider })),
    settings: {
      ...snapshot.settings,
      preferred_apps: { ...snapshot.settings.preferred_apps },
      rdp_folders: [...snapshot.settings.rdp_folders],
    },
  };
}

export default function MainWindow() {
  const searchRef = useRef<HTMLInputElement>(null);
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [view, setView] = useState<SidebarView>({ kind: "all" });
  const [query, setQuery] = useState("");
  const [sort, setSort] = useState<SortMode>("default");
  const [selectedId, setSelectedId] = useState<string | null>(null);
  const [selectedRecentId, setSelectedRecentId] = useState<string | null>(null);
  const [showHidden, setShowHidden] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const [form, setForm] = useState<FormState | null>(null);
  const [onboardingVisible, setOnboardingVisible] = useState(
    () => !isOnboardingDismissed(),
  );
  const [status, setStatus] = useState<string | null>(null);

  const theme = snapshot?.settings.theme ?? "system";
  useThemeEffect(theme);

  const reload = useCallback(async () => {
    const next = cloneSnapshot(await getSnapshot());
    setSnapshot(next);
    return next;
  }, []);

  useEffect(() => {
    let cancelled = false;
    getSnapshot()
      .then((next) => {
        if (!cancelled) {
          setSnapshot(cloneSnapshot(next));
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setLoadError(errorMessage(err, "Could not load machines"));
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unsubscribe: (() => void) | undefined;
    const refreshSnapshot = () => {
      void getSnapshot().then((next) => {
        if (!cancelled) {
          setSnapshot(cloneSnapshot(next));
        }
      });
    };
    void subscribeAppEvents({
      "farhop://devices-updated": (devices) => {
        setSnapshot((current) =>
          current ? { ...current, devices: devices.map(cloneDevice) } : current,
        );
        refreshSnapshot();
      },
      "farhop://status-updated": (providers) => {
        setSnapshot((current) =>
          current
            ? {
                ...current,
                providers: providers.map((provider) => ({ ...provider })),
              }
            : current,
        );
        refreshSnapshot();
      },
      "farhop://navigate": (section) => {
        const parsed = parseNavigateSection(section);
        setView(parsed.view);
        if (parsed.deviceId) {
          setSelectedId(parsed.deviceId);
          setView({ kind: "all" });
        }
        if (parsed.openAdd) {
          setForm({ mode: "add", device: null, seed: null });
        }
        if (parsed.view.kind !== "settings") {
          setQuery("");
        }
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
  }, []);

  const devices = useMemo(() => snapshot?.devices ?? [], [snapshot]);
  const recents = useMemo(() => snapshot?.recents ?? [], [snapshot]);
  const providers = useMemo(() => snapshot?.providers ?? [], [snapshot]);

  const visible = useMemo(
    () => filterAndSortDevices(devices, view, query, recents, sort, showHidden),
    [devices, query, recents, showHidden, sort, view],
  );
  const shownRecents = useMemo(
    () => visibleRecents(recents, devices, showHidden),
    [devices, recents, showHidden],
  );
  const listedRecents = useMemo(
    () => filterRecents(shownRecents, query),
    [query, shownRecents],
  );

  const selectedDevice = visible.find((item) => item.id === selectedId) ?? null;
  const visibleSelectedId = selectedDevice?.id ?? null;
  const selectedRecent =
    listedRecents.find((item) => item.id === selectedRecentId) ?? null;
  const visibleSelectedRecentId = selectedRecent?.id ?? null;

  const existingNicknames = useMemo(
    () =>
      devices
        .map((item) => item.nickname)
        .filter((item): item is string => Boolean(item)),
    [devices],
  );

  const moveSelection = useCallback(
    (delta: number) => {
      if (visible.length === 0) {
        return;
      }
      const currentIndex = visible.findIndex((item) => item.id === selectedId);
      const nextIndex =
        currentIndex < 0
          ? delta > 0
            ? 0
            : visible.length - 1
          : (currentIndex + delta + visible.length) % visible.length;
      setSelectedId(visible[nextIndex]?.id ?? null);
    },
    [selectedId, visible],
  );

  const moveRecentSelection = useCallback(
    (delta: number) => {
      if (listedRecents.length === 0) {
        return;
      }
      const currentIndex = listedRecents.findIndex(
        (item) => item.id === selectedRecentId,
      );
      const nextIndex =
        currentIndex < 0
          ? delta > 0
            ? 0
            : listedRecents.length - 1
          : (currentIndex + delta + listedRecents.length) %
            listedRecents.length;
      setSelectedRecentId(listedRecents[nextIndex]?.id ?? null);
    },
    [listedRecents, selectedRecentId],
  );

  const connectDevice = useCallback(
    async (device: Device) => {
      try {
        await launchDevice(device.id);
        setStatus(`Connecting to ${device.display_name}.`);
        await reload();
      } catch (err: unknown) {
        setStatus(errorMessage(err, "Could not launch device"));
      }
    },
    [reload],
  );

  const launchRecent = useCallback(
    async (recent: RecentLaunch) => {
      try {
        await relaunchRecent(recent.id);
        if (recent.device_id) {
          setSelectedId(recent.device_id);
        }
        await reload();
      } catch (err: unknown) {
        setStatus(errorMessage(err, "Could not launch recent"));
      }
    },
    [reload],
  );

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const target = event.target as HTMLElement | null;
    const typing =
      target instanceof HTMLInputElement ||
      target instanceof HTMLTextAreaElement ||
      target instanceof HTMLSelectElement;
    const mod = event.metaKey || event.ctrlKey;

    if (form) {
      return;
    }

    if (mod && event.key.toLowerCase() === "n") {
      event.preventDefault();
      setForm({ mode: "add", device: null, seed: null });
      return;
    }

    if (event.key === "/" && !typing) {
      event.preventDefault();
      searchRef.current?.focus();
      return;
    }

    if (view.kind === "settings") {
      return;
    }

    const searchFocused = target === searchRef.current;
    if (view.kind === "recents") {
      if (event.key === "ArrowDown") {
        event.preventDefault();
        moveRecentSelection(1);
        return;
      }
      if (event.key === "ArrowUp") {
        event.preventDefault();
        moveRecentSelection(-1);
        return;
      }
      if (
        event.key === "Enter" &&
        selectedRecent &&
        (!typing || searchFocused)
      ) {
        event.preventDefault();
        void launchRecent(selectedRecent);
      }
      return;
    }

    if (event.key === "ArrowDown") {
      event.preventDefault();
      moveSelection(1);
      return;
    }
    if (event.key === "ArrowUp") {
      event.preventDefault();
      moveSelection(-1);
      return;
    }
    if (event.key === "Enter" && selectedDevice && (!typing || searchFocused)) {
      event.preventDefault();
      void connectDevice(selectedDevice);
    }
  };

  async function onRefresh() {
    setRefreshing(true);
    try {
      await refreshDiscovery();
      await reload();
    } catch (err: unknown) {
      setStatus(errorMessage(err, "Could not refresh discovery"));
    } finally {
      setRefreshing(false);
    }
  }

  async function onCopyAddress(address: string) {
    try {
      await navigator.clipboard.writeText(address);
      setStatus("Address copied.");
    } catch {
      setStatus("Could not copy address.");
    }
  }

  async function onToggleHidden(device: Device) {
    try {
      await setDeviceHidden(device.id, !device.hidden);
      await reload();
    } catch (err: unknown) {
      setStatus(errorMessage(err, "Could not update hidden state"));
    }
  }

  async function onDelete(device: Device) {
    const confirmed = window.confirm(
      `Delete ${device.display_name}? This removes the saved device.`,
    );
    if (!confirmed) {
      return;
    }
    try {
      await deleteDevice(device.id);
      setSelectedId(null);
      await reload();
    } catch (err: unknown) {
      setStatus(errorMessage(err, "Could not delete device"));
    }
  }

  async function onSplit(
    device: Device,
    source: Device["endpoints"][number]["source"],
    sourceKey: string,
  ) {
    try {
      await splitMergedDevice(device.id, source, sourceKey);
      await reload();
      setStatus("Split the merged source from this device.");
    } catch (err: unknown) {
      setStatus(errorMessage(err, "Could not split device"));
    }
  }

  if (loadError) {
    return (
      <main className="p-6 text-rose-600" role="alert">
        {loadError}
      </main>
    );
  }

  if (!snapshot) {
    return (
      <main className="p-6 text-slate-500" data-testid="main-window-loading">
        Loading machines...
      </main>
    );
  }

  return (
    <div
      className="relative flex h-screen min-h-0 overflow-hidden bg-white text-slate-900 dark:bg-slate-950 dark:text-slate-100"
      onKeyDown={onKeyDown}
      data-testid="main-window"
    >
      <Sidebar
        devices={devices}
        recents={shownRecents}
        query={query}
        providers={providers}
        view={view}
        showHidden={showHidden}
        refreshing={refreshing}
        onSelectView={(next) => {
          setView(next);
          if (next.kind !== "settings") {
            setQuery("");
          }
        }}
        onToggleHidden={() => setShowHidden((current) => !current)}
        onRefresh={() => void onRefresh()}
        onAddDevice={() => setForm({ mode: "add", device: null, seed: null })}
        onLaunchRecent={(recent) => void launchRecent(recent)}
        onSaveRecent={(recent) =>
          setForm({ mode: "add", device: null, seed: recent })
        }
        onRemoveRecent={(recentId) => {
          void removeRecent(recentId).then(() => reload());
        }}
        onClearRecents={() => {
          void clearRecents().then(() => reload());
        }}
      />

      {view.kind === "settings" ? (
        <main className="min-w-0 flex-1 overflow-y-auto">
          <div className="border-b border-slate-200 px-4 py-3 dark:border-white/10">
            <button
              type="button"
              className="rounded-md border border-slate-300 px-3 py-1 text-sm dark:border-slate-600"
              onClick={() => setView({ kind: "all" })}
            >
              Back to Machines
            </button>
          </div>
          <SettingsView
            onSettingsChanged={(next) => {
              setSnapshot((current) =>
                current ? { ...current, settings: next } : current,
              );
            }}
          />
        </main>
      ) : (
        <main className="flex min-w-0 flex-1">
          <DeviceList
            devices={visible}
            recents={shownRecents}
            recentsView={view.kind === "recents"}
            query={query}
            sort={sort}
            selectedId={visibleSelectedId}
            selectedRecentId={visibleSelectedRecentId}
            showOnboarding={onboardingVisible}
            searchRef={searchRef}
            onQueryChange={setQuery}
            onSortChange={setSort}
            onSelectDevice={setSelectedId}
            onSelectRecent={setSelectedRecentId}
            onConnectDevice={(device) => void connectDevice(device)}
            onAddDevice={() =>
              setForm({ mode: "add", device: null, seed: null })
            }
            onLaunchRecent={(recent) => void launchRecent(recent)}
            onSaveRecent={(recent) =>
              setForm({ mode: "add", device: null, seed: recent })
            }
            onRemoveRecent={(recentId) => {
              void removeRecent(recentId).then(() => reload());
            }}
            onClearRecents={() => {
              void clearRecents().then(() => reload());
            }}
            onDismissOnboarding={() => setOnboardingVisible(false)}
            onOpenSettings={() => setView({ kind: "settings" })}
          />

          {selectedDevice ? (
            <div className="absolute inset-y-0 right-0 z-20 w-full max-w-md shadow-xl lg:static lg:z-0 lg:max-w-none lg:shadow-none">
              <DeviceInspector
                device={selectedDevice}
                onClose={() => setSelectedId(null)}
                onEdit={(device) =>
                  setForm({ mode: "edit", device, seed: null })
                }
                onSave={(device) =>
                  setForm({ mode: "add", device: null, seed: device })
                }
                onDeviceChange={(device) => {
                  setSnapshot((current) =>
                    current
                      ? {
                          ...current,
                          devices: current.devices.map((item) =>
                            item.id === device.id ? device : item,
                          ),
                        }
                      : current,
                  );
                  void reload();
                }}
                onLaunchAddress={(device, host) => {
                  void launchDevice(device.id, null, host).then(() => reload());
                }}
                onLaunchEndpoint={(device, protocol, host) => {
                  void launchDevice(device.id, protocol, host).then(() =>
                    reload(),
                  );
                }}
                onCopyAddress={(address) => void onCopyAddress(address)}
                onSplit={(device, source, sourceKey) =>
                  void onSplit(device, source, sourceKey)
                }
                onToggleHidden={(device) => void onToggleHidden(device)}
                onDelete={(device) => void onDelete(device)}
              />
            </div>
          ) : null}
        </main>
      )}

      {form ? (
        <DeviceFormModal
          mode={form.mode}
          device={form.device}
          seed={form.seed}
          existingNicknames={existingNicknames}
          onClose={() => setForm(null)}
          onSaved={() => {
            void reload().then(() => setForm(null));
          }}
        />
      ) : null}

      {status ? (
        <p className="sr-only" role="status">
          {status}
        </p>
      ) : null}
    </div>
  );
}
