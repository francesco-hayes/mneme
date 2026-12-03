//! The error types of the engine and of the model file check.

use std::error::Error;
use std::fmt;
use std::path::PathBuf;

/// Why loading a model or generating from it failed.
///
/// The messages are written to be shown to the user as they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LlmError {
    /// There is no file at the model's path.
    ModelFileMissing { path: PathBuf },
    /// llama.cpp could not load the file: not a model it can run, or not
    /// enough memory.
    LoadFailed { path: PathBuf },
    /// llama.cpp could not set up a context of this size, most often for
    /// lack of memory.
    ContextFailed { context_tokens: u32 },
    /// The model file has no chat template.
    NoChatTemplate,
    /// The model's chat template could not be rendered.
    Template { message: String },
    /// The prompt alone fills the context: nothing is left for the reply.
    PromptTooLong {
        prompt_tokens: usize,
        context_tokens: u32,
    },
    /// llama.cpp failed while reading the prompt or writing the reply.
    Decode { message: String },
    /// The cancel flag was set, or the text callback asked to stop.
    Cancelled,
}

impl fmt::Display for LlmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LlmError::ModelFileMissing { path } => {
                write!(f, "Model file not found: {}", path.display())
            }
            LlmError::LoadFailed { path } => write!(
                f,
                "The notes model could not be loaded from {}. The file may not be a model \
                 this engine can run, or the Mac may be out of memory.",
                path.display()
            ),
            LlmError::ContextFailed { context_tokens } => write!(
                f,
                "The notes model could not set up a {context_tokens}-token context. The Mac \
                 may be out of memory."
            ),
            LlmError::NoChatTemplate => {
                f.write_str("The model file has no chat template, so it cannot take a prompt.")
            }
            LlmError::Template { message } => {
                write!(f, "The model's chat template failed: {message}")
            }
            LlmError::PromptTooLong {
                prompt_tokens,
                context_tokens,
            } => write!(
                f,
                "The prompt is {prompt_tokens} tokens, which does not leave room for notes in \
                 the model's {context_tokens}-token context."
            ),
            LlmError::Decode { message } => write!(f, "The notes model failed: {message}"),
            LlmError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl Error for LlmError {}

/// Why [`inspect_gguf`](crate::inspect_gguf) refused a file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GgufError {
    /// There is no file at this path.
    NotFound { path: PathBuf },
    /// The file does not start with the GGUF magic bytes.
    NotGguf { path: PathBuf },
    /// The file ends inside its header or metadata.
    Truncated { path: PathBuf },
    /// The header or metadata is not valid GGUF.
    Invalid { path: PathBuf, reason: String },
    /// The file could not be read.
    Io { path: PathBuf, message: String },
}

impl fmt::Display for GgufError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GgufError::NotFound { path } => write!(f, "Model file not found: {}", path.display()),
            GgufError::NotGguf { path } => {
                write!(f, "{} is not a GGUF model file.", path.display())
            }
            GgufError::Truncated { path } => write!(
                f,
                "{} is incomplete: it ends inside its header.",
                path.display()
            ),
            GgufError::Invalid { path, reason } => {
                write!(f, "{} is not a valid GGUF file: {reason}", path.display())
            }
            GgufError::Io { path, message } => {
                write!(f, "Could not read {}: {message}", path.display())
            }
        }
    }
}

impl Error for GgufError {}
