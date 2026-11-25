# 039: Notes server client and the new local-only rules

Status: todo · PRD: [07](../prds/07-enhanced-notes.md), [00](../prds/00-foundation.md) · Lane: chat · Depends on: — · Owns: `crates/mneme-chat-client/` (new), `scripts/audit-local-only.sh`, the local-only rules in the root `README.md`, `prds/00-foundation.md` and `docs/release.md`, one `members` line in the root `Cargo.toml`

## Goal

Talk to a server the user names (LM Studio, Ollama, llama.cpp's server, vLLM or a hosted service) over the OpenAI-style chat API, with the rules that keep notes from going anywhere unintended. Change the local-only rules from one network crate to exactly two.

## Scope

1. **Client**, on `ureq` like the downloader, blocking. `list_models(base_url, key)` (`GET /v1/models`) and `chat_stream(base_url, key, model, messages, on_text)` (`POST /v1/chat/completions` with `stream: true`, server-sent events), with cancel. Does not depend on `mneme-enhance`; issue 042 connects the two.
2. **Host rules.** HTTPS required except loopback (`localhost`, `127.0.0.1`, `::1`) and private addresses (`10.*`, `172.16–31.*`, `192.168.*`, `*.local`). Redirects never followed to another host. Timeouts: 10 s to connect, 120 s without new text. `describe_destination(base_url)` returns what Settings shows: "Stays on this Mac (localhost:1234)" or "Sent to api.example.com". `needs_approval(base_url, approved_hosts)` is true for any host that is not loopback and not in the list.
3. **API key** in the macOS Keychain, keyed by host: set, read, delete. Sent only to the host it was saved with. Never in `settings.json`, logs, `Debug` output or error messages.
4. **Errors** name the host and the server's status and message, with the key removed.
5. **Local-only rules.** `scripts/audit-local-only.sh` allows exactly two network crates, `mneme-transcribe` (downloader) and `mneme-chat-client`, each only through `ureq`, and fails if a third appears. The standard-library socket check allows `mneme-chat-client` too. The README, PRD 00 and `docs/release.md` change in the same commit: "nothing leaves the machine unless you point Mneme at a server". The client opens no connection unless it is called with a saved server, so the default app still works with Wi-Fi off.

## Acceptance criteria

- [ ] Tests against a local test server (dev-dependency only): model list; streamed text arrives in pieces and in order; cancel closes the request; a 401 and a 500 give errors naming the host and status without the key; a redirect to another host is refused; a stalled stream times out.
- [ ] Unit tests for the HTTPS rule (each loopback and private range, both edges of `172.16–31`, a public host over HTTP refused), `describe_destination` and `needs_approval`.
- [ ] A test that the key never appears in `Debug` output or error text.
- [ ] `scripts/audit-local-only.sh` passes, and is shown in the Result to fail when a third workspace crate depends on `ureq` or names a socket type.
- [ ] `cargo test -p mneme-chat-client`, clippy and fmt pass.

## Manual checks

- [ ] Test against LM Studio's server on this Mac lists its models.
- [ ] The Keychain entry appears in Keychain Access under Mneme and is removed when the key is cleared.

## Result

Not started.
