import { act, fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { MOCK_NEWER_VERSION, type MockOptions, mockApi } from "../lib/api/mock";
import type { Route } from "../state/navigation";
import { advance, renderShell } from "../test/render";

// The mock's recording clock runs on timers, so these tests use fake ones.
beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

const notice = () => screen.queryByRole("region", { name: "Update notice" });
const inNotice = (name: string) =>
  within(notice()!).getByRole("button", { name });

async function renderWith(
  options: MockOptions,
  route: Route = { name: "home" },
) {
  mockApi.mock.reset(options);
  renderShell({ route });
  await advance();
}

async function click(button: HTMLElement) {
  fireEvent.click(button);
  await advance();
}

test("nothing shows when the question is answered and nothing is newer", async () => {
  await renderWith({});
  expect(notice()).toBeNull();
});

test("until answered, it asks; Turn on saves the answer and the question goes", async () => {
  await renderWith({ settings: { updateChecks: null } });
  expect(notice()).toHaveTextContent(
    "Get told when a new version of Mneme is out?",
  );
  expect(notice()).toHaveTextContent("Nothing about you or your meetings");

  await click(inNotice("Turn on"));
  expect((await mockApi.getSettings()).updateChecks).toBe(true);
  expect(notice()).toBeNull();
});

test("Not now saves no, and the question goes", async () => {
  await renderWith({ settings: { updateChecks: null } });
  await click(inNotice("Not now"));
  expect((await mockApi.getSettings()).updateChecks).toBe(false);
  expect(notice()).toBeNull();
});

test("a failed answer says why and keeps the question", async () => {
  await renderWith({ settings: { updateChecks: null } });
  mockApi.mock.failNext("updateSettings", "The settings file is locked.");
  await click(inNotice("Turn on"));
  expect(within(notice()!).getByRole("alert")).toHaveTextContent(
    "The settings file is locked.",
  );
  expect(inNotice("Turn on")).toBeEnabled();
});

test("a newer version found at launch is offered, and Download opens its page", async () => {
  await renderWith({
    settings: { updateChecks: true },
    updates: { latest: MOCK_NEWER_VERSION, checked: true },
  });
  expect(notice()).toHaveTextContent(
    "Mneme 0.3.0 is available. You have 0.2.0.",
  );

  await click(inNotice("Download"));
  expect(mockApi.mock.updatePagesOpened).toEqual(["0.3.0"]);
  // Still offered: downloading is not installing.
  expect(notice()).not.toBeNull();
});

test("a version found by a later check shows up without a restart", async () => {
  await renderWith({ settings: { updateChecks: true } });
  expect(notice()).toBeNull();

  mockApi.mock.setLatestUpdate({ ...MOCK_NEWER_VERSION, version: "0.2.1" });
  act(() => mockApi.mock.runUpdateCheck());
  await advance();
  expect(notice()).toHaveTextContent("Mneme 0.2.1 is available.");
});

test("Skip this version is remembered and never offers it again", async () => {
  await renderWith({
    settings: { updateChecks: true },
    updates: { latest: MOCK_NEWER_VERSION, checked: true },
  });
  await click(inNotice("Skip this version"));
  expect((await mockApi.getSettings()).skippedVersion).toBe("0.3.0");
  expect(notice()).toBeNull();

  // The next check finds the same version: still skipped.
  act(() => mockApi.mock.runUpdateCheck());
  await advance();
  expect(notice()).toBeNull();

  // A newer one than the skipped one is offered.
  mockApi.mock.setLatestUpdate({ ...MOCK_NEWER_VERSION, version: "0.3.1" });
  act(() => mockApi.mock.runUpdateCheck());
  await advance();
  expect(notice()).toHaveTextContent("Mneme 0.3.1 is available.");
});

test("Later hides it for now and saves nothing", async () => {
  await renderWith({
    settings: { updateChecks: true },
    updates: { latest: MOCK_NEWER_VERSION, checked: true },
  });
  await click(inNotice("Later"));
  expect(notice()).toBeNull();
  expect((await mockApi.getSettings()).skippedVersion).toBeNull();

  act(() => mockApi.mock.runUpdateCheck());
  await advance();
  expect(notice()).toBeNull();
});

test("a beta is offered only with betas on, and says it is a beta", async () => {
  const beta = {
    ...MOCK_NEWER_VERSION,
    version: "0.3.0-beta.1",
    prerelease: true,
  };
  await renderWith({
    settings: { updateChecks: true },
    updates: { latest: beta, checked: true },
  });
  expect(notice()).toBeNull();

  await act(async () => {
    await mockApi.updateSettings({ updateBetas: true });
  });
  await advance();
  expect(notice()).toHaveTextContent("Mneme 0.3.0-beta.1 (beta) is available.");
});

test("first run shows neither the question nor a version", async () => {
  await renderWith(
    {
      installedModelIds: [],
      settings: { updateChecks: null },
      updates: { latest: MOCK_NEWER_VERSION, checked: true },
    },
    { name: "first-run" },
  );
  expect(notice()).toBeNull();
});
