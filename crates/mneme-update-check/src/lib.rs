//! Asks GitHub whether a newer Mneme is out (issue 046).
//!
//! One request, `GET` on the repository's releases, and only when the app
//! calls [`fetch_releases`]: the app does that only when the user turned the
//! automatic check on or pressed Check now. Nothing about the user is sent:
//! no cookies, no identifier, only the `User-Agent` GitHub requires
//! (`Mneme/<version>`). HTTPS only, no redirects, no proxy from the
//! environment, and a cap on how much is read.
//!
//! Nothing here downloads or installs a new version. [`release_page`] gives
//! the page to open in the browser, and [`update_manifest`] the release's
//! `latest.json`, which the app's updater reads when the user presses Install
//! (issue 047). Both are built from a constant and a checked version, never
//! from a URL in GitHub's answer.

use std::fmt;
use std::time::Duration;

use semver::Version;
use serde::Deserialize;

#[cfg(test)]
mod test_server;
#[cfg(test)]
mod tests;

/// GitHub's list of the repository's releases, newest first. 30 is a month
/// or more of betas; an older release is never the newest anyway.
const RELEASES_URL: &str =
    "https://api.github.com/repos/francesco-hayes/mneme/releases?per_page=30";
/// The release page of a version is this plus the version.
const RELEASE_PAGE: &str = "https://github.com/francesco-hayes/mneme/releases/tag/v";
/// A release's files are here, under `v<version>/`.
const RELEASE_FILES: &str = "https://github.com/francesco-hayes/mneme/releases/download/v";
/// The file on a release that lets the app install it (issue 047): the
/// version, the signed update archive's URL and its signature, as Tauri's
/// updater reads them. Releases made before 047 do not have it.
pub const UPDATE_MANIFEST: &str = "latest.json";

/// Resolve and connect, each.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
/// The whole request, from start to the last byte of the answer.
const RESPONSE_TIMEOUT: Duration = Duration::from_secs(20);
/// The most of GitHub's answer that is read. Thirty releases with long notes
/// are well under 1 MB.
const BODY_LIMIT: u64 = 4 * 1024 * 1024;

/// A published release that can be downloaded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    /// From the tag, without its `v`.
    pub version: Version,
    /// GitHub's pre-release mark.
    pub prerelease: bool,
    /// When it was published, as GitHub gives it (RFC 3339), or empty.
    pub published_at: String,
    /// It has an [`UPDATE_MANIFEST`], so the app can install it itself.
    pub installable: bool,
}

impl Release {
    /// A beta: marked as a pre-release on GitHub, or with a pre-release part
    /// in its version (`0.3.0-beta.1`). Either is enough.
    pub fn is_beta(&self) -> bool {
        self.prerelease || !self.version.pre.is_empty()
    }
}

/// Why a check failed. Its `Display` is one sentence for the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CheckError {
    /// No answer: offline, the name did not resolve, the connection failed.
    Unreachable(String),
    /// No full answer within the time allowed.
    Timeout,
    /// 403 or 429: GitHub's limit on requests without an account.
    Busy,
    /// A redirect, which is not followed.
    Redirect(u16),
    /// Any other status but 200.
    Status(u16),
    /// The answer is not a list of releases, or is too large.
    Invalid(String),
}

impl fmt::Display for CheckError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unreachable(why) => write!(f, "Could not reach GitHub: {why}."),
            Self::Timeout => write!(f, "GitHub did not answer in time. Try again later."),
            Self::Busy => write!(f, "GitHub is limiting requests right now. Try again later."),
            Self::Redirect(status) => write!(
                f,
                "GitHub answered with a redirect ({status}), which Mneme does not follow."
            ),
            Self::Status(status) => write!(f, "GitHub answered with status {status}."),
            Self::Invalid(why) => write!(f, "GitHub's answer could not be read: {why}."),
        }
    }
}

impl std::error::Error for CheckError {}

/// Asks GitHub for the published releases that can be downloaded.
/// `app_version` is the running version, sent as the user agent.
pub fn fetch_releases(app_version: &str) -> Result<Vec<Release>, CheckError> {
    fetch(RELEASES_URL, app_version, true)
}

/// [`fetch_releases`] from any URL. Plain HTTP only for the tests' server.
fn fetch(url: &str, app_version: &str, https_only: bool) -> Result<Vec<Release>, CheckError> {
    let config = ureq::Agent::config_builder()
        .https_only(https_only)
        .max_redirects(0)
        .http_status_as_error(false)
        // Connect directly; never through a proxy from the environment.
        .proxy(None)
        .timeout_resolve(Some(CONNECT_TIMEOUT))
        .timeout_connect(Some(CONNECT_TIMEOUT))
        .timeout_global(Some(RESPONSE_TIMEOUT))
        .build();
    let agent = ureq::Agent::new_with_config(config);
    let mut response = agent
        .get(url)
        .header("user-agent", format!("Mneme/{app_version}"))
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
        .call()
        .map_err(request_error)?;
    match response.status().as_u16() {
        200 => {}
        status @ 300..=399 => return Err(CheckError::Redirect(status)),
        403 | 429 => return Err(CheckError::Busy),
        status => return Err(CheckError::Status(status)),
    }
    let body = response
        .body_mut()
        .with_config()
        .limit(BODY_LIMIT)
        .read_to_vec()
        .map_err(request_error)?;
    parse_releases(&body)
}

fn request_error(error: ureq::Error) -> CheckError {
    match error {
        ureq::Error::Timeout(_) => CheckError::Timeout,
        ureq::Error::HostNotFound => CheckError::Unreachable("the host name was not found".into()),
        ureq::Error::ConnectionFailed => {
            CheckError::Unreachable("the connection was refused or failed".into())
        }
        ureq::Error::BodyExceedsLimit(_) => {
            CheckError::Invalid(format!("it is larger than {} MB", BODY_LIMIT / 1024 / 1024))
        }
        ureq::Error::Io(error) => CheckError::Unreachable(error.to_string()),
        other => CheckError::Unreachable(other.to_string()),
    }
}

/// One release in GitHub's answer: only the fields used.
#[derive(Deserialize)]
struct GitHubRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    published_at: Option<String>,
    #[serde(default)]
    assets: Vec<GitHubAsset>,
}

#[derive(Deserialize)]
struct GitHubAsset {
    name: String,
}

/// The releases in GitHub's answer that can be offered: published (not
/// drafts), tagged `v` plus a semantic version, with a `.dmg` or `.zip` to
/// download. In GitHub's order. Each is `installable` when it has an
/// [`UPDATE_MANIFEST`].
pub fn parse_releases(json: &[u8]) -> Result<Vec<Release>, CheckError> {
    let list: Vec<GitHubRelease> = serde_json::from_slice(json)
        .map_err(|error| CheckError::Invalid(format!("it is not a list of releases ({error})")))?;
    Ok(list
        .into_iter()
        .filter(|release| !release.draft)
        .filter(|release| {
            release.assets.iter().any(|asset| {
                let name = asset.name.to_ascii_lowercase();
                name.ends_with(".dmg") || name.ends_with(".zip")
            })
        })
        .filter_map(|release| {
            let version = Version::parse(release.tag_name.strip_prefix('v')?).ok()?;
            let installable = release
                .assets
                .iter()
                .any(|asset| asset.name == UPDATE_MANIFEST);
            Some(Release {
                version,
                prerelease: release.prerelease,
                published_at: release.published_at.unwrap_or_default(),
                installable,
            })
        })
        .collect())
}

/// The newest release that is newer than `current`, or `None`. Betas count
/// only with `include_betas`; a plain release counts either way, so someone
/// on `0.3.0-beta.2` is told about `0.3.0`. `None` too when `current` is not
/// a semantic version.
pub fn newest<'a>(
    current: &str,
    releases: &'a [Release],
    include_betas: bool,
) -> Option<&'a Release> {
    let current = Version::parse(current).ok()?;
    releases
        .iter()
        .filter(|release| include_betas || !release.is_beta())
        .filter(|release| release.version > current)
        .max_by(|a, b| a.version.cmp(&b.version))
}

/// The GitHub page of `version`'s release, or `None` when `version` is not a
/// semantic version.
pub fn release_page(version: &str) -> Option<String> {
    let version = Version::parse(version.trim()).ok()?;
    Some(format!("{RELEASE_PAGE}{version}"))
}

/// Where the files of `version`'s release are, ending in `/`, or `None`
/// when `version` is not a semantic version. The update archive the app
/// downloads must be under it.
pub fn release_files(version: &str) -> Option<String> {
    let version = Version::parse(version.trim()).ok()?;
    Some(format!("{RELEASE_FILES}{version}/"))
}

/// The [`UPDATE_MANIFEST`] of `version`'s release, or `None` when `version`
/// is not a semantic version.
pub fn update_manifest(version: &str) -> Option<String> {
    Some(format!("{}{UPDATE_MANIFEST}", release_files(version)?))
}
