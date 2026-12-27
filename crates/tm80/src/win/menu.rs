//! The menu shown by right-clicking the display and from the notification area.

use tm80_core::render::{CaseStyle, ScreenColor};
use windows::Win32::Foundation::{HWND, POINT};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, GetForegroundWindow, HMENU,
    MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, MF_UNCHECKED, SetForegroundWindow,
    TPM_NONOTIFY, TPM_RETURNCMD, TrackPopupMenu,
};
use windows::core::{HSTRING, PCWSTR};

use crate::settings::Size;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Pause,
    Reset,
    Ignore,
    Color(ScreenColor),
    Case(CaseStyle),
    Size(Size),
    Compact,
    Quit,
}

const CHOICES: [Choice; 14] = [
    Choice::Pause,
    Choice::Reset,
    Choice::Ignore,
    Choice::Color(ScreenColor::Amber),
    Choice::Color(ScreenColor::Green),
    Choice::Color(ScreenColor::Ice),
    Choice::Case(CaseStyle::Cream),
    Choice::Case(CaseStyle::Dark),
    Choice::Case(CaseStyle::ScreenOnly),
    Choice::Size(Size::Small),
    Choice::Size(Size::Medium),
    Choice::Size(Size::Large),
    Choice::Compact,
    Choice::Quit,
];

/// What the menu needs to know.
pub struct State {
    pub paused: bool,
    pub color: ScreenColor,
    pub case: CaseStyle,
    pub size: Size,
    pub compact: bool,
    /// Name of the app in front, and whether it is ignored.
    pub front_app: Option<(String, bool)>,
    /// The window to give the keyboard back to.
    pub front_window: HWND,
}

/// Waits for the person to choose. Windows only closes a menu properly if it
/// belongs to the active window, so focus is handed back afterwards.
pub fn ask(window: HWND, state: &State) -> Option<Choice> {
    unsafe {
        let menu = CreatePopupMenu().ok()?;
        add(menu, if state.paused { "Resume" } else { "Pause" }, Choice::Pause, false);
        add(menu, "Reset scores", Choice::Reset, false);
        if let Some((name, ignored)) = &state.front_app {
            // A single "&" would underline the next letter.
            add(menu, &format!("Ignore {}", name.replace('&', "&&")), Choice::Ignore, *ignored);
        }
        separate(menu);
        add(menu, "Compact", Choice::Compact, state.compact);
        if !state.compact {
            let sizes = CreatePopupMenu().ok()?;
            for (name, size) in ["Small", "Medium", "Large"].into_iter().zip(Size::ALL) {
                add(sizes, name, Choice::Size(size), size == state.size);
            }
            let _ = AppendMenuW(menu, MF_POPUP, sizes.0 as usize, &HSTRING::from("Size"));
        }
        let colors = CreatePopupMenu().ok()?;
        for (name, color) in ["Amber", "Green", "Ice"].into_iter().zip(ScreenColor::ALL) {
            add(colors, name, Choice::Color(color), color == state.color);
        }
        let _ = AppendMenuW(menu, MF_POPUP, colors.0 as usize, &HSTRING::from("Screen color"));
        let cases = CreatePopupMenu().ok()?;
        for (name, case) in ["Cream", "Dark", "Screen only"].into_iter().zip(CaseStyle::ALL) {
            add(cases, name, Choice::Case(case), case == state.case);
        }
        let _ = AppendMenuW(menu, MF_POPUP, cases.0 as usize, &HSTRING::from("Case"));
        separate(menu);
        add(menu, "Quit TM-80", Choice::Quit, false);

        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        let _ = SetForegroundWindow(window);
        let picked = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY, at.x, at.y, None, window, None);
        // Clicking another app also closes the menu, and that app should keep focus.
        if GetForegroundWindow() == window {
            let _ = SetForegroundWindow(state.front_window);
        }
        let _ = DestroyMenu(menu);
        CHOICES.get((picked.0 as usize).checked_sub(1)?).copied()
    }
}

unsafe fn add(menu: HMENU, title: &str, choice: Choice, checked: bool) {
    let id = CHOICES.iter().position(|c| *c == choice).map_or(0, |i| i + 1);
    let check = if checked { MF_CHECKED } else { MF_UNCHECKED };
    let _ = unsafe { AppendMenuW(menu, MF_STRING | check, id, &HSTRING::from(title)) };
}

unsafe fn separate(menu: HMENU) {
    let _ = unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()) };
}
