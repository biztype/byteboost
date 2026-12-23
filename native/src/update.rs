//! Keeping ByteBoost and yt-dlp current.
//!
//! yt-dlp updates itself (`yt-dlp -U`); YouTube changes often enough that an old copy stops
//! working. ByteBoost checks the latest GitHub release of the repository set in Settings,
//! downloads its .exe and swaps it in after ByteBoost closes. That happens by itself while
//! ByteBoost waits by the clock with nothing to do, or when its window is closed.

use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Where ByteBoost is published; used unless Settings names another repository.
pub const OFFICIAL_REPOSITORY: &str = "biztype/byteboost";

pub fn repository(setting: &str) -> &str {
    if setting.trim().is_empty() { OFFICIAL_REPOSITORY } else { setting }
}

/// Where GitHub answers. Only test builds can be pointed elsewhere.
pub fn api() -> String {
    #[cfg(debug_assertions)]
    if let Ok(api) = std::env::var("BYTEBOOST_TEST_GITHUB") {
        return api;
    }
    "https://api.github.com".into()
}

/// A version like "0.2.10" or "v0.2.10" as numbers, for comparing.
pub fn version_parts(text: &str) -> Vec<u64> {
    text.trim()
        .trim_start_matches(['v', 'V'])
        .split(['.', '-', '+'])
        .take(3)
        .map(|part| part.parse().unwrap_or(0))
        .collect()
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    let (mut a, mut b) = (version_parts(candidate), version_parts(current));
    a.resize(3, 0);
    b.resize(3, 0);
    a > b
}

#[derive(Debug, Clone, PartialEq)]
pub struct Release {
    pub version: String,
    pub download: String,
    /// The file's SHA-256 as GitHub lists it, when it does.
    pub sha256: Option<String>,
    pub notes: String,
    pub page: String,
}

#[derive(Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    body: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    /// "sha256:<hex>"
    #[serde(default)]
    digest: Option<String>,
}

/// The newest release of `repository` ("owner/name") if it's newer than `current`.
/// `api` is normally https://api.github.com (tests point it at a local server).
pub fn check(api: &str, repository: &str, current: &str) -> Result<Option<Release>, String> {
    let repository = repository.trim().trim_start_matches("https://github.com/").trim_matches('/');
    if repository.split('/').filter(|part| !part.is_empty()).count() != 2 {
        return Err("Set the GitHub repository (owner/name) that publishes ByteBoost releases.".into());
    }
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent(crate::model::DEFAULT_USER_AGENT).build();
    let response = match agent.get(&format!("{api}/repos/{repository}/releases/latest")).set("Accept", "application/vnd.github+json").call() {
        Ok(response) => response,
        Err(ureq::Error::Status(404, _)) => return Err("That repository has no published releases yet.".into()),
        // GitHub answers 60 of these questions an hour per internet connection, which an office
        // shares. Its ordinary pages have no such limit.
        Err(ureq::Error::Status(403 | 429, _)) => return check_page(if api == "https://api.github.com" { "https://github.com" } else { api }, repository, current),
        Err(ureq::Error::Status(code, _)) => return Err(format!("Couldn't check for updates: GitHub answered {code}. ByteBoost tries again later.")),
        Err(_) => return Err("Couldn't reach GitHub to check for updates. Is the internet working?".into()),
    };
    let text = response.into_string().map_err(|error| format!("Couldn't read GitHub's reply: {error}"))?;
    let release: GithubRelease = serde_json::from_str(&text).map_err(|error| format!("Unexpected reply from GitHub: {error}"))?;
    if !is_newer(&release.tag_name, current) {
        return Ok(None);
    }
    // macOS apps are replaced by downloading the new .dmg, so the release page is enough.
    let (download, sha256) = if cfg!(target_os = "macos") {
        (release.html_url.clone(), None)
    } else {
        let asset = release
            .assets
            .iter()
            .find(|asset| asset_for_this_system(&asset.name))
            .ok_or_else(|| format!("Release {} has no {} to install.", release.tag_name, if cfg!(windows) { ".exe" } else { "Linux build" }))?;
        let sha256 = asset.digest.as_deref().and_then(|digest| digest.strip_prefix("sha256:")).map(str::to_ascii_lowercase);
        (asset.browser_download_url.clone(), sha256)
    };
    Ok(Some(Release {
        version: release.tag_name.trim_start_matches(['v', 'V']).to_owned(),
        download,
        sha256,
        notes: release.body,
        page: release.html_url,
    }))
}

/// The same from the release page, which leads to the newest version, and the list of checksums
/// published with it.
fn check_page(site: &str, repository: &str, current: &str) -> Result<Option<Release>, String> {
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent(crate::model::DEFAULT_USER_AGENT).redirects(0).build();
    let busy = |_: ureq::Error| "GitHub is busy. ByteBoost checks for updates again later.".to_owned();
    let latest = agent.get(&format!("{site}/{repository}/releases/latest")).call().map_err(busy)?;
    let page = latest.header("Location").unwrap_or_default().to_owned();
    let Some((_, tag)) = page.rsplit_once("/releases/tag/") else {
        return Err("That repository has no published releases yet.".into());
    };
    if !is_newer(tag, current) {
        return Ok(None);
    }
    let version = tag.trim_start_matches(['v', 'V']).to_owned();
    if cfg!(target_os = "macos") {
        return Ok(Some(Release { version, download: page.clone(), sha256: None, notes: String::new(), page }));
    }
    let files = format!("{site}/{repository}/releases/download/{tag}");
    let list = if cfg!(windows) { "SHA256SUMS.txt" } else { "SHA256SUMS-linux.txt" };
    let agent = ureq::AgentBuilder::new().timeout(Duration::from_secs(20)).user_agent(crate::model::DEFAULT_USER_AGENT).build();
    let sums = agent.get(&format!("{files}/{list}")).call().map_err(busy)?.into_string().map_err(|error| format!("Couldn't read GitHub's reply: {error}"))?;
    let (sum, name) = sums
        .lines()
        .filter_map(|line| line.split_once(char::is_whitespace))
        .map(|(sum, name)| (sum, name.trim().trim_start_matches('*')))
        .find(|(sum, name)| sum.len() == 64 && asset_for_this_system(name))
        .ok_or_else(|| format!("Release {tag} has nothing to install for this system."))?;
    Ok(Some(Release { version, download: format!("{files}/{name}"), sha256: Some(sum.to_ascii_lowercase()), notes: String::new(), page }))
}

/// The release file for this system: ByteBoost.exe on Windows, ByteBoost-linux-x86_64 on Linux.
fn asset_for_this_system(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    if cfg!(windows) {
        name == "byteboost.exe"
    } else {
        name.contains("linux") && name.contains(std::env::consts::ARCH) && !name.ends_with(".tar.gz") && !name.ends_with(".zip")
    }
}

/// Downloads the new exe next to the library and prepares a helper that swaps it in once
/// ByteBoost has closed, then starts the new version. Returns the helper to run.
pub fn prepare(release: &Release, storage: &Path, current_exe: &Path) -> Result<PathBuf, String> {
    // Find out now, not after closing, that the program can't be replaced.
    let place = current_exe.parent().ok_or("Couldn't find ByteBoost's folder.")?;
    tempfile::tempfile_in(place).map_err(|error| format!("ByteBoost can't change its folder {}: {error}", place.display()))?;
    let folder = storage.join("update");
    std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
    let new_exe = folder.join(if cfg!(windows) { "ByteBoost-new.exe" } else { "ByteBoost-new" });
    let response = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(600))
        .user_agent(crate::model::DEFAULT_USER_AGENT)
        .build()
        .get(&release.download)
        .call()
        .map_err(|error| format!("Couldn't download the update: {error}"))?;
    let mut file = std::fs::File::create(&new_exe).map_err(|e| e.to_string())?;
    std::io::copy(&mut response.into_reader(), &mut file).map_err(|e| format!("Couldn't save the update: {e}"))?;
    drop(file);
    let size = std::fs::metadata(&new_exe).map(|m| m.len()).unwrap_or(0);
    if size < 100 * 1024 {
        return Err("The downloaded update looks incomplete; nothing was changed.".into());
    }
    if let Some(expected) = &release.sha256 {
        if sha256_of(&new_exe).map_err(|e| format!("Couldn't check the update: {e}"))? != *expected {
            let _ = std::fs::remove_file(&new_exe);
            return Err("The downloaded update doesn't match the published one; nothing was changed.".into());
        }
    }
    #[cfg(not(windows))]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&new_exe, std::fs::Permissions::from_mode(0o755)).map_err(|e| e.to_string())?;
        let helper = folder.join("apply-update.sh");
        let script = format!(
            "#!/bin/sh\n# Waits for ByteBoost to close, swaps in the new version, then starts it.\n\
             while kill -0 {pid} 2>/dev/null; do sleep 1; done\n\
             mv -f '{new}' '{exe}'\n[ \"$1\" = none ] || exec '{exe}' $1\n",
            pid = std::process::id(),
            new = new_exe.display(),
            exe = current_exe.display()
        );
        std::fs::write(&helper, script).map_err(|e| e.to_string())?;
        return Ok(helper);
    }
    #[allow(unreachable_code)]
    let helper = folder.join("apply-update.cmd");
    let script = format!(
        // "timeout" refuses to wait without a console, so ping does. Without the swap the old
        // version starts again.
        "@echo off\r\nchcp 65001 >nul\r\nrem Waits for ByteBoost to close, swaps in the new version, then starts it.\r\n\
         for /l %%i in (1,1,60) do (\r\n  move /y \"{new}\" \"{exe}\" >nul 2>&1 && goto done\r\n  ping -n 2 127.0.0.1 >nul\r\n)\r\n\
         :done\r\nif \"%~1\"==\"none\" exit /b\r\nstart \"\" \"{exe}\" %~1\r\n",
        new = new_exe.display(),
        exe = current_exe.display()
    );
    std::fs::write(&helper, script).map_err(|e| e.to_string())?;
    Ok(helper)
}

fn sha256_of(path: &Path) -> std::io::Result<String> {
    let digest = ring::digest::digest(&ring::digest::SHA256, &std::fs::read(path)?);
    Ok(digest.as_ref().iter().map(|byte| format!("{byte:02x}")).collect())
}

/// How ByteBoost starts again after an update.
#[derive(Clone, Copy, PartialEq)]
pub enum Restart {
    Window,
    /// Out of sight by the clock, as it was.
    Hidden,
    No,
}

/// Runs the helper in the background; ByteBoost should close right after.
pub fn launch(helper: &Path, restart: Restart) -> std::io::Result<()> {
    let mut command = if cfg!(windows) { Command::new("cmd") } else { Command::new("sh") };
    if cfg!(windows) {
        command.arg("/c");
    }
    command.arg(helper);
    match restart {
        Restart::Window => {}
        Restart::Hidden => _ = command.arg("--hidden"),
        Restart::No => _ = command.arg("none"),
    }
    command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    command.spawn().map(|_| ())
}

/// Updates yt-dlp in place; returns what it said, in one line.
pub fn update_ytdlp(ytdlp: &Path) -> Result<String, String> {
    let mut command = Command::new(ytdlp);
    command.arg("-U").stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000);
    }
    let output = command.output().map_err(|error| format!("Couldn't run yt-dlp: {error}"))?;
    let text = String::from_utf8_lossy(&output.stdout).to_string() + &String::from_utf8_lossy(&output.stderr);
    summarise_ytdlp(&text, output.status.success())
}

pub fn summarise_ytdlp(text: &str, ok: bool) -> Result<String, String> {
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    if let Some(line) = lines.iter().find(|l| l.contains("Updated yt-dlp to")) {
        return Ok(line.trim_start_matches("[debug] ").to_owned());
    }
    if let Some(line) = lines.iter().find(|l| l.contains("is up to date")) {
        return Ok((*line).to_owned());
    }
    let last = lines.last().copied().unwrap_or("yt-dlp gave no answer.");
    if ok { Ok(last.to_owned()) } else { Err(last.trim_start_matches("ERROR: ").to_owned()) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn updates_come_from_the_official_repository_unless_changed() {
        assert_eq!(repository("  "), OFFICIAL_REPOSITORY);
        assert_eq!(repository("me/fork"), "me/fork");
        assert_eq!(repository(&crate::model::Settings::default().update_repo), OFFICIAL_REPOSITORY);
    }

    #[test]
    fn refuses_an_update_that_does_not_match_its_checksum() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let download = format!("http://{}/ByteBoost.exe", listener.local_addr().unwrap());
        let program = vec![7u8; 200 * 1024];
        let body = program.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0u8; 2048]);
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
                let _ = stream.write_all(&body);
            }
        });
        let folder = tempfile::tempdir().unwrap();
        let sample = folder.path().join("sample");
        std::fs::write(&sample, &program).unwrap();
        let mut release = Release { version: "9.9.9".into(), download, sha256: Some("00".into()), notes: String::new(), page: String::new() };
        let error = prepare(&release, folder.path(), &folder.path().join("app")).unwrap_err();
        assert!(error.contains("doesn't match"), "{error}");
        assert_eq!(std::fs::read_dir(folder.path().join("update")).unwrap().count(), 0, "the bad file is removed");
        release.sha256 = Some(sha256_of(&sample).unwrap());
        assert!(prepare(&release, folder.path(), &folder.path().join("app")).unwrap().is_file());
    }

    #[test]
    fn compares_versions() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(is_newer("1.0", "0.9.9"));
    }

    #[test]
    fn reads_yt_dlp_update_output() {
        assert_eq!(summarise_ytdlp("Latest version: stable@2026.12.20\nUpdating to stable@2026.12.20 ...\nUpdated yt-dlp to stable@2026.12.20", true).unwrap(), "Updated yt-dlp to stable@2026.12.20");
        assert!(summarise_ytdlp("Current version: stable@2026.12.06\nyt-dlp is up to date (stable@2026.12.06)", true).unwrap().contains("up to date"));
        assert!(summarise_ytdlp("ERROR: Unable to write to C:\\x", false).is_err());
    }

    #[test]
    fn uses_the_release_page_when_github_answers_no_more_questions() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let site = format!("http://{}", listener.local_addr().unwrap());
        let sum = "AB".repeat(32);
        let sums = format!("{}  ByteBoost-0.3.0-Setup.exe\n{sum}  ByteBoost.exe\n{sum}  ByteBoost-linux-{}\n", "00".repeat(32), std::env::consts::ARCH);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buffer = [0u8; 2048];
                let n = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..n]).to_string();
                let (head, body) = if request.starts_with("GET /repos/") {
                    ("403 rate limit exceeded", "")
                } else if request.starts_with("GET /me/byteboost/releases/latest ") {
                    ("302 Found\r\nLocation: https://github.com/me/byteboost/releases/tag/v0.3.0", "")
                } else if request.starts_with("GET /me/byteboost/releases/download/v0.3.0/SHA256SUMS") {
                    ("200 OK", sums.as_str())
                } else {
                    ("302 Found\r\nLocation: https://github.com/me/empty/releases", "")
                };
                let _ = write!(stream, "HTTP/1.1 {head}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let release = check(&site, "me/byteboost", "0.1.0").unwrap().unwrap();
        assert_eq!(release.version, "0.3.0");
        if !cfg!(target_os = "macos") {
            assert!(release.download.starts_with(&format!("{site}/me/byteboost/releases/download/v0.3.0/ByteBoost")), "{}", release.download);
            assert_eq!(release.sha256, Some("ab".repeat(32)));
        }
        assert_eq!(check(&site, "me/byteboost", "0.3.0").unwrap(), None);
        assert!(check(&site, "me/empty", "0.1.0").unwrap_err().contains("no published releases"));
    }

    /// Asks the real GitHub: cargo test asks_the_real -- --ignored
    #[test]
    #[ignore]
    fn asks_the_real_release_page() {
        let release = check_page("https://github.com", OFFICIAL_REPOSITORY, "0.0.1").unwrap().unwrap();
        println!("{release:?}");
        assert!(is_newer(&release.version, "1.0.0"));
        assert!(cfg!(target_os = "macos") || release.sha256.is_some());
    }

    #[test]
    fn finds_a_newer_release_on_github() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let api = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buffer = [0u8; 2048];
                let n = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..n]).to_string();
                let body = if request.contains("/repos/me/byteboost/releases/latest") {
                    r#"{"tag_name":"v0.3.0","body":"Faster","html_url":"https://github.com/me/byteboost/releases/v0.3.0","assets":[{"name":"ByteBoost-1.0.1-Setup.exe","browser_download_url":"https://github.com/me/byteboost/releases/download/v0.3.0/ByteBoost-1.0.1-Setup.exe"},{"name":"ByteBoost-1.0.0-linux-x86_64.tar.gz","browser_download_url":"https://github.com/me/byteboost/releases/download/v0.3.0/ByteBoost-1.0.0-linux-x86_64.tar.gz"},{"name":"ByteBoost.exe","browser_download_url":"https://github.com/me/byteboost/releases/download/v0.3.0/ByteBoost.exe","digest":"sha256:AB12"},{"name":"ByteBoost-linux-x86_64","browser_download_url":"https://github.com/me/byteboost/releases/download/v0.3.0/ByteBoost-linux-x86_64","digest":"sha256:AB12"}]}"#
                } else {
                    ""
                };
                let status = if body.is_empty() { "404 Not Found" } else { "200 OK" };
                let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let release = check(&api, "me/byteboost", "0.1.0").unwrap().unwrap();
        assert_eq!(release.version, "0.3.0");
        // Each system picks its own file: the exe on Windows, the bare program on Linux.
        let expected = if cfg!(windows) {
            "ByteBoost.exe"
        } else if cfg!(target_os = "macos") {
            "releases/v0.3.0"
        } else {
            "ByteBoost-linux-x86_64"
        };
        assert!(release.download.ends_with(expected), "{}", release.download);
        assert_eq!(release.sha256.as_deref(), if cfg!(target_os = "macos") { None } else { Some("ab12") });
        assert_eq!(check(&api, "https://github.com/me/byteboost/", "0.3.0").unwrap(), None);
        assert!(check(&api, "someone/missing", "0.1.0").unwrap_err().contains("no published releases"));
        assert!(check(&api, "", "0.1.0").is_err());
    }
}
