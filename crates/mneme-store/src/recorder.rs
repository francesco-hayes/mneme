//! Which Mac is recording a meeting (PRD 08, issue 058).
//!
//! A meetings root can be in a folder that iCloud Drive or Dropbox keeps in
//! step between Macs. Then `status: recording` in a `notes.md` no longer
//! means "this app was recording it when it stopped": another Mac may be
//! recording it right now. So while a meeting records, its folder holds a
//! hidden file that says which Mac is recording it and when it was last
//! heard from:
//!
//! ```text
//! .recording   {"device":"<uuid>","name":"MacBook Air","seen":"2026-12-16T09:30:00+00:00"}
//! ```
//!
//! It is written with the meeting's other files when the meeting is
//! created, rewritten every [`MARKER_INTERVAL`] by the app while it records
//! ([`Store::touch_recording`]), and deleted when the meeting is closed. The
//! frontmatter is not used for this, so a provider is not handed a new
//! `notes.md` every half minute.
//!
//! A meeting is recording **on another Mac** when its status is `recording`,
//! its marker names a device other than the store's, and the store did not
//! create it in this run ([`Store::recording_elsewhere`]). Such a meeting is
//! never recovered at launch and its files are not written: every call that
//! would change it fails with [`Error::RecordingElsewhere`]. Once the marker
//! has been quiet for [`QUIET_AFTER_SECS`], the user can close it from this
//! Mac with [`Store::mark_interrupted`]. Nothing closes it by itself: a Mac
//! that is asleep, offline or slow to sync looks the same as one that
//! crashed.
//!
//! A meeting that is `recording` with no marker at all was started by a
//! version of Mneme from before the marker, or lost it; it is treated as
//! this Mac's, as every meeting was before.
//!
//! [`Error::RecordingElsewhere`]: crate::Error::RecordingElsewhere

use std::fs;
use std::io;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::meeting::{MeetingId, MeetingStatus, MeetingSummary};
use crate::meeting_file::read_meeting_file;
use crate::recovery::RecoveredMeeting;
use crate::safe_write::safe_write;
use crate::store::{Store, load};
use crate::time::StartTime;

/// The hidden file in a meeting folder that says which Mac is recording it.
pub const RECORDING_MARKER: &str = ".recording";

/// How often the Mac recording a meeting rewrites its marker.
pub const MARKER_INTERVAL: Duration = Duration::from_secs(30);

/// How long a marker can go without being rewritten before the recording
/// counts as quiet, and another Mac may offer to mark it interrupted.
pub const QUIET_AFTER_SECS: i64 = 5 * 60;

/// The largest marker read. A real one is about 120 bytes.
const MAX_MARKER_BYTES: usize = 4096;

/// This Mac, as a store writes it into the marker of a meeting it records.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Device {
    /// A random id this Mac keeps in its settings. Never taken from the
    /// hardware.
    pub id: String,
    /// The Mac's name as the user sees it, such as `MacBook Air`. Only for
    /// display; may be empty.
    pub name: String,
}

impl Device {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
        }
    }
}

impl Default for Device {
    /// The device every store opened with [`Store::open`] runs as: id
    /// `this-mac`, no name. Two such stores on one root are the same Mac,
    /// which is what a relaunch is. The app opens its store with
    /// [`Store::open_as`] and its own id.
    fn default() -> Self {
        Self::new("this-mac", "")
    }
}

/// What a meeting's marker says: which Mac is recording it, and when that
/// Mac last rewrote the marker.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Recorder {
    /// The recording Mac's device id. Empty when the marker could not be
    /// read, which never matches a store's own id.
    pub device: String,
    /// The recording Mac's name; empty when unknown.
    pub name: String,
    /// When the marker was last written. `None` when it could not be read.
    pub seen: Option<StartTime>,
}

impl Recorder {
    /// Whether the recording Mac has been quiet for [`QUIET_AFTER_SECS`] or
    /// more at `now`. A marker that could not be read is quiet. A `seen` in
    /// the future (the other Mac's clock is ahead) is not.
    pub fn is_quiet(&self, now: StartTime) -> bool {
        self.seen.is_none_or(|seen| {
            now.unix_seconds().saturating_sub(seen.unix_seconds()) >= QUIET_AFTER_SECS
        })
    }

    /// Stands for a marker that is there but could not be read.
    fn unreadable() -> Self {
        Self {
            device: String::new(),
            name: String::new(),
            seen: None,
        }
    }
}

/// The marker as it is in the file.
#[derive(Serialize, Deserialize)]
struct MarkerFile {
    device: String,
    #[serde(default)]
    name: String,
    seen: String,
}

/// Reads the marker in `folder`. `None` when there is none; a marker that
/// is there but cannot be read or understood stands for an unknown Mac
/// whose recording is quiet.
pub(crate) fn read_marker(folder: &Path) -> Option<Recorder> {
    let bytes = match read_meeting_file(&folder.join(RECORDING_MARKER)) {
        Ok(bytes) => bytes,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return None,
        Err(_) => return Some(Recorder::unreadable()),
    };
    if bytes.len() > MAX_MARKER_BYTES {
        return Some(Recorder::unreadable());
    }
    let Ok(marker) = serde_json::from_slice::<MarkerFile>(&bytes) else {
        return Some(Recorder::unreadable());
    };
    Some(Recorder {
        seen: StartTime::parse_rfc3339(&marker.seen).ok(),
        device: marker.device,
        name: marker.name,
    })
}

/// Writes the marker in `folder` for `device`, seen at `now`, through the
/// safe write.
pub(crate) fn write_marker(folder: &Path, device: &Device, now: StartTime) -> Result<Recorder> {
    let marker = MarkerFile {
        device: device.id.clone(),
        name: device.name.clone(),
        seen: now.to_rfc3339(),
    };
    let path = folder.join(RECORDING_MARKER);
    let mut text = serde_json::to_string(&marker).map_err(|err| Error::io(&path, err.into()))?;
    text.push('\n');
    safe_write(&path, text.as_bytes()).map_err(|err| Error::io(&path, err))?;
    Ok(Recorder {
        device: marker.device,
        name: marker.name,
        seen: Some(now),
    })
}

/// Deletes the marker in `folder`. Best effort: one that stays behind is
/// read only while the meeting is `recording`, which it no longer is.
pub(crate) fn remove_marker(folder: &Path) {
    let _ = fs::remove_file(folder.join(RECORDING_MARKER));
}

impl Store {
    /// Whether another Mac is recording this meeting: it is `recording`,
    /// this store did not create it, and its marker names another device
    /// (or cannot be read). Such a meeting is read-only here.
    ///
    /// `summary` should be fresh from [`meeting`](Self::meeting) or a list.
    pub fn recording_elsewhere(&self, summary: &MeetingSummary) -> bool {
        summary.status == MeetingStatus::Recording
            && !self.created_here(&summary.id)
            && summary
                .recorder
                .as_ref()
                .is_some_and(|recorder| recorder.device != self.device().id)
    }

    /// Fails with [`Error::RecordingElsewhere`] for a meeting that another
    /// Mac is recording.
    pub(crate) fn refuse_elsewhere(&self, summary: &MeetingSummary) -> Result<()> {
        if !self.recording_elsewhere(summary) {
            return Ok(());
        }
        Err(Error::RecordingElsewhere {
            id: summary.id.clone(),
            name: summary
                .recorder
                .as_ref()
                .map(|recorder| recorder.name.clone())
                .unwrap_or_default(),
        })
    }

    /// [`refuse_elsewhere`](Self::refuse_elsewhere) for the meeting in
    /// `folder`. A `notes.md` whose frontmatter cannot be read is not
    /// refused here: the caller's own read reports it, as before.
    pub(crate) fn refuse_elsewhere_in(&self, folder: &Path) -> Result<()> {
        match load(folder) {
            Ok(open) => self.refuse_elsewhere(&open.summary),
            Err(_) => Ok(()),
        }
    }

    /// Rewrites the marker of a meeting this store is recording, seen at
    /// `now`. The app calls it every [`MARKER_INTERVAL`] while it records.
    ///
    /// Fails with [`Error::NotRecording`] when the meeting is no longer
    /// `recording` (another Mac marked it interrupted, say), and with
    /// [`Error::RecordingElsewhere`] when this store did not create it.
    /// Nothing is written then.
    pub fn touch_recording(&self, id: &MeetingId, now: StartTime) -> Result<()> {
        let _guard = self.lock();
        let folder = self.find_folder(id)?;
        let open = load(&folder)?;
        if open.summary.status != MeetingStatus::Recording {
            return Err(Error::NotRecording {
                id: open.summary.id,
                status: open.summary.status,
            });
        }
        if !self.created_here(id) {
            return Err(Error::RecordingElsewhere {
                id: open.summary.id,
                name: open
                    .summary
                    .recorder
                    .map(|recorder| recorder.name)
                    .unwrap_or_default(),
            });
        }
        write_marker(&folder, self.device(), now).map(|_| ())
    }

    /// Closes a meeting that another Mac was recording and has gone quiet,
    /// as launch recovery closes this Mac's own: the transcript is sorted,
    /// the duration set from its last line, the status set to `interrupted`
    /// and the marker removed. See [`recover`](Self::recover).
    ///
    /// Only for the user to choose, after they were told which Mac was
    /// recording it and when it was last heard from. `now` is the current
    /// time, to check that.
    ///
    /// # Errors
    ///
    /// Nothing is changed when the call fails:
    /// - [`Error::NotRecording`] when the meeting is not `recording`;
    /// - [`Error::Recording`] when this store is recording it now;
    /// - [`Error::RecordingElsewhere`] when its marker was rewritten less
    ///   than [`QUIET_AFTER_SECS`] before `now`: the other Mac is still
    ///   recording.
    ///
    /// A failure while closing it is returned as an error too; then the
    /// meeting may already have a sorted transcript, as in
    /// [`RecoveryFailure`](crate::RecoveryFailure).
    pub fn mark_interrupted(&self, id: &MeetingId, now: StartTime) -> Result<RecoveredMeeting> {
        let _guard = self.lock();
        let folder = self.find_folder(id)?;
        let open = load(&folder)?;
        if open.summary.status != MeetingStatus::Recording {
            return Err(Error::NotRecording {
                id: open.summary.id,
                status: open.summary.status,
            });
        }
        if self.created_here(id) {
            return Err(Error::Recording {
                id: open.summary.id,
            });
        }
        if let Some(recorder) = &open.summary.recorder
            && recorder.device != self.device().id
            && !recorder.is_quiet(now)
        {
            return Err(Error::RecordingElsewhere {
                id: open.summary.id.clone(),
                name: recorder.name.clone(),
            });
        }
        self.recover_one(open)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(s: &str) -> StartTime {
        s.parse().unwrap()
    }

    #[test]
    fn a_marker_reads_back_as_written() {
        let dir = tempfile::tempdir().unwrap();
        let device = Device::new("dev-1", "MacBook Air");

        let written = write_marker(dir.path(), &device, at("2026-12-16T09:30:00+01:00")).unwrap();

        assert_eq!(read_marker(dir.path()), Some(written.clone()));
        assert_eq!(written.device, "dev-1");
        assert_eq!(written.name, "MacBook Air");
        assert_eq!(
            fs::read_to_string(dir.path().join(RECORDING_MARKER)).unwrap(),
            "{\"device\":\"dev-1\",\"name\":\"MacBook Air\",\"seen\":\"2026-12-16T09:30:00+01:00\"}\n"
        );
    }

    #[test]
    fn no_marker_is_none_and_a_broken_one_is_an_unknown_quiet_mac() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read_marker(dir.path()), None);

        let now = at("2026-12-16T09:30:00+00:00");
        for broken in [
            "",
            "not json",
            "{\"name\":\"x\"}",
            "[1,2]",
            "{\"device\":7,\"seen\":\"x\"}",
        ] {
            fs::write(dir.path().join(RECORDING_MARKER), broken).unwrap();
            let recorder = read_marker(dir.path()).unwrap();
            assert_eq!(recorder.device, "", "{broken:?}");
            assert!(recorder.is_quiet(now), "{broken:?}");
        }

        // A readable marker with a time that cannot be read is quiet too,
        // but keeps its device.
        fs::write(
            dir.path().join(RECORDING_MARKER),
            "{\"device\":\"d\",\"seen\":\"yesterday\"}",
        )
        .unwrap();
        let recorder = read_marker(dir.path()).unwrap();
        assert_eq!(
            (recorder.device.as_str(), recorder.name.as_str()),
            ("d", "")
        );
        assert!(recorder.is_quiet(now));

        // So is one that is far too big to be a marker.
        fs::write(dir.path().join(RECORDING_MARKER), " ".repeat(10_000)).unwrap();
        assert_eq!(read_marker(dir.path()).unwrap().device, "");
    }

    #[test]
    fn a_recording_is_quiet_from_five_minutes_after_it_was_last_seen() {
        let recorder = Recorder {
            device: "d".to_owned(),
            name: String::new(),
            seen: Some(at("2026-12-16T09:30:00+00:00")),
        };

        assert!(!recorder.is_quiet(at("2026-12-16T09:30:00+00:00")));
        assert!(!recorder.is_quiet(at("2026-12-16T09:34:59+00:00")));
        assert!(recorder.is_quiet(at("2026-12-16T09:35:00+00:00")));
        // The same instant written in another offset.
        assert!(recorder.is_quiet(at("2026-12-16T10:35:00+01:00")));
        // A clock behind the other Mac's never makes it quiet.
        assert!(!recorder.is_quiet(at("2026-12-16T09:00:00+00:00")));
    }
}
