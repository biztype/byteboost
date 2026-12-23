//! Lets the browser extension start ByteBoost when it is closed.
//!
//! Browsers let an extension start one program that registered itself for that extension
//! ("native messaging"). ByteBoost registers for its own extension only. When the browser runs
//! it this way it starts the app out of sight, says so, and ends; downloads then arrive through
//! `bridge.rs` as usual.

use std::ffi::OsString;

/// The name the extension asks for; also in extension/parcel.js and installer/ByteBoost.iss.
const HOST: &str = "tech.biztype.byteboost";
const FIREFOX_ID: &str = "byteboost@byteboost.app";

/// Whether a browser ran this program for the extension. Chrome passes the extension's address,
/// Firefox the registration file and the extension's name.
pub fn from_browser(args: &[OsString]) -> bool {
    let first = args.first().and_then(|arg| arg.to_str()).unwrap_or_default();
    first.starts_with("chrome-extension://") || args.get(1).is_some_and(|arg| arg == FIREFOX_ID)
}

/// Starts the app out of sight and answers the browser.
pub fn answer() -> std::io::Result<()> {
    use std::io::Write;
    let started = start();
    let reply = format!(r#"{{"ok":{}}}"#, started.is_ok());
    let mut out = std::io::stdout();
    out.write_all(&(reply.len() as u32).to_ne_bytes())?;
    out.write_all(reply.as_bytes())?;
    out.flush()?;
    started
}

#[cfg(windows)]
fn start() -> std::io::Result<()> {
    use std::os::windows::process::CommandExt;
    use std::process::{Command, Stdio};
    use windows_sys::Win32::Foundation::{SetHandleInformation, HANDLE_FLAG_INHERIT};
    use windows_sys::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE};
    use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, DETACHED_PROCESS};
    // The app must not hold on to the browser's pipes, nor be closed along with this helper.
    for name in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
        unsafe { SetHandleInformation(GetStdHandle(name), HANDLE_FLAG_INHERIT, 0) };
    }
    let program = std::env::current_exe()?;
    let run = |flags| {
        Command::new(&program)
            .arg("--hidden")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(flags)
            .spawn()
    };
    run(DETACHED_PROCESS | CREATE_BREAKAWAY_FROM_JOB).or_else(|_| run(DETACHED_PROCESS)).map(|_| ())
}

#[cfg(not(windows))]
fn start() -> std::io::Result<()> {
    Err(std::io::ErrorKind::Unsupported.into())
}

/// Tells the browsers which program the extension may start (Windows).
pub fn register(extension: &std::path::Path) {
    if !cfg!(windows) {
        return;
    }
    let Ok(program) = std::env::current_exe() else { return };
    let storage = crate::model::storage_folder();
    // Chrome names an unpacked extension after its folder, exactly as written.
    let mut folders = vec![extension.display().to_string()];
    if let Ok(real) = extension.canonicalize() {
        folders.push(real.display().to_string().trim_start_matches(r"\\?\").to_owned());
    }
    folders.dedup();
    let origins: Vec<String> = folders.iter().map(|folder| format!("chrome-extension://{}/", extension_id(folder))).collect();
    let about = |key: &str, allowed: Vec<String>| {
        serde_json::json!({ "name": HOST, "description": "Starts ByteBoost", "path": program, "type": "stdio", key: allowed }).to_string()
    };
    for (file, text, browsers) in [
        ("browser-start.json", about("allowed_origins", origins), &["Google\\Chrome", "Microsoft\\Edge", "BraveSoftware\\Brave-Browser", "Chromium", "Vivaldi", "Opera Software"][..]),
        ("browser-start-firefox.json", about("allowed_extensions", vec![FIREFOX_ID.into()]), &["Mozilla"][..]),
    ] {
        let file = storage.join(file);
        if std::fs::read_to_string(&file).ok().as_deref() != Some(&text) && std::fs::write(&file, text).is_err() {
            continue;
        }
        for browser in browsers {
            set_registration(&format!("Software\\{browser}\\NativeMessagingHosts\\{HOST}"), &file.display().to_string());
        }
    }
}

#[cfg(windows)]
fn set_registration(key: &str, value: &str) {
    use windows_sys::Win32::System::Registry::{RegSetKeyValueW, HKEY_CURRENT_USER, REG_SZ};
    let wide = |text: &str| text.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (key, value) = (wide(key), wide(value));
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), std::ptr::null(), REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) };
}

#[cfg(not(windows))]
fn set_registration(_: &str, _: &str) {}

/// Chrome's name for an extension loaded from this folder: the start of the folder's
/// SHA-256, written with the letters a to p.
fn extension_id(folder: &str) -> String {
    let bytes: Vec<u8> = folder.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let hash = ring::digest::digest(&ring::digest::SHA256, &bytes);
    hash.as_ref()[..16].iter().flat_map(|byte| [byte >> 4, byte & 15]).map(|half| (b'a' + half) as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_an_extension_like_chrome_does() {
        // Taken from Chrome itself.
        assert_eq!(extension_id(r"C:\Users\Admin\AppData\Local\Programs\ByteBoost\extension"), "hgoomoleghjkmlbcdmnclpkmggihnfin");
    }

    #[test]
    fn knows_when_a_browser_started_it() {
        let args = |list: &[&str]| list.iter().map(OsString::from).collect::<Vec<_>>();
        assert!(from_browser(&args(&["chrome-extension://abc/", "--parent-window=0"])));
        assert!(from_browser(&args(&["C:\\x.json", FIREFOX_ID])));
        assert!(!from_browser(&args(&[])));
        assert!(!from_browser(&args(&["--minimized"])));
    }
}
