//! The app's state and everything the commands do, as plain Rust.
//!
//! Nothing here knows about Tauri. What differs between the real app and a
//! test (audio sources, the transcriber, permissions, events to the window,
//! Finder) comes in through [`Host`]; folders come in as arguments. The Tauri
//! commands in `commands.rs` are one-line wrappers around [`AppCore`].

use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::{Duration, Instant};

use mneme_audio::{MicChoice, PermissionStatus, SourceStatus};
use mneme_chat_client::{ApiKey, KeyStore};
use mneme_core::Speaker;
use mneme_pipeline::{
    AudioError, AudioSource, EndReason, Language, RecorderOptions, Session, SessionConfig,
    SessionSummary, Transcriber,
};
use mneme_store::{
    Device, MARKER_INTERVAL, MeetingId, NewMeeting, Patch, SETTINGS_FILE, Settings, SettingsPatch,
    SettingsStore, StartTime, Store,
};
use mneme_transcribe::ModelStore;

use crate::dto;
pub use crate::permissions::PermissionKind;
use crate::permissions::{self, RequestAction, StartDecision, SystemAudioSeen};

mod updates;
pub use updates::APP_VERSION;

mod enhance;
pub use enhance::{
    BundledModel, CANCELLED_BY_MEETING, ModelPlan, NEEDS_HOST_APPROVAL, NEEDS_REPLACE_CONFIRM,
    OpenedModel, ServerModel, ServerPlan,
};

/// Errors cross to the UI as one readable sentence.
pub type Result<T> = std::result::Result<T, String>;

/// Folder inside the app data folder that holds the model files.
pub const MODELS_DIR: &str = "models";
/// Folder inside the app data folder that holds Mneme's list of notes
/// models. Not the Whisper folder: opening a model store deletes the
/// `.part` files in its folder, so two stores never share one.
pub const NOTES_MODELS_DIR: &str = "notes-models";
/// Folder in the user's home that holds the meetings unless the settings say
/// otherwise. See [`default_meetings_root`].
pub const MEETINGS_DIR: &str = "Mneme";

/// Where meetings go until the user picks a folder: `Mneme` in the home
/// folder. Up to 0.8 it was `Mneme` in Documents, and nothing was saved in
/// the settings for it, so a folder there is still used.
pub fn default_meetings_root(home: &Path, documents: Option<&Path>) -> PathBuf {
    if let Some(documents) = documents {
        let old = documents.join(MEETINGS_DIR);
        match std::fs::metadata(&old) {
            Ok(found) if found.is_dir() => return old,
            Ok(_) => {}
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                ) => {}
            // It may be there but cannot be looked at. Meetings that show an
            // error are better than meetings that seem gone.
            Err(_) => return old,
        }
    }
    home.join(MEETINGS_DIR)
}

/// How often the recording state is sent while a meeting records.
pub const TICK: Duration = Duration::from_secs(1);

/// How long quitting waits for the transcriber to catch up before the audio
/// still waiting is given up. Whatever was transcribed by then is kept.
const QUIT_GRACE: Duration = Duration::from_secs(10);

/// How long one transcriber call may run before Stop gives up on it, keeps
/// what was transcribed and closes the meeting (also at quit).
///
/// A chunk holds at most 28 s of audio (`ChunkerConfig::default`). A call
/// still running after 120 s is more than four times slower than real time
/// on that chunk: a model that slow could not have kept up with the meeting
/// anyway, so the call is taken to be stuck. The limit is per call, so a
/// long backlog that the transcriber is working through is never cut short;
/// the drain progress in the recording state shows it.
#[cfg(not(test))]
const CALL_LIMIT: Duration = Duration::from_secs(120);
#[cfg(test)]
const CALL_LIMIT: Duration = Duration::from_millis(300);

const NOT_RECORDING: &str = "No meeting is being recorded.";
const ALREADY_RECORDING: &str = "A meeting is already being recorded.";
const NO_MODEL: &str = "No transcription model is installed. Download one in Settings.";
const QUITTING: &str = "Mneme is quitting.";

fn msg(error: impl Display) -> String {
    error.to_string()
}

/// A store error as the window shows it. Another Mac recording the meeting
/// is said in words, without the meeting's id; anything else as [`msg`].
fn store_msg(error: mneme_store::Error) -> String {
    match error {
        mneme_store::Error::RecordingElsewhere { name, .. } => {
            let mac = if name.is_empty() {
                "another Mac"
            } else {
                name.as_str()
            };
            format!(
                "This meeting is being recorded on {mac}. It can be changed here once that Mac stops recording."
            )
        }
        error => msg(error),
    }
}

fn log(message: impl Display) {
    eprintln!("mneme: {message}");
}

/// Everything the core needs from outside: the real app implements it with
/// Tauri, Core Audio and Whisper (`host.rs`), tests with fakes.
pub trait Host: Send + Sync + 'static {
    /// Sends a recording state to the window.
    fn recording_state(&self, state: &dto::RecordingState);
    /// Sends a download progress event to the window.
    fn download_progress(&self, progress: &dto::DownloadProgress);
    /// Loads the model file. Slow (seconds); never called on the UI thread.
    fn load_transcriber(&self, model_path: &Path) -> Result<Arc<dyn Transcriber>>;
    /// The sources of one meeting, microphone first. The microphone records
    /// the device `microphone` names, and follows it when it changes during
    /// the meeting.
    fn sources(&self, microphone: &MicChoice) -> Vec<Box<dyn AudioSource>>;
    /// The input devices connected now.
    fn microphones(&self) -> Vec<dto::Microphone>;
    fn recorder_options(&self) -> RecorderOptions {
        RecorderOptions::default()
    }
    fn microphone_permission(&self) -> PermissionStatus;
    /// May show the system prompt and block until it is answered.
    fn request_microphone_permission(&self) -> PermissionStatus;
    /// `None` means unknown, which is the normal answer on macOS.
    fn system_audio_permission(&self) -> Option<PermissionStatus>;
    /// May show the system prompt. `None` means the outcome is unknown.
    fn request_system_audio_permission(&self) -> Option<PermissionStatus>;
    /// Shows a file or folder in Finder.
    fn reveal(&self, path: &Path) -> Result<()>;
    /// Moves a file or folder to the Trash, where the user can put it back.
    fn trash(&self, path: &Path) -> Result<()>;
    /// Opens the pane of System Settings where the permission is changed.
    fn open_privacy_settings(&self, kind: PermissionKind) -> Result<()>;
    /// A start began loading its model. The window has been sent an idle
    /// state with `starting` set; the menu bar redraws.
    fn starting(&self) {}
    /// Sends an enhancement state to the window.
    fn enhance_state(&self, state: &dto::EnhanceState);
    /// Sends the text of the enhancement so far to the window.
    fn enhance_text(&self, text: &dto::EnhanceText);
    /// Where the notes server's API keys are kept: the Keychain.
    fn notes_keys(&self) -> &dyn KeyStore;
    /// Opens the notes model of one run. The one place a run's model comes
    /// from, whichever engine runs it. Called on the run's thread; may be
    /// slow (a bundled model loads here).
    fn open_notes_model(&self, plan: ModelPlan) -> Result<OpenedModel>;
    /// The models a notes server offers (`GET /v1/models`).
    fn list_server_models(&self, base_url: &str, key: Option<&ApiKey>) -> Result<Vec<String>>;
    /// Shows the native picker for a `.gguf` file and blocks until it is
    /// closed. `None` when nothing was picked.
    fn pick_model_file(&self) -> Option<PathBuf>;
    /// Shows the native picker for the folder meetings are saved in,
    /// opened at `current`, and blocks until it is closed. `None` when
    /// nothing was picked.
    fn pick_meetings_folder(&self, current: &Path) -> Option<PathBuf>;
    /// This Mac's name as the user sees it (System Settings, General,
    /// Sharing), such as `MacBook Air`. Written into the `.recording`
    /// marker of the meetings it records, so another Mac can say who is
    /// recording. Empty when it cannot be read.
    fn computer_name(&self) -> String {
        String::new()
    }
    /// Asks GitHub for Mneme's published releases (issue 046). Called only
    /// when the user turned the automatic check on or pressed Check now.
    fn fetch_releases(&self) -> Result<Vec<mneme_update_check::Release>>;
    /// Sends what the last update check found to the window.
    fn update_status(&self, status: &dto::UpdateStatus);
    /// Opens a web page in the default browser.
    fn open_web_page(&self, url: &str) -> Result<()>;
    /// The running `.app` bundle, or `None` when Mneme is not running from
    /// one (`tauri dev`). Only an app can update itself (issue 047).
    fn app_bundle(&self) -> Option<PathBuf>;
    /// Downloads `version`'s update archive (issue 047) and checks that it
    /// carries Mneme's update signature for that version, keeping it for
    /// [`install_update`](Host::install_update). Blocks for the whole
    /// download. `progress` gets the bytes so far and the total, once known.
    /// Called only after the user pressed Install.
    fn download_update(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()>;
    /// Replaces the app on disk with the downloaded `version`, checking its
    /// signature again. The running app carries on until it restarts; on
    /// failure the app on disk is left as it was.
    fn install_update(&self, version: &str) -> Result<()>;
    /// Quits as Quit Mneme does (so [`AppCore::shutdown`] runs) and opens
    /// the app again.
    fn restart(&self);
    /// The version running.
    fn app_version(&self) -> String {
        APP_VERSION.to_owned()
    }
}

/// A meeting that is being recorded or stopped.
#[derive(Clone)]
struct Live {
    meeting_id: MeetingId,
    model_id: String,
    session: Arc<Session>,
    /// The store the meeting was created in.
    store: Arc<Store>,
    /// System audio was already known to be refused when the meeting
    /// started, and the log has said so.
    mic_only: bool,
    /// What the window is told about a channel that is not being recorded.
    /// Set at the start when the meeting is mic only, and by the watcher
    /// when a source fails. The first reason stays.
    warning: Arc<Mutex<Option<String>>>,
    /// The warning the start gave, if any. The system source is still
    /// tried, so it is taken back if that source delivers audio after all.
    start_warning: Option<String>,
}

impl Live {
    fn warning(&self) -> Option<String> {
        self.warning
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn warn(&self, why: String) {
        self.warning
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get_or_insert(why);
    }

    /// Takes back the start's warning: system audio is being recorded.
    fn withdraw_start_warning(&self) {
        let mut warning = self.warning.lock().unwrap_or_else(PoisonError::into_inner);
        if self.start_warning.is_some() && *warning == self.start_warning {
            *warning = None;
        }
    }
}

/// One recording at a time: the whole state of it.
enum Recording {
    Idle,
    /// `startMeeting` is running: the model is loading. Reported as idle
    /// with `starting` set, and a second start is refused.
    Starting {
        model_id: String,
    },
    Active {
        live: Live,
        /// The loaded model. [`Warm`] holds it too, so it outlives the
        /// recording; `shutdown` frees both (issue 005).
        engine: Arc<dyn Transcriber>,
    },
    /// `stop` is running: the transcriber is catching up.
    Stopping(Live),
}

impl Recording {
    fn live(&self) -> Option<&Live> {
        match self {
            Recording::Active { live, .. } | Recording::Stopping(live) => Some(live),
            Recording::Idle | Recording::Starting { .. } => None,
        }
    }

    fn model_id(&self) -> Option<&str> {
        match self {
            Recording::Starting { model_id } => Some(model_id),
            other => other.live().map(|live| live.model_id.as_str()),
        }
    }

    fn state(&self) -> dto::RecordingState {
        let status = match self {
            Recording::Idle => return dto::RecordingState::idle(),
            Recording::Starting { model_id } => {
                return dto::RecordingState {
                    model_id: Some(model_id.clone()),
                    starting: true,
                    ..dto::RecordingState::idle()
                };
            }
            Recording::Active { .. } => "recording",
            Recording::Stopping(_) => "stopping",
        };
        let live = self.live().expect("active and stopping have a meeting");
        dto::RecordingState {
            status,
            meeting_id: Some(live.meeting_id.as_str().to_owned()),
            elapsed_secs: live.session.elapsed().as_secs(),
            model_id: Some(live.model_id.clone()),
            warning: live.warning(),
            starting: false,
        }
    }
}

/// The model kept loaded between meetings, so New meeting does not wait for
/// a load (seconds, plus about 7 s on the first load while Metal compiles
/// its shaders). One engine at most. It holds 0.1 to 1.6 GB of memory,
/// depending on the model, for as long as the app runs; that is accepted
/// for the faster start.
///
/// An engine still alive when the process exits aborts it (issue 005), so
/// only this cache and a recording ever hold one, and `shutdown` frees both.
#[derive(Default)]
struct Warm {
    /// The loaded engine and the id of its model.
    engine: Option<(String, Arc<dyn Transcriber>)>,
    /// The model a load under way is loading. One load runs at a time;
    /// anyone else who needs an engine waits for it.
    loading: Option<String>,
    /// The model of the load under way was deleted meanwhile: its engine
    /// is not kept.
    discard: bool,
}

/// The app's state: the three stores and the current recording.
pub struct AppCore {
    host: Arc<dyn Host>,
    settings: SettingsStore,
    models: ModelStore,
    /// Mneme's list of notes models, in their own folder.
    notes_models: ModelStore,
    /// This Mac, as the store marks its recordings.
    device: Device,
    /// The meetings root before the user picks one.
    default_root: PathBuf,
    /// One store per meetings root, kept for the life of the process and
    /// replaced only when the root changes. `None` while the folder cannot
    /// be opened. A leaf, except that `recording` may be held.
    store: Mutex<Option<Arc<Store>>>,
    recording: Mutex<Recording>,
    /// Signalled whenever `recording` changes.
    changed: Condvar,
    quitting: AtomicBool,
    /// What this run's recordings learned about the system audio
    /// permission, the only way to know it without private API.
    system_audio_seen: Mutex<SystemAudioSeen>,
    /// The microphone in the settings, shared with the recording's
    /// microphone source so a change in Settings reaches a meeting that is
    /// recording (within about half a second).
    microphone: MicChoice,
    /// Never locked before `recording`: the order is `recording`, `warm`.
    warm: Mutex<Warm>,
    /// Signalled whenever a load ends.
    warm_changed: Condvar,
    tick: Duration,
    /// The enhancement under way. Never locked before `recording`: the
    /// order is `recording`, `enhancing`.
    enhancing: Mutex<enhance::Enhancing>,
    /// Signalled whenever a run ends.
    enhance_changed: Condvar,
    /// What the update checks found, and when the next automatic one is
    /// due. A leaf: nothing else is locked while it is held.
    updates: Mutex<updates::Updates>,
    /// Wakes the update check thread: the setting was turned on, or quit.
    updates_changed: Condvar,
    /// Restart now is replacing the app (issue 047): no start or
    /// enhancement may begin.
    updating: AtomicBool,
    /// The core itself, for the threads it starts from `&self`.
    me: Weak<AppCore>,
}

impl AppCore {
    /// Opens the app's state at launch: settings and models in
    /// `app_data_dir`, meetings in the root the settings name, else in
    /// `default_root` (see [`default_meetings_root`]), which is then saved in
    /// the settings. Runs store recovery, so the first list already shows a
    /// meeting the last run left unfinished as interrupted.
    pub fn open(
        app_data_dir: &Path,
        default_root: &Path,
        host: Arc<dyn Host>,
    ) -> Result<Arc<Self>> {
        std::fs::create_dir_all(app_data_dir)
            .map_err(|e| format!("Could not create {}: {e}", app_data_dir.display()))?;
        let models = ModelStore::open(app_data_dir.join(MODELS_DIR)).map_err(msg)?;
        let notes_models =
            ModelStore::open_notes(app_data_dir.join(NOTES_MODELS_DIR)).map_err(msg)?;
        Self::open_with(app_data_dir, default_root, models, notes_models, host, TICK)
    }

    /// [`open`](Self::open) with given model stores (Whisper, notes) and
    /// state interval.
    pub fn open_with(
        app_data_dir: &Path,
        default_root: &Path,
        models: ModelStore,
        notes_models: ModelStore,
        host: Arc<dyn Host>,
        tick: Duration,
    ) -> Result<Arc<Self>> {
        let (settings, warnings) =
            SettingsStore::open(app_data_dir.join(SETTINGS_FILE), default_root).map_err(msg)?;
        for warning in warnings {
            log(format_args!("settings: {warning}"));
        }
        // Kept from the first launch on, so a `Mneme` folder that turns up in
        // Documents later does not take the place of the one in use.
        if !settings.names_meetings_root() {
            let keep = SettingsPatch {
                meetings_root: Patch::Set(settings.get().meetings_root),
                ..SettingsPatch::default()
            };
            if let Err(error) = settings.update(&keep) {
                log(format_args!("saving the meetings folder: {error}"));
            }
        }
        let device = this_device(&settings, host.as_ref());
        // A folder that cannot be opened (its disk is not connected) does not
        // stop the app: `store` tries again and says what is wrong.
        let store = open_store(&settings.get().meetings_root, device.clone())
            .inspect_err(|error| log(format_args!("meetings folder: {error}")))
            .ok();
        let microphone = MicChoice::new(settings.get().microphone_id);
        Ok(Arc::new_cyclic(|me| Self {
            host,
            settings,
            models,
            notes_models,
            device,
            default_root: default_root.to_owned(),
            store: Mutex::new(store),
            recording: Mutex::new(Recording::Idle),
            changed: Condvar::new(),
            quitting: AtomicBool::new(false),
            system_audio_seen: Mutex::default(),
            microphone,
            warm: Mutex::default(),
            warm_changed: Condvar::new(),
            tick,
            enhancing: Mutex::default(),
            enhance_changed: Condvar::new(),
            updates: Mutex::default(),
            updates_changed: Condvar::new(),
            updating: AtomicBool::new(false),
            me: me.clone(),
        }))
    }

    /// Refuses a start or an enhancement while Mneme quits or replaces
    /// itself with a new version.
    fn refuse_new_work(&self) -> Result<()> {
        if self.quitting.load(Ordering::SeqCst) {
            return Err(QUITTING.to_owned());
        }
        if self.updating.load(Ordering::SeqCst) {
            return Err(updates::UPDATING.to_owned());
        }
        Ok(())
    }

    /// The meetings folder's store. One that could not be opened at launch is
    /// tried again on every call, so reconnecting its disk is enough.
    fn store(&self) -> Result<Arc<Store>> {
        let mut slot = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(store) = &*slot {
            return Ok(Arc::clone(store));
        }
        let root = self.settings.get().meetings_root;
        let store = open_store(&root, self.device.clone()).map_err(|error| {
            format!(
                "The meetings folder could not be opened. Connect the disk it is on, or choose \
                 another folder in Settings. ({error})"
            )
        })?;
        *slot = Some(Arc::clone(&store));
        Ok(store)
    }

    fn recording(&self) -> MutexGuard<'_, Recording> {
        self.recording
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    fn warm(&self) -> MutexGuard<'_, Warm> {
        self.warm.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set_recording(&self, next: Recording) {
        *self.recording() = next;
        self.changed.notify_all();
        self.emit_state();
    }

    fn emit_state(&self) {
        let state = self.recording_state();
        self.host.recording_state(&state);
    }

    /// The live meeting with this id, if this run is recording or stopping it.
    fn live(&self, id: &MeetingId) -> Option<Live> {
        self.recording()
            .live()
            .filter(|live| &live.meeting_id == id)
            .cloned()
    }

    fn meeting_dto(&self, store: &Store, id: &MeetingId) -> Result<dto::Meeting> {
        let meeting = store.load_meeting(id).map_err(msg)?;
        let live = self.live(id).is_some();
        Ok(dto::Meeting::from_store(
            &meeting,
            store,
            live,
            self.enhance_status(store, id, live),
        ))
    }

    // ---- Meetings ----

    pub fn list_meetings(&self) -> Result<Vec<dto::MeetingSummary>> {
        let store = self.store()?;
        let list = store.list_meetings().map_err(msg)?;
        for warning in &list.warnings {
            log(format_args!("meetings: {warning}"));
        }
        let live_id = self.recording().live().map(|live| live.meeting_id.clone());
        Ok(list
            .meetings
            .iter()
            .map(|m| dto::MeetingSummary::from_store(m, &store, live_id.as_ref() == Some(&m.id)))
            .collect())
    }

    pub fn get_meeting(&self, id: &str) -> Result<dto::Meeting> {
        self.meeting_dto(&*self.store()?, &MeetingId::from(id))
    }

    pub fn get_transcript(&self, id: &str) -> Result<Vec<dto::TranscriptLine>> {
        let transcript = self
            .store()?
            .transcript(&MeetingId::from(id))
            .map_err(msg)?;
        Ok(transcript.lines.iter().map(Into::into).collect())
    }

    /// Saves the notes. While this meeting records (or its stop is still
    /// running) the save carries the meeting time, on the clock of the
    /// transcript's timestamps, so the note timeline is written. At any
    /// other time, and for any other meeting, it is a plain save.
    ///
    /// Returns the meeting as it is after the save: a save can give it its
    /// title from the notes' first heading (see `Store::save_notes`).
    pub fn save_notes(&self, id: &str, notes: &str) -> Result<dto::MeetingSummary> {
        let id = MeetingId::from(id);
        let live = self.live(&id);
        // A meeting being recorded has no enhanced notes yet.
        let enhanced_before = match &live {
            Some(_) => None,
            None => self.store()?.enhanced_status(&id).ok(),
        };
        let saved = match &live {
            Some(live) => {
                let at_ms = u64::try_from(live.session.elapsed().as_millis()).unwrap_or(u64::MAX);
                live.store
                    .save_notes_at(&id, notes, at_ms)
                    .map_err(store_msg)?
            }
            None => self.store()?.save_notes(&id, notes).map_err(store_msg)?,
        };
        if let Some(error) = &saved.timeline_error {
            log(format_args!("note timeline of {id}: {error}"));
        }
        if let Some(error) = &saved.rename_error {
            log(format_args!(
                "folder of {id} after a title from its notes: {error}"
            ));
        }
        self.notes_saved(&id, enhanced_before);
        Ok(dto::MeetingSummary::from_store(
            &saved.meeting,
            &*self.store()?,
            live.is_some(),
        ))
    }

    pub fn rename_meeting(&self, id: &str, title: &str) -> Result<dto::MeetingSummary> {
        let title = title.trim();
        if title.is_empty() {
            return Err("The title cannot be empty.".to_owned());
        }
        let id = MeetingId::from(id);
        let store = self.store()?;
        let summary = store.rename_meeting(&id, title).map_err(store_msg)?;
        Ok(dto::MeetingSummary::from_store(
            &summary,
            &store,
            self.live(&id).is_some(),
        ))
    }

    pub fn show_in_finder(&self, id: &str) -> Result<()> {
        let meeting = self.store()?.meeting(&MeetingId::from(id)).map_err(msg)?;
        self.host.reveal(&meeting.folder)
    }

    /// Moves a meeting's folder, with its notes and transcript, to the
    /// Trash. Refused while that meeting is being recorded or stopped: its
    /// files are still being written.
    pub fn delete_meeting(&self, id: &str) -> Result<()> {
        let id = MeetingId::from(id);
        // Held across the move so the meeting cannot start being stopped
        // (or anything else) while its folder goes. A new start never
        // touches an existing folder.
        let recording = self.recording();
        if recording.live().is_some_and(|live| live.meeting_id == id) {
            return Err(
                "This meeting is being recorded. Stop the recording before deleting it.".to_owned(),
            );
        }
        let store = self.store()?;
        let meeting = store.meeting(&id).map_err(msg)?;
        // Another Mac is still writing to its folder.
        if store.recording_elsewhere(&meeting) {
            let name = meeting.recorder.map(|r| r.name).unwrap_or_default();
            return Err(store_msg(mneme_store::Error::RecordingElsewhere {
                id,
                name,
            }));
        }
        self.host.trash(&meeting.folder)?;
        drop(recording);
        Ok(())
    }

    /// Closes a meeting that another Mac was recording and has gone quiet
    /// for five minutes, as launch recovery closes this Mac's own: its
    /// transcript is sorted, its duration set and its status set to
    /// interrupted (issue 058). Only on the user's say-so, after the window
    /// told them which Mac it was and when it was last heard from.
    ///
    /// Refused while that Mac was heard from in the last five minutes, and
    /// for a meeting this Mac is recording.
    pub fn mark_interrupted(&self, id: &str) -> Result<dto::Meeting> {
        let id = MeetingId::from(id);
        let recording = self.recording();
        if recording.live().is_some_and(|live| live.meeting_id == id) {
            return Err("This meeting is being recorded on this Mac.".to_owned());
        }
        let store = self.store()?;
        let recovered = store
            .mark_interrupted(&id, StartTime::now_local())
            .map_err(|error| match error {
                mneme_store::Error::RecordingElsewhere { name, .. } => {
                    let mac = if name.is_empty() { "the other Mac" } else { name.as_str() };
                    format!(
                        "{mac} was still recording this meeting less than five minutes ago. Try again once it has been quiet for five minutes."
                    )
                }
                mneme_store::Error::NotRecording { .. } => {
                    "This meeting is no longer being recorded.".to_owned()
                }
                error => msg(error),
            })?;
        drop(recording);
        log(format_args!(
            "marked meeting {id} interrupted ({} transcript lines)",
            recovered.transcript.lines
        ));
        if let Some(error) = &recovered.rename_error {
            log(format_args!("renaming the folder of {id}: {error}"));
        }
        self.meeting_dto(&store, &id)
    }

    /// Moves a meeting into a collection, or out to the root with `None`.
    /// Refused while it is being recorded or stopped.
    pub fn move_meeting(&self, id: &str, collection: Option<&str>) -> Result<dto::MeetingSummary> {
        let id = MeetingId::from(id);
        // Held across the move, as for a delete.
        let recording = self.recording();
        if recording.live().is_some_and(|live| live.meeting_id == id) {
            return Err(
                "This meeting is being recorded. Stop the recording before moving it.".to_owned(),
            );
        }
        let store = self.store()?;
        let summary = store.move_meeting(&id, collection).map_err(msg)?;
        drop(recording);
        Ok(dto::MeetingSummary::from_store(&summary, &store, false))
    }

    // ---- Collections (folders of meetings) ----

    pub fn list_collections(&self) -> Result<Vec<String>> {
        self.store()?.list_collections().map_err(msg)
    }

    pub fn create_collection(&self, name: &str) -> Result<String> {
        self.store()?.create_collection(name).map_err(msg)
    }

    /// Renames a collection. Refused while the live meeting is in it.
    pub fn rename_collection(&self, name: &str, new_name: &str) -> Result<String> {
        let recording = self.recording();
        self.refuse_if_live_in(&recording, name, "renaming")?;
        let renamed = self
            .store()?
            .rename_collection(name, new_name)
            .map_err(msg)?;
        drop(recording);
        Ok(renamed)
    }

    /// Moves a collection, with its meetings, to the Trash. Refused while
    /// the live meeting is in it.
    pub fn delete_collection(&self, name: &str) -> Result<()> {
        let recording = self.recording();
        self.refuse_if_live_in(&recording, name, "deleting")?;
        let folder = self.store()?.collection_folder(name).map_err(msg)?;
        self.host.trash(&folder)?;
        drop(recording);
        Ok(())
    }

    /// Fails if the meeting this run is recording or stopping is in the
    /// collection `name`. The caller holds the recording lock.
    fn refuse_if_live_in(&self, recording: &Recording, name: &str, doing: &str) -> Result<()> {
        let Some(live) = recording.live() else {
            return Ok(());
        };
        let store = self.store()?;
        let in_it = store
            .meeting(&live.meeting_id)
            .is_ok_and(|meeting| meeting.collection(store.root()) == Some(name));
        if in_it {
            return Err(format!(
                "A meeting in this folder is being recorded. Stop the recording before {doing} the folder."
            ));
        }
        Ok(())
    }

    // ---- Recording ----

    pub fn recording_state(&self) -> dto::RecordingState {
        self.recording().state()
    }

    /// A start is loading its model: the state still says idle, but a
    /// second start would be refused.
    pub fn is_starting(&self) -> bool {
        matches!(*self.recording(), Recording::Starting { .. })
    }

    /// Starts recording a new meeting and returns it. Blocks while the model
    /// loads (seconds), so call it off the UI thread.
    ///
    /// Refused while another meeting is recording, starting or stopping,
    /// when no model is installed, and when the microphone is denied.
    /// System audio that cannot be captured does not stop the meeting: the
    /// session records the microphone alone.
    pub fn start_meeting(self: &Arc<Self>) -> Result<dto::Meeting> {
        self.start_meeting_in(None)
    }

    /// [`start_meeting`](Self::start_meeting) with the new meeting created
    /// in a collection (`None`: the root). A collection that is gone fails
    /// the start before anything is recorded.
    pub fn start_meeting_in(self: &Arc<Self>, collection: Option<&str>) -> Result<dto::Meeting> {
        let (model_id, model_path) = {
            let mut recording = self.recording();
            self.refuse_new_work()?;
            if !matches!(*recording, Recording::Idle) {
                return Err(ALREADY_RECORDING.to_owned());
            }
            let model = self.pick_model()?;
            *recording = Recording::Starting {
                model_id: model.0.clone(),
            };
            // Never while recording: a start cancels an enhancement. Under
            // the recording lock, so no run can begin after this.
            self.cancel_run(enhance::CancelReason::MeetingStarted);
            model
        };
        self.changed.notify_all();
        // Still idle, so the window can disable its own start meanwhile.
        self.emit_state();
        self.host.starting();
        // The run's model is freed and its request closed before recording.
        self.cancel_run_for_start();

        match self.start_session(&model_id, &model_path, collection) {
            Ok((live, engine)) => {
                let (id, store) = (live.meeting_id.clone(), live.store.clone());
                self.set_recording(Recording::Active { live, engine });
                let core = Arc::clone(self);
                let watched = id.clone();
                if let Err(error) = thread::Builder::new()
                    .name("mneme-recording-state".to_owned())
                    .spawn(move || core.watch(&watched))
                {
                    log(format_args!("recording state thread: {error}"));
                }
                self.meeting_dto(&store, &id)
            }
            Err(error) => {
                self.set_recording(Recording::Idle);
                Err(error)
            }
        }
    }

    /// The default model if it is installed, otherwise the first installed
    /// one in catalog order.
    fn pick_model(&self) -> Result<(String, PathBuf)> {
        let default = self.settings.get().default_model_id;
        let id = default
            .filter(|id| self.models.is_installed(id))
            .or_else(|| {
                let installed = self.models.list().into_iter().find(|m| m.installed);
                installed.map(|m| m.id)
            })
            .ok_or_else(|| NO_MODEL.to_owned())?;
        let path = self.models.installed_path(&id).map_err(msg)?;
        Ok((id, path))
    }

    fn start_session(
        &self,
        model_id: &str,
        model_path: &Path,
        collection: Option<&str>,
    ) -> Result<(Live, Arc<dyn Transcriber>)> {
        let microphone = match self.host.microphone_permission() {
            PermissionStatus::NotDetermined => self.host.request_microphone_permission(),
            status => status,
        };
        let warning = match permissions::start_decision(microphone, self.system_audio_permission())
        {
            StartDecision::Record => None,
            // Logged, and said in the window for as long as the meeting runs.
            StartDecision::MicOnly(why) => {
                log(&why);
                Some(why)
            }
            StartDecision::Refuse(why) => return Err(why),
        };

        // The model first: if it cannot be loaded, no meeting folder is left
        // behind. Usually it is already warm.
        let engine = self
            .warm_engine(model_id, model_path, true)?
            .expect("a reference was asked for");

        let store = self.store()?;
        let meeting = store
            .create_meeting_in(
                NewMeeting {
                    started_at: StartTime::now_local(),
                    model: Some(model_id.to_owned()),
                    // v1 is English only, whatever the settings file says.
                    language: Some(Language::english().as_str().to_owned()),
                },
                collection,
            )
            .map_err(msg)?;

        let started = store
            .transcript_writer(&meeting.id)
            .map_err(msg)
            .and_then(|writer| {
                let mut config = SessionConfig::new(Language::english());
                config.audio_dir = Some(meeting.folder.clone());
                config.recorder = self.host.recorder_options();
                let sources = self.host.sources(&self.microphone);
                Session::start(sources, Arc::clone(&engine), writer, config).map_err(msg)
            });
        match started {
            Ok(session) => Ok((
                Live {
                    meeting_id: meeting.id,
                    model_id: model_id.to_owned(),
                    session: Arc::new(session),
                    store,
                    mic_only: warning.is_some(),
                    warning: Arc::new(Mutex::new(warning.clone())),
                    start_warning: warning,
                },
                engine,
            )),
            Err(error) => {
                // Not left as `recording`: nothing is recording it.
                if let Err(close) = store.finish_meeting(&meeting.id, 0) {
                    log(format_args!(
                        "closing {} after a failed start: {close}",
                        meeting.id
                    ));
                }
                Err(format!("The recording could not start: {error}"))
            }
        }
    }

    /// Loads the model a start would pick on a thread of its own and keeps
    /// it, so the next New meeting does not wait for it. Run after launch
    /// and whenever the pick may have changed. Waits for a recording to end
    /// first, so a load does not compete with a meeting's transcription.
    /// Does nothing when no model is installed.
    pub fn warm_up(self: &Arc<Self>) {
        let core = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("mneme-warm-up".to_owned())
            .spawn(move || {
                {
                    let mut recording = core.recording();
                    while !matches!(*recording, Recording::Idle) {
                        recording = core
                            .changed
                            .wait(recording)
                            .unwrap_or_else(PoisonError::into_inner);
                    }
                }
                let Ok((id, path)) = core.pick_model() else {
                    return;
                };
                if let Err(error) = core.warm_engine(&id, &path, false)
                    && error != QUITTING
                {
                    log(format_args!("loading {id} ahead of a meeting: {error}"));
                }
            });
        if let Err(error) = spawned {
            log(format_args!("warm-up thread: {error}"));
        }
    }

    /// The engine for this model: the warm one if it is this model, else
    /// loaded now and kept in its place. Waits for a load under way rather
    /// than loading alongside it. Never called with `recording` locked.
    ///
    /// `want`: return a reference. The warm-up does not ask for one, so its
    /// thread never holds the engine once the load is over: `shutdown` may
    /// return the moment the load ends.
    fn warm_engine(
        &self,
        model_id: &str,
        model_path: &Path,
        want: bool,
    ) -> Result<Option<Arc<dyn Transcriber>>> {
        let mut warm = self.warm();
        loop {
            if self.quitting.load(Ordering::SeqCst) {
                return Err(QUITTING.to_owned());
            }
            if let Some((id, engine)) = &warm.engine
                && id == model_id
            {
                return Ok(want.then(|| Arc::clone(engine)));
            }
            if warm.loading.is_none() {
                break;
            }
            warm = self
                .warm_changed
                .wait(warm)
                .unwrap_or_else(PoisonError::into_inner);
        }
        // Checked under the lock `delete_model` holds while it deletes.
        if !self.models.is_installed(model_id) {
            return Err(format!("Model {model_id} is not installed."));
        }
        let previous = warm.engine.take();
        warm.loading = Some(model_id.to_owned());
        drop(warm);
        // One engine at a time: the other model goes before this one loads.
        drop(previous);

        let loaded = self.host.load_transcriber(model_path);

        let mut warm = self.warm();
        let discard = std::mem::take(&mut warm.discard);
        // Settled before the load is marked over, so an engine nobody keeps
        // is already gone when `shutdown` sees the load end.
        let result = match loaded {
            Ok(engine) if self.quitting.load(Ordering::SeqCst) => {
                drop(engine);
                Err(QUITTING.to_owned())
            }
            Ok(engine) => {
                if !discard {
                    warm.engine = Some((model_id.to_owned(), Arc::clone(&engine)));
                }
                Ok(want.then_some(engine))
            }
            Err(error) => Err(error),
        };
        warm.loading = None;
        drop(warm);
        self.warm_changed.notify_all();
        result
    }

    /// Runs on its own thread for one meeting: sends the state every tick,
    /// and finishes the meeting if the session ends by itself (every source
    /// ended, or the session failed).
    fn watch(&self, meeting_id: &MeetingId) {
        // The channels already reported as lost: each is said once.
        let mut lost: Vec<Speaker> = Vec::new();
        let mut next_tick = Instant::now() + self.tick;
        // The meeting's `.recording` marker was written at its start.
        let mut next_marker = Instant::now() + MARKER_INTERVAL;
        let mut marker_failed = false;
        loop {
            let live = {
                let mut recording = self.recording();
                // Wait out the tick. Any change of state ends the watch; a
                // wake-up for no reason goes back to waiting.
                loop {
                    match &*recording {
                        Recording::Active { live, .. } if &live.meeting_id == meeting_id => {}
                        _ => return,
                    }
                    let now = Instant::now();
                    if now >= next_tick {
                        break;
                    }
                    recording = self
                        .changed
                        .wait_timeout(recording, next_tick - now)
                        .unwrap_or_else(PoisonError::into_inner)
                        .0;
                }
                next_tick = Instant::now() + self.tick;
                match &*recording {
                    Recording::Active { live, .. } => {
                        if live.mic_only && !lost.contains(&Speaker::Them) {
                            lost.push(Speaker::Them);
                        }
                        live.clone()
                    }
                    _ => return,
                }
            };
            let session = Arc::clone(&live.session);
            let status = session.status();
            self.learn_system_audio(&status.sources);
            let them_heard = status.sources.iter().any(|source| {
                source.speaker == Speaker::Them && source.frames > 0 && !source.phase.is_failure()
            });
            if them_heard {
                live.withdraw_start_warning();
            }
            for source in &status.sources {
                if source.phase.is_failure() && !lost.contains(&source.speaker) {
                    lost.push(source.speaker);
                    let why =
                        permissions::channel_lost(source.speaker, source.phase, &source.errors);
                    log(format_args!("{meeting_id}: {why}"));
                    live.warn(why);
                }
            }
            // Capture is over without a stop: nothing is being recorded any
            // more, so the state must not go on saying `recording`. `stop`
            // sends `stopping` at once and `idle` when the transcript is
            // complete.
            let over = matches!(
                status.end,
                Some(EndReason::SourcesEnded | EndReason::CaptureFailed)
            );
            // Tells another Mac on a synced meetings folder that this one is
            // still recording (issue 058). A failure is logged once; the
            // recording goes on regardless.
            if Instant::now() >= next_marker {
                next_marker = Instant::now() + MARKER_INTERVAL;
                match live
                    .store
                    .touch_recording(meeting_id, StartTime::now_local())
                {
                    Ok(()) => marker_failed = false,
                    Err(error) if !marker_failed => {
                        marker_failed = true;
                        log(format_args!("{meeting_id}: recording marker: {error}"));
                    }
                    Err(_) => {}
                }
            }
            if over || session.is_done() {
                if status.end == Some(EndReason::SourcesEnded) {
                    log(format_args!(
                        "{meeting_id}: no audio source is left, so the recording was ended"
                    ));
                }
                if let Err(error) = self.stop(Some(meeting_id), false) {
                    log(format_args!("finishing {meeting_id}: {error}"));
                }
                return;
            }
            self.emit_state();
        }
    }

    /// Stops the recording and returns the finished meeting. Blocks until
    /// the transcript is complete, so call it off the UI thread. The idle
    /// state is sent only after the store has closed the meeting.
    pub fn stop_meeting(&self) -> Result<dto::Meeting> {
        self.stop(None, false)
    }

    /// `only`: stop only if this meeting is the one recording. `hurry`: give
    /// the transcriber [`QUIT_GRACE`] and then give up the audio still
    /// waiting. Either way a transcriber call that runs past [`CALL_LIMIT`]
    /// is given up on, so this always returns.
    fn stop(&self, only: Option<&MeetingId>, hurry: bool) -> Result<dto::Meeting> {
        let (live, engine) = {
            let mut recording = self.recording();
            match &*recording {
                Recording::Active { live, .. } if only.is_none_or(|id| id == &live.meeting_id) => {}
                Recording::Stopping(_) => return Err("The meeting is already stopping.".to_owned()),
                _ => return Err(NOT_RECORDING.to_owned()),
            }
            let Recording::Active { live, engine } =
                std::mem::replace(&mut *recording, Recording::Idle)
            else {
                unreachable!("checked above under the same lock");
            };
            *recording = Recording::Stopping(live.clone());
            (live, engine)
        };
        self.changed.notify_all();
        self.emit_state();

        if hurry {
            live.session.request_stop();
            if live.session.wait_timeout(QUIT_GRACE).is_none() {
                live.session.abandon_backlog();
            }
        }
        let summary = live.session.stop_or_give_up(CALL_LIMIT);
        if report_stuck(&live.meeting_id, &summary) {
            // The engine is stuck in a call: the next meeting must not get
            // it from the warm cache. It loads a fresh one.
            self.forget_warm(&engine);
        }
        // The session's reference to the engine is gone once it has
        // returned; the warm cache usually keeps the model for the next
        // meeting. If the session gave up on a stuck transcriber call, the
        // thread stuck in it still holds the engine: it is freed if that
        // call ever returns, and if the app quits first, whisper.cpp aborts
        // the process at exit (issue 005). The meeting is closed and its
        // transcript sorted before that.
        drop(engine);
        let result = self.close_meeting(&live, &summary);
        // Idle only now: a `getMeeting` right after the idle state must see
        // the final status, duration and line count.
        self.set_recording(Recording::Idle);
        if result.is_ok() && !hurry && !self.quitting.load(Ordering::SeqCst) {
            self.auto_enhance(&live.meeting_id);
        }
        result
    }

    fn close_meeting(&self, live: &Live, summary: &SessionSummary) -> Result<dto::Meeting> {
        let id = &live.meeting_id;
        // A meeting shorter than a tick is only seen here.
        self.learn_system_audio(&summary.sources);
        report(id, summary);
        if !summary.finalized
            && let Err(error) = live.store.finalize_transcript(id)
        {
            log(format_args!("sorting the transcript of {id}: {error}"));
        }
        let finished = live
            .store
            .finish_meeting(id, summary.duration.as_secs())
            .map_err(msg)?;
        if let Some(error) = finished.rename_error {
            log(format_args!("renaming the folder of {id}: {error}"));
        }
        let meeting = live.store.load_meeting(id).map_err(msg)?;
        Ok(dto::Meeting::from_store(
            &meeting,
            &live.store,
            false,
            self.enhance_status(&live.store, id, false),
        ))
    }

    /// Drops this engine from the warm cache, if it is the one there.
    fn forget_warm(&self, engine: &Arc<dyn Transcriber>) {
        let mut warm = self.warm();
        let same = |(_, cached): &mut (String, Arc<dyn Transcriber>)| {
            std::ptr::addr_eq(Arc::as_ptr(cached), Arc::as_ptr(engine))
        };
        let forgotten = warm.engine.take_if(same);
        drop(warm);
        drop(forgotten);
    }

    /// Called when the app is about to exit: refuses new recordings and
    /// loads, waits for a start or stop that is under way, stops a running
    /// recording, waits for a model load under way, and frees the warm
    /// engine. When it returns no session and no engine is alive. Safe to
    /// call more than once.
    pub fn shutdown(&self) {
        self.quitting.store(true, Ordering::SeqCst);
        // The update check thread ends at its next look.
        self.updates_changed.notify_all();
        // No run starts once `quitting` is set; one under way is cancelled
        // and its model freed before anything else goes.
        self.cancel_run_for_quit();
        loop {
            let recording = self.recording();
            match &*recording {
                Recording::Idle => break,
                Recording::Active { .. } => {
                    drop(recording);
                    // An error here means another thread got to it first;
                    // the loop then waits for that stop to finish.
                    if let Err(error) = self.stop(None, true)
                        && error != NOT_RECORDING
                    {
                        log(format_args!("stopping at quit: {error}"));
                    }
                }
                Recording::Starting { .. } | Recording::Stopping(_) => {
                    drop(
                        self.changed
                            .wait_timeout(recording, Duration::from_millis(200))
                            .unwrap_or_else(PoisonError::into_inner),
                    );
                }
            }
        }
        // A load that ends now drops its engine, since `quitting` is set.
        let mut warm = self.warm();
        while warm.loading.is_some() {
            warm = self
                .warm_changed
                .wait(warm)
                .unwrap_or_else(PoisonError::into_inner);
        }
        let engine = warm.engine.take();
        drop(warm);
        drop(engine);
    }

    // ---- Models ----

    pub fn list_models(&self) -> Vec<dto::ModelInfo> {
        self.models.list().into_iter().map(Into::into).collect()
    }

    /// Starts a download and returns at once; progress and the outcome
    /// arrive as download progress events. An installed model may be the
    /// one a start now picks, so the pick is warmed up.
    ///
    /// A notes model id (Mneme's list) downloads into the notes folder with
    /// the same progress events, and warms nothing up.
    pub fn download_model(self: &Arc<Self>, id: &str) -> Result<()> {
        if is_notes_model(id) {
            let host = Arc::clone(&self.host);
            return self
                .notes_models
                .start_download(id, move |progress| {
                    host.download_progress(&progress.into());
                })
                .map(drop)
                .map_err(msg);
        }
        let host = Arc::clone(&self.host);
        // Weak: a download does not keep the core alive.
        let core = Arc::downgrade(self);
        self.models
            .start_download(id, move |progress| {
                let progress: dto::DownloadProgress = progress.into();
                host.download_progress(&progress);
                if progress.state == "done"
                    && let Some(core) = core.upgrade()
                {
                    core.warm_up();
                }
            })
            .map(drop)
            .map_err(msg)
    }

    pub fn cancel_download(&self, id: &str) {
        if is_notes_model(id) {
            self.notes_models.cancel_download(id);
        } else {
            self.models.cancel_download(id);
        }
    }

    /// Deletes a model file. Refused for the model the current recording
    /// uses. A warm engine of it is freed first. Deleting the default model
    /// clears the default. Then the pick is warmed up again.
    ///
    /// A notes model is refused while an enhancement uses it.
    pub fn delete_model(self: &Arc<Self>, id: &str) -> Result<()> {
        if is_notes_model(id) {
            return self.delete_notes_model(id);
        }
        let name = self.models.spec(id).map_err(msg)?.name.clone();
        let (deleted, freed) = {
            // Held across the delete so a start cannot pick the model in
            // between.
            let recording = self.recording();
            if recording.model_id() == Some(id) {
                return Err(format!(
                    "{name} is in use by the current recording and cannot be deleted."
                ));
            }
            // Also held across it, so no load of the model begins meanwhile.
            let mut warm = self.warm();
            let freed = warm.engine.take_if(|(warm_id, _)| warm_id == id).is_some();
            if warm.loading.as_deref() == Some(id) {
                warm.discard = true;
            }
            (self.models.delete(id).map_err(msg), freed)
        };
        let result = deleted.and_then(|()| {
            if self.settings.get().default_model_id.as_deref() != Some(id) {
                return Ok(());
            }
            let patch = SettingsPatch {
                default_model_id: Patch::Clear,
                ..SettingsPatch::default()
            };
            self.settings.update(&patch).map(drop).map_err(msg)
        });
        // The pick may be another model now.
        if freed || result.is_ok() {
            self.warm_up();
        }
        result
    }

    // ---- Settings ----

    pub fn get_settings(&self) -> Settings {
        self.settings.get()
    }

    /// Asks the user for a folder to save meetings in. Saves nothing: the
    /// window sends the path back with `update_settings`, which checks it
    /// and opens the meetings there.
    pub fn choose_meetings_folder(&self) -> Option<String> {
        let current = self.settings.get().meetings_root;
        self.host
            .pick_meetings_folder(&current)
            .map(|path| path.to_string_lossy().into_owned())
    }

    /// Applies a patch and returns the settings, which are on disk by then.
    /// Refuses a default model that is not installed. A new default model is
    /// warmed up in place of the old one. A new meetings root is refused
    /// during a recording and otherwise opens, and recovers, a store on it.
    pub fn update_settings(self: &Arc<Self>, patch: &SettingsPatch) -> Result<Settings> {
        let before = self.settings.get();
        let result = self.apply_settings(patch);
        if let Ok(after) = &result {
            // Also switches the microphone of a meeting that is recording.
            self.microphone.set(after.microphone_id.clone());
            if after.default_model_id != before.default_model_id {
                self.warm_up();
            }
            self.update_settings_changed(&before, after);
        }
        result
    }

    fn apply_settings(&self, patch: &SettingsPatch) -> Result<Settings> {
        // The server client's rules, before the address is saved: HTTPS off
        // this Mac and the local network, no user name or query.
        if let Patch::Set(mneme_store::NotesSource::Server { base_url, .. }) = &patch.notes_source {
            mneme_chat_client::ServerUrl::parse(base_url.trim()).map_err(msg)?;
        }
        if let Patch::Set(id) = &patch.default_model_id
            && !self.models.is_installed(id.trim())
        {
            return Err(format!(
                "Model {} is not installed, so it cannot be the default.",
                id.trim()
            ));
        }
        if matches!(patch.meetings_root, Patch::Keep) {
            return self.settings.update(patch).map_err(msg);
        }

        // Held to the end so no meeting starts in the old root meanwhile.
        let recording = self.recording();
        if !matches!(*recording, Recording::Idle) {
            return Err(
                "The meetings folder cannot be changed while a meeting is being recorded."
                    .to_owned(),
            );
        }
        // Held too, so nothing opens a second store on the new root.
        let mut slot = self.store.lock().unwrap_or_else(PoisonError::into_inner);
        let before = self.settings.get().meetings_root;
        let after = self.settings.update(patch).map_err(msg)?;
        if after.meetings_root != before {
            match open_store(&after.meetings_root, self.device.clone()) {
                Ok(store) => *slot = Some(store),
                Err(error) => {
                    let revert = SettingsPatch {
                        meetings_root: Patch::Set(before),
                        ..SettingsPatch::default()
                    };
                    if let Err(revert_error) = self.settings.update(&revert) {
                        log(format_args!(
                            "restoring the meetings folder: {revert_error}"
                        ));
                    }
                    return Err(error);
                }
            }
            // The default folder was made at launch. Picking another one,
            // as in first run, leaves no empty one behind. `remove_dir` never
            // removes a folder with anything in it.
            if before == self.default_root && !after.meetings_root.starts_with(&before) {
                let _ = std::fs::remove_dir(&before);
            }
        }
        Ok(after)
    }

    // ---- Microphones ----

    /// The input devices connected now. The chosen one (in the settings)
    /// may not be among them; a meeting then records the default.
    pub fn list_microphones(&self) -> Vec<dto::Microphone> {
        self.host.microphones()
    }

    // ---- Permissions ----

    /// The microphone is read from macOS every time, so a change made in
    /// System Settings shows at the next read.
    pub fn permissions(&self) -> dto::Permissions {
        dto::Permissions {
            microphone: permissions::status_name(self.host.microphone_permission()),
            system_audio: self.system_audio_permission(),
        }
    }

    /// macOS has no public way to read this permission, so it is
    /// `undetermined` until a recording of this run settled it: `denied`
    /// once the system source was refused access, `granted` once it
    /// delivered audio.
    fn system_audio_permission(&self) -> &'static str {
        let seen = *self
            .system_audio_seen
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        permissions::system_audio_status(self.host.system_audio_permission(), seen)
    }

    /// Remembers what the system source of a recording says about the
    /// permission. The latest recording wins: access given or taken away in
    /// System Settings shows at the next meeting.
    fn learn_system_audio(&self, sources: &[SourceStatus]) {
        let evidence = sources
            .iter()
            .filter(|source| source.speaker == Speaker::Them)
            .find_map(|s| permissions::system_audio_evidence(s.phase, &s.errors, s.frames));
        if let Some(seen) = evidence {
            *self
                .system_audio_seen
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = seen;
        }
    }

    fn permission(&self, kind: PermissionKind) -> &'static str {
        match kind {
            PermissionKind::Microphone => {
                permissions::status_name(self.host.microphone_permission())
            }
            PermissionKind::SystemAudio => self.system_audio_permission(),
        }
    }

    /// Asks for a permission and returns what [`permissions`](Self::permissions)
    /// reports afterwards. May block on a system prompt: call it off the UI
    /// thread. For a permission that is already denied, macOS shows no
    /// prompt again, so this opens its pane in System Settings instead and
    /// returns `denied`. It never fails.
    pub fn request_permission(&self, kind: PermissionKind) -> &'static str {
        match permissions::request_action(self.permission(kind)) {
            RequestAction::Nothing => {}
            RequestAction::OpenSettings => {
                if let Err(error) = self.host.open_privacy_settings(kind) {
                    log(format_args!("opening {}: {error}", kind.pane()));
                }
            }
            RequestAction::Prompt => match kind {
                PermissionKind::Microphone => {
                    self.host.request_microphone_permission();
                }
                PermissionKind::SystemAudio => {
                    // Opens a tap for a moment, which makes macOS ask. Only
                    // a yes is kept: a refusal read here can be a prompt
                    // that is still open, so it stays `undetermined` until
                    // a recording is refused.
                    if self.host.request_system_audio_permission()
                        == Some(PermissionStatus::Granted)
                    {
                        *self
                            .system_audio_seen
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner) = SystemAudioSeen::Delivering;
                    }
                }
            },
        }
        self.permission(kind)
    }
}

/// Whether `id` is a model of Mneme's list of notes models rather than a
/// Whisper model. The two catalogs never share an id.
fn is_notes_model(id: &str) -> bool {
    mneme_transcribe::find_notes_model(id).is_some()
}

/// This Mac as the store names it in the meetings it records: the device
/// id kept in the settings and the Mac's name. If the id cannot be saved,
/// this run uses one of its own: its meetings are its own until it quits,
/// and the next launch treats them as another Mac's, which the user can
/// mark interrupted.
fn this_device(settings: &SettingsStore, host: &dyn Host) -> Device {
    let id = settings.device_id().unwrap_or_else(|error| {
        log(format_args!("device id: {error}"));
        format!("unsaved-{}", std::process::id())
    });
    Device::new(id, host.computer_name())
}

/// Opens the store on a meetings root as `device` and closes whatever a
/// crashed run on this Mac left as `recording` there, before anything is
/// listed. Another Mac's recordings are left alone.
fn open_store(root: &Path, device: Device) -> Result<Arc<Store>> {
    let store = Store::open_as(root, device).map_err(msg)?;
    match store.recover() {
        Ok(report) => {
            for meeting in &report.elsewhere {
                log(format_args!(
                    "meeting {} is being recorded on another Mac, left alone",
                    meeting.id
                ));
            }
            for recovered in &report.recovered {
                log(format_args!(
                    "recovered interrupted meeting {} ({} transcript lines)",
                    recovered.meeting.id, recovered.transcript.lines
                ));
            }
            for failure in &report.failed {
                log(format_args!(
                    "could not recover meeting {}: {}",
                    failure.meeting.id, failure.error
                ));
            }
            for warning in &report.warnings {
                log(format_args!("recovery: {warning}"));
            }
        }
        Err(error) => log(format_args!("recovery of {}: {error}", root.display())),
    }
    Ok(Arc::new(store))
}

/// Logs a transcriber call that Stop gave up on, and what was lost with it.
/// Returns whether there was one.
fn report_stuck(id: &MeetingId, summary: &SessionSummary) -> bool {
    let Some(stuck) = summary
        .dropped
        .iter()
        .find(|chunk| chunk.reason == mneme_pipeline::DropReason::TranscriberStuck)
    else {
        return false;
    };
    let lost_ms: u64 = summary
        .dropped
        .iter()
        .filter(|chunk| {
            matches!(
                chunk.reason,
                mneme_pipeline::DropReason::TranscriberStuck
                    | mneme_pipeline::DropReason::DrainAbandoned
            )
        })
        .map(|chunk| chunk.duration_ms)
        .sum();
    log(format_args!(
        "{id}: a transcriber call did not return within {} s; gave up on it \
         ({} at {} ms) and on the audio still waiting: {} ms of speech not \
         transcribed. {} lines were kept.",
        CALL_LIMIT.as_secs(),
        stuck.speaker,
        stuck.start_ms,
        lost_ms,
        summary.lines
    ));
    true
}

/// Logs what went wrong in a session. The contract has no place for it.
fn report(id: &MeetingId, summary: &SessionSummary) {
    for source in summary.failed_sources() {
        let errors: Vec<String> = source.errors.iter().map(AudioError::to_string).collect();
        log(format_args!(
            "{id}: {} audio failed ({:?}): {}",
            source.speaker,
            source.phase,
            errors.join("; ")
        ));
    }
    for failure in &summary.transcription_errors {
        log(format_args!(
            "{id}: not transcribed, {} at {} ms: {}",
            failure.speaker, failure.start_ms, failure.error
        ));
    }
    for failure in &summary.sink_errors {
        log(format_args!("{id}: line not written: {}", failure.error));
    }
    if !summary.dropped.is_empty() {
        log(format_args!(
            "{id}: {} chunks of audio were dropped",
            summary.dropped.len()
        ));
    }
    if let Some(error) = &summary.finalize_error {
        log(format_args!("{id}: transcript not finalized: {error}"));
    }
}

#[cfg(test)]
mod tests;
