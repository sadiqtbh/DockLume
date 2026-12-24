import { getCurrentWindow } from "@tauri-apps/api/window";
import type { SettingsTheme } from "./config";

/** Remembers the last look so the window opens in it before the config loads. */
const CACHE_KEY = "docklume.settingsTheme";
const darkQuery = window.matchMedia("(prefers-color-scheme: dark)");
let current: SettingsTheme = "system";

const effective = (theme: SettingsTheme) => (theme === "system" ? (darkQuery.matches ? "dark" : "light") : theme);

export function cachedSettingsTheme(): SettingsTheme {
  try {
    const saved = localStorage.getItem(CACHE_KEY);
    if (saved === "light" || saved === "dark" || saved === "system") return saved;
  } catch {
    // Storage may be unavailable; follow Windows.
  }
  return "system";
}

/** Light, dark, or following the Windows app theme (and switching live with it). */
export function applySettingsTheme(theme: SettingsTheme) {
  current = theme;
  try {
    localStorage.setItem(CACHE_KEY, theme);
  } catch {
    // Not remembered; harmless.
  }
  const next = effective(theme);
  const root = document.documentElement;
  const paint = () => { root.dataset.theme = next; };
  if (root.dataset.theme && root.dataset.theme !== next && document.startViewTransition && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    document.startViewTransition(paint);
  } else {
    paint();
  }
  // The window's own frame and backdrop follow too; null means "as Windows".
  getCurrentWindow().setTheme(theme === "system" ? null : theme).catch(() => {});
}

darkQuery.addEventListener("change", () => {
  if (current === "system") document.documentElement.dataset.theme = effective("system");
});
