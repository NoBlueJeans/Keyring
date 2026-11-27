//! Non-secret account metadata (accounts.json) and app config (config.json).

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountMetadata {
    /// Also the credential-store account name.
    pub id: String,
    pub nickname: String,
    pub display_name: Option<String>,
    pub order: usize,
    /// Unix seconds.
    pub date_added: u64,
    pub date_refreshed: Option<u64>,
    /// RuneLite configuration profile to open this account with (None = RuneLite decides).
    #[serde(default)]
    pub profile: Option<String>,
}

pub fn now_unix() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl AccountMetadata {
    pub fn new(nickname: String, display_name: Option<String>, order: usize) -> Self {
        Self {
            id: uuid::Uuid::new_v4().to_string(),
            nickname,
            display_name,
            order,
            date_added: now_unix(),
            date_refreshed: None,
            profile: None,
        }
    }

    /// "Main (Zezima)", or just the nickname when they match or the display name is unknown.
    pub fn menu_title(&self) -> String {
        match &self.display_name {
            Some(d) if !d.is_empty() && !d.eq_ignore_ascii_case(&self.nickname) => format!("{} ({})", self.nickname, d),
            _ => self.nickname.clone(),
        }
    }
}

pub fn load_accounts(path: &Path) -> Result<Vec<AccountMetadata>> {
    if !path.exists() {
        return Ok(Vec::new());
    }
    let mut list: Vec<AccountMetadata> = serde_json::from_slice(&std::fs::read(path)?)?;
    list.sort_by_key(|a| a.order);
    Ok(list)
}

pub fn save_accounts(path: &Path, accounts: &mut [AccountMetadata]) -> Result<()> {
    for (i, a) in accounts.iter_mut().enumerate() {
        a.order = i;
    }
    write_json(path, &accounts)
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppConfig {
    pub runelite_dir: Option<PathBuf>,
    pub jagex_launcher: Option<PathBuf>,
    /// None = never set (treated as on).
    #[serde(default)]
    pub check_for_updates: Option<bool>,
    /// Unix seconds of the last successful update check.
    #[serde(default)]
    pub last_update_check: Option<u64>,
    /// Newest version we've already shown a tray notification for.
    #[serde(default)]
    pub notified_update: Option<String>,
}

impl AppConfig {
    pub fn checks_for_updates(&self) -> bool {
        self.check_for_updates.unwrap_or(true)
    }
}

pub fn load_config(path: &Path) -> AppConfig {
    std::fs::read(path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
}

pub fn save_config(path: &Path, config: &AppConfig) -> Result<()> {
    write_json(path, config)
}

fn write_json<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
    std::fs::rename(&tmp, path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_order() {
        let dir = std::env::temp_dir().join(format!("rla-acc-{}", uuid::Uuid::new_v4()));
        let path = dir.join("accounts.json");
        assert!(load_accounts(&path).unwrap().is_empty());
        let mut list = vec![
            AccountMetadata::new("Iron".into(), None, 5),
            AccountMetadata::new("Main".into(), Some("Zezima".into()), 9),
        ];
        save_accounts(&path, &mut list).unwrap();
        let loaded = load_accounts(&path).unwrap();
        assert_eq!(loaded, list);
        assert_eq!(loaded[0].order, 0);
        assert_eq!(loaded[1].order, 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn menu_titles() {
        assert_eq!(AccountMetadata::new("Main".into(), Some("Zezima".into()), 0).menu_title(), "Main (Zezima)");
        assert_eq!(AccountMetadata::new("Zezima".into(), Some("zezima".into()), 0).menu_title(), "Zezima");
        assert_eq!(AccountMetadata::new("Alt".into(), None, 0).menu_title(), "Alt");
    }

    #[test]
    fn config_defaults_when_missing() {
        assert_eq!(load_config(Path::new("/definitely/not/here.json")), AppConfig::default());
    }
}
