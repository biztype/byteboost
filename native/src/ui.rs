use crate::manager::{minute, Manager};
use crate::model::{
    bytes, Category, Download, Event, Schedule, Settings, State, TaskOptions, DEFAULT_USER_AGENT,
    USER_AGENTS,
};
use crate::transfer::{Link, Segment};
use std::collections::HashMap;
use std::sync::Arc;
use eframe::egui::{
    self, vec2, Align, Align2, Color32, CornerRadius, FontId, Frame, Layout, Margin, Pos2, Rect,
    RichText, Sense, Stroke, StrokeKind, UiBuilder,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};


// ByteBoost's palettes, from its design system: cool slate-black surfaces, hairline borders
// and a cobalt blue accent (the light palette mirrors it).
static LIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn light() -> bool {
    LIGHT.load(std::sync::atomic::Ordering::Relaxed)
}

fn set_light(on: bool) {
    LIGHT.store(on, std::sync::atomic::Ordering::Relaxed);
}

/// A neutral dark-theme grey and its light-theme counterpart.
fn surface(r: u8, g: u8, b: u8) -> Color32 {
    if light() {
        let level = (255.0 - (r as f32 + g as f32 + b as f32) / 3.0 * 0.55).round() as u8;
        Color32::from_rgb(level, level, level)
    } else {
        Color32::from_rgb(r, g, b)
    }
}

/// A translucent wash: white on dark surfaces, black on light ones.
fn overlay(alpha: u8) -> Color32 {
    if light() {
        Color32::from_black_alpha((alpha as f32 * 0.8).round() as u8)
    } else {
        // Premultiplied directly: `from_white_alpha` is gamma-brightened and looks harsh on ink.
        let a = (alpha as f32 * 1.3).round().min(255.0) as u8;
        Color32::from_rgba_premultiplied(a, a, a, a)
    }
}

#[allow(non_snake_case)]
fn PANEL() -> Color32 {
    if light() { Color32::from_rgb(0xFF, 0xFF, 0xFF) } else { Color32::from_rgb(0x0D, 0x0F, 0x14) }
}

#[allow(non_snake_case)]
fn CARD() -> Color32 {
    if light() { Color32::from_rgb(0xFA, 0xFB, 0xFD) } else { Color32::from_rgb(0x11, 0x14, 0x1B) }
}

#[allow(non_snake_case)]
fn CARD_EDGE() -> Color32 {
    if light() { Color32::from_rgb(0xE6, 0xE9, 0xED) } else { Color32::from_rgb(0x1E, 0x22, 0x28) }
}

#[allow(non_snake_case)]
fn CHIP() -> Color32 {
    if light() { Color32::from_rgb(0xF1, 0xF3, 0xF8) } else { Color32::from_rgb(0x16, 0x1A, 0x23) }
}

#[allow(non_snake_case)]
fn DIALOG() -> Color32 {
    if light() { Color32::from_rgb(0xFF, 0xFF, 0xFF) } else { Color32::from_rgb(0x16, 0x1A, 0x23) }
}

#[allow(non_snake_case)]
fn FIELD() -> Color32 {
    if light() { Color32::from_rgb(0xFF, 0xFF, 0xFF) } else { Color32::from_rgb(0x11, 0x14, 0x1B) }
}

#[allow(non_snake_case)]
fn LINE() -> Color32 {
    if light() { Color32::from_rgb(0xE5, 0xE8, 0xEE) } else { Color32::from_rgb(0x1D, 0x22, 0x2D) }
}

#[allow(non_snake_case)]
fn TEXT() -> Color32 {
    if light() { Color32::from_rgb(0x0B, 0x0D, 0x12) } else { Color32::from_rgb(0xF0, 0xF2, 0xF8) }
}

#[allow(non_snake_case)]
fn MUTED() -> Color32 {
    if light() { Color32::from_rgb(0x5A, 0x61, 0x72) } else { Color32::from_rgb(0x8D, 0x94, 0xA5) }
}

#[allow(non_snake_case)]
fn DIM() -> Color32 {
    if light() { Color32::from_rgb(0x9A, 0xA0, 0xAE) } else { Color32::from_rgb(0x5B, 0x62, 0x73) }
}

#[allow(non_snake_case)]
fn NAV_HI() -> Color32 {
    if light() { Color32::from_rgb(0xDB, 0xE6, 0xFE) } else { Color32::from_rgb(0x10, 0x23, 0x4A) }
}

#[allow(non_snake_case)]
fn CYAN() -> Color32 {
    if light() { Color32::from_rgb(0x1D, 0x4E, 0xD8) } else { Color32::from_rgb(0x61, 0x8B, 0xFF) }
}

/// Parcel's signature teal, taken from the app icon.
#[allow(non_snake_case)]
fn ACCENT() -> Color32 {
    CYAN()
}

/// Text or marks drawn on top of a PRIMARY fill.
#[allow(non_snake_case)]
fn ON_ACCENT() -> Color32 {
    Color32::WHITE
}

/// The cobalt of buttons, checkboxes and the logo.
#[allow(non_snake_case)]
fn PRIMARY() -> Color32 {
    Color32::from_rgb(0x25, 0x63, 0xEB)
}

/// Text on the selected sidebar item and the Downloading badge.
#[allow(non_snake_case)]
fn ON_NAV() -> Color32 {
    if light() { Color32::from_rgb(0x1E, 0x3A, 0x8A) } else { Color32::from_rgb(0xB4, 0xC5, 0xFF) }
}

/// The darkest surface: sidebar and status bar.
#[allow(non_snake_case)]
fn LOWEST() -> Color32 {
    if light() { Color32::from_rgb(0xF5, 0xF6, 0xF9) } else { Color32::from_rgb(0x08, 0x09, 0x0C) }
}

/// Raised surfaces: hover fills and progress tracks.
#[allow(non_snake_case)]
fn HIGH() -> Color32 {
    if light() { Color32::from_rgb(0xE9, 0xEC, 0xF3) } else { Color32::from_rgb(0x1C, 0x21, 0x2C) }
}

#[allow(non_snake_case)]
fn HIGHEST() -> Color32 {
    if light() { Color32::from_rgb(0xDF, 0xE3, 0xEC) } else { Color32::from_rgb(0x23, 0x29, 0x36) }
}

/// Tinted backgrounds behind status badges.
fn tone_bg(tone: Color32) -> Color32 {
    let pick = |dark: [u8; 3], light_rgb: [u8; 3]| {
        let c = if light() { light_rgb } else { dark };
        Color32::from_rgb(c[0], c[1], c[2])
    };
    if tone == GOOD() {
        pick([0x0B, 0x29, 0x16], [0xDC, 0xFC, 0xE7])
    } else if tone == WARN() {
        pick([0x2D, 0x1C, 0x04], [0xFE, 0xF3, 0xC7])
    } else if tone == BAD() {
        pick([0x34, 0x10, 0x12], [0xFE, 0xE2, 0xE2])
    } else if tone == CYAN() {
        NAV_HI()
    } else {
        CHIP()
    }
}

fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

#[allow(non_snake_case)]
fn GOOD() -> Color32 {
    if light() { Color32::from_rgb(0x15, 0x80, 0x3D) } else { Color32::from_rgb(0x4A, 0xE1, 0x76) }
}

#[allow(non_snake_case)]
fn WARN() -> Color32 {
    if light() { Color32::from_rgb(0xB4, 0x53, 0x09) } else { Color32::from_rgb(0xFF, 0xB9, 0x5F) }
}

#[allow(non_snake_case)]
fn BAD() -> Color32 {
    if light() { Color32::from_rgb(0xDC, 0x26, 0x26) } else { Color32::from_rgb(0xFF, 0x89, 0x82) }
}

#[allow(non_snake_case)]
fn BORDER() -> Color32 {
    if light() { Color32::from_rgb(0xD4, 0xD8, 0xE1) } else { Color32::from_rgb(0x2A, 0x30, 0x3E) }
}

#[allow(non_snake_case)]
fn SELECTION() -> Color32 {
    if light() { Color32::from_rgb(0xEA, 0xF1, 0xFF) } else { Color32::from_rgb(0x11, 0x1A, 0x2E) }
}

// Download table metrics from the Stitch design.
const ROW_H: f32 = 52.0;
const HEAD_H: f32 = 34.0;
const CHECK_W: f32 = 36.0;
const PRIORITIES: [(i8, &str); 3] = [(1, "High"), (0, "Normal"), (-1, "Low")];
/// Speed limits offered for a task, in KiB per second.
const TASK_LIMITS: [(u64, &str); 7] =
    [(0, "No limit"), (256, "256 KB/s"), (512, "512 KB/s"), (1024, "1 MB/s"), (2048, "2 MB/s"), (5120, "5 MB/s"), (10240, "10 MB/s")];
const HEADER_H: f32 = 56.0;
const SIDEBAR_W: f32 = 220.0;

struct Column {
    key: &'static str,
    label: &'static str,
    width: f32,
}

const COLUMNS: [Column; 9] = [
    Column { key: "name", label: "Name", width: 220.0 },
    Column { key: "size", label: "Size", width: 92.0 },
    Column { key: "progress", label: "Progress", width: 200.0 },
    Column { key: "status", label: "Status", width: 130.0 },
    Column { key: "down", label: "Speed", width: 100.0 },
    Column { key: "eta", label: "Time left", width: 96.0 },
    Column { key: "connections", label: "Connections", width: 96.0 },
    Column { key: "created", label: "Date added", width: 128.0 },
    Column { key: "finished", label: "Date finished", width: 128.0 },
];

/// Columns shown by default; the rest can be turned on from the Columns menu.
const DEFAULT_VISIBLE: [bool; 9] = [true, true, true, true, true, true, false, true, false];

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Downloads,
    Queues,
    Notifications,
    Settings,
}

#[derive(Clone, Copy, PartialEq)]
enum Filter {
    All,
    Active,
    Waiting,
    Completed,
    Error,
    Category(Category),
}

impl Filter {
    const MAIN: [Self; 5] = [
        Self::All,
        Self::Active,
        Self::Waiting,
        Self::Completed,
        Self::Error,
    ];

    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Active => "Active",
            Self::Waiting => "Waiting",
            Self::Completed => "Completed",
            Self::Error => "Error",
            Self::Category(category) => category.label(),
        }
    }

    /// The picture on this filter's empty page.
    fn glyph(self) -> &'static str {
        match self {
            Self::All | Self::Active => "download",
            Self::Waiting => "clock",
            Self::Completed => "tick",
            Self::Error => "info",
            Self::Category(Category::Media) => "play",
            Self::Category(Category::Archives) => "folder",
            Self::Category(Category::Programs) => "open",
            Self::Category(_) => "file",
        }
    }

    fn title(self) -> String {
        match self {
            Self::All => "All downloads".into(),
            Self::Category(category) => category.label().into(),
            other => format!("{} downloads", other.label()),
        }
    }

    fn matches(self, job: &Download) -> bool {
        match self {
            Self::All => true,
            Self::Active => matches!(
                job.state,
                State::Downloading | State::Pausing | State::Paused
            ),
            Self::Waiting => job.state == State::Queued,
            Self::Completed => job.state == State::Complete,
            Self::Error => job.state == State::Failed,
            Self::Category(category) => job.category == category,
        }
    }
}

struct AddDialog {
    links: String,
    folder: String,
    error: Option<String>,
    focus: bool,
    queue: u64,
    advanced: bool,
    queue_only: bool,
    rename: String,
    /// 0 means "use the default from settings".
    connections: usize,
    user_agent: String,
    referer: String,
    cookie: String,
    headers: String,
    /// Quality for YouTube links (see `video::QUALITIES`).
    quality: String,
    /// Earlier tasks for links in this dialog, shown as a warning before adding.
    duplicates: Vec<u64>,
    allow_duplicates: bool,
    /// Other links to the same file, one per line.
    mirrors: String,
    limit_kib: u64,
    priority: i8,
}

struct ScheduleDialog {
    queue: u64,
    schedule: Schedule,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Section {
    General,
    Appearance,
    Downloads,
    Network,
    Browser,
    Video,
    Scheduler,
    Updates,
    About,
}

/// The menu in Settings: section, name, icon and its colour, and what is inside.
const SECTIONS: [(Section, &str, &str, Color32, &str); 9] = [
    (Section::General, "General", "home", Color32::from_rgb(240, 120, 140), "Save folder, window and notifications"),
    (Section::Appearance, "Appearance", "palette", Color32::from_rgb(170, 130, 255), "Theme and sidebar colour"),
    (Section::Downloads, "Downloads", "download", Color32::from_rgb(96, 140, 250), "How many at once, speed limits and retries"),
    (Section::Network, "Network", "globe", Color32::from_rgb(140, 200, 90), "Proxy and timeouts"),
    (Section::Browser, "Browser", "panel", Color32::from_rgb(45, 190, 200), "The download button in your browser"),
    (Section::Video, "Video & torrents", "play", Color32::from_rgb(235, 110, 90), "The free tools ByteBoost uses for them"),
    (Section::Scheduler, "Scheduler", "clock", Color32::from_rgb(96, 165, 250), "When each queue starts and stops"),
    (Section::Updates, "Updates", "history", Color32::from_rgb(60, 190, 130), "New versions of ByteBoost and yt-dlp"),
    (Section::About, "About", "info", Color32::from_rgb(235, 165, 60), "Version, files and licence"),
];

/// What the Settings page is editing. Changes are kept as soon as a field is left; an address
/// that can't be right stays here with an error and the old one goes on.
struct SettingsForm {
    value: Settings,
    folder: String,
    proxy: String,
    folder_error: Option<String>,
    proxy_error: Option<String>,
    saved: Option<Instant>,
}

/// Adding the extension to a browser.
struct BrowserDialog {
    browsers: Vec<crate::browsers::Browser>,
    /// The browser whose steps are shown.
    picked: usize,
    /// When the user opened it from here.
    opened: Option<i64>,
    folder: Option<PathBuf>,
    /// What was copied last: the address of the extensions page or the folder.
    copied: Option<Copied>,
    error: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Copied {
    Page,
    Folder,
}

/// The steps in a small window that stays above the browser they are about.
struct BrowserSteps {
    form: BrowserDialog,
    height: f32,
    place: Option<Pos2>,
}

impl BrowserDialog {
    fn new() -> Self {
        Self { browsers: crate::browsers::installed(), picked: 0, opened: None, folder: extension_folder(), copied: None, error: None }
    }
}

/// Checking a finished file against a published checksum.
struct ChecksumDialog {
    id: u64,
    input: String,
    running: Option<(Arc<crate::checksum::Progress>, std::sync::mpsc::Receiver<Result<Option<String>, String>>, crate::checksum::Algorithm)>,
    /// The computed checksum and what it was compared with.
    result: Option<(crate::checksum::Algorithm, String, Option<String>)>,
    error: Option<String>,
}

/// Scanning a web page for files to download.
struct GrabberDialog {
    url: String,
    /// 0 = this page only, 1 or 2 = also pages it links to on the same site.
    depth: u8,
    scan: Option<(Arc<crate::grabber::Scan>, std::sync::mpsc::Receiver<Result<Vec<crate::grabber::Found>, String>>)>,
    results: Vec<(crate::grabber::Found, bool)>,
    filter: String,
    error: Option<String>,
    scanned: bool,
}

#[derive(Default)]
struct UpdateState {
    checking: Option<std::sync::mpsc::Receiver<(Option<Result<String, String>>, Result<Option<crate::update::Release>, String>)>>,
    tools: Option<Result<String, String>>,
    app: Option<Result<Option<crate::update::Release>, String>>,
    installing: Option<std::sync::mpsc::Receiver<Result<PathBuf, String>>>,
    install_error: Option<String>,
    started: bool,
    /// Whether the user asked for the install under way.
    by_hand: bool,
    /// A downloaded update (version, helper) waiting for a quiet moment.
    ready: Option<(String, PathBuf)>,
    /// Since when ByteBoost has had nothing to do, out of sight.
    quiet: Option<Instant>,
}

enum Dialog {
    Phone,
    Add(AddDialog),
    Grabber(GrabberDialog),
    Checksum(ChecksumDialog),
    Schedule(ScheduleDialog),
    Browser(BrowserDialog),
    /// Task ids and whether to also delete the downloaded files.
    Remove(Vec<u64>, bool),
    Queue(String, Option<String>),
}

struct BrowserForm {
    form: AddDialog,
    /// The window follows the form's height.
    height: f32,
    place: Option<Pos2>,
    icon: Option<Arc<egui::IconData>>,
    /// Bring the window to the front in the next frame.
    raise: bool,
}

pub struct Desktop {
    manager: Manager,
    page: Page,
    filter: Filter,
    search: String,
    inspector: bool,
    visible: [bool; 9],
    /// Sorted column index and whether ascending.
    sort: Option<(usize, bool)>,
    selected: std::collections::HashSet<u64>,
    /// Rows were ticked rather than clicked, so the table shows what can be done with them.
    ticked: bool,
    /// Notifications already seen on the Notifications page.
    seen_events: usize,
    /// Notifications already shown as toasts.
    toasted: usize,
    toast: Option<(Event, Instant)>,
    transfer_all: bool,
    /// Overview tiles above the downloads list, and the activity heatmap under them.
    show_overview: bool,
    show_activity: bool,
    /// Palette egui is currently styled with.
    styled_light: bool,
    queue: u64,
    dialog: Option<Dialog>,
    /// New Task for a download caught in the browser, in a small window of its own.
    browser_form: Option<BrowserForm>,
    history: Vec<f32>,
    sampled: Instant,
    /// Saved connection ranges of stopped tasks, re-read from disk at most once a second.
    segment_cache: HashMap<u64, (Instant, Vec<Segment>)>,
    /// The logo shown in the sidebar.
    logo: egui::TextureHandle,
    /// Windows notifications, and the time of the newest event already announced.
    notifier: Option<crate::notify::Notifier>,
    notified_at: i64,
    /// The phone remote while it is switched on, and why it couldn't start if it couldn't.
    remote: Option<(crate::remote::Remote, std::sync::mpsc::Receiver<crate::remote::Command>)>,
    remote_error: Option<String>,
    remote_shared_at: Instant,
    /// Update checks running in the background, and what they found.
    updates: UpdateState,
    /// Downloads handed over by the browser extension; `None` when the link could not start.
    bridge: Option<std::sync::mpsc::Receiver<crate::bridge::Handoff>>,
    bridge_tried: bool,
    browser_steps: Option<BrowserSteps>,
    /// The chosen section of the Settings page, and its fields while the page is open.
    section: Section,
    settings: Option<SettingsForm>,
    /// The next close really quits instead of putting the window away.
    quitting: bool,
    /// yt-dlp and ffmpeg locations, looked up again every few seconds.
    tools: Option<(Instant, crate::video::Tools)>,
}

impl Desktop {
    pub fn new(context: &egui::Context, storage: Option<PathBuf>) -> Self {
        configure(context);
        let manager = Manager::new(storage);
        let events = manager.library.events.len();
        Self {
            manager,
            page: Page::Downloads,
            filter: Filter::All,
            search: String::new(),
            inspector: false,
            visible: DEFAULT_VISIBLE,
            sort: None,
            selected: Default::default(),
            ticked: false,
            seen_events: events,
            toasted: events,
            toast: None,
            transfer_all: false,
            show_overview: true,
            show_activity: false,
            styled_light: false,
            queue: 0,
            dialog: None,
            history: vec![0.0; 60],
            sampled: Instant::now(),
            segment_cache: HashMap::new(),
            logo: load_logo(context),
            notifier: None,
            notified_at: crate::model::now_ms(),
            remote: None,
            remote_error: None,
            remote_shared_at: Instant::now(),
            updates: UpdateState::default(),
            bridge: None,
            bridge_tried: false,
            browser_steps: None,
            section: Section::General,
            settings: None,
            quitting: false,
            browser_form: None,
            tools: None,
        }
    }

    fn video_tools(&mut self) -> crate::video::Tools {
        let stale = self.tools.as_ref().is_none_or(|(at, _)| at.elapsed() > Duration::from_secs(4));
        if stale {
            self.tools = Some((Instant::now(), crate::video::find_tools()));
        }
        self.tools.as_ref().unwrap().1.clone()
    }

    /// Checks for a ByteBoost update, and lets yt-dlp update itself when `with_tools`.
    fn start_update_check(&mut self, with_tools: bool) {
        if self.updates.checking.is_some() {
            return;
        }
        let repo = self.manager.library.settings.update_repo.clone();
        let ytdlp = self.video_tools().ytdlp;
        let (sender, receiver) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let tools = with_tools.then(|| match ytdlp {
                Some(path) => crate::update::update_ytdlp(&path),
                None => Err("yt-dlp isn't installed.".into()),
            });
            let app = crate::update::check(&crate::update::api(), crate::update::repository(&repo), crate::model::VERSION);
            let _ = sender.send((tools, app));
        });
        self.updates.checking = Some(receiver);
        self.manager.library.settings.last_update_check = crate::model::now_ms();
        if with_tools {
            self.manager.library.settings.last_tools_check = crate::model::now_ms();
        }
        self.manager.save();
    }

    /// Downloads an update; `poll_updates` installs it.
    fn download_update(&mut self, release: crate::update::Release, by_hand: bool) {
        let (sender, receiver) = std::sync::mpsc::channel();
        let storage = crate::model::storage_folder();
        std::thread::spawn(move || {
            let exe = std::env::current_exe().map_err(|e| e.to_string());
            let _ = sender.send(exe.and_then(|exe| crate::update::prepare(&release, &storage, &exe)));
        });
        self.updates.installing = Some(receiver);
        self.updates.by_hand = by_hand;
    }

    /// Installs the waiting update; ByteBoost must close right after.
    fn install_update(&mut self, restart: crate::update::Restart) -> bool {
        let Some((version, helper)) = self.updates.ready.take() else { return false };
        self.manager.library.settings.update_tried = version;
        self.manager.save();
        match crate::update::launch(&helper, restart) {
            Ok(()) => true,
            Err(error) => {
                self.updates.install_error = Some(format!("Couldn't start the update: {error}"));
                false
            }
        }
    }

    /// Nothing is downloading or being asked, so a restart loses nothing.
    fn nothing_to_do(&self) -> bool {
        self.browser_form.is_none() && self.browser_steps.is_none() && !matches!(self.dialog, Some(Dialog::Add(_))) && !self.manager.library.downloads.iter().any(|job| job.state.active() || self.manager.is_running(job.id))
    }

    /// Installs a waiting update once ByteBoost has been idle by the clock for a moment.
    fn update_when_quiet(&mut self, context: &egui::Context) {
        if self.updates.ready.is_none() || self.quitting || !crate::notify::hidden() || !self.nothing_to_do() {
            self.updates.quiet = None;
        } else if self.updates.quiet.get_or_insert_with(Instant::now).elapsed() > Duration::from_secs(20) && self.install_update(crate::update::Restart::Hidden) {
            self.quit(context);
        }
    }

    fn poll_updates(&mut self, context: &egui::Context) {
        const MINUTE: i64 = 60 * 1000;
        let first = !std::mem::replace(&mut self.updates.started, true);
        if first && self.manager.library.settings.update_tried == crate::model::VERSION {
            self.manager.library.settings.update_tried.clear();
            self.manager.save();
            if let Some(notifier) = &self.notifier {
                notifier.show(crate::notify::Notice {
                    title: format!("{} was updated", crate::model::APP_NAME),
                    body: format!("You now have version {}.", crate::model::VERSION),
                    error: false,
                    sound: false,
                });
            }
        }
        let settings = &self.manager.library.settings;
        // Soon after a start, then every three hours. GitHub allows 60 questions an hour.
        let wait = if first { 10 * MINUTE } else { 180 * MINUTE };
        if settings.auto_update && !cfg!(test) && self.manager.enabled() && self.updates.ready.is_none() && self.updates.installing.is_none() && crate::model::now_ms() - settings.last_update_check > wait {
            let week = 7 * 24 * 60 * MINUTE;
            self.start_update_check(crate::model::now_ms() - settings.last_tools_check > week);
        }
        self.update_when_quiet(context);
        if let Some(receiver) = &self.updates.checking {
            if let Ok((tools, app)) = receiver.try_recv() {
                self.updates.tools = tools.or(self.updates.tools.take());
                self.updates.checking = None;
                if let Ok(Some(release)) = &app {
                    let settings = &self.manager.library.settings;
                    // Without a checksum to compare, installing stays the user's choice.
                    if settings.auto_update && !cfg!(target_os = "macos") && release.sha256.is_some() && settings.update_tried != release.version {
                        self.download_update(release.clone(), false);
                    }
                }
                self.updates.app = Some(app);
            } else {
                context.request_repaint_after(Duration::from_millis(500));
            }
        }
        if let Some(receiver) = &self.updates.installing {
            match receiver.try_recv() {
                Ok(Ok(helper)) => {
                    self.updates.installing = None;
                    if let Some(Ok(Some(release))) = &self.updates.app {
                        self.updates.ready = Some((release.version.clone(), helper));
                    }
                    if self.updates.by_hand && self.install_update(crate::update::Restart::Window) {
                        self.quit(context);
                    }
                }
                Ok(Err(error)) => {
                    self.updates.install_error = Some(error);
                    self.updates.installing = None;
                }
                Err(_) => context.request_repaint_after(Duration::from_millis(300)),
            }
        }
    }

    /// Settings section: update status and buttons.
    fn updates_section(&mut self, ui: &mut egui::Ui, value: &mut Settings) {
        switch(ui, if cfg!(target_os = "macos") { "Check for ByteBoost and yt-dlp updates" } else { "Update ByteBoost and yt-dlp automatically" }, &mut value.auto_update);
        ui.horizontal(|ui| {
            ui.label(RichText::new("From GitHub").size(12.0).color(MUTED()));
            ui.add(egui::TextEdit::singleline(&mut value.update_repo).hint_text(RichText::new(crate::update::OFFICIAL_REPOSITORY).color(DIM())).desired_width(220.0).margin(Margin::symmetric(6, 4)));
        });
        let checking = self.updates.checking.is_some();
        ui.horizontal(|ui| {
            if ui.add_enabled(!checking, button(if checking { "Checking…" } else { "Check now" })).clicked() {
                self.manager.library.settings.update_repo = value.update_repo.clone();
                self.start_update_check(true);
            }
            if checking {
                ui.add(egui::Spinner::new().color(CYAN()));
            }
        });
        if let Some(result) = &self.updates.tools {
            let (color, text) = match result {
                Ok(text) => (GOOD(), format!("yt-dlp: {text}")),
                Err(text) => (WARN(), format!("yt-dlp: {text}")),
            };
            ui.label(RichText::new(text).size(11.5).color(color));
        }
        match self.updates.app.clone() {
            Some(Ok(Some(release))) => {
                let ready = self.updates.ready.is_some();
                let text = if ready {
                    format!("ByteBoost {} is ready. It installs after you close this window, or now:", release.version)
                } else {
                    format!("ByteBoost {} is available (you have {}).", release.version, crate::model::VERSION)
                };
                ui.label(RichText::new(text).size(12.0).color(CYAN()));
                let installing = self.updates.installing.is_some();
                if cfg!(target_os = "macos") {
                    // A Mac app is replaced from its .dmg; open the release page to get it.
                    if ui.add(primary("Open download page", true)).clicked() {
                        let _ = std::process::Command::new("open").arg(&release.page).spawn();
                    }
                } else if ui.add_enabled(!installing, primary(if installing { "Downloading…" } else { "Install and restart" }, !installing)).clicked() {
                    if !ready {
                        self.download_update(release, true);
                    } else if self.install_update(crate::update::Restart::Window) {
                        self.quit(ui.ctx());
                    }
                }
            }
            Some(Ok(None)) => {
                ui.label(RichText::new(format!("ByteBoost {} is the latest version.", crate::model::VERSION)).size(11.5).color(GOOD()));
            }
            Some(Err(text)) => {
                ui.label(RichText::new(format!("ByteBoost: {text}")).size(11.5).color(DIM()));
            }
            None => {}
        }
        if let Some(error) = &self.updates.install_error {
            ui.label(RichText::new(error).size(11.5).color(BAD()));
        }
    }

    /// Starts or stops the phone remote to match the setting, and carries out phone commands.
    fn run_remote(&mut self, context: &egui::Context) {
        let wanted = self.manager.library.settings.remote_enabled && self.manager.enabled();
        if !wanted {
            self.remote = None;
            return;
        }
        if self.remote.is_none() && self.remote_error.is_none() {
            let keys = self.manager.library.settings.paired_phones.iter().map(|p| p.key_hash.clone()).collect();
            let wake = context.clone();
            match crate::remote::Remote::start(crate::remote::PORT, keys, move || wake.request_repaint()) {
                Ok(remote) => self.remote = Some(remote),
                Err(error) => self.remote_error = Some(format!("Couldn't start on port {}: {error}", crate::remote::PORT)),
            }
        }
        let Some((remote, commands)) = &self.remote else { return };
        let commands: Vec<_> = commands.try_iter().collect();
        if self.remote_shared_at.elapsed() >= Duration::from_millis(800) {
            self.remote_shared_at = Instant::now();
            let items = self
                .manager
                .library
                .downloads
                .iter()
                .rev()
                .take(100)
                .map(|job| crate::remote::Item {
                    id: job.id,
                    name: job.name.clone(),
                    state: job.state.label().into(),
                    percent: job.total.filter(|t| *t > 0).map(|t| (job.received as f32 / t as f32 * 100.0).min(100.0)).unwrap_or(if job.state == State::Complete { 100.0 } else { -1.0 }),
                    speed: if job.bytes_per_second > 0.0 { format!("{}/s", bytes(job.bytes_per_second as u64)) } else { String::new() },
                    size: job.total.map(bytes).unwrap_or_else(|| bytes(job.received)),
                })
                .collect();
            remote.set_items(items);
        }
        for command in commands {
            match command {
                crate::remote::Command::Add(urls) => {
                    let folder = self.manager.library.settings.folder.clone();
                    let _ = self.manager.add(&urls.join("\n"), &folder, true, self.queue, TaskOptions::default(), "");
                }
                crate::remote::Command::Pause(id) => self.manager.pause(id, false),
                crate::remote::Command::Resume(id) => self.manager.resume(id),
                crate::remote::Command::Paired { device, key_hash } => {
                    self.manager.library.settings.paired_phones.push(crate::model::PairedPhone { device, key_hash, added: crate::model::now_ms() });
                    self.manager.save();
                }
            }
        }
    }

    pub fn attach_notifier(&mut self, notifier: Option<crate::notify::Notifier>) {
        self.notifier = notifier;
    }

    /// Announces downloads that finished or failed since the last frame.
    fn notify_new_events(&mut self) {
        let settings = &self.manager.library.settings;
        let fresh: Vec<Event> = self.manager.library.events.iter().filter(|event| event.at > self.notified_at).cloned().collect();
        if let Some(newest) = fresh.iter().map(|event| event.at).max() {
            self.notified_at = newest;
        }
        let Some(notifier) = &self.notifier else { return };
        if !settings.notify {
            return;
        }
        for event in fresh {
            notifier.show(crate::notify::Notice {
                title: if event.ok { "Download complete".into() } else { "Download failed".into() },
                body: if event.ok { event.name.clone() } else { format!("{}\n{}", event.name, event.message) },
                error: !event.ok,
                sound: settings.notify_sound,
            });
        }
    }

    /// Lets the browser extension start this ByteBoost when it is closed, and keeps it up to date.
    pub fn register_with_browsers(&self) {
        if let Some(folder) = extension_folder() {
            crate::wake::register(&folder);
            // Files inside a Mac app are part of its signature and must stay as they are.
            if !cfg!(target_os = "macos") {
                if let Err(error) = crate::extension::refresh(&folder) {
                    eprintln!("Could not update the browser extension: {error}");
                }
            }
        }
    }

    /// Connects the browser extension's local link (see `bridge.rs`).
    pub fn attach_bridge(&mut self, bridge: Option<std::sync::mpsc::Receiver<crate::bridge::Handoff>>) {
        self.bridge = bridge;
        self.bridge_tried = true;
    }

    fn quit(&mut self, context: &egui::Context) {
        self.save_settings_form();
        self.quitting = true;
        context.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    /// Shows the window in front, also when it was put away by the clock.
    fn come_forward(context: &egui::Context) {
        crate::notify::set_hidden(false);
        context.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        context.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        context.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    fn hide(context: &egui::Context) {
        context.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        crate::notify::set_hidden(true);
    }

    /// After a start from the browser, whose window is off the screen: hides it and gives it a
    /// normal place for later.
    pub fn put_away(&mut self, context: &egui::Context) {
        if crate::notify::in_tray() {
            Self::hide(context);
        } else {
            context.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        let (monitor, size) = context.input(|input| (input.viewport().monitor_size, input.screen_rect().size()));
        let place = monitor.map_or(Pos2::new(80.0, 80.0), |monitor| ((monitor - size) / 2.0).max(egui::Vec2::ZERO).to_pos2());
        context.send_viewport_cmd(egui::ViewportCommand::OuterPosition(place));
    }

    /// Closing the window keeps ByteBoost running behind its tray icon, so downloads and the
    /// browser button go on. Quit is in the icon's menu.
    fn follow_tray(&mut self, context: &egui::Context) {
        match crate::notify::take_choice() {
            Some(crate::notify::Choice::Open) => Self::come_forward(context),
            Some(crate::notify::Choice::Quit) => self.quit(context),
            None => {}
        }
        let stay = self.manager.library.settings.close_to_tray && crate::notify::in_tray() && !self.quitting;
        if !context.input(|input| input.viewport().close_requested()) {
            return;
        }
        self.save_settings_form();
        if !stay {
            // Closing for good is a fine moment for a waiting update, without starting again.
            if !self.quitting {
                self.install_update(crate::update::Restart::No);
            }
            return;
        }
        context.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        Self::hide(context);
        if !std::mem::replace(&mut self.manager.library.settings.tray_explained, true) {
            if let Some(notifier) = &self.notifier {
                notifier.show(crate::notify::Notice {
                    title: format!("{} is still running", crate::model::APP_NAME),
                    body: "Downloads and the browser button keep working. To quit, right-click this icon by the clock.".into(),
                    error: false,
                    sound: false,
                });
            }
        }
        self.manager.save();
    }

    fn take_handoffs(&mut self, context: &egui::Context) {
        for name in crate::bridge::browsers().into_keys() {
            if self.manager.library.extension_in.insert(name.to_owned()) {
                self.manager.save();
            }
        }
        let handoffs: Vec<_> = match &self.bridge {
            Some(bridge) => bridge.try_iter().collect(),
            None => return,
        };
        for handoff in handoffs {
            if self.receive(handoff, context) {
                Self::come_forward(context);
            }
        }
    }

    /// A download caught in the browser: show it in New Task, or start it straight away.
    /// True when the main window has something to show for it.
    fn receive(&mut self, handoff: crate::bridge::Handoff, context: &egui::Context) -> bool {
        if !self.manager.enabled() {
            return true;
        }
        if self.dialog.is_none() && self.browser_form.is_none() {
            self.manager.suggested.clear(); // left over from a cancelled New Task
        }
        for (link, name) in &handoff.names {
            if let Ok(url) = url::Url::parse(link) {
                self.manager.suggested.insert(url.into(), name.clone());
            }
        }
        let links = handoff.urls.join("\n");
        let rename = if handoff.urls.len() == 1 { handoff.filename.clone() } else { String::new() };
        // Signed-in downloads and stream addresses are often tied to the browser that got them.
        let stream = handoff.urls.iter().any(|link| crate::video::site(link) == Some("Stream"));
        let user_agent = if handoff.cookies.is_empty() && !stream { String::new() } else { handoff.user_agent.clone() };
        let in_main = self.browser_form.is_none();
        let open = match (&mut self.browser_form, &mut self.dialog) {
            (Some(small), _) => {
                small.raise = true;
                Some(&mut small.form)
            }
            (None, Some(Dialog::Add(form))) => Some(form),
            _ => None,
        };
        if let Some(form) = open {
            for link in &handoff.urls {
                if !form.links.lines().any(|line| line.trim() == link) {
                    if !form.links.trim().is_empty() {
                        form.links.push('\n');
                    }
                    form.links.push_str(link);
                }
            }
            for (field, value) in [(&mut form.referer, &handoff.referrer), (&mut form.cookie, &handoff.cookies), (&mut form.user_agent, &user_agent)] {
                if field.is_empty() {
                    *field = value.clone();
                }
            }
            form.rename.clear();
            if form.quality.is_empty() {
                form.quality = handoff.quality.clone();
            }
            return in_main;
        }
        let folder = self.manager.library.settings.folder.clone();
        let duplicates: Vec<u64> = handoff.urls.iter().flat_map(|link| self.manager.existing(link)).collect();
        if !self.manager.library.settings.browser_dialog && duplicates.is_empty() {
            let options = TaskOptions {
                referer: handoff.referrer.clone(),
                cookie: handoff.cookies.clone(),
                user_agent: user_agent.clone(),
                quality: handoff.quality.clone(),
                ..Default::default()
            };
            if self.manager.add(&links, &folder, true, self.queue, options, &rename).is_ok() {
                self.page = Page::Downloads;
                self.filter = Filter::All;
                return false;
            }
        }
        let form = AddDialog {
            links,
            folder: folder.display().to_string(),
            error: None,
            focus: true,
            queue: self.queue,
            advanced: false,
            queue_only: false,
            rename,
            connections: 0,
            user_agent,
            referer: handoff.referrer,
            cookie: handoff.cookies,
            headers: String::new(),
            quality: handoff.quality,
            duplicates,
            allow_duplicates: false,
            mirrors: String::new(),
            limit_kib: 0,
            priority: 0,
        };
        let height = 400.0;
        let place = context.input(|input| input.viewport().monitor_size).map(|monitor| ((monitor - vec2(DIALOG_W, height)) / 2.0).to_pos2());
        self.browser_form = Some(BrowserForm { form, height, place, icon: crate::window_icon().map(Arc::new), raise: true });
        false
    }

    /// New Task for the browser, on its own: the main window stays as it was.
    fn show_browser_form(&mut self, context: &egui::Context) {
        self.show_browser_steps(context);
        let Some(mut small) = self.browser_form.take() else {
            crate::notify::set_busy(self.browser_steps.is_some());
            return;
        };
        crate::notify::set_busy(true);
        let mut builder = egui::ViewportBuilder::default()
            .with_title(format!("New Task - {}", crate::model::APP_NAME))
            .with_inner_size([DIALOG_W, small.height])
            .with_decorations(false)
            .with_resizable(false)
            .with_active(true);
        if let Some(place) = small.place {
            builder = builder.with_position(place);
        }
        if let Some(icon) = small.icon.clone() {
            builder = builder.with_icon(icon);
        }
        let open = context.show_viewport_immediate(egui::ViewportId::from_hash_of("browser-form"), builder, |context, _| {
            if std::mem::take(&mut small.raise) {
                context.send_viewport_cmd(egui::ViewportCommand::Focus);
            }
            let open = egui::CentralPanel::default()
                .frame(Frame::new().fill(DIALOG()))
                .show(context, |ui| {
                    let strip = Rect::from_min_size(ui.max_rect().min, vec2(DIALOG_W, 36.0));
                    drag_strip(ui, strip, "form-drag");
                    let shown = ui.scope(|ui| dialog_frame(ui, "New Task", |ui| self.add_form(ui, &mut small.form)));
                    small.height = shown.response.rect.height().ceil().max(120.0);
                    shown.inner
                })
                .inner;
            context
                .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("form-border")))
                .rect_stroke(context.screen_rect(), 0, Stroke::new(1.0_f32, surface(52, 52, 52)), StrokeKind::Inside);
            open && !context.input(|input| input.viewport().close_requested() || input.key_pressed(egui::Key::Escape))
        });
        if open {
            self.browser_form = Some(small);
        }
    }

    /// The steps for adding the extension, once the browser is open: a browser in front of the
    /// ByteBoost window would hide them.
    fn show_browser_steps(&mut self, context: &egui::Context) {
        let Some(mut steps) = self.browser_steps.take() else { return };
        let place = *steps.place.get_or_insert_with(|| {
            // Bottom right, clear of the taskbar and of the page's own buttons at the top.
            let screen = context.input(|input| input.viewport().monitor_size).unwrap_or(vec2(1366.0, 768.0));
            Pos2::new((screen.x - DIALOG_W - 24.0).max(0.0), (screen.y - steps.height - 90.0).max(0.0))
        });
        let builder = egui::ViewportBuilder::default()
            .with_title(format!("Add to browser - {}", crate::model::APP_NAME))
            .with_inner_size([DIALOG_W, steps.height])
            .with_position(place)
            .with_decorations(false)
            .with_resizable(false)
            .with_active(false)
            .with_always_on_top();
        let open = context.show_viewport_immediate(egui::ViewportId::from_hash_of("browser-steps"), builder, |context, _| {
            let open = egui::CentralPanel::default()
                .frame(Frame::new().fill(DIALOG()))
                .show(context, |ui| {
                    let strip = Rect::from_min_size(ui.max_rect().min, vec2(DIALOG_W - 40.0, 36.0));
                    drag_strip(ui, strip, "steps-drag");
                    let shown = ui.scope(|ui| dialog_frame(ui, "Add ByteBoost to your browser", |ui| self.browser_steps_form(ui, &mut steps.form)));
                    steps.height = shown.response.rect.height().ceil().max(120.0);
                    shown.inner
                })
                .inner;
            context
                .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("steps-border")))
                .rect_stroke(context.screen_rect(), 0, Stroke::new(1.0_f32, surface(52, 52, 52)), StrokeKind::Inside);
            open && !context.input(|input| input.viewport().close_requested())
        });
        if open {
            self.browser_steps = Some(steps);
        }
    }

    /// Fills the in-memory list with sample rows so screenshots show a populated window.
    pub fn seed_demo(&mut self) {
        let folder = self.manager.library.settings.folder.clone();
        let samples: [(&str, &str, State, u64, Option<u64>, f64); 7] = [
            ("ubuntu-24.04-desktop-amd64.iso", "https://releases.ubuntu.com/24.04/", State::Downloading, 2_310_000_000, Some(6_100_000_000), 11_800_000.0),
            ("Blender-4.2-windows-x64.msi", "https://download.blender.org/release/", State::Downloading, 120_000_000, Some(342_000_000), 4_200_000.0),
            ("annual-report-2026.pdf", "https://files.example.com/reports/", State::Complete, 8_400_000, Some(8_400_000), 0.0),
            ("product-launch-film.mp4", "https://cdn.example.com/media/", State::Paused, 412_000_000, Some(980_000_000), 0.0),
            ("dataset-archive.7z", "https://mirror.example.org/data/", State::Queued, 0, None, 0.0),
            ("vacation-photos.zip", "https://share.example.net/", State::Failed, 64_000_000, Some(220_000_000), 0.0),
            ("podcast-episode-42.mp3", "https://podcasts.example.com/", State::Complete, 58_000_000, Some(58_000_000), 0.0),
        ];
        for (index, (name, url, state, received, total, speed)) in samples.into_iter().enumerate() {
            self.manager.library.downloads.push(Download {
                id: 9000 + index as u64,
                queue: 0,
                url: format!("{url}{name}"),
                name: name.into(),
                folder: folder.clone(),
                category: Category::from_name(name),
                state,
                received,
                total,
                note: if state == State::Failed {
                    "Server closed the connection. Resume to retry.".into()
                } else {
                    String::new()
                },
                saved_file: None,
                bytes_per_second: speed,
                options: Default::default(),
                created: crate::model::now_ms() - index as i64 * 3_600_000,
                finished: (state == State::Complete).then(crate::model::now_ms),
                scan: None,
            });
        }
        self.selected.insert(9000);
        let today = chrono::Local::now().date_naive();
        for (back, gib) in [(6, 1.2), (5, 3.4), (4, 0.6), (3, 2.1), (2, 4.8), (1, 1.7), (0, 4.2)] {
            let key = (today - chrono::Duration::days(back)).format("%Y-%m-%d").to_string();
            self.manager.library.daily.insert(key, (gib * 1_073_741_824.0) as u64);
        }
        self.history = (0..60)
            .map(|i| 9_000_000.0 + 6_000_000.0 * ((i as f32) * 0.35).sin().abs())
            .collect();
    }

    /// Lets the screenshot mode open a specific page.
    pub fn set_page(&mut self, name: &str) {
        self.page = match name {
            "dashboard" | "activity" => {
                self.show_overview = true;
                self.show_activity = name == "activity";
                Page::Downloads
            }
            "queues" => Page::Queues,
            name if name.starts_with("settings") => {
                let wanted = name.trim_start_matches("settings").trim_start_matches('-');
                self.section = SECTIONS.iter().map(|(section, ..)| *section).find(|section| format!("{section:?}").to_lowercase() == wanted).unwrap_or(Section::General);
                Page::Settings
            }
            "notifications" => Page::Notifications,
            _ => Page::Downloads,
        };
    }

    fn speed(&self) -> f64 {
        self.manager
            .library
            .downloads
            .iter()
            .map(|job| job.bytes_per_second)
            .sum()
    }

    pub fn draw(&mut self, context: &egui::Context) {
        let want_light = match self.manager.library.settings.theme.as_str() {
            "light" => true,
            "dark" => false,
            _ => context.system_theme() == Some(egui::Theme::Light),
        };
        if want_light != self.styled_light {
            apply_visuals(context, want_light);
            self.styled_light = want_light;
        }
        self.manager.tick();
        self.follow_tray(context);
        self.notify_new_events();
        self.run_remote(context);
        self.poll_updates(context);
        self.take_handoffs(context);
        // A hidden window can't answer this, and eframe would keep the processor busy waiting for
        // it. The tray thread wakes it instead; the long wait ends any such earlier waiting.
        context.request_repaint_after(if crate::notify::hidden() { Duration::from_secs(3600) } else { Duration::from_millis(180) });
        if self.sampled.elapsed() >= Duration::from_secs(1) {
            self.sampled = Instant::now();
            let speed = self.speed() as f32;
            self.history.remove(0);
            self.history.push(speed);
        }
        if self.dialog.is_none()
            && context.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::N))
            && self.manager.enabled()
        {
            self.new_download();
        }

        if crate::notify::hidden() {
            // Nobody sees the main window; only the browser's form may be open.
            self.save_settings_form();
            return self.show_browser_form(context);
        }

        // Status bar across the whole window, then the sidebar, then the page.
        egui::TopBottomPanel::bottom("status")
            .exact_height(28.0)
            .show_separator_line(false)
            .frame(Frame::new().fill(LOWEST()).inner_margin(Margin::symmetric(20, 0)))
            .show(context, |ui| {
                let r = ui.max_rect();
                ui.painter().hline((r.left() - 20.0)..=(r.right() + 20.0), r.top(), Stroke::new(1.0_f32, LINE()));
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| self.status_bar(ui));
            });
        egui::SidePanel::left("navigation")
            .exact_width(SIDEBAR_W)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::new().fill(LOWEST()))
            .show(context, |ui| {
                let r = ui.max_rect();
                ui.painter().vline(r.right() - 0.5, r.y_range(), Stroke::new(1.0_f32, LINE()));
                let strip = Rect::from_min_max(r.min, Pos2::new(r.right(), r.top() + HEADER_H));
                drag_strip(ui, strip, "sidebar-drag");
                self.sidebar(ui);
            });
        egui::CentralPanel::default()
            .frame(Frame::new().fill(PANEL()))
            .show(context, |ui| {
                let top = ui.max_rect();
                let strip = Rect::from_min_max(top.min, Pos2::new(top.right(), top.top() + HEADER_H));
                drag_strip(ui, strip, "panel-drag");
                if self.page == Page::Downloads {
                    self.downloads(ui);
                } else {
                    Frame::new().inner_margin(Margin { left: 20, right: 20, top: 14, bottom: 16 }).show(ui, |ui| {
                        ui.set_min_size(ui.available_size());
                        match self.page {
                            Page::Queues => self.queues(ui),
                            Page::Notifications => self.notifications(ui),
                            _ => self.settings_page(ui),
                        }
                    });
                }
            });
        if self.page != Page::Settings && self.settings.is_some() {
            self.save_settings_form();
            self.settings = None;
        }
        window_chrome(context);
        self.toast(context);
        self.show_dialog(context);
        self.show_browser_form(context);
    }

    fn new_download(&mut self) {
        let mut links = String::new();
        if self.manager.library.settings.clipboard {
            if let Ok(text) = arboard::Clipboard::new().and_then(|mut clipboard| clipboard.get_text()) {
                links = text
                    .lines()
                    .map(str::trim)
                    .filter(|line| {
                        url::Url::parse(line)
                            .is_ok_and(|url| matches!(url.scheme(), "http" | "https"))
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
        }
        self.dialog = Some(Dialog::Add(AddDialog {
            links,
            folder: self.manager.library.settings.folder.display().to_string(),
            error: None,
            focus: true,
            queue: self.queue,
            advanced: false,
            queue_only: false,
            rename: String::new(),
            connections: 0,
            user_agent: String::new(),
            referer: String::new(),
            cookie: String::new(),
            headers: String::new(),
            quality: String::new(),
            duplicates: Vec::new(),
            allow_duplicates: false,
            mirrors: String::new(),
            limit_kib: 0,
            priority: 0,
        }));
    }

    /// Shows how to add the extension, starting with a browser that doesn't have it.
    fn add_to_browser(&mut self) {
        let mut form = BrowserDialog::new();
        form.picked = form.browsers.iter().position(|browser| !self.manager.library.extension_in.contains(browser.name)).unwrap_or(0);
        self.browser_steps = None;
        self.dialog = Some(Dialog::Browser(form));
    }

    fn open_schedule(&mut self, id: u64) {
        if let Some(queue) = self.manager.library.queues.iter().find(|queue| queue.id == id) {
            self.dialog = Some(Dialog::Schedule(ScheduleDialog { queue: id, schedule: queue.schedule.clone(), error: None }));
        }
    }

    fn open_settings(&mut self, section: Section) {
        self.page = Page::Settings;
        self.section = section;
    }

    // ------------------------------------------------------------- sidebar

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let area = ui.max_rect();
        // Logo and name.
        let mark = Rect::from_min_size(area.min + vec2(20.0, 14.0), vec2(28.0, 28.0));
        ui.painter().image(self.logo.id(), mark, Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE);
        ui.painter().text(Pos2::new(mark.right() + 10.0, mark.center().y), Align2::LEFT_CENTER, crate::model::APP_NAME, title_font(16.0), TEXT());

        let total = self.manager.library.downloads.len();
        let mut y = area.top() + 70.0;
        for (page, label, glyph, count) in [
            (Page::Downloads, "Downloads", "download", Some(total)),
            (Page::Queues, "Queues", "queue", None),
        ] {
            let row = Rect::from_min_size(Pos2::new(area.left() + 16.0, y), vec2(area.width() - 32.0, 36.0));
            if nav(ui, row, label, glyph, self.page == page, count.map(|n| n.to_string())) {
                self.page = page;
            }
            y += 40.0;
        }

        // Bottom section: notifications and settings, under a hairline.
        let unread = self.manager.library.events.len().saturating_sub(self.seen_events);
        let settings = Rect::from_min_size(Pos2::new(area.left() + 16.0, area.bottom() - 52.0), vec2(area.width() - 32.0, 36.0));
        let bell = settings.translate(vec2(0.0, -40.0));
        let browser = bell.translate(vec2(0.0, -40.0));
        ui.painter().hline(area.x_range(), browser.top() - 16.0, Stroke::new(1.0_f32, LINE()));
        if nav(ui, browser, "Add to browser", "globe", false, None) {
            self.add_to_browser();
        }
        let badge = (unread > 0).then(|| if unread > 99 { "99+".to_owned() } else { unread.to_string() });
        if nav(ui, bell, "Notifications", "bell", self.page == Page::Notifications, badge) {
            self.page = Page::Notifications;
        }
        if nav(ui, settings, "Settings", "gear", self.page == Page::Settings, None) {
            self.page = Page::Settings;
        }
    }

    // ----------------------------------------------------------- dashboard

    /// Four stat cards above the list: speed with a live area chart, tasks with a stacked
    /// bar, transferred with a 7-day chart and the speed limit with a gauge. The activity
    /// heatmap folds out underneath when turned on from the More menu.
    fn overview(&mut self, ui: &mut egui::Ui) {
        const CARD_H: f32 = 116.0;
        const ACTIVITY_H: f32 = 156.0;
        let gap = 12.0;
        let height = CARD_H + if self.show_activity { gap + ACTIVITY_H } else { 0.0 };
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let downloads = &self.manager.library.downloads;
        let total = downloads.len();
        let active = downloads.iter().filter(|j| j.state.active()).count();
        let waiting = downloads.iter().filter(|j| j.state == State::Queued).count();
        let done = downloads.iter().filter(|j| j.state == State::Complete).count();
        let failed = downloads.iter().filter(|j| j.state == State::Failed).count();
        let speed = self.speed();
        let peak = self.history.iter().copied().fold(speed as f32, f32::max) as f64;
        let limit = self.manager.library.settings.limit_kib;
        let now = chrono::Local::now().date_naive();
        let day = |back: i64| {
            let key = (now - chrono::Duration::days(back)).format("%Y-%m-%d").to_string();
            self.manager.library.daily.get(&key).copied().unwrap_or(0)
        };
        let week: Vec<u64> = (0..7).rev().map(day).collect();
        let today = day(0);
        let all_time: u64 = self.manager.library.daily.values().sum();
        let width = (area.width() - gap * 3.0) / 4.0;
        let wide = width >= 250.0;
        // In the smallest windows a card has room for its name and figure only.
        let compact = width < 170.0;
        let card_at = |index: usize| Rect::from_min_size(Pos2::new(area.left() + index as f32 * (width + gap), area.top()), vec2(width, CARD_H));
        let painter = ui.painter().clone();
        let head_y = |r: Rect| r.top() + 24.0;
        let value_y = |r: Rect| r.top() + 62.0;

        // Download speed: big number and a live area chart along the bottom.
        let r = card_at(0);
        stat_card(&painter, r, if wide { "Download speed" } else { "Speed" }, "download", CYAN());
        if speed > 0.0 {
            live_badge(&painter, Pos2::new(r.right() - 14.0, head_y(r)), wide);
        } else if !compact {
            painter.text(Pos2::new(r.right() - 14.0, head_y(r)), Align2::RIGHT_CENTER, "Idle", mono(11.0), MUTED());
        }
        big_number(&painter, Pos2::new(r.left() + 16.0, value_y(r)), &format!("{}/s", bytes(speed as u64)), TEXT());
        let chart = Rect::from_min_max(Pos2::new(r.left() + 1.0, r.bottom() - 34.0), Pos2::new(r.right() - 1.0, r.bottom() - 1.0));
        area_chart(&painter, chart, &self.history, CYAN());
        if peak > 0.0 && wide {
            painter.text(Pos2::new(r.right() - 14.0, value_y(r)), Align2::RIGHT_CENTER, format!("peak {}/s", bytes(peak as u64)), mono(11.0), MUTED());
        }

        // Tasks: total, a stacked bar of states, and a legend.
        let r = card_at(1);
        stat_card(&painter, r, "Tasks", "queue", Color32::from_rgb(0xA7, 0x8B, 0xFA));
        if !compact {
            painter.text(Pos2::new(r.right() - 14.0, head_y(r)), Align2::RIGHT_CENTER, format!("{total} total"), mono(11.0), MUTED());
        }
        let galley = big_number(&painter, Pos2::new(r.left() + 16.0, value_y(r)), &active.to_string(), TEXT());
        painter.text(Pos2::new(galley.right() + 6.0, value_y(r) + 5.0), Align2::LEFT_CENTER, "running now", FontId::proportional(12.0), MUTED());
        let bar = Rect::from_min_max(Pos2::new(r.left() + 16.0, r.bottom() - 38.0), Pos2::new(r.right() - 16.0, r.bottom() - 32.0));
        let parts = [(active, CYAN(), "active"), (waiting, MUTED(), "waiting"), (done, GOOD(), "done"), (failed, BAD(), "failed")];
        stacked_bar(&painter, bar, &parts.iter().map(|(n, c, _)| (*n, *c)).collect::<Vec<_>>());
        let mut x = bar.left();
        for (count, tone, word) in parts {
            if count == 0 && word == "failed" {
                continue;
            }
            painter.circle_filled(Pos2::new(x + 3.0, r.bottom() - 17.0), 3.0, tone);
            let label = if wide { format!("{count} {word}") } else { count.to_string() };
            let text = painter.text(Pos2::new(x + 10.0, r.bottom() - 17.0), Align2::LEFT_CENTER, label, FontId::proportional(11.5), MUTED());
            x = text.right() + if compact { 8.0 } else { 12.0 };
        }

        // Transferred: today or all time, with the last seven days as bars.
        let r = card_at(2);
        stat_card(&painter, r, if wide { "Transferred" } else { "Data" }, "history", GOOD());
        let (pill_w, labels) = if wide { (54.0, ["Today", "All time"]) } else { (36.0, ["Day", "All"]) };
        let toggle = Rect::from_min_size(Pos2::new(r.right() - 14.0 - (pill_w * 2.0 + 4.0), head_y(r) - 11.0), vec2(pill_w * 2.0 + 4.0, 22.0));
        if !compact {
            painter.rect_filled(toggle, 6, PANEL());
            painter.rect_stroke(toggle, 6, Stroke::new(1.0_f32, BORDER()), StrokeKind::Inside);
        }
        for (index, label) in labels.into_iter().enumerate().filter(|_| !compact) {
            let on = self.transfer_all == (index == 1);
            let pill = Rect::from_min_size(toggle.min + vec2(2.0 + index as f32 * pill_w, 2.0), vec2(pill_w, 18.0));
            if on {
                painter.rect_filled(pill, 4, HIGH());
            }
            painter.text(pill.center(), Align2::CENTER_CENTER, label, title_font(11.0), if on { TEXT() } else { MUTED() });
            if ui.interact(pill, ui.id().with(("transfer", index)), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                self.transfer_all = index == 1;
            }
        }
        big_number(&painter, Pos2::new(r.left() + 16.0, value_y(r)), &bytes(if self.transfer_all && !compact { all_time } else { today }), TEXT());
        let bars = Rect::from_min_max(Pos2::new(r.left() + r.width() * 0.52, r.top() + 48.0), Pos2::new(r.right() - 14.0, r.bottom() - 12.0));
        if !compact {
            week_bars(&painter, bars, &week, GOOD());
        }
        let week_total: u64 = week.iter().sum();
        let caption = if wide { format!("{} this week", bytes(week_total)) } else { format!("{} / 7d", bytes(week_total)) };
        painter.text(Pos2::new(r.left() + 16.0, r.bottom() - 17.0), Align2::LEFT_CENTER, caption, FontId::proportional(11.5), MUTED());

        // Speed limit: mode, and a gauge of current speed against the limit.
        let r = card_at(3);
        let response = ui.interact(r, ui.id().with("limit-card"), Sense::click());
        let tone = if limit > 0 { WARN() } else { CYAN() };
        stat_card(&painter, r, "Speed limit", "gear", tone);
        if response.hovered() {
            painter.rect_filled(r, 12, overlay(5));
            painter.rect_stroke(r, 12, Stroke::new(1.0_f32, BORDER()), StrokeKind::Inside);
        }
        if !compact {
            painter.text(Pos2::new(r.right() - 14.0, head_y(r)), Align2::RIGHT_CENTER, "Change", title_font(11.0), CYAN());
        }
        let mode = match (limit > 0, compact) {
            (true, false) => "Limited",
            (false, false) => "Standard",
            (true, true) => "On",
            (false, true) => "Off",
        };
        big_number(&painter, Pos2::new(r.left() + 16.0, value_y(r)), mode, if limit > 0 { WARN() } else { TEXT() });
        let gauge = Rect::from_min_max(Pos2::new(r.left() + 16.0, r.bottom() - 38.0), Pos2::new(r.right() - 16.0, r.bottom() - 32.0));
        painter.rect_filled(gauge, 3, HIGHEST());
        let (fill, caption) = if limit > 0 {
            let cap = (limit * 1024) as f64;
            ((speed / cap).clamp(0.0, 1.0) as f32, format!("{}/s of {}/s", bytes(speed as u64), bytes(limit * 1024)))
        } else {
            (1.0, "Unlimited · full speed".to_owned())
        };
        if fill > 0.0 {
            let tint = if limit > 0 { tone } else { tone.gamma_multiply(0.45) };
            painter.rect_filled(gauge.with_max_x(gauge.left() + gauge.width() * fill), 3, tint);
        }
        paint_text_font(ui, r.left() + 16.0, r.bottom() - 17.0, &caption, mono(11.0), MUTED(), r.right() - 12.0);
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Change the speed limit").clicked() {
            self.open_settings(Section::Downloads);
        }

        if self.show_activity {
            let r = Rect::from_min_size(Pos2::new(area.left(), area.top() + CARD_H + gap), vec2(area.width(), ACTIVITY_H));
            self.activity(ui, r);
        }
    }

    fn activity(&self, ui: &mut egui::Ui, r: Rect) {
        use chrono::Datelike;
        stat_card(ui.painter(), r, "Activity", "history", GOOD());
        let painter = ui.painter().clone();
        let daily = &self.manager.library.daily;
        let today = chrono::Local::now().date_naive();
        let step = ((r.height() - 92.0) / 7.0).clamp(7.0, 14.0);
        let cell = step - 3.0;
        let label_w = 40.0;
        let columns = (((r.width() - label_w - 40.0) / step).floor() as i64).clamp(4, 53);
        let grid_w = columns as f32 * step;
        let left = r.center().x - (grid_w + label_w) / 2.0 + label_w;
        let top = r.top() + 52.0;
        let today_row = today.weekday().num_days_from_sunday() as i64;
        let start = today - chrono::Duration::days((columns - 1) * 7 + today_row);
        let value = |date: chrono::NaiveDate| daily.get(&date.format("%Y-%m-%d").to_string()).copied().unwrap_or(0);
        let max = (0..columns * 7)
            .map(|offset| value(start + chrono::Duration::days(offset)))
            .max()
            .unwrap_or(0);
        let levels = if light() {
            [
                Color32::from_rgb(235, 238, 244),
                Color32::from_rgb(199, 215, 254),
                Color32::from_rgb(147, 180, 253),
                Color32::from_rgb(59, 118, 242),
                Color32::from_rgb(29, 78, 216),
            ]
        } else {
            [
                overlay(14),
                Color32::from_rgb(19, 37, 79),
                Color32::from_rgb(27, 58, 133),
                Color32::from_rgb(37, 99, 235),
                Color32::from_rgb(97, 139, 255),
            ]
        };
        let mut last_month = None;
        for column in 0..columns {
            let first = start + chrono::Duration::days(column * 7);
            if last_month != Some(first.month()) && first.day() <= 7 {
                painter.text(
                    Pos2::new(left + column as f32 * step, top - 8.0),
                    Align2::LEFT_BOTTOM,
                    first.format("%b").to_string(),
                    FontId::proportional(11.0),
                    MUTED(),
                );
            }
            last_month = Some(first.month());
            for weekday in 0..7 {
                let date = first + chrono::Duration::days(weekday);
                if date > today {
                    continue;
                }
                let bytes_that_day = value(date);
                let level = if bytes_that_day == 0 || max == 0 {
                    0
                } else {
                    ((bytes_that_day as f64 / max as f64 * 4.0).ceil() as usize).clamp(1, 4)
                };
                let rect = Rect::from_min_size(
                    Pos2::new(left + column as f32 * step, top + weekday as f32 * step),
                    vec2(cell, cell),
                );
                painter.rect_filled(rect, 2, levels[level]);
                if level > 0 && ui.rect_contains_pointer(rect) {
                    egui::show_tooltip_at_pointer(ui.ctx(), ui.layer_id(), egui::Id::new(("day", column, weekday)), |ui| {
                        ui.label(format!("{}: {}", date.format("%b %-d, %Y"), bytes(bytes_that_day)));
                    });
                }
            }
        }
        for (weekday, label) in [(1, "Mon"), (3, "Wed"), (5, "Fri")] {
            painter.text(
                Pos2::new(left - 8.0, top + weekday as f32 * step + cell / 2.0),
                Align2::RIGHT_CENTER,
                label,
                FontId::proportional(11.0),
                MUTED(),
            );
        }
        let mut x = r.right() - 16.0;
        let y = r.bottom() - 18.0;
        let more = painter.text(Pos2::new(x, y), Align2::RIGHT_CENTER, "More", FontId::proportional(11.0), MUTED());
        x = more.left() - 6.0;
        for color in levels.iter().rev() {
            painter.rect_filled(Rect::from_min_size(Pos2::new(x - 10.0, y - 5.0), vec2(10.0, 10.0)), 2, *color);
            x -= 13.0;
        }
        painter.text(Pos2::new(x - 2.0, y), Align2::RIGHT_CENTER, "Less", FontId::proportional(11.0), MUTED());
    }

    // ------------------------------------------------------- notifications

    fn notifications(&mut self, ui: &mut egui::Ui) {
        self.seen_events = self.manager.library.events.len();
        ui.horizontal(|ui| {
            page_title(ui, "Notifications");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(CAPTION_RESERVE);
                if !self.manager.library.events.is_empty() && ui.add(button("Clear all")).clicked() {
                    self.manager.library.events.clear();
                    self.seen_events = 0;
                    self.toasted = 0;
                    self.manager.save();
                }
            });
        });
        ui.add_space(12.0);
        let events: Vec<Event> = self.manager.library.events.iter().rev().cloned().collect();
        if events.is_empty() {
            let area = ui.available_rect_before_wrap();
            let center = Pos2::new(area.center().x, area.top() + area.height() * 0.4);
            ui.painter().text(center, Align2::CENTER_CENTER, "No notifications yet", title_font(14.0), TEXT());
            ui.painter().text(center + vec2(0.0, 24.0), Align2::CENTER_CENTER, "Finished and failed downloads show up here.", FontId::proportional(12.0), MUTED());
            return;
        }
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (index, event) in events.iter().enumerate() {
                let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), 54.0), Sense::click());
                let painter = ui.painter();
                painter.rect_filled(row, 10, if response.hovered() { surface(30, 30, 30) } else { CARD() });
                painter.rect_stroke(row, 10, Stroke::new(1.0_f32, BORDER()), StrokeKind::Inside);
                event_icon(painter, Pos2::new(row.left() + 24.0, row.center().y), event.ok);
                let title = format!("{} {}", event.name, if event.ok { "finished" } else { "failed" });
                paint_text_font(ui, row.left() + 46.0, row.top() + 19.0, &title, title_font(13.0), TEXT(), row.right() - 170.0);
                paint_text(ui, row.left() + 46.0, row.top() + 37.0, &event.message, 11.5, MUTED(), row.right() - 16.0);
                right_text(ui.painter(), row.right() - 16.0, row.top() + 19.0, &when(event.at), MUTED());
                let exists = self.manager.library.downloads.iter().any(|j| j.id == event.task);
                let response = response
                    .on_hover_cursor(if exists { egui::CursorIcon::PointingHand } else { egui::CursorIcon::Default })
                    .on_hover_text(if exists { "Show this task" } else { "This task was removed" });
                if response.clicked() && exists {
                    self.page = Page::Downloads;
                    self.filter = Filter::All;
                    self.search.clear();
                    self.selected.clear();
                    self.selected.insert(event.task);
                    self.inspector = true;
                }
                let _ = index;
            }
        });
    }

    /// Pops up a toast for each new finished or failed download, like Motrix.
    fn toast(&mut self, context: &egui::Context) {
        let count = self.manager.library.events.len();
        if count > self.toasted {
            self.toast = self.manager.library.events.last().cloned().map(|event| (event, Instant::now()));
        }
        self.toasted = count;
        let Some((event, since)) = self.toast.clone() else { return };
        if since.elapsed() > Duration::from_secs(6) {
            self.toast = None;
            return;
        }
        context.request_repaint_after(Duration::from_millis(250));
        let mut close = false;
        egui::Area::new(egui::Id::new("toast"))
            .order(egui::Order::Foreground)
            .anchor(Align2::RIGHT_TOP, vec2(-22.0, 58.0))
            .show(context, |ui| {
                Frame::new()
                    .fill(surface(18, 18, 18))
                    .stroke(Stroke::new(1.0_f32, surface(52, 52, 52)))
                    .corner_radius(10)
                    .inner_margin(Margin::symmetric(12, 10))
                    .show(ui, |ui| {
                        ui.set_width(300.0);
                        ui.horizontal(|ui| {
                            let (mark, _) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                            event_icon(ui.painter(), mark.center(), event.ok);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 2.0;
                                ui.set_max_width(240.0);
                                let title = format!("{} {}", event.name, if event.ok { "finished" } else { "failed" });
                                ui.add(egui::Label::new(heading(title, 13.0).color(TEXT())).wrap());
                                ui.add(egui::Label::new(RichText::new(&event.message).size(11.5).color(MUTED())).truncate());
                            });
                            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                                let (x, response) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                                icon(ui.painter(), x.center(), "close", if response.hovered() { TEXT() } else { MUTED() }, 4.0);
                                close = response.clicked();
                            });
                        });
                    });
            });
        if close {
            self.toast = None;
        }
    }

    // ----------------------------------------------------------- downloads

    fn downloads(&mut self, ui: &mut egui::Ui) {
        let full = ui.max_rect();
        let header = Rect::from_min_size(full.min, vec2(full.width(), HEADER_H));
        ui.painter().hline(header.x_range(), header.bottom() - 0.5, Stroke::new(1.0_f32, LINE()));
        self.header(ui, header);

        let page = Rect::from_min_max(Pos2::new(full.left() + 20.0, header.bottom() + 20.0), full.max - vec2(20.0, 20.0));
        ui.scope_builder(UiBuilder::new().max_rect(page), |ui| {
            if let Some(message) = self.manager.notice.clone() {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(message).color(BAD()).size(12.5));
                    if ui.add(button("Dismiss")).clicked() {
                        self.manager.notice = None;
                    }
                });
                ui.add_space(12.0);
            }
            if self.show_overview {
                self.overview(ui);
                ui.add_space(16.0);
            }
            let content = Rect::from_min_max(ui.cursor().min, page.max);
            let shown = self.shown();
            let visible: std::collections::HashSet<u64> = shown.iter().map(|j| j.id).collect();
            self.selected.retain(|id| visible.contains(id));
            let details = self.inspector && !self.selected.is_empty();
            let (list, drawer) = if details && !shown.is_empty() {
                let h = 212.0_f32.min(content.height() * 0.5);
                (content.with_max_y(content.bottom() - h - 16.0), Some(content.with_min_y(content.bottom() - h)))
            } else {
                (content, None)
            };
            ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
                if shown.is_empty() {
                    self.empty_state(ui, content);
                } else {
                    self.table(ui, &shown, list);
                    if let Some(drawer) = drawer {
                        self.inspector_panel(ui, drawer);
                    }
                }
            });
        });
    }

    /// The page header: filter title, search, toolbar and the New button.
    fn header(&mut self, ui: &mut egui::Ui, header: Rect) {
        let inner = header.shrink2(vec2(20.0, 0.0));
        // Title with the filter menu.
        let galley = ui.painter().layout_no_wrap(self.filter.title(), title_font(20.0), TEXT());
        let title = Rect::from_min_size(Pos2::new(inner.left() - 8.0, header.center().y - 16.0), vec2(galley.size().x + 36.0, 32.0));
        let title_response = ui.interact(title, ui.id().with("filter-title"), Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand);
        if title_response.hovered() {
            ui.painter().rect_filled(title, 8, CHIP());
        }
        ui.painter().galley(Pos2::new(title.left() + 8.0, title.center().y - galley.size().y / 2.0), galley, TEXT());
        icon(ui.painter(), Pos2::new(title.right() - 14.0, title.center().y), "chevron", MUTED(), 3.4);
        let popup = ui.make_persistent_id("filter-menu");
        if title_response.clicked() {
            ui.memory_mut(|memory| memory.toggle_popup(popup));
        }
        egui::popup::popup_below_widget(ui, popup, &title_response, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(200.0);
            for filter in Filter::MAIN {
                self.filter_item(ui, filter);
            }
            ui.separator();
            for category in Category::ALL {
                self.filter_item(ui, Filter::Category(category));
            }
        });

        // Toolbar on the right, leaving room for the window buttons.
        let right = ui
            .scope_builder(
                UiBuilder::new()
                    .max_rect(Rect::from_min_max(inner.min, Pos2::new(inner.right() - CAPTION_RESERVE, inner.bottom())))
                    .layout(Layout::right_to_left(Align::Center)),
                |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if new_button(ui) && self.manager.enabled() {
                        self.new_download();
                    }
                    ui.add_space(4.0);
                    self.toolbar(ui);
                },
            )
            .response
            .rect;

        // Search, centred, as wide as the space allows (at most 448px).
        let (lo, hi) = (title.right() + 20.0, right.left() - 20.0);
        let width = (hi - lo).min(448.0);
        if width >= 150.0 {
            let center = header.center().x.clamp(lo + width / 2.0, hi - width / 2.0);
            let rect = Rect::from_center_size(Pos2::new(center, header.center().y), vec2(width, 32.0));
            self.search_box(ui, rect);
        }
    }

    fn search_box(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let id = egui::Id::new("download-search");
        if ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::F)) {
            ui.memory_mut(|memory| memory.request_focus(id));
        }
        let focused = ui.memory(|memory| memory.has_focus(id));
        ui.painter().rect_filled(rect, 8, FIELD());
        ui.painter().rect_stroke(rect, 8, Stroke::new(1.0_f32, if focused { CYAN() } else { BORDER() }), StrokeKind::Inside);
        icon(ui.painter(), Pos2::new(rect.left() + 18.0, rect.center().y), "search", MUTED(), 5.5);
        let kbd = ui.painter().layout_no_wrap(if cfg!(target_os = "macos") { "Cmd F" } else { "Ctrl F" }.into(), mono(11.0), MUTED());
        let chip_rect = Rect::from_min_size(
            Pos2::new(rect.right() - 10.0 - kbd.size().x - 12.0, rect.center().y - 10.0),
            vec2(kbd.size().x + 12.0, 20.0),
        );
        let show_kbd = self.search.is_empty() && !focused;
        if show_kbd {
            ui.painter().rect_filled(chip_rect, 4, CHIP());
            ui.painter().rect_stroke(chip_rect, 4, Stroke::new(1.0_f32, BORDER()), StrokeKind::Inside);
            ui.painter().galley(chip_rect.center() - kbd.size() / 2.0, kbd, MUTED());
        }
        let field = Rect::from_min_max(
            Pos2::new(rect.left() + 32.0, rect.top() + 4.0),
            Pos2::new(if show_kbd { chip_rect.left() - 6.0 } else { rect.right() - 30.0 }, rect.bottom() - 4.0),
        );
        ui.scope_builder(UiBuilder::new().max_rect(field), |ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.search)
                    .id(id)
                    .frame(false)
                    .hint_text(RichText::new("Search downloads").color(MUTED()))
                    .font(FontId::proportional(13.0))
                    .text_color(TEXT())
                    .desired_width(field.width())
                    .margin(Margin::symmetric(0, 4)),
            );
        });
        if !self.search.is_empty() {
            let clear = Rect::from_center_size(Pos2::new(rect.right() - 16.0, rect.center().y), vec2(20.0, 20.0));
            let response = ui.interact(clear, ui.id().with("clear-search"), Sense::click());
            icon(ui.painter(), clear.center(), "close", if response.hovered() { TEXT() } else { MUTED() }, 4.0);
            if response.on_hover_text("Clear search").clicked() {
                self.search.clear();
            }
        }
    }

    fn filter_item(&mut self, ui: &mut egui::Ui, filter: Filter) {
        let count = self.manager.library.downloads.iter().filter(|j| filter.matches(j)).count();
        let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::click());
        if response.hovered() {
            ui.painter().rect_filled(rect, 4, overlay(14));
        }
        if self.filter == filter {
            icon(ui.painter(), Pos2::new(rect.left() + 9.0, rect.center().y), "tick", TEXT(), 4.0);
        }
        ui.painter().text(Pos2::new(rect.left() + 22.0, rect.center().y), Align2::LEFT_CENTER, filter.label(), FontId::proportional(12.5), TEXT());
        ui.painter().text(Pos2::new(rect.right() - 6.0, rect.center().y), Align2::RIGHT_CENTER, count.to_string(), FontId::proportional(12.0), MUTED());
        if response.clicked() {
            self.filter = filter;
        }
    }

    /// Resume, Pause, Columns and More: square outlined buttons as in the design.
    /// Resume and Pause act on the selection, or on every task when nothing is selected.
    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let targets: Vec<Download> = {
            let picked: Vec<Download> = self.manager.library.downloads.iter().filter(|j| self.selected.contains(&j.id)).cloned().collect();
            if picked.is_empty() { self.manager.library.downloads.clone() } else { picked }
        };
        let scope = if self.selected.is_empty() { "all" } else { "selected" };

        // Right-to-left: More, Columns, Pause, Resume.
        let more = tool_button(ui, "more", true, false).on_hover_text("More actions");
        let popup = ui.make_persistent_id("more-menu");
        if more.clicked() {
            ui.memory_mut(|memory| memory.toggle_popup(popup));
        }
        egui::popup::popup_below_widget(ui, popup, &more, egui::PopupCloseBehavior::CloseOnClick, |ui| {
            ui.set_min_width(200.0);
            if ui.add_enabled(self.manager.enabled(), egui::Button::new("New download…")).clicked() {
                self.new_download();
            }
            if ui.add_enabled(self.manager.enabled(), egui::Button::new("Connect phone…")).clicked() {
                self.dialog = Some(Dialog::Phone);
            }
            if ui.add_enabled(self.manager.enabled(), egui::Button::new("Grab files from a website…")).clicked() {
                self.dialog = Some(Dialog::Grabber(GrabberDialog {
                    url: String::new(),
                    depth: 0,
                    scan: None,
                    results: Vec::new(),
                    filter: String::new(),
                    error: None,
                    scanned: false,
                }));
            }
            let picked: Vec<u64> = self
                .manager
                .library
                .downloads
                .iter()
                .filter(|j| self.selected.contains(&j.id) && !j.state.active())
                .map(|j| j.id)
                .collect();
            if ui.add_enabled(!picked.is_empty(), egui::Button::new("Remove selected…")).clicked() {
                self.dialog = Some(Dialog::Remove(picked, false));
            }
            let finished: Vec<u64> = self.manager.library.downloads.iter().filter(|j| j.state == State::Complete).map(|j| j.id).collect();
            if ui.add_enabled(!finished.is_empty(), egui::Button::new("Clear completed")).clicked() {
                for id in finished {
                    self.manager.remove(id, false);
                }
            }
            ui.separator();
            ui.checkbox(&mut self.show_overview, "Show overview");
            ui.checkbox(&mut self.show_activity, "Show activity");
            ui.checkbox(&mut self.inspector, "Show task details");
            ui.separator();
            if ui.button("Settings").clicked() {
                self.open_settings(Section::Downloads);
            }
            if ui.button("Open download folder").clicked() {
                let folder = self.manager.library.settings.folder.clone();
                self.open_path(&folder);
            }
        });

        let columns = tool_button(ui, "columns", true, false).on_hover_text("Columns");
        let popup = ui.make_persistent_id("columns-menu");
        if columns.clicked() {
            ui.memory_mut(|memory| memory.toggle_popup(popup));
        }
        egui::popup::popup_below_widget(ui, popup, &columns, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
            ui.set_min_width(160.0);
            for (index, col) in COLUMNS.iter().enumerate().skip(1) {
                ui.checkbox(&mut self.visible[index], col.label);
            }
        });

        let pausable: Vec<u64> = targets.iter().filter(|j| j.state == State::Downloading).map(|j| j.id).collect();
        if tool_button(ui, "pause", !pausable.is_empty(), true).on_hover_text(format!("Pause {scope}")).clicked() {
            if self.selected.is_empty() {
                self.manager.pause_all();
            } else {
                for id in pausable {
                    self.manager.pause(id, false);
                }
            }
        }
        let startable: Vec<u64> = targets
            .iter()
            .filter(|j| matches!(j.state, State::Paused | State::Failed) || (scope == "selected" && j.state == State::Queued))
            .map(|j| j.id)
            .collect();
        if tool_button(ui, "play", !startable.is_empty(), true).on_hover_text(format!("Resume {scope}")).clicked() {
            self.manager.resume_many(&startable);
        }
    }

    /// The ticked tasks, in the order of the list.
    fn picked(&self) -> Vec<Download> {
        self.shown().into_iter().filter(|j| self.selected.contains(&j.id)).collect()
    }

    /// What can be done with the ticked tasks; takes the place of the column titles.
    fn bulk_bar(&mut self, ui: &mut egui::Ui, area: Rect) {
        let jobs = self.picked();
        let builder = UiBuilder::new().max_rect(area).layout(Layout::left_to_right(Align::Center));
        ui.scope_builder(builder, |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            ui.spacing_mut().button_padding = vec2(9.0, 3.0);
            ui.label(heading(format!("{} selected", jobs.len()), 12.0).color(TEXT()));
            ui.add_space(6.0);
            self.bulk_actions(ui, &jobs, small_button);
            egui::menu::menu_custom_button(ui, small_button("More"), |ui| self.bulk_options(ui, &jobs));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(small_button("Clear")).on_hover_text("Untick every download").clicked() {
                    self.selected.clear();
                }
            });
        });
    }

    fn bulk_actions(&mut self, ui: &mut egui::Ui, jobs: &[Download], button: fn(&str) -> egui::Button<'_>) {
        let ids = |wanted: &dyn Fn(&Download) -> bool| jobs.iter().filter(|j| wanted(j)).map(|j| j.id).collect::<Vec<_>>();
        let start = ids(&|j| matches!(j.state, State::Queued | State::Paused | State::Failed) && !self.manager.is_waiting(j.id));
        let pause = ids(&|j| j.state == State::Downloading || self.manager.retrying(j.id) || self.manager.is_waiting(j.id));
        let remove = ids(&|j| !j.state.active());
        if ui.add_enabled(!start.is_empty(), button("Resume")).clicked() {
            self.manager.resume_many(&start);
            ui.close_menu();
        }
        if ui.add_enabled(!pause.is_empty(), button("Pause")).clicked() {
            for id in pause {
                self.manager.pause(id, false);
            }
            ui.close_menu();
        }
        let response = ui.add_enabled(!remove.is_empty(), button("Remove…"));
        if response.on_disabled_hover_text("Pause these downloads first").clicked() {
            self.dialog = Some(Dialog::Remove(remove, false));
            ui.close_menu();
        }
    }

    fn bulk_options(&mut self, ui: &mut egui::Ui, jobs: &[Download]) {
        let open: Vec<&Download> = jobs.iter().filter(|j| j.state != State::Complete).collect();
        let idle: Vec<u64> = open.iter().filter(|j| !j.state.active()).map(|j| j.id).collect();
        let queues: Vec<_> = self.manager.library.queues.iter().map(|queue| (queue.id, queue.name.clone())).collect();
        if queues.len() > 1 && !idle.is_empty() {
            ui.menu_button("Move to queue", |ui| {
                for (queue, name) in queues {
                    if ui.button(name).clicked() {
                        for id in &idle {
                            self.manager.move_to_queue(*id, queue);
                        }
                        ui.close_menu();
                    }
                }
            });
        }
        if !open.is_empty() {
            ui.menu_button("Priority", |ui| {
                for (value, label) in PRIORITIES {
                    if ui.radio(open.iter().all(|j| j.options.priority == value), label).clicked() {
                        for job in &open {
                            self.manager.set_priority(job.id, value);
                        }
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button("Speed limit for each", |ui| {
                for (kib, label) in TASK_LIMITS {
                    if ui.radio(open.iter().all(|j| j.options.limit_kib == kib), label).clicked() {
                        for job in &open {
                            self.manager.set_task_limit(job.id, kib);
                        }
                        ui.close_menu();
                    }
                }
            });
        }
        if ui.button("Copy links").clicked() {
            ui.ctx().copy_text(jobs.iter().map(|j| j.url.as_str()).collect::<Vec<_>>().join("\n"));
            ui.close_menu();
        }
    }

    fn shown(&self) -> Vec<Download> {
        let query = self.search.trim().to_lowercase();
        let mut list: Vec<Download> = self
            .manager
            .library
            .downloads
            .iter()
            .filter(|job| {
                self.filter.matches(job)
                    && (query.is_empty()
                        || job.name.to_lowercase().contains(&query)
                        || job.url.to_lowercase().contains(&query))
            })
            .cloned()
            .collect();
        if let Some((index, ascending)) = self.sort {
            let key = COLUMNS[index].key;
            let connections = self.manager.library.settings.connections;
            list.sort_by(|a, b| {
                let order = if key == "name" {
                    a.name.to_lowercase().cmp(&b.name.to_lowercase())
                } else {
                    sort_value(a, key, connections)
                        .partial_cmp(&sort_value(b, key, connections))
                        .unwrap_or(std::cmp::Ordering::Equal)
                };
                if ascending { order } else { order.reverse() }
            });
        }
        list
    }

    /// Shown instead of the table when it has no rows: what goes here and how to begin.
    fn empty_state(&mut self, ui: &mut egui::Ui, area: Rect) {
        ui.painter().rect_filled(area, 10, CARD());
        ui.painter().rect_stroke(area, 10, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
        let click = ui.interact(area, ui.id().with("empty"), Sense::click());
        if click.double_clicked() && self.manager.enabled() {
            self.new_download();
        }
        let searching = !self.search.trim().is_empty();
        // Someone whose browser already sends downloads here needs no second button.
        let connected = !self.manager.library.extension_in.is_empty();
        let (glyph, title, hint, action) = if searching {
            ("search", "No matching downloads", "Try a different name or link.", "Clear search")
        } else if self.filter != Filter::All {
            (self.filter.glyph(), "Nothing here", "Downloads that match this filter show up here.", "Show all downloads")
        } else if connected {
            ("download", "No downloads yet", "Paste a link, or click ByteBoost's button on a video in your browser.", "New download")
        } else {
            ("download", "No downloads yet", "Paste a link here, or add ByteBoost to your browser to download from any page.", "New download")
        };
        let browser = self.filter == Filter::All && !searching && !connected;

        // Short windows leave the picture out.
        let picture = area.height() >= 230.0;
        let height = if picture { 190.0 } else { 104.0 };
        let mut y = area.center().y - height / 2.0;
        let x = area.center().x;
        let painter = ui.painter().clone();
        if picture {
            let tile = Rect::from_center_size(Pos2::new(x, y + 32.0), vec2(64.0, 64.0));
            painter.rect_filled(tile, 16, CYAN().gamma_multiply(if light() { 0.10 } else { 0.14 }));
            painter.rect_stroke(tile, 16, Stroke::new(1.0_f32, CYAN().gamma_multiply(0.30)), StrokeKind::Inside);
            icon(&painter, tile.center(), glyph, CYAN(), 13.0);
            y += 86.0;
        }
        painter.text(Pos2::new(x, y + 10.0), Align2::CENTER_CENTER, title, title_font(18.0), TEXT());
        let mut text = egui::text::LayoutJob::simple(hint.into(), FontId::proportional(13.0), MUTED(), (area.width() - 40.0).max(100.0));
        text.halign = Align::Center;
        painter.galley(Pos2::new(x, y + 30.0), painter.layout_job(text), MUTED());

        let gap = 8.0;
        let widths: &[f32] = if browser { &[136.0, 136.0] } else { &[160.0] };
        let total = widths.iter().sum::<f32>() + gap * (widths.len() - 1) as f32;
        let at = |index: usize| Rect::from_min_size(Pos2::new(x - total / 2.0 + widths[..index].iter().map(|w| w + gap).sum::<f32>(), y + 68.0), vec2(widths[index], 34.0));
        let ready = self.manager.enabled();
        if ui.put(at(0), primary(action, ready)).clicked() {
            if searching {
                self.search.clear();
            } else if self.filter != Filter::All {
                self.filter = Filter::All;
            } else if ready {
                self.new_download();
            }
        }
        if browser && ui.put(at(1), button("Add to browser")).clicked() {
            self.add_to_browser();
        }
    }

    /// Active columns as (column index, left, right), with the name column flexing.
    fn layout_columns(&self, rect: Rect) -> Vec<(usize, f32, f32)> {
        let fixed: f32 = COLUMNS
            .iter()
            .enumerate()
            .skip(1)
            .filter(|(i, _)| self.visible[*i])
            .map(|(_, c)| c.width)
            .sum();
        let name_w = (rect.width() - CHECK_W - fixed - 8.0).max(COLUMNS[0].width);
        let mut x = rect.left() + 4.0 + CHECK_W;
        let mut out = Vec::new();
        for (index, col) in COLUMNS.iter().enumerate() {
            if !self.visible[index] {
                continue;
            }
            let w = if index == 0 { name_w } else { col.width };
            out.push((index, x, x + w));
            x += w;
        }
        out
    }

    fn table(&mut self, ui: &mut egui::Ui, shown: &[Download], area: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(area, 10, CARD());
        let header = Rect::from_min_size(area.min, vec2(area.width(), HEAD_H));
        painter.rect_filled(header, CornerRadius { nw: 10, ne: 10, sw: 0, se: 0 }, CHIP());
        painter.hline(header.x_range(), header.bottom(), Stroke::new(1.0_f32, LINE()));
        let columns = self.layout_columns(header);

        let all = !shown.is_empty() && shown.iter().all(|j| self.selected.contains(&j.id));
        let some = shown.iter().any(|j| self.selected.contains(&j.id));
        let check = Rect::from_center_size(Pos2::new(header.left() + 4.0 + CHECK_W / 2.0, header.center().y), vec2(14.0, 14.0));
        if checkbox(ui, check, all, some && !all, ui.id().with("all")) {
            if all {
                self.selected.clear();
            } else {
                self.selected = shown.iter().map(|j| j.id).collect();
                self.ticked = true;
            }
        }
        let bulk = self.ticked && some;
        if bulk {
            self.bulk_bar(ui, header.with_min_x(header.left() + 4.0 + CHECK_W + 12.0).with_max_x(header.right() - 12.0));
        }
        for (index, left, right) in columns.iter().filter(|_| !bulk) {
            let col = &COLUMNS[*index];
            let pad = 12.0;
            let cell = Rect::from_min_max(Pos2::new(*left, header.top()), Pos2::new(*right, header.bottom()));
            let response = ui
                .interact(cell, ui.id().with(("sort", *index)), Sense::click())
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .on_hover_text("Sort by this column");
            if response.clicked() {
                self.sort = match self.sort {
                    Some((current, true)) if current == *index => Some((current, false)),
                    Some((current, false)) if current == *index => None,
                    _ => Some((*index, true)),
                };
            }
            let sorted = self.sort.filter(|(current, _)| current == index).map(|(_, ascending)| ascending);
            let color = if sorted.is_some() || response.hovered() { TEXT() } else { MUTED() };
            let galley = painter.layout_no_wrap(col.label.into(), title_font(11.0), color);
            let end = left + pad + galley.size().x;
            painter.galley(Pos2::new(left + pad, header.center().y - galley.size().y / 2.0), galley, color);
            if let Some(ascending) = sorted {
                icon(&painter, Pos2::new((end + 9.0).min(right - 6.0), header.center().y), if ascending { "chevron-up" } else { "chevron" }, TEXT(), 3.0);
            }
        }

        let body = Rect::from_min_max(Pos2::new(area.left(), header.bottom() + 1.0), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            ui.set_clip_rect(body.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (index, job) in shown.iter().enumerate() {
                    ui.push_id(job.id, |ui| self.task_row(ui, job, index));
                }
                let (_, click) = ui.allocate_exact_size(vec2(ui.available_width(), ui.available_height().max(0.0)), Sense::click());
                if click.clicked() {
                    self.selected.clear();
                }
            });
        });
        painter.rect_stroke(area, 10, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
    }

    /// Connection ranges for a task: live while it runs, otherwise cached from disk.
    fn task_segments(&mut self, id: u64) -> Vec<Segment> {
        if self.manager.is_running(id) {
            self.segment_cache.remove(&id);
            return self.manager.segments(id);
        }
        let fresh = self
            .segment_cache
            .get(&id)
            .is_some_and(|(at, _)| at.elapsed() < Duration::from_secs(1));
        if !fresh {
            let segments = self.manager.segments(id);
            self.segment_cache.insert(id, (Instant::now(), segments));
        }
        self.segment_cache[&id].1.clone()
    }

    fn task_row(&mut self, ui: &mut egui::Ui, job: &Download, index: usize) {
        let (row, response) = ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
        let painter = ui.painter().clone();
        let selected = self.selected.contains(&job.id);
        if selected {
            painter.rect_filled(row, 0, SELECTION());
        } else if response.hovered() {
            painter.rect_filled(row, 0, CHIP());
        }
        if index > 0 {
            painter.hline(row.x_range(), row.top(), Stroke::new(1.0_f32, LINE()));
        }
        let cy = row.center().y;
        let check = Rect::from_center_size(Pos2::new(row.left() + 4.0 + CHECK_W / 2.0, cy), vec2(14.0, 14.0));
        if checkbox(ui, check, selected, false, ui.id().with("check")) {
            if selected {
                self.selected.remove(&job.id);
            } else {
                if !self.ticked {
                    // Clicking a row only shows its details; ticking starts a new choice.
                    self.selected.clear();
                }
                self.selected.insert(job.id);
                self.ticked = true;
            }
        }
        let segments = self.task_segments(job.id);
        let retrying = self.manager.retrying(job.id);
        let progress = job
            .total
            .filter(|t| *t > 0)
            .map(|t| (job.received as f64 / t as f64).clamp(0.0, 1.0) as f32)
            .or((job.state == State::Complete).then_some(1.0));
        let pad = 12.0;
        for (column, left, right) in self.layout_columns(row) {
            let (l, r) = (left + pad, right - pad);
            match COLUMNS[column].key {
                "name" => {
                    let tile = Rect::from_min_size(Pos2::new(l, cy - 14.0), vec2(28.0, 28.0));
                    painter.rect_filled(tile, 6, CHIP());
                    painter.rect_stroke(tile, 6, Stroke::new(1.0_f32, BORDER()), StrokeKind::Inside);
                    let glyph = match (job.state, job.category) {
                        (State::Downloading, _) => "download",
                        (_, Category::Media) => "play",
                        (_, Category::Archives) => "folder",
                        (_, Category::Programs) => "open",
                        _ => "file",
                    };
                    let ink = if job.state == State::Downloading { CYAN() } else { MUTED() };
                    icon(&painter, tile.center(), glyph, ink, 5.5);
                    let text_left = tile.right() + 12.0;
                    paint_text_font(ui, text_left, cy - 8.0, &job.name, title_font(13.0), TEXT(), r);
                    let host = url::Url::parse(&job.url).ok().and_then(|u| u.host_str().map(|h| h.trim_start_matches("www.").to_owned())).unwrap_or_default();
                    let mut extras = Vec::new();
                    match job.options.priority {
                        1 => extras.push("High priority".to_owned()),
                        -1 => extras.push("Low priority".to_owned()),
                        _ => {}
                    }
                    if job.options.limit_kib > 0 && job.state != State::Complete {
                        extras.push(format!("max {}/s", bytes(job.options.limit_kib * 1024)));
                    }
                    if !job.options.mirrors.is_empty() {
                        extras.push(format!("{} mirror{}", job.options.mirrors.len(), if job.options.mirrors.len() == 1 { "" } else { "s" }));
                    }
                    match &job.scan {
                        Some(crate::model::ScanState::Clean) => extras.push("Scanned, no threats".into()),
                        Some(crate::model::ScanState::Skipped(_)) => extras.push("Not scanned".into()),
                        _ => {}
                    }
                    let line = std::iter::once(host).chain(extras).collect::<Vec<_>>().join(" · ");
                    if (job.state == State::Failed || matches!(job.scan, Some(crate::model::ScanState::Threat(_)))) && !job.note.is_empty() {
                        let reason = job.note.split(". ").next().unwrap_or(&job.note).trim_end_matches('.');
                        paint_text(ui, text_left, cy + 9.0, &format!("{line} · {reason}"), 12.0, BAD(), r);
                    } else {
                        paint_text(ui, text_left, cy + 9.0, &line, 12.0, MUTED(), r);
                    }
                }
                "size" => {
                    let text = job.total.or((job.received > 0).then_some(job.received)).map(bytes).unwrap_or_else(|| "—".into());
                    paint_text(ui, l, cy, &text, 12.0, TEXT(), r);
                }
                "progress" => {
                    let label = progress.map(|p| format!("{:.0}%", p * 100.0)).unwrap_or_else(|| "—".into());
                    let active = job.state == State::Downloading;
                    painter.text(Pos2::new(r, cy), Align2::RIGHT_CENTER, &label, mono(11.0), if active { TEXT() } else { MUTED() });
                    let track = Rect::from_min_max(Pos2::new(l, cy - 4.0), Pos2::new(r - 44.0, cy + 4.0));
                    if track.width() > 16.0 {
                        cell_bar(&painter, track, job, &segments, progress.unwrap_or(0.0));
                    }
                }
                "status" => {
                    let (tone, label) = match (&job.scan, retrying) {
                        (_, true) => (WARN(), "Retrying"),
                        (Some(crate::model::ScanState::Scanning), _) => (CYAN(), "Scanning"),
                        (Some(crate::model::ScanState::Threat(_)), _) => (BAD(), "Threat found"),
                        _ => (bar_tone(job.state), job.state.label()),
                    };
                    status_pill(&painter, Pos2::new(l, cy), label, tone, false);
                }
                "down" => {
                    if job.state == State::Downloading && job.bytes_per_second > 0.0 {
                        paint_text(ui, l, cy, &format!("{}/s", bytes(job.bytes_per_second as u64)), 12.0, TEXT(), r);
                    } else {
                        paint_text(ui, l, cy, "—", 12.0, MUTED(), r);
                    }
                }
                "eta" => {
                    let text = (job.state == State::Downloading).then(|| eta_short(job)).flatten().unwrap_or_else(|| "—".into());
                    paint_text(ui, l, cy, &text, 12.0, MUTED(), r);
                }
                "connections" => {
                    let count = segments.iter().filter(|s| matches!(s.link, Link::Receiving | Link::Connecting)).count();
                    let text = if job.state == State::Downloading { count.to_string() } else { "—".into() };
                    paint_text(ui, l, cy, &text, 12.0, MUTED(), r);
                }
                "created" => paint_text(ui, l, cy, &capitalised(&when(job.created)), 12.0, MUTED(), r),
                "finished" => match job.finished {
                    Some(at) => paint_text(ui, l, cy, &capitalised(&when(at)), 12.0, MUTED(), r),
                    None => paint_text(ui, l, cy, "—", 12.0, MUTED(), r),
                },
                _ => {}
            }
        }

        if response.clicked() {
            let toggle = ui.input(|i| i.modifiers.command || i.modifiers.ctrl);
            if toggle {
                if !self.selected.remove(&job.id) {
                    self.selected.insert(job.id);
                }
                self.ticked = true;
            } else {
                self.selected.clear();
                self.selected.insert(job.id);
                self.ticked = false;
            }
        }
        if response.secondary_clicked() && !selected {
            self.ticked = false;
            self.selected.clear();
            self.selected.insert(job.id);
        }
        if response.double_clicked() {
            self.file_action(job);
        }
        let hint = if job.note.is_empty() { job.name.clone() } else { format!("{}\n{}", job.name, job.note) };
        response.on_hover_text(hint).context_menu(|ui| self.file_menu(ui, job));
    }

    /// The details of the selected task: facts on the left, the IDM-style segment map and
    /// connection list on the right.
    fn inspector_panel(&mut self, ui: &mut egui::Ui, area: Rect) {
        let painter = ui.painter().clone();
        painter.rect_filled(area, 10, CARD());
        painter.rect_stroke(area, 10, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
        let Some(job) = self.manager.library.downloads.iter().find(|j| self.selected.contains(&j.id)).cloned() else {
            return;
        };
        let segments = self.task_segments(job.id);
        let split = area.left() + area.width() * 5.0 / 12.0;
        painter.vline(split, area.y_range(), Stroke::new(1.0_f32, LINE()));

        // Left: name, connections and facts.
        let left = Rect::from_min_max(area.min + vec2(16.0, 16.0), Pos2::new(split - 16.0, area.bottom() - 16.0));
        let receiving = segments.iter().filter(|s| matches!(s.link, Link::Receiving | Link::Connecting)).count();
        let meta = if segments.is_empty() { String::new() } else { format!("{} connection{}", segments.len(), if segments.len() == 1 { "" } else { "s" }) };
        let meta_w = painter.layout_no_wrap(meta.clone(), mono(11.0), CYAN()).size().x;
        painter.text(Pos2::new(left.right(), left.top() + 8.0), Align2::RIGHT_CENTER, &meta, mono(11.0), CYAN());
        paint_text_font(ui, left.left(), left.top() + 8.0, &job.name, title_font(14.0), TEXT(), left.right() - meta_w - 12.0);
        let size = match job.total {
            Some(total) => format!("{} of {} ({:.0}%)", bytes(job.received), bytes(total), job.received as f64 / total.max(1) as f64 * 100.0),
            None => format!("{} of unknown size", bytes(job.received)),
        };
        let speed = if job.bytes_per_second > 0.0 { format!("{}/s", bytes(job.bytes_per_second as u64)) } else { "—".into() };
        let rows: [(&str, String, bool); 5] = [
            ("Source URL", job.url.clone(), true),
            ("Save folder", job.folder.display().to_string(), true),
            ("Size", size, false),
            ("Speed", speed, false),
            ("Time left", eta_short(&job).unwrap_or_else(|| "—".into()), false),
        ];
        let mut y = left.bottom() - (rows.len() as f32 - 1.0) * 20.0 - 6.0;
        for (label, value, code) in rows {
            painter.text(Pos2::new(left.left(), y), Align2::LEFT_CENTER, label, title_font(11.0), MUTED());
            if code {
                paint_text_font(ui, left.left() + 100.0, y, &value, mono(11.0), TEXT(), left.right());
            } else {
                paint_text(ui, left.left() + 100.0, y, &value, 12.0, TEXT(), left.right());
            }
            y += 20.0;
        }
        if !job.note.is_empty() {
            paint_text(ui, left.left(), left.top() + 30.0, &job.note, 12.0, BAD(), left.right());
        }

        // Right: segment map and connections.
        let right = Rect::from_min_max(Pos2::new(split + 16.0, area.top() + 16.0), area.max - vec2(16.0, 16.0));
        painter.text(Pos2::new(right.left(), right.top() + 6.0), Align2::LEFT_CENTER, "Segment map", title_font(11.0), MUTED());
        let summary = if segments.is_empty() { String::new() } else { format!("{} chunks · {receiving} active", segments.len()) };
        painter.text(Pos2::new(right.right(), right.top() + 6.0), Align2::RIGHT_CENTER, summary, mono(11.0), MUTED());
        let map = Rect::from_min_size(Pos2::new(right.left(), right.top() + 18.0), vec2(right.width(), 14.0));
        segment_map(&painter, map, &job, &segments);

        let table = Rect::from_min_max(Pos2::new(right.left(), map.bottom() + 12.0), right.max);
        painter.rect_filled(table, 6, PANEL());
        let head = Rect::from_min_size(table.min, vec2(table.width(), 24.0));
        painter.rect_filled(head, CornerRadius { nw: 6, ne: 6, sw: 0, se: 0 }, CHIP());
        painter.hline(head.x_range(), head.bottom(), Stroke::new(1.0_f32, LINE()));
        let (c1, c2, c3) = (table.left() + 12.0, table.left() + 60.0, table.left() + 190.0);
        for (x, label) in [(c1, "#"), (c2, "Downloaded"), (c3, "Status")] {
            painter.text(Pos2::new(x, head.center().y), Align2::LEFT_CENTER, label, title_font(11.0), MUTED());
        }
        let body = Rect::from_min_max(Pos2::new(table.left(), head.bottom() + 1.0), table.max);
        if segments.is_empty() {
            let message = match job.state {
                State::Complete => "Download complete. Connections are closed.",
                State::Queued => "Connections open when the task starts.",
                _ => "No connection details for this task.",
            };
            painter.text(Pos2::new(c1, body.top() + 14.0), Align2::LEFT_CENTER, message, FontId::proportional(12.0), MUTED());
        } else {
            ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
                ui.set_clip_rect(body.intersect(ui.clip_rect()));
                egui::ScrollArea::vertical()
                    .id_salt("connections")
                    .auto_shrink([false, false])
                    .min_scrolled_height(0.0)
                    .max_height(body.height().max(0.0))
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (index, segment) in segments.iter().enumerate() {
                            let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                            if index > 0 {
                                ui.painter().hline(row.x_range(), row.top(), Stroke::new(1.0_f32, LINE()));
                            }
                            let cy = row.center().y;
                            ui.painter().text(Pos2::new(c1, cy), Align2::LEFT_CENTER, (index + 1).to_string(), mono(11.0), MUTED());
                            ui.painter().text(Pos2::new(c2, cy), Align2::LEFT_CENTER, bytes(segment.received), FontId::proportional(12.0), TEXT());
                            let (text, color) = match segment.link {
                                Link::Complete => ("Chunk complete".to_owned(), GOOD()),
                                Link::Receiving if !segment.note.is_empty() => (format!("Receiving data… {}", segment.note), CYAN()),
                                Link::Receiving => ("Receiving data…".to_owned(), CYAN()),
                                Link::Failed => (format!("Error: {}", segment.note), BAD()),
                                other => (other.label().to_owned(), MUTED()),
                            };
                            paint_text(ui, c3, cy, &text, 12.0, color, row.right() - 8.0);
                        }
                    });
            });
        }
        painter.rect_stroke(table, 6, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
    }

    /// The bottom bar: global speed and speed limit on the left, library state on the right.
    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.label(RichText::new("Global speed: ").font(mono(11.0)).color(MUTED()));
        ui.label(RichText::new(format!("{}/s", bytes(self.speed() as u64))).font(mono(11.0)).color(TEXT()));
        ui.add_space(14.0);
        ui.label(RichText::new("|").size(12.0).color(BORDER()));
        ui.add_space(14.0);
        let limit = self.manager.effective_limit();
        let scheduled = limit != self.manager.library.settings.limit_kib;
        let mode = match (limit > 0, scheduled) {
            (true, true) => format!("Speed limit: {}/s (schedule)", bytes(limit * 1024)),
            (true, false) => format!("Speed limit: {}/s", bytes(limit * 1024)),
            _ => "Speed limit: Standard".into(),
        };
        let response = ui.add(egui::Label::new(RichText::new(mode).size(12.0).color(MUTED())).sense(Sense::click()));
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Change the speed limit").clicked() {
            self.open_settings(Section::Downloads);
        }
        let running = self.manager.active_queues.len();
        if running > 0 {
            ui.add_space(14.0);
            ui.label(RichText::new("|").size(12.0).color(BORDER()));
            ui.add_space(14.0);
            ui.label(RichText::new(format!("{running} queue{} running", if running == 1 { "" } else { "s" })).size(12.0).color(MUTED()));
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let enabled = self.manager.enabled();
            ui.label(RichText::new(if enabled { "Library ready" } else { "Library unavailable" }).size(12.0).color(MUTED()));
            ui.add_space(6.0);
            let (dot, _) = ui.allocate_exact_size(vec2(6.0, 6.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 3.0, if enabled { GOOD() } else { BAD() });
        });
    }

    // -------------------------------------------------------------- queues

    fn queues(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            page_title(ui, "Queues");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(CAPTION_RESERVE);
                if ui.add_enabled(self.manager.enabled(), button("New queue")).clicked() {
                    self.dialog = Some(Dialog::Queue(String::new(), None));
                }
            });
        });
        ui.add_space(14.0);
        let queues: Vec<_> = self
            .manager
            .library
            .queues
            .iter()
            .map(|q| (q.id, q.name.clone(), q.schedule.clone()))
            .collect();
        for (id, name, schedule) in queues {
            let waiting = self.manager.library.downloads.iter().filter(|j| j.queue == id && j.state == State::Queued).count();
            let running = self.manager.active_queues.contains(&id);
            Frame::new()
                .fill(CARD())
                .stroke(Stroke::new(1.0_f32, CARD_EDGE()))
                .corner_radius(12)
                .inner_margin(Margin::symmetric(16, 14))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                        ui.painter().circle_filled(dot.center(), 4.0, if running { GOOD() } else { DIM() });
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 2.0;
                            ui.label(heading(&name, 14.0).color(TEXT()));
                            let days = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                                .iter()
                                .enumerate()
                                .filter(|(i, _)| schedule.days & (1 << i) != 0)
                                .map(|(_, d)| *d)
                                .collect::<Vec<_>>()
                                .join(" ");
                            let detail = if schedule.enabled {
                                format!("{waiting} waiting  ·  starts {} on {days}", schedule.start)
                            } else {
                                format!("{waiting} waiting  ·  no schedule")
                            };
                            ui.label(RichText::new(detail).size(12.0).color(MUTED()));
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add_enabled(self.manager.enabled(), button(if running { "Stop" } else { "Start" })).clicked() {
                                if running {
                                    self.manager.stop_queue(id);
                                } else {
                                    self.manager.active_queues.insert(id);
                                }
                            }
                            if ui.add(button("Schedule")).clicked() {
                                self.queue = id;
                                self.open_schedule(id);
                            }
                            if ui.add(button("View tasks")).clicked() {
                                self.queue = id;
                                self.filter = Filter::Waiting;
                                self.page = Page::Downloads;
                            }
                        });
                    });
                });
            ui.add_space(10.0);
        }
    }

    // ------------------------------------------------------------ settings

    fn settings_page(&mut self, ui: &mut egui::Ui) {
        page_title(ui, "Settings");
        ui.add_space(10.0);
        ui.painter().hline(ui.max_rect().x_range(), ui.cursor().top(), Stroke::new(1.0_f32, LINE()));
        ui.add_space(14.0);
        let mut form = self.settings.take().unwrap_or_else(|| {
            let value = self.manager.library.settings.clone();
            SettingsForm { folder: value.folder.display().to_string(), proxy: value.proxy.clone(), value, folder_error: None, proxy_error: None, saved: None }
        });

        let area = ui.available_rect_before_wrap();
        let menu = Rect::from_min_size(area.min, vec2(if area.width() > 640.0 { 190.0 } else { 160.0 }, area.height()));
        ui.painter().vline(menu.right() + 14.0, area.y_range(), Stroke::new(1.0_f32, LINE()));
        ui.scope_builder(UiBuilder::new().max_rect(menu), |ui| {
            egui::ScrollArea::vertical().id_salt("settings-menu").auto_shrink([false, false]).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for (section, name, glyph, tint, _) in SECTIONS {
                    if section_button(ui, name, glyph, tint, self.section == section) {
                        self.section = section;
                    }
                }
            });
        });

        let body = Rect::from_min_max(Pos2::new(menu.right() + 30.0, area.top()), area.max);
        ui.scope_builder(UiBuilder::new().max_rect(body), |ui| {
            let section = self.section;
            egui::ScrollArea::vertical().id_salt(("settings-section", section as u8)).auto_shrink([false, false]).show(ui, |ui| {
                // Long lines are hard to follow on a wide screen; the right side is the scroll bar's.
                ui.set_max_width((ui.available_width() - 12.0).min(680.0));
                let (_, name, _, _, detail) = SECTIONS[section as usize];
                ui.horizontal(|ui| {
                    ui.label(heading(name, 17.0).color(TEXT()));
                    if form.saved.is_some_and(|at| at.elapsed() < Duration::from_secs(2)) {
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| ui.label(RichText::new("Saved").size(12.0).color(GOOD())));
                    }
                });
                note(ui, detail);
                ui.add_space(12.0);
                if !self.manager.enabled() {
                    ui.label(RichText::new("The download library is unavailable, so changes can't be saved.").size(12.0).color(BAD()));
                    ui.add_space(8.0);
                }
                ui.add_enabled_ui(self.manager.enabled(), |ui| self.settings_section(ui, &mut form));
                ui.add_space(12.0);
            });
        });

        self.settings = Some(form);
        // Not while typing or dragging: half an address is no address.
        if !ui.ctx().wants_keyboard_input() && !ui.input(|input| input.pointer.any_down()) {
            self.save_settings_form();
        }
    }

    /// Keeps what the Settings page holds, as far as it is valid.
    fn save_settings_form(&mut self) {
        let Some(form) = &mut self.settings else { return };
        let folder = PathBuf::from(form.folder.trim());
        form.folder_error = (!folder.is_absolute()).then(|| format!("Enter a full folder path. Until then, downloads go to {}.", form.value.folder.display()));
        if form.folder_error.is_none() {
            form.value.folder = folder;
        }
        let proxy = form.proxy.trim();
        form.proxy_error = (!proxy.is_empty() && ureq::Proxy::new(proxy).is_err()).then(|| "Enter a proxy address such as http://127.0.0.1:8080.".into());
        if form.proxy_error.is_none() {
            form.value.proxy = proxy.to_owned();
        }
        if form.value.user_agent.trim().is_empty() {
            form.value.user_agent = DEFAULT_USER_AGENT.into();
        }
        // These change behind the page's back.
        let now = &self.manager.library.settings;
        let value = &mut form.value;
        value.tray_explained = now.tray_explained;
        value.remote_enabled = now.remote_enabled;
        value.paired_phones.clone_from(&now.paired_phones);
        value.last_update_check = now.last_update_check;
        value.last_tools_check = now.last_tools_check;
        value.update_tried.clone_from(&now.update_tried);
        if self.manager.enabled() && *value != *now {
            form.saved = Some(Instant::now());
            self.manager.apply(form.value.clone());
        }
    }

    fn settings_section(&mut self, ui: &mut egui::Ui, form: &mut SettingsForm) {
        let value = &mut form.value;
        match self.section {
            Section::General => {
                card(ui, "Default save folder", |ui| {
                    ui.horizontal(|ui| {
                        let open = ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let open = ui.add(button("Open")).clicked();
                            ui.add(egui::TextEdit::singleline(&mut form.folder).desired_width(ui.available_width()).margin(Margin::same(8)));
                            open
                        });
                        if open.inner {
                            self.open_path(&value.folder);
                        }
                    });
                    error_message(ui, &form.folder_error);
                });
                card(ui, "Window and links", |ui| {
                    switch(ui, "Fill New Task with a link copied to the clipboard", &mut value.clipboard);
                    if cfg!(windows) {
                        switch(ui, "Keep running by the clock when I close the window", &mut value.close_to_tray);
                    }
                });
                card(ui, "Notifications", |ui| {
                    switch(ui, "Show a desktop notification when a download finishes or fails", &mut value.notify);
                    ui.add_enabled_ui(value.notify, |ui| switch(ui, "Play a sound with it", &mut value.notify_sound));
                });
            }
            Section::Appearance => {
                card(ui, "Theme", |ui| {
                    let modes = ["light", "dark", "system"];
                    let current = modes.iter().position(|mode| *mode == value.theme).unwrap_or(1);
                    value.theme = modes[segmented(ui, &["Light", "Dark", "System"], current)].into();
                });
                card(ui, "Sidebar colour", |ui| {
                ui.horizontal_wrapped(|ui| {
                    for (name, hue, saturation) in SIDEBAR_COLORS {
                        let (rect, response) = ui.allocate_exact_size(vec2(34.0, 34.0), Sense::click());
                        let swatch = if saturation < 0.1 { Color32::from_rgb(162, 164, 168) } else { hsl(hue, 0.76, 0.56) };
                        ui.painter().circle_filled(rect.center(), 12.0, swatch);
                        if value.sidebar == name {
                            ui.painter().circle_stroke(rect.center(), 16.0, Stroke::new(2.5_f32, swatch));
                        }
                        let label = format!("{}{}", &name[..1].to_uppercase(), &name[1..]);
                        if response.on_hover_text(label).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            value.sidebar = name.into();
                        }
                    }
                });
                });
            }
            Section::Downloads => {
                card(ui, "At once", |ui| {
                    setting_row(ui, "Tasks downloading at once", |ui| {
                        ui.add(egui::DragValue::new(&mut value.simultaneous).range(1..=12));
                    });
                    setting_row(ui, "Connections per task", |ui| {
                        ui.add(egui::DragValue::new(&mut value.connections).range(1..=32));
                    });
                });
                card(ui, "Speed limit", |ui| {
                    setting_row(ui, "Limit in KiB/s (0 = no limit)", |ui| {
                        ui.add(egui::DragValue::new(&mut value.limit_kib).range(0..=10_000_000));
                    });
                    switch(ui, "Limit the speed on a schedule", &mut value.limit_schedule.enabled);
                    if value.limit_schedule.enabled {
                        let schedule = &mut value.limit_schedule;
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            ui.spacing_mut().button_padding.x = 2.0;
                            let width = ((ui.available_width() - 24.0) / 7.0).floor().min(44.0);
                            for (index, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].into_iter().enumerate() {
                                let mask = 1_u8 << index;
                                let on = schedule.days & mask != 0;
                                let pill = egui::Button::new(RichText::new(day).size(11.5).color(if on { Color32::WHITE } else { MUTED() }))
                                    .fill(if on { PRIMARY() } else { FIELD() })
                                    .stroke(Stroke::new(1.0_f32, BORDER()))
                                    .corner_radius(6)
                                    .min_size(vec2(width, 26.0));
                                if ui.add_sized(vec2(width, 26.0), pill).clicked() {
                                    schedule.days ^= mask;
                                }
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("From").color(MUTED()));
                            ui.add(egui::TextEdit::singleline(&mut schedule.start).desired_width(50.0).margin(Margin::symmetric(6, 4)));
                            ui.label(RichText::new("to").color(MUTED()));
                            ui.add(egui::TextEdit::singleline(&mut schedule.end).desired_width(50.0).margin(Margin::symmetric(6, 4)));
                        });
                        setting_row(ui, "Limit during these hours", |ui| {
                            ui.add(egui::DragValue::new(&mut schedule.limit_kib).range(1..=10_000_000).suffix(" KiB/s"));
                        });
                        ui.label(RichText::new("HH:MM, local time. A window like 22:00 to 06:00 runs overnight.").size(11.5).color(DIM()));
                        if schedule.days == 0 || minute(&schedule.start).is_none() || minute(&schedule.end).is_none() {
                            ui.label(RichText::new("This limit is off until you pick a day and two times like 22:00.").size(12.0).color(BAD()));
                        }
                    }
                });
                card(ui, "When a download fails", |ui| {
                    setting_row(ui, "Attempts per download", |ui| {
                        ui.add(egui::DragValue::new(&mut value.max_tries).range(1..=20));
                    });
                    setting_row(ui, "Wait between attempts (seconds)", |ui| {
                        ui.add(egui::DragValue::new(&mut value.retry_wait_secs).range(0..=3600));
                    });
                });
                card(ui, "Safety", |ui| {
                    switch(ui, if cfg!(windows) { "Scan finished downloads with Windows Defender" } else { "Scan finished downloads with ClamAV (if installed)" }, &mut value.scan_downloads);
                });
                card(ui, "Name sent to websites (User-Agent)", |ui| {
                    user_agent_picker(ui, "settings-ua", &mut value.user_agent, false);
                    ui.add_space(4.0);
                    ui.add(egui::TextEdit::singleline(&mut value.user_agent).desired_width(f32::INFINITY).margin(Margin::same(8)));
                    note(ui, "Some sites refuse browser names; ByteBoost's own works on most.");
                });
            }
            Section::Network => {
                card(ui, "HTTP proxy", |ui| {
                    ui.add(egui::TextEdit::singleline(&mut form.proxy).desired_width(f32::INFINITY).margin(Margin::same(8)).hint_text(RichText::new("For example http://127.0.0.1:8080").color(DIM())));
                    note(ui, "Leave empty for a direct connection.");
                    error_message(ui, &form.proxy_error);
                });
                card(ui, "Give up when a server doesn't answer", |ui| {
                    setting_row(ui, "Connection timeout (seconds)", |ui| {
                        ui.add(egui::DragValue::new(&mut value.connect_timeout_secs).range(2..=300));
                    });
                    setting_row(ui, "Read timeout (seconds)", |ui| {
                        ui.add(egui::DragValue::new(&mut value.read_timeout_secs).range(2..=600));
                    });
                });
                note(ui, "Changes apply to downloads you start from now on.");
            }
            Section::Browser => {
                card(ui, "Browser extension", |ui| {
                    let (dot, status) = match (&self.bridge, self.bridge_tried) {
                        (Some(_), _) => (GOOD(), format!("Listening for the extension on 127.0.0.1:{}", crate::bridge::PORT)),
                        (None, true) => (BAD(), format!("Port {} is busy, so the extension cannot reach ByteBoost. Is another copy open?", crate::bridge::PORT)),
                        (None, false) => (DIM(), "Browser link is off in this preview.".to_owned()),
                    };
                    status_line(ui, dot, &status);
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.add(button("Add to browser")).clicked() {
                            self.add_to_browser();
                        }
                        if let Some(folder) = extension_folder() {
                            if ui.add(button("Open extension folder")).clicked() {
                                self.open_path(&folder);
                            }
                        }
                    });
                    note(ui, "For Firefox, see INSTALL.txt in the extension folder.");
                });
                card(ui, "Downloads from the browser", |ui| {
                    switch(ui, "Show New Task first, instead of starting straight away", &mut value.browser_dialog);
                });
            }
            Section::Video => {
                card(ui, "Video sites and streams", |ui| {
                    let (color, text) = video_tools_status(&self.video_tools());
                    status_line(ui, color, &text);
                    note(ui, "YouTube, Instagram, Pinterest, TikTok and many more.");
                });
                card(ui, "Torrents and magnet links", |ui| {
                    let (color, text) = if crate::torrent::find_aria2().is_some() {
                        (GOOD(), "Ready: ByteBoost uses aria2 and stops seeding when a torrent completes.")
                    } else {
                        (WARN(), if cfg!(windows) { "Needs aria2. Install it once in a terminal with: winget install aria2.aria2" } else if cfg!(target_os = "macos") { "Needs aria2. Install it with Homebrew: brew install aria2" } else { "Needs aria2. Install it with your package manager, e.g. sudo apt install aria2" })
                    };
                    status_line(ui, color, text);
                });
            }
            Section::Scheduler => {
                card(ui, "Queues", |ui| {
                    let queues: Vec<_> = self.manager.library.queues.iter().map(|queue| (queue.id, queue.name.clone(), schedule_text(&queue.schedule))).collect();
                    for (id, name, times) in queues {
                        ui.horizontal(|ui| {
                            ui.set_min_height(40.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.add(button("Change")).clicked() {
                                    self.open_schedule(id);
                                }
                                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(egui::Label::new(RichText::new(name).size(12.5)).truncate());
                                    ui.add(egui::Label::new(RichText::new(times).size(11.5).color(MUTED())).truncate());
                                });
                            });
                        });
                    }
                });
                if ui.add(button("Go to Queues")).clicked() {
                    self.page = Page::Queues;
                }
            }
            Section::Updates => card(ui, "ByteBoost and yt-dlp", |ui| self.updates_section(ui, value)),
            Section::About => {
                card(ui, crate::model::APP_NAME, |ui| {
                    ui.label(RichText::new(format!("Version {}. Free and open source, under the MIT License.", crate::model::VERSION)).size(12.5));
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to(RichText::new("Source code").color(CYAN()), "https://github.com/biztype/byteboost");
                        ui.hyperlink_to(RichText::new("What's new").color(CYAN()), "https://github.com/biztype/byteboost/releases");
                        ui.hyperlink_to(RichText::new("Report a problem").color(CYAN()), "https://github.com/biztype/byteboost/issues");
                    });
                });
                card(ui, "Your settings and download list", |ui| {
                    let folder = crate::model::storage_folder();
                    ui.add(egui::Label::new(RichText::new(folder.display().to_string()).size(12.0).color(MUTED())).wrap());
                    if ui.add(button("Open folder")).clicked() {
                        self.open_path(&folder);
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    ui.label(RichText::new("Interface design inspired by").size(12.0).color(MUTED()));
                    ui.hyperlink_to(RichText::new("Motrix").size(12.0).color(CYAN()), "https://github.com/agalwood/Motrix");
                    ui.label(RichText::new("(MIT License).").size(12.0).color(MUTED()));
                });
            }
        }
    }

    // ------------------------------------------------------------- actions

    fn file_action(&mut self, job: &Download) {
        if let Some(path) = &job.saved_file {
            self.open_path(path);
        } else if job.state == State::Downloading {
            self.manager.pause(job.id, false);
        } else if matches!(job.state, State::Queued | State::Paused | State::Failed) {
            self.manager.resume(job.id);
        }
    }

    fn file_menu(&mut self, ui: &mut egui::Ui, job: &Download) {
        if self.selected.len() > 1 && self.selected.contains(&job.id) {
            let jobs = self.picked();
            ui.label(RichText::new(format!("{} selected", jobs.len())).size(12.0).color(MUTED()));
            self.bulk_actions(ui, &jobs, |text| egui::Button::new(text));
            ui.separator();
            self.bulk_options(ui, &jobs);
            return;
        }
        if let Some(path) = &job.saved_file {
            if ui.button("Open file").clicked() {
                self.open_path(path);
                ui.close_menu();
            }
            if ui.button("Open folder").clicked() {
                self.open_path(&job.folder);
                ui.close_menu();
            }
            if ui.button("Copy file path").clicked() {
                ui.ctx().copy_text(path.display().to_string());
                ui.close_menu();
            }
        } else if job.state == State::Downloading {
            if ui.button("Pause").clicked() {
                self.file_action(job);
                ui.close_menu();
            }
        } else if matches!(job.state, State::Queued | State::Paused | State::Failed) {
            let label = match job.state {
                State::Queued => "Start",
                State::Failed => "Retry",
                _ => "Resume",
            };
            if ui.button(label).clicked() {
                self.file_action(job);
                ui.close_menu();
            }
            if self.manager.retrying(job.id) && ui.button("Cancel automatic retry").clicked() {
                self.manager.pause(job.id, false);
                ui.close_menu();
            }
            if job.state == State::Queued {
                if ui.button("Move up in queue").clicked() {
                    self.manager.move_in_queue(job.id, true);
                    ui.close_menu();
                }
                if ui.button("Move down in queue").clicked() {
                    self.manager.move_in_queue(job.id, false);
                    ui.close_menu();
                }
            } else if ui.button("Return to queue").clicked() {
                self.manager.requeue(job.id);
                ui.close_menu();
            }
            if self.manager.library.queues.len() > 1 {
                let destinations: Vec<_> = self
                    .manager
                    .library
                    .queues
                    .iter()
                    .filter(|queue| queue.id != job.queue)
                    .map(|queue| (queue.id, queue.name.clone()))
                    .collect();
                ui.menu_button("Move to queue", |ui| {
                    for (id, name) in destinations {
                        if ui.button(name).clicked() {
                            self.manager.move_to_queue(job.id, id);
                            ui.close_menu();
                        }
                    }
                });
            }
        }
        if job.state == State::Complete && job.saved_file.as_ref().is_some_and(|path| path.is_file()) && ui.button("Verify checksum…").clicked() {
            self.dialog = Some(Dialog::Checksum(ChecksumDialog { id: job.id, input: String::new(), running: None, result: None, error: None }));
            ui.close_menu();
        }
        if matches!(job.state, State::Complete | State::Failed | State::Paused)
            && ui.button("Redownload").on_hover_text("Discard progress and download again from the start").clicked()
        {
            self.manager.redownload(job.id);
            ui.close_menu();
        }
        if !matches!(job.state, State::Complete) {
            ui.menu_button("Priority", |ui| {
                for (value, label) in PRIORITIES {
                    if ui.radio(job.options.priority == value, label).clicked() {
                        self.manager.set_priority(job.id, value);
                        ui.close_menu();
                    }
                }
            });
            ui.menu_button("Speed limit", |ui| {
                for (kib, label) in TASK_LIMITS {
                    if ui.radio(job.options.limit_kib == kib, label).clicked() {
                        self.manager.set_task_limit(job.id, kib);
                        ui.close_menu();
                    }
                }
            });
        }
        ui.separator();
        if ui.button("Copy link").clicked() {
            ui.ctx().copy_text(job.url.clone());
            ui.close_menu();
        }
        if !job.state.active() && ui.button("Remove…").clicked() {
            self.dialog = Some(Dialog::Remove(vec![job.id], false));
            ui.close_menu();
        }
    }

    fn open_path(&mut self, path: &Path) {
        if let Err(error) = open_path(path) {
            self.manager.notice = Some(format!("Could not open the item. {error}"));
        }
    }

    // ------------------------------------------------------------- dialogs

    fn show_dialog(&mut self, context: &egui::Context) {
        let Some(mut dialog) = self.dialog.take() else {
            return;
        };
        let title = match &dialog {
            Dialog::Add(_) => "New Task",
            Dialog::Schedule(_) => "Queue Schedule",
            Dialog::Remove(ids, _) if ids.len() > 1 => "Remove Tasks",
            Dialog::Remove(..) => "Remove Task",
            Dialog::Queue(_, _) => "New Queue",
            Dialog::Checksum(_) => "Verify checksum",
            Dialog::Grabber(_) => "Grab files from a website",
            Dialog::Phone => "Connect your phone",
            Dialog::Browser(_) => "Add ByteBoost to your browser",
        };
        let response = egui::Modal::new(egui::Id::new("dialog"))
            .frame(
                Frame::new()
                    .fill(DIALOG())
                    .stroke(Stroke::new(1.0_f32, surface(52, 52, 52)))
                    .corner_radius(8)
                    .inner_margin(Margin::same(0)),
            )
            .backdrop_color(Color32::from_black_alpha(90))
            .show(context, |ui| {
                dialog_frame(ui, title, |ui| match &mut dialog {
                        Dialog::Add(form) => self.add_form(ui, form),
                        Dialog::Schedule(form) => self.schedule_form(ui, form),
                        Dialog::Queue(name, error) => self.queue_form(ui, name, error),
                        Dialog::Remove(ids, delete) => self.remove_form(ui, ids, delete),
                        Dialog::Checksum(form) => self.checksum_form(ui, form),
                        Dialog::Grabber(form) => self.grabber_form(ui, form),
                        Dialog::Phone => self.phone_form(ui),
                        Dialog::Browser(form) => self.browser_form(ui, form),
                    })
            });
        if response.inner && !response.should_close() {
            self.dialog = Some(dialog);
        }
    }

    fn add_form(&mut self, ui: &mut egui::Ui, form: &mut AddDialog) -> bool {
        segmented(ui, &["Links"], 0);
        ui.add_space(8.0);
        // One row per link, however long, in a box that scrolls: the buttons below must stay on
        // the screen (links to photos can be several hundred letters long).
        let typing = egui::Id::new("add-links");
        let outline = if ui.memory(|memory| memory.has_focus(typing)) { CYAN() } else { surface(48, 48, 48) };
        Frame::new().fill(FIELD()).stroke(Stroke::new(1.0_f32, outline)).corner_radius(6).inner_margin(Margin::same(9)).show(ui, |ui| {
            egui::ScrollArea::both().id_salt("add-links-scroll").max_height(76.0).min_scrolled_height(76.0).auto_shrink([false, false]).show(ui, |ui| {
                let mut one_row_each = |ui: &egui::Ui, text: &str, _: f32| {
                    let font = egui::TextStyle::Monospace.resolve(ui.style());
                    ui.fonts(|fonts| fonts.layout_no_wrap(text.to_owned(), font, TEXT()))
                };
                let links = ui.add(
                    egui::TextEdit::multiline(&mut form.links)
                        .id(typing)
                        .font(egui::TextStyle::Monospace)
                        .frame(false)
                        .margin(Margin::ZERO)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY)
                        .layouter(&mut one_row_each)
                        .hint_text("Links, one per line: web links, magnet links or .torrent links…"),
                );
                if form.focus {
                    links.request_focus();
                    form.focus = false;
                }
            });
        });
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let width = ui.available_width() - 34.0;
            Frame::new()
                .fill(FIELD())
                .stroke(Stroke::new(1.0_f32, surface(48, 48, 48)))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(9, 3))
                .show(ui, |ui| {
                    ui.set_width(width - 18.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("Save to").size(12.0).color(MUTED()));
                        ui.add(egui::TextEdit::singleline(&mut form.folder).frame(false).desired_width(width - 100.0));
                        let (open, response) = ui.allocate_exact_size(vec2(20.0, 22.0), Sense::click());
                        icon(ui.painter(), open.center(), "folder", if response.hovered() { TEXT() } else { MUTED() }, 6.0);
                        if response.on_hover_text("Open folder").clicked() {
                            let path = PathBuf::from(form.folder.trim());
                            self.open_path(&path);
                        }
                    });
                });
            let (reset, response) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::click());
            ui.painter().rect_filled(reset, 6, FIELD());
            ui.painter().rect_stroke(reset, 6, Stroke::new(1.0_f32, surface(48, 48, 48)), StrokeKind::Inside);
            icon(ui.painter(), reset.center(), "history", if response.hovered() { TEXT() } else { MUTED() }, 6.0);
            if response.on_hover_text("Use default folder").clicked() {
                form.folder = self.manager.library.settings.folder.display().to_string();
            }
        });
        ui.add_space(6.0);
        let (row, response) = ui.allocate_exact_size(vec2(90.0, 22.0), Sense::click());
        icon(ui.painter(), Pos2::new(row.left() + 7.0, row.center().y), if form.advanced { "chevron" } else { "chevron-right" }, MUTED(), 3.0);
        ui.painter().text(Pos2::new(row.left() + 18.0, row.center().y), Align2::LEFT_CENTER, "Advanced", FontId::proportional(12.0), MUTED());
        if response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            form.advanced = !form.advanced;
        }
        let mut expanded = 0usize;
        let mut pattern_error = None;
        let mut patterned = false;
        for line in form.links.lines().map(str::trim).filter(|line| !line.is_empty()) {
            match crate::model::expand_pattern(line) {
                Ok(links) => {
                    patterned |= links.len() > 1;
                    expanded += links.len();
                }
                Err(error) => pattern_error = Some(error),
            }
        }
        if patterned || pattern_error.is_some() {
            let (color, text) = match &pattern_error {
                Some(error) => (BAD(), error.clone()),
                None => (CYAN(), format!("Batch: expands to {expanded} links")),
            };
            ui.label(RichText::new(text).size(11.5).color(color));
        } else if form.links.trim().is_empty() {
            ui.label(RichText::new("Tip: a pattern like photo[001-200].jpg adds every file in the range.").size(11.5).color(DIM()));
        }
        let link_count = expanded.max(form.links.lines().filter(|line| !line.trim().is_empty()).count());
        if form.links.lines().any(|line| crate::video::is_video_page(line.trim())) {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Video quality").size(12.0).color(MUTED()));
                let current = crate::video::QUALITIES
                    .iter()
                    .find(|(value, _)| *value == form.quality)
                    .map_or("Best available", |(_, label)| *label);
                egui::ComboBox::from_id_salt("add-quality").selected_text(current).show_ui(ui, |ui| {
                    for (value, label) in crate::video::QUALITIES {
                        ui.selectable_value(&mut form.quality, value.to_owned(), label);
                    }
                });
            });
            let (color, text) = video_tools_status(&self.video_tools());
            ui.label(RichText::new(text).size(11.5).color(color));
        }
        if form.advanced {
            ui.add_space(4.0);
            let field_w = 330.0;
            let default_connections = self.manager.library.settings.connections;
            // The Advanced section scrolls so the dialog stays a sensible height.
            egui::ScrollArea::vertical().id_salt("add-advanced-scroll").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
            egui::Grid::new("add-advanced").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                ui.label(RichText::new("File name").size(12.0).color(MUTED()));
                ui.add_enabled(
                    link_count <= 1,
                    egui::TextEdit::singleline(&mut form.rename)
                        .desired_width(field_w)
                        .hint_text(if link_count <= 1 { "Keep the name from the link" } else { "Only for a single link" }),
                );
                ui.end_row();
                ui.label(RichText::new("Mirrors").size(12.0).color(MUTED()));
                ui.add(
                    egui::TextEdit::multiline(&mut form.mirrors)
                        .desired_rows(2)
                        .desired_width(field_w)
                        .hint_text("Other links to the same file, one per line"),
                )
                .on_hover_text("Parts of the file are fetched from each mirror at once. Mirrors must serve exactly the same file.");
                ui.end_row();
                ui.label(RichText::new("Speed limit").size(12.0).color(MUTED()));
                ui.add(
                    egui::DragValue::new(&mut form.limit_kib)
                        .range(0..=10_000_000)
                        .custom_formatter(|n, _| if n < 1.0 { "No limit".into() } else { format!("{n:.0} KiB/s") }),
                );
                ui.end_row();
                ui.label(RichText::new("Priority").size(12.0).color(MUTED()));
                ui.horizontal(|ui| {
                    for (value, label) in [(1, "High"), (0, "Normal"), (-1, "Low")] {
                        ui.selectable_value(&mut form.priority, value, label);
                    }
                });
                ui.end_row();
                ui.label(RichText::new("Connections").size(12.0).color(MUTED()));
                ui.add(
                    egui::DragValue::new(&mut form.connections)
                        .range(0..=32)
                        .custom_formatter(move |n, _| if n < 1.0 { format!("Default ({default_connections})") } else { format!("{n:.0}") }),
                );
                ui.end_row();
                ui.label(RichText::new("User-Agent").size(12.0).color(MUTED()));
                ui.horizontal(|ui| {
                    user_agent_picker(ui, "add-ua", &mut form.user_agent, true);
                    ui.add(egui::TextEdit::singleline(&mut form.user_agent).desired_width(field_w - 120.0).hint_text("Use the default"));
                });
                ui.end_row();
                ui.label(RichText::new("Referer").size(12.0).color(MUTED()));
                ui.add(egui::TextEdit::singleline(&mut form.referer).desired_width(field_w).hint_text("https://example.com/page"));
                ui.end_row();
                ui.label(RichText::new("Cookie").size(12.0).color(MUTED()));
                ui.add(egui::TextEdit::singleline(&mut form.cookie).desired_width(field_w).hint_text("name=value; other=value"));
                ui.end_row();
                ui.label(RichText::new("Headers").size(12.0).color(MUTED()));
                ui.add(egui::TextEdit::multiline(&mut form.headers).desired_rows(2).desired_width(field_w).hint_text("Name: value, one per line"));
                ui.end_row();
                ui.label(RichText::new("Queue").size(12.0).color(MUTED()));
                form.queue = self.queue_selector(ui, "add-to-queue", form.queue);
                ui.end_row();
            });
            });
            ui.checkbox(&mut form.queue_only, "Add to queue without starting");
        }
        error_message(ui, &form.error);
        let mut submit = false;
        if !form.duplicates.is_empty() {
            ui.add_space(8.0);
            let first = self.manager.library.downloads.iter().find(|job| job.id == form.duplicates[0]).cloned();
            Frame::new().fill(tone_bg(WARN())).stroke(Stroke::new(1.0_f32, BORDER())).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let count = form.duplicates.len();
                let title = if count == 1 { "You already downloaded this".to_owned() } else { format!("{count} of these were downloaded before") };
                ui.label(RichText::new(title).strong().size(12.5).color(WARN()));
                if let Some(job) = &first {
                    let when = capitalised(&when(job.finished.unwrap_or(job.created)));
                    ui.label(RichText::new(format!("{} · {} · {when}", job.name, job.state.label())).size(11.5).color(MUTED()));
                }
                ui.horizontal(|ui| {
                    if let Some(path) = first.as_ref().and_then(|job| job.saved_file.clone()).filter(|path| path.exists()) {
                        if ui.add(button("Open file")).clicked() {
                            self.open_path(&path);
                        }
                        if ui.add(button("Show in folder")).clicked() {
                            let folder = path.parent().map(Path::to_path_buf).unwrap_or_default();
                            self.open_path(&folder);
                        }
                    }
                    if ui.add(button("Download again")).on_hover_text("Keeps the earlier file; the new one gets a numbered name").clicked() {
                        form.allow_duplicates = true;
                        submit = true;
                    }
                });
            });
        }
        let has_links = link_count > 0;
        let keep = footer(ui, |ui| {
            submit |= ui.add(primary(if form.queue_only { "Add to queue" } else { "Download" }, has_links)).clicked();
            !ui.add(button("Cancel")).clicked()
        });
        if submit && has_links && !form.allow_duplicates {
            let mut found = Vec::new();
            for line in form.links.lines().map(str::trim).filter(|line| !line.is_empty()) {
                for link in crate::model::expand_pattern(line).unwrap_or_default() {
                    found.extend(self.manager.existing(&link).into_iter().take(1));
                }
            }
            if !found.is_empty() {
                form.duplicates = found;
                return true;
            }
        }
        if submit && has_links {
            let headers = match TaskOptions::parse_headers(&form.headers) {
                Ok(headers) => headers,
                Err(message) => {
                    form.error = Some(message);
                    form.advanced = true;
                    return true;
                }
            };
            let options = TaskOptions {
                connections: (form.connections > 0).then_some(form.connections),
                user_agent: form.user_agent.trim().to_owned(),
                referer: form.referer.trim().to_owned(),
                cookie: form.cookie.trim().to_owned(),
                headers,
                quality: form.quality.clone(),
                mirrors: form.mirrors.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect(),
                limit_kib: form.limit_kib,
                priority: form.priority,
            };
            let start = !form.queue_only;
            match self.manager.add(&form.links, Path::new(form.folder.trim()), start, form.queue, options, &form.rename) {
                Ok(_) => {
                    self.page = Page::Downloads;
                    self.filter = if start { Filter::All } else { Filter::Waiting };
                    self.queue = form.queue;
                    self.search.clear();
                    return false;
                }
                Err(error) => form.error = Some(error),
            }
        }
        keep
    }

    fn checksum_form(&mut self, ui: &mut egui::Ui, form: &mut ChecksumDialog) -> bool {
        use crate::checksum::{clean, hash_file, Algorithm};
        let Some(job) = self.manager.library.downloads.iter().find(|job| job.id == form.id).cloned() else {
            return false;
        };
        let Some(path) = job.saved_file.clone() else { return false };
        ui.label(RichText::new(&job.name).strong().size(13.0).color(TEXT()));
        ui.label(RichText::new(path.display().to_string()).font(mono(11.0)).color(MUTED()));
        ui.add_space(10.0);
        ui.label(RichText::new("Checksum from the website (MD5, SHA-1, SHA-256 or SHA-512)").size(12.0).color(MUTED()));
        let edit = ui.add(
            egui::TextEdit::singleline(&mut form.input)
                .font(mono(12.0))
                .hint_text("Paste it here, or leave empty to just show the SHA-256")
                .desired_width(f32::INFINITY)
                .margin(Margin::same(8)),
        );
        if edit.changed() {
            form.result = None;
            form.error = None;
        }
        let detected = Algorithm::for_hash(&form.input);
        let hint = match (form.input.trim().is_empty(), detected) {
            (true, _) => "".to_owned(),
            (false, Some(algorithm)) => format!("Looks like {}", algorithm.label()),
            (false, None) => "That doesn't look like a checksum (it should be 32, 40, 64 or 128 hex characters).".into(),
        };
        if !hint.is_empty() {
            ui.label(RichText::new(hint).size(11.5).color(if detected.is_some() { CYAN() } else { WARN() }));
        }

        // A check in progress.
        if let Some((progress, done, algorithm)) = &form.running {
            use std::sync::atomic::Ordering::Relaxed;
            let total = progress.total.load(Relaxed).max(1);
            let fraction = progress.done.load(Relaxed) as f32 / total as f32;
            ui.add_space(8.0);
            ui.add(egui::ProgressBar::new(fraction).text(format!("Calculating {}…", algorithm.label())).fill(PRIMARY()));
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            match done.try_recv() {
                Ok(Ok(Some(value))) => {
                    let expected = (!form.input.trim().is_empty()).then(|| clean(&form.input));
                    form.result = Some((*algorithm, value, expected));
                    form.running = None;
                }
                Ok(Ok(None)) => form.running = None,
                Ok(Err(error)) => {
                    form.error = Some(error);
                    form.running = None;
                }
                Err(_) => {}
            }
        }
        if let Some((algorithm, value, expected)) = &form.result {
            ui.add_space(8.0);
            let (tone, title) = match expected {
                Some(expected) if expected == value => (GOOD(), "Checksum matches: the file is intact."),
                Some(_) => (BAD(), "Checksum doesn't match: the file may be corrupted or changed."),
                None => (CYAN(), "Calculated checksum"),
            };
            Frame::new().fill(tone_bg(tone)).stroke(Stroke::new(1.0_f32, BORDER())).corner_radius(8).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(title).strong().size(12.5).color(tone));
                ui.label(RichText::new(format!("{}: {value}", algorithm.label())).font(mono(11.0)).color(TEXT()));
                if let Some(expected) = expected.as_ref().filter(|expected| *expected != value) {
                    ui.label(RichText::new(format!("Expected: {expected}")).font(mono(11.0)).color(MUTED()));
                }
                if ui.add(button("Copy")).clicked() {
                    ui.ctx().copy_text(value.clone());
                }
            });
        }
        error_message(ui, &form.error);
        let running = form.running.is_some();
        let ready = !running && (form.input.trim().is_empty() || detected.is_some());
        let mut start = false;
        let mut cancel = false;
        let keep = footer(ui, |ui| {
            start = ui.add(primary("Verify", ready)).clicked();
            let close = ui.add(button(if running { "Stop" } else { "Close" })).clicked();
            cancel = close && running;
            !close || running
        });
        if cancel {
            if let Some((progress, ..)) = form.running.take() {
                progress.cancelled.store(true, std::sync::atomic::Ordering::Relaxed);
            }
        }
        if start && ready {
            let algorithm = detected.unwrap_or(Algorithm::Sha256);
            let progress = Arc::new(crate::checksum::Progress::default());
            let (sender, receiver) = std::sync::mpsc::channel();
            let worker = progress.clone();
            std::thread::spawn(move || {
                let outcome = hash_file(&path, algorithm, &worker).map_err(|error| format!("Couldn't read the file. {error}"));
                let _ = sender.send(outcome);
            });
            form.result = None;
            form.error = None;
            form.running = Some((progress, receiver, algorithm));
        }
        keep
    }

    fn grabber_form(&mut self, ui: &mut egui::Ui, form: &mut GrabberDialog) -> bool {
        use crate::grabber::{crawl, Kind, Scan};
        use std::sync::atomic::Ordering::Relaxed;
        ui.label(RichText::new("Web page").size(12.0).color(MUTED()));
        let scanning = form.scan.is_some();
        ui.horizontal(|ui| {
            ui.add_enabled(
                !scanning,
                egui::TextEdit::singleline(&mut form.url)
                    .hint_text("https://example.com/downloads")
                    .desired_width(ui.available_width() - 150.0)
                    .margin(Margin::same(8)),
            );
            let depth_label = ["This page", "+1 page deep", "+2 pages deep"][form.depth.min(2) as usize];
            ui.add_enabled_ui(!scanning, |ui| {
                egui::ComboBox::from_id_salt("grab-depth").selected_text(depth_label).width(130.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut form.depth, 0, "This page only");
                    ui.selectable_value(&mut form.depth, 1, "+ pages it links to");
                    ui.selectable_value(&mut form.depth, 2, "+ two levels deep");
                });
            });
        });
        ui.label(RichText::new("Following links stays on the same site and reads at most 60 pages.").size(11.5).color(DIM()));

        if let Some((scan, done)) = &form.scan {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().color(CYAN()));
                ui.label(RichText::new(format!("Read {} page(s), found {} file(s)…", scan.pages.load(Relaxed), scan.files.load(Relaxed))).size(12.0).color(MUTED()));
            });
            ui.ctx().request_repaint_after(Duration::from_millis(150));
            match done.try_recv() {
                Ok(Ok(found)) => {
                    // Files (not pages or page assets) start ticked.
                    form.results = found.into_iter().map(|f| { let on = f.kind != Kind::Other; (f, on) }).collect();
                    form.scan = None;
                    form.scanned = true;
                }
                Ok(Err(error)) => {
                    form.error = Some(error);
                    form.scan = None;
                }
                Err(_) => {}
            }
        }

        if form.scanned {
            ui.add_space(8.0);
            if form.results.is_empty() {
                ui.label(RichText::new("No files found on that page. Try going a page deeper.").size(12.0).color(MUTED()));
            } else {
                // One chip per kind: shows how many, and turns that whole kind on or off.
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    for kind in Kind::FILES {
                        let total = form.results.iter().filter(|(f, _)| f.kind == kind).count();
                        if total == 0 {
                            continue;
                        }
                        let picked = form.results.iter().filter(|(f, on)| f.kind == kind && *on).count();
                        let all = picked == total;
                        let text = RichText::new(format!("{} {picked}/{total}", kind.label())).size(11.5).color(if picked > 0 { ON_NAV() } else { MUTED() });
                        let chip = egui::Button::new(text).fill(if picked > 0 { NAV_HI() } else { FIELD() }).stroke(Stroke::new(1.0_f32, BORDER())).corner_radius(12);
                        if ui.add(chip).on_hover_text(if all { "Untick all" } else { "Tick all" }).clicked() {
                            for (f, on) in &mut form.results {
                                if f.kind == kind {
                                    *on = !all;
                                }
                            }
                        }
                    }
                });
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(&mut form.filter).hint_text("Filter by name").desired_width(f32::INFINITY).margin(Margin::symmetric(8, 5)));
                let needle = form.filter.trim().to_lowercase();
                egui::ScrollArea::vertical().id_salt("grab-results").max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                    for (found, on) in &mut form.results {
                        if !needle.is_empty() && !found.url.to_lowercase().contains(&needle) {
                            continue;
                        }
                        let name = url::Url::parse(&found.url)
                            .ok()
                            .and_then(|u| u.path_segments().and_then(|mut p| p.next_back().map(|s| percent_encoding::percent_decode_str(s).decode_utf8_lossy().into_owned())))
                            .filter(|s| !s.is_empty())
                            .unwrap_or_else(|| found.url.clone());
                        ui.horizontal(|ui| {
                            ui.checkbox(on, "");
                            ui.label(RichText::new(name).size(12.0).color(TEXT())).on_hover_text(&found.url);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(RichText::new(found.kind.label()).size(11.0).color(DIM()));
                            });
                        });
                    }
                });
            }
        }
        error_message(ui, &form.error);

        let picked: Vec<(String, String)> = form.results.iter().filter(|(_, on)| *on).map(|(f, _)| (f.url.clone(), f.page.clone())).collect();
        let mut scan_now = false;
        let mut download = false;
        let mut stop = false;
        let keep = footer(ui, |ui| {
            if form.scanned && !picked.is_empty() {
                download = ui.add(primary(&format!("Download {}", picked.len()), true)).clicked();
                scan_now = ui.add(button("Scan again")).clicked();
            } else {
                scan_now = ui.add(primary(if scanning { "Scanning…" } else { "Scan" }, !scanning && !form.url.trim().is_empty())).clicked();
            }
            let close = ui.add(button(if scanning { "Stop" } else { "Close" })).clicked();
            stop = close && scanning;
            !close || scanning
        });
        if stop {
            if let Some((scan, _)) = form.scan.take() {
                scan.cancelled.store(true, Relaxed);
            }
        }
        if scan_now && !scanning && !form.url.trim().is_empty() {
            let scan = Arc::new(Scan::default());
            let (sender, receiver) = std::sync::mpsc::channel();
            let (url, depth, agent, worker) = (form.url.clone(), form.depth, self.manager.library.settings.user_agent.clone(), scan.clone());
            std::thread::spawn(move || {
                let _ = sender.send(crawl(&url, depth, 60, &agent, &worker));
            });
            form.error = None;
            form.results.clear();
            form.scanned = false;
            form.scan = Some((scan, receiver));
        }
        if download {
            let links = picked.iter().map(|(url, _)| url.as_str()).collect::<Vec<_>>().join("\n");
            let options = TaskOptions { referer: picked[0].1.clone(), ..Default::default() };
            let folder = self.manager.library.settings.folder.clone();
            match self.manager.add(&links, &folder, true, self.queue, options, "") {
                Ok(_) => {
                    self.page = Page::Downloads;
                    self.filter = Filter::All;
                    return false;
                }
                Err(error) => form.error = Some(error),
            }
        }
        keep
    }

    fn phone_form(&mut self, ui: &mut egui::Ui) -> bool {
        let mut enabled = self.manager.library.settings.remote_enabled;
        if ui.checkbox(&mut enabled, "Let my phone send links and control downloads").changed() {
            self.manager.library.settings.remote_enabled = enabled;
            self.remote_error = None;
            self.manager.save();
        }
        ui.label(RichText::new(if cfg!(windows) { "Works on your home Wi-Fi only. Windows may ask once whether to allow ByteBoost on private networks." } else { "Works on your home Wi-Fi only. If a firewall is on, allow port 52818." }).size(11.5).color(DIM()));
        if let Some(error) = &self.remote_error {
            ui.label(RichText::new(error).size(12.0).color(BAD()));
        }
        if let (true, Some((remote, _))) = (enabled, &self.remote) {
            ui.add_space(10.0);
            let address = crate::remote::lan_address().map(|ip| format!("http://{ip}:{}", remote.port)).unwrap_or_else(|| "Not connected to a network".into());
            ui.label(RichText::new("1. On your phone, open this address in the browser").size(12.0).color(MUTED()));
            ui.horizontal(|ui| {
                ui.label(RichText::new(&address).font(mono(15.0)).color(TEXT()));
                if ui.add(button("Copy")).clicked() {
                    ui.ctx().copy_text(address.clone());
                }
            });
            ui.add_space(8.0);
            ui.label(RichText::new("2. Enter this pairing code").size(12.0).color(MUTED()));
            match remote.code() {
                Some((code, left)) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("{} {}", &code[..3], &code[3..])).font(mono(28.0)).color(CYAN()));
                        ui.label(RichText::new(format!("valid for {}:{:02}", left / 60, left % 60)).size(11.5).color(DIM()));
                    });
                    ui.ctx().request_repaint_after(Duration::from_secs(1));
                }
                None => {
                    if ui.add(primary("Show a pairing code", true)).clicked() {
                        remote.new_code();
                    }
                }
            }
            ui.label(RichText::new("The code works once, for 10 minutes. After pairing, the phone stays connected.").size(11.5).color(DIM()));
        }
        let phones = self.manager.library.settings.paired_phones.clone();
        if !phones.is_empty() {
            ui.add_space(10.0);
            ui.label(RichText::new("Paired phones").size(12.0).color(MUTED()));
            for phone in phones {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&phone.device).size(12.5).color(TEXT()));
                    ui.label(RichText::new(capitalised(&when(phone.added))).size(11.5).color(DIM()));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(button("Remove")).clicked() {
                            self.manager.library.settings.paired_phones.retain(|p| p.key_hash != phone.key_hash);
                            self.manager.save();
                            if let Some((remote, _)) = &self.remote {
                                remote.set_keys(self.manager.library.settings.paired_phones.iter().map(|p| p.key_hash.clone()).collect());
                            }
                        }
                    });
                });
            }
        }
        footer(ui, |ui| !ui.add(primary("Done", true)).clicked())
    }

    /// The steps in the ByteBoost window; opening the browser moves them to their own window.
    fn browser_form(&mut self, ui: &mut egui::Ui, form: &mut BrowserDialog) -> bool {
        let before = form.opened;
        let keep = self.browser_steps_form(ui, form);
        if form.opened == before || form.error.is_some() {
            return keep;
        }
        let form = std::mem::replace(form, BrowserDialog { browsers: Vec::new(), picked: 0, opened: None, folder: None, copied: None, error: None });
        self.browser_steps = Some(BrowserSteps { form, height: 420.0, place: None });
        false
    }

    /// Every step of adding the extension to the chosen browser. Browsers let only the user do
    /// it, so this lists the clicks and has ready what to paste.
    fn browser_steps_form(&mut self, ui: &mut egui::Ui, form: &mut BrowserDialog) -> bool {
        let done = |ui: &mut egui::Ui| footer(ui, |ui| !ui.add(primary("Done", true)).clicked());
        let Some(folder) = form.folder.clone() else {
            ui.label(RichText::new("The extension folder is missing. Install ByteBoost again with its setup file.").size(12.5).color(BAD()));
            return done(ui);
        };
        if form.browsers.is_empty() {
            ui.label(RichText::new("ByteBoost found no Chrome, Edge, Brave, Opera or Vivaldi on this computer.").size(12.5).color(WARN()));
            return done(ui);
        }
        note(ui, "Adds a small download button to videos and sends browser downloads here.");
        ui.add_space(6.0);
        let names: Vec<&str> = form.browsers.iter().map(|browser| browser.name).collect();
        let picked = segmented(ui, &names, form.picked);
        if picked != form.picked {
            (form.picked, form.opened, form.copied, form.error) = (picked, None, None, None);
        }
        let browser = &form.browsers[form.picked];
        let name = browser.name;
        ui.add_space(6.0);
        let added_now = form.opened.is_some_and(|since| crate::bridge::browsers().get(name).is_some_and(|seen| *seen >= since));
        if added_now {
            status_line(ui, GOOD(), &format!("Done! ByteBoost is ready in {name}."));
        } else if self.bridge.is_none() && self.bridge_tried {
            status_line(ui, BAD(), "The browser link is busy. Close any other copy of ByteBoost, then open it again.");
        } else if self.manager.library.extension_in.contains(name) {
            status_line(ui, GOOD(), &format!("Already added to {name}. If you removed it, do these steps again."));
        } else if form.opened.is_some() {
            status_line(ui, WARN(), &format!("Waiting for {name}. This turns green by itself."));
        } else {
            status_line(ui, DIM(), &format!("Not in {name} yet. It takes 5 short steps, once:"));
        }
        ui.add_space(8.0);

        let step = |ui: &mut egui::Ui, number: u8, text: &str, detail: &str, action: Option<(&str, bool)>| {
            ui.horizontal(|ui| {
                ui.set_min_height(if detail.is_empty() { 34.0 } else { 44.0 });
                let (spot, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
                ui.painter().circle_filled(spot.center(), 11.0, HIGHEST());
                ui.painter().text(spot.center(), Align2::CENTER_CENTER, number.to_string(), title_font(11.5), TEXT());
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let clicked = action.is_some_and(|(label, main)| ui.add(if main { primary(label, true) } else { button(label) }).clicked());
                    // The text is centred beside the number by hand: a nested layout starts at the top.
                    let (area, response) = ui.allocate_exact_size(vec2(ui.available_width(), if detail.is_empty() { 20.0 } else { 38.0 }), Sense::hover());
                    paint_text(ui, area.left(), area.top() + 10.0, text, 13.0, TEXT(), area.right());
                    if !detail.is_empty() {
                        paint_text_font(ui, area.left(), area.top() + 28.0, detail, mono(11.0), MUTED(), area.right());
                        response.on_hover_text(detail);
                    }
                    clicked
                })
                .inner
            })
            .inner
        };
        let copy_label = |what: Copied, copied: Option<Copied>| if copied == Some(what) { "Copied" } else { "Copy" };
        if step(ui, 1, &format!("Open {name}"), "", Some((&format!("Open {name}"), form.opened.is_none()))) {
            form.error = browser.open().err().map(|error| format!("Could not open {name}: {error}"));
            form.opened = Some(crate::model::now_ms());
            ui.ctx().copy_text(browser.page.to_owned());
            form.copied = Some(Copied::Page);
        }
        if step(ui, 2, "Paste this in its address bar and press Enter", browser.page, Some((copy_label(Copied::Page, form.copied), false))) {
            ui.ctx().copy_text(browser.page.to_owned());
            form.copied = Some(Copied::Page);
        }
        step(ui, 3, &format!("Turn on \"Developer mode\" ({})", if name == "Edge" { "on the left" } else { "top right" }), "", None);
        step(ui, 4, "Click \"Load unpacked\"", "", None);
        let folder = folder.display().to_string();
        if step(ui, 5, "Choose this folder", &folder, Some((copy_label(Copied::Folder, form.copied), false))) {
            ui.ctx().copy_text(folder);
            form.copied = Some(Copied::Folder);
        }
        note(ui, &format!("For step 5, click Copy first. {FOLDER_HINT}"));
        error_message(ui, &form.error);
        ui.ctx().request_repaint_after(Duration::from_millis(500));
        done(ui)
    }

    fn queue_form(&mut self, ui: &mut egui::Ui, name: &mut String, error: &mut Option<String>) -> bool {
        ui.label(RichText::new("Queue name").size(12.0).color(MUTED()));
        ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY).margin(Margin::same(8)));
        error_message(ui, error);
        let mut create = false;
        let keep = footer(ui, |ui| {
            create = ui.add(primary("Create", !name.trim().is_empty())).clicked();
            !ui.add(button("Cancel")).clicked()
        });
        if create {
            match self.manager.create_queue(name) {
                Ok(id) => {
                    self.queue = id;
                    return false;
                }
                Err(message) => *error = Some(message),
            }
        }
        keep
    }

    fn remove_form(&mut self, ui: &mut egui::Ui, ids: &[u64], delete_file: &mut bool) -> bool {
        let jobs: Vec<&Download> = self.manager.library.downloads.iter().filter(|j| ids.contains(&j.id)).collect();
        let saved = jobs.iter().filter(|j| j.saved_file.as_ref().is_some_and(|path| path.is_file())).count();
        let (name, removes) = match jobs.as_slice() {
            [job] => (job.name.clone(), "This removes the task and deletes any unfinished parts."),
            _ => (format!("{} downloads", jobs.len()), "This removes the tasks and deletes any unfinished parts."),
        };
        ui.label(heading(name, 13.5).color(TEXT()));
        ui.label(RichText::new(removes).size(12.0).color(MUTED()));
        if saved > 0 {
            ui.add_space(4.0);
            let files = if saved == 1 { "Also delete the downloaded file".to_owned() } else { format!("Also delete the {saved} downloaded files") };
            ui.checkbox(delete_file, files);
        } else {
            ui.label(RichText::new("Finished files stay in their folder.").size(12.0).color(MUTED()));
        }
        let mut remove = false;
        let label = if *delete_file && saved > 0 { "Remove and delete" } else { "Remove" };
        let keep = footer(ui, |ui| {
            remove = ui
                .add(egui::Button::new(heading(label, 12.5).color(Color32::WHITE)).fill(Color32::from_rgb(190, 50, 50)).corner_radius(6).min_size(vec2(84.0, 30.0)))
                .clicked();
            !ui.add(button("Cancel")).clicked()
        });
        if remove {
            for id in ids {
                self.manager.remove(*id, *delete_file && saved > 0);
                self.selected.remove(id);
            }
            return false;
        }
        keep
    }

    fn schedule_form(&mut self, ui: &mut egui::Ui, form: &mut ScheduleDialog) -> bool {
        if let Some(queue) = self.manager.library.queues.iter().find(|q| q.id == form.queue) {
            ui.label(RichText::new(&queue.name).size(12.0).color(MUTED()));
        }
        let schedule = &mut form.schedule;
        ui.checkbox(&mut schedule.enabled, "Start this queue on a schedule");
        ui.add_enabled_ui(schedule.enabled, |ui| {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (index, day) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].into_iter().enumerate() {
                    let mask = 1_u8 << index;
                    let on = schedule.days & mask != 0;
                    let pill = egui::Button::new(RichText::new(day).size(12.0).color(if on { DIALOG() } else { MUTED() }))
                        .fill(if on { TEXT() } else { FIELD() })
                        .stroke(Stroke::new(1.0_f32, surface(48, 48, 48)))
                        .corner_radius(6)
                        .min_size(vec2(52.0, 26.0));
                    if ui.add(pill).clicked() {
                        schedule.days ^= mask;
                    }
                }
            });
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Start at").color(MUTED()));
                ui.add(egui::TextEdit::singleline(&mut schedule.start).desired_width(56.0).margin(Margin::symmetric(6, 4)));
                ui.add_space(12.0);
                ui.checkbox(&mut schedule.stop, "Stop at");
                ui.add_enabled(schedule.stop, egui::TextEdit::singleline(&mut schedule.end).desired_width(56.0).margin(Margin::symmetric(6, 4)));
            });
            ui.label(RichText::new("HH:MM, local time. Keep ByteBoost open to run the schedule.").size(11.5).color(DIM()));
        });
        error_message(ui, &form.error);
        let mut save = false;
        let keep = footer(ui, |ui| {
            save = ui.add(primary("Save", self.manager.enabled())).clicked();
            !ui.add(button("Cancel")).clicked()
        });
        if save && self.manager.enabled() {
            let schedule = &form.schedule;
            let (start, end) = (minute(&schedule.start), minute(&schedule.end));
            if schedule.enabled && (schedule.days == 0 || start.is_none() || schedule.stop && (end.is_none() || start == end)) {
                form.error = Some("Select at least one day and enter valid, different times in HH:MM format.".into());
                return true;
            }
            if let Some(queue) = self.manager.library.queues.iter_mut().find(|q| q.id == form.queue) {
                queue.schedule = schedule.clone();
                self.manager.save();
            }
            return false;
        }
        keep
    }

    fn queue_selector(&self, ui: &mut egui::Ui, id: &'static str, mut chosen: u64) -> u64 {
        let queues = &self.manager.library.queues;
        let name = queues.iter().find(|q| q.id == chosen).map_or("Main queue", |q| q.name.as_str());
        egui::ComboBox::from_id_salt(id).selected_text(name).show_ui(ui, |ui| {
            for queue in queues {
                ui.selectable_value(&mut chosen, queue.id, &queue.name);
            }
        });
        chosen
    }
}

// -------------------------------------------------------------- styling

fn configure(context: &egui::Context) {
    apply_visuals(context, light());
    load_fonts(context);
}

/// Sets egui's widget colours for the current palette.
fn apply_visuals(context: &egui::Context, light_mode: bool) {
    set_light(light_mode);
    let mut v = if light_mode { egui::Visuals::light() } else { egui::Visuals::dark() };
    v.override_text_color = Some(TEXT());
    v.panel_fill = Color32::TRANSPARENT;
    v.window_fill = DIALOG();
    v.window_stroke = Stroke::new(1.0_f32, BORDER());
    v.window_corner_radius = CornerRadius::same(12);
    v.menu_corner_radius = CornerRadius::same(10);
    v.extreme_bg_color = FIELD();
    v.faint_bg_color = CARD();
    v.selection.bg_fill = if light_mode { Color32::from_rgb(0xC7, 0xD7, 0xFE) } else { Color32::from_rgb(0x10, 0x23, 0x4A) };
    v.selection.stroke = Stroke::new(1.0_f32, CYAN());
    v.hyperlink_color = CYAN();
    for (state, fill) in [
        (&mut v.widgets.inactive, CHIP()),
        (&mut v.widgets.hovered, HIGH()),
        (&mut v.widgets.active, HIGHEST()),
    ] {
        state.bg_fill = fill;
        state.weak_bg_fill = fill;
        state.corner_radius = CornerRadius::same(8);
        state.bg_stroke = Stroke::new(1.0_f32, BORDER());
        state.fg_stroke.color = TEXT();
    }
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, LINE());
    v.widgets.noninteractive.fg_stroke.color = MUTED();
    v.popup_shadow = egui::epaint::Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if light_mode { 40 } else { 110 }) };
    context.set_theme(if light_mode { egui::ThemePreference::Light } else { egui::ThemePreference::Dark });
    context.all_styles_mut(|style| {
        style.visuals = v.clone();
        style.spacing.item_spacing = vec2(8.0, 6.0);
        style.spacing.button_padding = vec2(10.0, 5.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.menu_margin = Margin::same(5);
        style.text_styles.insert(egui::TextStyle::Monospace, FontId::monospace(12.5));
    });
}

fn load_fonts(context: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let proportional = egui::FontFamily::Proportional;
    if let Some(windows) = std::env::var_os("WINDIR") {
        let folder = PathBuf::from(windows).join("Fonts");
        let mut load = |key: &str, file: &str| {
            std::fs::read(folder.join(file)).ok().map(|data| {
                fonts.font_data.insert(key.into(), egui::FontData::from_owned(data).into());
            })
        };
        let ui_font = load("interface", "segoeui.ttf").is_some();
        let bold = load("semibold", "seguisb.ttf").is_some();
        let mono = load("mono", "CascadiaMono.ttf").is_some() || load("mono", "consola.ttf").is_some();
        let symbols = load("symbols", "seguisym.ttf").is_some();
        let family = fonts.families.entry(proportional.clone()).or_default();
        if ui_font {
            family.insert(0, "interface".into());
        }
        if symbols {
            family.push("symbols".into());
        }
        if mono {
            fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, "mono".into());
        }
        let mut headings = fonts.families[&proportional].clone();
        if bold {
            headings.insert(0, "semibold".into());
        }
        fonts.families.insert(egui::FontFamily::Name("semibold".into()), headings);
    } else {
        let headings = fonts.families[&proportional].clone();
        fonts.families.insert(egui::FontFamily::Name("semibold".into()), headings);
    }
    context.set_fonts(fonts);
}

/// Sidebar colours from Motrix's Appearance settings: (name, hue, saturation in dark mode).
const SIDEBAR_COLORS: [(&str, f32, f32); 8] = [
    ("cyan", 186.0, 0.24),
    ("blue", 215.0, 0.24),
    ("violet", 264.0, 0.24),
    ("pink", 334.0, 0.24),
    ("orange", 25.0, 0.24),
    ("gold", 45.0, 0.24),
    ("green", 145.0, 0.24),
    ("gray", 220.0, 0.03),
];

fn hsl(hue: f32, saturation: f32, lightness: f32) -> Color32 {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = (hue % 360.0) / 60.0;
    let x = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (r, g, b) = match sector as u32 {
        0 => (chroma, x, 0.0),
        1 => (x, chroma, 0.0),
        2 => (0.0, chroma, x),
        3 => (0.0, x, chroma),
        4 => (x, 0.0, chroma),
        _ => (chroma, 0.0, x),
    };
    let m = lightness - chroma / 2.0;
    let channel = |value: f32| ((value + m) * 255.0).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(channel(r), channel(g), channel(b))
}

/// "today, 3:15 PM", "yesterday, …", "Nov 26, …" or "Nov 26 2025" like Motrix's date columns.
fn when(ms: i64) -> String {
    use chrono::TimeZone;
    if ms <= 0 {
        return "—".into();
    }
    let Some(time) = chrono::Local.timestamp_millis_opt(ms).single() else {
        return "—".into();
    };
    let today = chrono::Local::now().date_naive();
    let date = time.date_naive();
    let clock = time.format("%-I:%M %p");
    if date == today {
        format!("today, {clock}")
    } else if Some(date) == today.pred_opt() {
        format!("yesterday, {clock}")
    } else if time.format("%Y").to_string() == chrono::Local::now().format("%Y").to_string() {
        format!("{}, {clock}", time.format("%b %-d"))
    } else {
        time.format("%b %-d %Y").to_string()
    }
}

fn sort_value(job: &Download, key: &str, connections: usize) -> f64 {
    match key {
        "size" => job.total.unwrap_or(job.received) as f64,
        "progress" => match job.total {
            Some(total) if total > 0 => job.received as f64 / total as f64,
            _ if job.state == State::Complete => 1.0,
            _ => 0.0,
        },
        "status" => match job.state {
            State::Downloading => 0.0,
            State::Pausing => 1.0,
            State::Queued => 2.0,
            State::Paused => 3.0,
            State::Failed => 4.0,
            State::Complete => 5.0,
        },
        "down" => job.bytes_per_second,
        "eta" => {
            if job.bytes_per_second > 0.0 {
                job.total.map_or(f64::MAX, |total| total.saturating_sub(job.received) as f64 / job.bytes_per_second)
            } else {
                f64::MAX
            }
        }
        "connections" => job.options.connections.unwrap_or(connections) as f64,
        "created" => job.created as f64,
        "finished" => job.finished.unwrap_or(0) as f64,
        _ => 0.0,
    }
}

/// Preset menu for a User-Agent field; `allow_default` adds a "Default" entry that clears it.
fn user_agent_picker(ui: &mut egui::Ui, id: &str, value: &mut String, allow_default: bool) {
    let current = USER_AGENTS
        .iter()
        .find(|(_, agent)| *agent == value.trim())
        .map(|(name, _)| *name)
        .unwrap_or(if value.trim().is_empty() { "Default" } else { "Custom" });
    egui::ComboBox::from_id_salt(id)
        .selected_text(current)
        .width(100.0)
        .show_ui(ui, |ui| {
            if allow_default && ui.selectable_label(value.trim().is_empty(), "Default").clicked() {
                value.clear();
            }
            for (name, agent) in USER_AGENTS {
                if ui.selectable_label(value.trim() == agent, name).clicked() {
                    *value = agent.into();
                }
            }
        });
}

fn event_icon(painter: &egui::Painter, center: Pos2, ok: bool) {
    let color = if ok { GOOD() } else { BAD() };
    painter.circle_stroke(center, 7.5, Stroke::new(1.5_f32, color));
    if ok {
        painter.line(
            vec![center + vec2(-3.5, 0.0), center + vec2(-1.0, 2.6), center + vec2(3.6, -2.6)],
            Stroke::new(1.5_f32, color),
        );
    } else {
        painter.line_segment([center + vec2(-3.0, -3.0), center + vec2(3.0, 3.0)], Stroke::new(1.5_f32, color));
        painter.line_segment([center + vec2(-3.0, 3.0), center + vec2(3.0, -3.0)], Stroke::new(1.5_f32, color));
    }
}


fn title_font(size: f32) -> FontId {
    FontId::new(size, egui::FontFamily::Name("semibold".into()))
}

fn heading(text: impl Into<String>, size: f32) -> RichText {
    RichText::new(text).font(title_font(size))
}

// ------------------------------------------------------- window chrome

/// Size of each window button, drawn in the header row as in the design.
const CAPTION_W: f32 = 28.0;
const CAPTION_H: f32 = 28.0;
/// Space page headers leave on the right for the window buttons and the divider before them.
const CAPTION_RESERVE: f32 = CAPTION_W * 3.0 + 8.0 + 17.0;
/// How close to the window edge the pointer must be to resize it.
const RESIZE_EDGE: f32 = 5.0;

/// Empty header space that moves the window when dragged and maximizes it on double-click.
const DIALOG_W: f32 = 484.0;

/// A dialog's title, close button and body. False once it should close.
fn dialog_frame(ui: &mut egui::Ui, title: &str, body: impl FnOnce(&mut egui::Ui) -> bool) -> bool {
    ui.set_width(DIALOG_W);
    let mut open = true;
    Frame::new().inner_margin(Margin { left: 10, right: 8, top: 8, bottom: 4 }).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(heading(title, 13.0).color(TEXT()));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (x, response) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::click());
                if response.hovered() {
                    ui.painter().rect_filled(x, 4, overlay(16));
                }
                icon(ui.painter(), x.center(), "close", MUTED(), 4.5);
                if response.clicked() {
                    open = false;
                }
            });
        });
    });
    let body = Frame::new().inner_margin(Margin { left: 12, right: 12, top: 4, bottom: 0 }).show(ui, body).inner;
    open && body
}

fn drag_strip(ui: &mut egui::Ui, rect: Rect, id: &str) {
    let response = ui.interact(rect, ui.id().with(id), Sense::click_and_drag());
    if response.double_clicked() && ui.ctx().viewport_id() == egui::ViewportId::ROOT {
        let maximized = ui.input(|i| i.viewport().maximized.unwrap_or(false));
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
    } else if response.drag_started_by(egui::PointerButton::Primary) {
        ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
    }
}

/// Minimize, maximize and close buttons, edge resizing and a hairline window border.
fn window_chrome(context: &egui::Context) {
    use egui::viewport::ResizeDirection as Dir;
    let screen = context.screen_rect();
    let maximized = context.input(|i| i.viewport().maximized.unwrap_or(false));
    let left = screen.right() - 20.0 - CAPTION_W * 3.0 - 8.0;
    context
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("window-divider")))
        .vline(left - 9.0, (HEADER_H / 2.0 - 8.0)..=(HEADER_H / 2.0 + 8.0), Stroke::new(1.0_f32, LINE()));
    egui::Area::new(egui::Id::new("window-buttons"))
        .order(egui::Order::Foreground)
        .fixed_pos(Pos2::new(left, screen.top() + (HEADER_H - CAPTION_H) / 2.0))
        .show(context, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 0.0);
            ui.horizontal(|ui| {
                for kind in ["minimize", "maximize", "close"] {
                    let (rect, response) = ui.allocate_exact_size(vec2(CAPTION_W, CAPTION_H), Sense::click());
                    let close = kind == "close";
                    let hovered = response.hovered();
                    let pressed = response.is_pointer_button_down_on();
                    let fill = match (close, hovered, pressed) {
                        (true, true, _) => tone_bg(BAD()),
                        (false, true, false) => HIGH(),
                        (false, true, true) => HIGHEST(),
                        _ => Color32::TRANSPARENT,
                    };
                    let painter = ui.painter();
                    painter.rect_filled(rect, 6, fill);
                    let ink = match (close, hovered) {
                        (true, true) => BAD(),
                        (_, true) => TEXT(),
                        _ => MUTED(),
                    };
                    let stroke = Stroke::new(1.2_f32, ink);
                    let c = rect.center();
                    let h = 4.5;
                    match kind {
                        "minimize" => {
                            painter.hline((c.x - h)..=(c.x + h), c.y, stroke);
                        }
                        "maximize" if maximized => {
                            let back = Rect::from_min_max(Pos2::new(c.x - h + 2.0, c.y - h), Pos2::new(c.x + h, c.y + h - 2.0));
                            let front = Rect::from_min_max(Pos2::new(c.x - h, c.y - h + 2.0), Pos2::new(c.x + h - 2.0, c.y + h));
                            painter.line_segment([Pos2::new(back.left(), front.top()), back.left_top()], stroke);
                            painter.line_segment([back.left_top(), back.right_top()], stroke);
                            painter.line_segment([back.right_top(), back.right_bottom()], stroke);
                            painter.line_segment([back.right_bottom(), Pos2::new(front.right(), back.bottom())], stroke);
                            painter.rect_stroke(front, 1, stroke, StrokeKind::Middle);
                        }
                        "maximize" => {
                            painter.rect_stroke(Rect::from_center_size(c, vec2(h * 2.0, h * 2.0)), 1, stroke, StrokeKind::Middle);
                        }
                        _ => {
                            painter.line_segment([c - vec2(h, h), c + vec2(h, h)], stroke);
                            painter.line_segment([c + vec2(-h, h), c + vec2(h, -h)], stroke);
                        }
                    }
                    let tip = match kind {
                        "minimize" => "Minimize",
                        "maximize" if maximized => "Restore Down",
                        "maximize" => "Maximize",
                        _ => "Close",
                    };
                    if response.on_hover_text(tip).clicked() {
                        let command = match kind {
                            "minimize" => egui::ViewportCommand::Minimized(true),
                            "maximize" => egui::ViewportCommand::Maximized(!maximized),
                            _ => egui::ViewportCommand::Close,
                        };
                        context.send_viewport_cmd(command);
                    }
                }
            });
        });
    if maximized {
        return;
    }
    // A thin border so the frameless window still reads as a window.
    context
        .layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("window-border")))
        .rect_stroke(screen, 0, Stroke::new(1.0_f32, overlay(28)), StrokeKind::Inside);
    let Some(pos) = context.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let (west, east) = (pos.x - screen.left() <= RESIZE_EDGE, screen.right() - pos.x <= RESIZE_EDGE);
    let (north, south) = (pos.y - screen.top() <= RESIZE_EDGE, screen.bottom() - pos.y <= RESIZE_EDGE);
    let direction = match (north, south, west, east) {
        (true, _, true, _) => Some((Dir::NorthWest, egui::CursorIcon::ResizeNwSe)),
        (true, _, _, true) => Some((Dir::NorthEast, egui::CursorIcon::ResizeNeSw)),
        (_, true, true, _) => Some((Dir::SouthWest, egui::CursorIcon::ResizeNeSw)),
        (_, true, _, true) => Some((Dir::SouthEast, egui::CursorIcon::ResizeNwSe)),
        (true, ..) => Some((Dir::North, egui::CursorIcon::ResizeVertical)),
        (_, true, ..) => Some((Dir::South, egui::CursorIcon::ResizeVertical)),
        (.., true, _) => Some((Dir::West, egui::CursorIcon::ResizeHorizontal)),
        (.., true) => Some((Dir::East, egui::CursorIcon::ResizeHorizontal)),
        _ => None,
    };
    if let Some((direction, cursor)) = direction {
        context.set_cursor_icon(cursor);
        if context.input(|i| i.pointer.primary_pressed()) {
            context.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }
}

fn page_title(ui: &mut egui::Ui, text: &str) {
    ui.add(egui::Label::new(heading(text, 24.0).color(TEXT())).wrap_mode(egui::TextWrapMode::Extend));
}

fn button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).size(13.0).color(TEXT()))
        .fill(FIELD())
        .stroke(Stroke::new(1.0_f32, BORDER()))
        .corner_radius(8)
        .min_size(vec2(0.0, 32.0))
}

/// A button that fits in the table's title row.
fn small_button(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).size(12.0)).fill(FIELD()).stroke(Stroke::new(1.0_f32, BORDER())).corner_radius(6).min_size(vec2(0.0, 24.0))
}

fn primary(text: &str, ready: bool) -> egui::Button<'_> {
    // Parcel's primary button: solid deep teal.
    let (fill, ink) = (PRIMARY(), ON_ACCENT());
    egui::Button::new(heading(text, 12.5).color(if ready { ink } else { Color32::from_rgb(120, 120, 120) }))
        .fill(if ready { fill } else { surface(70, 70, 70) })
        .stroke(Stroke::NONE)
        .corner_radius(8)
        .min_size(vec2(74.0, 28.0))
}

fn footer(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> bool) -> bool {
    ui.add_space(12.0);
    let line = ui.cursor().top();
    let span = (ui.max_rect().left() - 12.0)..=(ui.max_rect().right() + 12.0);
    ui.painter().hline(span, line, Stroke::new(1.0_f32, surface(40, 40, 40)));
    ui.add_space(9.0);
    // A fixed-height row: an unbounded right-to-left layout inside a modal grows to fill the screen.
    let keep = ui
        .allocate_ui_with_layout(vec2(ui.available_width(), 30.0), Layout::right_to_left(Align::Center), add)
        .inner;
    ui.add_space(9.0);
    keep
}

/// Motrix-style segmented control; returns the newly selected index.
fn segmented(ui: &mut egui::Ui, labels: &[&str], selected: usize) -> usize {
    let mut chosen = selected;
    Frame::new()
        .fill(surface(34, 34, 34))
        .corner_radius(6)
        .inner_margin(Margin::same(3))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for (index, label) in labels.iter().enumerate() {
                    let on = index == selected;
                    let galley = ui.painter().layout_no_wrap((*label).into(), FontId::proportional(12.5), TEXT());
                    let sense = if labels.len() > 1 { Sense::click() } else { Sense::hover() };
                    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 16.0, 22.0), sense);
                    if on {
                        ui.painter().rect_filled(rect, 4, surface(60, 60, 60));
                    } else if response.hovered() && labels.len() > 1 {
                        ui.painter().rect_filled(rect, 4, surface(44, 44, 44));
                    }
                    ui.painter().galley(rect.center() - galley.size() / 2.0, galley, if on { TEXT() } else { MUTED() });
                    if response.clicked() {
                        chosen = index;
                    }
                }
            });
        });
    chosen
}


fn error_message(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        ui.add_space(4.0);
        ui.label(RichText::new(error).color(BAD()).size(12.0));
    }
}

fn note(ui: &mut egui::Ui, text: &str) {
    ui.label(RichText::new(text).size(11.5).color(MUTED()));
}

/// A setting that is on or off; a click anywhere on its row changes it.
fn switch(ui: &mut egui::Ui, label: &str, on: &mut bool) {
    let text = egui::WidgetText::from(RichText::new(label).size(12.5)).into_galley(ui, Some(egui::TextWrapMode::Wrap), ui.available_width() - 52.0, egui::TextStyle::Body);
    let (rect, mut response) = ui.allocate_exact_size(vec2(ui.available_width(), text.size().y.max(18.0) + 10.0), Sense::click());
    if response.clicked() {
        *on = !*on;
        response.mark_changed();
    }
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::Checkbox, ui.is_enabled(), *on, label));
    let painter = ui.painter();
    painter.galley(Pos2::new(rect.left(), rect.center().y - text.size().y / 2.0), text, TEXT());
    let track = Rect::from_center_size(Pos2::new(rect.right() - 18.0, rect.center().y), vec2(36.0, 20.0));
    let slide = ui.ctx().animate_bool(response.id, *on);
    painter.rect_filled(track, 10, if *on { PRIMARY() } else { HIGHEST() });
    if response.hovered() || response.has_focus() {
        painter.rect_stroke(track, 10, Stroke::new(1.0_f32, CYAN()), StrokeKind::Outside);
    }
    painter.circle_filled(Pos2::new(track.left() + 10.0 + 16.0 * slide, track.center().y), 7.0, if *on { ON_ACCENT() } else { MUTED() });
    response.on_hover_cursor(egui::CursorIcon::PointingHand);
}

/// A coloured dot and what it stands for.
fn status_line(ui: &mut egui::Ui, dot: Color32, text: &str) {
    ui.horizontal_top(|ui| {
        let (spot, _) = ui.allocate_exact_size(vec2(10.0, 16.0), Sense::hover());
        ui.painter().circle_filled(spot.center(), 3.5, dot);
        ui.add(egui::Label::new(RichText::new(text).size(12.0)).wrap());
    });
}

/// A titled group of settings.
fn card(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.label(heading(title, 12.5).color(TEXT()));
    ui.add_space(2.0);
    Frame::new().fill(CARD()).stroke(Stroke::new(1.0_f32, LINE())).corner_radius(10).inner_margin(Margin::symmetric(14, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
    ui.add_space(12.0);
}

/// An entry of the menu in Settings.
fn section_button(ui: &mut egui::Ui, name: &str, glyph: &str, tint: Color32, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::click());
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, name));
    if selected || response.hovered() || response.has_focus() {
        ui.painter().rect_filled(rect, 8, if selected { HIGH() } else { CHIP() });
    }
    icon(ui.painter(), Pos2::new(rect.left() + 20.0, rect.center().y), glyph, tint, 7.0);
    let ink = if selected || response.hovered() { TEXT() } else { MUTED() };
    ui.painter().text(Pos2::new(rect.left() + 38.0, rect.center().y), Align2::LEFT_CENTER, name, title_font(13.0), ink);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A queue's schedule in words, such as "Mon, Tue at 22:00, until 06:00".
fn schedule_text(schedule: &Schedule) -> String {
    if !schedule.enabled {
        return "No schedule".into();
    }
    let days: Vec<&str> = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"].into_iter().enumerate().filter(|(index, _)| schedule.days & (1 << index) != 0).map(|(_, day)| day).collect();
    let days = if days.len() == 7 { "Every day".to_owned() } else { days.join(", ") };
    let stop = if schedule.stop { format!(", until {}", schedule.end) } else { String::new() };
    format!("{days} at {}{stop}", schedule.start)
}

fn setting_row(ui: &mut egui::Ui, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal(|ui| {
        ui.set_min_height(30.0);
        ui.label(RichText::new(label).size(12.5));
        ui.with_layout(Layout::right_to_left(Align::Center), add);
    });
}

/// A sidebar item: selected items take the teal container colour; `badge` shows on the right.
fn nav(ui: &mut egui::Ui, rect: Rect, label: &str, glyph: &str, selected: bool, badge: Option<String>) -> bool {
    let response = ui.interact(rect, ui.id().with(("nav", label)), Sense::click());
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| egui::WidgetInfo::selected(egui::WidgetType::SelectableLabel, true, selected, label));
    let painter = ui.painter();
    if selected {
        painter.rect_filled(rect, 8, NAV_HI());
    } else if response.hovered() {
        painter.rect_filled(rect, 8, CHIP());
    }
    let ink = if selected { ON_NAV() } else if response.hovered() { TEXT() } else { MUTED() };
    icon(painter, Pos2::new(rect.left() + 20.0, rect.center().y), glyph, ink, 6.0);
    painter.text(Pos2::new(rect.left() + 36.0, rect.center().y), Align2::LEFT_CENTER, label, title_font(13.0), ink);
    if let Some(text) = badge {
        if selected || label != "Notifications" {
            painter.text(Pos2::new(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, text, mono(11.0), ink);
        } else {
            let galley = painter.layout_no_wrap(text, title_font(11.0), ON_NAV());
            let pill = Rect::from_center_size(Pos2::new(rect.right() - 20.0, rect.center().y), vec2((galley.size().x + 10.0).max(20.0), 20.0));
            painter.rect_filled(pill, 10, NAV_HI());
            painter.galley(pill.center() - galley.size() / 2.0, galley, ON_NAV());
        }
    }
    response.clicked()
}

fn paint_text(ui: &egui::Ui, x: f32, y: f32, text: &str, size: f32, color: Color32, end: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), FontId::proportional(size), color);
    job.wrap.max_width = (end - x).max(0.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(Pos2::new(x, y - galley.size().y * 0.5), galley, color);
}

fn icon(painter: &egui::Painter, origin: Pos2, name: &str, color: Color32, radius: f32) {
    let pen = Stroke::new(1.4_f32, color);
    let point = |(x, y): (f32, f32)| origin + vec2(x * radius, y * radius);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(points.iter().copied().map(point).collect(), pen));
    };
    let outline = |x0: f32, y0: f32, x1: f32, y1: f32, r: f32| {
        painter.rect_stroke(Rect::from_two_pos(point((x0, y0)), point((x1, y1))), r, pen, StrokeKind::Middle);
    };
    match name {
        "download" => {
            line(&[(0.0, -0.9), (0.0, 0.35)]);
            line(&[(-0.42, -0.05), (0.0, 0.38), (0.42, -0.05)]);
            line(&[(-0.8, 0.27), (-0.8, 0.78), (0.8, 0.78), (0.8, 0.27)]);
        }
        "dashboard" => {
            outline(-0.85, -0.85, -0.1, 0.1, 1.5);
            outline(0.1, -0.85, 0.85, -0.3, 1.5);
            outline(0.1, -0.1, 0.85, 0.85, 1.5);
            outline(-0.85, 0.3, -0.1, 0.85, 1.5);
        }
        "panel" => {
            outline(-0.85, -0.75, 0.85, 0.75, 2.0);
            line(&[(-0.3, -0.75), (-0.3, 0.75)]);
        }
        "plus" => {
            line(&[(-0.85, 0.0), (0.85, 0.0)]);
            line(&[(0.0, -0.85), (0.0, 0.85)]);
        }
        "close" => {
            line(&[(-0.7, -0.7), (0.7, 0.7)]);
            line(&[(-0.7, 0.7), (0.7, -0.7)]);
        }
        "chevron" => line(&[(-0.7, -0.3), (0.0, 0.4), (0.7, -0.3)]),
        "chevron-up" => line(&[(-0.7, 0.3), (0.0, -0.4), (0.7, 0.3)]),
        "bell" => {
            line(&[(-0.7, 0.45), (-0.55, 0.25), (-0.55, -0.2), (-0.3, -0.62), (0.0, -0.72), (0.3, -0.62), (0.55, -0.2), (0.55, 0.25), (0.7, 0.45), (-0.7, 0.45)]);
            line(&[(-0.2, 0.68), (0.2, 0.68)]);
        }
        "globe" => {
            painter.circle_stroke(origin, radius * 0.88, pen);
            line(&[(-0.88, 0.0), (0.88, 0.0)]);
            let meridian: Vec<(f32, f32)> = (0..=12)
                .map(|i| {
                    let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::PI / 12.0;
                    (a.cos() * 0.4, a.sin() * 0.88)
                })
                .collect();
            line(&meridian);
            let mirrored: Vec<(f32, f32)> = meridian.iter().map(|(x, y)| (-x, *y)).collect();
            line(&mirrored);
        }
        "palette" => {
            painter.circle_stroke(origin, radius * 0.88, pen);
            for (x, y) in [(-0.38, -0.2), (0.0, -0.48), (0.38, -0.2), (0.3, 0.32)] {
                painter.circle_filled(point((x, y)), radius * 0.13, color);
            }
        }
        "chevron-right" => line(&[(-0.3, -0.7), (0.4, 0.0), (-0.3, 0.7)]),
        "tick" => line(&[(-0.8, 0.0), (-0.25, 0.6), (0.8, -0.6)]),
        "more" => {
            for x in [-0.7, 0.0, 0.7] {
                painter.circle_filled(point((x, 0.0)), radius * 0.16, color);
            }
        }
        "columns" => {
            outline(-0.85, -0.75, 0.85, 0.75, 2.0);
            line(&[(-0.28, -0.75), (-0.28, 0.75)]);
            line(&[(0.28, -0.75), (0.28, 0.75)]);
        }
        "info" => {
            painter.circle_stroke(origin, radius * 0.9, pen);
            line(&[(0.0, -0.05), (0.0, 0.45)]);
            painter.circle_filled(point((0.0, -0.38)), radius * 0.1, color);
        }
        "search" => {
            painter.circle_stroke(point((-0.15, -0.15)), radius * 0.6, pen);
            line(&[(0.3, 0.3), (0.85, 0.85)]);
        }
        "gear" => {
            painter.circle_stroke(origin, radius * 0.35, pen);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                line(&[(a.cos() * 0.6, a.sin() * 0.6), (a.cos() * 0.9, a.sin() * 0.9)]);
            }
            painter.circle_stroke(origin, radius * 0.66, pen);
        }
        "home" => {
            line(&[(-0.85, -0.05), (0.0, -0.8), (0.85, -0.05)]);
            line(&[(-0.6, -0.25), (-0.6, 0.8), (0.6, 0.8), (0.6, -0.25)]);
            line(&[(-0.18, 0.8), (-0.18, 0.3), (0.18, 0.3), (0.18, 0.8)]);
        }
        "folder" => {
            line(&[(-0.9, -0.65), (-0.3, -0.65), (-0.12, -0.42), (0.9, -0.42), (0.9, 0.75), (-0.9, 0.75), (-0.9, -0.65)]);
            line(&[(-0.9, -0.15), (0.9, -0.15)]);
        }
        "open" => {
            line(&[(-0.2, -0.75), (-0.8, -0.75), (-0.8, 0.8), (0.75, 0.8), (0.75, 0.2)]);
            line(&[(0.1, -0.85), (0.85, -0.85), (0.85, -0.1)]);
            line(&[(0.85, -0.85), (-0.05, 0.05)]);
        }
        "history" => {
            painter.circle_stroke(origin, radius * 0.8, pen);
            line(&[(0.0, -0.45), (0.0, 0.0), (0.35, 0.2)]);
        }
        "trash" => {
            line(&[(-0.85, -0.55), (0.85, -0.55)]);
            line(&[(-0.3, -0.55), (-0.3, -0.85), (0.3, -0.85), (0.3, -0.55)]);
            line(&[(-0.62, -0.55), (-0.5, 0.88), (0.5, 0.88), (0.62, -0.55)]);
        }
        "play" => {
            painter.add(egui::Shape::convex_polygon(
                [(-0.45, -0.75), (0.75, 0.0), (-0.45, 0.75)].into_iter().map(point).collect(),
                color,
                Stroke::NONE,
            ));
        }
        "pause" => {
            for x in [-0.32, 0.32] {
                painter.rect_filled(Rect::from_center_size(point((x, 0.0)), vec2(radius * 0.32, radius * 1.45)), 1.0, color);
            }
        }
        "file" => {
            line(&[(-0.63, -0.86), (0.17, -0.86), (0.65, -0.36), (0.65, 0.87), (-0.63, 0.87), (-0.63, -0.86)]);
            line(&[(0.15, -0.82), (0.15, -0.34), (0.57, -0.34)]);
        }
        "clock" => {
            painter.circle_stroke(origin, radius * 0.85, pen);
            line(&[(0.0, -0.5), (0.0, 0.0), (0.39, 0.19)]);
        }
        _ => {
            for y in [-0.57, 0.0, 0.57] {
                painter.circle_filled(point((-0.73, y)), radius * 0.13, color);
                let end = if y > 0.0 { 0.3 } else { 0.85 };
                line(&[(-0.29, y), (end, y)]);
            }
        }
    }
}

fn checkbox(ui: &mut egui::Ui, rect: Rect, checked: bool, mixed: bool, id: egui::Id) -> bool {
    let response = ui.interact(rect.expand(8.0), id, Sense::click());
    let painter = ui.painter();
    if checked || mixed {
        painter.rect_filled(rect, 4, PRIMARY());
        let mark = Stroke::new(1.6_f32, Color32::WHITE);
        if checked {
            let p = |x: f32, y: f32| rect.center() + vec2(x, y);
            painter.line(vec![p(-3.5, 0.0), p(-1.0, 2.6), p(3.6, -2.8)], mark);
        } else {
            painter.hline((rect.left() + 3.5)..=(rect.right() - 3.5), rect.center().y, mark);
        }
    } else {
        painter.rect_filled(rect, 4, PANEL());
        let edge = if response.hovered() { MUTED() } else { BORDER() };
        painter.rect_stroke(rect, 4, Stroke::new(1.0_f32, edge), StrokeKind::Inside);
    }
    response.clicked()
}

/// A 32px square outlined toolbar button.
fn tool_button(ui: &mut egui::Ui, glyph: &str, enabled: bool, strong: bool) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(vec2(32.0, 32.0), if enabled { Sense::click() } else { Sense::hover() });
    let painter = ui.painter();
    painter.rect_filled(rect, 8, if enabled && response.hovered() { HIGH() } else { FIELD() });
    painter.rect_stroke(rect, 8, Stroke::new(1.0_f32, BORDER()), StrokeKind::Inside);
    let ink = if !enabled { DIM() } else if strong || response.hovered() { TEXT() } else { MUTED() };
    icon(painter, rect.center(), glyph, ink, 5.5);
    if enabled { response.on_hover_cursor(egui::CursorIcon::PointingHand) } else { response }
}

/// The primary "+ New" button.
fn new_button(ui: &mut egui::Ui) -> bool {
    let galley = ui.painter().layout_no_wrap("New".into(), title_font(13.0), Color32::WHITE);
    let (rect, response) = ui.allocate_exact_size(vec2(galley.size().x + 44.0, 32.0), Sense::click());
    let fill = if response.hovered() { Color32::from_rgb(0x1D, 0x4E, 0xD8) } else { PRIMARY() };
    ui.painter().rect_filled(rect, 8, fill);
    icon(ui.painter(), Pos2::new(rect.left() + 18.0, rect.center().y), "plus", Color32::WHITE, 5.0);
    ui.painter().galley(Pos2::new(rect.left() + 30.0, rect.center().y - galley.size().y / 2.0), galley, Color32::WHITE);
    response.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("New download (Ctrl+N)").clicked()
}

/// A stat card's frame and heading: a tinted icon badge and the label.
fn stat_card(painter: &egui::Painter, r: Rect, label: &str, glyph: &str, tone: Color32) {
    painter.rect_filled(r, 12, CARD());
    // A faint wash of the card's colour across the top edge.
    let glow = Rect::from_min_size(r.min, vec2(r.width(), 46.0));
    let mut mesh = egui::Mesh::default();
    let top = tone.gamma_multiply(if light() { 0.07 } else { 0.10 });
    mesh.colored_vertex(glow.left_top(), top);
    mesh.colored_vertex(glow.right_top(), top);
    mesh.colored_vertex(glow.left_bottom(), Color32::TRANSPARENT);
    mesh.colored_vertex(glow.right_bottom(), Color32::TRANSPARENT);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(2, 1, 3);
    painter.with_clip_rect(r.shrink(1.0)).add(mesh);
    painter.rect_stroke(r, 12, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
    let badge = Rect::from_min_size(Pos2::new(r.left() + 14.0, r.top() + 12.0), vec2(24.0, 24.0));
    painter.rect_filled(badge, 7, tone.gamma_multiply(if light() { 0.14 } else { 0.18 }));
    icon(painter, badge.center(), glyph, tone, 5.0);
    painter.text(Pos2::new(badge.right() + 9.0, badge.center().y), Align2::LEFT_CENTER, label, title_font(12.0), MUTED());
}

/// A large figure with its unit set smaller ("15.3" big, "MiB/s" small); returns its rect.
fn big_number(painter: &egui::Painter, left_center: Pos2, text: &str, color: Color32) -> Rect {
    let (number, unit) = match text.split_once(' ') {
        Some((number, unit)) if number.chars().next().is_some_and(|c| c.is_ascii_digit()) => (number, unit),
        _ => (text, ""),
    };
    let big = painter.layout_no_wrap(number.to_owned(), title_font(26.0), color);
    let rect = Rect::from_min_size(Pos2::new(left_center.x, left_center.y - big.size().y / 2.0), big.size());
    painter.galley(rect.min, big, color);
    if unit.is_empty() {
        return rect;
    }
    let small = painter.layout_no_wrap(unit.to_owned(), title_font(13.0), MUTED());
    let at = Pos2::new(rect.right() + 4.0, rect.bottom() - small.size().y - 3.0);
    let unit_rect = Rect::from_min_size(at, small.size());
    painter.galley(at, small, MUTED());
    rect.union(unit_rect)
}

/// A small pulsing-looking "Live" pill.
fn live_badge(painter: &egui::Painter, right_center: Pos2, with_text: bool) {
    if !with_text {
        painter.circle_filled(right_center - vec2(6.0, 0.0), 6.0, CYAN().gamma_multiply(0.25));
        painter.circle_filled(right_center - vec2(6.0, 0.0), 3.0, CYAN());
        return;
    }
    let text = painter.layout_no_wrap("LIVE".into(), title_font(10.0), CYAN());
    let pill = Rect::from_min_size(Pos2::new(right_center.x - text.size().x - 22.0, right_center.y - 10.0), vec2(text.size().x + 22.0, 20.0));
    painter.rect_filled(pill, 10, NAV_HI());
    painter.circle_filled(Pos2::new(pill.left() + 9.0, pill.center().y), 5.0, CYAN().gamma_multiply(0.25));
    painter.circle_filled(Pos2::new(pill.left() + 9.0, pill.center().y), 2.6, CYAN());
    painter.galley(Pos2::new(pill.left() + 16.0, pill.center().y - text.size().y / 2.0), text, CYAN());
}

/// A smooth area chart: a line with a fill fading down to nothing.
fn area_chart(painter: &egui::Painter, r: Rect, history: &[f32], tone: Color32) {
    let max = history.iter().copied().fold(0.0_f32, f32::max);
    if max <= 0.0 || history.len() < 2 {
        painter.hline((r.left() + 15.0)..=(r.right() - 15.0), r.bottom() - 8.0, Stroke::new(1.0_f32, LINE()));
        return;
    }
    let step = r.width() / (history.len() - 1) as f32;
    let points: Vec<Pos2> = history
        .iter()
        .enumerate()
        .map(|(i, v)| Pos2::new(r.left() + i as f32 * step, r.bottom() - 2.0 - (v / max) * (r.height() - 6.0)))
        .collect();
    let mut mesh = egui::Mesh::default();
    let top = tone.gamma_multiply(if light() { 0.22 } else { 0.30 });
    for point in &points {
        mesh.colored_vertex(*point, top);
        mesh.colored_vertex(Pos2::new(point.x, r.bottom()), Color32::TRANSPARENT);
    }
    for i in 0..points.len() as u32 - 1 {
        let (a, b, c, d) = (i * 2, i * 2 + 1, i * 2 + 2, i * 2 + 3);
        mesh.add_triangle(a, b, c);
        mesh.add_triangle(c, b, d);
    }
    let clip = painter.with_clip_rect(r);
    clip.add(mesh);
    clip.add(egui::Shape::line(points.clone(), Stroke::new(1.8_f32, tone)));
    if let Some(last) = points.last() {
        clip.circle_filled(*last - vec2(2.0, 0.0), 3.0, tone);
    }
}

/// A rounded bar split into coloured parts by count.
fn stacked_bar(painter: &egui::Painter, r: Rect, parts: &[(usize, Color32)]) {
    painter.rect_filled(r, 3, HIGHEST());
    let total: usize = parts.iter().map(|(n, _)| n).sum();
    if total == 0 {
        return;
    }
    let clip = painter.with_clip_rect(r);
    let mut x = r.left();
    let mut shapes = Vec::new();
    for (count, tone) in parts.iter().filter(|(n, _)| *n > 0) {
        let w = r.width() * *count as f32 / total as f32;
        shapes.push((Rect::from_min_size(Pos2::new(x, r.top()), vec2(w, r.height())), *tone));
        x += w;
    }
    let last = shapes.len() - 1;
    for (index, (rect, tone)) in shapes.into_iter().enumerate() {
        let radius = CornerRadius {
            nw: if index == 0 { 3 } else { 0 },
            sw: if index == 0 { 3 } else { 0 },
            ne: if index == last { 3 } else { 0 },
            se: if index == last { 3 } else { 0 },
        };
        // A hairline gap between parts keeps them distinct.
        let rect = if index == last { rect } else { rect.with_max_x(rect.right() - 1.5) };
        clip.rect_filled(rect, radius, tone);
    }
}

/// Seven small bars for the last week, today highlighted, with day initials.
fn week_bars(painter: &egui::Painter, r: Rect, week: &[u64], tone: Color32) {
    let max = week.iter().copied().max().unwrap_or(0).max(1);
    let count = week.len().max(1) as f32;
    let gap = 4.0;
    let bar_w = ((r.width() - gap * (count - 1.0)) / count).min(16.0);
    let used = bar_w * count + gap * (count - 1.0);
    let mut x = r.right() - used;
    let today = chrono::Local::now().date_naive();
    for (index, value) in week.iter().enumerate() {
        let is_today = index + 1 == week.len();
        let full = Rect::from_min_size(Pos2::new(x, r.top()), vec2(bar_w, r.height() - 12.0));
        painter.rect_filled(full, 3, HIGHEST());
        let h = if *value == 0 { 0.0 } else { (full.height() * *value as f32 / max as f32).max(3.0) };
        if h > 0.0 {
            let ink = if is_today { tone } else { tone.gamma_multiply(0.45) };
            painter.rect_filled(full.with_min_y(full.bottom() - h), 3, ink);
        }
        let date = today - chrono::Duration::days((week.len() - 1 - index) as i64);
        let letter = date.format("%a").to_string().chars().next().unwrap_or(' ').to_string();
        painter.text(Pos2::new(full.center().x, r.bottom() - 3.0), Align2::CENTER_CENTER, letter, title_font(9.5), if is_today { TEXT() } else { DIM() });
        x += bar_w + gap;
    }
}

fn capitalised(text: &str) -> String {
    let mut chars = text.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// "5m 14s", "1h 02m" or "12s".
fn eta_short(job: &Download) -> Option<String> {
    if job.bytes_per_second <= 0.0 {
        return None;
    }
    let total = job.total?;
    let s = (total.saturating_sub(job.received) as f64 / job.bytes_per_second).ceil() as u64;
    Some(match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m {:02}s", s / 60, s % 60),
        _ => format!("{}h {:02}m", s / 3600, s / 60 % 60),
    })
}

fn paint_text_font(ui: &egui::Ui, x: f32, y: f32, text: &str, font: FontId, color: Color32, end: f32) {
    let mut job = egui::text::LayoutJob::simple_singleline(text.into(), font, color);
    job.wrap.max_width = (end - x).max(0.0);
    job.wrap.max_rows = 1;
    let galley = ui.painter().layout_job(job);
    ui.painter().galley(Pos2::new(x, y - galley.size().y * 0.5), galley, color);
}

fn right_text(painter: &egui::Painter, right: f32, y: f32, text: &str, color: Color32) {
    painter.text(Pos2::new(right, y), Align2::RIGHT_CENTER, text, FontId::proportional(12.0), color);
}

/// A rounded status badge with a dot: tinted fill, hairline border and label.
/// `anchor` is the left-centre point, or the right-centre one when `from_right`.
fn status_pill(painter: &egui::Painter, anchor: Pos2, label: &str, tone: Color32, from_right: bool) {
    let ink = if tone == CYAN() { ON_NAV() } else { tone };
    let galley = painter.layout_no_wrap(label.into(), title_font(11.0), ink);
    let size = vec2(galley.size().x + 26.0, 22.0);
    let left = if from_right { anchor.x - size.x } else { anchor.x };
    let pill = Rect::from_min_size(Pos2::new(left, anchor.y - size.y / 2.0), size);
    painter.rect_filled(pill, 11, tone_bg(tone));
    painter.rect_stroke(pill, 11, Stroke::new(1.0_f32, if tone == CYAN() { PRIMARY() } else { BORDER() }), StrokeKind::Inside);
    painter.circle_filled(Pos2::new(pill.left() + 11.0, pill.center().y), 3.0, tone);
    painter.galley(Pos2::new(pill.left() + 18.0, pill.center().y - galley.size().y / 2.0), galley, ink);
}

/// The platform's logo as a texture for the sidebar.
fn load_logo(context: &egui::Context) -> egui::TextureHandle {
    #[cfg(target_os = "macos")]
    let bytes = include_bytes!("../assets/byteboost-macos-64.png");
    #[cfg(not(target_os = "macos"))]
    let bytes = include_bytes!("../assets/byteboost-64.png");
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .map(|picture| {
            let picture = picture.into_rgba8();
            egui::ColorImage::from_rgba_unmultiplied([picture.width() as usize, picture.height() as usize], picture.as_raw())
        })
        .unwrap_or_else(|_| egui::ColorImage::new([1, 1], Color32::TRANSPARENT));
    context.load_texture("byteboost-logo", image, egui::TextureOptions::LINEAR)
}

/// The table's IDM-style progress bar: one cell per connection, sized by its share of the
/// file and filled as far as that connection has got. Without connection details the bar
/// shows eight equal cells filling in order.
fn cell_bar(painter: &egui::Painter, track: Rect, job: &Download, segments: &[Segment], progress: f32) {
    painter.rect_filled(track, 4, HIGHEST());
    let inner = track.shrink(2.0);
    let tone = if job.state == State::Queued { MUTED() } else { bar_tone(job.state) };
    let gap = 2.0;
    let total = job.total.unwrap_or(0);
    let cells: Vec<(f32, f32)> = if job.state != State::Complete && total > 0 && segments.len() > 1 {
        segments
            .iter()
            .map(|s| {
                let length = s.length().unwrap_or(total.saturating_sub(s.start)).max(1);
                (length as f32 / total as f32, (s.received as f32 / length as f32).clamp(0.0, 1.0))
            })
            .collect()
    } else {
        let p = if job.state == State::Complete { 1.0 } else { progress };
        (0..8).map(|i| (1.0 / 8.0, (p * 8.0 - i as f32).clamp(0.0, 1.0))).collect()
    };
    let usable = inner.width() - gap * (cells.len().saturating_sub(1)) as f32;
    let mut x = inner.left();
    for (share, fill) in cells {
        let w = (usable * share).max(1.0);
        let cell = Rect::from_min_size(Pos2::new(x, inner.top()), vec2(w, inner.height()));
        painter.rect_filled(cell, 0, CARD());
        if fill > 0.0 {
            painter.rect_filled(cell.with_max_x(cell.left() + w * fill), 0, tone);
        }
        x += w + gap;
    }
}

/// The details panel's segment map: each connection's range, done part in deep teal and
/// the part being written right now in bright teal.
fn segment_map(painter: &egui::Painter, map: Rect, job: &Download, segments: &[Segment]) {
    painter.rect_filled(map, 6, PANEL());
    painter.rect_stroke(map, 6, Stroke::new(1.0_f32, LINE()), StrokeKind::Inside);
    let inner = map.shrink(2.0);
    let total = job.total.unwrap_or(0);
    if job.state == State::Complete || segments.is_empty() || total == 0 {
        let p = if job.state == State::Complete { 1.0 } else if total > 0 { job.received as f32 / total as f32 } else { 0.0 };
        painter.rect_filled(inner, 4, CHIP());
        if p > 0.0 {
            painter.rect_filled(inner.with_max_x(inner.left() + inner.width() * p.clamp(0.0, 1.0)), 4, PRIMARY());
        }
        return;
    }
    let scale = inner.width() / total as f32;
    for s in segments {
        let length = s.length().unwrap_or(total.saturating_sub(s.start)).max(1);
        let x0 = inner.left() + s.start as f32 * scale;
        let w = (length as f32 * scale - 2.0).max(1.0);
        let cell = Rect::from_min_size(Pos2::new(x0, inner.top()), vec2(w, inner.height()));
        painter.rect_filled(cell, 0, CHIP());
        let done = (s.received as f32 / length as f32).clamp(0.0, 1.0) * w;
        if done > 0.0 {
            painter.rect_filled(cell.with_max_x(cell.left() + done), 0, PRIMARY());
            if matches!(s.link, Link::Receiving | Link::Connecting) && done < w {
                let head = Rect::from_min_max(Pos2::new((cell.left() + done - 6.0).max(cell.left()), cell.top()), Pos2::new(cell.left() + done, cell.bottom()));
                painter.rect_filled(head, 0, CYAN());
            }
        }
    }
}

fn bar_tone(state: State) -> Color32 {
    match state {
        State::Downloading => ACCENT(),
        State::Queued => if light() { Color32::from_rgb(100, 116, 139) } else { Color32::from_rgb(148, 163, 184) },
        State::Paused | State::Pausing => WARN(),
        State::Complete => GOOD(),
        State::Failed => BAD(),
    }
}

/// One line on whether YouTube links can be downloaded, and what to install if not.
fn video_tools_status(tools: &crate::video::Tools) -> (Color32, String) {
    match (&tools.ytdlp, &tools.ffmpeg) {
        (None, _) if crate::ytdlp_setup::AVAILABLE => (
            WARN(),
            "Ready to set up: ByteBoost gets yt-dlp by itself with your first video (about 24 MB, once).".into(),
        ),
        (None, _) => (BAD(), format!("Needs yt-dlp. Install it with: {}", crate::video::yt_dlp_install_hint())),
        (Some(_), None) => (
            WARN(),
            if cfg!(windows) { "Uses yt-dlp. ffmpeg was not found, so HD videos fall back to a lower-quality single file (winget install ffmpeg)." } else if cfg!(target_os = "macos") { "Uses yt-dlp. ffmpeg was not found, so HD videos fall back to a lower-quality single file (brew install ffmpeg)." } else { "Uses yt-dlp. ffmpeg was not found, so HD videos fall back to a lower-quality single file (sudo apt install ffmpeg)." }.into(),
        ),
        (Some(_), Some(_)) if tools.deno.is_none() => (
            WARN(),
            if cfg!(windows) { "Ready for Instagram, Pinterest, streams and most sites. YouTube also needs Deno: winget install DenoLand.Deno" } else if cfg!(target_os = "macos") { "Ready for Instagram, Pinterest, streams and most sites. YouTube also needs Deno: brew install deno" } else { "Ready for Instagram, Pinterest, streams and most sites. YouTube also needs Deno: curl -fsSL https://deno.land/install.sh | sh" }.into(),
        ),
        (Some(_), Some(_)) => (GOOD(), "Ready: ByteBoost uses yt-dlp, with ffmpeg joining HD video and audio.".into()),
    }
}

/// How to use a pasted folder address in the system's folder window.
const FOLDER_HINT: &str = if cfg!(target_os = "macos") {
    "In the folder window, press Cmd+Shift+G, paste it, press Enter, then click Select."
} else if cfg!(windows) {
    "In the folder window, paste it in the \"Folder\" box and click \"Select Folder\"."
} else {
    "In the folder window, press Ctrl+L, paste it and confirm."
};

/// The unpacked browser extension shipped next to ByteBoost (or in the source tree).
fn extension_folder() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let beside = exe.parent()?.join("extension");
    if beside.join("manifest.json").is_file() {
        return Some(beside);
    }
    // Where linux/install.sh puts it: ~/.local/bin/byteboost -> ~/.local/lib/byteboost/extension.
    let shared = exe.parent()?.parent()?.join("lib").join("byteboost").join("extension");
    if shared.join("manifest.json").is_file() {
        return Some(shared);
    }
    // Inside a Mac app: ByteBoost.app/Contents/MacOS/byteboost -> Contents/Resources/extension.
    let bundled = exe.parent()?.parent()?.join("Resources").join("extension");
    if bundled.join("manifest.json").is_file() {
        return Some(bundled);
    }
    exe.ancestors()
        .map(|dir| dir.join("extension"))
        .find(|dir| dir.join("manifest.json").is_file())
}

fn open_path(path: &Path) -> std::io::Result<()> {
    if !path.exists() {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "The item may have been moved."));
    }
    let opener = if cfg!(target_os = "windows") {
        "explorer.exe"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(opener).arg(path).spawn()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The palette is app-wide, so UI tests take turns instead of running together.
    static UI_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

    fn ui_lock() -> std::sync::MutexGuard<'static, ()> {
        UI_LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Runs the UI off-screen and returns the dialog's height after each frame.
    fn dialog_heights(dialog: Dialog, frames: usize) -> Vec<f32> {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        desktop.seed_demo();
        desktop.dialog = Some(dialog);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1030.0, 690.0));
        (0..frames)
            .map(|_| {
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let _ = context.run(input, |context| desktop.draw(context));
                context
                    .memory(|memory| memory.area_rect(egui::Id::new("dialog")))
                    .map_or(0.0, |rect| rect.height())
            })
            .collect()
    }

    #[test]
    fn dialogs_keep_a_compact_stable_height() {
        for (name, dialog) in [
            ("remove", Dialog::Remove(vec![9000], false)),
            ("remove several", Dialog::Remove(vec![9001, 9002, 9003], false)),
            ("queue", Dialog::Queue(String::new(), None)),
        ] {
            let heights = dialog_heights(dialog, 12);
            println!("{name}: {heights:?}");
            let last = *heights.last().unwrap();
            assert!(last > 40.0 && last < 320.0, "{name} dialog is {last}px tall");
            assert_eq!(heights[heights.len() - 2], last, "{name} dialog keeps growing");
        }
    }

    #[test]
    fn the_browser_dialog_keeps_its_height_and_fits() {
        for opened in [None, Some(i64::MAX)] {
            let mut form = BrowserDialog::new();
            form.folder = Some("extension".into());
            form.opened = opened;
            let heights = dialog_heights(Dialog::Browser(form), 12);
            println!("browser dialog, opened {opened:?}: {}px", heights[11]);
            assert_eq!(heights[10], heights[11], "the dialog keeps growing");
            assert!(heights[11] > 80.0 && heights[11] < 480.0, "the dialog is {}px tall", heights[11]);
        }
    }

    fn add_dialog() -> AddDialog {
        AddDialog {
            links: "https://example.com/a.bin".into(),
            folder: "C:\\Downloads".into(),
            error: None,
            focus: false,
            queue: 0,
            advanced: true,
            queue_only: false,
            rename: String::new(),
            connections: 0,
            user_agent: String::new(),
            referer: String::new(),
            cookie: String::new(),
            headers: String::new(),
            quality: String::new(),
            duplicates: Vec::new(),
            allow_duplicates: false,
            mirrors: String::new(),
            limit_kib: 0,
            priority: 0,
        }
    }

    #[test]
    fn youtube_links_get_a_quality_choice_and_a_steady_dialog() {
        let mut dialog = add_dialog();
        dialog.links = "https://www.youtube.com/watch?v=dQw4w9WgXcQ".into();
        dialog.quality = "720".into();
        let heights = dialog_heights(Dialog::Add(dialog), 8);
        let plain = dialog_heights(Dialog::Add(add_dialog()), 8);
        assert!(heights.windows(2).skip(2).all(|w| (w[0] - w[1]).abs() < 0.5), "{heights:?}");
        assert!(heights.last().unwrap() > plain.last().unwrap(), "the quality row is shown for YouTube links");
    }

    #[test]
    fn an_update_waits_for_downloads_and_an_open_form() {
        let _turn = ui_lock();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&egui::Context::default(), Some(storage.path().to_path_buf()));
        desktop.seed_demo();
        for job in &mut desktop.manager.library.downloads {
            job.state = State::Complete;
        }
        assert!(desktop.nothing_to_do());
        desktop.dialog = Some(Dialog::Add(add_dialog()));
        assert!(!desktop.nothing_to_do());
        desktop.dialog = None;
        desktop.manager.library.downloads[0].state = State::Downloading;
        assert!(!desktop.nothing_to_do());
    }

    #[test]
    fn many_long_links_do_not_make_the_form_taller() {
        let mut dialog = add_dialog();
        dialog.links = vec![format!("https://example.com/photo.jpg?key={}", "a1B2".repeat(150)); 10].join("\n");
        let long = dialog_heights(Dialog::Add(dialog), 8);
        let short = dialog_heights(Dialog::Add(add_dialog()), 8);
        assert_eq!(long.last(), short.last());
    }

    #[test]
    fn new_dialogs_and_settings_tabs_stay_stable() {
        let add = dialog_heights(Dialog::Add(add_dialog()), 12);
        assert_eq!(add[10], add[11], "New Task dialog keeps growing");
        assert!(add[11] < 640.0, "New Task dialog is {}px tall", add[11]);
        let schedule = dialog_heights(Dialog::Schedule(ScheduleDialog { queue: 0, schedule: Schedule::default(), error: None }), 12);
        assert_eq!(schedule[10], schedule[11], "Queue Schedule dialog keeps growing");
        assert!(schedule[11] > 40.0 && schedule[11] < 560.0, "Queue Schedule is {}px", schedule[11]);
    }

    #[test]
    fn every_settings_section_fits_the_smallest_window() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        desktop.manager.library.settings.limit_schedule.enabled = true;
        for (index, (section, ..)) in SECTIONS.into_iter().enumerate() {
            assert_eq!(section as usize, index, "SECTIONS is in the order of Section");
            desktop.open_settings(section);
            // The second frame shows what the first one made wider.
            for width in [775.0, 775.0, 1700.0] {
                let input = egui::RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 545.0))), ..Default::default() };
                let output = context.run(input, |context| desktop.draw(context));
                for shape in output.shapes {
                    if let egui::Shape::Rect(card) = &shape.shape {
                        let right = card.rect.right();
                        assert!(card.rect.left() < 425.0 || card.rect.top() < 70.0 || right <= width - 20.0, "{section:?}: a box ends at {right} of {width}");
                    }
                    if let egui::Shape::Text(text) = shape.shape {
                        let right = text.visual_bounding_rect().right();
                        assert!(text.galley.text().is_empty() || right <= width, "{section:?}: \"{}\" ends at {right} of {width}", text.galley.text());
                    }
                }
            }
        }
    }

    #[test]
    fn a_click_switches_a_setting_and_a_menu_entry_opens() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1030.0, 690.0));
        let frame = |desktop: &mut Desktop, events: Vec<egui::Event>| context.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |context| desktop.draw(context));
        let click = |desktop: &mut Desktop, label: &str| {
            frame(desktop, vec![]);
            let output = frame(desktop, vec![]);
            let at = output.shapes.iter().rev().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text.visual_bounding_rect().center()),
                _ => None,
            });
            let pos = at.unwrap_or_else(|| panic!("no \"{label}\" on the page"));
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(desktop, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(desktop, vec![button(false)]);
            frame(desktop, vec![]);
        };
        desktop.open_settings(Section::General);
        for wanted in [false, true] {
            click(&mut desktop, "Fill New Task with a link copied to the clipboard");
            assert_eq!(desktop.manager.library.settings.clipboard, wanted);
        }
        click(&mut desktop, "Scheduler");
        assert_eq!(desktop.section, Section::Scheduler);
        click(&mut desktop, "Change");
        assert!(matches!(desktop.dialog, Some(Dialog::Schedule(_))));
        desktop.dialog = None;
        click(&mut desktop, "Appearance");
        click(&mut desktop, "Light");
        assert_eq!(desktop.manager.library.settings.theme, "light");
        click(&mut desktop, "Queues");
        assert!(desktop.page == Page::Queues && desktop.settings.is_none());
    }

    #[test]
    fn ticked_downloads_can_be_changed_together() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        desktop.seed_demo();
        desktop.set_page("downloads");
        desktop.selected.clear();
        // The smallest window the app allows.
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(775.0, 545.0));
        let frame = |desktop: &mut Desktop, events: Vec<egui::Event>| context.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |context| desktop.draw(context));
        let find = |desktop: &mut Desktop, label: &str| {
            frame(desktop, vec![]);
            frame(desktop, vec![]).shapes.iter().rev().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text() == label => Some(text.visual_bounding_rect()),
                _ => None,
            })
        };
        let click = |desktop: &mut Desktop, pos: Pos2| {
            let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
            frame(desktop, vec![egui::Event::PointerMoved(pos), button(true)]);
            frame(desktop, vec![button(false)]);
            frame(desktop, vec![]);
        };
        assert!(find(&mut desktop, "Resume").is_none());
        // The box left of the column titles ticks every row.
        let name = find(&mut desktop, "Name").unwrap();
        click(&mut desktop, Pos2::new(name.left() - 30.0, name.center().y));
        let all = desktop.manager.library.downloads.len();
        assert_eq!(desktop.selected.len(), all);
        assert!(find(&mut desktop, "Name").is_none(), "the actions replace the titles");
        let more = find(&mut desktop, "More").unwrap();
        let clear = find(&mut desktop, "Clear").unwrap();
        assert!(more.right() + 12.0 < clear.left() && clear.right() < screen.right(), "the buttons fit: {more:?} {clear:?}");
        click(&mut desktop, more.center());
        let priority = find(&mut desktop, "Priority").unwrap();
        click(&mut desktop, priority.center());
        let high = find(&mut desktop, "High").unwrap();
        click(&mut desktop, high.center());
        let raised = desktop.manager.library.downloads.iter().filter(|j| j.options.priority == 1).count();
        assert_eq!(raised, desktop.manager.library.downloads.iter().filter(|j| j.state != State::Complete).count());
        let remove = find(&mut desktop, "Remove…").unwrap();
        click(&mut desktop, remove.center());
        assert!(matches!(&desktop.dialog, Some(Dialog::Remove(ids, false)) if ids.len() > 1 && ids.len() < all), "running downloads stay");
        let confirm = find(&mut desktop, "Remove").unwrap();
        click(&mut desktop, confirm.center());
        assert!(desktop.dialog.is_none());
        assert!(desktop.manager.library.downloads.iter().all(|j| j.state.active()));
        let clear = find(&mut desktop, "Clear").unwrap();
        click(&mut desktop, clear.center());
        assert!(desktop.selected.is_empty() && find(&mut desktop, "Name").is_some());
    }

    #[test]
    fn the_empty_page_offers_the_next_step() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        // Reading the real clipboard has no place in a test.
        desktop.manager.library.settings.clipboard = false;
        desktop.set_page("downloads");
        for (width, height) in [(775.0, 545.0), (1700.0, 1000.0)] {
            for activity in [false, true] {
                desktop.show_activity = activity;
                let screen = Rect::from_min_size(Pos2::ZERO, vec2(width, height));
                let frame = |desktop: &mut Desktop, events: Vec<egui::Event>| context.run(egui::RawInput { screen_rect: Some(screen), events, ..Default::default() }, |context| desktop.draw(context));
                let find = |desktop: &mut Desktop, label: &str| {
                    frame(desktop, vec![]);
                    frame(desktop, vec![]).shapes.iter().rev().find_map(|shape| match &shape.shape {
                        egui::Shape::Text(text) if text.galley.text() == label => Some(text.visual_bounding_rect().center()),
                        _ => None,
                    })
                };
                let click = |desktop: &mut Desktop, label: &str| {
                    let pos = find(desktop, label).unwrap_or_else(|| panic!("no \"{label}\" at {width} x {height}"));
                    let button = |pressed| egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: Default::default() };
                    frame(desktop, vec![egui::Event::PointerMoved(pos), button(true)]);
                    frame(desktop, vec![button(false)]);
                };
                click(&mut desktop, "New download");
                assert!(matches!(desktop.dialog.take(), Some(Dialog::Add(_))));
                desktop.search = "nothing like this".into();
                click(&mut desktop, "Clear search");
                assert!(desktop.search.is_empty());
                desktop.filter = Filter::Completed;
                click(&mut desktop, "Show all downloads");
                assert!(desktop.filter == Filter::All);
            }
        }
    }

    #[test]
    fn settings_save_themselves_but_keep_the_old_value_of_a_bad_address() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        let folder = desktop.manager.library.settings.folder.clone();
        let draw = |desktop: &mut Desktop| {
            let _ = context.run(egui::RawInput::default(), |context| desktop.draw(context));
        };
        desktop.open_settings(Section::General);
        draw(&mut desktop);
        let form = desktop.settings.as_mut().unwrap();
        assert!(form.saved.is_none(), "opening the page changes nothing");
        form.value.notify = false;
        form.folder = "not a full path".into();
        form.proxy = "ftp://nothing".into();
        // An update check finishing meanwhile must not be undone.
        desktop.manager.library.settings.last_update_check = 77;
        draw(&mut desktop);
        let settings = &desktop.manager.library.settings;
        assert!(!settings.notify);
        assert_eq!((settings.folder.clone(), settings.proxy.as_str(), settings.last_update_check), (folder, "", 77));
        let form = desktop.settings.as_mut().unwrap();
        assert!(form.folder_error.is_some() && form.proxy_error.is_some());
        let place = storage.path().join("Videos");
        form.folder = format!("  {} ", place.display());
        desktop.page = Page::Downloads;
        draw(&mut desktop);
        assert!(desktop.settings.is_none(), "leaving the page saves and closes it");
        assert_eq!(desktop.manager.library.settings.folder, place);
    }

    #[test]
    fn every_page_draws_with_tasks_events_and_history() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        desktop.seed_demo();
        let library = &mut desktop.manager.library;
        for (index, day) in ["2026-01-05", "2026-06-10", "2026-11-20"].into_iter().enumerate() {
            library.daily.insert(day.into(), (index as u64 + 1) * 50_000_000);
        }
        library.events.push(Event { at: crate::model::now_ms(), task: 9002, name: "annual-report-2026.pdf".into(), ok: true, message: "Download complete".into() });
        library.events.push(Event { at: crate::model::now_ms(), task: 9005, name: "vacation-photos.zip".into(), ok: false, message: "Server returned HTTP 403.".into() });
        desktop.visible = [true; 9];
        desktop.inspector = true;
        desktop.sort = Some((1, false));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1030.0, 690.0));
        for page in ["dashboard", "downloads", "queues", "notifications", "settings"] {
            desktop.set_page(page);
            for _ in 0..3 {
                let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
                let _ = context.run(input, |context| desktop.draw(context));
            }
        }
        assert_eq!(desktop.seen_events, 2, "opening Notifications marks events as seen");
        let toast = desktop.toast.as_ref().map(|(event, _)| event.name.clone());
        assert_eq!(toast.as_deref(), Some("vacation-photos.zip"), "a new event pops up as a toast");
        let sizes: Vec<u64> = desktop.shown().iter().map(|j| j.total.unwrap_or(j.received)).collect();
        assert!(sizes.windows(2).all(|w| w[0] >= w[1]), "sorted by size, largest first");
    }

    #[test]
    fn light_theme_draws_every_page_with_readable_text() {
        let _turn = ui_lock();
        let context = egui::Context::default();
        let storage = tempfile::tempdir().unwrap();
        let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
        desktop.seed_demo();
        desktop.manager.library.settings.theme = "light".into();
        desktop.inspector = true;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1030.0, 690.0));
        for page in ["dashboard", "downloads", "queues", "notifications", "settings"] {
            desktop.set_page(page);
            let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
            let _ = context.run(input, |context| desktop.draw(context));
            assert!(light(), "the light palette is active");
            assert!(!context.style().visuals.dark_mode, "egui widgets use light visuals");
        }
        let luminance = |c: Color32| 0.2126 * c.r() as f32 + 0.7152 * c.g() as f32 + 0.0722 * c.b() as f32;
        assert!(luminance(PANEL()) - luminance(TEXT()) > 180.0, "text stands out on the panel");
        assert!(luminance(PANEL()) - luminance(MUTED()) > 90.0, "muted text is still readable");
        desktop.manager.library.settings.theme = "dark".into();
        let input = egui::RawInput { screen_rect: Some(screen), ..Default::default() };
        let _ = context.run(input, |context| desktop.draw(context));
        assert!(!light(), "switching back restores the dark palette");
    }

    /// Draws every page into PNG files without opening a window:
    /// PARCEL_PREVIEW=<folder> cargo test render_preview -- --ignored
    #[test]
    #[ignore]
    fn render_preview() {
        let _turn = ui_lock();
        let out = PathBuf::from(std::env::var("PARCEL_PREVIEW").unwrap());
        for (theme, page, size) in [
            ("dark", "downloads", vec2(1400.0, 690.0)),
            ("light", "downloads", vec2(1400.0, 690.0)),
            ("dark", "downloads-small", vec2(1030.0, 690.0)),
            ("dark", "downloads-bulk", vec2(775.0, 545.0)),
            ("dark", "downloads-empty", vec2(1400.0, 800.0)),
            ("light", "downloads-empty", vec2(1030.0, 690.0)),
            ("dark", "downloads-empty-connected", vec2(775.0, 545.0)),
            ("dark", "downloads-empty-filter", vec2(1030.0, 690.0)),
            ("light", "downloads-bulk", vec2(1030.0, 690.0)),
            ("dark", "dialog-remove-bulk", vec2(1030.0, 690.0)),
            ("dark", "activity", vec2(1030.0, 690.0)),
            ("light", "activity", vec2(1030.0, 690.0)),
            ("dark", "queues", vec2(1030.0, 690.0)),
            ("dark", "notifications", vec2(1030.0, 690.0)),
            ("dark", "settings", vec2(1700.0, 1000.0)),
            ("dark", "settings-general", vec2(1030.0, 690.0)),
            ("light", "settings-general", vec2(1030.0, 690.0)),
            ("dark", "settings-appearance", vec2(1030.0, 690.0)),
            ("dark", "settings-downloads", vec2(775.0, 1000.0)),
            ("light", "settings-downloads", vec2(1030.0, 690.0)),
            ("dark", "settings-network", vec2(1030.0, 690.0)),
            ("dark", "settings-browser", vec2(1030.0, 690.0)),
            ("dark", "settings-video", vec2(1030.0, 690.0)),
            ("dark", "settings-scheduler", vec2(1030.0, 690.0)),
            ("dark", "settings-updates", vec2(1030.0, 690.0)),
            ("dark", "settings-about", vec2(1030.0, 690.0)),
            ("dark", "dialog-grabber", vec2(1030.0, 760.0)),
            ("dark", "dialog-checksum", vec2(1030.0, 690.0)),
            ("dark", "dialog-phone", vec2(1030.0, 690.0)),
            ("dark", "dialog-schedule", vec2(1030.0, 760.0)),
            ("dark", "dialog-browser", vec2(1030.0, 690.0)),
            ("light", "dialog-browser", vec2(1030.0, 690.0)),
            ("dark", "dialog-duplicate", vec2(1030.0, 760.0)),
            ("dark", "dialog-advanced", vec2(1030.0, 760.0)),
        ] {
            // PARCEL_ONLY=settings draws only the pages whose name has "settings" in it.
            if std::env::var("PARCEL_ONLY").is_ok_and(|only| !page.contains(&only)) {
                continue;
            }
            set_light(false);
            let context = egui::Context::default();
            let storage = tempfile::tempdir().unwrap();
            let mut desktop = Desktop::new(&context, Some(storage.path().to_path_buf()));
            desktop.seed_demo();
            desktop.manager.library.settings.theme = theme.into();
            desktop.manager.library.settings.limit_schedule.enabled = page == "settings-downloads";
            desktop.updates.app = Some(Ok(None));
            desktop.updates.tools = Some(Ok("yt-dlp is up to date".into()));
            desktop.inspector = true;
            desktop.set_page(page.trim_end_matches("-small").trim_end_matches("-bulk"));
            if page.contains("-empty") {
                desktop.set_page("downloads");
                desktop.manager.library.downloads.clear();
                if page.ends_with("-connected") {
                    desktop.manager.library.extension_in.insert("Chrome".into());
                }
                if page.ends_with("-filter") {
                    desktop.filter = Filter::Completed;
                }
            }
            if page.ends_with("-bulk") {
                desktop.inspector = false;
                desktop.selected = [9000, 9001, 9002, 9003].into();
                desktop.ticked = true;
            }
            let complete = desktop.manager.library.downloads.iter().find(|j| j.state == State::Complete).map(|j| j.id).unwrap_or(0);
            desktop.dialog = match page {
                "dialog-grabber" => Some(Dialog::Grabber(GrabberDialog {
                    url: "https://example.com/wallpapers".into(),
                    depth: 1,
                    scan: None,
                    results: ["mountains.jpg", "ocean.jpg", "city-night.png", "trailer.mp4", "catalogue.pdf", "pack.zip"]
                        .iter()
                        .enumerate()
                        .map(|(i, name)| {
                            let url = url::Url::parse(&format!("https://example.com/files/{name}")).unwrap();
                            (crate::grabber::Found { kind: crate::grabber::Kind::of(&url), url: url.to_string(), page: "https://example.com/wallpapers".into() }, i != 4)
                        })
                        .collect(),
                    filter: String::new(),
                    error: None,
                    scanned: true,
                })),
                "dialog-checksum" => {
                    let path = storage.path().join("annual-report-2026.pdf");
                    std::fs::write(&path, b"sample").unwrap();
                    if let Some(job) = desktop.manager.library.downloads.iter_mut().find(|j| j.id == complete) {
                        job.saved_file = Some(path);
                    }
                    Some(Dialog::Checksum(ChecksumDialog {
                        id: complete,
                        input: "d41d8cd98f00b204e9800998ecf8427e".into(),
                        running: None,
                        result: Some((crate::checksum::Algorithm::Md5, "d41d8cd98f00b204e9800998ecf8427e".into(), Some("d41d8cd98f00b204e9800998ecf8427e".into()))),
                        error: None,
                    }))
                }
                "dialog-phone" => {
                    desktop.manager.library.settings.paired_phones.push(crate::model::PairedPhone { device: "Pixel 9".into(), key_hash: "x".into(), added: crate::model::now_ms() });
                    Some(Dialog::Phone)
                }
                "dialog-browser" => {
                    let mut form = BrowserDialog::new();
                    form.folder = Some(r"C:\Users\You\AppData\Local\Programs\ByteBoost\extension".into());
                    desktop.manager.library.extension_in.insert("Brave".into());
                    if theme == "light" {
                        form.opened = Some(i64::MAX);
                        form.copied = Some(Copied::Page);
                    }
                    Some(Dialog::Browser(form))
                }
                "dialog-remove-bulk" => Some(Dialog::Remove(vec![9001, 9002, 9003], false)),
                "dialog-schedule" => {
                    desktop.open_schedule(0);
                    desktop.dialog.take()
                }
                "dialog-advanced" => {
                    desktop.new_download();
                    if let Some(Dialog::Add(form)) = &mut desktop.dialog {
                        form.links = "https://mirror-a.example.com/ubuntu-24.04-desktop-amd64.iso".into();
                        form.mirrors = "https://mirror-b.example.org/ubuntu-24.04-desktop-amd64.iso\nhttps://mirror-c.example.net/ubuntu-24.04-desktop-amd64.iso".into();
                        form.limit_kib = 2048;
                        form.priority = 1;
                        form.advanced = true;
                    }
                    desktop.dialog.take()
                }
                "dialog-duplicate" => {
                    desktop.new_download();
                    if let Some(Dialog::Add(form)) = &mut desktop.dialog {
                        form.links = "https://files.example.com/reports/annual-report-2026.pdf".into();
                        form.duplicates = vec![complete];
                    }
                    desktop.dialog.take()
                }
                _ => None,
            };
            let jobs = desktop.manager.library.downloads.clone();
            for job in jobs.iter().filter(|j| j.state != State::Complete && j.received > 0) {
                let total = job.total.unwrap();
                let share = total / 8;
                let done = job.received as f64 / total as f64;
                let segments = (0..8u64)
                    .map(|i| Segment {
                        start: i * share,
                        end: if i == 7 { total - 1 } else { (i + 1) * share - 1 },
                        received: (share as f64 * (done + 0.25 * ((i as f64) * 2.1).sin()).clamp(0.02, 1.0)) as u64,
                        link: if job.state == State::Downloading { Link::Receiving } else { Link::Disconnected },
                        note: String::new(),
                    })
                    .collect();
                desktop.segment_cache.insert(job.id, (Instant::now() + Duration::from_secs(600), segments));
            }
            let mut textures: HashMap<egui::TextureId, egui::ColorImage> = HashMap::new();
            let mut last = None;
            for frame in 0..6 {
                // Let time pass between frames so fade-in animations finish.
                let input = egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, size)),
                    time: Some(frame as f64 * 0.5),
                    ..Default::default()
                };
                let output = context.run(input, |context| desktop.draw(context));
                for (id, delta) in &output.textures_delta.set {
                    let (width, height, pixels): (usize, usize, Vec<Color32>) = match &delta.image {
                        egui::ImageData::Font(font) => (font.size[0], font.size[1], font.srgba_pixels(None).collect()),
                        egui::ImageData::Color(image) => (image.size[0], image.size[1], image.pixels.clone()),
                    };
                    match delta.pos {
                        None => {
                            textures.insert(*id, egui::ColorImage { size: [width, height], pixels });
                        }
                        Some([x, y]) => {
                            let atlas = textures.get_mut(id).unwrap();
                            let stride = atlas.size[0];
                            for row in 0..height {
                                for col in 0..width {
                                    atlas.pixels[(y + row) * stride + x + col] = pixels[row * width + col];
                                }
                            }
                        }
                    }
                }
                last = Some(output);
            }
            let output = last.unwrap();
            let (w, h) = (size.x as usize, size.y as usize);
            let mut canvas = vec![[0.0f32; 3]; w * h];
            for item in context.tessellate(output.shapes, 1.0) {
                let egui::epaint::Primitive::Mesh(mesh) = item.primitive else { continue };
                let clip = item.clip_rect;
                let Some(atlas) = textures.get(&mesh.texture_id) else { continue };
                for tri in mesh.indices.chunks(3) {
                    let v = [0, 1, 2].map(|k| mesh.vertices[tri[k] as usize]);
                    let edge = |a: Pos2, b: Pos2, p: Pos2| (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
                    let area = edge(v[0].pos, v[1].pos, v[2].pos);
                    if area.abs() < 1e-6 {
                        continue;
                    }
                    let min_x = v.iter().map(|v| v.pos.x).fold(f32::MAX, f32::min).max(clip.left()).max(0.0) as usize;
                    let min_y = v.iter().map(|v| v.pos.y).fold(f32::MAX, f32::min).max(clip.top()).max(0.0) as usize;
                    let max_x = v.iter().map(|v| v.pos.x).fold(f32::MIN, f32::max).min(clip.right()).max(0.0).ceil() as usize;
                    let max_y = v.iter().map(|v| v.pos.y).fold(f32::MIN, f32::max).min(clip.bottom()).max(0.0).ceil() as usize;
                    for y in min_y..max_y.min(h) {
                        for x in min_x..max_x.min(w) {
                            let p = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
                            if !clip.contains(p) {
                                continue;
                            }
                            let bary = [
                                edge(v[1].pos, v[2].pos, p) / area,
                                edge(v[2].pos, v[0].pos, p) / area,
                                edge(v[0].pos, v[1].pos, p) / area,
                            ];
                            // Half-open edges so neighbouring triangles do not both cover a pixel.
                            let inside = (0..3).all(|k| {
                                let (a, b) = (v[(k + 1) % 3].pos, v[(k + 2) % 3].pos);
                                let (dx, dy) = if area > 0.0 { (b.x - a.x, b.y - a.y) } else { (a.x - b.x, a.y - b.y) };
                                bary[k] > 0.0 || (bary[k] == 0.0 && (dy < 0.0 || (dy == 0.0 && dx > 0.0)))
                            });
                            if !inside {
                                continue;
                            }
                            let mix = |f: fn(&egui::epaint::Vertex) -> f32| (0..3).map(|k| bary[k] * f(&v[k])).sum::<f32>();
                            let (aw, ah) = (atlas.size[0], atlas.size[1]);
                            let u = ((mix(|v| v.uv.x) * aw as f32) as usize).min(aw - 1);
                            let t = ((mix(|v| v.uv.y) * ah as f32) as usize).min(ah - 1);
                            let texel = atlas.pixels[t * aw + u].to_array().map(|c| c as f32 / 255.0);
                            let color = [
                                mix(|v| v.color.r() as f32) * texel[0],
                                mix(|v| v.color.g() as f32) * texel[1],
                                mix(|v| v.color.b() as f32) * texel[2],
                            ];
                            let alpha = mix(|v| v.color.a() as f32) / 255.0 * texel[3];
                            let pixel = &mut canvas[y * w + x];
                            for k in 0..3 {
                                pixel[k] = color[k] + pixel[k] * (1.0 - alpha);
                            }
                        }
                    }
                }
            }
            let bytes: Vec<u8> = canvas.iter().flat_map(|p| p.map(|c| c.clamp(0.0, 255.0) as u8)).collect();
            image::save_buffer(out.join(format!("{page}-{theme}.png")), &bytes, w as u32, h as u32, image::ColorType::Rgb8).unwrap();
        }
        set_light(false);
    }
}
