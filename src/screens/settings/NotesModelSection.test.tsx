// Settings, Notes model (issue 043): the three sources, the list model's row,
// the model file and its not-found state, the server fields and Test, the
// where-notes-go line, and auto-enhance.

import { fireEvent, screen, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { NotesSource } from "../../lib/api";
import {
  MOCK_LAN_SERVER,
  MOCK_MODEL_FILE,
  MOCK_SERVER_MODELS,
  mockApi,
  type MockOptions,
} from "../../lib/api/mock";
import { advance, renderShell } from "../../test/render";

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

async function openSettings(options: MockOptions = {}) {
  mockApi.mock.reset(options);
  renderShell({ route: { name: "settings" } });
  await advance();
  fireEvent.click(screen.getByRole("tab", { name: "Notes & AI" }));
  await advance();
}

const sources = () =>
  screen.getByRole("radiogroup", { name: "Where the notes model runs" });
const radio = (name: RegExp) => within(sources()).getByRole("radio", { name });
/** The line under the choice saying where notes go to be enhanced, with any note under it. */
const whereNotesGo = () =>
  // The label is in the line's first paragraph, inside the block.
  screen.getByText("Enhancing:").parentElement?.parentElement?.textContent ??
  "";
const savedSource = async () => (await mockApi.getSettings()).notesSource;
async function press(element: HTMLElement) {
  fireEvent.click(element);
  await advance();
}
const type = (label: string, value: string) =>
  fireEvent.change(screen.getByLabelText(label), { target: { value } });

function server(baseUrl: string): NotesSource {
  return {
    kind: "server",
    baseUrl,
    model: "m",
    contextTokens: 8192,
    hasApiKey: false,
  };
}

test("with nothing set up no source is chosen, notes go nowhere, and auto-enhance is off", async () => {
  await openSettings();
  for (const name of [/^Mneme's list/, /^Model file/, /^Server/]) {
    expect(radio(name)).not.toBeChecked();
  }
  expect(whereNotesGo()).toContain("Nowhere: no notes model is set up.");
  const auto = screen.getByRole("switch", {
    name: "Enhance notes automatically after each meeting",
  });
  expect(auto).not.toBeChecked();

  await press(auto);
  expect((await mockApi.getSettings()).autoEnhance).toBe(true);
});

describe("Mneme's list", () => {
  test("choosing it saves it and shows the one model with its size and license", async () => {
    await openSettings();
    await press(radio(/^Mneme's list/));
    expect(await savedSource()).toEqual({
      kind: "list",
      modelId: "qwen3.5-4b",
    });
    const row = screen.getByRole("listitem", { name: "Qwen3.5 4B" });
    expect(row).toHaveTextContent("Apache-2.0");
    expect(row).toHaveTextContent("3.03 GB");
    expect(whereNotesGo()).toContain("Stays on this Mac");
    expect(within(row).queryByText(/too large/)).toBeNull();
  });

  test("downloads with progress, then can be deleted", async () => {
    await openSettings({
      settings: { notesSource: { kind: "list", modelId: "qwen3.5-4b" } },
      download: { steps: 4, stepMs: 100, verifyMs: 100 },
    });
    await press(screen.getByRole("button", { name: "Download Qwen3.5 4B" }));
    expect(
      screen.getByRole("progressbar", { name: "Downloading Qwen3.5 4B" }),
    ).toBeInTheDocument();
    await advance(600);
    await press(screen.getByRole("button", { name: "Delete Qwen3.5 4B" }));
    const question = screen.getByRole("alertdialog");
    await press(within(question).getByRole("button", { name: "Delete" }));
    expect((await mockApi.listNotesModels())[0].installed).toBe(false);
    expect(
      screen.getByRole("button", { name: "Download Qwen3.5 4B" }),
    ).toBeInTheDocument();
  });

  test("warns when the model is too large for this Mac, without blocking it", async () => {
    await openSettings({
      settings: { notesSource: { kind: "list", modelId: "qwen3.5-4b" } },
      notesModelTooLarge: true,
    });
    const row = screen.getByRole("listitem", { name: "Qwen3.5 4B" });
    expect(row).toHaveTextContent("may be too large for this Mac's memory");
    expect(
      within(row).getByRole("button", { name: "Download Qwen3.5 4B" }),
    ).toBeEnabled();
  });
});

describe("Model file", () => {
  test("a picked file is saved and shown with its details", async () => {
    await openSettings();
    await press(radio(/^Model file/));
    expect(await savedSource()).toBeNull();
    await press(screen.getByRole("button", { name: "Choose File…" }));
    expect(await savedSource()).toEqual({
      kind: "file",
      path: MOCK_MODEL_FILE.path,
    });
    expect(screen.getByText(MOCK_MODEL_FILE.name)).toBeInTheDocument();
    expect(screen.getByText(MOCK_MODEL_FILE.path)).toBeInTheDocument();
    expect(whereNotesGo()).toContain("Stays on this Mac");
  });

  test("a saved file that has moved says Model file not found", async () => {
    await openSettings({
      settings: { notesSource: { kind: "file", path: "/old/place.gguf" } },
    });
    expect(radio(/^Model file/)).toBeChecked();
    expect(
      screen.getByText(/^Model file not found: \/old\/place\.gguf/),
    ).toBeInTheDocument();
  });
});

describe("Server", () => {
  test("Test fills the model name; Use This Server saves the fields and the key", async () => {
    await openSettings();
    await press(radio(/^Server/));
    type("Address", "http://localhost:1234/v1");
    await press(screen.getByRole("button", { name: "Test" }));
    expect(screen.getByLabelText("Model")).toHaveValue(MOCK_SERVER_MODELS[0]);
    expect(screen.getByText(/answered with 2 models/)).toBeInTheDocument();

    expect(screen.getByText(/Ollama does by default/)).toBeInTheDocument();
    type("Context size", "16384");
    type("API key", "sk-local");
    await press(screen.getByRole("button", { name: "Use This Server" }));

    expect(await savedSource()).toEqual({
      kind: "server",
      baseUrl: "http://localhost:1234/v1",
      model: MOCK_SERVER_MODELS[0],
      contextTokens: 16384,
      hasApiKey: true,
    });
    expect(mockApi.mock.notesServerKey).toBe("sk-local");
    expect(screen.getByLabelText("API key")).toHaveValue("");
    expect(whereNotesGo()).toContain("Stays on this Mac (localhost:1234)");
    expect(
      screen.getByText(/LM Studio or Ollama may keep the model loaded/),
    ).toBeInTheDocument();
  });

  test("a missing context size or plain http off the network is not saved", async () => {
    await openSettings();
    await press(radio(/^Server/));
    type("Address", "http://api.example.com/v1");
    type("Model", "m");
    await press(screen.getByRole("button", { name: "Use This Server" }));
    expect(screen.getByRole("alert")).toHaveTextContent("Use https://");

    type("Address", "https://api.example.com/v1");
    await press(screen.getByRole("button", { name: "Use This Server" }));
    expect(screen.getByRole("alert")).toHaveTextContent("context size");
    expect(await savedSource()).toBeNull();
  });

  test("Test says why a server could not be reached", async () => {
    await openSettings({ settings: { notesSource: MOCK_LAN_SERVER } });
    mockApi.mock.failNext(
      "testNotesServer",
      "studio.local:1234 did not answer within 10 seconds.",
    );
    await press(screen.getByRole("button", { name: "Test" }));
    expect(screen.getByRole("alert")).toHaveTextContent(
      "Could not reach the server: studio.local:1234 did not answer within 10 seconds.",
    );
  });

  test.each([
    ["http://127.0.0.1:11434/v1", "Stays on this Mac (127.0.0.1:11434)"],
    [
      "http://studio.local:1234/v1",
      "Sent to studio.local:1234 on your local network",
    ],
    [
      "http://192.168.1.20:8080/v1",
      "Sent to 192.168.1.20:8080 on your local network",
    ],
    ["https://api.example.com/v1", "Sent to api.example.com"],
  ])("where notes go for %s", async (baseUrl, line) => {
    await openSettings({ settings: { notesSource: server(baseUrl) } });
    expect(whereNotesGo()).toContain(line);
  });
});
