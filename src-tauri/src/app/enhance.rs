//! Enhanced notes in the app (issue 042, PRD 07): one run at a time, on a
//! thread of its own, streamed to the window and written through the store.
//!
//! # The run rules
//!
//! - One enhancement at a time across the app.
//! - Never while a meeting records, starts or stops. Starting a meeting
//!   cancels a run and waits for it to end (its model freed, its server
//!   request closed) before recording starts.
//! - Refused with a sentence when no source is set up, when the meeting has
//!   no notes and no transcript lines, and for a server whose host the user
//!   has not approved ([`NEEDS_HOST_APPROVAL`]). Enhanced notes edited in the
//!   app are replaced only when the call says so ([`NEEDS_REPLACE_CONFIRM`]).
//! - Cancel keeps any earlier `enhanced.md` as it was: the file is written
//!   once, at the end, and only by a run that was not cancelled.
//! - Quitting cancels a run and waits for it.
//! - Auto-enhance: with the setting on and a source set up, a meeting is
//!   enhanced after Stop. A host that needs approval makes it wait for the
//!   button.
//!
//! # Where the model comes from
//!
//! The saved source is resolved to a [`ModelPlan`], and [`Host::open_notes_model`]
//! turns that into a model. That is the one seam both engines share: the
//! server adapter ([`ServerModel`]) and the bundled engine's adapter
//! ([`BundledModel`], issue 038) are both here.

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mneme_chat_client as chat;
use mneme_enhance::{ChatMessage, MeetingInput, ModelError, NotesModel, Stage};
use mneme_store::{
    EnhancedRun, EnhancedStatus, MeetingId, MeetingStatus, NotesSource, NotesSourceKind, RanOn,
    StartTime, Store, TIMELINE_FILE,
};

use super::{AppCore, Host, QUITTING, Recording, Result, log, msg};
use crate::dto;

/// What `enhanceMeeting` rejects with when the server's host needs the
/// user's yes first. The window asks, calls `approveHost` and tries again.
pub const NEEDS_HOST_APPROVAL: &str = "needsHostApproval";
/// What `enhanceMeeting` rejects with when the enhanced notes were edited in
/// the app and the call did not say to replace them.
pub const NEEDS_REPLACE_CONFIRM: &str = "needsReplaceConfirm";

pub(super) const NOT_WHILE_RECORDING: &str =
    "Mneme does not enhance notes while a meeting is being recorded.";
const ALREADY_ENHANCING_THIS: &str = "This meeting's notes are already being enhanced.";
const ALREADY_ENHANCING_OTHER: &str =
    "Another meeting's notes are being enhanced. Wait for them to finish, or cancel them.";
const NO_SOURCE: &str = "No notes model is set up. Choose one in Settings, under Notes model.";
const NOTHING_TO_ENHANCE: &str = "This meeting has no notes and no transcript to enhance.";
/// The error a run ends with when a new meeting cancelled it. The same
/// sentence as the mock's.
pub const CANCELLED_BY_MEETING: &str =
    "Cancelled because a meeting started. Enhance the notes again when it ends.";

/// How long a start waits for a cancelled run to end before it records
/// anyway. A server request closes at once; the bundled engine stops within
/// a second of the cancel.
const START_WAIT: Duration = Duration::from_secs(10);
/// How long quitting waits for a cancelled run to end.
const QUIT_WAIT: Duration = Duration::from_secs(30);
/// The least time between two `enhance-text` events. The text is the whole
/// text so far, so sending it for every token would send it many times over.
const TEXT_INTERVAL: Duration = Duration::from_millis(100);

/// What a run's model is made from: the saved notes source, checked and
/// resolved. [`Host::open_notes_model`] opens it.
#[derive(Debug)]
pub enum ModelPlan {
    /// A server the user named. Its host is this Mac or was approved before
    /// the plan was made.
    Server(ServerPlan),
    /// The bundled engine on this Mac: a model file (from Mneme's list or
    /// picked by the user) and the context size to load it with.
    Bundled { path: PathBuf, context_tokens: u32 },
}

impl ModelPlan {
    fn duplicate(&self) -> ModelPlan {
        match self {
            ModelPlan::Server(plan) => ModelPlan::Server(plan.clone()),
            ModelPlan::Bundled {
                path,
                context_tokens,
            } => ModelPlan::Bundled {
                path: path.clone(),
                context_tokens: *context_tokens,
            },
        }
    }
}

#[derive(Debug, Clone)]
pub struct ServerPlan {
    pub base_url: String,
    pub model: String,
    pub context_tokens: usize,
    /// The key saved for the server's host, bound to that host.
    pub key: Option<chat::ApiKey>,
}

/// A model opened for one run.
pub struct OpenedModel {
    pub model: Box<dyn NotesModel + Send>,
    /// Stops the model's work at once from another thread: closes a server
    /// request, for example. The run's cancel flag is always set first, so a
    /// model that checks the flag often needs none.
    pub interrupt: Option<Box<dyn Fn() + Send + Sync>>,
}

/// The server adapter: a [`NotesModel`] that sends each pass to the notes
/// server through `mneme-chat-client`.
pub struct ServerModel {
    plan: ServerPlan,
    /// The host and port, for messages.
    host: String,
    /// One per run: cancelling it closes the request under way and opens no
    /// more.
    cancel: chat::CancelToken,
}

impl ServerModel {
    pub fn open(plan: ServerPlan) -> OpenedModel {
        let cancel = chat::CancelToken::new();
        let interrupt = cancel.clone();
        let host = authority(&plan.base_url);
        OpenedModel {
            model: Box::new(ServerModel { plan, host, cancel }),
            interrupt: Some(Box::new(move || interrupt.cancel())),
        }
    }
}

impl NotesModel for ServerModel {
    fn context_tokens(&self) -> usize {
        self.plan.context_tokens
    }

    /// `max_tokens` is not sent: the server's own limits apply (issue 039
    /// left the request without options until prompt tuning needs them).
    fn generate(
        &mut self,
        messages: &[ChatMessage],
        _max_tokens: usize,
        on_text: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> std::result::Result<String, ModelError> {
        if cancel.load(Ordering::SeqCst) || self.cancel.is_cancelled() {
            return Err(ModelError::Cancelled);
        }
        let messages: Vec<chat::Message> = messages
            .iter()
            .map(|m| chat::Message::new(chat_role(m.role), m.content.clone()))
            .collect();
        let mut text = String::new();
        let outcome = chat::chat_stream(
            &self.plan.base_url,
            self.plan.key.as_ref(),
            &self.plan.model,
            &messages,
            &self.cancel,
            &mut |piece| {
                text.push_str(piece);
                on_text(piece);
            },
        );
        match outcome {
            Err(_) if cancel.load(Ordering::SeqCst) => Err(ModelError::Cancelled),
            Err(chat::ChatError::Cancelled) => Err(ModelError::Cancelled),
            Err(error) => Err(ModelError::Failed(error.to_string())),
            Ok(outcome) if outcome.finish_reason.as_deref() == Some("length") => {
                Err(ModelError::Failed(format!(
                    "{} stopped before the notes were finished: the reply reached the \
                     server's length limit. A larger context on the server may help.",
                    self.host
                )))
            }
            Ok(_) => Ok(text),
        }
    }
}

/// The bundled engine's adapter: a [`NotesModel`] over
/// [`mneme_llm::NotesEngine`]. It needs no interrupt: the engine checks the
/// cancel flag before each prompt batch and each token. Dropping it frees
/// the model.
pub struct BundledModel {
    engine: mneme_llm::NotesEngine,
}

impl BundledModel {
    /// Loads the model file: slow (seconds), and the model's memory is held
    /// until the result is dropped. A missing file is "Model file not
    /// found" with its path.
    pub fn open(path: &Path, context_tokens: u32) -> Result<OpenedModel> {
        let engine = mneme_llm::NotesEngine::load(path, &mneme_llm::LoadOptions { context_tokens })
            .map_err(|e| e.to_string())?;
        Ok(OpenedModel {
            model: Box::new(BundledModel { engine }),
            interrupt: None,
        })
    }
}

impl NotesModel for BundledModel {
    fn context_tokens(&self) -> usize {
        self.engine.context_tokens() as usize
    }

    fn generate(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: usize,
        on_text: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> std::result::Result<String, ModelError> {
        let messages: Vec<mneme_llm::ChatMessage> = messages
            .iter()
            .map(|m| mneme_llm::ChatMessage::new(llm_role(m.role), m.content.clone()))
            .collect();
        let options = mneme_llm::GenerateOptions {
            max_new_tokens: max_tokens,
            ..mneme_llm::GenerateOptions::default()
        };
        let result = self.engine.generate(
            &messages,
            &options,
            &mut |piece| {
                on_text(piece);
                ControlFlow::Continue(())
            },
            cancel,
        );
        bundled_outcome(result)
    }
}

/// What a finished or failed generation means for the run. Notes cut off by
/// a limit are a failure, never saved.
fn bundled_outcome(
    result: std::result::Result<mneme_llm::Generation, mneme_llm::LlmError>,
) -> std::result::Result<String, ModelError> {
    match result {
        Ok(generation) => match generation.stop {
            mneme_llm::StopReason::EndOfText => Ok(generation.text),
            mneme_llm::StopReason::MaxTokens => Err(ModelError::Failed(
                "the notes model stopped before the notes were finished: it reached the \
                 length allowed for them"
                    .to_owned(),
            )),
            mneme_llm::StopReason::ContextFull => Err(ModelError::Failed(
                "the notes model stopped before the notes were finished: its context is full"
                    .to_owned(),
            )),
        },
        Err(mneme_llm::LlmError::Cancelled) => Err(ModelError::Cancelled),
        Err(error) => Err(ModelError::Failed(error.to_string())),
    }
}

fn llm_role(role: mneme_enhance::Role) -> mneme_llm::Role {
    match role {
        mneme_enhance::Role::System => mneme_llm::Role::System,
        mneme_enhance::Role::User => mneme_llm::Role::User,
        mneme_enhance::Role::Assistant => mneme_llm::Role::Assistant,
    }
}

fn chat_role(role: mneme_enhance::Role) -> chat::Role {
    match role {
        mneme_enhance::Role::System => chat::Role::System,
        mneme_enhance::Role::User => chat::Role::User,
        mneme_enhance::Role::Assistant => chat::Role::Assistant,
    }
}

/// The host and port of a base URL that [`chat::ServerUrl::parse`]
/// accepted, lowercase: `localhost:1234`, `api.example.com`. The window
/// names hosts the same way (`URL.host`).
pub fn authority(base_url: &str) -> String {
    let rest = base_url
        .trim()
        .split_once("://")
        .map_or(base_url, |(_, rest)| rest);
    rest.split('/').next().unwrap_or(rest).to_ascii_lowercase()
}

/// Why a run was cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CancelReason {
    /// Cancel was pressed: the meeting goes back to how it was.
    User,
    /// A meeting started: the run ends with [`CANCELLED_BY_MEETING`].
    MeetingStarted,
    /// The app is quitting.
    Quit,
}

/// The enhancement under way.
pub(super) struct Run {
    /// Tells this run from a later one of the same meeting.
    serial: u64,
    meeting_id: MeetingId,
    started: Instant,
    cancel: Arc<AtomicBool>,
    why: Option<CancelReason>,
    interrupt: Option<Arc<dyn Fn() + Send + Sync>>,
    /// The section of a long meeting being written: index (from 1), count.
    section: Option<(usize, usize)>,
    /// The model of Mneme's list the run uses, which cannot be deleted
    /// meanwhile.
    pub(super) notes_model_id: Option<String>,
}

impl Run {
    fn state(&self) -> dto::EnhanceState {
        dto::EnhanceState {
            meeting_id: self.meeting_id.as_str().to_owned(),
            status: dto::ENHANCE_RUNNING,
            elapsed_secs: self.started.elapsed().as_secs(),
            section: self
                .section
                .map(|(index, count)| dto::Section { index, count }),
            error: None,
        }
    }

    fn cancel(&mut self, why: CancelReason) {
        self.why.get_or_insert(why);
        self.cancel.store(true, Ordering::SeqCst);
        if let Some(interrupt) = &self.interrupt {
            interrupt();
        }
    }
}

/// The run's state that lives in [`AppCore`].
#[derive(Default)]
pub(super) struct Enhancing {
    pub(super) run: Option<Run>,
    next_serial: u64,
}

/// Everything a run needs, gathered before its thread starts.
struct Job {
    serial: u64,
    meeting_id: MeetingId,
    store: Arc<Store>,
    plan: ModelPlan,
    input: MeetingInput,
    source_hash: String,
    replace_edited: bool,
    source: NotesSourceKind,
    model_name: String,
    ran_on: RanOn,
    cancel: Arc<AtomicBool>,
}

impl AppCore {
    pub(super) fn enhancing(&self) -> MutexGuard<'_, Enhancing> {
        self.enhancing
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// The meeting being enhanced, if any.
    pub fn enhancing_meeting(&self) -> Option<String> {
        self.enhancing()
            .run
            .as_ref()
            .map(|run| run.meeting_id.as_str().to_owned())
    }

    /// Starts enhancing a meeting's notes and returns once the run has
    /// started. The run reports through [`Host::enhance_state`] and
    /// [`Host::enhance_text`]. Refusals are a sentence, or one of the codes
    /// [`NEEDS_HOST_APPROVAL`] and [`NEEDS_REPLACE_CONFIRM`].
    pub fn enhance_meeting(&self, id: &str, replace_edited: bool) -> Result<()> {
        self.begin_enhance(&MeetingId::from(id), replace_edited)
    }

    fn begin_enhance(&self, id: &MeetingId, replace_edited: bool) -> Result<()> {
        if self.quitting.load(Ordering::SeqCst) {
            return Err(QUITTING.to_owned());
        }
        if !matches!(*self.recording(), Recording::Idle) {
            return Err(NOT_WHILE_RECORDING.to_owned());
        }
        refuse_if_running(&self.enhancing(), id)?;

        let settings = self.settings.get();
        let source = settings.notes_source.ok_or_else(|| NO_SOURCE.to_owned())?;
        let store = self.store();
        let meeting = store.meeting(id).map_err(msg)?;
        if meeting.status == MeetingStatus::Recording {
            return Err(NOT_WHILE_RECORDING.to_owned());
        }

        let resolved = self.resolve_source(source, &settings.approved_hosts)?;

        let sources = store.enhancement_sources(id).map_err(msg)?;
        let has_lines = sources
            .transcript
            .lines
            .iter()
            .any(|line| line.text.trim() != mneme_enhance::NOT_TRANSCRIBED);
        if sources.notes.trim().is_empty() && !has_lines {
            return Err(NOTHING_TO_ENHANCE.to_owned());
        }
        if !replace_edited {
            match store.enhanced_notes(id) {
                Ok(Some(notes)) if notes.edited => {
                    return Err(NEEDS_REPLACE_CONFIRM.to_owned());
                }
                // The store does not replace a file it cannot read either.
                Err(_) => return Err(NEEDS_REPLACE_CONFIRM.to_owned()),
                Ok(_) => {}
            }
        }
        let started_at = meeting.started_at.to_rfc3339();
        let timeline = read_timeline(&meeting.folder);
        let input = MeetingInput {
            title: meeting.title.clone(),
            date: prompt_date(&started_at),
            notes: sources.notes,
            transcript: sources
                .transcript
                .lines
                .iter()
                .map(|line| {
                    mneme_enhance::TranscriptLine::new(
                        line.timestamp_ms,
                        line.speaker,
                        line.text.clone(),
                    )
                })
                .collect(),
            timeline: mneme_enhance::parse_timeline(&timeline),
            // The folder's name (never its path) goes to the model as
            // context for who the other side is (PRD 07, issue 044).
            folder: meeting.collection(store.root()).map(str::to_owned),
        };

        // Registered under the recording lock, so a start either comes
        // before (and this is refused) or after (and cancels it).
        let recording = self.recording();
        if self.quitting.load(Ordering::SeqCst) {
            return Err(QUITTING.to_owned());
        }
        if !matches!(*recording, Recording::Idle) {
            return Err(NOT_WHILE_RECORDING.to_owned());
        }
        let mut enhancing = self.enhancing();
        refuse_if_running(&enhancing, id)?;
        let cancel = Arc::new(AtomicBool::new(false));
        enhancing.next_serial += 1;
        let serial = enhancing.next_serial;
        let run = Run {
            serial,
            meeting_id: id.clone(),
            started: Instant::now(),
            cancel: Arc::clone(&cancel),
            why: None,
            interrupt: None,
            section: None,
            notes_model_id: resolved.notes_model_id,
        };
        // `running` at once, before the call returns.
        self.host.enhance_state(&run.state());
        enhancing.run = Some(run);
        drop(enhancing);
        drop(recording);

        let job = Job {
            serial,
            meeting_id: id.clone(),
            store,
            plan: resolved.plan,
            input,
            source_hash: sources.source_hash,
            replace_edited,
            source: resolved.source,
            model_name: resolved.model_name,
            ran_on: resolved.ran_on,
            cancel,
        };
        let Some(core) = self.me.upgrade() else {
            self.end_run(serial, None);
            return Err(QUITTING.to_owned());
        };
        let ticker = Arc::clone(&core);
        let ticked = id.clone();
        let spawned = thread::Builder::new()
            .name("mneme-enhance".to_owned())
            .spawn(move || core.run(job));
        if let Err(error) = spawned {
            self.end_run(
                serial,
                Some(dto::EnhanceState::error(
                    id,
                    0,
                    format!("The enhancement could not start: {error}"),
                )),
            );
            return Err(format!("The enhancement could not start: {error}"));
        }
        if let Err(error) = thread::Builder::new()
            .name("mneme-enhance-state".to_owned())
            .spawn(move || ticker.tick_run(&ticked, serial))
        {
            log(format_args!("enhancement state thread: {error}"));
        }
        Ok(())
    }

    /// The saved source as a plan, and what `enhanced.md` will say about it.
    /// Refuses a list model that is not downloaded, a model file that is
    /// gone, and a server whose host needs the user's yes, before anything
    /// is read or sent.
    fn resolve_source(&self, source: NotesSource, approved_hosts: &[String]) -> Result<Resolved> {
        match source {
            NotesSource::List { model_id } => {
                let spec = mneme_transcribe::find_notes_model(&model_id)
                    .ok_or_else(|| format!("Unknown notes model: {model_id}"))?;
                if !self.notes_models.is_installed(&model_id) {
                    return Err(format!(
                        "{} is not downloaded. Download it in Settings, under Notes model.",
                        spec.name
                    ));
                }
                let path = self.notes_models.installed_path(&model_id).map_err(msg)?;
                Ok(Resolved {
                    plan: ModelPlan::Bundled {
                        path,
                        context_tokens: spec.context_tokens,
                    },
                    source: NotesSourceKind::List,
                    model_name: model_id.clone(),
                    ran_on: RanOn::ThisMac,
                    notes_model_id: Some(model_id),
                })
            }
            NotesSource::File { path } => {
                let info = match mneme_llm::inspect_gguf(&path) {
                    Ok(info) => info,
                    Err(mneme_llm::GgufError::NotFound { path }) => {
                        return Err(format!("Model file not found: {}", path.display()));
                    }
                    Err(error) => return Err(error.to_string()),
                };
                Ok(Resolved {
                    plan: ModelPlan::Bundled {
                        path: path.clone(),
                        context_tokens: file_context_tokens(info.context_tokens),
                    },
                    source: NotesSourceKind::File,
                    model_name: file_name(&path),
                    ran_on: RanOn::ThisMac,
                    notes_model_id: None,
                })
            }
            NotesSource::Server {
                base_url,
                model,
                context_tokens,
            } => {
                chat::ServerUrl::parse(&base_url).map_err(msg)?;
                // Before anything is read or sent: an unapproved host gets
                // nothing, not even a look at its key.
                if chat::needs_approval(&base_url, approved_hosts) {
                    return Err(NEEDS_HOST_APPROVAL.to_owned());
                }
                let key = chat::load_key(self.host.notes_keys(), &base_url).map_err(msg)?;
                Ok(Resolved {
                    ran_on: RanOn::Host(authority(&base_url)),
                    plan: ModelPlan::Server(ServerPlan {
                        base_url,
                        model: model.clone(),
                        context_tokens: usize::try_from(context_tokens).unwrap_or(usize::MAX),
                        key,
                    }),
                    source: NotesSourceKind::Server,
                    model_name: model,
                    notes_model_id: None,
                })
            }
        }
    }

    /// The run's thread: opens the model, enhances, writes the result.
    fn run(&self, job: Job) {
        let id = job.meeting_id.clone();
        let started = Instant::now();
        let outcome = self.generate(&job);
        let elapsed = started.elapsed().as_secs();

        let why = self.enhancing().run.as_ref().and_then(|run| run.why);
        let cancelled = job.cancel.load(Ordering::SeqCst);
        let final_state = match outcome {
            // Written only by a run that was not cancelled, so a cancel
            // keeps the earlier `enhanced.md` as it was.
            Ok(enhanced) if !cancelled => {
                let run = EnhancedRun {
                    generated_at: StartTime::now_local(),
                    source: job.source,
                    model: job.model_name.clone(),
                    ran_on: job.ran_on.clone(),
                    prompt_version: enhanced.prompt_version,
                    source_hash: job.source_hash.clone(),
                    body: enhanced.markdown,
                    suggested_title: enhanced.title,
                    replace_edited: job.replace_edited,
                };
                match job.store.write_enhancement(&id, &run) {
                    Ok(saved) => {
                        if let Some(error) = saved.title_error {
                            log(format_args!(
                                "title of {id} from its enhanced notes: {error}"
                            ));
                        }
                        if enhanced.bleed_dropped > 0 {
                            log(format_args!(
                                "{id}: {} transcript lines dropped as speaker bleed",
                                enhanced.bleed_dropped
                            ));
                        }
                        dto::EnhanceState::ended(&id, dto::ENHANCE_DONE, elapsed)
                    }
                    Err(mneme_store::Error::EnhancedEdited { .. }) => dto::EnhanceState::error(
                        &id,
                        elapsed,
                        "The enhanced notes were edited while they were being made, so they \
                         were kept. Enhance again to replace them."
                            .to_owned(),
                    ),
                    Err(error) => dto::EnhanceState::error(
                        &id,
                        elapsed,
                        format!("The enhanced notes could not be saved: {error}"),
                    ),
                }
            }
            Ok(_) | Err(Failure::Cancelled) => match why {
                Some(CancelReason::MeetingStarted) => {
                    dto::EnhanceState::error(&id, elapsed, CANCELLED_BY_MEETING.to_owned())
                }
                // Cancel pressed, or quitting: as the meeting was.
                _ => dto::EnhanceState::ended(&id, self.stored_status(&job.store, &id), elapsed),
            },
            Err(Failure::Error(reason)) => dto::EnhanceState::error(&id, elapsed, reason),
        };
        self.end_run(job.serial, Some(final_state));
    }

    /// Opens the model and runs the enhancement. The model is freed before
    /// this returns.
    fn generate(&self, job: &Job) -> std::result::Result<mneme_enhance::Enhanced, Failure> {
        let plan = job.plan.duplicate();
        let opened = self.host.open_notes_model(plan).map_err(Failure::Error)?;
        let OpenedModel {
            mut model,
            interrupt,
        } = opened;
        if let Some(interrupt) = interrupt {
            let interrupt: Arc<dyn Fn() + Send + Sync> = Arc::from(interrupt);
            let mut enhancing = self.enhancing();
            if let Some(run) = enhancing.run.as_mut().filter(|r| r.serial == job.serial) {
                run.interrupt = Some(Arc::clone(&interrupt));
            }
            // A cancel that came while the model opened.
            if job.cancel.load(Ordering::SeqCst) {
                interrupt();
            }
        }

        let mut text = TextSender::new(self.host.as_ref(), &job.meeting_id);
        let result = mneme_enhance::enhance(
            &job.input,
            model.as_mut(),
            |stage| self.set_section(job.serial, stage),
            |so_far| text.send(so_far, false),
            &job.cancel,
        );
        text.flush();
        // Freed here, before the run is over: a start waiting for the run
        // records with the model gone.
        drop(model);
        match result {
            Ok(enhanced) => Ok(enhanced),
            Err(mneme_enhance::EnhanceError::Cancelled) => Err(Failure::Cancelled),
            Err(error) if job.cancel.load(Ordering::SeqCst) => {
                log(format_args!("{}: after cancel: {error}", job.meeting_id));
                Err(Failure::Cancelled)
            }
            Err(error) => Err(Failure::Error(sentence(&error.to_string()))),
        }
    }

    fn set_section(&self, serial: u64, stage: Stage) {
        let section = match stage {
            Stage::Whole => None,
            Stage::Part { index, count } => Some((index, count)),
            Stage::Merge { count } => Some((count, count)),
        };
        let mut enhancing = self.enhancing();
        if let Some(run) = enhancing.run.as_mut().filter(|r| r.serial == serial)
            && run.section != section
        {
            run.section = section;
            self.host.enhance_state(&run.state());
        }
    }

    /// Sends `running` about once a tick until the run ends.
    fn tick_run(&self, id: &MeetingId, serial: u64) {
        let mut next = Instant::now() + self.tick;
        let mut enhancing = self.enhancing();
        loop {
            let Some(run) = enhancing.run.as_ref().filter(|r| r.serial == serial) else {
                return;
            };
            debug_assert_eq!(&run.meeting_id, id);
            let now = Instant::now();
            if now >= next {
                self.host.enhance_state(&run.state());
                next = now + self.tick;
                continue;
            }
            enhancing = self
                .enhance_changed
                .wait_timeout(enhancing, next - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Ends run `serial`: sends its last state, then lets the next run, a
    /// waiting start or quit go on.
    fn end_run(&self, serial: u64, last: Option<dto::EnhanceState>) {
        let mut enhancing = self.enhancing();
        if enhancing.run.as_ref().is_some_and(|r| r.serial == serial) {
            enhancing.run = None;
            if let Some(state) = &last {
                self.host.enhance_state(state);
            }
        }
        drop(enhancing);
        self.enhance_changed.notify_all();
    }

    /// The meeting's enhanced status on disk, for the window.
    fn stored_status(&self, store: &Store, id: &MeetingId) -> &'static str {
        match store.enhanced_status(id) {
            Ok(EnhancedStatus::None) => dto::ENHANCE_NONE,
            Ok(EnhancedStatus::Done) => dto::ENHANCE_DONE,
            Ok(EnhancedStatus::OutOfDate) => dto::ENHANCE_OUT_OF_DATE,
            Err(error) => {
                // Enhancing again asks before replacing a file it cannot
                // read, so out of date is the honest offer.
                log(format_args!("enhanced notes of {id}: {error}"));
                dto::ENHANCE_OUT_OF_DATE
            }
        }
    }

    /// `Meeting.enhanced`: running for the meeting being enhanced, none for
    /// one being recorded, otherwise what is on disk.
    pub(super) fn enhance_status(&self, store: &Store, id: &MeetingId, live: bool) -> &'static str {
        if live {
            return dto::ENHANCE_NONE;
        }
        if self
            .enhancing()
            .run
            .as_ref()
            .is_some_and(|run| &run.meeting_id == id)
        {
            return dto::ENHANCE_RUNNING;
        }
        self.stored_status(store, id)
    }

    /// Cancels the run, if any. Returns at once; the run ends with its last
    /// state shortly after.
    pub fn cancel_enhance(&self) {
        self.cancel_run(CancelReason::User);
    }

    pub(super) fn cancel_run(&self, why: CancelReason) {
        if let Some(run) = self.enhancing().run.as_mut() {
            run.cancel(why);
        }
    }

    /// Waits until no run is under way, for at most `limit`.
    pub(super) fn wait_for_no_run(&self, limit: Duration, doing: &str) {
        let deadline = Instant::now() + limit;
        let mut enhancing = self.enhancing();
        while enhancing.run.is_some() {
            let now = Instant::now();
            if now >= deadline {
                log(format_args!(
                    "the enhancement did not end within {} s; {doing} anyway",
                    limit.as_secs()
                ));
                return;
            }
            enhancing = self
                .enhance_changed
                .wait_timeout(enhancing, deadline - now)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// A start cancels a run and waits for it, so recording starts with its
    /// model freed and its request closed.
    pub(super) fn cancel_run_for_start(&self) {
        self.wait_for_no_run(START_WAIT, "recording");
    }

    pub(super) fn cancel_run_for_quit(&self) {
        self.cancel_run(CancelReason::Quit);
        self.wait_for_no_run(QUIT_WAIT, "quitting");
    }

    /// After Stop: enhances the meeting when the setting is on and a source
    /// is set up. Anything that would refuse the button refuses this too,
    /// and the meeting waits for the button; that includes a host that needs
    /// the user's yes.
    pub(super) fn auto_enhance(&self, id: &MeetingId) {
        let settings = self.settings.get();
        if !settings.auto_enhance || settings.notes_source.is_none() {
            return;
        }
        match self.begin_enhance(id, false) {
            Ok(()) => log(format_args!("{id}: enhancing after Stop")),
            Err(error) if error == NEEDS_HOST_APPROVAL => log(format_args!(
                "{id}: not enhanced after Stop: the server's host is not approved yet"
            )),
            Err(error) => log(format_args!("{id}: not enhanced after Stop: {error}")),
        }
    }

    /// Sends `outOfDate` when a notes save made a meeting's enhanced notes
    /// out of date, so an open view can say so.
    pub(super) fn notes_saved(&self, id: &MeetingId, before: Option<EnhancedStatus>) {
        if before != Some(EnhancedStatus::Done) {
            return;
        }
        let store = self.store();
        if store.enhanced_status(id).ok() != Some(EnhancedStatus::OutOfDate) {
            return;
        }
        let enhancing = self.enhancing();
        if enhancing
            .run
            .as_ref()
            .is_some_and(|run| &run.meeting_id == id)
        {
            return;
        }
        self.host
            .enhance_state(&dto::EnhanceState::ended(id, dto::ENHANCE_OUT_OF_DATE, 0));
    }

    // ---- The rest of the contract ----

    /// The meeting's enhanced notes and where they were made, or `None`.
    pub fn get_enhanced_notes(&self, id: &str) -> Result<Option<dto::EnhancedNotes>> {
        let notes = self
            .store()
            .enhanced_notes(&MeetingId::from(id))
            .map_err(msg)?;
        Ok(notes.map(dto::EnhancedNotes::from))
    }

    /// Saves an edit made in the app; the notes are marked edited.
    pub fn save_enhanced_notes(&self, id: &str, text: &str) -> Result<()> {
        self.store()
            .save_enhanced_edit(&MeetingId::from(id), text)
            .map_err(msg)
    }

    /// Remembers that the user agreed to send meetings to `host`. The window
    /// names hosts with their port (`studio.local:1234`); approval is by host
    /// name, as the server client checks it.
    pub fn approve_host(&self, host: &str) -> Result<()> {
        let host = host.trim();
        let name = chat::ServerUrl::parse(&format!("https://{host}"))
            .map(|url| url.host().to_owned())
            .unwrap_or_else(|_| host.to_owned());
        self.settings.approve_host(&name).map(drop).map_err(msg)
    }

    /// The models a server offers, for Settings' Test button. Sends no
    /// meeting, so it needs no approval; it connects only because the user
    /// pressed Test. `api_key` is the key typed in Settings, if any;
    /// otherwise the key saved for that host is used.
    pub fn test_notes_server(&self, base_url: &str, api_key: Option<&str>) -> Result<Vec<String>> {
        let base_url = base_url.trim();
        let url = chat::ServerUrl::parse(base_url).map_err(msg)?;
        let key = match api_key.map(str::trim).filter(|key| !key.is_empty()) {
            Some(secret) => Some(chat::ApiKey::new(&url, secret).map_err(msg)?),
            None => chat::load_key(self.host.notes_keys(), base_url).map_err(msg)?,
        };
        self.host.list_server_models(base_url, key.as_ref())
    }

    /// Stores the key for the saved server's host in the Keychain, or
    /// removes it with `None` or a blank key.
    pub fn set_notes_server_key(&self, api_key: Option<&str>) -> Result<()> {
        let Some(NotesSource::Server { base_url, .. }) = self.settings.get().notes_source else {
            return Err("Save a notes server before its API key.".to_owned());
        };
        chat::save_key(self.host.notes_keys(), &base_url, api_key.unwrap_or("")).map_err(msg)
    }

    /// Mneme's list of notes models, with what is downloaded. Every model
    /// is recommended while the list has one per tier; `tooLarge` compares
    /// its measured memory with this Mac's.
    pub fn list_notes_models(&self) -> Vec<dto::NotesModelInfo> {
        let installed = self.notes_models.list();
        mneme_transcribe::notes_catalog()
            .iter()
            .map(|spec| dto::NotesModelInfo {
                model: dto::ModelInfo {
                    id: spec.id.clone(),
                    name: spec.name.clone(),
                    size_bytes: spec.size_bytes,
                    note: spec.note.clone(),
                    english_only: false,
                    installed: installed.iter().any(|m| m.id == spec.id && m.installed),
                },
                tier: spec.tier.as_str(),
                license: spec.license.clone(),
                recommended: true,
                too_large: mneme_llm::too_large_for_this_mac(spec.memory_bytes),
            })
            .collect()
    }

    /// Deletes a downloaded model of Mneme's list. Refused while a run uses
    /// it. Held under the run's lock, so no run of it starts meanwhile.
    pub(super) fn delete_notes_model(&self, id: &str) -> Result<()> {
        let enhancing = self.enhancing();
        if enhancing
            .run
            .as_ref()
            .is_some_and(|run| run.notes_model_id.as_deref() == Some(id))
        {
            return Err(
                "This notes model is enhancing a meeting. Cancel that first, then delete it."
                    .to_owned(),
            );
        }
        let deleted = self.notes_models.delete(id).map_err(msg);
        drop(enhancing);
        deleted
    }

    /// Shows the native file picker for a `.gguf` file, then checks the file.
    /// `None` when the user cancels. Only picks: the window saves the source.
    pub fn choose_model_file(&self) -> Result<Option<dto::ModelFileInfo>> {
        match self.host.pick_model_file() {
            Some(path) => model_file_info(&path).map(Some),
            None => Ok(None),
        }
    }

    /// A saved model file's details again, or `None` when no file is at the
    /// path ("Model file not found").
    pub fn get_model_file(&self, path: &str) -> Result<Option<dto::ModelFileInfo>> {
        match model_file_info(Path::new(path)) {
            Ok(info) => Ok(Some(info)),
            Err(_) if !Path::new(path).exists() => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// The settings for the window: the saved ones, with `hasApiKey` on a
    /// server source from the Keychain.
    pub fn settings_for_window(&self, settings: mneme_store::Settings) -> dto::Settings {
        let has_api_key = match &settings.notes_source {
            Some(NotesSource::Server { base_url, .. }) => {
                match chat::load_key(self.host.notes_keys(), base_url) {
                    Ok(key) => key.is_some(),
                    Err(error) => {
                        log(format_args!("reading the notes server key: {error}"));
                        false
                    }
                }
            }
            _ => false,
        };
        dto::Settings::new(settings, has_api_key)
    }
}

fn refuse_if_running(enhancing: &Enhancing, id: &MeetingId) -> Result<()> {
    match &enhancing.run {
        Some(run) if &run.meeting_id == id => Err(ALREADY_ENHANCING_THIS.to_owned()),
        Some(_) => Err(ALREADY_ENHANCING_OTHER.to_owned()),
        None => Ok(()),
    }
}

/// A saved source, resolved.
struct Resolved {
    plan: ModelPlan,
    source: NotesSourceKind,
    /// What `enhanced.md`'s `model` says: the catalog id, the file's name or
    /// the server's model name.
    model_name: String,
    ran_on: RanOn,
    notes_model_id: Option<String>,
}

/// The context a picked model file is loaded with: the same size as Mneme's
/// list (issue 037's measured setting), or the file's own trained length
/// when that is smaller. Never the model's maximum by default: memory grows
/// with it.
fn file_context_tokens(trained: Option<u64>) -> u32 {
    let default = mneme_llm::DEFAULT_CONTEXT_TOKENS;
    trained
        .and_then(|t| u32::try_from(t).ok())
        .filter(|&t| t > 0)
        .map_or(default, |t| t.min(default))
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

/// A model file's details for the window, after the GGUF check. A file the
/// engine could not take a prompt with is refused here, not at the first run.
fn model_file_info(path: &Path) -> Result<dto::ModelFileInfo> {
    let info = mneme_llm::inspect_gguf(path).map_err(|e| e.to_string())?;
    if !info.has_chat_template {
        return Err(mneme_llm::LlmError::NoChatTemplate.to_string());
    }
    Ok(dto::ModelFileInfo {
        path: info.path.to_string_lossy().into_owned(),
        name: if info.name.trim().is_empty() {
            file_name(path)
        } else {
            info.name
        },
        size_bytes: info.size_bytes,
        context_tokens: info.context_tokens.unwrap_or(0),
        too_large: info.too_large,
    })
}

/// How a run ended without a result.
enum Failure {
    Cancelled,
    /// The sentence for the window.
    Error(String),
}

/// `notes-timeline.jsonl`, or nothing when the meeting has none.
fn read_timeline(folder: &Path) -> String {
    match std::fs::read_to_string(folder.join(TIMELINE_FILE)) {
        Ok(text) => text,
        Err(error) => {
            if error.kind() != std::io::ErrorKind::NotFound {
                log(format_args!(
                    "reading the note timeline in {}: {error}",
                    folder.display()
                ));
            }
            String::new()
        }
    }
}

/// The meeting's date for the prompt, `2026-10-27 14:00`, from its RFC 3339
/// start time in the meeting's own offset.
fn prompt_date(rfc3339: &str) -> String {
    match (rfc3339.get(..10), rfc3339.get(11..16)) {
        (Some(day), Some(time)) => format!("{day} {time}"),
        _ => rfc3339.to_owned(),
    }
}

/// A message as a sentence: capital first letter, full stop at the end.
fn sentence(text: &str) -> String {
    let mut chars = text.trim().chars();
    let mut out: String = chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default();
    if !out.ends_with(['.', '!', '?']) {
        out.push('.');
    }
    out
}

/// Sends the text so far to the window, at most every [`TEXT_INTERVAL`].
struct TextSender<'a> {
    host: &'a dyn Host,
    meeting_id: String,
    last_sent: Option<Instant>,
    pending: Option<String>,
}

impl<'a> TextSender<'a> {
    fn new(host: &'a dyn Host, meeting_id: &MeetingId) -> Self {
        Self {
            host,
            meeting_id: meeting_id.as_str().to_owned(),
            last_sent: None,
            pending: None,
        }
    }

    fn send(&mut self, text: &str, force: bool) {
        let due = self
            .last_sent
            .is_none_or(|last| last.elapsed() >= TEXT_INTERVAL);
        if force || due {
            self.host.enhance_text(&dto::EnhanceText {
                meeting_id: self.meeting_id.clone(),
                text: text.to_owned(),
            });
            self.last_sent = Some(Instant::now());
            self.pending = None;
        } else {
            self.pending = Some(text.to_owned());
        }
    }

    fn flush(&mut self) {
        if let Some(text) = self.pending.take() {
            self.send(&text, true);
        }
    }
}

#[cfg(test)]
mod unit_tests {
    use super::*;

    #[test]
    fn a_bundled_reply_cut_short_is_a_failure() {
        let generation = |stop| {
            Ok(mneme_llm::Generation {
                text: "# Title".to_owned(),
                prompt_tokens: 10,
                new_tokens: 2,
                stop,
            })
        };
        assert_eq!(
            bundled_outcome(generation(mneme_llm::StopReason::EndOfText)),
            Ok("# Title".to_owned())
        );
        for stop in [
            mneme_llm::StopReason::MaxTokens,
            mneme_llm::StopReason::ContextFull,
        ] {
            assert!(matches!(
                bundled_outcome(generation(stop)),
                Err(ModelError::Failed(_))
            ));
        }
        assert_eq!(
            bundled_outcome(Err(mneme_llm::LlmError::Cancelled)),
            Err(ModelError::Cancelled)
        );
        assert_eq!(file_context_tokens(Some(262_144)), 24_576);
        assert_eq!(file_context_tokens(Some(8_192)), 8_192);
        assert_eq!(file_context_tokens(None), 24_576);
    }

    #[test]
    fn hosts_dates_and_sentences() {
        assert_eq!(authority("http://LocalHost:1234/v1/"), "localhost:1234");
        assert_eq!(authority("https://api.example.com/v1"), "api.example.com");
        assert_eq!(authority(" http://studio.local:1234 "), "studio.local:1234");
        assert_eq!(prompt_date("2026-10-27T14:00:05+01:00"), "2026-10-27 14:00");
        assert_eq!(
            sentence("the notes model failed: boom"),
            "The notes model failed: boom."
        );
        assert_eq!(sentence("Done!"), "Done!");
    }
}
