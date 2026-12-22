# PRD 09: Search

Finds a meeting by any word in its title, folder name, notes, enhanced notes or transcript, and opens it at the line that matched. Covers the scope doc's nice-to-have "Basic search" and its "Later index". Proposed issues: 065–069.

Status: draft, 2026-12-22.

## Problem

Home lists meetings by date and title. Most titles say little ("Meeting, Oct 27 2:30 PM"), so finding where something was said means remembering the day, opening meetings one at a time and scrolling their transcripts. The app has no way to look for a word.

## Principle: the folders stay the source of truth

Search reads from an index, and the index holds nothing that is not in the meeting folders. It can be deleted at any time and Mneme builds it again. A problem with the index never stops a recording, a save or opening a meeting (PRD 04, "nothing else may hold data that cannot be rebuilt from them").

## Goals

- One Search page, reachable from every screen, over titles, folder names, notes, enhanced notes and transcripts of all meetings.
- Results as I type, with the lines that matched, and one click to that line in the meeting.
- Edits made in Mneme are found within a few seconds. Edits made in another app are found once Mneme's window has focus again.
- Works with Wi-Fi off and adds no network code.
- A search engine and a place on screen that a local AI can use later without either being replaced (see "Room for a local AI later").

## Non-goals

- Q&A or chat with meetings, embeddings and vectors. Later, in a PRD of its own, on top of this index.
- Matching by meaning, spelling correction, or word forms beyond "starts with".
- Search operators, filters by date, folder or speaker, saved searches. Searching inside one folder may come later, and could then also limit what an assistant reads; for now search covers everything, because people search when they do not know where something is (decided 2026-12-22).
- Find and replace, or a find bar inside one open meeting.
- Searching from the menu bar, or Spotlight integration.
- Languages other than English (v1 is English only). Accents are ignored, so "Jose" finds "José".
- Fixing the open sync issues (PRD 08, 059–064), which are parked.

## Requirements

### What is searched

| Text | Included |
| --- | --- |
| Title | Yes, for every listed meeting |
| Folder name | Yes, for every meeting in the folder (decided 2026-12-22) |
| `notes.md` | The body, not the frontmatter |
| `enhanced.md` | The body, not the frontmatter |
| `transcript.md` | The text of each line, not its time or speaker, read with the transcript parser the app already uses |
| `notes-timeline.jsonl` | No: it repeats the notes, with half-typed lines |

- A meeting this Mac is recording is found by its title and notes. Its transcript is added when it stops, because the transcript stays hidden during a meeting. A meeting another Mac is recording is treated the same way.
- Meetings the scan skips (no readable `notes.md`, a duplicate id) are not searched.

### What matches

- Case and accents are ignored.
- Every word typed must be in the meeting, in any order and anywhere in it: `ana budget` finds a meeting with "Ana" in the title and "budget" in the transcript.
- The name of the folder a meeting is in counts as part of the meeting: `clients budget` finds the meetings in Clients that mention a budget.
- At least one word must be found in the meeting itself. When a folder's name alone holds every word, the folder is shown as one result instead of listing everything in it.
- A word matches from its start: `budg` finds "budget" and "budgets".
- Words in double quotes match as a phrase, in that order: `"next quarter"`. An unclosed quote counts as closed at the end.
- Everything else is plain text. What the user types is never passed on as SQLite's own query syntax, so `C++`, `AND`, `*` or `-` cannot cause an error.
- A search with no letters or digits shows no results and no error.

### Order

- Folders whose name holds every word come first, then meetings. Meetings with every word in the title come first, then the rest. Newest first within each group.
- Within a meeting, matching lines are shown from the notes, then the enhanced notes, then the transcript, each from top to bottom.

### Mockup

Every state of the Search page, drawn with the app's own styles and made-up meetings: [light](09-search-mockup-light.png), [dark](09-search-mockup-dark.png).

### The Search page

- **Search** is the first item in the sidebar, above All meetings, so it is on every screen except first run. It opens a page with one wide field and the results under it. The field has the cursor when the page opens.
- **Command-K** opens the page from any screen, with what was last searched selected. **Command-F** does the same on Home. Command-F does nothing new inside a meeting, so it stays free for a find bar there.
- The field is at the top of the page while searching. Once a local AI can answer questions, asking one moves the question into the page and the field to the bottom, for follow-ups (decided 2026-12-22; variant 3 of [the variants](09-search-page-variants.png)). Until then there is no conversation, so the field stays at the top. It is one component, placed by the page, so that move changes nothing about search.
- Typing shows results as I type. Emptying the field, or Escape, clears them. Escape in an empty field goes back.
- With nothing typed, the page shows the five newest meetings. Earlier searches are not shown, because they are not stored.
- Opening a result and pressing Back returns to the same results, with the same scroll position. Back from the Search page returns to the screen it was opened from. Both hold when the result is the very meeting the search was opened from; today's navigation stack would drop the Search page in that case.
- Search covers every folder.
- Down Arrow moves from the field into the results, and Return in the field opens the first one.

### Results

- One row per meeting: title, date, folder and length, as on Home, with matches in the title highlighted.
- A matching folder is one row above the meetings: its name highlighted and how many meetings it holds. Choosing it shows that folder on Home. In a meeting's row, a matching folder name is highlighted where the row already shows it.
- Under it, up to three matching lines with the words highlighted, each labeled **Notes**, **Enhanced**, or the speaker and time (**Them 12:04**). A long line is cut around the match. When there are more, "9 more matches" follows.
- A count above the list: "12 meetings". The first 100 meetings are shown; past that it says "Showing the first 100 of 240 meetings".
- No results: "No meetings match “budget”".
- While the index is being built, results so far are shown with "Indexing meetings, 120 of 400…", and the list updates as it goes.

### Opening at the match

- Clicking the row opens the meeting as Home does.
- Clicking a transcript line opens the meeting with the transcript pane open, scrolled to that line and marked.
- Clicking a notes or enhanced line opens that side, scrolled to the line and marked. The cursor is not moved into the editor, so a stray key does not change the notes.
- The mark fades after a moment. With Reduce Motion on, it disappears without fading.
- If the file changed since it was indexed and the line is no longer there, the meeting opens at the top of that side. No error is shown.

### The index

- SQLite with FTS5, in a new crate, `mneme-search`, through `rusqlite` with its bundled SQLite (its build turns FTS5 on). No system SQLite is used, so the version is the same on every Mac.
- One file, `search.sqlite`, in the app data folder. Never in the meetings folder: a sync provider copying a live database can corrupt it, and each Mac can build its own.
- It belongs to one meetings folder and records which. When Settings changes the meetings folder, it is emptied and built again.
- One row per meeting with five searchable columns: title, folder, notes, enhanced and transcript. Asking for every word anywhere in the meeting is then one query. The matching lines are found from FTS5's `highlight()` on the meetings shown, so they always agree with what matched.
- It records its own schema version. A different version, or a file that cannot be opened or fails its check, is deleted and built again, and the log says so. There are no migrations.
- The tokenizer is `unicode61` with accents removed. No stemming: "starts with" covers plurals, and a stemmer makes some highlights hard to explain.

### Keeping it up to date

- For each meeting file the index keeps its size, modified time and SHA-256. A refresh reads only files whose size or modified time changed, and re-indexes only those whose hash changed.
- A refresh runs:
  - at launch, after recovery;
  - when the window gets focus back, with the read of the list that already happens then;
  - for one meeting, after Mneme changes it: a notes or enhanced-notes save, a title change, a move, a folder renamed or deleted, a finished enhancement, a stop, Mark as interrupted. Saves close together count as one.
- Meetings that are gone are removed from the index. A meeting deleted in Mneme is removed at once.
- A file that is not downloaded (the `SF_DATALESS` flag) is never read for the index, so building it does not make iCloud download every transcript. What the index already had for it stays.
- All of this runs on one background thread at low priority. No command waits for it, and a search during a build uses what is there.
- A file that cannot be read is logged and skipped, and the rest of the meeting is still searched.

### Room for a local AI later

Later, people will ask a local AI about their meetings, and it will find the passages that answer them (retrieval-augmented generation). That is a separate PRD. This one only makes sure nothing here has to be undone for it:

- **The engine is separate from the screen.** `mneme-search` knows nothing about Tauri, the window or how results are drawn. The app's `search` command is one caller; an assistant is another.
- **Matching and order are options of the engine**, not fixed rules. Matching is every word (the search screen) or any word (a question such as "what did Ana say about the budget?" would fail the first). Order is title then newest (the search screen) or FTS5's `bm25()` relevance (an assistant reads only a few passages, so the best must come first). Both of each are built and tested in the crate; the window only gets the first of each.
- **Every match says exactly where it came from:** meeting id, source and line. An answer's sources are the same links as search results, opened the same way.
- **What comes later fits in the same file.** Short passages and their embeddings become extra tables. The schema version changes, the index is rebuilt from the folders, and no meeting file changes.
- **The Search page is where answers will appear**, above the meetings they came from, so search does not move when they arrive.

**Search or question** (Francesco likes this as a first step, 2026-12-22; to be revisited with the assistant; [drawn here](09-search-or-ask.png)). One field takes both. Search results appear on every key, as in this PRD, and nothing is sent to a model while typing. An **Ask** row sits above the results. The highlighted row is what Return does: the first result, or Ask when nothing matches, which is what most full questions give. Command-Return always asks. Asking moves the question into the page and the field to the bottom; **New search** goes back.

A mistyped word also matches nothing, so Ask should be highlighted on its own only from three words up (proposed).

**Where this is heading** (Francesco, 2026-12-22): search and asking become one, with the assistant replacing standard search, if it is quick enough. Speed decides it, so measure on the slowest supported Mac, with the model not yet loaded and already loaded: the time until the right meetings show, and the time until the first words of an answer. Finding meetings by meaning and writing an answer are separate steps, so the first could replace word search even if the second stays slow. Until those numbers exist, word search stays as it is.

**To look at again when the assistant is designed** (raised by Francesco on 2026-12-22): a search bar at the bottom of every screen instead of a sidebar item, variant 4 of [the variants](09-search-page-variants.png). It suits a chat best. It has to share that edge with the recording bar and must not cover the notes.

Not decided here: the embedding model, how passages are cut, which model answers, and what a conversation looks like.

### Privacy

- The index is a second copy of what meetings say, on this Mac, outside the meetings folder. The README's "Your data" section says so, says where it is, and says it is safe to delete.
- Its file can be read only by the user (mode 0600), and FTS5's `secure-delete` option and SQLite's `secure_delete` are on, so the text of a deleted meeting does not stay behind in the file.
- It is excluded from Time Machine, because it can be rebuilt.
- What is searched for is not stored or logged.

### Speed

Targets, measured with a benchmark in the style of `crates/mneme-store/examples/list_bench.rs`, on 500 made-up one-hour meetings:

| What | Target |
| --- | --- |
| Results after the last key | Under 100 ms |
| Refresh when nothing changed | Under 200 ms |
| First build | Under 30 s, without slowing a live transcription |

These are goals, not measurements. Issue 065 replaces them with real numbers.

## API contract additions

```ts
export interface TextRange { start: number; end: number } // UTF-16 offsets into the text beside it
export interface SearchMatch { source: 'notes' | 'enhanced' | 'transcript'; line: number; text: string; ranges: TextRange[]; t?: string; speaker?: 'Me' | 'Them' }
export interface SearchHit { meeting: MeetingSummary; titleRanges: TextRange[]; collectionRanges: TextRange[]; matches: SearchMatch[]; matchCount: number }
export interface FolderHit { name: string; ranges: TextRange[]; meetingCount: number }
export interface SearchResults { folders: FolderHit[]; hits: SearchHit[]; total: number }
export interface SearchIndexState { status: 'building' | 'ready' | 'error'; done: number; total: number }

search(query: string): Promise<SearchResults>;
getSearchIndexState(): Promise<SearchIndexState>;
onSearchIndexState(cb: (s: SearchIndexState) => void): () => void;
```

- `line` counts from 0: a line of the body for notes and enhanced notes, an index into `getTranscript` for the transcript.
- Highlights are ranges, never HTML, so meeting text cannot become markup.
- A `search` route is added, and the `meeting` route gains an optional place to open at: `at?: { source, line }`.
- An answer that arrives after a newer search was sent is dropped by the window.
- The mock API searches its seeded meetings with the same matching rules.

## Risks

| Risk | Why it matters | Next step |
| --- | --- | --- |
| `highlight()` on long transcripts | It returns the whole column, for up to 100 meetings per search | Measure in 065. If it is slow, get lines for the first 20 results and the rest as they scroll into view |
| Every short prefix matches a lot | One letter matches nearly every meeting | Measure in 065; FTS5's `prefix` indexes help for one to three letters, at the cost of a larger file |
| A second SQLite or C library in the build | Two copies of ggml already needed care (PRD 07) | Nothing in `Cargo.lock` uses SQLite today. Check again when `rusqlite` is added |
| App size and build time | Bundled SQLite is compiled from C | Record both before and after in 065 |
| Modified times that do not change | A sync provider can restore an old time with new contents | Size is checked too; a full check by hash can run at launch if this is ever seen |

## Decisions for Francesco

| Decision | Default in this draft |
| --- | --- |
| Order of results | Decided 2026-12-22: title matches first, then newest first. The alternative was FTS5's relevance score, which favours meetings that repeat a word and is harder to predict |
| Where search lives | Decided 2026-12-22: a Search page, opened from the sidebar or with Command-K, with its field at the top for search and at the bottom once a conversation starts. Chosen from [four positions](09-search-positions.png). A field in the sidebar is too narrow for a question; a pop-up closes when a result opens. The bottom bar is to be looked at again with the assistant |
| Opening at the matching line | Decided 2026-12-22: in the first version (issue 068) |
| Searching inside one folder | Decided 2026-12-22: not now; folder names are searched instead |
| Search or question in one field, once there is an assistant | To revisit with the assistant's PRD. The aim is one search, run by the assistant, if it is quick enough: see "Room for a local AI later" |

## Proposed issues

| # | Issue | Depends on |
| --- | --- | --- |
| 065 | `mneme-search` crate: schema, both ways of matching and both orders, highlights, rebuild on a bad file, benchmark with real numbers | — |
| 066 | App: reading the meetings into the index, every refresh trigger, `search` and the index state, changing the meetings folder | 065 |
| 067 | UI: the Search page and its sidebar item, shortcuts, Back, results, empty and indexing states; mock API first | API contract above |
| 068 | Opening at the match: transcript pane, notes and enhanced notes | 067 |
| 069 | Docs and manual test: README, PRD 04, scope doc, known-gaps | 066–068 |

065 and 067 share no files and can be built at the same time.

## Done when

- Unit tests cover every matching rule and both orders, including text that looks like SQLite query syntax; an edit made outside the app; a deleted, renamed and moved meeting; a renamed folder; a folder name alone and with another word; a changed meetings folder; a corrupt index and one from another version, both rebuilt; a meeting that is recording; and a file flagged as not downloaded, which is not read.
- A test deletes the index, rebuilds it and gets the same results.
- Every screen change works against the mock API in the browser dev server, with the keyboard alone.
- `scripts/audit-local-only.sh` passes unchanged.
- Manual, on Francesco's real meetings with Wi-Fi off: find a meeting by a word only the other side said, and open it at that line; edit a note in another editor, come back to Mneme and find the new word; delete `search.sqlite`, relaunch, and search again.
