import { useEffect, useState } from "react";
import { subscribeAppEvents } from "./lib/events";
import { getSnapshot } from "./lib/ipc";
import { useThemeEffect } from "./lib/theme";
import MainWindow from "./windows/main/MainWindow";
import QuickSwitcher from "./windows/quick-switcher/QuickSwitcher";

function viewFromHash(hash: string): "main" | "quick" {
  return hash.replace(/^#/, "") === "quick" ? "quick" : "main";
}

export default function App() {
  const [view, setView] = useState<"main" | "quick">(() =>
    viewFromHash(window.location.hash),
  );
  const [theme, setTheme] = useState("system");

  useThemeEffect(theme);

  useEffect(() => {
    const onHashChange = () => setView(viewFromHash(window.location.hash));
    window.addEventListener("hashchange", onHashChange);
    return () => window.removeEventListener("hashchange", onHashChange);
  }, []);

  useEffect(() => {
    let cancelled = false;
    getSnapshot()
      .then((snapshot) => {
        if (!cancelled) {
          setTheme(snapshot.settings.theme);
        }
      })
      .catch(() => {
        // Theme stays at the system default if the snapshot is unavailable.
      });
    return () => {
      cancelled = true;
    };
  }, []);

  useEffect(() => {
    let cancelled = false;
    let unsubscribe: (() => void) | undefined;
    void subscribeAppEvents({
      "farhop://devices-updated": () => {
        void getSnapshot().then((snapshot) => {
          if (!cancelled) {
            setTheme(snapshot.settings.theme);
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
  }, []);

  if (view === "quick") {
    return <QuickSwitcher />;
  }

  return <MainWindow />;
}
