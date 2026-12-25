// Without this, Windows opens a console window beside the display.
#![windows_subsystem = "windows"]

mod app;
#[cfg(any(windows, test))]
mod focus;
#[cfg(target_os = "macos")]
mod mac;
mod settings;
#[cfg(windows)]
mod win;

fn main() {
    #[cfg(target_os = "macos")]
    mac::run();
    #[cfg(windows)]
    win::run();
}
