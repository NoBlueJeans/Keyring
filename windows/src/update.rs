//! "Update available" notice: asks GitHub for the latest release number. Nothing about the user
//! or their accounts is sent, and only a link we build ourselves is ever opened.

use anyhow::{anyhow, Result};
use std::cmp::Ordering;
use std::fmt;

pub const REPOSITORY: &str = "NoBlueJeans/Keyring";
pub const USER_AGENT: &str = "Keyring-update-check";

pub fn latest_release_api() -> String {
    format!("https://api.github.com/repos/{REPOSITORY}/releases/latest")
}

/// A release version like 1.2.0 (a leading "v" is allowed; missing parts count as 0).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version([u64; 3]);

impl Version {
    pub fn parse(text: &str) -> Option<Version> {
        let s = text.trim();
        let s = s.strip_prefix(['v', 'V']).unwrap_or(s);
        let pieces: Vec<&str> = s.split('.').collect();
        if pieces.is_empty() || pieces.len() > 3 {
            return None;
        }
        let mut parts = [0u64; 3];
        for (i, p) in pieces.iter().enumerate() {
            if p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit()) {
                return None;
            }
            parts[i] = p.parse().ok()?;
        }
        Some(Version(parts))
    }

    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo version is valid")
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.cmp(&other.0)
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.0[0], self.0[1], self.0[2])
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Release {
    pub version: Version,
    pub tag: String,
}

impl Release {
    /// Built from the validated tag, never taken from the response.
    pub fn page_url(&self) -> String {
        format!("https://github.com/{REPOSITORY}/releases/tag/{}", self.tag)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Outcome {
    UpToDate { latest: Version },
    UpdateAvailable(Release),
}

/// Parses GitHub's "latest release" JSON. Drafts, pre-releases and odd tags are rejected.
pub fn parse_latest_release(json: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    if v.get("draft").and_then(|d| d.as_bool()) == Some(true) || v.get("prerelease").and_then(|d| d.as_bool()) == Some(true) {
        return None;
    }
    let tag = v.get("tag_name")?.as_str()?.to_string();
    let version = Version::parse(&tag)?;
    Some(Release { version, tag })
}

pub fn evaluate(json: &str, current: Version) -> Result<Outcome> {
    let release = parse_latest_release(json).ok_or_else(|| anyhow!("GitHub's answer couldn't be read."))?;
    Ok(if release.version > current {
        Outcome::UpdateAvailable(release)
    } else {
        Outcome::UpToDate { latest: release.version }
    })
}

/// Fetches the latest release from GitHub (Windows build only). Blocks for up to 15 s.
#[cfg(windows)]
pub fn check(current: Version) -> Result<Outcome> {
    use std::sync::Arc;
    use std::time::Duration;
    let tls = native_tls::TlsConnector::new()?;
    let agent = ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout(Duration::from_secs(15))
        .redirects(2)
        .build();
    let response = agent
        .get(&latest_release_api())
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(|e| match e {
            ureq::Error::Status(code, _) => anyhow!("GitHub answered with status {code}."),
            other => anyhow!("Couldn't reach GitHub: {other}"),
        })?;
    let body = response.into_string()?;
    evaluate(&body, current)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    fn json(tag: &str, draft: bool, prerelease: bool) -> String {
        serde_json::json!({ "tag_name": tag, "draft": draft, "prerelease": prerelease, "html_url": "https://evil.example/x" }).to_string()
    }

    #[test]
    fn parses_and_compares_versions() {
        assert_eq!(v("1.2.0"), v("v1.2"));
        assert_eq!(v("V2"), v("2.0.0"));
        assert!(v("1.2.0") < v("1.3.0"));
        assert!(v("1.9.0") < v("1.10.0"));
        for bad in ["", "v", "1..2", "1.2.3.4", "1.2-beta", "abc", "1.x", "+1.2"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
        assert_eq!(Version::current(), v(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn reports_newer_release_with_our_own_link() {
        match evaluate(&json("v1.3.0", false, false), v("1.2.0")).unwrap() {
            Outcome::UpdateAvailable(r) => {
                assert_eq!(r.version, v("1.3.0"));
                assert_eq!(r.page_url(), "https://github.com/NoBlueJeans/Keyring/releases/tag/v1.3.0");
            }
            other => panic!("expected update, got {other:?}"),
        }
    }

    #[test]
    fn same_or_older_is_up_to_date() {
        assert_eq!(evaluate(&json("v1.2.0", false, false), v("1.2.0")).unwrap(), Outcome::UpToDate { latest: v("1.2.0") });
        assert_eq!(evaluate(&json("1.1.0", false, false), v("1.2.0")).unwrap(), Outcome::UpToDate { latest: v("1.1.0") });
    }

    #[test]
    fn rejects_odd_tags_drafts_and_junk() {
        assert!(evaluate(&json("v9.0.0/../../evil", false, false), v("1.2.0")).is_err());
        assert!(evaluate(&json("v1.3.0", true, false), v("1.2.0")).is_err());
        assert!(evaluate(&json("v1.3.0", false, true), v("1.2.0")).is_err());
        assert!(evaluate("not json", v("1.2.0")).is_err());
    }
}
