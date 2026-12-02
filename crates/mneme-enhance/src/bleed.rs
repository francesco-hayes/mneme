//! Speaker bleed: without headphones the microphone hears the call, so the
//! other side's words are transcribed twice, once as Them and once as Me. In
//! issue 037 a meeting where about a third of the long lines were bled made
//! Qwen3.5 4B copy the transcript out instead of writing notes.
//!
//! A line is bleed when all of these hold:
//!
//! - it has at least [`BLEED_MIN_WORDS`] words, so a short reply ("Yeah",
//!   "Sounds good") is never dropped, even when both sides say it;
//! - an earlier line from the other speaker starts at most
//!   [`BLEED_WINDOW_MS`] before it (and was not itself dropped);
//! - the two nearly repeat each other: their longest common run of words, in
//!   order, is at least 70% of the longer line; or the line is the shorter of
//!   the two, has at least six words, and 90% of it is in the other line (a
//!   bled sentence that the transcriber cut into a different segment).
//!
//! The first line is kept. Gap markers are never dropped and never compared.

use mneme_core::Speaker;

use crate::input::TranscriptLine;

/// How far apart, in meeting time, a line and its bleed can start.
pub const BLEED_WINDOW_MS: u64 = 5_000;

/// Lines shorter than this, in words, are never treated as bleed.
pub const BLEED_MIN_WORDS: usize = 4;

/// The transcript without bleed, and how many lines were dropped. `lines`
/// must be in time order.
pub fn drop_bleed(lines: &[TranscriptLine]) -> (Vec<TranscriptLine>, usize) {
    let bleed = find_bleed(lines);
    let dropped = bleed.iter().filter(|&&b| b).count();
    let kept = lines
        .iter()
        .zip(&bleed)
        .filter(|(_, bleed)| !**bleed)
        .map(|(line, _)| line.clone())
        .collect();
    (kept, dropped)
}

/// For each line, whether it is bleed.
fn find_bleed(lines: &[TranscriptLine]) -> Vec<bool> {
    let words: Vec<Vec<String>> = lines.iter().map(|l| words(&l.text)).collect();
    let mut bleed = vec![false; lines.len()];
    for i in 0..lines.len() {
        if lines[i].is_gap() || words[i].len() < BLEED_MIN_WORDS {
            continue;
        }
        for j in (0..i).rev() {
            if lines[i].time_ms.saturating_sub(lines[j].time_ms) > BLEED_WINDOW_MS {
                break;
            }
            if bleed[j] || lines[j].is_gap() || same_speaker(&lines[i], &lines[j]) {
                continue;
            }
            if nearly_repeats(&words[i], &words[j]) {
                bleed[i] = true;
                break;
            }
        }
    }
    bleed
}

fn same_speaker(a: &TranscriptLine, b: &TranscriptLine) -> bool {
    matches!(
        (a.speaker, b.speaker),
        (Speaker::Me, Speaker::Me) | (Speaker::Them, Speaker::Them)
    )
}

/// Whether `line` nearly repeats `earlier` (see the module docs).
fn nearly_repeats(line: &[String], earlier: &[String]) -> bool {
    let common = common_run(line, earlier);
    let longer = line.len().max(earlier.len());
    if common * 10 >= longer * 7 {
        return true;
    }
    line.len() <= earlier.len() && line.len() >= 6 && common * 10 >= line.len() * 9
}

/// Lowercase words, punctuation dropped: "Okay, so—Friday?" is
/// `["okay", "so", "friday"]`.
pub(crate) fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_lowercase())
        .filter(|w| !w.is_empty())
        .collect()
}

/// The length of the longest common subsequence of two word lists.
fn common_run(a: &[String], b: &[String]) -> usize {
    let mut row = vec![0usize; b.len() + 1];
    for x in a {
        let mut diagonal = 0;
        for (k, y) in b.iter().enumerate() {
            let above = row[k + 1];
            row[k + 1] = if x == y {
                diagonal + 1
            } else {
                above.max(row[k])
            };
            diagonal = above;
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;
    use Speaker::{Me, Them};

    fn line(secs: u64, speaker: Speaker, text: &str) -> TranscriptLine {
        TranscriptLine::new(secs * 1000, speaker, text)
    }

    fn kept(lines: &[TranscriptLine]) -> Vec<String> {
        drop_bleed(lines)
            .0
            .iter()
            .map(TranscriptLine::format)
            .collect()
    }

    #[test]
    fn a_bled_line_is_dropped_and_the_first_kept() {
        let lines = [
            line(10, Them, "So the plan is to ship the new build on Friday."),
            line(11, Me, "So the plan is to ship the new build on Friday"),
            line(14, Me, "so the plan is to ship it on friday"),
            line(20, Me, "OK, I can do the release notes."),
        ];
        let (out, dropped) = drop_bleed(&lines);
        assert_eq!(dropped, 2);
        assert_eq!(
            out.iter().map(TranscriptLine::format).collect::<Vec<_>>(),
            [
                "[00:00:10] Them: So the plan is to ship the new build on Friday.",
                "[00:00:20] Me: OK, I can do the release notes.",
            ]
        );
    }

    #[test]
    fn a_bled_fragment_of_a_longer_line_is_dropped() {
        let lines = [
            line(
                30,
                Them,
                "We looked at three vendors and the second one was cheapest by far.",
            ),
            line(32, Me, "and the second one was cheapest by far"),
        ];
        assert_eq!(drop_bleed(&lines).1, 1);
    }

    #[test]
    fn a_short_agreeing_reply_is_kept() {
        let lines = [
            line(40, Them, "I think we should ship the new build on Friday."),
            line(41, Me, "Yeah."),
            line(42, Them, "Yeah"),
            line(43, Me, "Yeah, sounds good."),
            line(44, Them, "Sounds good to me."),
        ];
        assert_eq!(drop_bleed(&lines).1, 0);
    }

    #[test]
    fn two_people_saying_different_things_are_both_kept() {
        let lines = [
            line(
                50,
                Them,
                "Can you send the report to the finance team today?",
            ),
            line(
                52,
                Me,
                "I will send the slides to the design team tomorrow.",
            ),
            line(
                53,
                Them,
                "Then we need to talk about the hiring plan for next quarter.",
            ),
            line(
                55,
                Me,
                "Then we need to talk about the budget for the offsite.",
            ),
        ];
        assert_eq!(drop_bleed(&lines).1, 0);
    }

    #[test]
    fn a_repeat_outside_the_window_or_by_the_same_speaker_is_kept() {
        let text = "Let us move the review to Thursday afternoon.";
        let lines = [
            line(60, Them, text),
            line(66, Me, text), // six seconds later: outside the window
            line(67, Me, text), // same speaker as the line before
        ];
        assert_eq!(drop_bleed(&lines).1, 0);
    }

    #[test]
    fn gap_markers_are_never_dropped() {
        let lines = [
            line(70, Them, "[not transcribed]"),
            line(71, Me, "[not transcribed]"),
        ];
        assert_eq!(kept(&lines).len(), 2);
    }

    #[test]
    fn a_dropped_line_does_not_drop_the_next_one_from_its_own_speaker_side() {
        // Them says it, Me bleeds it; then Them repeats a similar sentence
        // as a real follow-up. Compared with the dropped Me line only, it
        // would be dropped too.
        let lines = [
            line(80, Them, "We need the numbers by the end of the week."),
            line(81, Me, "We need the numbers by the end of the week."),
            line(
                83,
                Them,
                "We need the numbers by the end of the week, really.",
            ),
        ];
        assert_eq!(drop_bleed(&lines).1, 1);
    }

    #[test]
    fn words_ignore_case_and_punctuation() {
        assert_eq!(
            words("Okay, so—Friday? It's 'fine'."),
            ["okay", "so", "friday", "it's", "fine"]
        );
    }
}
