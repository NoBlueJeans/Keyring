//! Message boxes that come to the front (a tray app's dialogs would otherwise often open behind
//! other windows). Each call runs a nested message loop; the GUI tracks that via `DialogGuard`.

use std::ffi::c_void;
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;

const MB_OK: u32 = 0x0;
const MB_OKCANCEL: u32 = 0x1;
const MB_YESNOCANCEL: u32 = 0x3;
const MB_YESNO: u32 = 0x4;
const MB_ICONERROR: u32 = 0x10;
const MB_ICONQUESTION: u32 = 0x20;
const MB_ICONWARNING: u32 = 0x30;
const MB_ICONINFORMATION: u32 = 0x40;
const MB_SETFOREGROUND: u32 = 0x1_0000;
const MB_TOPMOST: u32 = 0x4_0000;

const IDOK: i32 = 1;
const IDYES: i32 = 6;
const IDNO: i32 = 7;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Yes,
    No,
    Cancel,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn show(owner: Option<*mut c_void>, title: &str, text: &str, flags: u32) -> i32 {
    let t = wide(title);
    let m = wide(text);
    unsafe {
        MessageBoxW(
            owner.unwrap_or(std::ptr::null_mut()),
            m.as_ptr(),
            t.as_ptr(),
            flags | MB_SETFOREGROUND | MB_TOPMOST,
        )
    }
}

pub fn info(owner: Option<*mut c_void>, title: &str, text: &str) {
    show(owner, title, text, MB_OK | MB_ICONINFORMATION);
}

pub fn warning(owner: Option<*mut c_void>, title: &str, text: &str) {
    show(owner, title, text, MB_OK | MB_ICONWARNING);
}

pub fn error(owner: Option<*mut c_void>, title: &str, err: &anyhow::Error) {
    show(owner, title, &format!("{err:#}"), MB_OK | MB_ICONERROR);
}

pub fn ok_cancel(owner: Option<*mut c_void>, title: &str, text: &str) -> bool {
    show(owner, title, text, MB_OKCANCEL | MB_ICONQUESTION) == IDOK
}

pub fn yes_no(owner: Option<*mut c_void>, title: &str, text: &str, warning: bool) -> bool {
    let icon = if warning { MB_ICONWARNING } else { MB_ICONQUESTION };
    show(owner, title, text, MB_YESNO | icon) == IDYES
}

pub fn yes_no_cancel(owner: Option<*mut c_void>, title: &str, text: &str) -> Choice {
    match show(owner, title, text, MB_YESNOCANCEL | MB_ICONQUESTION) {
        IDYES => Choice::Yes,
        IDNO => Choice::No,
        _ => Choice::Cancel,
    }
}
