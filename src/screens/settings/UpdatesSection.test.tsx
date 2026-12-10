import { fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import {
  MOCK_NEWER_VERSION,
  type MockOptions,
  mockApi,
} from "../../lib/api/mock";
import { advance, renderShell } from "../../test/render";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const section = () => screen.getByRole("region", { name: "Updates" });
const inSection = () => within(section());
const automatic = () =>
  inSection().getByRole("switch", { name: "Check for updates automatically" });
const betas = () => inSection().getByRole("switch", { name: "Include betas" });

async function renderSettings(options: MockOptions = {}) {
  mockApi.mock.reset(options);
  renderShell({ route: { name: "settings", section: "updates" } });
  await advance();
}

async function click(element: HTMLElement) {
  fireEvent.click(element);
  await advance();
}

test("the switches show the settings and save on change", async () => {
  await renderSettings();
  expect(automatic()).not.toBeChecked();
  expect(betas()).not.toBeChecked();

  await click(automatic());
  await click(betas());
  const settings = await mockApi.getSettings();
  expect(settings.updateChecks).toBe(true);
  expect(settings.updateBetas).toBe(true);
  expect(automatic()).toBeChecked();
  expect(betas()).toBeChecked();
});

test("an unanswered question shows the switch off", async () => {
  await renderSettings({ settings: { updateChecks: null } });
  expect(automatic()).not.toBeChecked();
});

test("Check now says when Mneme is up to date", async () => {
  await renderSettings();
  expect(section()).toHaveTextContent("You have Mneme 0.2.0");
  expect(section()).toHaveTextContent("Check now asks GitHub once");

  await click(inSection().getByRole("button", { name: "Check now" }));
  expect(section()).toHaveTextContent("You have the latest version.");
  expect(inSection().queryByRole("button", { name: /^Download/ })).toBeNull();
});

test("Check now finds a newer version, even a skipped one, and offers the download", async () => {
  await renderSettings({ settings: { skippedVersion: "0.3.0" } });
  mockApi.mock.setLatestUpdate({ ...MOCK_NEWER_VERSION, installable: false });

  await click(inSection().getByRole("button", { name: "Check now" }));
  expect(section()).toHaveTextContent(
    "Mneme 0.3.0 is available. You chose to skip it.",
  );
  await click(inSection().getByRole("button", { name: "Download 0.3.0" }));
  expect(mockApi.mock.updatePagesOpened).toEqual(["0.3.0"]);
});

test("a failed check says why and changes nothing else", async () => {
  await renderSettings();
  mockApi.mock.failNext(
    "checkForUpdates",
    "Could not reach GitHub: the host name was not found.",
  );
  await click(inSection().getByRole("button", { name: "Check now" }));
  expect(inSection().getByRole("alert")).toHaveTextContent(
    "Could not reach GitHub: the host name was not found.",
  );
  expect(section()).toHaveTextContent("Check now asks GitHub once");
});

// ---- Installing from inside the app (issue 047) ----

test("Install downloads the version, then Restart now restarts", async () => {
  await renderSettings({
    updates: { latest: MOCK_NEWER_VERSION, checked: true, downloadMs: 1000 },
  });
  expect(inSection().queryByRole("button", { name: /^Download/ })).toBeNull();
  await click(inSection().getByRole("button", { name: "Install 0.3.0" }));
  expect(section()).toHaveTextContent("Downloading Mneme 0.3.0…");
  await advance(1500);
  expect(section()).toHaveTextContent(
    "Downloaded. Restart now installs it: Mneme closes and opens again.",
  );
  await click(inSection().getByRole("button", { name: "Restart now" }));
  expect(mockApi.mock.restartsToUpdate).toBe(1);
});

test("a refused install says why", async () => {
  await renderSettings({
    updates: { latest: MOCK_NEWER_VERSION, checked: true },
  });
  mockApi.mock.failNext("installUpdate", "Mneme is quitting.");
  await click(inSection().getByRole("button", { name: "Install 0.3.0" }));
  expect(inSection().getByRole("alert")).toHaveTextContent(
    "Mneme is quitting.",
  );
});

test("where Mneme cannot replace itself, it says so and offers the download", async () => {
  await renderSettings({
    updates: {
      latest: MOCK_NEWER_VERSION,
      checked: true,
      installBlocked: "Only the installed Mneme app can update itself.",
    },
  });
  expect(section()).toHaveTextContent(
    "Only the installed Mneme app can update itself.",
  );
  expect(inSection().queryByRole("button", { name: /^Install/ })).toBeNull();
  await click(inSection().getByRole("button", { name: "Download 0.3.0" }));
  expect(mockApi.mock.updatePagesOpened).toEqual(["0.3.0"]);
});
