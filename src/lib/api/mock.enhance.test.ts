// The mock's enhanced notes (issue 043): the run rules, streaming, cancel,
// out of date, host approval and the notes model sources.

import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { NEEDS_HOST_APPROVAL, NEEDS_REPLACE_CONFIRM } from "../notesSource";
import {
  createMockApi,
  MOCK_CANCELLED_BY_MEETING,
  MOCK_LAN_SERVER,
  MOCK_MODEL_FILE,
  MOCK_SERVER_MODELS,
  mockOptionsFromSearch,
  mockScenarios,
  type MockOptions,
} from "./mock";
import { MOCK_NOTES_MODEL_CATALOG } from "./mockSeed";
import type { EnhanceState, NotesSource } from "./types";

const NOW = new Date(2026, 10, 12, 15, 0, 0);
/** 4 steps 100 ms apart: a run takes 400 ms. */
const RUN_MS = 400;
const LOCAL_SERVER: NotesSource = {
  kind: "server",
  baseUrl: "http://localhost:1234/v1",
  model: "qwen3.5-4b",
  contextTokens: 32_768,
  hasApiKey: false,
};
const NOTES_MODEL = MOCK_NOTES_MODEL_CATALOG[0];

function create(options: MockOptions = {}) {
  const api = createMockApi({
    now: () => NOW,
    enhance: { steps: 4, stepMs: 100 },
    tickMs: 100,
    stopDelayMs: 0,
    settings: { notesSource: LOCAL_SERVER },
    ...options,
  });
  const states: EnhanceState[] = [];
  const texts: string[] = [];
  api.onEnhanceState((state) => states.push(state));
  api.onEnhanceText(({ text }) => texts.push(text));
  return { api, states, texts };
}

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("a run", () => {
  test("streams text, ticks, then saves the enhanced notes", async () => {
    const { api, states, texts } = create();
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("none");

    await api.enhanceMeeting("mtg-standup");
    expect(states.at(-1)).toEqual({
      meetingId: "mtg-standup",
      status: "running",
      elapsedSecs: 0,
    });
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("running");

    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect(texts).toHaveLength(4);
    // Each is the whole text so far, growing to the end.
    for (let i = 1; i < texts.length; i += 1) {
      expect(texts[i].startsWith(texts[i - 1])).toBe(true);
    }
    expect(
      states.some((s) => s.status === "running" && s.elapsedSecs > 0),
    ).toBe(true);
    expect(states.at(-1)?.status).toBe("done");

    const notes = await api.getEnhancedNotes("mtg-standup");
    expect(notes).toMatchObject({
      text: texts.at(-1),
      source: "server",
      model: "qwen3.5-4b",
      ranOn: "localhost:1234",
      edited: false,
    });
    expect(notes?.text).toContain("## Action items");
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("done");
    const summary = (await api.listMeetings()).find(
      (m) => m.id === "mtg-standup",
    );
    expect(summary?.hasEnhanced).toBe(true);
  });

  test("a long meeting is enhanced in sections", async () => {
    const { api, states } = create();
    await api.enhanceMeeting("mtg-planning");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    const sections = states
      .filter((s) => s.status === "running")
      .map((s) => s.section);
    expect(sections[0]).toEqual({ index: 1, count: 3 });
    expect(sections.at(-1)?.index).toBeGreaterThan(1);
  });

  test("an untitled meeting takes the suggested title", async () => {
    const { api } = create();
    api.mock.putMeeting({
      id: "untitled",
      title: "Meeting, Nov 12 1:00 PM",
      titleEdited: false,
      startedAt: NOW.toISOString(),
      durationSecs: 60,
      status: "complete",
      notes: "- one thing",
      transcript: [],
    });
    await api.enhanceMeeting("untitled");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect((await api.getMeeting("untitled")).title).toBe("Check-in");
  });

  test("a failure ends the run with an error and saves nothing", async () => {
    const { api, states } = create();
    api.mock.failNextEnhance("The server closed the connection.");
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect(states.at(-1)).toMatchObject({
      status: "error",
      error: "The server closed the connection.",
    });
    expect(await api.getEnhancedNotes("mtg-standup")).toBeNull();
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("none");
  });
});

describe("refusals", () => {
  test("with no source set up", async () => {
    const { api } = create({ settings: {} });
    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      "No notes model is set up",
    );
  });

  test("while a meeting is being recorded, whichever it is", async () => {
    const { api } = create();
    await api.startMeeting();
    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      "while a meeting is being recorded",
    );
  });

  test("one at a time across the app", async () => {
    const { api } = create();
    await api.enhanceMeeting("mtg-standup");
    await expect(api.enhanceMeeting("mtg-design-review")).rejects.toThrow(
      "Another meeting's notes are being enhanced",
    );
    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      "already being enhanced",
    );
  });

  test("a meeting with no notes and no transcript", async () => {
    const { api } = create();
    await expect(api.enhanceMeeting("mtg-untitled")).rejects.toThrow(
      "no notes and no transcript",
    );
  });

  test("a list model that is not downloaded, then downloaded", async () => {
    const { api } = create({
      settings: { notesSource: { kind: "list", modelId: NOTES_MODEL.id } },
      download: { steps: 1, stepMs: 10, verifyMs: 10 },
    });
    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      "Qwen3.5 4B is not downloaded",
    );
    await api.downloadModel(NOTES_MODEL.id);
    await vi.advanceTimersByTimeAsync(50);
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect(await api.getEnhancedNotes("mtg-standup")).toMatchObject({
      ranOn: "this-mac",
      model: "Qwen3.5 4B",
    });
  });

  test("a model file that has moved", async () => {
    const { api } = create({
      settings: { notesSource: { kind: "file", path: MOCK_MODEL_FILE.path } },
      modelFiles: [MOCK_MODEL_FILE],
    });
    api.mock.removeModelFile(MOCK_MODEL_FILE.path);
    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      `Model file not found: ${MOCK_MODEL_FILE.path}`,
    );
  });

  test("a host off this Mac needs approving once; loopback never does", async () => {
    const { api } = create({ settings: { notesSource: MOCK_LAN_SERVER } });
    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      NEEDS_HOST_APPROVAL,
    );
    await api.approveHost("studio.local:1234");
    expect((await api.getSettings()).approvedHosts).toEqual([
      "studio.local:1234",
    ]);
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect((await api.getEnhancedNotes("mtg-standup"))?.ranOn).toBe(
      "studio.local:1234",
    );

    // A new host asks again.
    await api.updateSettings({
      notesSource: { ...MOCK_LAN_SERVER, baseUrl: "http://10.0.0.5:8080/v1" },
    });
    await expect(api.enhanceMeeting("mtg-standup", true)).rejects.toThrow(
      NEEDS_HOST_APPROVAL,
    );
  });

  test("edited enhanced notes are replaced only when asked", async () => {
    const { api } = create();
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    await api.saveEnhancedNotes("mtg-standup", "# Mine now\n");
    expect((await api.getEnhancedNotes("mtg-standup"))?.edited).toBe(true);

    await expect(api.enhanceMeeting("mtg-standup")).rejects.toThrow(
      NEEDS_REPLACE_CONFIRM,
    );
    await api.enhanceMeeting("mtg-standup", true);
    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect(await api.getEnhancedNotes("mtg-standup")).toMatchObject({
      edited: false,
    });
  });
});

describe("stopping a run", () => {
  test("starting a meeting cancels it, saying why, and keeps what was there", async () => {
    const { api, states } = create({
      meetings: (now) =>
        mockScenarios.enhanced.meetings(now).map((m) => ({ ...m })),
    });
    const before = await api.getEnhancedNotes("mtg-standup");
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(150);
    await api.startMeeting();
    expect(states.at(-1)).toEqual({
      meetingId: "mtg-standup",
      status: "error",
      elapsedSecs: expect.any(Number),
      error: MOCK_CANCELLED_BY_MEETING,
    });
    expect(await api.getEnhancedNotes("mtg-standup")).toEqual(before);
    // Nothing more arrives.
    const count = states.length;
    await vi.advanceTimersByTimeAsync(RUN_MS);
    expect(states.filter((s) => s.meetingId === "mtg-standup")).toHaveLength(
      states.slice(0, count).filter((s) => s.meetingId === "mtg-standup")
        .length,
    );
  });

  test("cancelEnhance goes back to where the meeting was", async () => {
    const { api, states } = create({
      meetings: (now) => mockScenarios.enhanced.meetings(now),
    });
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(150);
    await api.cancelEnhance();
    expect(states.at(-1)).toMatchObject({
      meetingId: "mtg-standup",
      status: "done",
    });
    expect(states.at(-1)?.error).toBeUndefined();
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("done");
  });
});

describe("out of date", () => {
  test("saving the notes makes enhanced notes out of date, and says so", async () => {
    const { api, states } = create();
    await api.enhanceMeeting("mtg-standup");
    await vi.advanceTimersByTimeAsync(RUN_MS);
    await api.saveNotes("mtg-standup", "# Standup\n\n- one more\n");
    expect(states.at(-1)).toEqual({
      meetingId: "mtg-standup",
      status: "outOfDate",
      elapsedSecs: 0,
    });
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("outOfDate");
    // Editing the enhanced notes does not change that.
    await api.saveEnhancedNotes("mtg-standup", "edited");
    expect((await api.getMeeting("mtg-standup")).enhanced).toBe("outOfDate");
  });
});

describe("notes models and sources", () => {
  test("Mneme's list has the one small model, apart from the Whisper models", async () => {
    const { api } = create({ notesModelTooLarge: true });
    expect(await api.listNotesModels()).toEqual([
      expect.objectContaining({
        id: NOTES_MODEL.id,
        name: "Qwen3.5 4B",
        sizeBytes: 3_032_091_584,
        license: "Apache-2.0",
        tier: "small",
        installed: false,
        tooLarge: true,
      }),
    ]);
    expect((await api.listModels()).some((m) => m.id === NOTES_MODEL.id)).toBe(
      false,
    );
  });

  test("a notes model downloads and deletes like a Whisper model", async () => {
    const { api } = create({
      download: { steps: 2, stepMs: 10, verifyMs: 10 },
    });
    await api.downloadModel(NOTES_MODEL.id);
    await vi.advanceTimersByTimeAsync(100);
    expect((await api.listNotesModels())[0].installed).toBe(true);
    await api.deleteModel(NOTES_MODEL.id);
    expect((await api.listNotesModels())[0].installed).toBe(false);
  });

  test("a picked model file is found again by its path until it moves", async () => {
    const { api } = create();
    expect(await api.getModelFile(MOCK_MODEL_FILE.path)).toBeNull();
    expect(await api.chooseModelFile()).toEqual(MOCK_MODEL_FILE);
    expect(await api.getModelFile(MOCK_MODEL_FILE.path)).toEqual(
      MOCK_MODEL_FILE,
    );
    api.mock.removeModelFile(MOCK_MODEL_FILE.path);
    expect(await api.getModelFile(MOCK_MODEL_FILE.path)).toBeNull();
    api.mock.setNextModelFile(null);
    expect(await api.chooseModelFile()).toBeNull();
  });

  test("Test lists the server's models; plain http off the local network is refused", async () => {
    const { api } = create();
    expect(await api.testNotesServer("http://localhost:1234/v1")).toEqual({
      models: MOCK_SERVER_MODELS,
    });
    await expect(
      api.testNotesServer("http://api.example.com/v1"),
    ).rejects.toThrow("Use https://");
    await expect(
      api.updateSettings({
        notesSource: { ...LOCAL_SERVER, baseUrl: "http://api.example.com/v1" },
      }),
    ).rejects.toThrow("Use https://");
    await expect(
      api.updateSettings({
        notesSource: { ...LOCAL_SERVER, contextTokens: 0 },
      }),
    ).rejects.toThrow("context size");
  });

  test("the API key is kept apart from the settings, which only say there is one", async () => {
    const { api } = create();
    await api.setNotesServerKey("sk-test");
    expect(api.mock.notesServerKey).toBe("sk-test");
    const settings = await api.getSettings();
    expect(settings.notesSource).toMatchObject({ hasApiKey: true });
    expect(JSON.stringify(settings)).not.toContain("sk-test");
    await api.setNotesServerKey(null);
    expect((await api.getSettings()).notesSource).toMatchObject({
      hasApiKey: false,
    });
  });

  test("auto-enhance is off and nothing is approved by default", async () => {
    const { api } = create({ settings: {} });
    expect(await api.getSettings()).toMatchObject({
      notesSource: null,
      autoEnhance: false,
      approvedHosts: [],
    });
  });
});

test("?mock=enhanced seeds an enhanced meeting, an out-of-date one and a server", async () => {
  const api = createMockApi({
    now: () => NOW,
    ...mockOptionsFromSearch("?mock=enhanced"),
  });
  const meetings = await api.listMeetings();
  expect(meetings.filter((m) => m.hasEnhanced).map((m) => m.id)).toEqual([
    "mtg-standup",
    "mtg-planning",
  ]);
  expect((await api.getMeeting("mtg-standup")).enhanced).toBe("done");
  expect((await api.getMeeting("mtg-planning")).enhanced).toBe("outOfDate");
  expect((await api.getSettings()).notesSource).toEqual(MOCK_LAN_SERVER);
});
