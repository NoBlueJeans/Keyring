//! Windows-only parts: Credential Manager, processes/registry, and the tray GUI.

pub mod credman;
pub mod dialogs;
pub mod gui;
pub mod system;

pub fn run() {
    gui::run();
}
