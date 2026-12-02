//! A scriptable [`NotesModel`] for tests, here and in the app (issue 042).

use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};

use crate::model::{ChatMessage, ModelError, NotesModel};
use crate::tokens::estimate_messages;

/// What the fake does on one call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FakeReply {
    /// Streams this text a word at a time.
    Text(String),
    /// Fails with this reason.
    Fail(String),
}

/// A model that replies from a script, one reply per call, in order.
///
/// It streams each reply a word at a time and checks the cancel flag before
/// each word. It refuses a prompt whose estimated tokens plus `max_tokens`
/// are over its context size, as a real engine would, so tests prove that
/// the prompts fit. It records every prompt it was given.
#[derive(Debug, Clone, Default)]
pub struct FakeModel {
    context_tokens: usize,
    replies: VecDeque<FakeReply>,
    calls: Vec<Vec<ChatMessage>>,
}

impl FakeModel {
    pub fn new(context_tokens: usize) -> Self {
        Self {
            context_tokens,
            ..Self::default()
        }
    }

    /// Adds a reply to the script.
    pub fn reply(mut self, text: impl Into<String>) -> Self {
        self.replies.push_back(FakeReply::Text(text.into()));
        self
    }

    /// Adds a failure to the script.
    pub fn fail(mut self, reason: impl Into<String>) -> Self {
        self.replies.push_back(FakeReply::Fail(reason.into()));
        self
    }

    /// The prompts of every call so far, in order.
    pub fn calls(&self) -> &[Vec<ChatMessage>] {
        &self.calls
    }
}

impl NotesModel for FakeModel {
    fn context_tokens(&self) -> usize {
        self.context_tokens
    }

    fn generate(
        &mut self,
        messages: &[ChatMessage],
        max_tokens: usize,
        on_text: &mut dyn FnMut(&str),
        cancel: &AtomicBool,
    ) -> Result<String, ModelError> {
        self.calls.push(messages.to_vec());
        let prompt = estimate_messages(messages);
        if prompt + max_tokens > self.context_tokens {
            return Err(ModelError::Failed(format!(
                "prompt of about {prompt} tokens plus {max_tokens} for output is over the \
                 context of {}",
                self.context_tokens
            )));
        }
        let text = match self.replies.pop_front() {
            Some(FakeReply::Text(text)) => text,
            Some(FakeReply::Fail(reason)) => return Err(ModelError::Failed(reason)),
            None => return Err(ModelError::Failed("the fake has no reply left".into())),
        };
        for piece in text.split_inclusive(' ') {
            if cancel.load(Ordering::SeqCst) {
                return Err(ModelError::Cancelled);
            }
            on_text(piece);
        }
        Ok(text)
    }
}
