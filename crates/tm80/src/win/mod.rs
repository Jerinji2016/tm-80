//! The Windows shell: connects the app to windows, menus and key presses.

mod listener;
mod menu;
mod password;
mod window;

use std::cell::RefCell;
use std::path::Path;
use std::sync::mpsc::{Receiver, Sender};
use std::time::Instant;

use tm80_core::keys::WindowsKeys;
use tm80_core::tracker::KeyInput;
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HWND, LPARAM, LRESULT, RECT, WPARAM,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, SetProcessDpiAwarenessContext,
};
use windows::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    EVENT_OBJECT_FOCUS, EVENT_SYSTEM_FOREGROUND, GetClassNameW, GetForegroundWindow, GetMessageW,
    GetSystemMetrics, LR_SHARED, LoadIconW, LoadImageW, SM_CXSMICON, SM_CYSMICON,
    GetWindowThreadProcessId, HICON, HTCAPTION, IDC_ARROW, IDI_APPLICATION, IMAGE_ICON, KillTimer, LoadCursorW,
    MA_NOACTIVATE, MB_ICONINFORMATION, MB_OK, MSG, MessageBoxW, PostMessageW, PostQuitMessage,
    RegisterClassW, RegisterWindowMessageW, SPI_GETCLIENTAREAANIMATION,
    SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SetTimer, SystemParametersInfoW, WINEVENT_OUTOFCONTEXT,
    WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CONTEXTMENU, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_ENTERSIZEMOVE, WM_EXITSIZEMOVE, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_NCHITTEST, WM_NCLBUTTONDBLCLK, WM_RBUTTONUP,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_POPUP,
};
use windows::core::{BOOL, PCWSTR, PWSTR, w};

use crate::app::{App, Block};
use crate::focus::{Field, FocusGate};
use crate::settings::{Settings, keep_corner};
use listener::Heard;
use menu::Choice;
use window::Window;

const DEMO: &str = "the quick brown fox can recieve a small message while you keep typing in any app and the older words fade away ";

const HEARD: u32 = WM_APP + 1;
const FIELD_ANSWER: u32 = WM_APP + 2;
const FOCUS_MOVED: u32 = WM_APP + 3;
const FRONT_APP_CHANGED: u32 = WM_APP + 4;
const TRAY: u32 = WM_APP + 5;

const REFRESH_TIMER: usize = 1;
const DEMO_TIMER: usize = 2;
const ASK_AGAIN_TIMER: usize = 3;

struct Shell {
    app: App,
    window: Window,
    settings: Settings,
    /// What the display is drawn for: 1.5 on a screen set to 150%.
    scale: f32,
    dragging: bool,
    keys: WindowsKeys,
    gate: FocusGate,
    /// `None` in the demo, which does not listen to the keyboard.
    heard: Option<Receiver<Heard>>,
    questions: Option<Sender<usize>>,
    /// Program file name and display name of the app being used.
    front_app: Option<(String, String)>,
    front_window: HWND,
    started: Instant,
    demo: usize,
}

thread_local! {
    static SHELL: RefCell<Option<Shell>> = const { RefCell::new(None) };
}

/// Does nothing if the shell is already in use further up the call stack,
/// which happens when moving our own window sends us a message.
fn with_shell<R>(f: impl FnOnce(&mut Shell) -> R) -> Option<R> {
    SHELL.with(|s| s.try_borrow_mut().ok()?.as_mut().map(f))
}

pub fn run() {
    unsafe {
        let _once = CreateMutexW(None, false, w!("local.tm80.TM80"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let module = GetModuleHandleW(None).expect("this program is loaded");
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            lpszClassName: w!("TM80"),
            ..Default::default()
        };
        RegisterClassW(&class);
        let handle = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("TM80"),
            w!("TM-80"),
            WS_POPUP,
            0,
            0,
            1,
            1,
            None,
            None,
            Some(module.into()),
            None,
        )
        .expect("Windows can create a window");

        let demo = std::env::args().any(|a| a == "--demo");
        let shell = Shell::new(handle, demo);
        let introduce = !demo && !shell.settings.seen_intro;
        SHELL.set(Some(shell));
        add_tray_icon(handle);
        if demo {
            SetTimer(Some(handle), DEMO_TIMER, 130, None);
        } else {
            for event in [EVENT_OBJECT_FOCUS, EVENT_SYSTEM_FOREGROUND] {
                let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                SetWinEventHook(event, event, None, Some(on_focus), 0, 0, flags);
            }
        }
        if introduce {
            MessageBoxW(
                None,
                w!("TM-80 shows your typing speed and accuracy in any app. To do that, it listens to the keys you press.\n\nYour last 50 words are held in memory while TM-80 is running. Nothing you type is saved or sent anywhere, and typing in password fields is ignored whenever an app marks them as such.\n\nPasswords typed in a terminal window may be shown. To avoid that, right-click the display while using the terminal and choose Ignore.\n\nRight-click the display for all options."),
                w!("TM-80"),
                MB_OK | MB_ICONINFORMATION,
            );
            with_shell(|s| {
                s.settings.seen_intro = true;
                s.save();
            });
        }

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
            DispatchMessageW(&msg);
        }
    }
}

impl Shell {
    fn new(handle: HWND, demo: bool) -> Self {
        let settings = Settings::load();
        let window = Window::new(handle);
        let scale = window.scale();
        let mut shell = Self {
            app: App::new(&settings, scale),
            scale,
            dragging: false,
            keys: WindowsKeys::default(),
            window,
            settings,
            gate: FocusGate::new(),
            heard: (!demo).then(|| listener::start(handle, HEARD)),
            questions: (!demo).then(|| password::start(handle, FIELD_ANSWER)),
            front_app: None,
            front_window: HWND::default(),
            started: Instant::now(),
            demo: 0,
        };
        shell.front_app_changed();
        shell.refresh();
        shell.place(shell.settings.origin);
        shell.window.appear();
        shell
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64()
    }

    /// Brings the display up to date and books the next update, if one is due.
    fn refresh(&mut self) {
        let now = self.now();
        let tick = self.app.tick(now, reduce_motion());
        if tick.redraw {
            self.window.show(self.app.frame());
        }
        let window = Some(self.window.handle);
        unsafe {
            match tick.next {
                Some(next) => {
                    let wait = ((next - now) * 1000.0).ceil() as u32;
                    SetTimer(window, REFRESH_TIMER, wait.max(1), None);
                }
                None => drop(KillTimer(window, REFRESH_TIMER)),
            }
        }
    }

    fn hear(&mut self) {
        while let Some(heard) = self.heard.as_ref().and_then(|h| h.try_recv().ok()) {
            let inputs = match heard {
                Heard::Key(key) => self.keys.translate(&key.read()),
                Heard::Click(at) if self.window.contains(at) => continue,
                Heard::Click(_) => vec![KeyInput::BreakWord],
            };
            let now = self.now();
            for input in inputs {
                self.app.key(input, now);
                // These can move the focus, and Windows only says so afterwards.
                if matches!(input, KeyInput::BreakWord | KeyInput::Character('\t' | '\n')) {
                    self.focus_moved();
                }
            }
        }
        self.refresh();
    }

    fn focus_moved(&mut self) {
        if let Some(questions) = &self.questions {
            let _ = questions.send(self.gate.moved());
        }
        self.keys = WindowsKeys::default();
        self.update_block();
    }

    fn ask_again(&mut self) {
        let _ = unsafe { KillTimer(Some(self.window.handle), ASK_AGAIN_TIMER) };
        // Focus may have moved to a field that has answered since.
        if self.gate.field() == Field::Checking
            && let Some(questions) = &self.questions
        {
            let _ = questions.send(self.gate.ask_again());
        }
    }

    fn field_answered(&mut self, question: usize, answer: isize) {
        let is_password = [Some(false), Some(true)].get(answer as usize).copied().flatten();
        if let Some(wait) = self.gate.answered(question, is_password) {
            unsafe { SetTimer(Some(self.window.handle), ASK_AGAIN_TIMER, wait, None) };
        }
        self.update_block();
        self.refresh();
    }

    fn update_block(&mut self) {
        let ignored = self
            .front_app
            .as_ref()
            .is_some_and(|(id, _)| self.settings.ignored_apps.contains(id));
        self.app.set_blocked(match self.gate.field() {
            _ if ignored => Some(Block::IgnoredApp),
            Field::Password => Some(Block::Secure),
            Field::Checking => Some(Block::Checking),
            Field::Ordinary => None,
        });
    }

    fn front_app_changed(&mut self) {
        // Opening our menu from the notification area puts the taskbar in
        // front, but the app being used is still the one from before.
        if let Some(window) = front_window() {
            self.front_window = window;
            self.front_app = app_of(window);
        }
        let now = self.now();
        self.app.key(KeyInput::BreakWord, now);
        self.focus_moved();
        self.window.raise();
        self.refresh();
    }

    fn save(&self) {
        // Losing a preference is not worth interrupting someone's typing for.
        let _ = self.settings.save();
    }

    fn look_changed(&mut self) {
        self.redraw();
        self.place(Some(self.window.origin()));
        self.position_changed();
    }

    fn toggle_compact(&mut self) {
        let before = self.window.rect();
        self.settings.compact = !self.settings.compact;
        self.redraw();
        let after = self.window.rect();
        self.place(Some(keep_corner(before, after.width, after.height, &window::screens())));
        self.position_changed();
    }

    /// Draws everything afresh for the current settings and screen.
    fn redraw(&mut self) {
        self.scale = self.window.scale();
        self.app.set_look(&self.settings, self.scale);
        self.refresh();
    }

    /// Moves the window, and draws it again if that took it to a screen with
    /// another scale. That changes its size, so it is then placed again.
    /// Windows announces the new scale while the shell is in use, so the
    /// announcement itself cannot be relied on here.
    fn place(&mut self, origin: Option<(f64, f64)>) {
        for _ in 0..3 {
            self.window.place(origin);
            if self.window.scale() == self.scale {
                return;
            }
            self.redraw();
        }
    }

    /// `x` and `y` are where Windows suggests the resized window should go.
    fn scale_changed(&mut self, x: i32, y: i32) {
        self.window.move_to(x, y);
        self.redraw();
        if !self.dragging {
            self.place(Some(self.window.origin()));
            self.position_changed();
        }
    }

    fn drag_ended(&mut self) {
        self.dragging = false;
        if self.window.scale() != self.scale {
            self.redraw();
        }
        self.position_changed();
    }

    fn position_changed(&mut self) {
        self.settings.origin = Some(self.window.origin());
        self.save();
    }

    fn type_demo(&mut self) {
        let c = DEMO.as_bytes()[self.demo % DEMO.len()] as char;
        self.demo += 1;
        let now = self.now();
        self.app.key(KeyInput::Character(c), now);
        self.refresh();
    }

    fn menu_state(&self) -> menu::State {
        menu::State {
            paused: self.app.is_paused(),
            color: self.settings.color,
            case: self.settings.case,
            size: self.settings.size,
            compact: self.settings.compact,
            front_app: self.front_app.as_ref().map(|(id, name)| {
                (name.clone(), self.settings.ignored_apps.contains(id))
            }),
            front_window: self.front_window,
        }
    }

    fn choose(&mut self, choice: Choice) {
        match choice {
            Choice::Pause => self.app.set_paused(!self.app.is_paused()),
            Choice::Reset => self.app.reset(),
            Choice::Ignore => {
                if let Some((id, _)) = &self.front_app {
                    self.settings.toggle_ignored(id);
                    self.save();
                    self.update_block();
                }
            }
            Choice::Color(color) => {
                self.settings.color = color;
                self.look_changed();
            }
            Choice::Case(case) => {
                self.settings.case = case;
                self.look_changed();
            }
            Choice::Size(size) => {
                self.settings.size = size;
                self.look_changed();
            }
            Choice::Compact => self.toggle_compact(),
            Choice::Quit => {}
        }
        self.refresh();
    }
}

unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        HEARD => drop(with_shell(Shell::hear)),
        FIELD_ANSWER => drop(with_shell(|s| s.field_answered(wparam.0, lparam.0))),
        FOCUS_MOVED => drop(with_shell(Shell::focus_moved)),
        FRONT_APP_CHANGED => drop(with_shell(Shell::front_app_changed)),
        WM_TIMER if wparam.0 == DEMO_TIMER => drop(with_shell(Shell::type_demo)),
        WM_TIMER if wparam.0 == ASK_AGAIN_TIMER => drop(with_shell(Shell::ask_again)),
        WM_TIMER => drop(with_shell(Shell::refresh)),
        // Lets the window be dragged from anywhere on it.
        WM_NCHITTEST => return LRESULT(HTCAPTION as isize),
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // The whole window counts as a title bar, so this is any double-click.
        WM_NCLBUTTONDBLCLK => drop(with_shell(Shell::toggle_compact)),
        WM_ENTERSIZEMOVE => drop(with_shell(|s| s.dragging = true)),
        WM_EXITSIZEMOVE => drop(with_shell(Shell::drag_ended)),
        // The whole window counts as a title bar, and right-clicking one of
        // those sends this rather than a button message.
        WM_CONTEXTMENU => show_menu(window),
        TRAY if matches!(lparam.0 as u32, WM_LBUTTONUP | WM_RBUTTONUP) => show_menu(window),
        WM_DPICHANGED => {
            // SAFETY: Windows passes a rectangle with this message.
            let to = unsafe { *(lparam.0 as *const RECT) };
            with_shell(|s| s.scale_changed(to.left, to.top));
        }
        WM_DISPLAYCHANGE => drop(with_shell(|s| s.place(Some(s.window.origin())))),
        WM_DESTROY => unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &tray_icon(window));
            PostQuitMessage(0);
        },
        _ => unsafe {
            if message == RegisterWindowMessageW(w!("TaskbarCreated")) {
                // Explorer restarted, which clears the notification area.
                add_tray_icon(window);
            }
            return DefWindowProcW(window, message, wparam, lparam);
        },
    }
    LRESULT(0)
}

fn show_menu(window: HWND) {
    // The shell must not be in use here: keys keep arriving while a menu is open.
    let Some(state) = with_shell(|s| s.menu_state()) else { return };
    match menu::ask(window, &state) {
        Some(Choice::Quit) => drop(unsafe { DestroyWindow(window) }),
        Some(choice) => drop(with_shell(|s| s.choose(choice))),
        None => {}
    }
}

unsafe extern "system" fn on_focus(
    _: HWINEVENTHOOK,
    event: u32,
    _: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    // Counting must stop at once, so this does not wait its turn in the queue.
    let done = with_shell(|s| match event {
        EVENT_SYSTEM_FOREGROUND => s.front_app_changed(),
        _ => s.focus_moved(),
    });
    if done.is_none() {
        let message = if event == EVENT_SYSTEM_FOREGROUND { FRONT_APP_CHANGED } else { FOCUS_MOVED };
        unsafe {
            if let Ok(window) = windows::Win32::UI::WindowsAndMessaging::FindWindowW(w!("TM80"), None) {
                let _ = PostMessageW(Some(window), message, WPARAM(0), LPARAM(0));
            }
        }
    }
}

/// Window classes of the taskbar and the pop-up holding its hidden icons.
const TASKBAR: [&str; 4] = [
    "Shell_TrayWnd",
    "Shell_SecondaryTrayWnd",
    "NotifyIconOverflowWindow",
    "TopLevelWindowForOverflowXamlIsland",
];

/// The window in front, unless it is our own or part of the taskbar.
fn front_window() -> Option<HWND> {
    unsafe {
        let window = GetForegroundWindow();
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        if process == 0 || process == GetCurrentProcessId() {
            return None;
        }
        let mut class = [0u16; 64];
        let length = GetClassNameW(window, &mut class).max(0) as usize;
        let class = String::from_utf16_lossy(&class[..length]);
        (!TASKBAR.contains(&class.as_str())).then_some(window)
    }
}

/// Program file name and display name of the app a window belongs to.
fn app_of(window: HWND) -> Option<(String, String)> {
    unsafe {
        let mut process = 0;
        GetWindowThreadProcessId(window, Some(&mut process));
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
        let mut buffer = [0u16; 1024];
        let mut length = buffer.len() as u32;
        let found = QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buffer.as_mut_ptr()),
            &mut length,
        );
        let _ = CloseHandle(handle);
        found.ok()?;
        let path = String::from_utf16_lossy(&buffer[..length as usize]);
        let path = Path::new(&path);
        let id = path.file_name()?.to_string_lossy().to_lowercase();
        Some((id, path.file_stem()?.to_string_lossy().into_owned()))
    }
}

fn reduce_motion() -> bool {
    let mut animate = BOOL(1);
    let _ = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some((&raw mut animate).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    !animate.as_bool()
}

fn tray_icon(window: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        ..Default::default()
    }
}

fn add_tray_icon(window: HWND) {
    let mut icon = tray_icon(window);
    icon.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    icon.uCallbackMessage = TRAY;
    icon.hIcon = load_icon().unwrap_or_default();
    for (to, from) in icon.szTip.iter_mut().zip("TM-80".encode_utf16()) {
        *to = from;
    }
    let _ = unsafe { Shell_NotifyIconW(NIM_ADD, &icon) };
}

/// The program's own icon, at the size the notification area uses.
fn load_icon() -> Option<HICON> {
    unsafe {
        let module = GetModuleHandleW(None).ok()?;
        let (width, height) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        // Icons built into a program are looked up by number: `build.rs` uses 1.
        let icon = LoadImageW(
            Some(module.into()),
            PCWSTR(std::ptr::without_provenance(1)),
            IMAGE_ICON,
            width,
            height,
            LR_SHARED,
        );
        icon.or_else(|_| LoadIconW(None, IDI_APPLICATION).map(|i| HANDLE(i.0)))
            .ok()
            .map(|i| HICON(i.0))
    }
}
