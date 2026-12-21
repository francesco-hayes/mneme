// The Tauri implementation of the API contract: every method is a command or
// an event of the Rust side (src-tauri/src/commands.rs, src-tauri/src/host.rs).

import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type {
  Api,
  DownloadProgress,
  EnhancedNotes,
  EnhanceState,
  Meeting,
  MeetingSummary,
  Microphone,
  ModelFileInfo,
  ModelInfo,
  NotesModelInfo,
  Permission,
  Permissions,
  RecordingError,
  RecordingState,
  Settings,
  TranscriptLine,
  UpdateStatus,
} from "./types";

/** Event names, as `src-tauri/src/host.rs` and `src-tauri/src/tray.rs` send them. */
const RECORDING_STATE_EVENT = "recording-state";
const RECORDING_ERROR_EVENT = "recording-error";
const DOWNLOAD_PROGRESS_EVENT = "download-progress";
/** Sent by `src-tauri/src/tray.rs`: Open Mneme was chosen during a recording. */
const OPEN_MEETING_EVENT = "open-meeting";
const ENHANCE_STATE_EVENT = "enhance-state";
const ENHANCE_TEXT_EVENT = "enhance-text";
const UPDATE_STATUS_EVENT = "update-status";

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
  markInterrupted: (id) => call<Meeting>("mark_interrupted", { id }),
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
  // Enhanced notes (PRD 07, issue 042). `enhanceMeeting` rejects with the
  // codes `needsHostApproval` and `needsReplaceConfirm` as the message.
  enhanceMeeting: (id, replaceEdited = false) =>
    call<void>("enhance_meeting", { id, replaceEdited }),
  approveHost: (host) => call<void>("approve_host", { host }),
  cancelEnhance: () => call<void>("cancel_enhance"),
  getEnhancedNotes: (id) =>
    call<EnhancedNotes | null>("get_enhanced_notes", { id }),
  saveEnhancedNotes: (id, text) =>
    call<void>("save_enhanced_notes", { id, text }),
  onEnhanceState: (cb) => subscribe<EnhanceState>(ENHANCE_STATE_EVENT, cb),
  onEnhanceText: (cb) =>
    subscribe<{ meetingId: string; text: string }>(ENHANCE_TEXT_EVENT, cb),
  listNotesModels: () => call<NotesModelInfo[]>("list_notes_models"),
  chooseModelFile: () => call<ModelFileInfo | null>("choose_model_file"),
  chooseMeetingsFolder: () => call<string | null>("choose_meetings_folder"),
  getModelFile: (path) =>
    call<ModelFileInfo | null>("get_model_file", { path }),
  testNotesServer: (baseUrl, apiKey) =>
    call<{ models: string[] }>("test_notes_server", {
      baseUrl,
      apiKey: apiKey ?? null,
    }),
  setNotesServerKey: (apiKey) => call<void>("set_notes_server_key", { apiKey }),
  // Updates (issue 046).
  getUpdateStatus: () => call<UpdateStatus>("get_update_status"),
  checkForUpdates: () => call<UpdateStatus>("check_for_updates"),
  onUpdateStatus: (cb) => subscribe<UpdateStatus>(UPDATE_STATUS_EVENT, cb),
  openUpdatePage: (version) => call<void>("open_update_page", { version }),
  // Installing from inside the app (issue 047).
  installUpdate: (version) => call<void>("install_update", { version }),
  restartToUpdate: () => call<void>("restart_to_update"),
};
