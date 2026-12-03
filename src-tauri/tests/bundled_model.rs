//! The bundled engine's adapter against a real model file. Skipped unless
//! `MNEME_TEST_NOTES_MODEL` names a GGUF notes model (for example Qwen3.5 4B
//! from issue 037). Nothing is downloaded.

use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use mneme_enhance::{ChatMessage, ModelError};
use mneme_lib::app::BundledModel;

fn model_path() -> Option<PathBuf> {
    let path = std::env::var_os("MNEME_TEST_NOTES_MODEL").map(PathBuf::from);
    match path {
        Some(path) if path.is_file() => Some(path),
        _ => {
            eprintln!("SKIPPED: set MNEME_TEST_NOTES_MODEL to a GGUF notes model file.");
            None
        }
    }
}

#[test]
fn the_adapter_streams_a_reply_and_stops_on_cancel() {
    let Some(path) = model_path() else { return };
    let mut opened = BundledModel::open(&path, 4_096).unwrap();
    assert!(opened.interrupt.is_none());
    assert_eq!(opened.model.context_tokens(), 4_096);

    let messages = [
        ChatMessage::system("You answer in one short sentence."),
        ChatMessage::user("What is the capital of France?"),
    ];
    let mut streamed = String::new();
    let text = opened
        .model
        .generate(
            &messages,
            256,
            &mut |piece| streamed.push_str(piece),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(text, streamed);
    assert!(text.contains("Paris"), "{text}");

    // Cut off by the output limit: a failure, never notes to save.
    let error = opened
        .model
        .generate(&messages, 1, &mut |_| {}, &AtomicBool::new(false))
        .unwrap_err();
    assert!(matches!(error, ModelError::Failed(_)), "{error:?}");

    let cancelled = opened
        .model
        .generate(&messages, 256, &mut |_| {}, &AtomicBool::new(true))
        .unwrap_err();
    assert_eq!(cancelled, ModelError::Cancelled);
}

#[test]
fn a_missing_model_file_names_its_path() {
    let path = PathBuf::from("/nonexistent/mneme-test/model.gguf");
    let Err(error) = BundledModel::open(&path, 4_096) else {
        panic!("a missing file loaded");
    };
    assert_eq!(
        error,
        "Model file not found: /nonexistent/mneme-test/model.gguf"
    );
}
