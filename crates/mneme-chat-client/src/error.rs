//! The error type of the notes server client.

use std::error::Error;
use std::fmt;

/// What a request was waiting for when it timed out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TimeoutPhase {
    /// Resolving the host and connecting, including the TLS handshake.
    Connect,
    /// The server sent nothing new for too long: no headers, no text.
    NoText,
}

/// Why a request to a notes server, or a Keychain operation, failed.
///
/// Messages are written to be shown to the user as they are. They name the
/// host, never the full URL, and never contain the API key: everything the
/// server sent is passed through the key's redaction before it lands here.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChatError {
    /// The base URL is not an `http`/`https` URL Mneme accepts.
    InvalidUrl { reason: String },
    /// Plain HTTP to a host off this Mac and off the local network. Nothing
    /// was sent.
    InsecureUrl { host: String },
    /// The server redirected to another host. Nothing was sent there.
    RedirectToOtherHost { host: String, to_host: String },
    /// A redirect that is not followed for another reason: no `Location`,
    /// too many hops, or a chat request redirected with a status that would
    /// turn it into a `GET`.
    BadRedirect { host: String, reason: String },
    /// The server answered with an error status.
    Status {
        host: String,
        status: u16,
        /// The server's own message, shortened, without the key. May be
        /// empty.
        message: String,
    },
    /// The server reported an error inside a streamed reply.
    Server { host: String, message: String },
    /// The connection could not be made or was lost.
    Unreachable { host: String, message: String },
    /// The server was too slow.
    Timeout {
        host: String,
        phase: TimeoutPhase,
        seconds: u64,
    },
    /// The server's reply is not what the API promises.
    BadResponse { host: String, message: String },
    /// An API key saved for one host was about to be sent to another.
    /// Nothing was sent.
    KeyForOtherHost { key_host: String, host: String },
    /// An API key that cannot be sent in a header: it has spaces or
    /// characters outside printable ASCII. The key itself is not repeated.
    InvalidKey,
    /// [`crate::CancelToken::cancel`] was called.
    Cancelled,
    /// Reading, writing or deleting the key in the Keychain failed.
    Keychain { message: String },
    /// A server on this Mac answered, but not from a program of the current
    /// user: another account may be using the port. Nothing was sent.
    NotYourServer { host: String },
    /// A server redirected from HTTPS to plain HTTP. Nothing was sent there.
    RedirectToHttp { host: String },
}

impl ChatError {
    /// Replaces every occurrence of `secret` in the error's text.
    pub(crate) fn redact(self, secret: &str) -> ChatError {
        if secret.is_empty() {
            return self;
        }
        let r = |text: String| crate::key::redact(&text, secret);
        match self {
            ChatError::InvalidUrl { reason } => ChatError::InvalidUrl { reason: r(reason) },
            ChatError::InsecureUrl { host } => ChatError::InsecureUrl { host: r(host) },
            ChatError::RedirectToOtherHost { host, to_host } => ChatError::RedirectToOtherHost {
                host: r(host),
                to_host: r(to_host),
            },
            ChatError::BadRedirect { host, reason } => ChatError::BadRedirect {
                host: r(host),
                reason: r(reason),
            },
            ChatError::Status {
                host,
                status,
                message,
            } => ChatError::Status {
                host: r(host),
                status,
                message: r(message),
            },
            ChatError::Server { host, message } => ChatError::Server {
                host: r(host),
                message: r(message),
            },
            ChatError::Unreachable { host, message } => ChatError::Unreachable {
                host: r(host),
                message: r(message),
            },
            ChatError::Timeout {
                host,
                phase,
                seconds,
            } => ChatError::Timeout {
                host: r(host),
                phase,
                seconds,
            },
            ChatError::BadResponse { host, message } => ChatError::BadResponse {
                host: r(host),
                message: r(message),
            },
            ChatError::KeyForOtherHost { key_host, host } => ChatError::KeyForOtherHost {
                key_host: r(key_host),
                host: r(host),
            },
            ChatError::InvalidKey => ChatError::InvalidKey,
            ChatError::Cancelled => ChatError::Cancelled,
            ChatError::Keychain { message } => ChatError::Keychain {
                message: r(message),
            },
            ChatError::NotYourServer { host } => ChatError::NotYourServer { host: r(host) },
            ChatError::RedirectToHttp { host } => ChatError::RedirectToHttp { host: r(host) },
        }
    }
}

impl fmt::Display for ChatError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ChatError::InvalidUrl { reason } => write!(f, "The server URL is not valid: {reason}."),
            ChatError::InsecureUrl { host } => write!(
                f,
                "{host} must be reached over HTTPS. Plain HTTP is allowed only for this Mac \
                 and the local network."
            ),
            ChatError::RedirectToOtherHost { host, to_host } => write!(
                f,
                "{host} redirected to {to_host}. Mneme does not follow redirects to another \
                 host; enter that server's URL instead."
            ),
            ChatError::BadRedirect { host, reason } => {
                write!(f, "{host} sent a redirect Mneme does not follow: {reason}.")
            }
            ChatError::Status {
                host,
                status,
                message,
            } => {
                if message.is_empty() {
                    write!(f, "{host} answered with status {status}.")
                } else {
                    write!(f, "{host} answered with status {status}: {message}")
                }
            }
            ChatError::Server { host, message } => write!(f, "{host} reported an error: {message}"),
            ChatError::Unreachable { host, message } => {
                write!(f, "Could not reach {host}: {message}")
            }
            ChatError::Timeout {
                host,
                phase: TimeoutPhase::Connect,
                seconds,
            } => write!(
                f,
                "{host} did not accept a connection within {seconds} seconds."
            ),
            ChatError::Timeout {
                host,
                phase: TimeoutPhase::NoText,
                seconds,
            } => write!(f, "{host} sent nothing new for {seconds} seconds."),
            ChatError::BadResponse { host, message } => {
                write!(f, "{host} sent a reply Mneme could not read: {message}")
            }
            ChatError::KeyForOtherHost { key_host, host } => write!(
                f,
                "The API key saved for {key_host} is not sent to {host}. Nothing was sent."
            ),
            ChatError::InvalidKey => write!(
                f,
                "The API key has spaces or characters a key cannot have. Paste it again."
            ),
            ChatError::Cancelled => write!(f, "Cancelled."),
            ChatError::Keychain { message } => write!(f, "Could not use the Keychain: {message}"),
            ChatError::NotYourServer { host } => write!(
                f,
                "The server on {host} is not running under your account on this Mac, so \
                 nothing was sent. Another account may be using that port. Start your own \
                 server and try again."
            ),
            ChatError::RedirectToHttp { host } => write!(
                f,
                "{host} redirected from HTTPS to plain HTTP. Mneme does not follow that \
                 redirect; nothing was sent over plain HTTP."
            ),
        }
    }
}

impl Error for ChatError {}
