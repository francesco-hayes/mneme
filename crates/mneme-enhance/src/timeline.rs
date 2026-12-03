//! When each note line was first typed (PRD 07, "What goes into the model").
//!
//! A line's time is the earliest timeline entry whose text equals the final
//! line or is a prefix of it, so a line that grew across autosaves (`- ask`,
//! `- ask Ana`, …) counts from its first draft. Lines typed after the meeting
//! have no entry and so no time.
//!
//! Two refinements of that rule, both for cases it leaves open:
//!
//! - **Copies of a line.** The store records one entry per copy typed, so the
//!   second copy of `- follow up` has an entry of its own. The n-th copy in
//!   the notes (n > 1) takes the n-th entry equal to it, when there is one;
//!   otherwise it falls back to the rule, like the first copy.
//! - **Prefixes with no words.** An entry such as `-` or `- [ ]` (an autosave
//!   right after a bullet was started) is a prefix of nearly every line, so it
//!   would date unrelated lines to whenever the first bullet was begun. An
//!   entry counts as a prefix only if it has a letter or digit; as an exact
//!   match it always counts.

use std::collections::HashMap;

use crate::input::TimelineEntry;

/// One line of the notes body with the time it was first typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteLine {
    /// The line as it is in the notes, untrimmed.
    pub text: String,
    /// Meeting time in milliseconds, or `None` for a blank line or a line
    /// with no timeline entry.
    pub time_ms: Option<u64>,
}

/// Every line of `body`, blank ones included, with its time from `timeline`.
pub fn note_lines(body: &str, timeline: &[TimelineEntry]) -> Vec<NoteLine> {
    // Entries in time order; equal times keep file order.
    let mut entries: Vec<&TimelineEntry> = timeline.iter().collect();
    entries.sort_by_key(|entry| entry.time_ms);

    let mut copies_seen: HashMap<&str, usize> = HashMap::new();
    body.lines()
        .map(|line| {
            let key = line.trim();
            if key.is_empty() {
                return NoteLine {
                    text: line.to_owned(),
                    time_ms: None,
                };
            }
            let copy = copies_seen.entry(key).or_default();
            let nth = *copy;
            *copy += 1;
            NoteLine {
                text: line.to_owned(),
                time_ms: line_time(key, nth, &entries),
            }
        })
        .collect()
}

/// The time of the `nth` (from 0) copy of the trimmed line `key`, with
/// `entries` in time order.
fn line_time(key: &str, nth: usize, entries: &[&TimelineEntry]) -> Option<u64> {
    if nth > 0
        && let Some(entry) = entries.iter().filter(|e| e.text == key).nth(nth)
    {
        return Some(entry.time_ms);
    }
    entries
        .iter()
        .find(|e| e.text == key || (key.starts_with(e.text.as_str()) && has_word(&e.text)))
        .map(|e| e.time_ms)
}

fn has_word(text: &str) -> bool {
    text.chars().any(char::is_alphanumeric)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(secs: u64, text: &str) -> TimelineEntry {
        TimelineEntry::new(secs * 1000, text)
    }

    fn times(body: &str, timeline: &[TimelineEntry]) -> Vec<Option<u64>> {
        note_lines(body, timeline)
            .iter()
            .map(|l| l.time_ms.map(|ms| ms / 1000))
            .collect()
    }

    #[test]
    fn a_line_that_grew_across_saves_counts_from_its_first_draft() {
        let timeline = [
            entry(100, "- ask"),
            entry(105, "- ask Ana"),
            entry(110, "- ask Ana about the API"),
        ];
        assert_eq!(times("- ask Ana about the API", &timeline), [Some(100)]);
    }

    #[test]
    fn the_earliest_entry_wins_even_when_it_is_later_in_the_file() {
        // Entries are append-only, but a clock step or a merge could put
        // them out of order; time decides, not position.
        let timeline = [entry(200, "- budget review"), entry(150, "- budget")];
        assert_eq!(times("- budget review", &timeline), [Some(150)]);
    }

    #[test]
    fn a_line_edited_in_the_middle() {
        // Drafted during the meeting, then edited in the middle: the first
        // draft is still a prefix, so the line keeps its time.
        let timeline = [entry(60, "- ask"), entry(64, "- ask Ana about the API")];
        assert_eq!(times("- ask Bob about the API", &timeline), [Some(60)]);

        // Pasted whole (one entry), then edited in the middle after the
        // meeting: no entry is equal or a prefix, so there is no time.
        let timeline = [entry(64, "- ask Ana about the API")];
        assert_eq!(times("- ask Bob about the API", &timeline), [None]);

        // Edited in the middle while recording: the edited text is its own
        // entry.
        let timeline = [
            entry(64, "- ask Ana about the API"),
            entry(300, "- ask Bob about the API"),
        ];
        assert_eq!(times("- ask Bob about the API", &timeline), [Some(300)]);
    }

    #[test]
    fn a_line_typed_after_the_meeting_has_no_time() {
        let timeline = [entry(10, "# Standup")];
        assert_eq!(
            times("# Standup\n\n- written afterwards", &timeline),
            [Some(10), None, None]
        );
    }

    #[test]
    fn duplicate_lines_take_their_own_entries_when_there_are_some() {
        let timeline = [
            entry(30, "- follow up"),
            entry(400, "- other"),
            entry(900, "- follow up"),
        ];
        assert_eq!(
            times(
                "- follow up\n- other\n  - follow up  \n- follow up",
                &timeline
            ),
            // The third copy has no entry of its own: earliest, by the rule.
            [Some(30), Some(400), Some(900), Some(30)]
        );
    }

    #[test]
    fn a_wordless_entry_is_not_a_prefix_of_other_lines() {
        let timeline = [entry(5, "-"), entry(500, "- late line")];
        assert_eq!(times("- late line\n-", &timeline), [Some(500), Some(5)]);
    }

    #[test]
    fn no_timeline_means_no_times_and_blank_lines_never_have_one() {
        assert_eq!(times("# A\n\n- b\n", &[]), [None, None, None]);
        assert_eq!(times("", &[entry(1, "x")]), Vec::<Option<u64>>::new());
    }
}
