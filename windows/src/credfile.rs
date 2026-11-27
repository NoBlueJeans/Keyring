//! The plain-text `credentials.properties` RuneLite writes. Kept on disk as briefly as possible.

use crate::credentials::JagexCredentials;
use anyhow::Result;
use std::io::ErrorKind;
use std::path::PathBuf;

pub struct CredentialsFile {
    pub path: PathBuf,
}

pub enum ReadResult {
    Absent,
    /// Exists but doesn't hold a complete session (may still be being written).
    Incomplete,
    Credentials(JagexCredentials),
}

impl CredentialsFile {
    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn exists(&self) -> bool {
        self.path.exists()
    }

    pub fn modified(&self) -> Option<std::time::SystemTime> {
        std::fs::metadata(&self.path).and_then(|m| m.modified()).ok()
    }

    /// On Unix, restrict to the owner. On Windows the file inherits the user-profile ACL
    /// (you, SYSTEM and Administrators only), so there is nothing extra to do.
    pub fn lock_down(&self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&self.path, std::fs::Permissions::from_mode(0o600));
        }
    }

    /// Never deletes.
    pub fn read(&self) -> ReadResult {
        if !self.exists() {
            return ReadResult::Absent;
        }
        self.lock_down();
        let Ok(mut bytes) = std::fs::read(&self.path) else {
            return ReadResult::Incomplete;
        };
        let text = String::from_utf8_lossy(&bytes).into_owned();
        zeroize::Zeroize::zeroize(&mut bytes);
        let mut text = text;
        let result = match JagexCredentials::from_properties(&text) {
            Ok(c) => ReadResult::Credentials(c),
            Err(_) => ReadResult::Incomplete,
        };
        zeroize::Zeroize::zeroize(&mut text);
        result
    }

    /// Missing file is fine.
    pub fn delete(&self) -> Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_file() -> CredentialsFile {
        let dir = std::env::temp_dir().join(format!("rla-test-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        CredentialsFile::new(dir.join("credentials.properties"))
    }

    #[test]
    fn read_and_delete() {
        let f = temp_file();
        assert!(matches!(f.read(), ReadResult::Absent));
        std::fs::write(&f.path, "JX_SESSION_ID=s\nJX_CHARACTER_ID=1\nJX_DISPLAY_NAME=A B\n").unwrap();
        match f.read() {
            ReadResult::Credentials(c) => assert_eq!(c.display_name(), Some("A B")),
            _ => panic!("expected credentials"),
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(&f.path).unwrap().permissions().mode() & 0o777, 0o600);
        }
        f.delete().unwrap();
        assert!(!f.exists());
        f.delete().unwrap();
        let _ = std::fs::remove_dir_all(f.path.parent().unwrap());
    }

    #[test]
    fn partial_file_is_incomplete() {
        let f = temp_file();
        std::fs::write(&f.path, "JX_CHARACTER_ID=1\n").unwrap();
        assert!(matches!(f.read(), ReadResult::Incomplete));
        let _ = std::fs::remove_dir_all(f.path.parent().unwrap());
    }
}
