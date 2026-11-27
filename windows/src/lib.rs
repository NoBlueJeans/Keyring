//! Platform-independent core of Keyring for Windows.
//! Everything here is unit-tested on any OS; the Windows-only GUI and
//! Credential Manager code live in `win/` and are compiled only on Windows.

pub mod accounts;
pub mod client_log;
pub mod credentials;
pub mod credfile;
pub mod env;
pub mod paths;
pub mod profiles;
pub mod running;
pub mod secret_store;
pub mod settings;
pub mod update;

#[cfg(windows)]
pub mod win;

pub const SERVICE: &str = "io.github.nobluejeans.runelite-accounts";
pub const WRITE_CREDENTIALS_FLAG: &str = "--insecure-write-credentials";
