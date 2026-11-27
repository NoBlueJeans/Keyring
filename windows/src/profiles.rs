//! RuneLite configuration profiles (`%USERPROFILE%\.runelite\profiles2\profiles.json`), so each
//! account can open with its own profile via RuneLite's `--profile=<name>` option.
//!
//! RuneLite matches the name exactly and silently creates an empty profile when none matches, so only
//! existing names are offered. The name is passed as a single command-line argument, so spaces are fine.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
}

impl Profile {
    pub fn is_usable(&self) -> bool {
        is_usable(&self.name)
    }
}

/// Internal profiles ($rsprofile) aren't selectable; control characters (e.g. newlines) are refused.
pub fn is_usable(name: &str) -> bool {
    !name.trim().is_empty() && !name.starts_with('$') && !name.chars().any(char::is_control)
}

/// Profile names in RuneLite's order, without internal ones (e.g. `$rsprofile`) or duplicates.
pub fn parse(json: &str) -> Vec<Profile> {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(json) else { return Vec::new() };
    let Some(list) = v.get("profiles").and_then(|p| p.as_array()) else { return Vec::new() };
    let mut seen = std::collections::HashSet::new();
    list.iter()
        .filter_map(|p| p.get("name").and_then(|n| n.as_str()))
        .filter(|n| !n.starts_with('$') && seen.insert(n.to_string()))
        .map(|n| Profile { name: n.to_string() })
        .collect()
}

pub fn load(path: &std::path::Path) -> Vec<Profile> {
    std::fs::read_to_string(path).map(|s| parse(&s)).unwrap_or_default()
}

/// Command-line arguments for RuneLite's launcher. Empty unless a profile is chosen.
///
/// The profile goes on the command line, not in RUNELITE_ARGS: the launcher re-launches itself and
/// appends RUNELITE_ARGS on both passes, and a value option given twice makes RuneLite fail to start.
/// Command-line client arguments are passed on exactly once but *replace* the client arguments saved in
/// RuneLite's launcher settings, so those are included first.
pub fn launch_arguments(profile: Option<&str>, saved_client_arguments: &[String]) -> Vec<String> {
    let Some(arg) = client_argument(profile) else { return Vec::new() };
    let mut out: Vec<String> = saved_client_arguments
        .iter()
        .filter(|a| a.as_str() != crate::WRITE_CREDENTIALS_FLAG && !a.starts_with("--profile"))
        .cloned()
        .collect();
    out.push(arg);
    out
}

/// The client argument for `name`, or None if it can't be used.
pub fn client_argument(name: Option<&str>) -> Option<String> {
    name.filter(|n| is_usable(n)).map(|n| format!("--profile={n}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made-up profile names.
    #[test]
    fn parses_and_filters() {
        let json = r#"{"profiles":[{"name":"$rsprofile"},{"name":"default"},{"name":"Main Raids"},{"name":"Iron"},{"name":"Iron"},{"id":6}]}"#;
        let p = parse(json);
        assert_eq!(p.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["default", "Main Raids", "Iron"]);
        assert_eq!(p.iter().map(Profile::is_usable).collect::<Vec<_>>(), [true, true, true]);
        assert!(parse("junk").is_empty());
    }

    #[test]
    fn launch_arguments_keep_saved_ones_once() {
        assert!(launch_arguments(None, &["--debug".into()]).is_empty());
        assert_eq!(launch_arguments(Some("Main Raids"), &[]), vec!["--profile=Main Raids"]);
        let saved = vec!["--debug".to_string(), "--insecure-write-credentials".into(), "--profile=Old".into()];
        assert_eq!(launch_arguments(Some("Iron"), &saved), vec!["--debug", "--profile=Iron"]);
        assert!(launch_arguments(Some("$rsprofile"), &saved).is_empty());
    }

    #[test]
    fn argument_only_for_usable_names() {
        assert_eq!(client_argument(Some("Iron#2")).as_deref(), Some("--profile=Iron#2"));
        assert_eq!(client_argument(Some("Main Raids")).as_deref(), Some("--profile=Main Raids"));
        assert_eq!(client_argument(Some("Bad\nName")), None);
        assert_eq!(client_argument(Some("   ")), None);
        assert_eq!(client_argument(Some("$rsprofile")), None);
        assert_eq!(client_argument(Some("")), None);
        assert_eq!(client_argument(None), None);
    }
}
