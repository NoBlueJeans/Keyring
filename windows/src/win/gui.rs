//! The tray icon, its menu, and the guided "Add account" window.
//!
//! Re-entrancy: every message box runs a nested message loop, so timer ticks and clicks can
//! arrive while one is open. `dialogs_open` makes the timers and the tray menu stand down while
//! a dialog is showing, and RefCell borrows are never held across a dialog call.

use super::credman::CredManStore;
use super::dialogs::{self, Choice};
use super::system;
use crate::accounts::{self, AccountMetadata, AppConfig};
use crate::client_log::ClientLogWatcher;
use crate::credentials::JagexCredentials;
use crate::credfile::{CredentialsFile, ReadResult};
use crate::paths::{Paths, JAGEX_LAUNCHER_EXE, RUNELITE_EXE};
use crate::secret_store::SecretStore;
use crate::settings::RuneLiteSettings;
use crate::update;
use crate::{SERVICE, WRITE_CREDENTIALS_FLAG};
use anyhow::{anyhow, Result};
use native_windows_gui as nwg;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, Instant, SystemTime};

const TITLE: &str = "Keyring";
const POLL: Duration = Duration::from_millis(250);
const LAUNCH_GAP: Duration = Duration::from_secs(5);

/// (was it a manual check?, result) handed from the background check to the UI thread.
type InstallSlot = std::sync::Arc<std::sync::Mutex<Option<Result<Vec<u8>>>>>;
type UpdateSlot = std::sync::Arc<std::sync::Mutex<Option<(bool, Result<update::Outcome>)>>>;

#[derive(Clone)]
enum Action {
    Launch(String),
    LaunchAll,
    Add,
    ShowCapture,
    Refresh(String),
    Remove(String),
    ToggleLogin,
    OpenUpdate,
    InstallUpdate,
    ToggleUpdateChecks,
    CheckUpdatesNow,
    Quit,
}

/// Field order matters: items are dropped before the menus that own them.
#[derive(Default)]
struct TrayMenu {
    items: Vec<(nwg::MenuItem, Action)>,
    seps: Vec<nwg::MenuSeparator>,
    subs: Vec<nwg::Menu>,
    menu: nwg::Menu,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Nickname,
    Waiting,
    Done,
}

#[derive(Default)]
struct CaptureUi {
    window: nwg::Window,
    panel: nwg::ImageFrame,
    divider: nwg::ImageFrame,
    heading: nwg::Label,
    body: nwg::Label,
    caption: nwg::Label,
    nick: nwg::TextInput,
    progress: nwg::ProgressBar,
    primary: nwg::Button,
    secondary: nwg::Button,
}

struct Capture {
    ui: CaptureUi,
    handler: Option<nwg::EventHandler>,
    target: Option<AccountMetadata>,
    nickname: String,
    phase: Phase,
    log: Option<ClientLogWatcher>,
    used_settings: bool,
    asked_fallback: bool,
    flag_seen: Option<Instant>,
    slow_hint_shown: bool,
    ticks: u32,
    incomplete_ticks: u32,
    finished: bool,
}

#[derive(Default)]
pub struct App {
    window: nwg::MessageWindow,
    icon: nwg::Icon,
    heading_font: nwg::Font,
    body_font: nwg::Font,
    caption_font: nwg::Font,
    tray: nwg::TrayNotification,
    guard_timer: nwg::AnimationTimer,
    poll_timer: nwg::AnimationTimer,
    launch_timer: nwg::AnimationTimer,
    update_timer: nwg::AnimationTimer,
    update_notice: nwg::Notice,
    install_notice: nwg::Notice,
    /// The verified new Keyring.exe, handed from the download thread to the UI thread.
    install_result: InstallSlot,
    installing: Cell<bool>,
    /// Filled by the background update check, read on the UI thread when `update_notice` fires.
    update_result: UpdateSlot,
    update_checking: Cell<bool>,
    available_update: RefCell<Option<update::Release>>,
    handler: RefCell<Option<nwg::EventHandler>>,

    menu: RefCell<Option<TrayMenu>>,
    paths: RefCell<Option<Paths>>,
    config: RefCell<AppConfig>,
    accounts: RefCell<Vec<AccountMetadata>>,
    capture: RefCell<Option<Capture>>,
    retired: RefCell<Vec<Capture>>,
    launch_queue: RefCell<VecDeque<AccountMetadata>>,
    stray_seen: Cell<Option<SystemTime>>,
    dialogs_open: Cell<u32>,
}

fn store() -> SecretStore<CredManStore> {
    SecretStore::new(CredManStore, SERVICE)
}

fn hwnd_of(handle: nwg::ControlHandle) -> Option<*mut c_void> {
    handle.hwnd().map(|h| h as *mut c_void)
}

/// '&' marks a keyboard shortcut in Win32 menus.
fn menu_text(s: &str) -> String {
    s.replace('&', "&&")
}

/// Gives a push button the highlighted "default button" look (BS_DEFPUSHBUTTON) or removes it.
fn set_default_button(button: &nwg::Button, default: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
    const BM_SETSTYLE: u32 = 0x00F4;
    const BS_PUSHBUTTON: usize = 0x0;
    const BS_DEFPUSHBUTTON: usize = 0x1;
    if let Some(hwnd) = button.handle.hwnd() {
        let style = if default { BS_DEFPUSHBUTTON } else { BS_PUSHBUTTON };
        unsafe { SendMessageW(hwnd as *mut c_void, BM_SETSTYLE, style, 1) };
    }
}

fn dos(s: &str) -> String {
    s.replace("\r\n", "\n").replace('\n', "\r\n")
}

pub fn run() {
    nwg::init().expect("failed to initialise the Windows GUI");
    let _ = nwg::Font::set_global_family("Segoe UI");

    let after_update = std::env::args().any(|a| a == system::AFTER_UPDATE_ARG);
    if let Ok(exe) = std::env::current_exe() {
        update::cleanup_previous(&exe);
    }
    if !system::claim_single_instance(after_update) {
        dialogs::info(None, TITLE, "Keyring is already running. Look for its icon in the system tray (you may need to click the ^ arrow).");
        return;
    }

    let app = match App::build() {
        Ok(app) => app,
        Err(e) => {
            dialogs::error(None, "Keyring couldn't start", &e);
            return;
        }
    };
    app.startup();
    nwg::dispatch_thread_events();
    app.shutdown();
}

impl App {
    fn build() -> Result<Rc<App>> {
        let mut app = App::default();
        nwg::MessageWindow::builder().build(&mut app.window)?;

        app.icon = nwg::EmbedResource::load(None)
            .ok()
            .and_then(|e| e.icon(1, None))
            .unwrap_or_else(|| nwg::Icon::from_system(nwg::OemIcon::Information));

        nwg::Font::builder().family("Segoe UI Semibold").size(28).build(&mut app.heading_font)?;
        nwg::Font::builder().family("Segoe UI").size(20).build(&mut app.body_font)?;
        nwg::Font::builder().family("Segoe UI Semibold").size(18).build(&mut app.caption_font)?;

        nwg::TrayNotification::builder()
            .parent(&app.window)
            .icon(Some(&app.icon))
            .tip(Some(TITLE))
            .build(&mut app.tray)?;

        nwg::AnimationTimer::builder().parent(&app.window).interval(Duration::from_secs(3)).active(true).build(&mut app.guard_timer)?;
        nwg::AnimationTimer::builder().parent(&app.window).interval(POLL).active(false).build(&mut app.poll_timer)?;
        nwg::AnimationTimer::builder().parent(&app.window).interval(LAUNCH_GAP).active(false).build(&mut app.launch_timer)?;
        // Ticks every minute; a check only runs once a day has passed since the last one.
        nwg::AnimationTimer::builder().parent(&app.window).interval(Duration::from_secs(60)).active(true).build(&mut app.update_timer)?;
        nwg::Notice::builder().parent(&app.window).build(&mut app.update_notice)?;
        nwg::Notice::builder().parent(&app.window).build(&mut app.install_notice)?;

        let app = Rc::new(app);
        let weak = Rc::downgrade(&app);
        let handler = nwg::full_bind_event_handler(&app.window.handle, move |evt, data, handle| {
            if let Some(app) = weak.upgrade() {
                app.on_event(evt, &data, handle);
            }
        });
        *app.handler.borrow_mut() = Some(handler);
        app.reload_paths();
        Ok(app)
    }

    fn reload_paths(&self) {
        let env = |k: &str| std::env::var(k).ok();
        let defaults = Paths::discover(env, |p| p.exists(), None, None);
        // The app used to be called "RuneLite Accounts"; bring its data folder along (once).
        if let Err(e) = defaults.migrate_legacy_app_data() {
            self.error("Couldn't move your saved account list from the old “RuneLite Accounts” folder", &e.into());
        }
        let config = accounts::load_config(&defaults.config_file());
        let paths = Paths::discover(env, |p| p.exists(), config.runelite_dir.clone(), config.jagex_launcher.clone());
        *self.config.borrow_mut() = config;
        *self.paths.borrow_mut() = Some(paths);
    }

    fn paths(&self) -> Paths {
        self.paths.borrow().clone().expect("paths are set at start-up")
    }

    fn startup(self: &Rc<Self>) {
        if let Err(e) = system::migrate_legacy_open_at_login() {
            self.error("Couldn't update the “Open at login” setting from the old app name", &e);
        }
        let paths = self.paths();
        match accounts::load_accounts(&paths.accounts_file()) {
            Ok(list) => *self.accounts.borrow_mut() = list,
            Err(e) => self.error("Couldn't read the saved account list", &e),
        }

        // A previous capture that used the settings.json fallback didn't finish: undo it now.
        let settings = RuneLiteSettings::new(&paths);
        if settings.has_pending_edit() {
            match settings.remove_write_credentials() {
                Ok(()) => self.info("Cleaned up", "A previous “Add account” didn't finish, so the temporary --insecure-write-credentials setting has been removed from RuneLite's launcher settings."),
                Err(e) => self.error("Couldn't remove the temporary RuneLite setting", &e),
            }
        }

        let tip = if self.accounts.borrow().is_empty() {
            "Keyring is running. Click its tray icon and choose “Add account…”."
        } else {
            "Keyring is running. Click its tray icon to launch an account."
        };
        self.tray.show(tip, Some(TITLE), Some(nwg::TrayNotificationFlags::USER_ICON | nwg::TrayNotificationFlags::QUIET), Some(&self.icon));
    }

    fn shutdown(&self) {
        if let Some(mut cap) = self.capture.borrow_mut().take() {
            self.cleanup_capture(&mut cap);
        }
        if let Some(h) = self.handler.borrow_mut().take() {
            nwg::unbind_event_handler(&h);
        }
    }

    // ---------------------------------------------------------------- dialogs

    fn owner(&self) -> Option<*mut c_void> {
        self.capture.try_borrow().ok().and_then(|c| c.as_ref().and_then(|c| hwnd_of(c.ui.window.handle)))
    }

    fn with_dialog<T>(&self, f: impl FnOnce(Option<*mut c_void>) -> T) -> T {
        let owner = self.owner();
        self.dialogs_open.set(self.dialogs_open.get() + 1);
        let r = f(owner);
        self.dialogs_open.set(self.dialogs_open.get() - 1);
        r
    }

    fn info(&self, title: &str, text: &str) {
        self.with_dialog(|o| dialogs::info(o, title, text))
    }
    fn warning(&self, title: &str, text: &str) {
        self.with_dialog(|o| dialogs::warning(o, title, text))
    }
    fn error(&self, title: &str, e: &anyhow::Error) {
        self.with_dialog(|o| dialogs::error(o, title, e))
    }
    fn yes_no(&self, title: &str, text: &str, warning: bool) -> bool {
        self.with_dialog(|o| dialogs::yes_no(o, title, text, warning))
    }
    fn yes_no_cancel(&self, title: &str, text: &str) -> Choice {
        self.with_dialog(|o| dialogs::yes_no_cancel(o, title, text))
    }
    fn ok_cancel(&self, title: &str, text: &str) -> bool {
        self.with_dialog(|o| dialogs::ok_cancel(o, title, text))
    }

    fn pick_file(&self, title: &str, filter: &str) -> Option<PathBuf> {
        let mut dialog = nwg::FileDialog::default();
        nwg::FileDialog::builder()
            .title(title)
            .action(nwg::FileDialogAction::Open)
            .filters(filter)
            .build(&mut dialog)
            .ok()?;
        self.dialogs_open.set(self.dialogs_open.get() + 1);
        let ok = dialog.run(None::<&nwg::Window>);
        self.dialogs_open.set(self.dialogs_open.get() - 1);
        if !ok {
            return None;
        }
        dialog.get_selected_item().ok().map(PathBuf::from)
    }

    // ---------------------------------------------------------------- events

    fn on_event(self: &Rc<Self>, evt: nwg::Event, data: &nwg::EventData, handle: nwg::ControlHandle) {
        use nwg::Event as E;
        match evt {
            E::OnContextMenu if handle == self.tray.handle => self.show_menu(),
            E::OnMousePress(nwg::MousePressEvent::MousePressLeftUp) if handle == self.tray.handle => self.show_menu(),
            E::OnMenuItemSelected => {
                let action = self.menu.try_borrow().ok().and_then(|m| {
                    m.as_ref().and_then(|m| m.items.iter().find(|(i, _)| i.handle == handle).map(|(_, a)| a.clone()))
                });
                if let Some(a) = action {
                    self.run_action(a);
                }
            }
            E::OnTimerTick if handle == self.guard_timer.handle => self.guard_tick(),
            E::OnTimerTick if handle == self.poll_timer.handle => self.capture_tick(),
            E::OnTimerTick if handle == self.launch_timer.handle => self.launch_next(),
            E::OnTimerTick if handle == self.update_timer.handle => self.check_updates_if_due(),
            E::OnNotice if handle == self.update_notice.handle => self.finish_update_check(),
            E::OnNotice if handle == self.install_notice.handle => self.finish_install(),
            E::OnButtonClick => self.capture_button(handle),
            E::OnKeyEnter => {
                // Enter in the nickname box = Continue.
                let primary = self.capture.try_borrow().ok().and_then(|c| {
                    c.as_ref().filter(|c| c.phase == Phase::Nickname && c.ui.nick.handle == handle).map(|c| c.ui.primary.handle)
                });
                if let Some(p) = primary {
                    self.capture_button(p);
                }
            }
            E::OnWindowClose => {
                let is_capture = self
                    .capture
                    .try_borrow()
                    .ok()
                    .and_then(|c| c.as_ref().map(|c| c.ui.window.handle == handle))
                    .unwrap_or(false);
                let is_retired = self.retired.try_borrow().map(|r| r.iter().any(|c| c.ui.window.handle == handle)).unwrap_or(false);
                if is_capture || is_retired {
                    if let nwg::EventData::OnWindowClose(d) = data {
                        d.close(false); // we hide and dispose of it ourselves
                    }
                }
                if is_capture && self.dialogs_open.get() == 0 {
                    self.cancel_capture();
                }
            }
            _ => {}
        }
    }

    // ---------------------------------------------------------------- tray menu

    fn show_menu(self: &Rc<Self>) {
        if self.dialogs_open.get() > 0 {
            return;
        }
        let Ok(mut slot) = self.menu.try_borrow_mut() else { return };
        *slot = None;
        match self.build_menu() {
            Ok(m) => *slot = Some(m),
            Err(e) => {
                drop(slot);
                self.error("Couldn't show the menu", &e);
                return;
            }
        }
        drop(slot);
        let (x, y) = nwg::GlobalCursor::position();
        if let Ok(m) = self.menu.try_borrow() {
            if let Some(m) = m.as_ref() {
                m.menu.popup(x, y);
            }
        }
    }

    fn build_menu(&self) -> Result<TrayMenu> {
        let mut m = TrayMenu::default();
        nwg::Menu::builder().popup(true).parent(&self.window).build(&mut m.menu)?;
        let root = m.menu.handle;
        let capturing = self.capture.borrow().is_some();
        let launching_all = !self.launch_queue.borrow().is_empty();
        let accounts = self.accounts.borrow().clone();

        fn item(m: &mut TrayMenu, parent: nwg::ControlHandle, text: &str, action: Action, disabled: bool, check: bool) -> Result<()> {
            let mut it = nwg::MenuItem::default();
            nwg::MenuItem::builder().text(&menu_text(text)).parent(parent).disabled(disabled).check(check).build(&mut it)?;
            m.items.push((it, action));
            Ok(())
        }
        fn sep(m: &mut TrayMenu, parent: nwg::ControlHandle) -> Result<()> {
            let mut s = nwg::MenuSeparator::default();
            nwg::MenuSeparator::builder().parent(parent).build(&mut s)?;
            m.seps.push(s);
            Ok(())
        }
        fn submenu(m: &mut TrayMenu, parent: nwg::ControlHandle, text: &str, disabled: bool) -> Result<nwg::ControlHandle> {
            let mut s = nwg::Menu::default();
            nwg::Menu::builder().text(text).parent(parent).disabled(disabled).build(&mut s)?;
            let h = s.handle;
            m.subs.push(s);
            Ok(h)
        }

        if let Some(update) = self.available_update.borrow().clone() {
            let installing = self.installing.get();
            let label = if installing { format!("Installing Keyring {}…", update.version) } else { format!("Install Keyring {}…", update.version) };
            item(&mut m, root, &label, Action::InstallUpdate, installing, false)?;
            item(&mut m, root, &format!("What's new in {}", update.version), Action::OpenUpdate, false, false)?;
            sep(&mut m, root)?;
        }
        if accounts.is_empty() {
            item(&mut m, root, "No accounts yet: use “Add account…”", Action::Add, true, false)?;
        } else {
            for a in &accounts {
                item(&mut m, root, &a.menu_title(), Action::Launch(a.id.clone()), capturing, false)?;
            }
            sep(&mut m, root)?;
            let label = if launching_all { "Launching…" } else { "Launch all" };
            item(&mut m, root, label, Action::LaunchAll, capturing || launching_all, false)?;
        }
        sep(&mut m, root)?;
        if capturing {
            item(&mut m, root, "Show the add-account window", Action::ShowCapture, false, false)?;
        } else {
            item(&mut m, root, "Add account…", Action::Add, false, false)?;
            let refresh = submenu(&mut m, root, "Re-add / refresh account", accounts.is_empty())?;
            for a in &accounts {
                item(&mut m, refresh, &a.menu_title(), Action::Refresh(a.id.clone()), false, false)?;
            }
            let remove = submenu(&mut m, root, "Remove account", accounts.is_empty())?;
            for a in &accounts {
                item(&mut m, remove, &a.menu_title(), Action::Remove(a.id.clone()), false, false)?;
            }
        }
        sep(&mut m, root)?;
        item(&mut m, root, "Open at login", Action::ToggleLogin, false, system::open_at_login_enabled())?;
        item(&mut m, root, "Check for updates automatically", Action::ToggleUpdateChecks, false, self.config.borrow().checks_for_updates())?;
        let checking = self.update_checking.get();
        item(&mut m, root, if checking { "Checking for updates…" } else { "Check for updates now…" }, Action::CheckUpdatesNow, checking, false)?;
        sep(&mut m, root)?;
        item(&mut m, root, "Quit Keyring", Action::Quit, false, false)?;
        Ok(m)
    }

    fn account(&self, id: &str) -> Option<AccountMetadata> {
        self.accounts.borrow().iter().find(|a| a.id == id).cloned()
    }

    fn run_action(self: &Rc<Self>, action: Action) {
        match action {
            Action::Launch(id) => {
                if let Some(a) = self.account(&id) {
                    if let Err(e) = self.launch_account(&a) {
                        self.error(&format!("Couldn't launch {}", a.nickname), &e);
                    }
                }
            }
            Action::LaunchAll => {
                *self.launch_queue.borrow_mut() = self.accounts.borrow().iter().cloned().collect();
                self.launch_next();
                if !self.launch_queue.borrow().is_empty() {
                    self.launch_timer.start();
                }
            }
            Action::Add => self.start_capture(None),
            Action::ShowCapture => self.focus_capture(),
            Action::Refresh(id) => {
                if let Some(a) = self.account(&id) {
                    self.start_capture(Some(a));
                }
            }
            Action::Remove(id) => {
                if let Some(a) = self.account(&id) {
                    self.remove_account(&a);
                }
            }
            Action::OpenUpdate => self.open_update_page(),
            Action::InstallUpdate => self.install_update(),
            Action::ToggleUpdateChecks => {
                let on = !self.config.borrow().checks_for_updates();
                self.config.borrow_mut().check_for_updates = Some(on);
                self.save_config();
                if !on {
                    *self.available_update.borrow_mut() = None;
                }
            }
            Action::CheckUpdatesNow => self.start_update_check(true),
            Action::ToggleLogin => {
                let on = !system::open_at_login_enabled();
                if let Err(e) = system::set_open_at_login(on) {
                    self.error("Couldn't change “Open at login”", &e);
                }
            }
            Action::Quit => nwg::stop_thread_dispatch(),
        }
    }

    // ---------------------------------------------------------------- update notice

    fn check_updates_if_due(&self) {
        let cfg = self.config.borrow().clone();
        if !cfg.checks_for_updates() || self.update_checking.get() {
            return;
        }
        let due = cfg.last_update_check.map(|t| accounts::now_unix().saturating_sub(t) >= 24 * 60 * 60).unwrap_or(true);
        if due {
            self.start_update_check(false);
        }
    }

    /// Runs the check on a background thread so the tray never freezes; the result comes back
    /// through `update_notice`.
    fn start_update_check(&self, manual: bool) {
        if self.update_checking.replace(true) {
            return;
        }
        let slot = self.update_result.clone();
        let sender = self.update_notice.sender();
        std::thread::spawn(move || {
            let result = update::check(update::Version::current());
            if let Ok(mut s) = slot.lock() {
                *s = Some((manual, result));
            }
            sender.notice();
        });
    }

    fn finish_update_check(&self) {
        self.update_checking.set(false);
        let Some((manual, result)) = self.update_result.lock().ok().and_then(|mut s| s.take()) else { return };
        let current = update::Version::current();
        match result {
            Ok(update::Outcome::UpdateAvailable(release)) => {
                self.config.borrow_mut().last_update_check = Some(accounts::now_unix());
                let version = release.version.to_string();
                *self.available_update.borrow_mut() = Some(release);
                if manual {
                    let msg = format!("Keyring {version} is available. You have {current}.\n\nInstall it now?");
                    if self.yes_no("Update available", &msg, false) {
                        self.install_update();
                    }
                } else if self.config.borrow().notified_update.as_deref() != Some(version.as_str()) {
                    // One tray notification per new version.
                    self.config.borrow_mut().notified_update = Some(version.clone());
                    self.tray.show(
                        &format!("Keyring {version} is available. Open the tray menu to install it."),
                        Some(TITLE),
                        Some(nwg::TrayNotificationFlags::USER_ICON | nwg::TrayNotificationFlags::QUIET),
                        Some(&self.icon),
                    );
                }
                self.save_config();
            }
            Ok(update::Outcome::UpToDate { latest }) => {
                self.config.borrow_mut().last_update_check = Some(accounts::now_unix());
                *self.available_update.borrow_mut() = None;
                self.save_config();
                if manual {
                    self.info("Keyring is up to date", &format!("You have version {current}. The latest release is {latest}."));
                }
            }
            // Automatic checks fail silently (e.g. offline); manual ones say why.
            Err(e) => {
                if manual {
                    self.error("Couldn't check for updates", &e);
                }
            }
        }
    }

    /// Asks, then downloads and verifies the update on a background thread; `finish_install`
    /// swaps the .exe and restarts once every check has passed.
    fn install_update(&self) {
        let Some(release) = self.available_update.borrow().clone() else { return };
        if self.installing.get() {
            return;
        }
        if self.capture.borrow().is_some() {
            self.info("Finish adding the account first", "Keyring can't update while the add-account window is open.");
            return;
        }
        let msg = format!(
            "Keyring will download version {} from GitHub, check that it's signed by Keyring's release key, replace itself and restart. Your saved accounts aren't affected.\n\nYes: install and restart\nNo: view what's new first\nCancel: not now",
            release.version
        );
        match self.yes_no_cancel(&format!("Install Keyring {}?", release.version), &msg) {
            Choice::Yes => {}
            Choice::No => {
                self.open_update_page();
                return;
            }
            Choice::Cancel => return,
        }
        self.installing.set(true);
        let slot = self.install_result.clone();
        let sender = self.install_notice.sender();
        std::thread::spawn(move || {
            let result = update::download(&release, update::Version::current());
            if let Ok(mut s) = slot.lock() {
                *s = Some(result);
            }
            sender.notice();
        });
    }

    fn finish_install(&self) {
        let Some(result) = self.install_result.lock().ok().and_then(|mut s| s.take()) else { return };
        let outcome = result.and_then(|bytes| {
            let exe = std::env::current_exe()?;
            update::swap_exe(&exe, &bytes)?;
            if let Err(e) = system::start_updated(&exe) {
                // Put the previous version back so Keyring keeps working.
                let _ = std::fs::rename(&exe, exe.with_extension("exe.failed"));
                let _ = std::fs::rename(update::previous_exe(&exe), &exe);
                return Err(e);
            }
            Ok(())
        });
        self.installing.set(false);
        match outcome {
            Ok(()) => nwg::stop_thread_dispatch(),
            Err(e) => {
                let msg = format!("{e:#}\n\nKeyring hasn't changed. Open the release page to download the update yourself?");
                if self.yes_no("The update wasn't installed", &msg, true) {
                    self.open_update_page();
                }
            }
        }
    }

    fn open_update_page(&self) {
        let Some(release) = self.available_update.borrow().clone() else { return };
        if let Err(e) = system::open_url(&release.page_url()) {
            self.error("Couldn't open the release page", &e);
        }
    }

    // ---------------------------------------------------------------- launching

    fn launch_account(&self, a: &AccountMetadata) -> Result<()> {
        if !self.paths().runelite_exe().exists() && !self.locate_runelite() {
            return Err(anyhow!("RuneLite.exe wasn't found."));
        }
        let data = store()
            .read(&a.id)?
            .ok_or_else(|| anyhow!("No saved session for {} was found in Credential Manager. Use “Re-add / refresh account”.", a.nickname))?;
        let creds = JagexCredentials::decode(&data);
        let mut data = data;
        zeroize::Zeroize::zeroize(&mut data);
        system::launch_runelite(&self.paths(), &creds?)
    }

    fn launch_next(&self) {
        if self.dialogs_open.get() > 0 {
            return;
        }
        let next = self.launch_queue.borrow_mut().pop_front();
        let Some(a) = next else {
            self.launch_timer.stop();
            return;
        };
        if self.launch_queue.borrow().is_empty() {
            self.launch_timer.stop();
        }
        if let Err(e) = self.launch_account(&a) {
            self.error(&format!("Couldn't launch {}", a.nickname), &e);
            if !self.launch_queue.borrow().is_empty() && !self.yes_no(TITLE, "Continue launching the other accounts?", false) {
                self.launch_queue.borrow_mut().clear();
                self.launch_timer.stop();
            }
        }
    }

    // ---------------------------------------------------------------- accounts

    fn persist(&self, mut list: Vec<AccountMetadata>) {
        match accounts::save_accounts(&self.paths().accounts_file(), &mut list) {
            Ok(()) => *self.accounts.borrow_mut() = list,
            Err(e) => self.error("Couldn't save the account list", &e),
        }
    }

    fn remove_account(&self, a: &AccountMetadata) {
        let msg = format!("Remove {}?\n\nIts saved session will be deleted from Windows Credential Manager. This can't be undone, but you can add the account again at any time.", a.menu_title());
        if !self.yes_no("Remove account", &msg, true) {
            return;
        }
        match store().delete(&a.id) {
            Ok(()) => {
                let list = self.accounts.borrow().iter().filter(|x| x.id != a.id).cloned().collect();
                self.persist(list);
            }
            Err(e) => self.error(&format!("Couldn't remove {}", a.nickname), &e),
        }
    }

    fn stored_character_id(&self, id: &str) -> Option<String> {
        let mut data = store().read(id).ok()??;
        let id = JagexCredentials::decode(&data).ok().and_then(|c| c.character_id().map(str::to_string));
        zeroize::Zeroize::zeroize(&mut data);
        id
    }

    /// Saves a captured session. Ok(None) means the user chose not to save it.
    fn save_captured(&self, creds: &JagexCredentials, nickname: &str, target: Option<AccountMetadata>) -> Result<Option<String>> {
        if let Some(mut target) = target {
            if let Some(old) = self.stored_character_id(&target.id) {
                if Some(old.as_str()) != creds.character_id() {
                    let who = creds.display_name().unwrap_or("a different character");
                    let msg = format!("You're refreshing “{}”, but the session that was captured is for {who}. Replace it anyway?", target.menu_title());
                    if !self.yes_no("This looks like a different account", &msg, true) {
                        return Ok(None);
                    }
                }
            }
            store().save(&target.id, &creds.encode())?;
            if let Some(d) = creds.display_name() {
                target.display_name = Some(d.to_string());
            }
            target.date_refreshed = Some(accounts::now_unix());
            let list = self.accounts.borrow().iter().map(|a| if a.id == target.id { target.clone() } else { a.clone() }).collect();
            self.persist(list);
            return Ok(Some(format!("The session for {} has been refreshed and stored in Windows Credential Manager.", target.menu_title())));
        }

        let count = self.accounts.borrow().len();
        let name = if nickname.trim().is_empty() {
            creds.display_name().map(str::to_string).unwrap_or_else(|| format!("Account {}", count + 1))
        } else {
            nickname.trim().to_string()
        };

        let existing = self.accounts.borrow().clone();
        for a in existing {
            if self.stored_character_id(&a.id).as_deref() == creds.character_id() {
                let msg = format!("This character is already saved as “{}”. Replace that account's session with the new one?", a.menu_title());
                if !self.yes_no("Already saved", &msg, false) {
                    return Ok(None);
                }
                return self.save_captured(creds, &name, Some(a));
            }
        }

        let meta = AccountMetadata::new(name, creds.display_name().map(str::to_string), count);
        store().save(&meta.id, &creds.encode())?;
        let title = meta.menu_title();
        let mut list = self.accounts.borrow().clone();
        list.push(meta);
        self.persist(list);
        Ok(Some(format!("Saved “{title}” to Windows Credential Manager.")))
    }

    // ---------------------------------------------------------------- plain-text file

    /// Moves an existing credentials.properties into Credential Manager. `before_capture` changes the
    /// wording and choices. Returns false if the user cancelled.
    fn handle_existing_file(&self, before_capture: bool) -> bool {
        let paths = self.paths();
        let file = CredentialsFile::new(paths.credentials_file());
        if !file.exists() {
            return true;
        }
        let intro = if before_capture {
            format!("{} already exists. It's a plain-text Jagex session, and it has to be moved out of the way before a new one can be captured.", file.path.display())
        } else {
            format!("A plain-text Jagex session file has appeared:\n{}\n\nWhile it exists, RuneLite may log in with it, and any program running as you could read it.", file.path.display())
        };

        match file.read() {
            ReadResult::Absent => true,
            ReadResult::Incomplete => {
                let ok = self.yes_no("Unreadable credentials file", &format!("{intro}\n\nIt doesn't contain a complete Jagex session, so it can't be backed up. Delete it?"), true);
                if ok {
                    let _ = file.delete();
                }
                ok
            }
            ReadResult::Credentials(creds) => {
                let who = creds.display_name().map(|d| format!(" for {d}")).unwrap_or_default();
                let backup = |app: &App| -> bool {
                    let name = format!("backup-{}", accounts::now_unix());
                    match store().save(&name, &creds.encode()).and_then(|_| file.delete()) {
                        Ok(()) => {
                            app.info("Backed up and removed", &format!("The old session was saved in Windows Credential Manager as “{SERVICE}/{name}” and the plain-text file was deleted."));
                            true
                        }
                        Err(e) => {
                            app.error("Couldn't back up the credentials file", &e);
                            false
                        }
                    }
                };
                if before_capture {
                    let msg = format!("{intro}\n\nIt will be backed up into Windows Credential Manager (not to another file) and then deleted from disk.");
                    if !self.ok_cancel(&format!("Plain-text session found{who}"), &msg) {
                        return false;
                    }
                    return backup(self);
                }
                let msg = format!("{intro}\n\nYes: back it up into Windows Credential Manager and delete the file.\nNo: save it as an account (named after its display name) and delete the file.\nCancel: leave it alone for now.");
                match self.yes_no_cancel(&format!("Plain-text session found{who}"), &msg) {
                    Choice::Yes => backup(self),
                    Choice::No => {
                        match self.save_captured(&creds, "", None) {
                            Ok(Some(summary)) => {
                                let _ = file.delete();
                                self.info("Saved", &format!("{summary}\n\nThe plain-text file has been deleted."));
                            }
                            Ok(None) => {}
                            Err(e) => self.error("Couldn't save the account", &e),
                        }
                        true
                    }
                    Choice::Cancel => false,
                }
            }
        }
    }

    fn guard_tick(self: &Rc<Self>) {
        // Dispose of closed capture windows here, outside their own event handlers.
        let retired: Vec<Capture> = self.retired.borrow_mut().drain(..).collect();
        for mut c in retired {
            if let Some(h) = c.handler.take() {
                nwg::unbind_event_handler(&h);
            }
        }

        if self.dialogs_open.get() > 0 || self.capture.borrow().is_some() {
            return;
        }
        let file = CredentialsFile::new(self.paths().credentials_file());
        if !file.exists() {
            return;
        }
        file.lock_down();
        let modified = file.modified();
        if modified == self.stray_seen.get() {
            return;
        }
        self.stray_seen.set(modified);
        self.handle_existing_file(false);
    }

    // ---------------------------------------------------------------- Jagex Launcher / RuneLite locations

    fn ensure_jagex_not_running(&self) -> bool {
        while system::is_process_running(JAGEX_LAUNCHER_EXE) {
            let msg = "The Jagex Launcher is already open. It has to be started by Keyring so that RuneLite writes the session for capture. If it's signed in to a different account, log out first.\n\nYes: quit it for me.\nNo: I've quit it myself, check again.\nCancel: stop.";
            match self.yes_no_cancel("Quit the Jagex Launcher first", msg) {
                Choice::Yes => {
                    self.dialogs_open.set(self.dialogs_open.get() + 1);
                    system::quit_process(JAGEX_LAUNCHER_EXE);
                    self.dialogs_open.set(self.dialogs_open.get() - 1);
                }
                Choice::No => {}
                Choice::Cancel => return false,
            }
        }
        true
    }

    fn save_config(&self) {
        let paths = self.paths();
        if let Err(e) = accounts::save_config(&paths.config_file(), &self.config.borrow()) {
            self.error("Couldn't save settings", &e);
        }
        self.reload_paths();
    }

    fn ensure_jagex_path(&self) -> bool {
        let path = self.paths().jagex_launcher;
        if path.exists() {
            return true;
        }
        let msg = format!("The Jagex Launcher wasn't found at:\n{}\n\nClick OK to locate JagexLauncher.exe.", path.display());
        if !self.ok_cancel("Jagex Launcher not found", &msg) {
            return false;
        }
        match self.pick_file("Locate JagexLauncher.exe", "JagexLauncher.exe(JagexLauncher.exe)|Programs(*.exe)") {
            Some(p) if p.file_name().map(|n| n.eq_ignore_ascii_case(JAGEX_LAUNCHER_EXE)).unwrap_or(false) => {
                self.config.borrow_mut().jagex_launcher = Some(p);
                self.save_config();
                true
            }
            Some(_) => {
                self.warning("Not the Jagex Launcher", "Please choose JagexLauncher.exe.");
                false
            }
            None => false,
        }
    }

    fn locate_runelite(&self) -> bool {
        let msg = format!("RuneLite wasn't found at:\n{}\n\nClick OK to locate RuneLite.exe.", self.paths().runelite_exe().display());
        if !self.ok_cancel("RuneLite not found", &msg) {
            return false;
        }
        match self.pick_file("Locate RuneLite.exe", "RuneLite.exe(RuneLite.exe)|Programs(*.exe)") {
            Some(p) if p.file_name().map(|n| n.eq_ignore_ascii_case(RUNELITE_EXE)).unwrap_or(false) => {
                self.config.borrow_mut().runelite_dir = p.parent().map(Path::to_path_buf);
                self.save_config();
                true
            }
            _ => false,
        }
    }

    // ---------------------------------------------------------------- capture window

    fn focus_capture(&self) {
        if let Some(c) = self.capture.borrow().as_ref() {
            c.ui.window.set_visible(true);
            c.ui.window.set_focus();
        }
    }

    fn start_capture(self: &Rc<Self>, target: Option<AccountMetadata>) {
        if self.capture.borrow().is_some() {
            self.focus_capture();
            return;
        }
        let title = match &target {
            Some(t) => format!("Refresh {}", t.menu_title()),
            None => "Add account".to_string(),
        };
        let mut ui = CaptureUi::default();
        let built: Result<(), nwg::NwgError> = (|| {
            // Windows 11 dialog style: a white content panel on top, the standard grey
            // footer strip (the window's own background) with right-aligned buttons below.
            //
            //   0 ┌───────────────── white panel (520 × PANEL_H) ─────────────────┐
            //  26 │  Heading                                                       │
            //  70 │  Body text…                                                    │
            //     │  (Nickname step: caption + input directly under the text)      │
            // 270 │  ▬▬▬▬▬ marquee progress (Waiting step only)                    │
            // 292 ├────────────────────────── 1 px divider ─────────────────────────┤
            // 310 │                               [ Secondary ]  [  Primary  ]     │
            // 360 └────────────────────────────────────────────────────────────────┘
            const W: i32 = 520;
            const PANEL_H: i32 = 292;
            const M: i32 = 28; // side margin
            const WHITE: Option<[u8; 3]> = Some([255, 255, 255]);
            nwg::Window::builder()
                .flags(nwg::WindowFlags::WINDOW | nwg::WindowFlags::VISIBLE)
                .size((W, 360))
                .center(true)
                .topmost(true)
                .title(&title)
                .icon(Some(&self.icon))
                .build(&mut ui.window)?;
            nwg::ImageFrame::builder().parent(&ui.window).position((0, 0)).size((W, PANEL_H)).background_color(WHITE).build(&mut ui.panel)?;
            nwg::ImageFrame::builder().parent(&ui.window).position((0, PANEL_H)).size((W, 1)).background_color(Some([223, 223, 223])).build(&mut ui.divider)?;
            nwg::Label::builder()
                .parent(&ui.window)
                .position((M, 26))
                .size((W - 2 * M, 34))
                .font(Some(&self.heading_font))
                .background_color(WHITE)
                .v_align(nwg::VTextAlign::Top)
                .build(&mut ui.heading)?;
            nwg::Label::builder()
                .parent(&ui.window)
                .position((M, 70))
                .size((W - 2 * M, 190))
                .font(Some(&self.body_font))
                .background_color(WHITE)
                .v_align(nwg::VTextAlign::Top)
                .build(&mut ui.body)?;
            nwg::Label::builder()
                .parent(&ui.window)
                .text("Nickname")
                .position((M, 160))
                .size((W - 2 * M, 22))
                .font(Some(&self.caption_font))
                .background_color(WHITE)
                .v_align(nwg::VTextAlign::Top)
                .build(&mut ui.caption)?;
            nwg::TextInput::builder()
                .parent(&ui.window)
                .position((M, 184))
                .size((W - 2 * M, 32))
                .font(Some(&self.body_font))
                .placeholder_text(Some("Optional"))
                .focus(true)
                .build(&mut ui.nick)?;
            nwg::ProgressBar::builder()
                .parent(&ui.window)
                .position((M, 262))
                .size((W - 2 * M, 4))
                .flags(nwg::ProgressBarFlags::VISIBLE | nwg::ProgressBarFlags::MARQUEE)
                .marquee(true)
                .marquee_update(25)
                .build(&mut ui.progress)?;
            nwg::Button::builder().parent(&ui.window).text("Cancel").font(Some(&self.body_font)).position((W - M - 132 - 10 - 176, 310)).size((176, 34)).build(&mut ui.secondary)?;
            nwg::Button::builder().parent(&ui.window).text("Continue").font(Some(&self.body_font)).position((W - M - 132, 310)).size((132, 34)).build(&mut ui.primary)?;
            Ok(())
        })();
        if let Err(e) = built {
            self.error("Couldn't open the add-account window", &anyhow!("{e}"));
            return;
        }

        let weak = Rc::downgrade(self);
        let handler = nwg::full_bind_event_handler(&ui.window.handle, move |evt, data, handle| {
            if let Some(app) = weak.upgrade() {
                app.on_event(evt, &data, handle);
            }
        });

        let refresh = target.is_some();
        let mut cap = Capture {
            ui,
            handler: Some(handler),
            target,
            nickname: String::new(),
            phase: Phase::Nickname,
            log: None,
            used_settings: false,
            asked_fallback: false,
            flag_seen: None,
            slow_hint_shown: false,
            ticks: 0,
            incomplete_ticks: 0,
            finished: false,
        };
        Self::set_phase(
            &mut cap,
            Phase::Nickname,
            "Name this account",
            "Choose a nickname to show in the tray menu, like “Main” or “Ironman”. Leave it blank to use the in-game display name.",
        );
        *self.capture.borrow_mut() = Some(cap);
        if refresh {
            self.begin_capture();
        }
    }

    fn set_phase(cap: &mut Capture, phase: Phase, heading: &str, body: &str) {
        cap.phase = phase;
        cap.ui.heading.set_text(heading);
        cap.ui.body.set_text(&dos(body));
        let naming = phase == Phase::Nickname;
        cap.ui.caption.set_visible(naming);
        cap.ui.nick.set_visible(naming);
        // In the naming step the text is short, so the body stops above the caption.
        cap.ui.body.set_size(464, if naming { 84 } else { 186 });
        cap.ui.progress.set_visible(phase == Phase::Waiting);
        match phase {
            Phase::Nickname => {
                cap.ui.primary.set_text("Continue");
                cap.ui.secondary.set_text("Cancel");
                cap.ui.secondary.set_visible(true);
                set_default_button(&cap.ui.primary, true);
                cap.ui.nick.set_focus();
            }
            Phase::Waiting => {
                // A lone button sits on the right, where the primary one goes.
                cap.ui.primary.set_text("Cancel");
                cap.ui.secondary.set_visible(false);
                set_default_button(&cap.ui.primary, false);
            }
            Phase::Done => {
                cap.ui.primary.set_text("Done");
                cap.ui.secondary.set_text("Quit Jagex Launcher");
                cap.ui.secondary.set_visible(true);
                set_default_button(&cap.ui.primary, true);
                cap.ui.primary.set_focus();
            }
        }
    }

    fn update_capture(&self, phase: Phase, heading: &str, body: &str) {
        if let Some(cap) = self.capture.borrow_mut().as_mut() {
            Self::set_phase(cap, phase, heading, body);
        }
    }

    fn capture_button(self: &Rc<Self>, handle: nwg::ControlHandle) {
        if self.dialogs_open.get() > 0 {
            return;
        }
        let info = self.capture.borrow().as_ref().map(|c| (c.phase, c.ui.primary.handle, c.ui.secondary.handle));
        let Some((phase, primary, secondary)) = info else { return };
        match (phase, handle == primary, handle == secondary) {
            (Phase::Nickname, true, _) => {
                if let Some(c) = self.capture.borrow_mut().as_mut() {
                    c.nickname = c.ui.nick.text().trim().to_string();
                }
                self.begin_capture();
            }
            (Phase::Nickname, _, true) | (Phase::Waiting, true, _) => self.cancel_capture(),
            (Phase::Done, true, _) => self.close_capture(),
            (Phase::Done, _, true) => {
                self.dialogs_open.set(self.dialogs_open.get() + 1);
                system::quit_process(JAGEX_LAUNCHER_EXE);
                self.dialogs_open.set(self.dialogs_open.get() - 1);
            }
            _ => {}
        }
    }

    fn begin_capture(self: &Rc<Self>) {
        if !self.handle_existing_file(true) || !self.ensure_jagex_not_running() || !self.ensure_jagex_path() {
            self.cancel_capture();
            return;
        }
        let paths = self.paths();
        let watcher = ClientLogWatcher::starting_now(paths.client_log());
        if let Err(e) = system::open_jagex_launcher_for_capture(&paths) {
            self.fail_capture(&format!("Couldn't open the Jagex Launcher: {e:#}"));
            return;
        }
        let who = self
            .capture
            .borrow()
            .as_ref()
            .and_then(|c| c.target.as_ref().map(|t| format!("“{}”", t.menu_title())))
            .unwrap_or_else(|| "the account you want to add".to_string());
        if let Some(cap) = self.capture.borrow_mut().as_mut() {
            cap.log = Some(watcher);
            Self::set_phase(cap, Phase::Waiting, "Waiting for RuneLite…", &format!(
                "1.  In the Jagex Launcher, log in as {who}.\n2.  Choose RuneLite as the client for Old School RuneScape.\n3.  Press Play.\n\nAs soon as RuneLite starts, this window saves the session to Windows Credential Manager and deletes the plain-text file. You don't need to do anything else here."
            ));
        }
        self.poll_timer.start();
    }

    fn capture_tick(self: &Rc<Self>) {
        if self.dialogs_open.get() > 0 {
            return;
        }
        let state = self.capture.borrow().as_ref().map(|c| (c.phase, c.finished));
        if state != Some((Phase::Waiting, false)) {
            return;
        }
        let file = CredentialsFile::new(self.paths().credentials_file());
        match file.read() {
            ReadResult::Credentials(creds) => {
                // Remove the plain-text copy first; from here on the session is only in memory and Credential Manager.
                if let Err(e) = file.delete() {
                    self.fail_capture(&format!("A session was captured but the plain-text file couldn't be deleted ({e:#}). Please delete {} yourself.", file.path.display()));
                    return;
                }
                self.complete_capture(creds);
                return;
            }
            ReadResult::Incomplete => {
                let too_long = {
                    let mut c = self.capture.borrow_mut();
                    let c = c.as_mut().unwrap();
                    c.incomplete_ticks += 1;
                    c.incomplete_ticks > 40 // about 10 s
                };
                if too_long {
                    let _ = file.delete();
                    self.fail_capture("RuneLite wrote a credentials file, but it didn't contain a Jagex session (JX_SESSION_ID and JX_CHARACTER_ID), so it was deleted. Make sure you pressed Play from the Jagex Launcher with RuneLite selected.");
                }
                return;
            }
            ReadResult::Absent => {}
        }

        // Every 2 s, see how the most recent RuneLite client was started.
        enum Next {
            Nothing,
            SlowHint,
            OfferFallback,
        }
        let next = {
            let mut c = self.capture.borrow_mut();
            let c = c.as_mut().unwrap();
            c.incomplete_ticks = 0;
            c.ticks += 1;
            if !c.ticks.is_multiple_of(8) {
                Next::Nothing
            } else {
                match c.log.as_ref().and_then(|l| l.latest_startup_args()) {
                    None => Next::Nothing,
                    Some(args) if args.contains(WRITE_CREDENTIALS_FLAG) => {
                        let seen = *c.flag_seen.get_or_insert_with(Instant::now);
                        if seen.elapsed() > Duration::from_secs(45) && !c.slow_hint_shown {
                            c.slow_hint_shown = true;
                            Next::SlowHint
                        } else {
                            Next::Nothing
                        }
                    }
                    Some(_) if !c.asked_fallback => {
                        c.asked_fallback = true;
                        Next::OfferFallback
                    }
                    Some(_) => Next::Nothing,
                }
            }
        };
        match next {
            Next::Nothing => {}
            Next::SlowHint => self.update_capture(
                Phase::Waiting,
                "Still waiting…",
                "RuneLite started, but it hasn't written a session yet. That happens when RuneLite is opened directly instead of with Play in the Jagex Launcher.\n\nClose that RuneLite window and press Play in the Jagex Launcher. This window is still watching.",
            ),
            Next::OfferFallback => self.offer_settings_fallback(),
        }
    }

    /// RuneLite started without our flag, so the Jagex Launcher didn't pass its environment on.
    fn offer_settings_fallback(self: &Rc<Self>) {
        let paths = self.paths();
        let msg = format!(
            "RuneLite started without --insecure-write-credentials, so the Jagex Launcher didn't pass the setting on to RuneLite.\n\nCan Keyring add --insecure-write-credentials to RuneLite's launcher settings ({}) for this capture? The file is backed up first, and the setting is removed again as soon as the session has been captured or you cancel.\n\nTip: this also happens if RuneLite is set to \"Run as administrator\" and the Jagex Launcher isn't.",
            paths.runelite_settings().display()
        );
        if !self.yes_no("RuneLite didn't get the capture setting", &msg, false) {
            self.cancel_capture();
            return;
        }
        match RuneLiteSettings::new(&paths).enable_write_credentials() {
            Ok(backup) => {
                let note = backup.map(|b| format!("\nA backup of the old settings is at {}.", b.display())).unwrap_or_default();
                if let Some(c) = self.capture.borrow_mut().as_mut() {
                    c.used_settings = true;
                    c.flag_seen = None;
                    c.log = Some(ClientLogWatcher::starting_now(paths.client_log()));
                    Self::set_phase(c, Phase::Waiting, "Press Play again", &format!("The capture setting has been added to RuneLite temporarily.{note}\n\nClose the RuneLite window that just opened, then press Play in the Jagex Launcher again. This window is still watching."));
                }
            }
            Err(e) => self.fail_capture(&format!("Couldn't change RuneLite's settings: {e:#}")),
        }
    }

    fn complete_capture(self: &Rc<Self>, creds: JagexCredentials) {
        let (nickname, target) = {
            let mut c = self.capture.borrow_mut();
            let Some(c) = c.as_mut() else { return };
            self.cleanup_capture(c);
            (c.nickname.clone(), c.target.clone())
        };
        match self.save_captured(&creds, &nickname, target) {
            Ok(Some(summary)) => self.update_capture(
                Phase::Done,
                "Account saved",
                &format!(
                    "{summary} The plain-text file has been deleted.\n\nBefore adding another account:\n•  Log out of the Jagex Launcher, then quit it with the button below.\n•  Don't press Play in it again first. It's still in capture mode.\n\nYou can keep playing in the RuneLite window that's open now."
                ),
            ),
            Ok(None) => self.update_capture(Phase::Done, "Not saved", "The captured session was discarded. Nothing was written to disk."),
            Err(e) => self.update_capture(
                Phase::Done,
                "Not saved",
                &format!("The session was captured but couldn't be saved to Windows Credential Manager:\n{e:#}\n\nNothing was written to disk. Please try again."),
            ),
        }
    }

    fn fail_capture(&self, message: &str) {
        if let Some(c) = self.capture.borrow_mut().as_mut() {
            self.cleanup_capture(c);
        }
        self.update_capture(Phase::Done, "Not saved", message);
    }

    /// Always runs on finish/cancel/quit: stop polling and undo any settings change.
    fn cleanup_capture(&self, cap: &mut Capture) {
        if cap.finished {
            return;
        }
        cap.finished = true;
        self.poll_timer.stop();
        let paths = self.paths();
        let settings = RuneLiteSettings::new(&paths);
        if cap.used_settings || settings.has_pending_edit() {
            if let Err(e) = settings.remove_write_credentials() {
                // `cap` may be borrowed by the caller, so use an owner-less dialog and keep timers quiet.
                self.dialogs_open.set(self.dialogs_open.get() + 1);
                dialogs::error(None, "Couldn't remove --insecure-write-credentials from RuneLite's settings. Remove it with RuneLite (Configure).", &e);
                self.dialogs_open.set(self.dialogs_open.get() - 1);
            }
        }
        let file = CredentialsFile::new(paths.credentials_file());
        if file.exists() {
            file.lock_down();
        }
    }

    fn cancel_capture(self: &Rc<Self>) {
        if let Some(c) = self.capture.borrow_mut().as_mut() {
            self.cleanup_capture(c);
        }
        self.close_capture();
    }

    /// Hide the window now; it's destroyed on the next guard tick, outside its own event handler.
    fn close_capture(&self) {
        let cap = self.capture.borrow_mut().take();
        if let Some(mut cap) = cap {
            self.cleanup_capture(&mut cap);
            cap.ui.window.set_visible(false);
            self.retired.borrow_mut().push(cap);
        }
        // Any file left behind is picked up by the guard within a few seconds.
        self.stray_seen.set(None);
    }
}
