//! Enhanced notes (PRD 07): everything between a meeting's files and a model
//! call, as plain Rust with no model, network or disk in it.
//!
//! [`enhance`] takes the meeting (its title, date, notes body, transcript and
//! note timeline, which the caller reads from disk) and a [`NotesModel`],
//! and returns the enhanced Markdown with a suggested title:
//!
//! 1. Each note line gets the time it was first typed ([`note_lines`]).
//! 2. Lines that repeat the other speaker's line within a few seconds are
//!    dropped as speaker bleed ([`drop_bleed`]).
//! 3. If the prompt fits the model's context with room for the output, the
//!    meeting is one pass. Otherwise the transcript is split at pauses
//!    ([`split_at_pauses`]), each part is enhanced with the notes typed
//!    during it, and a last pass merges the parts.
//! 4. The output is checked: not empty, not a copy of the transcript, with
//!    Decisions and Action items in order ([`output`]).
//! 5. If those sections are missing or out of order (a small model sometimes
//!    stops before them, issue 044), a last, short pass reads the finished
//!    notes and writes them, instead of failing the run.
//!
//! The transcript reaches the model as `You:` for the user and `They:` for
//! the other side, with the meeting's folder name as context, so the notes
//! are written to the user and keep who said what.
//!
//! The prompt text is `prompts/notes.md`; its version is [`PROMPT_VERSION`].
//! [`fake::FakeModel`] is a scriptable model for tests here and in the app.
//!
//! # Layout of the crate
//!
//! - `input`: [`MeetingInput`] and the transcript and timeline parsers.
//! - `timeline`: note line times.
//! - `bleed`: the speaker bleed filter.
//! - `tokens`: the token estimate.
//! - `prompt`: the prompt file and the three kinds of prompt.
//! - `split`: the split of a long transcript.
//! - `output`: the output checks.
//! - `model`, `fake`: the model trait and the fake.

mod bleed;
mod error;
pub mod fake;
mod input;
mod model;
pub mod output;
mod prompt;
mod split;
mod timeline;
mod tokens;

use std::sync::atomic::{AtomicBool, Ordering};

pub use bleed::{BLEED_MIN_WORDS, BLEED_WINDOW_MS, drop_bleed};
pub use error::EnhanceError;
pub use input::{
    FOLDER_MAX_CHARS, MeetingInput, NO_FOLDER, NOT_TRANSCRIBED, THEY, TimelineEntry,
    TranscriptLine, parse_timeline, parse_transcript,
};
pub use model::{ChatMessage, ModelError, NotesModel, Role};
pub use prompt::{PROMPT_VERSION, PartInfo};
pub use split::split_at_pauses;
pub use timeline::{NoteLine, note_lines};
pub use tokens::{estimate_messages, estimate_tokens};

/// Output room reserved in the context by default, in tokens: the limit
/// issue 037 generated with.
pub const DEFAULT_MAX_OUTPUT_TOKENS: usize = 2_048;

/// A part's transcript budget below this many tokens means the context is
/// too small to be worth splitting into.
pub const MIN_PART_TOKENS: usize = 1_000;

/// Settings for a run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EnhanceOptions {
    /// The most tokens a pass may write. Reserved in the context on every
    /// pass.
    pub max_output_tokens: usize,
}

impl Default for EnhanceOptions {
    fn default() -> Self {
        Self {
            max_output_tokens: DEFAULT_MAX_OUTPUT_TOKENS,
        }
    }
}

/// Which pass is running, reported at the start of each.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    /// The whole meeting in one pass.
    Whole,
    /// One part of a long meeting. `index` counts from 1.
    Part { index: usize, count: usize },
    /// The pass that merges `count` parts.
    Merge { count: usize },
}

/// A finished enhancement.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Enhanced {
    /// The notes as the model wrote them (tidied by [`output::clean`]), the
    /// `# Title` line included.
    pub markdown: String,
    /// The title from the first `# Title` line, if there was one.
    pub title: Option<String>,
    /// [`PROMPT_VERSION`], for `enhanced.md`'s frontmatter.
    pub prompt_version: u32,
    /// How many parts the transcript was split into; 1 for one pass.
    pub parts: usize,
    /// Transcript lines dropped as speaker bleed. Many of them suggest the
    /// meeting was held without headphones.
    pub bleed_dropped: usize,
}

/// [`enhance_with`] with the default options.
pub fn enhance(
    input: &MeetingInput,
    model: &mut dyn NotesModel,
    on_state: impl FnMut(Stage),
    on_text: impl FnMut(&str),
    cancel: &AtomicBool,
) -> Result<Enhanced, EnhanceError> {
    enhance_with(
        &EnhanceOptions::default(),
        input,
        model,
        on_state,
        on_text,
        cancel,
    )
}

/// Enhances one meeting's notes.
///
/// `on_state` is called as each pass starts. `on_text` is called with the
/// whole text of the current pass so far each time it grows; it starts again
/// from empty with each pass. Setting `cancel` stops the run at the model's
/// next check, or before the next pass, with [`EnhanceError::Cancelled`].
pub fn enhance_with(
    options: &EnhanceOptions,
    input: &MeetingInput,
    model: &mut dyn NotesModel,
    mut on_state: impl FnMut(Stage),
    mut on_text: impl FnMut(&str),
    cancel: &AtomicBool,
) -> Result<Enhanced, EnhanceError> {
    let notes = note_lines(&input.notes, &input.timeline);
    let mut sorted = input.transcript.clone();
    sorted.sort_by_key(|line| line.time_ms);
    let (transcript, bleed_dropped) = drop_bleed(&sorted);
    if input.notes.trim().is_empty() && transcript.iter().all(TranscriptLine::is_gap) {
        return Err(EnhanceError::NothingToEnhance);
    }

    let folder = input.folder_for_prompt();
    let context_tokens = model.context_tokens();
    let output = options.max_output_tokens;
    let too_small = |needed: usize| EnhanceError::ContextTooSmall {
        context_tokens,
        needed,
    };
    let available = context_tokens.saturating_sub(output);

    let whole = prompt::whole_messages(
        &input.title,
        &input.date,
        &folder,
        &prompt::format_notes(&notes),
        &prompt::format_transcript(&transcript),
    );
    let whole_tokens = estimate_messages(&whole);
    if whole_tokens <= available {
        on_state(Stage::Whole);
        let text = pass(model, &whole, output, &mut on_text, cancel)?;
        return finish(
            model,
            input,
            &folder,
            text,
            &transcript,
            Finish {
                output,
                parts: 1,
                bleed_dropped,
            },
            &mut on_text,
            cancel,
        );
    }

    // Too long for one pass: plan the parts before running any of them.
    // The most a part's prompt can cost besides its transcript: the largest
    // part numbers and times, and all the notes (or "(none)", if that is
    // longer).
    let all_notes = prompt::format_notes(&notes);
    let overhead = [all_notes.as_str(), prompt::NO_NOTES]
        .iter()
        .map(|part_notes| {
            estimate_messages(&prompt::part_messages(
                &input.title,
                &input.date,
                &folder,
                PartInfo {
                    index: 999,
                    count: 999,
                    start_ms: 359_999_000,
                    end_ms: 359_999_000,
                },
                part_notes,
                "",
            ))
        })
        .max()
        .unwrap_or_default();
    let budget = available.saturating_sub(overhead);
    if budget < MIN_PART_TOKENS {
        return Err(too_small(overhead + MIN_PART_TOKENS + output));
    }
    let ranges = split_at_pauses(&transcript, budget)
        .filter(|ranges| !ranges.is_empty())
        .ok_or_else(|| too_small(whole_tokens + output))?;
    let count = ranges.len();
    let plain_notes = prompt::plain_notes(&input.notes);
    let merge_needed = estimate_messages(&prompt::merge_messages(
        &input.title,
        &input.date,
        &folder,
        &plain_notes,
        "",
    )) + count * (output * tokens::DRAFT_ESTIMATE_FACTOR + 32);
    if merge_needed > available {
        return Err(too_small(merge_needed + output));
    }

    let parts: Vec<PartInfo> = ranges
        .iter()
        .enumerate()
        .map(|(i, range)| PartInfo {
            index: i + 1,
            count,
            start_ms: transcript[range.start].time_ms,
            end_ms: transcript[range.end - 1].time_ms,
        })
        .collect();
    let mut drafts = Vec::with_capacity(count);
    for (part, range) in parts.iter().zip(&ranges) {
        on_state(Stage::Part {
            index: part.index,
            count,
        });
        let part_notes: Vec<NoteLine> = notes
            .iter()
            .filter(|line| {
                line.time_ms
                    .is_some_and(|t| part_of(t, &parts) == part.index)
            })
            .cloned()
            .collect();
        let messages = prompt::part_messages(
            &input.title,
            &input.date,
            &folder,
            *part,
            &prompt::format_notes(&part_notes),
            &prompt::format_transcript(&transcript[range.clone()]),
        );
        let text = pass(model, &messages, output, &mut on_text, cancel)?;
        let draft = output::clean(&text);
        if draft.is_empty() {
            return Err(EnhanceError::EmptyOutput);
        }
        output::check_not_copied(&draft, &transcript[range.clone()])?;
        drafts.push((*part, without_title(&draft)));
    }

    on_state(Stage::Merge { count });
    let messages = prompt::merge_messages(
        &input.title,
        &input.date,
        &folder,
        &plain_notes,
        &prompt::format_drafts(&drafts),
    );
    let text = pass(model, &messages, output, &mut on_text, cancel)?;
    finish(
        model,
        input,
        &folder,
        text,
        &transcript,
        Finish {
            output,
            parts: count,
            bleed_dropped,
        },
        &mut on_text,
        cancel,
    )
}

/// The part (from 1) a note typed at `time_ms` belongs to: the last part
/// that starts at or before it, or the first part for a note typed before
/// anyone spoke.
fn part_of(time_ms: u64, parts: &[PartInfo]) -> usize {
    parts
        .iter()
        .rev()
        .find(|part| part.start_ms <= time_ms)
        .map_or(1, |part| part.index)
}

/// One model call: checks the cancel flag first, streams the text so far to
/// `on_text`, and maps the model's errors.
fn pass(
    model: &mut dyn NotesModel,
    messages: &[ChatMessage],
    max_tokens: usize,
    on_text: &mut impl FnMut(&str),
    cancel: &AtomicBool,
) -> Result<String, EnhanceError> {
    if cancel.load(Ordering::SeqCst) {
        return Err(EnhanceError::Cancelled);
    }
    let mut so_far = String::new();
    let result = model.generate(
        messages,
        max_tokens,
        &mut |piece| {
            so_far.push_str(piece);
            on_text(&so_far);
        },
        cancel,
    );
    if cancel.load(Ordering::SeqCst) {
        return Err(EnhanceError::Cancelled);
    }
    match result {
        Ok(text) => Ok(text),
        Err(ModelError::Cancelled) => Err(EnhanceError::Cancelled),
        Err(ModelError::Failed(reason)) => Err(EnhanceError::Model(reason)),
    }
}

/// What [`finish`] needs to know about the run besides the text.
struct Finish {
    /// The most tokens a pass may write.
    output: usize,
    parts: usize,
    bleed_dropped: usize,
}

/// The checks on the final pass and the result. If the reply lacks the
/// Decisions and Action items sections, or has them out of order, a last
/// pass writes them from the notes.
///
/// While the last pass runs, `on_text` gets the notes followed by the
/// sections written so far, so the text on screen keeps the notes.
#[allow(clippy::too_many_arguments)]
fn finish(
    model: &mut dyn NotesModel,
    input: &MeetingInput,
    folder: &str,
    text: String,
    transcript: &[TranscriptLine],
    run: Finish,
    on_text: &mut impl FnMut(&str),
    cancel: &AtomicBool,
) -> Result<Enhanced, EnhanceError> {
    let mut reply = output::tidy_lists(&output::clean(&text));
    if input.notes.trim().is_empty() {
        reply = output::without_also_discussed(&reply);
    }
    if reply.is_empty() {
        return Err(EnhanceError::EmptyOutput);
    }
    output::check_not_copied(&reply, transcript)?;
    if output::check_sections(&reply).is_ok() {
        return Ok(Enhanced {
            title: output::suggested_title(&reply),
            markdown: reply,
            prompt_version: PROMPT_VERSION,
            parts: run.parts,
            bleed_dropped: run.bleed_dropped,
        });
    }

    let notes = output::without_sections(&reply);
    if notes.is_empty() {
        return Err(EnhanceError::EmptyOutput);
    }
    let messages = prompt::actions_messages(&input.title, &input.date, folder, &notes);
    let mut on_sections = |so_far: &str| on_text(&format!("{notes}\n\n{so_far}"));
    let sections = output::clean(&pass(
        model,
        &messages,
        run.output,
        &mut on_sections,
        cancel,
    )?);
    output::check_sections(&sections)?;

    let markdown = output::tidy_lists(&format!("{notes}\n\n{}", sections_only(&sections)));
    Ok(Enhanced {
        title: output::suggested_title(&markdown),
        markdown,
        prompt_version: PROMPT_VERSION,
        parts: run.parts,
        bleed_dropped: run.bleed_dropped,
    })
}

/// The last pass's reply from its `Decisions` heading on: anything the model
/// wrote before it (a title, a preamble) is dropped.
fn sections_only(text: &str) -> &str {
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if output::is_decisions_heading(line) {
            return text[offset..].trim();
        }
        offset += line.len();
    }
    text.trim()
}

/// A part's notes without their `# Title` line: only the merge pass titles
/// the meeting.
fn without_title(draft: &str) -> String {
    if output::suggested_title(draft).is_some() {
        let mut lines = draft.lines().skip_while(|l| l.trim().is_empty());
        lines.next();
        lines.collect::<Vec<_>>().join("\n").trim().to_owned()
    } else {
        draft.to_owned()
    }
}
