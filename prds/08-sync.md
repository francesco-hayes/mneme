# PRD 08: Meetings on more than one Mac, encrypted

Lets one person use Mneme on more than one Mac and find every meeting on each. The user's own provider (iCloud Drive, Dropbox, Google Drive, OneDrive, Syncthing) moves the files, but it only ever gets encrypted copies: the plain Markdown stays on the Macs. Closes the open decision "A meetings folder synced from another Mac" in [known-gaps.md](../docs/known-gaps.md). Proposed issues: 057–065.

Status: draft, 2026-12-16.

## Problem

People move between a desk Mac and a laptop. Their meetings should be on whichever Mac they open, with nothing to export or copy, and the company that moves the files should not be able to read them.

Since 0.3.0 the meetings folder can be anywhere, so pointing it at iCloud Drive or Dropbox "works" today. It has two problems:

- **The provider can read every meeting**, and the folder names alone (`2026-12-07 0930 Acme acquisition call`) say who was met and when.
- **It is not safe.** On launch, recovery rewrites any meeting marked `recording`, including one another Mac is still recording. A notes save never checks whether the file changed since it was read, so a Mac with an old copy overwrites a newer one. Changes from the other Mac only show after a relaunch, provider conflict copies are never looked at, files the provider has not downloaded make meetings vanish from Home, and a title changed on each Mac leaves two folders for one meeting.

These already happen without any choice by the user: with iCloud's "Desktop & Documents Folders" turned on, the default `~/Documents/Mneme` is synced, in plain text.

## Principle: plain on the Mac, encrypted everywhere else

- The meetings folder stays plain Markdown on each Mac, so the files still open in any editor, Obsidian and grep.
- What leaves the Mac goes through the user's provider, as encrypted files only. Mneme opens no network connection for this, talks to no provider API, and has no accounts. The local-only rules in PRD 00 do not change.
- The key is the user's. Mneme cannot recover it, and says so before sync is turned on.
- Files are in the standard [age](https://age-encryption.org) format, so the user can decrypt any of them without Mneme, with their key and the `age` command-line tool.

Decided 2026-12-16; replaces "Mneme adds no sync code" of 2026-12-07.

## What it protects, and what it does not

| | |
| --- | --- |
| Protected | The content of notes, transcripts, enhanced notes and the note timeline; meeting titles, dates, durations and folder names; collection names. From the provider, anyone who gets into the provider account, and anyone the provider shares the files with. |
| Visible to the provider | That this is a Mneme sync folder, how many meetings there are, roughly how long each file is, and when files change (so when meetings happen). |
| Tampering | A file the provider or anyone else writes into the sync folder is refused unless it was made with the key. Putting back an older copy of a meeting is not detected as an attack: it looks like an edit from another Mac and is handled as one. |
| Not covered | Each Mac's plain meetings folder (FileVault protects it at rest), an unlocked Mac, and the recovery key itself. |

## Goals

- Turn sync on, on each Mac, and see the same meetings, collections, notes, transcripts and enhanced notes on each, with the same features.
- The provider only ever gets encrypted files with meaningless names.
- Moving to another Mac never loses an edit or a transcript line, provided the files had time to sync.
- Changes from the other Mac appear without a relaunch.
- When two versions of something exist, both are kept and the user picks. Nothing is merged and nothing is lost silently.
- Settings always says whether sync is on, where the encrypted copy goes, and when it last finished.

## Non-goals

- Mneme talking to a provider or a server: no WebDAV, S3, Google Drive, Dropbox or OneDrive APIs, and no CloudKit.
- Two Macs editing the same meeting at the same time, or merging two versions of a file. People use one Mac at a time (decided 2026-12-07).
- Syncing settings or models. Each Mac keeps its own `settings.json` and downloads its own models (decided 2026-12-16).
- Changing the key or removing a Mac's access. A lost Mac keeps the key in its Keychain, behind its login password and FileVault. Making a new key and re-encrypting everything comes later.
- Sharing meetings with other people, or mobile and web clients.
- Syncing a plain meetings folder through a provider. People can still choose a folder inside iCloud Drive as they can today; Settings warns that the provider can read it (see "Saying where meetings go").

## Requirements

### Two folders

| Folder | What it is | Where |
| --- | --- | --- |
| Meetings folder | Plain Markdown, as today (PRD 04). Everything in the app reads and writes this folder only. | On this Mac, anywhere outside a synced location; `~/Documents/Mneme` by default |
| Sync folder | Encrypted copies of every meeting. Only the sync step reads and writes it. | `Mneme Sync` inside a folder the provider syncs, chosen when sync is turned on |

- The sync folder is set in `settings.json` (`syncFolder`, none by default), per Mac.
- If the meetings folder is itself in a synced location (iCloud Drive, including Desktop & Documents, or anything under `~/Library/CloudStorage`), turning on sync is refused until it is moved: the provider would otherwise get the plain copy too. Settings offers to move it, to `~/Mneme` by default (see "Moving meetings").

### The key

- Turning on sync on the first Mac makes one age X25519 identity: the key. It is stored in this Mac's login Keychain as a generic password (service `app.mneme.desktop.sync`), not synchronizable, readable by Mneme only.
- The key is shown once, as its standard text form (`AGE-SECRET-KEY-1…`), titled **Recovery key**, with **Copy** and **Save to File…**, and this text: "You need this key to use your meetings on another Mac, and to get them back if you lose every Mac. Keep it in your password manager. Mneme cannot recover it." Sync starts only after the user confirms they saved it.
- Settings has **Show Recovery Key**, which asks for the Mac's login password first (LocalAuthentication).
- The public half of the key is never written to the sync folder. Since an age file can only be made with the public key, and the public key is only known to holders of the key, a file that decrypts was written by a Mac with the key.
- `vault.json` in the sync folder holds `{"format": 1, "check": "<base64>"}`: an HMAC-SHA256 of the text `mneme sync key check`, keyed by an HKDF of the key. A pasted key is accepted only if it gives the same check.

### Sync folder layout

```
<provider folder>/Mneme Sync/
  vault.json                    format and key check; not encrypted
  collections.age               the collection names, so empty ones sync too
  meetings/
    <meeting id>/               the meeting's UUID; never its title or date
      meta.age                  id, folder name, collection, and a MAC of each file below
      notes.md.age
      transcript.md.age
      notes-timeline.jsonl.age
      enhanced.md.age           once enhanced
      recording.age             only while recording: device id, Mac name, last seen
```

- Each `.age` file is the whole plain file encrypted to the key. They are rewritten whole through a safe write (temp file and rename in the same folder), never appended to.
- `meta.age` binds each file to its meeting: it holds an HMAC, keyed from the key, of each file's name, the meeting id and the file's ciphertext, and its id must match its folder's name. Files cannot be swapped between meetings.
- A changed file is written first and `meta.age` after it. The provider can deliver them apart, so a file that does not match `meta.age` is skipped and tried again at the next pass.
- A file that does not decrypt, or still does not match after ten minutes, is never applied. The meeting shows "Could not read the encrypted copy of this meeting" and the local copy is left alone.

### This Mac's identity

- On first launch each Mac makes a random device id (a UUID) and keeps it in `settings.json`. It is never derived from hardware.
- The Mac's name shown to the user is its computer name (System Settings, General, Sharing), read when needed.

### The sync step

The sync step copies changes between the meetings folder and the sync folder. It runs at launch, two seconds after a change in either folder (FSEvents through the `notify` crate), every five minutes as a backstop, and on **Sync Now**. It goes through the store's locks, so it never writes a file the app is writing.

For each file of each meeting it compares three things: the hash of the plain file as it was when this Mac last synced it (kept per Mac in `sync-state.json` in the app data folder), the local file now, and the encrypted file now (its ciphertext hash, so nothing is decrypted unless it changed).

| Local since last sync | Encrypted copy since last sync | Then |
| --- | --- | --- |
| Same | Same | Nothing |
| Changed | Same | Encrypt the local file and write it to the sync folder |
| Same | Changed | Decrypt it and write it to the meetings folder through the safe write |
| Changed | Changed | If the two are the same text, record it. If not, keep both: the local file stays, the other version is written beside it as `notes (from MacBook Air 2026-12-16 0930).md`, and nothing more is synced for that file until the user picks (see "Two versions") |

For whole meetings:

- **New on the other Mac** (in the sync folder, never synced here): copied in. A local folder name that is taken gets a numeric suffix, as in PRD 04.
- **New here**: copied out.
- **Renamed or moved to another collection** (`meta.age` changed): the local folder is renamed or moved to match, unless it is recording here. A taken name keeps the folder and reports it.
- **Deleted on the other Mac** (synced before, now missing from the sync folder): the local copy goes to the Trash if it has not changed since the last sync. If it has, it is kept and copied out again, with "Deleted on another Mac; kept here because it changed since".
- **Deleted here** (moved to the Trash in Mneme or Finder): its encrypted folder is deleted if it has not changed since the last sync. If it has, the other Mac's version is copied back in, with a note saying so.
- **Without a `sync-state.json`** (a Mac joining, or the file lost): nothing counts as deleted. Meetings in both places with the same text are recorded; ones that differ keep both versions.

Safety:

- If the sync folder or `vault.json` is missing or cannot be read (provider signed out, drive unmounted), sync pauses and says so. A missing sync folder never means "everything was deleted".
- If one pass would move more than five meetings to the Trash, it stops before doing so and asks.
- Local deletions always go to the Trash, never deleted outright.

### While recording

- The Mac recording writes `recording.age` at start, rewrites it every 30 seconds, and deletes it at stop.
- It copies `transcript.md` and the note timeline out every 60 seconds and at stop, and `notes.md` after each save. A Mac that crashes mid-meeting has left the other Mac all but its last minute.
- On another Mac, a meeting with a `recording.age` from a different device is recording **elsewhere**. It is copied in and shown as "Recording on MacBook Air", read-only: no edits, no enhancement, no rename, and launch recovery (PRD 04) never touches it. Nothing of it is copied out from this Mac.
- Once `recording.age` is more than five minutes old, the meeting reads "Recording on MacBook Air, last seen 2 hours ago" and offers **Mark as interrupted**, which asks first, runs the usual recovery here and syncs the result. Nothing marks it interrupted by itself: an asleep or offline Mac looks the same as one that crashed.
- A Mac that relaunches and finds its own recording marked interrupted by another Mac leaves it as it is.

### Never overwriting a newer file

The sync step can change a file under a meeting that is open in the app. So the app keeps the SHA-256 of `notes.md` and `enhanced.md` as it read or last wrote them, and before every rewrite (a notes save, a frontmatter change, a title change, an enhanced-notes save) it hashes the file on disk:

- Same: write as usual.
- Changed, and no unsaved edits: reload from disk.
- Changed, with unsaved edits: write them beside it as `notes (edited on MacBook Air 2026-12-16 0930).md` and reload from disk, with the two-versions banner.

This also covers files changed in another editor.

### Two versions

- A meeting folder can hold copies of its files: Mneme's own `(from …)` and `(edited on …)` files, and, in the sync folder, copies the provider made when it could not reconcile two versions. Provider patterns live in one list, with a test for each, filled in by the spike (057). Provider copies in the sync folder are decrypted, checked like any other file, and become `(from …)` files locally.
- Home marks a meeting that has other versions.
- In the meeting, a banner says "There is another version of these notes, from MacBook Air, Dec 16 9:30 AM", with **Compare**, **Use that version** (the current file goes to the Trash) and **Keep this version** (the other goes to the Trash). The result syncs as an ordinary change.
- A provider's duplicate of a whole encrypted folder (`<id> 2`) is matched to its meeting by the id in `meta.age` and handled the same way.

### Files the provider has not downloaded

- Before reading an encrypted file, the sync step checks whether it is a placeholder (the `SF_DATALESS` file flag, or iCloud's older `.name.icloud` stub). A placeholder is never treated as missing or deleted: the step asks the provider to download it, skips that file in this pass, and tries again in the next.
- Settings shows "Waiting for iCloud Drive to download 3 meetings" while any are pending, and suggests the provider's keep-downloaded option for the sync folder.
- The meetings folder is local and plain, so Home and the app never wait for a download.

### Turning sync on, joining, turning it off

- **First Mac:** Settings, General, Sync, **Turn On Sync…**: choose a folder the provider syncs, check the meetings folder is not in a synced location, make the key, show the recovery key, then copy every meeting out. Progress shows as "Encrypting 12 of 42 meetings".
- **Another Mac:** **Turn On Sync…**, choose the same provider folder. Mneme finds `Mneme Sync` there and asks for the recovery key, checks it against `vault.json`, stores it in this Mac's Keychain, then syncs both ways. First run also offers this, beside the model download, so a new Mac starts with the meetings it already has elsewhere.
- **Turn Off Sync** stops syncing on this Mac and removes the key from its Keychain. Both folders are left as they are. It says that turning sync on again needs the recovery key.

### Saying where meetings go

Settings has a Sync section on the General tab, below Storage. It says in one line:

- Off, meetings folder not synced: "Meetings stay on this Mac."
- On: "Encrypted copies are synced through iCloud Drive. Only your Macs with the recovery key can read them. Last synced 2 minutes ago."
- Off, meetings folder inside a synced location: "Your meetings folder is in iCloud Drive, so Apple stores plain copies of your meetings. Turn on Sync to keep only encrypted copies there." with **Move Meetings Folder…**.

Providers are detected from the ubiquitous-item resource key (iCloud Drive, including Desktop & Documents) and `~/Library/CloudStorage/<Provider>-<account>` (Dropbox, Google Drive, OneDrive and others). Any other folder reads as "this Mac's", since Mneme cannot see tools like Syncthing.

The README's "Nothing leaves your Mac unless you point Mneme at a server" becomes "… unless you point Mneme at a server, or turn on Sync, which sends encrypted copies through your own iCloud Drive or Dropbox". Its "Your data" section explains how to use two Macs and where the recovery key matters.

### Moving meetings

- When the meetings folder changes and the old one holds meetings, the app asks "Move your 42 meetings to the new folder?", with **Move** or **Leave Them**.
- Move renames each meeting and collection folder into the new folder on the same volume, and otherwise copies, checks each copy byte for byte, and moves the original to the Trash. Refused while recording. A taken name is skipped and reported, never overwritten. A move that stops part way leaves every meeting whole in one folder or the other.

## API contract additions

- `Settings` gains `syncFolder: string | null` and `deviceId: string` (read-only).
- `MeetingSummary` gains `recordingOn: { name: string; lastSeen: string; stale: boolean } | null` (another Mac only) and `otherVersions: number`.
- `Meeting` gains `readOnly: boolean` and `otherVersions: { file: string; from: string | null; modifiedAt: string }[]`.
- New commands: `turn_on_sync(folder)` (returns whether the folder is new or holds a sync folder already), `create_sync_key()` (returns the recovery key once), `join_sync(folder, recoveryKey)`, `show_recovery_key()`, `turn_off_sync()`, `sync_now()`, `sync_status()`, `mark_interrupted(id)`, `use_version(id, file)`, `keep_version(id, file)`, `move_meetings(from, to)`, `meetings_folder_info()`.
- `sync_status()` returns `{ state: 'off' | 'syncing' | 'upToDate' | 'paused' | 'error'; provider: string | null; lastSyncedAt: string | null; pending: number; waitingForDownload: number; message: string | null }`.
- New events: `library-changed`, `meeting-changed-on-disk { id }`, `sync-status`.
- The mock API implements all of them, including a second Mac recording, a paused sync and a meeting with two versions.

## Risks

| Risk | Why it matters | Next step |
| --- | --- | --- |
| A lost recovery key | With every Mac gone too, the meetings cannot be read by anyone | Shown once with a clear warning, confirmed before sync starts, and viewable again in Settings; plain copies stay on every Mac |
| The sync step deletes something it should not | A provider hiccup can look like files disappearing | Missing sync folder pauses sync; placeholders are never "missing"; a pass that would trash more than five meetings asks first; local deletions go to the Trash |
| Providers behave differently | Conflict names, placeholders and how fast changes arrive differ by provider and macOS version | Spike (057) on iCloud Drive and Dropbox at least, on two real Macs |
| Keychain access on Developer ID builds | Reading the key must not prompt on every launch, and must survive updates | Spike (057): store and read the item from a signed build, update the app, read it again |
| An older Mneme on the other Mac | It has no sync and would edit the plain folder only, which is harmless, but a user may expect it to sync | Sync needs the same version on each Mac; Settings says when the sync folder was made by a newer format |
| Rewriting whole files while recording | Each transcript copy is a whole file, once a minute | An eight-hour transcript is under a megabyte; measure upload volume and battery in the spike |
| Someone puts back an older copy | Looks like an edit from another Mac | Accepted (see "What it protects"); older copies of the local file still go to the Trash, not away |

## Open decisions for Francesco

| Decision | Default in this draft |
| --- | --- |
| Encryption | Decided 2026-12-16: meetings are encrypted before they reach the provider; plain files stay on each Mac |
| Settings and models | Decided 2026-12-16: per Mac, not synced |
| Recovery key form | The age key's own text (`AGE-SECRET-KEY-1…`), saved in a password manager. The alternative is a passphrase the user picks, which is easier to type but can be guessed offline by anyone holding the sync folder |
| Getting the key to the second Mac | Paste the recovery key. Syncing it through iCloud Keychain is easier but needs an Apple ID and a Keychain entitlement; later, if wanted |
| Where the meetings folder moves when it is in a synced location | `~/Mneme` |
| Another Mac's recording that has gone quiet | Shown with "last seen"; **Mark as interrupted** after five minutes; never automatic |
| How often a recording is copied out | Transcript and timeline every 60 seconds, notes after each save |
| When a pass stops to ask before trashing | More than five meetings |
| Which providers are tested by hand before release | iCloud Drive and Dropbox |

## Proposed issues

| # | Issue | Depends on |
| --- | --- | --- |
| 057 | Spike, on two Macs: iCloud Drive and Dropbox (Google Drive and OneDrive if available). Conflict file and folder names, placeholder flags, how temp-and-rename syncs, how long a change takes to arrive, upload volume and battery during a one-hour recording. Keychain from a signed build across an update. The `age` crate's speed on a one-megabyte file | — |
| 058 | `mneme-sync` crate, part 1: the key (make, parse, check against `vault.json`), encrypt and decrypt with `age`, `meta.age` and its MACs, the sync folder layout. No app code; a test decrypts a written file using only the recovery key text, as the `age` CLI would | — |
| 059 | Store: device id, recording owner, recovery only for this Mac's meetings, read-only meetings, Mark as interrupted | — |
| 060 | Store: hash kept on read and write, check before every rewrite, `(edited on …)` files, other versions and the banner's actions | — |
| 061 | `mneme-sync` crate, part 2: the sync step (the table above, whole meetings, deletions, safety rules, placeholders, provider copies from 057), `sync-state.json`, recording cadence. Tested with two meetings folders and one sync folder standing in for two Macs | 057, 058, 059 |
| 062 | App: turn on, join, turn off, the Keychain, folder watching, the schedule, events, `sync_status`, move meetings | 060, 061 |
| 063 | UI: the Sync section on Settings' General tab and the recovery key flow, first run's join, Recording on another Mac, read-only meetings, two-versions banner, Move prompt; mock API first | API contract above |
| 064 | Docs: README (where meetings go, two Macs, recovery key), PRD 00 and 04, scope doc, known-gaps | 062 |
| 065 | Manual test on two Macs with iCloud Drive and Dropbox, following "Done when" | 062, 063 |

058, 059 and 060 do not depend on the spike. 059 and 060 also fix the two ways data can be lost today when the meetings folder is in iCloud Drive, so they can ship before the rest.

## Done when

- Unit tests with temporary folders and no provider, two meetings folders and one sync folder standing in for two Macs: every row of the sync table and every whole-meeting case; a first sync with no state deletes nothing; a missing sync folder pauses; a pass over the trash limit asks; a placeholder is skipped and never treated as deleted; a meeting recording on the other Mac is copied in read-only and never recovered or copied out; Mark as interrupted on a stale one; a rewrite after an outside change writes the `(edited on …)` file; every provider copy pattern from the spike is found and no ordinary file is.
- Encryption tests: a file Mneme wrote decrypts with a plain age reader given only the recovery key text; a wrong recovery key is refused by the check; a file encrypted with another key, a file moved from another meeting, and a corrupted file are each refused and leave the local copy untouched; nothing in the sync folder holds a title, date, folder name or the public key.
- `scripts/audit-local-only.sh` passes unchanged: nothing in this PRD uses the network.
- Every screen change works against the mock API in the browser dev server.
- Manual, on two Macs with iCloud Drive and again with Dropbox: turn on sync on one and save the recovery key; join on the other with it; record on one, quit, open the other and find the meeting with notes, transcript and enhanced notes; edit there, go back, see the edit; start a recording on one and launch the other, which shows "Recording on …" and changes nothing; force-quit mid-recording and Mark as interrupted from the other Mac; edit the same meeting on both while one is offline and get both versions offered; delete a meeting on one and see it go to the Trash on the other; sign out of the provider and see sync pause, not delete; open the sync folder in Finder and see no titles; decrypt one file with the `age` CLI and the recovery key.
