import type { Device, ProviderStatus, RecentLaunch } from "../../lib/types";
import {
  collectTags,
  countOnline,
  filterRecents,
  providerForSource,
  sourceCount,
  SOURCE_FILTERS,
  type SidebarView,
} from "./filters";

export type SidebarProps = {
  devices: Device[];
  recents: RecentLaunch[];
  query: string;
  providers: ProviderStatus[];
  view: SidebarView;
  showHidden: boolean;
  refreshing: boolean;
  onSelectView: (view: SidebarView) => void;
  onToggleHidden: () => void;
  onRefresh: () => void;
  onAddDevice: () => void;
  onLaunchRecent: (recent: RecentLaunch) => void;
  onSaveRecent: (recent: RecentLaunch) => void;
  onRemoveRecent: (recentId: string) => void;
  onClearRecents: () => void;
};

function navButtonClass(active: boolean): string {
  return `flex w-full items-center justify-between rounded-lg px-3 py-2 text-left text-sm ${
    active
      ? "bg-teal-600 text-white"
      : "text-slate-700 hover:bg-slate-200/80 dark:text-slate-200 dark:hover:bg-white/10"
  }`;
}

function sourceDot(provider: ProviderStatus | undefined): string {
  if (!provider) {
    return "bg-slate-400";
  }
  if (provider.available && provider.enabled) {
    return "bg-emerald-500";
  }
  if (provider.enabled) {
    return "bg-amber-400";
  }
  return "bg-slate-400";
}

export default function Sidebar({
  devices,
  recents,
  query,
  providers,
  view,
  showHidden,
  refreshing,
  onSelectView,
  onToggleHidden,
  onRefresh,
  onAddDevice,
  onLaunchRecent,
  onSaveRecent,
  onRemoveRecent,
  onClearRecents,
}: SidebarProps) {
  const counts = countOnline(devices);
  const tags = collectTags(devices);
  const hiddenCount = devices.filter((device) => device.hidden).length;
  const visibleRecents = filterRecents(recents, query).slice(0, 10);

  return (
    <nav
      aria-label="Machine library"
      className="flex h-full w-56 shrink-0 flex-col border-r border-slate-200 bg-slate-50 text-slate-900 dark:border-white/10 dark:bg-slate-950 dark:text-slate-100"
    >
      <div className="border-b border-slate-200 px-4 py-4 dark:border-white/10">
        <p className="text-xs uppercase tracking-[0.2em] text-teal-600 dark:text-teal-300">
          Farhop
        </p>
        <h1 className="mt-1 text-lg font-semibold">Machines</h1>
      </div>

      <div className="min-h-0 flex-1 overflow-y-auto px-2 py-3">
        <div className="space-y-1">
          <button
            type="button"
            className={navButtonClass(view.kind === "all")}
            aria-current={view.kind === "all" ? "page" : undefined}
            aria-label="All Machines"
            onClick={() => onSelectView({ kind: "all" })}
          >
            <span>All Machines</span>
            <span className="text-xs opacity-80">
              {counts.online}/{counts.total}
            </span>
          </button>
          <button
            type="button"
            className={navButtonClass(view.kind === "pinned")}
            aria-current={view.kind === "pinned" ? "page" : undefined}
            onClick={() => onSelectView({ kind: "pinned" })}
          >
            Pinned
          </button>
          <button
            type="button"
            className={navButtonClass(view.kind === "recents")}
            aria-current={view.kind === "recents" ? "page" : undefined}
            onClick={() => onSelectView({ kind: "recents" })}
          >
            Recents
          </button>
        </div>

        {view.kind === "recents" ? (
          <div className="mt-3 space-y-2 px-1" data-testid="sidebar-recents">
            {visibleRecents.length === 0 ? (
              <p className="px-2 text-xs text-slate-500">
                {recents.length === 0 || !query.trim()
                  ? "No recent launches."
                  : "No matching recents."}
              </p>
            ) : (
              visibleRecents.map((recent) => (
                <div
                  key={recent.id}
                  className="rounded-lg border border-slate-200 px-2 py-2 text-xs dark:border-white/10"
                >
                  <p className="truncate font-medium">{recent.label}</p>
                  <div className="mt-2 flex flex-wrap gap-1">
                    <button
                      type="button"
                      className="rounded-md bg-teal-500 px-2 py-0.5 text-[11px] font-medium text-slate-950"
                      onClick={() => onLaunchRecent(recent)}
                    >
                      Launch
                    </button>
                    <button
                      type="button"
                      className="rounded-md border border-slate-300 px-2 py-0.5 text-[11px] dark:border-slate-600"
                      onClick={() => onSaveRecent(recent)}
                    >
                      Save as Device
                    </button>
                    <button
                      type="button"
                      className="rounded-md px-2 py-0.5 text-[11px] text-rose-600 dark:text-rose-300"
                      onClick={() => onRemoveRecent(recent.id)}
                    >
                      Remove
                    </button>
                  </div>
                </div>
              ))
            )}
            {visibleRecents.length > 0 ? (
              <button
                type="button"
                className="w-full rounded-md px-2 py-1 text-left text-xs text-slate-500 hover:text-slate-800 dark:hover:text-slate-200"
                onClick={onClearRecents}
              >
                Clear Recents
              </button>
            ) : null}
          </div>
        ) : null}

        <p className="mt-5 px-3 text-[11px] uppercase tracking-wide text-slate-500">
          Sources
        </p>
        <div className="mt-1 space-y-1">
          {SOURCE_FILTERS.map((item) => {
            const provider = providerForSource(providers, item.source);
            const active =
              view.kind === "source" && view.source === item.source;
            return (
              <button
                key={item.source}
                type="button"
                className={navButtonClass(active)}
                aria-current={active ? "page" : undefined}
                aria-label={item.label}
                onClick={() =>
                  onSelectView({ kind: "source", source: item.source })
                }
              >
                <span className="flex min-w-0 items-center gap-2">
                  <span
                    className={`h-2 w-2 shrink-0 rounded-full ${sourceDot(provider)}`}
                    aria-hidden="true"
                  />
                  <span className="truncate">{item.label}</span>
                </span>
                <span className="text-xs opacity-80">
                  {sourceCount(devices, item.source, showHidden)}
                </span>
              </button>
            );
          })}
        </div>

        <p className="mt-5 px-3 text-[11px] uppercase tracking-wide text-slate-500">
          Tags
        </p>
        <div className="mt-1 space-y-1">
          {tags.length === 0 ? (
            <p className="px-3 text-xs text-slate-500">No tags yet.</p>
          ) : (
            tags.map((tag) => {
              const active = view.kind === "tag" && view.tag === tag;
              return (
                <button
                  key={tag}
                  type="button"
                  className={navButtonClass(active)}
                  aria-current={active ? "page" : undefined}
                  onClick={() => onSelectView({ kind: "tag", tag })}
                >
                  {tag}
                </button>
              );
            })
          )}
        </div>

        <label className="mt-5 flex items-center gap-2 px-3 text-sm">
          <input
            type="checkbox"
            checked={showHidden}
            onChange={onToggleHidden}
            aria-label="Show hidden machines"
          />
          Hidden
          {hiddenCount > 0 ? (
            <span className="text-xs text-slate-500">({hiddenCount})</span>
          ) : null}
        </label>
      </div>

      <div className="space-y-2 border-t border-slate-200 px-3 py-3 dark:border-white/10">
        <button
          type="button"
          className={navButtonClass(view.kind === "settings")}
          aria-current={view.kind === "settings" ? "page" : undefined}
          onClick={() => onSelectView({ kind: "settings" })}
        >
          Settings
        </button>
        <button
          type="button"
          className="flex w-full items-center justify-center rounded-lg border border-slate-300 px-3 py-2 text-sm dark:border-slate-600"
          onClick={onRefresh}
          disabled={refreshing}
        >
          <span
            className={
              refreshing
                ? "mr-2 inline-block h-3 w-3 animate-spin rounded-full border-2 border-slate-400 border-t-transparent"
                : "hidden"
            }
            aria-hidden="true"
          />
          {refreshing ? "Refreshing..." : "Refresh Discovery"}
        </button>
        <button
          type="button"
          className="w-full rounded-lg bg-teal-500 px-3 py-2 text-sm font-semibold text-slate-950"
          onClick={onAddDevice}
        >
          Add Device
        </button>
      </div>
    </nav>
  );
}
