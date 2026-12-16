# PRD 04: Storage

Covers build step 4, the "Storing meetings" section, the gap "Incremental saves", and settings persistence for MVP feature 5. Issues: 010–014, 026, 036; 041 adds the files of enhanced notes (PRD 07).

## Problem

Meetings must be plain files the user owns, readable in any editor, and safe against a crash mid-meeting. The folders are the source of truth; nothing else may hold data that cannot be rebuilt from them.

## Goals

- One folder per meeting holding `notes.md`, `transcript.md` and `notes-timeline.jsonl`, and `enhanced.md` once the meeting is enhanced.
- A forced quit mid-meeting loses seconds, not the meeting.
- The Home list comes from scanning folders and reading frontmatter.
- App settings persist across restarts.

## Non-goals

- SQLite, full-text search, vectors. Later, as a rebuildable index.
- A `transcript.jsonl` sidecar with word timings.
- Stored audio.

## Requirements

### Layout

```
~/Documents/Mneme/
  2026-10-27 0930 Standup/
    notes.md               frontmatter + my notes
    transcript.md          [00:01:23] Them: ...
    notes-timeline.jsonl   {"t":"00:04:12","text":"- ask Ana about the API"}
    enhanced.md            frontmatter + enhanced notes (issue 041), once enhanced
  2026-10-27 1430 Meeting/  default title kept
  Acme/                     a collection (issue 036)
    2026-10-28 1000 Kickoff/
```

### Collections (issue 036)

- A collection is a folder of meeting folders directly in the root; the app calls it a folder. One level only.
- A root subfolder with a `notes.md` is a meeting. A hidden one is skipped. One with no `notes.md` whose name starts `YYYY-MM-DD HHMM ` is a meeting folder a crash left behind (a warning). Any other is a collection, and its direct subfolders are read as meetings.
- Collection names follow the title rules for folder names; empty, date-like and taken names are refused.
- Moving a meeting renames its folder into another parent, keeping its name. Refused while it records or onto a taken name. Renaming or deleting (to the Trash) a collection is refused while a meeting in it records.

### Folder names

- `YYYY-MM-DD HHMM Title`, from the local start time.
- A meeting that keeps its default title uses `Meeting` as the title part. The title shown in the app (for example "Meeting, Oct 27 2:30 PM") lives in frontmatter.
- Characters that are unsafe in file names are removed from the title part; an empty result falls back to `Meeting`.
- The folder is renamed when the title changes, but never while recording. A rename requested during recording is applied at stop.
- If the target name already exists, the rename fails with a clear error and nothing changes.
- A new meeting whose folder name is taken (a second meeting started in the same minute) gets a numeric suffix: `2026-10-27 1430 Meeting 2`. The lowest free number is used, up to 999; creating a meeting does not fail on a name clash short of that bound. The suffix is part of the folder name only, not the title.

### Frontmatter (`notes.md`)

| Key | Value |
| --- | --- |
| `id` | Stable unique id. Never changes; the folder name is not the id. |
| `title` | Display title. |
| `title_edited` | `false` until the user changes the title. Decides whether the folder uses `Meeting`. |
| `date` | Start time with UTC offset. |
| `duration` | Seconds; empty while recording. |
| `status` | `recording`, `complete` or `interrupted`. |
| `model`, `language` | What transcribed this meeting. |

Unknown keys are kept on rewrite, so hand edits and future versions survive.

### Transcript

- Strict lines: `[hh:mm:ss] Me: text` or `[hh:mm:ss] Them: text`. One line per segment; newlines inside text become spaces.
- Each line is appended and flushed as it arrives.
- At stop the file is sorted by timestamp (stable, so equal timestamps keep arrival order) through a safe write.
- A parser returns lines in order and skips malformed ones without failing.

### Notes

- Saves go through a temp file and rename in the same folder, so a crash never leaves a half-written `notes.md`.
- Saving the body never loses frontmatter, and updating frontmatter never touches the body.

### Note timeline

- While recording, each notes save appends one JSON line per changed or added line: `{"t":"hh:mm:ss","text":"..."}`, with meeting time on the transcript's clock.
- Append-only. It is a record of what was typed when, not a pointer into `notes.md`.
- The text is the trimmed line. A line that grows across autosaves is recorded once per saved state (`- ask`, `- ask Ana`, …), so entries can repeat a prefix; the earliest entry for a text is when it was first typed. Entries carry no link to the text they replaced (decided 2026-11-12).
- Nothing reads it in v1.

### Enhanced notes (issue 041)

- `enhanced.md` sits beside `notes.md` and is written only by enhancement. Enhancement never writes the notes body; the one change it can make to `notes.md` is the title below.
- Frontmatter, in this order:

  | Key | Value |
  | --- | --- |
  | `generated_at` | When the run finished, with UTC offset, quoted like `date`. |
  | `source` | `list`, `file` or `server`. |
  | `model` | Catalog id, model file name, or the server's model name. |
  | `ran_on` | `this-mac`, or the server's host. |
  | `prompt_version` | Whole number. |
  | `source_hash` | `sha256:` and 64 hex digits: SHA-256 of the notes body's length (8 bytes, big-endian), the notes body (no frontmatter) and the bytes of `transcript.md`. |
  | `edited` | `false` after a run; `true` once changed in the app. |

- Written in one piece through the safe write, after a run and after each edit in the app. A quit leaves the old file or the new one; a leftover temp file (`.enhanced.md.<pid>-<n>.tmp`) is deleted the next time that meeting is enhanced.
- Unknown keys and comments are kept on every rewrite, as in `notes.md`. A key that is missing reads as unknown (`edited` as `false`); a key with a value of the wrong kind is an error.
- A run does not replace a file with `edited: true`, or one whose frontmatter cannot be read, unless the user agreed to replace it. Saving an edit sets `edited: true`; saving the same text writes nothing.
- Status: none (no file), done (`source_hash` matches the notes body and transcript now), or out of date (it does not, or there is none). The hash is the one taken when the run started, so notes typed during a run make the result out of date. Nothing is regenerated by itself. A title change is not a change to the notes.
- Title: when `title_edited` is false and the notes have no `# ` heading, the title the model suggested becomes the title, under the usual rules: tidied to one line, `title_edited: true`, folder renamed (a taken name keeps the folder and reports it). A title typed by hand or taken from a heading is never replaced, and a meeting named this way is not renamed by a later run.
- A meeting that is recording is never enhanced: reading its sources and writing `enhanced.md` are refused.
- The file moves, is renamed and goes to the Trash with its folder.

### Listing and recovery

- List meetings by scanning the root and its collections, newest first, returning id, title, date, duration, status and whether the folder has an `enhanced.md`. Folders without a readable `notes.md` are skipped. Fine for hundreds of meetings.
- Look up a meeting by id.
- On launch, any meeting still marked `recording` is set to `interrupted`, its transcript is sorted, and its duration is set from the last transcript timestamp. Since issue 058 this applies only to meetings this Mac was recording: a recording meeting's folder holds a hidden `.recording` marker naming the Mac recording it, and one whose marker names another Mac is left alone and read-only until that Mac finishes it or the user marks it interrupted (PRD 08, "Who is recording").

### Settings

`settings.json` in the app data folder, saved through a safe write: default model id, language (always `en` in v1; nothing in the UI changes it), global shortcut (none by default), meetings root, spellcheck, microphone, and for enhanced notes (issue 041): the notes source (`{"kind": "list", "modelId"}`, `{"kind": "file", "path"}` with an absolute path, or `{"kind": "server", "baseUrl", "model", "contextTokens"}`; none by default), `autoEnhance` (false by default) and `approvedHosts` (trimmed, lowercase, each once; empty by default). A server's API key is never in the file: the source has no field for one and drops one sent with it. Missing or corrupt file falls back to defaults without crashing; a file from before a setting existed reads as that setting's default.

## Done when

- Unit tests cover every rule above using temporary folders, including a simulated crash (process stops between appends) and recovery.
- Files written by Mneme open cleanly in a plain editor and in Obsidian.
- Manual: forced quit mid-meeting, relaunch, the meeting is listed as interrupted with its transcript up to the last seconds.
