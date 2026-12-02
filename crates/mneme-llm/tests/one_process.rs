//! Whisper and the notes model in one process (issue 037, part 1).
//!
//! whisper-rs links its ggml (0.9.5) statically; llama.cpp brings its own
//! (0.26.0). They stay apart only because llama.cpp and its ggml are dylibs.
//! If both were linked statically the build would still finish, with
//! duplicate-symbol warnings, and llama.cpp would abort on its first graph
//! (`GGML_ASSERT(a->op == GGML_OP_FLASH_ATTN_EXT)`) because it called
//! whisper's ggml. This test is what catches that: it fails (the process
//! aborts) as soon as the notes model generates.
//!
//! It is its own test binary, with one test, so that the process exiting is
//! part of the test: an abort at exit (issue 005's rule: no engine alive at
//! exit) fails `cargo test` too.
//!
//! Needs both `MNEME_TEST_NOTES_MODEL` and a Whisper `tiny.en` model (see
//! `common/mod.rs`); skips cleanly without them.

mod common;

use std::ops::ControlFlow;
use std::sync::atomic::AtomicBool;

use mneme_llm::{ChatMessage, GenerateOptions, LoadOptions, NotesEngine};
use mneme_transcribe::{Language, Transcriber, WhisperEngine};

const EXPECTED_PHRASES: [&str; 3] = ["hello", "quick brown fox", "lazy dog"];

fn transcribe(whisper: &WhisperEngine, samples: &[f32], when: &str) {
    let spans = whisper
        .transcribe(samples, &Language::english())
        .unwrap_or_else(|error| panic!("Whisper failed {when}: {error}"));
    let text = spans
        .iter()
        .map(|span| span.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase();
    for phrase in EXPECTED_PHRASES {
        assert!(
            text.contains(phrase),
            "{when}: {phrase:?} missing from {text:?}"
        );
    }
}

#[test]
fn whisper_and_the_notes_model_share_one_process() {
    let test = "whisper_and_the_notes_model_share_one_process";
    let (Some(whisper_path), Some(notes_path)) =
        (common::whisper_model(test), common::notes_model(test))
    else {
        return;
    };
    let samples = common::read_wav(common::SPEECH_WAV);

    let whisper = WhisperEngine::load(&whisper_path).expect("Whisper loads");
    transcribe(&whisper, &samples, "before the notes model");

    let notes = NotesEngine::load(
        &notes_path,
        &LoadOptions {
            context_tokens: 2_048,
        },
    )
    .expect("the notes model loads");
    let reply = notes
        .generate(
            &[ChatMessage::user("Say hello in one short sentence.")],
            &GenerateOptions {
                max_new_tokens: 24,
                ..GenerateOptions::default()
            },
            &mut |_| ControlFlow::Continue(()),
            &AtomicBool::new(false),
        )
        .expect("the notes model generates");
    assert!(!reply.text.trim().is_empty(), "{reply:?}");

    transcribe(&whisper, &samples, "with the notes model loaded");
    drop(notes);
    transcribe(&whisper, &samples, "after the notes model was dropped");

    // Nothing is alive when the process exits.
    drop(whisper);
}
