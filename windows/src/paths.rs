//! Where things live on Windows. Discovery takes an env lookup and an "exists" check
//! so it can be unit-tested on any OS.

use std::path::{Path, PathBuf};

#[derive(Debug, Clone)]
pub struct Paths {
    /// `%USERPROFILE%\.runelite`
    pub dot_runelite: PathBuf,
    /// Folder containing `RuneLite.exe` (and the launcher's `settings.json`).
    pub runelite_dir: PathBuf,
    /// `JagexLauncher.exe`
    pub jagex_launcher: PathBuf,
    /// `%APPDATA%\Keyring`
    pub app_data: PathBuf,
}

pub const RUNELITE_EXE: &str = "RuneLite.exe";
/// The app's name before it was renamed to Keyring (used only to carry old settings over).
pub const LEGACY_APP_NAME: &str = "RuneLite Accounts";
pub const JAGEX_LAUNCHER_EXE: &str = "JagexLauncher.exe";

impl Paths {
    pub fn credentials_file(&self) -> PathBuf {
        self.dot_runelite.join("credentials.properties")
    }
    pub fn runelite_profiles(&self) -> PathBuf {
        self.dot_runelite.join("profiles2").join("profiles.json")
    }
    pub fn client_log(&self) -> PathBuf {
        self.dot_runelite.join("logs").join("client.log")
    }
    pub fn runelite_exe(&self) -> PathBuf {
        self.runelite_dir.join(RUNELITE_EXE)
    }
    /// The RuneLite launcher reads settings.json from its working directory (its install folder).
    pub fn runelite_settings(&self) -> PathBuf {
        self.runelite_dir.join("settings.json")
    }
    pub fn accounts_file(&self) -> PathBuf {
        self.app_data.join("accounts.json")
    }
    pub fn config_file(&self) -> PathBuf {
        self.app_data.join("config.json")
    }
    pub fn backups_dir(&self) -> PathBuf {
        self.app_data.join("Backups")
    }
    pub fn settings_edit_marker(&self) -> PathBuf {
        self.app_data.join("settings-edit-pending.json")
    }

    /// Where versions before the rename to Keyring kept their data.
    pub fn legacy_app_data(&self) -> PathBuf {
        self.app_data.with_file_name(LEGACY_APP_NAME)
    }

    /// One-time move of the pre-rename data folder. Does nothing if there's no old folder or the
    /// new one already exists (it never overwrites). Returns true if it moved the folder.
    pub fn migrate_legacy_app_data(&self) -> std::io::Result<bool> {
        let legacy = self.legacy_app_data();
        if !legacy.is_dir() || self.app_data.exists() {
            return Ok(false);
        }
        if let Some(parent) = self.app_data.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::rename(&legacy, &self.app_data)?;
        Ok(true)
    }

    /// Default locations, with optional user overrides from config.json.
    pub fn discover(
        env: impl Fn(&str) -> Option<String>,
        exists: impl Fn(&Path) -> bool,
        runelite_override: Option<PathBuf>,
        jagex_override: Option<PathBuf>,
    ) -> Paths {
        let home = env("USERPROFILE").map(PathBuf::from).unwrap_or_else(|| PathBuf::from("C:\\"));
        let local = env("LOCALAPPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData\\Local"));
        let roaming = env("APPDATA").map(PathBuf::from).unwrap_or_else(|| home.join("AppData\\Roaming"));

        let mut runelite_candidates = vec![local.join("RuneLite")];
        let mut jagex_candidates = Vec::new();
        for var in ["ProgramFiles(x86)", "ProgramFiles"] {
            if let Some(pf) = env(var).map(PathBuf::from) {
                runelite_candidates.push(pf.join("RuneLite"));
                jagex_candidates.push(pf.join("Jagex Launcher").join(JAGEX_LAUNCHER_EXE));
            }
        }
        jagex_candidates.push(PathBuf::from("C:\\Program Files (x86)\\Jagex Launcher").join(JAGEX_LAUNCHER_EXE));

        let runelite_dir = runelite_override
            .or_else(|| runelite_candidates.iter().find(|d| exists(&d.join(RUNELITE_EXE))).cloned())
            .unwrap_or_else(|| runelite_candidates[0].clone());
        let jagex_launcher = jagex_override
            .or_else(|| jagex_candidates.iter().find(|p| exists(p)).cloned())
            .unwrap_or_else(|| jagex_candidates[0].clone());

        Paths {
            dot_runelite: home.join(".runelite"),
            runelite_dir,
            jagex_launcher,
            app_data: roaming.join("Keyring"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn env_of(map: HashMap<&'static str, &'static str>) -> impl Fn(&str) -> Option<String> {
        move |k| map.get(k).map(|v| v.to_string())
    }

    #[test]
    fn prefers_existing_install_locations() {
        let env = env_of(HashMap::from([
            ("USERPROFILE", "C:\\Users\\player"),
            ("LOCALAPPDATA", "C:\\Users\\player\\AppData\\Local"),
            ("APPDATA", "C:\\Users\\player\\AppData\\Roaming"),
            ("ProgramFiles(x86)", "C:\\Program Files (x86)"),
            ("ProgramFiles", "C:\\Program Files"),
        ]));
        // RuneLite installed under Program Files, Jagex Launcher in the usual place.
        let exists = |p: &Path| {
            let s = p.to_string_lossy();
            s == PathBuf::from("C:\\Program Files").join("RuneLite").join("RuneLite.exe").to_string_lossy()
                || s == PathBuf::from("C:\\Program Files (x86)").join("Jagex Launcher").join("JagexLauncher.exe").to_string_lossy()
        };
        let p = Paths::discover(env, exists, None, None);
        assert_eq!(p.runelite_dir, PathBuf::from("C:\\Program Files").join("RuneLite"));
        assert_eq!(p.jagex_launcher, PathBuf::from("C:\\Program Files (x86)").join("Jagex Launcher").join("JagexLauncher.exe"));
        assert_eq!(p.dot_runelite, PathBuf::from("C:\\Users\\player").join(".runelite"));
        assert_eq!(p.app_data, PathBuf::from("C:\\Users\\player\\AppData\\Roaming").join("Keyring"));
    }

    #[test]
    fn defaults_and_overrides() {
        let env = env_of(HashMap::from([("USERPROFILE", "C:\\Users\\player"), ("LOCALAPPDATA", "L")]));
        let p = Paths::discover(&env, |_| false, None, None);
        assert_eq!(p.runelite_dir, PathBuf::from("L").join("RuneLite"));
        let p = Paths::discover(&env, |_| false, Some("D:\\RL".into()), Some("D:\\JL\\JagexLauncher.exe".into()));
        assert_eq!(p.runelite_dir, PathBuf::from("D:\\RL"));
        assert_eq!(p.jagex_launcher, PathBuf::from("D:\\JL\\JagexLauncher.exe"));
    }

    #[test]
    fn migrates_legacy_data_folder_once() {
        let root = std::env::temp_dir().join(format!("keyring-paths-{}", uuid::Uuid::new_v4()));
        let p = Paths {
            dot_runelite: root.join(".runelite"),
            runelite_dir: root.join("RuneLite"),
            jagex_launcher: root.join("JagexLauncher.exe"),
            app_data: root.join("Roaming").join("Keyring"),
        };
        assert_eq!(p.legacy_app_data(), root.join("Roaming").join(LEGACY_APP_NAME));

        // Nothing to move.
        assert!(!p.migrate_legacy_app_data().unwrap());

        // Old folder only: moved with its contents.
        std::fs::create_dir_all(p.legacy_app_data()).unwrap();
        std::fs::write(p.legacy_app_data().join("accounts.json"), "[]").unwrap();
        assert!(p.migrate_legacy_app_data().unwrap());
        assert_eq!(std::fs::read_to_string(p.accounts_file()).unwrap(), "[]");
        assert!(!p.legacy_app_data().exists());

        // Both exist: the new folder is never overwritten.
        std::fs::create_dir_all(p.legacy_app_data()).unwrap();
        std::fs::write(p.legacy_app_data().join("accounts.json"), "old").unwrap();
        assert!(!p.migrate_legacy_app_data().unwrap());
        assert_eq!(std::fs::read_to_string(p.accounts_file()).unwrap(), "[]");
        let _ = std::fs::remove_dir_all(root);
    }
}
