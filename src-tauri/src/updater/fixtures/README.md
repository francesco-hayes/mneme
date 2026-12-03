# Update test fixtures (issue 047)

Used by `src-tauri/src/updater/tests.rs`. Nothing here is trusted by the app: `test-key.pub` is a throwaway key made only for these tests, and its private key was not kept.

- `Mneme.app.tar.gz`: a stand-in app, `Mneme.app/Contents/MacOS/mneme` holding `new version`, packed as the release workflow packs the real one (`COPYFILE_DISABLE=1 tar --no-mac-metadata -czf`).
- `Mneme.app.tar.gz.sig`: its signature with the test key, for version 9.9.9 (`pnpm tauri signer sign --app-version 9.9.9`).
- `Mneme.app.tar.gz.signed-for-9.9.8.sig`: the same file signed with the test key for version 9.9.8.
- `Mneme.app.tar.gz.other-key.sig`: the same file signed with another throwaway key, for 9.9.9.
- `test-key.pub`: the test public key, as `tauri.conf.json` holds one.

To change them, make a new test key with `pnpm tauri signer generate --ci -p "" -w <temp path>`, repack, sign all three again, and replace `test-key.pub`. Do not commit the private keys.
