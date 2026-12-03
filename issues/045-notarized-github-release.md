# 045: The GitHub release is signed with the Developer ID and notarized

Status: in progress · PRD: [06](../prds/06-integration-and-finish.md) · Lane: release · Depends on: 025, 035 · Owns: `.github/workflows/release.yml`, `scripts/notarize.sh`, `docs/release.md`, root `README.md`, `CONTRIBUTING.md`

## Goal

The draft release the workflow makes on a version bump is signed with the Developer ID, notarized and stapled, like the hand-made one from `scripts/release.sh`, so a download opens without Open Anyway. Asked for on 2026-12-03, after `scripts/release.sh` made the first notarized build (0.2.0-beta.1). The credentials come from repository secrets, which Francesco adds after this lands.

## Acceptance criteria

- [x] The workflow imports the Developer ID Application certificate (`.p12` and password) into a temporary keychain on the `macos-15` runner, builds with the hardened runtime, and the app and llama.cpp's six dylibs are signed with the identity.
- [x] It notarizes with an App Store Connect API key through `notarytool`, staples, and requires `spctl` to report `Notarized Developer ID`, for the app and for the disk image, before attaching anything. It still attaches the `.dmg`, the `.zip` and `SHA256SUMS.txt`.
- [x] Secrets come only from the six repository secrets, are passed only to the steps that use them and never printed. The `.p12` and `.p8` are written to the runner's temp folder and deleted, and the keychain is deleted, by a step that runs even on failure.
- [x] With a secret missing, the run fails at its first step and names it. No fallback to ad hoc signing.
- [x] `docs/release.md`, the workflow's header, README "Install" and `CONTRIBUTING.md` no longer say the GitHub build is unnotarized, and `docs/release.md` has the steps to export the `.p12`, create the API key and add each secret.
- [x] `actionlint` and `shellcheck` pass; the local-only audit passes.

## Manual checks

In `docs/release.md`, "Manual test list", under 045:

- [ ] After adding the secrets, push a new version: the run passes every step and the draft holds the three files.
- [ ] On another Apple Silicon Mac, the downloaded `.dmg` and `.zip` open without a Gatekeeper warning, the `.zip` also with Wi-Fi off.
- [ ] With one secret missing, the run fails at its first step and names it.

## Result

**Built**

- `.github/workflows/release.yml`: the macOS job now checks the six secrets first, imports the certificate into a temporary keychain (random password, Apple's Developer ID G2 intermediate added if the `.p12` lacks it), builds with `src-tauri/tauri.release.conf.json` (the same overlay as `scripts/release.sh`) with only `APPLE_SIGNING_IDENTITY` in the build's environment, repeats `scripts/release.sh`'s signature checks (steps 3 and 3b), notarizes and staples the app, makes a disk image with `hdiutil` from the stapled app, signs, notarizes and staples it, checks both with `spctl`, and deletes the keychain and key files in an `if: always()` step. Timeout raised from 60 to 90 minutes for the two notarizations.
- `scripts/notarize.sh`: submits one file with an API key, waits, and fails with the notary log unless Apple says `Accepted`. Used twice by the workflow.
- `src-tauri/tauri.github-release.conf.json` (ad hoc signing, `dmg` target) is no longer used by anything but is left in place: removing it touches `src-tauri/`, which under `CLAUDE.md` needs a version bump, and this change ships no new version.
- Docs: `docs/release.md` (status line, "GitHub release", new "Signing secrets", "Limits", "Release", manual test list), README (beta note, "Install", roadmap), `CONTRIBUTING.md`, `docs/known-gaps.md` ("Release").

**Checks (2026-12-03, on this Mac)**

- `actionlint` and `shellcheck scripts/notarize.sh` pass. `scripts/audit-local-only.sh` passes.
- The "Check the signatures" step, run as written against the notarized 0.2.0-beta.1 build from `scripts/release.sh`, passes: Developer ID Application, hardened runtime, the six dylibs signed by the same team. `xcrun stapler validate` and the `spctl` check (`source=Notarized Developer ID`) pass on that app.
- The disk image commands (`ditto`, Applications link, `hdiutil create -fs HFS+ -format UDZO`) make an image that `hdiutil verify` accepts, holding the app with its ticket still valid. Unsigned, it is `rejected` by the `spctl` check, as it should be.
- The secrets check fails naming all six when none is set, and refuses an identity that is not `Developer ID Application:`. `scripts/notarize.sh` exits 2 without a file and 1 without the key variables.

**Not verified**

- Nothing that needs the secrets has run: the keychain import, Tauri signing on the runner, both notarizations, stapling the disk image and its `spctl` check. The first run after the secrets are added is the test.
- Whether Gatekeeper's assessments are on by default on the `macos-15` runner. The workflow turns them on if not.
- A download opened on another Mac.

**Follow-ups**

- Delete `src-tauri/tauri.github-release.conf.json` in the next pull request that bumps the version anyway.
- `scripts/release.sh` could use `scripts/notarize.sh` and make the disk image too, so the two paths share one implementation.
