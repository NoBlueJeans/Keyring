//! Builds the environment RuneLite is started with.

use crate::credentials::JagexCredentials;

/// Added to each launch so Keyring can recognise the account's processes (see running.rs).
pub const TAG: &str = "KEYRING_ACCOUNT";

/// Inherited variables that must never reach RuneLite. Windows env names are
/// case-insensitive, so comparisons are done in upper case.
pub fn is_scrubbed(key: &str) -> bool {
    let k = key.to_ascii_uppercase();
    k.starts_with("JX_") || k == "RUNELITE_ARGS" || k == "RUNELITE_VMARGS" || k == TAG
}

/// `base` minus any inherited Jagex/RuneLite variables, plus the account's session.
pub fn launch_environment<I, K, V>(creds: &JagexCredentials, base: I, account_id: Option<&str>) -> Vec<(String, String)>
where
    I: IntoIterator<Item = (K, V)>,
    K: Into<String>,
    V: Into<String>,
{
    let mut env: Vec<(String, String)> = base
        .into_iter()
        .map(|(k, v)| (k.into(), v.into()))
        .filter(|(k, _)| !is_scrubbed(k))
        .collect();
    env.extend(creds.env_vars().map(|(k, v)| (k.to_string(), v.to_string())));
    if let Some(id) = account_id {
        env.push((TAG.to_string(), id.to_string()));
    }
    env
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    #[test]
    fn scrubs_inherited_and_adds_account() {
        let creds = JagexCredentials::from_map(BTreeMap::from([
            ("JX_SESSION_ID".to_string(), "s1".to_string()),
            ("JX_CHARACTER_ID".to_string(), "42".to_string()),
            ("JX_DISPLAY_NAME".to_string(), "Bob".to_string()),
        ]))
        .unwrap();
        let base = vec![
            ("Path", "C:\\Windows"),
            ("USERPROFILE", "C:\\Users\\x"),
            ("jx_session_id", "inherited-lowercase"),
            ("JX_REFRESH_TOKEN", "inherited"),
            ("RuneLite_Args", "--insecure-write-credentials"),
            ("keyring_account", "inherited"),
            ("RUNELITE_VMARGS", "-Dx=y"),
        ];
        let env: BTreeMap<String, String> = launch_environment(&creds, base, Some("acct-1")).into_iter().collect();
        assert_eq!(env.get("KEYRING_ACCOUNT").map(String::as_str), Some("acct-1"));
        // RUNELITE_ARGS is never set: RuneLite's launcher would apply it twice.
        assert!(!env.keys().any(|k| k.eq_ignore_ascii_case("RUNELITE_ARGS")));
        let plain: BTreeMap<String, String> = launch_environment(&creds, vec![("KEYRING_ACCOUNT", "x")], None).into_iter().collect();
        assert!(!plain.contains_key("KEYRING_ACCOUNT"));
        assert_eq!(env.get("Path").map(String::as_str), Some("C:\\Windows"));
        assert_eq!(env.get("JX_SESSION_ID").map(String::as_str), Some("s1"));
        assert_eq!(env.get("JX_CHARACTER_ID").map(String::as_str), Some("42"));
        assert!(!env.contains_key("jx_session_id"));
        assert!(!env.contains_key("JX_REFRESH_TOKEN"));
        assert!(!env.contains_key("RuneLite_Args"));
        assert!(!env.contains_key("keyring_account"), "inherited tag (any case) is scrubbed");
        assert!(!env.contains_key("RUNELITE_VMARGS"));
    }
}
