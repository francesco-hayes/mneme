//! A symbolic link in a meeting folder is never followed (security audit,
//! run-1). Someone who can write into a synced meetings folder could
//! otherwise put a link where `transcript.md` or `notes-timeline.jsonl`
//! belongs and make the app copy a file from elsewhere on the Mac into the
//! folder, or append notes and transcript lines to it.
#![cfg(unix)]

use std::fs;
use std::os::unix::fs::symlink;
use std::path::Path;

use mneme_core::{Segment, Speaker};
use mneme_store::{MeetingStatus, NewMeeting, Store};

fn is_link(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Every file under `root`, read whole, for "no outside bytes got in".
fn all_text_under(root: &Path) -> String {
    let mut text = String::new();
    for entry in fs::read_dir(root).unwrap() {
        let path = entry.unwrap().path();
        let meta = fs::symlink_metadata(&path).unwrap();
        if meta.is_dir() {
            text.push_str(&all_text_under(&path));
        } else if meta.is_file() {
            text.push_str(&String::from_utf8_lossy(&fs::read(&path).unwrap()));
        }
    }
    text
}

fn planted_recording_meeting(root: &Path, name: &str, id: &str) -> std::path::PathBuf {
    let folder = root.join(name);
    fs::create_dir_all(&folder).unwrap();
    fs::write(
        folder.join("notes.md"),
        format!("---\nid: {id}\ndate: 2026-10-27T14:30:00+01:00\nstatus: recording\n---\n"),
    )
    .unwrap();
    folder
}

#[test]
fn recovery_does_not_copy_the_target_of_a_linked_transcript_into_the_root() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    // A blank line makes the sort change the bytes, which is what made the
    // old code write the sorted copy over the link.
    fs::write(outside.join("secret.txt"), "key=a\n\nkey=b\n").unwrap();
    let root = dir.path().join("Mneme");
    Store::open(&root).unwrap();

    let folder = planted_recording_meeting(&root, "2026-10-27 1430 Planted", "planted1");
    let transcript = folder.join("transcript.md");
    symlink("../../outside/secret.txt", &transcript).unwrap();

    let report = Store::open(&root).unwrap().recover().unwrap();

    assert!(is_link(&transcript), "the link was replaced by a copy");
    assert_eq!(report.failed.len(), 1, "{report:?}");
    assert!(!all_text_under(&root).contains("key=a"));
    assert_eq!(
        fs::read_to_string(outside.join("secret.txt")).unwrap(),
        "key=a\n\nkey=b\n"
    );
}

#[test]
fn a_linked_timeline_is_not_appended_to() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("target.txt"), "KEEP\n").unwrap();
    let store = Store::open(dir.path().join("Mneme")).unwrap();
    let meeting = store
        .create_meeting(NewMeeting {
            started_at: "2026-10-27T14:30:00+01:00".parse().unwrap(),
            model: None,
            language: None,
        })
        .unwrap();
    assert_eq!(meeting.status, MeetingStatus::Recording);
    store.save_notes_at(&meeting.id, "- a\n", 1_000).unwrap();

    let timeline = meeting.timeline_path();
    fs::remove_file(&timeline).unwrap();
    symlink(outside.join("target.txt"), &timeline).unwrap();
    // A dangling link must not create its target either.
    let saved = store
        .save_notes_at(&meeting.id, "- a\n- b\n", 2_000)
        .unwrap();

    assert!(saved.timeline_error.is_some());
    assert_eq!(
        fs::read_to_string(outside.join("target.txt")).unwrap(),
        "KEEP\n"
    );

    fs::remove_file(&timeline).unwrap();
    symlink(outside.join("new.txt"), &timeline).unwrap();
    let saved = store
        .save_notes_at(&meeting.id, "- a\n- b\n- c\n", 3_000)
        .unwrap();
    assert!(saved.timeline_error.is_some());
    assert!(!outside.join("new.txt").exists());
}

#[test]
fn a_linked_transcript_is_not_appended_to_or_copied_in_at_the_end() {
    let dir = tempfile::tempdir().unwrap();
    let outside = dir.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("target.txt"), "SECRET\n").unwrap();
    let store = Store::open(dir.path().join("Mneme")).unwrap();
    let meeting = store
        .create_meeting(NewMeeting {
            started_at: "2026-10-27T14:30:00+01:00".parse().unwrap(),
            model: None,
            language: None,
        })
        .unwrap();
    let mut writer = store.transcript_writer(&meeting.id).unwrap();
    let segment = |start_ms, text: &str| Segment {
        speaker: Speaker::Them,
        start_ms,
        end_ms: start_ms + 1_000,
        text: text.to_owned(),
    };
    writer.append(&segment(5_000, "x")).unwrap();

    let transcript = meeting.transcript_path();
    fs::remove_file(&transcript).unwrap();
    symlink(outside.join("target.txt"), &transcript).unwrap();

    assert!(writer.append(&segment(1_000, "y")).is_err());
    assert!(writer.finalize().is_err());

    assert!(is_link(&transcript));
    assert_eq!(
        fs::read_to_string(outside.join("target.txt")).unwrap(),
        "SECRET\n"
    );
    assert!(!all_text_under(store.root()).contains("SECRET"));
}
