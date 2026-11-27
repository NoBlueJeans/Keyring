//! Watches RuneLite's client.log for "starting up, args: ..." lines written after a point in time.
//! Only client *arguments* appear on that line (never the JX_* environment), so it's safe to read.
//! Instead of parsing timestamps, we remember how long the log was when the capture started and
//! only look at what was appended since (or the whole file if it was rotated).

use std::path::PathBuf;

pub struct ClientLogWatcher {
    path: PathBuf,
    start_len: usize,
    /// First bytes of the file when we started, to detect rotation to a new file.
    head: Vec<u8>,
}

impl ClientLogWatcher {
    pub fn starting_now(path: PathBuf) -> Self {
        let bytes = std::fs::read(&path).unwrap_or_default();
        let head = bytes[..bytes.len().min(256)].to_vec();
        Self { path, start_len: bytes.len(), head }
    }

    /// Client arguments of the latest RuneLite start-up since the watcher was created.
    pub fn latest_startup_args(&self) -> Option<String> {
        let bytes = std::fs::read(&self.path).ok()?;
        let rotated = bytes.len() < self.start_len || !bytes.starts_with(&self.head);
        let from = if rotated { 0 } else { self.start_len };
        latest_startup_args_in(&String::from_utf8_lossy(&bytes[from..]))
    }
}

pub fn latest_startup_args_in(text: &str) -> Option<String> {
    const MARK: &str = "starting up, args:";
    text.lines()
        .rev()
        .find_map(|l| l.find(MARK).map(|i| l[i + MARK.len()..].trim().to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_latest_args() {
        let text = "2026-11-26 22:16:02 GMT [main] INFO  net.runelite.client.RuneLite - RuneLite 1.13.8 (launcher version 2.7.7) starting up, args: none\nother\n2026-11-26 23:20:24 GMT [main] INFO  net.runelite.client.RuneLite - RuneLite 1.13.8 (launcher version 2.7.7) starting up, args: --insecure-write-credentials --insecure-write-credentials\r\n";
        assert_eq!(latest_startup_args_in(text).as_deref(), Some("--insecure-write-credentials --insecure-write-credentials"));
        assert_eq!(latest_startup_args_in("nothing here"), None);
    }

    #[test]
    fn only_reads_new_lines() {
        let dir = std::env::temp_dir().join(format!("rla-log-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("client.log");
        std::fs::write(&log, "x starting up, args: none\n").unwrap();
        let w = ClientLogWatcher::starting_now(log.clone());
        assert_eq!(w.latest_startup_args(), None);
        std::fs::write(&log, "x starting up, args: none\ny starting up, args: --insecure-write-credentials\n").unwrap();
        assert_eq!(w.latest_startup_args().as_deref(), Some("--insecure-write-credentials"));
        // Rotated (shorter) file: read from the start.
        std::fs::write(&log, "z starting up, args: none\n").unwrap();
        assert_eq!(w.latest_startup_args().as_deref(), Some("none"));
        let _ = std::fs::remove_dir_all(dir);
    }
}
