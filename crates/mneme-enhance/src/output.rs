//! Checks on what the model wrote (PRD 07, "What comes out").

use std::collections::HashSet;

use mneme_core::parse_timestamp;

use crate::bleed::words;
use crate::error::EnhanceError;
use crate::input::{FOLDER_MAX_CHARS, TranscriptLine};

/// A transcript line counts as copied out only if it has at least this many
/// words: a short phrase in notes can match a line by chance.
const COPY_MIN_WORDS: usize = 6;

/// Output with at least this many copied lines, making up at least a
/// quarter of its lines, is a copy of the transcript. A note may quote a
/// line or two.
const COPY_MIN_LINES: usize = 3;

/// The model's reply tidied: a leading `<think>…</think>` block (a thinking
/// model whose thinking was not turned off) and a code fence around the whole
/// reply are removed, and the ends are trimmed.
pub fn clean(text: &str) -> String {
    let mut text = text.trim();
    if let Some(rest) = text.strip_prefix("<think>")
        && let Some(end) = rest.find("</think>")
    {
        text = rest[end + "</think>".len()..].trim();
    }
    if text.starts_with("```") && text.ends_with("```") && text.len() > 6 {
        let inner = &text[3..text.len() - 3];
        // Drop the fence's language tag line (```markdown).
        if let Some((_, body)) = inner.split_once('\n') {
            text = body.trim();
        }
    }
    text.to_owned()
}

/// The suggested title: the text of a first line `# Title`, if the reply
/// starts with one. A leading `Title:` and closing `#`s or `**` are removed.
pub fn suggested_title(text: &str) -> Option<String> {
    let first = text.lines().find(|line| !line.trim().is_empty())?;
    let title = first.trim().strip_prefix("# ")?;
    let title = title.trim().trim_end_matches('#').trim();
    let title = title
        .strip_prefix("Title:")
        .or_else(|| title.strip_prefix("title:"))
        .unwrap_or(title)
        .trim()
        .trim_matches('*')
        .trim();
    (!title.is_empty()).then(|| title.to_owned())
}

/// Fails if the reply copies transcript lines instead of writing notes:
/// lines in the `[hh:mm:ss] Me|Them:` form, or a transcript line of
/// [`COPY_MIN_WORDS`] words or more repeated word for word.
pub fn check_not_copied(text: &str, transcript: &[TranscriptLine]) -> Result<(), EnhanceError> {
    let spoken: HashSet<Vec<String>> = transcript
        .iter()
        .filter(|line| !line.is_gap())
        .map(|line| words(&line.text))
        .filter(|words| words.len() >= COPY_MIN_WORDS)
        .collect();
    let mut lines = 0;
    let mut copied = 0;
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        lines += 1;
        let content = strip_list_marker(line);
        let (stamped, rest) = match strip_transcript_prefix(content) {
            Some(rest) => (true, rest),
            None => (false, strip_speaker(content).unwrap_or(content)),
        };
        if stamped || spoken.contains(&words(rest)) {
            copied += 1;
        }
    }
    if copied >= COPY_MIN_LINES && copied * 4 >= lines {
        return Err(EnhanceError::CopiedTranscript {
            copied_lines: copied,
            lines,
        });
    }
    Ok(())
}

/// Fails unless the reply has a `Decisions` heading and then an
/// `Action items` heading (any level, or a line in bold).
pub fn check_sections(text: &str) -> Result<(), EnhanceError> {
    let mut decisions = None;
    let mut action_items = None;
    for (index, line) in text.lines().enumerate() {
        match heading_name(line).as_deref() {
            Some("decisions") if decisions.is_none() => decisions = Some(index),
            Some("action items") if action_items.is_none() => action_items = Some(index),
            _ => {}
        }
    }
    match (decisions, action_items) {
        (Some(d), Some(a)) if d < a => Ok(()),
        (Some(_), Some(_)) => Err(EnhanceError::SectionsOutOfOrder),
        (d, a) => Err(EnhanceError::MissingSections {
            decisions: d.is_none(),
            action_items: a.is_none(),
        }),
    }
}

/// Whether `line` is the `Decisions` heading, as [`check_sections`] reads it.
pub fn is_decisions_heading(line: &str) -> bool {
    heading_name(line).as_deref() == Some("decisions")
}

/// The lowercase name of a heading line: `## Decisions` and `**Decisions:**`
/// are both `decisions`.
fn heading_name(line: &str) -> Option<String> {
    let line = line.trim();
    let name = if let Some(rest) = line.strip_prefix('#') {
        rest.trim_start_matches('#')
    } else if line.starts_with("**") && line.ends_with("**") && line.len() > 4 {
        &line[2..line.len() - 2]
    } else {
        return None;
    };
    let name = name
        .trim()
        .trim_end_matches('#')
        .trim()
        .trim_end_matches(':');
    Some(name.trim().to_lowercase())
}

fn strip_list_marker(line: &str) -> &str {
    let mut line = line;
    for marker in ["> ", "- [ ] ", "- ", "* ", "+ "] {
        if let Some(rest) = line.strip_prefix(marker) {
            line = rest.trim_start();
            break;
        }
    }
    let digits = line.len() - line.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    if digits > 0
        && let Some(rest) = line[digits..].strip_prefix(". ")
    {
        line = rest.trim_start();
    }
    line
}

/// The text after `[hh:mm:ss] Label:`, if the line starts so. The label is
/// `Me` or `Them` as in the files, or `You` and the other side's name as in
/// the prompt.
fn strip_transcript_prefix(line: &str) -> Option<&str> {
    let (timestamp, rest) = line.strip_prefix('[')?.split_once(']')?;
    parse_timestamp(timestamp.trim()).ok()?;
    strip_speaker(rest.trim_start())
}

/// The text after a speaker label, `Label: text`: a label of at most
/// [`FOLDER_MAX_CHARS`] characters and four words, with no bracket.
fn strip_speaker(line: &str) -> Option<&str> {
    let (label, rest) = line.split_once(':')?;
    let label = label.trim();
    let fits = !label.is_empty()
        && label.chars().count() <= FOLDER_MAX_CHARS
        && label.split_whitespace().count() <= 4
        && !label.contains(['[', ']', '`', '*']);
    fits.then(|| rest.trim_start())
}

/// The notes with Markdown lists made consistent: every bullet is `- `
/// (the model sometimes writes `*   ` or `+ `), and a plain line gets a
/// `- ` in front (the model sometimes drops the marker, and Markdown would
/// join such lines into one paragraph). Left as they are: the `Overview`
/// section (sentences), headings, numbered items, quotes, tables, code,
/// blank lines, bold lines and "None recorded.".
pub fn tidy_lists(text: &str) -> String {
    let mut in_code = false;
    let mut in_overview = false;
    text.lines()
        .map(|line| {
            let indent = &line[..line.len() - line.trim_start().len()];
            let trimmed = line.trim_start();
            if trimmed.starts_with("```") {
                in_code = !in_code;
                return line.to_owned();
            }
            if in_code {
                return line.to_owned();
            }
            if let Some(name) = heading_name(line) {
                in_overview = name == "overview";
                return line.to_owned();
            }
            if let Some(rest) = ["- ", "* ", "+ "]
                .iter()
                .find_map(|marker| trimmed.strip_prefix(marker))
            {
                return split_long_bullet(indent, rest.trim_start());
            }
            let numbered = {
                let digits = trimmed.len()
                    - trimmed
                        .trim_start_matches(|c: char| c.is_ascii_digit())
                        .len();
                digits > 0 && trimmed[digits..].starts_with(". ")
            };
            let plain = !in_overview
                && !trimmed.is_empty()
                && !numbered
                && !trimmed.starts_with('>')
                && !trimmed.starts_with('|')
                && !(trimmed.starts_with("**") && trimmed.ends_with("**"))
                && !trimmed.eq_ignore_ascii_case("none recorded.");
            if plain {
                split_long_bullet(indent, trimmed)
            } else {
                line.to_owned()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A bullet longer than [`LONG_BULLET_WORDS`] words, written as several
/// sentences, as one bullet per sentence: the model sometimes puts a whole
/// topic in one bullet (issue 044). A task (`[ ]`) is left whole.
fn split_long_bullet(indent: &str, text: &str) -> String {
    if text.starts_with("[ ]")
        || text.starts_with("[x]")
        || text.split_whitespace().count() <= LONG_BULLET_WORDS
    {
        return format!("{indent}- {text}");
    }
    let mut sentences: Vec<String> = Vec::new();
    let mut current = String::new();
    let words: Vec<&str> = text.split_whitespace().collect();
    for (i, word) in words.iter().enumerate() {
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(word);
        let next_starts_sentence = words
            .get(i + 1)
            .and_then(|next| next.chars().next())
            .is_some_and(char::is_uppercase);
        let ends_sentence = word.ends_with(['.', '!', '?'])
            // "U.S." or "e.g." is not the end of a sentence.
            && word.chars().filter(|c| *c == '.').count() == 1;
        if ends_sentence && next_starts_sentence {
            sentences.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        sentences.push(current);
    }
    sentences
        .iter()
        .map(|sentence| format!("{indent}- {sentence}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Above this many words, a bullet of several sentences is split.
pub const LONG_BULLET_WORDS: usize = 40;

/// For a meeting without typed notes: an `Also discussed` heading becomes
/// `Other points`. "Also discussed" means "what your notes missed", and with
/// no notes the model sometimes writes it anyway (issue 044).
pub fn without_also_discussed(text: &str) -> String {
    text.lines()
        .map(|line| {
            if heading_name(line).as_deref() == Some("also discussed") {
                let hashes = line.trim_start().chars().take_while(|c| *c == '#').count();
                if hashes > 0 {
                    return format!("{} Other points", "#".repeat(hashes));
                }
                return "**Other points**".to_owned();
            }
            line.to_owned()
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The notes without any `Decisions` or `Action items` section the model
/// wrote anyway: those come from the last pass. A section runs from its
/// heading to the next heading of another name.
pub fn without_sections(text: &str) -> String {
    let mut out: Vec<&str> = Vec::new();
    let mut skipping = false;
    for line in text.lines() {
        match heading_name(line).as_deref() {
            Some("decisions" | "action items") => skipping = true,
            Some(_) => skipping = false,
            None => {}
        }
        if !skipping {
            out.push(line);
        }
    }
    out.join("\n").trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mneme_core::Speaker;

    #[test]
    fn lists_are_tidied_and_everything_else_is_left() {
        let text = "# Title\n\n## Overview\nYou met Acme about the launch.\nIt moved to Friday.\n\n\
                    ## Topic\nYou asked for the budget.\n  Acme agreed.\n- Already a bullet\n\
                    *   A star bullet\n  + A nested plus\n* [ ] Star task\n1. Numbered\n> Quote\n\
                    | a | b |\n**Bold heading**\n```\ncode line\n```\n\n\
                    ## Decisions\nNone recorded.\n\n## Action items\n- [ ] You: send it";
        assert_eq!(
            tidy_lists(text),
            "# Title\n\n## Overview\nYou met Acme about the launch.\nIt moved to Friday.\n\n\
             ## Topic\n- You asked for the budget.\n  - Acme agreed.\n- Already a bullet\n\
             - A star bullet\n  - A nested plus\n- [ ] Star task\n1. Numbered\n> Quote\n\
             | a | b |\n**Bold heading**\n```\ncode line\n```\n\n\
             ## Decisions\nNone recorded.\n\n## Action items\n- [ ] You: send it"
        );
    }

    #[test]
    fn a_long_bullet_of_several_sentences_is_split() {
        let long = format!(
            "- Dana shared the plan. The team chose Lyon. The U.S. launch is {} later.",
            "much ".repeat(40).trim_end()
        );
        let tidied = tidy_lists(&long);
        let lines: Vec<&str> = tidied.lines().collect();
        assert_eq!(lines.len(), 3, "{tidied}");
        assert_eq!(lines[0], "- Dana shared the plan.");
        assert_eq!(lines[1], "- The team chose Lyon.");
        assert!(lines[2].starts_with("- The U.S. launch is much"));
        // A long plain line (no marker) is split the same way.
        let plain = long.trim_start_matches("- ");
        assert_eq!(tidy_lists(plain).lines().count(), 3);
        // A short bullet and a long task stay whole.
        assert_eq!(tidy_lists("- One. Two."), "- One. Two.");
        let task = format!("- [ ] You: do it. {}", "Then more. ".repeat(30));
        assert_eq!(tidy_lists(&task).lines().count(), 1);
    }

    #[test]
    fn also_discussed_becomes_other_points() {
        assert_eq!(
            without_also_discussed("# T\n## Also discussed\n- a\n**Also discussed:**\n- b"),
            "# T\n## Other points\n- a\n**Other points**\n- b"
        );
    }

    #[test]
    fn a_section_heading_starts_and_ends_what_is_dropped() {
        let text =
            "# T\n\n## Topic\n- a\n\n## Decisions\nNone.\n## Action items\n- [ ] x\n## Later\n- b";
        assert_eq!(
            without_sections(text),
            "# T\n\n## Topic\n- a\n\n## Later\n- b"
        );
    }

    fn transcript() -> Vec<TranscriptLine> {
        vec![
            TranscriptLine::new(
                1_000,
                Speaker::Them,
                "So the plan is to ship the new build on Friday.",
            ),
            TranscriptLine::new(
                4_000,
                Speaker::Me,
                "I can write the release notes before then.",
            ),
            TranscriptLine::new(
                9_000,
                Speaker::Them,
                "Great, and Ana will check the numbers with finance.",
            ),
            TranscriptLine::new(12_000, Speaker::Me, "Yes."),
        ]
    }

    #[test]
    fn output_that_copies_timestamped_lines_is_refused() {
        let out = "# Standup\n\n## My notes\n\n\
                   [00:00:01] Them: So the plan is to ship the new build on Friday.\n\
                   [00:00:04] Me: I can write the release notes before then.\n\
                   - [00:00:09] Them: Great, and Ana will check\n\
                   [00:00:12] Me: Yes.";
        assert_eq!(
            check_not_copied(out, &transcript()),
            Err(EnhanceError::CopiedTranscript {
                copied_lines: 4,
                lines: 6
            })
        );
    }

    #[test]
    fn output_that_copies_lines_without_timestamps_is_refused() {
        let out = "# Notes\n\
                   - So the plan is to ship the new build on Friday\n\
                   - Me: I can write the release notes before then.\n\
                   - great and ana will check the numbers with finance";
        assert!(matches!(
            check_not_copied(out, &transcript()),
            Err(EnhanceError::CopiedTranscript {
                copied_lines: 3,
                lines: 4
            })
        ));
    }

    #[test]
    fn notes_that_quote_a_line_or_two_pass() {
        let out = "# Release plan\n\n## Release\n\
                   - Ship the new build on Friday.\n\
                   - Me: release notes before Friday.\n\
                   - [00:00:01] Them: So the plan is to ship the new build on Friday.\n\
                   - So the plan is to ship the new build on Friday.\n\
                   - Ana checks the numbers with finance.\n\
                   - Budget is unclear from the transcript.\n\
                   - Next review in two weeks.\n\
                   - Staging needs a reset first.\n\
                   - The old build stays up until Monday.\n\
                   - Support will be told on Thursday.\n\
                   ## Decisions\n- Ship on Friday.\n\
                   ## Action items\n- [ ] Me: write the release notes";
        assert_eq!(check_not_copied(out, &transcript()), Ok(()));
    }

    #[test]
    fn sections_must_be_present_and_in_order() {
        assert_eq!(
            check_sections("# T\n## Decisions\n- a\n## Action items\n- b"),
            Ok(())
        );
        assert_eq!(
            check_sections("**Decisions:**\n- a\n### action items\n"),
            Ok(())
        );
        assert_eq!(
            check_sections("# T\n## Action items\n- b\n## Decisions\n- a"),
            Err(EnhanceError::SectionsOutOfOrder)
        );
        assert_eq!(
            check_sections("# T\n## Decisions\n- a"),
            Err(EnhanceError::MissingSections {
                decisions: false,
                action_items: true
            })
        );
        assert_eq!(
            check_sections("# T\n- the decisions were fine\n"),
            Err(EnhanceError::MissingSections {
                decisions: true,
                action_items: true
            })
        );
    }

    #[test]
    fn the_title_comes_from_a_first_heading_line() {
        assert_eq!(
            suggested_title("\n# Release plan\n\nbody"),
            Some("Release plan".into())
        );
        assert_eq!(
            suggested_title("# Title: **Weekly sync** #"),
            Some("Weekly sync".into())
        );
        assert_eq!(suggested_title("## Release plan\n"), None);
        assert_eq!(suggested_title("Notes\n# Release plan"), None);
        assert_eq!(suggested_title("#   \nbody"), None);
        assert_eq!(suggested_title(""), None);
    }

    #[test]
    fn clean_removes_a_thought_block_and_a_fence_around_everything() {
        assert_eq!(clean("<think>\n\n</think>\n\n# T\nbody\n"), "# T\nbody");
        assert_eq!(clean("```markdown\n# T\nbody\n```"), "# T\nbody");
        assert_eq!(clean("  # T\n```sh\nls\n```\n"), "# T\n```sh\nls\n```");
        assert_eq!(clean("<think>never closed"), "<think>never closed");
    }
}
