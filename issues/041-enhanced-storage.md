# 041: Storage for enhanced notes, out-of-date check, title from the suggestion

Status: todo · PRD: [07](../prds/07-enhanced-notes.md), [04](../prds/04-storage.md) · Lane: store · Depends on: — · Owns: `crates/mneme-store/` (new `enhanced.rs`, the notes-source fields in `settings.rs`, `has_enhanced` in the listing), the enhanced-notes rules in `prds/04-storage.md`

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

- [ ] Tests in temp folders: write and read back; `notes.md` byte for byte unchanged after every operation; unknown keys kept; a leftover temp file removed; out of date after a notes edit and after a transcript change, done otherwise; the title applied only when it should be and never over a typed title; a meeting with `enhanced.md` survives a move into a collection and is listed with `has_enhanced`; old settings files load.
- [ ] PRD 04's layout and rules list `enhanced.md`.
- [ ] `cargo test -p mneme-store`, clippy and fmt pass.

## Manual checks

- [ ] An `enhanced.md` opens cleanly in a plain editor and in Obsidian.

## Result

Not started.
