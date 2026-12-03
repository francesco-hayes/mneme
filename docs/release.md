# Building, signing and releasing Mneme

**Notarized releases work, by hand only.** On 2026-12-03 `scripts/release.sh` made the first one (0.2.0-beta.1), signed with the Alowh LLC Developer ID: Apple accepted it, the ticket was stapled, and Gatekeeper reported "Notarized Developer ID" on the build Mac. Not yet checked: opening that zip on a second Mac. The [GitHub release](#github-release) workflow still builds an ad hoc signed, unnotarized app; moving it to Developer ID needs the certificate and a notary key stored as repository secrets. The dev-signing script has not been run.

Contents: [Build](#build) · [Dev signing](#dev-signing) · [GitHub release](#github-release) · [Release](#release) · [Local-only audit](#local-only-audit) · [Wi-Fi-off test](#wi-fi-off-test) · [Before a release](#before-a-release) · [Manual test list](#manual-test-list)

## Build

Requirements are in the [README](../README.md#requirements). From the repository root:

```sh
pnpm install
pnpm tauri build --debug    # target/debug/bundle/macos/Mneme.app
pnpm tauri build            # target/release/bundle/macos/Mneme.app
```

Neither command needs a certificate. The result is signed ad hoc by the linker, which is enough to run it on the Mac that built it. Its signature changes with every rebuild, so macOS forgets its microphone and system-audio permission each time. Dev signing fixes that.

Signing settings are kept out of `src-tauri/tauri.conf.json`. They live in two overlay files that the Tauri CLI merges over the main config when given with `--config`:

| File                                    | Used by              | Sets                                                         |
| --------------------------------------- | -------------------- | ------------------------------------------------------------ |
| `src-tauri/tauri.dev-signing.conf.json` | dev builds, by hand  | signing identity `Mneme Dev Signing`, hardened runtime off   |
| `src-tauri/tauri.release.conf.json`     | `scripts/release.sh` | hardened runtime on, `app` bundle only, no updater artifacts |

Neither file holds a credential. The Developer ID identity is never written to a file; it comes from the environment.

## Dev signing

macOS ties a permission to the app's code signature. A build signed with one stable certificate keeps its permissions across rebuilds.

### Set up, once

```sh
scripts/dev-signing.sh            # prints what it would do; changes nothing
scripts/dev-signing.sh --apply    # creates the certificate
```

With `--apply` the script generates a self-signed certificate named `Mneme Dev Signing` (code signing only, valid ten years) and imports it with its key into your login keychain. The key is marked non-extractable and only `/usr/bin/codesign` is allowed to use it. The temporary files are deleted. It changes no trust settings and touches no other keychain item.

If a code-signing identity with that name already exists, the script says so and exits without doing anything. If a certificate with that name exists but is not a usable identity, it stops with an error. It never modifies or deletes.

### Sign a dev build

```sh
pnpm tauri build --debug --config src-tauri/tauri.dev-signing.conf.json
```

Or, without the overlay, set the identity in the environment:

```sh
APPLE_SIGNING_IDENTITY="Mneme Dev Signing" pnpm tauri build --debug
```

The two differ in one way. The overlay also turns the hardened runtime off, so the build does not depend on the entitlements file. With only the environment variable, the hardened runtime stays on (Tauri's default) and the microphone relies on the audio-input entitlement in `src-tauri/Entitlements.plist`, which the config names. That entitlement has not yet been embedded by a real signature, so this path is untested.

The first signing shows a keychain prompt for the new key; choose **Always Allow**. The first signed build asks for microphone and system-audio permission once, because its identity is new. Later rebuilds signed the same way do not ask again.

Check what a build is signed with:

```sh
codesign -dv --verbose=4 target/debug/bundle/macos/Mneme.app   # Authority=Mneme Dev Signing
codesign -d -r- target/debug/bundle/macos/Mneme.app            # requirement names the certificate, not a cdhash
```

### Notes

- `pnpm tauri dev` runs the bare binary, not a signed bundle, so this does not apply to it. Test permission behavior with a signed debug build.
- A self-signed certificate is listed as not trusted (`CSSMERR_TP_NOT_TRUSTED`). `codesign` is expected to sign with it anyway. If it refuses with "no identity found", mark the certificate as trusted for code signing in Keychain Access (open the certificate, Trust, Code Signing: Always Trust) and try again.
- To start the permission prompts over: `tccutil reset All app.mneme.desktop`.
- To remove the certificate: `security delete-identity -c "Mneme Dev Signing" ~/Library/Keychains/login.keychain-db`.
- A dev-signed build only runs without warnings on the Mac that holds the certificate. It is not a release.

## GitHub release

A new version on `main` builds the Mac app and puts it in a draft release on GitHub. You write the notes and publish the draft, so the release is never public without its download. There is no tag to make by hand. This needs no Apple account and no secrets. The workflow is `.github/workflows/release.yml`.

![Releasing a new version: set the version, push to main, GitHub checks it is new, builds the app, makes a draft release, you publish it](release-flow.svg)

### Make one

1. Set the new version: `pnpm bump 0.2.0`. It writes the version to `Cargo.toml` (`[workspace.package]`), `package.json` and the workspace crates in `Cargo.lock`.
2. Commit and push to `main`, or merge a pull request into it.
3. The Release workflow starts (Actions tab). Its first job checks whether `v0.2.0` is already tagged or released. If it is, the run stops there in a few seconds, which is what happens on every push that does not change the version.
4. For a new version it builds the app, about 6 minutes, then tags the commit `v0.2.0` and creates a draft release named "Mneme 0.2.0" with three files:
   - `Mneme-<version>-macos-arm64.dmg`, the download for most people
   - `Mneme-<version>-macos-arm64.zip`, the same app zipped
   - `SHA256SUMS.txt`

5. On the Releases page, edit the draft: replace the placeholder text with the release notes, check the files are there, and publish.

### Beta versions

A version with a pre-release part, such as `pnpm bump 0.2.0-beta.1` (or `-rc.1`), goes through the same steps, but its draft is marked as a **pre-release**. Once published it is listed on the Releases page for testers, and GitHub does not show it as the latest release, so the 0.1.0 download stays the one people find. Fix what the testers find, bump to `0.2.0-beta.2` for another round, and bump to plain `0.2.0` for the real release.

The app reports the full version, `0.2.0-beta.1`, in Finder and About. macOS takes it as given for an app downloaded outside the App Store.

If `Cargo.toml` and `package.json` have different versions, the check fails with an error saying so and nothing is built. `pnpm bump` keeps them the same.

To build a version again, for example after deleting its draft: delete its tag too (`git push origin :v0.2.0`), then push to `main` again. Or rebuild the files of an existing tag by hand: Actions, Release, Run workflow, and give it the tag. That replaces the files on its release, or makes a draft if it has none.

The tag is created by the workflow before the draft, so publishing the draft does not create a new tag. It is created with the workflow's own token, which does not start other workflows.

### What it does

On a GitHub-hosted Apple Silicon Mac (`macos-15`): after a quick check on Linux that the version is new: installs Node 24, pnpm (the version in `package.json`) and stable Rust, checks the version again, runs the [local-only audit](#local-only-audit), builds with `pnpm tauri build --config src-tauri/tauri.github-release.conf.json`, checks the signature, creates the tag, and creates the draft release with the files, or adds them to the existing release for the tag, with `gh release`. The actions it uses are pinned to commit hashes.

The overlay `src-tauri/tauri.github-release.conf.json` adds the disk image to the bundle targets and signs the app ad hoc (`signingIdentity: "-"`) with the hardened runtime off, the same way as an unsigned local build. An ad hoc signature seals the bundle, which a downloaded app on Apple Silicon needs to open at all, but it names no developer, so Gatekeeper blocks the first launch until the user chooses Open Anyway (README, "Install"). Permissions stay granted across launches of one download; a new version asks again, because its signature is different.

### Limits

- **Not notarized.** Switching the workflow to Developer ID signing and notarization needs the account described under [Release](#release), with the certificate and notary key stored as repository secrets. Until then `scripts/release.sh`, run by hand, is the only signed path.
- **Apple Silicon only.** Intel Macs running macOS 14.4 could run Mneme, but whisper.cpp has not been built for `x86_64` here.
- **No Windows or Linux.** System audio capture and Move to Trash are macOS-only; elsewhere the app would record the microphone only.
- **No tests in the workflow.** Run the checks under [Before a release](#before-a-release) first. Some Rust tests read this Mac's real audio devices, which a hosted runner does not have.

## Release

Signed with a Developer ID and notarized, run by hand on your Mac.

### What you need first

1. Membership of the Apple Developer Program.
2. A **Developer ID Application** certificate in your keychain. Create it at developer.apple.com (Certificates, IDs & Profiles) or in Xcode (Settings, Accounts, Manage Certificates). Confirm with `security find-identity -v -p codesigning`.
3. Credentials for Apple's notary service, stored once as a keychain profile:

   ```sh
   xcrun notarytool store-credentials "mneme-notary" --apple-id "you@example.com" --team-id "ABCDE12345"
   ```

   It asks for an app-specific password (made at account.apple.com) and saves it in the keychain. An App Store Connect API key works too: pass `--key`, `--key-id` and `--issuer` to the same command, or give the key to the script directly (below). Keep the `.p8` file outside the repository.

4. The entitlements file and `Info.plist` usage strings. Issue 024 added both (`src-tauri/Entitlements.plist`, `src-tauri/Info.plist`), and the Tauri config names the entitlements file. The script still checks for it and refuses to run without it, because a hardened-runtime app without the audio-input entitlement cannot record.

### Run it

```sh
export APPLE_SIGNING_IDENTITY="Developer ID Application: Your Name (ABCDE12345)"
export MNEME_NOTARY_PROFILE="mneme-notary"

scripts/release.sh --dry-run   # checks prerequisites, prints every step, does nothing
scripts/release.sh
```

Set these in your shell or a file outside the repository, never in a tracked file. Instead of `MNEME_NOTARY_PROFILE` the script accepts `APPLE_API_KEY_PATH`, `APPLE_API_KEY` and `APPLE_API_ISSUER`. It does not accept an Apple ID password from the environment: `notarytool` would need it on its command line, where other processes can read it. Store it in a keychain profile instead.

If anything is missing the script lists what and exits with status 1 before building.

### What the script does

1. Runs the [local-only audit](#local-only-audit) and stops if it fails.
2. Builds with `pnpm tauri build --config src-tauri/tauri.release.conf.json`. Tauri signs the app with `APPLE_SIGNING_IDENTITY` and the hardened runtime. The notary variables are hidden from this step so that Tauri does not notarize on its own; the script does it, in one place, with checks.
3. Verifies the signature: valid, made by a Developer ID Application certificate, hardened runtime flag set.
4. Zips the app and submits it with `xcrun notarytool submit --wait`. If Apple's answer is not `Accepted`, it prints the notary log and stops.
5. Staples the ticket to the app (`xcrun stapler staple`), validates it, and asks Gatekeeper (`spctl --assess`).
6. Writes `target/release/bundle/macos/Mneme-<version>-arm64.zip` and prints its SHA-256.

Then copy the zip to another Mac, unzip it, and open the app. It should open without a Gatekeeper warning, also with that Mac offline (the stapled ticket makes that possible).

Notarization uploads the app to Apple. It is the one step in this project that sends anything anywhere, it happens on the developer's machine at release time, and the shipped app is not involved.

## Local-only audit

```sh
scripts/audit-local-only.sh
```

The rule: nothing leaves the machine unless you point Mneme at a server. Exactly two workspace crates may open a network connection: the model downloader in `mneme-transcribe` and the notes server client in `mneme-chat-client` (PRD 07), each only through `ureq`. The audit is read-only and runs offline. It exits 0 when everything passes and 1 on any violation. It checks:

1. **Dependencies outside the two network crates.** No crate on its denylist of network-capable crates (HTTP clients and servers, TLS stacks, WebSocket, QUIC, DNS, raw sockets, and `tokio` or `mio` with the `net` feature) may be reachable from any workspace crate without passing through `mneme-transcribe` or `mneme-chat-client`. A third crate that depends on `ureq` fails here.
2. **Dependencies inside the two network crates.** Within each of them, such crates may only be reached through `ureq`, the one allowed HTTP client.
3. **Plugins.** No updater, analytics or crash-reporting crate in the dependency tree, and no such package in `package.json`.
4. **Tauri configuration.** The content security policy exists, has a `default-src`, and names no remote source (`http://ipc.localhost` and `ipc:` are Tauri's in-process channel and are allowed). No updater config, no window or frontend loaded from a URL. Each overlay file is checked merged over the main config. Capabilities grant nothing to remote URLs and no network, shell or updater permission.
5. **Our own sources.** No socket type from the standard library (`std::net`, `TcpStream` and so on) is named in workspace code outside `crates/mneme-transcribe/src/models` and `crates/mneme-chat-client/src`. (Both hold a test server on `127.0.0.1` used only by their tests.)

`scripts/audit-local-only.sh --list` prints the denylist. To see the check fail, name a crate that is present as if it were a network crate:

```sh
scripts/audit-local-only.sh --deny hound    # fails: hound is used outside the network crates
```

State on 2026-12-02 (issue 039): it passes. The network-capable crates in the tree are `ureq`, `ureq-proto`, `rustls`, `rustls-webpki` and `webpki-roots`, all behind `mneme-transcribe` or `mneme-chat-client` and `ureq`. `mneme-chat-client` also brings `security-framework` for the Keychain (not on the denylist; it is not used for connections). Tauri brings `http` and `url` (types only, not on the denylist) and `tokio` without `net`. Adding `ureq` to a third crate (tried with `mneme-store`, then reverted) fails check 1, and naming `std::net::TcpStream` in its sources fails check 5.

What it cannot see:

- A dependency that opens sockets through the standard library without any crate on the denylist. Check 5 covers only this repository's sources.
- A network crate whose name is not on the list. Look at the names when adding a dependency.
- Dependencies for other platforms or behind features that are off. It audits the build for this Mac's target, which is the only one shipped.
- What the code does at run time. That is what the Wi-Fi-off test is for.

## Wi-Fi-off test

Do this with a built app (`pnpm tauri build`), not the dev server.

- [ ] While online: launch the app, download a model, quit.
- [ ] Turn Wi-Fi off. Unplug Ethernet and any tethered phone. Confirm: `ping -c 1 -t 2 1.1.1.1` fails.
- [ ] Launch the app. It opens normally: no error, no waiting.
- [ ] Start a meeting. Speak, play some audio from another app, type a note. Transcript lines appear.
- [ ] Stop. The final transcript is there and readable.
- [ ] Quit and relaunch. The meeting is on Home with its notes and transcript.
- [ ] Open Settings. The model list shows without hanging. Starting another download fails with a clear message, and the app keeps working.
- [ ] Turn Wi-Fi back on. The download now works.

Run it with no notes server saved in Settings: then nothing leaves the machine. A saved server is reached only when notes are enhanced or Settings' Test button is pressed.

Optional, with the network on: while a meeting records, `lsof -nP -i -a -p "$(pgrep -i -x mneme)"` should print nothing. It should list a connection only while a model is downloading or notes are being sent to a server you saved.

## Before a release

- [ ] `cargo test --workspace`, `pnpm test`, `pnpm lint` pass.
- [ ] Set the new version with `pnpm bump <version>`.
- [ ] `scripts/audit-local-only.sh` passes.
- [ ] Look at `ureq` again. Version 3.5.2 was published on 2026-11-12, the same day it was adopted here, so it had no track record. Check its changelog and advisories, and whether a later version is the better pin. Kept for now by Francesco on 2026-11-24.
- [ ] Decide the two open points from issue 007: whether download redirects should be limited to Hugging Face hosts, and whether proxy or system trust store support is wanted.
- [ ] The Wi-Fi-off test above.
- [ ] The manual test list below.

## Manual test list

Gathered again on 2026-11-24 from the "Manual checks" section of every issue file, in the wording used there. Every issue is done except 008, which is paused. Boxes are unticked here on purpose: this is the list to walk through for a release. Where a check has been done, or partly done, that is noted. [known-gaps.md](known-gaps.md) has the short list of what is still open.

Issues with no manual checks: 001, 005, 006, 007, 010 to 020, 026.

### Audio capture

002 Mic capture

- [ ] Run the ignored live test or a small example; speak; the WAV plays back clean at the right speed.
- [ ] Plug in or switch the input device mid-recording; capture continues.

003 System audio taps

- [ ] Play audio from another app; the ignored live test or example records it cleanly. (Recorded as measured on 2026-11-12 in the issue; not yet listened to by ear.)
- [ ] Mneme's own sounds are not captured.
- [ ] Switch output device mid-capture; capture continues.
- [ ] After the process exits, Audio MIDI Setup shows no leftover aggregate device. (Recorded as checked on 2026-11-12 with `system_profiler SPAudioDataType`, not in Audio MIDI Setup itself.)

004 Two-channel recorder

- [ ] During a real Zoom call with headphones: `mic.wav` has only me, `system.wav` has only the other side, both clean.
- [ ] The two files line up when played together.

### Transcription

008 Benchmark CLI (paused, on hold by choice since 2026-11-24; not needed for a release)

- [ ] Run `mneme-bench` on a real meeting recording (from `mneme-record`) for each model size I care about, and confirm the table and the recommendation.

### Live pipeline

009 Live session

- [ ] A 30 minute real call gives a full, ordered transcript at stop, with Me and Them correct (with headphones).

### The app

021 Tauri commands

- [ ] In the built app: first run downloads a model; New meeting records; notes save; Stop gives a transcript; the meeting appears on Home; relaunch keeps everything. (Partly seen on 2026-11-18: first run finished, a meeting recorded, stopped and was saved. Not recorded: whether it was the built app or `pnpm tauri dev`, and whether relaunch was checked.)
- [ ] Force-quit mid-meeting, relaunch: the meeting is listed as interrupted with its transcript.

022 Menu bar icon

- [ ] Icon changes on start and stop from the window, the menu, and after a crash recovery launch.
- [ ] Timer ticks in the menu bar; readable in light and dark menu bars.
- [ ] Start from the menu bar with the window closed records, and Open Mneme shows the live meeting.

023 Global shortcut

- [ ] Set a shortcut in Settings; from another app it starts and stops recording.
- [ ] Clear it; the combination no longer does anything.
- [ ] Pick a combination macOS reserves; the error shows and the old one still works.

024 Permissions flow

- [ ] On a fresh user account (or after resetting permissions with `tccutil reset` for the bundle id): first run prompts for each permission once, with the right text.
- [ ] Deny the mic, then follow the app's instructions to fix it.
- [ ] Deny system audio: a meeting records only Me lines and says why. (Since 028 the warning shows above the notes of the live meeting.)

027 Recording errors from outside the window

- [ ] In the app: turn off Mneme's microphone access in System Settings, choose Start Recording from the menu bar icon. The window opens and says the microphone is not allowed. Turn access back on afterwards.

028 Spellcheck setting and recording fixes

- [ ] In the app: turn spellcheck on in Settings, open a meeting, type a misspelled word: it is underlined. Turn it off: the underline goes.
- [ ] Turn off System Audio Recording for Mneme, start a meeting: the warning shows above the notes. Turn it back on afterwards.
- [ ] Start a meeting, go to Settings, choose Open Mneme from the menu bar: the window shows the live meeting.
- [ ] During a recording, Settings: only the model in use has Delete dimmed.
- [ ] Start a meeting from the window and open the menu bar menu while the model loads: it reads "Starting…" and cannot be clicked.

032 Choose the microphone

- [ ] In Settings, the menu lists the Mac's real microphones by name, with the current default named in the first entry.
- [ ] Choose a USB or headset mic, start a meeting, speak: Me lines come from that mic.
- [ ] Unplug the chosen mic during a meeting: recording carries on with the default. Plug it back in: it moves back.
- [ ] Plug a mic in while Settings is open, then open the menu: it is there.
- [ ] During a meeting, choose another microphone in Settings: within a second the Me lines come from the new one.

### Signing and release

025 Signing, notarization, local-only audit

- [ ] Run the dev-signing script; rebuild twice; macOS does not re-ask for mic or system audio permission.
- [ ] With Wi-Fi off and a model installed: record, stop, read the transcript. (The [Wi-Fi-off test](#wi-fi-off-test) above.)
- [ ] Once a Developer ID exists: the release script produces a notarized app that opens on another Mac. (Partly done on 2026-12-03: notarized, stapled, Gatekeeper accepts it on the build Mac. Not yet opened on another Mac.)
