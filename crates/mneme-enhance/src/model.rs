//! What this crate needs from a notes model, and nothing more.
//!
//! The bundled engine (issue 038) and a server (issue 039) each get an
//! adapter to [`NotesModel`] in issue 042. Rendering the model's chat
//! template, turning thinking off (Qwen3.5 needs an empty thought block or
//! `enable_thinking=false`, issue 037) and counting real tokens are the
//! adapter's job.

use std::fmt;
use std::sync::atomic::AtomicBool;

/// Who a chat message is from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    System,
    User,
    Assistant,
}

/// One message of a chat prompt.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChatMessage {
    pub role: Role,
    pub content: String,
}

impl ChatMessage {
    pub fn system(content: impl Into<String>) -> Self {
        Self {
            role: Role::System,
            content: content.into(),
        }
    }

    pub fn user(content: impl Into<String>) -> Self {
        Self {
            role: Role::User,
            content: content.into(),
        }
    }
}

/// Why a model call ended without a result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ModelError {
    /// The cancel flag was set while the model was working.
    Cancelled,
    /// Anything else: the engine failed, the server refused, the prompt did
    /// not fit. The text is shown to the user.
    Failed(String),
}

impl fmt::Display for ModelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ModelError::Cancelled => f.write_str("cancelled"),
            ModelError::Failed(reason) => f.write_str(reason),
        }
    }
}

impl std::error::Error for ModelError {}

/// A model that writes notes from a chat prompt.
pub trait NotesModel {
    /// The context size in tokens: prompt and output together must fit in
    /// it. For the bundled engine this is the size it is loaded with, for a
    /// server the size the user entered.
    fn context_tokens(&self) -> usize;

    /// Generates a reply to `messages`, at most `max_tokens` long.
    ///
    /// Calls `on_text` with each new piece of text as it is generated (the
    /// pieces joined are the reply), and returns the whole reply. Checks
    /// `cancel` often (between prompt batches and between tokens) and returns
    /// [`ModelError::Cancelled`] soon after it is set.
    fn generate(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: usize,
        on_text: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> Result<String, ModelError>;
}
