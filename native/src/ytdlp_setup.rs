//! Fetches yt-dlp the first time a video needs it (Windows), so nothing has to be installed by hand.
//!
//! The program comes from yt-dlp's own GitHub releases and is only kept if it matches the
//! SHA-256 published with that release. It lives in ByteBoost's data folder, where
//! `video::find` looks last: a copy the person installed themselves always wins.

use crate::transfer::{Progress, TransferError};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{Mutex, TryLockError};
use std::time::Duration;

const RELEASE: &str = "https://github.com/yt-dlp/yt-dlp/releases/latest/download";
const PROGRAM: &str = "yt-dlp.exe";
const CHECKSUMS: &str = "SHA2-256SUMS";
/// Far above yt-dlp's real size (about 24 MB); stops a wrong reply from filling the disk.
const LARGEST: u64 = 200 * 1024 * 1024;

/// Whether this system can fetch yt-dlp itself; elsewhere a package manager is the better way.
pub const AVAILABLE: bool = cfg!(windows);

/// Several videos can start at once; only one of them fetches the program.
static FETCHING: Mutex<()> = Mutex::new(());

/// Where ByteBoost keeps programs it fetched itself.
pub fn folder() -> PathBuf {
    crate::model::storage_folder().join("tools")
}

/// Fetches yt-dlp into ByteBoost's own tools folder and returns where it is.
pub fn install(proxy: &str, progress: &Progress) -> Result<PathBuf, TransferError> {
    install_from(RELEASE, &folder(), proxy, progress)
}

fn install_from(release: &str, folder: &Path, proxy: &str, progress: &Progress) -> Result<PathBuf, TransferError> {
    let _turn = loop {
        check(progress)?;
        match FETCHING.try_lock() {
            Ok(guard) => break guard,
            Err(TryLockError::Poisoned(poisoned)) => break poisoned.into_inner(),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(150)),
        }
    };
    let program = folder.join(PROGRAM);
    // Another download may have fetched it while this one waited.
    if program.is_file() {
        return Ok(program);
    }
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(20))
        .timeout_read(Duration::from_secs(30))
        .user_agent(crate::model::DEFAULT_USER_AGENT);
    if !proxy.trim().is_empty() {
        let proxy = ureq::Proxy::new(proxy.trim())
            .map_err(|error| TransferError::Rejected(format!("The proxy address is not valid. {error}")))?;
        builder = builder.proxy(proxy);
    }
    let agent = builder.build();

    let sums = get(&agent, &format!("{release}/{CHECKSUMS}"))?
        .into_string()
        .map_err(|error| failed(&error.to_string()))?;
    let expected = published_hash(&sums, PROGRAM).ok_or_else(|| failed("Its checksum list could not be read."))?;
    check(progress)?;

    std::fs::create_dir_all(folder)?;
    // Removed by itself unless it is complete, checked and moved into place.
    let mut file = tempfile::Builder::new().prefix("yt-dlp-").suffix(".part").tempfile_in(folder)?;
    let mut reader = get(&agent, &format!("{release}/{PROGRAM}"))?.into_reader().take(LARGEST);
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        check(progress)?;
        let read = reader.read(&mut buffer).map_err(|error| failed(&error.to_string()))?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
    }
    let actual: String = hash.finish().as_ref().iter().map(|byte| format!("{byte:02x}")).collect();
    if actual != expected {
        return Err(failed("The file did not match its published checksum, so it was not used."));
    }
    file.as_file().sync_all()?;
    file.persist(&program).map_err(|error| failed(&error.error.to_string()))?;
    Ok(program)
}

fn check(progress: &Progress) -> Result<(), TransferError> {
    if progress.cancelled.load(Relaxed) { Err(TransferError::Paused) } else { Ok(()) }
}

fn get(agent: &ureq::Agent, address: &str) -> Result<ureq::Response, TransferError> {
    agent.get(address).call().map_err(|error| failed(&error.to_string()))
}

/// Worth retrying (usually the connection), and says how to install it by hand.
fn failed(reason: &str) -> TransferError {
    TransferError::Failed(format!(
        "Couldn't get yt-dlp, which video downloads need. {reason} You can also install it with \"{}\".",
        crate::video::yt_dlp_install_hint()
    ))
}

/// The SHA-256 listed for `name` in a `<hash>  <name>` list.
fn published_hash(list: &str, name: &str) -> Option<String> {
    list.lines().find_map(|line| {
        let mut words = line.split_whitespace();
        let (hash, file) = (words.next()?, words.next()?);
        (file.trim_start_matches('*') == name && hash.len() == 64 && hash.chars().all(|c| c.is_ascii_hexdigit()))
            .then(|| hash.to_ascii_lowercase())
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::sync::Arc;

    const CONTENT: &str = "pretend program";

    fn hash_of(text: &str) -> String {
        ring::digest::digest(&ring::digest::SHA256, text.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
    }

    /// A stand-in for GitHub; counts how often the program itself is fetched.
    fn server(sums: String) -> (String, Arc<AtomicUsize>) {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = format!("http://{}", listener.local_addr().unwrap());
        let fetched = Arc::new(AtomicUsize::new(0));
        let counter = fetched.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut buffer = [0u8; 2048];
                let n = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..n]).to_string();
                let body = if request.starts_with("GET /SHA2-256SUMS ") {
                    sums.as_str()
                } else {
                    counter.fetch_add(1, Relaxed);
                    CONTENT
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        (address, fetched)
    }

    #[test]
    fn reads_the_right_line_of_the_checksum_list() {
        let (a, b) = ("a".repeat(64), "B".repeat(64));
        let list = format!("{a}  yt-dlp\n{b}  yt-dlp.exe\n{a}  yt-dlp_x86.exe\n");
        assert_eq!(published_hash(&list, PROGRAM), Some("b".repeat(64)));
        assert_eq!(published_hash("<html>Not found</html>", PROGRAM), None);
        assert_eq!(published_hash("1234  yt-dlp.exe", PROGRAM), None);
    }

    #[test]
    fn fetches_the_program_once_for_downloads_that_start_together() {
        let (address, fetched) = server(format!("{}  yt-dlp.exe\n", hash_of(CONTENT)));
        let home = tempfile::tempdir().unwrap();
        let folder = home.path().join("tools");
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    let program = install_from(&address, &folder, "", &Progress::new()).unwrap();
                    assert_eq!(std::fs::read_to_string(program).unwrap(), CONTENT);
                });
            }
        });
        assert_eq!(fetched.load(Relaxed), 1);
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1);
    }

    #[test]
    fn refuses_a_program_that_does_not_match_its_checksum() {
        let (address, _) = server(format!("{}  yt-dlp.exe\n", hash_of("something else")));
        let home = tempfile::tempdir().unwrap();
        let error = install_from(&address, home.path(), "", &Progress::new()).unwrap_err();
        assert!(matches!(error, TransferError::Failed(message) if message.contains("checksum")));
        assert_eq!(std::fs::read_dir(home.path()).unwrap().count(), 0);
    }

    #[test]
    fn stops_when_the_download_is_paused_and_explains_a_lost_connection() {
        let home = tempfile::tempdir().unwrap();
        let paused = Progress::new();
        paused.cancelled.store(true, Relaxed);
        assert!(matches!(install_from("http://127.0.0.1:1", home.path(), "", &paused), Err(TransferError::Paused)));
        let error = install_from("http://127.0.0.1:1", home.path(), "", &Progress::new()).unwrap_err();
        assert!(matches!(error, TransferError::Failed(message) if message.contains(crate::video::yt_dlp_install_hint())));
    }
}
