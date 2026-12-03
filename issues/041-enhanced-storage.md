# 041: Storage for enhanced notes, out-of-date check, title from the suggestion

Status: done · PRD: [07](../prds/07-enhanced-notes.md), [04](../prds/04-storage.md) · Lane: store · Depends on: — · Owns: `crates/mneme-store/` (new `enhanced.rs`, the notes-source fields in `settings.rs`, `has_enhanced` in the listing), the enhanced-notes rules in `prds/04-storage.md`

## Goal

Keep enhanced notes as a plain Markdown file in the meeting folder, never touching the user's `notes.md`, and know when they no longer match the notes and transcript.

## Scope

1. **`enhanced.md`** in the meeting folder, with frontmatter `generated_at`, `source` (`list`, `file`, `server`), `model`, `ran_on` (`this-mac` or the host), `prompt_version`, `source_hash`, `edited`. Written once through the existing safe write; unknown frontmatter keys kept on rewrite. Read, write after a run, save after an edit in the app (sets `edited: true`).
2. **Leftovers.** A temp file left by a quit mid-write is removed the next time that meeting is enhanced. A quit never leaves a partial `enhanced.md`.
3. **`source_hash`** of the notes body and the transcript. `enhanced_status(meeting)`: none, done or out of date. Nothing is regenerated.
4. **Title from the suggestion.** When `title_edited` is false and the notes have no `# ` heading, the suggestion becomes the title and the folder is renamed under the existing title rules. A title typed by hand is never replaced.
5. **Listing.** `MeetingSummary` gains `has_enhanced`. The file moves, renames and goes to the Trash with its folder, so collections need no change.
6. **Settings.** `notes_source` (list with model id, file with path, server with base URL, model and context size; no key), `auto_enhance` (false by default) and `approved_hosts`. Missing in an old `settings.json` reads as defaults.

## Acceptance criteria

- [x] Tests in temp folders: write and read back; `notes.md` byte for byte unchanged after every operation; unknown keys kept; a leftover temp file removed; out of date after a notes edit and after a transcript change, done otherwise; the title applied only when it should be and never over a typed title; a meeting with `enhanced.md` survives a move into a collection and is listed with `has_enhanced`; old settings files load.
- [x] PRD 04's layout and rules list `enhanced.md`.
- [x] `cargo test -p mneme-store`, clippy and fmt pass.

## Manual checks

- [ ] An `enhanced.md` opens cleanly in a plain editor and in Obsidian.

## Result

Built 2026-12-02 on the 041 worktree branch, from `a8affd2` (`feature/037-enhanced-notes`). Only `crates/mneme-store/`, `Cargo.lock` (one line: `sha2` under `mneme-store`, already in the lock for `mneme-transcribe`) and `prds/04-storage.md` changed.

### What was built

- **`enhanced.rs`** (new). `ENHANCED_FILE`; `Store::enhancement_sources(id) -> EnhanceSources { notes, transcript, source_hash }` (read at the start of a run, under one lock; deletes leftover `.enhanced.md.*.tmp`); `Store::write_enhancement(id, &EnhancedRun) -> SavedEnhancement { meeting, title_changed, title_error }`; `Store::enhanced_notes(id) -> Option<EnhancedNotes>`; `Store::save_enhanced_edit(id, body)` (sets `edited: true`; the same body writes nothing); `Store::enhanced_status(id) -> EnhancedStatus::{None, Done, OutOfDate}`; `source_hash(notes, transcript_bytes)`; `NotesSourceKind`, `RanOn`.
- **The file**: frontmatter `generated_at`, `source`, `model`, `ran_on`, `prompt_version` (a `u32`), `source_hash` (`sha256:<hex>` of the notes body's length, the body and the bytes of `transcript.md`), `edited`. Written with the same line-preserving frontmatter code as `notes.md` through `safe_write`, so unknown keys and comments survive edits and re-runs. Missing keys read as `None`; a wrongly typed value is `Error::Frontmatter`, as in `notes.md`.
- **Run rules the store enforces**: a recording meeting is refused (`Error::Recording`) for both the sources and the write. A run does not replace `enhanced.md` with `edited: true`, or one that cannot be parsed, unless `EnhancedRun::replace_edited` (new `Error::EnhancedEdited`; matches the contract's `enhanceMeeting(id, replaceEdited?)`). `NoEnhancedNotes` for an edit with no file.
- **Title**: applied only when `title_edited` is false, `heading_title(notes body)` is `None`, and the tidied suggestion is not empty. Saved as any title change (`title_edited: true`, folder renamed via `apply_pending_rename`); the notes body is untouched. A taken folder name keeps the new title and reports `FolderExists` in `title_error`, as `save_notes` does.
- **Listing**: `MeetingSummary::has_enhanced` (set from `enhanced.md` existing, in `from_notes`), `MeetingSummary::enhanced_path()`.
- **Settings**: `NotesSource` (`List { model_id }`, `File { path }`, `Server { base_url, model, context_tokens }`; JSON `{"kind": ...}` in camelCase, no key field, an `apiKey`/`hasApiKey` sent along is dropped), `auto_enhance`, `approved_hosts` (trimmed, lowercase, deduped), matching `SettingsPatch` fields, and `SettingsStore::approve_host(host)`. Bad values in a patch are `InvalidSetting`; bad values in the file are a warning and the default. An old `settings.json` reads as defaults.
- **PRD 04**: layout, an "Enhanced notes (issue 041)" section, listing and settings lines.

### Verification

| Command | Outcome |
| --- | --- |
| `cargo test -p mneme-store` | All pass: 108 unit (4 new in `enhanced.rs`), 25 new in `tests/enhanced.rs`, 36 in `tests/settings.rs` (9 new), the rest unchanged, 2 doc tests. |
| `cargo clippy -p mneme-store --all-targets -- -D warnings` | Clean. |
| `cargo fmt --all -- --check` | Clean. |
| Break-it, by hand, each reverted | Dropping the `title_edited` check: 7 tests fail (typed title replaced, second run renames, `notes.md` changed). Dropping the heading check: `a_suggestion_leaves_notes_md_alone_when_the_notes_have_a_heading` fails. Writing a marker key into `notes.md` on every write: 5 tests fail, including `notes_md_is_byte_for_byte_unchanged_by_every_operation`. |

### Not verified

- The workspace build and `src-tauri` tests were not run (other lanes are mid-change). The store's public changes are additive: `src-tauri` has no `mneme_store::MeetingSummary` or `Settings` struct literal, and every `SettingsPatch` literal there uses `..SettingsPatch::default()`.
- Manual check: `enhanced.md` in a plain editor and in Obsidian. A test parses the written frontmatter with a real YAML parser (`saphyr`), but nothing was opened in Obsidian.
- A quit in the middle of the write itself is covered by `safe_write`'s own tests, not again here; the leftover test uses a temp file made by hand.

### Follow-ups

- **042 (app)**: `Settings` now serializes `notesSource`, `autoEnhance` and `approvedHosts` straight to the window. The contract's server source also has `hasApiKey`, which only the Keychain knows: add it in the app's DTO. Map `EnhancedStatus` to the contract's `'none' | 'done' | 'outOfDate'` (plus the app's own `running` and `error`), and `has_enhanced` into `dto::MeetingSummary.hasEnhanced`. Call `enhancement_sources` when a run starts and pass its `source_hash` into `EnhancedRun`; pass the user's answer as `replace_edited`; log `title_error`. `enhanced_status` and `enhanced_notes` fail on an `enhanced.md` with broken frontmatter, so the meeting view should not fail with them.
- **040 (enhance)**: `EnhancedRun::suggested_title` expects the text of the model's `# Title` line; `prompt_version` is a `u32`.
- **Decision for Francesco**: a title applied from the suggestion sets `title_edited: true`, which is what makes the folder rename under the existing rules. A side effect is that a `# heading` typed into the notes later no longer retitles that meeting (the 034 rule follows the heading only while the title is unedited or equals the old heading). Telling the two apart would need a new frontmatter key; not done.
- PRD 04's "Done when" still asks for the Obsidian check above.
