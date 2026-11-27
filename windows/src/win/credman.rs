//! `RawStore` backed by the Windows Credential Manager (generic credentials).
//! Items persist for this user on this PC only (CRED_PERSIST_LOCAL_MACHINE: never roamed).

use crate::secret_store::RawStore;
use anyhow::{bail, Result};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::{GetLastError, ERROR_NOT_FOUND, FILETIME};
use windows_sys::Win32::Security::Credentials::{
    CredDeleteW, CredEnumerateW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE,
    CRED_TYPE_GENERIC,
};

/// CRED_MAX_CREDENTIAL_BLOB_SIZE (5 * 512).
const MAX_BLOB: usize = 2560;

pub struct CredManStore;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

unsafe fn from_wide(p: *const u16) -> String {
    if p.is_null() {
        return String::new();
    }
    let mut len = 0;
    while *p.add(len) != 0 {
        len += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(p, len))
}

fn os_error(what: &str) -> anyhow::Error {
    anyhow::anyhow!("Credential Manager {what} failed: {}", std::io::Error::last_os_error())
}

impl RawStore for CredManStore {
    fn max_blob(&self) -> usize {
        MAX_BLOB
    }

    fn write(&self, target: &str, blob: &[u8]) -> Result<()> {
        if blob.len() > MAX_BLOB {
            bail!("credential blob too large");
        }
        let mut target_w = wide(target);
        let mut user_w = wide("Keyring");
        let cred = CREDENTIALW {
            Flags: 0,
            Type: CRED_TYPE_GENERIC,
            TargetName: target_w.as_mut_ptr(),
            Comment: null_mut(),
            LastWritten: FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 },
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_ptr() as *mut u8,
            Persist: CRED_PERSIST_LOCAL_MACHINE,
            AttributeCount: 0,
            Attributes: null_mut(),
            TargetAlias: null_mut(),
            UserName: user_w.as_mut_ptr(),
        };
        if unsafe { CredWriteW(&cred, 0) } == 0 {
            return Err(os_error("write"));
        }
        Ok(())
    }

    fn read(&self, target: &str) -> Result<Option<Vec<u8>>> {
        let target_w = wide(target);
        let mut p: *mut CREDENTIALW = null_mut();
        if unsafe { CredReadW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) } == 0 {
            if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                return Ok(None);
            }
            return Err(os_error("read"));
        }
        let data = unsafe {
            let c = &*p;
            let bytes = if c.CredentialBlob.is_null() || c.CredentialBlobSize == 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec()
            };
            // Wipe Windows' copy before freeing it.
            if !c.CredentialBlob.is_null() {
                std::ptr::write_bytes(c.CredentialBlob, 0, c.CredentialBlobSize as usize);
            }
            CredFree(p as *const _);
            bytes
        };
        Ok(Some(data))
    }

    fn delete(&self, target: &str) -> Result<()> {
        let target_w = wide(target);
        if unsafe { CredDeleteW(target_w.as_ptr(), CRED_TYPE_GENERIC, 0) } == 0 {
            if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                return Ok(());
            }
            return Err(os_error("delete"));
        }
        Ok(())
    }

    fn list(&self, prefix: &str) -> Result<Vec<String>> {
        let filter = wide(&format!("{prefix}*"));
        let mut count: u32 = 0;
        let mut items: *mut *mut CREDENTIALW = null_mut();
        if unsafe { CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut items) } == 0 {
            if unsafe { GetLastError() } == ERROR_NOT_FOUND {
                return Ok(Vec::new());
            }
            return Err(os_error("enumerate"));
        }
        let mut names = Vec::with_capacity(count as usize);
        unsafe {
            for i in 0..count as usize {
                let c = &**items.add(i);
                let name = from_wide(c.TargetName);
                // The filter's wildcard is case-insensitive; keep exact prefix matches only.
                if name.starts_with(prefix) {
                    names.push(name);
                }
            }
            CredFree(items as *const _);
        }
        Ok(names)
    }
}
