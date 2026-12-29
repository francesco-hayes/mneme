//! Enhanced notes in the core (issue 042): the run rules, host approval and
//! auto-enhance, with a fake notes model in place of a server. Every meeting
//! here is made up for these tests.

use std::collections::HashMap;

use mneme_chat_client::ChatError;
use mneme_enhance::fake::FakeModel;
use mneme_enhance::{ChatMessage, ModelError, NotesModel};
use mneme_store::{ENHANCED_FILE, NotesSource, TRANSCRIPT_FILE};

use super::*;

/// A notes server on this Mac: needs no approval.
const LOCAL: &str = "http://localhost:1234/v1";
/// A notes server on the local network: needs the user's yes.
const STUDIO: &str = "http://studio.local:1234/v1";

/// The notes pass's reply, then the last pass's (Decisions and Action items).
const NOTES_PASS: &str = "# Launch plan\n\n## Notes\n- Went over the launch checklist";
const SECTIONS_PASS: &str = "## Decisions\n- Launch on Friday\n\n## Action items\n\
                             - [ ] You: send the release notes\n";
/// What a run streams last and writes: the notes, then the sections.
const REPLY: &str = "# Launch plan\n\n## Notes\n- Went over the launch checklist\n\n\
                     ## Decisions\n- Launch on Friday\n\n## Action items\n\
                     - [ ] You: send the release notes\n";

const NOTES: &str = "- launch checklist\n";
const TRANSCRIPT: &str = "[00:00:01] Me: Shall we go over the launch checklist?\n\
                          [00:00:05] Them: Yes, and we launch on Friday.\n";

/// API keys in a map, in place of the Keychain.
#[derive(Default)]
pub(super) struct TestKeys {
    keys: Mutex<HashMap<String, String>>,
    /// Every host a key was read for.
    reads: Mutex<Vec<String>>,
}

impl KeyStore for TestKeys {
    fn read(&self, host: &str) -> std::result::Result<Option<String>, ChatError> {
        self.reads.lock().unwrap().push(host.to_owned());
        Ok(self.keys.lock().unwrap().get(host).cloned())
    }

    fn write(&self, host: &str, secret: &str) -> std::result::Result<(), ChatError> {
        self.keys
            .lock()
            .unwrap()
            .insert(host.to_owned(), secret.to_owned());
        Ok(())
    }

    fn delete(&self, host: &str) -> std::result::Result<(), ChatError> {
        self.keys.lock().unwrap().remove(host);
        Ok(())
    }
}

/// Stands in for the server: every model it opens is a connection to it.
pub(super) struct NotesFake {
    /// Each model opened: the base URL and the host of the key it got.
    opened: Mutex<Vec<(String, Option<String>)>>,
    /// Each model list asked for (Test in Settings).
    listed: Mutex<Vec<String>>,
    /// The context size each bundled model was loaded with.
    contexts: Mutex<Vec<u32>>,
    /// What the file picker returns.
    pub(super) picked: Mutex<Option<PathBuf>>,
    /// While closed, a model waits before it writes, until it is opened or
    /// the run is cancelled.
    gate: Arc<(Mutex<bool>, Condvar)>,
    /// What happened, in order: `interrupted`, `model freed`, and
    /// `recording` from the host's `sources`.
    pub(super) events: Arc<Mutex<Vec<&'static str>>>,
}

impl NotesFake {
    pub(super) fn new() -> Self {
        Self {
            opened: Mutex::default(),
            listed: Mutex::default(),
            contexts: Mutex::default(),
            picked: Mutex::default(),
            gate: Arc::new((Mutex::new(true), Condvar::new())),
            events: Arc::default(),
        }
    }

    /// A server plan gets an interrupt, as the server adapter has; a bundled
    /// plan none, as the engine only checks the cancel flag.
    pub(super) fn open(&self, plan: ModelPlan) -> Result<OpenedModel> {
        let (context_tokens, interrupt) = match plan {
            ModelPlan::Server(plan) => {
                self.opened.lock().unwrap().push((
                    plan.base_url.clone(),
                    plan.key.as_ref().map(|key| key.host().to_owned()),
                ));
                let events = Arc::clone(&self.events);
                let gate = Arc::clone(&self.gate);
                let interrupt: Box<dyn Fn() + Send + Sync> = Box::new(move || {
                    events.lock().unwrap().push("interrupted");
                    gate.1.notify_all();
                });
                (plan.context_tokens, Some(interrupt))
            }
            ModelPlan::Bundled {
                path,
                context_tokens,
            } => {
                if !path.is_file() {
                    return Err(format!("Model file not found: {}", path.display()));
                }
                self.opened
                    .lock()
                    .unwrap()
                    .push((path.display().to_string(), None));
                self.contexts.lock().unwrap().push(context_tokens);
                (context_tokens as usize, None)
            }
        };
        Ok(OpenedModel {
            model: Box::new(GatedModel {
                inner: FakeModel::new(context_tokens)
                    .reply(NOTES_PASS)
                    .reply(SECTIONS_PASS),
                gate: Arc::clone(&self.gate),
                events: Arc::clone(&self.events),
            }),
            interrupt,
        })
    }

    pub(super) fn list(&self, base_url: &str, _key: Option<&ApiKey>) -> Result<Vec<String>> {
        self.listed.lock().unwrap().push(base_url.to_owned());
        Ok(vec!["local-model".to_owned()])
    }

    fn opened(&self) -> usize {
        self.opened.lock().unwrap().len()
    }

    fn set_gate(&self, open: bool) {
        *self.gate.0.lock().unwrap() = open;
        self.gate.1.notify_all();
    }

    fn events(&self) -> Vec<&'static str> {
        self.events.lock().unwrap().clone()
    }
}

struct GatedModel {
    inner: FakeModel,
    gate: Arc<(Mutex<bool>, Condvar)>,
    events: Arc<Mutex<Vec<&'static str>>>,
}

impl NotesModel for GatedModel {
    fn context_tokens(&self) -> usize {
        self.inner.context_tokens()
    }

    fn generate(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: usize,
        on_text: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> std::result::Result<String, ModelError> {
        let mut open = self.gate.0.lock().unwrap();
        while !*open && !cancel.load(Ordering::SeqCst) {
            open = self
                .gate
                .1
                .wait_timeout(open, Duration::from_millis(10))
                .unwrap()
                .0;
        }
        drop(open);
        self.inner.generate(messages, max_tokens, on_text, cancel)
    }
}

impl Drop for GatedModel {
    fn drop(&mut self) {
        self.events.lock().unwrap().push("model freed");
    }
}

fn set_source(f: &Fixture, base_url: &str) {
    f.core
        .update_settings(&SettingsPatch {
            notes_source: Patch::Set(NotesSource::Server {
                base_url: base_url.to_owned(),
                model: "local-model".to_owned(),
                context_tokens: 32_000,
            }),
            ..SettingsPatch::default()
        })
        .unwrap();
}

fn set_auto(f: &Fixture, on: bool) {
    f.core
        .update_settings(&SettingsPatch {
            auto_enhance: Patch::Set(on),
            ..SettingsPatch::default()
        })
        .unwrap();
}

/// A stopped meeting with these notes and transcript, on its default title.
fn seed(f: &Fixture, notes: &str, transcript: &str) -> String {
    let store = f.core.store().unwrap();
    let meeting = store
        .create_meeting(NewMeeting {
            started_at: StartTime::parse_rfc3339("2026-10-27T14:00:00+01:00").unwrap(),
            model: None,
            language: None,
        })
        .unwrap();
    store.save_notes(&meeting.id, notes).unwrap();
    fs::write(meeting.folder.join(TRANSCRIPT_FILE), transcript).unwrap();
    store.finish_meeting(&meeting.id, 60).unwrap();
    meeting.id.as_str().to_owned()
}

fn enhanced_file(f: &Fixture, id: &str) -> PathBuf {
    let store = f.core.store().unwrap();
    let meeting = store.meeting(&MeetingId::from(id)).unwrap();
    meeting.folder.join(ENHANCED_FILE)
}

/// The states sent for this meeting, as `status` or `status: error`.
fn states(f: &Fixture, id: &str) -> Vec<String> {
    let states = f.host.enhance_states.lock().unwrap();
    states
        .iter()
        .filter(|s| s.meeting_id == id)
        .map(|s| match &s.error {
            Some(error) => format!("{}: {error}", s.status),
            None => s.status.to_owned(),
        })
        .collect()
}

/// Waits for the run to end and returns the meeting's last state.
fn wait_for_end(f: &Fixture, id: &str) -> String {
    f.wait_for("the run to end", || {
        f.core.enhancing_meeting().is_none() && states(f, id).last().is_some_and(|s| s != "running")
    });
    states(f, id).pop().unwrap()
}

#[test]
fn a_run_streams_writes_enhanced_md_and_titles_the_meeting() {
    let f = Fixture::new(&[], NEVER, |_| {});
    set_source(&f, LOCAL);
    let id = seed(&f, NOTES, TRANSCRIPT);
    assert_eq!(f.core.get_meeting(&id).unwrap().enhanced, "none");

    f.core.enhance_meeting(&id, false).unwrap();
    assert_eq!(
        states(&f, &id)[0],
        "running",
        "running before the call returns"
    );
    assert_eq!(wait_for_end(&f, &id), "done");

    // The text streamed, ending with the whole reply.
    let texts = f.host.enhance_texts.lock().unwrap().clone();
    assert!(!texts.is_empty());
    assert!(texts.iter().all(|t| t.meeting_id == id));
    assert_eq!(texts.last().unwrap().text, REPLY);

    let notes = f.core.get_enhanced_notes(&id).unwrap().unwrap();
    assert_eq!(notes.text.trim(), REPLY.trim());
    assert_eq!(notes.source, "server");
    assert_eq!(notes.model, "local-model");
    assert_eq!(notes.ran_on, "localhost:1234");
    assert!(!notes.edited);
    assert!(!notes.generated_at.is_empty());

    // The meeting took the suggested title; its own notes are untouched.
    let meeting = f.core.get_meeting(&id).unwrap();
    assert_eq!(meeting.summary.title, "Launch plan");
    assert_eq!(meeting.notes, NOTES);
    assert_eq!(meeting.enhanced, "done");
    assert!(meeting.summary.has_enhanced);
    assert!(f.core.list_meetings().unwrap()[0].has_enhanced);
    // The prompt had the notes, the transcript and the date.
    assert_eq!(f.host.notes.opened(), 1);

    // A notes save that makes them out of date says so at once.
    f.core
        .save_notes(&id, "- launch checklist\n- more\n")
        .unwrap();
    assert_eq!(states(&f, &id).last().unwrap(), "outOfDate");
    assert_eq!(f.core.get_meeting(&id).unwrap().enhanced, "outOfDate");
}

#[test]
fn refusals_say_why() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let id = seed(&f, NOTES, TRANSCRIPT);
    let empty = seed(&f, "  \n", "");

    let error = f.core.enhance_meeting(&id, false).unwrap_err();
    assert!(error.starts_with("No notes model is set up"), "{error}");

    // Mneme's list, before the model is downloaded.
    set_list_source(&f);
    let error = f.core.enhance_meeting(&id, false).unwrap_err();
    assert_eq!(
        error,
        format!(
            "{} is not downloaded. Download it in Settings, under Notes model.",
            list_spec().name
        )
    );
    // A model file that is gone.
    let gone = f.dir.path().join("moved.gguf");
    set_file_source(&f, &gone);
    let error = f.core.enhance_meeting(&id, false).unwrap_err();
    assert_eq!(error, format!("Model file not found: {}", gone.display()));

    set_source(&f, LOCAL);
    let error = f.core.enhance_meeting(&empty, false).unwrap_err();
    assert_eq!(
        error,
        "This meeting has no notes and no transcript to enhance."
    );

    // Never while a meeting records.
    f.core.start_meeting().unwrap();
    let error = f.core.enhance_meeting(&id, false).unwrap_err();
    assert_eq!(error, crate::app::enhance::NOT_WHILE_RECORDING);
    f.core.stop_meeting().unwrap();

    // A plain-HTTP public server is not saved at all.
    let error = f
        .core
        .update_settings(&SettingsPatch {
            notes_source: Patch::Set(NotesSource::Server {
                base_url: "http://api.example.com/v1".to_owned(),
                model: "m".to_owned(),
                context_tokens: 8_000,
            }),
            ..SettingsPatch::default()
        })
        .unwrap_err();
    assert!(error.contains("HTTPS"), "{error}");

    assert_eq!(f.host.notes.opened(), 0);
    assert!(f.host.enhance_states.lock().unwrap().is_empty());
}

/// Issue 042's acceptance test: `enhance_meeting` against a host that needs
/// approval makes no connection. Nothing reaches the server side (no model
/// opened, no key read) until the host is approved.
#[test]
fn an_unapproved_host_gets_no_connection_until_it_is_approved() {
    let f = Fixture::new(&[], NEVER, |_| {});
    set_source(&f, STUDIO);
    f.core.set_notes_server_key(Some("sk-test-123")).unwrap();
    f.host.keys.reads.lock().unwrap().clear();
    let id = seed(&f, NOTES, TRANSCRIPT);

    let error = f.core.enhance_meeting(&id, false).unwrap_err();
    assert_eq!(error, NEEDS_HOST_APPROVAL);
    assert_eq!(f.host.notes.opened(), 0, "no connection");
    assert!(f.host.keys.reads.lock().unwrap().is_empty(), "no key read");
    assert!(states(&f, &id).is_empty());
    assert!(!enhanced_file(&f, &id).exists());

    // The window approves the host as it names it, with the port.
    f.core.approve_host("studio.local:1234").unwrap();
    assert_eq!(f.core.get_settings().approved_hosts, ["studio.local"]);
    f.core.enhance_meeting(&id, false).unwrap();
    assert_eq!(wait_for_end(&f, &id), "done");
    let opened = f.host.notes.opened.lock().unwrap().clone();
    assert_eq!(
        opened,
        [(STUDIO.to_owned(), Some("studio.local".to_owned()))]
    );
    let notes = f.core.get_enhanced_notes(&id).unwrap().unwrap();
    assert_eq!(notes.ran_on, "studio.local:1234");
}

#[test]
fn one_run_at_a_time_and_edited_notes_need_the_flag() {
    let f = Fixture::new(&[], NEVER, |_| {});
    set_source(&f, LOCAL);
    let a = seed(&f, NOTES, TRANSCRIPT);
    let b = seed(&f, NOTES, TRANSCRIPT);

    f.host.notes.set_gate(false);
    f.core.enhance_meeting(&a, false).unwrap();
    assert_eq!(f.core.get_meeting(&a).unwrap().enhanced, "running");
    assert_eq!(
        f.core.enhance_meeting(&b, false).unwrap_err(),
        "Another meeting's notes are being enhanced. Wait for them to finish, or cancel them."
    );
    assert_eq!(
        f.core.enhance_meeting(&a, false).unwrap_err(),
        "This meeting's notes are already being enhanced."
    );
    f.host.notes.set_gate(true);
    assert_eq!(wait_for_end(&f, &a), "done");

    // Edited in the app: asked before they are replaced.
    f.core.save_enhanced_notes(&a, "my own words\n").unwrap();
    assert!(f.core.get_enhanced_notes(&a).unwrap().unwrap().edited);
    assert_eq!(
        f.core.enhance_meeting(&a, false).unwrap_err(),
        NEEDS_REPLACE_CONFIRM
    );
    assert_eq!(f.host.notes.opened(), 1);
    f.core.enhance_meeting(&a, true).unwrap();
    assert_eq!(wait_for_end(&f, &a), "done");
    let notes = f.core.get_enhanced_notes(&a).unwrap().unwrap();
    assert!(!notes.edited);
    assert_eq!(notes.text.trim(), REPLY.trim());
}

#[test]
fn cancel_keeps_the_earlier_enhanced_notes_unchanged() {
    let f = Fixture::new(&[], NEVER, |_| {});
    set_source(&f, LOCAL);
    let id = seed(&f, NOTES, TRANSCRIPT);
    f.core.enhance_meeting(&id, false).unwrap();
    assert_eq!(wait_for_end(&f, &id), "done");
    let before = fs::read(enhanced_file(&f, &id)).unwrap();

    f.host.notes.set_gate(false);
    f.core.enhance_meeting(&id, false).unwrap();
    f.wait_for("the model", || f.host.notes.opened() == 2);
    f.core.cancel_enhance();
    // Back to how it was, with no error.
    assert_eq!(wait_for_end(&f, &id), "done");
    assert_eq!(fs::read(enhanced_file(&f, &id)).unwrap(), before);
    assert!(f.host.notes.events().contains(&"interrupted"));
    assert_eq!(f.core.get_meeting(&id).unwrap().enhanced, "done");
}

#[test]
fn starting_a_meeting_cancels_a_run_and_frees_its_model_before_recording() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    set_source(&f, LOCAL);
    let id = seed(&f, NOTES, TRANSCRIPT);
    f.host.notes.set_gate(false);
    f.core.enhance_meeting(&id, false).unwrap();
    f.wait_for("the model", || f.host.notes.opened() == 1);

    let started = f.core.start_meeting().unwrap();
    assert_eq!(
        states(&f, &id).last().unwrap(),
        &format!("error: {CANCELLED_BY_MEETING}")
    );
    assert_eq!(
        f.host.notes.events(),
        ["interrupted", "model freed", "recording"]
    );
    assert!(!enhanced_file(&f, &id).exists());

    // The meeting records normally.
    f.wait_for_lines(&started.summary.id, 1);
    let stopped = f.core.stop_meeting().unwrap();
    assert_eq!(stopped.summary.status, "complete");
    assert!(stopped.transcript_line_count >= 1);
}

#[test]
fn quitting_during_a_run_cancels_it_and_frees_the_model() {
    let f = Fixture::new(&[], NEVER, |_| {});
    set_source(&f, LOCAL);
    let id = seed(&f, NOTES, TRANSCRIPT);
    f.host.notes.set_gate(false);
    f.core.enhance_meeting(&id, false).unwrap();
    f.wait_for("the model", || f.host.notes.opened() == 1);

    f.core.shutdown();
    assert!(f.core.enhancing_meeting().is_none());
    assert!(f.host.notes.events().contains(&"model freed"));
    assert!(!enhanced_file(&f, &id).exists());
    assert_eq!(states(&f, &id).last().unwrap(), "none");
    assert_eq!(f.core.enhance_meeting(&id, false).unwrap_err(), QUITTING);
}

#[test]
fn auto_enhance_runs_only_when_on_with_a_source_for_meetings_stopped_after() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let record = || {
        let id = f.core.start_meeting().unwrap().summary.id;
        f.wait_for_lines(&id, 1);
        f.core.stop_meeting().unwrap();
        id
    };

    // On, but no source.
    set_auto(&f, true);
    let first = record();
    // A source, but off.
    set_auto(&f, false);
    set_source(&f, LOCAL);
    let second = record();
    assert!(f.host.enhance_states.lock().unwrap().is_empty());

    // Turned on: meetings stopped before are left alone.
    set_auto(&f, true);
    assert_eq!(f.host.notes.opened(), 0);
    let third = record();
    assert_eq!(wait_for_end(&f, &third), "done");
    assert!(enhanced_file(&f, &third).exists());
    for earlier in [&first, &second] {
        assert!(states(&f, earlier).is_empty());
        assert!(!enhanced_file(&f, earlier).exists());
    }

    // A host that needs approval waits for the button: no connection.
    set_source(&f, STUDIO);
    let fourth = record();
    assert!(states(&f, &fourth).is_empty());
    assert_eq!(f.host.notes.opened(), 1);
    assert!(f.core.get_settings().approved_hosts.is_empty());
    assert_eq!(
        f.core.enhance_meeting(&fourth, false).unwrap_err(),
        NEEDS_HOST_APPROVAL
    );
}

#[test]
fn server_key_and_test_button() {
    let f = Fixture::new(&[], NEVER, |_| {});
    assert!(f.core.set_notes_server_key(Some("sk-1")).is_err());
    set_source(&f, LOCAL);
    let window = f.core.settings_for_window(f.core.get_settings());
    assert!(matches!(
        window.notes_source,
        Some(dto::NotesSource::Server {
            has_api_key: false,
            ..
        })
    ));
    f.core.set_notes_server_key(Some("sk-1")).unwrap();
    let window = f.core.settings_for_window(f.core.get_settings());
    assert!(matches!(
        window.notes_source,
        Some(dto::NotesSource::Server {
            has_api_key: true,
            ..
        })
    ));
    // The key is never in the settings file.
    let file = fs::read_to_string(Fixture::data_dir(&f.dir).join(SETTINGS_FILE)).unwrap();
    assert!(!file.contains("sk-1"));
    f.core.set_notes_server_key(None).unwrap();
    assert!(f.host.keys.keys.lock().unwrap().is_empty());

    assert_eq!(
        f.core.test_notes_server(LOCAL, None).unwrap(),
        ["local-model"]
    );
    assert!(
        f.core
            .test_notes_server("http://api.example.com", None)
            .is_err()
    );
    assert_eq!(f.host.notes.listed.lock().unwrap().len(), 1);
}

// ---- The bundled engine: Mneme's list and a model file ----

fn list_spec() -> &'static mneme_transcribe::NotesModelSpec {
    &mneme_transcribe::notes_catalog()[0]
}

fn set_list_source(f: &Fixture) {
    f.core
        .update_settings(&SettingsPatch {
            notes_source: Patch::Set(NotesSource::List {
                model_id: list_spec().id.clone(),
            }),
            ..SettingsPatch::default()
        })
        .unwrap();
}

fn set_file_source(f: &Fixture, path: &Path) {
    f.core
        .update_settings(&SettingsPatch {
            notes_source: Patch::Set(NotesSource::File {
                path: path.to_path_buf(),
            }),
            ..SettingsPatch::default()
        })
        .unwrap();
}

/// "Downloads" the list model: a sparse file of the catalog's size, which is
/// what the store counts as installed. Nothing is written to disk but the
/// file's length.
fn install_list_model(f: &Fixture) -> PathBuf {
    let path = Fixture::data_dir(&f.dir)
        .join(NOTES_MODELS_DIR)
        .join(&list_spec().file_name);
    let file = fs::File::create(&path).unwrap();
    file.set_len(list_spec().size_bytes).unwrap();
    path
}

/// A tiny GGUF file with only the metadata `inspect_gguf` reads.
fn write_gguf(path: &Path, context: u32, chat_template: bool) {
    fn string(out: &mut Vec<u8>, text: &str) {
        out.extend_from_slice(&(text.len() as u64).to_le_bytes());
        out.extend_from_slice(text.as_bytes());
    }
    let mut out = b"GGUF".to_vec();
    out.extend_from_slice(&3_u32.to_le_bytes());
    out.extend_from_slice(&0_u64.to_le_bytes());
    let pairs = if chat_template { 4_u64 } else { 3 };
    out.extend_from_slice(&pairs.to_le_bytes());
    string(&mut out, "general.name");
    out.extend_from_slice(&8_u32.to_le_bytes());
    string(&mut out, "Test Model");
    string(&mut out, "general.architecture");
    out.extend_from_slice(&8_u32.to_le_bytes());
    string(&mut out, "llama");
    string(&mut out, "llama.context_length");
    out.extend_from_slice(&4_u32.to_le_bytes());
    out.extend_from_slice(&context.to_le_bytes());
    if chat_template {
        string(&mut out, "tokenizer.chat_template");
        out.extend_from_slice(&8_u32.to_le_bytes());
        string(&mut out, "{{ messages }}");
    }
    fs::write(path, out).unwrap();
}

#[test]
fn a_list_model_runs_on_this_mac_and_cannot_be_deleted_meanwhile() {
    let f = Fixture::new(&[], NEVER, |_| {});
    set_list_source(&f);
    let id = seed(&f, NOTES, TRANSCRIPT);
    let models = f.core.list_notes_models();
    assert_eq!(models.len(), 1);
    assert_eq!(models[0].model.id, list_spec().id);
    assert!(!models[0].model.installed);
    assert_eq!(models[0].tier, "small");
    assert!(models[0].recommended);

    let path = install_list_model(&f);
    assert!(f.core.list_notes_models()[0].model.installed);
    f.host.notes.set_gate(false);
    f.core.enhance_meeting(&id, false).unwrap();
    f.wait_for("the model", || f.host.notes.opened() == 1);
    let error = f.core.delete_model(&list_spec().id).unwrap_err();
    assert!(error.contains("enhancing a meeting"), "{error}");
    f.host.notes.set_gate(true);
    assert_eq!(wait_for_end(&f, &id), "done");

    assert_eq!(
        f.host.notes.opened.lock().unwrap()[0],
        (path.display().to_string(), None)
    );
    assert_eq!(
        *f.host.notes.contexts.lock().unwrap(),
        [list_spec().context_tokens]
    );
    let notes = f.core.get_enhanced_notes(&id).unwrap().unwrap();
    assert_eq!(notes.source, "list");
    assert_eq!(notes.model, list_spec().name);
    assert_eq!(notes.ran_on, "this-mac");
    // No key is read and no host is asked about for this Mac.
    assert!(f.host.keys.reads.lock().unwrap().is_empty());

    f.core.delete_model(&list_spec().id).unwrap();
    assert!(!path.exists());
    assert!(!f.core.list_notes_models()[0].model.installed);
}

#[test]
fn a_model_file_is_picked_checked_and_run() {
    let f = Fixture::new(&[], NEVER, |_| {});
    let file = f.dir.path().join("my-model.gguf");
    write_gguf(&file, 262_144, true);

    // Cancelled picker.
    assert_eq!(f.core.choose_model_file().unwrap(), None);
    *f.host.notes.picked.lock().unwrap() = Some(file.clone());
    let info = f.core.choose_model_file().unwrap().unwrap();
    assert_eq!(info.path, file.display().to_string());
    assert_eq!(info.name, "Test Model");
    assert_eq!(info.context_tokens, 262_144);
    assert!(!info.too_large);
    assert_eq!(f.core.get_model_file(&info.path).unwrap(), Some(info));
    let gone = f.dir.path().join("gone.gguf");
    assert_eq!(
        f.core.get_model_file(&gone.display().to_string()).unwrap(),
        None
    );

    // A file with no chat template could never take a prompt.
    let bare = f.dir.path().join("bare.gguf");
    write_gguf(&bare, 4_096, false);
    *f.host.notes.picked.lock().unwrap() = Some(bare);
    assert!(
        f.core
            .choose_model_file()
            .unwrap_err()
            .contains("chat template")
    );

    set_file_source(&f, &file);
    let id = seed(&f, NOTES, TRANSCRIPT);
    f.core.enhance_meeting(&id, false).unwrap();
    assert_eq!(wait_for_end(&f, &id), "done");
    // Loaded at the list's context size, not the file's maximum.
    assert_eq!(*f.host.notes.contexts.lock().unwrap(), [24_576]);
    let notes = f.core.get_enhanced_notes(&id).unwrap().unwrap();
    assert_eq!(notes.source, "file");
    assert_eq!(notes.model, "my-model.gguf");
    assert_eq!(notes.ran_on, "this-mac");
}

/// The bundled engine has no interrupt: the cancel flag alone stops it, and
/// the start waits for its model to be freed before recording.
#[test]
fn starting_a_meeting_cancels_a_bundled_run_and_frees_its_model_first() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    set_list_source(&f);
    install_list_model(&f);
    let id = seed(&f, NOTES, TRANSCRIPT);
    let before = seed(&f, NOTES, TRANSCRIPT);
    f.core.enhance_meeting(&before, false).unwrap();
    assert_eq!(wait_for_end(&f, &before), "done");
    let earlier = fs::read(enhanced_file(&f, &before)).unwrap();

    f.host.notes.set_gate(false);
    f.core.enhance_meeting(&id, false).unwrap();
    f.wait_for("the model", || f.host.notes.opened() == 2);
    let started = f.core.start_meeting().unwrap();
    assert_eq!(
        states(&f, &id).last().unwrap(),
        &format!("error: {CANCELLED_BY_MEETING}")
    );
    assert_eq!(
        f.host.notes.events(),
        ["model freed", "model freed", "recording"]
    );
    assert!(!enhanced_file(&f, &id).exists());
    // While recording, the bundled source is refused like any other.
    assert_eq!(
        f.core.enhance_meeting(&before, false).unwrap_err(),
        crate::app::enhance::NOT_WHILE_RECORDING
    );
    f.wait_for_lines(&started.summary.id, 1);
    assert_eq!(f.core.stop_meeting().unwrap().summary.status, "complete");
    assert_eq!(fs::read(enhanced_file(&f, &before)).unwrap(), earlier);
}
