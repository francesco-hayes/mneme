# Building, signing and releasing Mneme

**Notarized releases work by hand, and the GitHub workflow is set up for them.** On 2026-12-03 `scripts/release.sh` made the first one (0.2.0-beta.1), signed with the Alowh LLC Developer ID: Apple accepted it, the ticket was stapled, and Gatekeeper reported "Notarized Developer ID" on the build Mac. Not yet checked: opening that zip on a second Mac. The [GitHub release](#github-release) workflow now signs with the same Developer ID and notarizes the app and the disk image, but it has not run yet: it needs the [signing secrets](#signing-secrets), and until they are added a new version on `main` fails at the workflow's first step. Releases on GitHub before 0.2.0 were built ad hoc signed and are not notarized; 0.2.0 is to be the first one the workflow notarizes. The dev-signing script has not been run.

Contents: [Build](#build) · [Dev signing](#dev-signing) · [GitHub release](#github-release) · [Signing secrets](#signing-secrets) · [Update signing key](#update-signing-key) · [Release](#release) · [Local-only audit](#local-only-audit) · [Wi-Fi-off test](#wi-fi-off-test) · [Before a release](#before-a-release) · [Manual test list](#manual-test-list)

## Build

Requirements are in the [README](../README.md#requirements). From the repository root:

```sh
pnpm install
pnpm tauri build --debug    # target/debug/bundle/macos/Mneme.app
pnpm tauri build            # target/release/bundle/macos/Mneme.app
```

Neither command needs a certificate. The result is signed ad hoc by the linker, which is enough to run it on the Mac that built it. Its signature changes with every rebuild, so macOS forgets its microphone and system-audio permission each time. Dev signing fixes that.

Signing settings are kept out of `src-tauri/tauri.conf.json`. They live in two overlay files that the Tauri CLI merges over the main config when given with `--config`:

| File                                    | Used by                                       | Sets                                                         |
| --------------------------------------- | --------------------------------------------- | ------------------------------------------------------------ |
| `src-tauri/tauri.dev-signing.conf.json` | dev builds, by hand                           | signing identity `Mneme Dev Signing`, hardened runtime off   |
| `src-tauri/tauri.release.conf.json`     | `scripts/release.sh` and the Release workflow | hardened runtime on, `app` bundle only, no updater artifacts |

Neither file holds a credential. The Developer ID identity is never written to a file; it comes from the environment (on GitHub, from a repository secret).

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

A new version on `main` builds the Mac app, signs it with the Developer ID, has Apple notarize it, and puts it in a draft release on GitHub. You write the notes and publish the draft, so the release is never public without its download. There is no tag to make by hand. The workflow is `.github/workflows/release.yml`. It needs the eight [signing secrets](#signing-secrets), added once.

![Releasing a new version: set the version, push to main, GitHub checks it is new, builds the app, makes a draft release, you publish it](release-flow.svg)

### Make one

1. Set the new version: `pnpm bump 0.2.0`. It writes the version to `Cargo.toml` (`[workspace.package]`), `package.json` and the workspace crates in `Cargo.lock`.
2. Commit and push to `main`, or merge a pull request into it.
3. The Release workflow starts (Actions tab). Its first job checks whether `v0.2.0` is already tagged or released. If it is, the run stops there in a few seconds, which is what happens on every push that does not change the version.
4. For a new version it builds and signs the app (about 6 minutes), has Apple notarize the app and then the disk image (usually a few minutes each, sometimes longer when Apple's queue is busy), then tags the commit `v0.2.0` and creates a draft release named "Mneme 0.2.0" with these files:
   - `Mneme-<version>-macos-arm64.dmg`, the download for most people, notarized and stapled, holding the stapled app
   - `Mneme-<version>-macos-arm64.zip`, the same stapled app zipped
   - `Mneme-<version>-macos-arm64.app.tar.gz` and its `.sig`: the same stapled app, signed with Mneme's [update key](#update-signing-key), for Install inside the app (issue 047)
   - `latest.json`, which tells the app's updater the version, that archive's address and its signature
   - `SHA256SUMS.txt`

5. On the Releases page, edit the draft: replace the placeholder text with the release notes, check the files are there, and publish.

### Beta versions

A version with a pre-release part, such as `pnpm bump 0.2.0-beta.1` (or `-rc.1`), goes through the same steps, but its draft is marked as a **pre-release**. Once published it is listed on the Releases page for testers, and GitHub does not show it as the latest release, so the 0.1.0 download stays the one people find. Fix what the testers find, bump to `0.2.0-beta.2` for another round, and bump to plain `0.2.0` for the real release.

The app reports the full version, `0.2.0-beta.1`, in Finder and About. macOS takes it as given for an app downloaded outside the App Store.

If `Cargo.toml` and `package.json` have different versions, the check fails with an error saying so and nothing is built. `pnpm bump` keeps them the same.

To build a version again, for example after deleting its draft: delete its tag too (`git push origin :v0.2.0`), then push to `main` again. Or rebuild the files of an existing tag by hand: Actions, Release, Run workflow, and give it the tag. That replaces the files on its release, or makes a draft if it has none. It builds the tag's own code, so it only works for tags made after this workflow learned to notarize (they have `scripts/notarize.sh`); tags before 0.2.0 fail at the signing steps.

If a run fails before the end (a missing secret, Apple refusing the app, Apple's service down), nothing is tagged and no draft is made. Fix the cause and choose **Re-run failed jobs** on that run.

The tag is created by the workflow before the draft, so publishing the draft does not create a new tag. It is created with the workflow's own token, which does not start other workflows.

### What it does

On a GitHub-hosted Apple Silicon Mac (`macos-15`), after a quick check on Linux that the version is new:

1. Stops at once, naming them, if any of the eight signing secrets is missing or the identity is not a Developer ID Application certificate. There is no fallback to an ad hoc build.
2. Installs Node 24, pnpm (the version in `package.json`) and stable Rust, checks the version again, and runs the [local-only audit](#local-only-audit).
3. Imports the certificate into a temporary keychain with a random password, adds Apple's Developer ID intermediate certificate if the `.p12` lacks it, and deletes the `.p12` file.
4. Builds with `pnpm tauri build --config src-tauri/tauri.release.conf.json`, the same overlay as `scripts/release.sh`. Tauri signs the app and llama.cpp's six dylibs with the identity, with the hardened runtime and `src-tauri/Entitlements.plist`. Only the identity's name reaches this step, so Tauri does not notarize on its own.
5. Checks the signatures as `scripts/release.sh` does: valid, Developer ID Application, hardened runtime, the six dylibs signed by the app's team and no other dylib beside them. Then runs `scripts/check-bundle-links.sh`: the app and the six dylibs may link only each other and macOS's own libraries. A library from the runner, such as Homebrew's OpenSSL, is missing on most Macs and stops the app at launch; 0.2.1 shipped that way.
6. Zips the app and sends it to Apple with `scripts/notarize.sh` (`xcrun notarytool submit --wait` with the App Store Connect API key). Anything but `Accepted` prints the notary log and stops the run. It staples the ticket to the app and requires Gatekeeper (`spctl --assess`) to report `source=Notarized Developer ID`. If Gatekeeper's assessments are off on the runner, it turns them on first, so this check means something.
7. Makes the disk image with `hdiutil`: the stapled app and a link to Applications. Signs it with the identity, notarizes and staples it the same way, and requires Gatekeeper to report it as `Notarized Developer ID` too.
8. Packs the stapled app as `Mneme-<version>-macos-arm64.app.tar.gz` (`Mneme.app` at the top, no macOS metadata files), signs it with the update key for this version (`pnpm tauri signer sign --app-version`), checks the signature against the public key in `tauri.conf.json` with the same library and version check the app uses (`cargo run -p mneme-update-check --example verify-update`), and writes `latest.json`. Tauri's build does not make this archive (`createUpdaterArtifacts` is off), because it would hold the app before notarization. The key is only ever in the environment of this one step.
9. Deletes the temporary keychain and the key files. This step runs even when an earlier one fails or the run is cancelled.
10. Zips the stapled app, writes `SHA256SUMS.txt`, creates the tag and the draft release, or adds the files to the existing release for the tag, with `gh release`.

The actions it uses are pinned to commit hashes. Each secret is passed only to the steps that need it, never printed, and GitHub masks it in the log as well.

Because both the app and the disk image carry a stapled ticket, a download opens without a Gatekeeper warning, also on a Mac that is offline. Permissions should stay granted across updates, because macOS ties them to the bundle ID and the Developer ID team rather than to one build (not yet seen with two notarized versions).

Notarization sends the app to Apple, from the runner, at release time. The shipped app is not involved and sends nothing.

### Signing secrets

Do this once, and again when the certificate or the API key is replaced. Eight repository secrets, all needed; the last two are the [update signing key](#update-signing-key):

| Secret                               | What it is                                                                                |
| ------------------------------------ | ----------------------------------------------------------------------------------------- |
| `APPLE_CERT_P12_BASE64`              | the Developer ID Application certificate with its private key, exported as `.p12`, base64 |
| `APPLE_CERT_PASSWORD`                | the password the `.p12` was exported with                                                 |
| `APPLE_SIGNING_IDENTITY`             | the certificate's name, `Developer ID Application: <name> (<team ID>)`                    |
| `APPLE_API_KEY_P8_BASE64`            | an App Store Connect API key (`.p8` file), base64                                         |
| `APPLE_API_KEY_ID`                   | that key's ID                                                                             |
| `APPLE_API_ISSUER`                   | the issuer ID shown above the team keys in App Store Connect                              |
| `TAURI_SIGNING_PRIVATE_KEY`          | Mneme's update key, the private key file from `pnpm tauri signer generate`                |
| `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | the password it was made with                                                             |

**1. Export the certificate.** On the Mac that already signs releases (the certificate is in its login keychain):

1. Run `security find-identity -v -p codesigning` and copy the name in quotes that starts with `Developer ID Application:`. That is `APPLE_SIGNING_IDENTITY`.
2. Open Keychain Access, choose the **login** keychain and the **My Certificates** tab. Find that certificate and check it has a private key under it (the disclosure triangle).
3. Select the certificate, then **File → Export Items…**. Choose **Personal Information Exchange (.p12)**, save it outside the repository (for example `~/Desktop/developer-id.p12`), and set a strong password when asked. That password is `APPLE_CERT_PASSWORD`. macOS then asks for your login password to allow the export.

**2. Create the notary API key.** In App Store Connect ([appstoreconnect.apple.com](https://appstoreconnect.apple.com)), as the Account Holder or an Admin:

1. **Users and Access → Integrations → App Store Connect API → Team Keys.** The first time, the Account Holder has to choose **Request Access** and accept the terms.
2. Choose **+** (Generate API Key), name it `Mneme notarization`, give it the **Developer** role, and generate it.
3. Download the key, `AuthKey_<key ID>.p8`. Apple offers the download only once. The **Key ID** in its row is `APPLE_API_KEY_ID`; the **Issuer ID** above the list is `APPLE_API_ISSUER`.
4. Optional check, which uploads nothing: `xcrun notarytool history --key ~/Downloads/AuthKey_<key ID>.p8 --key-id <key ID> --issuer <issuer ID>` lists past submissions (empty is fine) instead of an authentication error.

**3. Add the secrets.** From the repository root, with the GitHub CLI signed in as a maintainer. Values come from files, pipes or a prompt, so none lands in the shell history:

```sh
base64 -i ~/Desktop/developer-id.p12 | gh secret set APPLE_CERT_P12_BASE64
gh secret set APPLE_CERT_PASSWORD        # prompts; paste the .p12 password
gh secret set APPLE_SIGNING_IDENTITY     # prompts; paste "Developer ID Application: ..."
base64 -i ~/Downloads/AuthKey_<key ID>.p8 | gh secret set APPLE_API_KEY_P8_BASE64
gh secret set APPLE_API_KEY_ID           # prompts; paste the key ID
gh secret set APPLE_API_ISSUER           # prompts; paste the issuer ID
gh secret list                           # the six names so far, no values
```

Or on github.com: the repository's **Settings → Secrets and variables → Actions → New repository secret**, once per name, pasting the output of `base64 -i <file>` for the two files.

**4. Clean up.** Delete the exported `.p12` (Keychain Access can export it again). Keep the `.p8` somewhere safe outside the repository, such as a password manager, or delete it: a lost key is revoked and replaced in App Store Connect, then the two key secrets are set again.

The next version pushed to `main` then builds a notarized release. If a version landed before the secrets were there, its run failed at the first step: re-run it.

Repository secrets reach workflows that run on a push to this repository or by hand. They are not given to pull requests from forks, and this workflow does not run on pull requests.

### Update signing key

Install inside the app (issue 047) puts a new version in place only if its archive is signed with Mneme's update key, for that version. The public half is in `src-tauri/tauri.conf.json` (`plugins.updater.pubkey`); it is not secret. The private half signs each release in the workflow. Until the public key is in the config, the test `the_app_trusts_a_real_update_key_and_not_the_test_key` fails, and so does the workflow's signature check.

Make it once, on your Mac, outside the repository:

```sh
pnpm tauri signer generate -w ~/.tauri/mneme-update.key
```

It asks for a password; choose a strong one. It writes `~/.tauri/mneme-update.key` (private) and `~/.tauri/mneme-update.key.pub` (public). Then:

```sh
cat ~/.tauri/mneme-update.key.pub   # paste this one line into plugins.updater.pubkey in src-tauri/tauri.conf.json
gh secret set TAURI_SIGNING_PRIVATE_KEY < ~/.tauri/mneme-update.key
gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD   # prompts; paste the password
```

Keep a copy of the private key and its password somewhere safe, such as a password manager.

- **If the key is lost**, releases can no longer be signed with it, and copies already installed will refuse anything signed with a new one. Make a new key, put its public half in the config, and publish a release; people install that one by hand from its page (Download), once. In-app updates work again from then on.
- **If the key leaks**, someone who could also put files on a Mneme release could get a version installed. Make a new key the same way and ship it in a release at once. Copies still on the old key keep trusting it until they update, so also delete the old key's secrets.

Releases made by hand with `scripts/release.sh` have no update archive or `latest.json`. The app offers them with Download, not Install.

### Limits

- **Apple Silicon only.** Intel Macs running macOS 14.4 could run Mneme, but whisper.cpp has not been built for `x86_64` here.
- **No Windows or Linux.** System audio capture and Move to Trash are macOS-only; elsewhere the app would record the microphone only.
- **No tests in the workflow.** Run the checks under [Before a release](#before-a-release) first. Some Rust tests read this Mac's real audio devices, which a hosted runner does not have.
- **A plain disk image.** It holds the app and an Applications link, with no background picture or volume icon.
- **Depends on Apple's notary service.** When it is slow or down the run waits, up to the job's 90-minute limit, or fails; re-run it later.
- **Old tags cannot be rebuilt.** Tags before 0.2.0 predate this signing and fail at its steps (see above).

## Release

Signed with a Developer ID and notarized, run by hand on your Mac. The [GitHub release](#github-release) workflow does the same on GitHub and is the usual way; this script is for a build made on your own Mac, for example to test signing before pushing a version.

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
3. Verifies the signature: valid, made by a Developer ID Application certificate, hardened runtime flag set. Checks llama.cpp's six dylibs the same way, then runs `scripts/check-bundle-links.sh` so no binary links a library from this Mac (such as Homebrew's OpenSSL) that another Mac may not have.
4. Zips the app and submits it with `xcrun notarytool submit --wait`. If Apple's answer is not `Accepted`, it prints the notary log and stops.
5. Staples the ticket to the app (`xcrun stapler staple`), validates it, and asks Gatekeeper (`spctl --assess`).
6. Writes `target/release/bundle/macos/Mneme-<version>-arm64.zip` and prints its SHA-256.

Then copy the zip to another Mac, unzip it, and open the app. It should open without a Gatekeeper warning, also with that Mac offline (the stapled ticket makes that possible).

Notarization uploads the app to Apple. It is the one step in this project that sends anything anywhere: it happens on the developer's machine or on the GitHub runner, at release time, and the shipped app is not involved.

## Local-only audit

```sh
scripts/audit-local-only.sh
```

The rule: nothing leaves the machine unless you point Mneme at a server. Exactly three workspace crates may open a network connection: the model downloader in `mneme-transcribe`, the notes server client in `mneme-chat-client` (PRD 07) and the opt-in update check in `mneme-update-check` (issue 046), each only through `ureq`. One plugin may too: `tauri-plugin-updater`, which downloads a new version only when the user presses Install (issue 047), through its own HTTP client, `reqwest`. The audit is read-only and runs offline. It exits 0 when everything passes and 1 on any violation. It checks:

1. **Dependencies outside the three network crates and the updater.** No crate on its denylist of network-capable crates (HTTP clients and servers, TLS stacks, WebSocket, QUIC, DNS, raw sockets, and `tokio` or `mio` with the `net` feature) may be reachable from any workspace crate without passing through `mneme-transcribe`, `mneme-chat-client`, `mneme-update-check` or `tauri-plugin-updater`. A fourth crate that depends on `ureq` fails here. The updater's client needs `tokio`'s and `mio`'s `net` feature, which Cargo then turns on for the whole app, and `tokio`'s `net` brings in `socket2`. These pass only after the audit has traced what turns them on (`cargo tree -e features -i`) back to packages that only the updater brings in (`reqwest`, `hyper-util`); anything else that turns one on fails. Tried on 2026-12-03 by adding `tokio` with `net` to `mneme-store`: it fails on `tokio`, `mio` and `socket2`.
2. **Dependencies inside the three network crates.** Within each of them, such crates may only be reached through `ureq`, the one allowed HTTP client.
3. **Plugins.** No updater other than `tauri-plugin-updater`, and no analytics or crash-reporting crate, in the dependency tree; no such package in `package.json` (so not the updater's JavaScript API either).
4. **Tauri configuration.** The content security policy exists, has a `default-src`, and names no remote source (`http://ipc.localhost` and `ipc:` are Tauri's in-process channel and are allowed). No plugin config but the updater's, which must have a public key and `requireSignedVersion` on, name no endpoint (the version comes from Mneme's own check) and turn on no `dangerous…` option or `allowDowngrades`. `createUpdaterArtifacts` stays off. No window or frontend loaded from a URL. Each overlay file is checked merged over the main config. Capabilities grant nothing to remote URLs and no network, shell or updater permission.
5. **Our own sources.** No socket type from the standard library (`std::net`, `TcpStream` and so on) is named in workspace code outside `crates/mneme-transcribe/src/models`, `crates/mneme-chat-client/src` and `crates/mneme-update-check/src`. (Each holds a test server on `127.0.0.1` used only by its tests.)

`scripts/audit-local-only.sh --list` prints the denylist. To see the check fail, name a crate that is present as if it were a network crate:

```sh
scripts/audit-local-only.sh --deny hound    # fails: hound is used outside the network crates
```

State on 2026-12-02 (issue 039): it passes. The network-capable crates in the tree are `ureq`, `ureq-proto`, `rustls`, `rustls-webpki` and `webpki-roots`, all behind `mneme-transcribe` or `mneme-chat-client` and `ureq`. `mneme-chat-client` also brings `security-framework` for the Keychain (not on the denylist; it is not used for connections). Tauri brings `http` and `url` (types only, not on the denylist) and `tokio` without `net`. Adding `ureq` to a third crate (tried with `mneme-store`, then reverted) fails check 1, and naming `std::net::TcpStream` in its sources fails check 5.

State on 2026-12-03 (issue 046): it passes with `mneme-update-check` as the third network crate, on the same `ureq` and TLS crates.

State on 2026-12-03 (issue 047): it passes with `tauri-plugin-updater`. Its stack is `reqwest`, `hyper`, `hyper-util`, `hyper-rustls`, `tokio-rustls`, `rustls-platform-verifier` and `rustls`; `tokio` and `mio` have `net`, turned on only by `reqwest` and `hyper-util`. An overlay with `endpoints`, `requireSignedVersion: false`, a `dangerous…` option or another plugin's config fails check 4.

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

Optional, with the network on: while a meeting records, `lsof -nP -i -a -p "$(pgrep -i -x mneme)"` should print nothing. It should list a connection only while a model is downloading, notes are being sent to a server you saved, an update check you turned on or asked for is running (to `api.github.com`, a few seconds), or a version you pressed Install for is downloading (to `github.com` and GitHub's download host).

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

045 Notarized GitHub release

- [ ] After adding the [signing secrets](#signing-secrets), push a new version: the run passes every step and the draft holds the `.dmg`, the `.zip` and `SHA256SUMS.txt` (and, from 047 on, the update archive, its `.sig` and `latest.json`).
- [ ] On another Apple Silicon Mac, download the `.dmg` in a browser, open it, drag Mneme to Applications and open it: no Gatekeeper warning. Do the same with the `.zip`, once with Wi-Fi off.
- [ ] Remove one secret (or run on a fork without them): the run fails at its first step and names the missing secret.

046 Update check

- [ ] In a built app with the automatic check on, a newer published release shows the notice within a minute of launch; Download opens its page in the browser.
- [ ] With Wi-Fi off, Check now in Settings says GitHub could not be reached, and nothing else changes.
- [ ] With the check off ("Not now"), Little Snitch or `nettop -p Mneme` shows no connection to `api.github.com` from Mneme.

047 Install from inside the app

- [ ] After the [update key](#update-signing-key) is set up, a new version's run passes the "Make and sign the update archive" step, and the draft holds `Mneme-<version>-macos-arm64.app.tar.gz`, its `.sig` and `latest.json`. Unpacking the archive gives a `Mneme.app` that `spctl --assess --type execute -vv` reports as `Notarized Developer ID`.
- [ ] Install the first version with 047 by hand into `/Applications`. Publish a newer pre-release with Include betas on. In the app, Install downloads it with progress, Restart now closes and reopens it, and Settings shows the new version.
- [ ] After that update, macOS does not ask again for microphone or system-audio permission, and meetings, settings and downloaded models are all there.
- [ ] With the update downloaded, start a meeting: Restart now is disabled and says why. Stop: Restart now works.
- [ ] Open the app from the mounted disk image: the notice offers Download, not Install, and Settings says to move Mneme to Applications.
- [ ] With Wi-Fi off, Install fails with a clear message and the app keeps working; Try again works once Wi-Fi is back.
- [ ] Little Snitch (or `nettop`): nothing is downloaded from GitHub until Install is pressed.
