import { render } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";
import {
  applyTheme,
  normalizeThemePreference,
  resolveTheme,
  useThemeEffect,
} from "./theme";

type MediaListener = (event: MediaQueryListEvent) => void;

function mockMatchMedia(matches: boolean): {
  listeners: Set<MediaListener>;
} {
  const listeners = new Set<MediaListener>();
  const media = {
    matches,
    media: "(prefers-color-scheme: dark)",
    onchange: null,
    addEventListener: (_event: string, listener: MediaListener) => {
      listeners.add(listener);
    },
    removeEventListener: (_event: string, listener: MediaListener) => {
      listeners.delete(listener);
    },
    addListener: (listener: MediaListener) => {
      listeners.add(listener);
    },
    removeListener: (listener: MediaListener) => {
      listeners.delete(listener);
    },
    dispatchEvent: () => true,
  } as unknown as MediaQueryList;

  window.matchMedia = vi.fn().mockReturnValue(media);
  return { listeners };
}

function ThemeProbe({ theme }: { theme: string }) {
  useThemeEffect(theme);
  return null;
}

afterEach(() => {
  document.documentElement.className = "";
  document.documentElement.removeAttribute("data-theme");
  document.documentElement.style.colorScheme = "";
  vi.restoreAllMocks();
});

describe("theme helpers", () => {
  it("normalizes unknown values to system", () => {
    expect(normalizeThemePreference("neon")).toBe("system");
    expect(normalizeThemePreference("dark")).toBe("dark");
  });

  it("resolves system using prefers-color-scheme", () => {
    expect(resolveTheme("system", true)).toBe("dark");
    expect(resolveTheme("system", false)).toBe("light");
    expect(resolveTheme("light", true)).toBe("light");
  });

  it("applies light and dark classes to the document element", () => {
    mockMatchMedia(false);
    expect(applyTheme("light")).toBe("light");
    expect(document.documentElement.classList.contains("light")).toBe(true);
    expect(document.documentElement.dataset.theme).toBe("light");

    expect(applyTheme("dark")).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.classList.contains("light")).toBe(false);
    expect(document.documentElement.dataset.theme).toBe("dark");
  });

  it("applies system theme from prefers-color-scheme", () => {
    mockMatchMedia(true);
    expect(applyTheme("system")).toBe("dark");
    expect(document.documentElement.classList.contains("dark")).toBe(true);
    expect(document.documentElement.dataset.theme).toBe("system");

    mockMatchMedia(false);
    expect(applyTheme("system")).toBe("light");
    expect(document.documentElement.classList.contains("light")).toBe(true);
  });
});

describe("useThemeEffect", () => {
  it("applies the selected theme and follows system changes", () => {
    const { listeners } = mockMatchMedia(false);
    const { rerender } = render(<ThemeProbe theme="system" />);
    expect(document.documentElement.classList.contains("light")).toBe(true);

    const media = window.matchMedia("(prefers-color-scheme: dark)");
    Object.defineProperty(media, "matches", { value: true });
    for (const listener of listeners) {
      listener({ matches: true } as MediaQueryListEvent);
    }
    expect(document.documentElement.classList.contains("dark")).toBe(true);

    rerender(<ThemeProbe theme="dark" />);
    expect(document.documentElement.dataset.theme).toBe("dark");
  });
});
