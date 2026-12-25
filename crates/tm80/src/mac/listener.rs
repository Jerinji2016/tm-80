//! Listens to key presses and clicks in every app, without changing them.

use std::ffi::c_void;
use std::ptr::NonNull;

use objc2_core_foundation::{CFMachPort, CFRetained, CFRunLoop, kCFRunLoopCommonModes};
use objc2_core_graphics::{
    CGEvent, CGEventField, CGEventFlags, CGEventTapLocation, CGEventTapOptions,
    CGEventTapPlacement, CGEventTapProxy, CGEventType,
};
use tm80_core::keys::RawKey;

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn IsSecureEventInputEnabled() -> u8;
}

pub enum Heard {
    Key(RawKey),
    /// A mouse click, with the number of the window under the pointer.
    Click(isize),
}

/// Whether macOS is hiding key presses, as it does for password fields.
pub fn is_secure_input_on() -> bool {
    unsafe { IsSecureEventInputEnabled() != 0 }
}

pub struct Listener {
    tap: CFRetained<CFMachPort>,
}

impl Listener {
    /// `on_event` runs on the main thread. Returns `None` if macOS refuses.
    pub fn start(on_event: fn(Heard)) -> Option<Self> {
        let events = [CGEventType::KeyDown, CGEventType::LeftMouseDown, CGEventType::RightMouseDown];
        let mask = events.iter().fold(0, |mask, e| mask | 1u64 << e.0);
        let tap = unsafe {
            CGEvent::tap_create(
                CGEventTapLocation::SessionEventTap,
                CGEventTapPlacement::TailAppendEventTap,
                CGEventTapOptions::ListenOnly,
                mask,
                Some(callback),
                on_event as *mut c_void,
            )
        }?;
        let source = CFMachPort::new_run_loop_source(None, Some(&tap), 0)?;
        CFRunLoop::main()?.add_source(Some(&source), unsafe { kCFRunLoopCommonModes });
        Some(Self { tap })
    }

    /// macOS switches a tap off if the computer is slow to respond, so this
    /// must be called regularly.
    pub fn keep_alive(&self) {
        if !CGEvent::tap_is_enabled(&self.tap) {
            CGEvent::tap_enable(&self.tap, true);
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.tap.invalidate();
    }
}

unsafe extern "C-unwind" fn callback(
    _proxy: CGEventTapProxy,
    kind: CGEventType,
    event: NonNull<CGEvent>,
    on_event: *mut c_void,
) -> *mut CGEvent {
    // SAFETY: `start` passed this function pointer in.
    let on_event: fn(Heard) = unsafe { std::mem::transmute(on_event) };
    // The "tap disabled" notices also arrive here; `keep_alive` handles those.
    match kind {
        CGEventType::KeyDown => on_event(Heard::Key(read_key(unsafe { event.as_ref() }))),
        CGEventType::LeftMouseDown | CGEventType::RightMouseDown => {
            let window = CGEvent::integer_value_field(
                Some(unsafe { event.as_ref() }),
                CGEventField::MouseEventWindowUnderMousePointer,
            );
            on_event(Heard::Click(window as isize));
        }
        _ => {}
    }
    event.as_ptr()
}

fn read_key(event: &CGEvent) -> RawKey {
    let mut buffer = [0u16; 8];
    let mut length = 0;
    unsafe {
        CGEvent::keyboard_get_unicode_string(
            Some(event),
            buffer.len() as _,
            &mut length,
            buffer.as_mut_ptr(),
        );
    }
    let flags = CGEvent::flags(Some(event));
    let field = |f| CGEvent::integer_value_field(Some(event), f);
    RawKey {
        code: field(CGEventField::KeyboardEventKeycode) as u32,
        text: String::from_utf16_lossy(&buffer[..(length as usize).min(buffer.len())]),
        command: flags.contains(CGEventFlags::MaskCommand),
        control: flags.contains(CGEventFlags::MaskControl),
        option: flags.contains(CGEventFlags::MaskAlternate),
        repeat: field(CGEventField::KeyboardEventAutorepeat) != 0,
        dead: false,
    }
}
