//! Release behaviour: one ByteBoost at a time, and a saved report if it ever crashes.

use std::path::PathBuf;

/// Holds the "ByteBoost is running" marker for as long as the app is open.
pub struct Instance {
    #[cfg(windows)]
    _mutex: windows_sys::Win32::Foundation::HANDLE,
    /// The locked instance file; the lock goes when ByteBoost closes (or crashes).
    #[cfg(not(windows))]
    _lock: Option<std::fs::File>,
}

/// Claims the single-instance marker. Returns None when ByteBoost is already open;
/// that window is brought to the front, unless `quiet`.
pub fn claim(quiet: bool) -> Option<Instance> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
        use windows_sys::Win32::System::Threading::CreateMutexW;
        let name = wide(if cfg!(feature = "test-port") { "Local\\ByteBoost.Test" } else { "Local\\ByteBoost.SingleInstance" });
        let mutex = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
        if !mutex.is_null() && unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
            if !quiet {
                crate::notify::show_running();
            }
            return None;
        }
        Some(Instance { _mutex: mutex })
    }
    #[cfg(not(windows))]
    {
        let folder = crate::model::storage_folder();
        let _ = std::fs::create_dir_all(&folder);
        let Ok(file) = std::fs::OpenOptions::new().create(true).truncate(false).write(true).open(folder.join("instance.lock")) else {
            return Some(Instance { _lock: None }); // can't tell; let it run
        };
        match file.try_lock() {
            Ok(()) => Some(Instance { _lock: Some(file) }),
            Err(std::fs::TryLockError::WouldBlock) => {
                if !quiet {
                    show_running_window();
                }
                None
            }
            Err(_) => Some(Instance { _lock: None }),
        }
    }
}

/// macOS: brings the open ByteBoost to the front.
#[cfg(target_os = "macos")]
fn show_running_window() {
    let script = format!("tell application \"{}\" to activate", crate::model::APP_NAME);
    let _ = std::process::Command::new("osascript").arg("-e").arg(script).stderr(std::process::Stdio::null()).status();
}

/// Raises the open window with wmctrl where it's installed; otherwise says it's open.
#[cfg(all(not(windows), not(target_os = "macos")))]
fn show_running_window() {
    let raised = std::process::Command::new("wmctrl")
        .args(["-F", "-a", crate::model::APP_NAME])
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if !raised {
        let _ = std::process::Command::new("notify-send")
            .args(["--app-name", crate::model::APP_NAME, "--icon", "byteboost", crate::model::APP_NAME, "ByteBoost is already open."])
            .stderr(std::process::Stdio::null())
            .status();
    }
}

#[cfg(windows)]
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Where crash reports are kept.
pub fn crash_folder() -> PathBuf {
    crate::model::storage_folder().join("crash-reports")
}

/// Saves a report whenever ByteBoost hits a bug it can't recover from, and tells the user
/// where it is if the app has to close.
pub fn install_crash_reporter() {
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let thread_name = thread.name().unwrap_or("unnamed").to_owned();
        let message = info
            .payload()
            .downcast_ref::<&str>()
            .map(|text| text.to_string())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "unknown error".into());
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_default();
        let report = format!(
            "{} {} crash report\nTime: {}\nWindows build: {}\nThread: {thread_name}\nError: {message}\nWhere: {place}\n\nBacktrace:\n{}\n",
            crate::model::APP_NAME,
            env!("CARGO_PKG_VERSION"),
            chrono::Local::now().format("%Y-%m-%d %H:%M:%S %z"),
            std::env::consts::ARCH,
            std::backtrace::Backtrace::force_capture(),
        );
        let folder = crash_folder();
        let file = folder.join(format!("crash-{}.txt", chrono::Local::now().format("%Y%m%d-%H%M%S")));
        let saved = std::fs::create_dir_all(&folder).and_then(|_| std::fs::write(&file, &report)).is_ok();
        previous(info);
        // A crash on the window's own thread closes the app: say so instead of vanishing.
        if thread_name == "main" {
            let where_saved = if saved { format!("A report was saved to:\n{}", file.display()) } else { "The crash report couldn't be saved.".into() };
            show_error(&format!("{} hit a problem and has to close.\n\nYour downloads are saved and will continue next time.\n\n{where_saved}", crate::model::APP_NAME));
        }
    }));
}

/// A plain Windows message box (used when the app can't show its own window).
pub fn show_error(text: &str) {
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let (text, title) = (wide(text), wide(crate::model::APP_NAME));
        MessageBoxW(std::ptr::null_mut(), text.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
    #[cfg(target_os = "macos")]
    {
        eprintln!("{text}");
        let quote = |value: &str| format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
        let script = format!("display alert {} message {} as critical", quote(crate::model::APP_NAME), quote(text));
        let _ = std::process::Command::new("osascript").arg("-e").arg(script).stderr(std::process::Stdio::null()).status();
    }
    #[cfg(all(not(windows), not(target_os = "macos")))]
    {
        eprintln!("{text}");
        // Desktop dialog tools found on GNOME (zenity) and KDE (kdialog).
        let title = crate::model::APP_NAME;
        let shown = std::process::Command::new("zenity")
            .args(["--error", "--title", title, "--no-wrap", "--text"])
            .arg(text)
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if !shown {
            let _ = std::process::Command::new("kdialog").args(["--title", title, "--error"]).arg(text).stderr(std::process::Stdio::null()).status();
        }
    }
}
