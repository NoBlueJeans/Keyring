//! RuneLite configuration profiles (`%USERPROFILE%\.runelite\profiles2\profiles.json`), so each
//! account can open with its own profile via RuneLite's `--profile=<name>` option.
//!
//! RuneLite matches the name exactly and silently creates an empty profile when none matches, so only
//! existing names are offered. Names with whitespace can't be passed (RuneLite splits RUNELITE_ARGS on
//! spaces), so they're listed but not selectable.

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Profile {
    pub name: String,
}

impl Profile {
    pub fn is_usable(&self) -> bool {
        is_usable(&self.name)
    }
}

pub fn is_usable(name: &str) -> bool {
    !name.is_empty() && !name.chars().any(char::is_whitespace) && !name.starts_with('$')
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
        assert_eq!(p.iter().map(Profile::is_usable).collect::<Vec<_>>(), [true, false, true]);
        assert!(parse("junk").is_empty());
    }

    #[test]
    fn argument_only_for_usable_names() {
        assert_eq!(client_argument(Some("Iron#2")).as_deref(), Some("--profile=Iron#2"));
        assert_eq!(client_argument(Some("Main Raids")), None);
        assert_eq!(client_argument(Some("$rsprofile")), None);
        assert_eq!(client_argument(Some("")), None);
        assert_eq!(client_argument(None), None);
    }
}
