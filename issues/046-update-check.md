# 046: Tell people when a new version is out, if they want to know

Status: done · PRD: [06](../prds/06-integration-and-finish.md), [00](../prds/00-foundation.md) · Lane: several · Depends on: 035, 045 · Owns: `crates/mneme-update-check/` (new), the update keys in `crates/mneme-store/src/settings.rs`, `src-tauri/src/app/updates.rs` (new) and its commands, the update parts of `src/`, `scripts/audit-local-only.sh`, the local-only rules in `README.md`, PRD 00 and `docs/release.md`, one `members` line in the root `Cargo.toml`

## Goal

Make it easy to find out that a new Mneme is out, and leave the choice to the user. Asked for on 2026-12-03. Mneme only ever tells: it never downloads or installs anything. **Download** opens the release page in the browser, and the user installs the new version the way they installed this one.

Checking is opt-in, because the app promises that nothing leaves the Mac unless you point it somewhere. The automatic check is off until the user turns it on, and **Check now** in Settings works either way.

## Scope

1. **`mneme-update-check`**, a new crate and the third that may open a network connection, through `ureq` like the other two. It makes one `GET https://api.github.com/repos/francesco-hayes/mneme/releases`. HTTPS only, no redirects, no proxy from the environment, a 10 s connect and 20 s response timeout, and a 4 MB cap on the body. It sends nothing about the user: no cookies or identifiers, only a `User-Agent` of `Mneme/<version>`, which GitHub requires. It skips drafts, tags that are not `v` plus a semantic version, and releases without a `.dmg` or `.zip` to download. It picks the newest release that is newer than the running version: plain releases only, or betas too when asked. The release page URL is built from a constant and a checked version, never taken from the response.
2. **Settings**: `updateChecks` (`null` until the user answers, then `true` or `false`), `updateBetas` (off by default) and `skippedVersion`.
3. **The core**: a check thread that, while `updateChecks` is on, checks shortly after launch and then once a day while the app is open. It wakes when the setting is turned on. Commands `get_update_status`, `check_for_updates` and `open_update_page`, and the `update-status` event. Changing `updateBetas` recomputes the result from the releases already fetched, without asking GitHub again. A failed automatic check is only logged.
4. **The window**:
   - A one-line notice above the recording bar. The first time the app opens with a model installed, it asks: "Get told when a new version of Mneme is out?" with **Turn on** and **Not now**. Once there is a newer version: "Mneme X is available." with **Download**, **Skip this version** and **Later**.
   - An **Updates** section in Settings with the automatic check switch, the betas switch, and **Check now**, which shows the result in place.
5. **The local-only rules**: the audit allows three network crates. The README, PRD 00 and `docs/release.md` say that update checks happen only when the user turns them on or presses Check now.

## Acceptance criteria

- [x] Crate tests run against a local test server: a release list is read, drafts are skipped, as are odd tags and releases with nothing to download; betas count only when asked for; a newer plain release beats the running beta. They also check that 403 and 429 give a "try again later" error, other statuses and bad JSON give a clear error, a redirect is refused, and the request carries the user agent and no cookie.
- [x] Settings store tests: the three keys read, write and clear, and a file without them reads as not asked, betas off and nothing skipped.
- [x] Core tests: a check stores and sends the status. Turning betas on or off changes `update` without a new fetch. `open_update_page` opens only the GitHub release page of a valid version. The check thread checks once when `updateChecks` is turned on and never while it is off or unanswered.
- [x] Frontend tests against the mock: the first-time question and both answers; the notice for a newer version and its three buttons; a skipped version not shown again; Settings' switches and Check now (up to date, newer, error).
- [x] `scripts/audit-local-only.sh` passes with three network crates. `cargo test`, clippy, fmt, `pnpm test`, `pnpm lint` and the type check pass.

## Manual checks

- [ ] In a built app with the automatic check on, a newer published release shows the notice within a minute of launch; Download opens its page in the browser.
- [ ] With Wi-Fi off, Check now says GitHub could not be reached and nothing else changes.
- [ ] With the check off and the question answered "Not now", Little Snitch (or `nettop`) shows no connection to `api.github.com` from Mneme.

## Result

Done on 2026-12-03, on `feature/046-update-check` from `main` at `9d0ddfd`.

**Built**

- `crates/mneme-update-check/`: `fetch_releases(app_version)` makes one `GET` to `api.github.com/repos/francesco-hayes/mneme/releases?per_page=30` on `ureq` 3.5.2, with the same features as the other two network crates. HTTPS only, no redirects, no proxy, 10 s resolve and connect, 20 s for the whole request, a 4 MB body cap. Headers: `User-Agent: Mneme/<version>`, `Accept: application/vnd.github+json` and the API version; no cookies or auth. It has `parse_releases` (drafts, non-`v`-semver tags and releases without a `.dmg`/`.zip` dropped), `newest(current, releases, include_betas)`, `release_page(version)` (a constant plus a checked semver, never a URL from the answer) and `CheckError`, whose messages are one sentence each. `semver` 1.0.28 was already in the tree.
- Settings store: `updateChecks` (`Option<bool>`, `None` = not asked), `updateBetas`, `skippedVersion`.
- Core (`src-tauri/src/app/updates.rs`):
  - The releases from the last check are kept, and the status is worked out from them and the settings: current version, `checked`, `automaticChecks` and the newest newer `update` with its `skipped` mark. So betas and Skip need no new request.
  - `check_for_updates`, `update_status`, `open_update_page(version)` and `start_update_checks`. The thread checks 20 s after launch, then every 24 h, at once when the setting is turned on, and an hour after a failure. It never runs while the setting is off or unanswered, and it ends at quit.
  - Commands `get_update_status`, `check_for_updates` and `open_update_page`; event `update-status`. The host opens only `https://` pages, with `/usr/bin/open`.
- Window:
  - `UpdatesProvider` and `useUpdates`, and `UpdateNotice` above the recording bar (not on First run): the question with Turn on and Not now, then Download, Skip this version and Later.
  - `UpdatesSection` in Settings: two switches, Check now and Download.
  - Contract additions in `src/lib/api/types.ts`. The mock has `update-question` and `update-available` scenarios and the `setLatestUpdate`, `runUpdateCheck` and `updatePagesOpened` controls. The mock's default `updateChecks` is `false`, so the question does not show in unrelated tests.
- Rules: the audit allows `mneme-update-check` as the third network crate (checks 1, 2 and 5). README, `CONTRIBUTING.md`, PRD 00 and `docs/release.md` are updated, and the manual checks for 046 are added to the release test list.

**Checks (2026-12-03, on this Mac)**

- `cargo test` for `mneme-update-check` (11, against a localhost test server), `mneme-store` and `mneme` (94 in the app crate, 8 of them new update tests) all pass. `cargo clippy -D warnings` and `cargo fmt --check` are clean.
- `pnpm test`: 512 passed, 18 of them new across `UpdateNotice.test.tsx`, `UpdatesSection.test.tsx` and `mock.test.ts`. `pnpm lint` and `tsc -b` are clean.
- `scripts/audit-local-only.sh` passes.
- Browser preview against the mock: the question, the offer, Skip and the Settings section look right.
- Debug build (`pnpm tauri build --debug`) on this Mac: the question shows on an existing settings file, and Check now in Settings asked GitHub and answered "You have the latest version." (0.2.0, betas off). The question was left unanswered.

**Not verified**

- An automatic check finding a newer release in a built app, and Download opening the browser; no newer release exists yet.
- Check now with Wi-Fi off, and the absence of traffic with the check off, by a network monitor. Both are covered by tests with fakes only.

**Follow-ups**

- With the GitHub build now notarized (045), Download could later become install-and-restart through Tauri's updater. That needs an update signing key, `latest.json` on each release and the audit's updater rule changed. It is a separate decision.
