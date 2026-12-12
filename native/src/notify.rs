//! Desktop notifications when a download finishes or fails: on Windows ByteBoost's tray
//! icon shows a pop-up (with the Windows sound); on Linux they go to the desktop's
//! notification service through notify-send; on macOS to Notification Center.
//!
//! The tray icon lives on its own thread with a hidden message window, so notifications work
//! even while the main window is minimised.

use std::sync::mpsc::{self, Sender};
use std::thread::JoinHandle;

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
    use super::{Message, Notice};
    use std::sync::mpsc::{Receiver, RecvTimeoutError};
    use std::time::Duration;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_ICON, NIF_INFO, NIF_TIP, NIIF_ERROR, NIIF_INFO, NIIF_NOSOUND, NIM_ADD, NIM_DELETE, NIM_MODIFY,
        NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, LoadIconW, PeekMessageW, RegisterClassW,
        TranslateMessage, HWND_MESSAGE, IDI_APPLICATION, MSG, PM_REMOVE, WNDCLASSW,
    };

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
                lpfnWndProc: Some(DefWindowProcW),
                hInstance: instance,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&window_class);
            let window = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, std::ptr::null_mut(), instance, std::ptr::null());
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
            data.uFlags = NIF_ICON | NIF_TIP;
            data.hIcon = icon;
            fill(&mut data.szTip, tip);
            Shell_NotifyIconW(NIM_ADD, &data);
            data.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            Shell_NotifyIconW(NIM_SETVERSION, &data);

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
            Shell_NotifyIconW(NIM_DELETE, &data);
            DestroyWindow(window);
        }
    }

    unsafe fn show(data: &mut NOTIFYICONDATAW, notice: &Notice) {
        data.uFlags = NIF_ICON | NIF_TIP | NIF_INFO;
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
