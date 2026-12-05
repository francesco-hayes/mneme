//! Opening the files inside a meeting folder: `notes.md`, `transcript.md`,
//! `notes-timeline.jsonl` and `enhanced.md`.
//!
//! The scan already skips a meeting folder that is a symbolic link. The
//! files inside a folder get the same rule here: a link is never followed,
//! and anything that is not a plain file is refused. Without it, a link put
//! into a synced meetings folder could make the app read a file from
//! elsewhere on the Mac and copy it into the folder (the transcript sort at
//! recovery does that), or append notes and transcript lines to it.
//!
//! Reads also have a size limit, so a huge file, or a link to an endless
//! device, cannot hang the scan at launch or use up memory.

use std::fs::{File, OpenOptions};
use std::io::{self, Read};
use std::path::Path;

/// The largest meeting file read. An eight-hour transcript is well under a
/// megabyte, so this only stops a file that is not a meeting file at all.
pub const MAX_MEETING_FILE_BYTES: u64 = 64 * 1024 * 1024;

/// Reads a meeting file, with the rules in the module docs. A missing file
/// is the usual `NotFound` error; a link, a folder, a device or a file over
/// [`MAX_MEETING_FILE_BYTES`] is an `InvalidData` error that says so.
pub fn read_meeting_file(path: &Path) -> io::Result<Vec<u8>> {
    let file = open_plain_file(path, OpenOptions::new().read(true))?;
    let len = file.metadata()?.len();
    if len > MAX_MEETING_FILE_BYTES {
        return Err(too_large());
    }
    let mut bytes = Vec::with_capacity(len as usize);
    // The file can grow after the check; never read past the limit.
    file.take(MAX_MEETING_FILE_BYTES + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > MAX_MEETING_FILE_BYTES {
        return Err(too_large());
    }
    Ok(bytes)
}

/// [`read_meeting_file`] for a file that must be UTF-8 text.
pub fn read_meeting_text(path: &Path) -> io::Result<String> {
    String::from_utf8(read_meeting_file(path)?)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "the file is not UTF-8 text"))
}

/// Opens `path` with `options` without following a link at the last
/// component, and makes sure what was opened is a plain file.
///
/// The open does not block on a named pipe, so a pipe planted under a
/// meeting file's name is refused instead of hanging the caller.
pub(crate) fn open_plain_file(path: &Path, options: &mut OpenOptions) -> io::Result<File> {
    no_follow(options);
    let file = match options.open(path) {
        Ok(file) => file,
        Err(err) => {
            // O_NOFOLLOW on a link fails with ELOOP, which reads as "too many
            // levels of symbolic links". Say what really happened.
            if is_link(path) {
                return Err(not_plain("it is a symbolic link"));
            }
            return Err(err);
        }
    };
    if !file.metadata()?.is_file() {
        return Err(not_plain("it is not a plain file"));
    }
    Ok(file)
}

#[cfg(unix)]
fn no_follow(options: &mut OpenOptions) {
    use std::os::unix::fs::OpenOptionsExt;
    options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
}

#[cfg(not(unix))]
fn no_follow(_options: &mut OpenOptions) {}

fn is_link(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

fn not_plain(why: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("Mneme only opens plain files in a meeting folder, and {why}"),
    )
}

fn too_large() -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "the file is over {} MB, too large to be a meeting file",
            MAX_MEETING_FILE_BYTES / (1024 * 1024)
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_plain_file_is_read() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("notes.md");
        fs::write(&path, "hello\n").unwrap();
        assert_eq!(read_meeting_text(&path).unwrap(), "hello\n");
    }

    #[test]
    fn a_missing_file_is_not_found() {
        let dir = tempfile::tempdir().unwrap();
        let err = read_meeting_file(&dir.path().join("nothing")).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::NotFound);
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_refused_and_its_target_is_not_read() {
        let dir = tempfile::tempdir().unwrap();
        let secret = dir.path().join("secret.txt");
        fs::write(&secret, "key=a\n").unwrap();
        let link = dir.path().join("transcript.md");
        std::os::unix::fs::symlink(&secret, &link).unwrap();

        let err = read_meeting_file(&link).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
        assert!(err.to_string().contains("symbolic link"), "{err}");
    }

    #[cfg(unix)]
    #[test]
    fn a_dangling_link_is_refused_and_nothing_is_created() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("new.txt");
        let link = dir.path().join("notes-timeline.jsonl");
        std::os::unix::fs::symlink(&target, &link).unwrap();

        let err = open_plain_file(&link, OpenOptions::new().append(true).create(true)).unwrap_err();
        assert!(err.to_string().contains("symbolic link"), "{err}");
        assert!(!target.exists());
    }

    #[test]
    fn a_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let err = read_meeting_file(dir.path()).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::InvalidData);
    }

    #[cfg(unix)]
    #[test]
    fn a_named_pipe_is_refused_without_blocking() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("transcript.md");
        let c_path = std::ffi::CString::new(pipe.as_os_str().as_encoded_bytes()).unwrap();
        // SAFETY: a valid NUL-terminated path and a plain mode.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);

        let err = read_meeting_file(&pipe).unwrap_err();
        assert!(err.to_string().contains("not a plain file"), "{err}");
    }

    #[test]
    fn a_file_over_the_limit_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("transcript.md");
        let file = File::create(&path).unwrap();
        // Sparse: takes no disk space.
        file.set_len(MAX_MEETING_FILE_BYTES + 1).unwrap();

        let err = read_meeting_file(&path).unwrap_err();
        assert!(err.to_string().contains("too large"), "{err}");
    }
}
