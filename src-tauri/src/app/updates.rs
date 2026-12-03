//! Telling the user that a newer Mneme is out (issue 046).
//!
//! Mneme asks GitHub only when the user turned the automatic check on
//! (`updateChecks`) or pressed Check now. The automatic check runs on its own
//! thread: shortly after launch, then once a day while the app is open, and
//! at once when the setting is turned on. A failed automatic check is logged
//! and tried again an hour later; a failed Check now is the command's error.
//!
//! The releases from the last check are kept, so turning betas on or off
//! changes what is offered without asking GitHub again. Nothing is
//! downloaded or installed: `open_update_page` opens the release page in the
//! browser.

use std::sync::atomic::Ordering;
use std::sync::{Arc, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use mneme_store::Settings;
use mneme_update_check::{self as update_check, Release};

use super::{AppCore, Result, log};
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

/// What the core knows about updates.
#[derive(Debug, Default)]
pub(super) struct Updates {
    /// What the last successful check found. `None` before one.
    releases: Option<Vec<Release>>,
    /// When the next automatic check is due, once the check thread runs.
    /// `None` until then: no thread, no automatic check.
    next_automatic: Option<Instant>,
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
        let betas = settings.update_betas;
        let update = updates
            .releases
            .as_deref()
            .and_then(|releases| update_check::newest(&current, releases, betas))
            .map(|release| {
                let version = release.version.to_string();
                dto::UpdateInfo {
                    skipped: settings.skipped_version.as_deref() == Some(version.as_str()),
                    version,
                    prerelease: release.is_beta(),
                    published_at: release.published_at.clone(),
                }
            });
        dto::UpdateStatus {
            current_version: current,
            checked: updates.releases.is_some(),
            automatic_checks: settings.update_checks,
            update,
        }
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
