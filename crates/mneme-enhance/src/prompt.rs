//! Building the chat prompts from the prompt file, `prompts/notes.md`.
//!
//! Three kinds of prompt: the whole meeting in one pass; one part of a long
//! meeting; and the merge of the parts' notes. Timestamps stay the full
//! `[hh:mm:ss]` of the transcript file: 037's results were measured with it,
//! and the copy check looks for it. Shortening it is a prompt change for when
//! a model can be run (see the issue's follow-ups).

use std::sync::OnceLock;

use mneme_core::format_timestamp;

use mneme_core::Speaker;

use crate::input::TranscriptLine;
use crate::model::ChatMessage;
use crate::timeline::NoteLine;

/// The version of `prompts/notes.md`, recorded in every `enhanced.md`
/// (`prompt_version`). A test checks that it matches the file.
pub const PROMPT_VERSION: u32 = 3;

const PROMPT_FILE: &str = include_str!("../prompts/notes.md");

/// What the prompt says in place of notes when there are none.
pub(crate) const NO_NOTES: &str = "(none)";

struct Templates {
    system: String,
    user: String,
    part_user: String,
    merge_system: String,
    merge_user: String,
    actions_system: String,
    actions_user: String,
}

fn templates() -> &'static Templates {
    static TEMPLATES: OnceLock<Templates> = OnceLock::new();
    TEMPLATES.get_or_init(|| parse_prompt_file(PROMPT_FILE))
}

/// Splits the prompt file into its parts. Panics if one is missing: the
/// file is compiled in, and a test reads it.
fn parse_prompt_file(file: &str) -> Templates {
    let mut parts: Vec<(&str, String)> = Vec::new();
    for line in file.lines() {
        if let Some(name) = line.strip_prefix("# ") {
            parts.push((name.trim(), String::new()));
        } else if let Some((_, text)) = parts.last_mut() {
            text.push_str(line);
            text.push('\n');
        }
    }
    let mut take = |name: &str| {
        let index = parts
            .iter()
            .position(|(n, _)| *n == name)
            .unwrap_or_else(|| panic!("prompts/notes.md has no `# {name}` part"));
        parts.remove(index).1.trim().to_owned()
    };
    Templates {
        system: take("System"),
        user: take("User"),
        part_user: take("Part user"),
        merge_system: take("Merge system"),
        merge_user: take("Merge user"),
        actions_system: take("Actions system"),
        actions_user: take("Actions user"),
    }
}

/// Replaces each `{name}` in `template` with its value, in one pass: text
/// inserted is never searched again, so a transcript that says `{notes}`
/// stays as it is.
fn fill(template: &str, values: &[(&str, &str)]) -> String {
    let mut out =
        String::with_capacity(template.len() + values.iter().map(|v| v.1.len()).sum::<usize>());
    let mut rest = template;
    while let Some(open) = rest.find('{') {
        out.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        let value = after.find('}').and_then(|close| {
            let name = &after[..close];
            values
                .iter()
                .find(|(n, _)| *n == name)
                .map(|(_, v)| (*v, close))
        });
        match value {
            Some((value, close)) => {
                out.push_str(value);
                rest = &after[close + 1..];
            }
            None => {
                out.push('{');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

/// The notes for the prompt: every line as typed, with
/// ` (typed at hh:mm:ss)` after each line that has a time. `(none)` when
/// there are no notes.
pub fn format_notes(lines: &[NoteLine]) -> String {
    let text = lines
        .iter()
        .map(|line| {
            let text = line.text.trim_end();
            match line.time_ms {
                Some(ms) if !text.is_empty() => {
                    format!("{text} (typed at {})", format_timestamp(ms))
                }
                _ => text.to_owned(),
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    or_none(text.trim_matches('\n'))
}

/// The notes body as written, without times: the outline for the merge pass.
pub fn plain_notes(body: &str) -> String {
    or_none(body.trim())
}

fn or_none(text: &str) -> String {
    if text.trim().is_empty() {
        NO_NOTES.to_owned()
    } else {
        text.to_owned()
    }
}

/// What the prompt calls the user's lines. The files say `Me`; the prompt
/// says `You`, so the model writes the notes to the user.
pub const YOU: &str = "You";

/// The transcript for the prompt, one `[hh:mm:ss] You|<them>: text` line
/// each, gap markers included. `them` is [`MeetingInput::them`]
/// (crate::MeetingInput::them).
pub fn format_transcript(lines: &[TranscriptLine], them: &str) -> String {
    lines
        .iter()
        .map(|line| {
            let label = match line.speaker {
                Speaker::Me => YOU,
                Speaker::Them => them,
            };
            format!(
                "[{}] {label}: {}",
                format_timestamp(line.time_ms),
                line.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The prompt for a meeting that fits in one pass.
pub fn whole_messages(
    title: &str,
    date: &str,
    them: &str,
    notes: &str,
    transcript: &str,
) -> Vec<ChatMessage> {
    let t = templates();
    vec![
        ChatMessage::system(fill(&t.system, &[("them", them)])),
        ChatMessage::user(fill(
            &t.user,
            &[
                ("title", title),
                ("date", date),
                ("notes", notes),
                ("transcript", transcript),
                ("them", them),
            ],
        )),
    ]
}

/// Where a part sits in the meeting, for its prompt.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PartInfo {
    /// From 1.
    pub index: usize,
    pub count: usize,
    pub start_ms: u64,
    pub end_ms: u64,
}

/// The prompt for one part of a long meeting.
pub fn part_messages(
    title: &str,
    date: &str,
    them: &str,
    part: PartInfo,
    notes: &str,
    transcript: &str,
) -> Vec<ChatMessage> {
    let t = templates();
    vec![
        ChatMessage::system(fill(&t.system, &[("them", them)])),
        ChatMessage::user(fill(
            &t.part_user,
            &[
                ("title", title),
                ("date", date),
                ("part", &part.index.to_string()),
                ("parts", &part.count.to_string()),
                ("start", &format_timestamp(part.start_ms)),
                ("end", &format_timestamp(part.end_ms)),
                ("notes", notes),
                ("transcript", transcript),
                ("them", them),
            ],
        )),
    ]
}

/// The parts' notes for the merge prompt, each under a line that says which
/// part it is.
pub fn format_drafts(drafts: &[(PartInfo, String)]) -> String {
    drafts
        .iter()
        .map(|(part, draft)| {
            format!(
                "--- Part {} of {}, {} to {} ---\n\n{}",
                part.index,
                part.count,
                format_timestamp(part.start_ms),
                format_timestamp(part.end_ms),
                draft.trim()
            )
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The prompt that merges the parts' notes.
pub fn merge_messages(
    title: &str,
    date: &str,
    them: &str,
    notes: &str,
    drafts: &str,
) -> Vec<ChatMessage> {
    let t = templates();
    vec![
        ChatMessage::system(fill(&t.merge_system, &[("them", them)])),
        ChatMessage::user(fill(
            &t.merge_user,
            &[
                ("title", title),
                ("date", date),
                ("notes", notes),
                ("drafts", drafts),
                ("them", them),
            ],
        )),
    ]
}

/// The prompt for the last, short pass: Decisions and Action items from the
/// finished notes (`draft`, without those sections).
pub fn actions_messages(title: &str, date: &str, them: &str, draft: &str) -> Vec<ChatMessage> {
    let t = templates();
    vec![
        ChatMessage::system(fill(&t.actions_system, &[("them", them)])),
        ChatMessage::user(fill(
            &t.actions_user,
            &[
                ("title", title),
                ("date", date),
                ("draft", draft),
                ("them", them),
            ],
        )),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_prompt_file_version_matches_prompt_version() {
        let declared = PROMPT_FILE
            .lines()
            .find_map(|line| line.split_once("version: "))
            .and_then(|(_, v)| v.trim().parse::<u32>().ok());
        assert_eq!(declared, Some(PROMPT_VERSION));
    }

    #[test]
    fn every_part_of_the_prompt_file_is_there_with_its_placeholders() {
        let t = parse_prompt_file(PROMPT_FILE);
        assert!(t.system.starts_with("You turn a meeting's transcript"));
        assert!(t.system.contains("{them}") && t.merge_system.contains("{them}"));
        assert!(t.system.contains("## Action items") && t.merge_system.contains("## Decisions"));
        for name in ["{title}", "{date}", "{notes}", "{transcript}"] {
            assert!(t.user.contains(name), "User lacks {name}");
            assert!(t.part_user.contains(name), "Part user lacks {name}");
        }
        for name in ["{part}", "{parts}", "{start}", "{end}"] {
            assert!(t.part_user.contains(name), "Part user lacks {name}");
        }
        for name in ["{title}", "{date}", "{notes}", "{drafts}"] {
            assert!(t.merge_user.contains(name), "Merge user lacks {name}");
        }
        assert!(t.actions_system.contains("## Decisions"));
        assert!(t.actions_system.contains("## Action items"));
        for name in ["{title}", "{date}", "{draft}"] {
            assert!(t.actions_user.contains(name), "Actions user lacks {name}");
        }
        // The header comment is not part of any prompt.
        assert!(!t.system.contains("<!--") && !t.actions_user.contains("-->"));
    }

    #[test]
    fn fill_does_not_search_inserted_text() {
        assert_eq!(
            fill("{a} and {b} and {c} and {", &[("a", "{b}"), ("b", "B")]),
            "{b} and B and {c} and {"
        );
    }

    #[test]
    fn the_whole_prompt_has_title_date_timed_notes_and_transcript() {
        let notes = format_notes(&[
            NoteLine {
                text: "# Agenda".into(),
                time_ms: Some(5_000),
            },
            NoteLine {
                text: String::new(),
                time_ms: None,
            },
            NoteLine {
                text: "  - ask Ana  ".into(),
                time_ms: Some(252_000),
            },
            NoteLine {
                text: "- typed afterwards".into(),
                time_ms: None,
            },
        ]);
        assert_eq!(
            notes,
            "# Agenda (typed at 00:00:05)\n\n  - ask Ana (typed at 00:04:12)\n- typed afterwards"
        );
        let transcript = format_transcript(
            &[
                TranscriptLine::new(1_000, Speaker::Them, "Hi."),
                TranscriptLine::new(3_000, Speaker::Me, "[not transcribed]"),
            ],
            "Team",
        );
        let messages = whole_messages("Standup", "2026-10-27 09:30", "Team", &notes, &transcript);
        assert_eq!(messages.len(), 2);
        assert!(messages[0].content.contains("\"Team\" is the other person"));
        assert!(!messages[0].content.contains("{them}"));
        let user = &messages[1].content;
        assert!(user.starts_with("Meeting: Standup\nDate: 2026-10-27 09:30\n"));
        assert!(user.contains("## My notes\n\n# Agenda (typed at 00:00:05)\n"));
        assert!(user.contains(
            "## Transcript\n\n[00:00:01] Team: Hi.\n[00:00:03] You: [not transcribed]\n"
        ));
        assert!(user.ends_with(
            "Now write the notes. Start with the title and `## Overview`; \
             end with `## Decisions` and then `## Action items`."
        ));
    }

    #[test]
    fn empty_notes_read_as_none() {
        assert_eq!(format_notes(&[]), "(none)");
        let blank = NoteLine {
            text: "   ".into(),
            time_ms: None,
        };
        assert_eq!(format_notes(&[blank.clone(), blank]), "(none)");
        assert_eq!(plain_notes("\n \n"), "(none)");
    }
}
