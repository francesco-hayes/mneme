// In-memory implementation of the API contract, for the browser dev server
// and for tests. See README.md ("The mock API") for how to drive it.
//
// Choices the contract leaves open, which the real backend (issue 021) should
// either match or correct here:
// - `downloadModel` resolves once the download has started. Progress and the
//   outcome (done, cancelled, error) arrive through `onDownloadProgress`.
// - `stopMeeting` resolves once the meeting is complete. In between, the
//   recording state is `stopping`.
// - Installing a model does not change `defaultModelId`; deleting the default
//   model sets it to null. `startMeeting` uses the default model, or any
//   installed one when no default is set.
// - The recording state is emitted on every change and once a second while
//   recording. A start first sends an idle state with `starting` set, as the
//   backend does while the model loads; `mock.startFromOutside` keeps it
//   there for a while.
// - Enhanced notes (issue 043) follow the reading of PRD 07's contract that
//   prds/05-ui.md spells out: `enhanceMeeting` resolves once the run has
//   started, the run streams canned text over a few seconds, and it ends
//   with `done`, `error`, or (after `cancelEnhance`) the status from before.

import {
  hostKind,
  NEEDS_HOST_APPROVAL,
  NEEDS_REPLACE_CONFIRM,
  parseServerUrl,
  serverUrlProblem,
} from "../notesSource";
import {
  cannedEnhancedText,
  collectionName,
  DEFAULT_INSTALLED_MODEL_ID,
  defaultMeetingTitle,
  looksLikeMeetingFolder,
  meetingFolderName,
  MOCK_MEETINGS_ROOT,
  MOCK_MODEL_CATALOG,
  MOCK_NOTES_MODEL_CATALOG,
  MOCK_RETIRED_MODEL_IDS,
  type MockMeetingSeed,
  scriptedLine,
  SEED_COLLECTIONS,
  seedMeetings,
  seedMeetingsEnhanced,
  seedMeetingsInFolders,
  seedMeetingsOnAnotherMac,
  seedMeetingsWithLongTranscript,
} from "./mockSeed";
import type {
  Api,
  DownloadProgress,
  EnhancedNotes,
  EnhanceState,
  EnhanceStatus,
  Meeting,
  MeetingSummary,
  Microphone,
  ModelFileInfo,
  ModelInfo,
  NotesModelInfo,
  NotesSource,
  Permission,
  Permissions,
  RecordingError,
  RecordingOn,
  RecordingState,
  Settings,
  TranscriptLine,
  UpdateInfo,
  UpdateInstall,
  UpdateStatus,
} from "./types";

/** Seconds in a transcript timestamp, `hh:mm:ss`. */
function secondsOf(timestamp: string): number {
  const [h = 0, m = 0, sec = 0] = timestamp.split(":").map(Number);
  return h * 3600 + m * 60 + sec;
}

/** The folder `chooseMeetingsFolder` picks unless told otherwise. Made up. */
export const MOCK_MEETINGS_FOLDER = "/Users/you/Notes/Meetings";

/** The model file `chooseModelFile` picks unless told otherwise. Made up. */
export const MOCK_MODEL_FILE: ModelFileInfo = {
  path: "/Users/you/.lmstudio/models/example/Example-7B-Instruct-Q4_K_M.gguf",
  name: "Example-7B-Instruct-Q4_K_M",
  sizeBytes: 4_683_073_504,
  contextTokens: 32_768,
  tooLarge: false,
};

/** What `testNotesServer` lists by default. */
export const MOCK_SERVER_MODELS = ["qwen3.5-4b", "example-8b-instruct"];

/** Why a run stopped when a meeting started. */
export const MOCK_CANCELLED_BY_MEETING =
  "Cancelled because a meeting started. Enhance the notes again when it ends.";

/** The source the `enhanced` scenario has saved: a server on the local network, not approved yet. */
export const MOCK_LAN_SERVER: Extract<NotesSource, { kind: "server" }> = {
  kind: "server",
  baseUrl: "http://studio.local:1234/v1",
  model: "qwen3.5-4b",
  contextTokens: 32_768,
  hasApiKey: false,
};

export type PermissionKind = keyof Permissions;

/** The input devices the mock starts with: the built-in one is the default. */
export const MOCK_MICROPHONES: readonly Microphone[] = [
  {
    id: "coreaudio:BuiltInMicrophoneDevice",
    name: "MacBook Pro Microphone",
    isDefault: true,
  },
  {
    id: "coreaudio:AppleUSBAudioEngine:Shure:MV7:1",
    name: "Shure MV7",
    isDefault: false,
  },
  {
    id: "coreaudio:AppleUSBAudioEngine:Logitech:StreamCam:2",
    name: "Logitech StreamCam",
    isDefault: false,
  },
];

export interface MockOptions {
  /** The clock: seed dates are relative to it and new meetings start at it. Default: the real time. */
  now?: () => Date;
  /** Meetings to start with, or a function of the clock's current time. Default: `seedMeetings`. */
  meetings?: MockMeetingSeed[] | ((now: Date) => MockMeetingSeed[]);
  /** Collections (folders) that exist besides those the meetings are in. Default: none. */
  collections?: string[];
  /** Ids of installed models. Default: one model. Pass `[]` for "none installed". */
  installedModelIds?: string[];
  /** Merged over `{ defaultModelId: <first installed or null>, language: "auto", globalShortcut: null, spellcheck: false, microphoneId: null }`. */
  settings?: Partial<Settings>;
  /** The connected input devices. Default: `MOCK_MICROPHONES`. */
  microphones?: Microphone[];
  /** Merged over both permissions granted. */
  permissions?: Partial<Permissions>;
  /** What the simulated system prompt answers for an undetermined permission. Default: granted. */
  permissionResponses?: Partial<Record<PermissionKind, Permission>>;
  /** Delay before every call settles. Default 0. */
  latencyMs?: number;
  /** Real milliseconds per second of recording time. Default 1000. */
  tickMs?: number;
  /** A transcript line is added every this many seconds of recording. Default 5. */
  secondsPerTranscriptLine?: number;
  /** How long `stopping` lasts. 0 completes the stop without a timer. Default 600. */
  stopDelayMs?: number;
  /**
   * A download takes `steps` progress events `stepMs` apart, then `verifyMs`
   * of verifying. Default 20, 150, 600. `cancelMs` is how long after
   * `cancelDownload` returns the `cancelled` event arrives: 0 (the default)
   * sends it before the call returns; the real backend takes a moment, and up
   * to about 35 s while a connection is still being set up.
   */
  download?: {
    steps?: number;
    stepMs?: number;
    verifyMs?: number;
    cancelMs?: number;
  };
  /** Ids of installed notes models. Default: none. */
  installedNotesModelIds?: string[];
  /** Marks the notes models as too large for this Mac. Default false. */
  notesModelTooLarge?: boolean;
  /** Model files on disk that `getModelFile` finds. `chooseModelFile` adds what it picks. Default: none. */
  modelFiles?: ModelFileInfo[];
  /** What `testNotesServer` lists. Default `MOCK_SERVER_MODELS`. */
  serverModels?: string[];
  /**
   * An enhancement writes its text in `steps` parts `stepMs` apart. Default
   * 20 and 200: four seconds. A meeting with more than 100 transcript lines
   * is enhanced in three sections.
   */
  enhance?: { steps?: number; stepMs?: number };
  /**
   * Updates (issue 046): the version running (default `MOCK_APP_VERSION`),
   * what a check finds (`latest`, default none: up to date), and whether a
   * check already ran at launch (`checked`, default false). Issue 047:
   * why this copy cannot update itself (`installBlocked`, default none), and
   * how long Install's download takes (`downloadMs`, default 2000, in five
   * steps).
   */
  updates?: {
    currentVersion?: string;
    latest?: UpdateInfo | null;
    checked?: boolean;
    installBlocked?: string | null;
    downloadMs?: number;
  };
}

/** The version the mock says is running. */
export const MOCK_APP_VERSION = "0.2.0";

/** A newer version for the update scenarios, installable from inside the app. Made up. */
export const MOCK_NEWER_VERSION: UpdateInfo = {
  version: "0.3.0",
  prerelease: false,
  publishedAt: "2026-12-01T10:00:00Z",
  skipped: false,
  installable: true,
};

/** The size of the mock's update download. */
export const MOCK_UPDATE_BYTES = 48_000_000;

/** Test and dev controls. None of this exists on the real API. */
export interface MockControls {
  /** Stops every timer and replaces all state with a fresh seed built from `options`. Listeners stay subscribed and receive the idle recording state. */
  reset(options?: MockOptions): void;
  /** The "none installed" versus "one installed" switch: sets exactly which models are installed. */
  setInstalledModels(ids: string[]): void;
  setPermission(kind: PermissionKind, value: Permission): void;
  /** Replaces the connected input devices, as plugging one in or out does. */
  setMicrophones(microphones: Microphone[]): void;
  /** Adds a meeting, or replaces the one with the same id. */
  putMeeting(meeting: MockMeetingSeed): void;
  /** Makes the next call to `method` fail with `message`. Subscriptions (`on…`) cannot fail. */
  failNext(method: keyof Api, message?: string): void;
  /** Makes the next download fail halfway with an `error` progress event. */
  failNextDownload(message?: string): void;
  /**
   * Emits a recording error, as the backend does when a start or stop asked
   * for from the menu bar or the global shortcut fails. Nothing else changes.
   */
  emitRecordingError(action: RecordingError["action"], message?: string): void;
  /**
   * Asks the window to show a meeting, as the backend does when Open Mneme is
   * chosen from the menu bar during a recording. Default: the live meeting;
   * with none, nothing is sent.
   */
  emitOpenMeeting(meetingId?: string): void;
  /**
   * Starts a meeting as the menu bar or the global shortcut does: a
   * `starting` state, the model load (`loadMs`, default 1500), then the
   * recording. The window's own `startMeeting` is refused meanwhile. A start
   * refused at once (no model, microphone denied) only emits a recording
   * error; a `failNext("startMeeting")` fails it after the load, back to idle
   * and with a recording error. Resolves when the start has settled.
   */
  startFromOutside(loadMs?: number): Promise<void>;
  /** Makes the next enhancement fail halfway with an `error` state saying `message`. */
  failNextEnhance(message?: string): void;
  /** What the next `chooseModelFile` picks; null is the file dialog cancelled. */
  setNextModelFile(file: ModelFileInfo | null): void;
  /** What the next `chooseMeetingsFolder` picks; null is the dialog cancelled. */
  setNextMeetingsFolder(path: string | null): void;
  /** Takes a model file off the disk, as moving or deleting it in Finder does. */
  removeModelFile(path: string): void;
  /** The API key `setNotesServerKey` stored, or null. */
  readonly notesServerKey: string | null;
  /** Ids passed to `showInFinder` since the last reset, oldest first. */
  readonly revealedInFinder: readonly string[];
  /** What the next update check finds; null is up to date. `skipped` is worked out from the settings. */
  setLatestUpdate(info: UpdateInfo | null): void;
  /** Runs an update check as the automatic one does: finds the latest and sends the status. */
  runUpdateCheck(): void;
  /** Versions passed to `openUpdatePage` since the last reset, oldest first. */
  readonly updatePagesOpened: readonly string[];
  /** Makes the next Install download fail halfway with `message`. */
  failNextUpdateDownload(message?: string): void;
  /** Makes the next Restart now fail with `message`, as a swap that could not be made. */
  failNextUpdateInstall(message?: string): void;
  /** How many times Restart now installed and restarted since the last reset. */
  readonly restartsToUpdate: number;
}

export interface MockApi extends Api {
  readonly mock: MockControls;
}

/** Ready-made options for common starting points. */
export const mockScenarios = {
  /** A returning user: one model installed, permissions granted, four meetings. */
  default: {},
  /** A fresh install: no model, no meetings, permissions not asked yet. */
  "first-run": {
    installedModelIds: [],
    meetings: [],
    permissions: { microphone: "undetermined", systemAudio: "undetermined" },
  },
  /** Set up, but no meetings yet. */
  empty: { meetings: [] },
  /** The default seed plus a meeting with a 2,000-line transcript. */
  "long-transcript": { meetings: (now) => seedMeetingsWithLongTranscript(now) },
  /** The default seed with meetings in folders, and one empty folder. */
  folders: {
    meetings: (now) => seedMeetingsInFolders(now),
    collections: SEED_COLLECTIONS,
  },
  /**
   * Enhanced notes: the standup enhanced, planning enhanced and out of date,
   * and a server on the local network as the source, not approved yet.
   */
  enhanced: {
    meetings: (now) => seedMeetingsEnhanced(now),
    settings: { notesSource: MOCK_LAN_SERVER },
  },
  /**
   * A meetings folder synced with two other Macs (issue 058): one meeting
   * the Mac Studio is recording now, one the MacBook Air stopped answering
   * for two hours ago.
   */
  "other-mac": { meetings: (now) => seedMeetingsOnAnotherMac(now) },
  /** Not asked yet whether to check for updates: the question shows. */
  "update-question": { settings: { updateChecks: null } },
  /** The automatic check is on and found a newer version at launch. */
  "update-available": {
    settings: { updateChecks: true },
    updates: { latest: MOCK_NEWER_VERSION, checked: true },
  },
  /** A newer version from before issue 047: downloaded from its page only. */
  "update-page-only": {
    settings: { updateChecks: true },
    updates: {
      latest: { ...MOCK_NEWER_VERSION, installable: false },
      checked: true,
    },
  },
} satisfies Record<string, MockOptions>;

export type MockScenario = keyof typeof mockScenarios;

/**
 * Reads mock options from a URL query string, so the browser dev server can
 * start in any scenario: `?mock=first-run`, `?mock=empty`,
 * `?mock=long-transcript`, `&mockLatency=300` to slow every call down, and
 * `&mockCancelDelay=3000` to make a cancelled download take that long to stop.
 */
export function mockOptionsFromSearch(search: string): MockOptions {
  const params = new URLSearchParams(search);
  const scenario = params.get("mock");
  const options: MockOptions =
    scenario !== null && Object.hasOwn(mockScenarios, scenario)
      ? { ...mockScenarios[scenario as MockScenario] }
      : {};
  const latency = Number(params.get("mockLatency"));
  if (Number.isFinite(latency) && latency > 0) {
    options.latencyMs = latency;
  }
  const cancelDelay = Number(params.get("mockCancelDelay"));
  if (Number.isFinite(cancelDelay) && cancelDelay > 0) {
    options.download = { ...options.download, cancelMs: cancelDelay };
  }
  return options;
}

interface MeetingRecord {
  id: string;
  title: string;
  titleEdited: boolean;
  startedAt: string;
  durationSecs: number | null;
  status: Meeting["status"];
  notes: string;
  transcript: TranscriptLine[];
  /** Kept apart from the title because a rename while recording is applied at stop. */
  folderName: string;
  /** The collection (folder of meetings) it is in, or null. */
  collection: string | null;
  enhanced: EnhancedRecord | null;
  /** Another Mac is recording it: read-only here (issue 058). */
  recordingOn: RecordingOn | null;
}

/** A meeting's `enhanced.md`, as the mock keeps it. */
interface EnhancedRecord extends EnhancedNotes {
  /** What it was made from (`madeFrom`), to tell when it is out of date. */
  madeFrom: string;
}

/** The enhancement that is running. */
interface EnhanceRun {
  meetingId: string;
  /** The whole text it will write. */
  target: string;
  /** The text written so far. */
  text: string;
  step: number;
  elapsedSecs: number;
  sections: number;
  failWith: string | null;
  source: NotesSource;
  tickTimer: ReturnType<typeof setInterval>;
  stepTimer: ReturnType<typeof setTimeout> | null;
}

/** What enhanced notes are made from: the notes and the transcript. */
function madeFrom(meeting: { notes: string; transcript: TranscriptLine[] }) {
  return `${meeting.notes}\u0000${meeting.transcript.length}`;
}

interface ActiveDownload {
  receivedBytes: number;
  totalBytes: number;
  stepBytes: number;
  failWith: string | null;
  /** True from `cancelDownload` until the `cancelled` event has been sent. */
  cancelling: boolean;
  timer: ReturnType<typeof setTimeout> | null;
}

const IDLE: RecordingState = {
  status: "idle",
  meetingId: null,
  elapsedSecs: 0,
  modelId: null,
  warning: null,
  starting: false,
};

/** What the backend says when system audio is known to be refused at the start. */
export const MOCK_MIC_ONLY_WARNING =
  "System audio access is denied, so this meeting records the microphone only. Allow Mneme in System Settings > Privacy & Security > Screen & System Audio Recording, under System Audio Recording Only, then quit and reopen Mneme.";

/**
 * The title a notes body asks for: its first level-one `# ` heading, outside
 * fenced code, tidied to one line. The mock's copy of `heading_title` in
 * `crates/mneme-store/src/notes.rs`.
 */
export function headingTitle(body: string): string | null {
  let fence: { mark: string; length: number } | null = null;
  for (const line of body.split(/\r?\n/)) {
    const rest = line.replace(/^ +/, "");
    if (line.length - rest.length > 3) continue;
    const fenceMatch = /^(`{3,}|~{3,})/.exec(rest);
    if (fenceMatch !== null) {
      const run = fenceMatch[1];
      if (fence === null) {
        fence = { mark: run[0], length: run.length };
      } else if (
        run[0] === fence.mark &&
        run.length >= fence.length &&
        rest.slice(run.length).trim() === ""
      ) {
        fence = null;
      }
      continue;
    }
    if (fence !== null) continue;
    const heading = /^#(?:[ \t]+(.*))?$/.exec(rest);
    if (heading === null) continue;
    let text = (heading[1] ?? "").trim();
    const stripped = text.replace(/#+$/, "");
    if (stripped === "") text = "";
    else if (/[ \t]$/.test(stripped)) text = stripped.trimEnd();
    const title = text.replace(/\s+/g, " ").trim();
    if (title !== "") return title;
  }
  return null;
}

const sleep = (ms: number) =>
  new Promise<void>((resolve) => setTimeout(resolve, ms));

export function createMockApi(initialOptions: MockOptions = {}): MockApi {
  // Configuration, set by `init`.
  let now: () => Date;
  let latencyMs: number;
  let tickMs: number;
  let secondsPerTranscriptLine: number;
  let stopDelayMs: number;
  let downloadSteps: number;
  let downloadStepMs: number;
  let downloadVerifyMs: number;
  let downloadCancelMs: number;
  let permissionResponses: Record<PermissionKind, Permission>;
  let enhanceSteps: number;
  let enhanceStepMs: number;
  let notesModelTooLarge: boolean;
  let serverModels: string[];

  // State, replaced by `init`.
  let meetings: Map<string, MeetingRecord>;
  let collections: Set<string>;
  let installed: Set<string>;
  let settings: Settings;
  let permissions: Permissions;
  let recording: RecordingState;
  let recordingModelId: string | null;
  let downloads = new Map<string, ActiveDownload>();
  let failures: Map<keyof Api, string>;
  let nextDownloadFailure: string | null;
  let revealedInFinder: string[];
  let appVersion: string;
  let latestUpdate: UpdateInfo | null;
  let updateChecked: boolean;
  let updatePagesOpened: string[];
  let updateInstall: UpdateInstall | null;
  let installBlocked: string | null;
  let updateDownloadMs: number;
  let updateTimer: ReturnType<typeof setTimeout> | null = null;
  let nextUpdateDownloadFailure: string | null;
  let nextUpdateInstallFailure: string | null;
  let restartsToUpdate: number;
  let microphones: Microphone[];
  let meetingCounter: number;
  let notesInstalled: Set<string>;
  let modelFiles: Map<string, ModelFileInfo>;
  let nextModelFile: ModelFileInfo | null;
  let nextMeetingsFolder: string | null;
  let serverKey: string | null;
  let nextEnhanceFailure: string | null;
  let run: EnhanceRun | null = null;
  /** Counts resets, so a start still loading knows it was cancelled. */
  let resets = 0;
  let tickTimer: ReturnType<typeof setInterval> | null = null;
  let stopTimer: ReturnType<typeof setTimeout> | null = null;

  // Listeners survive `reset`.
  const recordingListeners = new Set<(s: RecordingState) => void>();
  const recordingErrorListeners = new Set<(e: RecordingError) => void>();
  const openMeetingListeners = new Set<(meetingId: string) => void>();
  const downloadListeners = new Set<(p: DownloadProgress) => void>();
  const enhanceListeners = new Set<(s: EnhanceState) => void>();
  const updateStatusListeners = new Set<(s: UpdateStatus) => void>();
  const enhanceTextListeners = new Set<
    (e: { meetingId: string; text: string }) => void
  >();

  function toRecord(seed: MockMeetingSeed): MeetingRecord {
    const titleEdited = seed.titleEdited ?? true;
    const enhanced = seed.enhanced;
    return {
      enhanced:
        enhanced === undefined
          ? null
          : {
              text: enhanced.text,
              source: enhanced.source,
              model: enhanced.model,
              ranOn: enhanced.ranOn,
              generatedAt: enhanced.generatedAt ?? seed.startedAt,
              edited: enhanced.edited ?? false,
              madeFrom: enhanced.outOfDate ? "changed since" : madeFrom(seed),
            },
      id: seed.id,
      title: seed.title,
      titleEdited,
      startedAt: seed.startedAt,
      durationSecs: seed.durationSecs,
      status: seed.status,
      notes: seed.notes,
      transcript: seed.transcript.map((line) => ({ ...line })),
      folderName: meetingFolderName(seed.startedAt, seed.title, titleEdited),
      collection: seed.collection ?? null,
      recordingOn: seed.recordingOn ? { ...seed.recordingOn } : null,
    };
  }

  function stopTimers() {
    if (updateTimer !== null) clearTimeout(updateTimer);
    updateTimer = null;
    if (tickTimer !== null) clearInterval(tickTimer);
    if (stopTimer !== null) clearTimeout(stopTimer);
    tickTimer = null;
    stopTimer = null;
    for (const download of downloads.values()) {
      if (download.timer !== null) clearTimeout(download.timer);
    }
    if (run !== null) {
      clearInterval(run.tickTimer);
      if (run.stepTimer !== null) clearTimeout(run.stepTimer);
      run = null;
    }
  }

  function init(options: MockOptions) {
    stopTimers();
    resets += 1;

    now = options.now ?? (() => new Date());
    latencyMs = options.latencyMs ?? 0;
    tickMs = options.tickMs ?? 1000;
    secondsPerTranscriptLine = options.secondsPerTranscriptLine ?? 5;
    stopDelayMs = options.stopDelayMs ?? 600;
    downloadSteps = Math.max(1, options.download?.steps ?? 20);
    downloadStepMs = options.download?.stepMs ?? 150;
    downloadVerifyMs = options.download?.verifyMs ?? 600;
    downloadCancelMs = Math.max(0, options.download?.cancelMs ?? 0);
    permissionResponses = {
      microphone: "granted",
      systemAudio: "granted",
      ...options.permissionResponses,
    };

    const seeds =
      typeof options.meetings === "function"
        ? options.meetings(now())
        : (options.meetings ?? seedMeetings(now()));
    meetings = new Map(seeds.map((seed) => [seed.id, toRecord(seed)]));
    collections = new Set(options.collections ?? []);
    for (const meeting of meetings.values()) {
      if (meeting.collection !== null) collections.add(meeting.collection);
    }
    installed = new Set(
      options.installedModelIds ?? [DEFAULT_INSTALLED_MODEL_ID],
    );
    settings = {
      defaultModelId: firstInstalledModelId(),
      language: "auto",
      globalShortcut: null,
      spellcheck: false,
      microphoneId: null,
      notesSource: null,
      autoEnhance: false,
      approvedHosts: [],
      // Answered, so the question does not show in every test; the
      // `update-question` scenario leaves it unanswered as a new install has it.
      updateChecks: false,
      updateBetas: false,
      skippedVersion: null,
      meetingsRoot: MOCK_MEETINGS_ROOT,
      ...options.settings,
    };
    appVersion = options.updates?.currentVersion ?? MOCK_APP_VERSION;
    latestUpdate = options.updates?.latest ?? null;
    updateChecked = options.updates?.checked ?? false;
    updatePagesOpened = [];
    updateInstall = null;
    installBlocked = options.updates?.installBlocked ?? null;
    updateDownloadMs = options.updates?.downloadMs ?? 2000;
    nextUpdateDownloadFailure = null;
    nextUpdateInstallFailure = null;
    restartsToUpdate = 0;
    enhanceSteps = Math.max(1, options.enhance?.steps ?? 20);
    enhanceStepMs = options.enhance?.stepMs ?? 200;
    notesModelTooLarge = options.notesModelTooLarge ?? false;
    serverModels = [...(options.serverModels ?? MOCK_SERVER_MODELS)];
    notesInstalled = new Set(options.installedNotesModelIds ?? []);
    modelFiles = new Map(
      (options.modelFiles ?? []).map((file) => [file.path, { ...file }]),
    );
    nextModelFile = MOCK_MODEL_FILE;
    nextMeetingsFolder = MOCK_MEETINGS_FOLDER;
    serverKey = null;
    nextEnhanceFailure = null;
    settings.approvedHosts = [...settings.approvedHosts];
    if (settings.notesSource?.kind === "server") {
      settings.notesSource = { ...settings.notesSource, hasApiKey: false };
    }
    microphones = (options.microphones ?? MOCK_MICROPHONES).map((m) => ({
      ...m,
    }));
    permissions = {
      microphone: "granted",
      systemAudio: "granted",
      ...options.permissions,
    };
    recording = { ...IDLE };
    recordingModelId = null;
    downloads = new Map();
    failures = new Map();
    nextDownloadFailure = null;
    revealedInFinder = [];
    meetingCounter = 0;
  }

  function firstInstalledModelId(): string | null {
    return (
      MOCK_MODEL_CATALOG.find((model) => installed.has(model.id))?.id ?? null
    );
  }

  /** What the last update check found, as the backend reports it. */
  function updateStatus(): UpdateStatus {
    const offered =
      updateChecked &&
      latestUpdate !== null &&
      (!latestUpdate.prerelease || settings.updateBetas);
    return {
      currentVersion: appVersion,
      checked: updateChecked,
      automaticChecks: settings.updateChecks,
      update:
        offered && latestUpdate !== null
          ? {
              ...latestUpdate,
              skipped: settings.skippedVersion === latestUpdate.version,
            }
          : null,
      install: updateInstall === null ? null : { ...updateInstall },
      installBlocked,
    };
  }

  /** Install's download: five steps, then ready, or failed halfway. */
  function downloadUpdateStep(version: string, step: number) {
    const steps = 5;
    const failure = nextUpdateDownloadFailure;
    if (failure !== null && step === 3) {
      nextUpdateDownloadFailure = null;
      updateInstall = {
        version,
        state: "failed",
        receivedBytes: 0,
        totalBytes: null,
        error: failure,
      };
      updateTimer = null;
      emitUpdateStatus();
      return;
    }
    if (step >= steps) {
      updateInstall = {
        version,
        state: "ready",
        receivedBytes: 0,
        totalBytes: null,
        error: null,
      };
      updateTimer = null;
      emitUpdateStatus();
      return;
    }
    updateInstall = {
      version,
      state: "downloading",
      receivedBytes: Math.round((MOCK_UPDATE_BYTES * step) / steps),
      totalBytes: step === 0 ? null : MOCK_UPDATE_BYTES,
      error: null,
    };
    emitUpdateStatus();
    updateTimer = setTimeout(
      () => downloadUpdateStep(version, step + 1),
      updateDownloadMs / steps,
    );
  }

  function emitUpdateStatus() {
    const status = updateStatus();
    for (const listener of [...updateStatusListeners]) listener({ ...status });
  }

  /** Runs one API call: the optional delay, then a failure queued by `failNext`, then the call. */
  async function call<T>(
    method: keyof Api,
    run: () => T | Promise<T>,
  ): Promise<T> {
    if (latencyMs > 0) await sleep(latencyMs);
    const failure = failures.get(method);
    if (failure !== undefined) {
      failures.delete(method);
      throw new Error(failure);
    }
    return run();
  }

  function record(id: string): MeetingRecord {
    const meeting = meetings.get(id);
    if (!meeting) throw new Error(`Meeting not found: ${id}`);
    return meeting;
  }

  function toSummary(meeting: MeetingRecord): MeetingSummary {
    return {
      id: meeting.id,
      title: meeting.title,
      startedAt: meeting.startedAt,
      durationSecs: meeting.durationSecs,
      status: meeting.status,
      collection: meeting.collection,
      hasEnhanced: meeting.enhanced !== null,
      recordingOn: meeting.recordingOn ? { ...meeting.recordingOn } : null,
    };
  }

  /** Throws as the backend does for a meeting another Mac is recording. */
  function refuseElsewhere(meeting: MeetingRecord) {
    if (meeting.recordingOn === null) return;
    const mac = meeting.recordingOn.name || "another Mac";
    throw new Error(
      `This meeting is being recorded on ${mac}. It can be changed here once that Mac stops recording.`,
    );
  }

  /** Where a meeting's enhanced notes stand, leaving a running enhancement aside. */
  function storedStatus(meeting: MeetingRecord): EnhanceStatus {
    if (meeting.enhanced === null) return "none";
    return meeting.enhanced.madeFrom === madeFrom(meeting)
      ? "done"
      : "outOfDate";
  }

  /** Throws unless `name` is an existing collection. */
  function requireCollection(name: string) {
    if (!collections.has(name)) throw new Error(`no folder named "${name}"`);
  }

  /** A name for a new or renamed collection, or an error saying why not. */
  function newCollectionName(name: string, except?: string): string {
    const stored = collectionName(name);
    if (stored === "") throw new Error("A folder name cannot be empty.");
    if (looksLikeMeetingFolder(stored)) {
      throw new Error(
        "A folder name cannot start with a date and time like a meeting's (2026-10-27 1430).",
      );
    }
    const taken = [...collections].some(
      (other) =>
        other !== except && other.toLowerCase() === stored.toLowerCase(),
    );
    if (taken) throw new Error(`a folder named "${stored}" already exists`);
    return stored;
  }

  function liveIn(collection: string): boolean {
    if (recording.status === "idle" || recording.meetingId === null) {
      return false;
    }
    return meetings.get(recording.meetingId)?.collection === collection;
  }

  function toMeeting(meeting: MeetingRecord): Meeting {
    return {
      ...toSummary(meeting),
      notes: meeting.notes,
      transcriptLineCount: meeting.transcript.length,
      folderPath: [MOCK_MEETINGS_ROOT, meeting.collection, meeting.folderName]
        .filter((part) => part !== null)
        .join("/"),
      enhanced:
        run?.meetingId === meeting.id ? "running" : storedStatus(meeting),
      readOnly: meeting.recordingOn !== null,
    };
  }

  function emitEnhance(state: EnhanceState) {
    for (const listener of [...enhanceListeners]) listener({ ...state });
  }

  function emitEnhanceText(meetingId: string, text: string) {
    for (const listener of [...enhanceTextListeners]) {
      listener({ meetingId, text });
    }
  }

  function runningState(current: EnhanceRun): EnhanceState {
    const state: EnhanceState = {
      meetingId: current.meetingId,
      status: "running",
      elapsedSecs: current.elapsedSecs,
    };
    if (current.sections > 1) {
      state.section = {
        index: Math.min(
          current.sections,
          1 + Math.floor((current.step / enhanceSteps) * current.sections),
        ),
        count: current.sections,
      };
    }
    return state;
  }

  /** Stops the running enhancement's timers and forgets it. Returns it. */
  function endRun(): EnhanceRun | null {
    const ended = run;
    if (ended === null) return null;
    clearInterval(ended.tickTimer);
    if (ended.stepTimer !== null) clearTimeout(ended.stepTimer);
    run = null;
    return ended;
  }

  /** Ends the running enhancement without a result, saying why. */
  function failRun(message: string) {
    const ended = endRun();
    if (ended === null) return;
    emitEnhance({
      meetingId: ended.meetingId,
      status: "error",
      elapsedSecs: ended.elapsedSecs,
      error: message,
    });
  }

  /** The name a notes source's model is shown with, and where it runs. */
  function sourceModel(source: NotesSource): { model: string; ranOn: string } {
    switch (source.kind) {
      case "list":
        return {
          model:
            MOCK_NOTES_MODEL_CATALOG.find((m) => m.id === source.modelId)
              ?.name ?? source.modelId,
          ranOn: "this-mac",
        };
      case "file":
        return {
          model: modelFiles.get(source.path)?.name ?? source.path,
          ranOn: "this-mac",
        };
      case "server":
        return {
          model: source.model,
          ranOn: parseServerUrl(source.baseUrl)?.host ?? source.baseUrl,
        };
    }
  }

  function stepRun() {
    const current = run;
    if (current === null) return;
    current.stepTimer = null;
    current.step += 1;
    const { target } = current;
    current.text = target.slice(
      0,
      Math.ceil((target.length * current.step) / enhanceSteps),
    );
    emitEnhanceText(current.meetingId, current.text);

    if (current.failWith !== null && current.step * 2 >= enhanceSteps) {
      failRun(current.failWith);
      return;
    }
    if (current.step < enhanceSteps) {
      current.stepTimer = setTimeout(stepRun, enhanceStepMs);
      return;
    }

    // Written once at the end, as the backend's safe write does.
    endRun();
    const meeting = meetings.get(current.meetingId);
    if (meeting === undefined) return;
    meeting.enhanced = {
      text: target,
      source: current.source.kind,
      ...sourceModel(current.source),
      generatedAt: now().toISOString(),
      edited: false,
      madeFrom: madeFrom(meeting),
    };
    // A meeting still on its default title takes the suggested one.
    const suggested = headingTitle(target);
    if (
      !meeting.titleEdited &&
      headingTitle(meeting.notes) === null &&
      suggested !== null
    ) {
      meeting.title = suggested;
      meeting.titleEdited = true;
      meeting.folderName = meetingFolderName(
        meeting.startedAt,
        suggested,
        true,
      );
    }
    emitEnhance({
      meetingId: meeting.id,
      status: "done",
      elapsedSecs: current.elapsedSecs,
    });
  }

  /** Why `meeting` cannot be enhanced now, or null when it can. Codes are thrown as they are. */
  function enhanceRefusal(
    meeting: MeetingRecord,
    replaceEdited: boolean,
  ): string | null {
    if (
      meeting.status === "recording" ||
      meeting.recordingOn !== null ||
      recording.status !== "idle" ||
      recording.starting
    ) {
      return "Mneme does not enhance notes while a meeting is being recorded.";
    }
    if (run !== null) {
      return run.meetingId === meeting.id
        ? "This meeting's notes are already being enhanced."
        : "Another meeting's notes are being enhanced. Wait for them to finish, or cancel them.";
    }
    const source = settings.notesSource;
    if (source === null) {
      return "No notes model is set up. Choose one in Settings, under Notes model.";
    }
    switch (source.kind) {
      case "list": {
        const model = MOCK_NOTES_MODEL_CATALOG.find(
          (m) => m.id === source.modelId,
        );
        if (model === undefined) {
          return `Unknown notes model: ${source.modelId}`;
        }
        if (!notesInstalled.has(model.id)) {
          return `${model.name} is not downloaded. Download it in Settings, under Notes model.`;
        }
        break;
      }
      case "file":
        if (!modelFiles.has(source.path)) {
          return `Model file not found: ${source.path}`;
        }
        break;
      case "server": {
        const parsed = parseServerUrl(source.baseUrl);
        if (parsed === null) {
          return `The server address cannot be read: ${source.baseUrl}`;
        }
        if (
          hostKind(parsed.hostname) !== "loopback" &&
          !settings.approvedHosts.includes(parsed.host)
        ) {
          return NEEDS_HOST_APPROVAL;
        }
        break;
      }
    }
    if (meeting.notes.trim() === "" && meeting.transcript.length === 0) {
      return "This meeting has no notes and no transcript to enhance.";
    }
    if (meeting.enhanced?.edited === true && !replaceEdited) {
      return NEEDS_REPLACE_CONFIRM;
    }
    return null;
  }

  /** Checks a notes source before it is saved, and fills in what the backend owns. */
  function checkNotesSource(source: NotesSource): NotesSource {
    switch (source.kind) {
      case "list":
        if (!MOCK_NOTES_MODEL_CATALOG.some((m) => m.id === source.modelId)) {
          throw new Error(`Unknown notes model: ${source.modelId}`);
        }
        return { kind: "list", modelId: source.modelId };
      case "file":
        if (source.path.trim() === "") {
          throw new Error("Choose a model file.");
        }
        return { kind: "file", path: source.path };
      case "server": {
        const problem = serverUrlProblem(source.baseUrl);
        if (problem !== null) throw new Error(problem);
        if (source.model.trim() === "") {
          throw new Error("Enter the name of the model on the server.");
        }
        if (
          !Number.isInteger(source.contextTokens) ||
          source.contextTokens <= 0
        ) {
          throw new Error(
            "The context size must be a whole number of tokens above zero.",
          );
        }
        return {
          kind: "server",
          baseUrl: source.baseUrl.trim(),
          model: source.model.trim(),
          contextTokens: source.contextTokens,
          hasApiKey: serverKey !== null,
        };
      }
    }
  }

  /** Any model, Whisper or notes, by id. */
  function findModel(
    id: string,
  ): { name: string; sizeBytes: number; installed: Set<string> } | null {
    const whisper = MOCK_MODEL_CATALOG.find((m) => m.id === id);
    if (whisper !== undefined) return { ...whisper, installed };
    const notes = MOCK_NOTES_MODEL_CATALOG.find((m) => m.id === id);
    if (notes !== undefined) return { ...notes, installed: notesInstalled };
    return null;
  }

  function emitRecording() {
    for (const listener of [...recordingListeners]) listener({ ...recording });
  }

  function emitDownload(progress: DownloadProgress) {
    for (const listener of [...downloadListeners]) listener(progress);
  }

  function resolvePermission(kind: PermissionKind): Permission {
    if (permissions[kind] === "undetermined") {
      permissions[kind] = permissionResponses[kind];
    }
    return permissions[kind];
  }

  function tick() {
    const meeting = meetings.get(recording.meetingId ?? "");
    if (!meeting) return;
    recording.elapsedSecs += 1;
    if (recording.elapsedSecs % secondsPerTranscriptLine === 0) {
      meeting.transcript.push(
        scriptedLine(meeting.transcript.length, recording.elapsedSecs),
      );
    }
    emitRecording();
  }

  /** The checks of a start, then the `starting` state (not emitted yet). Returns the model to record with. */
  function beginStart(): string {
    if (recording.status !== "idle" || recording.starting) {
      throw new Error("A meeting is already being recorded.");
    }
    const modelId =
      settings.defaultModelId !== null && installed.has(settings.defaultModelId)
        ? settings.defaultModelId
        : firstInstalledModelId();
    if (modelId === null) {
      throw new Error(
        "No transcription model is installed. Download one in Settings.",
      );
    }
    if (resolvePermission("microphone") === "denied") {
      throw new Error(
        "Microphone access is denied. Allow Mneme in System Settings > Privacy & Security > Microphone.",
      );
    }
    recording = { ...IDLE, modelId, starting: true };
    recordingModelId = modelId;
    // Never while recording: a start stops an enhancement in progress.
    failRun(MOCK_CANCELLED_BY_MEETING);
    return modelId;
  }

  /** The model has loaded: creates the meeting and starts recording it. */
  function finishStart(
    modelId: string,
    collection: string | null = null,
  ): Meeting {
    // A denied system audio permission still records, with the microphone only.
    const micOnly = resolvePermission("systemAudio") === "denied";

    const start = now();
    meetingCounter += 1;
    const meeting = toRecord({
      id: `mtg-new-${meetingCounter}`,
      title: defaultMeetingTitle(start),
      titleEdited: false,
      startedAt: start.toISOString(),
      durationSecs: null,
      status: "recording",
      notes: "",
      transcript: [],
      collection,
    });
    meetings.set(meeting.id, meeting);
    recording = {
      status: "recording",
      meetingId: meeting.id,
      elapsedSecs: 0,
      modelId,
      warning: micOnly ? MOCK_MIC_ONLY_WARNING : null,
      starting: false,
    };
    recordingModelId = modelId;
    tickTimer = setInterval(tick, tickMs);
    emitRecording();
    return toMeeting(meeting);
  }

  function finishStop(meeting: MeetingRecord): Meeting {
    stopTimer = null;
    meeting.status = "complete";
    meeting.durationSecs = recording.elapsedSecs;
    // A rename made while recording reaches the folder name now.
    meeting.folderName = meetingFolderName(
      meeting.startedAt,
      meeting.title,
      meeting.titleEdited,
    );
    recording = { ...IDLE };
    recordingModelId = null;
    emitRecording();
    return toMeeting(meeting);
  }

  function stepDownload(modelId: string) {
    const download = downloads.get(modelId);
    if (!download) return;
    download.timer = null;
    download.receivedBytes = Math.min(
      download.totalBytes,
      download.receivedBytes + download.stepBytes,
    );
    const { receivedBytes, totalBytes } = download;

    if (download.failWith !== null && receivedBytes * 2 >= totalBytes) {
      downloads.delete(modelId);
      emitDownload({
        modelId,
        receivedBytes,
        totalBytes,
        state: "error",
        error: download.failWith,
      });
      return;
    }

    if (receivedBytes < totalBytes) {
      download.timer = setTimeout(() => stepDownload(modelId), downloadStepMs);
      emitDownload({
        modelId,
        receivedBytes,
        totalBytes,
        state: "downloading",
      });
      return;
    }

    download.timer = setTimeout(() => {
      downloads.delete(modelId);
      findModel(modelId)?.installed.add(modelId);
      emitDownload({ modelId, receivedBytes, totalBytes, state: "done" });
    }, downloadVerifyMs);
    emitDownload({ modelId, receivedBytes, totalBytes, state: "verifying" });
  }

  const api: Api = {
    listMeetings: () =>
      call("listMeetings", () =>
        [...meetings.values()]
          .sort((a, b) => Date.parse(b.startedAt) - Date.parse(a.startedAt))
          .map(toSummary),
      ),

    getMeeting: (id) => call("getMeeting", () => toMeeting(record(id))),

    getTranscript: (id) =>
      call("getTranscript", () =>
        record(id).transcript.map((line) => ({ ...line })),
      ),

    startMeeting: (collection = null) =>
      call("startMeeting", () => {
        if (collection !== null) requireCollection(collection);
        const modelId = beginStart();
        emitRecording();
        return finishStart(modelId, collection);
      }),

    stopMeeting: () =>
      call("stopMeeting", () => {
        if (recording.status !== "recording" || recording.meetingId === null) {
          throw new Error("No meeting is being recorded.");
        }
        const meeting = record(recording.meetingId);
        if (tickTimer !== null) clearInterval(tickTimer);
        tickTimer = null;
        recording = { ...recording, status: "stopping" };
        emitRecording();

        if (stopDelayMs <= 0) return finishStop(meeting);
        return new Promise<Meeting>((resolve) => {
          stopTimer = setTimeout(
            () => resolve(finishStop(meeting)),
            stopDelayMs,
          );
        });
      }),

    saveNotes: (id, notes) =>
      call("saveNotes", () => {
        const meeting = record(id);
        refuseElsewhere(meeting);
        // The title follows the first heading, as the backend's does.
        const follows =
          !meeting.titleEdited || headingTitle(meeting.notes) === meeting.title;
        const heading = headingTitle(notes);
        const enhancedBefore = storedStatus(meeting);
        meeting.notes = notes;
        if (
          enhancedBefore === "done" &&
          storedStatus(meeting) === "outOfDate"
        ) {
          // Said at once, so an open meeting can show "Out of date".
          emitEnhance({ meetingId: id, status: "outOfDate", elapsedSecs: 0 });
        }
        if (follows && heading !== null && heading !== meeting.title) {
          meeting.title = heading;
          meeting.titleEdited = true;
          if (meeting.status !== "recording") {
            meeting.folderName = meetingFolderName(
              meeting.startedAt,
              heading,
              true,
            );
          }
        }
        return toSummary(meeting);
      }),

    renameMeeting: (id, title) =>
      call("renameMeeting", () => {
        const meeting = record(id);
        refuseElsewhere(meeting);
        const trimmed = title.trim();
        if (trimmed === "") throw new Error("The title cannot be empty.");

        const folderName = meetingFolderName(meeting.startedAt, trimmed, true);
        const clash = [...meetings.values()].some(
          (other) => other.id !== id && other.folderName === folderName,
        );
        if (clash) {
          throw new Error(
            `A meeting folder named "${folderName}" already exists.`,
          );
        }
        meeting.title = trimmed;
        meeting.titleEdited = true;
        // The folder is never renamed while recording; `stopMeeting` applies it.
        if (meeting.status !== "recording") meeting.folderName = folderName;
        return toSummary(meeting);
      }),

    showInFinder: (id) =>
      call("showInFinder", () => {
        revealedInFinder.push(record(id).id);
      }),

    deleteMeeting: (id) =>
      call("deleteMeeting", () => {
        refuseElsewhere(record(id));
        if (recording.status !== "idle" && recording.meetingId === id) {
          throw new Error(
            "This meeting is being recorded. Stop the recording before deleting it.",
          );
        }
        meetings.delete(id);
      }),

    markInterrupted: (id) =>
      call("markInterrupted", () => {
        const meeting = record(id);
        if (recording.status !== "idle" && recording.meetingId === id) {
          throw new Error("This meeting is being recorded on this Mac.");
        }
        const on = meeting.recordingOn;
        if (on === null) {
          throw new Error("This meeting is no longer being recorded.");
        }
        if (!on.stale) {
          const mac = on.name || "the other Mac";
          throw new Error(
            `${mac} was still recording this meeting less than five minutes ago. Try again once it has been quiet for five minutes.`,
          );
        }
        // What recovery does: the last transcript timestamp is the duration.
        const last = meeting.transcript.at(-1);
        meeting.durationSecs = last ? secondsOf(last.t) : 0;
        meeting.status = "interrupted";
        meeting.recordingOn = null;
        return toMeeting(meeting);
      }),

    moveMeeting: (id, collection) =>
      call("moveMeeting", () => {
        const meeting = record(id);
        refuseElsewhere(meeting);
        if (collection !== null) requireCollection(collection);
        if (meeting.collection === collection) return toSummary(meeting);
        if (recording.status !== "idle" && recording.meetingId === id) {
          throw new Error(
            "This meeting is being recorded. Stop the recording before moving it.",
          );
        }
        const clash = [...meetings.values()].some(
          (other) =>
            other.id !== id &&
            other.collection === collection &&
            other.folderName === meeting.folderName,
        );
        if (clash) {
          throw new Error(
            `a folder named "${meeting.folderName}" already exists`,
          );
        }
        meeting.collection = collection;
        return toSummary(meeting);
      }),

    listCollections: () =>
      call("listCollections", () =>
        [...collections].sort((a, b) =>
          a.toLowerCase() === b.toLowerCase()
            ? a.localeCompare(b)
            : a.toLowerCase() < b.toLowerCase()
              ? -1
              : 1,
        ),
      ),

    createCollection: (name) =>
      call("createCollection", () => {
        const stored = newCollectionName(name);
        collections.add(stored);
        return stored;
      }),

    renameCollection: (name, newName) =>
      call("renameCollection", () => {
        requireCollection(name);
        const stored = newCollectionName(newName, name);
        if (stored === name) return stored;
        if (liveIn(name)) {
          throw new Error(
            "A meeting in this folder is being recorded. Stop the recording before renaming the folder.",
          );
        }
        collections.delete(name);
        collections.add(stored);
        for (const meeting of meetings.values()) {
          if (meeting.collection === name) meeting.collection = stored;
        }
        return stored;
      }),

    deleteCollection: (name) =>
      call("deleteCollection", () => {
        requireCollection(name);
        if (liveIn(name)) {
          throw new Error(
            "A meeting in this folder is being recorded. Stop the recording before deleting the folder.",
          );
        }
        collections.delete(name);
        for (const [id, meeting] of meetings) {
          if (meeting.collection === name) meetings.delete(id);
        }
      }),

    getRecordingState: () =>
      call("getRecordingState", () => ({ ...recording })),

    onRecordingState: (cb) => {
      recordingListeners.add(cb);
      return () => {
        recordingListeners.delete(cb);
      };
    },

    // Only `mock.emitRecordingError` sends these: a start or stop made
    // through this API reports its failure by rejecting.
    onRecordingError: (cb) => {
      recordingErrorListeners.add(cb);
      return () => {
        recordingErrorListeners.delete(cb);
      };
    },

    // Only `mock.emitOpenMeeting` sends these.
    onOpenMeeting: (cb) => {
      openMeetingListeners.add(cb);
      return () => {
        openMeetingListeners.delete(cb);
      };
    },

    listModels: () =>
      call("listModels", () =>
        // A retired model is listed only while it is installed.
        MOCK_MODEL_CATALOG.filter(
          (model) =>
            installed.has(model.id) || !MOCK_RETIRED_MODEL_IDS.has(model.id),
        ).map((model): ModelInfo => ({
          ...model,
          installed: installed.has(model.id),
        })),
      ),

    downloadModel: (id) =>
      call("downloadModel", () => {
        const model = findModel(id);
        if (!model) throw new Error(`Unknown model: ${id}`);
        if (model.installed.has(id)) {
          throw new Error(`${model.name} is already installed.`);
        }
        if (downloads.has(id)) {
          throw new Error(`${model.name} is already downloading.`);
        }
        const download: ActiveDownload = {
          receivedBytes: 0,
          totalBytes: model.sizeBytes,
          stepBytes: Math.ceil(model.sizeBytes / downloadSteps),
          failWith: nextDownloadFailure,
          cancelling: false,
          timer: setTimeout(() => stepDownload(id), downloadStepMs),
        };
        nextDownloadFailure = null;
        downloads.set(id, download);
        emitDownload({
          modelId: id,
          receivedBytes: 0,
          totalBytes: model.sizeBytes,
          state: "downloading",
        });
      }),

    cancelDownload: (id) =>
      call("cancelDownload", () => {
        const download = downloads.get(id);
        if (!download || download.cancelling) return;
        if (download.timer !== null) clearTimeout(download.timer);
        const finish = () => {
          downloads.delete(id);
          emitDownload({
            modelId: id,
            receivedBytes: download.receivedBytes,
            totalBytes: download.totalBytes,
            state: "cancelled",
          });
        };
        if (downloadCancelMs <= 0) {
          finish();
          return;
        }
        // Like the real backend: the call returns at once, the download stops
        // a little later, and until then the same model cannot be started.
        download.cancelling = true;
        download.timer = setTimeout(finish, downloadCancelMs);
      }),

    deleteModel: (id) =>
      call("deleteModel", () => {
        const model = findModel(id);
        if (!model) throw new Error(`Unknown model: ${id}`);
        if (!model.installed.has(id)) {
          throw new Error(`${model.name} is not installed.`);
        }
        if (recordingModelId === id) {
          throw new Error(
            `${model.name} is in use by the current recording and cannot be deleted.`,
          );
        }
        if (
          run !== null &&
          run.source.kind === "list" &&
          run.source.modelId === id
        ) {
          throw new Error(
            `${model.name} is enhancing notes right now and cannot be deleted.`,
          );
        }
        model.installed.delete(id);
        if (settings.defaultModelId === id) {
          settings = { ...settings, defaultModelId: null };
        }
      }),

    onDownloadProgress: (cb) => {
      downloadListeners.add(cb);
      return () => {
        downloadListeners.delete(cb);
      };
    },

    getSettings: () => call("getSettings", () => ({ ...settings })),

    updateSettings: (patch) =>
      call("updateSettings", () => {
        const next = { ...settings, ...patch };
        if (patch.notesSource !== undefined && patch.notesSource !== null) {
          next.notesSource = checkNotesSource(patch.notesSource);
        }
        if (patch.approvedHosts !== undefined) {
          next.approvedHosts = [...patch.approvedHosts];
        }
        // As the backend: the store is switched to the new folder, which a
        // meeting being recorded would lose.
        if (
          patch.meetingsRoot !== undefined &&
          patch.meetingsRoot !== settings.meetingsRoot &&
          recording.status !== "idle"
        ) {
          throw new Error(
            "The meetings folder cannot be changed while a meeting is being recorded.",
          );
        }
        if (
          next.defaultModelId !== null &&
          !installed.has(next.defaultModelId)
        ) {
          throw new Error(
            `Model ${next.defaultModelId} is not installed, so it cannot be the default.`,
          );
        }
        const updatesChanged =
          next.updateChecks !== settings.updateChecks ||
          next.updateBetas !== settings.updateBetas ||
          next.skippedVersion !== settings.skippedVersion;
        settings = next;
        if (updatesChanged) emitUpdateStatus();
        return { ...settings };
      }),

    listMicrophones: () =>
      call("listMicrophones", () => microphones.map((m) => ({ ...m }))),

    getPermissions: () => call("getPermissions", () => ({ ...permissions })),

    // An undetermined permission gets the simulated prompt's answer. A denied
    // one stays denied: the real app can only send the user to System Settings.
    requestPermission: (kind) =>
      call("requestPermission", () => resolvePermission(kind)),

    enhanceMeeting: (id, replaceEdited = false) =>
      call("enhanceMeeting", () => {
        const meeting = record(id);
        const refusal = enhanceRefusal(meeting, replaceEdited);
        if (refusal !== null) throw new Error(refusal);
        const source = settings.notesSource;
        if (source === null) return;

        // A meeting still on its default title gets a suggested one.
        const title =
          meeting.titleEdited || headingTitle(meeting.notes) !== null
            ? meeting.title
            : "Check-in";
        run = {
          meetingId: id,
          target: cannedEnhancedText(title, meeting.notes),
          text: "",
          step: 0,
          elapsedSecs: 0,
          sections: meeting.transcript.length > 100 ? 3 : 1,
          failWith: nextEnhanceFailure,
          source: { ...source },
          tickTimer: setInterval(() => {
            if (run === null) return;
            run.elapsedSecs += 1;
            emitEnhance(runningState(run));
          }, tickMs),
          stepTimer: setTimeout(stepRun, enhanceStepMs),
        };
        nextEnhanceFailure = null;
        emitEnhance(runningState(run));
      }),

    approveHost: (host) =>
      call("approveHost", () => {
        if (!settings.approvedHosts.includes(host)) {
          settings = {
            ...settings,
            approvedHosts: [...settings.approvedHosts, host],
          };
        }
      }),

    cancelEnhance: () =>
      call("cancelEnhance", () => {
        const ended = endRun();
        if (ended === null) return;
        const meeting = meetings.get(ended.meetingId);
        // Any earlier enhanced notes are kept as they were.
        emitEnhance({
          meetingId: ended.meetingId,
          status: meeting === undefined ? "none" : storedStatus(meeting),
          elapsedSecs: ended.elapsedSecs,
        });
      }),

    getEnhancedNotes: (id) =>
      call("getEnhancedNotes", () => {
        const enhanced = record(id).enhanced;
        if (enhanced === null) return null;
        const notes: EnhancedNotes = {
          text: enhanced.text,
          source: enhanced.source,
          model: enhanced.model,
          ranOn: enhanced.ranOn,
          generatedAt: enhanced.generatedAt,
          edited: enhanced.edited,
        };
        return notes;
      }),

    saveEnhancedNotes: (id, text) =>
      call("saveEnhancedNotes", () => {
        const meeting = record(id);
        if (meeting.enhanced === null) {
          throw new Error("This meeting has no enhanced notes yet.");
        }
        if (run?.meetingId === id) {
          throw new Error(
            "This meeting's notes are being enhanced again. Wait for that to finish.",
          );
        }
        if (text === meeting.enhanced.text) return;
        meeting.enhanced = { ...meeting.enhanced, text, edited: true };
      }),

    onEnhanceState: (cb) => {
      enhanceListeners.add(cb);
      return () => {
        enhanceListeners.delete(cb);
      };
    },

    onEnhanceText: (cb) => {
      enhanceTextListeners.add(cb);
      return () => {
        enhanceTextListeners.delete(cb);
      };
    },

    listNotesModels: () =>
      call("listNotesModels", () =>
        MOCK_NOTES_MODEL_CATALOG.map((model): NotesModelInfo => ({
          ...model,
          installed: notesInstalled.has(model.id),
          tooLarge: notesModelTooLarge,
        })),
      ),

    chooseMeetingsFolder: () =>
      call("chooseMeetingsFolder", () => nextMeetingsFolder),

    chooseModelFile: () =>
      call("chooseModelFile", () => {
        if (nextModelFile === null) return null;
        const file = { ...nextModelFile };
        modelFiles.set(file.path, file);
        return { ...file };
      }),

    getModelFile: (path) =>
      call("getModelFile", () => {
        const file = modelFiles.get(path);
        return file === undefined ? null : { ...file };
      }),

    testNotesServer: (baseUrl) =>
      call("testNotesServer", () => {
        const problem = serverUrlProblem(baseUrl);
        if (problem !== null) throw new Error(problem);
        return { models: [...serverModels] };
      }),

    setNotesServerKey: (apiKey) =>
      call("setNotesServerKey", () => {
        serverKey = apiKey === null || apiKey === "" ? null : apiKey;
        if (settings.notesSource?.kind === "server") {
          settings = {
            ...settings,
            notesSource: {
              ...settings.notesSource,
              hasApiKey: serverKey !== null,
            },
          };
        }
      }),

    // Updates (issue 046).
    getUpdateStatus: () => call("getUpdateStatus", () => updateStatus()),
    checkForUpdates: () =>
      call("checkForUpdates", () => {
        updateChecked = true;
        emitUpdateStatus();
        return updateStatus();
      }),
    onUpdateStatus: (cb) => {
      updateStatusListeners.add(cb);
      return () => {
        updateStatusListeners.delete(cb);
      };
    },
    openUpdatePage: (version) =>
      call("openUpdatePage", () => {
        // The backend builds the page from a semantic version and nothing else.
        if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
          throw new Error("That is not a version of Mneme.");
        }
        updatePagesOpened.push(version);
      }),

    // Installing from inside the app (issue 047), with the backend's refusals.
    installUpdate: (version) =>
      call("installUpdate", () => {
        const offered = updateStatus().update;
        if (offered === null || offered.version !== version.trim()) {
          throw new Error(
            "That version is not the one on offer. Check for updates again.",
          );
        }
        if (!offered.installable) {
          throw new Error(
            "That version can't be installed from inside Mneme. Download it from its page.",
          );
        }
        if (installBlocked !== null) throw new Error(installBlocked);
        if (
          updateInstall !== null &&
          updateInstall.version === offered.version &&
          updateInstall.state !== "failed"
        ) {
          return;
        }
        downloadUpdateStep(offered.version, 0);
      }),
    restartToUpdate: () =>
      call("restartToUpdate", () => {
        if (updateInstall?.state !== "ready") {
          throw new Error("No new version has been downloaded yet.");
        }
        if (recording.status !== "idle" || recording.starting) {
          throw new Error(
            "Stop the recording first. Mneme restarts once the meeting is saved.",
          );
        }
        if (run !== null) {
          throw new Error(
            "Mneme is enhancing notes. Restart once that is done, or cancel it first.",
          );
        }
        const failure = nextUpdateInstallFailure;
        if (failure !== null) {
          nextUpdateInstallFailure = null;
          updateInstall = { ...updateInstall, state: "failed", error: failure };
          emitUpdateStatus();
          throw new Error(failure);
        }
        restartsToUpdate += 1;
      }),
  };

  const mock: MockControls = {
    reset(options = {}) {
      init(options);
      emitRecording();
    },
    setInstalledModels(ids) {
      installed = new Set(ids);
      if (
        settings.defaultModelId !== null &&
        !installed.has(settings.defaultModelId)
      ) {
        settings = { ...settings, defaultModelId: null };
      }
    },
    setPermission(kind, value) {
      permissions = { ...permissions, [kind]: value };
    },
    setMicrophones(list) {
      microphones = list.map((m) => ({ ...m }));
    },
    putMeeting(meeting) {
      const put = toRecord(meeting);
      meetings.set(put.id, put);
      if (put.collection !== null) collections.add(put.collection);
    },
    failNext(method, message = `Mock failure in ${method}`) {
      failures.set(method, message);
    },
    failNextDownload(message = "The download failed. Check your connection.") {
      nextDownloadFailure = message;
    },
    emitRecordingError(
      action,
      message = action === "start"
        ? "Mneme is not allowed to use the microphone."
        : "The recording could not be closed.",
    ) {
      for (const listener of [...recordingErrorListeners]) {
        listener({ action, message });
      }
    },
    emitOpenMeeting(meetingId = recording.meetingId ?? undefined) {
      if (meetingId === undefined) return;
      for (const listener of [...openMeetingListeners]) listener(meetingId);
    },
    async startFromOutside(loadMs = 1500) {
      const refuse = (message: string) => {
        for (const listener of [...recordingErrorListeners]) {
          listener({ action: "start", message });
        }
      };
      let modelId: string;
      try {
        modelId = beginStart();
      } catch (error) {
        refuse(error instanceof Error ? error.message : String(error));
        return;
      }
      emitRecording();
      const startedIn = resets;
      await sleep(loadMs);
      // A reset while the model loaded ends this start.
      if (startedIn !== resets) return;
      const failure = failures.get("startMeeting");
      if (failure !== undefined) {
        failures.delete("startMeeting");
        recording = { ...IDLE };
        recordingModelId = null;
        emitRecording();
        refuse(failure);
        return;
      }
      finishStart(modelId);
    },
    failNextEnhance(message = "The notes model ran out of memory.") {
      nextEnhanceFailure = message;
    },
    setNextModelFile(file) {
      nextModelFile = file === null ? null : { ...file };
    },
    setNextMeetingsFolder(path) {
      nextMeetingsFolder = path;
    },
    removeModelFile(path) {
      modelFiles.delete(path);
    },
    get notesServerKey() {
      return serverKey;
    },
    get revealedInFinder() {
      return [...revealedInFinder];
    },
    setLatestUpdate(info) {
      latestUpdate = info === null ? null : { ...info };
    },
    runUpdateCheck() {
      updateChecked = true;
      emitUpdateStatus();
    },
    get updatePagesOpened() {
      return [...updatePagesOpened];
    },
    failNextUpdateDownload(
      message = "Could not reach GitHub. Check the connection and try again.",
    ) {
      nextUpdateDownloadFailure = message;
    },
    failNextUpdateInstall(
      message = "The update could not be installed: the disk is full.",
    ) {
      nextUpdateInstallFailure = message;
    },
    get restartsToUpdate() {
      return restartsToUpdate;
    },
  };

  init(initialOptions);
  return { ...api, mock };
}

/**
 * The instance the app uses outside Tauri. Tests can drive it through
 * `mockApi.mock`; the test setup resets it after every test.
 */
export const mockApi: MockApi = createMockApi(
  typeof window === "undefined"
    ? {}
    : mockOptionsFromSearch(window.location.search),
);
