import { useEffect } from "react";

export type ThemePreference = "light" | "dark" | "system";

const THEME_CLASSES = ["light", "dark"] as const;

export function normalizeThemePreference(theme: string): ThemePreference {
  if (theme === "light" || theme === "dark" || theme === "system") {
    return theme;
  }
  return "system";
}

export function systemPrefersDark(): boolean {
  if (
    typeof window === "undefined" ||
    typeof window.matchMedia !== "function"
  ) {
    return false;
  }
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function resolveTheme(
  theme: string,
  prefersDark = systemPrefersDark(),
): "light" | "dark" {
  const preference = normalizeThemePreference(theme);
  if (preference === "system") {
    return prefersDark ? "dark" : "light";
  }
  return preference;
}

export function applyTheme(
  theme: string,
  root: HTMLElement = document.documentElement,
): "light" | "dark" {
  const preference = normalizeThemePreference(theme);
  const resolved = resolveTheme(preference);
  for (const className of THEME_CLASSES) {
    root.classList.remove(className);
  }
  root.classList.add(resolved);
  root.dataset.theme = preference;
  root.style.colorScheme = resolved;
  return resolved;
}

export function useThemeEffect(theme: string): void {
  useEffect(() => {
    applyTheme(theme);
    if (
      normalizeThemePreference(theme) !== "system" ||
      typeof window === "undefined" ||
      typeof window.matchMedia !== "function"
    ) {
      return;
    }

    const media = window.matchMedia("(prefers-color-scheme: dark)");
    const onChange = () => {
      applyTheme("system");
    };
    if (typeof media.addEventListener === "function") {
      media.addEventListener("change", onChange);
      return () => media.removeEventListener("change", onChange);
    }
    media.addListener(onChange);
    return () => media.removeListener(onChange);
  }, [theme]);
}
