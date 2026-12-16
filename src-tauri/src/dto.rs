//! The frontend contract (`src/lib/api/types.ts`) as serializable types.
//!
//! The area crates' own types do not derive `serde`; they are mapped here.
//! Field names serialize in camelCase, exactly as the contract spells them.

use mneme_store as store;
use mneme_transcribe as transcribe;
use serde::Serialize;

pub const STATUS_RECORDING: &str = "recording";
pub const STATUS_INTERRUPTED: &str = "interrupted";

/// `EnhanceStatus` values.
pub const ENHANCE_NONE: &str = "none";
pub const ENHANCE_RUNNING: &str = "running";
pub const ENHANCE_DONE: &str = "done";
pub const ENHANCE_OUT_OF_DATE: &str = "outOfDate";
pub const ENHANCE_ERROR: &str = "error";

pub const GRANTED: &str = "granted";
pub const DENIED: &str = "denied";
pub const UNDETERMINED: &str = "undetermined";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MeetingSummary {
    pub id: String,
    pub title: String,
    /// RFC 3339 with the local UTC offset of the moment recording started.
    pub started_at: String,
    pub duration_secs: Option<u64>,
    pub status: &'static str,
    /// The collection (shown as a folder) the meeting is in; `None` in the
    /// root.
    pub collection: Option<String>,
    /// The meeting folder has an `enhanced.md`.
    pub has_enhanced: bool,
    /// Set while another Mac is recording the meeting (issue 058). Its
    /// `status` then reads `interrupted`, as for any recording this run of
    /// the app is not making; this says why it is not one.
    pub recording_on: Option<RecordingOn>,
}

/// Which Mac is recording a meeting, as its `.recording` marker says.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingOn {
    /// The Mac's name; empty when unknown ("another Mac").
    pub name: String,
    /// RFC 3339: when that Mac last said it was recording. `None` when its
    /// marker could not be read.
    pub last_seen: Option<String>,
    /// It has been quiet for five minutes or more, so the user may mark the
    /// meeting interrupted from here.
    pub stale: bool,
}

impl MeetingSummary {
    /// `live` says whether this run of the app is recording the meeting. A
    /// meeting that is `recording` on disk with nothing here recording it is
    /// shown as interrupted, never as live: either its recovery failed, or
    /// another Mac is recording it, which `recording_on` says. The store
    /// says whether the meeting's folder is in a collection and whether
    /// another Mac is recording it.
    pub fn from_store(summary: &store::MeetingSummary, store: &store::Store, live: bool) -> Self {
        let status = match summary.status {
            store::MeetingStatus::Recording if !live => STATUS_INTERRUPTED,
            status => status.as_str(),
        };
        let recording_on = summary
            .recorder
            .as_ref()
            .filter(|_| !live && store.recording_elsewhere(summary))
            .map(|recorder| RecordingOn {
                name: recorder.name.clone(),
                last_seen: recorder.seen.map(|seen| seen.to_rfc3339()),
                stale: recorder.is_quiet(store::StartTime::now_local()),
            });
        Self {
            id: summary.id.as_str().to_owned(),
            title: summary.title.clone(),
            started_at: summary.started_at.to_rfc3339(),
            duration_secs: summary.duration_secs,
            status,
            collection: summary.collection(store.root()).map(str::to_owned),
            has_enhanced: summary.has_enhanced,
            recording_on,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Meeting {
    #[serde(flatten)]
    pub summary: MeetingSummary,
    pub notes: String,
    pub transcript_line_count: usize,
    pub folder_path: String,
    /// An `EnhanceStatus`: `none`, `running`, `done` or `outOfDate`.
    pub enhanced: &'static str,
    /// Nothing about the meeting can be changed from here: another Mac is
    /// recording it (`recording_on`).
    pub read_only: bool,
}

impl Meeting {
    pub fn from_store(
        meeting: &store::Meeting,
        store: &store::Store,
        live: bool,
        enhanced: &'static str,
    ) -> Self {
        let summary = MeetingSummary::from_store(&meeting.summary, store, live);
        Self {
            read_only: summary.recording_on.is_some(),
            summary,
            notes: meeting.notes.clone(),
            transcript_line_count: meeting.transcript_line_count,
            folder_path: meeting.summary.folder.to_string_lossy().into_owned(),
            enhanced,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct TranscriptLine {
    /// `hh:mm:ss`, as in the transcript file.
    pub t: String,
    pub speaker: &'static str,
    pub text: String,
}

impl From<&store::TranscriptLine> for TranscriptLine {
    fn from(line: &store::TranscriptLine) -> Self {
        Self {
            t: line.timestamp(),
            speaker: line.speaker.as_str(),
            text: line.text.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelInfo {
    pub id: String,
    pub name: String,
    pub size_bytes: u64,
    pub note: String,
    pub english_only: bool,
    pub installed: bool,
}

impl From<transcribe::ModelInfo> for ModelInfo {
    fn from(model: transcribe::ModelInfo) -> Self {
        Self {
            id: model.id,
            name: model.name,
            size_bytes: model.size_bytes,
            note: model.note,
            english_only: model.english_only,
            installed: model.installed,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DownloadProgress {
    pub model_id: String,
    pub received_bytes: u64,
    pub total_bytes: u64,
    pub state: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl From<transcribe::DownloadProgress> for DownloadProgress {
    fn from(progress: transcribe::DownloadProgress) -> Self {
        Self {
            model_id: progress.model_id,
            received_bytes: progress.received_bytes,
            total_bytes: progress.total_bytes,
            state: progress.state.as_str(),
            error: progress.error,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RecordingState {
    /// `idle`, `recording` or `stopping`.
    pub status: &'static str,
    pub meeting_id: Option<String>,
    pub elapsed_secs: u64,
    /// The model the meeting is transcribed with, while recording or
    /// stopping. That model cannot be deleted.
    pub model_id: Option<String>,
    /// Why a channel is not being recorded (system audio refused, a device
    /// that failed), or `None`. Kept for the rest of the meeting.
    pub warning: Option<String>,
    /// A start is loading its model. Only with status `idle`: the meeting
    /// does not exist yet, so a second start would be refused.
    pub starting: bool,
}

impl RecordingState {
    pub const fn idle() -> Self {
        Self {
            status: "idle",
            meeting_id: None,
            elapsed_secs: 0,
            model_id: None,
            warning: None,
            starting: false,
        }
    }
}

/// An input device that can record Me.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Microphone {
    pub id: String,
    pub name: String,
    pub is_default: bool,
}

impl From<mneme_audio::InputDevice> for Microphone {
    fn from(device: mneme_audio::InputDevice) -> Self {
        Self {
            id: device.id,
            name: device.name,
            is_default: device.is_default,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Permissions {
    pub microphone: &'static str,
    pub system_audio: &'static str,
}

/// The settings as the window sees them: the saved ones, with `hasApiKey`
/// on a server source.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub default_model_id: Option<String>,
    pub language: String,
    pub global_shortcut: Option<String>,
    /// The folder meetings are saved in.
    pub meetings_root: String,
    pub spellcheck: bool,
    pub microphone_id: Option<String>,
    pub notes_source: Option<NotesSource>,
    pub auto_enhance: bool,
    pub approved_hosts: Vec<String>,
    /// `null` until the user answers whether to check for updates.
    pub update_checks: Option<bool>,
    pub update_betas: bool,
    pub skipped_version: Option<String>,
}

impl Settings {
    /// `has_api_key`: a key is saved for the server source's host.
    pub fn new(settings: store::Settings, has_api_key: bool) -> Self {
        Self {
            default_model_id: settings.default_model_id,
            language: settings.language,
            global_shortcut: settings.global_shortcut,
            meetings_root: settings.meetings_root.to_string_lossy().into_owned(),
            spellcheck: settings.spellcheck,
            microphone_id: settings.microphone_id,
            notes_source: settings.notes_source.map(|source| match source {
                store::NotesSource::List { model_id } => NotesSource::List { model_id },
                store::NotesSource::File { path } => NotesSource::File {
                    path: path.to_string_lossy().into_owned(),
                },
                store::NotesSource::Server {
                    base_url,
                    model,
                    context_tokens,
                } => NotesSource::Server {
                    base_url,
                    model,
                    context_tokens,
                    has_api_key,
                },
            }),
            auto_enhance: settings.auto_enhance,
            approved_hosts: settings.approved_hosts,
            update_checks: settings.update_checks,
            update_betas: settings.update_betas,
            skipped_version: settings.skipped_version,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum NotesSource {
    List {
        model_id: String,
    },
    File {
        path: String,
    },
    Server {
        base_url: String,
        model: String,
        context_tokens: u32,
        has_api_key: bool,
    },
}

/// A section of a long meeting: `index` counts from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Section {
    pub index: usize,
    pub count: usize,
}

/// The `enhance-state` event.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnhanceState {
    pub meeting_id: String,
    pub status: &'static str,
    pub elapsed_secs: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub section: Option<Section>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl EnhanceState {
    /// The last state of a run that ended without an error, or a status
    /// change outside a run.
    pub fn ended(id: &store::MeetingId, status: &'static str, elapsed_secs: u64) -> Self {
        Self {
            meeting_id: id.as_str().to_owned(),
            status,
            elapsed_secs,
            section: None,
            error: None,
        }
    }

    pub fn error(id: &store::MeetingId, elapsed_secs: u64, error: String) -> Self {
        Self {
            error: Some(error),
            ..Self::ended(id, ENHANCE_ERROR, elapsed_secs)
        }
    }
}

/// A newer version than the one running (issue 046).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    /// A beta: marked as a pre-release or with a pre-release part.
    pub prerelease: bool,
    /// RFC 3339, or empty when GitHub did not say.
    pub published_at: String,
    /// The user chose to skip this version (`skippedVersion`).
    pub skipped: bool,
    /// Its release can be installed from inside the app (issue 047): it has
    /// a `latest.json`. Releases before 047 are downloaded from their page.
    pub installable: bool,
}

/// Installing a new version from inside the app (issue 047).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInstall {
    pub version: String,
    /// `downloading`, `ready` (downloaded and checked: Restart now installs
    /// it) or `failed`.
    pub state: &'static str,
    pub received_bytes: u64,
    /// `None` until the size is known.
    pub total_bytes: Option<u64>,
    /// Why it failed, one sentence. Only with `failed`.
    pub error: Option<String>,
}

/// What the last check found, as `getUpdateStatus` and `checkForUpdates`
/// resolve and the `update-status` event carries.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    /// The version running.
    pub current_version: String,
    /// Whether any check succeeded since launch.
    pub checked: bool,
    /// The `updateChecks` setting: `null` until the user answers whether
    /// Mneme should check on its own.
    pub automatic_checks: Option<bool>,
    /// The newest newer version, with betas only if the settings ask for
    /// them. A skipped version is in here too, marked `skipped`.
    pub update: Option<UpdateInfo>,
    /// An install under way, ready or failed, or `None`.
    pub install: Option<UpdateInstall>,
    /// Why this copy of Mneme cannot update itself where it is (running from
    /// the disk image, for example), or `None` when it can.
    pub install_blocked: Option<String>,
}

/// The `enhance-text` event: the whole text of the current pass so far.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnhanceText {
    pub meeting_id: String,
    pub text: String,
}

/// A meeting's enhanced notes and where they were made.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EnhancedNotes {
    /// `enhanced.md` without its frontmatter.
    pub text: String,
    /// `list`, `file` or `server`.
    pub source: &'static str,
    /// The model's name to show.
    pub model: String,
    /// `this-mac` or the server's host.
    pub ran_on: String,
    /// RFC 3339, or empty when the file does not say.
    pub generated_at: String,
    pub edited: bool,
}

impl From<store::EnhancedNotes> for EnhancedNotes {
    fn from(notes: store::EnhancedNotes) -> Self {
        let ran_on = notes.ran_on.as_ref().map(|r| r.as_str().to_owned());
        // A file without `source` (edited by hand) says it by where it ran.
        let source = notes.source.unwrap_or(match notes.ran_on {
            Some(store::RanOn::Host(_)) => store::NotesSourceKind::Server,
            _ => store::NotesSourceKind::List,
        });
        Self {
            text: notes.body,
            source: source.as_str(),
            // A list model is stored by its catalog id; the window shows
            // its name.
            model: notes
                .model
                .map(|model| match transcribe::find_notes_model(&model) {
                    Some(spec) if source == store::NotesSourceKind::List => spec.name.clone(),
                    _ => model,
                })
                .unwrap_or_default(),
            ran_on: ran_on.unwrap_or_else(|| "this-mac".to_owned()),
            generated_at: notes
                .generated_at
                .map(|t| t.to_rfc3339())
                .unwrap_or_default(),
            edited: notes.edited,
        }
    }
}

/// A model of Mneme's list of notes models. Issue 038 fills the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NotesModelInfo {
    #[serde(flatten)]
    pub model: ModelInfo,
    /// `small`, `standard` or `large`.
    pub tier: &'static str,
    pub license: String,
    pub recommended: bool,
    pub too_large: bool,
}

/// A `.gguf` file's details. Issue 038 reads them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelFileInfo {
    pub path: String,
    pub name: String,
    pub size_bytes: u64,
    pub context_tokens: u64,
    pub too_large: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn types_serialize_with_the_contract_field_names() {
        let meeting = Meeting {
            summary: MeetingSummary {
                id: "m1".into(),
                title: "Weekly".into(),
                started_at: "2026-11-12T10:00:00+01:00".into(),
                duration_secs: None,
                status: STATUS_RECORDING,
                collection: Some("Acme".into()),
                has_enhanced: true,
                recording_on: Some(RecordingOn {
                    name: "MacBook Air".into(),
                    last_seen: Some("2026-11-12T10:05:00+01:00".into()),
                    stale: false,
                }),
            },
            notes: "n".into(),
            transcript_line_count: 2,
            folder_path: "/tmp/x".into(),
            enhanced: ENHANCE_OUT_OF_DATE,
            read_only: true,
        };
        assert_eq!(
            serde_json::to_value(&meeting).unwrap(),
            json!({
                "id": "m1", "title": "Weekly", "startedAt": "2026-11-12T10:00:00+01:00",
                "durationSecs": null, "status": "recording", "collection": "Acme",
                "hasEnhanced": true, "notes": "n", "transcriptLineCount": 2,
                "folderPath": "/tmp/x", "enhanced": "outOfDate",
                "recordingOn": {
                    "name": "MacBook Air", "lastSeen": "2026-11-12T10:05:00+01:00",
                    "stale": false
                },
                "readOnly": true
            })
        );
        assert_eq!(
            serde_json::to_value(RecordingState::idle()).unwrap(),
            json!({
                "status": "idle", "meetingId": null, "elapsedSecs": 0,
                "modelId": null, "warning": null, "starting": false
            })
        );
        let progress = DownloadProgress {
            model_id: "base".into(),
            received_bytes: 1,
            total_bytes: 2,
            state: "downloading",
            error: None,
        };
        assert_eq!(
            serde_json::to_value(&progress).unwrap(),
            json!({ "modelId": "base", "receivedBytes": 1, "totalBytes": 2, "state": "downloading" })
        );
        assert_eq!(
            serde_json::to_value(Permissions {
                microphone: GRANTED,
                system_audio: UNDETERMINED
            })
            .unwrap(),
            json!({ "microphone": "granted", "systemAudio": "undetermined" })
        );
    }

    #[test]
    fn enhanced_notes_types_serialize_with_the_contract_field_names() {
        let id = store::MeetingId::from("m1");
        assert_eq!(
            serde_json::to_value(EnhanceState {
                section: Some(Section { index: 2, count: 3 }),
                ..EnhanceState::ended(&id, ENHANCE_RUNNING, 4)
            })
            .unwrap(),
            json!({
                "meetingId": "m1", "status": "running", "elapsedSecs": 4,
                "section": { "index": 2, "count": 3 }
            })
        );
        assert_eq!(
            serde_json::to_value(EnhanceState::error(&id, 1, "boom".into())).unwrap(),
            json!({ "meetingId": "m1", "status": "error", "elapsedSecs": 1, "error": "boom" })
        );
        assert_eq!(
            serde_json::to_value(EnhanceText {
                meeting_id: "m1".into(),
                text: "t".into()
            })
            .unwrap(),
            json!({ "meetingId": "m1", "text": "t" })
        );
        let settings = store::Settings {
            default_model_id: None,
            language: "en".into(),
            global_shortcut: None,
            meetings_root: "/tmp/Mneme".into(),
            spellcheck: false,
            microphone_id: None,
            notes_source: Some(store::NotesSource::Server {
                base_url: "http://localhost:1234".into(),
                model: "m".into(),
                context_tokens: 8192,
            }),
            auto_enhance: true,
            approved_hosts: vec!["studio.local".into()],
            update_checks: Some(true),
            update_betas: false,
            skipped_version: None,
        };
        assert_eq!(
            serde_json::to_value(Settings::new(settings, true)).unwrap(),
            json!({
                "defaultModelId": null, "language": "en", "globalShortcut": null,
                "meetingsRoot": "/tmp/Mneme", "spellcheck": false, "microphoneId": null,
                "notesSource": {
                    "kind": "server", "baseUrl": "http://localhost:1234", "model": "m",
                    "contextTokens": 8192, "hasApiKey": true
                },
                "autoEnhance": true, "approvedHosts": ["studio.local"],
                "updateChecks": true, "updateBetas": false, "skippedVersion": null
            })
        );
        assert_eq!(
            serde_json::to_value(NotesSource::List {
                model_id: "x".into()
            })
            .unwrap(),
            json!({ "kind": "list", "modelId": "x" })
        );
    }
}
