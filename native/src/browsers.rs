//! Finds the installed browsers the extension can be added to, and opens them.
//!
//! Browsers do not let another program add an extension, and they ignore their extensions
//! page when it is passed on the command line (Chrome, Edge and Brave open a new tab
//! instead). So the app opens the browser and lists the steps, with what to paste.

use std::path::{Path, PathBuf};

pub struct Browser {
    pub name: &'static str,
    /// The browser's own extensions page.
    pub page: &'static str,
    program: PathBuf,
}

/// Name, extensions page, Windows path, macOS app, Linux commands.
type Known = (&'static str, &'static str, &'static str, &'static str, &'static [&'static str]);

const KNOWN: [Known; 5] = [
    ("Chrome", "chrome://extensions", "Google/Chrome/Application/chrome.exe", "Google Chrome", &["google-chrome", "google-chrome-stable", "chromium", "chromium-browser"]),
    ("Edge", "edge://extensions", "Microsoft/Edge/Application/msedge.exe", "Microsoft Edge", &["microsoft-edge", "microsoft-edge-stable"]),
    ("Brave", "brave://extensions", "BraveSoftware/Brave-Browser/Application/brave.exe", "Brave Browser", &["brave-browser", "brave"]),
    ("Opera", "opera://extensions", "Programs/Opera/opera.exe", "Opera", &["opera"]),
    ("Vivaldi", "vivaldi://extensions", "Vivaldi/Application/vivaldi.exe", "Vivaldi", &["vivaldi", "vivaldi-stable"]),
];

/// The known browser with this name, as the extension reports it.
pub fn known(name: &str) -> Option<&'static str> {
    KNOWN.iter().map(|known| known.0).find(|known| *known == name)
}

/// The browsers found on this computer.
pub fn installed() -> Vec<Browser> {
    let folders: Vec<PathBuf> = if cfg!(windows) {
        ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"].iter().filter_map(std::env::var_os).map(PathBuf::from).collect()
    } else if cfg!(target_os = "macos") {
        vec!["/Applications".into()]
    } else {
        std::env::var_os("PATH").map(|path| std::env::split_paths(&path).collect()).unwrap_or_default()
    };
    find(&folders)
}

fn find(folders: &[PathBuf]) -> Vec<Browser> {
    KNOWN
        .iter()
        .filter_map(|&(name, page, windows, mac, linux)| {
            let places: Vec<String> = if cfg!(windows) {
                vec![windows.into()]
            } else if cfg!(target_os = "macos") {
                vec![format!("{mac}.app")]
            } else {
                linux.iter().map(|command| (*command).to_owned()).collect()
            };
            let program = places.iter().flat_map(|place| folders.iter().map(move |folder| folder.join(place))).find(|path| path.exists())?;
            Some(Browser { name, page, program })
        })
        .collect()
}

impl Browser {
    pub fn open(&self) -> std::io::Result<()> {
        start(&self.program)
    }
}

fn start(program: &Path) -> std::io::Result<()> {
    let mut command = if cfg!(target_os = "macos") {
        let mut open = std::process::Command::new("open");
        open.arg("-a").arg(program);
        open
    } else {
        std::process::Command::new(program)
    };
    let mut child = command.spawn()?;
    // Wait elsewhere, so a finished browser process is not left behind on Linux.
    std::thread::spawn(move || child.wait());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_only_browsers_that_are_installed() {
        let folder = tempfile::tempdir().unwrap();
        let folders = [folder.path().to_path_buf()];
        assert!(find(&folders).is_empty());
        let (_, _, windows, mac, linux) = KNOWN[1];
        let program = folder.path().join(if cfg!(windows) { windows.to_owned() } else if cfg!(target_os = "macos") { format!("{mac}.app") } else { linux[0].to_owned() });
        std::fs::create_dir_all(program.parent().unwrap()).unwrap();
        std::fs::write(&program, b"").unwrap();
        let found = find(&folders);
        assert_eq!(found.iter().map(|b| (b.name, b.page)).collect::<Vec<_>>(), [("Edge", "edge://extensions")]);
    }
}
