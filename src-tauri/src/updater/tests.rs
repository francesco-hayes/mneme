//! The updater plugin with Mneme's settings, on this Mac's file system, with
//! a stand-in app and archives signed by a throwaway test key (`fixtures/`).
//! No network: the release's `latest.json` is given as the plugin would have
//! read it, and the archive as it would have downloaded it.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::json;
use tauri::test::{MockRuntime, mock_builder, mock_context, noop_assets};
use tauri_plugin_updater::UpdaterExt;

use super::*;

const VERSION: &str = "9.9.9";
const ARCHIVE: &[u8] = include_bytes!("fixtures/Mneme.app.tar.gz");
const SIGNATURE: &str = include_str!("fixtures/Mneme.app.tar.gz.sig");
const SIGNED_FOR_OTHER_VERSION: &str =
    include_str!("fixtures/Mneme.app.tar.gz.signed-for-9.9.8.sig");
const OTHER_KEY: &str = include_str!("fixtures/Mneme.app.tar.gz.other-key.sig");
const TEST_KEY: &str = include_str!("fixtures/test-key.pub");

const NOT_SIGNED: &str =
    "The download is not signed with Mneme's update key, so it was not installed.";

/// A mock app with the updater plugin set up as `tauri.conf.json` sets it
/// up, but trusting the test key.
fn mock_app() -> tauri::App<MockRuntime> {
    let mut context = mock_context(noop_assets());
    let mut config = app_updater_config();
    config["pubkey"] = json!(TEST_KEY.trim());
    context
        .config_mut()
        .plugins
        .0
        .insert("updater".into(), config);
    mock_builder()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .build(context)
        .expect("the mock app builds")
}

/// The updater settings in `tauri.conf.json`.
fn app_updater_config() -> serde_json::Value {
    let config: serde_json::Value =
        serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
    config["plugins"]["updater"].clone()
}

/// A stand-in for the installed app, holding `old version`, in a temp
/// folder.
struct Installed {
    _dir: tempfile::TempDir,
    bundle: PathBuf,
}

impl Installed {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bundle = dir.path().join("Mneme.app");
        fs::create_dir_all(bundle.join("Contents/MacOS")).unwrap();
        fs::write(bundle.join("Contents/MacOS/mneme"), "old version\n").unwrap();
        Self { _dir: dir, bundle }
    }

    fn executable(&self) -> PathBuf {
        self.bundle.join("Contents/MacOS/mneme")
    }

    fn contents(&self) -> String {
        fs::read_to_string(self.executable()).unwrap()
    }
}

fn updater(app: &tauri::App<MockRuntime>, installed: &Installed) -> AppUpdater<MockRuntime> {
    AppUpdater {
        app: app.handle().clone(),
        pending: Mutex::new(None),
        executable: Some(installed.executable()),
    }
}

/// The `latest.json` the release workflow writes.
fn manifest(version: &str, url: &str, signature: &str) -> serde_json::Value {
    json!({
        "version": version,
        "pub_date": "2026-12-03T12:00:00Z",
        "platforms": { "darwin-aarch64": { "url": url, "signature": signature.trim() } }
    })
}

fn release_url(version: &str) -> String {
    format!(
        "https://github.com/francesco-hayes/mneme/releases/download/v{version}/Mneme-{version}-macos-arm64.app.tar.gz"
    )
}

/// What the plugin makes of a `latest.json`, as after `check`.
fn announced(
    app: &tauri::App<MockRuntime>,
    installed: &Installed,
    manifest: serde_json::Value,
) -> Update {
    let endpoint = mneme_update_check::update_manifest(VERSION).unwrap();
    app.updater_builder()
        .endpoints(vec![Url::parse(&endpoint).unwrap()])
        .unwrap()
        .executable_path(installed.executable())
        .build()
        .unwrap()
        .restore_update(manifest)
        .unwrap()
        .expect("9.9.9 is newer than the mock app")
}

#[test]
fn the_app_config_checks_signed_versions_and_names_no_endpoint() {
    let config = app_updater_config();
    assert_eq!(config["requireSignedVersion"], true);
    assert!(config.get("endpoints").is_none(), "{config}");
    for key in [
        "dangerousInsecureTransportProtocol",
        "dangerousAcceptInvalidCerts",
        "dangerousAcceptInvalidHostnames",
        "allowDowngrades",
    ] {
        assert!(config.get(key).is_none(), "{key} is set");
    }
}

#[test]
fn the_app_trusts_a_real_update_key_and_not_the_test_key() {
    let pubkey = app_updater_config()["pubkey"].as_str().unwrap().to_owned();
    assert_ne!(pubkey, TEST_KEY.trim());
    // As `pnpm tauri signer generate` writes it: base64 of a minisign
    // public key file.
    use base64::Engine as _;
    let decoded = base64::engine::general_purpose::STANDARD
        .decode(pubkey.as_bytes())
        .map(String::from_utf8);
    let Ok(Ok(text)) = decoded else {
        panic!(
            "plugins.updater.pubkey in tauri.conf.json is not a public key from `pnpm tauri signer generate` (docs/release.md, \"Update signing key\")"
        );
    };
    assert!(
        text.starts_with("untrusted comment: minisign public key"),
        "{text}"
    );
}

#[test]
fn a_signed_download_replaces_the_app_at_restart() {
    let app = mock_app();
    let installed = Installed::new();
    let updater = updater(&app, &installed);
    let update = announced(
        &app,
        &installed,
        manifest(VERSION, &release_url(VERSION), SIGNATURE),
    );

    updater.accept(VERSION, update, ARCHIVE.to_vec()).unwrap();
    // Accepting changes nothing on disk.
    assert_eq!(installed.contents(), "old version\n");

    updater.install(VERSION).unwrap();
    assert_eq!(installed.contents(), "new version\n");
    assert!(installed.bundle.join("Contents/Info.plist").exists());
}

#[test]
fn a_download_signed_with_another_key_is_refused() {
    let app = mock_app();
    let installed = Installed::new();
    let updater = updater(&app, &installed);
    let update = announced(
        &app,
        &installed,
        manifest(VERSION, &release_url(VERSION), OTHER_KEY),
    );
    let error = updater
        .accept(VERSION, update, ARCHIVE.to_vec())
        .unwrap_err();
    assert_eq!(error, NOT_SIGNED);
    assert_eq!(updater.install(VERSION).unwrap_err(), NOT_DOWNLOADED);
    assert_eq!(installed.contents(), "old version\n");
}

#[test]
fn a_changed_byte_is_refused() {
    let app = mock_app();
    let installed = Installed::new();
    let updater = updater(&app, &installed);
    let update = announced(
        &app,
        &installed,
        manifest(VERSION, &release_url(VERSION), SIGNATURE),
    );
    let mut bytes = ARCHIVE.to_vec();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    assert_eq!(
        updater.accept(VERSION, update, bytes).unwrap_err(),
        NOT_SIGNED
    );
    assert_eq!(installed.contents(), "old version\n");
}

#[test]
fn an_older_release_passed_off_as_this_version_is_refused() {
    // A real signature, but made for 9.9.8: a `latest.json` that says 9.9.9
    // cannot pair it with the newer version number.
    let app = mock_app();
    let installed = Installed::new();
    let updater = updater(&app, &installed);
    let update = announced(
        &app,
        &installed,
        manifest(VERSION, &release_url(VERSION), SIGNED_FOR_OTHER_VERSION),
    );
    assert_eq!(
        updater
            .accept(VERSION, update, ARCHIVE.to_vec())
            .unwrap_err(),
        NOT_SIGNED
    );
    assert_eq!(installed.contents(), "old version\n");
}

#[test]
fn a_manifest_for_another_version_or_another_place_is_refused() {
    let app = mock_app();
    let installed = Installed::new();
    let updater = updater(&app, &installed);

    let elsewhere = announced(
        &app,
        &installed,
        manifest(VERSION, "https://evil.invalid/Mneme.app.tar.gz", SIGNATURE),
    );
    let error = updater
        .accept(VERSION, elsewhere, ARCHIVE.to_vec())
        .unwrap_err();
    assert!(
        error.contains("points somewhere other than its release"),
        "{error}"
    );

    let other_release = announced(
        &app,
        &installed,
        manifest(VERSION, &release_url("9.9.8"), SIGNATURE),
    );
    let error = updater
        .accept(VERSION, other_release, ARCHIVE.to_vec())
        .unwrap_err();
    assert!(
        error.contains("points somewhere other than its release"),
        "{error}"
    );

    let other_version = announced(
        &app,
        &installed,
        manifest("9.9.10", &release_url(VERSION), SIGNATURE),
    );
    let error = updater
        .accept(VERSION, other_version, ARCHIVE.to_vec())
        .unwrap_err();
    assert!(error.contains("is for version 9.9.10"), "{error}");
    assert_eq!(installed.contents(), "old version\n");
}

#[test]
fn only_the_downloaded_version_is_installed() {
    let app = mock_app();
    let installed = Installed::new();
    let updater = updater(&app, &installed);
    assert_eq!(updater.install(VERSION).unwrap_err(), NOT_DOWNLOADED);
    let update = announced(
        &app,
        &installed,
        manifest(VERSION, &release_url(VERSION), SIGNATURE),
    );
    updater.accept(VERSION, update, ARCHIVE.to_vec()).unwrap();
    assert_eq!(updater.install("9.9.10").unwrap_err(), NOT_DOWNLOADED);
    assert_eq!(installed.contents(), "old version\n");
}

#[test]
fn the_bundle_is_found_only_inside_an_app() {
    let found = |path: &str| app_bundle(Path::new(path));
    assert_eq!(
        found("/Applications/Mneme.app/Contents/MacOS/mneme"),
        Some(PathBuf::from("/Applications/Mneme.app"))
    );
    assert_eq!(found("/Users/me/code/mneme/target/debug/mneme"), None);
    assert_eq!(found("/Applications/Mneme/Contents/MacOS/mneme"), None);
    assert_eq!(found("mneme"), None);
}
