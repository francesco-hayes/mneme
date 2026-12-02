//! Mneme's bundled notes engine (PRD 07): a GGUF model run by llama.cpp on
//! Metal, in the app's own process.
//!
//! - [`NotesEngine`] loads a model file and generates a reply to a chat
//!   prompt, streaming the text and stopping within about a second of a
//!   cancel. The model's own chat template is rendered with a Jinja engine.
//! - [`inspect_gguf`] checks a model file the user picked without loading
//!   it: its name, its context length, and whether it is too large.
//! - [`mac_memory_bytes`] and [`too_large`] decide the "too large for this
//!   Mac" warning for Mneme's list and for model files.
//!
//! Mneme's list itself (the catalog and the downloads) is in
//! `mneme-transcribe`, beside the Whisper models, so that crate's downloader
//! stays the only code that uses the network. This crate does not depend on
//! `mneme-enhance`; issue 042 adapts [`NotesEngine`] to its `NotesModel`.
//!
//! # Linking
//!
//! llama.cpp and its ggml are dylibs (`llama-cpp-2`'s `dynamic-link`), apart
//! from the ggml that whisper-rs links statically: the two are 17 versions
//! apart and linking both statically crashes llama.cpp on its first graph
//! (issue 037). `tests/one_process.rs` runs Whisper and this engine in one
//! process to keep it that way. An app that links this crate must ship the
//! dylibs and find them through its rpath (issue 042).
//!
//! ```no_run
//! use std::ops::ControlFlow;
//! use std::sync::atomic::AtomicBool;
//! use mneme_llm::{ChatMessage, GenerateOptions, LoadOptions, NotesEngine};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let engine = NotesEngine::load("/path/to/Qwen3.5-4B-Q4_K_M.gguf", &LoadOptions::default())?;
//! let cancel = AtomicBool::new(false); // set from another thread to stop
//! let reply = engine.generate(
//!     &[ChatMessage::system("Write meeting notes."), ChatMessage::user("…")],
//!     &GenerateOptions::default(),
//!     &mut |piece| {
//!         print!("{piece}");
//!         ControlFlow::Continue(())
//!     },
//!     &cancel,
//! )?;
//! drop(engine); // frees the model's memory
//! # let _ = reply;
//! # Ok(())
//! # }
//! ```

mod engine;
mod error;
mod gguf;
mod memory;
mod template;
mod utf8;

pub use engine::{
    DEFAULT_CONTEXT_TOKENS, GenerateOptions, Generation, LoadOptions, NotesEngine,
    PROMPT_BATCH_TOKENS, Sampling, StopReason,
};
pub use error::{GgufError, LlmError};
pub use gguf::{GgufInfo, inspect_gguf};
pub use memory::{MEMORY_SHARE_PERCENT, mac_memory_bytes, too_large, too_large_for_this_mac};
pub use template::{ChatMessage, Role};

/// The notes model the unit tests use: `MNEME_TEST_NOTES_MODEL`, or `None`
/// after printing why the test is skipped.
#[cfg(test)]
fn test_model_path(test: &str) -> Option<std::path::PathBuf> {
    use std::io::Write;
    let path = std::env::var_os("MNEME_TEST_NOTES_MODEL").map(std::path::PathBuf::from);
    match path {
        Some(path) if path.is_file() => Some(path),
        _ => {
            let _ = writeln!(
                std::io::stderr(),
                "SKIPPED {test}: set MNEME_TEST_NOTES_MODEL to a GGUF notes model file."
            );
            None
        }
    }
}
