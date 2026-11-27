//! Per-account secret storage on top of a raw key/blob store (Windows Credential Manager in the app,
//! an in-memory map in tests).
//!
//! Credential Manager limits a generic credential's blob to 2560 bytes, and a Jagex session with
//! access/refresh tokens can exceed that. So a secret is split into chunks:
//!   `<service>/<account>`      → [chunk count: u8] + first part
//!   `<service>/<account>#<i>`  → part i (i ≥ 1)

use anyhow::{bail, Result};

pub trait RawStore {
    /// Maximum bytes in one blob.
    fn max_blob(&self) -> usize;
    fn write(&self, target: &str, blob: &[u8]) -> Result<()>;
    fn read(&self, target: &str) -> Result<Option<Vec<u8>>>;
    /// Deleting a missing target is not an error.
    fn delete(&self, target: &str) -> Result<()>;
    /// All targets starting with `prefix`.
    fn list(&self, prefix: &str) -> Result<Vec<String>>;
}

pub struct SecretStore<R: RawStore> {
    pub raw: R,
    pub service: String,
}

impl<R: RawStore> SecretStore<R> {
    pub fn new(raw: R, service: impl Into<String>) -> Self {
        Self { raw, service: service.into() }
    }

    fn base(&self, account: &str) -> String {
        format!("{}/{}", self.service, account)
    }

    fn chunk(&self, account: &str, i: usize) -> String {
        format!("{}/{}#{}", self.service, account, i)
    }

    pub fn save(&self, account: &str, data: &[u8]) -> Result<()> {
        if account.contains('#') || account.contains('/') {
            bail!("invalid account name");
        }
        let max = self.raw.max_blob();
        let first_len = (max - 1).min(data.len());
        let (first, rest) = data.split_at(first_len);
        let extra: Vec<&[u8]> = rest.chunks(max).collect();
        let count = 1 + extra.len();
        if count > u8::MAX as usize {
            bail!("secret too large");
        }
        // Extra chunks first, then the header chunk, so a reader never sees a header pointing at missing parts.
        for (i, part) in extra.iter().enumerate() {
            self.raw.write(&self.chunk(account, i + 1), part)?;
        }
        let mut head = Vec::with_capacity(first.len() + 1);
        head.push(count as u8);
        head.extend_from_slice(first);
        let result = self.raw.write(&self.base(account), &head);
        zeroize::Zeroize::zeroize(&mut head);
        result?;
        // Remove stale chunks from a previous, longer secret.
        let prefix = format!("{}#", self.base(account));
        for target in self.raw.list(&prefix)? {
            if let Ok(i) = target[prefix.len()..].parse::<usize>() {
                if i >= count {
                    self.raw.delete(&target)?;
                }
            }
        }
        Ok(())
    }

    pub fn read(&self, account: &str) -> Result<Option<Vec<u8>>> {
        let Some(mut head) = self.raw.read(&self.base(account))? else { return Ok(None) };
        if head.is_empty() {
            bail!("stored secret is corrupt");
        }
        let count = head[0] as usize;
        let mut out = head[1..].to_vec();
        zeroize::Zeroize::zeroize(&mut head);
        for i in 1..count {
            match self.raw.read(&self.chunk(account, i))? {
                Some(mut part) => {
                    out.extend_from_slice(&part);
                    zeroize::Zeroize::zeroize(&mut part);
                }
                None => bail!("stored secret is incomplete (part {i} of {count} missing)"),
            }
        }
        Ok(Some(out))
    }

    pub fn delete(&self, account: &str) -> Result<()> {
        let prefix = format!("{}#", self.base(account));
        for target in self.raw.list(&prefix)? {
            self.raw.delete(&target)?;
        }
        self.raw.delete(&self.base(account))
    }

    /// Account names (no secret data is read).
    pub fn accounts(&self) -> Result<Vec<String>> {
        let prefix = format!("{}/", self.service);
        let mut names: Vec<String> = self
            .raw
            .list(&prefix)?
            .into_iter()
            .map(|t| t[prefix.len()..].to_string())
            .filter(|a| !a.contains('#'))
            .collect();
        names.sort();
        Ok(names)
    }
}

/// In-memory store for tests.
#[derive(Default)]
pub struct MemoryStore {
    pub max: usize,
    pub items: std::cell::RefCell<std::collections::BTreeMap<String, Vec<u8>>>,
}

impl MemoryStore {
    pub fn with_max(max: usize) -> Self {
        Self { max, items: Default::default() }
    }
}

impl RawStore for MemoryStore {
    fn max_blob(&self) -> usize {
        self.max
    }
    fn write(&self, target: &str, blob: &[u8]) -> Result<()> {
        if blob.len() > self.max {
            bail!("blob too large");
        }
        self.items.borrow_mut().insert(target.to_string(), blob.to_vec());
        Ok(())
    }
    fn read(&self, target: &str) -> Result<Option<Vec<u8>>> {
        Ok(self.items.borrow().get(target).cloned())
    }
    fn delete(&self, target: &str) -> Result<()> {
        self.items.borrow_mut().remove(target);
        Ok(())
    }
    fn list(&self, prefix: &str) -> Result<Vec<String>> {
        Ok(self.items.borrow().keys().filter(|k| k.starts_with(prefix)).cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::JagexCredentials;

    fn store(max: usize) -> SecretStore<MemoryStore> {
        SecretStore::new(MemoryStore::with_max(max), "svc")
    }

    #[test]
    fn small_secret_single_item() {
        let s = store(2560);
        s.save("a", b"hello").unwrap();
        assert_eq!(s.read("a").unwrap().unwrap(), b"hello");
        assert_eq!(s.raw.items.borrow().len(), 1);
        assert_eq!(s.accounts().unwrap(), vec!["a"]);
    }

    #[test]
    fn large_secret_is_chunked_and_shrinks_cleanly() {
        let s = store(10);
        let big: Vec<u8> = (0..95u8).collect();
        s.save("a", &big).unwrap();
        assert_eq!(s.read("a").unwrap().unwrap(), big);
        // Head holds 9 bytes; the remaining 86 need 9 chunks of up to 10.
        assert_eq!(s.raw.items.borrow().len(), 1 + 9);
        assert_eq!(s.accounts().unwrap(), vec!["a"], "chunks are not listed as accounts");

        // Overwrite with a short secret: stale chunks are removed.
        s.save("a", b"tiny").unwrap();
        assert_eq!(s.read("a").unwrap().unwrap(), b"tiny");
        assert_eq!(s.raw.items.borrow().len(), 1);
    }

    #[test]
    fn exact_boundaries() {
        let s = store(10);
        for len in [0usize, 8, 9, 10, 19, 20, 29] {
            let data: Vec<u8> = (0..len as u8).collect();
            s.save("b", &data).unwrap();
            assert_eq!(s.read("b").unwrap().unwrap(), data, "len {len}");
        }
    }

    #[test]
    fn delete_removes_all_chunks_and_missing_is_ok() {
        let s = store(10);
        s.save("a", &[7u8; 50]).unwrap();
        s.save("b", b"keep").unwrap();
        s.delete("a").unwrap();
        assert_eq!(s.read("a").unwrap(), None);
        assert_eq!(s.read("b").unwrap().unwrap(), b"keep");
        assert_eq!(s.accounts().unwrap(), vec!["b"]);
        s.delete("never-existed").unwrap();
    }

    #[test]
    fn missing_chunk_is_an_error_not_garbage() {
        let s = store(10);
        s.save("a", &[1u8; 30]).unwrap();
        s.raw.items.borrow_mut().remove("svc/a#2");
        assert!(s.read("a").is_err());
    }

    #[test]
    fn rejects_bad_account_names() {
        let s = store(10);
        assert!(s.save("a#1", b"x").is_err());
        assert!(s.save("a/b", b"x").is_err());
    }

    #[test]
    fn realistic_credentials_with_long_tokens() {
        let s = store(2560);
        let mut map = std::collections::BTreeMap::new();
        map.insert("JX_SESSION_ID".into(), "s".repeat(40));
        map.insert("JX_CHARACTER_ID".into(), "123".into());
        map.insert("JX_DISPLAY_NAME".into(), "With Spaces".into());
        map.insert("JX_ACCESS_TOKEN".into(), "a".repeat(1800));
        map.insert("JX_REFRESH_TOKEN".into(), "r".repeat(1800));
        let creds = JagexCredentials::from_map(map).unwrap();
        s.save("acct", &creds.encode()).unwrap();
        assert!(s.raw.items.borrow().len() > 1, "should need more than one credential");
        let back = JagexCredentials::decode(&s.read("acct").unwrap().unwrap()).unwrap();
        assert_eq!(back, creds);
    }
}
