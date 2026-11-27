// No console window on Windows.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() {
    keyring_core::win::run();
}

#[cfg(not(windows))]
fn main() {
    eprintln!("Keyring for Windows only runs on Windows. Build it with ./build-windows.sh.");
    std::process::exit(1);
}
