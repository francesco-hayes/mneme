// The Tauri implementation of the API contract: every method is a command or
// an event of the Rust side (src-tauri/src/commands.rs, src-tauri/src/host.rs).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Api,
  DownloadProgress,
  Meeting,
  MeetingSummary,
  Microphone,
  ModelInfo,
  Permission,
  Permissions,
  RecordingError,
  RecordingState,
  Settings,
  TranscriptLine,
} from "./types";

/** Event names, as `src-tauri/src/host.rs` and `src-tauri/src/tray.rs` send them. */
const RECORDING_STATE_EVENT = "recording-state";
const RECORDING_ERROR_EVENT = "recording-error";
const DOWNLOAD_PROGRESS_EVENT = "download-progress";
/** Sent by `src-tauri/src/tray.rs`: Open Mneme was chosen during a recording. */
const OPEN_MEETING_EVENT = "open-meeting";

/**
 * Calls a backend command. The backend rejects with a plain sentence; the UI
 * expects an `Error`, as the mock throws, so the sentence becomes its message.
 */
async function call<T>(
  command: string,
  args?: Record<string, unknown>,
): Promise<T> {
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw error instanceof Error ? error : new Error(String(error));
  }
}

/**
 * Subscribes to a backend event and returns the unsubscribe function at once.
 * `listen` registers asynchronously, so an unsubscribe that comes before it
 * has finished is remembered and carried out as soon as it has.
 */
function subscribe<T>(event: string, cb: (payload: T) => void): () => void {
  let stopped = false;
  let unlisten: (() => void) | null = null;
  listen<T>(event, (e) => {
    if (!stopped) cb(e.payload);
  }).then(
    (fn) => {
      if (stopped) fn();
      else unlisten = fn;
    },
    (error: unknown) => {
      console.error(`Could not listen to ${event}`, error);
    },
  );
  return () => {
    stopped = true;
    unlisten?.();
    unlisten = null;
  };
}

export const tauriApi: Api = {
  listMeetings: () => call<MeetingSummary[]>("list_meetings"),
  getMeeting: (id) => call<Meeting>("get_meeting", { id }),
  getTranscript: (id) => call<TranscriptLine[]>("get_transcript", { id }),
  startMeeting: (collection = null) =>
    call<Meeting>("start_meeting", { collection }),
  stopMeeting: () => call<Meeting>("stop_meeting"),
  saveNotes: (id, notes) => call<MeetingSummary>("save_notes", { id, notes }),
  renameMeeting: (id, title) =>
    call<MeetingSummary>("rename_meeting", { id, title }),
  showInFinder: (id) => call<void>("show_in_finder", { id }),
  deleteMeeting: (id) => call<void>("delete_meeting", { id }),
  moveMeeting: (id, collection) =>
    call<MeetingSummary>("move_meeting", { id, collection }),
  listCollections: () => call<string[]>("list_collections"),
  createCollection: (name) => call<string>("create_collection", { name }),
  renameCollection: (name, newName) =>
    call<string>("rename_collection", { name, newName }),
  deleteCollection: (name) => call<void>("delete_collection", { name }),
  getRecordingState: () => call<RecordingState>("get_recording_state"),
  onRecordingState: (cb) =>
    subscribe<RecordingState>(RECORDING_STATE_EVENT, cb),
  onRecordingError: (cb) =>
    subscribe<RecordingError>(RECORDING_ERROR_EVENT, cb),
  onOpenMeeting: (cb) => subscribe<string>(OPEN_MEETING_EVENT, cb),
  listModels: () => call<ModelInfo[]>("list_models"),
  downloadModel: (id) => call<void>("download_model", { id }),
  cancelDownload: (id) => call<void>("cancel_download", { id }),
  deleteModel: (id) => call<void>("delete_model", { id }),
  onDownloadProgress: (cb) =>
    subscribe<DownloadProgress>(DOWNLOAD_PROGRESS_EVENT, cb),
  getSettings: () => call<Settings>("get_settings"),
  updateSettings: (patch) => call<Settings>("update_settings", { patch }),
  listMicrophones: () => call<Microphone[]>("list_microphones"),
  getPermissions: () => call<Permissions>("get_permissions"),
  requestPermission: (kind) => call<Permission>("request_permission", { kind }),
  // Enhanced notes (PRD 07): placeholders until issue 042 adds the commands
  // and events. Calls reject and subscriptions never fire.
  enhanceMeeting: () => notYet(),
  approveHost: () => notYet(),
  cancelEnhance: () => notYet(),
  getEnhancedNotes: () => Promise.resolve(null),
  saveEnhancedNotes: () => notYet(),
  onEnhanceState: () => () => {},
  onEnhanceText: () => () => {},
  listNotesModels: () => Promise.resolve([]),
  chooseModelFile: () => notYet(),
  getModelFile: () => notYet(),
  testNotesServer: () => notYet(),
  setNotesServerKey: () => notYet(),
};

/** Issue 042 replaces every use of it. */
function notYet(): Promise<never> {
  return Promise.reject(
    new Error("Enhanced notes are not available in this build yet."),
  );
}
