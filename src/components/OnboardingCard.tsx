import { useEffect, useMemo, useState } from "react";
import { detectInstalledClients, getSnapshot } from "../lib/ipc";
import {
  isOnboardingDismissed,
  persistOnboardingDismissed,
} from "../lib/onboarding";
import type { AppSnapshot, DetectedClient, DeviceSource } from "../lib/types";

export type OnboardingCardProps = {
  onDismiss: () => void;
  onOpenSettings: () => void;
  onTryQuickSwitcher?: () => void;
};

type DiscoveryCounts = {
  tailscale: number;
  lan: number;
  sshConfig: number;
  rdp: number;
};

function countBySource(snapshot: AppSnapshot, source: DeviceSource): number {
  const provider = snapshot.providers.find((item) => item.source === source);
  if (provider) {
    return provider.device_count;
  }
  return snapshot.devices.filter((device) =>
    device.endpoints.some((endpoint) => endpoint.source === source),
  ).length;
}

function discoveryCounts(snapshot: AppSnapshot): DiscoveryCounts {
  return {
    tailscale: countBySource(snapshot, "tailscale"),
    lan: countBySource(snapshot, "mdns"),
    sshConfig: countBySource(snapshot, "ssh_config"),
    rdp: countBySource(snapshot, "rdp_file"),
  };
}

export default function OnboardingCard({
  onDismiss,
  onOpenSettings,
  onTryQuickSwitcher,
}: OnboardingCardProps) {
  const [dismissed, setDismissed] = useState(isOnboardingDismissed);
  const [snapshot, setSnapshot] = useState<AppSnapshot | null>(null);
  const [clients, setClients] = useState<DetectedClient[]>([]);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (dismissed) {
      return;
    }
    let cancelled = false;
    Promise.all([getSnapshot(), detectInstalledClients()])
      .then(([nextSnapshot, nextClients]) => {
        if (!cancelled) {
          setSnapshot(nextSnapshot);
          setClients(nextClients);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(
            err instanceof Error ? err.message : "Could not load onboarding",
          );
        }
      });
    return () => {
      cancelled = true;
    };
  }, [dismissed]);

  const counts = useMemo(
    () => (snapshot ? discoveryCounts(snapshot) : null),
    [snapshot],
  );

  if (dismissed) {
    return null;
  }

  const dismiss = () => {
    persistOnboardingDismissed();
    setDismissed(true);
    onDismiss();
  };

  const tryQuickSwitcher = () => {
    if (onTryQuickSwitcher) {
      onTryQuickSwitcher();
      return;
    }
    window.location.hash = "#quick";
  };

  return (
    <section
      className="rounded-2xl border border-slate-700 bg-slate-900 p-5 text-slate-100 shadow-lg"
      aria-labelledby="farhop-onboarding-title"
      data-testid="onboarding-card"
    >
      <p className="text-xs uppercase tracking-[0.2em] text-teal-300">
        Welcome to Farhop
      </p>
      <h2 id="farhop-onboarding-title" className="mt-2 text-xl font-semibold">
        Your machines are ready to hop
      </h2>
      <p className="mt-2 text-sm text-slate-300">
        Farhop scans this computer and your networks on first launch. No account
        is required.
      </p>

      {error ? (
        <p className="mt-4 text-sm text-rose-300" role="alert">
          {error}
        </p>
      ) : null}

      <div className="mt-4 grid gap-4 md:grid-cols-2">
        <div>
          <h3 className="text-sm font-medium text-slate-200">
            Detected local clients
          </h3>
          <ul
            className="mt-2 space-y-1 text-sm"
            data-testid="onboarding-clients"
          >
            {clients.length === 0 ? (
              <li className="text-slate-400">Checking installed clients...</li>
            ) : (
              clients.map((client) => (
                <li
                  key={`${client.protocol}-${client.name}`}
                  className="flex items-center justify-between gap-2"
                >
                  <span>
                    {client.name}
                    <span className="ml-2 text-xs uppercase text-slate-400">
                      {client.protocol}
                    </span>
                  </span>
                  <span
                    className={
                      client.installed
                        ? "rounded-full bg-teal-500/20 px-2 py-0.5 text-xs text-teal-200"
                        : "rounded-full bg-slate-700 px-2 py-0.5 text-xs text-slate-300"
                    }
                  >
                    {client.installed ? "Installed" : "Not found"}
                  </span>
                </li>
              ))
            )}
          </ul>
        </div>

        <div>
          <h3 className="text-sm font-medium text-slate-200">
            Discovered machines
          </h3>
          <ul
            className="mt-2 space-y-1 text-sm text-slate-300"
            data-testid="onboarding-discovery"
          >
            <li>Tailscale: {counts?.tailscale ?? "..."}</li>
            <li>LAN: {counts?.lan ?? "..."}</li>
            <li>SSH Config: {counts?.sshConfig ?? "..."}</li>
            <li>.rdp: {counts?.rdp ?? "..."}</li>
          </ul>
          <p
            className="mt-3 text-sm text-slate-300"
            data-testid="onboarding-hotkey"
          >
            Quick Switcher hotkey:{" "}
            <span className="font-medium text-slate-100">
              {snapshot?.settings.global_hotkey ?? "..."}
            </span>
          </p>
        </div>
      </div>

      <div className="mt-5 flex flex-wrap gap-2">
        <button
          type="button"
          className="rounded-lg bg-teal-500 px-3 py-1.5 text-sm font-medium text-slate-950"
          onClick={tryQuickSwitcher}
        >
          Try Quick Switcher
        </button>
        <button
          type="button"
          className="rounded-lg border border-slate-600 px-3 py-1.5 text-sm text-slate-100"
          onClick={onOpenSettings}
        >
          Configure Settings
        </button>
        <button
          type="button"
          className="rounded-lg px-3 py-1.5 text-sm text-slate-300"
          onClick={dismiss}
        >
          Dismiss
        </button>
      </div>
    </section>
  );
}
