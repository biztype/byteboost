//! Torrents and magnet links through aria2 (https://aria2.github.io), the engine Motrix uses.
//!
//! ByteBoost runs aria2c in the background for each torrent, reads its progress readout, and
//! treats the result like any other download. Seeding stops as soon as the files are complete.

use crate::model::Download;
use crate::transfer::{Progress, TransferError};
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// Whether a link is a torrent: a magnet link or a .torrent file on the web.
pub fn is_torrent(link: &str) -> bool {
    let link = link.trim();
    if link.to_ascii_lowercase().starts_with("magnet:?") {
        return true;
    }
    url::Url::parse(link).is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.path().to_ascii_lowercase().ends_with(".torrent"))
}

/// A name to show until aria2 reports the real one: the magnet's display name if it has one.
pub fn placeholder_name(link: &str) -> String {
    if let Ok(url) = url::Url::parse(link.trim()) {
        if let Some((_, name)) = url.query_pairs().find(|(key, _)| key == "dn") {
            if !name.trim().is_empty() {
                return crate::model::clean_name(name.trim());
            }
        }
        if let Some(last) = url.path_segments().and_then(|mut parts| parts.next_back()).filter(|s| s.ends_with(".torrent")) {
            return crate::model::clean_name(last.trim_end_matches(".torrent"));
        }
    }
    "Torrent".into()
}

/// A magnet link's info hash in hex, which aria2 uses to name the torrent it saves.
pub fn info_hash(link: &str) -> Option<String> {
    let url = url::Url::parse(link.trim()).ok()?;
    url.query_pairs().find_map(|(key, value)| {
        let hash = value.strip_prefix("urn:btih:")?.to_ascii_lowercase();
        (key == "xt" && hash.len() == 40 && hash.chars().all(|c| c.is_ascii_hexdigit())).then_some(hash)
    })
}

/// Below this, a transfer is aria2 fetching the torrent's details, not the files themselves.
const METADATA_SIZE: u64 = 256 * 1024;

pub fn find_aria2() -> Option<PathBuf> {
    crate::video::find("aria2c")
}

/// "12.4MiB" or "980KiB" or "512B" in bytes.
fn size(text: &str) -> Option<u64> {
    let text = text.trim();
    let split = text.find(|c: char| c.is_ascii_alphabetic()).unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let value: f64 = number.parse().ok()?;
    let factor = match unit {
        "" | "B" => 1.0,
        "KiB" => 1024.0,
        "MiB" => 1024.0 * 1024.0,
        "GiB" => 1024.0 * 1024.0 * 1024.0,
        "TiB" => 1024.0_f64.powi(4),
        _ => return None,
    };
    Some((value * factor) as u64)
}

/// Reads aria2's readout, such as "[#2089b0 400KiB/33MiB(1%) CN:4 SD:2 DL:100KiB ETA:5m]".
/// Returns (received, total) when the line carries progress for the main download.
pub fn progress_line(line: &str) -> Option<(u64, u64)> {
    let start = line.find("[#")?;
    let rest = &line[start + 2..];
    let mut words = rest.split_whitespace();
    let _gid = words.next()?;
    let amounts = words.next()?;
    if amounts.starts_with("FileAlloc") || line.contains("[METADATA]") {
        return None;
    }
    let amounts = amounts.split('(').next()?;
    let (done, total) = amounts.split_once('/')?;
    let (done, total) = (size(done)?, size(total)?);
    (total >= METADATA_SIZE).then_some((done, total))
}

/// The arguments ByteBoost runs aria2c with.
pub fn arguments(job: &Download, limit_kib: u64, proxy: &str) -> Vec<String> {
    let mut args: Vec<String> = [
        "--continue=true",
        "--auto-save-interval=5",       // keep the resume record fresh, since pausing stops aria2 abruptly
        "--check-integrity=true",       // on resume, keep pieces already on disk that check out
        "--seed-time=0",                 // stop as soon as the files are complete
        "--bt-save-metadata=true",       // keeps a magnet's .torrent so a resume skips the lookup
        "--bt-remove-unselected-file=true",
        "--summary-interval=1",
        "--show-console-readout=true",
        "--console-log-level=warn",
        "--enable-color=false",
        "--file-allocation=none",
        "--allow-overwrite=false",
        "--auto-file-renaming=true",
        "--follow-torrent=mem",
    ]
    .map(String::from)
    .into();
    args.push(format!("--dir={}", job.folder.display()));
    if limit_kib > 0 {
        args.push(format!("--max-overall-download-limit={limit_kib}K"));
    }
    if !proxy.trim().is_empty() {
        args.push(format!("--all-proxy={}", proxy.trim()));
    }
    // Resuming a magnet: use the torrent aria2 saved last time, so it skips the lookup and
    // carries on from the pieces already on disk.
    let saved = info_hash(&job.url).map(|hash| job.folder.join(format!("{hash}.torrent"))).filter(|path| path.is_file());
    args.push(saved.map(|path| path.display().to_string()).unwrap_or_else(|| job.url.trim().to_owned()));
    args
}

/// The top-level file or folder aria2 saved, from a line of its "Download Results" table:
/// "8fa3b1|OK  |   4.1MiB/s|C:/Users/me/Downloads/Show/S01E01.mkv".
fn saved_from(line: &str, folder: &Path) -> Option<PathBuf> {
    let mut cells = line.split('|');
    let _gid = cells.next()?;
    if cells.next()?.trim() != "OK" {
        return None;
    }
    let path = PathBuf::from(cells.nth(1)?.trim().trim_end_matches(" (...more)"));
    if path.as_os_str().is_empty() || path.to_string_lossy().contains("[MEMORY]") {
        return None;
    }
    // For a torrent with many files, keep its folder rather than its first file.
    let relative = path.strip_prefix(folder).ok()?;
    let first = relative.components().next()?;
    Some(folder.join(first))
}

pub fn classify(message: &str) -> TransferError {
    let text = message.trim();
    let text = if text.is_empty() { "aria2 stopped without saying why." } else { text };
    let lower = text.to_ascii_lowercase();
    if ["no uri", "unrecognized uri", "torrent file is invalid", "failed to parse", "bad magnet"].iter().any(|w| lower.contains(w)) {
        TransferError::Rejected(format!("Torrent: {text}"))
    } else {
        TransferError::Failed(format!("Torrent: {text}"))
    }
}

/// Downloads a torrent with aria2c, reporting progress until it completes or is paused.
pub fn run(job: &Download, aria2: Option<&Path>, limit_kib: u64, proxy: &str, progress: Arc<Progress>) -> Result<PathBuf, TransferError> {
    let Some(aria2) = aria2 else {
        return Err(TransferError::Rejected(
            "Torrents need aria2. Install it with \"winget install aria2.aria2\", then resume this task.".into(),
        ));
    };
    std::fs::create_dir_all(&job.folder)?;
    progress.resumable.store(true, Relaxed);
    let mut command = Command::new(aria2);
    command.args(arguments(job, limit_kib, proxy)).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // no console window
    }
    let mut child = command.spawn().map_err(|error| TransferError::Rejected(format!("Could not start aria2 ({}). {error}", aria2.display())))?;
    // aria2 redraws its readout with carriage returns, so split on those as well as newlines.
    let (sender, lines) = mpsc::channel::<String>();
    let readers: Vec<Box<dyn Read + Send>> = [
        child.stdout.take().map(|out| Box::new(out) as Box<dyn Read + Send>),
        child.stderr.take().map(|err| Box::new(err) as Box<dyn Read + Send>),
    ]
    .into_iter()
    .flatten()
    .collect();
    for reader in readers {
        let sender = sender.clone();
        std::thread::spawn(move || {
            let mut reader = BufReader::new(reader);
            let mut piece = Vec::new();
            while reader.read_until(b'\n', &mut piece).map(|n| n > 0).unwrap_or(false) {
                for part in piece.split(|b| *b == b'\r') {
                    let text = String::from_utf8_lossy(part).trim().to_owned();
                    if !text.is_empty() && sender.send(text).is_err() {
                        return;
                    }
                }
                piece.clear();
            }
        });
    }
    drop(sender);
    let mut saved = None;
    let mut errors = Vec::new();
    loop {
        if progress.cancelled.load(Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(TransferError::Paused);
        }
        match lines.recv_timeout(Duration::from_millis(150)) {
            Ok(line) => {
                if let Some((done, total)) = progress_line(&line) {
                    progress.received.store(done, Relaxed);
                    progress.fresh.store(done, Relaxed);
                    progress.set_total((total > 0).then_some(total));
                } else if let Some(path) = saved_from(&line, &job.folder) {
                    saved = Some(path);
                } else if line.contains("Exception") || line.starts_with("errorCode") || line.contains("ERROR") {
                    errors.push(line);
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait()?;
    match saved {
        Some(path) if status.success() && path.exists() => {
            if let Some(total) = progress.total() {
                progress.received.store(total, Relaxed);
            }
            // The torrent aria2 kept for resuming isn't needed once the files are complete.
            if let Some(hash) = info_hash(&job.url) {
                let _ = std::fs::remove_file(job.folder.join(format!("{hash}.torrent")));
            }
            Ok(path)
        }
        _ => Err(classify(errors.last().map(String::as_str).unwrap_or(""))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, State, TaskOptions};

    #[test]
    fn recognises_torrents_and_reads_progress() {
        assert!(is_torrent("magnet:?xt=urn:btih:abc&dn=Big+Buck+Bunny"));
        assert!(is_torrent("https://example.com/files/ubuntu.iso.torrent"));
        assert!(!is_torrent("https://example.com/files/ubuntu.iso"));
        assert_eq!(placeholder_name("magnet:?xt=urn:btih:abc&dn=Big+Buck+Bunny"), "Big Buck Bunny");
        assert_eq!(placeholder_name("https://e.com/ubuntu.iso.torrent"), "ubuntu.iso");
        assert_eq!(progress_line("[#2089b0 400KiB/33MiB(1%) CN:4 SD:2 DL:100KiB ETA:5m]"), Some((409_600, 34_603_008)));
        assert_eq!(progress_line(" *** [#ab 1.5GiB/2GiB(75%) CN:44 SD:12 DL:3.1MiB ETA:2m40s]"), Some((1_610_612_736, 2_147_483_648)));
        assert_eq!(progress_line("[#ab 0B/0B CN:1 SD:0 DL:0B][METADATA]"), None);
        assert_eq!(progress_line("[#ab 19KiB/19KiB(100%) CN:1 SD:0 DL:0B]"), None, "the torrent's own details aren't the download");
        assert_eq!(info_hash("magnet:?xt=urn:btih:08ADA5A7A6183AAE1E09D831DF6748D566095A10&dn=Sintel").as_deref(), Some("08ada5a7a6183aae1e09d831df6748d566095a10"));
        assert_eq!(info_hash("https://example.com/a.torrent"), None);
        assert_eq!(progress_line("Download Progress Summary"), None);
        let folder = Path::new("C:/Users/me/Downloads");
        assert_eq!(saved_from("8fa3b1|OK  |   4.1MiB/s|C:/Users/me/Downloads/Show/S01E01.mkv", folder), Some(folder.join("Show")));
        assert_eq!(saved_from("8fa3b1|OK  |   4.1MiB/s|C:/Users/me/Downloads/movie.mkv", folder), Some(folder.join("movie.mkv")));
        assert_eq!(saved_from("8fa3b1|ERR |   0B/s|C:/Users/me/Downloads/movie.mkv", folder), None);
    }

    fn job(folder: &Path) -> Download {
        Download {
            id: 7,
            queue: 0,
            url: "magnet:?xt=urn:btih:abc&dn=movie".into(),
            name: "movie".into(),
            folder: folder.into(),
            category: Category::Media,
            state: State::Downloading,
            received: 0,
            total: None,
            note: String::new(),
            saved_file: None,
            bytes_per_second: 0.0,
            options: TaskOptions::default(),
            created: 0,
            finished: None,
            scan: None,
        }
    }

    #[test]
    fn explains_how_to_get_aria2_when_missing() {
        let dir = tempfile::tempdir().unwrap();
        let error = run(&job(dir.path()), None, 0, "", Arc::new(Progress::new())).unwrap_err();
        assert!(matches!(error, TransferError::Rejected(message) if message.contains("winget install aria2.aria2")));
        let args = arguments(&job(dir.path()), 300, "http://127.0.0.1:8080");
        assert!(args.contains(&"--seed-time=0".to_owned()));
        assert!(args.contains(&"--max-overall-download-limit=300K".to_owned()));
        assert!(args.contains(&"--all-proxy=http://127.0.0.1:8080".to_owned()));
        assert_eq!(args.last().unwrap(), "magnet:?xt=urn:btih:abc&dn=movie");
        // On resume the torrent saved by the first run is used instead of the magnet.
        let mut resumed = job(dir.path());
        resumed.url = "magnet:?xt=urn:btih:08ada5a7a6183aae1e09d831df6748d566095a10&dn=Sintel".into();
        let saved = dir.path().join("08ada5a7a6183aae1e09d831df6748d566095a10.torrent");
        std::fs::write(&saved, b"d4:infoe").unwrap();
        assert_eq!(arguments(&resumed, 0, "").last().unwrap(), &saved.display().to_string());
    }

    /// Runs a stand-in for aria2c that prints a readout and a results table, then exits.
    #[cfg(windows)]
    #[test]
    fn runs_aria2_and_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("movie.mkv"), vec![0u8; 10]).unwrap();
        let fake = dir.path().join("fake-aria2c.cmd");
        std::fs::write(
            &fake,
            format!(
                "@echo off\r\necho [#ab 0B/0B CN:1 SD:0 DL:0B][METADATA]\r\necho [#cd 5MiB/10MiB(50%) CN:8 SD:4 DL:1MiB ETA:5s]\r\necho [#cd 10MiB/10MiB(100%) CN:0 SD:0 DL:0B]\r\necho Download Results:\r\necho cd^|OK  ^|   1.0MiB/s^|{}\r\nexit /b 0\r\n",
                dir.path().join("movie.mkv").display()
            ),
        )
        .unwrap();
        let progress = Arc::new(Progress::new());
        let saved = run(&job(dir.path()), Some(&fake), 0, "", progress.clone()).unwrap();
        assert_eq!(saved, dir.path().join("movie.mkv"));
        assert_eq!(progress.received.load(Relaxed), 10 * 1024 * 1024);
        assert_eq!(progress.total(), Some(10 * 1024 * 1024));
    }

    /// Downloads a real torrent through ByteBoost's aria2 path (needs the network and aria2):
    /// PARCEL_REAL_TORRENT=<magnet> PARCEL_REAL_DIR=<folder> [PARCEL_REAL_PAUSE=<bytes>]
    /// cargo test real_torrent -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_torrent() {
        let mut task = job(Path::new(&std::env::var("PARCEL_REAL_DIR").unwrap()));
        task.url = std::env::var("PARCEL_REAL_TORRENT").unwrap();
        let aria2 = find_aria2();
        println!("aria2: {aria2:?}");
        let watch = |progress: Arc<Progress>, stop_at: Option<u64>, done: Arc<std::sync::atomic::AtomicBool>| {
            std::thread::spawn(move || {
                let started = std::time::Instant::now();
                loop {
                    std::thread::sleep(Duration::from_secs(2));
                    let received = progress.received.load(Relaxed);
                    println!("  {:>4}s progress: {received} of {:?}", started.elapsed().as_secs(), progress.total());
                    if stop_at.is_some_and(|limit| received >= limit) {
                        progress.cancelled.store(true, Relaxed);
                    }
                    if progress.cancelled.load(Relaxed) || done.load(Relaxed) {
                        break;
                    }
                }
            })
        };
        if let Some(pause) = std::env::var("PARCEL_REAL_PAUSE").ok().and_then(|v| v.parse().ok()) {
            let progress = Arc::new(Progress::new());
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let watcher = watch(progress.clone(), Some(pause), done.clone());
            let first = run(&task, aria2.as_deref(), 0, "", progress.clone());
            done.store(true, Relaxed);
            watcher.join().unwrap();
            println!("paused: {first:?} at {} bytes", progress.received.load(Relaxed));
            assert!(matches!(first, Err(TransferError::Paused)), "{first:?}");
        }
        let progress = Arc::new(Progress::new());
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watcher = watch(progress.clone(), None, done.clone());
        let started = std::time::Instant::now();
        let outcome = run(&task, aria2.as_deref(), 0, "", progress.clone());
        done.store(true, Relaxed);
        let _ = watcher.join();
        println!("outcome after {:?}: {outcome:?}", started.elapsed());
        let path = outcome.unwrap();
        println!("saved: {}", path.display());
    }
}
