import type { RefObject } from "react";
import {
  deviceSources,
  deviceSubtitle,
  deviceTitle,
  protocolLabel,
} from "../../lib/search";
import type { Device, RecentLaunch } from "../../lib/types";
import OnboardingCard from "../../components/OnboardingCard";
import { OsIcon, PinIcon, ProtocolIcon } from "../quick-switcher/icons";
import { filterRecents, type SortMode } from "./filters";
import { StatusDot } from "./StatusDot";

export type DeviceListProps = {
  devices: Device[];
  recents: RecentLaunch[];
  recentsView: boolean;
  query: string;
  sort: SortMode;
  selectedId: string | null;
  selectedRecentId: string | null;
  showOnboarding: boolean;
  searchRef: RefObject<HTMLInputElement | null>;
  onQueryChange: (query: string) => void;
  onSortChange: (sort: SortMode) => void;
  onSelectDevice: (deviceId: string) => void;
  onSelectRecent: (recentId: string) => void;
  onConnectDevice: (device: Device) => void;
  onAddDevice: () => void;
  onLaunchRecent: (recent: RecentLaunch) => void;
  onSaveRecent: (recent: RecentLaunch) => void;
  onRemoveRecent: (recentId: string) => void;
  onClearRecents: () => void;
  onDismissOnboarding: () => void;
  onOpenSettings: () => void;
};

export default function DeviceList({
  devices,
  recents,
  recentsView,
  query,
  sort,
  selectedId,
  selectedRecentId,
  showOnboarding,
  searchRef,
  onQueryChange,
  onSortChange,
  onSelectDevice,
  onSelectRecent,
  onConnectDevice,
  onAddDevice,
  onLaunchRecent,
  onSaveRecent,
  onRemoveRecent,
  onClearRecents,
  onDismissOnboarding,
  onOpenSettings,
}: DeviceListProps) {
  const visibleRecents = recentsView ? filterRecents(recents, query) : recents;
  const recentsQuery = query.trim();

  return (
    <div className="flex h-full min-w-0 flex-1 flex-col bg-white text-slate-900 dark:bg-slate-950 dark:text-slate-100">
      <div className="flex flex-wrap items-center gap-2 border-b border-slate-200 px-4 py-3 dark:border-white/10">
        <input
          ref={searchRef}
          type="search"
          value={query}
          onChange={(event) => onQueryChange(event.target.value)}
          placeholder="Search machines"
          aria-label="Search machines"
          className="min-w-[12rem] flex-1 rounded-lg border border-slate-300 bg-white px-3 py-2 text-sm outline-none dark:border-slate-700 dark:bg-slate-900"
        />
        <label className="flex items-center gap-2 text-sm">
          <span className="sr-only">Sort devices</span>
          <select
            aria-label="Sort devices"
            className="rounded-lg border border-slate-300 bg-white px-2 py-2 text-sm dark:border-slate-700 dark:bg-slate-900"
            value={sort}
            onChange={(event) => onSortChange(event.target.value as SortMode)}
          >
            <option value="default">Default / Pinned</option>
            <option value="name">Name</option>
            <option value="online">Online First</option>
          </select>
        </label>
        <button
          type="button"
          className="rounded-lg bg-teal-500 px-3 py-2 text-sm font-semibold text-slate-950"
          onClick={onAddDevice}
        >
          + Add Device
        </button>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto p-4">
        {showOnboarding && !recentsView ? (
          <div className="mb-4">
            <OnboardingCard
              onDismiss={onDismissOnboarding}
              onOpenSettings={onOpenSettings}
            />
          </div>
        ) : null}

        {recentsView ? (
          <ul
            role="listbox"
            aria-label="Recent launches"
            className="space-y-2"
            tabIndex={0}
            data-testid="recents-list"
          >
            {visibleRecents.length === 0 ? (
              <li className="py-8 text-center text-sm text-slate-500">
                {recents.length === 0 || !recentsQuery
                  ? "No recent launches."
                  : "No matching recents."}
              </li>
            ) : (
              visibleRecents.map((recent) => {
                const selected = recent.id === selectedRecentId;
                return (
                  <li
                    key={recent.id}
                    id={`recent-option-${recent.id}`}
                    role="option"
                    aria-selected={selected}
                    className={`flex cursor-pointer flex-wrap items-center justify-between gap-2 rounded-xl border px-3 py-3 ${
                      selected
                        ? "border-teal-500 bg-teal-50 dark:bg-teal-500/10"
                        : "border-slate-200 hover:bg-slate-50 dark:border-white/10 dark:hover:bg-white/5"
                    }`}
                    onClick={() => onSelectRecent(recent.id)}
                  >
                    <div>
                      <p className="text-sm font-medium">{recent.label}</p>
                      <p className="text-xs text-slate-500">
                        {protocolLabel(recent.protocol)}
                      </p>
                    </div>
                    <div className="flex flex-wrap gap-2">
                      <button
                        type="button"
                        className="rounded-md bg-teal-500 px-3 py-1 text-sm font-semibold text-slate-950"
                        onClick={(event) => {
                          event.stopPropagation();
                          onLaunchRecent(recent);
                        }}
                      >
                        Connect
                      </button>
                      <button
                        type="button"
                        className="rounded-md border border-slate-300 px-3 py-1 text-sm dark:border-slate-600"
                        onClick={(event) => {
                          event.stopPropagation();
                          onSaveRecent(recent);
                        }}
                      >
                        Save as Device
                      </button>
                      <button
                        type="button"
                        className="rounded-md px-3 py-1 text-sm text-rose-600 dark:text-rose-300"
                        onClick={(event) => {
                          event.stopPropagation();
                          onRemoveRecent(recent.id);
                        }}
                      >
                        Remove
                      </button>
                    </div>
                  </li>
                );
              })
            )}
          </ul>
        ) : (
          <ul
            role="listbox"
            aria-label="Devices"
            className="space-y-2"
            tabIndex={0}
          >
            {devices.length === 0 ? (
              <li className="py-8 text-center text-sm text-slate-500">
                No matching machines.
              </li>
            ) : (
              devices.map((device) => {
                const selected = device.id === selectedId;
                const sources = deviceSources(device);
                return (
                  <li
                    key={device.id}
                    id={`device-option-${device.id}`}
                    role="option"
                    aria-selected={selected}
                    className={`flex cursor-pointer items-center gap-3 rounded-xl border px-3 py-3 ${
                      selected
                        ? "border-teal-500 bg-teal-50 dark:bg-teal-500/10"
                        : "border-slate-200 hover:bg-slate-50 dark:border-white/10 dark:hover:bg-white/5"
                    }`}
                    onClick={() => onSelectDevice(device.id)}
                  >
                    <StatusDot status={device.online_status} />
                    <span className="text-slate-500 dark:text-slate-300">
                      {device.os_hint ? (
                        <OsIcon os={device.os_hint} />
                      ) : (
                        <ProtocolIcon protocol={device.default_protocol} />
                      )}
                    </span>
                    <div className="min-w-0 flex-1">
                      <p className="truncate text-sm font-medium">
                        {deviceTitle(device)}
                        {device.hidden ? (
                          <span className="ml-2 text-xs text-slate-500">
                            Hidden
                          </span>
                        ) : null}
                      </p>
                      <p className="truncate text-xs text-slate-500 dark:text-slate-400">
                        {deviceSubtitle(device)}
                      </p>
                      <div className="mt-1 flex flex-wrap gap-1">
                        {sources.map((source) => (
                          <span
                            key={source}
                            className="rounded-full bg-slate-100 px-1.5 py-0.5 text-[10px] text-slate-600 dark:bg-white/10 dark:text-slate-300"
                          >
                            {source}
                          </span>
                        ))}
                      </div>
                    </div>
                    <span className="rounded-full bg-teal-50 px-2 py-0.5 text-[10px] text-teal-700 dark:bg-teal-500/15 dark:text-teal-200">
                      {protocolLabel(device.default_protocol)}
                    </span>
                    {device.pinned ? (
                      <PinIcon className="h-3.5 w-3.5 text-amber-500" />
                    ) : null}
                    <button
                      type="button"
                      className="rounded-md bg-teal-500 px-3 py-1 text-sm font-semibold text-slate-950"
                      onClick={(event) => {
                        event.stopPropagation();
                        onConnectDevice(device);
                      }}
                    >
                      Connect
                    </button>
                  </li>
                );
              })
            )}
          </ul>
        )}

        {recentsView && recents.length > 0 ? (
          <button
            type="button"
            className="mt-3 text-sm text-slate-500"
            onClick={onClearRecents}
          >
            Clear Recents
          </button>
        ) : null}
      </div>
    </div>
  );
}
