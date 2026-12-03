//! The engine: llama.cpp through `llama-cpp-2`, on Metal.
//!
//! Every call to `llama-cpp-2` in Mneme is in this file. Its README warns
//! that the llama.cpp API can be misused into undefined behavior, so the
//! rules it relies on are kept here, in one place:
//!
//! - The backend is started once per process and never freed
//!   ([`backend`]); llama.cpp allows only one at a time.
//! - A context borrows its model, so it lives inside [`NotesEngine::generate`]
//!   and is dropped before the call returns; its memory (the KV cache) goes
//!   with it. The model goes when the engine is dropped. Nothing is kept
//!   warm (PRD 07).
//! - A token is only turned into text when its id is inside the vocabulary.
//! - The binding cannot interrupt a decode under way (its issue #1180), so
//!   the prompt goes in in batches of [`PROMPT_BATCH_TOKENS`] and the cancel
//!   flag is checked before each batch and before each new token.

use std::num::NonZeroU32;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

use llama_cpp_2::LogOptions;
use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::LlamaModel;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::vocab::LlamaVocab;

use crate::error::LlmError;
use crate::template::{ChatMessage, SpecialTokens, render_chat};
use crate::utf8::Utf8Stream;

/// The context size the bundled engine uses unless told otherwise: the size
/// issue 037 measured memory and speed at. Memory grows with it, so it is
/// never the model's maximum by default.
pub const DEFAULT_CONTEXT_TOKENS: u32 = 24_576;

/// Prompt tokens fed to llama.cpp at a time. A batch cannot be interrupted,
/// so this bounds how long a cancel can wait while the prompt is read. At
/// 512 a batch took 0.9–1.1 s on an M2 Pro with Qwen3.5 4B (about 500 tokens
/// a second, as in issue 037), too close to the one-second promise and over
/// it on slower Macs; at 256 it takes about half that, and reading a
/// 12,900-token prompt took 2% longer (26.5 s against 26.1 s).
pub const PROMPT_BATCH_TOKENS: usize = 256;

/// Every layer on the GPU.
const ALL_LAYERS: u32 = 1_000;

/// How a model is loaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadOptions {
    /// Prompt and reply together must fit in this many tokens. Defaults to
    /// [`DEFAULT_CONTEXT_TOKENS`].
    pub context_tokens: u32,
}

impl Default for LoadOptions {
    fn default() -> Self {
        LoadOptions {
            context_tokens: DEFAULT_CONTEXT_TOKENS,
        }
    }
}

/// How the next token is picked.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Sampling {
    /// Always the most likely token: the same prompt gives the same text.
    Greedy,
    /// Random with a fixed seed (top-k 40, top-p 0.95, then `temperature`):
    /// the same prompt and seed give the same text.
    Seeded { seed: u32, temperature: f32 },
}

/// How a reply is generated.
#[derive(Debug, Clone, PartialEq)]
pub struct GenerateOptions {
    /// The reply stops after this many tokens.
    pub max_new_tokens: usize,
    pub sampling: Sampling,
    /// Passed to the chat template as `enable_thinking`. Off by default:
    /// Qwen3.5 then starts its reply with an empty thought instead of
    /// thinking first (issue 037).
    pub enable_thinking: bool,
}

impl Default for GenerateOptions {
    fn default() -> Self {
        GenerateOptions {
            max_new_tokens: 2_048,
            sampling: Sampling::Greedy,
            enable_thinking: false,
        }
    }
}

/// Why a reply ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopReason {
    /// The model ended its turn.
    EndOfText,
    /// [`GenerateOptions::max_new_tokens`] was reached.
    MaxTokens,
    /// The context is full.
    ContextFull,
}

/// A finished reply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Generation {
    /// The whole reply: the pieces passed to the text callback, joined.
    pub text: String,
    pub prompt_tokens: usize,
    pub new_tokens: usize,
    pub stop: StopReason,
}

/// The process's llama.cpp backend, started on first use. llama.cpp's and
/// ggml's log output is turned off first: starting the backend already
/// logs (the Metal device and its shader libraries).
fn backend() -> Option<&'static LlamaBackend> {
    static BACKEND: OnceLock<Option<LlamaBackend>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            llama_cpp_2::send_logs_to_tracing(LogOptions::default().with_logs_enabled(false));
            LlamaBackend::init().ok()
        })
        .as_ref()
}

/// A GGUF model loaded on the GPU, ready to generate.
///
/// Load it for one enhancement and drop it after: dropping it frees the
/// model's memory. It can be sent to another thread. Several engines can be
/// loaded at once, memory permitting.
pub struct NotesEngine {
    model: LlamaModel,
    path: PathBuf,
    context_tokens: u32,
    template: String,
    special: SpecialTokens,
}

impl std::fmt::Debug for NotesEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NotesEngine")
            .field("path", &self.path)
            .field("context_tokens", &self.context_tokens)
            .finish_non_exhaustive()
    }
}

impl NotesEngine {
    /// Loads the GGUF file at `path` with every layer on the GPU.
    ///
    /// Takes a few seconds, more the first time after a build while Metal
    /// compiles its shaders. The context itself is set up for each
    /// [`generate`](Self::generate), so a context too large for the Mac
    /// fails there, with [`LlmError::ContextFailed`].
    pub fn load(path: impl AsRef<Path>, options: &LoadOptions) -> Result<Self, LlmError> {
        let path = path.as_ref().to_path_buf();
        if !path.is_file() {
            return Err(LlmError::ModelFileMissing { path });
        }
        let load_failed = || LlmError::LoadFailed { path: path.clone() };
        let backend = backend().ok_or_else(load_failed)?;
        let params = LlamaModelParams::default().with_n_gpu_layers(ALL_LAYERS);
        let model =
            LlamaModel::load_from_file(backend, &path, &params).map_err(|_| load_failed())?;
        let template = model
            .chat_template(None)
            .map_err(|_| LlmError::NoChatTemplate)?
            .to_string()
            .map_err(|_| LlmError::NoChatTemplate)?;
        let special = {
            let vocab = model.vocab();
            SpecialTokens {
                bos: special_text(&vocab, vocab.bos()),
                eos: special_text(&vocab, vocab.eos()),
            }
        };
        Ok(NotesEngine {
            model,
            path,
            context_tokens: options.context_tokens,
            template,
            special,
        })
    }

    /// The model file.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The context size in tokens: prompt and reply together fit in it.
    pub fn context_tokens(&self) -> u32 {
        self.context_tokens
    }

    /// The context length the model was trained for, from its metadata.
    pub fn trained_context_tokens(&self) -> u32 {
        self.model.n_ctx_train()
    }

    /// The prompt text for `messages`, as the model's chat template renders
    /// it, ending with the assistant's turn opened.
    pub fn render_prompt(
        &self,
        messages: &[ChatMessage],
        enable_thinking: bool,
    ) -> Result<String, LlmError> {
        render_chat(&self.template, messages, &self.special, enable_thinking)
    }

    /// How many tokens the prompt for `messages` takes: the real count, from
    /// the model's own tokenizer.
    pub fn count_tokens(
        &self,
        messages: &[ChatMessage],
        enable_thinking: bool,
    ) -> Result<usize, LlmError> {
        let prompt = self.render_prompt(messages, enable_thinking)?;
        Ok(self.tokenize_prompt(&prompt).len())
    }

    /// Generates the assistant's reply to `messages`.
    ///
    /// Each new piece of text goes to `on_text` as soon as it is complete
    /// UTF-8; the pieces joined are [`Generation::text`]. Returns
    /// [`LlmError::Cancelled`] when `on_text` returns
    /// [`ControlFlow::Break`] or `cancel` is set: `cancel` is checked before
    /// each prompt batch of [`PROMPT_BATCH_TOKENS`] and before each new
    /// token, so a cancel takes effect within about a second.
    pub fn generate(
        &self,
        messages: &[ChatMessage],
        options: &GenerateOptions,
        on_text: &mut dyn FnMut(&str) -> ControlFlow<()>,
        cancel: &AtomicBool,
    ) -> Result<Generation, LlmError> {
        let cancelled = || cancel.load(Ordering::SeqCst);
        let prompt = self.render_prompt(messages, options.enable_thinking)?;
        let tokens = self.tokenize_prompt(&prompt);
        let context_tokens = self.context_tokens as usize;
        if tokens.is_empty() || tokens.len() >= context_tokens {
            return Err(LlmError::PromptTooLong {
                prompt_tokens: tokens.len(),
                context_tokens: self.context_tokens,
            });
        }
        if cancelled() {
            return Err(LlmError::Cancelled);
        }

        let backend = backend().ok_or_else(|| LlmError::LoadFailed {
            path: self.path.clone(),
        })?;
        let context_params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(self.context_tokens))
            .with_n_batch(PROMPT_BATCH_TOKENS as u32)
            .with_n_ubatch(PROMPT_BATCH_TOKENS as u32);
        let mut context = self
            .model
            .new_context(backend, context_params)
            .map_err(|_| LlmError::ContextFailed {
                context_tokens: self.context_tokens,
            })?;
        let decode_failed = |error: llama_cpp_2::DecodeError| LlmError::Decode {
            message: error.to_string(),
        };
        let batch_failed = |error: llama_cpp_2::llama_batch::BatchAddError| LlmError::Decode {
            message: error.to_string(),
        };

        // The prompt, a batch at a time. Only its last token needs logits.
        let mut batch = LlamaBatch::new(PROMPT_BATCH_TOKENS, 1);
        let last = tokens.len() - 1;
        for (index, chunk) in tokens.chunks(PROMPT_BATCH_TOKENS).enumerate() {
            if cancelled() {
                return Err(LlmError::Cancelled);
            }
            batch.clear();
            let start = index * PROMPT_BATCH_TOKENS;
            for (offset, token) in chunk.iter().enumerate() {
                let position = start + offset;
                batch
                    .add(*token, position as i32, &[0], position == last)
                    .map_err(batch_failed)?;
            }
            context.decode(&mut batch).map_err(decode_failed)?;
            // On Metal a decode only queues the work and returns. Without
            // waiting here the loop would queue the whole prompt at once and
            // the cancel check above would never see a cancel in time.
            context.synchronize();
        }

        // The reply, a token at a time.
        let vocab = self.model.vocab();
        let mut sampler = sampler(options.sampling);
        let mut stream = Utf8Stream::default();
        let mut text = String::new();
        let mut position = tokens.len();
        let mut new_tokens = 0;
        let mut emit = |piece: String, text: &mut String| -> Result<(), LlmError> {
            if piece.is_empty() {
                return Ok(());
            }
            text.push_str(&piece);
            match on_text(&piece) {
                ControlFlow::Continue(()) => Ok(()),
                ControlFlow::Break(()) => Err(LlmError::Cancelled),
            }
        };
        let stop = loop {
            if new_tokens >= options.max_new_tokens {
                break StopReason::MaxTokens;
            }
            if position >= context_tokens {
                break StopReason::ContextFull;
            }
            if cancelled() {
                return Err(LlmError::Cancelled);
            }
            let token = sampler.sample(&context, batch.n_tokens() - 1);
            if vocab.is_eog(token) {
                break StopReason::EndOfText;
            }
            let bytes = if in_vocab(&vocab, token) {
                vocab.token_to_piece(token, false, None)
            } else {
                Vec::new()
            };
            new_tokens += 1;
            emit(stream.push(&bytes), &mut text)?;

            batch.clear();
            batch
                .add(token, position as i32, &[0], true)
                .map_err(batch_failed)?;
            position += 1;
            if cancelled() {
                return Err(LlmError::Cancelled);
            }
            context.decode(&mut batch).map_err(decode_failed)?;
        };
        emit(stream.finish(), &mut text)?;
        Ok(Generation {
            text,
            prompt_tokens: tokens.len(),
            new_tokens,
            stop,
        })
    }

    /// The prompt's tokens. Special-token text in the prompt (the template's
    /// `<|im_start|>` and the like) becomes those tokens. A BOS token is added
    /// when the model wants one and the template did not already write it.
    fn tokenize_prompt(&self, prompt: &str) -> Vec<LlamaToken> {
        let vocab = self.model.vocab();
        let bos_written = !self.special.bos.is_empty() && prompt.starts_with(&self.special.bos);
        let add_bos = vocab.should_add_bos() && !bos_written;
        vocab.tokenize(prompt.as_bytes(), add_bos, true)
    }
}

fn sampler(sampling: Sampling) -> LlamaSampler {
    match sampling {
        Sampling::Greedy => LlamaSampler::greedy(),
        Sampling::Seeded { seed, temperature } => LlamaSampler::chain_simple([
            LlamaSampler::top_k(40),
            LlamaSampler::top_p(0.95, 1),
            LlamaSampler::temp(temperature),
            LlamaSampler::dist(seed),
        ]),
    }
}

fn in_vocab(vocab: &LlamaVocab<'_>, token: LlamaToken) -> bool {
    (0..vocab.n_tokens()).contains(&token.0)
}

/// The text of a special token, or an empty string when the model has none
/// (llama.cpp reports a missing token as -1).
fn special_text(vocab: &LlamaVocab<'_>, token: LlamaToken) -> String {
    if !in_vocab(vocab, token) {
        return String::new();
    }
    String::from_utf8_lossy(&vocab.token_to_piece(token, true, None)).into_owned()
}
