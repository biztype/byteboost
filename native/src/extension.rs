//! Keeps the browser extension's folder at the app's own version.
//!
//! An update from inside the app replaces only the program, so it carries the extension along
//! and refreshes the folder beside it. The extension then loads the new files by itself
//! (extension/update.js).

use std::path::Path;

macro_rules! files {
    ($($name:literal),* $(,)?) => { &[$(($name, include_bytes!(concat!("../../extension/", $name)))),*] };
}

/// Every file of the extension. The manifest is last: its version tells the extension that the
/// other files are ready.
const FILES: &[(&str, &[u8])] = files![
    "INSTALL.txt",
    "background.js",
    "content.js",
    "icons/128.png",
    "icons/16.png",
    "icons/32.png",
    "icons/48.png",
    "instagram.js",
    "media.js",
    "mega.js",
    "parcel.js",
    "popup.css",
    "popup.html",
    "popup.js",
    "update.js",
    "manifest.json",
];

fn version(manifest: &[u8]) -> Option<Vec<u32>> {
    let manifest: serde_json::Value = serde_json::from_slice(manifest).ok()?;
    manifest["version"].as_str()?.split('.').map(|part| part.parse().ok()).collect()
}

/// Brings an older extension in this folder up to date. True when it did.
pub fn refresh(folder: &Path) -> std::io::Result<bool> {
    let there = version(&std::fs::read(folder.join("manifest.json"))?);
    let ours = version(FILES[FILES.len() - 1].1);
    if there.is_none() || there >= ours {
        return Ok(false);
    }
    for (name, bytes) in FILES {
        let file = folder.join(name);
        if let Some(parent) = file.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(file, bytes)?;
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn carries_every_file_of_the_extension() {
        fn list(folder: &Path, under: &str, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(folder).unwrap().map(Result::unwrap) {
                let name = format!("{under}{}", entry.file_name().to_string_lossy());
                if entry.path().is_dir() {
                    list(&entry.path(), &format!("{name}/"), found);
                } else {
                    found.push(name);
                }
            }
        }
        let mut found = Vec::new();
        list(&Path::new(env!("CARGO_MANIFEST_DIR")).join("../extension"), "", &mut found);
        let mut carried: Vec<String> = FILES.iter().map(|(name, _)| name.to_string()).collect();
        found.sort();
        carried.sort();
        assert_eq!(found, carried);
        assert_eq!(FILES[FILES.len() - 1].0, "manifest.json");
    }

    #[test]
    fn refreshes_only_an_older_extension() {
        let folder = tempfile::tempdir().unwrap();
        let manifest = folder.path().join("manifest.json");
        assert!(refresh(folder.path()).is_err(), "no extension there");
        for (version, refreshed) in [("99.0.0", false), ("1.0.4", true), (env!("CARGO_PKG_VERSION"), false)] {
            std::fs::write(&manifest, format!(r#"{{"version":"{version}"}}"#)).unwrap();
            assert_eq!(refresh(folder.path()).unwrap(), refreshed, "{version}");
        }
        assert!(folder.path().join("icons/16.png").is_file());
    }
}
