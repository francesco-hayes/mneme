//! A meeting's files as this crate reads them: the transcript and the note
//! timeline, parsed from strings (formats in `prds/04-storage.md`). Nothing
//! here touches the disk; the caller reads the files.

use mneme_core::{Speaker, format_timestamp, parse_timestamp};
use serde::Deserialize;

/// The text of the line written in place of audio the transcriber failed
/// on: `[00:01:23] Me: [not transcribed]`. The same text as
/// `mneme_pipeline::NOT_TRANSCRIBED`, which this crate does not depend on.
pub const NOT_TRANSCRIBED: &str = "[not transcribed]";

/// One line of `transcript.md`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TranscriptLine {
    /// Meeting time the line starts at, in milliseconds.
    pub time_ms: u64,
    pub speaker: Speaker,
    pub text: String,
}

impl TranscriptLine {
    pub fn new(time_ms: u64, speaker: Speaker, text: impl Into<String>) -> Self {
        Self {
            time_ms,
            speaker,
            text: text.into(),
        }
    }

    /// Whether this is a gap marker: audio that was not transcribed.
    pub fn is_gap(&self) -> bool {
        self.text.trim() == NOT_TRANSCRIBED
    }

    /// The line as it is in the file and in the prompt:
    /// `[hh:mm:ss] Me: text`.
    pub fn format(&self) -> String {
        format!(
            "[{}] {}: {}",
            format_timestamp(self.time_ms),
            self.speaker,
            self.text
        )
    }
}

/// Parses the contents of `transcript.md`.
///
/// Lines that are not `[hh:mm:ss] Me|Them: text` are skipped, as the store's
/// parser does. The result is sorted by time (stably, so equal times keep
/// file order): a meeting that was interrupted before the sort at stop can
/// have lines out of order.
pub fn parse_transcript(text: &str) -> Vec<TranscriptLine> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut lines: Vec<TranscriptLine> = text.lines().filter_map(parse_transcript_line).collect();
    lines.sort_by_key(|line| line.time_ms);
    lines
}

fn parse_transcript_line(line: &str) -> Option<TranscriptLine> {
    let (timestamp, rest) = line.strip_prefix('[')?.split_once("] ")?;
    let time_ms = parse_timestamp(timestamp).ok()?;
    let (speaker, text) = rest.split_once(": ")?;
    let speaker = speaker.parse().ok()?;
    if text.trim().is_empty() {
        return None;
    }
    Some(TranscriptLine::new(time_ms, speaker, text))
}

/// One line of `notes-timeline.jsonl`: a note line's text as it was saved,
/// and when.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimelineEntry {
    /// Meeting time of the save, in milliseconds, on the transcript's clock.
    pub time_ms: u64,
    /// The line as saved, trimmed.
    pub text: String,
}

impl TimelineEntry {
    pub fn new(time_ms: u64, text: impl Into<String>) -> Self {
        Self {
            time_ms,
            text: text.into(),
        }
    }
}

#[derive(Deserialize)]
struct RawEntry {
    t: String,
    text: String,
}

/// Parses the contents of `notes-timeline.jsonl`, in file order. Lines that
/// are not a valid entry (a line cut off by a crash, say) are skipped.
pub fn parse_timeline(text: &str) -> Vec<TimelineEntry> {
    text.lines()
        .filter_map(|line| {
            let raw: RawEntry = serde_json::from_str(line).ok()?;
            let time_ms = parse_timestamp(&raw.t).ok()?;
            let text = raw.text.trim();
            (!text.is_empty()).then(|| TimelineEntry::new(time_ms, text))
        })
        .collect()
}

/// Everything `enhance` needs about one meeting.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MeetingInput {
    pub title: String,
    /// The meeting date as it should read in the prompt.
    pub date: String,
    /// The notes body of `notes.md`, without frontmatter.
    pub notes: String,
    /// The transcript lines, in time order.
    pub transcript: Vec<TranscriptLine>,
    /// The note timeline, in file order. Empty when there is none.
    pub timeline: Vec<TimelineEntry>,
    /// The name of the folder (collection) the meeting is in, such as
    /// "Acme" or "Design team": context for the model to name the other
    /// side. `None` for a meeting in no folder. Only the name is sent, never
    /// a path (PRD 07).
    pub folder: Option<String>,
}

/// What the prompt calls the other side. Version 3 used the folder's name,
/// which read wrongly when a folder is a topic ("You met with Budget").
pub const THEY: &str = "They";

/// What the prompt says for a meeting in no folder.
pub const NO_FOLDER: &str = "(none)";

/// The longest folder name sent, in characters.
pub const FOLDER_MAX_CHARS: usize = 40;

impl MeetingInput {
    /// Builds the input from the files' contents: the notes body (without
    /// frontmatter), `transcript.md` and `notes-timeline.jsonl` (empty when
    /// the file is missing).
    pub fn from_files(
        title: impl Into<String>,
        date: impl Into<String>,
        notes_body: impl Into<String>,
        transcript: &str,
        timeline: &str,
    ) -> Self {
        Self {
            title: title.into(),
            date: date.into(),
            notes: notes_body.into(),
            transcript: parse_transcript(transcript),
            timeline: parse_timeline(timeline),
            folder: None,
        }
    }

    /// The same input in the folder `name`.
    pub fn with_folder(mut self, name: Option<impl Into<String>>) -> Self {
        self.folder = name.map(Into::into);
        self
    }

    /// The folder's name as the prompt gives it: on one line, spaces
    /// collapsed, cut to [`FOLDER_MAX_CHARS`]; [`NO_FOLDER`] when there is
    /// none.
    pub fn folder_for_prompt(&self) -> String {
        let cleaned = self
            .folder
            .as_deref()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let cut: String = cleaned.chars().take(FOLDER_MAX_CHARS).collect();
        if cut.trim().is_empty() {
            NO_FOLDER.to_owned()
        } else {
            cut.trim().to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_folder_is_sent_as_one_short_line() {
        let input = |name: Option<&str>| MeetingInput::default().with_folder(name);
        assert_eq!(input(None).folder_for_prompt(), "(none)");
        assert_eq!(input(Some("Acme")).folder_for_prompt(), "Acme");
        assert_eq!(
            input(Some("  Acme \n Corp ")).folder_for_prompt(),
            "Acme Corp"
        );
        assert_eq!(input(Some("   ")).folder_for_prompt(), "(none)");
        assert_eq!(
            input(Some(&"x".repeat(60))).folder_for_prompt(),
            "x".repeat(40)
        );
    }

    #[test]
    fn transcript_lines_parse_and_sort_and_bad_lines_are_skipped() {
        let text = "\u{feff}[00:00:09] Them: Second.\n\
                    not a line\n\
                    [00:00:03] Me: First.\r\n\
                    [00:00:09] Me: Same second, later in the file.\n\
                    [00:00:10] Nobody: Unknown speaker.\n\
                    [0:00:11] Me: Bad time.\n\
                    [00:00:12] Me:   \n\
                    [00:00:13] Me: [not transcribed]\n";
        let lines = parse_transcript(text);
        let got: Vec<(u64, &str)> = lines.iter().map(|l| (l.time_ms, l.text.as_str())).collect();
        assert_eq!(
            got,
            [
                (3_000, "First."),
                (9_000, "Second."),
                (9_000, "Same second, later in the file."),
                (13_000, "[not transcribed]"),
            ]
        );
        assert!(lines[3].is_gap());
        assert_eq!(lines[0].format(), "[00:00:03] Me: First.");
    }

    #[test]
    fn timeline_entries_parse_in_file_order_and_bad_lines_are_skipped() {
        let text = "{\"t\":\"00:04:12\",\"text\":\"- ask Ana\"}\n\
                    {\"t\":\"00:01:00\",\"text\":\"# Agenda\"}\n\
                    {\"t\":\"00:05:00\",\"text\":\"- cut off\n\
                    {\"t\":\"bad\",\"text\":\"x\"}\n\
                    {\"t\":\"00:06:00\",\"text\":\"  padded \\\"quoted\\\"  \"}\n";
        assert_eq!(
            parse_timeline(text),
            [
                TimelineEntry::new(252_000, "- ask Ana"),
                TimelineEntry::new(60_000, "# Agenda"),
                TimelineEntry::new(360_000, "padded \"quoted\""),
            ]
        );
    }
}
