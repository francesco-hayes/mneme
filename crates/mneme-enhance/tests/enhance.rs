//! Whole runs of `enhance` against the fake model. All meeting text here is
//! made up for these tests.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicBool, Ordering};

use mneme_core::Speaker;
use mneme_enhance::fake::FakeModel;
use mneme_enhance::{
    EnhanceError, Enhanced, MeetingInput, PROMPT_VERSION, Role, Stage, TimelineEntry,
    TranscriptLine, enhance, estimate_messages,
};

/// The notes pass's reply.
const NOTES_REPLY: &str = "# Release plan\n\n## Release\n- Ship the new build on Friday.";
/// The last pass's reply: Decisions and Action items from the notes.
const SECTIONS_REPLY: &str =
    "## Decisions\n- Ship on Friday.\n\n## Action items\n- [ ] You: write the release notes";

/// A fake that answers the notes pass and then the last pass.
fn two_replies(context_tokens: usize) -> FakeModel {
    FakeModel::new(context_tokens)
        .reply(NOTES_REPLY)
        .reply(SECTIONS_REPLY)
}

fn notes_and_sections() -> String {
    format!("{NOTES_REPLY}\n\n{SECTIONS_REPLY}")
}

fn short_meeting() -> MeetingInput {
    MeetingInput::from_files(
        "Standup",
        "2026-10-27 09:30",
        "## Release\n- ship Friday\n\n- typed afterwards\n",
        "[00:00:01] Them: So the plan is to ship the new build on Friday.\n\
         [00:00:02] Me: So the plan is to ship the new build on Friday.\n\
         [00:00:05] Me: [not transcribed]\n\
         [00:00:09] Me: I can write the release notes before then.\n\
         [00:00:12] Them: Yeah.\n",
        "{\"t\":\"00:00:03\",\"text\":\"## Release\"}\n\
         {\"t\":\"00:00:04\",\"text\":\"- ship\"}\n\
         {\"t\":\"00:00:06\",\"text\":\"- ship Friday\"}\n",
    )
}

struct Run {
    result: Result<Enhanced, EnhanceError>,
    stages: Vec<Stage>,
    texts: Vec<String>,
    model: FakeModel,
}

fn run(input: &MeetingInput, mut model: FakeModel) -> Run {
    let stages = RefCell::new(Vec::new());
    let texts = RefCell::new(Vec::new());
    let cancel = AtomicBool::new(false);
    let result = enhance(
        input,
        &mut model,
        |stage| stages.borrow_mut().push(stage),
        |text| texts.borrow_mut().push(text.to_owned()),
        &cancel,
    );
    Run {
        result,
        stages: stages.into_inner(),
        texts: texts.into_inner(),
        model,
    }
}

fn user_prompt(model: &FakeModel, call: usize) -> &str {
    let messages = &model.calls()[call];
    assert_eq!(messages[0].role, Role::System);
    assert_eq!(messages[1].role, Role::User);
    &messages[1].content
}

#[test]
fn a_meeting_that_fits_is_one_pass() {
    let run = run(&short_meeting(), two_replies(24_576));
    let enhanced = run.result.unwrap();
    assert_eq!(enhanced.markdown, notes_and_sections());
    assert_eq!(enhanced.title.as_deref(), Some("Release plan"));
    assert_eq!(enhanced.prompt_version, PROMPT_VERSION);
    assert_eq!(enhanced.parts, 1);
    assert_eq!(enhanced.bleed_dropped, 1);
    assert_eq!(run.stages, [Stage::Whole]);
    // The text so far, growing through both passes to the whole result.
    assert_eq!(
        run.texts.last().map(String::as_str),
        Some(notes_and_sections().as_str())
    );
    assert!(run.texts.windows(2).all(|w| w[1].starts_with(&w[0])));

    assert_eq!(run.model.calls().len(), 2);
    let user = user_prompt(&run.model, 0);
    assert!(user.starts_with("Meeting: Standup\nDate: 2026-10-27 09:30\n"));
    assert!(user.contains(
        "## My notes\n\n## Release (typed at 00:00:03)\n- ship Friday (typed at 00:00:04)\n\n\
         - typed afterwards\n"
    ));
    // The user's lines read "You" and the other side's "They".
    assert!(user.contains("Folder: (none)\n"));
    assert!(user.contains(
        "## Transcript\n\n\
         [00:00:01] They: So the plan is to ship the new build on Friday.\n\
         [00:00:05] You: [not transcribed]\n\
         [00:00:09] You: I can write the release notes before then.\n\
         [00:00:12] They: Yeah.\n"
    ));

    // The last pass reads the finished notes, not the transcript.
    let calls = run.model.calls();
    assert!(
        calls[1][0]
            .content
            .starts_with("You read a meeting's notes and list its decisions")
    );
    let last = user_prompt(&run.model, 1);
    assert!(last.contains(&format!("## Notes\n\n{NOTES_REPLY}\n")));
    assert!(!last.contains("[00:00:01]"));
}

#[test]
fn the_folder_name_is_context_and_the_other_side_is_they() {
    let input = short_meeting().with_folder(Some("Acme"));
    let run = run(&input, two_replies(24_576));
    assert!(run.result.is_ok());
    let user = user_prompt(&run.model, 0);
    assert!(user.contains("Folder: Acme\n"));
    assert!(user.contains("[00:00:01] They: So the plan is"));
    assert!(user.contains("[00:00:09] You: I can write"));
    assert!(!user.contains("Them:") && !user.contains("Me:") && !user.contains("Acme:"));
    // The last pass gets the folder too.
    assert!(user_prompt(&run.model, 1).contains("Folder: Acme\n"));
}

#[test]
fn a_reply_with_the_sections_is_kept_as_is() {
    let reply = notes_and_sections();
    let run = run(&short_meeting(), FakeModel::new(24_576).reply(&reply));
    assert_eq!(run.result.unwrap().markdown, reply);
    assert_eq!(run.model.calls().len(), 1);
}

#[test]
fn a_reply_missing_a_section_gets_both_from_the_last_pass() {
    let notes =
        format!("{NOTES_REPLY}\n\n## Decisions\nNone recorded.\n\n## Later\n- A topic after it.");
    let reply = "Here are the sections.\n\n## Decisions\n- Ship on Friday.\n## Action items\nNone recorded.";
    let run = run(
        &short_meeting(),
        FakeModel::new(24_576).reply(notes).reply(reply),
    );
    assert_eq!(
        run.result.unwrap().markdown,
        format!(
            "{NOTES_REPLY}\n\n## Later\n- A topic after it.\n\n\
             ## Decisions\n- Ship on Friday.\n## Action items\nNone recorded."
        )
    );
    // The last pass saw the notes without the half-written section.
    assert!(!user_prompt(&run.model, 1).contains("None recorded."));
}

#[test]
fn a_last_pass_without_the_sections_fails_the_run() {
    let run = run(
        &short_meeting(),
        FakeModel::new(24_576)
            .reply(NOTES_REPLY)
            .reply("## Decisions\n- Ship on Friday."),
    );
    assert_eq!(
        run.result,
        Err(EnhanceError::MissingSections {
            decisions: false,
            action_items: true
        })
    );
}

#[test]
fn output_that_copies_the_transcript_with_the_prompt_labels_is_a_failed_run() {
    let reply = "# Notes\n\
                 [00:00:01] They: So the plan is to ship the new build on Friday.\n\
                 [00:00:09] You: I can write the release notes before then.\n\
                 [00:00:12] They: Yeah.\n\
                 [00:00:13] They: Yeah.";
    let input = short_meeting().with_folder(Some("Acme"));
    let run = run(&input, FakeModel::new(8_192).reply(reply));
    assert!(matches!(
        run.result,
        Err(EnhanceError::CopiedTranscript { .. })
    ));
    assert_eq!(run.model.calls().len(), 1);
}

#[test]
fn empty_notes_and_no_timeline_still_make_a_prompt() {
    let input = MeetingInput::from_files(
        "Meeting",
        "2026-10-27",
        "",
        "[00:00:01] Them: Hello.\n[00:00:05] Me: [not transcribed]\n",
        "",
    );
    let run = run(&input, two_replies(8_192));
    assert!(run.result.is_ok());
    let user = user_prompt(&run.model, 0);
    assert!(user.contains("## My notes\n\n(none)\n"));
    assert!(user.contains("[00:00:05] You: [not transcribed]"));
    assert!(!user.contains("typed at"));
}

#[test]
fn notes_without_a_transcript_are_enough() {
    let input = MeetingInput::from_files("M", "d", "- an idea\n", "", "");
    assert!(run(&input, two_replies(8_192)).result.is_ok());
}

#[test]
fn nothing_to_enhance_calls_no_model() {
    let input = MeetingInput::from_files("M", "d", " \n", "[00:00:01] Me: [not transcribed]\n", "");
    let run = run(&input, FakeModel::new(8_192).reply(NOTES_REPLY));
    assert_eq!(run.result, Err(EnhanceError::NothingToEnhance));
    assert!(run.model.calls().is_empty());
}

#[test]
fn the_title_suggestion_is_absent_without_a_first_heading() {
    let reply = "## Release\n- Ship on Friday.";
    let enhanced = run(
        &short_meeting(),
        FakeModel::new(8_192).reply(reply).reply(SECTIONS_REPLY),
    )
    .result
    .unwrap();
    assert_eq!(enhanced.title, None);
    assert_eq!(enhanced.markdown, format!("{reply}\n\n{SECTIONS_REPLY}"));
}

#[test]
fn output_that_copies_the_transcript_is_a_failed_run() {
    let reply = "# Notes\n\
                 [00:00:01] Them: So the plan is to ship the new build on Friday.\n\
                 [00:00:09] Me: I can write the release notes before then.\n\
                 [00:00:12] Them: Yeah.\n\
                 [00:00:13] Them: Yeah.";
    let run = run(&short_meeting(), FakeModel::new(8_192).reply(reply));
    assert_eq!(
        run.result,
        Err(EnhanceError::CopiedTranscript {
            copied_lines: 4,
            lines: 5
        })
    );
}

#[test]
fn empty_and_malformed_output_are_errors() {
    for reply in ["  \n", "<think>\nhmm\n</think>\n"] {
        let run = run(&short_meeting(), FakeModel::new(8_192).reply(reply));
        assert_eq!(run.result, Err(EnhanceError::EmptyOutput), "{reply:?}");
    }
    // A reply of only the two sections, out of order, leaves no notes.
    let run = run(
        &short_meeting(),
        FakeModel::new(8_192).reply("## Action items\n- [ ] x\n## Decisions\nNone recorded."),
    );
    assert_eq!(run.result, Err(EnhanceError::EmptyOutput));
}

#[test]
fn a_model_failure_is_reported() {
    let run = run(
        &short_meeting(),
        FakeModel::new(8_192).fail("out of memory"),
    );
    assert_eq!(run.result, Err(EnhanceError::Model("out of memory".into())));
}

/// A made-up two-hour meeting in three stretches of 40 minutes, a line every
/// six seconds, with a pause of about a minute between stretches (after
/// 00:39:54 and 01:20:54). Notes typed in each stretch, and one typed
/// afterwards.
fn two_hour_meeting() -> MeetingInput {
    let mut transcript = Vec::new();
    for (stretch, topic) in ["alpha", "beta", "gamma"].iter().enumerate() {
        let from = stretch as u64 * 2_460;
        for i in 0..400u64 {
            let (speaker, text) = if i % 2 == 0 {
                (
                    Speaker::Them,
                    format!("Point {i} on the {topic} plan needs a decision from the team soon."),
                )
            } else {
                (
                    Speaker::Me,
                    format!("I will look at item {i} for {topic} and report back tomorrow."),
                )
            };
            transcript.push(TranscriptLine::new((from + i * 6) * 1000, speaker, text));
        }
    }
    MeetingInput {
        title: "Planning".into(),
        date: "2026-10-27 14:00".into(),
        notes: "# Planning\n- Alpha budget\n- Beta hiring\n- Gamma launch\n- typed afterwards\n"
            .into(),
        transcript,
        timeline: vec![
            TimelineEntry::new(30_000, "# Planning"),
            TimelineEntry::new(600_000, "- Alpha budget"),
            TimelineEntry::new(3_000_000, "- Beta hiring"),
            TimelineEntry::new(5_400_000, "- Gamma launch"),
        ],
        folder: None,
    }
}

const PART_REPLY: &str = "# Part\n\n- Something was discussed.\n\n## Decisions\nNone recorded.\n\n\
                          ## Action items\nNone recorded.";
const MERGE_REPLY: &str = "# Quarter planning\n\n- Alpha budget\n- Beta hiring\n- Gamma launch";

#[test]
fn a_two_hour_meeting_is_split_at_the_pauses_and_merged() {
    let input = two_hour_meeting();
    let context = 19_500;
    let model = FakeModel::new(context)
        .reply(PART_REPLY)
        .reply(PART_REPLY)
        .reply(PART_REPLY)
        .reply(MERGE_REPLY)
        .reply(SECTIONS_REPLY);
    let run = run(&input, model);
    let enhanced = run.result.unwrap();
    assert_eq!(enhanced.parts, 3);
    assert_eq!(
        enhanced.markdown,
        format!("{MERGE_REPLY}\n\n{SECTIONS_REPLY}")
    );
    assert_eq!(enhanced.title.as_deref(), Some("Quarter planning"));
    assert_eq!(
        run.stages,
        [
            Stage::Part { index: 1, count: 3 },
            Stage::Part { index: 2, count: 3 },
            Stage::Part { index: 3, count: 3 },
            Stage::Merge { count: 3 },
        ]
    );

    let calls = run.model.calls();
    assert_eq!(calls.len(), 5);
    // Every prompt fit, with room for the output (the fake refuses one that
    // does not).
    for call in calls {
        assert!(estimate_messages(call) + 2_048 <= context);
    }

    // Cut at the pauses: 40:00 to 41:00 and 81:00 to 82:00.
    let part = |i: usize| user_prompt(&run.model, i);
    assert!(part(0).contains("part 1 of 3 of the meeting, from 00:00:00 to 00:39:54"));
    assert!(part(1).contains("part 2 of 3 of the meeting, from 00:41:00 to 01:20:54"));
    assert!(part(2).contains("part 3 of 3 of the meeting, from 01:22:00 to 02:01:54"));
    assert!(part(0).contains("Point 398 on the alpha plan") && !part(0).contains("beta"));
    assert!(part(1).contains("Point 0 on the beta plan") && part(1).contains("item 399 for beta"));
    assert!(!part(1).contains("alpha plan") && !part(1).contains("gamma plan"));

    // Notes go to the part they were typed in; the line typed afterwards
    // only to the merge.
    assert!(part(0).contains("# Planning (typed at 00:00:30)\n- Alpha budget (typed at 00:10:00)"));
    assert!(!part(0).contains("Beta hiring") && !part(0).contains("Gamma launch"));
    assert!(part(1).contains("- Beta hiring (typed at 00:50:00)"));
    assert!(!part(1).contains("Alpha budget") && !part(1).contains("Gamma launch"));
    assert!(part(2).contains("- Gamma launch (typed at 01:30:00)"));
    for i in 0..3 {
        assert!(!part(i).contains("typed afterwards"));
    }

    // The merge pass: its own instructions, all the notes as written, and
    // each part's notes without the part's title, in order.
    assert!(
        calls[3][0]
            .content
            .starts_with("You merge the notes written for consecutive parts")
    );
    let merge = part(3);
    assert!(merge.contains("## My notes\n\n# Planning\n- Alpha budget\n- Beta hiring\n- Gamma launch\n- typed afterwards\n"));
    let first = merge
        .find("--- Part 1 of 3, 00:00:00 to 00:39:54 ---")
        .unwrap();
    let second = merge
        .find("--- Part 2 of 3, 00:41:00 to 01:20:54 ---")
        .unwrap();
    let third = merge
        .find("--- Part 3 of 3, 01:22:00 to 02:01:54 ---")
        .unwrap();
    assert!(first < second && second < third);
    assert!(!merge.contains("# Part"));
    assert_eq!(merge.matches("- Something was discussed.").count(), 3);
    // Each part's Decisions and Action items reach the merge.
    assert_eq!(merge.matches("## Decisions\nNone recorded.").count(), 3);
    // The merge reply had no sections, so a last pass read the merged notes.
    assert!(user_prompt(&run.model, 4).contains(&format!("## Notes\n\n{MERGE_REPLY}\n")));
}

#[test]
fn cancel_during_a_part_stops_the_run() {
    let input = two_hour_meeting();
    let mut model = FakeModel::new(19_500)
        .reply(PART_REPLY)
        .reply(PART_REPLY)
        .reply(PART_REPLY)
        .reply(MERGE_REPLY);
    let cancel = AtomicBool::new(false);
    let stage = Cell::new(None);
    let result = enhance(
        &input,
        &mut model,
        |s| stage.set(Some(s)),
        |text| {
            if stage.get() == Some(Stage::Part { index: 2, count: 3 }) && text.len() > 5 {
                cancel.store(true, Ordering::SeqCst);
            }
        },
        &cancel,
    );
    assert_eq!(result, Err(EnhanceError::Cancelled));
    assert_eq!(model.calls().len(), 2);
}

#[test]
fn a_cancel_set_before_the_run_calls_no_model() {
    let mut model = two_replies(8_192);
    let cancel = AtomicBool::new(true);
    let result = enhance(&short_meeting(), &mut model, |_| {}, |_| {}, &cancel);
    assert_eq!(result, Err(EnhanceError::Cancelled));
    assert!(model.calls().is_empty());
}

#[test]
fn a_part_that_copies_the_transcript_fails_the_run() {
    let input = two_hour_meeting();
    let copy = "[00:00:00] Them: Point 0 on the alpha plan needs a decision from the team soon.\n\
                [00:00:06] Me: I will look at item 1 for alpha and report back tomorrow.\n\
                [00:00:12] Them: Point 2 on the alpha plan needs a decision from the team soon.";
    let run = run(&input, FakeModel::new(19_500).reply(copy));
    assert!(matches!(
        run.result,
        Err(EnhanceError::CopiedTranscript { .. })
    ));
    assert_eq!(run.model.calls().len(), 1);
}

#[test]
fn a_context_too_small_even_for_parts_is_refused_before_any_call() {
    let run = run(&two_hour_meeting(), FakeModel::new(4_096));
    assert!(matches!(
        run.result,
        Err(EnhanceError::ContextTooSmall {
            context_tokens: 4_096,
            ..
        })
    ));
    assert!(run.model.calls().is_empty());
}

#[test]
fn cancel_during_the_last_pass_stops_the_run() {
    let mut model = two_replies(24_576);
    let cancel = AtomicBool::new(false);
    let result = enhance(
        &short_meeting(),
        &mut model,
        |_| {},
        |text| {
            if text.contains("## Decisions") {
                cancel.store(true, Ordering::SeqCst);
            }
        },
        &cancel,
    );
    assert_eq!(result, Err(EnhanceError::Cancelled));
    assert_eq!(model.calls().len(), 2);
}

#[test]
fn every_run_gets_consistent_bullets_and_the_overview_stays_sentences() {
    let reply = "# Plan\n\n## Overview\nYou went over the release.\nIt ships on Friday.\n\n\
                 ## Release\nYou will ship on Friday.\n*   Them will test it.\n\n\
                 ## Decisions\nShip on Friday.\n\n## Action items\nNone recorded.";
    for input in [
        short_meeting(),
        MeetingInput::from_files("M", "d", "", "[00:00:01] Me: We ship on Friday.\n", ""),
    ] {
        let markdown = run(&input, FakeModel::new(8_192).reply(reply))
            .result
            .unwrap()
            .markdown;
        assert_eq!(
            markdown,
            "# Plan\n\n## Overview\nYou went over the release.\nIt ships on Friday.\n\n\
             ## Release\n- You will ship on Friday.\n- Them will test it.\n\n\
             ## Decisions\n- Ship on Friday.\n\n## Action items\nNone recorded."
        );
    }
}

#[test]
fn also_discussed_is_other_points_only_without_typed_notes() {
    let reply = "# Plan\n\n## Release\n- Ship Friday.\n\n## Also discussed\n- Lunch.\n\n\
                 ## Decisions\nNone recorded.\n\n## Action items\nNone recorded.";
    let no_notes = MeetingInput::from_files("M", "d", "", "[00:00:01] Me: Ship Friday.\n", "");
    let markdown = run(&no_notes, FakeModel::new(8_192).reply(reply))
        .result
        .unwrap()
        .markdown;
    assert!(markdown.contains("## Other points\n- Lunch."));
    let markdown = run(&short_meeting(), FakeModel::new(8_192).reply(reply))
        .result
        .unwrap()
        .markdown;
    assert!(markdown.contains("## Also discussed\n- Lunch."));
}
