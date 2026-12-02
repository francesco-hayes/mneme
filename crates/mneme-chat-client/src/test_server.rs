//! A small HTTP/1.1 server on localhost for this crate's tests, so they need
//! no network and no real notes server. Built like the downloader's test
//! server in `mneme-transcribe`: it answers each path with the [`Reply`] set
//! for it, records every request, and closes the connection after every
//! response.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// What the server sends for one path.
#[derive(Clone)]
pub(crate) enum Reply {
    /// This status with a JSON body.
    Json(u16, String),
    /// This status with a plain text body.
    Text(u16, String),
    /// This redirect status to this `Location`.
    Redirect(u16, String),
    /// `200` as an event stream: each chunk written and flushed, `delay`
    /// apart, then the connection closes.
    Stream {
        chunks: Vec<String>,
        delay: Duration,
    },
    /// `200` as an event stream: the chunks, then nothing, with the
    /// connection held open until the client closes it or the server stops.
    StreamThenHold(Vec<String>),
}

/// One request as received.
#[derive(Debug, Clone)]
pub(crate) struct Request {
    pub(crate) method: String,
    pub(crate) path: String,
    /// Names lowercased.
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: Vec<u8>,
}

impl Request {
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, v)| v.as_str())
    }
}

pub(crate) struct TestServer {
    addr: SocketAddr,
    shared: Arc<Shared>,
    accept_thread: Option<JoinHandle<()>>,
}

struct Shared {
    routes: Mutex<HashMap<String, Reply>>,
    requests: Mutex<Vec<Request>>,
    /// Held streams the client closed.
    closed_by_client: AtomicUsize,
    stopping: AtomicBool,
}

impl TestServer {
    pub(crate) fn start() -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).expect("a free localhost port");
        let addr = listener.local_addr().expect("the listener's address");
        let shared = Arc::new(Shared {
            routes: Mutex::new(HashMap::new()),
            requests: Mutex::new(Vec::new()),
            closed_by_client: AtomicUsize::new(0),
            stopping: AtomicBool::new(false),
        });
        let accept_shared = Arc::clone(&shared);
        let accept_thread = thread::spawn(move || {
            for stream in listener.incoming() {
                if accept_shared.stopping.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(stream) = stream else { continue };
                let shared = Arc::clone(&accept_shared);
                thread::spawn(move || serve(stream, &shared));
            }
        });
        TestServer {
            addr,
            shared,
            accept_thread: Some(accept_thread),
        }
    }

    /// Sets what `path` answers. `path` starts with `/`.
    pub(crate) fn route(&self, path: &str, reply: Reply) {
        self.shared
            .routes
            .lock()
            .unwrap()
            .insert(path.to_owned(), reply);
    }

    /// `http://127.0.0.1:<port>`.
    pub(crate) fn base_url(&self) -> String {
        format!("http://{}", self.addr)
    }

    pub(crate) fn port(&self) -> u16 {
        self.addr.port()
    }

    /// Every request received so far, in order.
    pub(crate) fn requests(&self) -> Vec<Request> {
        self.shared.requests.lock().unwrap().clone()
    }

    /// How many held streams the client has closed.
    pub(crate) fn closed_by_client(&self) -> usize {
        self.shared.closed_by_client.load(Ordering::SeqCst)
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.shared.stopping.store(true, Ordering::SeqCst);
        // Wake the accept loop so it sees the flag.
        let _ = TcpStream::connect(self.addr);
        if let Some(thread) = self.accept_thread.take() {
            let _ = thread.join();
        }
    }
}

fn serve(mut stream: TcpStream, shared: &Shared) {
    let Some(request) = read_request(&mut stream) else {
        return;
    };
    let reply = shared.routes.lock().unwrap().get(&request.path).cloned();
    shared.requests.lock().unwrap().push(request);
    // A failed write means the client went away, which the cancel tests do
    // on purpose.
    let _ = respond(&mut stream, reply, shared);
}

fn read_request(stream: &mut TcpStream) -> Option<Request> {
    let mut head = Vec::new();
    let mut byte = [0_u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        if stream.read(&mut byte).ok()? == 0 || head.len() > 16 * 1024 {
            return None;
        }
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).ok()?;
    let mut lines = head.lines();
    let mut request_line = lines.next()?.split(' ');
    let method = request_line.next()?.to_owned();
    let path = request_line.next()?.to_owned();
    let headers: Vec<(String, String)> = lines
        .filter_map(|line| line.split_once(':'))
        .map(|(n, v)| (n.trim().to_ascii_lowercase(), v.trim().to_owned()))
        .collect();
    let length = headers
        .iter()
        .find(|(n, _)| n == "content-length")
        .and_then(|(_, v)| v.parse::<usize>().ok())
        .unwrap_or(0);
    let mut body = vec![0_u8; length];
    stream.read_exact(&mut body).ok()?;
    Some(Request {
        method,
        path,
        headers,
        body,
    })
}

fn respond(stream: &mut TcpStream, reply: Option<Reply>, shared: &Shared) -> io::Result<()> {
    match reply {
        None => send(stream, 404, "text/plain", "not found"),
        Some(Reply::Json(status, body)) => send(stream, status, "application/json", &body),
        Some(Reply::Text(status, body)) => send(stream, status, "text/plain", &body),
        Some(Reply::Redirect(status, location)) => {
            let head = format!(
                "HTTP/1.1 {status} Redirect\r\nConnection: close\r\nLocation: {location}\r\nContent-Length: 0\r\n\r\n"
            );
            stream.write_all(head.as_bytes())
        }
        Some(Reply::Stream { chunks, delay }) => {
            stream_head(stream)?;
            for chunk in chunks {
                if shared.stopping.load(Ordering::SeqCst) {
                    return Ok(());
                }
                stream.write_all(chunk.as_bytes())?;
                stream.flush()?;
                thread::sleep(delay);
            }
            Ok(())
        }
        Some(Reply::StreamThenHold(chunks)) => {
            stream_head(stream)?;
            for chunk in chunks {
                stream.write_all(chunk.as_bytes())?;
            }
            stream.flush()?;
            hold(stream, shared);
            Ok(())
        }
    }
}

/// Waits until the client closes the connection (counted) or the server
/// stops.
fn hold(stream: &mut TcpStream, shared: &Shared) {
    let _ = stream.set_read_timeout(Some(Duration::from_millis(20)));
    let mut buffer = [0_u8; 256];
    loop {
        if shared.stopping.load(Ordering::SeqCst) {
            return;
        }
        match stream.read(&mut buffer) {
            Ok(0) => break,
            Ok(_) => {}
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(_) => break,
        }
    }
    shared.closed_by_client.fetch_add(1, Ordering::SeqCst);
}

fn stream_head(stream: &mut TcpStream) -> io::Result<()> {
    stream.write_all(
        b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: text/event-stream\r\nCache-Control: no-cache\r\n\r\n",
    )
}

fn send(stream: &mut TcpStream, status: u16, content_type: &str, body: &str) -> io::Result<()> {
    let head = format!(
        "HTTP/1.1 {status} Status\r\nConnection: close\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    stream.write_all(head.as_bytes())?;
    stream.write_all(body.as_bytes())
}
