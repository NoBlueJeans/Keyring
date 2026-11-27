//! Tracks which accounts have a RuneLite client open, for clients started from Keyring.
//!
//! The RuneLite launcher starts the game as a separate process and exits. Windows keeps a process's
//! parent id even after the parent exits, so Keyring records the launcher's pid at launch and, on each
//! poll, adopts RuneLite/Java processes whose parent is one it already tracks. Pids that disappear are
//! dropped. Only programs named like RuneLite or Java are ever adopted, to avoid mistaking an
//! unrelated program that reused a pid.

use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proc {
    pub pid: u32,
    pub parent: u32,
    /// Executable file name, e.g. "RuneLite.exe".
    pub exe: String,
}

pub fn is_runelite_like(exe: &str) -> bool {
    let e = exe.to_ascii_lowercase();
    e == "runelite.exe" || e == "java.exe" || e == "javaw.exe"
}

#[derive(Debug, Default)]
pub struct Tracker {
    /// Account id → tracked pids (launcher and any game processes it started).
    accounts: HashMap<String, HashSet<u32>>,
}

impl Tracker {
    /// Call right after starting the launcher for `account`.
    pub fn launched(&mut self, account: &str, launcher_pid: u32) {
        self.accounts.entry(account.to_string()).or_default().insert(launcher_pid);
    }

    /// Refreshes from a fresh process list. Returns true if anything changed.
    pub fn update(&mut self, procs: &[Proc]) -> bool {
        let alive: HashMap<u32, &Proc> = procs.iter().map(|p| (p.pid, p)).collect();
        let mut changed = false;
        for pids in self.accounts.values_mut() {
            // Adopt children (and grandchildren) of tracked processes.
            loop {
                let new: Vec<u32> = procs
                    .iter()
                    .filter(|p| pids.contains(&p.parent) && !pids.contains(&p.pid) && is_runelite_like(&p.exe))
                    .map(|p| p.pid)
                    .collect();
                if new.is_empty() {
                    break;
                }
                pids.extend(new);
                changed = true;
            }
            // Forget exited (or no-longer-RuneLite) processes.
            let before = pids.len();
            pids.retain(|pid| alive.get(pid).is_some_and(|p| is_runelite_like(&p.exe)));
            changed |= pids.len() != before;
        }
        self.accounts.retain(|_, pids| !pids.is_empty());
        changed
    }

    pub fn is_running(&self, account: &str) -> bool {
        self.accounts.get(account).is_some_and(|p| !p.is_empty())
    }

    /// Tracked pids for `account`, highest (usually newest, i.e. the game rather than the launcher) first.
    pub fn pids(&self, account: &str) -> Vec<u32> {
        let mut v: Vec<u32> = self.accounts.get(account).map(|s| s.iter().copied().collect()).unwrap_or_default();
        v.sort_unstable_by(|a, b| b.cmp(a));
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, parent: u32, exe: &str) -> Proc {
        Proc { pid, parent, exe: exe.into() }
    }

    #[test]
    fn follows_the_game_process_after_the_launcher_exits() {
        let mut t = Tracker::default();
        t.launched("acct", 100);
        assert!(t.is_running("acct"));

        // Launcher (100) has started the game (200).
        assert!(t.update(&[p(100, 1, "RuneLite.exe"), p(200, 100, "RuneLite.exe"), p(300, 1, "notepad.exe")]));
        assert_eq!(t.pids("acct"), vec![200, 100]);

        // Launcher exits; the game keeps its (now stale) parent id and stays tracked.
        t.update(&[p(200, 100, "RuneLite.exe")]);
        assert_eq!(t.pids("acct"), vec![200]);

        // Game closes.
        t.update(&[]);
        assert!(!t.is_running("acct"));
    }

    #[test]
    fn ignores_unrelated_children_and_reused_pids() {
        let mut t = Tracker::default();
        t.launched("acct", 100);
        t.update(&[p(100, 1, "RuneLite.exe"), p(150, 100, "conhost.exe")]);
        assert_eq!(t.pids("acct"), vec![100]);
        // Pid 100 reused by a different program: no longer counted.
        t.update(&[p(100, 1, "chrome.exe")]);
        assert!(!t.is_running("acct"));
    }

    #[test]
    fn accounts_are_independent() {
        let mut t = Tracker::default();
        t.launched("a", 10);
        t.launched("b", 20);
        t.update(&[p(10, 1, "RuneLite.exe"), p(11, 10, "javaw.exe"), p(20, 1, "RuneLite.exe")]);
        assert_eq!(t.pids("a"), vec![11, 10]);
        assert_eq!(t.pids("b"), vec![20]);
        assert!(!t.is_running("c"));
    }
}
