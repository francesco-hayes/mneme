# Known gaps

Noted during the first build session (2026-11-12) to deal with later. Each issue's own "Known gaps" or "Not verified" section has the detail; this is the short list. Manual test steps are in [release.md](release.md).

## First real use (reported by Francesco, 2026-11-18)

Francesco launched the app, ran a meeting, and reported that it worked and felt smooth. So the app opens, first run completes, a recording starts and stops, and a meeting is saved. He chose to move forward with the two checks below still open.

What that report does not tell us, because the details were not recorded: whether the meeting was a real call with another person's audio, whether both Me and Them lines appeared and were labeled correctly, whether it was launched with `pnpm tauri dev` or the built app, and which of the visual points (editor styling, transcript pane, menu bar icon, shortcut) were looked at.

## Still open, to check when convenient

1. **Forced quit mid-meeting, then relaunch.** The meeting should come back marked as interrupted with its transcript. Recovery is tested with a killed child process only. Not yet checked (noted 2026-11-18).
2. **The error message for a failed start from the menu bar or the shortcut.** Fixed in issue 027 (2026-11-18): the window now shows "Could not start recording: …" on any screen. Not yet seen in the real app. To check: turn off Mneme's microphone access in System Settings, choose Start Recording from the menu bar icon, and the window should open with the reason. Turn access back on afterwards.
3. **A real call with headphones, and one on speakers,** if the first meeting was not one: only Me in the mic lines, only the other side in the Them lines. Seen 2026-11-25 (issue 037): of four real meetings, three show no bleed, and one (2026-11-23, 17 minutes) has heavy bleed, about a third of its lines repeated as both Me and Them within seconds, which looks like a call without headphones. Not confirmed with Francesco how each was recorded. Since 0.5.0 the session cancels the echo (issue 048). A real call on speakers in the built app should now give Me lines with only Francesco. That has not been tried yet.
4. **System audio edge cases:** capture through silence, excluding Mneme's own sound, following an output device change mid-meeting, a long meeting.
5. **The visual checklist,** for anything not already looked at: the editor (in a shadow root) styled and typing, selection and copy/paste, the top bar under the title bar, the accent color, `<progress>` bars and radio buttons, Shift-Command-T toggling the transcript, the menu bar icon and timer.

## Linux (groundwork only, not released)

The code builds on Linux and the app opens there, but there is no Linux release. Checked on 2026-12-29 in an Ubuntu 24.04 arm64 container with virtual audio devices: system audio is recorded through PipeWire and follows a change of default output, and Whisper and the notes engine run in one process.

Still to do before anyone can use it:

- Mneme does not start when the system has no Documents folder set up (no xdg-user-dirs).
- Closing the window hides it to the tray, which stock GNOME does not show, and a second launch exits. The app cannot be reached then.
- The microphone list also offers outputs. A chosen microphone that is unplugged and plugged back in is probably not noticed: cpal lists PipeWire devices once.
- The check that a local notes server belongs to the user always passes (`peer.rs`).
- Not implemented: API key storage, Move to Trash, the file and folder pickers, showing a meeting in the file manager, opening web links, in-app updates. The global shortcut is X11 only. The wording still says Mac.
- Tests that assume macOS: six updater tests (the sample `latest.json` lists only `darwin-aarch64`) and one store test (`/root/folder`, unreadable to a normal user). The microphone list test needs a running sound server.
- Not tried: x86_64, real devices, a real call, Wayland, the tray, speed without a GPU, packaging.

The two copies of ggml are kept apart by the linker flag in `src-tauri/build.rs` and `crates/mneme-llm/build.rs`. A build without it succeeds and then aborts when the notes engine runs; `crates/mneme-llm/tests/one_process.rs` catches that, but only with model files, which no CI has.

## Open decisions for Francesco

| Decision                                                          | Options                                                                                                                                                                        | Where       |
| ----------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------ | ----------- |
| Reading the system-audio permission                               | Keep "unknown" (public API only) or enable the private-API feature (rules out the App Store)                                                                                   | 003, 024    |
| First-run recommended model                                       | `small.en` stays while the benchmark is on hold; revisit if it feels slow or inaccurate                                                                                        | 008, 020    |
| A meetings folder synced from another Mac                         | Recordings settled in 058: each Mac recovers only its own, another Mac's is read-only. Stale writes, conflict copies and files not downloaded are still open (PRD 08, 059–062) | 013, PRD 08 |
| Hiding a transcript's last line when its final newline is missing | Follows the crash-detection rule; one-place change to relax                                                                                                                    | 011         |

Decided by Francesco on 2026-11-24: the two-hour backlog limit stays, to protect memory (009); v1 keeps recommending headphones, with no echo cancellation (replaced on 2026-12-04: the session now cancels the echo, issue 048). `ureq` 3.5.2 (the model downloader) stays; its changelog and advisories are checked before a release (release.md).

## Fixed on 2026-12-16 (issue 058, not yet seen in the real app)

- **Use with care.** Using one meetings folder from more than one Mac is experimental. It shipped in 0.8.0-beta.3 after passing its automated tests on a Mac, but before anyone tried it on two real Macs. Back up the meetings folder first and record on one Mac at a time. Stale writes, conflict copies and files that aren't downloaded are still open (PRD 08, 059–062).
- A meeting another Mac is recording on a synced meetings folder is no longer marked interrupted when this Mac launches, and its notes, title and transcript are not written from here. It shows as "Recording on <Mac>", read-only, and once that Mac has been quiet for five minutes it can be marked interrupted, after a confirmation.
- To check on two Macs with the meetings folder in iCloud Drive: record on one, launch Mneme on the other, and see "Recording on …" with nothing changed; stop on the first and see the meeting become editable on the second after iCloud syncs; force-quit mid-recording, wait five minutes, and mark it interrupted from the other Mac.
- Not tested with Dropbox: only iCloud Drive is available for testing by hand (decided 2026-12-16).
- Not checked: that `scutil --get ComputerName` gives the name shown in System Settings on every Mac, and that iCloud delivers the `.recording` file (a hidden file) like the others.
- In the cloud build container (Linux, as root) the app crate was built with Metal switched off and the store's `a_save_that_cannot_write_its_temp_file_logs_nothing` test fails, because root can write to a read-only folder; the tray icon and updater tests fail there too. None of those files changed. On a Mac (2026-12-21) the store and app tests all pass, including the 11 two-Mac store tests, the two new app tests and the read-only-folder test. The tray icon test was catching a real icon bug, fixed separately (PR 21).

## Fixed on 2026-11-24 (issues 028–031, not yet seen in the real app)

- Spellcheck is a setting (Settings, General, Editor, Check spelling), off by default. Autocorrect stays off.
- A meeting that records the microphone only says so above the notes.
- Open Mneme in the menu bar goes to the live meeting.
- Only the model in use is locked from Delete during a recording.
- The menu reads "Starting…", disabled, while a meeting loads its model.
- Stop always returns: a transcriber call stuck for 120 s is given up, and what was transcribed is kept (029).
- A chunk that fails is retried once, then marked as a gap in the transcript (029).
- A model download is refused up front when the disk is too full (029).
- New meeting no longer waits for the model to load: it is kept warm between meetings (030).
- "Mic only" shows in the recording bar on every screen; Home's New meeting reads "Starting…" while any start loads; the Dock icon goes to the live meeting (031).
- The microphone can be chosen in Settings, and a change applies at once, also during a meeting; an unplugged choice falls back to the system default until it is back (032).

## Unfinished work

- **008 benchmark (on hold by choice, 2026-11-24):** Francesco decided benchmarking is not needed for now. The `mneme-bench` tool is built and its tests pass, but no model has been benchmarked and there is no table. The agent was stopped before reporting, so its behavior is unreviewed. Models in `crates/mneme-transcribe/models/`: tiny.en, base, small, large-v3-turbo. Base and Small are now retired multilingual models, so resuming would first need base.en and small.en downloaded.
- **044 prompt tuning (in progress):** the prompt is on version 4. The fixed test meetings, the integration test with the recommended model, and Francesco's read of three real meetings with Wi-Fi off are still to do.
- **In-app update (047):** every release since 0.4.0 carries the signed update archive and `latest.json`, but no one has installed an update through the app yet. Its manual checks are open.
- **Entitlements** (audio input only) were embedded by a real signature for the first time in the notarized 0.2.0-beta.1 build; recording from that build on another Mac has not been tried. The debug build is ad-hoc signed.

## Weak spots by area

### Audio

- Chunker detects loudness, not speech: typing, coughs and music become chunks; quiet speech in a noisy room is missed. Defaults are untuned on real meetings.
- A silent `system.wav` with no errors cannot be told from "nothing was playing" or "permission lost".
- A permission prompt left unanswered for about a minute may break Core Audio in that process until restart (reported by Chromium's source, not reproduced).
- Long recordings: clock drift between device and system clocks is unmeasured.

### Transcription

- whisper-rs is slow-moving: one maintainer, last release 2026-03, ten whisper.cpp versions behind. It is pinned and isolated in one file.
- A `WhisperEngine` alive at process exit aborts the process; the app drops it on quit, but any new code path that keeps one alive will crash on exit.
- The model is now kept loaded between meetings (030), using 0.1–1.6 GB of memory for as long as the app runs. Whether the warm-up hides the ~7 s first-load shader delay was not measured.
- A transcriber call stuck for over 120 s is given up at Stop (029), but nothing can kill the thread stuck in it. It keeps that engine alive: if Mneme quits before the call returns, whisper.cpp aborts the process at exit (the meeting is already saved by then). A new meeting loads a fresh engine meanwhile.
- A chunk that fails twice is written as `[not transcribed]` in the transcript (029); the transcript pane shows it as plain text.
- The disk-space check before a download (029) ignores other downloads running at the same time and APFS purgeable space, so it may refuse when Finder shows enough room.

### Storage

- Empty folders left by a crash during create are reported on every list, never deleted.
- Timings were measured on a loaded machine and warm cache only.
- Not opened in Obsidian; validity rests on two YAML parsers in tests.

### UI

- A download row disappears if the window reloads mid-download, until the next progress event.
- Quitting after the first-run download but before Finish skips the permissions step next time.
- Focus is not moved when the first-run step changes; no screen reader was used anywhere.
- Shortcut keys show US-layout labels.
- A failed background refresh on Home replaces the list with an error and Retry.
- JavaScript bundle is about 590 kB (190 kB gzipped), mostly CodeMirror.

### App

- Quit can block the main thread while a recording stops: about 10 s of grace, plus up to 120 s if a transcriber call is stuck, plus a model load that is under way.
- The command layer (`commands.rs`, `host.rs`) has no tests of its own; the core logic under it does.
- `startedAt` carries the local offset, not `Z` as the mock does.

### Menu bar, shortcut, permissions (022–024)

- None of the three has been seen or triggered: no tray icon on screen, no key press, no permission prompt.
- The Dock icon goes to the live meeting on every click during a recording (031), even when the window already shows another screen.
- A warm-up asked for during a meeting (the default model changed mid-meeting, say) runs only after the meeting ends.
- A model deleted in Settings is noticed by the menu only on the next hover or click.
- macOS may not refuse a shortcut that is already in use, so a reserved combination may show no error. A saved shortcut that fails to register at launch is only logged.
- System audio reads "undetermined" until a recording settles it. A prompt refused at first run stays "undetermined" until a meeting is refused; if macOS does not block the start while its prompt is open, the first meeting may read "denied" early.
- The two System Settings links (`Privacy_Microphone`, `Privacy_AudioCapture`) were never opened.

### Release

- `scripts/release.sh` made a notarized build on 2026-12-03; `scripts/dev-signing.sh` has not run. The Release workflow has signed and notarized every release from 0.2.0 on (045). Opening a download on a second Mac has not been tried.
- The local-only audit works on crate names; it cannot see a dependency using the standard library's networking directly.
- `scripts/release.sh` makes only a zip; the Release workflow makes a disk image and a zip.
- The workflow needs a hosted macOS arm64 runner. On 2026-12-10 none was free for 15 minutes, so the run for 0.7.0-beta.2 failed and that version was never built. 0.7.0 followed with the same changes.

## Process notes

- An agent left 36 busy-loop processes running for half an hour; timings reported by issues 011 and 012 were taken under that load.
- A root `.gitignore` rule (`models/`) briefly hid a source folder from git; it is now anchored to `/crates/*/models/`.
