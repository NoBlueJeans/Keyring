//! The Jagex session RuneLite writes to `credentials.properties`, and a parser for
//! `java.util.Properties` text.
//!
//! SECURITY: `JagexCredentials` has a redacting `Debug` impl, no `Display`, and wipes its
//! values from memory when dropped.

use anyhow::{bail, Result};
use std::collections::BTreeMap;
use std::fmt;
use zeroize::Zeroize;

pub const SESSION_ID: &str = "JX_SESSION_ID";
pub const CHARACTER_ID: &str = "JX_CHARACTER_ID";
pub const DISPLAY_NAME: &str = "JX_DISPLAY_NAME";
pub const ACCESS_TOKEN: &str = "JX_ACCESS_TOKEN";
pub const REFRESH_TOKEN: &str = "JX_REFRESH_TOKEN";

/// The only keys ever kept or passed to RuneLite.
pub const ALLOWED_KEYS: [&str; 5] = [SESSION_ID, CHARACTER_ID, DISPLAY_NAME, ACCESS_TOKEN, REFRESH_TOKEN];
pub const REQUIRED_KEYS: [&str; 2] = [SESSION_ID, CHARACTER_ID];

#[derive(Clone, PartialEq, Eq)]
pub struct JagexCredentials {
    values: BTreeMap<String, String>,
}

impl JagexCredentials {
    /// Keeps only allowed, non-empty keys; fails if a required key is missing.
    pub fn from_map(mut input: BTreeMap<String, String>) -> Result<Self> {
        let mut values = BTreeMap::new();
        for key in ALLOWED_KEYS {
            if let Some(v) = input.remove(key) {
                if !v.is_empty() {
                    values.insert(key.to_string(), v);
                }
            }
        }
        for (_, mut v) in input {
            v.zeroize();
        }
        let missing: Vec<&str> = REQUIRED_KEYS.iter().copied().filter(|k| !values.contains_key(*k)).collect();
        if !missing.is_empty() {
            bail!("the credentials are missing {}", missing.join(", "));
        }
        Ok(Self { values })
    }

    pub fn from_properties(text: &str) -> Result<Self> {
        Self::from_map(parse_properties(text))
    }

    pub fn display_name(&self) -> Option<&str> {
        self.values.get(DISPLAY_NAME).map(String::as_str)
    }

    pub fn character_id(&self) -> Option<&str> {
        self.values.get(CHARACTER_ID).map(String::as_str)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).map(String::as_str)
    }

    /// Environment variables for RuneLite (same names the Jagex Launcher uses).
    pub fn env_vars(&self) -> impl Iterator<Item = (&str, &str)> {
        self.values.iter().map(|(k, v)| (k.as_str(), v.as_str()))
    }

    pub fn key_names(&self) -> Vec<&str> {
        self.values.keys().map(String::as_str).collect()
    }

    /// JSON for the credential store.
    pub fn encode(&self) -> Vec<u8> {
        serde_json::to_vec(&self.values).expect("a string map always serialises")
    }

    pub fn decode(data: &[u8]) -> Result<Self> {
        Self::from_map(serde_json::from_slice(data)?)
    }
}

impl fmt::Debug for JagexCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("JagexCredentials")
            .field("display_name", &self.display_name())
            .field("keys", &self.key_names())
            .field("values", &"<redacted>")
            .finish()
    }
}

impl Drop for JagexCredentials {
    fn drop(&mut self) {
        for v in self.values.values_mut() {
            v.zeroize();
        }
    }
}

// ---------------------------------------------------------------------------
// java.util.Properties.load(Reader) semantics
// ---------------------------------------------------------------------------

fn is_ws(c: char) -> bool {
    c == ' ' || c == '\t' || c == '\u{0C}'
}

pub fn parse_properties(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for line in logical_lines(text) {
        let (k, v) = split_key_value(&line);
        if !k.is_empty() {
            out.insert(k, v);
        }
    }
    out
}

fn ends_with_odd_backslashes(s: &str) -> bool {
    s.chars().rev().take_while(|&c| c == '\\').count() % 2 == 1
}

fn logical_lines(text: &str) -> Vec<String> {
    let normalised = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = Vec::new();
    let mut current: Option<String> = None;
    for raw in normalised.split('\n') {
        let stripped = raw.trim_start_matches(is_ws);
        if current.is_none() && (stripped.is_empty() || stripped.starts_with('#') || stripped.starts_with('!')) {
            continue;
        }
        let mut piece = stripped.to_string();
        if ends_with_odd_backslashes(&piece) {
            piece.pop();
            current.get_or_insert_with(String::new).push_str(&piece);
            continue;
        }
        let mut full = current.take().unwrap_or_default();
        full.push_str(&piece);
        out.push(full);
    }
    if let Some(c) = current {
        out.push(c);
    }
    out
}

fn split_key_value(line: &str) -> (String, String) {
    let chars: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut key_end = chars.len();
    let mut has_sep = false;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' {
            i += 2;
            continue;
        }
        if c == '=' || c == ':' {
            key_end = i;
            has_sep = true;
            break;
        }
        if is_ws(c) {
            key_end = i;
            break;
        }
        i += 1;
    }
    let key_end = key_end.min(chars.len());
    let mut v = key_end;
    if has_sep {
        v += 1;
    } else {
        while v < chars.len() && is_ws(chars[v]) {
            v += 1;
        }
        if v < chars.len() && (chars[v] == '=' || chars[v] == ':') {
            v += 1;
        }
    }
    while v < chars.len() && is_ws(chars[v]) {
        v += 1;
    }
    let key = unescape(&chars[..key_end]);
    let value = if v < chars.len() { unescape(&chars[v..]) } else { String::new() };
    (key, value)
}

fn unescape(chars: &[char]) -> String {
    let mut out = String::with_capacity(chars.len());
    let mut it = chars.iter().copied();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        let Some(e) = it.next() else { break };
        match e {
            't' => out.push('\t'),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            'f' => out.push('\u{0C}'),
            'u' => {
                let hex: String = it.by_ref().take(4).collect();
                if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    out.push(ch);
                }
            }
            other => out.push(other),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    // Made-up fixtures, not real sessions.
    const JAVA_STYLE: &str = "#Written by RuneLite\n#Thu Nov 27 02:24:00 GMT 2026\nJX_CHARACTER_ID=123456789\nJX_SESSION_ID=fake-session-abc123\nJX_DISPLAY_NAME=Iron Man 99\nJX_ACCESS_TOKEN=\nJX_REFRESH_TOKEN=\n";

    #[test]
    fn parses_typical_file() {
        let c = JagexCredentials::from_properties(JAVA_STYLE).unwrap();
        assert_eq!(c.character_id(), Some("123456789"));
        assert_eq!(c.get(SESSION_ID), Some("fake-session-abc123"));
        assert_eq!(c.display_name(), Some("Iron Man 99"));
        assert_eq!(c.get(ACCESS_TOKEN), None, "empty values are dropped");
    }

    #[test]
    fn display_name_with_spaces_and_separator_padding() {
        let c = JagexCredentials::from_properties(
            "JX_SESSION_ID = s1\nJX_CHARACTER_ID : 42\nJX_DISPLAY_NAME =  Lord of   Gielinor\n",
        )
        .unwrap();
        assert_eq!(c.get(SESSION_ID), Some("s1"));
        assert_eq!(c.character_id(), Some("42"));
        assert_eq!(c.display_name(), Some("Lord of   Gielinor"));
    }

    #[test]
    fn escapes() {
        let c = JagexCredentials::from_properties(
            "JX_SESSION_ID=s1\nJX_CHARACTER_ID=42\nJX_DISPLAY_NAME=\\ Space\\:Name\\=x\\u00e9\n",
        )
        .unwrap();
        assert_eq!(c.display_name(), Some(" Space:Name=xé"));
    }

    #[test]
    fn whitespace_separator_and_crlf() {
        let c = JagexCredentials::from_properties("JX_SESSION_ID s1\r\nJX_CHARACTER_ID\t42\r\nJX_DISPLAY_NAME=Zezima\r\n").unwrap();
        assert_eq!(c.get(SESSION_ID), Some("s1"));
        assert_eq!(c.character_id(), Some("42"));
        assert_eq!(c.display_name(), Some("Zezima"));
    }

    #[test]
    fn continuation_and_escaped_backslash() {
        let c = JagexCredentials::from_properties("JX_SESSION_ID=part1\\\n    part2\nJX_CHARACTER_ID=42\n").unwrap();
        assert_eq!(c.get(SESSION_ID), Some("part1part2"));
        let c = JagexCredentials::from_properties("JX_SESSION_ID=ends\\\\\nJX_CHARACTER_ID=42\n").unwrap();
        assert_eq!(c.get(SESSION_ID), Some("ends\\"));
        assert_eq!(c.character_id(), Some("42"));
    }

    #[test]
    fn comments() {
        let c = JagexCredentials::from_properties("! bang\n   # indented\nJX_SESSION_ID=s1\nJX_CHARACTER_ID=42\n").unwrap();
        assert_eq!(c.key_names(), vec![CHARACTER_ID, SESSION_ID]);
    }

    #[test]
    fn unknown_keys_dropped() {
        let c = JagexCredentials::from_properties(
            "JX_SESSION_ID=s1\nJX_CHARACTER_ID=42\nPATH=C:\\evil\nRUNELITE_ARGS=--x\n",
        )
        .unwrap();
        assert_eq!(c.key_names(), vec![CHARACTER_ID, SESSION_ID]);
    }

    #[test]
    fn missing_required_keys() {
        assert!(JagexCredentials::from_properties("JX_CHARACTER_ID=42\n").is_err());
        assert!(JagexCredentials::from_properties("").is_err());
        assert!(JagexCredentials::from_properties("JX_SESSION_ID=\nJX_CHARACTER_ID=42").is_err());
    }

    #[test]
    fn encode_round_trip() {
        let c = JagexCredentials::from_properties(JAVA_STYLE).unwrap();
        assert_eq!(JagexCredentials::decode(&c.encode()).unwrap(), c);
    }

    #[test]
    fn debug_is_redacted() {
        let c = JagexCredentials::from_properties(JAVA_STYLE).unwrap();
        let s = format!("{c:?} {c:#?}");
        assert!(!s.contains("fake-session-abc123"));
        assert!(!s.contains("123456789"));
    }
}
