// The API contract between the UI and the backend, copied from prds/05-ui.md.
// Apart from `export` on each declaration, the lines below are the PRD's code
// block character for character, so this file is excluded from Prettier.
// A change to the contract is made here first and noted in the issue that needed it.
// The enhanced-notes additions are prds/07-enhanced-notes.md's block, merged in
// by issue 043, which also added `EnhancedNotes` and `getModelFile`.
// Issue 046 added the update settings, `UpdateInfo`, `UpdateStatus` and the
// four update methods at the end of `Api`.
// Issue 047 added `installable` to `UpdateInfo`, `UpdateInstall`, `install`
// and `installBlocked` to `UpdateStatus`, and `installUpdate` and
// `restartToUpdate` at the end of `Api`.
// The appearance-setting branch added `meetingsRoot` to `Settings` (the
// backend always sent it) and `chooseMeetingsFolder`.

export type MeetingStatus = 'recording' | 'complete' | 'interrupted';
export type Permission = 'granted' | 'denied' | 'undetermined';

export interface MeetingSummary { id: string; title: string; startedAt: string; durationSecs: number | null; status: MeetingStatus; collection: string | null; hasEnhanced: boolean; recordingOn?: RecordingOn | null }
export interface Meeting extends MeetingSummary { notes: string; transcriptLineCount: number; folderPath: string; enhanced: EnhanceStatus; readOnly?: boolean }
// Another Mac on a synced meetings folder is recording the meeting (issue 058). Its status then reads 'interrupted'; it is read-only here (Meeting.readOnly).
// name is empty when unknown ("another Mac"); lastSeen is RFC 3339, null when its marker could not be read; stale: quiet for five minutes, so markInterrupted may close it.
export interface RecordingOn { name: string; lastSeen: string | null; stale: boolean }
export interface TranscriptLine { t: string; speaker: 'Me' | 'Them'; text: string }
export interface ModelInfo { id: string; name: string; sizeBytes: number; note: string; englishOnly: boolean; installed: boolean }
export interface DownloadProgress { modelId: string; receivedBytes: number; totalBytes: number; state: 'downloading' | 'verifying' | 'done' | 'cancelled' | 'error'; error?: string }
export interface Settings { defaultModelId: string | null; language: string; globalShortcut: string | null; spellcheck: boolean; microphoneId: string | null; notesSource: NotesSource | null; autoEnhance: boolean; approvedHosts: string[]; updateChecks: boolean | null; updateBetas: boolean; skippedVersion: string | null; meetingsRoot: string }
export interface RecordingState { status: 'idle' | 'recording' | 'stopping'; meetingId: string | null; elapsedSecs: number; modelId: string | null; warning: string | null; starting: boolean }
export interface Permissions { microphone: Permission; systemAudio: Permission }
export interface Microphone { id: string; name: string; isDefault: boolean }
export interface RecordingError { action: 'start' | 'stop'; message: string }

export type NotesSource =
  | { kind: 'list'; modelId: string }
  | { kind: 'file'; path: string }
  | { kind: 'server'; baseUrl: string; model: string; contextTokens: number; hasApiKey: boolean };

export type EnhanceStatus = 'none' | 'running' | 'done' | 'outOfDate' | 'error';
export interface EnhanceState { meetingId: string; status: EnhanceStatus; elapsedSecs: number; section?: { index: number; count: number }; error?: string }
export interface EnhancedNotes { text: string; source: NotesSource['kind']; model: string; ranOn: string; generatedAt: string; edited: boolean }
export interface NotesModelInfo extends ModelInfo { tier: 'small' | 'standard' | 'large'; license: string; recommended: boolean; tooLarge: boolean }
export interface ModelFileInfo { path: string; name: string; sizeBytes: number; contextTokens: number; tooLarge: boolean }
export interface UpdateInfo { version: string; prerelease: boolean; publishedAt: string; skipped: boolean; installable: boolean }
export interface UpdateInstall { version: string; state: 'downloading' | 'ready' | 'failed'; receivedBytes: number; totalBytes: number | null; error: string | null }
export interface UpdateStatus { currentVersion: string; checked: boolean; automaticChecks: boolean | null; update: UpdateInfo | null; install: UpdateInstall | null; installBlocked: string | null }

export interface Api {
  listMeetings(): Promise<MeetingSummary[]>;
  getMeeting(id: string): Promise<Meeting>;
  getTranscript(id: string): Promise<TranscriptLine[]>;
  startMeeting(collection?: string | null): Promise<Meeting>;
  stopMeeting(): Promise<Meeting>;
  saveNotes(id: string, notes: string): Promise<MeetingSummary>;
  renameMeeting(id: string, title: string): Promise<MeetingSummary>;
  showInFinder(id: string): Promise<void>;
  deleteMeeting(id: string): Promise<void>;
  markInterrupted(id: string): Promise<Meeting>; // closes another Mac's recording that has been quiet for five minutes (recordingOn.stale)
  moveMeeting(id: string, collection: string | null): Promise<MeetingSummary>;
  listCollections(): Promise<string[]>;
  createCollection(name: string): Promise<string>;
  renameCollection(name: string, newName: string): Promise<string>;
  deleteCollection(name: string): Promise<void>;
  getRecordingState(): Promise<RecordingState>;
  onRecordingState(cb: (s: RecordingState) => void): () => void;
  onRecordingError(cb: (e: RecordingError) => void): () => void;
  onOpenMeeting(cb: (meetingId: string) => void): () => void;
  listModels(): Promise<ModelInfo[]>;
  downloadModel(id: string): Promise<void>;
  cancelDownload(id: string): Promise<void>;
  deleteModel(id: string): Promise<void>;
  onDownloadProgress(cb: (p: DownloadProgress) => void): () => void;
  getSettings(): Promise<Settings>;
  updateSettings(patch: Partial<Settings>): Promise<Settings>;
  listMicrophones(): Promise<Microphone[]>;
  getPermissions(): Promise<Permissions>;
  requestPermission(kind: 'microphone' | 'systemAudio'): Promise<Permission>;
  enhanceMeeting(id: string, replaceEdited?: boolean): Promise<void>; // rejects with 'needsHostApproval' for an unapproved host, 'needsReplaceConfirm' for edited enhanced notes
  approveHost(host: string): Promise<void>;
  cancelEnhance(): Promise<void>;
  getEnhancedNotes(id: string): Promise<EnhancedNotes | null>;
  saveEnhancedNotes(id: string, text: string): Promise<void>;
  onEnhanceState(cb: (s: EnhanceState) => void): () => void;
  onEnhanceText(cb: (e: { meetingId: string; text: string }) => void): () => void; // the full text so far
  listNotesModels(): Promise<NotesModelInfo[]>; // downloads reuse the existing download calls and progress event
  chooseModelFile(): Promise<ModelFileInfo | null>;
  chooseMeetingsFolder(): Promise<string | null>; // native folder picker; saves nothing, null when cancelled
  getModelFile(path: string): Promise<ModelFileInfo | null>; // null when no file is at the path
  testNotesServer(baseUrl: string, apiKey?: string): Promise<{ models: string[] }>;
  setNotesServerKey(apiKey: string | null): Promise<void>; // Keychain
  getUpdateStatus(): Promise<UpdateStatus>; // what the last check found; asks no one
  checkForUpdates(): Promise<UpdateStatus>; // asks GitHub now, whatever updateChecks says
  onUpdateStatus(cb: (s: UpdateStatus) => void): () => void; // after every check, and when updateChecks, updateBetas or skippedVersion change
  openUpdatePage(version: string): Promise<void>; // the release page, in the browser
  installUpdate(version: string): Promise<void>; // starts downloading the version on offer; progress in onUpdateStatus
  restartToUpdate(): Promise<void>; // installs the downloaded version and restarts; refused while recording or enhancing
}
