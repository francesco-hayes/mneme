# 042: Enhance in the app: run, cancel, run rules, commands and events

Status: todo · PRD: [07](../prds/07-enhanced-notes.md), [06](../prds/06-integration-and-finish.md) · Lane: app · Depends on: 039, 040, 041, 043 (contract types); 038 for the two bundled sources · Owns: `src-tauri/`, `src/lib/api/tauri.ts`, the dylib signature check in `scripts/release.sh`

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

- [ ] Core tests with the fake engine: no run while recording; starting a meeting cancels a run and records normally; a second run is refused while one runs; replacing edited notes needs the flag; cancel leaves the earlier file unchanged; quit during a run exits cleanly; auto-enhance runs only when on, only with a source, only for meetings stopped after it was turned on, and waits for an unapproved host.
- [ ] A test that `enhance_meeting` against an unapproved host makes no connection.
- [ ] `pnpm tauri build --debug`: the six dylibs are in `Contents/Frameworks/`, `otool -L` shows the app loading them through `@rpath`, and the app launches from the bundle with no `DYLD_*` variables set.
- [ ] `cargo test -p mneme`, clippy, fmt, `pnpm test`, `pnpm lint`, `pnpm build` and `scripts/audit-local-only.sh` pass.

## Manual checks

In the built app (`pnpm tauri build --debug`), not the browser preview:

- [ ] Enhance a short meeting through LM Studio's server on this Mac.
- [ ] Enhance with the bundled engine and Wi-Fi off.
- [ ] Start a meeting while an enhancement runs: it is cancelled and the meeting records normally.
- [ ] Activity Monitor shows the bundled model's memory freed afterwards.
- [ ] A signed and notarized release build (PRD 06) opens on this Mac without a Gatekeeper warning about the dylibs.

## Result

Not started.
