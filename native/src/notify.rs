//! Desktop notifications when a download finishes or fails: on Windows ByteBoost's tray
//! icon shows a pop-up (with the Windows sound); on Linux they go to the desktop's
//! notification service through notify-send; on macOS to Notification Center.
//!
//! The tray icon lives on its own thread with a hidden message window, so notifications work
//! even while the main window is minimised.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

/// What the person chose on the tray icon.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Open,
    Quit,
}

/// Whether the tray icon is there, so the window can be put away and still be reached.
static IN_TRAY: AtomicBool = AtomicBool::new(false);
/// Whether the window is put away. Windows doesn't draw hidden windows, and ByteBoost works
/// between drawings, so the tray thread then keeps it going.
static HIDDEN: AtomicBool = AtomicBool::new(false);
/// Whether the small download form is open. Its window is drawn along with the main one, so a
/// hidden main window must then be kept going fast enough for typing.
static BUSY: AtomicBool = AtomicBool::new(false);
/// Whether the window still has to answer the last wake-up. Windows hands out posted messages
/// before clicks and keys, so sending more of them than it can handle would lock those out.
static WAKING: AtomicBool = AtomicBool::new(false);
static CHOICE: AtomicU8 = AtomicU8::new(0);

pub fn in_tray() -> bool {
    IN_TRAY.load(Ordering::SeqCst)
}

pub fn hidden() -> bool {
    HIDDEN.load(Ordering::SeqCst)
}

pub fn set_hidden(hidden: bool) {
    HIDDEN.store(hidden, Ordering::SeqCst);
}

pub fn set_busy(busy: bool) {
    BUSY.store(busy, Ordering::SeqCst);
}

/// The window has finished a drawing.
pub fn drawn() {
    WAKING.store(false, Ordering::SeqCst);
}

/// The latest choice on the tray icon, once.
pub fn take_choice() -> Option<Choice> {
    match CHOICE.swap(0, Ordering::SeqCst) {
        1 => Some(Choice::Open),
        2 => Some(Choice::Quit),
        _ => None,
    }
}

#[cfg(windows)]
fn choose(choice: Choice) {
    match choice {
        // Quitting wins over a click that came just before or after it.
        Choice::Open => { let _ = CHOICE.compare_exchange(0, 1, Ordering::SeqCst, Ordering::SeqCst); }
        Choice::Quit => CHOICE.store(2, Ordering::SeqCst),
    }
}

pub struct Notice {
    pub title: String,
    pub body: String,
    pub error: bool,
    pub sound: bool,
}

enum Message {
    Show(Notice),
    Quit,
}

pub struct Notifier {
    sender: Sender<Message>,
    thread: Option<JoinHandle<()>>,
}

impl Notifier {
    /// Puts ByteBoost's icon in the tray (Windows) or connects to the desktop's
    /// notifications (Linux). None where neither is possible.
    pub fn start(tip: &str) -> Option<Self> {
        if !cfg!(any(windows, target_os = "linux", target_os = "macos")) {
            return None;
        }
        let (sender, receiver) = mpsc::channel::<Message>();
        let tip = tip.to_owned();
        let thread = std::thread::Builder::new()
            .name("notifications".into())
            .spawn(move || platform::run(&tip, receiver))
            .ok()?;
        Some(Self { sender, thread: Some(thread) })
    }

    pub fn show(&self, notice: Notice) {
        let _ = self.sender.send(Message::Show(notice));
    }
}

impl Drop for Notifier {
    fn drop(&mut self) {
        let _ = self.sender.send(Message::Quit);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(windows)]
mod platform {
    use super::{choose, Choice, Message, Notice, BUSY, HIDDEN, IN_TRAY, WAKING};
    use std::cell::RefCell;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::Duration;
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIN_BALLOONUSERCLICK, NIN_SELECT, NIIF_ERROR, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow, DispatchMessageW,
        EnumWindows, GetCursorPos, GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, LoadIconW, PeekMessageW,
        PostMessageW, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow, SetMenuDefaultItem, TrackPopupMenu,
        TranslateMessage, IDI_APPLICATION, MF_STRING, MSG, PM_REMOVE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON,
        WM_APP, WM_CONTEXTMENU, WM_ENDSESSION, WM_NULL, WM_PAINT, WM_USER, WNDCLASSW, WS_EX_TOOLWINDOW,
    };

    const FROM_ICON: u32 = WM_APP + 1;
    /// The icon was chosen with the keyboard (NIN_KEYSELECT).
    const KEY_SELECT: u32 = WM_USER + 1;

    thread_local! {
        /// The icon as last given to Windows, and the message Explorer sends when it restarts.
        static ICON: RefCell<Option<(NOTIFYICONDATAW, u32)>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn answer(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match message {
            FROM_ICON => {
                match lparam as u32 & 0xffff {
                    NIN_SELECT | KEY_SELECT | NIN_BALLOONUSERCLICK => choose(Choice::Open),
                    WM_CONTEXTMENU => menu(window),
                    _ => {}
                }
                return 0;
            }
            // Windows is shutting down, or Setup needs ByteBoost closed.
            WM_ENDSESSION if wparam != 0 => choose(Choice::Quit),
            // Explorer restarted and forgot every icon.
            _ => {
                let icon = ICON.with_borrow(|icon| icon.filter(|(_, restarted)| *restarted == message));
                if let Some((data, _)) = icon {
                    add(&data);
                }
            }
        }
        DefWindowProcW(window, message, wparam, lparam)
    }

    unsafe fn add(data: &NOTIFYICONDATAW) {
        let mut data = *data;
        data.uFlags = NIF_ICON | NIF_TIP | NIF_MESSAGE | NIF_SHOWTIP;
        let added = Shell_NotifyIconW(NIM_ADD, &data) != 0;
        data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
        Shell_NotifyIconW(NIM_SETVERSION, &data);
        IN_TRAY.store(added, Ordering::SeqCst);
    }

    /// The icon's right-click menu.
    unsafe fn menu(window: HWND) {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return;
        }
        let name = crate::model::APP_NAME;
        AppendMenuW(menu, MF_STRING, 1, wide(&format!("Open {name}")).as_ptr());
        AppendMenuW(menu, MF_STRING, 2, wide(&format!("Quit {name}")).as_ptr());
        SetMenuDefaultItem(menu, 1, 0);
        let mut at = POINT { x: 0, y: 0 };
        GetCursorPos(&mut at);
        // Without this the menu stays open after a click elsewhere.
        SetForegroundWindow(window);
        let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON, at.x, at.y, 0, window, std::ptr::null());
        PostMessageW(window, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match chosen {
            1 => choose(Choice::Open),
            2 => choose(Choice::Quit),
            _ => {}
        }
    }

    /// ByteBoost's own main window.
    unsafe fn main_window() -> HWND {
        unsafe extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            let mut title = [0u16; 64];
            let length = GetWindowTextW(window, title.as_mut_ptr(), title.len() as i32).max(0) as usize;
            if process == std::process::id() && String::from_utf16_lossy(&title[..length]) == crate::model::APP_NAME {
                *(found as *mut HWND) = window;
                return 0; // stop
            }
            1
        }
        let mut found: HWND = std::ptr::null_mut();
        EnumWindows(Some(visit), &mut found as *mut HWND as LPARAM);
        found
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Copies text into a fixed-size UTF-16 field, cutting it to fit.
    fn fill(target: &mut [u16], text: &str) {
        let units: Vec<u16> = text.encode_utf16().take(target.len() - 1).collect();
        target[..units.len()].copy_from_slice(&units);
        target[units.len()] = 0;
    }

    pub fn run(tip: &str, receiver: Receiver<Message>) {
        unsafe {
            let instance = GetModuleHandleW(std::ptr::null());
            let class = wide("ByteBoostNotifications");
            let window_class = WNDCLASSW {
                lpfnWndProc: Some(answer),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&window_class);
            // Never shown. Not a message-only window: those miss Explorer restarts and shutdowns.
            let window = CreateWindowExW(WS_EX_TOOLWINDOW, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), instance, std::ptr::null());
            if window.is_null() {
                return;
            }
            // The exe's own icon (resource 1, embedded by build.rs), else the Windows default.
            let mut icon = LoadIconW(instance, 1 as _);
            if icon.is_null() {
                icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            }
            let mut data: NOTIFYICONDATAW = std::mem::zeroed();
            data.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            data.hWnd = window;
            data.uID = 1;
            data.uCallbackMessage = FROM_ICON;
            data.hIcon = icon;
            fill(&mut data.szTip, tip);
            let restarted = RegisterWindowMessageW(wide("TaskbarCreated").as_ptr());
            ICON.set(Some((data, restarted)));
            add(&data);

            std::thread::spawn(|| keep_going());
            loop {
                let mut msg: MSG = std::mem::zeroed();
                while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                match receiver.recv_timeout(Duration::from_millis(200)) {
                    Ok(Message::Show(notice)) => show(&mut data, &notice),
                    Ok(Message::Quit) | Err(RecvTimeoutError::Disconnected) => break,
                    Err(RecvTimeoutError::Timeout) => {}
                }
            }
            IN_TRAY.store(false, Ordering::SeqCst);
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyWindow(window);
        }
    }

    /// Wakes the put-away main window. On its own thread, as the icon's open menu holds the other.
    unsafe fn keep_going() {
        let mut main: HWND = std::ptr::null_mut();
        // Whether the window has really gone from the screen yet.
        let mut gone = false;
        let mut woken = std::time::Instant::now();
        loop {
            let hidden = HIDDEN.load(Ordering::SeqCst);
            if hidden {
                if main.is_null() {
                    main = main_window();
                }
                if IsWindowVisible(main) == 0 {
                    gone = true;
                } else if gone {
                    // Starting ByteBoost again brought the window back.
                    choose(Choice::Open);
                }
                // After a second without an answer, try again.
                if !WAKING.swap(true, Ordering::SeqCst) || woken.elapsed() > Duration::from_secs(1) {
                    woken = std::time::Instant::now();
                    PostMessageW(main, WM_PAINT, 0, 0);
                }
            } else {
                main = std::ptr::null_mut();
                gone = false;
            }
            let form = hidden && BUSY.load(Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(if form && in_use() { 15 } else if form { 50 } else { 200 }));
        }
    }

    /// Whether the mouse or keyboard was used just now.
    unsafe fn in_use() -> bool {
        use windows_sys::Win32::System::SystemInformation::GetTickCount;
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
        let mut last = LASTINPUTINFO { cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
        GetLastInputInfo(&mut last) != 0 && GetTickCount().wrapping_sub(last.dwTime) < 500
    }

    unsafe fn show(data: &mut NOTIFYICONDATAW, notice: &Notice) {
        data.uFlags = NIF_ICON | NIF_TIP | NIF_SHOWTIP | NIF_INFO;
        fill(&mut data.szInfoTitle, &notice.title);
        fill(&mut data.szInfo, &notice.body);
        data.dwInfoFlags = if notice.error { NIIF_ERROR } else { NIIF_INFO } | if notice.sound { 0 } else { NIIF_NOSOUND };
        Shell_NotifyIconW(NIM_MODIFY, data);
    }
}

#[cfg(not(windows))]
mod platform {
    use super::Message;
    use std::process::{Command, Stdio};
    use std::sync::mpsc::Receiver;

    pub fn run(tip: &str, receiver: Receiver<Message>) {
        while let Ok(message) = receiver.recv() {
            match message {
                Message::Quit => break,
                #[cfg(target_os = "macos")]
                Message::Show(notice) => {
                    let quote = |text: &str| format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""));
                    let mut script = format!("display notification {} with title {}", quote(&notice.body), quote(&notice.title));
                    if notice.sound {
                        // Failures get the Mac's error sound.
                        script.push_str(if notice.error { " sound name \"Basso\"" } else { " sound name \"default\"" });
                    }
                    let _ = tip;
                    let _ = Command::new("osascript").arg("-e").arg(script).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
                }
                #[cfg(not(target_os = "macos"))]
                Message::Show(notice) => {
                    let mut command = Command::new("notify-send");
                    command.args(["--app-name", tip, "--icon", "byteboost"]);
                    if notice.error {
                        command.args(["--urgency", "critical"]);
                    }
                    if !notice.sound {
                        command.args(["--hint", "boolean:suppress-sound:true"]);
                    }
                    // Missing notify-send just means no pop-up.
                    let _ = command
                        .arg(&notice.title)
                        .arg(&notice.body)
                        .stdin(Stdio::null())
                        .stdout(Stdio::null())
                        .stderr(Stdio::null())
                        .status();
                }
            }
        }
    }
}
