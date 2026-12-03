//! Splitting a long transcript into parts at pauses (PRD 07, "Long
//! meetings").
//!
//! The number of parts is the fewest that fit the budget. Each cut is made
//! at the longest pause among the places that keep the part between 80% and
//! 120% of an even share of what is left (and within the budget), so parts
//! come out about the same size and break where the talk paused. Ties go to
//! the place closest to the even share.
//!
//! The transcript has only start times, so a pause is estimated: the time
//! between two lines' starts, less the time the first line took to say at
//! [`WORDS_PER_SECOND`].

use std::ops::Range;

use crate::input::TranscriptLine;
use crate::tokens::estimate_tokens;

/// Speaking rate used to estimate how long a line took to say.
pub const WORDS_PER_SECOND: f64 = 2.5;

/// Estimated tokens of one transcript line in the prompt, its newline
/// included.
pub fn line_tokens(line: &TranscriptLine) -> usize {
    estimate_tokens(&line.format()) + 1
}

/// Splits `lines` (in time order) into consecutive ranges whose estimated
/// tokens are each at most `budget`. `None` if one line alone is over the
/// budget. An empty transcript is no parts.
pub fn split_at_pauses(lines: &[TranscriptLine], budget: usize) -> Option<Vec<Range<usize>>> {
    let costs: Vec<usize> = lines.iter().map(line_tokens).collect();
    if costs.iter().any(|&cost| cost > budget) {
        return None;
    }
    let mut parts = Vec::new();
    let mut start = 0;
    while start < lines.len() {
        let remaining: usize = costs[start..].iter().sum();
        if remaining <= budget {
            parts.push(start..lines.len());
            break;
        }
        let share = remaining / remaining.div_ceil(budget);
        let low = share * 4 / 5;
        let high = (share * 6 / 5).min(budget);

        // (cut, pause, distance from the share) of the best cut so far.
        let mut best: Option<(usize, f64, usize)> = None;
        let mut last_fit = start + 1;
        let mut size = 0;
        for cut in start + 1..lines.len() {
            size += costs[cut - 1];
            if size > budget {
                break;
            }
            last_fit = cut;
            if size < low || size > high {
                continue;
            }
            let pause = pause_before(lines, cut);
            let distance = size.abs_diff(share);
            let better = match best {
                None => true,
                Some((_, best_pause, best_distance)) => {
                    pause > best_pause || (pause == best_pause && distance < best_distance)
                }
            };
            if better {
                best = Some((cut, pause, distance));
            }
        }
        let cut = best.map_or(last_fit, |(cut, _, _)| cut);
        parts.push(start..cut);
        start = cut;
    }
    Some(parts)
}

/// The estimated silence, in seconds, before line `index`.
fn pause_before(lines: &[TranscriptLine], index: usize) -> f64 {
    let before = &lines[index - 1];
    let gap = lines[index].time_ms.saturating_sub(before.time_ms) as f64 / 1000.0;
    let spoken = before.text.split_whitespace().count() as f64 / WORDS_PER_SECOND;
    gap - spoken
}

#[cfg(test)]
mod tests {
    use super::*;
    use mneme_core::Speaker;

    /// Lines every 5 s, alternating speakers, each the same size.
    fn steady(from_secs: u64, count: usize) -> Vec<TranscriptLine> {
        (0..count)
            .map(|i| {
                let speaker = if i % 2 == 0 {
                    Speaker::Me
                } else {
                    Speaker::Them
                };
                TranscriptLine::new(
                    (from_secs + 5 * i as u64) * 1000,
                    speaker,
                    "We talked about the plan for a while.",
                )
            })
            .collect()
    }

    fn total(lines: &[TranscriptLine], range: &Range<usize>) -> usize {
        lines[range.clone()].iter().map(line_tokens).sum()
    }

    #[test]
    fn a_transcript_within_the_budget_is_one_part() {
        let lines = steady(0, 10);
        let all: usize = lines.iter().map(line_tokens).sum();
        let whole: Range<usize> = 0..10;
        assert_eq!(split_at_pauses(&lines, all), Some(vec![whole]));
        assert_eq!(split_at_pauses(&[], 100), Some(vec![]));
    }

    #[test]
    fn cuts_land_on_the_pauses_and_every_part_fits() {
        // Three stretches of 100 lines with a 40 s pause between them.
        let mut lines = steady(0, 100);
        lines.extend(steady(540, 100));
        lines.extend(steady(1080, 100));
        let per_line = line_tokens(&lines[0]);
        // Room for 120 lines a part: three parts, cut at the pauses even
        // though an even split would cut at 100 anyway; then move the pauses.
        let parts = split_at_pauses(&lines, per_line * 120).unwrap();
        assert_eq!(parts, [0..100, 100..200, 200..300]);

        let mut lines = steady(0, 90);
        lines.extend(steady(490, 110));
        lines.extend(steady(1080, 100));
        let parts = split_at_pauses(&lines, per_line * 120).unwrap();
        assert_eq!(parts, [0..90, 90..200, 200..300]);
        for part in &parts {
            assert!(total(&lines, part) <= per_line * 120);
        }
    }

    #[test]
    fn a_pause_outside_the_even_share_is_not_taken() {
        // One pause, after line 20 of 200: too early to cut there.
        let mut lines = steady(0, 20);
        lines.extend(steady(200, 180));
        let per_line = line_tokens(&lines[0]);
        let parts = split_at_pauses(&lines, per_line * 110).unwrap();
        assert_eq!(parts.len(), 2);
        assert_ne!(parts[0].end, 20);
        for part in &parts {
            assert!(total(&lines, part) <= per_line * 110);
        }
    }

    #[test]
    fn a_line_over_the_budget_cannot_be_split() {
        let lines = steady(0, 3);
        assert_eq!(split_at_pauses(&lines, line_tokens(&lines[0]) - 1), None);
    }
}
