//! Installing a new version from inside the app (issue 047), with Tauri's
//! updater plugin. Called from Rust only: the webview has no updater
//! permission.
//!
//! The version comes from Mneme's own check (`mneme-update-check`), never
//! from the plugin: the plugin is pointed at that one release's `latest.json`,
//! a URL built from a constant and the checked version. It downloads the
//! archive the file names, checks its minisign signature against the public
//! key in `tauri.conf.json` and the version the signature was made for
//! (`requireSignedVersion`), and keeps it in memory. Restart now hands the
//! same bytes back to the plugin, which checks them again and swaps the app
//! on disk; the running app is untouched until it restarts.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use tauri::{AppHandle, Runtime, Url};
use tauri_plugin_updater::{Error, Update, UpdaterExt};

use crate::app::Result;

/// The most the check of `latest.json` and then the download may take, each.
/// The archive is the whole app, tens of MB.
const TIMEOUT: Duration = Duration::from_secs(30 * 60);

const NOT_A_VERSION: &str = "That is not a version of Mneme.";
const NOT_DOWNLOADED: &str = "That version has not been downloaded. Press Install again.";

/// A download that passed the signature check, waiting for Restart now.
struct Pending {
    version: String,
    update: Update,
    bytes: Vec<u8>,
}

pub struct AppUpdater<R: Runtime> {
    app: AppHandle<R>,
    pending: Mutex<Option<Pending>>,
    /// Where the running app is: `None` for the real app, which uses the
    /// running executable. Tests point it at a stand-in.
    executable: Option<PathBuf>,
}

impl<R: Runtime> AppUpdater<R> {
    pub fn new(app: AppHandle<R>) -> Self {
        Self {
            app,
            pending: Mutex::new(None),
            executable: None,
        }
    }

    /// Downloads `version`'s archive and checks its signature. Blocks.
    pub fn download(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()> {
        let manifest = mneme_update_check::update_manifest(version).ok_or(NOT_A_VERSION)?;
        let manifest = Url::parse(&manifest).map_err(|e| e.to_string())?;
        let mut builder = self
            .app
            .updater_builder()
            .endpoints(vec![manifest])
            .map_err(message)?
            .no_proxy()
            .timeout(TIMEOUT);
        if let Some(executable) = &self.executable {
            builder = builder.executable_path(executable);
        }
        let updater = builder.build().map_err(message)?;
        let update = tauri::async_runtime::block_on(updater.check())
            .map_err(message)?
            .ok_or_else(|| format!("Mneme {version} is not newer than this version."))?;
        check_release(version, &update)?;
        let mut received = 0u64;
        let bytes = tauri::async_runtime::block_on(update.download(
            |chunk, total| {
                received += chunk as u64;
                progress(received, total);
            },
            || {},
        ))
        .map_err(message)?;
        self.accept(version, update, bytes)
    }

    /// Keeps a download for Restart now, once it is for `version`, from
    /// `version`'s release, and carries Mneme's update signature for it.
    /// `download` has checked the signature already; checking again costs
    /// little and keeps this the one place a download is accepted.
    fn accept(&self, version: &str, update: Update, bytes: Vec<u8>) -> Result<()> {
        check_release(version, &update)?;
        update.verify(&bytes).map_err(message)?;
        *self.pending.lock().unwrap_or_else(PoisonError::into_inner) = Some(Pending {
            version: version.to_owned(),
            update,
            bytes,
        });
        Ok(())
    }

    /// Replaces the app on disk with the downloaded `version`. The bytes are
    /// checked against the signature again first. On failure the download is
    /// kept, so Restart now can be tried again.
    pub fn install(&self, version: &str) -> Result<()> {
        let pending = self.pending.lock().unwrap_or_else(PoisonError::into_inner);
        let pending = pending
            .as_ref()
            .filter(|pending| same_version(&pending.version, version))
            .ok_or(NOT_DOWNLOADED)?;
        pending.update.install(&pending.bytes).map_err(message)
    }
}

/// The release's `latest.json` must announce `version`, and name an archive
/// among `version`'s own release files.
fn check_release(version: &str, update: &Update) -> Result<()> {
    if !same_version(&update.version, version) {
        return Err(format!(
            "The update file of Mneme {version} is for version {}, so it was not used.",
            update.version
        ));
    }
    let files = mneme_update_check::release_files(version).ok_or(NOT_A_VERSION)?;
    if !update.download_url.as_str().starts_with(&files) {
        return Err(format!(
            "The update file of Mneme {version} points somewhere other than its release, so it was not used."
        ));
    }
    Ok(())
}

fn same_version(a: &str, b: &str) -> bool {
    match (
        semver::Version::parse(a.trim()),
        semver::Version::parse(b.trim()),
    ) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// The running `.app` bundle: three levels above the executable
/// (`Mneme.app/Contents/MacOS/mneme`), or `None` when the executable is not
/// in one (`tauri dev`).
pub fn app_bundle(executable: &Path) -> Option<PathBuf> {
    let macos = executable.parent()?;
    let contents = macos.parent()?;
    let bundle = contents.parent()?;
    let named = |path: &Path, name: &str| path.file_name().and_then(|n| n.to_str()) == Some(name);
    let is_app = bundle.extension().and_then(|e| e.to_str()) == Some("app");
    (named(macos, "MacOS") && named(contents, "Contents") && is_app).then(|| bundle.to_owned())
}

/// The plugin's error as one sentence for the window.
fn message(error: Error) -> String {
    match error {
        Error::Minisign(_)
        | Error::Base64(_)
        | Error::SignatureUtf8(_)
        | Error::MissingSignedVersion
        | Error::SignedVersionMismatch { .. } => {
            "The download is not signed with Mneme's update key, so it was not installed.".into()
        }
        Error::Reqwest(error) if error.is_timeout() => {
            "GitHub did not answer in time. Try again later.".into()
        }
        Error::Reqwest(error) if error.is_connect() => {
            "Could not reach GitHub. Check the connection and try again.".into()
        }
        Error::Reqwest(error) => format!("The download failed: {error}."),
        Error::Network(why) => format!("The download failed: {why}."),
        Error::ReleaseNotFound | Error::Serialization(_) => {
            "The release's update file could not be read.".into()
        }
        Error::TargetNotFound(_) | Error::TargetsNotFound(_) => {
            "The release has no update for this Mac.".into()
        }
        Error::PreviousAppNotRestored(path) => format!(
            "The update could not be installed, and the previous Mneme was left at {}. Move it back to Applications.",
            path.display()
        ),
        Error::TempDirNotOnSameMountPoint => {
            "Mneme can't replace itself where it is now. Move it to your Applications folder to update it from here.".into()
        }
        Error::Io(error) if error.kind() == std::io::ErrorKind::PermissionDenied => {
            "Mneme was not allowed to replace itself. Try again and enter an administrator's password when asked.".into()
        }
        Error::Io(error) => format!("The update could not be installed: {error}."),
        other => format!("The update could not be installed: {other}."),
    }
}

#[cfg(test)]
mod tests;
