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

test("a release from before in-app installs is offered with Download, which opens its page", async () => {
  await renderWith({
    settings: { updateChecks: true },
    updates: {
      latest: { ...MOCK_NEWER_VERSION, installable: false },
      checked: true,
    },
  });
  expect(
    within(notice()!).queryByRole("button", { name: "Install" }),
  ).toBeNull();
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

// ---- Installing from inside the app (issue 047) ----

const available: MockOptions = {
  settings: { updateChecks: true },
  updates: { latest: MOCK_NEWER_VERSION, checked: true, downloadMs: 1000 },
};

test("Install downloads with progress, then Restart now restarts", async () => {
  await renderWith(available);
  expect(notice()).toHaveTextContent(
    "Mneme 0.3.0 is available. You have 0.2.0.",
  );
  expect(
    within(notice()!).queryByRole("button", { name: "Download" }),
  ).toBeNull();

  await click(inNotice("Install"));
  expect(notice()).toHaveTextContent("Downloading Mneme 0.3.0…");
  await advance(400);
  expect(notice()).toHaveTextContent(/Downloading Mneme 0\.3\.0… \d+%/);
  expect(
    within(notice()!).queryByRole("button", { name: "Install" }),
  ).toBeNull();

  await advance(1000);
  expect(notice()).toHaveTextContent(
    "Mneme 0.3.0 is ready. Mneme will close and open again.",
  );
  expect(mockApi.mock.restartsToUpdate).toBe(0);
  await click(inNotice("Restart now"));
  expect(mockApi.mock.restartsToUpdate).toBe(1);
});

test("Restart now waits while a meeting records", async () => {
  await renderWith(available);
  await click(inNotice("Install"));
  await advance(1500);
  await act(async () => {
    await mockApi.startMeeting();
  });
  await advance();
  expect(notice()).toHaveTextContent(
    "Mneme 0.3.0 is ready. Restart once the recording has stopped.",
  );
  expect(inNotice("Restart now")).toBeDisabled();

  act(() => {
    void mockApi.stopMeeting();
  });
  await advance(2000);
  expect(inNotice("Restart now")).toBeEnabled();
  await click(inNotice("Restart now"));
  expect(mockApi.mock.restartsToUpdate).toBe(1);
});

test("a failed download says why, and offers the page and another try", async () => {
  await renderWith(available);
  mockApi.mock.failNextUpdateDownload(
    "Could not reach GitHub. Check the connection and try again.",
  );
  await click(inNotice("Install"));
  await advance(1500);
  expect(notice()).toHaveTextContent(
    "Mneme 0.3.0 could not be installed: Could not reach GitHub. Check the connection and try again.",
  );

  await click(inNotice("Download"));
  expect(mockApi.mock.updatePagesOpened).toEqual(["0.3.0"]);
  await click(inNotice("Try again"));
  await advance(1500);
  expect(inNotice("Restart now")).toBeEnabled();
});

test("a failed install says why and keeps the app as it was", async () => {
  await renderWith(available);
  await click(inNotice("Install"));
  await advance(1500);
  mockApi.mock.failNextUpdateInstall(
    "The update could not be installed: the disk is full.",
  );
  await click(inNotice("Restart now"));
  expect(mockApi.mock.restartsToUpdate).toBe(0);
  expect(notice()).toHaveTextContent(
    "Mneme 0.3.0 could not be installed: The update could not be installed: the disk is full.",
  );
  expect(inNotice("Try again")).toBeEnabled();
});

test("a copy that cannot replace itself gets Download instead of Install", async () => {
  await renderWith({
    ...available,
    updates: {
      ...available.updates,
      installBlocked:
        "Mneme can't replace itself where it is now. Move it to your Applications folder to update it from here.",
    },
  });
  expect(
    within(notice()!).queryByRole("button", { name: "Install" }),
  ).toBeNull();
  await click(inNotice("Download"));
  expect(mockApi.mock.updatePagesOpened).toEqual(["0.3.0"]);
});
