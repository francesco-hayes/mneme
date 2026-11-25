# 040: `mneme-enhance`: timeline matching, prompt building, long meetings

Status: todo · PRD: [07](../prds/07-enhanced-notes.md) · Lane: enhance · Depends on: — · Owns: `crates/mneme-enhance/` (new), one `members` line in the root `Cargo.toml`

## Goal

Everything between a meeting's files and a model call, as plain Rust with no model in the loop: match note lines to meeting time, build the prompt, split a long meeting and merge it back, check the output. Fully unit tested against a fake engine.

## Scope

1. **`NotesModel` trait** with the fake used by every test: context size in tokens, and generate from chat messages with streamed text and a cancel flag. The bundled engine (038) and the server client (039) get adapters to it in issue 042.
2. **Timeline matching.** A note line's time is the earliest `notes-timeline.jsonl` entry whose text equals the final line or is a prefix of it. Lines typed after the meeting have no time.
3. **Prompt building.** Notes body without frontmatter, each line's time, the transcript as `[hh:mm:ss] Me|Them: text` with gap markers kept, the title and date. Drop a line that nearly repeats the other speaker's line within a few seconds (speaker bleed), keeping the first: in 037 a meeting where a third of the lines were bled made Qwen3.5 4B copy the transcript instead of writing notes. Token counts run about 27,000 an hour (037), so consider a shorter timestamp. The prompt text lives in one file in the crate with a version number. Starts from a placeholder; issue 037's draft replaces it when ready.
4. **Long meetings.** A token estimate; one pass when it fits the context size with room for the output. Otherwise split the transcript into time sections at pauses, enhance each with the notes typed during it, then a final pass merges them and writes decisions and action items.
5. **Output checks.** The suggested title from a first `# Title` line; the result has the Decisions and Action items sections in order; an empty result is an error; output that copies transcript lines (`[hh:mm:ss] Me:` patterns) is a failed run with its own error.
6. **`enhance(meeting_input, model, on_state, on_text, cancel)`**: the whole run, reporting section index and count, returning the Markdown and the title suggestion. Reads nothing from disk; issue 042 passes the files in.

## Acceptance criteria

- [ ] Unit tests: bleed lines dropped (and a real reply that happens to agree kept); copied-transcript output refused; matching for a line that grew across saves, a line edited in the middle, a line typed after the meeting, duplicate lines; prompt building with empty notes, gap markers and no timeline; a meeting that fits in one pass; a two-hour transcript split at pauses within the context size, with notes assigned to the right section; the merge pass; cancel mid-section; title suggestion present and absent.
- [ ] The prompt version is exposed for issue 041's frontmatter.
- [ ] No dependency on `mneme-llm`, `mneme-chat-client`, `mneme-store` or any network crate.
- [ ] `cargo test -p mneme-enhance`, clippy and fmt pass.

## Manual checks

None.

## Result

Not started.
