//! Telling the user that a newer Mneme is out (issue 046).
//!
//! Mneme asks GitHub only when the user turned the automatic check on
//! (`updateChecks`) or pressed Check now. The automatic check runs on its own
//! thread: shortly after launch, then once a day while the app is open, and
//! at once when the setting is turned on. A failed automatic check is logged
//! and tried again an hour later; a failed Check now is the command's error.
//!
//! The releases from the last check are kept, so turning betas on or off
//! changes what is offered without asking GitHub again. `open_update_page`
//! opens the release page in the browser.
//!
//! Installing from inside the app (issue 047) happens only when the user
//! presses Install, and only for the version on offer, whose release has a
//! `latest.json`. The host downloads it and checks its signature; the app on
//! disk is replaced only at Restart now, and never while a meeting records or
//! notes are being enhanced.

use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard, OnceLock, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mneme_store::Settings;
use mneme_update_check::{self as update_check, Release};

use super::{AppCore, QUITTING, Recording, Result, log};
use crate::dto;

/// The version running.
pub const APP_VERSION: &str = env!("CARGO_PKG_VERSION");

/// How long after launch the first automatic check waits, so it does not
/// compete with the start of the app.
#[cfg(not(test))]
const FIRST_CHECK_DELAY: Duration = Duration::from_secs(20);
#[cfg(test)]
const FIRST_CHECK_DELAY: Duration = Duration::ZERO;
/// Time between automatic checks.
const CHECK_INTERVAL: Duration = Duration::from_secs(24 * 60 * 60);
/// Time before an automatic check that failed is tried again.
const RETRY_AFTER: Duration = Duration::from_secs(60 * 60);
/// The longest the check thread sleeps before looking again. It also lets
/// the thread notice that the core is gone.
#[cfg(not(test))]
const MAX_SLEEP: Duration = Duration::from_secs(60);
#[cfg(test)]
const MAX_SLEEP: Duration = Duration::from_millis(50);

const NOT_A_VERSION: &str = "That is not a version of Mneme.";
const NOT_OFFERED: &str = "That version is not the one on offer. Check for updates again.";
const NOT_INSTALLABLE: &str =
    "That version can't be installed from inside Mneme. Download it from its page.";
const OTHER_DOWNLOAD: &str = "Another version is being downloaded.";
const NOT_READY: &str = "No new version has been downloaded yet.";
const STOP_FIRST: &str = "Stop the recording first. Mneme restarts once the meeting is saved.";
const NOTES_FIRST: &str =
    "Mneme is enhancing notes. Restart once that is done, or cancel it first.";
pub(super) const UPDATING: &str = "Mneme is installing an update and will restart.";
/// Where a copy cannot update itself (issue 047).
pub(super) const NOT_AN_APP: &str = "Only the installed Mneme app can update itself.";
pub(super) const MOVE_FIRST: &str = "Mneme can't replace itself where it is now. Move it to your Applications folder to update it from here.";

/// How often download progress is sent to the window, at most.
const PROGRESS_EVERY: Duration = Duration::from_millis(250);

/// What the core knows about updates.
#[derive(Debug, Default)]
pub(super) struct Updates {
    /// What the last successful check found. `None` before one.
    releases: Option<Vec<Release>>,
    /// When the next automatic check is due, once the check thread runs.
    /// `None` until then: no thread, no automatic check.
    next_automatic: Option<Instant>,
    /// Installing from inside the app: what is under way, ready or failed.
    install: Option<Install>,
    /// When download progress was last sent.
    progress_sent: Option<Instant>,
    /// Why this copy cannot update itself, worked out once.
    blocked: OnceLock<Option<String>>,
}

/// One install from inside the app (issue 047).
#[derive(Debug, Clone, PartialEq, Eq)]
enum Install {
    Downloading {
        version: String,
        received: u64,
        total: Option<u64>,
    },
    /// Downloaded and its signature checked; Restart now installs it.
    Ready {
        version: String,
    },
    Failed {
        version: String,
        error: String,
    },
}

impl Install {
    fn dto(&self) -> dto::UpdateInstall {
        let (version, state, received, total, error) = match self {
            Install::Downloading {
                version,
                received,
                total,
            } => (version, "downloading", *received, *total, None),
            Install::Ready { version } => (version, "ready", 0, None, None),
            Install::Failed { version, error } => (version, "failed", 0, None, Some(error.clone())),
        };
        dto::UpdateInstall {
            version: version.clone(),
            state,
            received_bytes: received,
            total_bytes: total,
            error,
        }
    }
}

/// Why a copy of Mneme at `bundle` (its `.app`) cannot replace itself, or
/// `None` when it can. Not from an app at all (`tauri dev`), from a path
/// macOS translocated, or on a read-only volume (the disk image) it cannot.
/// A folder the user may not write to is fine: the updater then asks for an
/// administrator's password, as the Finder would.
pub(super) fn install_blocker(bundle: Option<&Path>) -> Option<String> {
    let Some(bundle) = bundle else {
        return Some(NOT_AN_APP.to_owned());
    };
    if bundle.extension().and_then(|e| e.to_str()) != Some("app") {
        return Some(NOT_AN_APP.to_owned());
    }
    if bundle.to_string_lossy().contains("/AppTranslocation/") {
        return Some(MOVE_FIRST.to_owned());
    }
    let parent = bundle.parent()?;
    let probe = parent.join(format!(".mneme-update-probe-{}", std::process::id()));
    match OpenOptions::new().write(true).create_new(true).open(&probe) {
        Ok(file) => {
            drop(file);
            let _ = std::fs::remove_file(&probe);
            None
        }
        Err(error) if error.kind() == ErrorKind::ReadOnlyFilesystem => Some(MOVE_FIRST.to_owned()),
        Err(_) => None,
    }
}

impl AppCore {
    fn updates(&self) -> MutexGuard<'_, Updates> {
        self.updates.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the last check found, without asking anyone.
    pub fn update_status(&self) -> dto::UpdateStatus {
        let settings = self.settings.get();
        let updates = self.updates();
        self.status_of(&updates, &settings)
    }

    fn status_of(&self, updates: &Updates, settings: &Settings) -> dto::UpdateStatus {
        let current = self.host.app_version();
        let update = self.offered(updates, settings).map(|release| {
            let version = release.version.to_string();
            dto::UpdateInfo {
                skipped: settings.skipped_version.as_deref() == Some(version.as_str()),
                version,
                prerelease: release.is_beta(),
                published_at: release.published_at.clone(),
                installable: release.installable,
            }
        });
        dto::UpdateStatus {
            current_version: current,
            checked: updates.releases.is_some(),
            automatic_checks: settings.update_checks,
            update,
            install: updates.install.as_ref().map(Install::dto),
            install_blocked: self.blocked(updates),
        }
    }

    /// The newest newer release, with betas if the settings ask for them.
    fn offered<'a>(&self, updates: &'a Updates, settings: &Settings) -> Option<&'a Release> {
        let current = self.host.app_version();
        updates
            .releases
            .as_deref()
            .and_then(|releases| update_check::newest(&current, releases, settings.update_betas))
    }

    fn blocked(&self, updates: &Updates) -> Option<String> {
        updates
            .blocked
            .get_or_init(|| install_blocker(self.host.app_bundle().as_deref()))
            .clone()
    }

    fn send_status(&self, updates: &Updates) {
        let status = self.status_of(updates, &self.settings.get());
        self.host.update_status(&status);
    }

    /// Starts downloading `version`, the one on offer, to install it from
    /// inside the app (issue 047), and returns at once. Progress, then
    /// `ready` or `failed`, arrive in the update status. Pressing it again
    /// while it downloads or once it is ready does nothing.
    pub fn install_update(&self, version: &str) -> Result<()> {
        let settings = self.settings.get();
        let mut updates = self.updates();
        let release = self
            .offered(&updates, &settings)
            .filter(|release| release.version.to_string() == version.trim())
            .ok_or(NOT_OFFERED)?;
        if !release.installable {
            return Err(NOT_INSTALLABLE.to_owned());
        }
        let version = release.version.to_string();
        if let Some(why) = self.blocked(&updates) {
            return Err(why);
        }
        if self.quitting.load(Ordering::SeqCst) || self.updating.load(Ordering::SeqCst) {
            return Err(QUITTING.to_owned());
        }
        match &updates.install {
            Some(Install::Downloading { version: now, .. }) if *now == version => return Ok(()),
            Some(Install::Downloading { .. }) => return Err(OTHER_DOWNLOAD.to_owned()),
            Some(Install::Ready { version: now }) if *now == version => return Ok(()),
            _ => {}
        }
        let core = self.me.upgrade().ok_or(QUITTING)?;
        updates.install = Some(Install::Downloading {
            version: version.clone(),
            received: 0,
            total: None,
        });
        updates.progress_sent = Some(Instant::now());
        let status = self.status_of(&updates, &settings);
        drop(updates);
        self.host.update_status(&status);

        let spawned = thread::Builder::new()
            .name("update-download".to_owned())
            .spawn(move || core.download_update(&version));
        if let Err(error) = spawned {
            let error = format!("Could not start the download: {error}");
            let mut updates = self.updates();
            updates.install = Some(Install::Failed {
                version: version_of(&updates),
                error: error.clone(),
            });
            self.send_status(&updates);
            return Err(error);
        }
        Ok(())
    }

    /// The download thread: asks the host for the archive and keeps the
    /// outcome.
    fn download_update(&self, version: &str) {
        let result = self.host.download_update(version, &mut |received, total| {
            self.download_progress(version, received, total);
        });
        let mut updates = self.updates();
        updates.install = Some(match result {
            Ok(()) => Install::Ready {
                version: version.to_owned(),
            },
            Err(error) => {
                log(format_args!("downloading update {version}: {error}"));
                Install::Failed {
                    version: version.to_owned(),
                    error,
                }
            }
        });
        self.send_status(&updates);
    }

    fn download_progress(&self, version: &str, received: u64, total: Option<u64>) {
        let mut updates = self.updates();
        let Some(Install::Downloading {
            version: now,
            received: was,
            total: size,
        }) = &mut updates.install
        else {
            return;
        };
        if now != version {
            return;
        }
        *was = received;
        *size = total;
        let due = updates
            .progress_sent
            .is_none_or(|sent| sent.elapsed() >= PROGRESS_EVERY);
        if due {
            updates.progress_sent = Some(Instant::now());
            self.send_status(&updates);
        }
    }

    /// Installs the downloaded version and restarts Mneme into it (Restart
    /// now). Refused while a meeting records, starts or stops, and while
    /// notes are being enhanced. Until the app on disk is replaced, a start
    /// or an enhancement is refused; if replacing it fails, they work again
    /// and the running app carries on as it was.
    pub fn restart_to_update(&self) -> Result<()> {
        let version = match &self.updates().install {
            Some(Install::Ready { version }) => version.clone(),
            _ => return Err(NOT_READY.to_owned()),
        };
        {
            let recording = self.recording();
            if self.quitting.load(Ordering::SeqCst) {
                return Err(QUITTING.to_owned());
            }
            if !matches!(*recording, Recording::Idle) {
                return Err(STOP_FIRST.to_owned());
            }
            if self.enhancing_meeting().is_some() {
                return Err(NOTES_FIRST.to_owned());
            }
            if self.updating.swap(true, Ordering::SeqCst) {
                // Already under way.
                return Ok(());
            }
        }
        // Not under the recording lock: replacing the app can ask for an
        // administrator's password on the main thread, which may itself be
        // waiting for that lock.
        if let Err(error) = self.host.install_update(&version) {
            self.updating.store(false, Ordering::SeqCst);
            log(format_args!("installing update {version}: {error}"));
            let mut updates = self.updates();
            updates.install = Some(Install::Failed {
                version,
                error: error.clone(),
            });
            self.send_status(&updates);
            return Err(error);
        }
        self.host.restart();
        Ok(())
    }

    /// Asks GitHub now, whatever `updateChecks` says (Check now), keeps
    /// what it found and sends it to the window.
    pub fn check_for_updates(&self) -> Result<dto::UpdateStatus> {
        let releases = self.host.fetch_releases()?;
        let settings = self.settings.get();
        let status = {
            let mut updates = self.updates();
            updates.releases = Some(releases);
            // A check just happened; the next automatic one can wait a day.
            if updates.next_automatic.is_some() {
                updates.next_automatic = Some(Instant::now() + CHECK_INTERVAL);
            }
            self.status_of(&updates, &settings)
        };
        self.host.update_status(&status);
        Ok(status)
    }

    /// Opens the GitHub page of `version`'s release in the browser. The page
    /// is built from the version, which must be a semantic version.
    pub fn open_update_page(&self, version: &str) -> Result<()> {
        let url = update_check::release_page(version).ok_or(NOT_A_VERSION)?;
        self.host.open_web_page(&url)
    }

    /// Called after every settings change: wakes the check thread when the
    /// automatic check was turned on, and sends a new status when the
    /// automatic check, betas or the skipped version changed.
    pub(super) fn update_settings_changed(&self, before: &Settings, after: &Settings) {
        if after.update_checks == Some(true) && before.update_checks != Some(true) {
            let mut updates = self.updates();
            if updates.next_automatic.is_some() {
                updates.next_automatic = Some(Instant::now());
            }
            drop(updates);
            self.updates_changed.notify_all();
        }
        if after.update_betas != before.update_betas
            || after.update_checks != before.update_checks
            || after.skipped_version != before.skipped_version
        {
            let status = self.status_of(&self.updates(), after);
            self.host.update_status(&status);
        }
    }

    /// Starts the thread of the automatic check. Call it once, at launch. It
    /// checks only while `updateChecks` is on, and ends at quit or when the
    /// core is gone.
    pub fn start_update_checks(self: &Arc<Self>) {
        self.updates().next_automatic = Some(Instant::now() + FIRST_CHECK_DELAY);
        let core = Arc::downgrade(self);
        let spawned = thread::Builder::new()
            .name("update-check".to_owned())
            .spawn(move || {
                while let Some(core) = core.upgrade() {
                    if !core.automatic_check_step() {
                        break;
                    }
                }
            });
        if let Err(error) = spawned {
            log(format_args!("starting the update check: {error}"));
        }
    }

    /// One turn of the check thread: checks if one is due, otherwise sleeps
    /// until it is (or a settings change or quit wakes it). False when the
    /// thread should end.
    fn automatic_check_step(&self) -> bool {
        if self.quitting.load(Ordering::SeqCst) {
            return false;
        }
        let enabled = self.settings.get().update_checks == Some(true);
        let updates = self.updates();
        let now = Instant::now();
        let due = updates.next_automatic.unwrap_or(now);
        if enabled && now >= due {
            drop(updates);
            if let Err(error) = self.check_for_updates() {
                log(format_args!("checking for updates: {error}"));
                self.updates().next_automatic = Some(Instant::now() + RETRY_AFTER);
            }
            return true;
        }
        let sleep = if enabled {
            due.saturating_duration_since(now).min(MAX_SLEEP)
        } else {
            MAX_SLEEP
        };
        drop(
            self.updates_changed
                .wait_timeout(updates, sleep)
                .unwrap_or_else(PoisonError::into_inner),
        );
        true
    }
}

/// The version of the install under way, or empty.
fn version_of(updates: &Updates) -> String {
    match &updates.install {
        Some(
            Install::Downloading { version, .. }
            | Install::Ready { version }
            | Install::Failed { version, .. },
        ) => version.clone(),
        None => String::new(),
    }
}
