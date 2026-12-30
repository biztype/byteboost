use crate::model::{clean_name, Download};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const UNKNOWN: u64 = u64::MAX;
pub const MIN_SEGMENT: u64 = 256 * 1024;

/// What one connection is doing, for the IDM-style connections view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Link {
    Waiting,
    Connecting,
    Receiving,
    Complete,
    Disconnected,
    Failed,
}

/// One byte range of the file and the connection fetching it.
#[derive(Clone, Debug)]
pub struct Segment {
    pub start: u64,
    pub end: u64,
    pub received: u64,
    pub link: Link,
    pub note: String,
}

impl Segment {
    pub fn length(&self) -> Option<u64> {
        (self.end != UNKNOWN).then(|| self.end - self.start + 1)
    }
}

/// Connection settings shared by every download.
#[derive(Clone)]
pub struct Network {
    pub user_agent: String,
    pub connect_timeout: Duration,
    pub read_timeout: Duration,
    pub proxy: String,
}

impl Default for Network {
    fn default() -> Self {
        Self {
            user_agent: crate::model::DEFAULT_USER_AGENT.into(),
            connect_timeout: Duration::from_secs(12),
            read_timeout: Duration::from_secs(20),
            proxy: String::new(),
        }
    }
}

pub struct Progress {
    pub cancelled: AtomicBool,
    pub received: AtomicU64,
    /// Bytes that actually arrived over the network in this run (not resumed from disk).
    pub fresh: AtomicU64,
    pub resumable: AtomicBool,
    /// The real file name, once known while downloading (MEGA links).
    pub name: Mutex<Option<String>>,
    total: AtomicU64,
    segments: Mutex<Vec<Segment>>,
}

impl Progress {
    pub fn new() -> Self {
        Self {
            cancelled: AtomicBool::new(false),
            received: AtomicU64::new(0),
            fresh: AtomicU64::new(0),
            resumable: AtomicBool::new(false),
            name: Mutex::new(None),
            total: AtomicU64::new(UNKNOWN),
            segments: Mutex::new(Vec::new()),
        }
    }

    pub fn segments(&self) -> Vec<Segment> {
        self.segments.lock().unwrap().clone()
    }

    fn set_segments(&self, segments: Vec<Segment>) {
        *self.segments.lock().unwrap() = segments;
    }

    fn update(&self, index: usize, change: impl FnOnce(&mut Segment)) {
        if let Some(segment) = self.segments.lock().unwrap().get_mut(index) {
            change(segment);
        }
    }

    pub fn total(&self) -> Option<u64> {
        let total = self.total.load(Relaxed);
        (total != UNKNOWN).then_some(total)
    }

    pub fn set_total(&self, total: Option<u64>) {
        self.total.store(total.unwrap_or(UNKNOWN), Relaxed);
    }

    fn reset(&self, bytes: u64, total: Option<u64>) {
        self.received.store(bytes, Relaxed);
        self.total.store(total.unwrap_or(UNKNOWN), Relaxed);
    }

    fn check(&self) -> Result<(), TransferError> {
        if self.cancelled.load(Relaxed) {
            return Err(TransferError::Paused);
        }
        Ok(())
    }
}

pub struct RateLimit {
    bytes_per_second: AtomicU64,
    next: Mutex<Instant>,
}

impl RateLimit {
    pub fn new(limit_kib: u64) -> Self {
        Self {
            bytes_per_second: AtomicU64::new(limit_kib.saturating_mul(1024)),
            next: Mutex::new(Instant::now()),
        }
    }

    pub fn update(&self, limit_kib: u64) {
        let limit = limit_kib.saturating_mul(1024);
        if self.bytes_per_second.swap(limit, Relaxed) != limit {
            *self.next.lock().unwrap() = Instant::now();
        }
    }

    fn chunk_size(&self, capacity: usize) -> usize {
        let rate = self.bytes_per_second.load(Relaxed);
        if rate == 0 {
            capacity
        } else {
            (rate / 8).clamp(1, capacity as u64) as usize
        }
    }

    fn wait(&self, bytes: usize, progress: &Progress) -> Result<(), TransferError> {
        let limit = self.bytes_per_second.load(Relaxed);
        if limit == 0 {
            return progress.check();
        }
        let end = {
            let mut next = self.next.lock().unwrap();
            let start = (*next).max(Instant::now());
            let end = start + Duration::from_secs_f64(bytes as f64 / limit as f64);
            *next = end;
            end
        };
        while let Some(delay) = end.checked_duration_since(Instant::now()) {
            progress.check()?;
            if self.bytes_per_second.load(Relaxed) != limit {
                break;
            }
            std::thread::sleep(delay.min(Duration::from_millis(45)));
        }
        progress.check()
    }
}

/// Takes turns when a website allows fewer connections than there are parts: a refused part
/// waits until another one is done, so the website's limit is kept.
struct Turns {
    /// Parts being fetched now, and places that became free.
    state: Mutex<(usize, usize)>,
}

impl Turns {
    /// Waits for a free place. False when no other part is left that could free one.
    fn wait(&self, progress: &Progress) -> Result<bool, TransferError> {
        self.state.lock().unwrap().0 -= 1;
        loop {
            progress.check()?;
            {
                let mut state = self.state.lock().unwrap();
                if state.1 > 0 {
                    *state = (state.0 + 1, state.1 - 1);
                    break;
                }
                if state.0 == 0 {
                    return Ok(false);
                }
            }
            std::thread::sleep(Duration::from_millis(45));
        }
        // The website needs a moment to notice that the other connection is gone.
        for _ in 0..10 {
            progress.check()?;
            std::thread::sleep(Duration::from_millis(45));
        }
        Ok(true)
    }

    fn done(&self, free: bool) {
        let mut state = self.state.lock().unwrap();
        *state = (state.0.saturating_sub(1), state.1 + usize::from(free));
    }
}

#[derive(Debug)]
pub enum TransferError {
    Paused,
    Changed,
    /// A problem that may clear up, such as a timeout, dropped connection or 5xx reply.
    Failed(String),
    /// Too many requests or connections (429, 503).
    Busy(String),
    /// A refusal that retrying will not fix, such as 403 Forbidden or 404 Not Found.
    Rejected(String),
    /// MEGA's transfer quota is used up; try again after this many seconds, if MEGA said.
    Quota(Option<u64>),
    /// A shared MEGA folder: each file becomes its own download.
    Folder(Vec<crate::mega::Entry>),
}

impl From<io::Error> for TransferError {
    fn from(error: io::Error) -> Self {
        Self::Failed(error.to_string())
    }
}

impl From<ureq::Error> for TransferError {
    fn from(error: ureq::Error) -> Self {
        match error {
            ureq::Error::Status(code, _) => {
                let message = format!("Server returned HTTP {code}{}.", status_hint(code));
                if matches!(code, 429 | 503) {
                    Self::Busy(message)
                } else if retryable_status(code) {
                    Self::Failed(message)
                } else {
                    Self::Rejected(message)
                }
            }
            ureq::Error::Transport(error) => Self::Failed(error.to_string()),
        }
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct Validator {
    header: String,
    value: String,
}

impl Validator {
    fn read(response: &ureq::Response) -> Option<Self> {
        if let Some(value) = response
            .header("ETag")
            .filter(|value| value.starts_with('"') && value.ends_with('"'))
        {
            return Some(Self {
                header: "ETag".into(),
                value: value.into(),
            });
        }
        response
            .header("Last-Modified")
            .filter(|value| !value.is_empty())
            .map(|value| Self {
                header: "Last-Modified".into(),
                value: value.into(),
            })
    }
}

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
struct SegmentPlan {
    url: String,
    #[serde(default)]
    representation: String,
    total: u64,
    validator: Validator,
    parts: Vec<(u64, u64)>,
}

struct Transfer<'a> {
    job: &'a Download,
    agent: ureq::Agent,
    progress: &'a Progress,
    limit: &'a RateLimit,
    /// This download's own limit, on top of the overall one (0 = none); can change mid-way.
    own_limit: Arc<RateLimit>,
    /// Mirrors confirmed to serve the same file, used for some of the parts.
    mirrors: std::sync::Mutex<Vec<String>>,
    directory: PathBuf,
    /// Set for MEGA links: where the encrypted file is and its key.
    mega: Option<crate::mega::Remote>,
}

pub fn run(
    job: &Download,
    storage: &Path,
    connections: usize,
    progress: Arc<Progress>,
    limit: Arc<RateLimit>,
    own_limit: Arc<RateLimit>,
    network: &Network,
) -> Result<PathBuf, TransferError> {
    let user_agent = if job.options.user_agent.trim().is_empty() {
        network.user_agent.trim()
    } else {
        job.options.user_agent.trim()
    };
    let mut builder = ureq::AgentBuilder::new()
        .timeout_connect(network.connect_timeout)
        .timeout_read(network.read_timeout)
        .user_agent(if user_agent.is_empty() { crate::model::DEFAULT_USER_AGENT } else { user_agent });
    if !network.proxy.trim().is_empty() {
        let proxy = ureq::Proxy::new(network.proxy.trim())
            .map_err(|error| TransferError::Rejected(format!("The proxy address is not valid. {error}")))?;
        builder = builder.proxy(proxy);
    }
    let agent = builder.build();
    let mut mega = None;
    if crate::mega::is_link(&job.url) {
        progress.check()?;
        match crate::mega::resolve(&agent, &job.url)? {
            crate::mega::Resolved::Folder(entries) => return Err(TransferError::Folder(entries)),
            crate::mega::Resolved::File(remote) => {
                if crate::mega::is_placeholder(&job.name) {
                    *progress.name.lock().unwrap() = Some(remote.name.clone());
                }
                mega = Some(remote);
            }
        }
    }
    let transfer = Transfer {
        job,
        agent,
        progress: &progress,
        limit: &limit,
        own_limit,
        mirrors: std::sync::Mutex::new(Vec::new()),
        directory: storage.join("parts").join(job.id.to_string()),
        mega,
    };
    fs::create_dir_all(&transfer.directory)?;
    let result = transfer.download(connections);
    if result.is_ok() {
        let _ = fs::remove_dir_all(&transfer.directory);
    }
    result
}

impl Transfer<'_> {
    fn request(&self) -> ureq::Request {
        self.request_to(&self.job.url)
    }

    fn request_to(&self, url: &str) -> ureq::Request {
        let options = &self.job.options;
        let mut request = self
            .agent
            .get(url)
            .set("Accept-Encoding", "identity");
        if !options.referer.trim().is_empty() {
            request = request.set("Referer", options.referer.trim());
        }
        if !options.cookie.trim().is_empty() {
            request = request.set("Cookie", options.cookie.trim());
        }
        for (name, value) in &options.headers {
            request = request.set(name, value);
        }
        request
    }

    fn download(&self, connections: usize) -> Result<PathBuf, TransferError> {
        self.progress.check()?;
        if let Some(remote) = &self.mega {
            let name = if crate::mega::is_placeholder(&self.job.name) { remote.name.clone() } else { self.job.name.clone() };
            if remote.size == 0 {
                self.progress.reset(0, Some(0));
                return self.finish(self.staging_file()?, &name);
            }
            let validator = Validator { header: "MEGA".into(), value: remote.id.clone() };
            return self.segmented(connections, remote.size, validator, "mega".into(), &name);
        }
        let probe = match self.request().set("Range", "bytes=0-0").call() {
            Ok(response) => response,
            Err(ureq::Error::Status(416, _)) => return self.whole(self.request().call()?),
            Err(error) => return Err(error.into()),
        };
        if probe.status() != 206 {
            return self.whole(probe);
        }
        let validators = Validator::read(&probe).filter(|_| {
            !probe
                .header("Accept-Ranges")
                .is_some_and(|value| value.trim().eq_ignore_ascii_case("none"))
        });
        let range = content_range(&probe);
        let name = self.name_from(&probe);
        if let (Some(validator), Some((0, 0, total))) = (validators, range) {
            let representation = probe.get_url().to_owned();
            drop(probe);
            match self.segmented(connections, total, validator, representation, &name) {
                Err(TransferError::Changed) => return self.whole(self.request().call()?),
                result => return result,
            }
        }
        drop(probe);
        self.whole(self.request().call()?)
    }

    /// The name to save as. A name the user chose always wins. One that was only guessed from the
    /// link gives way to the server's own, like in a browser: many links end in a code.
    fn name_from(&self, response: &ureq::Response) -> String {
        let name = &self.job.name;
        let guessed = name == "download"
            || url::Url::parse(&self.job.url).is_ok_and(|url| crate::model::file_name(&url) == *name);
        let served = response.header("Content-Disposition").filter(|_| guessed).and_then(served_name);
        match served {
            Some(served) if served != *name => {
                *self.progress.name.lock().unwrap() = Some(served.clone());
                served
            }
            _ => name.clone(),
        }
    }

    fn whole(&self, response: ureq::Response) -> Result<PathBuf, TransferError> {
        if response.status() != 200 {
            return Err(TransferError::Failed(format!(
                "Expected a full file, received HTTP {}.",
                response.status()
            )));
        }
        let total = response
            .header("Content-Length")
            .and_then(|value| value.parse().ok());
        let name = self.name_from(&response);
        self.progress.resumable.store(false, Relaxed);
        self.progress.reset(0, total);
        self.progress.set_segments(vec![Segment {
            start: 0,
            end: total.map_or(UNKNOWN, |total| total.saturating_sub(1)),
            received: 0,
            link: Link::Receiving,
            note: String::new(),
        }]);
        let mut output = self.staging_file()?;
        let result = self.copy(response.into_reader(), output.as_file_mut(), total, Some(0));
        self.settle(0, &result);
        result?;
        self.finish(output, &name)
    }

    fn segmented(
        &self,
        connections: usize,
        total: u64,
        validator: Validator,
        representation: String,
        name: &str,
    ) -> Result<PathBuf, TransferError> {
        let count = (total / MIN_SEGMENT).clamp(1, connections as u64);
        let width = total / count;
        let parts = (0..count)
            .map(|index| {
                let start = index * width;
                let end = if index + 1 == count {
                    total - 1
                } else {
                    start + width - 1
                };
                (start, end)
            })
            .collect();
        let manifest = self.directory.join("segments.json");
        let previous = fs::read(&manifest)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<SegmentPlan>(&bytes).ok());
        let mut plan = SegmentPlan {
            url: self.job.url.clone(),
            representation,
            total,
            validator,
            parts,
        };
        if let Some(previous) = previous.filter(|old| {
            old.url == plan.url
                && old.representation == plan.representation
                && old.total == total
                && old.validator == plan.validator
        }) {
            plan = previous;
        } else {
            for item in fs::read_dir(&self.directory)? {
                let item = item?;
                if item
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "part")
                {
                    fs::remove_file(item.path())?;
                }
            }
            let mut temporary = tempfile::NamedTempFile::new_in(&self.directory)?;
            serde_json::to_writer(&mut temporary, &plan).map_err(io::Error::other)?;
            temporary.persist(&manifest).map_err(|error| error.error)?;
        }
        if self.mega.is_none() {
            self.check_mirrors(plan.total);
        }
        let mut existing = Vec::new();
        for (index, &(start, end)) in plan.parts.iter().enumerate() {
            let path = self.part(index);
            let mut length = path.metadata().map(|meta| meta.len()).unwrap_or(0);
            if length > end - start + 1 {
                fs::remove_file(&path)?;
                length = 0;
            }
            existing.push(length);
        }
        self.progress.resumable.store(true, Relaxed);
        self.progress.reset(existing.iter().sum(), Some(total));
        self.progress.set_segments(
            plan.parts
                .iter()
                .zip(&existing)
                .map(|(&(start, end), &length)| Segment {
                    start,
                    end,
                    received: length,
                    link: if length == end - start + 1 { Link::Complete } else { Link::Waiting },
                    note: String::new(),
                })
                .collect(),
        );
        let mut failure = None;
        let turns = Turns { state: Mutex::new((plan.parts.len(), 0)) };
        std::thread::scope(|scope| {
            let workers: Vec<_> = plan
                .parts
                .iter()
                .zip(existing)
                .enumerate()
                .map(|(index, (&(start, end), length))| {
                    let (plan, turns) = (&plan, &turns);
                    scope.spawn(move || {
                        let mut from = start + length;
                        let result = loop {
                            let result = self.segment(plan, index, from, end);
                            let Err(TransferError::Busy(_)) = &result else {
                                // A part that was complete before opened no connection.
                                turns.done(result.is_ok() && from <= end);
                                break result;
                            };
                            self.progress.update(index, |segment| {
                                segment.link = Link::Waiting;
                                segment.note = "This website allows fewer connections at once.".into();
                            });
                            match turns.wait(self.progress) {
                                Ok(true) => self.progress.update(index, |segment| segment.note.clear()),
                                Ok(false) => break result,
                                Err(paused) => break Err(paused),
                            }
                            from = start + self.part(index).metadata().map_or(0, |meta| meta.len());
                        };
                        self.settle(index, &result);
                        result
                    })
                })
                .collect();
            for worker in workers {
                let result = worker.join().unwrap_or_else(|_| {
                    Err(TransferError::Failed(
                        "A download connection stopped unexpectedly.".into(),
                    ))
                });
                if let Err(error) = result {
                    if failure.is_none() || matches!(error, TransferError::Changed | TransferError::Quota(_)) {
                        failure = Some(error);
                    }
                }
            }
        });
        if let Some(error) = failure {
            return Err(error);
        }
        let mut output = self.staging_file()?;
        let mut buffer = vec![0; 256 * 1024];
        let mut decryptor = self.mega.as_ref().map(|remote| crate::mega::Decryptor::new(&remote.key));
        for (index, &(start, end)) in plan.parts.iter().enumerate() {
            let mut part = File::open(self.part(index))?;
            if part.metadata()?.len() != end - start + 1 {
                return Err(TransferError::Failed(
                    "A downloaded part has an unexpected size.".into(),
                ));
            }
            loop {
                self.progress.check()?;
                let read = part.read(&mut buffer)?;
                if read == 0 {
                    break;
                }
                if let Some(decryptor) = &mut decryptor {
                    decryptor.apply(&mut buffer[..read]);
                }
                output.write_all(&buffer[..read])?;
            }
        }
        if let Some(decryptor) = decryptor {
            if !decryptor.verify() {
                // Throw the parts away so the next try fetches everything again.
                let _ = fs::remove_dir_all(&self.directory);
                fs::create_dir_all(&self.directory)?;
                return Err(TransferError::Failed("The MEGA file failed its integrity check, so it will be downloaded again.".into()));
            }
        }
        self.finish(output, name)
    }

    /// Keeps the mirrors that serve a file of exactly the same size with ranges.
    fn check_mirrors(&self, total: u64) {
        let accepted: Vec<String> = self
            .job
            .options
            .mirrors
            .iter()
            .map(|mirror| mirror.trim())
            .filter(|mirror| !mirror.is_empty() && *mirror != self.job.url)
            .filter(|mirror| {
                self.request_to(mirror)
                    .set("Range", "bytes=0-0")
                    .call()
                    .is_ok_and(|response| response.status() == 206 && content_range(&response) == Some((0, 0, total)))
            })
            .map(str::to_owned)
            .collect();
        *self.mirrors.lock().unwrap() = accepted;
    }

    /// The server for a part: the main link, then each accepted mirror in turn.
    fn source_for(&self, index: usize) -> Option<String> {
        let mirrors = self.mirrors.lock().unwrap();
        if mirrors.is_empty() {
            return None;
        }
        let slot = index % (mirrors.len() + 1);
        (slot > 0).then(|| mirrors[slot - 1].clone())
    }

    fn part(&self, index: usize) -> PathBuf {
        self.directory.join(format!("{index}.part"))
    }

    fn segment(
        &self,
        plan: &SegmentPlan,
        index: usize,
        start: u64,
        end: u64,
    ) -> Result<(), TransferError> {
        if start > end {
            return Ok(());
        }
        self.progress.check()?;
        if let Some(remote) = &self.mega {
            return self.mega_segment(remote, index, start, end);
        }
        if let Some(mirror) = self.source_for(index) {
            let host = url::Url::parse(&mirror).ok().and_then(|u| u.host_str().map(str::to_owned)).unwrap_or_default();
            self.progress.update(index, |segment| {
                segment.link = Link::Connecting;
                segment.note = format!("via {host}");
            });
            match self.mirror_segment(&mirror, plan, index, start, end) {
                Err(TransferError::Paused) => return Err(TransferError::Paused),
                Err(_) => {
                    // Carry on from wherever the mirror got to, on the main server.
                    // `start` already counts what earlier runs saved; add what the mirror wrote now.
                    let saved_before = start - plan.parts[index].0;
                    let saved_now = self.part(index).metadata().map(|m| m.len()).unwrap_or(0);
                    self.progress.update(index, |segment| segment.note.clear());
                    return self.segment_main(plan, index, plan.parts[index].0 + saved_now.max(saved_before), end);
                }
                ok => return ok,
            }
        }
        self.segment_main(plan, index, start, end)
    }

    /// Fetches a part from a mirror: no shared validator, so the range and total must match.
    fn mirror_segment(&self, mirror: &str, plan: &SegmentPlan, index: usize, start: u64, end: u64) -> Result<(), TransferError> {
        let response = self.request_to(mirror).set("Range", &format!("bytes={start}-{end}")).call()?;
        if response.status() != 206 || content_range(&response) != Some((start, end, plan.total)) {
            return Err(TransferError::Changed);
        }
        let mut output = OpenOptions::new().create(true).append(true).open(self.part(index))?;
        self.progress.update(index, |segment| segment.link = Link::Receiving);
        self.copy(response.into_reader(), &mut output, Some(end - start + 1), Some(index))
    }

    /// Fetches a part of an encrypted MEGA file; MEGA takes the range in the address.
    fn mega_segment(&self, remote: &crate::mega::Remote, index: usize, start: u64, end: u64) -> Result<(), TransferError> {
        self.progress.update(index, |segment| segment.link = Link::Connecting);
        let response = match self.agent.get(&format!("{}/{start}-{end}", remote.url)).call() {
            Ok(response) => response,
            Err(ureq::Error::Status(509, response)) => return Err(TransferError::Quota(crate::mega::time_left(&response))),
            // The download address may have expired; a new try asks MEGA for a fresh one.
            Err(ureq::Error::Status(code, _)) => return Err(TransferError::Failed(format!("MEGA's server returned HTTP {code}."))),
            Err(error) => return Err(error.into()),
        };
        let length = end - start + 1;
        if response.status() != 200
            || response.header("Content-Length").and_then(|value| value.parse::<u64>().ok()).is_some_and(|value| value != length)
        {
            return Err(TransferError::Failed("MEGA sent a different part than asked for.".into()));
        }
        let mut output = OpenOptions::new().create(true).append(true).open(self.part(index))?;
        self.progress.update(index, |segment| segment.link = Link::Receiving);
        self.copy(response.into_reader(), &mut output, Some(length), Some(index))
    }

    fn segment_main(
        &self,
        plan: &SegmentPlan,
        index: usize,
        start: u64,
        end: u64,
    ) -> Result<(), TransferError> {
        if start > end {
            return Ok(());
        }
        self.progress.update(index, |segment| segment.link = Link::Connecting);
        let response = match self
            .request()
            .set("Range", &format!("bytes={start}-{end}"))
            .set("If-Range", &plan.validator.value)
            .call()
        {
            Ok(response) => response,
            Err(ureq::Error::Status(416, _)) => return Err(TransferError::Changed),
            Err(error) => return Err(error.into()),
        };
        if response.status() != 206
            || response.get_url() != plan.representation
            || content_range(&response) != Some((start, end, plan.total))
            || response
                .header(&plan.validator.header)
                .is_some_and(|value| value != plan.validator.value)
        {
            return Err(TransferError::Changed);
        }
        let mut output = OpenOptions::new()
            .create(true)
            .append(true)
            .open(self.part(index))?;
        self.progress.update(index, |segment| segment.link = Link::Receiving);
        self.copy(response.into_reader(), &mut output, Some(end - start + 1), Some(index))
    }

    fn copy(
        &self,
        mut source: impl Read,
        output: &mut File,
        expected: Option<u64>,
        segment: Option<usize>,
    ) -> Result<(), TransferError> {
        let mut buffer = [0; 16 * 1024];
        let mut copied = 0_u64;
        loop {
            self.progress.check()?;
            let capacity = self.limit.chunk_size(buffer.len()).min(self.own_limit.chunk_size(buffer.len()));
            let wanted = expected.map_or(capacity, |total| {
                (total - copied).min(capacity as u64) as usize
            });
            if wanted == 0 {
                return Ok(());
            }
            let read = source.read(&mut buffer[..wanted])?;
            self.progress.check()?;
            if read == 0 {
                if expected.is_some() {
                    return Err(TransferError::Failed(
                        "The connection ended before all bytes arrived. Resume to try again."
                            .into(),
                    ));
                }
                return Ok(());
            }
            self.limit.wait(read, self.progress)?;
            self.own_limit.wait(read, self.progress)?;
            output.write_all(&buffer[..read])?;
            copied += read as u64;
            self.progress.received.fetch_add(read as u64, Relaxed);
            self.progress.fresh.fetch_add(read as u64, Relaxed);
            if let Some(index) = segment {
                self.progress
                    .update(index, |segment| segment.received += read as u64);
            }
        }
    }

    /// Records how a connection ended.
    fn settle<T>(&self, index: usize, result: &Result<T, TransferError>) {
        self.progress.update(index, |segment| match result {
            Ok(_) => segment.link = Link::Complete,
            Err(TransferError::Paused) => segment.link = Link::Disconnected,
            Err(TransferError::Changed) => {
                segment.link = Link::Failed;
                segment.note = "The file changed on the server.".into();
            }
            Err(TransferError::Failed(message) | TransferError::Busy(message) | TransferError::Rejected(message)) => {
                segment.link = Link::Failed;
                segment.note = message.clone();
            }
            Err(TransferError::Quota(_)) => {
                segment.link = Link::Disconnected;
                segment.note = "MEGA transfer limit reached".into();
            }
            Err(TransferError::Folder(_)) => segment.link = Link::Disconnected,
        });
    }

    fn staging_file(&self) -> Result<tempfile::NamedTempFile, TransferError> {
        fs::create_dir_all(&self.job.folder)?;
        Ok(tempfile::Builder::new()
            .prefix(".parcel-")
            .suffix(".partial")
            .tempfile_in(&self.job.folder)?)
    }

    fn finish(
        &self,
        mut output: tempfile::NamedTempFile,
        name: &str,
    ) -> Result<PathBuf, TransferError> {
        output.as_file().sync_all()?;
        let name = clean_name(name);
        let filename = Path::new(&name);
        let stem = filename
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or(&name);
        let extension = filename
            .extension()
            .and_then(|value| value.to_str())
            .map_or(String::new(), |value| format!(".{value}"));
        for attempt in 0..10_000 {
            self.progress.check()?;
            let candidate = if attempt == 0 {
                name.clone()
            } else {
                format!("{stem} ({attempt}){extension}")
            };
            let path = self.job.folder.join(candidate);
            match output.persist_noclobber(&path) {
                Ok(_) => return Ok(path),
                Err(error) if error.error.kind() == io::ErrorKind::AlreadyExists => {
                    output = error.file
                }
                Err(error) => return Err(error.error.into()),
            }
        }
        Err(TransferError::Failed(
            "Could not choose an unused file name.".into(),
        ))
    }
}

/// The file name in a Content-Disposition header, without any folders in front of it.
fn served_name(header: &str) -> Option<String> {
    // Split at semicolons, but not inside quotes: a file name may contain one.
    let (mut fields, mut quoted, mut escaped) = (vec![String::new()], false, false);
    for character in header.chars() {
        let last = fields.last_mut().unwrap();
        match character {
            _ if escaped => {
                last.push(character);
                escaped = false;
            }
            '\\' if quoted => {
                escaped = true;
                // Some servers send plain Windows paths, so keep it unless it protects a quote.
                last.push(character);
            }
            '"' => {
                quoted = !quoted;
                last.push(character);
            }
            ';' if !quoted => fields.push(String::new()),
            _ => last.push(character),
        }
    }
    let field = |wanted: &str| {
        fields.iter().skip(1).find_map(|field| {
            let (key, value) = field.split_once('=')?;
            let value = value.trim();
            let value = value.strip_prefix('"').and_then(|value| value.strip_suffix('"')).unwrap_or(value);
            key.trim().eq_ignore_ascii_case(wanted).then(|| value.replace("\\\"", "\""))
        })
    };
    let encoded = field("filename*").and_then(|value| {
        let (encoding, rest) = value.split_once('\'')?;
        let (_, name) = rest.split_once('\'')?;
        encoding
            .eq_ignore_ascii_case("utf-8")
            .then(|| percent_encoding::percent_decode_str(name).decode_utf8_lossy().into_owned())
    });
    let name = encoded.or_else(|| field("filename"))?;
    let name = name.rsplit(['/', '\\']).next()?.trim();
    (!name.is_empty()).then(|| clean_name(name))
}

/// Reads the connection ranges a paused download saved on disk.
pub fn saved_segments(storage: &Path, id: u64) -> Vec<Segment> {
    let directory = storage.join("parts").join(id.to_string());
    let Some(plan) = fs::read(directory.join("segments.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<SegmentPlan>(&bytes).ok())
    else {
        return Vec::new();
    };
    plan.parts
        .iter()
        .enumerate()
        .map(|(index, &(start, end))| {
            let received = directory
                .join(format!("{index}.part"))
                .metadata()
                .map(|meta| meta.len())
                .unwrap_or(0)
                .min(end - start + 1);
            Segment {
                start,
                end,
                received,
                link: if received == end - start + 1 { Link::Complete } else { Link::Disconnected },
                note: String::new(),
            }
        })
        .collect()
}

/// Statuses worth retrying: timeouts, rate limits and server-side errors.
pub fn retryable_status(code: u16) -> bool {
    matches!(code, 408 | 425 | 429 | 500..=599)
}

fn status_hint(code: u16) -> &'static str {
    match code {
        401 => " (sign-in required)",
        403 => " (access denied; the server may block this User-Agent)",
        404 => " (file not found)",
        410 => " (file removed)",
        429 => " (too many requests)",
        _ => "",
    }
}

fn content_range(response: &ureq::Response) -> Option<(u64, u64, u64)> {
    let header = response.header("Content-Range")?.strip_prefix("bytes ")?;
    let (extent, total) = header.split_once('/')?;
    let (start, end) = extent.split_once('-')?;
    let range = (start.parse().ok()?, end.parse().ok()?, total.parse().ok()?);
    (range.0 <= range.1 && range.1 < range.2).then_some(range)
}

#[cfg(test)]
#[path = "transfer_tests.rs"]
mod tests;
