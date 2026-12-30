//! Everything between the screens (`ui/index.html`) and the engine: it carries out what the page
//! asks, keeps the engine going, and describes the current state for the page as JSON.
//!
//! It never touches a window. What a window must do is put in `todo`, and `main.rs` does it.

use crate::manager::{minute, Manager};
use crate::model::{now_ms, Download, Event, ScanState, Settings, State, TaskOptions, APP_NAME, DEFAULT_USER_AGENT, VERSION};
use crate::notify::{Choice, Notice, Notifier};
use crate::update::{Release, Restart};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// Which window: the app itself, the small form for a download caught in the browser, or the
/// steps for adding the extension, which stay above the browser.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Main,
    Form,
    Steps,
}

/// Something for `main.rs` to do with a window.
#[derive(Debug, PartialEq)]
pub enum Do {
    /// Open the window, or bring it to the front.
    Open(Pane),
    Close(Pane),
    /// Run one of the page's functions with an answer.
    Tell(Pane, &'static str, Value),
    Quit,
}

type Wake = Arc<dyn Fn() + Send + Sync>;
type Checking = (Option<Result<String, String>>, Result<Option<Release>, String>);

#[derive(Default)]
struct Updates {
    checking: Option<Receiver<Checking>>,
    tools: Option<Result<String, String>>,
    app: Option<Result<Option<Release>, String>>,
    installing: Option<Receiver<Result<PathBuf, String>>>,
    install_error: Option<String>,
    started: bool,
    /// Whether the person asked for the install under way.
    by_hand: bool,
    /// A downloaded update (version, helper) waiting for a quiet moment.
    ready: Option<(String, PathBuf)>,
    /// Since when ByteBoost has had nothing to do, out of sight.
    quiet: Option<Instant>,
}

struct Check {
    progress: Arc<crate::checksum::Progress>,
    done: Receiver<Result<Option<String>, String>>,
    algorithm: crate::checksum::Algorithm,
    expected: String,
}

struct Search {
    scan: Arc<crate::grabber::Scan>,
    done: Receiver<Result<Vec<crate::grabber::Found>, String>>,
}

pub struct App {
    pub manager: Manager,
    pub todo: Vec<Do>,
    /// Which windows are open; kept by `main.rs`.
    pub open: Vec<Pane>,
    pub quitting: bool,
    wake: Wake,
    /// The download whose parts the page shows.
    pick: Option<u64>,
    /// What "pause all" stopped, so "continue all" brings it back.
    held: (Vec<u64>, Vec<u64>),
    notifier: Option<Notifier>,
    /// Time of the newest event already announced.
    notified_at: i64,
    remote: Option<(crate::remote::Remote, Receiver<crate::remote::Command>)>,
    remote_error: Option<String>,
    remote_shared_at: Instant,
    updates: Updates,
    bridge: Option<Receiver<crate::bridge::Handoff>>,
    bridge_tried: bool,
    /// What the browser sent for the small form.
    handed: Value,
    browsers: Vec<crate::browsers::Browser>,
    extension: Option<PathBuf>,
    /// The browser opened from the steps, and when.
    opened: Option<(String, i64)>,
    /// yt-dlp and ffmpeg locations, looked up again every few seconds.
    tools: Option<(Instant, crate::video::Tools, bool)>,
    check: Option<Check>,
    search: Option<Search>,
    folder_choice: Option<(Pane, bool, Receiver<Option<PathBuf>>)>,
}

impl App {
    pub fn new(storage: PathBuf, wake: Wake) -> Self {
        Self {
            manager: Manager::new(Some(storage)),
            todo: Vec::new(),
            open: Vec::new(),
            quitting: false,
            wake,
            pick: None,
            held: Default::default(),
            notifier: None,
            notified_at: now_ms(),
            remote: None,
            remote_error: None,
            remote_shared_at: Instant::now(),
            updates: Updates::default(),
            bridge: None,
            bridge_tried: false,
            handed: Value::Null,
            browsers: Vec::new(),
            extension: extension_folder(),
            opened: None,
            tools: None,
            check: None,
            search: None,
            folder_choice: None,
        }
    }

    /// Connects to the browser extension and the tray icon.
    pub fn connect(&mut self) {
        let wake = self.wake.clone();
        self.bridge = crate::bridge::start(move || wake());
        self.bridge_tried = true;
        let wake = self.wake.clone();
        self.notifier = Notifier::start(APP_NAME, move || wake());
        if cfg!(feature = "test-port") {
            return;
        }
        // Lets the extension start this ByteBoost when it is closed, and keeps it up to date.
        if let Some(folder) = &self.extension {
            crate::wake::register(folder);
            // Files inside a Mac app are part of its signature and must stay as they are.
            if !cfg!(target_os = "macos") {
                if let Err(error) = crate::extension::refresh(folder) {
                    eprintln!("Could not update the browser extension: {error}");
                }
            }
        }
    }

    fn settings(&self) -> &Settings {
        &self.manager.library.settings
    }

    fn job(&self, id: u64) -> Option<&Download> {
        self.manager.library.downloads.iter().find(|job| job.id == id)
    }

    fn say(&mut self, pane: Pane, text: impl Into<String>) {
        self.todo.push(Do::Tell(pane, "say", json!(text.into())));
    }

    fn working(&self) -> bool {
        self.manager.library.downloads.iter().any(|job| job.state.active() || self.manager.is_running(job.id))
    }

    /// Does the regular work. Returns how long to wait until the next time.
    pub fn tick(&mut self) -> Duration {
        self.manager.tick();
        match crate::notify::take_choice() {
            Some(Choice::Open) => self.todo.push(Do::Open(Pane::Main)),
            Some(Choice::Quit) => self.quit(),
            None => {}
        }
        self.announce();
        self.run_remote();
        self.poll_updates();
        self.take_handoffs();
        self.poll_check();
        self.poll_search();
        self.poll_folder();
        if self.manager.enabled() && self.open.contains(&Pane::Main) {
            if let Some(notice) = self.manager.notice.take() {
                self.say(Pane::Main, notice);
            }
        }
        Duration::from_millis(if self.working() || !self.open.is_empty() { 200 } else { 1000 })
    }

    pub fn quit(&mut self) {
        self.quitting = true;
        self.todo.push(Do::Quit);
    }

    /// Closing the window keeps ByteBoost running behind its tray icon, so downloads and the
    /// browser button go on. Quit is in the icon's menu.
    pub fn close_main(&mut self) {
        if !(self.settings().close_to_tray && crate::notify::in_tray()) {
            // Closing for good is a fine moment for a waiting update, without starting again.
            self.install_update(Restart::No);
            return self.quit();
        }
        self.todo.push(Do::Close(Pane::Main));
        if !std::mem::replace(&mut self.manager.library.settings.tray_explained, true) {
            self.notify("ByteBoost is still running", "Downloads and the browser button keep working. To quit, right-click this icon by the clock.");
        }
        self.manager.save();
    }

    // ------------------------------------------------------------- what the page asks

    /// Carries out a message from a page.
    pub fn obey(&mut self, from: Pane, m: &Value) {
        let word = |key: &str| m[key].as_str().unwrap_or_default().to_owned();
        let on = m["on"].as_bool().unwrap_or(false);
        let id = m["id"].as_u64().unwrap_or(u64::MAX);
        let ids: Vec<u64> = m["ids"].as_array().map(|list| list.iter().filter_map(Value::as_u64).collect()).unwrap_or_default();
        let queue = m["queue"].as_u64().unwrap_or(0);
        match m["c"].as_str().unwrap_or_default() {
            "ready" => {
                self.browsers = crate::browsers::installed();
                if from == Pane::Form {
                    self.todo.push(Do::Tell(from, "handed", self.handed.clone()));
                }
            }
            "pick" => self.pick = m["id"].as_u64(),
            "pause" => ids.iter().for_each(|id| self.manager.pause(*id, false)),
            "resume" => self.manager.resume_many(&ids),
            "pauseAll" => self.pause_all(),
            "resumeAll" => self.resume_all(),
            "remove" => {
                let file = m["file"].as_bool().unwrap_or(false);
                ids.iter().for_each(|id| self.manager.remove(*id, file));
            }
            "requeue" => ids.iter().for_each(|id| self.manager.requeue(*id)),
            "limit" => ids.iter().for_each(|id| self.manager.set_task_limit(*id, m["kib"].as_u64().unwrap_or(0))),
            "priority" => ids.iter().for_each(|id| self.manager.set_priority(*id, m["v"].as_i64().unwrap_or(0).clamp(-1, 1) as i8)),
            "queue" if self.manager.library.queues.iter().any(|q| q.id == queue) => ids.iter().for_each(|id| self.manager.move_to_queue(*id, queue)),
            "move" => self.manager.move_in_queue(id, m["up"].as_bool().unwrap_or(false)),
            "again" => self.manager.redownload(id),
            "open" => {
                if let Some(path) = self.job(id).and_then(|job| job.saved_file.clone()) {
                    self.report(from, open_path(&path));
                }
            }
            "folder" => {
                if let Some(path) = self.job(id).map(|job| job.saved_file.clone().unwrap_or_else(|| job.folder.clone())) {
                    self.report(from, show_in_folder(&path));
                }
            }
            "openFolder" => {
                let folder = self.settings().folder.clone();
                self.report(from, open_path(&folder));
            }
            "copy" => {
                if arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(word("text"))).is_err() {
                    self.say(from, "Could not copy. Try again.");
                }
            }
            "clipboard" if self.settings().clipboard => {
                let links = copied_links();
                if !links.is_empty() {
                    self.todo.push(Do::Tell(from, "clipboardHas", json!(links)));
                }
            }
            // Macs have no paste of their own in a window without a menu.
            "paste" => {
                let text = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()).unwrap_or_default();
                self.todo.push(Do::Tell(from, "pasted", json!(text)));
            }
            "browse" => self.choose_folder(from, false),
            "browseMain" => self.choose_folder(from, true),
            "add" => self.add(from, m),
            "set" => {
                if let Err(error) = self.set(&m["s"]) {
                    self.say(from, error);
                    self.todo.push(Do::Tell(from, "refused", Value::Null));
                }
            }
            "run" if on => _ = self.manager.active_queues.insert(queue),
            "run" => self.manager.stop_queue(queue),
            "schedule" => {
                if let Err(error) = self.schedule(queue, &m["schedule"]) {
                    self.say(from, error);
                }
            }
            "newQueue" => {
                if let Err(error) = self.manager.create_queue(&word("name")) {
                    self.say(from, error);
                }
            }
            "code" => {
                if let Some((remote, _)) = &self.remote {
                    remote.new_code();
                }
            }
            "unpair" => {
                let key = word("key");
                self.manager.library.settings.paired_phones.retain(|phone| phone.key_hash != key);
                self.manager.save();
                if let Some((remote, _)) = &self.remote {
                    remote.set_keys(self.settings().paired_phones.iter().map(|phone| phone.key_hash.clone()).collect());
                }
            }
            "openBrowser" => {
                let name = word("name");
                if let Some(browser) = self.browsers.iter().find(|browser| browser.name == name) {
                    // Tests don't open the person's browser or touch what they copied.
                    let opened = if cfg!(feature = "test-port") { Ok(()) } else { browser.open() };
                    match opened {
                        Ok(()) if cfg!(feature = "test-port") => {
                            self.opened = Some((name, now_ms()));
                            self.todo.push(Do::Open(Pane::Steps));
                        }
                        Ok(()) => {
                            let _ = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.set_text(browser.page.to_owned()));
                            self.opened = Some((name, now_ms()));
                            // A browser in front of the ByteBoost window would hide the steps.
                            self.todo.push(Do::Open(Pane::Steps));
                        }
                        Err(error) => self.say(from, format!("Could not open {name}. {error}")),
                    }
                }
            }
            "checksum" => self.start_check(id, &word("text")),
            "stopCheck" => {
                if let Some(check) = self.check.take() {
                    check.progress.cancelled.store(true, Relaxed);
                }
            }
            "grab" => self.start_search(&word("url"), m["depth"].as_u64().unwrap_or(0).min(2) as u8),
            "stopGrab" => {
                if let Some(search) = self.search.take() {
                    search.scan.cancelled.store(true, Relaxed);
                }
            }
            "update" => self.update_button(),
            "web" => {
                let page = match word("page").as_str() {
                    "issues" => "issues",
                    "licence" => "blob/main/LICENSE",
                    _ => "releases",
                };
                self.report(from, open_web(&format!("https://github.com/{}/{page}", crate::update::OFFICIAL_REPOSITORY)));
            }
            _ => {}
        }
    }

    fn report(&mut self, pane: Pane, result: std::io::Result<()>) {
        if let Err(error) = result {
            self.say(pane, format!("Could not open it. {error}"));
        }
    }

    fn pause_all(&mut self) {
        let waiting = self.manager.library.downloads.iter().filter(|job| self.manager.is_waiting(job.id)).map(|job| job.id).collect();
        self.held = (self.manager.active_queues.iter().copied().collect(), waiting);
        self.manager.pause_all();
    }

    fn resume_all(&mut self) {
        let (queues, waiting) = std::mem::take(&mut self.held);
        let mut ids: Vec<u64> = self.manager.library.downloads.iter().filter(|job| job.state == State::Paused).map(|job| job.id).collect();
        ids.extend(waiting.into_iter().filter(|id| self.job(*id).is_some_and(|job| job.state == State::Queued)));
        self.manager.resume_many(&ids);
        self.manager.active_queues.extend(queues);
    }

    /// Adds the links from the New download form. Links that were downloaded before are only
    /// added again when the person says so.
    fn add(&mut self, from: Pane, m: &Value) {
        let word = |key: &str| m[key].as_str().unwrap_or_default().trim().to_owned();
        let links = word("links");
        if !m["again"].as_bool().unwrap_or(false) {
            let earlier = self.earlier(&links);
            if !earlier.is_null() {
                return self.todo.push(Do::Tell(from, "added", json!({ "dup": earlier })));
            }
        }
        let outcome = TaskOptions::parse_headers(&word("headers")).and_then(|headers| {
            let options = TaskOptions {
                connections: m["connections"].as_u64().filter(|n| *n > 0).map(|n| n.min(32) as usize),
                user_agent: word("agent"),
                referer: word("referer"),
                cookie: word("cookie"),
                headers,
                quality: word("quality"),
                mirrors: word("mirrors").lines().map(str::trim).filter(|line| !line.is_empty()).map(str::to_owned).collect(),
                limit_kib: m["limit"].as_u64().unwrap_or(0),
                priority: m["priority"].as_i64().unwrap_or(0).clamp(-1, 1) as i8,
            };
            let queue = m["queue"].as_u64().filter(|id| self.manager.library.queues.iter().any(|q| q.id == *id)).unwrap_or(0);
            self.manager.add(&links, Path::new(&word("folder")), m["start"].as_bool().unwrap_or(true), queue, options, &word("name"))
        });
        match outcome {
            Ok(count) => {
                let first = self.manager.library.next_id.saturating_sub(count as u64 - 1);
                self.todo.push(Do::Tell(from, "added", json!({ "ok": first })));
                if from == Pane::Form {
                    self.todo.push(Do::Close(Pane::Form));
                }
            }
            Err(error) => self.todo.push(Do::Tell(from, "added", json!({ "error": error }))),
        }
    }

    /// The earlier download for these links, if there is one, for the warning in the form.
    fn earlier(&self, links: &str) -> Value {
        let found: Vec<u64> = links
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .flat_map(|line| crate::model::expand_pattern(line).unwrap_or_default())
            .filter_map(|link| self.manager.existing(&link).first().copied())
            .collect();
        let Some(job) = found.first().and_then(|id| self.job(*id)) else { return Value::Null };
        json!({
            "count": found.len(), "id": job.id, "name": job.name, "state": job.state.label(), "when": when(job.finished.unwrap_or(job.created)),
            "file": job.saved_file.as_ref().is_some_and(|path| path.exists()),
        })
    }

    /// Changes settings from the page; only the ones the page may change, and only to values that work.
    fn set(&mut self, changes: &Value) -> Result<(), String> {
        const OPEN: [&str; 23] = [
            "folder", "simultaneous", "connections", "limit_kib", "user_agent", "max_tries", "retry_wait_secs", "connect_timeout_secs", "read_timeout_secs", "proxy", "clipboard", "theme",
            "browser_dialog", "close_to_tray", "limit_schedule", "notify", "notify_sound", "remote_enabled", "auto_update", "scan_downloads", "update_repo", "sidebar", "tray_explained",
        ];
        if !self.manager.enabled() {
            return Err("ByteBoost can't save changes now, because its download list could not be opened.".into());
        }
        let mut all = serde_json::to_value(self.settings()).map_err(|error| error.to_string())?;
        for (key, value) in changes.as_object().into_iter().flatten().filter(|(key, _)| OPEN.contains(&key.as_str())) {
            all[key] = value.clone();
        }
        let mut new: Settings = serde_json::from_value(all).map_err(|_| "That value can't be used.".to_owned())?;
        if !new.folder.is_absolute() {
            return Err("Enter a full folder path.".into());
        }
        new.proxy = new.proxy.trim().to_owned();
        let address = if new.proxy.contains("://") { new.proxy.clone() } else { format!("http://{}", new.proxy) };
        if !new.proxy.is_empty() && (ureq::Proxy::new(&new.proxy).is_err() || url::Url::parse(&address).is_err()) {
            return Err("Enter a proxy address such as http://127.0.0.1:8080.".into());
        }
        if new.user_agent.trim().is_empty() {
            new.user_agent = DEFAULT_USER_AGENT.into();
        }
        if minute(&new.limit_schedule.start).is_none() || minute(&new.limit_schedule.end).is_none() {
            return Err("Enter times like 09:00.".into());
        }
        new.simultaneous = new.simultaneous.clamp(1, 12);
        new.connections = new.connections.clamp(1, 32);
        new.max_tries = new.max_tries.clamp(1, 20);
        new.retry_wait_secs = new.retry_wait_secs.min(3600);
        new.connect_timeout_secs = new.connect_timeout_secs.clamp(2, 300);
        new.read_timeout_secs = new.read_timeout_secs.clamp(2, 600);
        if new.remote_enabled != self.settings().remote_enabled {
            self.remote_error = None;
        }
        self.manager.apply(new);
        Ok(())
    }

    fn schedule(&mut self, queue: u64, new: &Value) -> Result<(), String> {
        let Some(queue) = self.manager.library.queues.iter_mut().find(|q| q.id == queue) else { return Ok(()) };
        let mut schedule = queue.schedule.clone();
        schedule.enabled = new["enabled"].as_bool().unwrap_or(false);
        schedule.stop = new["stop"].as_bool().unwrap_or(false);
        schedule.days = new["days"].as_u64().unwrap_or(0) as u8 & crate::model::EVERY_DAY;
        for (field, key) in [(&mut schedule.start, "start"), (&mut schedule.end, "end")] {
            if let Some(time) = new[key].as_str() {
                *field = time.trim().to_owned();
            }
        }
        let (start, end) = (minute(&schedule.start), minute(&schedule.end));
        if schedule.enabled && (schedule.days == 0 || start.is_none() || schedule.stop && (end.is_none() || start == end)) {
            return Err("Choose at least one day, and two different times like 23:00.".into());
        }
        queue.schedule = schedule;
        self.manager.save();
        Ok(())
    }

    fn choose_folder(&mut self, pane: Pane, main: bool) {
        if self.folder_choice.is_some() {
            return;
        }
        let dialog = rfd::FileDialog::new().set_title("Save downloads in").set_directory(&self.settings().folder);
        let (sender, receiver) = channel();
        let wake = self.wake.clone();
        let ask = move || {
            let _ = sender.send(dialog.pick_folder());
            wake();
        };
        // Downloads go on while the folder window is open. Macs only allow it on the main thread.
        if cfg!(target_os = "macos") {
            ask();
        } else {
            std::thread::spawn(ask);
        }
        self.folder_choice = Some((pane, main, receiver));
    }

    fn poll_folder(&mut self) {
        let Some((pane, main, receiver)) = &self.folder_choice else { return };
        let (pane, main) = (*pane, *main);
        let Ok(choice) = receiver.try_recv() else { return };
        self.folder_choice = None;
        let Some(folder) = choice else { return };
        if !main {
            self.todo.push(Do::Tell(pane, "folderPicked", json!(folder)));
        } else if let Err(error) = self.set(&json!({ "folder": folder })) {
            self.say(pane, error);
        } else {
            self.todo.push(Do::Tell(pane, "refused", Value::Null)); // draws the page again
        }
    }

    // ------------------------------------------------------------- checksum and web page search

    fn start_check(&mut self, id: u64, expected: &str) {
        use crate::checksum::{clean, hash_file, Algorithm, Progress};
        let Some(path) = self.job(id).and_then(|job| job.saved_file.clone()) else { return };
        let algorithm = match Algorithm::for_hash(expected) {
            Some(found) => found,
            None if expected.trim().is_empty() => Algorithm::Sha256,
            None => return self.todo.push(Do::Tell(Pane::Main, "checked", json!({ "error": "That is not a checksum. It should be 32, 40, 64 or 128 letters and numbers." }))),
        };
        let progress = Arc::new(Progress::default());
        let (sender, done) = channel();
        let (worker, wake) = (progress.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let _ = sender.send(hash_file(&path, algorithm, &worker).map_err(|error| format!("Could not read the file. {error}")));
            wake();
        });
        self.check = Some(Check { progress, done, algorithm, expected: clean(expected) });
    }

    fn poll_check(&mut self) {
        let Some(check) = &self.check else { return };
        let answer = match check.done.try_recv() {
            Ok(Ok(Some(value))) => {
                let same = (!check.expected.is_empty()).then(|| check.expected == value);
                json!({ "value": value, "kind": check.algorithm.label(), "same": same })
            }
            Ok(Ok(None)) => return self.check = None,
            Ok(Err(error)) => json!({ "error": error }),
            Err(_) => {
                let (done, total) = (check.progress.done.load(Relaxed), check.progress.total.load(Relaxed).max(1));
                return self.todo.push(Do::Tell(Pane::Main, "checked", json!({ "percent": done * 100 / total })));
            }
        };
        self.check = None;
        self.todo.push(Do::Tell(Pane::Main, "checked", answer));
    }

    fn start_search(&mut self, url: &str, depth: u8) {
        let scan = Arc::new(crate::grabber::Scan::default());
        let (sender, done) = channel();
        let (url, agent, worker, wake) = (url.trim().to_owned(), self.settings().user_agent.clone(), scan.clone(), self.wake.clone());
        std::thread::spawn(move || {
            let _ = sender.send(crate::grabber::crawl(&url, depth, 60, &agent, &worker));
            wake();
        });
        self.search = Some(Search { scan, done });
    }

    fn poll_search(&mut self) {
        let Some(search) = &self.search else { return };
        let answer = match search.done.try_recv() {
            Ok(Ok(found)) => json!({ "found": found.iter().map(|file| json!({ "url": file.url, "kind": file.kind.label(), "page": file.page })).collect::<Vec<_>>() }),
            Ok(Err(error)) => json!({ "error": error }),
            Err(_) => {
                let counts = json!({ "pages": search.scan.pages.load(Relaxed), "files": search.scan.files.load(Relaxed) });
                return self.todo.push(Do::Tell(Pane::Main, "grabbed", counts));
            }
        };
        self.search = None;
        self.todo.push(Do::Tell(Pane::Main, "grabbed", answer));
    }

    // ------------------------------------------------------------- browser

    fn take_handoffs(&mut self) {
        for name in crate::bridge::browsers().into_keys() {
            if self.manager.library.extension_in.insert(name.to_owned()) {
                self.manager.save();
            }
        }
        let handoffs: Vec<_> = self.bridge.iter().flat_map(|bridge| bridge.try_iter()).collect();
        for handoff in handoffs {
            self.receive(handoff);
        }
    }

    /// A download caught in the browser: show it in the small form, or start it straight away.
    fn receive(&mut self, handoff: crate::bridge::Handoff) {
        if !self.manager.enabled() {
            return self.todo.push(Do::Open(Pane::Main));
        }
        let form_open = self.open.contains(&Pane::Form);
        if !form_open {
            self.manager.suggested.clear(); // left over from a cancelled form
        }
        for (link, name) in &handoff.names {
            if let Ok(url) = url::Url::parse(link) {
                self.manager.suggested.insert(url.into(), name.clone());
            }
        }
        let links = handoff.urls.join("\n");
        let name = if handoff.urls.len() == 1 { handoff.filename.clone() } else { String::new() };
        // Signed-in downloads and stream addresses are often tied to the browser that got them.
        let stream = handoff.urls.iter().any(|link| crate::video::site(link) == Some("Stream"));
        let agent = if handoff.cookies.is_empty() && !stream { String::new() } else { handoff.user_agent.clone() };
        let earlier = self.earlier(&links);
        if !self.settings().browser_dialog && earlier.is_null() && !form_open {
            let options = TaskOptions { referer: handoff.referrer.clone(), cookie: handoff.cookies.clone(), user_agent: agent.clone(), quality: handoff.quality.clone(), ..Default::default() };
            let folder = self.settings().folder.clone();
            if self.manager.add(&links, &folder, true, 0, options, &name).is_ok() {
                return;
            }
        }
        let sent = json!({ "links": links, "name": name, "referer": handoff.referrer, "cookie": handoff.cookies, "agent": agent, "quality": handoff.quality, "dup": earlier });
        if form_open {
            self.todo.push(Do::Tell(Pane::Form, "handed", sent));
        } else {
            self.handed = sent;
        }
        self.todo.push(Do::Open(Pane::Form));
    }

    // ------------------------------------------------------------- phone

    /// Starts or stops the phone remote to match the setting, and carries out phone commands.
    fn run_remote(&mut self) {
        if !self.settings().remote_enabled || !self.manager.enabled() {
            self.remote = None;
            return;
        }
        if self.remote.is_none() && self.remote_error.is_none() {
            let keys = self.settings().paired_phones.iter().map(|phone| phone.key_hash.clone()).collect();
            let wake = self.wake.clone();
            match crate::remote::Remote::start(crate::remote::PORT, keys, move || wake()) {
                Ok(remote) => self.remote = Some(remote),
                Err(error) => self.remote_error = Some(format!("Could not start on port {}. {error}", crate::remote::PORT)),
            }
        }
        let Some((remote, commands)) = &self.remote else { return };
        let commands: Vec<_> = commands.try_iter().collect();
        if self.remote_shared_at.elapsed() >= Duration::from_millis(800) {
            self.remote_shared_at = Instant::now();
            let size = crate::model::bytes;
            let items = self.manager.library.downloads.iter().rev().take(100).map(|job| crate::remote::Item {
                id: job.id,
                name: job.name.clone(),
                state: job.state.label().into(),
                percent: job.total.filter(|t| *t > 0).map(|t| (job.received as f32 / t as f32 * 100.0).min(100.0)).unwrap_or(if job.state == State::Complete { 100.0 } else { -1.0 }),
                speed: if job.bytes_per_second > 0.0 { format!("{}/s", size(job.bytes_per_second as u64)) } else { String::new() },
                size: size(job.total.unwrap_or(job.received)),
            });
            remote.set_items(items.collect());
        }
        for command in commands {
            match command {
                crate::remote::Command::Add(urls) => {
                    let folder = self.settings().folder.clone();
                    let _ = self.manager.add(&urls.join("\n"), &folder, true, 0, TaskOptions::default(), "");
                }
                crate::remote::Command::Pause(id) => self.manager.pause(id, false),
                crate::remote::Command::Resume(id) => self.manager.resume(id),
                crate::remote::Command::Paired { device, key_hash } => {
                    self.manager.library.settings.paired_phones.push(crate::model::PairedPhone { device, key_hash, added: now_ms() });
                    self.manager.save();
                }
            }
        }
    }

    // ------------------------------------------------------------- notifications

    fn notify(&self, title: &str, body: &str) {
        if let Some(notifier) = &self.notifier {
            notifier.show(Notice { title: title.into(), body: body.into(), error: false, sound: false });
        }
    }

    /// Announces downloads that finished or failed since the last time.
    fn announce(&mut self) {
        let fresh: Vec<Event> = self.manager.library.events.iter().filter(|event| event.at > self.notified_at).cloned().collect();
        let Some(newest) = fresh.iter().map(|event| event.at).max() else { return };
        self.notified_at = newest;
        let (Some(notifier), true) = (&self.notifier, self.settings().notify) else { return };
        for event in fresh {
            notifier.show(Notice {
                title: if event.ok { "Download complete".into() } else { "Download failed".into() },
                body: if event.ok { event.name } else { format!("{}\n{}", event.name, event.message) },
                error: !event.ok,
                sound: self.settings().notify_sound,
            });
        }
    }

    // ------------------------------------------------------------- updates

    fn video_tools(&mut self) -> (crate::video::Tools, bool) {
        if self.tools.as_ref().is_none_or(|(at, ..)| at.elapsed() > Duration::from_secs(10)) {
            self.tools = Some((Instant::now(), crate::video::find_tools(), crate::torrent::find_aria2().is_some()));
        }
        let (_, video, torrent) = self.tools.as_ref().unwrap();
        (video.clone(), *torrent)
    }

    /// Checks for a ByteBoost update, and lets yt-dlp update itself when `with_tools`.
    fn start_update_check(&mut self, with_tools: bool) {
        if self.updates.checking.is_some() {
            return;
        }
        let repo = self.settings().update_repo.clone();
        let ytdlp = self.video_tools().0.ytdlp;
        let (sender, receiver) = channel();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let tools = with_tools.then(|| match ytdlp {
                Some(path) => crate::update::update_ytdlp(&path),
                None => Err("yt-dlp isn't installed.".into()),
            });
            let app = crate::update::check(&crate::update::api(), crate::update::repository(&repo), VERSION);
            let _ = sender.send((tools, app));
            wake();
        });
        self.updates.checking = Some(receiver);
        self.updates.install_error = None;
        self.manager.library.settings.last_update_check = now_ms();
        if with_tools {
            self.manager.library.settings.last_tools_check = now_ms();
        }
        self.manager.save();
    }

    /// Downloads an update; `poll_updates` installs it.
    fn download_update(&mut self, release: Release, by_hand: bool) {
        let (sender, receiver) = channel();
        let storage = crate::model::storage_folder();
        let wake = self.wake.clone();
        std::thread::spawn(move || {
            let exe = std::env::current_exe().map_err(|error| error.to_string());
            let _ = sender.send(exe.and_then(|exe| crate::update::prepare(&release, &storage, &exe)));
            wake();
        });
        self.updates.installing = Some(receiver);
        self.updates.by_hand = by_hand;
    }

    /// Installs the waiting update; ByteBoost must close right after.
    fn install_update(&mut self, restart: Restart) -> bool {
        let Some((version, helper)) = self.updates.ready.take() else { return false };
        self.manager.library.settings.update_tried = version;
        self.manager.save();
        match crate::update::launch(&helper, restart) {
            Ok(()) => true,
            Err(error) => {
                self.updates.install_error = Some(format!("Could not start the update. {error}"));
                false
            }
        }
    }

    /// The one update button in Settings: look, then install.
    fn update_button(&mut self) {
        if self.updates.checking.is_some() || self.updates.installing.is_some() {
            return;
        }
        if self.updates.ready.is_some() {
            if self.install_update(Restart::Window) {
                self.quit();
            }
        } else if let Some(Ok(Some(release))) = self.updates.app.clone() {
            if cfg!(target_os = "macos") {
                // A Mac app is replaced from its .dmg; open the release page to get it.
                self.report(Pane::Main, open_web(&release.page));
            } else {
                self.download_update(release, true);
            }
        } else {
            self.start_update_check(true);
        }
    }

    fn poll_updates(&mut self) {
        const MINUTE: i64 = 60 * 1000;
        let first = !std::mem::replace(&mut self.updates.started, true);
        if first && self.settings().update_tried == VERSION {
            self.manager.library.settings.update_tried.clear();
            self.manager.save();
            self.notify("ByteBoost was updated", &format!("You now have version {VERSION}."));
        }
        // Soon after a start, then every three hours. GitHub allows 60 questions an hour.
        let settings = self.settings();
        let wait = if first { 10 * MINUTE } else { 180 * MINUTE };
        let quiet_build = cfg!(test) || cfg!(feature = "test-port");
        if settings.auto_update && !quiet_build && self.manager.enabled() && self.updates.ready.is_none() && self.updates.installing.is_none() && now_ms() - settings.last_update_check > wait {
            let week = 7 * 24 * 60 * MINUTE;
            self.start_update_check(now_ms() - settings.last_tools_check > week);
        }
        // Installs a waiting update once ByteBoost has been idle by the clock for a moment.
        if self.updates.ready.is_none() || self.quitting || !self.open.is_empty() || self.working() {
            self.updates.quiet = None;
        } else if self.updates.quiet.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(20) && self.install_update(Restart::Hidden) {
            self.quit();
        }
        if let Some(Ok((tools, app))) = self.updates.checking.as_ref().map(|receiver| receiver.try_recv()) {
            self.updates.tools = tools.or(self.updates.tools.take());
            self.updates.checking = None;
            if let Ok(Some(release)) = &app {
                let settings = self.settings();
                // Without a checksum to compare, installing stays the person's choice.
                if settings.auto_update && !cfg!(target_os = "macos") && release.sha256.is_some() && settings.update_tried != release.version {
                    self.download_update(release.clone(), false);
                }
            }
            self.updates.app = Some(app);
        }
        match self.updates.installing.as_ref().map(|receiver| receiver.try_recv()) {
            Some(Ok(Ok(helper))) => {
                self.updates.installing = None;
                if let Some(Ok(Some(release))) = &self.updates.app {
                    self.updates.ready = Some((release.version.clone(), helper));
                }
                if self.updates.by_hand && self.install_update(Restart::Window) {
                    self.quit();
                }
            }
            Some(Ok(Err(error))) => {
                self.updates.install_error = Some(error);
                self.updates.installing = None;
            }
            _ => {}
        }
    }

    /// What Settings says about updates, and what its button does.
    fn update_state(&self) -> Value {
        let u = &self.updates;
        let (text, button) = match &u.app {
            _ if u.checking.is_some() => ("Looking...".into(), "Looking..."),
            _ if u.installing.is_some() => ("Getting the new version...".into(), "Getting it..."),
            _ if u.install_error.is_some() => (u.install_error.clone().unwrap(), "Try again"),
            Some(Ok(Some(release))) if u.ready.is_some() => (format!("Version {} is ready. It installs after you close this window, or now.", release.version), "Install and restart"),
            Some(Ok(Some(release))) => (format!("Version {} is out.", release.version), if cfg!(target_os = "macos") { "Get it" } else { "Install and restart" }),
            Some(Ok(None)) => ("This is the newest version.".into(), "Look again"),
            Some(Err(error)) => (error.clone(), "Try again"),
            None => ("Free and open source.".into(), "Look for updates"),
        };
        json!({ "text": text, "button": button, "busy": u.checking.is_some() || u.installing.is_some() })
    }

    // ------------------------------------------------------------- what the page shows

    /// Everything the page shows, as JSON.
    pub fn state(&mut self) -> Value {
        let (tools, torrent) = self.video_tools();
        let manager = &self.manager;
        let library = &manager.library;
        let s = &library.settings;
        let downloads: Vec<Value> = library.downloads.iter().map(|job| self.describe(job)).collect();
        let queues: Vec<Value> = library
            .queues
            .iter()
            .map(|q| {
                let t = &q.schedule;
                json!({ "id": q.id, "name": q.name, "running": manager.active_queues.contains(&q.id), "schedule": { "enabled": t.enabled, "days": t.days, "start": t.start, "stop": t.stop, "end": t.end } })
            })
            .collect();
        let today = chrono::Local::now().date_naive();
        let week: Vec<Value> = (0..7)
            .rev()
            .map(|back| {
                let day = today - chrono::Duration::days(back);
                let name = if back == 0 { "Today".to_owned() } else { day.format("%a").to_string() };
                json!([name, library.daily.get(&day.format("%Y-%m-%d").to_string()).copied().unwrap_or(0)])
            })
            .collect();
        let events: Vec<Value> = library.events.iter().rev().take(60).map(|e| json!({ "task": e.task, "name": e.name, "ok": e.ok, "message": e.message, "when": when(e.at) })).collect();
        let seen = crate::bridge::browsers();
        let browsers: Vec<Value> = self
            .browsers
            .iter()
            .map(|b| {
                let opened = self.opened.as_ref().filter(|(name, _)| name == b.name).map(|(_, at)| *at);
                json!({ "name": b.name, "page": b.page, "added": library.extension_in.contains(b.name), "opened": opened.is_some(), "fresh": opened.is_some_and(|at| seen.get(b.name).is_some_and(|seen| *seen >= at)) })
            })
            .collect();
        let remote = self.remote.as_ref().map(|(remote, _)| remote);
        let (video, video_text) = video_status(&tools);
        json!({
            "version": VERSION,
            "agents": crate::model::USER_AGENTS,
            "os": std::env::consts::OS,
            "downloads": downloads,
            "speed": library.downloads.iter().map(|job| job.bytes_per_second).sum::<f64>().round(),
            "queues": queues,
            "week": week,
            "events": events,
            "browsers": browsers,
            "steps": self.opened.as_ref().map(|(name, _)| name),
            "bridge": self.bridge.is_some() || !self.bridge_tried,
            "extension": self.extension,
            "phone": {
                "address": remote.map(|remote| crate::remote::lan_address().map_or("Not connected to a network".into(), |ip| format!("http://{ip}:{}", remote.port))),
                "code": remote.and_then(|remote| remote.code()).map(|(code, _)| code),
                "error": self.remote_error,
                "paired": s.paired_phones.iter().map(|p| json!({ "name": p.device, "when": when(p.added), "key": p.key_hash })).collect::<Vec<_>>(),
            },
            "tools": { "video": video, "videoText": video_text, "torrent": torrent, "torrentText": if torrent { "Ready. Torrent and magnet links use aria2." } else { torrent_hint() } },
            "update": self.update_state(),
            "ytdlp": self.updates.tools.as_ref().map(|result| result.as_ref().unwrap_or_else(|error| error)),
            "trouble": if manager.enabled() { None } else { manager.notice.clone().or(Some("The download list could not be opened.".into())) },
            "settings": {
                "folder": s.folder, "simultaneous": s.simultaneous, "connections": s.connections, "limit_kib": s.limit_kib, "user_agent": s.user_agent, "max_tries": s.max_tries,
                "retry_wait_secs": s.retry_wait_secs, "connect_timeout_secs": s.connect_timeout_secs, "read_timeout_secs": s.read_timeout_secs, "proxy": s.proxy, "clipboard": s.clipboard,
                "theme": s.theme, "browser_dialog": s.browser_dialog, "close_to_tray": s.close_to_tray, "limit_schedule": s.limit_schedule, "notify": s.notify, "notify_sound": s.notify_sound,
                "remote_enabled": s.remote_enabled, "auto_update": s.auto_update, "scan_downloads": s.scan_downloads, "update_repo": s.update_repo,
            },
        })
    }

    fn describe(&self, job: &Download) -> Value {
        let left = job.total.map(|total| total.saturating_sub(job.received) as f64);
        let eta = left.filter(|_| job.state == State::Downloading && job.bytes_per_second > 1.0).map(|left| (left / job.bytes_per_second).round());
        // Where each part of the file starts and ends, as shares of the whole.
        let parts: Vec<Value> = match job.total.filter(|total| *total > 0 && self.pick == Some(job.id) && job.state != State::Complete) {
            Some(total) => {
                let mut parts = self.manager.segments(job.id);
                parts.sort_by_key(|part| part.start);
                let share = |n: f64| (n / total as f64 * 10_000.0).round() / 10_000.0;
                parts
                    .iter()
                    .filter_map(|part| {
                        let length = part.length()?.max(1);
                        let on = job.state == State::Downloading && part.link == crate::transfer::Link::Receiving && part.received < length;
                        Some(json!({ "a": share(part.start as f64), "b": share((part.start + length) as f64), "at": (part.received as f64 / length as f64 * 1000.0).round() / 1000.0, "on": on }))
                    })
                    .collect()
            }
            None => Vec::new(),
        };
        let queue_runs = self.manager.active_queues.contains(&job.queue) || self.manager.is_waiting(job.id);
        json!({
            "id": job.id,
            "name": job.name,
            "url": job.url,
            "host": host(&job.url),
            "kind": job.category.label(),
            "state": job.state.label(),
            "total": job.total,
            "received": job.received,
            "speed": job.bytes_per_second.round(),
            "eta": eta,
            "note": match &job.scan { Some(ScanState::Skipped(reason)) if job.note.is_empty() => format!("Not checked for viruses. {reason}"), _ => job.note.clone() },
            "parts": parts,
            "folder": job.folder,
            "file": job.saved_file,
            "when": when(job.finished.unwrap_or(job.created)),
            "at": job.finished.unwrap_or(job.created),
            "queue": job.queue,
            "idle": job.state == State::Queued && !queue_runs,
            "retrying": self.manager.retrying(job.id),
            "limit": job.options.limit_kib,
            "priority": job.options.priority,
            "scan": match &job.scan { Some(ScanState::Scanning) => Some("busy"), Some(ScanState::Clean) => Some("clean"), Some(ScanState::Threat(_)) => Some("bad"), _ => None },
        })
    }
}

/// Where a link leads, in one or two words.
fn host(link: &str) -> String {
    if link.starts_with("magnet:") {
        return "Torrent".into();
    }
    let host = url::Url::parse(link).ok().and_then(|url| url.host_str().map(str::to_owned)).unwrap_or_default();
    host.trim_start_matches("www.").to_owned()
}

/// Web links on the clipboard, one per line.
fn copied_links() -> String {
    let text = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()).unwrap_or_default();
    let is_link = |line: &&str| url::Url::parse(line).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) || crate::torrent::is_torrent(line);
    text.lines().map(str::trim).filter(is_link).collect::<Vec<_>>().join("\n")
}

/// "today, 3:15 PM", "yesterday, ...", "Nov 26, ..." or "Nov 26 2025".
fn when(ms: i64) -> String {
    use chrono::TimeZone;
    let Some(time) = chrono::Local.timestamp_millis_opt(ms).single().filter(|_| ms > 0) else { return String::new() };
    let today = chrono::Local::now().date_naive();
    let clock = time.format("%H:%M");
    if time.date_naive() == today {
        format!("today, {clock}")
    } else if Some(time.date_naive()) == today.pred_opt() {
        format!("yesterday, {clock}")
    } else if time.format("%Y").to_string() == today.format("%Y").to_string() {
        format!("{}, {clock}", time.format("%b %-d"))
    } else {
        time.format("%b %-d %Y").to_string()
    }
}

/// Whether videos can be downloaded, and what to install if not.
fn video_status(tools: &crate::video::Tools) -> (bool, String) {
    let install = |windows: &str, mac: &str, linux: &str| if cfg!(windows) { windows.to_owned() } else if cfg!(target_os = "macos") { mac.to_owned() } else { linux.to_owned() };
    if tools.ytdlp.is_none() {
        return if crate::ytdlp_setup::AVAILABLE {
            (true, "ByteBoost gets its free helper, yt-dlp, with your first video (about 24 MB, once).".into())
        } else {
            (false, format!("Needs the free program yt-dlp. Install it with: {}", crate::video::yt_dlp_install_hint()))
        };
    }
    if tools.ffmpeg.is_none() {
        return (false, format!("Works, but in lower quality. For HD, install ffmpeg: {}", install("winget install ffmpeg", "brew install ffmpeg", "sudo apt install ffmpeg")));
    }
    if tools.deno.is_none() {
        return (false, format!("Ready for most sites. YouTube also needs Deno: {}", install("winget install DenoLand.Deno", "brew install deno", "curl -fsSL https://deno.land/install.sh | sh")));
    }
    (true, "Ready. YouTube, Instagram, TikTok, Pinterest and many more.".into())
}

fn torrent_hint() -> &'static str {
    if cfg!(windows) {
        "Needs the free program aria2: winget install aria2.aria2"
    } else if cfg!(target_os = "macos") {
        "Needs the free program aria2: brew install aria2"
    } else {
        "Needs the free program aria2: sudo apt install aria2"
    }
}

/// The unpacked browser extension shipped next to ByteBoost (or in the source tree).
fn extension_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let place = exe.parent()?;
    let mut places = vec![place.join("extension")];
    if let Some(above) = place.parent() {
        // Where linux/install.sh puts it: ~/.local/bin/byteboost -> ~/.local/lib/byteboost/extension.
        places.push(above.join("lib").join("byteboost").join("extension"));
        // Inside a Mac app: ByteBoost.app/Contents/MacOS/byteboost -> Contents/Resources/extension.
        places.push(above.join("Resources").join("extension"));
    }
    places.extend(exe.ancestors().skip(2).map(|folder| folder.join("extension")));
    places.into_iter().find(|folder| folder.join("manifest.json").is_file())
}

const OPENER: &str = if cfg!(windows) {
    "explorer.exe"
} else if cfg!(target_os = "macos") {
    "open"
} else {
    "xdg-open"
};

fn open_path(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "It may have been moved or deleted."));
    }
    std::process::Command::new(OPENER).arg(path).spawn().map(|_| ())
}

fn open_web(link: &str) -> std::io::Result<()> {
    std::process::Command::new(OPENER).arg(link).spawn().map(|_| ())
}

/// Opens the folder with the file marked in it.
fn show_in_folder(path: &Path) -> std::io::Result<()> {
    if path.is_dir() || !path.exists() {
        return open_path(if path.is_dir() { path } else { path.parent().unwrap_or(path) });
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // Explorer wants the quotes around the path only, after the comma.
        std::process::Command::new(OPENER).raw_arg(format!("/select,\"{}\"", path.display())).spawn().map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new(OPENER).arg("-R").arg(path).spawn().map(|_| ())
    }
    #[cfg(not(any(windows, target_os = "macos")))]
    {
        open_path(path.parent().unwrap_or(path))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> (App, tempfile::TempDir) {
        let folder = tempfile::tempdir().unwrap();
        let mut app = App::new(folder.path().join("data"), Arc::new(|| {}));
        app.manager.library.settings.folder = folder.path().to_path_buf();
        app.open = vec![Pane::Main];
        (app, folder)
    }

    fn ask(app: &mut App, m: Value) -> Vec<Do> {
        app.obey(Pane::Main, &m);
        std::mem::take(&mut app.todo)
    }

    fn add(app: &mut App, links: &str) -> Vec<Do> {
        let folder = app.settings().folder.clone();
        ask(app, json!({ "c": "add", "links": links, "folder": folder, "queue": 0, "start": false }))
    }

    #[test]
    fn a_link_seen_before_is_only_added_again_when_asked() {
        let (mut app, _folder) = app();
        assert_eq!(add(&mut app, "https://a.com/f.zip"), [Do::Tell(Pane::Main, "added", json!({ "ok": 1 }))]);
        let Do::Tell(_, "added", warning) = &add(&mut app, "https://a.com/f.zip")[0] else { panic!() };
        assert_eq!((warning["dup"]["count"].as_u64(), warning["dup"]["name"].as_str()), (Some(1), Some("f.zip")));
        assert_eq!(app.manager.library.downloads.len(), 1);
        let folder = app.settings().folder.clone();
        ask(&mut app, json!({ "c": "add", "links": "https://a.com/f.zip", "folder": folder, "again": true, "start": false }));
        assert_eq!(app.manager.library.downloads.len(), 2);
        // A mistake is said in the form.
        let Do::Tell(_, "added", answer) = &add(&mut app, "not a link")[0] else { panic!() };
        assert!(answer["error"].as_str().unwrap().contains("link"));
    }

    #[test]
    fn options_from_the_form_reach_the_download() {
        let (mut app, _folder) = app();
        let folder = app.settings().folder.clone();
        ask(&mut app, json!({ "c": "add", "links": "https://a.com/f.zip", "folder": folder, "start": false, "name": "mine.zip", "limit": 512, "priority": 1, "connections": 99, "headers": "X-A: 1", "mirrors": "https://b.com/f.zip\n", "quality": "720" }));
        let job = &app.manager.library.downloads[0];
        assert_eq!((job.name.as_str(), job.options.limit_kib, job.options.priority, job.options.connections), ("mine.zip", 512, 1, Some(32)));
        assert_eq!((job.options.headers.len(), job.options.mirrors.len(), job.options.quality.as_str()), (1, 1, "720"));
    }

    #[test]
    fn settings_only_take_values_that_work() {
        let (mut app, _folder) = app();
        let before = app.settings().folder.clone();
        for bad in [json!({ "folder": "somewhere" }), json!({ "proxy": "http://host:port" }), json!({ "simultaneous": "many" }), json!({ "limit_schedule": { "enabled": true, "start": "25:00" } })] {
            let answer = ask(&mut app, json!({ "c": "set", "s": bad }));
            assert!(matches!(answer[0], Do::Tell(_, "say", _)), "{bad}");
        }
        assert_eq!(app.settings().folder, before);
        ask(&mut app, json!({ "c": "set", "s": { "simultaneous": 500, "user_agent": " ", "paired_phones": [{ "key_hash": "x" }] } }));
        assert_eq!((app.settings().simultaneous, app.settings().user_agent.as_str()), (12, DEFAULT_USER_AGENT));
        assert!(app.settings().paired_phones.is_empty(), "the page can't add phones");
    }

    #[test]
    fn a_schedule_needs_a_day_and_two_times() {
        let (mut app, _folder) = app();
        let mut plan = json!({ "enabled": true, "days": 0, "start": "23:00", "stop": true, "end": "06:00" });
        assert!(!ask(&mut app, json!({ "c": "schedule", "queue": 0, "schedule": plan })).is_empty());
        plan["days"] = json!(3);
        assert!(ask(&mut app, json!({ "c": "schedule", "queue": 0, "schedule": plan })).is_empty());
        assert!(app.manager.library.queues[0].schedule.enabled);
    }

    #[test]
    fn the_browser_gets_its_form_and_a_second_link_joins_it() {
        let (mut app, _folder) = app();
        let sent = |link: &str| crate::bridge::Handoff { urls: vec![link.into()], filename: "a.zip".into(), cookies: "k=v".into(), user_agent: "Browser".into(), ..Default::default() };
        app.receive(sent("https://a.com/a.zip"));
        assert_eq!(app.todo, [Do::Open(Pane::Form)]);
        app.todo.clear();
        app.open.push(Pane::Form);
        app.obey(Pane::Form, &json!({ "c": "ready" }));
        let Do::Tell(Pane::Form, "handed", first) = &app.todo[0] else { panic!() };
        assert_eq!((first["name"].as_str(), first["agent"].as_str()), (Some("a.zip"), Some("Browser")));
        app.todo.clear();
        app.receive(sent("https://a.com/b.zip"));
        assert!(matches!(&app.todo[..], [Do::Tell(Pane::Form, "handed", _), Do::Open(Pane::Form)]));
        // With the form switched off, a download starts without a window.
        app.todo.clear();
        app.open = Vec::new();
        app.manager.library.settings.browser_dialog = false;
        app.receive(sent("http://127.0.0.1:9/c.zip"));
        assert!(app.todo.is_empty() && app.manager.library.downloads.len() == 1);
    }

    #[test]
    fn continue_all_leaves_what_was_put_aside_for_later() {
        let (mut app, _folder) = app();
        add(&mut app, "http://127.0.0.1:9/a.zip");
        add(&mut app, "http://127.0.0.1:9/b.zip");
        app.manager.library.downloads[0].state = State::Paused;
        ask(&mut app, json!({ "c": "resumeAll" }));
        assert!(app.manager.is_running(1) && !app.manager.is_running(2));
    }

    #[test]
    fn the_page_gets_a_full_picture() {
        let (mut app, _folder) = app();
        add(&mut app, "https://www.example.com/film.mp4");
        let state = app.state();
        let job = &state["downloads"][0];
        assert_eq!((job["host"].as_str(), job["kind"].as_str(), job["idle"].as_bool()), (Some("example.com"), Some("Media"), Some(true)));
        assert_eq!(state["week"].as_array().unwrap().len(), 7);
        assert!(state["settings"].get("paired_phones").is_none());
        assert!(state["trouble"].is_null());
    }

    #[test]
    fn a_checksum_is_compared() {
        let (mut app, folder) = app();
        add(&mut app, "https://a.com/f.txt");
        let file = folder.path().join("f.txt");
        std::fs::write(&file, "abc").unwrap();
        app.manager.library.downloads[0].saved_file = Some(file);
        let hash = "900150983cd24fb0d6963f7d28e17f72";
        for (text, same) in [(hash.to_uppercase(), json!(true)), (hash.replace('9', "8"), json!(false)), (String::new(), Value::Null)] {
            ask(&mut app, json!({ "c": "checksum", "id": 1, "text": text }));
            let answer = loop {
                app.poll_check();
                if let Some(Do::Tell(_, _, answer)) = app.todo.pop() {
                    if answer.get("percent").is_none() { break answer; }
                }
                std::thread::sleep(Duration::from_millis(5));
            };
            assert_eq!(answer["same"], same);
        }
        assert!(matches!(&ask(&mut app, json!({ "c": "checksum", "id": 1, "text": "xyz" }))[0], Do::Tell(_, "checked", answer) if answer["error"].is_string()));
    }
}
