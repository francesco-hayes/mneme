<div align="center">

<img src="src-tauri/icons/app-icon.png" alt="Mneme icon" width="128" height="128">

# Mneme

**Private meeting notes for macOS. Transcribed on your Mac, saved as plain Markdown.**

[![Latest release](https://img.shields.io/github/v/release/francesco-hayes/mneme?include_prereleases&label=release)](https://github.com/francesco-hayes/mneme/releases)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
![Platform: macOS 14.4+ on Apple Silicon](https://img.shields.io/badge/platform-macOS%2014.4%2B%20%C2%B7%20Apple%20Silicon-lightgrey)
![Built with Tauri, Rust and React](https://img.shields.io/badge/built%20with-Tauri%20%C2%B7%20Rust%20%C2%B7%20React-orange)

[Download](https://github.com/francesco-hayes/mneme/releases) ·
[Features](#features) ·
[Install](#install) ·
[Build from source](#build-from-source) ·
[Contributing](CONTRIBUTING.md)

</div>

---

Mneme listens to a meeting, transcribes it live with a [Whisper](https://github.com/openai/whisper) model running on your Mac, and keeps your notes and the transcript side by side as Markdown files in a folder you own.

There are no accounts, no telemetry and no cloud. Nothing leaves your Mac unless you point Mneme at a server: the only network requests are downloading the models you choose, the notes server you name (only if you set one up), and asking GitHub whether a new version is out (only if you turn that on or press Check now). Without these it works with Wi-Fi off.

![Mneme showing a meeting's Markdown notes beside its transcript, with folders of meetings in the sidebar](docs/screenshot.png)

> [!NOTE]
> **Mneme is in beta.** It records, transcribes and saves meetings end to end, but it has had little real-world use so far. Releases are signed with an Apple Developer ID and notarized by Apple from 0.2.0 on; earlier versions were not. Open checks and known weak spots are listed in [docs/known-gaps.md](docs/known-gaps.md).

## Features

- **Live, local transcription.** whisper.cpp runs on your Mac and transcribes while the meeting is still going. The transcript is ready the moment you press Stop.
- **Both sides of the call.** Mneme records your microphone and the Mac's system audio as two separate channels, so every transcript line is labeled **Me** or **Them**. No bot joins your call.
- **Notes beside the transcript.** Type your own notes in a Markdown editor while the transcript fills in out of view. A `# heading` in your notes becomes the meeting's title.
- **Enhanced notes.** One click turns your rough notes and the transcript into clean notes with decisions and action items. It runs on a model on your Mac by default, or on a server you choose, such as LM Studio or Ollama. Your own notes are never changed.
- **Plain files, no lock-in.** Each meeting is a folder with `notes.md` and `transcript.md`. Open them in any editor, sync them however you like, grep them, keep them forever. Using one meetings folder from more than one Mac (through iCloud Drive or Dropbox) is **experimental** for now: see [known gaps](docs/known-gaps.md#fixed-on-2026-12-16-issue-058-not-yet-seen-in-the-real-app).
- **Crash-safe.** Every transcript line is written to disk as it arrives. If the Mac or the app quits mid-meeting, the meeting comes back marked as interrupted, with its transcript.
- **Folders.** Group meetings by client, project or team from the sidebar.
- **Stays out of the way.** Start and stop from the menu bar or a global shortcut, from any app.
- **Pick your models.** Choose from English-only and multilingual Whisper models, from Tiny (78 MB) to Large v3 (3.1 GB), and a notes model for enhanced notes, or use a model file you already have. Downloads are checksum-verified.

## How it works

```
Microphone   ──► Me   ─┐
                       ├─► silence chunker ──► Whisper (on your Mac) ──► transcript.md
System audio ──► Them ─┘   (skips the quiet)

Your typing  ──────────────────────────────────────────────────────────► notes.md
```

Audio is held in memory only long enough to transcribe it and is never saved. The product is the notes, not a recording.

## Install

**Requirements:** macOS 14.4 or later on Apple Silicon (M1 or newer). Capturing system audio relies on a macOS-only API, so there is no Windows or Linux version.

1. Download `Mneme-<version>-macos-arm64.dmg` from the [releases page](https://github.com/francesco-hayes/mneme/releases).
2. Open it and drag **Mneme** to **Applications**.
3. Open Mneme. The app is signed with a Developer ID and notarized by Apple, so it opens like any other app.
   - Versions before 0.2.0 were not notarized. For those, macOS says it can't check the app for malicious software the first time: choose **Done**, then go to **System Settings → Privacy & Security**, scroll to _"Mneme was blocked"_, and choose **Open Anyway**. You only need to do this once.
4. On first run, Mneme helps you download a model and asks for microphone and system-audio access.

Each release includes `SHA256SUMS.txt` with the checksum of every file, and a `.zip` of the app if you prefer it to the disk image.

> [!TIP]
> Headphones give the cleanest transcript. On speakers, Mneme removes the other side's voice from your microphone so it stays out of your **Me** lines, but words you say while they're talking can be missed.

## Your data

Meetings live in `~/Mneme` by default; you can choose another folder when you first open Mneme, or later in Settings. If you used Mneme before 0.8 and your meetings are in `~/Documents/Mneme`, they stay there.

```
~/Mneme/
├── 2026-10-27 0930 Standup/
│   ├── notes.md               your notes, with a small frontmatter header
│   ├── enhanced.md            enhanced notes, if you made them
│   ├── transcript.md          [00:01:23] Them: …
│   └── notes-timeline.jsonl   when each note line was written, in meeting time
└── Acme/                      a folder of meetings
    └── 2026-10-28 1000 Kickoff/
```

Everything is plain text. Deleting a meeting moves its folder to the Trash.

## Privacy

Local-only is a hard rule of the project, not a setting:

- No analytics, crash reporting or automatic updates. Mneme can tell you that a new version is out. It downloads one only when you press Install, installs it only if it is signed with Mneme's own update key, and puts it in place only when you press Restart now.
- Nothing leaves the machine unless you point Mneme at a server. Only four parts may open a network connection: the model downloader; the notes server client, which connects only to a server you saved in Settings; the update check, which asks GitHub's releases list once a day only if you turned it on in Settings, or once when you press Check now; and the updater, which downloads a new version from its GitHub release only when you press Install.
- The app's content security policy allows no remote sources, and a test fails if one is added.

[`scripts/audit-local-only.sh`](scripts/audit-local-only.sh) checks these rules against the dependency tree and the app configuration. [docs/release.md](docs/release.md#local-only-audit) explains what it covers and what it can't see.

## Build from source

You'll need macOS 14.4+ on Apple Silicon, plus:

- [Rust](https://rustup.rs) (stable)
- Xcode Command Line Tools: `xcode-select --install`
- [CMake](https://cmake.org): `brew install cmake` (to build whisper.cpp)
- [Node](https://nodejs.org) 24+ and [pnpm](https://pnpm.io) 11

```sh
git clone https://github.com/francesco-hayes/mneme.git
cd mneme
pnpm install

pnpm tauri dev      # run the app with the real backend
pnpm tauri build    # release build at target/release/bundle/macos/Mneme.app
```

The first build compiles whisper.cpp and takes several minutes. To work on the UI alone, `pnpm dev` serves it at <http://localhost:1420> against an in-memory mock of the backend, no Rust needed.

See [CONTRIBUTING.md](CONTRIBUTING.md) for tests, linting, the project layout, the mock API and dev signing.

## Roadmap

- **Search** across titles, notes and transcripts.
- **Larger notes models** in Mneme's list, for Macs with the memory for them.

The full scope, including what's deliberately left out, is in [mneme-scope.md](mneme-scope.md). Requirements are in [prds/](prds/README.md).

## Contributing

Bug reports, ideas and pull requests are welcome. Please read [CONTRIBUTING.md](CONTRIBUTING.md) first; it covers setup, checks and the local-only rules every change has to keep.

Found a bug? [Open an issue](https://github.com/francesco-hayes/mneme/issues/new) with your macOS version, Mac model and the Whisper model you were using.

## Acknowledgements

Mneme is built on [whisper.cpp](https://github.com/ggml-org/whisper.cpp) and [whisper-rs](https://crates.io/crates/whisper-rs), OpenAI's [Whisper](https://github.com/openai/whisper) models, [Tauri](https://tauri.app), [React](https://react.dev) and [CodeMirror](https://codemirror.net).

## License

[MIT](LICENSE) © 2026 Francesco Hayes
