import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readAppearance, saveAppearance, startAppearance } from "./appearance";

/** A stand-in for the system's dark-mode query, which jsdom does not have. */
function fakeSystem(dark: boolean) {
  const listeners: (() => void)[] = [];
  const query = {
    matches: dark,
    addEventListener: (_: string, listener: () => void) =>
      listeners.push(listener),
  };
  vi.stubGlobal("matchMedia", () => query);
  return {
    set(next: boolean) {
      query.matches = next;
      listeners.forEach((listener) => listener());
    },
  };
}

const theme = () => document.documentElement.dataset.theme;

describe("appearance", () => {
  beforeEach(() => localStorage.clear());
  afterEach(() => {
    vi.unstubAllGlobals();
    delete document.documentElement.dataset.theme;
  });

  test("follows the system until a choice is made", () => {
    const system = fakeSystem(true);
    startAppearance();
    expect(readAppearance()).toBe("system");
    expect(theme()).toBe("dark");
    system.set(false);
    expect(theme()).toBe("light");
  });

  test("a choice holds whatever the system does, and is kept", () => {
    const system = fakeSystem(false);
    startAppearance();
    saveAppearance("dark");
    expect(theme()).toBe("dark");
    system.set(false);
    expect(theme()).toBe("dark");
    expect(readAppearance()).toBe("dark");

    saveAppearance("system");
    expect(theme()).toBe("light");
  });

  test("an unknown saved value reads as the system", () => {
    localStorage.setItem("mneme.appearance", "sepia");
    expect(readAppearance()).toBe("system");
  });
});
