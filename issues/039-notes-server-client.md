# 039: Notes server client and the new local-only rules

Status: done · PRD: [07](../prds/07-enhanced-notes.md), [00](../prds/00-foundation.md) · Lane: chat · Depends on: — · Owns: `crates/mneme-chat-client/` (new), `scripts/audit-local-only.sh`, the local-only rules in the root `README.md`, `prds/00-foundation.md` and `docs/release.md`, one `members` line in the root `Cargo.toml`

## Goal

Talk to a server the user names (LM Studio, Ollama, llama.cpp's server, vLLM or a hosted service) over the OpenAI-style chat API, with the rules that keep notes from going anywhere unintended. Change the local-only rules from one network crate to exactly two.

## Scope

1. **Client**, on `ureq` like the downloader, blocking. `list_models(base_url, key)` (`GET /v1/models`) and `chat_stream(base_url, key, model, messages, on_text)` (`POST /v1/chat/completions` with `stream: true`, server-sent events), with cancel. Does not depend on `mneme-enhance`; issue 042 connects the two.
2. **Host rules.** HTTPS required except loopback (`localhost`, `127.0.0.1`, `::1`) and private addresses (`10.*`, `172.16–31.*`, `192.168.*`, `*.local`). Redirects never followed to another host. Timeouts: 10 s to connect, 120 s without new text. `describe_destination(base_url)` returns what Settings shows: "Stays on this Mac (localhost:1234)" or "Sent to api.example.com". `needs_approval(base_url, approved_hosts)` is true for any host that is not loopback and not in the list.
3. **API key** in the macOS Keychain, keyed by host: set, read, delete. Sent only to the host it was saved with. Never in `settings.json`, logs, `Debug` output or error messages.
4. **Errors** name the host and the server's status and message, with the key removed.
5. **Local-only rules.** `scripts/audit-local-only.sh` allows exactly two network crates, `mneme-transcribe` (downloader) and `mneme-chat-client`, each only through `ureq`, and fails if a third appears. The standard-library socket check allows `mneme-chat-client` too. The README, PRD 00 and `docs/release.md` change in the same commit: "nothing leaves the machine unless you point Mneme at a server". The client opens no connection unless it is called with a saved server, so the default app still works with Wi-Fi off.

## Acceptance criteria

- [x] Tests against a local test server (dev-dependency only): model list; streamed text arrives in pieces and in order; cancel closes the request; a 401 and a 500 give errors naming the host and status without the key; a redirect to another host is refused; a stalled stream times out.
- [x] Unit tests for the HTTPS rule (each loopback and private range, both edges of `172.16–31`, a public host over HTTP refused), `describe_destination` and `needs_approval`.
- [x] A test that the key never appears in `Debug` output or error text.
- [x] `scripts/audit-local-only.sh` passes, and is shown in the Result to fail when a third workspace crate depends on `ureq` or names a socket type.
- [x] `cargo test -p mneme-chat-client`, clippy and fmt pass.

## Manual checks

- [ ] Test against LM Studio's server on this Mac lists its models.
- [ ] The Keychain entry appears in Keychain Access under Mneme and is removed when the key is cleared.

## Result

Done on 2026-12-02. Built from `feature/037-enhanced-notes` at `a8affd2`.

### What was built

`crates/mneme-chat-client/`, a blocking client on `ureq` 3.5.2 (same features and TLS as the downloader: no gzip, `rustls` with `ring`, bundled Mozilla roots). It does not depend on `mneme-enhance`.

- `list_models(base_url, key)`: `GET /v1/models`, returns the ids in the server's order.
- `chat_stream(base_url, key, model, messages, cancel, on_text)`: `POST /v1/chat/completions` with `stream: true`, read as server-sent events; `on_text` gets each piece of `delta.content` in order. Ends on `data: [DONE]` or the end of the stream after a `finish_reason`, and returns `ChatOutcome { finish_reason }` so the caller can tell `length` (cut off) from `stop`. A server that ignores `stream` and answers with one JSON object also works (one `on_text` call). An `error` object inside the stream is a `ChatError::Server`.
- `CancelToken`: one per request, holds that request's `ureq` agent. `cancel()` from another thread shuts the agent down, which closes the connection at once; the call returns `ChatError::Cancelled`.
- Base URL (`ServerUrl::parse`): accepts `http://localhost:1234`, `…/v1`, `…/v1/` and a path prefix; refuses user info, query, fragment, port 0 and anything not `http`/`https`.
- Host rules (`host_kind`, `ServerUrl::parse`): plain HTTP only to loopback (`localhost`, `127.0.0.0/8`, `::1`) and private hosts (`10.*`, `172.16–31.*`, `192.168.*`, `*.local`); HTTPS for everything else. Only literal addresses count as private, so `10.example.com`, `10.1` or `010.0.0.1` are public. IPv6 other than `::1` is public.
- Redirects: followed only to the same host (re-checked against the HTTPS rule), at most 3 hops; a chat `POST` only through `307`/`308`, which keep the body. A redirect to another host is `ChatError::RedirectToOtherHost` and nothing is sent there.
- Timeouts: 10 s resolve and 10 s connect (including TLS); 120 s for request, headers, each read, and between streamed events. Keep-alive comments do not reset the 120 s, any `data:` event does. No proxy from the environment is used.
- `describe_destination(base_url)`: "Stays on this Mac (localhost:1234)" or "Sent to api.example.com" (port shown when the URL names one). `needs_approval(base_url, approved_hosts)`: false only for loopback or a host in the list (case and port ignored); true for an unparseable URL.
- API key: `ApiKey` is bound to the host it was made for; a request refuses to send it to any other host (`ChatError::KeyForOtherHost`, nothing sent). `Debug` shows only the host; no `Display`, no `Serialize`. Keys with spaces or non-printable characters are refused (`InvalidKey`, which does not repeat the key). Stored through the `KeyStore` trait; `Keychain` is the macOS implementation (generic password, service `Mneme notes server`, account = host), using `security-framework` 3.7.0 (released 2026-02-20; default TLS features off). `save_key`, `load_key`, `delete_key` take a base URL and key by its host; a blank key deletes.
- Errors (`ChatError`): name the host only, never the full URL, plus the server's status and message (OpenAI's `error.message`, `error`, `message` or `detail`, or the text; HTML pages dropped; one line, 300 characters). Every error leaving `list_models`, `chat_stream` and `save_key` goes through one redaction step that replaces the key wherever it appears.
- Test server: `src/test_server.rs`, `#[cfg(test)]` only, built like the downloader's (std `TcpListener` on `127.0.0.1`), with JSON, text, redirect, streamed and stream-then-hold replies, and a count of held streams the client closed.

Local-only rules: `scripts/audit-local-only.sh` now has a list of exactly two network crates (`mneme-transcribe`, `mneme-chat-client`), each checked to reach denylisted crates only through `ureq`; any other crate reaching one fails check 1. Check 5 allows socket types in `crates/mneme-transcribe/src/models` and `crates/mneme-chat-client/src` only. The root `README.md`, `prds/00-foundation.md` ("Goals" and "Local-only rules") and `docs/release.md` (audit section, Wi-Fi-off test note) now say "nothing leaves the machine unless you point Mneme at a server". Root `Cargo.toml` gained the one `members` line; `Cargo.lock` gained the crate, `security-framework` and `security-framework-sys`.

### Verification

| Check | Result |
| --- | --- |
| `cargo test -p mneme-chat-client` | 33 passed, 1 ignored (real Keychain) |
| `cargo clippy -p mneme-chat-client --all-targets -- -D warnings` | clean |
| `rustfmt --edition 2024 --check` on the crate's sources | clean |
| `scripts/audit-local-only.sh` | passes (also under macOS `/bin/bash` 3.2); `shellcheck` clean |
| Audit with `ureq` added to `mneme-store` and `use std::net::TcpStream;` in a file under `crates/mneme-store/src` (both reverted) | exit 1, 6 problems: `ureq`, `ureq-proto`, `rustls`, `rustls-webpki`, `webpki-roots` "reachable without going through mneme-transcribe mneme-chat-client", and "socket type named in crates/mneme-store/src/zz_audit_probe.rs:2" |
| `scripts/audit-local-only.sh --deny hound` | exit 1, as before |
| Break-it: `172.16–31` widened to `16–32` | `https_rule` and `private_ranges_and_their_edges` fail |
| Break-it: error redaction turned off | 3 tests fail (401/500, streamed error, store error) |
| Break-it: cross-host redirect check removed | `a_redirect_to_another_host_is_refused` fails |
| Break-it: key-host check removed | `a_key_for_another_host_is_never_sent` fails |

All break-it edits were reverted and the suite rerun clean.

Tests against the test server cover: model list and the bearer header; key for another host never sent (no request reaches the server); streamed pieces in order and handed over as they arrive (40 ms apart, not batched), with the request body checked; a whole JSON reply; a stream that ends early; an error inside the stream (key redacted); cancel (returns within 2 s, the server sees the client close, a cancelled token sends nothing more); 401 and 500 naming host and status without the key; a `302` and a `307` to another host refused with nothing sent there; same-host `301`/`308` followed with key and body, `302` on a chat request refused, a redirect loop stopped after 3 hops; a stalled stream and a comments-only stream time out; a closed port is `Unreachable`; plain HTTP to a public host is refused before any connection.

### Not verified

- The real Keychain (`real_keychain_round_trip`, ignored) and the two manual checks: LM Studio's model list, and the item showing in Keychain Access and going away when cleared. Note the item's name is `Mneme notes server`.
- HTTPS against a real server (no network used beyond fetching crates); TLS is the same `ureq` + `rustls` setup the downloader uses.
- The 10 s connect timeout: not reproducible without a non-answering address on the network; the mapping from `ureq`'s connect and resolve timeouts is in code only.
- The whole workspace build and clippy (other lanes are mid-change; only this crate was built).

### Follow-ups

- 042: read the key with `load_key(&Keychain, base_url)` and pass it; check `needs_approval` before `chat_stream` (this crate does not enforce approval); show `describe_destination`; use one `CancelToken` per run and cancel it when a meeting starts.
- 042/044: the request has no `temperature` or `max_tokens` yet. Add a small options parameter when prompt tuning needs them.
- A long prompt on a slow server may take more than 120 s before its first token if the server sends no headers until then. If 044 sees that, the idle timeout before the first event may need to be longer than between events.
- PRD 07 open decision on IPv6: private IPv6 (`fd00::/8`, `fe80::/10`) is treated as public, so plain HTTP to it is refused. Widen only if wanted.
- A server on the local network with a self-signed HTTPS certificate is refused (bundled roots only); plain HTTP works there instead.
- The repository layout block in PRD 00 does not list `mneme-chat-client` (outside this issue's local-only section).
- `main` has a rewritten README (`4f93ea6`) that is not on `feature/037-enhanced-notes`; the README wording change here will need to be carried over when the branches meet.
