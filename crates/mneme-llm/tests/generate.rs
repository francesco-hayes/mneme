//! Runs the notes engine on a real model: generation, determinism and
//! cancel. Needs `MNEME_TEST_NOTES_MODEL` (see `common/mod.rs`); without it
//! each test prints a `SKIPPED` line and passes.

mod common;

use std::ops::ControlFlow;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use mneme_llm::{
    ChatMessage, GenerateOptions, LlmError, LoadOptions, NotesEngine, Sampling, StopReason,
};

/// What "within a second" allows, measured from the cancel to the return.
const CANCEL_LIMIT: Duration = Duration::from_secs(1);

fn prompt() -> Vec<ChatMessage> {
    vec![
        ChatMessage::system("You write short, plain answers."),
        ChatMessage::user("What is the capital of France? Answer in one sentence."),
    ]
}

fn load(test: &str, context_tokens: u32) -> Option<NotesEngine> {
    let path = common::notes_model(test)?;
    Some(NotesEngine::load(&path, &LoadOptions { context_tokens }).expect("the model loads"))
}

fn run(engine: &NotesEngine, options: &GenerateOptions) -> (String, Vec<String>, StopReason) {
    let mut pieces = Vec::new();
    let generation = engine
        .generate(
            &prompt(),
            options,
            &mut |piece| {
                pieces.push(piece.to_owned());
                ControlFlow::Continue(())
            },
            &AtomicBool::new(false),
        )
        .expect("generation succeeds");
    assert_eq!(pieces.concat(), generation.text);
    assert!(generation.prompt_tokens > 10);
    assert!(generation.new_tokens > 0);
    (generation.text, pieces, generation.stop)
}

#[test]
fn the_small_model_generates_the_same_text_twice() {
    let _lock = common::one_model_at_a_time();
    let Some(engine) = load("the_small_model_generates_the_same_text_twice", 4_096) else {
        return;
    };

    let greedy = GenerateOptions {
        max_new_tokens: 48,
        ..GenerateOptions::default()
    };
    let (first, pieces, stop) = run(&engine, &greedy);
    let (second, _, _) = run(&engine, &greedy);
    eprintln!(
        "greedy reply ({stop:?}, {} pieces): {first:?}",
        pieces.len()
    );
    assert_eq!(first, second, "greedy sampling repeats itself");
    assert!(pieces.len() > 1, "the text arrives in pieces");
    assert!(!first.trim().is_empty());
    // Thinking is off: no thought block in the reply.
    assert!(
        !first.contains("<think>") && !first.contains("</think>"),
        "{first:?}"
    );
    assert!(first.contains("Paris"), "{first:?}");
    assert_eq!(stop, StopReason::EndOfText);

    let seeded = GenerateOptions {
        max_new_tokens: 48,
        sampling: Sampling::Seeded {
            seed: 1234,
            temperature: 0.9,
        },
        ..GenerateOptions::default()
    };
    let (third, _, _) = run(&engine, &seeded);
    let (fourth, _, _) = run(&engine, &seeded);
    assert_eq!(third, fourth, "the same seed gives the same text");

    let short = GenerateOptions {
        max_new_tokens: 3,
        ..GenerateOptions::default()
    };
    let (_, _, stop) = run(&engine, &short);
    assert_eq!(stop, StopReason::MaxTokens);
}

#[test]
fn the_prompt_uses_the_models_own_template_with_thinking_off() {
    let _lock = common::one_model_at_a_time();
    let Some(engine) = load(
        "the_prompt_uses_the_models_own_template_with_thinking_off",
        4_096,
    ) else {
        return;
    };
    let text = engine.render_prompt(&prompt(), false).unwrap();
    assert!(text.contains("What is the capital of France?"));
    if text.contains("<|im_start|>") {
        // Qwen3.5: thinking off is an empty thought after the assistant turn.
        assert!(
            text.ends_with("<|im_start|>assistant\n<think>\n\n</think>\n\n"),
            "{text:?}"
        );
        let thinking = engine.render_prompt(&prompt(), true).unwrap();
        assert!(
            thinking.ends_with("<|im_start|>assistant\n<think>\n"),
            "{thinking:?}"
        );
    }
    let tokens = engine.count_tokens(&prompt(), false).unwrap();
    assert!((20..200).contains(&tokens), "{tokens} tokens");
}

/// A cancel set from another thread while tokens are being written.
#[test]
fn a_cancel_during_the_reply_stops_it_within_a_second() {
    let _lock = common::one_model_at_a_time();
    let Some(engine) = load("a_cancel_during_the_reply_stops_it_within_a_second", 4_096) else {
        return;
    };
    let cancel = AtomicBool::new(false);
    let (first_text, first_text_arrived) = mpsc::channel::<()>();
    let options = GenerateOptions {
        max_new_tokens: 2_000,
        ..GenerateOptions::default()
    };
    let long_reply = [ChatMessage::user(
        "Write a long story about a lighthouse keeper, at least a thousand words.",
    )];

    let (result, cancelled_at, returned_at) = thread::scope(|scope| {
        let cancel = &cancel;
        let canceller = scope.spawn(move || {
            first_text_arrived
                .recv_timeout(Duration::from_secs(60))
                .expect("text arrives");
            thread::sleep(Duration::from_millis(200));
            cancel.store(true, Ordering::SeqCst);
            Instant::now()
        });
        let mut pieces = 0;
        let result = engine.generate(
            &long_reply,
            &options,
            &mut |_| {
                pieces += 1;
                if pieces == 1 {
                    let _ = first_text.send(());
                }
                ControlFlow::Continue(())
            },
            cancel,
        );
        let returned_at = Instant::now();
        (result, canceller.join().unwrap(), returned_at)
    });

    assert_eq!(result, Err(LlmError::Cancelled));
    let took = returned_at.duration_since(cancelled_at);
    eprintln!("cancel during the reply took {took:?}");
    assert!(took < CANCEL_LIMIT, "{took:?}");
}

/// A cancel set while the prompt is being read: it waits for at most the
/// batch under way.
#[test]
fn a_cancel_while_the_prompt_is_read_stops_it_within_a_second() {
    let _lock = common::one_model_at_a_time();
    let Some(engine) = load(
        "a_cancel_while_the_prompt_is_read_stops_it_within_a_second",
        16_384,
    ) else {
        return;
    };
    // About 13,000 tokens: some fifty batches, about 26 seconds.
    let transcript = "[00:01:02] Me: We should move the review to Thursday afternoon. \
                      [00:01:09] Them: Thursday works, I will send the agenda.\n"
        .repeat(300);
    let messages = [
        ChatMessage::system("Write meeting notes."),
        ChatMessage::user(transcript),
    ];
    let prompt_tokens = engine.count_tokens(&messages, false).unwrap();
    assert!(prompt_tokens > 8_000, "{prompt_tokens} tokens");
    // Warm up: the first graph of each shape in a process is slower while
    // Metal builds its pipelines.
    let warm_up = GenerateOptions {
        max_new_tokens: 1,
        ..GenerateOptions::default()
    };
    let _ = run(&engine, &warm_up);

    let cancel = AtomicBool::new(false);
    let mut texts = 0;
    let started = Instant::now();
    let (result, cancelled_at, returned_at) = thread::scope(|scope| {
        let canceller = scope.spawn(|| {
            thread::sleep(Duration::from_millis(1_000));
            cancel.store(true, Ordering::SeqCst);
            Instant::now()
        });
        let result = engine.generate(
            &messages,
            &GenerateOptions::default(),
            &mut |_| {
                texts += 1;
                ControlFlow::Continue(())
            },
            &cancel,
        );
        let returned_at = Instant::now();
        (result, canceller.join().unwrap(), returned_at)
    });

    assert_eq!(result, Err(LlmError::Cancelled));
    assert_eq!(texts, 0, "the cancel came while the prompt was being read");
    let took = returned_at.duration_since(cancelled_at);
    eprintln!(
        "cancel while reading {prompt_tokens} prompt tokens took {took:?} ({:?} after the start)",
        returned_at.duration_since(started)
    );
    assert!(took < CANCEL_LIMIT, "{took:?}");
}

#[test]
fn the_text_callback_can_stop_the_reply() {
    let _lock = common::one_model_at_a_time();
    let Some(engine) = load("the_text_callback_can_stop_the_reply", 4_096) else {
        return;
    };
    let mut calls = 0;
    let result = engine.generate(
        &prompt(),
        &GenerateOptions::default(),
        &mut |_| {
            calls += 1;
            ControlFlow::Break(())
        },
        &AtomicBool::new(false),
    );
    assert_eq!(result, Err(LlmError::Cancelled));
    assert_eq!(calls, 1);
}

#[test]
fn a_prompt_that_fills_the_context_is_refused() {
    let _lock = common::one_model_at_a_time();
    let Some(engine) = load("a_prompt_that_fills_the_context_is_refused", 256) else {
        return;
    };
    let long = [ChatMessage::user("one two three four five ".repeat(100))];
    let tokens = engine.count_tokens(&long, false).unwrap();
    let result = engine.generate(
        &long,
        &GenerateOptions::default(),
        &mut |_| ControlFlow::Continue(()),
        &AtomicBool::new(false),
    );
    assert_eq!(
        result,
        Err(LlmError::PromptTooLong {
            prompt_tokens: tokens,
            context_tokens: 256,
        })
    );
}

#[test]
fn a_missing_model_file_names_its_path() {
    let path = std::env::temp_dir().join("mneme-no-such-model.gguf");
    let error = NotesEngine::load(&path, &LoadOptions::default()).unwrap_err();
    assert_eq!(error, LlmError::ModelFileMissing { path: path.clone() });
    assert!(error.to_string().contains(&path.display().to_string()));
}
