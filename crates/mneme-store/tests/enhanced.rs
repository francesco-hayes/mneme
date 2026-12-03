//! Enhanced notes (`enhanced.md`, issue 041) through the public API, in
//! temporary folders. Every meeting, note and transcript line here is made
//! up for the test.

use std::fs;
use std::path::Path;

use mneme_store::{
    ENHANCED_FILE, EnhancedRun, EnhancedStatus, Error, MeetingId, MeetingStatus, MeetingSummary,
    NOTES_FILE, NewMeeting, NotesSourceKind, RanOn, Store, source_hash,
};
use saphyr::{LoadableYamlNode, Yaml};
use tempfile::TempDir;

fn store() -> (TempDir, Store) {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(dir.path().join("Mneme")).unwrap();
    (dir, store)
}

/// 2:30 PM in a zone one hour east of UTC.
const START: &str = "2026-10-27T14:30:00+01:00";
const LATER: &str = "2026-10-28T09:00:00+01:00";
const GENERATED: &str = "2026-10-27T15:10:00+01:00";

const NOTES: &str = "- ask Ana about the API\n- budget\n";
const TRANSCRIPT: &str = "[00:00:05] Me: Shall we start with the API?\n\
                          [00:00:09] Them: Ana owns that change.\n";
const ENHANCED: &str = "# Q4 planning\n\n- Ana owns the API change.\n\n## Action items\n\n- [ ] Them: send the budget\n";

/// A stopped meeting with notes and a transcript.
fn finished_at(store: &Store, start: &str, notes: &str) -> MeetingSummary {
    let meeting = store
        .create_meeting(NewMeeting {
            started_at: start.parse().unwrap(),
            model: None,
            language: None,
        })
        .unwrap();
    let meeting = store.finish_meeting(&meeting.id, 600).unwrap().meeting;
    fs::write(meeting.transcript_path(), TRANSCRIPT).unwrap();
    if !notes.is_empty() {
        store.save_notes(&meeting.id, notes).unwrap();
    }
    store.meeting(&meeting.id).unwrap()
}

fn finished(store: &Store) -> MeetingSummary {
    finished_at(store, START, NOTES)
}

/// A run made from the meeting as it is now.
fn run_for(store: &Store, id: &MeetingId) -> EnhancedRun {
    let sources = store.enhancement_sources(id).unwrap();
    EnhancedRun {
        generated_at: GENERATED.parse().unwrap(),
        source: NotesSourceKind::List,
        model: "qwen3.5-4b".to_owned(),
        ran_on: RanOn::ThisMac,
        prompt_version: 3,
        source_hash: sources.source_hash,
        body: ENHANCED.to_owned(),
        suggested_title: Some("Q4 planning".to_owned()),
        replace_edited: false,
    }
}

fn notes_bytes(meeting: &MeetingSummary) -> Vec<u8> {
    fs::read(meeting.notes_path()).unwrap()
}

fn enhanced_text(store: &Store, id: &MeetingId) -> String {
    fs::read_to_string(store.meeting(id).unwrap().enhanced_path()).unwrap()
}

fn names_in(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

fn name_of(folder: &Path) -> &str {
    folder.file_name().unwrap().to_str().unwrap()
}

/// Makes the meeting's title one typed by hand, so no suggestion applies
/// and `notes.md` must stay exactly as it is.
fn typed_title(store: &Store, id: &MeetingId) -> MeetingSummary {
    store.rename_meeting(id, "Weekly sync").unwrap()
}

// Write and read

#[test]
fn a_run_is_written_and_read_back() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    let meeting = typed_title(&store, &meeting.id);
    let run = run_for(&store, &meeting.id);

    let saved = store.write_enhancement(&meeting.id, &run).unwrap();

    assert!(saved.meeting.has_enhanced);
    assert!(!saved.title_changed);
    assert!(saved.title_error.is_none());
    let text = enhanced_text(&store, &meeting.id);
    assert_eq!(
        text,
        format!(
            "---\n\
             generated_at: \"2026-10-27T15:10:00+01:00\"\n\
             source: list\n\
             model: qwen3.5-4b\n\
             ran_on: this-mac\n\
             prompt_version: 3\n\
             source_hash: {}\n\
             edited: false\n\
             ---\n\
             {ENHANCED}",
            run.source_hash
        )
    );

    let read = store.enhanced_notes(&meeting.id).unwrap().unwrap();
    assert_eq!(read.generated_at, Some(GENERATED.parse().unwrap()));
    assert_eq!(read.source, Some(NotesSourceKind::List));
    assert_eq!(read.model.as_deref(), Some("qwen3.5-4b"));
    assert_eq!(read.ran_on, Some(RanOn::ThisMac));
    assert_eq!(read.prompt_version, Some(3));
    assert_eq!(read.source_hash.as_deref(), Some(run.source_hash.as_str()));
    assert!(!read.edited);
    assert_eq!(read.body, ENHANCED);
}

#[test]
fn a_server_run_records_its_host_and_the_frontmatter_is_valid_yaml() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    let run = EnhancedRun {
        source: NotesSourceKind::Server,
        model: "llama-3.1-8b-instruct".to_owned(),
        ran_on: RanOn::Host("192.168.1.20:8080".to_owned()),
        ..run_for(&store, &meeting.id)
    };

    store.write_enhancement(&meeting.id, &run).unwrap();

    let read = store.enhanced_notes(&meeting.id).unwrap().unwrap();
    assert_eq!(read.source, Some(NotesSourceKind::Server));
    assert_eq!(read.ran_on, Some(run.ran_on.clone()));
    let text = enhanced_text(&store, &meeting.id);
    let yaml = text
        .strip_prefix("---\n")
        .and_then(|rest| rest.split_once("---\n"))
        .unwrap()
        .0;
    let docs = Yaml::load_from_str(yaml).unwrap();
    let doc = &docs[0];
    assert_eq!(doc["generated_at"].as_str(), Some(GENERATED));
    assert_eq!(doc["source"].as_str(), Some("server"));
    assert_eq!(doc["model"].as_str(), Some("llama-3.1-8b-instruct"));
    assert_eq!(doc["ran_on"].as_str(), Some("192.168.1.20:8080"));
    assert_eq!(doc["prompt_version"].as_integer(), Some(3));
    assert_eq!(doc["source_hash"].as_str(), Some(run.source_hash.as_str()));
    assert_eq!(doc["edited"].as_bool(), Some(false));
}

#[test]
fn a_meeting_without_enhanced_notes_reads_as_none() {
    let (_dir, store) = store();
    let meeting = finished(&store);

    assert_eq!(store.enhanced_notes(&meeting.id).unwrap(), None);
    assert_eq!(
        store.enhanced_status(&meeting.id).unwrap(),
        EnhancedStatus::None
    );
    assert!(!meeting.has_enhanced);
    assert!(matches!(
        store.save_enhanced_edit(&meeting.id, "x").unwrap_err(),
        Error::NoEnhancedNotes { .. }
    ));
    assert!(!meeting.enhanced_path().exists());
}

#[test]
fn the_sources_are_the_notes_and_transcript_with_their_hash() {
    let (_dir, store) = store();
    let meeting = finished(&store);

    let sources = store.enhancement_sources(&meeting.id).unwrap();

    assert_eq!(sources.notes, NOTES);
    assert_eq!(sources.transcript.lines.len(), 2);
    assert_eq!(sources.transcript.lines[1].text, "Ana owns that change.");
    assert_eq!(
        sources.source_hash,
        source_hash(NOTES, TRANSCRIPT.as_bytes())
    );
}

// notes.md is never touched

#[test]
fn notes_md_is_byte_for_byte_unchanged_by_every_operation() {
    let (_dir, store) = store();
    // A hand-edited notes.md: comment, unknown key, CRLF in the body, no
    // final newline.
    let meeting = finished(&store);
    let meeting = typed_title(&store, &meeting.id);
    let hand = fs::read_to_string(meeting.notes_path()).unwrap().replacen(
        "---\n",
        "---\n# kept by hand\nx-future: 1\n",
        1,
    );
    let hand = format!("{hand}- typed in Obsidian\r\n- no newline at the end");
    fs::write(meeting.notes_path(), &hand).unwrap();
    let before = notes_bytes(&meeting);
    let check = |step: &str| assert_eq!(notes_bytes(&meeting), before, "after {step}");

    let run = run_for(&store, &meeting.id);
    check("enhancement_sources");
    store.write_enhancement(&meeting.id, &run).unwrap();
    check("write_enhancement");
    store.enhanced_notes(&meeting.id).unwrap();
    check("enhanced_notes");
    store.enhanced_status(&meeting.id).unwrap();
    check("enhanced_status");
    store.save_enhanced_edit(&meeting.id, "edited\n").unwrap();
    check("save_enhanced_edit");
    store.list_meetings().unwrap();
    check("list_meetings");
    let again = EnhancedRun {
        replace_edited: true,
        ..run_for(&store, &meeting.id)
    };
    store.write_enhancement(&meeting.id, &again).unwrap();
    check("a second write_enhancement");
    store
        .write_enhancement(&meeting.id, &again)
        .and_then(|_| store.save_enhanced_edit(&meeting.id, "edited again\n"))
        .unwrap();
    check("an edit after a rewrite");
}

#[test]
fn a_suggestion_leaves_notes_md_alone_when_the_notes_have_a_heading() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    // Written by hand, so the title was never edited though the notes
    // have a heading.
    let text = fs::read_to_string(meeting.notes_path()).unwrap();
    fs::write(
        meeting.notes_path(),
        format!("{text}# Budget review\n- numbers\n"),
    )
    .unwrap();
    let meeting = store.meeting(&meeting.id).unwrap();
    assert!(!meeting.title_edited);
    let before = notes_bytes(&meeting);

    let saved = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();

    assert!(!saved.title_changed);
    assert_eq!(saved.meeting.title, meeting.title);
    assert_eq!(saved.meeting.folder, meeting.folder);
    assert_eq!(notes_bytes(&meeting), before);
}

// Edits and rewrites

#[test]
fn an_edit_replaces_the_body_and_sets_edited() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let before = store.enhanced_notes(&meeting.id).unwrap().unwrap();

    store
        .save_enhanced_edit(&meeting.id, "# Q4 planning\r\n\r\n- fixed by me")
        .unwrap();

    let after = store.enhanced_notes(&meeting.id).unwrap().unwrap();
    assert!(after.edited);
    assert_eq!(after.body, "# Q4 planning\r\n\r\n- fixed by me");
    assert_eq!(after.source_hash, before.source_hash);
    assert_eq!(after.generated_at, before.generated_at);
    assert_eq!(after.model, before.model);
    // An edit is not a change to the notes or transcript.
    assert_eq!(
        store.enhanced_status(&meeting.id).unwrap(),
        EnhancedStatus::Done
    );
}

#[test]
fn saving_the_same_body_writes_nothing() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let before = enhanced_text(&store, &meeting.id);

    store.save_enhanced_edit(&meeting.id, ENHANCED).unwrap();

    assert_eq!(enhanced_text(&store, &meeting.id), before);
    assert!(!store.enhanced_notes(&meeting.id).unwrap().unwrap().edited);
}

#[test]
fn unknown_keys_and_comments_are_kept_on_every_rewrite() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let path = meeting.enhanced_path();
    let text = fs::read_to_string(&path).unwrap().replacen(
        "---\n",
        "---\n# reviewed by hand\ntags:\n  - planning\nreviewer: Ana\n",
        1,
    );
    fs::write(&path, text).unwrap();

    store.save_enhanced_edit(&meeting.id, "- edited\n").unwrap();
    let after_edit = fs::read_to_string(&path).unwrap();
    assert!(
        after_edit.starts_with("---\n# reviewed by hand\ntags:\n  - planning\nreviewer: Ana\n"),
        "{after_edit}"
    );
    assert!(after_edit.contains("\nedited: true\n"), "{after_edit}");

    let rerun = EnhancedRun {
        replace_edited: true,
        prompt_version: 4,
        ..run_for(&store, &meeting.id)
    };
    store.write_enhancement(&meeting.id, &rerun).unwrap();
    let after_run = fs::read_to_string(&path).unwrap();
    assert!(
        after_run.starts_with("---\n# reviewed by hand\ntags:\n  - planning\nreviewer: Ana\n"),
        "{after_run}"
    );
    assert!(after_run.contains("\nprompt_version: 4\n"), "{after_run}");
    assert!(after_run.contains("\nedited: false\n"), "{after_run}");
    assert!(
        after_run.ends_with(&format!("---\n{ENHANCED}")),
        "{after_run}"
    );
}

#[test]
fn edited_notes_are_replaced_only_when_allowed() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    store.save_enhanced_edit(&meeting.id, "- mine\n").unwrap();
    let edited = enhanced_text(&store, &meeting.id);

    let err = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap_err();
    assert!(matches!(err, Error::EnhancedEdited { .. }), "{err:?}");
    assert_eq!(enhanced_text(&store, &meeting.id), edited);

    let allowed = EnhancedRun {
        replace_edited: true,
        ..run_for(&store, &meeting.id)
    };
    store.write_enhancement(&meeting.id, &allowed).unwrap();
    let read = store.enhanced_notes(&meeting.id).unwrap().unwrap();
    assert!(!read.edited);
    assert_eq!(read.body, ENHANCED);

    // Notes that were not edited are replaced without asking.
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
}

#[test]
fn an_unreadable_enhanced_md_is_an_error_and_counts_as_edited() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    fs::write(meeting.enhanced_path(), "no frontmatter, written by hand\n").unwrap();

    assert!(matches!(
        store.enhanced_notes(&meeting.id).unwrap_err(),
        Error::Frontmatter { .. }
    ));
    assert!(matches!(
        store.enhanced_status(&meeting.id).unwrap_err(),
        Error::Frontmatter { .. }
    ));
    assert!(matches!(
        store
            .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
            .unwrap_err(),
        Error::EnhancedEdited { .. }
    ));
    assert!(store.meeting(&meeting.id).unwrap().has_enhanced);

    let allowed = EnhancedRun {
        replace_edited: true,
        ..run_for(&store, &meeting.id)
    };
    store.write_enhancement(&meeting.id, &allowed).unwrap();
    assert_eq!(
        store.enhanced_notes(&meeting.id).unwrap().unwrap().body,
        ENHANCED
    );
}

// Leftovers

#[test]
fn a_leftover_temp_file_is_removed_the_next_time_the_meeting_is_enhanced() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let before = enhanced_text(&store, &meeting.id);
    // What a quit in the middle of a write leaves: a hidden temp file with
    // part of the new text. The file itself is the old one.
    let leftover = meeting.folder.join(".enhanced.md.4242-7.tmp");
    fs::write(&leftover, "---\ngenerated_at: \"2026-").unwrap();
    // Temp files of other files are not this feature's to remove.
    let other = meeting.folder.join(".notes.md.4242-8.tmp");
    fs::write(&other, "x").unwrap();

    assert_eq!(enhanced_text(&store, &meeting.id), before);
    assert!(store.enhanced_notes(&meeting.id).unwrap().is_some());
    assert!(leftover.exists(), "reading leaves it");

    store.enhancement_sources(&meeting.id).unwrap();

    assert!(!leftover.exists());
    assert!(other.exists());
    assert_eq!(enhanced_text(&store, &meeting.id), before);

    // A write removes one too, and leaves none of its own.
    let rerun = run_for(&store, &meeting.id);
    fs::write(&leftover, "partial").unwrap();
    store.write_enhancement(&meeting.id, &rerun).unwrap();
    assert_eq!(
        names_in(&meeting.folder),
        [
            ".notes.md.4242-8.tmp",
            ENHANCED_FILE,
            "notes-timeline.jsonl",
            NOTES_FILE,
            "transcript.md"
        ]
    );
}

// Out of date

#[test]
fn the_status_follows_the_notes_and_the_transcript() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let status = || store.enhanced_status(&meeting.id).unwrap();
    assert_eq!(status(), EnhancedStatus::Done);

    // A notes edit.
    store
        .save_notes(
            &meeting.id,
            "- ask Ana about the API\n- budget\n- one more\n",
        )
        .unwrap();
    assert_eq!(status(), EnhancedStatus::OutOfDate);
    store.save_notes(&meeting.id, NOTES).unwrap();
    assert_eq!(status(), EnhancedStatus::Done);

    // A transcript change.
    fs::write(
        meeting.transcript_path(),
        format!("{TRANSCRIPT}[00:00:12] Me: And the budget?\n"),
    )
    .unwrap();
    assert_eq!(status(), EnhancedStatus::OutOfDate);
    fs::write(meeting.transcript_path(), TRANSCRIPT).unwrap();
    assert_eq!(status(), EnhancedStatus::Done);

    // A title change is not a change to the notes.
    store.rename_meeting(&meeting.id, "Renamed").unwrap();
    assert_eq!(status(), EnhancedStatus::Done);
}

#[test]
fn the_hash_is_the_one_taken_when_the_run_started() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    let run = run_for(&store, &meeting.id);
    // The notes stay editable while a run is going.
    store
        .save_notes(&meeting.id, "- typed meanwhile\n")
        .unwrap();

    store.write_enhancement(&meeting.id, &run).unwrap();

    assert_eq!(
        store.enhanced_status(&meeting.id).unwrap(),
        EnhancedStatus::OutOfDate
    );
}

#[test]
fn enhanced_notes_without_a_hash_are_out_of_date() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    fs::write(
        meeting.enhanced_path(),
        "---\nedited: true\n---\n- by hand\n",
    )
    .unwrap();

    assert_eq!(
        store.enhanced_status(&meeting.id).unwrap(),
        EnhancedStatus::OutOfDate
    );
    let read = store.enhanced_notes(&meeting.id).unwrap().unwrap();
    assert!(read.edited);
    assert_eq!(read.source, None);
    assert_eq!(read.body, "- by hand\n");
}

// The title from the suggestion

#[test]
fn the_suggestion_names_a_meeting_that_has_no_title_of_its_own() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    assert!(!meeting.title_edited);
    let body_before = store.notes(&meeting.id).unwrap();

    let saved = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();

    assert!(saved.title_changed);
    assert!(saved.title_error.is_none(), "{:?}", saved.title_error);
    assert_eq!(saved.meeting.title, "Q4 planning");
    assert!(saved.meeting.title_edited);
    assert_eq!(
        name_of(&saved.meeting.folder),
        "2026-10-27 1430 Q4 planning"
    );
    assert!(!meeting.folder.exists());
    assert_eq!(store.meeting(&meeting.id).unwrap(), saved.meeting);
    // Only the frontmatter changed; the notes body is as it was.
    assert_eq!(store.notes(&meeting.id).unwrap(), body_before);
    assert!(saved.meeting.enhanced_path().is_file());
    assert_eq!(
        store.enhanced_status(&meeting.id).unwrap(),
        EnhancedStatus::Done
    );
}

#[test]
fn a_suggestion_is_tidied_like_any_title() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    let run = EnhancedRun {
        suggested_title: Some("  Q4 / planning\nand budget  ".to_owned()),
        ..run_for(&store, &meeting.id)
    };

    let saved = store.write_enhancement(&meeting.id, &run).unwrap();

    assert_eq!(saved.meeting.title, "Q4 / planning and budget");
    assert_eq!(
        name_of(&saved.meeting.folder),
        "2026-10-27 1430 Q4 planning and budget"
    );
}

#[test]
fn a_title_typed_by_hand_is_never_replaced() {
    let (_dir, store) = store();
    let meeting = typed_title(&store, &finished(&store).id);
    let before = notes_bytes(&meeting);

    let saved = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();

    assert!(!saved.title_changed);
    assert_eq!(saved.meeting.title, "Weekly sync");
    assert_eq!(saved.meeting.folder, meeting.folder);
    assert_eq!(notes_bytes(&meeting), before);
}

#[test]
fn a_title_from_a_heading_is_never_replaced() {
    let (_dir, store) = store();
    let meeting = finished_at(&store, START, "# Standup\n- items\n");
    assert_eq!(meeting.title, "Standup");
    let before = notes_bytes(&meeting);

    let saved = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();

    assert!(!saved.title_changed);
    assert_eq!(saved.meeting.title, "Standup");
    assert_eq!(notes_bytes(&meeting), before);
}

#[test]
fn no_suggestion_or_an_empty_one_leaves_the_title() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    let before = notes_bytes(&meeting);

    for suggested_title in [None, Some(String::new()), Some(" \n ".to_owned())] {
        let run = EnhancedRun {
            suggested_title,
            replace_edited: true,
            ..run_for(&store, &meeting.id)
        };
        let saved = store.write_enhancement(&meeting.id, &run).unwrap();
        assert!(!saved.title_changed);
        assert_eq!(saved.meeting.title, meeting.title);
        assert_eq!(notes_bytes(&meeting), before);
    }
}

#[test]
fn a_second_run_does_not_rename_a_meeting_the_first_one_named() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let named = store.meeting(&meeting.id).unwrap();

    let rerun = EnhancedRun {
        suggested_title: Some("Something else".to_owned()),
        ..run_for(&store, &meeting.id)
    };
    let saved = store.write_enhancement(&meeting.id, &rerun).unwrap();

    assert!(!saved.title_changed);
    assert_eq!(saved.meeting, named);
}

#[test]
fn a_taken_folder_name_keeps_the_title_and_reports_the_rename() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    let taken = store.root().join("2026-10-27 1430 Q4 planning");
    fs::create_dir(&taken).unwrap();

    let saved = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();

    assert!(saved.title_changed);
    assert!(
        matches!(&saved.title_error, Some(Error::FolderExists { path }) if *path == taken),
        "{:?}",
        saved.title_error
    );
    assert_eq!(saved.meeting.title, "Q4 planning");
    assert_eq!(saved.meeting.folder, meeting.folder);
    assert!(meeting.enhanced_path().is_file());
    assert_eq!(names_in(&taken), Vec::<String>::new());
}

// Never while recording

#[test]
fn a_recording_meeting_is_never_enhanced() {
    let (_dir, store) = store();
    let meeting = store
        .create_meeting(NewMeeting {
            started_at: START.parse().unwrap(),
            model: None,
            language: None,
        })
        .unwrap();
    assert_eq!(meeting.status, MeetingStatus::Recording);
    let before = notes_bytes(&meeting);
    let run = EnhancedRun {
        generated_at: GENERATED.parse().unwrap(),
        source: NotesSourceKind::List,
        model: "qwen3.5-4b".to_owned(),
        ran_on: RanOn::ThisMac,
        prompt_version: 1,
        source_hash: source_hash("", b""),
        body: ENHANCED.to_owned(),
        suggested_title: Some("Q4 planning".to_owned()),
        replace_edited: true,
    };

    assert!(matches!(
        store.enhancement_sources(&meeting.id).unwrap_err(),
        Error::Recording { .. }
    ));
    assert!(matches!(
        store.write_enhancement(&meeting.id, &run).unwrap_err(),
        Error::Recording { .. }
    ));

    assert!(!meeting.enhanced_path().exists());
    assert_eq!(notes_bytes(&meeting), before);
    assert_eq!(store.meeting(&meeting.id).unwrap(), meeting);
}

// Listing and collections

#[test]
fn the_list_says_which_meetings_have_enhanced_notes() {
    let (_dir, store) = store();
    let plain = finished_at(&store, START, NOTES);
    let enhanced = finished_at(&store, LATER, NOTES);
    store
        .write_enhancement(&enhanced.id, &run_for(&store, &enhanced.id))
        .unwrap();

    let list = store.list_meetings().unwrap();

    let flags: Vec<_> = list
        .meetings
        .iter()
        .map(|meeting| (meeting.id.clone(), meeting.has_enhanced))
        .collect();
    assert_eq!(flags, [(enhanced.id.clone(), true), (plain.id, false)]);
    assert!(
        store
            .load_meeting(&enhanced.id)
            .unwrap()
            .summary
            .has_enhanced
    );
}

#[test]
fn enhanced_notes_move_with_their_meeting_into_a_collection() {
    let (_dir, store) = store();
    let meeting = finished(&store);
    let saved = store
        .write_enhancement(&meeting.id, &run_for(&store, &meeting.id))
        .unwrap();
    let text = fs::read_to_string(saved.meeting.enhanced_path()).unwrap();
    store.create_collection("Acme").unwrap();

    let moved = store.move_meeting(&meeting.id, Some("Acme")).unwrap();

    assert_eq!(moved.collection(store.root()), Some("Acme"));
    assert!(moved.has_enhanced);
    assert_eq!(fs::read_to_string(moved.enhanced_path()).unwrap(), text);
    let list = store.list_meetings().unwrap();
    assert!(list.warnings.is_empty(), "{:?}", list.warnings);
    assert_eq!(list.meetings.len(), 1);
    assert!(list.meetings[0].has_enhanced);
    assert_eq!(list.meetings[0].folder, moved.folder);
    assert_eq!(
        store.enhanced_status(&meeting.id).unwrap(),
        EnhancedStatus::Done
    );

    // And a fresh store (a relaunch) finds it there too.
    let reopened = Store::open(store.root()).unwrap();
    assert!(reopened.enhanced_notes(&meeting.id).unwrap().is_some());
}
