//! Talks to a notes server the user names: LM Studio, Ollama, llama.cpp's
//! server, vLLM or a hosted service, over the OpenAI-style chat API (PRD 07,
//! "Server").
//!
//! This is one of the two places in Mneme allowed to open a network
//! connection; the other is the model downloader in `mneme-transcribe`
//! (PRD 00, local-only rules). It opens a connection only when one of
//! [`list_models`] or [`chat_stream`] is called, so an app with no server
//! saved never touches the network.
//!
//! The rules that keep notes from going anywhere unintended:
//!
//! - **HTTPS** is required except for this Mac (`localhost`, `127.0.0.0/8`,
//!   `::1`) and the local network (`10.*`, `172.16–31.*`, `192.168.*`,
//!   `*.local`). See [`ServerUrl::parse`].
//! - **Redirects** to another host are never followed. A redirect to the same
//!   host is followed (at most [`MAX_REDIRECTS`] hops); a chat request only
//!   through `307` or `308`, which keep the method and body.
//! - **Timeouts**: 10 s to connect, 120 s without anything new from the
//!   server.
//! - **The API key** is bound to the host it was saved for ([`ApiKey`]), sent
//!   only there, stored in the Keychain keyed by host ([`Keychain`]), and
//!   never shown by `Debug` or in an error ([`ChatError`]).
//! - **Approval**: [`needs_approval`] says whether the user must be asked
//!   before notes go to a host. Asking is the caller's job.
//!
//! Everything is blocking. Cancel a request from another thread with
//! [`CancelToken::cancel`], which closes its connection at once.

mod client;
mod error;
mod host;
mod key;
mod peer;
mod sse;

#[cfg(test)]
mod test_server;
#[cfg(test)]
mod tests;

pub use client::{
    CancelToken, ChatOutcome, MAX_REDIRECTS, Message, Role, chat_stream, list_models,
};
pub use error::{ChatError, TimeoutPhase};
pub use host::{HostKind, ServerUrl, describe_destination, host_kind, needs_approval};
#[cfg(target_os = "macos")]
pub use key::Keychain;
pub use key::{ApiKey, KEYCHAIN_SERVICE, KeyStore, delete_key, load_key, save_key};
