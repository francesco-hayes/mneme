# Issues

Local issue tracker. One file per issue; the status line at the top of each file is the source of truth, and this table mirrors it.

Statuses: `todo`, `in progress`, `done`, `blocked`, `paused` (stopped part-way on purpose; the issue says what exists). An issue is `done` when its acceptance criteria pass. Manual checks that need a real call, a permission prompt or a signing account are listed in each issue and tracked separately in the last column.

| # | Issue | PRD | Lane | Depends on | Status | Manual checks |
| --- | --- | --- | --- | --- | --- | --- |
| [001](001-scaffold-workspace.md) | Scaffold workspace and app shell | 00 | base | — | done | — |
| [002](002-mic-capture.md) | Mic capture to 16 kHz mono, WAV writer | 01 | audio | 001 | done | open |
| [003](003-system-audio-taps.md) | System audio capture with Core Audio taps | 01 | audio | 002 | done | open |
| [004](004-two-channel-recorder.md) | Two-channel recorder and `mneme-record` CLI | 01 | audio | 003 | done | open |
| [005](005-whisper-engine.md) | Whisper engine wrapper | 02 | transcribe | 001 | done | — |
| [006](006-silence-chunker.md) | Silence chunker | 02 | transcribe | 005 | done | — |
| [007](007-model-catalog-downloads.md) | Model catalog and download manager | 02 | transcribe | 006 | done | — |
| [008](008-benchmark-cli.md) | Benchmark CLI and speed table | 02 | transcribe | 007 | paused | open |
| [009](009-live-session.md) | Live session: capture to transcript | 03 | pipeline | 004, 006, 011 | done | open |
| [010](010-meeting-folders.md) | Meeting folders, frontmatter, naming | 04 | store | 001 | done | — |
| [011](011-transcript-file.md) | Transcript append, parse, sort | 04 | store | 010 | done | — |
| [026](026-same-minute-folder-suffix.md) | Folder name suffix for same-minute meetings | 04 | store | 011 | done | — |
| [012](012-notes-and-timeline.md) | Notes safe writes and note timeline | 04 | store | 026 | done | — |
| [013](013-listing-and-recovery.md) | Meeting list and crash recovery | 04 | store | 012 | done | — |
| [014](014-settings-file.md) | Settings file | 04 | store | 013 | done | — |
| [015](015-ui-shell.md) | UI shell: routing, theme, recording bar | 05 | ui | 001 | done | — |
| [016](016-home-screen.md) | Home screen | 05 | ui | 015 | done | — |
| [017](017-meeting-live-view.md) | Meeting live view and editor | 05 | ui | 016 | done | — |
| [018](018-meeting-after-view.md) | Meeting after view and transcript pane | 05 | ui | 017 | done | — |
| [019](019-settings-screen.md) | Settings screen | 05 | ui | 018 | done | — |
| [020](020-first-run.md) | First run | 05 | ui | 019 | done | — |
| [021](021-tauri-commands.md) | Tauri commands and events | 06 | app | 009, 007, 014 | done | open |
| [022](022-menu-bar-icon.md) | Menu bar icon | 06 | app | 021 | done | open |
| [023](023-global-shortcut.md) | Global shortcut | 06 | app | 022 | done | open |
| [024](024-permissions-flow.md) | Permissions flow | 06 | app | 023 | done | open |
| [025](025-signing-and-release.md) | Signing, notarization, local-only audit | 06 | release | 021 | done | open |
| [027](027-show-recording-errors.md) | Show start and stop errors from outside the window | 06 | ui | 022, 023 | done | open |
| [028](028-spellcheck-and-recording-fixes.md) | Spellcheck setting, mic-only warning, Open Mneme, Delete lock, Starting… | 05, 06 | several | 024, 027 | done | open |
| [029](029-stop-timeout-chunk-retry-disk-check.md) | Stop limit on a stuck transcriber, chunk retry and gap line, disk check | 02, 03, 06 | pipeline, transcribe, app | 028 | done | open |
| [030](030-warm-model.md) | Keep the Whisper model warm between meetings | 06 | app | 028 | done | open |
| [031](031-028-leftovers.md) | Mic only in the recording bar, Starting… on Home, Dock to live meeting | 05, 06 | ui, app | 028 | done | open |
| [032](032-choose-microphone.md) | Choose the microphone in Settings | 01, 05 | several | 031 | done | open |
| [033](033-meeting-row-menu.md) | ⋯ menu on meeting rows: View, Delete to Trash | 05, 06 | ui, app | 031 | done | open |
| [034](034-title-from-heading.md) | Meeting title follows the first `#` heading in the notes | 04, 05 | store, app, ui | 033 | done | open |
| [035](035-github-release-workflow.md) | A new version on main builds the Mac download into a draft release | 06 | release | 025 | done | open |
| [036](036-meeting-collections.md) | Folders of meetings: start in, move to, rename, delete | 04, 05 | store, app, ui | 035 | done | open |
| [037](037-llm-spike.md) | Spike: llama.cpp beside whisper.cpp, the small-tier model, speed and memory | 07 | spike | — | in progress | open |
| [038](038-bundled-notes-engine.md) | Bundled notes engine (llama.cpp as dylibs), Mneme's list and the model file check | 07 | llm | 037 | done | open |
| [039](039-notes-server-client.md) | Notes server client and the new local-only rules | 07, 00 | chat | — | done | open |
| [040](040-enhance-crate.md) | `mneme-enhance`: timeline matching, prompt building, long meetings | 07 | enhance | — | done | — |
| [041](041-enhanced-storage.md) | Storage for enhanced notes, out-of-date check, title from the suggestion | 07, 04 | store | — | done | open |
| [042](042-enhance-in-app.md) | Enhance in the app: run, cancel, run rules, commands and events | 07, 06 | app | 039, 040, 041, 043; 038 for bundled sources | done | open |
| [043](043-enhance-ui.md) | Enhanced notes in the UI, against the mock first | 07, 05 | ui | — | done | — |
| [044](044-prompt-tuning.md) | Prompt tuning on real meetings and fixed test transcripts | 07 | enhance | 042 | todo | open |
| [045](045-notarized-github-release.md) | The GitHub release is signed with the Developer ID and notarized | 06 | release | 025, 035 | in progress | open |
| [046](046-update-check.md) | Tell people when a new version is out, if they want to know | 06, 00 | several | 035, 045 | done | open |

## Lanes

Issues in one lane run one after another because they share files. Different lanes run at the same time because they own different folders.

| Lane | Owns | Order |
| --- | --- | --- |
| base | whole repo, once | 001 |
| audio | `crates/mneme-audio/` | 002 → 003 → 004 |
| transcribe | `crates/mneme-transcribe/` | 005 → 006 → 007 → 008 |
| store | `crates/mneme-store/` | 010 → 011 → 026 → 012 → 013 → 014 |
| ui | `src/`, frontend config | 015 → 016 → 017 → 018 → 019 → 020 |
| pipeline | `crates/mneme-pipeline/` | 009 |
| app | `src-tauri/`, `src/lib/api/tauri.ts` | 021 → 022 → 023 → 024 |
| release | `scripts/`, `docs/`, root `README.md`, new overlay config files in `src-tauri/` | 025, alongside 022–024 |
| spike | `spikes/037-llm/` (outside the workspace) | 037 |
| llm | `crates/mneme-llm/`, notes-model additions in `crates/mneme-transcribe/src/models/` | 038 |
| chat | `crates/mneme-chat-client/`, `scripts/audit-local-only.sh`, the local-only rules in `README.md`, PRD 00 and `docs/release.md` | 039 |
| enhance | `crates/mneme-enhance/` | 040 → 044 |

### Enhanced notes (037–044)

037, 039, 040, 041 and 043 own different files and can run at the same time; 038 waits for 037's linking result, 042 for 039–041 and 043's contract types, and 044 for 042. The one file they share is the root `Cargo.toml`, where 038, 039 and 040 each add one `members` line (and `Cargo.lock` changes with it): merge by hand. No issue but 039 changes the network rules.

## Rules for whoever implements an issue

- Stay inside the paths the issue owns. If another area needs a change, write it under "Follow-ups" in the issue instead of making it. Additive changes to `crates/mneme-core` are allowed when the issue says so.
- Build and test only your own crate (`cargo test -p <crate>`) or the frontend; other lanes may be mid-change.
- Check current documentation for crates and APIs before using them; do not rely on memory for versions or signatures.
- Never invent data that must be real: checksums, file sizes, benchmark numbers, API behavior. Look it up or measure it, or leave it marked as unknown.
- Tests that need a microphone, a permission prompt, a model file or the network are marked ignored or skip cleanly, and are listed under "Manual checks".
- Do not commit. Finish by filling in the "Result" section of the issue: what was built, what was verified and how, what was not verified, and any follow-ups.
