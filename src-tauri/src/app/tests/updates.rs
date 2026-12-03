//! Update checks in the core (issue 046), with a fake GitHub: what a check
//! keeps and sends, betas, the release page, and the automatic check thread.

use super::*;

/// The version the test host says is running.
pub(super) const RUNNING: &str = "0.2.0";

/// GitHub's answer, how often it was asked, and what the window and the
/// browser were sent.
pub(super) struct UpdatesFake {
    answer: Mutex<Result<String>>,
    pub(super) fetches: Mutex<usize>,
    pub(super) sent: Mutex<Vec<dto::UpdateStatus>>,
    pub(super) opened: Mutex<Vec<String>>,
}

impl Default for UpdatesFake {
    fn default() -> Self {
        Self {
            answer: Mutex::new(Ok("[]".to_owned())),
            fetches: Mutex::default(),
            sent: Mutex::default(),
            opened: Mutex::default(),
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
        let releases: Vec<String> = tags
            .iter()
            .map(|(tag, prerelease)| {
                format!(
                    r#"{{"tag_name": "{tag}", "prerelease": {prerelease}, "draft": false,
                        "published_at": "2026-12-01T10:00:00Z",
                        "assets": [{{"name": "Mneme.dmg"}}]}}"#
                )
            })
            .collect();
        *self.answer.lock().unwrap() = Ok(format!("[{}]", releases.join(",")));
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
