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

#[cfg(windows)]
fn agent(timeout_secs: u64) -> Result<ureq::Agent> {
    use std::sync::Arc;
    let tls = native_tls::TlsConnector::new()?;
    Ok(ureq::AgentBuilder::new()
        .tls_connector(Arc::new(tls))
        .timeout(std::time::Duration::from_secs(timeout_secs))
        // Release downloads redirect from github.com to GitHub's file storage.
        .redirects(5)
        .build())
}

#[cfg(windows)]
fn http_error(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::Status(code, _) => anyhow!("GitHub answered with status {code}."),
        other => anyhow!("Couldn't reach GitHub: {other}"),
    }
}

/// Fetches the latest release from GitHub (Windows build only). Blocks for up to 15 s.
#[cfg(windows)]
pub fn check(current: Version) -> Result<Outcome> {
    let response = agent(15)?
        .get(&latest_release_api())
        .set("Accept", "application/vnd.github+json")
        .set("User-Agent", USER_AGENT)
        .call()
        .map_err(http_error)?;
    let body = response.into_string()?;
    evaluate(&body, current)
}

// ---------------------------------------------------------------------------------------------
// Installing updates
// ---------------------------------------------------------------------------------------------

/// Public half of the release-signing key. Updates not signed by its private half are refused.
pub const PUBLIC_KEY_B64: &str = "W/d6vHwCwImrbjKa1iQFiDYoIbDtN1429GiN1nYrqKM=";
pub const ASSET_NAME: &str = "Keyring.exe";

/// The signed text, exactly as scripts/release-signer.swift writes it.
pub fn manifest_text(platform: &str, version: &str, file: &str, sha256: &str) -> String {
    format!("keyring-update-v1\nplatform: {platform}\nversion: {version}\nfile: {file}\nsha256: {sha256}\n")
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Manifest {
    pub platform: String,
    pub version: Version,
    pub file: String,
    pub sha256: String,
}

/// Verifies the Ed25519 signature first, then parses. Anything unexpected is rejected.
pub fn verify_manifest(sig_file: &str, public_key: &[u8; 32]) -> Result<Manifest> {
    use base64::Engine;
    use ed25519_dalek::{Signature, Verifier, VerifyingKey};
    let (body, sig_b64) = sig_file.split_once("\nsignature: ").ok_or_else(|| anyhow!("The update's signature file couldn't be read."))?;
    let signed = format!("{body}\n");
    let sig_bytes = base64::engine::general_purpose::STANDARD
        .decode(sig_b64.trim())
        .map_err(|_| anyhow!("The update's signature file couldn't be read."))?;
    let signature = Signature::from_slice(&sig_bytes).map_err(|_| anyhow!("The update's signature file couldn't be read."))?;
    let key = VerifyingKey::from_bytes(public_key).map_err(|_| anyhow!("Invalid built-in public key."))?;
    key.verify(signed.as_bytes(), &signature)
        .map_err(|_| anyhow!("The update's signature is not valid. It was not installed."))?;

    let mut lines = body.lines();
    if lines.next() != Some("keyring-update-v1") {
        return Err(anyhow!("The update's signature file couldn't be read."));
    }
    let mut field = |name: &str| -> Result<String> {
        let line = lines.next().unwrap_or_default();
        line.strip_prefix(&format!("{name}: "))
            .map(str::to_string)
            .ok_or_else(|| anyhow!("The update's signature file couldn't be read."))
    };
    let (platform, version_text, file, sha256) = (field("platform")?, field("version")?, field("file")?, field("sha256")?);
    let version = Version::parse(&version_text).ok_or_else(|| anyhow!("The update's signature file couldn't be read."))?;
    // Must be exactly what the signer writes, with nothing extra.
    if sha256.len() != 64 || manifest_text(&platform, &version_text, &file, &sha256) != signed {
        return Err(anyhow!("The update's signature file couldn't be read."));
    }
    Ok(Manifest { platform, version, file, sha256 })
}

/// Checks a signed manifest against the release we expect to install.
pub fn check_manifest(m: &Manifest, release: &Release, current: Version) -> Result<()> {
    if m.platform != "windows" {
        return Err(anyhow!("The signed update is for {}, not Windows. It was not installed.", m.platform));
    }
    if m.version != release.version || m.file != ASSET_NAME {
        return Err(anyhow!("The signed update doesn't match this release. It was not installed."));
    }
    if m.version <= current {
        return Err(anyhow!("The signed update isn't newer than this version. It was not installed."));
    }
    Ok(())
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Built from the validated tag; nothing from GitHub's API response is used as a URL.
pub fn asset_url(name: &str, release: &Release) -> String {
    format!("https://github.com/{REPOSITORY}/releases/download/{}/{name}", release.tag)
}

/// Checks the downloaded bytes against a verified manifest.
pub fn check_download(m: &Manifest, bytes: &[u8]) -> Result<()> {
    if sha256_hex(bytes) != m.sha256 {
        return Err(anyhow!("The downloaded file doesn't match its signature. It was not installed."));
    }
    if !bytes.starts_with(b"MZ") {
        return Err(anyhow!("The downloaded file isn't a Windows program. It was not installed."));
    }
    Ok(())
}

/// Downloads and fully verifies the new Keyring.exe (Windows build only). Returns its bytes.
#[cfg(windows)]
pub fn download(release: &Release, current: Version) -> Result<Vec<u8>> {
    use std::io::Read;
    let key: [u8; 32] = {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY_B64)?.try_into().map_err(|_| anyhow!("bad key"))?
    };
    let agent = agent(120)?;
    let fetch = |name: &str, limit: u64| -> Result<Vec<u8>> {
        let response = agent.get(&asset_url(name, release)).set("User-Agent", USER_AGENT).call().map_err(http_error)?;
        let mut buf = Vec::new();
        response.into_reader().take(limit + 1).read_to_end(&mut buf)?;
        if buf.len() as u64 > limit {
            return Err(anyhow!("{name} is unexpectedly large."));
        }
        Ok(buf)
    };
    let sig = fetch(&format!("{ASSET_NAME}.sig"), 64 * 1024)?;
    let manifest = verify_manifest(&String::from_utf8_lossy(&sig), &key)?;
    check_manifest(&manifest, release, current)?;
    let exe = fetch(ASSET_NAME, 100 * 1024 * 1024)?;
    check_download(&manifest, &exe)?;
    Ok(exe)
}

fn sibling(path: &std::path::Path, suffix: &str) -> std::path::PathBuf {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| ASSET_NAME.into());
    path.with_file_name(format!("{name}{suffix}"))
}

/// The renamed-aside copy of the previous version (Windows can't delete a running .exe, but it can rename it).
pub fn previous_exe(current: &std::path::Path) -> std::path::PathBuf {
    sibling(current, ".old")
}

/// Puts `new_bytes` in place of the running program at `current`. The old file is renamed aside
/// (deleted on the next start); if any step fails, the original is restored.
pub fn swap_exe(current: &std::path::Path, new_bytes: &[u8]) -> Result<()> {
    let staged = sibling(current, ".new");
    let old = previous_exe(current);
    std::fs::write(&staged, new_bytes).map_err(|e| anyhow!("Couldn't write the update next to Keyring ({e}). Is Keyring in a protected folder like Program Files?"))?;
    let _ = std::fs::remove_file(&old);
    if let Err(e) = std::fs::rename(current, &old) {
        let _ = std::fs::remove_file(&staged);
        return Err(anyhow!("Couldn't move the current version aside: {e}"));
    }
    if let Err(e) = std::fs::rename(&staged, current) {
        let _ = std::fs::rename(&old, current);
        let _ = std::fs::remove_file(&staged);
        return Err(anyhow!("Couldn't put the update in place: {e}"));
    }
    Ok(())
}

/// Removes the previous version's leftover file, if any (best effort).
pub fn cleanup_previous(current: &std::path::Path) {
    let _ = std::fs::remove_file(previous_exe(current));
    let _ = std::fs::remove_file(sibling(current, ".new"));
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

    // ---- installing ----

    use ed25519_dalek::{Signer, SigningKey};

    fn signing_key() -> SigningKey {
        SigningKey::from_bytes(&[7u8; 32])
    }

    fn sig_file(key: &SigningKey, platform: &str, version: &str, file: &str, sha: &str) -> String {
        use base64::Engine;
        let text = manifest_text(platform, version, file, sha);
        let sig = key.sign(text.as_bytes());
        format!("{text}signature: {}\n", base64::engine::general_purpose::STANDARD.encode(sig.to_bytes()))
    }

    fn release(v: &str) -> Release {
        Release { version: Version::parse(v).unwrap(), tag: format!("v{v}") }
    }

    #[test]
    fn verifies_and_checks_a_good_manifest() {
        let key = signing_key();
        let exe = b"MZ fake program".to_vec();
        let sig = sig_file(&key, "windows", "1.4.0", "Keyring.exe", &sha256_hex(&exe));
        let m = verify_manifest(&sig, key.verifying_key().as_bytes()).unwrap();
        check_manifest(&m, &release("1.4.0"), Version::parse("1.3.0").unwrap()).unwrap();
        check_download(&m, &exe).unwrap();
    }

    #[test]
    fn rejects_wrong_key_tampering_and_mismatches() {
        let key = signing_key();
        let other = SigningKey::from_bytes(&[9u8; 32]);
        let sha = "ab".repeat(32);
        let good = sig_file(&key, "windows", "1.4.0", "Keyring.exe", &sha);
        assert!(verify_manifest(&good, other.verifying_key().as_bytes()).is_err());
        assert!(verify_manifest(&good.replace("1.4.0", "9.9.9"), key.verifying_key().as_bytes()).is_err());
        assert!(verify_manifest("junk", key.verifying_key().as_bytes()).is_err());

        let cur = Version::parse("1.3.0").unwrap();
        let mac = verify_manifest(&sig_file(&key, "macos", "1.4.0", "Keyring.exe", &sha), key.verifying_key().as_bytes()).unwrap();
        assert!(check_manifest(&mac, &release("1.4.0"), cur).is_err());
        let older = verify_manifest(&sig_file(&key, "windows", "1.2.0", "Keyring.exe", &sha), key.verifying_key().as_bytes()).unwrap();
        assert!(check_manifest(&older, &release("1.4.0"), cur).is_err());
        let same = verify_manifest(&good, key.verifying_key().as_bytes()).unwrap();
        assert!(check_manifest(&same, &release("1.4.0"), Version::parse("1.4.0").unwrap()).is_err());

        // Hash mismatch and non-programs are refused.
        assert!(check_download(&same, b"MZ other bytes").is_err());
        let txt = b"not a program".to_vec();
        let m = verify_manifest(&sig_file(&key, "windows", "1.4.0", "Keyring.exe", &sha256_hex(&txt)), key.verifying_key().as_bytes()).unwrap();
        assert!(check_download(&m, &txt).is_err());
    }

    #[test]
    fn urls_come_from_the_tag_and_builtin_key_is_valid() {
        assert_eq!(asset_url("Keyring.exe.sig", &release("1.4.0")), "https://github.com/NoBlueJeans/Keyring/releases/download/v1.4.0/Keyring.exe.sig");
        use base64::Engine;
        let key = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY_B64).unwrap();
        assert!(ed25519_dalek::VerifyingKey::from_bytes(&key.try_into().unwrap()).is_ok());
    }

    #[test]
    fn verifies_a_sig_made_by_the_mac_signer_tool() {
        // Optional cross-check: if the Mac signer produced a sample (see build-windows.sh), verify it here.
        let Ok(sample) = std::env::var("KEYRING_SAMPLE_SIG") else { return };
        let text = std::fs::read_to_string(&sample).unwrap();
        use base64::Engine;
        let key: [u8; 32] = base64::engine::general_purpose::STANDARD.decode(PUBLIC_KEY_B64).unwrap().try_into().unwrap();
        verify_manifest(&text, &key).expect("signature from release-signer should verify");
    }

    #[test]
    fn swap_replaces_and_cleanup_removes_leftovers() {
        let dir = std::env::temp_dir().join(format!("keyring-swap-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Keyring.exe");
        std::fs::write(&exe, b"old").unwrap();
        swap_exe(&exe, b"new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"new");
        assert_eq!(std::fs::read(previous_exe(&exe)).unwrap(), b"old");
        cleanup_previous(&exe);
        assert!(!previous_exe(&exe).exists());
        let mut names: Vec<_> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name()).collect();
        names.sort();
        assert_eq!(names, vec![std::ffi::OsString::from("Keyring.exe")]);
        let _ = std::fs::remove_dir_all(dir);
    }

}
