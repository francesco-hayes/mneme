# 040: `mneme-enhance`: timeline matching, prompt building, long meetings

Status: done · PRD: [07](../prds/07-enhanced-notes.md) · Lane: enhance · Depends on: — · Owns: `crates/mneme-enhance/` (new), one `members` line in the root `Cargo.toml`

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

- [x] Unit tests: bleed lines dropped (and a real reply that happens to agree kept); copied-transcript output refused; matching for a line that grew across saves, a line edited in the middle, a line typed after the meeting, duplicate lines; prompt building with empty notes, gap markers and no timeline; a meeting that fits in one pass; a two-hour transcript split at pauses within the context size, with notes assigned to the right section; the merge pass; cancel mid-section; title suggestion present and absent.
- [x] The prompt version is exposed for issue 041's frontmatter.
- [x] No dependency on `mneme-llm`, `mneme-chat-client`, `mneme-store` or any network crate.
- [x] `cargo test -p mneme-enhance`, clippy and fmt pass.

## Manual checks

None.

## Result

Done 2026-12-02. New crate `crates/mneme-enhance/`, plain Rust. Its only dependencies are `mneme-core`, `serde` and `serde_json` (`cargo tree` shows nothing else, nothing network-capable). It touches no model, network or disk.

**Built**

- **Model trait** (`model.rs`): `NotesModel { context_tokens(); generate(messages, max_tokens, on_text, cancel) -> Result<String, ModelError> }`. It also defines `ChatMessage`/`Role` and `ModelError::{Cancelled, Failed}`. The adapter owns chat templates, thinking off for Qwen3.5 and real token counts. `fake::FakeModel` (public, for 042 too) replies from a script and streams a word at a time. It checks the cancel flag before each word, records every prompt, and refuses a prompt whose estimate plus `max_tokens` is over its context, so the tests prove the prompts fit.
- **Inputs** (`input.rs`): `MeetingInput { title, date, notes (body, no frontmatter), transcript, timeline }` and `MeetingInput::from_files(..)`. Two string parsers: `parse_transcript` (strict `[hh:mm:ss] Me|Them: text`, skips bad lines the way the store does, stable-sorts by time) and `parse_timeline` (JSON lines, skips bad ones). `NOT_TRANSCRIBED` is the same text as the pipeline's gap marker.
- **Note times** (`timeline.rs`, `note_lines`): the PRD rule (earliest entry equal to the line or a prefix of it, time order, not file order) with two documented refinements. (1) The n-th copy of a duplicate line takes the n-th exact entry when there is one, because the store records one entry per copy typed. (2) An entry with no letter or digit (`-`, `- [ ]`) counts only as an exact match, never as a prefix, so it cannot date every bullet to when the first one was started.
- **Speaker bleed** (`bleed.rs`, `drop_bleed`): a line is dropped when it has at least 4 words and an earlier, kept line from the other speaker starts at most 5 s before it, and the two nearly repeat each other. "Nearly repeat" means the longest common run of words is at least 70% of the longer line, or the line is a fragment of 6 or more words with 90% of it inside the other line. Gap markers are never dropped. The first line is kept. The count dropped is returned (`Enhanced::bleed_dropped`), so the app could suggest headphones.
- **Prompt** (`prompts/notes.md`, `PROMPT_VERSION = 1`, a test checks that the file and the constant agree): adopted from `spikes/037-llm/prompts/v0.md`. System and User are v0 word for word plus one rule explaining `(typed at hh:mm:ss)` after note lines. New: Part user, Merge system and Merge user, for long meetings. The header comment records where the prompt came from. Templates are filled in one pass, so a transcript that contains `{notes}` is not expanded. Timestamps stay the full `[hh:mm:ss]`. I considered shortening them and did not: 037's quality results used this format, and the copy check depends on it.
- **Token estimate** (`tokens.rs`): no tokenizer. The estimate is the larger of 2.4 tokens per whitespace word and (one per non-ASCII character + one per three ASCII characters), plus 8 per message. Calibration: 037 measured about 7,700 words at 16,459–16,915 tokens (about 2.2 per word). 2.4 gives 18,480, about 9% over, and higher still if the 7,700 left out the prefixes. **It over-estimates on purpose.** For prose (notes, instructions, drafts) it is nearly twice the real count, so the merge budget allows `2 × max_output_tokens` per part draft (`DRAFT_ESTIMATE_FACTOR`).
- **Long meetings** (`split.rs`, `split_at_pauses`): the fewest parts that fit the budget. Each cut is made at the longest estimated pause (start gap minus words / 2.5 words per second) among cut points that keep the part between 80% and 120% of an even share and inside the budget. Before any model call, `enhance` computes the worst-case overhead of a part prompt (all the notes, the largest part numbers) and checks that the merge prompt will fit. If not, it returns `ContextTooSmall` without calling the model. Notes go to the part whose time range holds them (a note typed before the first line goes to part 1). Lines with no time (typed after the meeting) go only to the merge pass, which gets the whole notes body as the outline and each part's draft with its `# Title` line removed.
- **Output checks** (`output.rs`): `clean` removes a leading `<think>…</think>` and a code fence around the whole reply. `suggested_title` reads a first `# ` line (a `Title:` prefix and `**` are removed). The checks return errors: `EmptyOutput`; `CopiedTranscript` when at least 3 lines, making up at least a quarter of the reply, are `[hh:mm:ss] Me|Them:` lines or a transcript line of 6 or more words repeated word for word; `MissingSections` or `SectionsOutOfOrder` for Decisions and Action items (a heading at any level, or a bold line). Part drafts are checked for empty and copied output only. Only the final pass is checked for sections.
- **`enhance(input, model, on_state, on_text, cancel)`** and `enhance_with(&EnhanceOptions { max_output_tokens: 2048 }, ..)`. `on_state` receives `Stage::Whole | Part { index (from 1), count } | Merge { count }`. `on_text` receives the whole text of the current pass so far, matching `onEnhanceText`, and starts again from empty at each pass. Cancel is checked before each pass and inside the model, and returns `Cancelled`. The result is `Enhanced { markdown (the `# Title` line kept), title, prompt_version, parts, bleed_dropped }`. Errors: `EnhanceError::{NothingToEnhance, ContextTooSmall, Cancelled, Model, EmptyOutput, CopiedTranscript, MissingSections, SectionsOutOfOrder}`.

**Verification**

| Check | Result |
| --- | --- |
| `cargo test -p mneme-enhance` | 35 unit + 13 integration tests pass. They cover every case in the acceptance criteria. The two-hour test is a made-up 3 × 40-minute meeting at an 18,000-token context: 3 parts cut exactly at the two pauses, every prompt within the context, notes in the right part, the line typed afterwards only in the merge |
| `cargo clippy -p mneme-enhance --all-targets -- -D warnings` | clean |
| `cargo fmt -p mneme-enhance -- --check` | clean |
| Prompt against the spike | `diff` against `spikes/037-llm/prompts/v0.md`: only the added note-time rule differs |
| Break-it checks (one mutation at a time, then restored) | Each one failed at least one test. Wordless prefix allowed → `a_wordless_entry_is_not_a_prefix_of_other_lines`. File order instead of time order → `the_earliest_entry_wins_even_when_it_is_later_in_the_file`. No minimum words for bleed → `a_short_agreeing_reply_is_kept`. Comparing with already-dropped lines → `a_dropped_line_does_not_drop_the_next_one…`. Bleed threshold 70% → 50% → the agreeing-reply and different-things tests. Split ignoring pauses → `cuts_land_on_the_pauses_and_every_part_fits` |

All test text was written for these tests. Nothing came from real meetings.

**Not verified**

- No real model has run any of this. The bleed thresholds (5 s, 4 words, 70% / 90%) were not checked against meeting D from 037. Its lines are not in the repo, and the prompt said not to use them. The Part and Merge prompts have never been run.
- The token estimate is calibrated only on 037's two stated numbers, which are English transcripts. Languages with more tokens per word (German, for example) may come closer to the estimate or go over it. The by-characters floor covers only text with few spaces.
- The copy check's thresholds are a judgment call. A reply that quotes two transcript lines passes. A short reply that is mostly copied fails.

**Follow-ups**

- 042: map `Stage` to `EnhanceState.section`. Show `ContextTooSmall` and the output errors as the run's error. Decide whether the stored `enhanced.md` keeps the `# Title` line (it is kept in `markdown` today). Consider telling the user about headphones when `bleed_dropped` is high. Use `FakeModel` in the app's tests.
- 038 / 042: the adapters render the model's own template and turn Qwen3.5's thinking off. A `count_tokens` on `NotesModel` for the bundled engine would replace the estimate with exact counts.
- 037 part 4 (prompt work): run the Part and Merge prompts. Run the bleed filter on meeting D locally and adjust the thresholds if needed. Measure whether a shorter timestamp, or merging consecutive lines from the same speaker, saves tokens without hurting quality. Any prompt change bumps `PROMPT_VERSION`.
- `MissingSections` fails the run. 042 may prefer one retry before showing the error, because Qwen3.5 4B left the sections out on one 037 meeting.
