//! Helpers shared by the integration tests.
//!
//! Tests that need a model read its path from the environment and print a
//! `SKIPPED` line and pass when it is not set or the file is absent. Model
//! files are never committed.
//!
//! - `MNEME_TEST_NOTES_MODEL`: a GGUF notes model, for example
//!   `Qwen3.5-4B-Q4_K_M.gguf` from Mneme's list.
//! - `MNEME_TEST_MODEL`: a Whisper model, `ggml-tiny.en.bin`, as in
//!   mneme-transcribe's tests; else `crates/mneme-transcribe/models/`.

// Each test binary uses its own part of this module.
#![allow(dead_code)]

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The speech fixture of mneme-transcribe's tests: 5.75 s saying "Hello,
/// this is a test of the meeting transcription. The quick brown fox jumps
/// over the lazy dog."
pub const SPEECH_WAV: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../mneme-transcribe/tests/data/speech.wav"
);

const DEFAULT_WHISPER_MODEL: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../mneme-transcribe/models/ggml-tiny.en.bin"
);

fn skipped(test: &str, why: &str) {
    // Straight to stderr so it shows without `--nocapture`.
    let _ = writeln!(std::io::stderr(), "SKIPPED {test}: {why}");
}

pub fn notes_model(test: &str) -> Option<PathBuf> {
    let path = std::env::var_os("MNEME_TEST_NOTES_MODEL").map(PathBuf::from);
    let found = path.filter(|path| path.is_file());
    if found.is_none() {
        skipped(
            test,
            "set MNEME_TEST_NOTES_MODEL to a GGUF notes model file (Qwen3.5-4B-Q4_K_M.gguf).",
        );
    }
    found
}

pub fn whisper_model(test: &str) -> Option<PathBuf> {
    let path = std::env::var_os("MNEME_TEST_MODEL")
        .map_or_else(|| PathBuf::from(DEFAULT_WHISPER_MODEL), PathBuf::from);
    if path.is_file() {
        Some(path)
    } else {
        skipped(
            test,
            "no Whisper model file. Set MNEME_TEST_MODEL to a ggml-tiny.en.bin file.",
        );
        None
    }
}

/// Held by each test that loads the notes model, so two 3 GB models are not
/// loaded at once and timings are not shared with another test's GPU work.
pub fn one_model_at_a_time() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    LOCK.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Reads a 16 kHz mono 16-bit WAV as `f32` samples.
pub fn read_wav(path: &str) -> Vec<f32> {
    let mut reader = hound::WavReader::open(path).expect("the speech fixture opens");
    reader
        .samples::<i16>()
        .map(|sample| f32::from(sample.expect("a readable sample")) / 32_768.0)
        .collect()
}
