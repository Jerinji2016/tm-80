//! Asks Windows whether the focused field is a password field.

use std::sync::mpsc::{Sender, channel};
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
};
use windows::Win32::UI::Accessibility::{CUIAutomation8, IUIAutomation, IUIAutomation2};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows::core::Interface;

/// Gives the app being used time to act on the key or click that may have
/// moved the focus.
const SETTLE: Duration = Duration::from_millis(60);
/// How long an app that has stopped responding can hold up counting.
const TIMEOUT_MS: u32 = 500;

/// Numbered questions go in; each answer is posted to `window` as `message`,
/// with the question's number and 0 (ordinary), 1 (password) or 2 (unknown).
pub fn start(window: HWND, message: u32) -> Sender<usize> {
    let (sender, questions) = channel::<usize>();
    let window = window.0 as isize;
    thread::spawn(move || {
        let _ = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        let mut automation = None;
        while let Ok(mut question) = questions.recv() {
            thread::sleep(SETTLE);
            while let Ok(newer) = questions.try_recv() {
                question = newer;
            }
            // Tried again on the next question if Windows is not ready yet.
            automation = automation.or_else(connect);
            let answer = match automation.as_ref().and_then(is_password) {
                Some(false) => 0,
                Some(true) => 1,
                None => 2,
            };
            let window = HWND(window as *mut _);
            let _ = unsafe { PostMessageW(Some(window), message, WPARAM(question), LPARAM(answer)) };
        }
    });
    sender
}

fn connect() -> Option<IUIAutomation> {
    unsafe {
        let automation: IUIAutomation2 =
            CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
        let _ = automation.SetConnectionTimeout(TIMEOUT_MS);
        let _ = automation.SetTransactionTimeout(TIMEOUT_MS);
        automation.cast().ok()
    }
}

fn is_password(automation: &IUIAutomation) -> Option<bool> {
    unsafe { automation.GetFocusedElement().ok()?.CurrentIsPassword().ok().map(|b| b.as_bool()) }
}
