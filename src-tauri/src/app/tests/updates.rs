//! Update checks in the core (issue 046), with a fake GitHub: what a check
//! keeps and sends, betas, the release page, and the automatic check thread.
//! Installing from inside the app (issue 047), with a fake download and swap.

use super::*;
use crate::app::updates::{MOVE_FIRST, NOT_AN_APP, UPDATING, install_blocker};

/// The version the test host says is running.
pub(super) const RUNNING: &str = "0.2.0";

/// GitHub's answer, how often it was asked, and what the window and the
/// browser were sent. For installs: where the app is, the downloads and
/// installs asked for, gates that hold them, and how each ends.
pub(super) struct UpdatesFake {
    answer: Mutex<Result<String>>,
    pub(super) fetches: Mutex<usize>,
    pub(super) sent: Mutex<Vec<dto::UpdateStatus>>,
    pub(super) opened: Mutex<Vec<String>>,
    pub(super) bundle: Mutex<Option<PathBuf>>,
    downloads: Mutex<Vec<String>>,
    download_result: Mutex<Result<()>>,
    download_gate: Gate,
    installs: Mutex<Vec<String>>,
    install_result: Mutex<Result<()>>,
    install_gate: Gate,
    pub(super) restarts: Mutex<usize>,
}

/// Holds a fake call until opened.
struct Gate(Mutex<bool>, Condvar);

impl Gate {
    fn new() -> Self {
        Self(Mutex::new(true), Condvar::new())
    }

    fn set(&self, open: bool) {
        *self.0.lock().unwrap() = open;
        self.1.notify_all();
    }

    fn pass(&self) {
        let mut open = self.0.lock().unwrap();
        while !*open {
            open = self.1.wait(open).unwrap();
        }
    }
}

impl Default for UpdatesFake {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Ok("[]".to_owned())),
            fetches: Mutex::default(),
            sent: Mutex::default(),
            opened: Mutex::default(),
            bundle: Mutex::default(),
            downloads: Mutex::default(),
            download_result: Mutex::new(Ok(())),
            download_gate: Gate::new(),
            installs: Mutex::default(),
            install_result: Mutex::new(Ok(())),
            install_gate: Gate::new(),
            restarts: Mutex::default(),
        }
    }
}

impl UpdatesFake {
    pub(super) fn fetch(&self) -> Result<Vec<mneme_update_check::Release>> {
        *self.fetches.lock().unwrap() += 1;
        let answer = self.answer.lock().unwrap().clone()?;
        mneme_update_check::parse_releases(answer.as_bytes()).map_err(|e| e.to_string())
    }

    fn answer_with(&self, tags: &[(&str, bool)]) {
        self.answer_with_files(tags, false);
    }

    /// Releases with a `latest.json`, which the app can install (issue 047).
    fn answer_with_installable(&self, tags: &[(&str, bool)]) {
        self.answer_with_files(tags, true);
    }

    fn answer_with_files(&self, tags: &[(&str, bool)], installable: bool) {
        let manifest = if installable {
            r#", {"name": "latest.json"}"#
        } else {
            ""
        };
        let releases: Vec<String> = tags
            .iter()
            .map(|(tag, prerelease)| {
                format!(
                    r#"{{"tag_name": "{tag}", "prerelease": {prerelease}, "draft": false,
                        "published_at": "2026-12-01T10:00:00Z",
                        "assets": [{{"name": "Mneme.dmg"}}{manifest}]}}"#
                )
            })
            .collect();
        *self.answer.lock().unwrap() = Ok(format!("[{}]", releases.join(",")));
    }

    pub(super) fn download(
        &self,
        version: &str,
        progress: &mut dyn FnMut(u64, Option<u64>),
    ) -> Result<()> {
        self.downloads.lock().unwrap().push(version.to_owned());
        progress(50, Some(100));
        self.download_gate.pass();
        progress(100, Some(100));
        self.download_result.lock().unwrap().clone()
    }

    pub(super) fn install(&self, version: &str) -> Result<()> {
        self.installs.lock().unwrap().push(version.to_owned());
        self.install_gate.pass();
        self.install_result.lock().unwrap().clone()
    }

    fn downloads(&self) -> Vec<String> {
        self.downloads.lock().unwrap().clone()
    }

    fn installs(&self) -> Vec<String> {
        self.installs.lock().unwrap().clone()
    }

    fn restarts(&self) -> usize {
        *self.restarts.lock().unwrap()
    }

    fn last_install(&self) -> Option<dto::UpdateInstall> {
        self.sent.lock().unwrap().last()?.install.clone()
    }

    fn fail_with(&self, error: &str) {
        *self.answer.lock().unwrap() = Err(error.to_owned());
    }

    fn fetches(&self) -> usize {
        *self.fetches.lock().unwrap()
    }
}

fn offered(status: &dto::UpdateStatus) -> Option<&str> {
    status.update.as_ref().map(|u| u.version.as_str())
}

fn patch(update: impl FnOnce(&mut SettingsPatch)) -> SettingsPatch {
    let mut patch = SettingsPatch::default();
    update(&mut patch);
    patch
}

#[test]
fn nothing_is_known_before_a_check_and_nothing_is_asked_for_it() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let status = f.core.update_status();
    assert_eq!(status.current_version, RUNNING);
    assert!(!status.checked);
    assert_eq!(status.automatic_checks, None);
    assert_eq!(status.update, None);
    assert_eq!(f.host.updates.fetches(), 0);

    // The answer to the question is in the status, and is sent.
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(false)))
        .unwrap();
    assert_eq!(f.core.update_status().automatic_checks, Some(false));
    let sent = f.host.updates.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].automatic_checks, Some(false));
    assert!(!sent[0].checked);
    assert_eq!(f.host.updates.fetches(), 0);
}

#[test]
fn a_check_keeps_and_sends_what_it_found_and_betas_change_it_without_asking_again() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.host.updates.answer_with(&[
        ("v0.3.0-beta.1", true),
        ("v0.2.1", false),
        ("v0.2.0", false),
    ]);

    let status = f.core.check_for_updates().unwrap();
    assert!(status.checked);
    assert_eq!(offered(&status), Some("0.2.1"));
    let info = status.update.clone().unwrap();
    assert!(!info.prerelease);
    assert_eq!(info.published_at, "2026-12-01T10:00:00Z");
    assert_eq!(
        *f.host.updates.sent.lock().unwrap(),
        std::slice::from_ref(&status)
    );
    assert_eq!(f.core.update_status(), status);

    // Betas on: the beta is offered, from what was already fetched.
    f.core
        .update_settings(&patch(|p| p.update_betas = Patch::Set(true)))
        .unwrap();
    assert_eq!(offered(&f.core.update_status()), Some("0.3.0-beta.1"));
    let sent = f.host.updates.sent.lock().unwrap().clone();
    assert_eq!(sent.len(), 2);
    assert_eq!(offered(&sent[1]), Some("0.3.0-beta.1"));
    assert!(sent[1].update.as_ref().unwrap().prerelease);
    assert_eq!(f.host.updates.fetches(), 1);

    // Skipping it marks it, and sends the status.
    f.core
        .update_settings(&patch(|p| {
            p.skipped_version = Patch::Set("0.3.0-beta.1".into())
        }))
        .unwrap();
    let status = f.core.update_status();
    assert!(status.update.as_ref().unwrap().skipped);
    assert_eq!(f.host.updates.sent.lock().unwrap().len(), 3);
    assert!(!sent[1].update.as_ref().unwrap().skipped);

    // An unrelated setting sends nothing.
    f.core
        .update_settings(&patch(|p| p.spellcheck = Patch::Set(true)))
        .unwrap();
    assert_eq!(f.host.updates.sent.lock().unwrap().len(), 3);
}

#[test]
fn up_to_date_is_a_check_with_nothing_offered() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.host
        .updates
        .answer_with(&[("v0.2.0", false), ("v0.1.0", false)]);
    let status = f.core.check_for_updates().unwrap();
    assert!(status.checked);
    assert_eq!(status.update, None);
}

#[test]
fn a_failed_check_is_the_error_and_keeps_what_was_known() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.host.updates.answer_with(&[("v0.2.1", false)]);
    let before = f.core.check_for_updates().unwrap();

    f.host
        .updates
        .fail_with("Could not reach GitHub: the host name was not found.");
    let error = f.core.check_for_updates().unwrap_err();
    assert_eq!(
        error,
        "Could not reach GitHub: the host name was not found."
    );
    assert_eq!(f.core.update_status(), before);
    assert_eq!(f.host.updates.sent.lock().unwrap().len(), 1);
}

#[test]
fn only_the_release_page_of_a_real_version_is_opened() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.core.open_update_page("0.3.0-beta.1").unwrap();
    assert_eq!(
        *f.host.updates.opened.lock().unwrap(),
        ["https://github.com/francesco-hayes/mneme/releases/tag/v0.3.0-beta.1"]
    );
    for bad in ["", "latest", "0.3.0/../../x", "https://evil.invalid"] {
        assert_eq!(
            f.core.open_update_page(bad).unwrap_err(),
            "That is not a version of Mneme.",
            "{bad}"
        );
    }
    assert_eq!(f.host.updates.opened.lock().unwrap().len(), 1);
}

#[test]
fn the_automatic_check_waits_for_a_yes_then_checks_once() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.host.updates.answer_with(&[("v0.2.1", false)]);
    f.core.start_update_checks();

    // Not asked yet, then "Not now": no request.
    thread::sleep(Duration::from_millis(300));
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(false)))
        .unwrap();
    thread::sleep(Duration::from_millis(300));
    assert_eq!(f.host.updates.fetches(), 0);

    // Turned on: one check, and the next is a day away.
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(true)))
        .unwrap();
    f.wait_for("the automatic check", || f.host.updates.fetches() == 1);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(f.host.updates.fetches(), 1);
    let checks: Vec<dto::UpdateStatus> = f
        .host
        .updates
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter(|status| status.checked)
        .cloned()
        .collect();
    assert_eq!(checks.len(), 1);
    assert_eq!(offered(&checks[0]), Some("0.2.1"));
    assert_eq!(checks[0].automatic_checks, Some(true));

    // Off and on again within the day: checks again, since the user asked.
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(false)))
        .unwrap();
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(true)))
        .unwrap();
    f.wait_for("the second check", || f.host.updates.fetches() == 2);
    f.core.shutdown();
}

#[test]
fn the_automatic_check_runs_at_launch_when_it_is_on() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(true)))
        .unwrap();
    // No thread yet: turning it on alone asks nothing.
    thread::sleep(Duration::from_millis(200));
    assert_eq!(f.host.updates.fetches(), 0);

    f.core.start_update_checks();
    f.wait_for("the launch check", || f.host.updates.fetches() == 1);
    f.core.shutdown();
}

#[test]
fn a_failed_automatic_check_is_tried_again_later_not_at_once() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    f.host.updates.fail_with("Could not reach GitHub: offline.");
    f.core
        .update_settings(&patch(|p| p.update_checks = Patch::Set(true)))
        .unwrap();
    f.core.start_update_checks();
    f.wait_for("the launch check", || f.host.updates.fetches() == 1);
    thread::sleep(Duration::from_millis(300));
    assert_eq!(f.host.updates.fetches(), 1);
    assert!(
        f.host
            .updates
            .sent
            .lock()
            .unwrap()
            .iter()
            .all(|s| !s.checked)
    );
    assert!(!f.core.update_status().checked);
    f.core.shutdown();
}

// ---- Installing from inside the app (issue 047) ----

/// A stand-in `Mneme.app` in a temp folder the host reports as the running
/// app, and a check that offered 0.2.1 with a `latest.json`.
fn installable(f: &Fixture) -> TempDir {
    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Mneme.app");
    fs::create_dir_all(&bundle).unwrap();
    *f.host.updates.bundle.lock().unwrap() = Some(bundle);
    f.host.updates.answer_with_installable(&[("v0.2.1", false)]);
    let status = f.core.check_for_updates().unwrap();
    let update = status.update.unwrap();
    assert_eq!(update.version, "0.2.1");
    assert!(update.installable);
    assert_eq!(status.install_blocked, None);
    dir
}

fn install_state(f: &Fixture) -> Option<&'static str> {
    f.core.update_status().install.map(|install| install.state)
}

#[test]
fn install_downloads_the_offered_version_and_restart_installs_it() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    f.host.updates.download_gate.set(false);

    f.core.install_update("0.2.1").unwrap();
    let install = f.host.updates.last_install().unwrap();
    assert_eq!(install.version, "0.2.1");
    assert_eq!(install.state, "downloading");
    f.wait_for("the download", || f.host.updates.downloads() == ["0.2.1"]);

    // Pressing it again while it downloads starts nothing new.
    f.core.install_update("0.2.1").unwrap();
    assert_eq!(
        f.core.restart_to_update().unwrap_err(),
        "No new version has been downloaded yet."
    );

    f.host.updates.download_gate.set(true);
    f.wait_for("the download to finish", || {
        install_state(&f) == Some("ready")
    });
    assert_eq!(f.host.updates.last_install().unwrap().state, "ready");
    assert_eq!(f.host.updates.downloads(), ["0.2.1"]);
    // Ready: pressing it again does nothing either.
    f.core.install_update("0.2.1").unwrap();
    assert_eq!(f.host.updates.downloads(), ["0.2.1"]);
    // Nothing on disk changes until Restart now.
    assert!(f.host.updates.installs().is_empty());

    f.core.restart_to_update().unwrap();
    assert_eq!(f.host.updates.installs(), ["0.2.1"]);
    assert_eq!(f.host.updates.restarts(), 1);
}

#[test]
fn download_progress_is_sent_but_not_on_every_chunk() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    f.host.updates.download_gate.set(false);
    f.core.install_update("0.2.1").unwrap();
    f.wait_for("the download", || f.host.updates.downloads() == ["0.2.1"]);
    // The first chunk came right after the start: not sent yet.
    let install = f.core.update_status().install.unwrap();
    assert_eq!(
        (install.received_bytes, install.total_bytes),
        (50, Some(100))
    );
    thread::sleep(Duration::from_millis(300));
    f.host.updates.download_gate.set(true);
    f.wait_for("the download to finish", || {
        install_state(&f) == Some("ready")
    });
    let progress: Vec<(u64, Option<u64>)> = f
        .host
        .updates
        .sent
        .lock()
        .unwrap()
        .iter()
        .filter_map(|status| status.install.as_ref())
        .filter(|install| install.state == "downloading")
        .map(|install| (install.received_bytes, install.total_bytes))
        .collect();
    assert_eq!(progress, [(0, None), (100, Some(100))]);
}

#[test]
fn only_the_version_on_offer_with_an_update_file_is_installed() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    for other in ["0.3.0", "0.2.0", "latest", ""] {
        assert_eq!(
            f.core.install_update(other).unwrap_err(),
            "That version is not the one on offer. Check for updates again.",
            "{other}"
        );
    }

    // A release made before 047 has no latest.json: its page, not Install.
    f.host.updates.answer_with(&[("v0.2.1", false)]);
    let status = f.core.check_for_updates().unwrap();
    assert!(!status.update.unwrap().installable);
    assert_eq!(
        f.core.install_update("0.2.1").unwrap_err(),
        "That version can't be installed from inside Mneme. Download it from its page."
    );
    assert!(f.host.updates.downloads().is_empty());
}

#[test]
fn a_copy_that_is_not_an_installed_app_does_not_update_itself() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    // No bundle: as under `tauri dev`.
    f.host.updates.answer_with_installable(&[("v0.2.1", false)]);
    let status = f.core.check_for_updates().unwrap();
    assert_eq!(status.install_blocked.as_deref(), Some(NOT_AN_APP));
    assert_eq!(f.core.install_update("0.2.1").unwrap_err(), NOT_AN_APP);
    assert!(f.host.updates.downloads().is_empty());
}

#[test]
fn a_failed_download_says_why_and_can_be_tried_again() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    *f.host.updates.download_result.lock().unwrap() =
        Err("Could not reach GitHub. Check the connection and try again.".into());
    f.core.install_update("0.2.1").unwrap();
    f.wait_for("the failure", || install_state(&f) == Some("failed"));
    let install = f.host.updates.last_install().unwrap();
    assert_eq!(
        install.error.as_deref(),
        Some("Could not reach GitHub. Check the connection and try again.")
    );
    assert_eq!(
        f.core.restart_to_update().unwrap_err(),
        "No new version has been downloaded yet."
    );

    *f.host.updates.download_result.lock().unwrap() = Ok(());
    f.core.install_update("0.2.1").unwrap();
    f.wait_for("the second download", || install_state(&f) == Some("ready"));
    assert_eq!(f.host.updates.downloads(), ["0.2.1", "0.2.1"]);
}

#[test]
fn restart_waits_until_the_recording_has_stopped() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    f.core.install_update("0.2.1").unwrap();
    f.wait_for("the download", || install_state(&f) == Some("ready"));

    f.core.start_meeting().unwrap();
    assert_eq!(
        f.core.restart_to_update().unwrap_err(),
        "Stop the recording first. Mneme restarts once the meeting is saved."
    );
    assert!(f.host.updates.installs().is_empty());
    assert_eq!(f.host.updates.restarts(), 0);
    assert_eq!(f.core.recording_state().status, "recording");

    f.core.stop_meeting().unwrap();
    f.core.restart_to_update().unwrap();
    assert_eq!(f.host.updates.installs(), ["0.2.1"]);
    assert_eq!(f.host.updates.restarts(), 1);
}

#[test]
fn nothing_starts_while_the_app_is_being_replaced() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    f.core.install_update("0.2.1").unwrap();
    f.wait_for("the download", || install_state(&f) == Some("ready"));
    f.host.updates.install_gate.set(false);

    let core = Arc::clone(&f.core);
    let restart = thread::spawn(move || core.restart_to_update());
    f.wait_for("the install", || f.host.updates.installs() == ["0.2.1"]);
    assert_eq!(f.core.start_meeting().unwrap_err(), UPDATING);
    // A second Restart now while the first runs does nothing.
    f.core.restart_to_update().unwrap();

    f.host.updates.install_gate.set(true);
    restart.join().unwrap().unwrap();
    assert_eq!(f.host.updates.installs(), ["0.2.1"]);
    assert_eq!(f.host.updates.restarts(), 1);
}

#[test]
fn a_failed_install_keeps_the_app_running_as_it_was() {
    let f = Fixture::new(&["small"], NEVER, |_| {});
    let _app = installable(&f);
    f.core.install_update("0.2.1").unwrap();
    f.wait_for("the download", || install_state(&f) == Some("ready"));
    *f.host.updates.install_result.lock().unwrap() =
        Err("The update could not be installed: disk full.".into());

    assert_eq!(
        f.core.restart_to_update().unwrap_err(),
        "The update could not be installed: disk full."
    );
    assert_eq!(f.host.updates.restarts(), 0);
    let install = f.host.updates.last_install().unwrap();
    assert_eq!(install.state, "failed");
    assert_eq!(
        install.error.as_deref(),
        Some("The update could not be installed: disk full.")
    );
    // Recording works again.
    f.core.start_meeting().unwrap();
    f.core.stop_meeting().unwrap();
}

#[test]
fn where_a_copy_can_replace_itself() {
    assert_eq!(install_blocker(None).as_deref(), Some(NOT_AN_APP));
    assert_eq!(
        install_blocker(Some(Path::new("/Users/me/code/mneme/target/debug"))).as_deref(),
        Some(NOT_AN_APP)
    );
    assert_eq!(
        install_blocker(Some(Path::new(
            "/private/var/folders/xy/T/AppTranslocation/ABC/d/Mneme.app"
        )))
        .as_deref(),
        Some(MOVE_FIRST)
    );

    let dir = tempfile::tempdir().unwrap();
    let bundle = dir.path().join("Mneme.app");
    fs::create_dir_all(&bundle).unwrap();
    assert_eq!(install_blocker(Some(&bundle)), None);
    // The probe is gone.
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);

    // A folder the user may not write to: the updater asks for an
    // administrator's password then, so it is not refused here.
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o555)).unwrap();
    let readonly_folder = install_blocker(Some(&bundle));
    fs::set_permissions(dir.path(), fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(readonly_folder, None);
}
