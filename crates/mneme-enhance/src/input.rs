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
    /// What to call the other side in the prompt: the name of the folder
    /// (collection) the meeting is in, such as "Acme" or "Acme". `None`
    /// for a meeting in no folder. Only the name is sent, never a path
    /// (PRD 07).
    pub other_side: Option<String>,
}

/// What the prompt calls the other side when the meeting is in no folder.
pub const THEM: &str = "Them";

/// The longest folder name used as the other side's label, in characters.
pub const OTHER_SIDE_MAX_CHARS: usize = 40;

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
            other_side: None,
        }
    }

    /// The same input with the other side named `name` (a folder name).
    pub fn with_other_side(mut self, name: Option<impl Into<String>>) -> Self {
        self.other_side = name.map(Into::into);
        self
    }

    /// The other side's label in the prompt: the folder name on one line,
    /// with spaces collapsed and `:` `[` `]` taken out (they would confuse
    /// the transcript's `[hh:mm:ss] Label:` form), cut to
    /// [`OTHER_SIDE_MAX_CHARS`]. [`THEM`] when there is no usable name, or
    /// when it would read as the user's own label.
    pub fn them(&self) -> String {
        let Some(name) = &self.other_side else {
            return THEM.to_owned();
        };
        let cleaned: String = name
            .chars()
            .map(|c| if matches!(c, ':' | '[' | ']') { ' ' } else { c })
            .collect::<String>()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let cut: String = cleaned.chars().take(OTHER_SIDE_MAX_CHARS).collect();
        let cut = cut.trim();
        if cut.is_empty() || ["you", "me"].contains(&cut.to_lowercase().as_str()) {
            THEM.to_owned()
        } else {
            cut.to_owned()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_other_side_is_the_folder_name_on_one_safe_line() {
        let input = |name: Option<&str>| MeetingInput::default().with_other_side(name);
        assert_eq!(input(None).them(), "Them");
        assert_eq!(input(Some("Acme")).them(), "Acme");
        assert_eq!(input(Some("  Acme \n Corp ")).them(), "Acme Corp");
        assert_eq!(input(Some("Q3: [draft]")).them(), "Q3 draft");
        assert_eq!(input(Some("   ")).them(), "Them");
        assert_eq!(input(Some("you")).them(), "Them");
        assert_eq!(input(Some("Me")).them(), "Them");
        assert_eq!(input(Some(&"x".repeat(60))).them(), "x".repeat(40));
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
