use super::*;
use crate::test_server::{Reply, TestServer};

/// One release as GitHub lists it, with only the fields that matter here.
fn release(tag: &str, prerelease: bool, draft: bool, assets: &[&str]) -> String {
    let assets: Vec<String> = assets
        .iter()
        .map(|name| format!(r#"{{"name": "{name}", "size": 1}}"#))
        .collect();
    format!(
        r#"{{"tag_name": "{tag}", "name": "Mneme {tag}", "draft": {draft}, "prerelease": {prerelease},
            "published_at": "2026-12-01T10:00:00Z", "html_url": "https://evil.invalid/",
            "assets": [{}]}}"#,
        assets.join(",")
    )
}

const DOWNLOADS: &[&str] = &[
    "Mneme-x-macos-arm64.dmg",
    "Mneme-x-macos-arm64.zip",
    "SHA256SUMS.txt",
];

fn versions(releases: &[Release]) -> Vec<String> {
    releases.iter().map(|r| r.version.to_string()).collect()
}

fn parsed(json: &str) -> Vec<Release> {
    parse_releases(json.as_bytes()).unwrap()
}

#[test]
fn only_published_downloadable_semver_releases_are_kept() {
    let json = format!(
        "[{}]",
        [
            release("v0.3.0-beta.1", true, false, DOWNLOADS),
            release("v0.2.1", false, true, DOWNLOADS), // a draft
            release("v0.2.0", false, false, &["SHA256SUMS.txt"]), // nothing to download
            release("nightly", false, false, DOWNLOADS),
            release("0.1.9", false, false, DOWNLOADS), // no `v`
            release("v0.1.0", false, false, &["Mneme-0.1.0.ZIP"]),
        ]
        .join(",")
    );
    let releases = parsed(&json);
    assert_eq!(versions(&releases), ["0.3.0-beta.1", "0.1.0"]);
    assert!(releases[0].prerelease);
    assert_eq!(releases[0].published_at, "2026-12-01T10:00:00Z");
}

#[test]
fn an_answer_that_is_not_a_list_is_an_error() {
    for json in ["{}", "not json", r#"[{"name": "no tag"}]"#] {
        let error = parse_releases(json.as_bytes()).unwrap_err();
        assert!(matches!(error, CheckError::Invalid(_)), "{json}: {error:?}");
    }
    assert!(parsed("[]").is_empty());
}

#[test]
fn the_newest_newer_release_is_picked_and_betas_only_when_asked() {
    let json = format!(
        "[{}]",
        [
            release("v0.3.0-beta.2", true, false, DOWNLOADS),
            release("v0.3.0-beta.1", true, false, DOWNLOADS),
            release("v0.2.1", false, false, DOWNLOADS),
            release("v0.2.0", false, false, DOWNLOADS),
            release("v0.1.0", false, false, DOWNLOADS),
        ]
        .join(",")
    );
    let releases = parsed(&json);
    let pick = |current: &str, betas: bool| {
        newest(current, &releases, betas).map(|r| r.version.to_string())
    };

    assert_eq!(pick("0.2.0", false).as_deref(), Some("0.2.1"));
    assert_eq!(pick("0.2.0", true).as_deref(), Some("0.3.0-beta.2"));
    assert_eq!(pick("0.2.1", false), None);
    assert_eq!(pick("0.3.0-beta.2", true), None);
    // Not a semantic version: nothing to compare with.
    assert_eq!(pick("dev", true), None);
}

#[test]
fn a_plain_release_beats_the_beta_it_follows_even_with_betas_off() {
    let json = format!(
        "[{}]",
        [
            release("v0.3.0", false, false, DOWNLOADS),
            release("v0.3.0-beta.2", true, false, DOWNLOADS),
        ]
        .join(",")
    );
    let releases = parsed(&json);
    let found = newest("0.3.0-beta.2", &releases, false).unwrap();
    assert_eq!(found.version.to_string(), "0.3.0");
    assert!(!found.is_beta());
}

#[test]
fn a_beta_version_counts_as_a_beta_without_the_github_mark() {
    let releases = parsed(&format!(
        "[{}]",
        release("v0.4.0-rc.1", false, false, DOWNLOADS)
    ));
    assert!(releases[0].is_beta());
    assert_eq!(newest("0.3.0", &releases, false), None);
    assert!(newest("0.3.0", &releases, true).is_some());
}

#[test]
fn the_release_page_is_built_from_a_checked_version() {
    assert_eq!(
        release_page("0.3.0-beta.1").as_deref(),
        Some("https://github.com/francesco-hayes/mneme/releases/tag/v0.3.0-beta.1")
    );
    for bad in [
        "",
        "v0.3.0",
        "0.3",
        "0.3.0/../../evil",
        "0.3.0 extra",
        "https://evil.invalid",
    ] {
        assert_eq!(release_page(bad), None, "{bad}");
    }
}

#[test]
fn a_fetch_reads_the_list_and_sends_only_what_github_needs() {
    let body = format!("[{}]", release("v0.3.0", false, false, DOWNLOADS));
    let server = TestServer::start(Reply::json(200, &body));
    let releases = fetch(&server.url("/releases"), "0.2.0", false).unwrap();
    assert_eq!(versions(&releases), ["0.3.0"]);

    let requests = server.requests();
    assert_eq!(requests.len(), 1);
    let request = &requests[0];
    assert_eq!(request.line, "GET /releases HTTP/1.1");
    assert_eq!(request.header("user-agent"), Some("Mneme/0.2.0"));
    assert_eq!(
        request.header("accept"),
        Some("application/vnd.github+json")
    );
    assert_eq!(request.header("cookie"), None);
    assert_eq!(request.header("authorization"), None);
}

#[test]
fn statuses_other_than_200_are_errors() {
    for (status, expected) in [
        (403, CheckError::Busy),
        (429, CheckError::Busy),
        (404, CheckError::Status(404)),
        (500, CheckError::Status(500)),
    ] {
        let server = TestServer::start(Reply::json(status, r#"{"message": "no"}"#));
        let error = fetch(&server.url("/releases"), "0.2.0", false).unwrap_err();
        assert_eq!(error, expected, "status {status}");
    }
    assert_eq!(
        CheckError::Busy.to_string(),
        "GitHub is limiting requests right now. Try again later."
    );
}

#[test]
fn a_redirect_is_not_followed() {
    let mut reply = Reply::json(301, "");
    reply
        .headers
        .push(("location".into(), "http://127.0.0.1:1/elsewhere".into()));
    let server = TestServer::start(reply);
    let error = fetch(&server.url("/releases"), "0.2.0", false).unwrap_err();
    assert_eq!(error, CheckError::Redirect(301));
    assert_eq!(server.requests().len(), 1);
}

#[test]
fn plain_http_is_refused_outside_the_tests() {
    let server = TestServer::start(Reply::json(200, "[]"));
    let error = fetch(&server.url("/releases"), "0.2.0", true).unwrap_err();
    assert!(matches!(error, CheckError::Unreachable(_)), "{error:?}");
    assert!(server.requests().is_empty());
}

#[test]
fn nothing_listening_is_unreachable() {
    // Port 1 on localhost: nothing listens there.
    let error = fetch("http://127.0.0.1:1/releases", "0.2.0", false).unwrap_err();
    assert!(matches!(error, CheckError::Unreachable(_)), "{error:?}");
    assert!(error.to_string().starts_with("Could not reach GitHub: "));
}

#[test]
fn a_release_with_an_update_manifest_is_installable() {
    let mut installable = DOWNLOADS.to_vec();
    installable.extend([
        "Mneme-x-macos-arm64.app.tar.gz",
        "Mneme-x-macos-arm64.app.tar.gz.sig",
        "latest.json",
    ]);
    let json = format!(
        "[{}]",
        [
            release("v0.4.0-beta.1", true, false, &installable),
            release("v0.3.0", false, false, DOWNLOADS),
            release("v0.2.9", false, false, &["latest.json.bak", "Mneme.dmg"]),
        ]
        .join(",")
    );
    let releases = parsed(&json);
    assert_eq!(versions(&releases), ["0.4.0-beta.1", "0.3.0", "0.2.9"]);
    let installable: Vec<bool> = releases.iter().map(|r| r.installable).collect();
    assert_eq!(installable, [true, false, false]);
}

#[test]
fn the_update_manifest_is_built_from_a_checked_version() {
    assert_eq!(
        update_manifest("0.4.0-beta.1").as_deref(),
        Some(
            "https://github.com/francesco-hayes/mneme/releases/download/v0.4.0-beta.1/latest.json"
        )
    );
    assert_eq!(
        update_manifest(" 1.2.3 ").as_deref(),
        Some("https://github.com/francesco-hayes/mneme/releases/download/v1.2.3/latest.json")
    );
    assert_eq!(
        release_files("1.2.3").as_deref(),
        Some("https://github.com/francesco-hayes/mneme/releases/download/v1.2.3/")
    );
    for bad in [
        "",
        "latest",
        "v1.2.3",
        "1.2.3/../../x",
        "https://evil.invalid/1.2.3",
    ] {
        assert_eq!(update_manifest(bad), None, "{bad}");
        assert_eq!(release_files(bad), None, "{bad}");
    }
}
