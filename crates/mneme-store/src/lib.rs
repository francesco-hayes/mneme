//! Meeting folders, transcript, notes and settings on disk (PRD 04).
//!
//! Everything here is plain files; there is no database. Each meeting is a
//! folder under a root the caller chooses:
//!
//! ```text
//! <root>/
//!   2026-10-27 0930 Standup/
//!     notes.md               frontmatter + the user's notes
//!     transcript.md          [00:01:23] Them: ...
//!     notes-timeline.jsonl   {"t":"00:04:12","text":"- ask Ana about the API"}
//!     enhanced.md            frontmatter + enhanced notes, once enhanced
//!   2026-10-27 1430 Meeting/    default title kept
//!   2026-10-27 1430 Meeting 2/  another meeting started in the same minute
//!   Acme/                       a collection: a folder of meeting folders
//!     2026-10-28 1000 Kickoff/
//! ```
//!
//! The folders are the source of truth. A meeting's identity is the `id` in
//! the frontmatter of its `notes.md`, never the folder name.
//!
//! This crate does not know about Tauri or about where the app keeps its
//! data: every path is passed in. It does not read the clock or the time zone
//! either, except in [`StartTime::now_local`].
//!
//! Nothing about a meeting is kept anywhere but in its folder. The list of
//! meetings is a scan of the root ([`Store::list_meetings`]); there is no
//! index file and no database to fall out of step with the folders.
//!
//! # Layout of the crate
//!
//! - `store`: [`Store`], the entry point: create, look up, rename and finish
//!   meetings.
//! - `list`: scanning the root: [`Store::list_meetings`] with its warnings,
//!   [`Store::load_meeting`], and finding a folder by id.
//! - `collection`: collections, the folders of meetings the app shows as
//!   folders: create, rename, move a meeting in or out, create a meeting in
//!   one.
//! - `recovery`: [`Store::recover`], which closes the meetings a crash left
//!   open.
//! - `recorder`: the `.recording` marker that says which Mac is recording
//!   a meeting, so a root synced between Macs never has another Mac's
//!   recording closed or written to ([`Store::recording_elsewhere`],
//!   [`Store::mark_interrupted`]).
//! - `meeting`: [`MeetingSummary`], [`MeetingId`], [`MeetingStatus`] and how
//!   they map to frontmatter keys.
//! - `frontmatter`: the line-preserving reader and writer for `notes.md`.
//! - `naming`: folder names and [`sanitize_title`].
//! - `time`: [`StartTime`].
//! - `safe_write`: [`safe_write`], the temp-file-and-rename helper every
//!   whole-file write goes through.
//! - `append`: what the two files that grow a line at a time share: open for
//!   append, start on a fresh line after one that was cut off.
//! - `transcript`: [`TranscriptWriter`], which appends one line per segment
//!   and sorts the file at the end, and [`Transcript`], the parser.
//! - `notes`: reading and saving the notes body ([`Store::notes`],
//!   [`Store::save_notes`]) and the note timeline
//!   ([`Store::save_notes_at`]).
//! - `enhanced`: `enhanced.md`, the enhanced notes of a meeting: write
//!   after a run ([`Store::write_enhancement`]) with the title from the
//!   suggestion, read, save an edit, and [`Store::enhanced_status`], which
//!   compares [`source_hash`] with the notes and transcript.
//! - `settings`: [`SettingsStore`], the app's `settings.json`. It is the one
//!   file here that does not live under the meetings root.

mod append;
mod collection;
mod enhanced;
mod error;
mod frontmatter;
mod list;
mod meeting;
mod meeting_file;
mod naming;
mod notes;
mod recorder;
mod recovery;
mod safe_write;
mod settings;
mod store;
mod time;
mod transcript;

pub use enhanced::{
    EnhanceSources, EnhancedNotes, EnhancedRun, EnhancedStatus, NotesSourceKind, RanOn,
    SavedEnhancement, source_hash,
};
pub use error::{Error, FrontmatterError, Result};
pub use list::{ListWarning, MeetingList, SkipReason};
pub use meeting::{
    ENHANCED_FILE, Meeting, MeetingId, MeetingStatus, MeetingSummary, NOTES_FILE, TIMELINE_FILE,
    TRANSCRIPT_FILE,
};
pub use meeting_file::{MAX_MEETING_FILE_BYTES, read_meeting_file, read_meeting_text};
pub use naming::{DEFAULT_FOLDER_TITLE, sanitize_title};
pub use notes::{SavedNotes, heading_title};
pub use recorder::{Device, MARKER_INTERVAL, QUIET_AFTER_SECS, RECORDING_MARKER, Recorder};
pub use recovery::{RecoveredMeeting, RecoveryFailure, RecoveryReport};
pub use safe_write::{is_temp_file_name, safe_write};
pub use settings::{
    DEFAULT_LANGUAGE, NotesSource, Patch, SETTINGS_FILE, Settings, SettingsPatch, SettingsStore,
    SettingsWarning,
};
pub use store::{FinishedMeeting, NewMeeting, Store};
pub use time::{ParseStartTimeError, StartTime};
pub use transcript::{
    Transcript, TranscriptLine, TranscriptStats, TranscriptWriter, count_transcript_lines,
    format_transcript_line,
};
