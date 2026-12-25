//! Listens to key presses and clicks in every app, without changing them.
//!
//! The hooks have a thread to themselves and only copy each event, because
//! Windows makes every app wait until they return.

use std::cell::RefCell;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::thread;

use tm80_core::keys::RawKey;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, GetKeyState, GetKeyboardLayout, ToUnicodeEx, VIRTUAL_KEY, VK_CAPITAL,
    VK_CONTROL, VK_LWIN, VK_MENU, VK_PACKET, VK_RWIN, VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowThreadProcessId, HC_ACTION, HHOOK,
    KBDLLHOOKSTRUCT, MSG, MSLLHOOKSTRUCT, PostMessageW, SetTimer, SetWindowsHookExW,
    UnhookWindowsHookEx, WH_KEYBOARD_LL, WH_MOUSE_LL, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN,
    WM_RBUTTONDOWN, WM_SYSKEYDOWN, WM_SYSKEYUP, WM_TIMER,
};

/// Windows drops hooks without notice, for example if the computer was too
/// busy, so they are put back this often.
const REINSTALL_MS: u32 = 30_000;

pub struct KeyPress {
    code: u32,
    scan: u32,
    shift: bool,
    control: bool,
    alt: bool,
    windows: bool,
    caps: bool,
    repeat: bool,
}

pub enum Heard {
    Key(KeyPress),
    Click(POINT),
}

struct Hooks {
    sender: Sender<Heard>,
    window: isize,
    message: u32,
    down: [bool; 256],
}

thread_local! {
    static HOOKS: RefCell<Option<Hooks>> = const { RefCell::new(None) };
}

/// Posts `message` to `window` whenever there is something to receive.
pub fn start(window: HWND, message: u32) -> Receiver<Heard> {
    let (sender, receiver) = channel();
    let window = window.0 as isize;
    thread::spawn(move || {
        HOOKS.set(Some(Hooks { sender, window, message, down: [false; 256] }));
        unsafe {
            let mut installed = install();
            SetTimer(None, 0, REINSTALL_MS, None);
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                if msg.message == WM_TIMER {
                    let old = std::mem::replace(&mut installed, install());
                    remove(old);
                }
            }
            remove(installed);
        }
    });
    receiver
}

unsafe fn install() -> [Option<HHOOK>; 2] {
    unsafe {
        let module = GetModuleHandleW(None).ok().map(Into::into);
        [
            SetWindowsHookExW(WH_KEYBOARD_LL, Some(on_key), module, 0).ok(),
            SetWindowsHookExW(WH_MOUSE_LL, Some(on_mouse), module, 0).ok(),
        ]
    }
}

unsafe fn remove(hooks: [Option<HHOOK>; 2]) {
    for hook in hooks.into_iter().flatten() {
        let _ = unsafe { UnhookWindowsHookEx(hook) };
    }
}

fn report(heard: impl FnOnce(&mut Hooks) -> Option<Heard>) {
    HOOKS.with(|hooks| {
        let Ok(mut hooks) = hooks.try_borrow_mut() else { return };
        let Some(hooks) = hooks.as_mut() else { return };
        if let Some(heard) = heard(hooks)
            && hooks.sender.send(heard).is_ok()
        {
            let window = HWND(hooks.window as *mut _);
            let _ = unsafe { PostMessageW(Some(window), hooks.message, WPARAM(0), LPARAM(0)) };
        }
    });
}

unsafe extern "system" fn on_key(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let key = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        let index = (key.vkCode & 0xff) as usize;
        match wparam.0 as u32 {
            WM_KEYDOWN | WM_SYSKEYDOWN => report(|hooks| {
                let repeat = std::mem::replace(&mut hooks.down[index], true);
                Some(Heard::Key(KeyPress {
                    code: key.vkCode,
                    scan: key.scanCode,
                    shift: is_down(VK_SHIFT),
                    control: is_down(VK_CONTROL),
                    alt: is_down(VK_MENU),
                    windows: is_down(VK_LWIN) || is_down(VK_RWIN),
                    caps: unsafe { GetKeyState(VK_CAPITAL.0 as i32) } & 1 != 0,
                    // Automatic typing sends every character as the same key.
                    repeat: repeat && key.vkCode != VK_PACKET.0 as u32,
                }))
            }),
            WM_KEYUP | WM_SYSKEYUP => report(|hooks| {
                hooks.down[index] = false;
                None
            }),
            _ => {}
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

unsafe extern "system" fn on_mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 && matches!(wparam.0 as u32, WM_LBUTTONDOWN | WM_RBUTTONDOWN) {
        let mouse = unsafe { &*(lparam.0 as *const MSLLHOOKSTRUCT) };
        report(|_| Some(Heard::Click(mouse.pt)));
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn is_down(key: VIRTUAL_KEY) -> bool {
    unsafe { GetAsyncKeyState(key.0 as i32) < 0 }
}

impl KeyPress {
    /// Works out what the key types in the app being used.
    pub fn read(&self) -> RawKey {
        let (text, dead) = self.text();
        RawKey {
            code: self.code,
            text,
            dead,
            command: self.windows,
            control: self.control,
            option: self.alt,
            repeat: self.repeat,
        }
    }

    /// The second value is true for an accent that waits for the next key.
    fn text(&self) -> (String, bool) {
        if self.code == VK_PACKET.0 as u32 {
            return (char::from_u32(self.scan).map(String::from).unwrap_or_default(), false);
        }
        let mut state = [0u8; 256];
        for (key, down) in [(VK_SHIFT, self.shift), (VK_CONTROL, self.control), (VK_MENU, self.alt)] {
            state[key.0 as usize] = if down { 0x80 } else { 0 };
        }
        state[VK_CAPITAL.0 as usize] = self.caps as u8;
        let mut buffer = [0u16; 8];
        // Stops a half-typed accent from being lost in the app being used.
        const LEAVE_STATE_ALONE: u32 = 1 << 2;
        let length = unsafe {
            let thread = GetWindowThreadProcessId(GetForegroundWindow(), None);
            let layout = GetKeyboardLayout(thread);
            ToUnicodeEx(self.code, self.scan, &state, &mut buffer, LEAVE_STATE_ALONE, Some(layout))
        };
        // A negative length marks a waiting accent, and one character is given.
        let dead = length < 0;
        let length = if dead { 1 } else { length.clamp(0, 8) as usize };
        (String::from_utf16_lossy(&buffer[..length]), dead)
    }
}
