# Notes for Claude

## Every app change ships as a pre-release

A branch that changes the app bumps the version to the next pre-release in the same PR, so merging it to `main` makes a draft pre-release on GitHub (`.github/workflows/release.yml`, `docs/release.md#github-release`).

- **What counts as an app change:** anything under `src/`, `src-tauri/` or `crates/`, or a dependency change in `package.json`, `pnpm-lock.yaml`, `Cargo.toml` or `Cargo.lock`. Changes only to docs, `issues/`, `prds/`, `spikes/`, `.github/` or scripts don't get a bump.
- **How:** run `git fetch --tags` first, then `pnpm bump <next>`. That sets `Cargo.toml`, `package.json` and `Cargo.lock` together. Never edit the version by hand. Make the bump its own commit, last on the branch.
- **The next version:** increase the pre-release number of the current version: `0.2.0-beta.1` → `0.2.0-beta.2`. If the current version is a plain release (`0.2.0`), pick by what the change is, following semantic versioning: a bug fix or small change starts the next patch's betas (`0.2.1-beta.1`); a new feature starts the next minor's betas (`0.3.0-beta.1`). Skip any number that already has a tag (`git tag --list 'v*'`), because the workflow builds nothing for a version that is already tagged.
- **If `main` moves first:** when `main` has bumped the version since the branch was made, rebase and bump again to the next free number. Two PRs must never land the same version.
- **Never** bump to a plain version (`0.2.0`), or start a new major's betas (`1.0.0-beta.1`), unless the user asks. That is the real release, and only the user decides when it happens.
- **After merge:** the workflow tags the commit and makes a draft pre-release. The user writes the notes and publishes it. Don't publish, edit or delete releases or tags.
- Say in the PR body which version the PR ships as.
