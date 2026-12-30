use crate::model::{
    blender_release_url, clean_name, file_name, now_ms, Category, Download, Event, Library, Queue,
    Schedule, Settings, State, TaskOptions,
};
use crate::transfer::{self, Network, Progress, RateLimit, TransferError};
use chrono::{Datelike, Local, Timelike};
use std::collections::{HashMap, HashSet, VecDeque};
use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{atomic::Ordering::Relaxed, mpsc, Arc};
use std::time::{Duration, Instant};

type Completion = (u64, Result<PathBuf, TransferError>);

struct Running {
    progress: Arc<Progress>,
    queue: Option<u64>,
    requeue: bool,
    last_bytes: u64,
    last_sample: Instant,
    /// Network bytes already added to today's transfer total.
    counted: u64,
    /// This download's own speed limit, adjustable while it runs.
    own_limit: Arc<RateLimit>,
}

const MAX_EVENTS: usize = 200;

pub struct Manager {
    pub library: Library,
    pub active_queues: HashSet<u64>,
    pub notice: Option<String>,
    running: HashMap<u64, Running>,
    storage: Option<PathBuf>,
    /// Failed attempts so far, per task, for automatic retries.
    attempts: HashMap<u64, u32>,
    /// When each task waiting for an automatic retry should start again, and its queue.
    retry_at: HashMap<u64, (Instant, Option<u64>)>,
    /// Tasks resumed together that wait for a free place, in order.
    waiting: VecDeque<u64>,
    lock: Option<File>,
    /// File names the browser gave for links that are about to be added.
    pub suggested: HashMap<String, String>,
    /// Virus-scan verdicts coming back from the scanner threads.
    scans: (mpsc::Sender<(u64, crate::model::ScanState, String)>, mpsc::Receiver<(u64, crate::model::ScanState, String)>),
    sender: mpsc::Sender<Completion>,
    receiver: mpsc::Receiver<Completion>,
    limit: Arc<RateLimit>,
    saved_at: Instant,
}

impl Manager {
    pub fn new(storage: Option<PathBuf>) -> Self {
        let (sender, receiver) = mpsc::channel();
        let mut notice = None;
        let mut lock = None;
        let mut library = Library::default();
        if let Some(path) = &storage {
            match open_library(path) {
                Ok((opened, file)) => {
                    library = opened;
                    lock = Some(file);
                }
                Err(error) => {
                    notice = Some(format!("Could not open the download library. {error}"))
                }
            }
        }
        if crate::model::OLD_USER_AGENT_PREFIXES.iter().any(|old| library.settings.user_agent.starts_with(old)) {
            library.settings.user_agent = crate::model::DEFAULT_USER_AGENT.into();
        }
        let limit = Arc::new(RateLimit::new(library.settings.limit_kib));
        // The schedule may already be in force; tick() keeps it current.
        Self {
            library,
            active_queues: HashSet::new(),
            notice,
            running: HashMap::new(),
            storage,
            attempts: HashMap::new(),
            suggested: HashMap::new(),
            retry_at: HashMap::new(),
            waiting: VecDeque::new(),
            lock,
            scans: mpsc::channel(),
            sender,
            receiver,
            limit,
            saved_at: Instant::now(),
        }
    }

    /// Per-connection ranges for a task: live while it runs, from disk while paused.
    pub fn segments(&self, id: u64) -> Vec<transfer::Segment> {
        if let Some(running) = self.running.get(&id) {
            return running.progress.segments();
        }
        self.storage
            .as_deref()
            .map(|storage| transfer::saved_segments(storage, id))
            .unwrap_or_default()
    }

    /// Sets a download's own speed limit (KiB/s, 0 = none); takes effect at once if it's running.
    pub fn set_task_limit(&mut self, id: u64, limit_kib: u64) {
        if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
            job.options.limit_kib = limit_kib;
        }
        if let Some(running) = self.running.get(&id) {
            running.own_limit.update(limit_kib);
        }
        self.save();
    }

    pub fn set_priority(&mut self, id: u64, priority: i8) {
        if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
            job.options.priority = priority.clamp(-1, 1);
        }
        self.save();
    }

    /// Starts a Windows Defender scan of a finished download in the background.
    fn start_scan(sender: mpsc::Sender<(u64, crate::model::ScanState, String)>, id: u64, target: PathBuf) {
        std::thread::spawn(move || {
            let (verdict, note) = match crate::scan::Scanner::find() {
                Some(scanner) => {
                    let verdict = scanner.scan(&target);
                    let note = match &verdict {
                        crate::model::ScanState::Threat(name) => scanner.threat_note(name),
                        _ => String::new(),
                    };
                    (verdict, note)
                }
                None => (crate::model::ScanState::Skipped("No virus scanner was found on this computer.".into()), String::new()),
            };
            let _ = sender.send((id, verdict, note));
        });
    }

    fn poll_scans(&mut self) {
        while let Ok((id, verdict, note)) = self.scans.1.try_recv() {
            let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) else { continue };
            if let crate::model::ScanState::Threat(name) = &verdict {
                job.note = note;
                let (job_copy, message) = (job.clone(), format!("Threat found: {name}. {}", job.note));
                job.scan = Some(verdict);
                Self::record(&mut self.library, &job_copy, false, message);
            } else {
                job.scan = Some(verdict);
            }
            self.save();
        }
    }

    /// Earlier tasks for the same link, newest first.
    pub fn existing(&self, link: &str) -> Vec<u64> {
        self.library
            .downloads
            .iter()
            .rev()
            .filter(|job| crate::model::same_link(&job.url, link))
            .map(|job| job.id)
            .collect()
    }

    /// The speed limit in force now: the schedule's during its hours, otherwise the normal one.
    pub fn effective_limit(&self) -> u64 {
        let now = Local::now();
        self.library
            .settings
            .limit_schedule
            .limit_at(now.weekday().num_days_from_monday(), now.hour() * 60 + now.minute())
            .unwrap_or(self.library.settings.limit_kib)
    }

    pub fn is_running(&self, id: u64) -> bool {
        self.running.contains_key(&id)
    }

    pub fn enabled(&self) -> bool {
        self.lock.is_some()
    }

    pub fn save(&mut self) {
        if self.enabled() {
            let path = self.storage.as_ref().unwrap().join("library.json");
            if let Err(error) = self.library.save(&path) {
                self.notice = Some(format!("Could not save the download library. {error}"));
            }
            self.saved_at = Instant::now();
        }
    }

    pub fn apply(&mut self, settings: Settings) {
        self.limit.update(settings.limit_kib);
        self.library.settings = settings;
        self.save();
    }

    pub fn add(
        &mut self,
        input: &str,
        folder: &Path,
        start: bool,
        queue: u64,
        options: TaskOptions,
        rename: &str,
    ) -> Result<usize, String> {
        if !self.enabled() {
            return Err("The download library is unavailable.".into());
        }
        if !folder.is_absolute() {
            return Err("Enter an absolute folder path, such as your Downloads folder.".into());
        }
        let mut lines = Vec::new();
        for line in input.lines().map(str::trim).filter(|line| !line.is_empty()) {
            lines.extend(crate::model::expand_pattern(line)?);
        }
        let urls: Vec<_> = lines
            .iter()
            .map(|line| line.as_str())
            .map(|line| {
                let url = url::Url::parse(line)
                    .map_err(|_| "Enter a complete HTTP or HTTPS link on each line.")?;
                if url.scheme() == "magnet" && crate::torrent::is_torrent(line) {
                    return Ok(url);
                }
                if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
                    return Err("Enter a complete HTTP or HTTPS link on each line.");
                }
                Ok(blender_release_url(&url).unwrap_or(url))
            })
            .collect::<Result<_, _>>()?;
        if urls.is_empty() {
            return Err("Paste at least one link to download.".into());
        }
        let count = urls.len();
        if count > 1 && !rename.trim().is_empty() {
            return Err("A file name can only be set when adding a single link.".into());
        }
        let mut ids = Vec::with_capacity(count);
        for url in urls {
            self.library.next_id += 1;
            let id = self.library.next_id;
            ids.push(id);
            let video = crate::video::is_video_page(url.as_str());
            let torrent = crate::torrent::is_torrent(url.as_str());
            let name = if !rename.trim().is_empty() {
                clean_name(rename.trim())
            } else if let Some(name) = self.suggested.remove(url.as_str()) {
                clean_name(&name)
            } else if crate::mega::is_link(url.as_str()) {
                crate::mega::placeholder_name(url.as_str())
            } else if torrent {
                crate::torrent::placeholder_name(url.as_str())
            } else if video {
                crate::video::placeholder_name(url.as_str())
            } else {
                file_name(&url)
            };
            self.library.downloads.push(Download {
                id,
                queue,
                category: if video { Category::Media } else { Category::from_name(&name) },
                name,
                url: url.into(),
                folder: folder.into(),
                state: State::Queued,
                received: 0,
                total: None,
                note: String::new(),
                saved_file: None,
                bytes_per_second: 0.0,
                options: options.clone(),
                created: now_ms(),
                finished: None,
                scan: None,
            });
        }
        if start {
            if count == 1 {
                self.start(ids[0], None);
            } else {
                self.active_queues.insert(queue);
            }
        }
        self.save();
        Ok(count)
    }

    pub fn start(&mut self, id: u64, queue: Option<u64>) {
        if !self.enabled() || self.running.contains_key(&id) {
            return;
        }
        let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) else {
            return;
        };
        if job.state == State::Complete {
            return;
        }
        if let Some(url) = url::Url::parse(&job.url)
            .ok()
            .and_then(|url| blender_release_url(&url))
        {
            job.name = file_name(&url);
            job.category = Category::from_name(&job.name);
            job.url = url.into();
            job.received = 0;
            job.total = None;
        }
        job.state = State::Downloading;
        job.note.clear();
        job.bytes_per_second = 0.0;
        let progress = Arc::new(Progress::new());
        let job = job.clone();
        let storage = self.storage.clone().unwrap();
        let limit = self.limit.clone();
        let settings = &self.library.settings;
        let connections = job
            .options
            .connections
            .unwrap_or(settings.connections)
            .clamp(1, 32);
        let network = Network {
            user_agent: settings.user_agent.clone(),
            connect_timeout: Duration::from_secs(settings.connect_timeout_secs.clamp(2, 300)),
            read_timeout: Duration::from_secs(settings.read_timeout_secs.clamp(2, 600)),
            proxy: settings.proxy.clone(),
        };
        let sender = self.sender.clone();
        let worker_progress = progress.clone();
        let own_limit = Arc::new(RateLimit::new(job.options.limit_kib));
        let worker_own_limit = own_limit.clone();
        let (limit_kib, proxy) = (crate::model::tighter_limit(self.effective_limit(), job.options.limit_kib), settings.proxy.clone());
        let result = std::thread::Builder::new()
            .name(format!("download-{id}"))
            .spawn(move || {
                let outcome = if crate::torrent::is_torrent(&job.url) {
                    crate::torrent::run(&job, crate::torrent::find_aria2().as_deref(), limit_kib, &proxy, worker_progress)
                } else if crate::video::is_video_page(&job.url) {
                    crate::video::ready_tools(&proxy, &worker_progress)
                        .and_then(|tools| crate::video::run(&job, &tools, limit_kib, &proxy, worker_progress))
                } else {
                    transfer::run(&job, &storage, connections, worker_progress, limit, worker_own_limit, &network)
                };
                let _ = sender.send((id, outcome));
            });
        match result {
            Ok(_) => {
                self.running.insert(
                    id,
                    Running {
                        progress,
                        queue,
                        requeue: false,
                        last_bytes: 0,
                        last_sample: Instant::now(),
                        counted: 0,
                        own_limit,
                    },
                );
            }
            Err(error) => {
                if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
                    job.state = State::Failed;
                    job.note = error.to_string();
                }
            }
        }
        self.save();
    }

    /// Starts a task by hand, resetting its automatic-retry count.
    pub fn resume(&mut self, id: u64) {
        self.attempts.remove(&id);
        self.retry_at.remove(&id);
        self.start(id, None);
    }

    /// Resumes several tasks, no more at a time than the settings allow. The rest wait their turn.
    pub fn resume_many(&mut self, ids: &[u64]) {
        if let [id] = ids {
            return self.resume(*id);
        }
        if !self.enabled() {
            return;
        }
        for job in &mut self.library.downloads {
            if ids.contains(&job.id) && matches!(job.state, State::Queued | State::Paused | State::Failed) && !self.waiting.contains(&job.id) {
                job.state = State::Queued;
                job.note.clear();
                self.attempts.remove(&job.id);
                self.retry_at.remove(&job.id);
                self.waiting.push_back(job.id);
            }
        }
        self.start_waiting();
        self.save();
    }

    /// True while a task resumed together with others waits for a free place.
    pub fn is_waiting(&self, id: u64) -> bool {
        self.waiting.contains(&id)
    }

    fn start_waiting(&mut self) {
        while self.running.len() < self.library.settings.simultaneous.clamp(1, 12) {
            let Some(id) = self.waiting.pop_front() else { break };
            self.start(id, None);
        }
    }

    /// True while a failed task waits for an automatic retry.
    pub fn retrying(&self, id: u64) -> bool {
        self.retry_at.contains_key(&id)
    }

    /// Throws away progress and downloads the task again from the start.
    pub fn redownload(&mut self, id: u64) {
        if !self.enabled() || self.running.contains_key(&id) {
            return;
        }
        self.discard_parts(id);
        if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
            job.state = State::Queued;
            job.received = 0;
            job.total = None;
            job.saved_file = None;
            job.finished = None;
            job.note.clear();
        }
        self.resume(id);
    }

    fn discard_parts(&mut self, id: u64) {
        let Some(storage) = &self.storage else { return };
        let parts = storage.join("parts").join(id.to_string());
        if parts.is_dir() {
            if let Err(error) = std::fs::remove_dir_all(parts) {
                self.notice = Some(format!("Could not remove the unfinished data. {error}"));
            }
        }
    }

    fn record(library: &mut Library, job: &Download, ok: bool, message: String) {
        library.events.push(Event {
            at: now_ms(),
            task: job.id,
            name: job.name.clone(),
            ok,
            message,
        });
        let excess = library.events.len().saturating_sub(MAX_EVENTS);
        library.events.drain(..excess);
    }

    pub fn pause(&mut self, id: u64, requeue: bool) {
        self.waiting.retain(|waiting| *waiting != id);
        if self.retry_at.remove(&id).is_some() {
            if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
                job.note = "Automatic retry cancelled.".into();
            }
        }
        if let Some(running) = self.running.get_mut(&id) {
            running.requeue = requeue;
            running.progress.cancelled.store(true, Relaxed);
            if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
                job.state = State::Pausing;
                job.bytes_per_second = 0.0;
            }
        }
    }

    pub fn stop_queue(&mut self, queue: u64) {
        self.active_queues.remove(&queue);
        let ids: Vec<_> = self
            .running
            .iter()
            .filter(|(_, running)| {
                running.queue == Some(queue) && !running.progress.cancelled.load(Relaxed)
            })
            .map(|(&id, _)| id)
            .collect();
        for id in ids {
            self.pause(id, true);
        }
    }

    pub fn pause_all(&mut self) {
        self.active_queues.clear();
        self.retry_at.clear();
        self.waiting.clear();
        for id in self.running.keys().copied().collect::<Vec<_>>() {
            self.pause(id, false);
        }
    }

    pub fn requeue(&mut self, id: u64) {
        if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
            if matches!(job.state, State::Paused | State::Failed) {
                job.state = State::Queued;
                job.note.clear();
                self.save();
            }
        }
    }

    pub fn create_queue(&mut self, name: &str) -> Result<u64, String> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 36 {
            return Err("Enter a queue name with 1 to 36 characters.".into());
        }
        if self
            .library
            .queues
            .iter()
            .any(|queue| queue.name.eq_ignore_ascii_case(name))
        {
            return Err("A queue with this name already exists.".into());
        }
        let id = self
            .library
            .queues
            .iter()
            .map(|queue| queue.id)
            .max()
            .unwrap_or(0)
            + 1;
        self.library.queues.push(Queue {
            id,
            name: name.into(),
            schedule: Schedule::default(),
        });
        self.save();
        Ok(id)
    }

    pub fn move_to_queue(&mut self, id: u64, queue: u64) {
        if let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) {
            if !job.state.active() && job.state != State::Complete {
                job.queue = queue;
                job.state = State::Queued;
                self.save();
            }
        }
    }

    pub fn move_in_queue(&mut self, id: u64, earlier: bool) {
        let jobs = &mut self.library.downloads;
        let Some(current) = jobs
            .iter()
            .position(|job| job.id == id && job.state == State::Queued)
        else {
            return;
        };
        let queue = jobs[current].queue;
        let same_queue = |job: &Download| job.state == State::Queued && job.queue == queue;
        let other = if earlier {
            jobs[..current].iter().rposition(same_queue)
        } else {
            jobs[current + 1..]
                .iter()
                .position(same_queue)
                .map(|position| position + current + 1)
        };
        if let Some(other) = other {
            jobs.swap(current, other);
            self.save();
        }
    }

    /// Removes a task from the list; optionally deletes its finished file too.
    pub fn remove(&mut self, id: u64, delete_file: bool) {
        if !self.enabled() || self.running.contains_key(&id) {
            return;
        }
        let saved = self
            .library
            .downloads
            .iter()
            .find(|job| job.id == id)
            .and_then(|job| job.saved_file.clone());
        self.library.downloads.retain(|job| job.id != id);
        self.waiting.retain(|waiting| *waiting != id);
        self.attempts.remove(&id);
        self.retry_at.remove(&id);
        self.discard_parts(id);
        if delete_file {
            if let Some(path) = saved.filter(|path| path.is_file()) {
                if let Err(error) = std::fs::remove_file(&path) {
                    self.notice = Some(format!("Could not delete {}. {error}", path.display()));
                }
            }
        }
        self.save();
    }

    pub fn tick(&mut self) {
        self.poll_workers();
        self.poll_scans();
        self.limit.update(self.effective_limit());
        if !self.enabled() {
            return;
        }
        let now = Instant::now();
        let due: Vec<_> = self
            .retry_at
            .iter()
            .filter(|(_, (at, _))| *at <= now)
            .map(|(&id, &(_, queue))| (id, queue))
            .collect();
        for (id, queue) in due {
            self.retry_at.remove(&id);
            self.start(id, queue);
        }
        self.poll_schedule();
        self.start_waiting();
        if !self.active_queues.is_empty() {
            let mut waiting: Vec<&Download> = self
                .library
                .downloads
                .iter()
                .filter(|job| job.state == State::Queued && self.active_queues.contains(&job.queue))
                .collect();
            waiting.sort_by_key(|job| std::cmp::Reverse(job.options.priority));
            let pending: Vec<_> = waiting
                .into_iter()
                .take(
                    self.library
                        .settings
                        .simultaneous
                        .clamp(1, 12)
                        .saturating_sub(self.running.len()),
                )
                .map(|job| (job.id, job.queue))
                .collect();
            for (id, queue) in pending {
                self.start(id, Some(queue));
            }
            self.active_queues.retain(|queue| {
                self.running
                    .values()
                    .any(|running| running.queue == Some(*queue))
                    || self
                        .library
                        .downloads
                        .iter()
                        .any(|job| job.queue == *queue && job.state == State::Queued)
            });
        }
        if !self.running.is_empty() && self.saved_at.elapsed() >= Duration::from_secs(2) {
            self.save();
        }
    }

    fn poll_workers(&mut self) {
        let today = Local::now().format("%Y-%m-%d").to_string();
        let mut transferred = 0_u64;
        for job in &mut self.library.downloads {
            let Some(running) = self.running.get_mut(&job.id) else {
                continue;
            };
            let fresh = running.progress.fresh.load(Relaxed);
            transferred += fresh.saturating_sub(running.counted);
            running.counted = running.counted.max(fresh);
            let received = running.progress.received.load(Relaxed);
            let total = running.progress.total();
            if total.is_some() || received > 0 {
                job.received = received;
                job.total = total;
            }
            if let Some(name) = running.progress.name.lock().unwrap().take() {
                job.category = Category::from_name(&name);
                job.name = name;
            }
            let elapsed = running.last_sample.elapsed();
            if elapsed >= Duration::from_millis(400) && job.state == State::Downloading {
                let measured =
                    received.saturating_sub(running.last_bytes) as f64 / elapsed.as_secs_f64();
                job.bytes_per_second = if received < running.last_bytes {
                    0.0
                } else {
                    job.bytes_per_second * 0.45 + measured * 0.55
                };
                running.last_sample = Instant::now();
                running.last_bytes = received;
            }
        }
        while let Ok((id, outcome)) = self.receiver.try_recv() {
            let running = self.running.remove(&id);
            if let Some(running) = &running {
                transferred += running
                    .progress
                    .fresh
                    .load(Relaxed)
                    .saturating_sub(running.counted);
            }
            let Some(job) = self.library.downloads.iter_mut().find(|job| job.id == id) else {
                continue;
            };
            job.bytes_per_second = 0.0;
            match outcome {
                Ok(path) => {
                    job.state = State::Complete;
                    if let Some(name) = path.file_name().and_then(|name| name.to_str()) {
                        job.name = name.into();
                        job.category = Category::from_name(name);
                    }
                    job.saved_file = Some(path);
                    if let Some(running) = &running {
                        job.received = running.progress.received.load(Relaxed);
                    }
                    job.total = Some(job.received);
                    job.note.clear();
                    job.finished = Some(now_ms());
                    self.attempts.remove(&id);
                    if self.library.settings.scan_downloads {
                        if let Some(target) = job.saved_file.clone() {
                            job.scan = Some(crate::model::ScanState::Scanning);
                            Self::start_scan(self.scans.0.clone(), id, target);
                        }
                    }
                    let job = job.clone();
                    Self::record(&mut self.library, &job, true, "Download complete".into());
                }
                Err(_)
                    if running
                        .as_ref()
                        .is_some_and(|running| running.progress.cancelled.load(Relaxed)) =>
                {
                    let running = running.unwrap();
                    job.state = if running.requeue {
                        State::Queued
                    } else {
                        State::Paused
                    };
                    if !running.progress.resumable.load(Relaxed) && job.received > 0 {
                        job.received = 0;
                        job.note =
                            "This server requires restarting the file from the beginning.".into();
                    }
                }
                Err(error @ (TransferError::Failed(_) | TransferError::Busy(_) | TransferError::Rejected(_))) => {
                    let (message, retryable) = match error {
                        TransferError::Failed(message) | TransferError::Busy(message) => (message, true),
                        TransferError::Rejected(message) => (message, false),
                        _ => unreachable!(),
                    };
                    job.state = State::Failed;
                    let tries = if retryable { self.library.settings.max_tries.clamp(1, 20) } else { 1 };
                    let attempt = {
                        let count = self.attempts.entry(id).or_insert(0);
                        *count += 1;
                        *count
                    };
                    if attempt < tries {
                        let wait = self.library.settings.retry_wait_secs.min(3600);
                        job.note = format!(
                            "{message} Retrying in {wait}s (attempt {} of {tries}).",
                            attempt + 1
                        );
                        let queue = running.as_ref().and_then(|running| running.queue);
                        self.retry_at
                            .insert(id, (Instant::now() + Duration::from_secs(wait), queue));
                    } else {
                        job.note = message.clone();
                        self.attempts.remove(&id);
                        let job = job.clone();
                        Self::record(&mut self.library, &job, false, message);
                    }
                }
                Err(TransferError::Quota(seconds)) => {
                    // Not a failure: MEGA's free quota refills over time, so wait and carry on.
                    let wait = seconds.unwrap_or(30 * 60).clamp(60, 6 * 3600);
                    let at = Local::now() + chrono::Duration::seconds(wait as i64);
                    job.state = State::Failed;
                    job.note = format!(
                        "MEGA's free transfer limit is used up. ByteBoost will continue at {} (about {}). Downloaded parts are kept.",
                        at.format("%H:%M"),
                        crate::model::duration_words(wait)
                    );
                    let queue = running.as_ref().and_then(|running| running.queue);
                    self.retry_at.insert(id, (Instant::now() + Duration::from_secs(wait), queue));
                }
                Err(TransferError::Folder(entries)) => {
                    let parent = job.clone();
                    self.expand_folder(parent, entries);
                }
                Err(_) => {
                    job.state = State::Paused;
                    job.note = "Transfer interrupted. Resume to continue.".into();
                }
            }
            self.save();
        }
        if transferred > 0 {
            *self.library.daily.entry(today).or_insert(0) += transferred;
        }
    }

    /// Replaces a shared MEGA folder task with one task per file, kept in the folder's layout.
    fn expand_folder(&mut self, parent: Download, entries: Vec<crate::mega::Entry>) {
        self.library.downloads.retain(|job| job.id != parent.id);
        let count = entries.len();
        for entry in entries {
            if !self.existing(&entry.link).is_empty() {
                continue;
            }
            self.library.next_id += 1;
            let options = parent.options.clone();
            self.library.downloads.push(Download {
                id: self.library.next_id,
                queue: parent.queue,
                category: Category::from_name(&entry.name),
                name: entry.name,
                url: entry.link,
                folder: parent.folder.join(&entry.folder),
                state: State::Queued,
                received: 0,
                total: Some(entry.size),
                note: String::new(),
                saved_file: None,
                bytes_per_second: 0.0,
                options,
                created: now_ms(),
                finished: None,
                scan: None,
            });
        }
        self.active_queues.insert(parent.queue);
        let mut summary = parent.clone();
        summary.name = format!("{count} files from a shared MEGA folder");
        Self::record(&mut self.library, &summary, true, format!("Added {count} files from a shared MEGA folder"));
    }

    fn poll_schedule(&mut self) {
        self.poll_schedule_at(Local::now());
    }

    fn poll_schedule_at(&mut self, now: chrono::DateTime<Local>) {
        let minute_stamp = now.timestamp().div_euclid(60);
        let minute_of_day = now.hour() * 60 + now.minute();
        let today = now.weekday().num_days_from_monday();
        let mut changes = Vec::new();
        for queue in &mut self.library.queues {
            let schedule = &mut queue.schedule;
            if !schedule.enabled {
                continue;
            }
            let selected_day = |day| (schedule.days & (1_u8 << day)) != 0;
            let start_time = minute(&schedule.start);
            let end_time = minute(&schedule.end);
            if selected_day(today)
                && start_time == Some(minute_of_day)
                && schedule.last_start != Some(minute_stamp)
            {
                schedule.last_start = Some(minute_stamp);
                changes.push((queue.id, true));
            }
            let stop_day = if matches!((start_time, end_time), (Some(start), Some(end)) if end < start)
            {
                (today + 6) % 7
            } else {
                today
            };
            if schedule.stop
                && selected_day(stop_day)
                && end_time == Some(minute_of_day)
                && schedule.last_stop != Some(minute_stamp)
            {
                schedule.last_stop = Some(minute_stamp);
                changes.push((queue.id, false));
            }
        }
        if !changes.is_empty() {
            for (queue, start) in changes {
                if start {
                    self.active_queues.insert(queue);
                } else {
                    self.stop_queue(queue);
                }
            }
            self.save();
        }
    }
}

impl Drop for Manager {
    fn drop(&mut self) {
        for running in self.running.values() {
            running.progress.cancelled.store(true, Relaxed);
        }
        self.save();
    }
}

fn open_library(directory: &Path) -> Result<(Library, File), Box<dyn std::error::Error>> {
    std::fs::create_dir_all(directory)?;
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(directory.join("library.lock"))?;
    lock.try_lock()?;
    Ok((Library::load(&directory.join("library.json"))?, lock))
}

pub fn minute(text: &str) -> Option<u32> {
    let (hour, minute) = text.trim().split_once(':')?;
    let (hour, minute): (u32, u32) = (hour.parse().ok()?, minute.parse().ok()?);
    (hour < 24 && minute < 60).then_some(hour * 60 + minute)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn separate_queues_dispatch_only_once_and_stop_after_midnight() {
        let mut manager = Manager::new(None);
        let custom = manager.create_queue("Overnight").unwrap();
        let schedule = &mut manager.library.queues[1].schedule;
        schedule.enabled = true;
        schedule.stop = true;
        schedule.days = 1;
        let start = Local
            .with_ymd_and_hms(2026, 6, 1, 23, 0, 0)
            .single()
            .unwrap();
        let end = Local
            .with_ymd_and_hms(2026, 6, 2, 7, 30, 0)
            .single()
            .unwrap();
        manager.poll_schedule_at(start);
        assert_eq!(manager.active_queues, HashSet::from([custom]));
        manager.stop_queue(custom);
        manager.poll_schedule_at(start);
        assert!(manager.active_queues.is_empty());
        manager.active_queues.extend([0, custom]);
        manager.poll_schedule_at(end);
        assert_eq!(manager.active_queues, HashSet::from([0]));
    }

    #[test]
    fn records_queue_order_and_recovers_it_on_restart() {
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        let other = manager.create_queue("Work").unwrap();
        let folder = storage.path();
        manager
            .add(
                "https://example.com/first.bin\nhttps://example.com/second.bin",
                folder,
                false,
                other,
                TaskOptions::default(),
                "",
            )
            .unwrap();
        manager
            .add("https://example.com/third.bin", folder, false, 0, TaskOptions::default(), "")
            .unwrap();
        manager.move_in_queue(1, false);
        manager.move_to_queue(3, other);
        drop(manager);
        let reopened = Manager::new(Some(storage.path().to_path_buf()));
        let jobs: Vec<_> = reopened
            .library
            .downloads
            .iter()
            .map(|job| (job.id, job.queue))
            .collect();
        assert_eq!(jobs, [(2, other), (1, other), (3, other)]);
    }

    #[test]
    fn tasks_resumed_together_take_turns() {
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        // A server that accepts connections but never answers keeps the tasks running.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let link = |n| format!("http://{}/{n}.bin", server.local_addr().unwrap());
        let links: Vec<_> = (1..=5).map(link).collect();
        manager.add(&links.join("\n"), storage.path(), false, 0, TaskOptions::default(), "").unwrap();
        manager.library.settings.simultaneous = 2;
        manager.resume_many(&[1, 2, 3, 4, 5]);
        let running = |manager: &Manager| (1..=5).filter(|id| manager.is_running(*id)).collect::<Vec<_>>();
        assert_eq!(running(&manager), [1, 2]);
        manager.pause(3, false);
        manager.remove(4, false);
        assert!(!manager.is_waiting(3) && !manager.is_waiting(4) && manager.is_waiting(5));
        manager.library.settings.simultaneous = 3;
        manager.tick();
        assert_eq!(running(&manager), [1, 2, 5]);
        manager.pause_all();
    }

    #[test]
    fn several_links_can_each_have_a_name() {
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        manager.suggested.insert("https://example.com/b?x=1".into(), "nasa-1.jpg".into());
        manager.add("https://example.com/a.zip\nhttps://example.com/b?x=1", storage.path(), false, 0, TaskOptions::default(), "").unwrap();
        let names: Vec<_> = manager.library.downloads.iter().map(|job| job.name.as_str()).collect();
        assert_eq!(names, ["a.zip", "nasa-1.jpg"]);
        assert!(manager.suggested.is_empty());
    }

    #[test]
    fn retries_failed_downloads_then_records_one_failure_event() {
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        manager.library.settings.max_tries = 3;
        manager.library.settings.retry_wait_secs = 0;
        manager.library.settings.connect_timeout_secs = 2;
        // Nothing listens on port 9 of localhost, so every attempt fails quickly.
        manager
            .add("http://127.0.0.1:9/file.bin", storage.path(), true, 0, TaskOptions::default(), "renamed.bin")
            .unwrap();
        let id = manager.library.downloads[0].id;
        assert_eq!(manager.library.downloads[0].name, "renamed.bin");
        let deadline = Instant::now() + Duration::from_secs(20);
        while Instant::now() < deadline {
            manager.tick();
            let job = &manager.library.downloads[0];
            if job.state == State::Failed && !manager.retrying(id) && !manager.running.contains_key(&id) {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(manager.library.downloads[0].state, State::Failed);
        assert!(!manager.retrying(id));
        let failures: Vec<_> = manager.library.events.iter().filter(|e| !e.ok).collect();
        assert_eq!(failures.len(), 1, "only the final attempt should notify");
        assert!(!manager.attempts.contains_key(&id));

        manager.remove(id, true);
        assert!(manager.library.downloads.is_empty());
    }

    #[test]
    fn expands_batch_patterns_and_finds_earlier_downloads() {
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        let added = manager
            .add("https://example.com/photo[001-012].jpg", storage.path(), false, 0, TaskOptions::default(), "")
            .unwrap();
        assert_eq!(added, 12);
        assert_eq!(manager.library.downloads[0].url, "https://example.com/photo001.jpg");
        assert_eq!(manager.library.downloads[11].url, "https://example.com/photo012.jpg");
        assert_eq!(manager.existing("https://example.com/photo005.jpg#top").len(), 1);
        assert!(manager.existing("https://example.com/photo013.jpg").is_empty());
        assert!(manager.add("https://example.com/[1-999999]", storage.path(), false, 0, TaskOptions::default(), "").is_err());
    }

    #[test]
    fn rejects_a_file_name_for_several_links() {
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        let error = manager
            .add("https://example.com/a\nhttps://example.com/b", storage.path(), false, 0, TaskOptions::default(), "x.bin")
            .unwrap_err();
        assert!(error.contains("single link"));
    }

    #[test]
    fn does_not_retry_a_download_the_server_refuses() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        let requests = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let served = requests.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buffer = [0; 2048];
                let _ = stream.read(&mut buffer);
                served.fetch_add(1, Relaxed);
                let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
            }
        });
        let storage = tempfile::tempdir().unwrap();
        let mut manager = Manager::new(Some(storage.path().to_path_buf()));
        manager.library.settings.max_tries = 5;
        manager.library.settings.retry_wait_secs = 0;
        manager
            .add(&format!("http://{address}/file.bin"), storage.path(), true, 0, TaskOptions::default(), "")
            .unwrap();
        let id = manager.library.downloads[0].id;
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline
            && (manager.running.contains_key(&id) || manager.library.downloads[0].state != State::Failed)
        {
            manager.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        for _ in 0..10 {
            manager.tick();
            std::thread::sleep(Duration::from_millis(20));
        }
        let job = &manager.library.downloads[0];
        assert_eq!(job.state, State::Failed);
        assert!(job.note.contains("403"), "note was {:?}", job.note);
        assert!(!manager.retrying(id), "a 403 must not be retried");
        assert_eq!(requests.load(Relaxed), 1, "only one request should reach the server");
        assert_eq!(manager.library.events.iter().filter(|e| !e.ok).count(), 1);
    }
}
