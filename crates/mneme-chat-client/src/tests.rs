//! Requests against the local test server.

use std::net::TcpListener;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::client::{CancelToken, Policy, list_models_with};
use crate::test_server::{Reply, TestServer};
use crate::{ApiKey, ChatError, ChatOutcome, Message, Role, ServerUrl, TimeoutPhase, chat_stream};

const SECRET: &str = "sk-test-SECRET-0123456789";

/// Production rules with timeouts short enough for tests.
fn token() -> CancelToken {
    CancelToken::with_policy(Policy {
        connect_timeout: Duration::from_secs(2),
        idle_timeout: Duration::from_secs(5),
    })
}

fn impatient_token() -> CancelToken {
    CancelToken::with_policy(Policy {
        connect_timeout: Duration::from_secs(2),
        idle_timeout: Duration::from_millis(300),
    })
}

fn key_for(base_url: &str) -> ApiKey {
    ApiKey::new(&ServerUrl::parse(base_url).unwrap(), SECRET).unwrap()
}

fn chunk(text: &str) -> String {
    format!(
        "data: {}\n\n",
        json!({"choices": [{"index": 0, "delta": {"content": text}}]})
    )
}

fn finish(reason: &str) -> String {
    format!(
        "data: {}\n\n",
        json!({"choices": [{"index": 0, "delta": {}, "finish_reason": reason}]})
    )
}

fn messages() -> Vec<Message> {
    vec![
        Message::new(Role::System, "Write meeting notes."),
        Message::new(Role::User, "Transcript: hello"),
    ]
}

/// Runs `chat_stream` and returns the pieces of text and the result.
fn chat(
    base: &str,
    key: Option<&ApiKey>,
    cancel: &CancelToken,
) -> (Vec<String>, Result<ChatOutcome, ChatError>) {
    let mut pieces = Vec::new();
    let result = chat_stream(base, key, "qwen", &messages(), cancel, &mut |text| {
        pieces.push(text.to_owned())
    });
    (pieces, result)
}

/// Asserts that neither the error's message nor its `Debug` has the key.
fn assert_no_key(error: &ChatError) {
    assert!(!error.to_string().contains(SECRET), "{error}");
    assert!(!format!("{error:?}").contains(SECRET), "{error:?}");
}

#[test]
fn lists_models_and_sends_the_key_only_as_a_bearer_header() {
    let server = TestServer::start();
    server.route(
        "/v1/models",
        Reply::Json(
            200,
            json!({"object": "list", "data": [{"id": "qwen3.5-4b"}, {"id": "llama-3"}, {"object": "no id"}]})
                .to_string(),
        ),
    );
    let base = server.base_url();
    assert_eq!(
        list_models_with(&token(), &format!("{base}/v1/"), None).unwrap(),
        vec!["qwen3.5-4b", "llama-3"]
    );
    let key = key_for(&base);
    list_models_with(&token(), &base, Some(&key)).unwrap();

    let requests = server.requests();
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[0].method, "GET");
    assert_eq!(requests[0].path, "/v1/models");
    assert_eq!(requests[0].header("authorization"), None);
    assert_eq!(
        requests[1].header("authorization"),
        Some(format!("Bearer {SECRET}").as_str())
    );
    assert_eq!(requests[1].path, "/v1/models");
}

#[test]
fn a_model_list_that_is_not_one_is_an_error() {
    let server = TestServer::start();
    server.route(
        "/v1/models",
        Reply::Json(200, "{\"models\": []}".to_owned()),
    );
    let error = list_models_with(&token(), &server.base_url(), None).unwrap_err();
    assert!(matches!(error, ChatError::BadResponse { .. }), "{error:?}");
}

#[test]
fn a_key_for_another_host_is_never_sent() {
    let server = TestServer::start();
    server.route("/v1/models", Reply::Json(200, "{\"data\":[]}".to_owned()));
    // Same machine, other name: still another host.
    let key = key_for(&format!("http://localhost:{}", server.port()));
    let error = list_models_with(&token(), &server.base_url(), Some(&key)).unwrap_err();
    assert_eq!(
        error,
        ChatError::KeyForOtherHost {
            key_host: "localhost".to_owned(),
            host: "127.0.0.1".to_owned()
        }
    );
    let (_, result) = chat(&server.base_url(), Some(&key), &token());
    assert!(matches!(result, Err(ChatError::KeyForOtherHost { .. })));
    assert!(server.requests().is_empty());
}

#[test]
fn streamed_text_arrives_in_pieces_and_in_order() {
    let server = TestServer::start();
    let role = format!(
        "data: {}\n\n",
        json!({"choices": [{"index": 0, "delta": {"role": "assistant", "content": ""}}]})
    );
    server.route(
        "/v1/chat/completions",
        Reply::Stream {
            chunks: vec![
                ": keep-alive\n\n".to_owned(),
                role,
                chunk("# Stand"),
                chunk("up\n\n- "),
                chunk("Ship it"),
                chunk(" ✓"),
                finish("stop"),
                "data: [DONE]\n\n".to_owned(),
            ],
            delay: Duration::from_millis(40),
        },
    );
    let base = server.base_url();
    let key = key_for(&base);
    let started = Instant::now();
    let mut pieces = Vec::new();
    let result = chat_stream(
        &base,
        Some(&key),
        "qwen",
        &messages(),
        &token(),
        &mut |text| pieces.push((text.to_owned(), started.elapsed())),
    );
    assert_eq!(
        result.unwrap(),
        ChatOutcome {
            finish_reason: Some("stop".to_owned())
        }
    );
    let texts: Vec<&str> = pieces.iter().map(|(t, _)| t.as_str()).collect();
    assert_eq!(texts, ["# Stand", "up\n\n- ", "Ship it", " ✓"]);
    // Each piece was handed over as it arrived, not after the whole reply.
    let spread = pieces[3].1 - pieces[0].1;
    assert!(spread >= Duration::from_millis(100), "{spread:?}");

    let request = &server.requests()[0];
    assert_eq!(request.method, "POST");
    assert_eq!(request.header("content-type"), Some("application/json"));
    let body: Value = serde_json::from_slice(&request.body).unwrap();
    assert_eq!(
        body,
        json!({
            "model": "qwen",
            "stream": true,
            "messages": [
                {"role": "system", "content": "Write meeting notes."},
                {"role": "user", "content": "Transcript: hello"}
            ]
        })
    );
}

#[test]
fn a_reply_sent_whole_is_passed_on_once() {
    let server = TestServer::start();
    server.route(
        "/v1/chat/completions",
        Reply::Json(
            200,
            json!({"choices": [{"message": {"role": "assistant", "content": "All of it"}, "finish_reason": "length"}]})
                .to_string(),
        ),
    );
    let (pieces, result) = chat(&server.base_url(), None, &token());
    assert_eq!(pieces, ["All of it"]);
    assert_eq!(result.unwrap().finish_reason.as_deref(), Some("length"));
}

#[test]
fn a_stream_that_stops_early_or_reports_an_error_fails() {
    let server = TestServer::start();
    server.route(
        "/early/v1/chat/completions",
        Reply::Stream {
            chunks: vec![chunk("half")],
            delay: Duration::ZERO,
        },
    );
    server.route(
        "/error/v1/chat/completions",
        Reply::Stream {
            chunks: vec![
                chunk("x"),
                format!(
                    "data: {}\n\n",
                    json!({"error": {"message": format!("context overflow for key {SECRET}")}})
                ),
            ],
            delay: Duration::ZERO,
        },
    );
    let base = server.base_url();
    let (pieces, result) = chat(&format!("{base}/early"), None, &token());
    assert_eq!(pieces, ["half"]);
    assert!(
        matches!(result, Err(ChatError::BadResponse { .. })),
        "{result:?}"
    );

    let key = key_for(&base);
    let (_, result) = chat(&format!("{base}/error"), Some(&key), &token());
    let error = result.unwrap_err();
    assert_no_key(&error);
    assert_eq!(
        error,
        ChatError::Server {
            host: "127.0.0.1".to_owned(),
            message: "context overflow for key [key removed]".to_owned()
        }
    );
}

#[test]
fn cancel_closes_the_request() {
    let server = TestServer::start();
    server.route(
        "/v1/chat/completions",
        Reply::StreamThenHold(vec![chunk("Hel")]),
    );
    let base = server.base_url();
    let cancel = token();
    let (sent, received) = mpsc::channel();
    let worker = {
        let cancel = cancel.clone();
        thread::spawn(move || {
            chat_stream(&base, None, "qwen", &messages(), &cancel, &mut |text| {
                let _ = sent.send(text.to_owned());
            })
        })
    };
    assert_eq!(
        received.recv_timeout(Duration::from_secs(5)).unwrap(),
        "Hel"
    );
    let cancelled_at = Instant::now();
    cancel.cancel();
    let result = worker.join().unwrap();
    // Well under the 5 s idle timeout: the connection was closed, not
    // waited out.
    assert!(cancelled_at.elapsed() < Duration::from_secs(2));
    assert_eq!(result, Err(ChatError::Cancelled));
    let deadline = Instant::now() + Duration::from_secs(2);
    while server.closed_by_client() == 0 && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(10));
    }
    assert_eq!(server.closed_by_client(), 1);
    // A cancelled token sends nothing more.
    let (_, again) = chat(&server.base_url(), None, &cancel);
    assert_eq!(again, Err(ChatError::Cancelled));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn error_statuses_name_host_and_status_without_the_key() {
    let server = TestServer::start();
    server.route(
        "/v1/models",
        Reply::Json(
            401,
            json!({"error": {"message": format!("Incorrect API key provided: {SECRET}."), "type": "invalid_request_error"}})
                .to_string(),
        ),
    );
    server.route(
        "/v1/chat/completions",
        Reply::Text(500, format!("model crashed\n(auth was Bearer {SECRET})")),
    );
    let base = server.base_url();
    let key = key_for(&base);

    let error = list_models_with(&token(), &base, Some(&key)).unwrap_err();
    assert_no_key(&error);
    assert_eq!(
        error,
        ChatError::Status {
            host: "127.0.0.1".to_owned(),
            status: 401,
            message: "Incorrect API key provided: [key removed].".to_owned()
        }
    );
    assert_eq!(
        error.to_string(),
        "127.0.0.1 answered with status 401: Incorrect API key provided: [key removed]."
    );

    let (pieces, result) = chat(&base, Some(&key), &token());
    assert!(pieces.is_empty());
    let error = result.unwrap_err();
    assert_no_key(&error);
    assert_eq!(
        error,
        ChatError::Status {
            host: "127.0.0.1".to_owned(),
            status: 500,
            message: "model crashed (auth was Bearer [key removed])".to_owned()
        }
    );
    // The full URL (port, path) is not in the message, only the host.
    assert!(!error.to_string().contains("/v1/"));
}

#[test]
fn a_redirect_to_another_host_is_refused() {
    let other = TestServer::start();
    other.route("/v1/models", Reply::Json(200, "{\"data\":[]}".to_owned()));
    let server = TestServer::start();
    let elsewhere = format!("http://localhost:{}/v1/models", other.port());
    server.route("/v1/models", Reply::Redirect(302, elsewhere.clone()));
    server.route(
        "/v1/chat/completions",
        Reply::Redirect(
            307,
            format!("http://localhost:{}/v1/chat/completions", other.port()),
        ),
    );
    let base = server.base_url();
    let key = key_for(&base);

    let error = list_models_with(&token(), &base, Some(&key)).unwrap_err();
    let refused = ChatError::RedirectToOtherHost {
        host: "127.0.0.1".to_owned(),
        to_host: "localhost".to_owned(),
    };
    assert_eq!(error, refused);
    let (_, result) = chat(&base, Some(&key), &token());
    assert_eq!(result, Err(refused));
    assert!(other.requests().is_empty(), "the other host was contacted");
    assert_eq!(server.requests().len(), 2);
}

#[test]
fn redirects_on_the_same_host_follow_the_rules() {
    let server = TestServer::start();
    let base = server.base_url();
    server.route(
        "/v1/models",
        Reply::Redirect(301, "/moved/v1/models".to_owned()),
    );
    server.route(
        "/moved/v1/models",
        Reply::Json(200, json!({"data": [{"id": "m"}]}).to_string()),
    );
    // A chat request may follow 307/308, which keep the method and body...
    server.route(
        "/v1/chat/completions",
        Reply::Redirect(308, format!("{base}/moved/v1/chat/completions")),
    );
    server.route(
        "/moved/v1/chat/completions",
        Reply::Stream {
            chunks: vec![chunk("ok"), "data: [DONE]\n\n".to_owned()],
            delay: Duration::ZERO,
        },
    );
    // ...but not 302, which would turn it into a GET without the prompt.
    server.route(
        "/b/v1/chat/completions",
        Reply::Redirect(302, "/moved/v1/chat/completions".to_owned()),
    );
    // A loop ends.
    server.route(
        "/loop/v1/models",
        Reply::Redirect(302, "/loop/v1/models".to_owned()),
    );
    let key = key_for(&base);

    assert_eq!(
        list_models_with(&token(), &base, Some(&key)).unwrap(),
        ["m"]
    );
    let (pieces, result) = chat(&base, Some(&key), &token());
    assert_eq!(pieces, ["ok"]);
    result.unwrap();
    let (_, result) = chat(&format!("{base}/b"), Some(&key), &token());
    assert!(
        matches!(result, Err(ChatError::BadRedirect { .. })),
        "{result:?}"
    );
    let error = list_models_with(&token(), &format!("{base}/loop"), None).unwrap_err();
    assert!(matches!(error, ChatError::BadRedirect { .. }), "{error:?}");

    let requests = server.requests();
    // The key went along on the same host, and the body was sent again.
    let moved_chat = requests
        .iter()
        .find(|r| r.path == "/moved/v1/chat/completions")
        .unwrap();
    assert_eq!(moved_chat.method, "POST");
    assert!(!moved_chat.body.is_empty());
    assert!(moved_chat.header("authorization").is_some());
    let loops = requests
        .iter()
        .filter(|r| r.path == "/loop/v1/models")
        .count();
    assert_eq!(loops, 1 + crate::MAX_REDIRECTS as usize);
}

#[test]
fn a_stalled_stream_times_out() {
    let server = TestServer::start();
    server.route(
        "/v1/chat/completions",
        Reply::StreamThenHold(vec![chunk("Hel")]),
    );
    let started = Instant::now();
    let (pieces, result) = chat(&server.base_url(), None, &impatient_token());
    assert_eq!(pieces, ["Hel"]);
    assert_eq!(
        result,
        Err(ChatError::Timeout {
            host: "127.0.0.1".to_owned(),
            phase: TimeoutPhase::NoText,
            seconds: 1
        })
    );
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn keep_alive_comments_alone_do_not_hold_off_the_timeout() {
    let server = TestServer::start();
    let mut chunks = vec![chunk("Hel")];
    chunks.extend(std::iter::repeat_n(": ping\n\n".to_owned(), 60));
    server.route(
        "/v1/chat/completions",
        Reply::Stream {
            chunks,
            delay: Duration::from_millis(50),
        },
    );
    let started = Instant::now();
    let (_, result) = chat(&server.base_url(), None, &impatient_token());
    assert!(
        matches!(
            result,
            Err(ChatError::Timeout {
                phase: TimeoutPhase::NoText,
                ..
            })
        ),
        "{result:?}"
    );
    // Well before the 3 s of comments ran out.
    assert!(started.elapsed() < Duration::from_secs(2));
}

#[test]
fn a_server_that_is_not_there_is_unreachable() {
    let port = {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.local_addr().unwrap().port()
    };
    let error = list_models_with(&token(), &format!("http://127.0.0.1:{port}"), None).unwrap_err();
    assert!(
        matches!(&error, ChatError::Unreachable { host, .. } if host == "127.0.0.1"),
        "{error:?}"
    );
}

#[test]
fn refused_urls_open_no_connection() {
    // Plain HTTP to a public host fails before any connection is made; the
    // host does not exist, so a connection attempt would show as
    // Unreachable instead.
    let error = list_models_with(&token(), "http://notes.example.invalid", None).unwrap_err();
    assert_eq!(
        error,
        ChatError::InsecureUrl {
            host: "notes.example.invalid".to_owned()
        }
    );
    let (_, result) = chat("ftp://localhost", None, &token());
    assert!(matches!(result, Err(ChatError::InvalidUrl { .. })));
}

#[test]
fn a_key_cut_in_two_by_a_shortened_message_is_still_removed() {
    let server = TestServer::start();
    // The echoed key straddles the cut at 300 characters.
    server.route(
        "/v1/models",
        Reply::Text(401, format!("{}{SECRET}", "a".repeat(290))),
    );
    let base = server.base_url();
    let key = key_for(&base);

    let error = list_models_with(&token(), &base, Some(&key)).unwrap_err();
    let ChatError::Status { message, .. } = &error else {
        panic!("{error:?}");
    };
    assert!(!message.contains(&SECRET[..10]), "{message}");
    assert!(message.ends_with("[key removed]…"), "{message}");
}

#[test]
fn a_reply_that_never_ends_is_cut_off() {
    let server = TestServer::start();
    let piece = "x".repeat(512 * 1024);
    server.route(
        "/v1/chat/completions",
        Reply::Stream {
            chunks: vec![chunk(&piece); 40],
            delay: Duration::ZERO,
        },
    );
    let base = server.base_url();

    let (pieces, result) = chat(&base, None, &token());
    assert!(
        matches!(&result, Err(ChatError::BadResponse { message, .. }) if message.contains("over 16 MB")),
        "{result:?}"
    );
    assert!(pieces.len() <= 32, "{}", pieces.len());
}
