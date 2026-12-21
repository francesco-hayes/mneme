//! Two Macs on one meetings root (issue 058, PRD 08).
//!
//! A root in iCloud Drive or Dropbox is seen by every Mac signed in to it.
//! Here each Mac is a `Store` opened with a device of its own on the same
//! temp folder; the provider's syncing is not simulated, the two simply
//! share the files.

use std::fs;
use std::path::Path;

use mneme_core::{Segment, Speaker};
use mneme_store::{
    Device, Error, MeetingId, MeetingStatus, MeetingSummary, NewMeeting, QUIET_AFTER_SECS,
    RECORDING_MARKER, SettingsStore, StartTime, Store,
};
use tempfile::TempDir;

const START: &str = "2026-12-16T09:30:00+00:00";

fn air() -> Device {
    Device::new("6f1d2c3b-air", "MacBook Air")
}

fn studio() -> Device {
    Device::new("a9e8d7c6-studio", "Mac Studio")
}

fn root() -> TempDir {
    tempfile::tempdir().unwrap()
}

fn open(dir: &TempDir, device: Device) -> Store {
    Store::open_as(dir.path().join("Mneme"), device).unwrap()
}

fn at(s: &str) -> StartTime {
    s.parse().unwrap()
}

/// `secs` seconds after [`START`].
fn after(secs: i64) -> StartTime {
    let start = at(START);
    StartTime::parse_rfc3339(
        &chrono::DateTime::from_timestamp(start.unix_seconds() + secs, 0)
            .unwrap()
            .to_rfc3339(),
    )
    .unwrap()
}

fn create(store: &Store) -> MeetingSummary {
    store
        .create_meeting(NewMeeting {
            started_at: at(START),
            model: None,
            language: None,
        })
        .unwrap()
}

/// Appends lines out of order, as two channels do, and leaves the writer
/// open: the recording is still going (or died without finishing).
fn record(store: &Store, id: &MeetingId) {
    let mut writer = store.transcript_writer(id).unwrap();
    for (speaker, start_ms, text) in [
        (Speaker::Them, 5_000, "second"),
        (Speaker::Me, 1_000, "first"),
    ] {
        writer
            .append(&Segment {
                speaker,
                start_ms,
                end_ms: start_ms + 1_000,
                text: text.to_owned(),
            })
            .unwrap();
    }
    std::mem::forget(writer);
}

/// Every file under `dir` with its bytes.
fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut files: Vec<(String, Vec<u8>)> = fs::read_dir(dir)
        .unwrap()
        .map(|entry| {
            let path = entry.unwrap().path();
            let bytes = fs::read(&path).unwrap();
            (
                path.file_name().unwrap().to_string_lossy().into_owned(),
                bytes,
            )
        })
        .collect();
    files.sort();
    files
}

fn is_elsewhere(err: &Error, name: &str) -> bool {
    matches!(err, Error::RecordingElsewhere { name: n, .. } if n == name)
}

#[test]
fn a_new_meeting_names_the_mac_recording_it() {
    let dir = root();
    let air = open(&dir, air());

    let meeting = create(&air);

    let recorder = meeting.recorder.clone().unwrap();
    assert_eq!(recorder.device, "6f1d2c3b-air");
    assert_eq!(recorder.name, "MacBook Air");
    assert_eq!(recorder.seen, Some(at(START)));
    assert!(meeting.folder.join(RECORDING_MARKER).is_file());
    // Read back the same, by this Mac and by the other one.
    assert_eq!(air.meeting(&meeting.id).unwrap(), meeting);
    let studio = open(&dir, studio());
    assert_eq!(
        studio.meeting(&meeting.id).unwrap().recorder,
        Some(recorder)
    );
    assert!(!air.recording_elsewhere(&meeting));
    assert!(studio.recording_elsewhere(&meeting));
}

#[test]
fn launch_recovery_on_another_mac_leaves_a_live_recording_alone() {
    let dir = root();
    let air = open(&dir, air());
    let meeting = create(&air);
    record(&air, &meeting.id);
    let before = snapshot(&meeting.folder);

    let studio = open(&dir, studio());
    let report = studio.recover().unwrap();

    assert!(report.nothing_to_do());
    assert_eq!(report.elsewhere.len(), 1);
    assert_eq!(report.elsewhere[0].id, meeting.id);
    // Not a byte changed: the transcript is still in arrival order.
    assert_eq!(snapshot(&meeting.folder), before);
    let listed = studio.list_meetings().unwrap().meetings;
    assert_eq!(listed[0].status, MeetingStatus::Recording);
    assert_eq!(listed[0].recorder.as_ref().unwrap().name, "MacBook Air");
}

#[test]
fn the_mac_that_crashed_recovers_its_own_meeting_when_it_starts_again() {
    let dir = root();
    let air = open(&dir, air());
    let meeting = create(&air);
    record(&air, &meeting.id);
    drop(air);

    let air = open(&dir, self::air());
    let report = air.recover().unwrap();

    assert_eq!(report.recovered.len(), 1);
    assert!(report.elsewhere.is_empty());
    let recovered = &report.recovered[0].meeting;
    assert_eq!(recovered.status, MeetingStatus::Interrupted);
    assert_eq!(recovered.duration_secs, Some(5));
    assert_eq!(recovered.recorder, None);
    assert!(!meeting.folder.join(RECORDING_MARKER).exists());
    assert_eq!(
        fs::read_to_string(meeting.transcript_path()).unwrap(),
        "[00:00:01] Me: first\n[00:00:05] Them: second\n"
    );
}

#[test]
fn a_recording_with_no_marker_is_recovered_as_before() {
    // Started by a version from before the marker, on any Mac.
    let dir = root();
    let meeting = create(&open(&dir, air()));
    fs::remove_file(meeting.folder.join(RECORDING_MARKER)).unwrap();

    let studio = open(&dir, studio());
    let report = studio.recover().unwrap();

    assert_eq!(report.recovered.len(), 1);
    assert_eq!(
        studio.meeting(&meeting.id).unwrap().status,
        MeetingStatus::Interrupted
    );
}

#[test]
fn a_marker_that_cannot_be_read_counts_as_another_mac() {
    let dir = root();
    let studio = open(&dir, studio());
    let meeting = create(&studio);
    fs::write(meeting.folder.join(RECORDING_MARKER), "{half a fil").unwrap();
    drop(studio);

    let studio = open(&dir, self::studio());
    let report = studio.recover().unwrap();

    assert!(report.recovered.is_empty());
    assert_eq!(report.elsewhere.len(), 1);
    let recorder = report.elsewhere[0].recorder.clone().unwrap();
    assert_eq!((recorder.device.as_str(), recorder.seen), ("", None));
    // It is quiet, so the user can close it at once.
    studio.mark_interrupted(&meeting.id, after(0)).unwrap();
}

#[test]
fn another_macs_recording_is_read_only_here() {
    let dir = root();
    let air = open(&dir, air());
    let meeting = create(&air);
    air.save_notes_at(&meeting.id, "- from the Air\n", 1_000)
        .unwrap();
    let before = snapshot(&meeting.folder);
    let studio = open(&dir, studio());
    let id = &meeting.id;

    let refusals = [
        studio.save_notes(id, "- from the Studio\n").unwrap_err(),
        studio
            .save_notes_at(id, "- from the Studio\n", 2_000)
            .unwrap_err(),
        studio.rename_meeting(id, "Standup").unwrap_err(),
        studio.finish_meeting(id, 60).unwrap_err(),
        studio.transcript_writer(id).unwrap_err(),
        studio.finalize_transcript(id).unwrap_err(),
        studio.touch_recording(id, after(10)).unwrap_err(),
    ];
    for err in &refusals {
        assert!(is_elsewhere(err, "MacBook Air"), "{err:?}");
    }
    assert_eq!(
        refusals[0].to_string(),
        format!("meeting {id} is being recorded on MacBook Air")
    );
    // These were refused for any recording meeting already.
    assert!(matches!(
        studio.write_enhancement(id, &enhanced_run()).unwrap_err(),
        Error::Recording { .. }
    ));
    studio.create_collection("Acme").unwrap();
    assert!(matches!(
        studio.move_meeting(id, Some("Acme")).unwrap_err(),
        Error::Recording { .. }
    ));
    assert_eq!(snapshot(&meeting.folder), before);

    // Reading is fine.
    assert_eq!(studio.notes(id).unwrap(), "- from the Air\n");
    // And the Mac recording it carries on as usual.
    air.save_notes_at(id, "- from the Air\n- more\n", 3_000)
        .unwrap();
    air.finish_meeting(id, 60).unwrap();
    assert!(!meeting.folder.join(RECORDING_MARKER).exists());
    // Once finished, it is an ordinary meeting on both.
    studio.save_notes(id, "- from the Studio\n").unwrap();
}

fn enhanced_run() -> mneme_store::EnhancedRun {
    mneme_store::EnhancedRun {
        body: "# Notes\n".to_owned(),
        generated_at: at(START),
        source: mneme_store::NotesSourceKind::List,
        model: "m".to_owned(),
        ran_on: mneme_store::RanOn::ThisMac,
        prompt_version: 1,
        source_hash: "sha256:0".to_owned(),
        suggested_title: None,
        replace_edited: false,
    }
}

#[test]
fn touching_a_recording_moves_its_last_seen_time() {
    let dir = root();
    let air = open(&dir, air());
    let meeting = create(&air);

    air.touch_recording(&meeting.id, after(30)).unwrap();

    let studio = open(&dir, studio());
    let recorder = studio.meeting(&meeting.id).unwrap().recorder.unwrap();
    assert_eq!(recorder.seen, Some(after(30)));
    assert!(!recorder.is_quiet(after(30 + QUIET_AFTER_SECS - 1)));
    assert!(recorder.is_quiet(after(30 + QUIET_AFTER_SECS)));

    // Only the store that is recording it touches it.
    air.finish_meeting(&meeting.id, 60).unwrap();
    assert!(matches!(
        air.touch_recording(&meeting.id, after(60)).unwrap_err(),
        Error::NotRecording { .. }
    ));
    assert!(!meeting.folder.join(RECORDING_MARKER).exists());
}

#[test]
fn a_quiet_recording_on_another_mac_can_be_marked_interrupted() {
    let dir = root();
    let air = open(&dir, air());
    let meeting = create(&air);
    record(&air, &meeting.id);
    air.touch_recording(&meeting.id, after(60)).unwrap();
    // The Air's battery dies here.
    drop(air);
    let studio = open(&dir, studio());

    // Heard from less than five minutes ago: still recording, as far as
    // anyone can tell.
    let err = studio
        .mark_interrupted(&meeting.id, after(60 + QUIET_AFTER_SECS - 1))
        .unwrap_err();
    assert!(is_elsewhere(&err, "MacBook Air"), "{err:?}");
    assert_eq!(
        studio.meeting(&meeting.id).unwrap().status,
        MeetingStatus::Recording
    );

    let recovered = studio
        .mark_interrupted(&meeting.id, after(60 + QUIET_AFTER_SECS))
        .unwrap();

    assert_eq!(recovered.meeting.status, MeetingStatus::Interrupted);
    assert_eq!(recovered.meeting.duration_secs, Some(5));
    assert_eq!(recovered.transcript.lines, 2);
    assert!(!meeting.folder.join(RECORDING_MARKER).exists());
    // Editable here now.
    studio.save_notes(&meeting.id, "- picked up\n").unwrap();

    // The Air comes back later: its recovery has nothing to do, and its
    // late heartbeat is refused rather than bringing the marker back.
    let air = open(&dir, self::air());
    assert!(air.recover().unwrap().nothing_to_do());
    assert!(matches!(
        air.touch_recording(&meeting.id, after(1_000)).unwrap_err(),
        Error::NotRecording { .. }
    ));
}

#[test]
fn mark_interrupted_refuses_what_is_not_a_dead_recording() {
    let dir = root();
    let air = open(&dir, air());

    // This store's own live recording.
    let live = create(&air);
    assert!(matches!(
        air.mark_interrupted(&live.id, after(3_600)).unwrap_err(),
        Error::Recording { .. }
    ));

    // A finished meeting.
    air.finish_meeting(&live.id, 60).unwrap();
    assert!(matches!(
        air.mark_interrupted(&live.id, after(3_600)).unwrap_err(),
        Error::NotRecording { .. }
    ));
}

#[test]
fn mark_interrupted_closes_this_macs_own_leftover_at_any_time() {
    // Launch recovery could not close it (say the disk was full); the user
    // can still close it from the meeting.
    let dir = root();
    let meeting = create(&open(&dir, air()));
    let air = open(&dir, self::air());

    let recovered = air.mark_interrupted(&meeting.id, after(1)).unwrap();

    assert_eq!(recovered.meeting.status, MeetingStatus::Interrupted);
}

#[test]
fn each_mac_keeps_one_device_id_in_its_settings() {
    let dir = root();
    let path = dir.path().join("settings.json");
    let (settings, _) = SettingsStore::open(&path, dir.path().join("Mneme")).unwrap();

    let id = settings.device_id().unwrap();

    assert_eq!(id.len(), 36);
    assert_eq!(settings.device_id().unwrap(), id);
    // Kept in the file, so the next launch has the same one.
    let (reopened, warnings) = SettingsStore::open(&path, dir.path().join("Mneme")).unwrap();
    assert!(warnings.is_empty());
    assert_eq!(reopened.device_id().unwrap(), id);
    // And it is not one of the settings the window sees or patches.
    let text = fs::read_to_string(&path).unwrap();
    assert!(text.contains(&format!("\"deviceId\": \"{id}\"")), "{text}");

    // A value that is not a usable id is replaced.
    for bad in ["\"\"", "42", "\"   \"", "\"a\\nb\""] {
        fs::write(&path, format!("{{\"deviceId\": {bad}}}")).unwrap();
        let (settings, _) = SettingsStore::open(&path, dir.path().join("Mneme")).unwrap();
        let fresh = settings.device_id().unwrap();
        assert_eq!(fresh.len(), 36, "{bad}");
        assert_ne!(fresh, id);
    }
}
