import { useEffect, useState } from "react";
import { hideQuickSwitcher, ping, type PingResponse } from "./lib/ipc";

const TAGLINE = "Every machine you own, one hop away.";

function viewFromHash(hash: string): "main" | "quick" {
  return hash.replace(/^#/, "") === "quick" ? "quick" : "main";
}

export default function App() {
  const [view, setView] = useState<"main" | "quick">(() =>
    viewFromHash(window.location.hash),
  );
  const [status, setStatus] = useState<PingResponse | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    const onHashChange = () => setView(viewFromHash(window.location.hash));
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  useEffect(() => {
    if (view !== "quick") {
      return;
    }
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        void hideQuickSwitcher();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [view]);

  useEffect(() => {
    let cancelled = false;
    ping()
      .then((response) => {
        if (!cancelled) {
          setStatus(response);
        }
      })
      .catch((err: unknown) => {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : "Ping failed");
        }
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const pingLabel = error
    ? `Ping failed: ${error}`
    : status
      ? `App ${status.appVersion}, core ${status.coreVersion}`
      : "Checking core...";

  if (view === "quick") {
    return (
      <main className="flex min-h-screen flex-col bg-slate-950 px-5 py-4 text-slate-100">
        <p className="text-xs uppercase tracking-[0.2em] text-teal-300">
          Quick Switcher
        </p>
        <h1 className="mt-2 text-2xl font-semibold">Farhop</h1>
        <p className="mt-1 text-sm text-slate-300">{TAGLINE}</p>
        <p className="mt-6 text-sm text-slate-400" data-testid="ping-status">
          {pingLabel}
        </p>
      </main>
    );
  }

  return (
    <main className="flex min-h-screen flex-col bg-slate-950 px-8 py-10 text-slate-100">
      <p className="text-xs uppercase tracking-[0.2em] text-teal-300">Farhop</p>
      <h1 className="mt-3 text-4xl font-semibold">Farhop</h1>
      <p className="mt-2 max-w-xl text-lg text-slate-300">{TAGLINE}</p>
      <p className="mt-8 text-sm text-slate-400" data-testid="ping-status">
        {pingLabel}
      </p>
    </main>
  );
}
