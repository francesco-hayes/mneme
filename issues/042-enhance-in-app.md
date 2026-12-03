# 042: Enhance in the app: run, cancel, run rules, commands and events

Status: done · PRD: [07](../prds/07-enhanced-notes.md), [06](../prds/06-integration-and-finish.md) · Lane: app · Depends on: 039, 040, 041, 043 (contract types); 038 for the two bundled sources · Owns: `src-tauri/`, `src/lib/api/tauri.ts`, the dylib signature check in `scripts/release.sh`

## Goal

Join the pieces into one action in the app: the Enhance notes button runs the chosen source over a meeting, streams text to the window, writes `enhanced.md`, and keeps out of the way of recording.

## Scope

1. **Adapters** to `mneme-enhance`'s `NotesModel`: one for the bundled engine (038), one for the server client (039). The server source can land first; the bundled sources follow when 038 is done.
2. **Run** on a thread of its own: read the meeting's notes, timeline and transcript, call `enhance`, stream text and state to the window, write the result through 041, apply the suggested title.
3. **Run rules.** One enhancement at a time across the app. Refused, with the reason, while recording, with no transcript lines and no notes, or with no source set up. Starting a meeting cancels one in progress, frees a bundled model or closes the server request, before recording starts. Asks before replacing `edited: true` notes. Cancel keeps any earlier `enhanced.md` unchanged. Quitting cancels and waits, and frees the model before exit.
4. **Host approval.** A server whose host needs approval is refused with `needsHostApproval` until `approveHost`; the list is saved in settings. Covers auto-enhance too: an unapproved host makes auto-enhance wait for the button.
5. **Auto-enhance.** With the setting on and a source set up, a meeting stopped after the setting was turned on is enhanced after Stop.
6. **Commands and events** for the PRD 07 contract: `enhance_meeting`, `approve_host`, `cancel_enhance`, `get_enhanced_notes`, `save_enhanced_notes`, `list_notes_models` (downloads reuse the existing download commands), `choose_model_file` (native `.gguf` picker, then 038's check), `test_notes_server`, `set_notes_server_key`, and the `enhance-state` and `enhance-text` events. DTO fields `Meeting.enhanced`, `MeetingSummary.hasEnhanced` and the new settings. `tauri.ts` implements them.
7. **Bundling.** llama.cpp's six dylibs from 038 go in `Mneme.app/Contents/Frameworks/` (`bundle.macOS.frameworks` in the Tauri config), and the app binary finds them through an rpath of `@executable_path/../Frameworks`. They are signed with the app in a release build, and `scripts/release.sh` checks their signatures before notarizing.

## Acceptance criteria

- [x] Core tests with the fake engine: no run while recording; starting a meeting cancels a run and records normally; a second run is refused while one runs; replacing edited notes needs the flag; cancel leaves the earlier file unchanged; quit during a run exits cleanly; auto-enhance runs only when on, only with a source, only for meetings stopped after it was turned on, and waits for an unapproved host.
- [x] A test that `enhance_meeting` against an unapproved host makes no connection.
- [x] `pnpm tauri build --debug`: the six dylibs are in `Contents/Frameworks/`, `otool -L` shows the app loading them through `@rpath`, and the app launches from the bundle with no `DYLD_*` variables set.
- [x] `cargo test -p mneme`, clippy, fmt, `pnpm test`, `pnpm lint`, `pnpm build` and `scripts/audit-local-only.sh` pass.

## Manual checks

In the built app (`pnpm tauri build --debug`), not the browser preview:

- [ ] Enhance a short meeting through LM Studio's server on this Mac.
- [ ] Enhance with the bundled engine and Wi-Fi off.
- [ ] Start a meeting while an enhancement runs: it is cancelled and the meeting records normally.
- [ ] Activity Monitor shows the bundled model's memory freed afterwards.
- [ ] A signed and notarized release build (PRD 06) opens on this Mac without a Gatekeeper warning about the dylibs.

Francesco tried the combined debug build (feature branch at `6e3dfc2`) on 2026-12-03 and reported that everything seemed to work. Which of the checks above he ran was not recorded, so the boxes stay unticked until they are confirmed one by one. The signed release check needs the Developer ID and was not part of it. He found some design issues, to be handled in a separate pull request.

## Result

### Phase A (2026-12-02): the server source, end to end

Built on branch `issue-042-enhance-in-app` from `868e5c2`, merged as `619f0b1`. Phase B (below) added the bundled engine and the bundling. The "Left for phase B" list here is what phase B did.

**Built**

- **The seam** (`src-tauri/src/app/enhance.rs`, `Host` in `app.rs`). The saved source is checked and resolved to a `ModelPlan`; `Host::open_notes_model(plan) -> OpenedModel { model: Box<dyn NotesModel + Send>, interrupt }` is the one place a run's model comes from. `ModelPlan` has one variant today, `Server(ServerPlan { base_url, model, context_tokens, key })`. The other Host additions: `enhance_state`, `enhance_text` (events), `notes_keys` (the Keychain, a map in tests) and `list_server_models` (Test).
- **Server adapter** (`ServerModel`): maps `mneme-enhance`'s messages to `mneme-chat-client`'s, streams each piece to `on_text`, one `CancelToken` per run (its `cancel()` is the run's `interrupt`, so a cancel closes the request at once). A reply that ends with `finish_reason: length` fails with a sentence naming the host, instead of saving cut-off notes. `max_tokens` is not sent (039 has no request options yet).
- **Run** on a thread of its own (`mneme-enhance`), plus a state thread that sends `running` every tick with `section` (`Part` → index/count, `Merge` → count/count). Reads the notes, transcript and source hash through `Store::enhancement_sources`, the timeline from `notes-timeline.jsonl`, the date as `YYYY-MM-DD HH:MM`; calls `mneme_enhance::enhance`; streams the text so far (at most every 100 ms, the last text always sent); frees the model; writes through `Store::write_enhancement` (source `server`, model name, `ran_on` = host and port, prompt version, source hash, the `# Title` line kept in the body, the suggested title applied by the store's rules). Ends with one state: `done`; `error` with a sentence (model failures, output checks, a save that failed, notes edited during the run); after Cancel the meeting's status from before; after a start `error` "Cancelled because a meeting started. Enhance the notes again when it ends." (the mock's sentence).
- **Run rules**: one run at a time (separate sentences for this meeting and another); refused while a meeting records, starts or stops, with no source, with no notes and no transcript lines (gap markers do not count), and for a meeting that is `recording` on disk. A start sets `Starting`, cancels the run under the recording lock, and waits (up to 10 s) for it to end, model dropped, before the sources start. `needsReplaceConfirm` when `enhanced.md` has `edited: true` or cannot be read, unless `replaceEdited`. Cancel leaves `enhanced.md` byte for byte (only a run that was not cancelled writes). `shutdown` cancels and waits (up to 30 s) before stopping a recording. Lock order is `recording`, then `enhancing`.
- **Host approval**: checked before the sources or the key are read and before any model is opened. `approveHost` takes the host as the window names it (`studio.local:1234`) and saves the host name (`studio.local`), which is how `needs_approval` compares (port ignored). `updateSettings` refuses a server URL the client would refuse (plain HTTP off this Mac and the local network).
- **Auto-enhance**: after a Stop (window, menu bar, shortcut, or sources ending; not the stop at quit) when the setting is on and a source is saved. It goes through the same checks as the button, so a host that needs approval, a bundled source, or an empty meeting leaves the meeting for the button (logged). Turning the setting on enhances nothing that was stopped before.
- **Commands** (`commands.rs`, registered in `lib.rs`): `enhance_meeting`, `approve_host`, `cancel_enhance`, `get_enhanced_notes`, `save_enhanced_notes`, `list_notes_models`, `choose_model_file`, `get_model_file`, `test_notes_server` (typed key, else the saved key for that host; no approval needed, it sends no meeting), `set_notes_server_key` (the saved server's host; blank or null deletes). Events `enhance-state`, `enhance-text` (`host.rs`). DTOs: `Meeting.enhanced`, `MeetingSummary.hasEnhanced`, `EnhanceState`, `EnhancedNotes` (043's shape: text, source, model, ranOn, generatedAt, edited), `NotesModelInfo`, `ModelFileInfo`, and a window `Settings` whose server source carries `hasApiKey` from the Keychain. A notes save that turns `done` into out of date sends `outOfDate`, as the mock does.
- **`src/lib/api/tauri.ts`**: every placeholder replaced by its command or event.

**Verification**

| Check | Result |
| --- | --- |
| `cargo test -p mneme` | 81 unit tests pass (11 new: 9 in `app/tests/enhance.rs`, the DTO shapes, one helper test) and 3 in `tests/server_model.rs` |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo fmt --all -- --check` | clean |
| `pnpm test` | 487 pass, 28 files |
| `pnpm lint`, `pnpm build` | clean |
| `scripts/audit-local-only.sh` | passes; `src-tauri` reaches `ureq` only through `mneme-chat-client` |
| Break-it: start does not cancel the run | `starting_a_meeting_cancels_a_run_and_frees_its_model_before_recording` fails |
| Break-it: approval check removed | `an_unapproved_host_gets_no_connection_until_it_is_approved` and the auto-enhance test fail |
| Break-it: edited check removed | `one_run_at_a_time_and_edited_notes_need_the_flag` fails |

The core tests use a fake that stands in for the server (each model it opens counts as a connection) around `mneme-enhance`'s `FakeModel`, with a gate to hold a run open. They cover: a run that streams, writes `enhanced.md` and titles the meeting, then goes out of date on a notes save; the refusals; **an unapproved host gets nothing (no model opened, no key read, no state sent) until approved**; one run at a time; edited notes need the flag; cancel keeps the earlier file; a start cancels the run, and the order is interrupted, model freed, recording, after which the meeting records normally; quit during a run; auto-enhance only when on, only with a source, only for meetings stopped after it was turned on, and waiting for an unapproved host; the key and Test. `tests/server_model.rs` runs the real adapter against a fake server on 127.0.0.1 (stream in order and the request body, `length` cut-off, interrupt closes the connection). It is a test file outside `src-tauri/src`, so the audit's socket check (which reads `src` folders only) does not see its `TcpListener`. No test or check connected to anything but 127.0.0.1.

**Left for phase B (after 038)**

- `ModelPlan::Bundled { path, context_tokens }` (or similar): resolve `NotesSource::List` (catalog model installed, else "not downloaded") and `NotesSource::File` (file present, else "Model file not found: path") in `begin_enhance`, where both now return `BUNDLED_NOT_YET`; set `source`, `model` and `ran_on: this-mac` in the job (now fixed to the server's). `TauriHost::open_notes_model` loads it through `mneme-llm` with no `interrupt` (the engine checks the cancel flag between batches and tokens); the run already drops the model before a waiting start or quit goes on.
- `list_notes_models` (catalog, installed, license, tier, `tooLarge`; downloads through the existing download commands), `choose_model_file` (a native `.gguf` picker; Tauri has none without a dialog plugin, and the config test says no plugins, so this needs a decision), `get_model_file` (038's GGUF check). All three refuse today, except the list, which is empty.
- `EnhancedNotes.model` for a list source: the catalog id becomes the model's name.
- Scope 7: the six dylibs in `Contents/Frameworks/`, the rpath, signing, and the signature check in `scripts/release.sh`; the `pnpm tauri build --debug` criterion.

**Not verified / manual checks still open**

- Nothing ran in the built app. All five manual checks above are open; the LM Studio one can be done now (server source), the others need phase B.
- The real Keychain from the app (`hasApiKey`, `setNotesServerKey`), and `testNotesServer` against LM Studio.
- The window side against the real backend (043 was built on the mock): the refusal codes arrive as the error's message, as the mock throws them.

**Follow-ups**

- A window reloaded during a run learns of it from the next tick; a `getEnhanceState` would tell it at once (043's suggestion; not added, it is not in the contract).
- `MissingSections` fails the run; 040 suggested one retry first. Not done; worth seeing in 044 how often it happens with LM Studio.

### Phase B (2026-12-02): the bundled engine, the model file picker, the dylibs in the app

Built on branch `issue-042-phase-b` from `12e6d79` (phase A plus issue 038). Every acceptance criterion passes; the five manual checks are open. Status: done.

**Decision (Francesco): the `.gguf` picker is `rfd`.** `rfd` `=0.18.0`, a macOS-only dependency with default features off (those are Linux portals), called from Rust in `choose_model_file`; no Tauri plugin, so `no_updater_and_no_plugins` is unchanged. Its tree on macOS is the objc2 crates (`objc2`, `objc2-app-kit`, `objc2-foundation`, `objc2-core-foundation`, `objc2-uniform-type-identifiers`, `block2`, `dispatch2`), `raw-window-handle` and `log`: no network crate, and the audit passes. The command runs on Tauri's blocking pool; `rfd`'s synchronous `pick_file` runs the NSOpenPanel on the main thread and waits for it (it needs the app's event loop running, which it always is in the app).

**Built**

- **`ModelPlan::Bundled { path, context_tokens }`** (`app/enhance.rs`). `resolve_source` turns the saved source into a plan and what `enhanced.md` says about it, before anything is read:
  - `List { modelId }`: the catalog entry (`mneme_transcribe::find_notes_model`), refused as "<name> is not downloaded. Download it in Settings, under Notes model." until the notes-model store has it; the context is the catalog's (24,576). `enhanced.md`: `source: list`, `model: <catalog id>`, `ran_on: this-mac`. The window gets the model's name (`EnhancedNotes.model`).
  - `File { path }`: `inspect_gguf`; a missing file is "Model file not found: <path>"; the context is the file's trained length or 24,576, whichever is smaller (never the model's maximum: memory grows with it). `model: <file name>`, `ran_on: this-mac`.
  - Server: as in phase A (approval, then the Keychain key).
- **`BundledModel`**, the adapter (`app/enhance.rs`): loads `mneme_llm::NotesEngine` with the plan's context, maps chat messages and roles, streams pieces, passes the run's cancel flag straight through (no interrupt: the engine checks it before each 256-token prompt batch and each token), and greedy sampling with thinking off (038's defaults). `StopReason::MaxTokens` and `ContextFull` fail the run with a sentence; cut-off notes are never saved. A load error is 038's sentence (a missing file names its path). `TauriHost::open_notes_model` loads it on the run's thread; the run drops it before a waiting start or quit goes on, as for the server.
- **Mneme's list** (`list_notes_models`): `notes_catalog()` with `installed` from a second `ModelStore::open_notes` in `<app data>/notes-models` (not the Whisper folder: opening a store deletes the `.part` files in its folder), `tier`, `license`, `recommended: true`, `tooLarge = too_large_for_this_mac(memory_bytes)`. `download_model`, `cancel_download` and `delete_model` send a notes-catalog id to that store, with the same progress event and no Whisper warm-up. Deleting the model a run is using is refused.
- **Model file**: `choose_model_file` (the picker through a new `Host::pick_model_file`, then `inspect_gguf`; `null` when cancelled) and `get_model_file(path)` (`null` when nothing is at the path). Both return `ModelFileInfo` with `name`, `sizeBytes`, `contextTokens`, `tooLarge`; a file with no chat template is refused at the pick, since the engine could never take a prompt with it.
- **Bundling** (scope 7). `tauri.conf.json` lists the six `.0.dylib` names under `bundle.macOS.frameworks` (`frameworks/<name>`, relative to `src-tauri`). `tauri-build` requires those files to exist when the app crate builds, before any `beforeBundleCommand` could run, so `src-tauri/build.rs` stages them: it copies the six from `llama-cpp-sys-2`'s install folder into `src-tauri/frameworks/` (git-ignored), following the symlinks. For that, `llama-cpp-sys-2` (`=0.1.161`, default features off, the same patched crate) is a direct dependency of the app, unused in code: its `links = "llama"` makes Cargo run its build script first and hand over `DEP_LLAMA_GGML_CMAKE_DIR`, whose parent is the `lib` folder. `tauri-build` then copies them to `target/Frameworks` (so `tauri dev` and `target/<profile>/mneme` find them too), the bundler puts them in `Contents/Frameworks/`, and signs them with the app.
- **The rpath**: with frameworks listed, `tauri-build` already adds `-Wl,-rpath,@executable_path/../Frameworks` to the binary. A second copy from `build.rs` would put a duplicate `LC_RPATH` in it (the linker warns), so `build.rs` does not add its own; the built binary has exactly one, checked below.
- **`scripts/release.sh`**, new step 3b before notarizing: `codesign --verify --strict` on each of the six in `Contents/Frameworks`, each signed by Developer ID Application with the app's team identifier, and no other dylib there. Shown in `--dry-run`; `shellcheck` clean.

**Verification**

| Check | Result |
| --- | --- |
| `cargo test -p mneme` | 86 unit tests (5 new: a list model runs on this Mac and is not deleted meanwhile; a model file is picked, checked and run; starting a meeting cancels a bundled run and frees its model before recording; the bundled stop reasons and file context; the frameworks config), 3 in `tests/server_model.rs`, 2 in the new `tests/bundled_model.rs` |
| `tests/bundled_model.rs` with `MNEME_TEST_NOTES_MODEL` set to issue 037's Qwen3.5 4B file | passes: a real reply streamed and naming Paris, a reply cut at one token is a failure, a set cancel flag is `Cancelled`; a missing file names its path. Without the variable the real-model test prints `SKIPPED` |
| `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all -- --check` | clean |
| `pnpm test` / `pnpm lint` / `pnpm build` | 487 pass / clean / clean (`tauri.ts` needed no change: phase A already calls every command) |
| `scripts/audit-local-only.sh` | passes |
| `pnpm tauri build --debug` | `target/debug/bundle/macos/Mneme.app`, 81 MB. `Contents/Frameworks/` holds `libggml-base.0.dylib`, `libggml-cpu.0.dylib`, `libggml-metal.0.dylib`, `libggml.0.dylib`, `libllama-common.0.dylib`, `libllama.0.dylib` (16 MB), each with install name `@rpath/<name>`. `otool -L Contents/MacOS/mneme` loads all six as `@rpath/...`; `otool -l` shows one `LC_RPATH`, `@executable_path/../Frameworks` |
| The bundled binary run directly, no `DYLD_*` variable set | started and stayed up; `lsof` showed all six mapped from `Mneme.app/Contents/Frameworks/`; quit with SIGTERM after about 8 s (exit 143, nothing on stderr). The UI was not used |
| Break-it, bundled source only (each reverted) | not-downloaded check removed → `refusals_say_why` fails; delete-while-running check removed → the list-model test fails; file context not capped → the model-file test and the unit test fail |

The debug bundle is only ad hoc (linker) signed; signing and notarizing the six is the release script's and the manual check's.

**Not verified / manual checks still open**

All five manual checks above. Steps, in a build from this branch (`pnpm tauri build --debug`, then open `target/debug/bundle/macos/Mneme.app`):

1. LM Studio: start its server on this Mac with a model loaded. Settings → Notes model → Server: `http://localhost:1234/v1`, Test, pick the model, context size as loaded in LM Studio, Use This Server. Open a stopped meeting, Enhance notes: text streams, then "Enhanced by localhost:1234 with <model>".
2. Bundled, Wi-Fi off: Settings → Notes model → Mneme's list → Download Qwen3.5 4B (Wi-Fi on for this one download, 3 GB), or Model file → Choose File… → the 037 `.gguf`. Turn Wi-Fi off, Enhance a short meeting: "Enhanced on this Mac with Qwen3.5 4B" (or the file's name).
3. Start a meeting while an enhancement runs (either source): the Enhanced view says "Cancelled because a meeting started…", and the meeting records and stops normally.
4. Activity Monitor: note Mneme's memory before, during (several GB more for the bundled model) and after an enhancement; it should drop back once the run ends or is cancelled.
5. A signed and notarized release (`scripts/release.sh`, needs the Developer ID account) opens without a Gatekeeper warning; step 3b checks the six signatures first.

Also not verified: the NSOpenPanel itself (the picker is behind `Host::pick_model_file`, faked in tests), the real Keychain from the app, and a universal or `--target` build (the staging reads the sys crate's own folder, so it should follow the target, but only the default target was built).

**Follow-ups**

- The run loads the bundled model at the start of every enhancement (seconds, plus Metal's shader compile on the first load after a build). That is PRD 07's choice (not kept warm); the progress line shows only "Enhancing…" meanwhile.
- `llama-cpp-sys-2` is a direct dependency only for build ordering. If a later `tauri-build` stages frameworks from a hook that runs after Cargo, that dependency and the staging in `build.rs` can go.

