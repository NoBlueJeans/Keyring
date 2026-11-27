//! Processes, launching, single-instance and "open at login".

use crate::credentials::JagexCredentials;
use crate::credfile::CredentialsFile;
use crate::env::is_scrubbed;
use crate::paths::Paths;
use crate::WRITE_CREDENTIALS_FLAG;
use anyhow::{bail, Context, Result};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
use winreg::RegKey;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VALUE: &str = "Keyring";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Returns false if another copy is already running. The mutex lives for the life of the process.
/// `wait`: after an update, the previous copy may still be closing, so keep trying for a while.
pub fn claim_single_instance(wait: bool) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    let name = wide("Local\\io.github.nobluejeans.runelite-accounts");
    let attempts = if wait { 75 } else { 1 }; // up to ~15 s
    for i in 0..attempts {
        let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if !handle.is_null() && unsafe { GetLastError() } != ERROR_ALREADY_EXISTS {
            return true; // keep the handle open for the life of the process
        }
        if !handle.is_null() {
            unsafe { CloseHandle(handle) };
        }
        if i + 1 < attempts {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
    }
    false
}

/// Argument passed to the new copy after an update so it waits for the old one to exit.
pub const AFTER_UPDATE_ARG: &str = "--after-update";

/// Starts `exe` (the freshly installed copy) detached from this process.
pub fn start_updated(exe: &std::path::Path) -> Result<()> {
    Command::new(exe)
        .arg(AFTER_UPDATE_ARG)
        .current_dir(exe.parent().unwrap_or(exe))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
    Ok(())
}

pub fn is_process_running(image: &str) -> bool {
    let out = Command::new("tasklist")
        .args(["/FI", &format!("IMAGENAME eq {image}"), "/FO", "CSV", "/NH"])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output();
    match out {
        Ok(o) => String::from_utf8_lossy(&o.stdout).to_ascii_lowercase().contains(&format!("\"{}\"", image.to_ascii_lowercase())),
        Err(_) => false,
    }
}

/// Asks the process to close; forces it after a few seconds if it's still running.
pub fn quit_process(image: &str) {
    let run = |force: bool| {
        let mut c = Command::new("taskkill");
        c.args(["/IM", image]);
        if force {
            c.arg("/F");
        }
        let _ = c.creation_flags(CREATE_NO_WINDOW).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
    };
    run(false);
    for _ in 0..10 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if !is_process_running(image) {
            return;
        }
    }
    run(true);
}

/// Opens the Jagex Launcher with RUNELITE_ARGS=--insecure-write-credentials in its environment.
/// RuneLite's launcher appends RUNELITE_ARGS to the client arguments, and the Jagex Launcher
/// starts RuneLite as its own child, so the flag reaches RuneLite without touching any settings.
pub fn open_jagex_launcher_for_capture(paths: &Paths) -> Result<()> {
    let exe = &paths.jagex_launcher;
    if !exe.exists() {
        bail!("The Jagex Launcher wasn't found at {}", exe.display());
    }
    let mut cmd = Command::new(exe);
    for (k, _) in std::env::vars_os() {
        if is_scrubbed(&k.to_string_lossy()) {
            cmd.env_remove(&k);
        }
    }
    cmd.env("RUNELITE_ARGS", WRITE_CREDENTIALS_FLAG)
        .current_dir(exe.parent().unwrap_or(exe))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))?;
    Ok(())
}

/// Starts RuneLite with the account's session in its environment (as the Jagex Launcher does),
/// tagged with the account id and (optionally) a RuneLite profile. Returns the launcher's pid.
pub fn launch_runelite(paths: &Paths, creds: &JagexCredentials, account_id: &str, profile: Option<&str>) -> Result<u32> {
    let exe = paths.runelite_exe();
    if !exe.exists() {
        bail!("RuneLite wasn't found at {}. Install RuneLite, or reinstall it in its usual location.", exe.display());
    }
    if CredentialsFile::new(paths.credentials_file()).exists() {
        bail!("{} exists. RuneLite might use it instead of the account you picked, so the launch was stopped. Restart Keyring to move it into Credential Manager, or delete it.", paths.credentials_file().display());
    }
    let mut cmd = Command::new(&exe);
    cmd.env_clear();
    for (k, v) in std::env::vars_os() {
        if !is_scrubbed(&k.to_string_lossy()) {
            cmd.env(k, v);
        }
    }
    for (k, v) in creds.env_vars() {
        cmd.env(k, v);
    }
    cmd.env(crate::env::TAG, account_id);
    // Profile on the command line (see profiles::launch_arguments for why not RUNELITE_ARGS).
    let saved = crate::settings::RuneLiteSettings::new(paths).client_arguments().unwrap_or_default();
    cmd.args(crate::profiles::launch_arguments(profile, &saved));
    cmd.current_dir(&paths.runelite_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .with_context(|| format!("starting {}", exe.display()))
        .map(|child| child.id())
}

pub fn open_at_login_enabled() -> bool {
    RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags(RUN_KEY, KEY_READ)
        .and_then(|k| k.get_value::<String, _>(RUN_VALUE))
        .is_ok()
}

pub fn set_open_at_login(on: bool) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE)?;
    if on {
        let exe = std::env::current_exe()?;
        key.set_value(RUN_VALUE, &format!("\"{}\"", exe.display()))?;
    } else {
        match key.delete_value(RUN_VALUE) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(e.into()),
        }
    }
    Ok(())
}

/// Before the rename, "Open at login" was stored under the old app name and pointed at the old
/// .exe. If that entry exists, remove it and turn the setting on for this copy instead.
pub fn migrate_legacy_open_at_login() -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey_with_flags(RUN_KEY, KEY_READ | KEY_WRITE)?;
    if key.get_value::<String, _>(crate::paths::LEGACY_APP_NAME).is_ok() {
        key.delete_value(crate::paths::LEGACY_APP_NAME)?;
        set_open_at_login(true)?;
    }
    Ok(())
}

/// Opens an https link in the default browser.
pub fn open_url(url: &str) -> Result<()> {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    if !url.starts_with("https://") {
        bail!("refusing to open a non-https link");
    }
    let verb = wide("open");
    let target = wide(url);
    let r = unsafe {
        ShellExecuteW(std::ptr::null_mut(), verb.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), 1)
    };
    // ShellExecute returns a value greater than 32 on success.
    if (r as isize) <= 32 {
        bail!("Windows couldn't open {url}");
    }
    Ok(())
}

/// Snapshot of running processes (pid, parent pid, executable name).
pub fn list_processes() -> Vec<crate::running::Proc> {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        let mut ok = Process32FirstW(snap, &mut entry);
        while ok != 0 {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            out.push(crate::running::Proc {
                pid: entry.th32ProcessID,
                parent: entry.th32ParentProcessID,
                exe: String::from_utf16_lossy(&entry.szExeFile[..len]),
            });
            ok = Process32NextW(snap, &mut entry);
        }
        CloseHandle(snap);
    }
    out
}

/// Brings a visible top-level window belonging to any of `pids` to the front. Returns false if none was found.
pub fn bring_to_front(pids: &[u32]) -> bool {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GetWindow, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SetForegroundWindow, ShowWindow,
        GW_OWNER, SW_RESTORE,
    };
    struct Search<'a> {
        pids: &'a [u32],
        found: HWND,
    }
    unsafe extern "system" fn visit(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let search = &mut *(lparam as *mut Search);
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if search.pids.contains(&pid) && IsWindowVisible(hwnd) != 0 && GetWindow(hwnd, GW_OWNER).is_null() {
            search.found = hwnd;
            return 0; // stop
        }
        1
    }
    let mut search = Search { pids, found: std::ptr::null_mut() };
    unsafe {
        EnumWindows(Some(visit), &mut search as *mut Search as LPARAM);
        if search.found.is_null() {
            return false;
        }
        if IsIconic(search.found) != 0 {
            ShowWindow(search.found, SW_RESTORE);
        }
        SetForegroundWindow(search.found) != 0
    }
}
