//! The floating window. It never takes the keyboard from the app in use.

use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{AnyThread, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSBackingStoreType, NSColor, NSEvent, NSImage, NSPanel, NSScreen, NSStatusWindowLevel, NSView,
    NSWindowCollectionBehavior, NSWindowStyleMask,
};
use objc2_core_foundation::{CFData, CFRetained, CGFloat};
use objc2_core_graphics::{
    CGBitmapInfo, CGColorRenderingIntent, CGColorSpace, CGDataProvider, CGImage, CGImageAlphaInfo,
    CGImageByteOrderInfo,
};
use objc2_foundation::{NSPoint, NSRect, NSSize};
use tm80_core::render::Frame;

use crate::settings::{Rect, fit_on_screen};

define_class!(
    #[unsafe(super(NSPanel))]
    #[thread_kind = MainThreadOnly]
    #[name = "TM80Panel"]
    pub struct Panel;

    impl Panel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool {
            false
        }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool {
            false
        }
    }
);

pub struct Handlers {
    pub menu: fn(&NSEvent, &NSView),
    pub double_click: fn(),
}

define_class!(
    #[unsafe(super(NSView))]
    #[thread_kind = MainThreadOnly]
    #[name = "TM80View"]
    #[ivars = Handlers]
    pub struct View;

    impl View {
        #[unsafe(method(acceptsFirstMouse:))]
        fn accepts_first_mouse(&self, _event: Option<&NSEvent>) -> bool {
            true
        }

        #[unsafe(method(mouseDown:))]
        fn mouse_down(&self, event: &NSEvent) {
            if event.clickCount() == 2 {
                (self.ivars().double_click)();
            } else if let Some(window) = self.window() {
                window.performWindowDragWithEvent(event);
            }
        }

        #[unsafe(method(rightMouseDown:))]
        fn right_mouse_down(&self, event: &NSEvent) {
            (self.ivars().menu)(event, self);
        }
    }
);

impl View {
    fn new(mtm: MainThreadMarker, handlers: Handlers) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(handlers);
        unsafe { msg_send![super(this), initWithFrame: NSRect::ZERO] }
    }
}

pub struct Window {
    pub panel: Retained<Panel>,
    view: Retained<View>,
}

impl Window {
    pub fn new(mtm: MainThreadMarker, handlers: Handlers) -> Self {
        let panel: Retained<Panel> = unsafe {
            msg_send![
                Panel::alloc(mtm),
                initWithContentRect: NSRect::ZERO,
                styleMask: NSWindowStyleMask::Borderless | NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false,
            ]
        };
        unsafe { panel.setReleasedWhenClosed(false) };
        panel.setLevel(NSStatusWindowLevel);
        panel.setCollectionBehavior(
            NSWindowCollectionBehavior::CanJoinAllSpaces
                | NSWindowCollectionBehavior::FullScreenAuxiliary
                | NSWindowCollectionBehavior::Stationary
                | NSWindowCollectionBehavior::IgnoresCycle,
        );
        panel.setHidesOnDeactivate(false);
        panel.setOpaque(false);
        panel.setBackgroundColor(Some(&NSColor::clearColor()));
        panel.setHasShadow(false);
        let view = View::new(mtm, handlers);
        view.setWantsLayer(true);
        panel.setContentView(Some(&view));
        Self { panel, view }
    }

    pub fn scale(&self) -> f64 {
        self.panel.backingScaleFactor()
    }

    /// Puts the image on screen, resizing the window from its top-left corner
    /// if the image has changed size.
    pub fn show(&self, frame: &Frame) {
        let scale = self.scale();
        let size = NSSize::new(frame.width as f64 / scale, frame.height as f64 / scale);
        let old = self.panel.frame();
        if old.size != size {
            let origin = NSPoint::new(old.origin.x, old.origin.y + old.size.height - size.height);
            self.panel.setFrame_display(NSRect::new(origin, size), false);
        }
        if let (Some(layer), Some(image)) = (self.view.layer(), self.make_image(frame)) {
            layer.setContentsScale(scale);
            let image: &AnyObject = image.as_ref();
            unsafe { layer.setContents(Some(image)) };
        }
    }

    /// Moves to `origin`, or near the bottom right of the main screen, and
    /// makes sure the whole window can be seen.
    pub fn place(&self, mtm: MainThreadMarker, origin: Option<(f64, f64)>) {
        let size = self.rect();
        let (x, y) = origin.unwrap_or_else(|| {
            let area = NSScreen::mainScreen(mtm).map_or(NSRect::ZERO, |s| s.visibleFrame());
            (area.origin.x + area.size.width - size.width - 24.0, area.origin.y + 24.0)
        });
        let (x, y) = fit_on_screen(Rect { x, y, ..size }, &screens(mtm));
        self.panel.setFrameOrigin(NSPoint::new(x, y));
    }

    pub fn origin(&self) -> (f64, f64) {
        let origin = self.panel.frame().origin;
        (origin.x, origin.y)
    }

    pub fn rect(&self) -> Rect {
        rect(self.panel.frame())
    }

    fn make_image(&self, frame: &Frame) -> Option<CFRetained<CGImage>> {
        // Using the screen's own colors saves macOS converting every frame.
        let screen_space = self.panel.colorSpace().and_then(|s| s.CGColorSpace());
        let space = screen_space.map(CFRetained::from).or_else(CGColorSpace::new_device_rgb)?;
        image_in(frame, &space)
    }
}

/// The menu bar icon, for a picture with `scale` pixels per point.
pub fn icon(frame: &Frame, scale: f64) -> Option<Retained<NSImage>> {
    let image = image_in(frame, &*CGColorSpace::new_device_rgb()?)?;
    let size = NSSize::new(frame.width as f64 / scale, frame.height as f64 / scale);
    Some(NSImage::initWithCGImage_size(NSImage::alloc(), &image, size))
}

fn image_in(frame: &Frame, space: &CGColorSpace) -> Option<CFRetained<CGImage>> {
    let data = CFData::from_bytes(&frame.pixels);
    let provider = CGDataProvider::with_cf_data(Some(&data))?;
    // Little-endian "first" alpha means the bytes run blue, green, red, alpha.
    let info = CGBitmapInfo(CGImageByteOrderInfo::Order32Little.0 | CGImageAlphaInfo::PremultipliedFirst.0);
    unsafe {
        CGImage::new(
            frame.width,
            frame.height,
            8,
            32,
            frame.width * 4,
            Some(space),
            info,
            Some(&provider),
            std::ptr::null::<CGFloat>(),
            false,
            CGColorRenderingIntent::RenderingIntentDefault,
        )
    }
}

pub fn screens(mtm: MainThreadMarker) -> Vec<Rect> {
    NSScreen::screens(mtm).iter().map(|s| rect(s.frame())).collect()
}

fn rect(r: NSRect) -> Rect {
    Rect { x: r.origin.x, y: r.origin.y, width: r.size.width, height: r.size.height }
}
