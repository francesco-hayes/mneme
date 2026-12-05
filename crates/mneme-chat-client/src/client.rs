//! Requests to the server: `GET /v1/models` and a streamed
//! `POST /v1/chat/completions`.

use std::fmt;
use std::io::{self, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;
use ureq::Body;
use ureq::http::{Response, Uri};

use crate::error::{ChatError, TimeoutPhase};
use crate::host::{HostKind, Scheme, ServerUrl, check_https, host_kind, parse_origin};
use crate::key::ApiKey;
use crate::sse::{EventReader, Item};

/// Redirects to the same host followed in a row before giving up.
pub const MAX_REDIRECTS: u32 = 3;

/// How much of an error reply is read for its message.
const ERROR_BODY_BYTES: u64 = 64 * 1024;
/// The largest model list or non-streamed reply read.
const JSON_BODY_BYTES: u64 = 16 * 1024 * 1024;
/// The most text a streamed reply may add up to. Notes are a few kilobytes;
/// this only stops a server that never ends its reply.
const REPLY_TEXT_BYTES: usize = 16 * 1024 * 1024;
/// Server messages in errors are cut to this many characters.
const MESSAGE_CHARS: usize = 300;

/// The timeouts of a request.
///
/// The app only uses [`Policy::PRODUCTION`]; tests shorten them.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Policy {
    /// Resolving the host, and separately connecting with the TLS handshake.
    pub(crate) connect_timeout: Duration,
    /// The longest the server may send nothing new: before the response
    /// headers, between reads, and between streamed events (a keep-alive
    /// comment is not new).
    pub(crate) idle_timeout: Duration,
}

impl Policy {
    pub(crate) const PRODUCTION: Policy = Policy {
        connect_timeout: Duration::from_secs(10),
        idle_timeout: Duration::from_secs(120),
    };
}

/// One request's connection, and the way to stop it from another thread.
///
/// Use a new token for each request: after [`CancelToken::cancel`] its
/// connections are closed and it opens no more.
#[derive(Clone)]
pub struct CancelToken {
    inner: Arc<CancelInner>,
}

struct CancelInner {
    cancelled: AtomicBool,
    /// The agent this request is made with, and no other.
    agent: ureq::Agent,
    policy: Policy,
}

impl CancelToken {
    pub fn new() -> Self {
        CancelToken::with_policy(Policy::PRODUCTION)
    }

    pub(crate) fn with_policy(policy: Policy) -> Self {
        CancelToken {
            inner: Arc::new(CancelInner {
                cancelled: AtomicBool::new(false),
                agent: build_agent(&policy),
                policy,
            }),
        }
    }

    /// Stops the request. Its connection is closed at once, so a read that
    /// is waiting on the server returns without waiting out a timeout, and
    /// the request returns [`ChatError::Cancelled`].
    pub fn cancel(&self) {
        if !self.inner.cancelled.swap(true, Ordering::SeqCst) {
            self.inner.agent.clone().shutdown();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.inner.cancelled.load(Ordering::SeqCst)
    }

    fn agent(&self) -> &ureq::Agent {
        &self.inner.agent
    }

    fn policy(&self) -> &Policy {
        &self.inner.policy
    }
}

impl Default for CancelToken {
    fn default() -> Self {
        CancelToken::new()
    }
}

impl fmt::Debug for CancelToken {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CancelToken")
            .field("cancelled", &self.is_cancelled())
            .finish_non_exhaustive()
    }
}

fn build_agent(policy: &Policy) -> ureq::Agent {
    let config = ureq::Agent::config_builder()
        // Plain HTTP is allowed to this Mac and the local network, so the
        // HTTPS rule is applied by `ServerUrl::parse` and `send` instead,
        // before anything is sent.
        .https_only(false)
        // Redirects are followed in `send`, one checked hop at a time.
        .max_redirects(0)
        // Statuses are handled in `send`.
        .http_status_as_error(false)
        // Connect directly; never through a proxy from the environment.
        .proxy(None)
        .timeout_resolve(Some(policy.connect_timeout))
        .timeout_connect(Some(policy.connect_timeout))
        .timeout_send_request(Some(policy.idle_timeout))
        .timeout_send_body(Some(policy.idle_timeout))
        .timeout_recv_response(Some(policy.idle_timeout))
        .timeout_per_read(Some(policy.idle_timeout))
        .build();
    ureq::Agent::new_with_config(config)
}

/// Who wrote a chat message.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    System,
    User,
    Assistant,
}

/// One message of a chat request.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Message {
    pub role: Role,
    pub content: String,
}

impl Message {
    pub fn new(role: Role, content: impl Into<String>) -> Self {
        Message {
            role,
            content: content.into(),
        }
    }
}

/// How a chat reply ended.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ChatOutcome {
    /// The server's `finish_reason`: `stop` when the model finished,
    /// `length` when it hit a token limit. `None` if the server sent none.
    pub finish_reason: Option<String>,
}

/// The ids of the models the server offers (`GET /v1/models`), in the
/// server's order. Settings' Test button.
///
/// `key`, if given, must be for `base_url`'s host.
pub fn list_models(base_url: &str, key: Option<&ApiKey>) -> Result<Vec<String>, ChatError> {
    list_models_with(&CancelToken::new(), base_url, key)
}

pub(crate) fn list_models_with(
    cancel: &CancelToken,
    base_url: &str,
    key: Option<&ApiKey>,
) -> Result<Vec<String>, ChatError> {
    let secret = key.map_or("", ApiKey::secret);
    list_models_inner(cancel, base_url, key).map_err(|e| e.redact(secret))
}

fn list_models_inner(
    cancel: &CancelToken,
    base_url: &str,
    key: Option<&ApiKey>,
) -> Result<Vec<String>, ChatError> {
    let url = ServerUrl::parse(base_url)?;
    let host = url.host();
    let response = send(cancel, &url, key, "models", None)?;
    let body = read_body(cancel, host, response, JSON_BODY_BYTES)?;
    let bad = |message: &str| ChatError::BadResponse {
        host: host.to_owned(),
        message: message.to_owned(),
    };
    let value: Value =
        serde_json::from_slice(&body).map_err(|_| bad("the model list is not JSON."))?;
    let models = value
        .get("data")
        .and_then(Value::as_array)
        .ok_or_else(|| bad("the model list has no `data` list."))?;
    Ok(models
        .iter()
        .filter_map(|model| model.get("id").and_then(Value::as_str))
        .map(str::to_owned)
        .collect())
}

#[derive(Serialize)]
struct ChatBody<'a> {
    model: &'a str,
    messages: &'a [Message],
    stream: bool,
}

/// Sends `messages` to `model` on the server (`POST /v1/chat/completions`
/// with `stream: true`) and passes the reply's text to `on_text` piece by
/// piece, in order, as it arrives.
///
/// Blocks until the reply ends, fails, or `cancel` is cancelled from another
/// thread. A server that ignores `stream` and sends the whole reply at once
/// also works: `on_text` is then called once. `key`, if given, must be for
/// `base_url`'s host.
pub fn chat_stream(
    base_url: &str,
    key: Option<&ApiKey>,
    model: &str,
    messages: &[Message],
    cancel: &CancelToken,
    on_text: &mut dyn FnMut(&str),
) -> Result<ChatOutcome, ChatError> {
    let secret = key.map_or("", ApiKey::secret);
    chat_inner(base_url, key, model, messages, cancel, on_text).map_err(|e| e.redact(secret))
}

fn chat_inner(
    base_url: &str,
    key: Option<&ApiKey>,
    model: &str,
    messages: &[Message],
    cancel: &CancelToken,
    on_text: &mut dyn FnMut(&str),
) -> Result<ChatOutcome, ChatError> {
    let url = ServerUrl::parse(base_url)?;
    let host = url.host();
    let body = serde_json::to_vec(&ChatBody {
        model,
        messages,
        stream: true,
    })
    .expect("a chat request serializes");
    let response = send(cancel, &url, key, "chat/completions", Some(body))?;
    let is_json = response
        .headers()
        .get("content-type")
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.trim_start().starts_with("application/json"));
    if is_json {
        whole_reply(cancel, host, response, on_text)
    } else {
        streamed_reply(cancel, host, response, on_text)
    }
}

/// Reads an event stream of chat completion chunks.
fn streamed_reply(
    cancel: &CancelToken,
    host: &str,
    response: Response<Body>,
    on_text: &mut dyn FnMut(&str),
) -> Result<ChatOutcome, ChatError> {
    let idle = cancel.policy().idle_timeout;
    let mut events = EventReader::new(BufReader::new(response.into_body().into_reader()));
    let mut last_new = Instant::now();
    let mut finish_reason = None;
    let mut text_bytes = 0usize;
    loop {
        if cancel.is_cancelled() {
            return Err(ChatError::Cancelled);
        }
        let item = events
            .next_item()
            .map_err(|error| read_error(cancel, host, last_new, &error))?;
        // Closing the connection to cancel can also look like the end of
        // the stream.
        if cancel.is_cancelled() {
            return Err(ChatError::Cancelled);
        }
        match item {
            None if finish_reason.is_some() => return Ok(ChatOutcome { finish_reason }),
            None => {
                return Err(ChatError::BadResponse {
                    host: host.to_owned(),
                    message: "the reply ended before it was finished.".to_owned(),
                });
            }
            Some(Item::Other) => {}
            Some(Item::Data(data)) => {
                last_new = Instant::now();
                let data = data.trim();
                if data == "[DONE]" {
                    return Ok(ChatOutcome { finish_reason });
                }
                let chunk: Value =
                    serde_json::from_str(data).map_err(|_| ChatError::BadResponse {
                        host: host.to_owned(),
                        message: "a piece of the streamed reply is not JSON.".to_owned(),
                    })?;
                if let Some(error) = chunk.get("error") {
                    return Err(ChatError::Server {
                        host: host.to_owned(),
                        message: shorten(&error_text(error)),
                    });
                }
                if let Some(choice) = chunk.get("choices").and_then(|c| c.get(0)) {
                    if let Some(text) = choice.pointer("/delta/content").and_then(Value::as_str)
                        && !text.is_empty()
                    {
                        text_bytes += text.len();
                        if text_bytes > REPLY_TEXT_BYTES {
                            return Err(ChatError::BadResponse {
                                host: host.to_owned(),
                                message: format!(
                                    "the reply is over {} MB, more than notes can be.",
                                    REPLY_TEXT_BYTES / (1024 * 1024)
                                ),
                            });
                        }
                        on_text(text);
                    }
                    if let Some(reason) = choice.get("finish_reason").and_then(Value::as_str) {
                        finish_reason = Some(reason.to_owned());
                    }
                }
            }
        }
        // Catches a server that keeps the stream alive with comments but
        // sends nothing else.
        if last_new.elapsed() >= idle {
            return Err(timeout(host, TimeoutPhase::NoText, idle));
        }
    }
}

/// Reads a reply sent as one JSON object instead of a stream.
fn whole_reply(
    cancel: &CancelToken,
    host: &str,
    response: Response<Body>,
    on_text: &mut dyn FnMut(&str),
) -> Result<ChatOutcome, ChatError> {
    let body = read_body(cancel, host, response, JSON_BODY_BYTES)?;
    let bad = |message: &str| ChatError::BadResponse {
        host: host.to_owned(),
        message: message.to_owned(),
    };
    let value: Value = serde_json::from_slice(&body).map_err(|_| bad("the reply is not JSON."))?;
    if let Some(error) = value.get("error") {
        return Err(ChatError::Server {
            host: host.to_owned(),
            message: shorten(&error_text(error)),
        });
    }
    let choice = value
        .get("choices")
        .and_then(|c| c.get(0))
        .ok_or_else(|| bad("the reply has no choices."))?;
    let text = choice
        .pointer("/message/content")
        .and_then(Value::as_str)
        .ok_or_else(|| bad("the reply has no text."))?;
    if !text.is_empty() {
        on_text(text);
    }
    Ok(ChatOutcome {
        finish_reason: choice
            .get("finish_reason")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}

/// Sends one request, following redirects to the same host, and returns
/// the first `2xx` response. `body` makes it a `POST` of JSON.
fn send(
    cancel: &CancelToken,
    url: &ServerUrl,
    key: Option<&ApiKey>,
    path: &str,
    body: Option<Vec<u8>>,
) -> Result<Response<Body>, ChatError> {
    let host = url.host();
    if let Some(key) = key
        && key.host() != host
    {
        return Err(ChatError::KeyForOtherHost {
            key_host: key.host().to_owned(),
            host: host.to_owned(),
        });
    }
    let bad_redirect = |reason: String| ChatError::BadRedirect {
        host: host.to_owned(),
        reason,
    };
    let authorization = key.map(|key| format!("Bearer {}", key.secret()));
    let mut target = url.endpoint(path);
    for hop in 0..=MAX_REDIRECTS {
        if cancel.is_cancelled() {
            return Err(ChatError::Cancelled);
        }
        // A server on this Mac must belong to this user (see `peer`). Checked
        // on every hop: a redirect may change the port.
        let (hop_origin, _) = parse_origin(&target)?;
        if host_kind(&hop_origin.host) == HostKind::Loopback {
            let port = hop_origin.port.unwrap_or(match hop_origin.scheme {
                Scheme::Http => 80,
                Scheme::Https => 443,
            });
            crate::peer::check_loopback_server(
                &hop_origin.host,
                port,
                cancel.policy().connect_timeout,
            )?;
        }
        let agent = cancel.agent();
        let result = match &body {
            None => {
                let mut request = agent.get(&target).header("accept", "application/json");
                if let Some(value) = &authorization {
                    request = request.header("authorization", value);
                }
                request.call()
            }
            Some(body) => {
                let mut request = agent
                    .post(&target)
                    .header("content-type", "application/json")
                    .header("accept", "text/event-stream, application/json");
                if let Some(value) = &authorization {
                    request = request.header("authorization", value);
                }
                request.send(&body[..])
            }
        };
        let response = result.map_err(|error| request_error(cancel, host, error))?;
        let status = response.status().as_u16();
        match status {
            200..=299 => return Ok(response),
            301 | 302 | 303 | 307 | 308 => {
                let location = response
                    .headers()
                    .get("location")
                    .and_then(|value| value.to_str().ok())
                    .ok_or_else(|| bad_redirect("it has no Location header".to_owned()))?;
                let next = resolve_location(&target, location)
                    .ok_or_else(|| bad_redirect("its Location is not a URL".to_owned()))?;
                let (origin, _) = parse_origin(&next)
                    .map_err(|_| bad_redirect("its Location is not a URL".to_owned()))?;
                if origin.host != host {
                    return Err(ChatError::RedirectToOtherHost {
                        host: host.to_owned(),
                        to_host: origin.host,
                    });
                }
                check_https(&origin)?;
                refuse_downgrade(hop_origin.scheme, origin.scheme, host)?;
                if body.is_some() && !matches!(status, 307 | 308) {
                    return Err(bad_redirect(format!(
                        "status {status} would resend the request without its content"
                    )));
                }
                if hop == MAX_REDIRECTS {
                    return Err(bad_redirect(format!(
                        "more than {MAX_REDIRECTS} redirects in a row"
                    )));
                }
                target = next;
            }
            _ => return Err(status_error(cancel, host, status, response)),
        }
    }
    unreachable!("the loop returns on its last hop")
}

/// The key and the meeting are sent again on the next hop of a redirect:
/// never let one take them from HTTPS to plain HTTP, even on the same host.
fn refuse_downgrade(from: Scheme, to: Scheme, host: &str) -> Result<(), ChatError> {
    if from == Scheme::Https && to == Scheme::Http {
        return Err(ChatError::RedirectToHttp {
            host: host.to_owned(),
        });
    }
    Ok(())
}

/// The absolute URL a `Location` header leads to from `current`, or `None`
/// if it is neither an absolute URL nor an absolute path.
fn resolve_location(current: &str, location: &str) -> Option<String> {
    let location = location.trim();
    let current: Uri = current.parse().ok()?;
    let scheme = current.scheme_str()?;
    let authority = current.authority()?;
    if location.starts_with("//") {
        Some(format!("{scheme}:{location}"))
    } else if location.starts_with('/') {
        Some(format!("{scheme}://{authority}{location}"))
    } else if location.contains("://") {
        Some(location.to_owned())
    } else {
        None
    }
}

fn status_error(
    cancel: &CancelToken,
    host: &str,
    status: u16,
    response: Response<Body>,
) -> ChatError {
    let message = match read_body(cancel, host, response, ERROR_BODY_BYTES) {
        Ok(body) => shorten(&server_message(&String::from_utf8_lossy(&body))),
        Err(ChatError::Cancelled) => return ChatError::Cancelled,
        Err(_) => String::new(),
    };
    ChatError::Status {
        host: host.to_owned(),
        status,
        message,
    }
}

/// The message in an error body: OpenAI's `{"error": {"message": …}}`, the
/// other shapes servers use, or the text itself. Empty for an HTML page.
fn server_message(body: &str) -> String {
    let body = body.trim();
    if let Ok(value) = serde_json::from_str::<Value>(body) {
        if let Some(error) = value.get("error") {
            return error_text(error);
        }
        for field in ["message", "detail"] {
            if let Some(text) = value.get(field).and_then(Value::as_str) {
                return text.to_owned();
            }
        }
        return String::new();
    }
    if body.starts_with('<') {
        return String::new();
    }
    body.to_owned()
}

/// The text of an `error` value: a string, or an object with `message`.
fn error_text(error: &Value) -> String {
    match error {
        Value::String(text) => text.clone(),
        other => other
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("no message")
            .to_owned(),
    }
}

/// One line, at most [`MESSAGE_CHARS`] characters.
fn shorten(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if text.chars().count() <= MESSAGE_CHARS {
        text
    } else {
        let mut cut: String = text.chars().take(MESSAGE_CHARS).collect();
        cut.push('…');
        cut
    }
}

fn read_body(
    cancel: &CancelToken,
    host: &str,
    response: Response<Body>,
    limit: u64,
) -> Result<Vec<u8>, ChatError> {
    let started = Instant::now();
    let mut body = Vec::new();
    response
        .into_body()
        .into_reader()
        .take(limit)
        .read_to_end(&mut body)
        .map_err(|error| read_error(cancel, host, started, &error))?;
    if cancel.is_cancelled() {
        return Err(ChatError::Cancelled);
    }
    Ok(body)
}

fn timeout(host: &str, phase: TimeoutPhase, after: Duration) -> ChatError {
    ChatError::Timeout {
        host: host.to_owned(),
        phase,
        seconds: after.as_secs_f64().ceil() as u64,
    }
}

fn request_error(cancel: &CancelToken, host: &str, error: ureq::Error) -> ChatError {
    // Closing the connection to cancel surfaces as a network error.
    if cancel.is_cancelled() {
        return ChatError::Cancelled;
    }
    let policy = cancel.policy();
    let unreachable = |message: String| ChatError::Unreachable {
        host: host.to_owned(),
        message,
    };
    match error {
        ureq::Error::Timeout(ureq::Timeout::Resolve | ureq::Timeout::Connect) => {
            timeout(host, TimeoutPhase::Connect, policy.connect_timeout)
        }
        ureq::Error::Timeout(_) => timeout(host, TimeoutPhase::NoText, policy.idle_timeout),
        ureq::Error::HostNotFound => unreachable("the host name was not found.".to_owned()),
        ureq::Error::ConnectionFailed => {
            unreachable("the connection was refused or failed.".to_owned())
        }
        ureq::Error::Io(error) => unreachable(format!("{error}.")),
        other => unreachable(format!("{other}.")),
    }
}

/// An error while reading a response body.
fn read_error(cancel: &CancelToken, host: &str, last_new: Instant, error: &io::Error) -> ChatError {
    if cancel.is_cancelled() {
        return ChatError::Cancelled;
    }
    let idle = cancel.policy().idle_timeout;
    let timed_out = error.kind() == io::ErrorKind::TimedOut
        || matches!(
            error
                .get_ref()
                .and_then(|e| e.downcast_ref::<ureq::Error>()),
            Some(ureq::Error::Timeout(_))
        )
        || last_new.elapsed() >= idle;
    if timed_out {
        return timeout(host, TimeoutPhase::NoText, idle);
    }
    if error.kind() == io::ErrorKind::InvalidData {
        return ChatError::BadResponse {
            host: host.to_owned(),
            message: format!("{error}."),
        };
    }
    ChatError::Unreachable {
        host: host.to_owned(),
        message: format!("the connection was lost: {error}."),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_redirect_from_https_to_http_is_refused() {
        assert_eq!(
            refuse_downgrade(Scheme::Https, Scheme::Http, "nas.local"),
            Err(ChatError::RedirectToHttp {
                host: "nas.local".to_owned()
            })
        );
        refuse_downgrade(Scheme::Https, Scheme::Https, "nas.local").unwrap();
        refuse_downgrade(Scheme::Http, Scheme::Http, "nas.local").unwrap();
        refuse_downgrade(Scheme::Http, Scheme::Https, "nas.local").unwrap();
    }

    #[test]
    fn server_messages() {
        assert_eq!(
            server_message(r#"{"error":{"message":"Incorrect API key","type":"x"}}"#),
            "Incorrect API key"
        );
        assert_eq!(
            server_message(r#"{"error":"model not loaded"}"#),
            "model not loaded"
        );
        assert_eq!(server_message(r#"{"detail":"Not Found"}"#), "Not Found");
        assert_eq!(server_message(r#"{"message":"busy"}"#), "busy");
        assert_eq!(server_message("  plain text\n"), "plain text");
        assert_eq!(server_message("<html><body>502</body></html>"), "");
        assert_eq!(server_message("{}"), "");
    }

    #[test]
    fn shortening() {
        assert_eq!(shorten("a\n  b\tc"), "a b c");
        let long = "é".repeat(MESSAGE_CHARS + 5);
        let short = shorten(&long);
        assert_eq!(short.chars().count(), MESSAGE_CHARS + 1);
        assert!(short.ends_with('…'));
    }

    #[test]
    fn locations() {
        let current = "http://127.0.0.1:1234/v1/models";
        assert_eq!(
            resolve_location(current, "/moved/v1/models").as_deref(),
            Some("http://127.0.0.1:1234/moved/v1/models")
        );
        assert_eq!(
            resolve_location(current, "//other:1/x").as_deref(),
            Some("http://other:1/x")
        );
        assert_eq!(
            resolve_location(current, "https://example.com/x").as_deref(),
            Some("https://example.com/x")
        );
        assert_eq!(resolve_location(current, "relative/path"), None);
    }
}
