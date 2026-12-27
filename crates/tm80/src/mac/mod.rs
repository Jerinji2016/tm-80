//! The Mac shell: connects the app to windows, menus and key presses.

mod listener;
mod menu;
mod window;

use std::cell::RefCell;
use std::time::Instant;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAlert, NSAlertFirstButtonReturn, NSApplication, NSApplicationActivationPolicy,
    NSApplicationDelegate, NSApplicationDidChangeScreenParametersNotification, NSEvent, NSImage,
    NSMenu, NSMenuDelegate, NSMenuItem, NSStatusBar, NSStatusItem, NSVariableStatusItemLength,
    NSView, NSWindowDidChangeBackingPropertiesNotification, NSWindowDidMoveNotification,
    NSWorkspace, NSWorkspaceDidActivateApplicationNotification, NSWorkspaceDidWakeNotification,
};
use objc2_core_graphics::{CGPreflightListenEventAccess, CGRequestListenEventAccess};
use objc2_foundation::{
    NSData, NSNotification, NSNotificationCenter, NSRunLoop, NSRunLoopCommonModes, NSSize, NSString, NSTimer,
    NSURL, ns_string,
};
use tm80_core::keys::translate_mac;
use tm80_core::render::{CaseStyle, ScreenColor};
use tm80_core::tracker::KeyInput;

use crate::app::{App, Block};
use crate::settings::{Settings, Size, keep_corner};
use listener::{Heard, Listener, is_secure_input_on};
use window::{Handlers, Window};

const DEMO: &str = "the quick brown fox can recieve a small message while you keep typing in any app and the older words fade away ";

struct Shell {
    app: App,
    window: Window,
    settings: Settings,
    /// What the display is drawn for: 2 on a high-resolution screen.
    scale: f64,
    listener: Option<Listener>,
    delegate: Retained<Delegate>,
    /// Kept so the menu bar icon stays.
    _status: Retained<NSStatusItem>,
    timer: Option<Retained<NSTimer>>,
    /// Bundle identifier and name of the app being used.
    front_app: Option<(String, String)>,
    started: Instant,
    reduce_motion: bool,
    moved: bool,
    demo: Option<usize>,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

/// Does nothing if the shell is already in use further up the call stack,
/// which happens when moving our own window sends us a notification.
fn with_shell<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    SHELL.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("main runs on the main thread");
    let application = NSApplication::sharedApplication(mtm);
    application.setActivationPolicy(NSApplicationActivationPolicy::Accessory);
    let delegate = Delegate::new(mtm);
    application.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
    application.run();
}

impl Shell {
    fn new(mtm: MainThreadMarker, delegate: Retained<Delegate>) -> Self {
        let settings = Settings::load();
        let window = Window::new(mtm, Handlers { menu: show_menu, double_click: toggle_compact });
        let status = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
        if let Some(button) = status.button(mtm) {
            let data = NSData::with_bytes(include_bytes!("../../../../assets/menu-bar.png"));
            if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
                // The picture has twice the detail, for high-resolution screens.
                let pixels = image.size();
                image.setSize(NSSize::new(pixels.width / 2.0, pixels.height / 2.0));
                image.setAccessibilityDescription(Some(ns_string!("TM-80")));
                button.setImage(Some(&image));
            }
        }
        let menu = NSMenu::new(mtm);
        menu.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        status.setMenu(Some(&menu));

        let demo = std::env::args().any(|a| a == "--demo").then_some(0);
        let scale = window.scale();
        let mut shell = Self {
            app: App::new(&settings, scale as f32),
            scale,
            window,
            settings,
            listener: None,
            delegate,
            _status: status,
            timer: None,
            front_app: None,
            started: Instant::now(),
            reduce_motion: false,
            moved: false,
            demo,
        };
        shell.app_changed();
        shell.check_system();
        shell.refresh();
        shell.place(shell.settings.origin);
        shell.window.panel.orderFrontRegardless();
        shell.place(shell.settings.origin);
        shell.moved = false;
        shell
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Brings the display up to date and books the next update, if one is due.
    fn refresh(&mut self) {
        if let Some(timer) = self.timer.take() {
            timer.invalidate();
        }
        let now = self.now();
        let tick = self.app.tick(now, self.reduce_motion);
        if tick.redraw {
            self.window.show(self.app.frame());
        }
        if let Some(next) = tick.next {
            self.timer = Some(schedule(&self.delegate, sel!(refresh:), next - now, false));
        }
    }

    fn hear(&mut self, heard: Heard) {
        let inputs = match heard {
            Heard::Key(key) => translate_mac(&key),
            Heard::Click(window) if window == self.window.panel.windowNumber() => return,
            Heard::Click(_) => vec![KeyInput::BreakWord],
        };
        // Checked on each key, both on entering and on leaving a password field.
        if is_secure_input_on() || self.app.block() == Some(Block::Secure) {
            self.check_system();
        }
        let now = self.now();
        for input in inputs {
            self.app.key(input, now);
        }
        self.refresh();
    }

    /// Notices changes that macOS does not announce.
    fn check_system(&mut self) {
        self.reduce_motion =
            NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion();
        if self.demo.is_some() {
            return;
        }
        let allowed = CGPreflightListenEventAccess();
        match (&self.listener, allowed) {
            (None, true) => self.listener = Listener::start(|heard| {
                with_shell(|s| s.hear(heard));
            }),
            (Some(_), false) => self.listener = None,
            (Some(listener), true) => listener.keep_alive(),
            (None, false) => {}
        }
        let ignored = self
            .front_app
            .as_ref()
            .is_some_and(|(id, _)| self.settings.ignored_apps.contains(id));
        self.app.set_blocked(if self.listener.is_none() {
            Some(Block::NoPermission)
        } else if is_secure_input_on() {
            Some(Block::Secure)
        } else if ignored {
            Some(Block::IgnoredApp)
        } else {
            None
        });
    }

    fn app_changed(&mut self) {
        let front = NSWorkspace::sharedWorkspace().frontmostApplication();
        let id = front.as_ref().and_then(|a| a.bundleIdentifier()).map(|s| s.to_string());
        let name = front.as_ref().and_then(|a| a.localizedName()).map(|s| s.to_string());
        self.front_app = id.zip(name).filter(|(id, _)| id != "local.tm80.TM80");
        let now = self.now();
        self.app.key(KeyInput::BreakWord, now);
    }

    fn save(&self) {
        // Losing a preference is not worth interrupting someone's typing for.
        let _ = self.settings.save();
    }

    fn save_position(&mut self) {
        if std::mem::take(&mut self.moved) {
            self.settings.origin = Some(self.window.origin());
            self.save();
        }
    }

    fn look_changed(&mut self) {
        self.redraw();
        self.fit_on_screen();
        self.save();
    }

    fn toggle_compact(&mut self) {
        let before = self.window.rect();
        self.settings.compact = !self.settings.compact;
        self.redraw();
        let after = self.window.rect();
        let screens = window::screens(self.delegate.mtm());
        self.place(Some(keep_corner(before, after.width, after.height, &screens)));
        self.moved = true;
        self.save_position();
    }

    /// Draws everything afresh for the current settings and screen.
    fn redraw(&mut self) {
        self.scale = self.window.scale();
        self.app.set_look(&self.settings, self.scale as f32);
        self.refresh();
    }

    /// Moves the window, and draws it again if that took it to a screen with
    /// another scale. That can change its size, so it is then placed again.
    fn place(&mut self, origin: Option<(f64, f64)>) {
        let mtm = self.delegate.mtm();
        for _ in 0..3 {
            self.window.place(mtm, origin);
            if self.window.scale() == self.scale {
                return;
            }
            self.redraw();
        }
    }

    fn fit_on_screen(&mut self) {
        self.place(Some(self.window.origin()));
        self.moved = true;
    }

    fn type_demo(&mut self) {
        let Some(position) = self.demo else { return };
        let c = DEMO.as_bytes()[position % DEMO.len()] as char;
        self.demo = Some(position + 1);
        let now = self.now();
        self.app.key(KeyInput::Character(c), now);
        self.refresh();
    }

    fn menu_state(&self) -> menu::State {
        menu::State {
            paused: self.app.is_paused(),
            needs_permission: self.listener.is_none() && self.demo.is_none(),
            color: self.settings.color,
            case: self.settings.case,
            size: self.settings.size,
            compact: self.settings.compact,
            front_app: self.front_app.as_ref().map(|(id, name)| {
                (name.clone(), self.settings.ignored_apps.contains(id))
            }),
        }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "TM80Delegate"]
    pub struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn did_finish_launching(&self, _: &NSNotification) {
            self.launch();
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn will_terminate(&self, _: &NSNotification) {
            with_shell(Shell::save_position);
        }
    }

    unsafe impl NSMenuDelegate for Delegate {
        #[unsafe(method(menuNeedsUpdate:))]
        fn menu_needs_update(&self, menu: &NSMenu) {
            self.fill_menu(menu);
        }
    }

    impl Delegate {
        #[unsafe(method(refresh:))]
        fn refresh(&self, _: &AnyObject) {
            with_shell(Shell::refresh);
        }

        #[unsafe(method(everySecond:))]
        fn every_second(&self, _: &AnyObject) {
            with_shell(|s| {
                s.check_system();
                s.save_position();
                s.refresh();
            });
        }

        #[unsafe(method(typeDemo:))]
        fn type_demo(&self, _: &AnyObject) {
            with_shell(Shell::type_demo);
        }

        #[unsafe(method(appActivated:))]
        fn app_activated(&self, _: &NSNotification) {
            with_shell(|s| {
                s.app_changed();
                s.check_system();
                s.refresh();
            });
        }

        #[unsafe(method(windowMoved:))]
        fn window_moved(&self, _: &NSNotification) {
            with_shell(|s| s.moved = true);
        }

        #[unsafe(method(screensChanged:))]
        fn screens_changed(&self, _: &NSNotification) {
            with_shell(Shell::fit_on_screen);
        }

        #[unsafe(method(scaleChanged:))]
        fn scale_changed(&self, _: &NSNotification) {
            with_shell(Shell::redraw);
        }

        #[unsafe(method(allowAccess:))]
        fn allow_access(&self, _: &AnyObject) {
            open_permission_settings();
        }

        #[unsafe(method(togglePause:))]
        fn toggle_pause(&self, _: &AnyObject) {
            with_shell(|s| {
                s.app.set_paused(!s.app.is_paused());
                s.refresh();
            });
        }

        #[unsafe(method(resetScores:))]
        fn reset_scores(&self, _: &AnyObject) {
            with_shell(|s| {
                s.app.reset();
                s.refresh();
            });
        }

        #[unsafe(method(toggleIgnore:))]
        fn toggle_ignore(&self, _: &AnyObject) {
            with_shell(|s| {
                if let Some((id, _)) = &s.front_app {
                    s.settings.toggle_ignored(id);
                    s.save();
                    s.check_system();
                    s.refresh();
                }
            });
        }

        #[unsafe(method(pickColor:))]
        fn pick_color(&self, item: &NSMenuItem) {
            with_shell(|s| {
                s.settings.color = ScreenColor::ALL[item.tag() as usize];
                s.look_changed();
            });
        }

        #[unsafe(method(pickCase:))]
        fn pick_case(&self, item: &NSMenuItem) {
            with_shell(|s| {
                s.settings.case = CaseStyle::ALL[item.tag() as usize];
                s.look_changed();
            });
        }

        #[unsafe(method(toggleCompact:))]
        fn toggle_compact(&self, _: &AnyObject) {
            toggle_compact();
        }

        #[unsafe(method(pickSize:))]
        fn pick_size(&self, item: &NSMenuItem) {
            with_shell(|s| {
                s.settings.size = Size::ALL[item.tag() as usize];
                s.look_changed();
            });
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _: &AnyObject) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }
    }
);

impl Delegate {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        unsafe { msg_send![super(this), init] }
    }

    fn launch(&self) {
        let me: Retained<Self> = unsafe { Retained::retain(self as *const Self as *mut Self) }.unwrap();
        let shell = Shell::new(self.mtm(), me);
        let demo = shell.demo.is_some();
        let introduce = !demo && !shell.settings.seen_intro && shell.listener.is_none();
        let panel = shell.window.panel.clone();
        SHELL.with(|s| *s.borrow_mut() = Some(shell));

        unsafe {
            let center = NSNotificationCenter::defaultCenter();
            let any: &AnyObject = panel.as_ref();
            center.addObserver_selector_name_object(self, sel!(windowMoved:), Some(NSWindowDidMoveNotification), Some(any));
            center.addObserver_selector_name_object(self, sel!(scaleChanged:), Some(NSWindowDidChangeBackingPropertiesNotification), Some(any));
            center.addObserver_selector_name_object(self, sel!(screensChanged:), Some(NSApplicationDidChangeScreenParametersNotification), None);
            let center = NSWorkspace::sharedWorkspace().notificationCenter();
            center.addObserver_selector_name_object(self, sel!(appActivated:), Some(NSWorkspaceDidActivateApplicationNotification), None);
            center.addObserver_selector_name_object(self, sel!(everySecond:), Some(NSWorkspaceDidWakeNotification), None);
        }
        schedule(self, sel!(everySecond:), 1.0, true);
        if demo {
            schedule(self, sel!(typeDemo:), 0.13, true);
        }
        if introduce {
            self.introduce();
        }
    }

    /// Explains why macOS is about to ask for access to key presses.
    fn introduce(&self) {
        let mtm = self.mtm();
        let alert = NSAlert::new(mtm);
        alert.setMessageText(ns_string!("Let TM-80 see your typing"));
        alert.setInformativeText(ns_string!(
            "TM-80 shows your typing speed and accuracy in any app. To do that, macOS needs you to allow it under Input Monitoring.\n\nYour last 50 words are held in memory while TM-80 is running. Nothing you type is saved or sent anywhere.\n\nPasswords typed in a terminal window may be shown. To avoid that, right-click the display while using the terminal and choose Ignore."
        ));
        alert.addButtonWithTitle(ns_string!("Open settings"));
        alert.addButtonWithTitle(ns_string!("Later"));
        NSApplication::sharedApplication(mtm).activate();
        let answer = alert.runModal();
        with_shell(|s| {
            s.settings.seen_intro = true;
            s.save();
        });
        if answer == NSAlertFirstButtonReturn {
            open_permission_settings();
        }
    }

    fn fill_menu(&self, menu: &NSMenu) {
        if let Some(state) = with_shell(|s| s.menu_state()) {
            menu::fill(menu, &state, self, self.mtm());
        }
    }
}

fn toggle_compact() {
    with_shell(Shell::toggle_compact);
}

fn show_menu(event: &NSEvent, view: &NSView) {
    // The shell must not be in use here: keys keep arriving while a menu is open.
    let Some(delegate) = with_shell(|s| s.delegate.clone()) else { return };
    let menu = NSMenu::new(delegate.mtm());
    delegate.fill_menu(&menu);
    NSMenu::popUpContextMenu_withEvent_forView(&menu, event, view);
}

fn open_permission_settings() {
    // Asking also adds TM-80 to the list that the settings page shows.
    CGRequestListenEventAccess();
    let page = "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent";
    if let Some(url) = NSURL::URLWithString(&NSString::from_str(page)) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

/// Keeps running while menus are open and the window is being dragged.
fn schedule(
    target: &Delegate,
    action: objc2::runtime::Sel,
    after: f64,
    repeats: bool,
) -> Retained<NSTimer> {
    unsafe {
        let timer = NSTimer::timerWithTimeInterval_target_selector_userInfo_repeats(
            after, target, action, None, repeats,
        );
        timer.setTolerance(if repeats && after >= 1.0 { 0.2 } else { 0.0 });
        NSRunLoop::mainRunLoop().addTimer_forMode(&timer, NSRunLoopCommonModes);
        timer
    }
}
