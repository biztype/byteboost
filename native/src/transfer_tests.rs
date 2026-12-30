use super::*;
use crate::model::{Category, State};
use std::io::{BufRead, BufReader};
use std::net::{TcpListener, TcpStream};
use std::thread::{self, JoinHandle};

#[derive(Default)]
struct ServerState {
    version: u8,
    range_starts: Vec<u64>,
    /// Every request header seen, lower-cased name first.
    headers: Vec<(String, String)>,
    /// The Content-Disposition header to answer with.
    disposition: Option<String>,
    /// More part requests than this at once are refused; 0 for any number.
    most: usize,
    open: usize,
    refused: usize,
}

struct Fixture {
    url: String,
    stop: Arc<AtomicBool>,
    state: Arc<Mutex<ServerState>>,
    thread: Option<JoinHandle<()>>,
}

impl Fixture {
    fn new(ranged: bool) -> Self {
        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}/file.bin", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false));
        let state = Arc::new(Mutex::new(ServerState::default()));
        let server_stop = stop.clone();
        let server_state = state.clone();
        let thread = thread::spawn(move || {
            thread::scope(|connections| {
                while !server_stop.load(Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let state = server_state.clone();
                            connections.spawn(move || {
                                let _ = serve(stream, &state, ranged);
                            });
                        }
                        Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(4));
                        }
                        Err(error) => panic!("{error}"),
                    }
                }
            });
        });
        Self {
            url,
            stop,
            state,
            thread: Some(thread),
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
        self.thread.take().unwrap().join().unwrap();
    }
}

const SIZE: usize = 1024 * 1024;

fn content(version: u8) -> Vec<u8> {
    (0..SIZE)
        .map(|index| ((index % 251 + usize::from(version)) % 251) as u8)
        .collect()
}

fn serve(mut socket: TcpStream, state: &Mutex<ServerState>, ranged: bool) -> io::Result<()> {
    // Windows hands accepted sockets the listeners non-blocking mode.
    socket.set_nonblocking(false)?;
    socket.set_read_timeout(Some(Duration::from_secs(2)))?;
    socket.set_write_timeout(Some(Duration::from_secs(2)))?;
    let mut reader = BufReader::new(&socket);
    let mut range = None;
    let mut condition = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            state
                .lock()
                .unwrap()
                .headers
                .push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
            if name.eq_ignore_ascii_case("Range") {
                range = value
                    .trim()
                    .strip_prefix("bytes=")
                    .and_then(|range| range.split_once('-'))
                    .and_then(|(start, end)| {
                        Some((start.parse::<usize>().ok()?, end.parse::<usize>().ok()?))
                    });
            } else if name.eq_ignore_ascii_case("If-Range") {
                condition = Some(value.trim().to_owned());
            }
        }
    }
    let version = state.lock().unwrap().version;
    let named = state.lock().unwrap().disposition.as_ref().map_or(String::new(), |value| format!("Content-Disposition: {value}\r\n"));
    let etag = format!("\"file-{version}\"");
    let data = content(version);
    if let Some((start, end)) =
        range.filter(|_| ranged && condition.as_ref().is_none_or(|value| *value == etag))
    {
        {
            let mut state = state.lock().unwrap();
            if state.most > 0 && state.open >= state.most {
                state.refused += 1;
                drop(state);
                return write!(socket, "HTTP/1.1 429 Too Many Requests\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
            state.open += 1;
            state.range_starts.push(start as u64);
        }
        if state.lock().unwrap().most > 0 && end > start {
            thread::sleep(Duration::from_millis(150));
        }
        write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{SIZE}\r\nContent-Length: {}\r\nETag: {etag}\r\n{named}Connection: close\r\n\r\n", end - start + 1)?;
        let sent = socket.write_all(&data[start..=end]);
        state.lock().unwrap().open -= 1;
        sent?;
    } else {
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nAccept-Ranges: none\r\n{named}Connection: close\r\n\r\n")?;
        socket.write_all(&data)?;
    }
    Ok(())
}

fn fixture_job(root: &Path, fixture: &Fixture) -> Download {
    Download {
        id: 1,
        queue: 0,
        url: fixture.url.clone(),
        name: "file.bin".into(),
        folder: root.join("out"),
        category: Category::Other,
        state: State::Downloading,
        received: 0,
        total: None,
        note: String::new(),
        saved_file: None,
        bytes_per_second: 0.0,
        options: Default::default(),
        created: 0,
        finished: None,
        scan: None,
    }
}

#[test]
fn sends_task_headers_and_counts_only_network_bytes() {
    let fixture = Fixture::new(true);
    let work = tempfile::tempdir().unwrap();
    let mut job = fixture_job(work.path(), &fixture);
    job.options.user_agent = "TestAgent/1".into();
    job.options.referer = "https://example.com/page".into();
    job.options.cookie = "session=abc".into();
    job.options.headers = vec![("X-Token".into(), "42".into())];
    let progress = Arc::new(Progress::new());
    run(&job, work.path(), 4, progress.clone(), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
    assert_eq!(progress.fresh.load(Relaxed), SIZE as u64);
    let headers = &fixture.state.lock().unwrap().headers;
    let sent = |name: &str, value: &str| headers.iter().any(|(n, v)| n == name && v == value);
    assert!(sent("user-agent", "TestAgent/1"));
    assert!(sent("referer", "https://example.com/page"));
    assert!(sent("cookie", "session=abc"));
    assert!(sent("x-token", "42"));
}

/// Downloads `path` from a server that calls the file `Real_App-1.0.exe`, and returns the saved name.
fn saved_name(path: &str, job_name: &str, ranged: bool) -> (String, Option<String>) {
    let root = tempfile::tempdir().unwrap();
    let fixture = Fixture::new(ranged);
    fixture.state.lock().unwrap().disposition = Some("attachment; filename=Real_App-1.0.exe".into());
    let mut job = fixture_job(root.path(), &fixture);
    job.url = job.url.replace("/file.bin", path);
    job.name = job_name.into();
    let progress = Arc::new(Progress::new());
    let saved = run(&job, root.path(), 2, progress.clone(), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
    assert_eq!(fs::read(&saved).unwrap(), content(0));
    let shown = progress.name.lock().unwrap().clone();
    (saved.file_name().unwrap().to_str().unwrap().to_owned(), shown)
}

/// GitHub sends downloads on to an address that ends in a code, and names the file in a header.
#[test]
fn a_name_from_the_server_replaces_one_guessed_from_the_link() {
    let code = "8f31156f-11b4-4b13-9de1-faa981a13bb8";
    for ranged in [true, false] {
        let (saved, shown) = saved_name(&format!("/asset/{code}?sig=a%2Fb"), code, ranged);
        assert_eq!(saved, "Real_App-1.0.exe");
        assert_eq!(shown.as_deref(), Some("Real_App-1.0.exe"), "the list shows it during the download");
        assert_eq!(saved_name("/", "download", ranged).0, "Real_App-1.0.exe");
    }
}

/// The browser extension hands over the address GitHub sends the browser on to.
#[test]
#[ignore = "needs the network"]
fn a_real_github_download_gets_its_real_name() {
    let link = "https://github.com/yt-dlp/yt-dlp/releases/latest/download/SHA2-256SUMS";
    let address = ureq::get(link).call().unwrap().get_url().to_owned();
    let guess = crate::model::file_name(&url::Url::parse(&address).unwrap());
    assert_ne!(guess, "SHA2-256SUMS", "GitHub no longer hides the name: this test is not needed");
    let root = tempfile::tempdir().unwrap();
    let mut job = fixture_job(root.path(), &Fixture::new(true));
    (job.url, job.name) = (address, guess.clone());
    let saved = run(&job, root.path(), 4, Arc::new(Progress::new()), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
    println!("{guess} was saved as {}", saved.display());
    assert_eq!(saved.file_name().unwrap(), "SHA2-256SUMS");
}

#[test]
fn a_name_the_user_chose_is_kept() {
    for ranged in [true, false] {
        assert_eq!(saved_name("/asset/8f31156f", "my setup.exe", ranged), ("my setup.exe".into(), None));
    }
}

#[test]
fn reads_the_name_in_a_content_disposition_header() {
    for (header, name) in [
        ("attachment; filename=setup.exe", Some("setup.exe")),
        ("attachment; filename=\"my file.zip\"", Some("my file.zip")),
        ("attachment; filename=\"a; b.zip\"; size=3", Some("a; b.zip")),
        ("attachment; filename=\"a \\\"b\\\".zip\"", Some("a _b_.zip")),
        ("attachment;FileName = x.pdf", Some("x.pdf")),
        ("attachment; filename=\"plain.txt\"; filename*=UTF-8''na%C3%AFve%20file.txt", Some("na\u{ef}ve file.txt")),
        ("attachment; filename=\"..\\..\\evil/up.exe\"", Some("up.exe")),
        ("attachment; filename=\"\"", None),
        ("attachment", None),
        ("inline", None),
        ("", None),
    ] {
        assert_eq!(served_name(header).as_deref(), name, "{header}");
    }
}

#[test]
fn parses_custom_header_lines() {
    use crate::model::TaskOptions;
    assert_eq!(
        TaskOptions::parse_headers("X-One: 1

  Accept : */*  ").unwrap(),
        vec![("X-One".into(), "1".into()), ("Accept".into(), "*/*".into())]
    );
    assert!(TaskOptions::parse_headers("no colon here").is_err());
    assert!(TaskOptions::parse_headers("Bad Name: x").is_err());
}

fn pause_after_writing(job: &Download, root: &Path) {
    let progress = Arc::new(Progress::new());
    thread::scope(|scope| {
        let worker_progress = progress.clone();
        let worker =
            scope.spawn(move || run(job, root, 4, worker_progress, Arc::new(RateLimit::new(512)), Arc::new(RateLimit::new(0)), &Network::default()));
        let deadline = Instant::now() + Duration::from_secs(3);
        while progress.received.load(Relaxed) < 32 * 1024 && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(8));
        }
        progress.cancelled.store(true, Relaxed);
        assert!(matches!(worker.join().unwrap(), Err(TransferError::Paused)));
        assert!(progress.received.load(Relaxed) >= 32 * 1024);
        assert!(!job.folder.join(&job.name).exists());
    });
}

#[test]
fn resumes_from_saved_byte_offsets_and_rejects_old_parts_after_file_change() {
    for changed in [false, true] {
        let fixture = Fixture::new(true);
        let work = tempfile::tempdir().unwrap();
        let job = fixture_job(work.path(), &fixture);
        pause_after_writing(&job, work.path());
        {
            let mut state = fixture.state.lock().unwrap();
            state.range_starts.clear();
            state.version = u8::from(changed);
        }
        let result = run(
            &job,
            work.path(),
            4,
            Arc::new(Progress::new()),
            Arc::new(RateLimit::new(0)),
            Arc::new(RateLimit::new(0)),
            &Network::default(),
        )
        .unwrap();
        assert_eq!(fs::read(result).unwrap(), content(u8::from(changed)));
        let offsets = &fixture.state.lock().unwrap().range_starts;
        assert_eq!(
            offsets.iter().all(|offset| offset % MIN_SEGMENT == 0),
            changed
        );
    }
}

#[test]
fn reports_each_connection_live_and_after_a_pause() {
    let fixture = Fixture::new(true);
    let work = tempfile::tempdir().unwrap();
    let job = fixture_job(work.path(), &fixture);
    pause_after_writing(&job, work.path());

    let saved = saved_segments(work.path(), job.id);
    assert!(saved.len() > 1, "a ranged download should use several connections");
    assert_eq!(saved.first().unwrap().start, 0);
    for pair in saved.windows(2) {
        assert_eq!(pair[0].end + 1, pair[1].start, "ranges must be contiguous");
    }
    assert!(saved.iter().map(|s| s.received).sum::<u64>() >= 32 * 1024);
    assert!(saved
        .iter()
        .all(|s| matches!(s.link, Link::Disconnected | Link::Complete)));

    let progress = Arc::new(Progress::new());
    run(&job, work.path(), 4, progress.clone(), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
    let live = progress.segments();
    assert_eq!(live.len(), saved.len());
    assert!(live
        .iter()
        .all(|s| s.link == Link::Complete && Some(s.received) == s.length()));
}

#[test]
fn downloads_from_a_server_without_ranges_without_overwriting_an_existing_file() {
    let fixture = Fixture::new(false);
    let work = tempfile::tempdir().unwrap();
    let job = fixture_job(work.path(), &fixture);
    fs::create_dir_all(&job.folder).unwrap();
    fs::write(job.folder.join("file.bin"), b"existing").unwrap();
    let path = run(
        &job,
        work.path(),
        4,
        Arc::new(Progress::new()),
        Arc::new(RateLimit::new(0)),
        Arc::new(RateLimit::new(0)),
        &Network::default(),
    )
    .unwrap();
    assert_eq!(path.file_name().unwrap(), "file (1).bin");
    assert_eq!(fs::read(path).unwrap(), content(0));
    assert_eq!(fs::read(job.folder.join("file.bin")).unwrap(), b"existing");
}

#[test]
fn keeps_to_the_number_of_connections_a_website_allows() {
    for most in [1, 2] {
        let server = Fixture::new(true);
        server.state.lock().unwrap().most = most;
        let work = tempfile::tempdir().unwrap();
        let job = fixture_job(work.path(), &server);
        let saved = run(&job, work.path(), 4, Arc::new(Progress::new()), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
        assert_eq!(fs::read(saved).unwrap(), content(0));
        assert!(server.state.lock().unwrap().refused > 0, "the test really hit the limit");
    }
}

#[test]
fn spreads_parts_across_mirrors_with_the_same_file() {
    let main = Fixture::new(true);
    let mirror = Fixture::new(true);
    let work = tempfile::tempdir().unwrap();
    let mut job = fixture_job(work.path(), &main);
    job.options.mirrors = vec![mirror.url.clone()];
    let progress = Arc::new(Progress::new());
    let saved = run(&job, work.path(), 4, progress.clone(), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
    assert_eq!(fs::read(saved).unwrap(), content(0), "the joined file is exact");
    let from_main = main.state.lock().unwrap().range_starts.clone();
    let from_mirror = mirror.state.lock().unwrap().range_starts.clone();
    // Parts 0 and 2 come from the main server, 1 and 3 from the mirror (each also answers a size probe at 0).
    assert!(from_mirror.iter().any(|&start| start > 0), "the mirror served parts: {from_mirror:?}");
    assert!(from_main.iter().filter(|&&start| start > 0).count() >= 1, "the main server served parts too: {from_main:?}");
    let parts = |starts: &[u64]| starts.iter().filter(|&&s| s > 0).count();
    assert_eq!(parts(&from_main) + parts(&from_mirror), 3, "three parts start after byte 0");
}

#[test]
fn ignores_a_mirror_that_cannot_serve_parts() {
    let main = Fixture::new(true);
    let mirror = Fixture::new(false); // answers whole files only
    let work = tempfile::tempdir().unwrap();
    let mut job = fixture_job(work.path(), &main);
    job.options.mirrors = vec![mirror.url.clone(), "   ".into()];
    let progress = Arc::new(Progress::new());
    let saved = run(&job, work.path(), 4, progress.clone(), Arc::new(RateLimit::new(0)), Arc::new(RateLimit::new(0)), &Network::default()).unwrap();
    assert_eq!(fs::read(saved).unwrap(), content(0));
    assert_eq!(main.state.lock().unwrap().range_starts.iter().filter(|&&s| s > 0).count(), 3, "every part came from the main server");
}
