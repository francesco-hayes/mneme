# PRD 08: Meetings on more than one Mac

Lets one person keep their meetings in a folder that iCloud Drive, Dropbox, Google Drive, OneDrive or Syncthing keeps in step between their Macs, so they can move to another Mac and find every meeting there. Closes the open decision "A meetings folder synced from another Mac" in [known-gaps.md](../docs/known-gaps.md). Proposed issues: 057–064 (renumbered on 2026-12-16: 049–056 went to work that shipped first).

Status: draft, 2026-12-07; updated 2026-12-16. Issue 058 is built. The rest (057, 059–064) is parked since 2026-12-22: search (PRD 09) comes first.

## Problem

People move between a desk Mac and a laptop. Their meetings should be on whichever Mac they open, with nothing to export or copy.

The folders are already plain files, and since 0.3.0 the meetings folder can be anywhere, so pointing it at iCloud Drive or Dropbox "works". It is not safe yet:

- **Recovery can wreck a live recording.** On launch, any meeting marked `recording` is set to interrupted and its transcript is sorted through a rewrite (PRD 04, "Listing and recovery"). If the other Mac is still recording that meeting, the rewrite replaces the file it is appending to, and the lines it writes afterwards are lost.
- **A stale copy overwrites a newer one.** A notes save rewrites the whole `notes.md` and never checks whether the file changed since it was read. A Mac that opens a meeting before the latest version has arrived, and saves, loses the other Mac's edits.
- **Changes made elsewhere do not show.** Home and an open meeting are read once; files that arrive from the other Mac appear only after a relaunch.
- **Provider conflict copies are ignored.** When a provider cannot reconcile two versions it keeps both under another name (`notes 2.md`, `notes (… conflicted copy …).md`). The scan never looks at them, so one version is silently out of sight.
- **Files that are not downloaded vanish.** With iCloud's Optimize Mac Storage, or the online-only mode of Dropbox, Google Drive and OneDrive, a file can be on the Mac as a placeholder only. The launch scan reads every `notes.md`, which can stall while each downloads, and a folder with no readable `notes.md` is skipped, so the meeting is missing from Home.
- **The same meeting can appear twice.** A title changed on each Mac renames the folder on each, and the provider ends up with two folders holding the same meeting id.

These hazards also exist today without any choice by the user: with iCloud's "Desktop & Documents Folders" turned on, the default `~/Documents/Mneme` is already synced.

## Principle: the user's provider moves the files, Mneme stays local

Mneme adds no network code, no accounts and no provider APIs. The provider's own Mac app moves the files; Mneme behaves well in a folder that changes under it and says plainly where meetings go (decided 2026-12-07). The local-only rules in PRD 00 do not change.

## Goals

- Choose a synced folder on each Mac and see the same meetings, folders, notes, transcripts and enhanced notes on each, with the same features.
- Moving to another Mac never loses an edit or a transcript line, provided the files had time to sync.
- Changes that arrive from the other Mac show up without a relaunch.
- A meeting that is not downloaded is still listed, and opens once it downloads.
- Every copy the provider kept is shown, never hidden.
- Settings says which provider syncs the folder and that meetings leave the Mac through it.

## Non-goals

- Mneme talking to a provider or a server to sync: no WebDAV, S3, Google Drive, Dropbox or OneDrive APIs, and no CloudKit.
- Two Macs editing the same meeting at the same time, or merging two versions of a file. People use one Mac at a time (decided 2026-12-07); when two versions exist, both are kept and the user picks.
- Encrypting files inside Mneme, for now (decided 2026-12-16). Encrypted copies could not be opened from a phone, the provider's website, a shared link or an AI chat app that connects to Google Drive or Dropbox, and a lost key would lose the meetings. iCloud users can turn on Advanced Data Protection instead. Encryption can come later as an option when turning on sync; nothing in this PRD stands in its way.
- Syncing settings or models. Each Mac keeps its own `settings.json` and downloads its own models: microphones and shortcuts differ by Mac, and models are gigabytes.
- Sharing meetings with other people, teams, or mobile and web clients.

## Requirements

### This Mac's identity

- On first launch each Mac makes a random device id (a UUID) and keeps it in `settings.json`. It is never derived from hardware.
- The device name shown to the user is the Mac's computer name (System Settings, General, Sharing), read when needed, never stored in meeting files beyond the recording marker below.

### Who is recording

- While a meeting records, its folder holds a hidden `.recording` file: `{"device":"<id>","name":"<computer name>","seen":"<time with UTC offset>"}`. It is written through the safe write at start, rewritten every 30 seconds while recording, and deleted at stop. Frontmatter is not touched for this, so the provider is not given a new `notes.md` every 30 seconds.
- The device id is a random UUID kept as `deviceId` in each Mac's `settings.json`, made the first time Mneme runs (it is not one of the settings the window sees). The name is the Mac's computer name, read with `scutil --get ComputerName`.
- A meeting is recording **on this Mac** when its status is `recording` and its marker names this device, or it has no marker (a meeting from an older version, or one whose marker was lost). A marker that cannot be read counts as another Mac's, already quiet.
- Built in issue 058 (0.8.0-beta.1).
- Launch recovery (PRD 04) applies only to meetings recording on this Mac. A meeting recording on another Mac is never changed by this one: no status change, no transcript sort, no rename, no enhancement, and its notes open read-only.
- Home and the meeting show it as "Recording on MacBook Air". Once its marker is older than five minutes it reads "Recording on MacBook Air, last seen 2 hours ago" and offers **Mark as interrupted**. It asks first ("Only do this if MacBook Air is not still recording.") and then runs the usual recovery here. Nothing marks it interrupted by itself: a Mac that is asleep, offline or slow to sync looks the same as one that crashed, and only the user knows which (decided 2026-12-16).
- Transcript lines the recording Mac wrote but never synced are not lost: when it next syncs, the provider keeps both versions of `transcript.md`, and the meeting offers them as two versions (see "Two versions of a file").
- A Mac that relaunches and finds its own recording already marked interrupted by another Mac leaves it as it is.

### Never overwriting a newer file

- When the app reads `notes.md` or `enhanced.md` for an open meeting, it keeps the SHA-256 of the bytes it read. After each of its own writes, it keeps the hash of what it wrote.
- Before every rewrite of either file (a notes save, a frontmatter change, a title change, an enhanced-notes save), it hashes the file on disk. If that differs from the kept hash, the file changed elsewhere, and the write is not made:
  - With no unsaved edits, the meeting reloads from disk.
  - With unsaved edits, they are written to a new file beside it, `notes (edited on MacBook Air 2026-12-07 0930).md` (or `enhanced (…).md`), through the safe write, and the meeting reloads from disk and shows the two-versions banner below.
- The transcript is only appended to by the Mac recording it, and sorted only by that Mac or by Mark as interrupted, so it needs no check.
- The check and the rename are not atomic. A version that lands in that gap is caught by the provider as a conflict copy, which the next rule shows.

### Changes from the other Mac

- The app watches the meetings folder (FSEvents through the `notify` crate, no network). Changes are gathered for half a second, then Home is listed again and an open meeting whose files changed is handled by the rule above.
- Hidden temp files and the `.recording` marker do not trigger a refresh of an open meeting, only of its status in Home.

### Two versions of a file

- A meeting folder can hold, beside `notes.md`, `transcript.md` and `enhanced.md`, other copies of them: Mneme's own `(edited on …)` files, and the copies providers make. The patterns for each provider live in one list in `mneme-store`, with a test for each, filled in by the spike (issue 057). Expected forms include `notes 2.md`, `notes (Name's conflicted copy 2026-12-07).md`, `notes-MacBook-Air.md` and `notes.sync-conflict-20261207-093012-ABCDEFG.md`.
- The scan reports a count of such copies for each meeting; Home marks the meeting.
- In the meeting, a banner says "There is another version of these notes, from MacBook Air, Dec 7 9:30 AM" (from the file name where it has one, else its modified time), with **Compare**, **Use that version** (it replaces the current file, which goes to the Trash) and **Keep this version** (the copy goes to the Trash). Nothing is merged. Copies of `transcript.md` get the same choice.
- A copy that is not one of these patterns is left alone, as today.

### The same meeting twice

- When two meeting folders hold the same `id`, Home lists the meeting once, from the folder whose `notes.md` was modified last, marked "Two copies".
- Opening it shows a banner with both folder names and **Keep this one**, which moves the other folder to the Trash. Nothing is decided by itself.
- A provider's duplicate of a whole folder (`2026-12-07 0930 Standup 2`) is caught by the same rule, and is not mistaken for a second meeting started in the same minute, because that one has its own id.

### Files that are not downloaded

- The scan checks whether `notes.md` is a placeholder (the `SF_DATALESS` file flag, or iCloud's older `.notes.md.icloud` stub) before reading it, and never reads a placeholder at launch.
- Such a meeting is listed from its folder name (date, start time and title) with the mark "Not downloaded", and its duration, status and enhanced mark unknown.
- Opening it asks the provider to download it, shows "Downloading from iCloud Drive…", and opens when the file is there. After 60 seconds without it, the meeting shows "Could not download this meeting. Check iCloud Drive (or Dropbox…) is signed in and online" with **Try again**.
- Settings suggests the provider's keep-downloaded option for the Mneme folder when it detects a placeholder.

### Saying where meetings go

- Settings, General, Storage, under "Save meetings in", says whether the folder syncs and through what, in one line:
  - "Synced by iCloud Drive. Meetings leave this Mac through Apple. Advanced Data Protection encrypts them so only your devices can read them." (from the folder's ubiquitous-item resource key, which also catches Desktop & Documents in iCloud)
  - "Synced by Dropbox. Meetings leave this Mac through Dropbox." (and the same for Google Drive, OneDrive and others under `~/Library/CloudStorage/<Provider>-<account>`)
  - "Stays on this Mac, unless another app syncs this folder." (anything else: Mneme cannot see Syncthing and similar tools)
- The README's "Nothing leaves your Mac unless you point Mneme at a server" adds "or keep your meetings in a synced folder such as iCloud Drive", and its "Your data" section explains how to use Mneme on two Macs.

### Moving meetings to a new folder

- When the meetings folder changes and the old one holds meetings, the app asks "Move your 42 meetings to the new folder?". The answer is **Move** or **Leave them**; today's behaviour is Leave them.
- Move renames each meeting folder and collection into the new folder when both are on the same volume, and otherwise copies it, checks the copy byte for byte, and moves the original to the Trash. Refused while recording. A name that is taken in the new folder is skipped and reported, never overwritten.
- A move that stops part way leaves every meeting whole in one folder or the other, and listing both folders afterwards finds all of them.

### A second Mac

- First run gets **Use an existing Mneme folder**, beside the model download, so a new Mac points at the synced folder before it makes anything in `~/Documents/Mneme`.
- If the chosen folder holds meetings recording on another Mac, first run says so and goes on.

### Temp files

- The safe write's temp files are hidden and short-lived, but a provider can still copy one to the other Mac. They are deleted only when a meeting is recovered (this Mac's own after a crash, or another Mac's once the user marks it interrupted) and when it is enhanced. Both happen only when no other Mac is writing that meeting, so temp file names keep their old form (decided 2026-12-16, issue 058; this replaces giving them the device id).

## API contract additions

- `MeetingSummary` gains `recordingOn: { name: string; lastSeen: string; stale: boolean } | null` (another Mac only), `downloaded: boolean`, `otherVersions: number` and `copies: number` (folders with the same id, 1 when there is one).
- `Meeting` gains `readOnly: boolean` and `otherVersions: { file: string; from: string | null; modifiedAt: string }[]`.
- New commands: `mark_interrupted(id)`, `use_version(id, file)`, `keep_version(id, file)`, `keep_copy(id, folderPath)`, `download_meeting(id)`, `move_meetings(from, to)`, and `meetings_folder_info()` returning `{ provider: string | null; synced: 'yes' | 'unknown'; placeholders: boolean }`.
- New events: `library-changed` and `meeting-changed-on-disk { id }`.
- The mock API implements all of them, including a second Mac recording and a meeting that is not downloaded.

## Risks

| Risk | Why it matters | Next step |
| --- | --- | --- |
| Providers behave differently | Conflict names, placeholder files and how fast changes arrive differ by provider and macOS version | Spike (057) on iCloud Drive on two real Macs, before the store work. Dropbox is supported but not tested by hand until someone with it can (decided 2026-12-16) |
| Moving Macs before the files arrive | The new Mac shows an old version; the check before writing catches edits, but a recording started there could clash on the folder name | Folder names already get a numeric suffix; Home shows "Not downloaded" and refreshes as files arrive; the README says to wait for the provider to finish |
| An older Mneme on the other Mac | It does not know the recording marker, so it recovers the other Mac's live meeting | Release notes say to update both Macs; frontmatter and unknown files are kept as they are by every version |
| Constant uploads while recording | `transcript.md` changes with every line | One small file; the marker adds a write every 30 s. Measure battery and upload volume in the spike |
| A placeholder check that misses a provider | The scan blocks on a download at launch | Every read already has a size limit; add a time limit to scan reads of files on a File Provider volume |
| The check before writing misses a fast change | Two writes in the same instant | The provider's conflict copy catches it, and the two-versions banner shows it |

## Open decisions for Francesco

| Decision | Default in this draft |
| --- | --- |
| Encryption | Decided 2026-12-16: not encrypted, for now. Files stay plain Markdown so they work on a phone, the web and in AI chat apps that connect to a provider. Settings points iCloud users at Advanced Data Protection; anyone wanting more can put the folder in a Cryptomator vault, which Mneme sees as an ordinary folder. An encrypted option may come later |
| Another Mac's recording that has gone quiet | Decided 2026-12-16: shown with "last seen"; **Mark as interrupted**, confirmed by the user, offered after five minutes; never automatic |
| How long before a recording counts as quiet | Decided 2026-12-16: five minutes, with the marker rewritten every 30 seconds |
| Where unsaved edits go when the file changed elsewhere | A `notes (edited on <Mac> <time>).md` beside it, and the two-versions banner |
| Settings and models | Decided 2026-12-16: per Mac, not synced |
| Which providers are tested by hand before release | Decided 2026-12-16: iCloud Drive and Dropbox are the supported providers. Francesco has only iCloud, so the spike (057) and the manual test (064) run on iCloud Drive; Dropbox is tested by hand when someone with it can, and until then is listed in known-gaps |

## Proposed issues

| # | Issue | Depends on |
| --- | --- | --- |
| 057 | Spike, on two Macs: iCloud Drive (Dropbox, Google Drive and OneDrive if someone has them). Record conflict file and folder names, placeholder flags and how a read of one behaves, how temp-and-rename and per-line appends sync, how long a change takes to arrive, battery and upload volume during a one-hour recording | — |
| 058 | Store: device id in settings, the `.recording` marker, recovery only for this Mac's meetings, read-only for another Mac's, Mark as interrupted. Done in 0.8.0-beta.1, with the window's part of it (the Recording on banner, read-only notes and title, Mark as interrupted) brought forward from 062 | — |
| 059 | Store: hash kept on read and write, check before every rewrite, `(edited on …)` files | — |
| 060 | Store: other versions of a file (provider patterns from 057), the same id in two folders, placeholders listed without reading | 057 |
| 061 | App: folder watching and the two new events, download on open with its time limit, `meetings_folder_info`, move meetings | 058–060 |
| 062 | UI: Recording on another Mac, read-only meetings, two-versions and two-copies banners, Not downloaded, Settings line, Move prompt, first run's existing folder; mock API first | API contract above |
| 063 | Docs: README (where meetings go, using two Macs), PRD 04 recovery rules, scope doc out-of-scope list, known-gaps | 058 |
| 064 | Manual test on two Macs with iCloud Drive, following "Done when"; Dropbox when someone with it can | 061, 062 |

058 and 059 do not depend on the spike and fix the two ways data is lost today, so they can go first.

## Done when

- Unit tests, with temporary folders and no provider: a meeting recording on another device is listed with its device and never recovered, sorted, renamed or written; one with no marker is recovered as today; Mark as interrupted works on a stale one; a rewrite after an outside change writes the `(edited on …)` file and leaves the outside version in place; every provider conflict pattern from the spike is found and no ordinary file is; two folders with one id list once; a placeholder (a file with the flag set, in a test where the platform allows it) is listed without being read; a move that stops part way loses nothing.
- Every screen change works against the mock API in the browser dev server.
- `scripts/audit-local-only.sh` passes unchanged: nothing in this PRD uses the network.
- Manual, on two Macs with iCloud Drive and again with Dropbox: record a meeting on one, quit, open the other and find it with its notes, transcript and enhanced notes; edit on the second, go back to the first and see the edit; start a recording on one and launch the other, which shows "Recording on …" and changes nothing; force-quit mid-recording and Mark as interrupted from the other Mac; edit the same meeting on both while one is offline and get both versions offered; turn on Optimize Mac Storage, evict the folder, and open a meeting that is not downloaded.
