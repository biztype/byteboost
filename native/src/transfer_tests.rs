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
    let etag = format!("\"file-{version}\"");
    let data = content(version);
    if let Some((start, end)) =
        range.filter(|_| ranged && condition.as_ref().is_none_or(|value| *value == etag))
    {
        state.lock().unwrap().range_starts.push(start as u64);
        write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{end}/{SIZE}\r\nContent-Length: {}\r\nETag: {etag}\r\nConnection: close\r\n\r\n", end - start + 1)?;
        socket.write_all(&data[start..=end])?;
    } else {
        write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {SIZE}\r\nAccept-Ranges: none\r\nConnection: close\r\n\r\n")?;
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
