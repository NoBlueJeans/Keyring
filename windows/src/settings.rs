//! Temporarily adds `--insecure-write-credentials` to the RuneLite launcher's settings.json
//! (only with the user's consent, and only if the environment route didn't work).

use crate::paths::Paths;
use crate::WRITE_CREDENTIALS_FLAG;
use anyhow::{Context, Result};
use serde_json::{Map, Value};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct RuneLiteSettings<'a> {
    pub paths: &'a Paths,
}

impl<'a> RuneLiteSettings<'a> {
    pub fn new(paths: &'a Paths) -> Self {
        Self { paths }
    }

    fn load(&self) -> Result<Option<Map<String, Value>>> {
        let path = self.paths.runelite_settings();
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
        match serde_json::from_str::<Value>(&text)? {
            Value::Object(m) => Ok(Some(m)),
            _ => anyhow::bail!("{} is not a JSON object", path.display()),
        }
    }

    fn write(&self, obj: &Map<String, Value>) -> Result<()> {
        let path = self.paths.runelite_settings();
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(obj)?)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    pub fn client_arguments(&self) -> Result<Vec<String>> {
        Ok(self
            .load()?
            .and_then(|m| m.get("clientArguments").cloned())
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    pub fn has_pending_edit(&self) -> bool {
        self.paths.settings_edit_marker().exists()
    }

    /// Backs settings.json up (unless an edit is already pending), then adds the flag.
    /// Returns the backup path, if one was made.
    pub fn enable_write_credentials(&self) -> Result<Option<PathBuf>> {
        std::fs::create_dir_all(self.paths.backups_dir())?;
        let existing = self.load()?;
        let mut backup = None;
        if existing.is_some() && !self.has_pending_edit() {
            let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
            let mut dest = self.paths.backups_dir().join(format!("RuneLite-settings.json.{stamp}.bak"));
            let mut n = 1;
            while dest.exists() {
                n += 1;
                dest = self.paths.backups_dir().join(format!("RuneLite-settings.json.{stamp}-{n}.bak"));
            }
            std::fs::copy(self.paths.runelite_settings(), &dest)?;
            backup = Some(dest);
        }

        let mut obj = existing.unwrap_or_default();
        let mut args: Vec<String> = obj
            .get("clientArguments")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        if !args.iter().any(|a| a == WRITE_CREDENTIALS_FLAG) {
            args.push(WRITE_CREDENTIALS_FLAG.to_string());
        }
        obj.insert("clientArguments".into(), serde_json::to_value(args)?);

        // Marker first, so a crash between the two writes still gets cleaned up on next start.
        std::fs::create_dir_all(&self.paths.app_data)?;
        std::fs::write(self.paths.settings_edit_marker(), b"{}")?;
        self.write(&obj)?;
        Ok(backup)
    }

    /// Removes the flag again, keeping every other setting as it is now.
    pub fn remove_write_credentials(&self) -> Result<()> {
        if let Some(mut obj) = self.load()? {
            let args: Vec<String> = obj
                .get("clientArguments")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok())
                .unwrap_or_default();
            if args.iter().any(|a| a == WRITE_CREDENTIALS_FLAG) {
                let kept: Vec<String> = args.into_iter().filter(|a| a != WRITE_CREDENTIALS_FLAG).collect();
                obj.insert("clientArguments".into(), serde_json::to_value(kept)?);
                self.write(&obj)?;
            }
        }
        let _ = std::fs::remove_file(self.paths.settings_edit_marker());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox() -> Paths {
        let root = std::env::temp_dir().join(format!("rla-settings-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("RuneLite")).unwrap();
        Paths {
            dot_runelite: root.join(".runelite"),
            runelite_dir: root.join("RuneLite"),
            jagex_launcher: root.join("JagexLauncher.exe"),
            app_data: root.join("Support"),
        }
    }

    #[test]
    fn enable_backup_and_restore() {
        let paths = sandbox();
        let original = "{\n  \"clientArguments\": [\"--developer-mode\"],\n  \"jvmArguments\": [\"-Xmx2g\"],\n  \"launchMode\": \"AUTO\"\n}";
        std::fs::write(paths.runelite_settings(), original).unwrap();
        let s = RuneLiteSettings::new(&paths);

        let backup = s.enable_write_credentials().unwrap().expect("backup");
        assert_eq!(std::fs::read_to_string(backup).unwrap(), original);
        assert_eq!(s.client_arguments().unwrap(), vec!["--developer-mode", WRITE_CREDENTIALS_FLAG]);
        assert!(s.has_pending_edit());

        // Second call: no duplicate flag and no second backup of our own edit.
        assert!(s.enable_write_credentials().unwrap().is_none());
        assert_eq!(s.client_arguments().unwrap().iter().filter(|a| *a == WRITE_CREDENTIALS_FLAG).count(), 1);

        s.remove_write_credentials().unwrap();
        assert_eq!(s.client_arguments().unwrap(), vec!["--developer-mode"]);
        assert!(!s.has_pending_edit());

        // Key order and other settings preserved.
        let after = std::fs::read_to_string(paths.runelite_settings()).unwrap();
        let keys: Vec<String> = serde_json::from_str::<Map<String, Value>>(&after).unwrap().keys().cloned().collect();
        assert_eq!(keys, vec!["clientArguments", "jvmArguments", "launchMode"]);
        let _ = std::fs::remove_dir_all(paths.app_data.parent().unwrap());
    }

    #[test]
    fn enable_without_existing_settings() {
        let paths = sandbox();
        let s = RuneLiteSettings::new(&paths);
        assert!(s.enable_write_credentials().unwrap().is_none());
        assert_eq!(s.client_arguments().unwrap(), vec![WRITE_CREDENTIALS_FLAG]);
        s.remove_write_credentials().unwrap();
        assert!(s.client_arguments().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(paths.app_data.parent().unwrap());
    }
}
