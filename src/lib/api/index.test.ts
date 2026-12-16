import { beforeEach, expect, test, vi } from "vitest";
import { api, chooseApi } from "./index";
import { mockApi } from "./mock";
import { tauriApi } from "./tauri";
import type { Api } from "./types";

const { invoke, listen } = vi.hoisted(() => ({
  invoke: vi.fn(),
  listen: vi.fn(),
}));
vi.mock(import("@tauri-apps/api/core"), async (importOriginal) => ({
  ...(await importOriginal()),
  invoke,
}));
vi.mock(import("@tauri-apps/api/event"), async (importOriginal) => ({
  ...(await importOriginal()),
  listen,
}));

beforeEach(() => {
  invoke.mockReset();
  listen.mockReset();
});

test("uses the mock outside Tauri and the Tauri implementation inside it", () => {
  expect(chooseApi(undefined, false)).toBe(mockApi);
  expect(chooseApi(undefined, true)).toBe(tauriApi);
});

test("VITE_MNEME_API overrides the choice", () => {
  expect(chooseApi("mock", true)).toBe(mockApi);
  expect(chooseApi("tauri", false)).toBe(tauriApi);
  expect(chooseApi("something else", false)).toBe(mockApi);
});

test("tests run against the mock", () => {
  expect(api).toBe(mockApi);
});

// The setup file has already loaded ./tauri with the real Tauri modules, so
// these tests load a fresh copy that picks up the mocks above.
async function loadTauriApi(): Promise<Api> {
  vi.resetModules();
  return (await import("./tauri")).tauriApi;
}

test("every method of the Tauri implementation calls its backend command", async () => {
  const tauriApi = await loadTauriApi();
  const methods = Object.keys(tauriApi) as (keyof Api)[];
  expect(methods).toHaveLength(48);

  invoke.mockResolvedValue("result");
  const calls: [Promise<unknown>, string, Record<string, unknown>?][] = [
    [tauriApi.listMeetings(), "list_meetings"],
    [tauriApi.getMeeting("m1"), "get_meeting", { id: "m1" }],
    [tauriApi.getTranscript("m1"), "get_transcript", { id: "m1" }],
    [tauriApi.startMeeting("Acme"), "start_meeting", { collection: "Acme" }],
    [tauriApi.stopMeeting(), "stop_meeting"],
    [tauriApi.saveNotes("m1", "n"), "save_notes", { id: "m1", notes: "n" }],
    [
      tauriApi.renameMeeting("m1", "T"),
      "rename_meeting",
      { id: "m1", title: "T" },
    ],
    [tauriApi.showInFinder("m1"), "show_in_finder", { id: "m1" }],
    [tauriApi.deleteMeeting("m1"), "delete_meeting", { id: "m1" }],
    [tauriApi.markInterrupted("m1"), "mark_interrupted", { id: "m1" }],
    [
      tauriApi.moveMeeting("m1", "Acme"),
      "move_meeting",
      { id: "m1", collection: "Acme" },
    ],
    [tauriApi.listCollections(), "list_collections"],
    [tauriApi.createCollection("A"), "create_collection", { name: "A" }],
    [
      tauriApi.renameCollection("A", "B"),
      "rename_collection",
      { name: "A", newName: "B" },
    ],
    [tauriApi.deleteCollection("A"), "delete_collection", { name: "A" }],
    [tauriApi.getRecordingState(), "get_recording_state"],
    [tauriApi.listModels(), "list_models"],
    [tauriApi.downloadModel("base"), "download_model", { id: "base" }],
    [tauriApi.cancelDownload("base"), "cancel_download", { id: "base" }],
    [tauriApi.deleteModel("base"), "delete_model", { id: "base" }],
    [tauriApi.getSettings(), "get_settings"],
    [
      tauriApi.updateSettings({ defaultModelId: null }),
      "update_settings",
      { patch: { defaultModelId: null } },
    ],
    [tauriApi.listMicrophones(), "list_microphones"],
    [tauriApi.getPermissions(), "get_permissions"],
    [
      tauriApi.requestPermission("systemAudio"),
      "request_permission",
      { kind: "systemAudio" },
    ],
    [
      tauriApi.enhanceMeeting("m1"),
      "enhance_meeting",
      { id: "m1", replaceEdited: false },
    ],
    [
      tauriApi.enhanceMeeting("m1", true),
      "enhance_meeting",
      { id: "m1", replaceEdited: true },
    ],
    [
      tauriApi.approveHost("studio.local:1234"),
      "approve_host",
      { host: "studio.local:1234" },
    ],
    [tauriApi.cancelEnhance(), "cancel_enhance"],
    [tauriApi.getEnhancedNotes("m1"), "get_enhanced_notes", { id: "m1" }],
    [
      tauriApi.saveEnhancedNotes("m1", "t"),
      "save_enhanced_notes",
      { id: "m1", text: "t" },
    ],
    [tauriApi.listNotesModels(), "list_notes_models"],
    [tauriApi.chooseModelFile(), "choose_model_file"],
    [tauriApi.chooseMeetingsFolder(), "choose_meetings_folder"],
    [tauriApi.getModelFile("/m.gguf"), "get_model_file", { path: "/m.gguf" }],
    [
      tauriApi.testNotesServer("http://localhost:1234"),
      "test_notes_server",
      { baseUrl: "http://localhost:1234", apiKey: null },
    ],
    [
      tauriApi.setNotesServerKey(null),
      "set_notes_server_key",
      { apiKey: null },
    ],
    [tauriApi.getUpdateStatus(), "get_update_status"],
    [tauriApi.checkForUpdates(), "check_for_updates"],
    [
      tauriApi.openUpdatePage("0.3.0"),
      "open_update_page",
      { version: "0.3.0" },
    ],
    [tauriApi.installUpdate("0.3.0"), "install_update", { version: "0.3.0" }],
    [tauriApi.restartToUpdate(), "restart_to_update"],
  ];
  // The seven subscriptions are the only methods that are not commands;
  // `enhanceMeeting` is called twice.
  expect(calls).toHaveLength(methods.length - 7 + 1);
  for (const [result, command, args] of calls) {
    await expect(result, command).resolves.toBe("result");
    expect(invoke, command).toHaveBeenCalledWith(command, args);
  }
});

test("enhancement states and text are subscribed to", async () => {
  const tauriApi = await loadTauriApi();
  listen.mockResolvedValue(vi.fn());
  const states: unknown[] = [];
  const texts: unknown[] = [];

  tauriApi.onEnhanceState((state) => states.push(state));
  tauriApi.onEnhanceText((text) => texts.push(text));
  expect(listen).toHaveBeenCalledWith("enhance-state", expect.any(Function));
  expect(listen).toHaveBeenCalledWith("enhance-text", expect.any(Function));
  const state = { meetingId: "m1", status: "running", elapsedSecs: 1 };
  const text = { meetingId: "m1", text: "# Title" };
  (listen.mock.calls[0][1] as (e: { payload: unknown }) => void)({
    payload: state,
  });
  (listen.mock.calls[1][1] as (e: { payload: unknown }) => void)({
    payload: text,
  });
  expect(states).toEqual([state]);
  expect(texts).toEqual([text]);
});

test("a refusal code reaches the UI as the error's message", async () => {
  const tauriApi = await loadTauriApi();
  invoke.mockRejectedValue("needsHostApproval");
  await expect(tauriApi.enhanceMeeting("m1")).rejects.toThrow(
    /^needsHostApproval$/,
  );
});

test("a backend refusal reaches the UI as an Error with the backend's sentence", async () => {
  const tauriApi = await loadTauriApi();
  invoke.mockRejectedValue("A meeting is already being recorded.");
  const attempt = tauriApi.startMeeting();
  await expect(attempt).rejects.toBeInstanceOf(Error);
  await expect(attempt).rejects.toThrow("A meeting is already being recorded.");
});

test("subscriptions deliver event payloads until they are cancelled", async () => {
  const tauriApi = await loadTauriApi();
  const unlisten = vi.fn();
  listen.mockResolvedValue(unlisten);
  const seen: unknown[] = [];

  const stop = tauriApi.onRecordingState((state) => seen.push(state));
  expect(listen).toHaveBeenCalledWith("recording-state", expect.any(Function));
  const handler = listen.mock.calls[0][1] as (e: { payload: unknown }) => void;
  const state = { status: "recording", meetingId: "m1", elapsedSecs: 3 };
  handler({ payload: state });
  expect(seen).toEqual([state]);

  await Promise.resolve();
  stop();
  expect(unlisten).toHaveBeenCalledTimes(1);
  handler({ payload: state });
  expect(seen).toHaveLength(1);
});

test("recording errors from the menu bar and the shortcut are subscribed to", async () => {
  const tauriApi = await loadTauriApi();
  const unlisten = vi.fn();
  listen.mockResolvedValue(unlisten);
  const seen: unknown[] = [];

  const stop = tauriApi.onRecordingError((error) => seen.push(error));
  expect(listen).toHaveBeenCalledTimes(1);
  expect(listen).toHaveBeenCalledWith("recording-error", expect.any(Function));
  const handler = listen.mock.calls[0][1] as (e: { payload: unknown }) => void;
  const error = { action: "start", message: "The microphone is not allowed." };
  handler({ payload: error });
  expect(seen).toEqual([error]);

  await Promise.resolve();
  stop();
  expect(unlisten).toHaveBeenCalledTimes(1);
  handler({ payload: error });
  expect(seen).toHaveLength(1);
});
