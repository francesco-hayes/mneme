//! The server adapter against a fake notes server on 127.0.0.1: the real
//! `mneme-chat-client` request, streamed into `NotesModel::generate`.
//!
//! A test file, so outside `src-tauri/src`: the app's own sources name no
//! socket type (`scripts/audit-local-only.sh`, check 5).

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use mneme_enhance::{ChatMessage, ModelError};
use mneme_lib::app::{ServerModel, ServerPlan};

/// Serves one request: sends `head` and `chunks` as an event stream, then
/// holds the connection open until the client closes it when `hold` is
/// set. Sends back the request body and, when holding, the moment the
/// client went away.
fn serve(chunks: Vec<String>, hold: bool) -> (String, mpsc::Receiver<String>, mpsc::Receiver<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base_url = format!(
        "http://127.0.0.1:{}/v1",
        listener.local_addr().unwrap().port()
    );
    let (body_tx, body_rx) = mpsc::channel();
    let (closed_tx, closed_rx) = mpsc::channel();
    thread::spawn(move || {
        // Before the request, the client opens a test connection to check
        // that this server runs under the same account, and closes it
        // without sending anything (mneme-chat-client's `peer`). Skip it.
        let (stream, mut reader, mut line) = loop {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            if reader.read_line(&mut line).unwrap_or(0) > 0 {
                break (stream, reader, line);
            }
        };
        let mut length = 0;
        loop {
            if line == "\r\n" {
                break;
            }
            if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().unwrap();
            }
            line.clear();
            reader.read_line(&mut line).unwrap();
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).unwrap();
        body_tx.send(String::from_utf8(body).unwrap()).unwrap();

        let mut stream = stream;
        stream
            .write_all(
                b"HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\
                  transfer-encoding: chunked\r\n\r\n",
            )
            .unwrap();
        for chunk in chunks {
            let event = format!("data: {chunk}\n\n");
            write!(stream, "{:x}\r\n{event}\r\n", event.len()).unwrap();
            stream.flush().unwrap();
        }
        if hold {
            // Read until the client closes the connection.
            let mut rest = Vec::new();
            let _ = reader.read_to_end(&mut rest);
            let _ = closed_tx.send(());
        } else {
            stream.write_all(b"0\r\n\r\n").unwrap();
        }
    });
    (base_url, body_rx, closed_rx)
}

fn piece(text: &str) -> String {
    serde_json::json!({ "choices": [{ "delta": { "content": text }, "finish_reason": null }] })
        .to_string()
}

fn finish(reason: &str) -> String {
    serde_json::json!({ "choices": [{ "delta": {}, "finish_reason": reason }] }).to_string()
}

fn plan(base_url: String) -> ServerPlan {
    ServerPlan {
        base_url,
        model: "local-model".to_owned(),
        context_tokens: 8_000,
        key: None,
    }
}

#[test]
fn a_pass_streams_the_reply_in_order() {
    let chunks = vec![
        piece("# Title"),
        piece("\n\n- one"),
        finish("stop"),
        "[DONE]".to_owned(),
    ];
    let (base_url, body, _) = serve(chunks, false);
    let mut opened = ServerModel::open(plan(base_url));
    let mut pieces = Vec::new();
    let text = opened
        .model
        .generate(
            &[ChatMessage::system("sys"), ChatMessage::user("notes")],
            100,
            &mut |p| pieces.push(p.to_owned()),
            &AtomicBool::new(false),
        )
        .unwrap();
    assert_eq!(text, "# Title\n\n- one");
    assert_eq!(pieces, ["# Title", "\n\n- one"]);

    let body: serde_json::Value = serde_json::from_str(&body.recv().unwrap()).unwrap();
    assert_eq!(body["model"], "local-model");
    assert_eq!(body["stream"], true);
    assert_eq!(body["messages"][0]["role"], "system");
    assert_eq!(body["messages"][1]["content"], "notes");
}

#[test]
fn a_reply_cut_at_the_length_limit_fails() {
    let chunks = vec![piece("# Ti"), finish("length"), "[DONE]".to_owned()];
    let (base_url, _body, _) = serve(chunks, false);
    let mut opened = ServerModel::open(plan(base_url));
    let error = opened
        .model
        .generate(
            &[ChatMessage::user("notes")],
            100,
            &mut |_| {},
            &AtomicBool::new(false),
        )
        .unwrap_err();
    let ModelError::Failed(message) = error else {
        panic!("{error:?}");
    };
    assert!(message.contains("length limit"), "{message}");
}

/// The interrupt a cancel calls closes the request at once.
#[test]
fn interrupt_closes_the_request() {
    let (base_url, _body, closed) = serve(vec![piece("# Title")], true);
    let opened = ServerModel::open(plan(base_url));
    let mut model = opened.model;
    let interrupt = opened.interrupt.unwrap();
    let cancel = std::sync::Arc::new(AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&cancel);
    let (first_tx, first_rx) = mpsc::channel();
    let run = thread::spawn(move || {
        model.generate(
            &[ChatMessage::user("notes")],
            100,
            &mut |p| {
                let _ = first_tx.send(p.to_owned());
            },
            &flag,
        )
    });
    assert_eq!(first_rx.recv().unwrap(), "# Title");
    let asked = Instant::now();
    cancel.store(true, std::sync::atomic::Ordering::SeqCst);
    interrupt();
    assert_eq!(run.join().unwrap(), Err(ModelError::Cancelled));
    closed.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(asked.elapsed() < Duration::from_secs(2));
}
