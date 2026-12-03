// Light, dark, or the system's appearance: the user's choice in Settings.
//
// The choice is kept in this webview's localStorage, not in settings.json, so
// it can be read synchronously before the first render and the window never
// opens in the wrong colors. It only affects how this app looks.
//
// The colors themselves are in styles/tokens.css, picked by `data-theme` on
// <html>: "light" or "dark", always resolved, never "system". Inside the app
// the window's own appearance is set too, so the title bar and the system's
// menus and scroll bars match.

import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";

export type Appearance = "system" | "light" | "dark";

export const APPEARANCES: readonly Appearance[] = ["system", "light", "dark"];

const STORAGE_KEY = "mneme.appearance";

function isAppearance(value: unknown): value is Appearance {
  return APPEARANCES.includes(value as Appearance);
}

/** The saved choice, or "system" when there is none (or storage is off). */
export function readAppearance(): Appearance {
  try {
    const saved = localStorage.getItem(STORAGE_KEY);
    return isAppearance(saved) ? saved : "system";
  } catch {
    return "system";
  }
}

let current: Appearance = "system";
let systemDark: MediaQueryList | null = null;

function setThemeAttribute() {
  const dark =
    current === "dark" ||
    (current === "system" && systemDark?.matches === true);
  document.documentElement.dataset.theme = dark ? "dark" : "light";
}

function apply(choice: Appearance) {
  current = choice;
  // The window first: inside the app, setting it also changes what the
  // webview reports as the system appearance.
  if (isTauri()) {
    getCurrentWindow()
      .setTheme(choice === "system" ? null : choice)
      .catch(() => {
        // The page still follows the choice; only the title bar would not.
      });
  }
  setThemeAttribute();
}

/**
 * Applies the saved choice and follows the system's appearance while the
 * choice is "system". Call once, before the first render.
 */
export function startAppearance(): void {
  systemDark = window.matchMedia?.("(prefers-color-scheme: dark)") ?? null;
  systemDark?.addEventListener("change", () => {
    if (current === "system") setThemeAttribute();
  });
  apply(readAppearance());
}

/** Saves a new choice and applies it at once. */
export function saveAppearance(choice: Appearance): void {
  try {
    localStorage.setItem(STORAGE_KEY, choice);
  } catch {
    // Storage off: the choice holds until the app is closed.
  }
  apply(choice);
}
