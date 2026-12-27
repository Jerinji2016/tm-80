//! The floating window. It never takes the keyboard from the app in use.

use std::ffi::c_void;
use std::ptr::null_mut;

use tm80_core::render::Frame;
use windows::Win32::Foundation::{COLORREF, HWND, LPARAM, POINT, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    EnumDisplayMonitors, HBITMAP, HDC, HMONITOR, SelectObject,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HWND_TOPMOST, SPI_GETWORKAREA, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE,
    SWP_NOSIZE, SWP_NOZORDER, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetWindowPos, ShowWindow,
    SystemParametersInfoW, ULW_ALPHA, UpdateLayeredWindow,
};
use windows::core::BOOL;

use crate::settings::{Rect, fit_on_screen};

/// A picture Windows can read, reused until the image changes size.
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    bits: *mut c_void,
    size: (usize, usize),
}

impl Canvas {
    fn new(width: usize, height: usize) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                // Negative means the first row is the top one.
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0 as _,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            let dc = CreateCompatibleDC(None);
            let mut bits = null_mut();
            let bitmap = CreateDIBSection(Some(dc), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
            SelectObject(dc, bitmap.into());
            Some(Self { dc, bitmap, bits, size: (width, height) })
        }
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            let _ = DeleteDC(self.dc);
            let _ = DeleteObject(self.bitmap.into());
        }
    }
}

pub struct Window {
    pub handle: HWND,
    canvas: Option<Canvas>,
}

impl Window {
    pub fn new(handle: HWND) -> Self {
        Self { handle, canvas: None }
    }

    pub fn scale(&self) -> f32 {
        (unsafe { GetDpiForWindow(self.handle) }).max(96) as f32 / 96.0
    }

    pub fn show(&mut self, frame: &Frame) {
        let size = (frame.width, frame.height);
        if self.canvas.as_ref().is_none_or(|c| c.size != size) {
            self.canvas = Canvas::new(frame.width, frame.height);
        }
        let Some(canvas) = &self.canvas else { return };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        assert_eq!(frame.pixels.len(), frame.width * frame.height * 4);
        unsafe {
            // SAFETY: the canvas is as big as the frame, checked above.
            std::ptr::copy_nonoverlapping(frame.pixels.as_ptr(), canvas.bits.cast(), frame.pixels.len());
            let _ = UpdateLayeredWindow(
                self.handle,
                None,
                None,
                Some(&SIZE { cx: frame.width as i32, cy: frame.height as i32 }),
                Some(canvas.dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
        }
    }

    /// Moves to `origin`, or near the bottom right of the main screen, and
    /// makes sure the whole window can be seen.
    pub fn place(&self, origin: Option<(f64, f64)>) {
        let current = self.rect();
        let (x, y) = origin.unwrap_or_else(|| {
            let mut area = RECT::default();
            let _ = unsafe {
                SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some((&raw mut area).cast()),
                    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
                )
            };
            let margin = 24.0 * self.scale() as f64;
            (area.right as f64 - current.width - margin, area.bottom as f64 - current.height - margin)
        });
        let (x, y) = fit_on_screen(Rect { x, y, ..current }, &screens());
        self.move_to(x as i32, y as i32);
    }

    /// Moves without checking that the window can be seen, for use mid-drag.
    pub fn move_to(&self, x: i32, y: i32) {
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.handle, None, x, y, 0, 0, flags) };
    }

    pub fn appear(&self) {
        let _ = unsafe { ShowWindow(self.handle, SW_SHOWNOACTIVATE) };
        self.raise();
    }

    /// Goes back above other windows that also ask to be on top.
    pub fn raise(&self) {
        let flags = SWP_NOSIZE | SWP_NOMOVE | SWP_NOACTIVATE;
        let _ = unsafe { SetWindowPos(self.handle, Some(HWND_TOPMOST), 0, 0, 0, 0, flags) };
    }

    pub fn origin(&self) -> (f64, f64) {
        let r = self.rect();
        (r.x, r.y)
    }

    pub fn contains(&self, p: POINT) -> bool {
        let r = self.rect();
        let (x, y) = (p.x as f64, p.y as f64);
        (r.x..r.x + r.width).contains(&x) && (r.y..r.y + r.height).contains(&y)
    }

    pub fn rect(&self) -> Rect {
        let mut r = RECT::default();
        let _ = unsafe { GetWindowRect(self.handle, &mut r) };
        to_rect(r)
    }
}

fn to_rect(r: RECT) -> Rect {
    Rect {
        x: r.left as f64,
        y: r.top as f64,
        width: (r.right - r.left) as f64,
        height: (r.bottom - r.top) as f64,
    }
}

pub fn screens() -> Vec<Rect> {
    unsafe extern "system" fn add(_: HMONITOR, _: HDC, area: *mut RECT, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the vector below, which outlives the call.
        unsafe { (*(list.0 as *mut Vec<Rect>)).push(to_rect(*area)) };
        true.into()
    }
    let mut list: Vec<Rect> = Vec::new();
    let _ = unsafe { EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize)) };
    list
}
