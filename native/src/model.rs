use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const DEFAULT_CONNECTIONS: usize = 8;
pub const DEFAULT_SIMULTANEOUS: usize = 2;
pub const EVERY_DAY: u8 = 0x7f;
pub const SCHEDULE_ENABLED: bool = false;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum State {
    Queued,
    Downloading,
    Pausing,
    Paused,
    Complete,
    Failed,
}

impl State {
    pub fn label(self) -> &'static str {
        match self {
            Self::Queued => "Queued",
            Self::Downloading => "Downloading",
            Self::Pausing => "Pausing",
            Self::Paused => "Paused",
            Self::Complete => "Complete",
            Self::Failed => "Failed",
        }
    }

    pub fn active(self) -> bool {
        matches!(self, Self::Downloading | Self::Pausing)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Category {
    Documents,
    Media,
    Archives,
    Programs,
    Other,
}

impl Category {
    pub const ALL: [Self; 5] = [
        Self::Documents,
        Self::Media,
        Self::Archives,
        Self::Programs,
        Self::Other,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Documents => "Documents",
            Self::Media => "Media",
            Self::Archives => "Archives",
            Self::Programs => "Programs",
            Self::Other => "Other",
        }
    }

    pub fn from_name(name: &str) -> Self {
        let extension = Path::new(name)
            .extension()
            .and_then(|part| part.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        match extension.as_str() {
            "pdf" | "txt" | "doc" | "docx" | "xls" | "xlsx" | "csv" | "ppt" | "pptx" | "epub" => {
                Self::Documents
            }
            "mp3" | "mp4" | "m4a" | "mkv" | "wav" | "flac" | "webm" | "mov" | "png" | "jpg"
            | "jpeg" | "webp" | "gif" => Self::Media,
            "zip" | "7z" | "rar" | "gz" | "tar" | "xz" | "bz2" => Self::Archives,
            "exe" | "msi" | "apk" | "iso" | "msix" | "dmg" | "deb" => Self::Programs,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Download {
    pub id: u64,
    #[serde(default)]
    pub queue: u64,
    pub url: String,
    pub name: String,
    pub folder: PathBuf,
    pub category: Category,
    pub state: State,
    pub received: u64,
    pub total: Option<u64>,
    pub note: String,
    pub saved_file: Option<PathBuf>,
    #[serde(skip)]
    pub bytes_per_second: f64,
    #[serde(default)]
    pub options: TaskOptions,
    /// Unix milliseconds when the task was added.
    #[serde(default)]
    pub created: i64,
    /// Unix milliseconds when the task completed.
    #[serde(default)]
    pub finished: Option<i64>,
    /// The virus scan of the finished file, when one ran.
    #[serde(default)]
    pub scan: Option<ScanState>,
}

/// Windows Defender's verdict on a finished download.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum ScanState {
    Scanning,
    Clean,
    /// A threat was found; Windows Defender removes or quarantines the file.
    Threat(String),
    /// The scan couldn't run, with the reason.
    Skipped(String),
}

/// The lower of two speed limits in KiB/s, where 0 means no limit.
pub fn tighter_limit(a: u64, b: u64) -> u64 {
    match (a, b) {
        (0, other) | (other, 0) => other,
        (a, b) => a.min(b),
    }
}

/// Per-task request options from the New Task dialog's Advanced section.
#[derive(Clone, Default, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct TaskOptions {
    pub connections: Option<usize>,
    pub user_agent: String,
    pub referer: String,
    pub cookie: String,
    /// Extra request headers as (name, value) pairs.
    pub headers: Vec<(String, String)>,
    /// For YouTube links: "" (best), a height such as "1080", or "audio".
    pub quality: String,
    /// Other servers with the same file; its parts are spread across them.
    pub mirrors: Vec<String>,
    /// This download's own speed limit in KiB/s (0 = only the overall limit applies).
    pub limit_kib: u64,
    /// -1 low, 0 normal, 1 high: queues start higher-priority downloads first.
    pub priority: i8,
}

impl TaskOptions {
    /// Parses "Name: value" lines into headers, rejecting malformed ones.
    pub fn parse_headers(text: &str) -> Result<Vec<(String, String)>, String> {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(|line| {
                let (name, value) = line
                    .split_once(':')
                    .ok_or_else(|| format!("Write each header as Name: value ({line})."))?;
                let name = name.trim();
                if name.is_empty()
                    || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
                {
                    return Err(format!("\"{name}\" is not a valid header name."));
                }
                let value = value.trim();
                if value.chars().any(|c| c.is_control()) {
                    return Err(format!("The {name} header contains a control character."));
                }
                Ok((name.to_owned(), value.to_owned()))
            })
            .collect()
    }
}

/// A finished or failed download, shown as a toast and on the Notifications page.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Event {
    pub at: i64,
    pub task: u64,
    pub name: String,
    pub ok: bool,
    pub message: String,
}

/// The app version, taken from Cargo.toml so it is defined in one place.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The app's name everywhere it is shown. Change it here to rename the app.
pub const APP_NAME: &str = "ByteBoost";
/// The short form, for tight spots such as the extension button.
pub const APP_SHORT: &str = "ByteBoost";
pub const DEFAULT_USER_AGENT: &str = concat!("ByteBoost/", env!("CARGO_PKG_VERSION"));
/// User-Agents the app sent under earlier names; saved settings using them move to the new one.
pub const OLD_USER_AGENT_PREFIXES: [&str; 2] = ["ParcelDownloads/", "Grabbit/"];

/// User-Agent presets offered in settings and the New Task dialog.
pub const USER_AGENTS: [(&str, &str); 5] = [
    ("ByteBoost", DEFAULT_USER_AGENT),
    ("aria2", "aria2/1.37.0"),
    ("Chrome", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36"),
    ("Firefox", "Mozilla/5.0 (Windows NT 10.0; Win64; x64; rv:133.0) Gecko/20100101 Firefox/133.0"),
    ("Edge", "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.0.0"),
];

pub fn now_ms() -> i64 {
    chrono::Local::now().timestamp_millis()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Schedule {
    pub enabled: bool,
    pub days: u8,
    pub start: String,
    pub stop: bool,
    pub end: String,
    pub last_start: Option<i64>,
    pub last_stop: Option<i64>,
}

impl Default for Schedule {
    fn default() -> Self {
        Self {
            enabled: SCHEDULE_ENABLED,
            days: EVERY_DAY,
            start: "23:00".into(),
            stop: SCHEDULE_ENABLED,
            end: "07:30".into(),
            last_start: None,
            last_stop: None,
        }
    }
}

#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub folder: PathBuf,
    pub simultaneous: usize,
    pub connections: usize,
    pub limit_kib: u64,
    pub user_agent: String,
    /// Total attempts per download, including the first one.
    pub max_tries: u32,
    pub retry_wait_secs: u64,
    pub connect_timeout_secs: u64,
    pub read_timeout_secs: u64,
    /// HTTP proxy such as http://127.0.0.1:8080; empty means no proxy.
    pub proxy: String,
    /// Fill the New Task dialog with a link found on the clipboard.
    pub clipboard: bool,
    /// Sidebar colour name, as in Motrix's Appearance settings.
    pub sidebar: String,
    /// "light", "dark" or "system".
    pub theme: String,
    /// Show the New Task dialog for downloads the browser extension sends (like IDM);
    /// when off they start straight away.
    pub browser_dialog: bool,
    /// Closing the window keeps ByteBoost running by the clock (Windows).
    pub close_to_tray: bool,
    /// Whether the person has been told so.
    pub tray_explained: bool,
    /// Limit the speed only during set hours, such as working hours.
    pub limit_schedule: SpeedSchedule,
    /// Pop up a Windows notification (with a sound) when a download finishes or fails.
    pub notify: bool,
    pub notify_sound: bool,
    /// Let paired phones on the home network send links and control downloads.
    pub remote_enabled: bool,
    pub paired_phones: Vec<PairedPhone>,
    /// GitHub repository ("owner/name") whose releases update ByteBoost; empty means the official one.
    pub update_repo: String,
    /// Check for ByteBoost and yt-dlp updates once a week.
    pub auto_update: bool,
    pub last_update_check: i64,
    pub last_tools_check: i64,
    /// The version last installed automatically: announced once it runs, not tried twice.
    pub update_tried: String,
    /// Scan each finished download with Windows Defender.
    pub scan_downloads: bool,
}

/// A phone allowed to use the phone remote; only a hash of its key is kept.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug, Default)]
#[serde(default)]
pub struct PairedPhone {
    pub device: String,
    pub key_hash: String,
    pub added: i64,
}

/// A speed limit that applies only during a window of the day, on chosen days.
#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
#[serde(default)]
pub struct SpeedSchedule {
    pub enabled: bool,
    /// Bit per weekday, Monday first.
    pub days: u8,
    pub start: String,
    pub end: String,
    pub limit_kib: u64,
}

impl Default for SpeedSchedule {
    fn default() -> Self {
        Self { enabled: false, days: 0b0001_1111, start: "09:00".into(), end: "18:00".into(), limit_kib: 512 }
    }
}

impl SpeedSchedule {
    /// The limit in force at a local time, if the schedule is active then. Windows that
    /// cross midnight (22:00 to 06:00) count on the day they start.
    pub fn limit_at(&self, weekday_from_monday: u32, minute_of_day: u32) -> Option<u64> {
        if !self.enabled {
            return None;
        }
        let (start, end) = (crate::manager::minute(&self.start)?, crate::manager::minute(&self.end)?);
        let day_on = |day: u32| self.days & (1 << (day % 7)) != 0;
        let active = if start <= end {
            day_on(weekday_from_monday) && (start..end).contains(&minute_of_day)
        } else {
            (day_on(weekday_from_monday) && minute_of_day >= start) || (day_on(weekday_from_monday + 6) && minute_of_day < end)
        };
        active.then_some(self.limit_kib)
    }
}

/// A wait in plain words: "45 min", "3 h 12 min".
pub fn duration_words(seconds: u64) -> String {
    let minutes = seconds.div_ceil(60);
    match (minutes / 60, minutes % 60) {
        (0, m) => format!("{m} min"),
        (h, 0) => format!("{h} h"),
        (h, m) => format!("{h} h {m} min"),
    }
}

/// Two links count as the same download when they differ only in a #fragment or trailing slash.
pub fn same_link(a: &str, b: &str) -> bool {
    // MEGA keeps which file it is after the '#'.
    if let (Some(a), Some(b)) = (crate::mega::identity(a), crate::mega::identity(b)) {
        return a == b;
    }
    let norm = |link: &str| {
        let link = link.trim();
        let link = link.split('#').next().unwrap_or(link);
        link.trim_end_matches('/').to_ascii_lowercase()
    };
    norm(a) == norm(b)
}

/// Expands batch patterns, IDM style: `photo[001-200].jpg` gives 200 links (keeping the
/// zero padding), `[a-z]` letters, and `[0-100:10]` a step. Lines without a pattern pass through.
pub fn expand_pattern(line: &str) -> Result<Vec<String>, String> {
    const MAX: usize = 5000;
    let Some(open) = line.find('[') else { return Ok(vec![line.to_owned()]) };
    let Some(close) = line[open..].find(']').map(|i| open + i) else { return Ok(vec![line.to_owned()]) };
    let inside = &line[open + 1..close];
    let (range, step) = match inside.split_once(':') {
        Some((range, step)) => (range, step.trim().parse::<u64>().map_err(|_| format!("\"{inside}\" has a step that isn't a number."))?),
        None => (inside, 1),
    };
    let Some((from, to)) = range.split_once('-') else { return Ok(vec![line.to_owned()]) };
    let (from, to) = (from.trim(), to.trim());
    let (head, tail) = (&line[..open], &line[close + 1..]);
    let mut out = Vec::new();
    if let (Ok(a), Ok(b)) = (from.parse::<u64>(), to.parse::<u64>()) {
        if step == 0 {
            return Err("A step of 0 never ends.".into());
        }
        let width = if from.len() > 1 && from.starts_with('0') { from.len() } else { 0 };
        let (low, high) = (a.min(b), a.max(b));
        if (high - low) / step >= MAX as u64 {
            return Err(format!("[{inside}] would make more than {MAX} links."));
        }
        let mut n = low;
        while n <= high {
            let tails = expand_pattern(tail)?;
            for rest in tails {
                out.push(format!("{head}{n:0width$}{rest}"));
            }
            n += step;
        }
    } else if from.len() == 1 && to.len() == 1 && from.chars().all(|c| c.is_ascii_alphabetic()) && to.chars().all(|c| c.is_ascii_alphabetic()) {
        let (a, b) = (from.as_bytes()[0], to.as_bytes()[0]);
        for c in (a.min(b)..=a.max(b)).step_by(step.max(1) as usize) {
            for rest in expand_pattern(tail)? {
                out.push(format!("{head}{}{rest}", c as char));
            }
        }
    } else {
        return Ok(vec![line.to_owned()]);
    }
    if out.len() > MAX {
        return Err(format!("This pattern makes {} links; the most is {MAX}.", out.len()));
    }
    Ok(out)
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            folder: home_folder().join("Downloads"),
            simultaneous: DEFAULT_SIMULTANEOUS,
            connections: DEFAULT_CONNECTIONS,
            limit_kib: 0,
            user_agent: DEFAULT_USER_AGENT.into(),
            max_tries: 3,
            retry_wait_secs: 5,
            connect_timeout_secs: 12,
            read_timeout_secs: 20,
            proxy: String::new(),
            clipboard: true,
            sidebar: "cyan".into(),
            theme: "dark".into(),
            browser_dialog: true,
            close_to_tray: true,
            tray_explained: false,
            limit_schedule: SpeedSchedule::default(),
            notify: true,
            notify_sound: true,
            remote_enabled: false,
            paired_phones: Vec::new(),
            update_repo: String::new(),
            auto_update: true,
            last_update_check: 0,
            last_tools_check: 0,
            update_tried: String::new(),
            scan_downloads: true,
        }
    }
}

#[derive(Serialize, Deserialize)]
pub struct Queue {
    pub id: u64,
    pub name: String,
    pub schedule: Schedule,
}

fn default_queues() -> Vec<Queue> {
    vec![Queue {
        id: 0,
        name: "Main queue".into(),
        schedule: Schedule::default(),
    }]
}

#[derive(Serialize, Deserialize)]
pub struct Library {
    pub settings: Settings,
    pub downloads: Vec<Download>,
    pub next_id: u64,
    #[serde(default = "default_queues")]
    pub queues: Vec<Queue>,
    /// Bytes transferred per local day, keyed "YYYY-MM-DD".
    #[serde(default)]
    pub daily: std::collections::BTreeMap<String, u64>,
    #[serde(default)]
    pub events: Vec<Event>,
    /// Browsers the extension has connected from.
    #[serde(default)]
    pub extension_in: std::collections::BTreeSet<String>,
}

impl Default for Library {
    fn default() -> Self {
        Self {
            settings: Settings::default(),
            downloads: Vec::new(),
            next_id: 0,
            queues: default_queues(),
            daily: Default::default(),
            events: Vec::new(),
            extension_in: Default::default(),
        }
    }
}

impl Library {
    pub fn load(path: &Path) -> Result<Self, String> {
        let mut library: Self = match std::fs::read(path) {
            Ok(data) => serde_json::from_slice(&data).map_err(|error| error.to_string())?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => return Err(error.to_string()),
        };
        for job in &mut library.downloads {
            if job.state.active() {
                job.state = State::Paused;
                job.note = "Transfer interrupted. Resume to continue.".into();
            }
        }
        Ok(library)
    }

    pub fn save(&self, path: &Path) -> Result<(), Box<dyn std::error::Error>> {
        let parent = path.parent().ok_or("Missing library directory")?;
        std::fs::create_dir_all(parent)?;
        let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temporary, self)?;
        temporary.as_file().sync_all()?;
        temporary.persist(path)?;
        Ok(())
    }
}

fn home_folder() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .or_else(|| std::env::var_os("HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
}

/// Where the library lives. The app was called Parcel Downloads and then Grabbit IDM before;
/// an earlier folder is moved to the new name the first time, and kept in place if it can't be.
pub fn storage_folder() -> PathBuf {
    if cfg!(target_os = "macos") {
        return storage_in(&home_folder().join("Library").join("Application Support"));
    }
    let base = std::env::var_os("LOCALAPPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(PathBuf::from)
        .unwrap_or_else(|| home_folder().join(".local").join("share"));
    storage_in(&base)
}

fn storage_in(base: &Path) -> PathBuf {
    let current = base.join("ByteBoost");
    if current.exists() {
        return current;
    }
    for earlier in ["GrabbitIDM", "ParcelDownloads"].map(|name| base.join(name)) {
        if earlier.is_dir() {
            return if std::fs::rename(&earlier, &current).is_ok() { current } else { earlier };
        }
    }
    current
}

pub fn clean_name(input: &str) -> String {
    let mut name: String = input
        .chars()
        .map(|character| {
            if character.is_control() || "<>:\"/\\|?*".contains(character) {
                '_'
            } else {
                character
            }
        })
        .take(100)
        .collect();
    name = name.trim().trim_end_matches(['.', ' ']).to_owned();
    if name.is_empty() {
        return "download".into();
    }
    let base = name.split('.').next().unwrap_or("").to_ascii_uppercase();
    if matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (base.starts_with("COM") || base.starts_with("LPT"))
            && base.chars().count() == 4
            && base
                .chars()
                .last()
                .is_some_and(|character| "123456789¹²³".contains(character))
    {
        name.insert(0, '_');
    }
    name
}

pub fn file_name(url: &url::Url) -> String {
    let component = url
        .path_segments()
        .and_then(|mut segments| segments.next_back())
        .unwrap_or("");
    clean_name(&percent_encoding::percent_decode_str(component).decode_utf8_lossy())
}

pub fn blender_release_url(url: &url::Url) -> Option<url::Url> {
    if url.scheme() != "https"
        || !matches!(url.host_str(), Some("www.blender.org" | "blender.org"))
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    // Blender's download buttons open a landing page with the file path embedded in it.
    let path = url.path().strip_prefix("/download")?.trim_end_matches('/');
    let (release, filename) = path.strip_prefix("/release/Blender")?.split_once('/')?;
    if release.is_empty()
        || !release.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.')
        || !filename.starts_with("blender-")
        || !filename.contains('.')
        || filename.contains('/')
    {
        return None;
    }
    let mut direct = url.clone();
    direct.set_host(Some("download.blender.org")).ok()?;
    direct.set_path(path);
    direct.set_query(None);
    direct.set_fragment(None);
    Some(direct)
}

#[cfg(test)]
mod tests {
    #[test]
    fn expands_numbers_letters_and_steps() {
        assert_eq!(super::expand_pattern("a/[1-3].png").unwrap(), ["a/1.png", "a/2.png", "a/3.png"]);
        assert_eq!(super::expand_pattern("p[08-10]").unwrap(), ["p08", "p09", "p10"]);
        assert_eq!(super::expand_pattern("v[a-c]").unwrap(), ["va", "vb", "vc"]);
        assert_eq!(super::expand_pattern("x[0-20:10]").unwrap(), ["x0", "x10", "x20"]);
        assert_eq!(super::expand_pattern("s[1-2]e[1-2]").unwrap(), ["s1e1", "s1e2", "s2e1", "s2e2"]);
        assert_eq!(super::expand_pattern("plain[text]").unwrap(), ["plain[text]"]);
        assert!(super::expand_pattern("x[0-9:0]").is_err());
    }

    #[test]
    fn speed_schedule_covers_its_hours_and_overnight_windows() {
        let mut day = super::SpeedSchedule { enabled: true, days: 0b0001_1111, start: "09:00".into(), end: "18:00".into(), limit_kib: 500 };
        assert_eq!(day.limit_at(0, 9 * 60), Some(500)); // Monday 09:00
        assert_eq!(day.limit_at(0, 18 * 60), None); // ends at 18:00
        assert_eq!(day.limit_at(5, 12 * 60), None); // Saturday is off
        day.enabled = false;
        assert_eq!(day.limit_at(0, 12 * 60), None);
        let night = super::SpeedSchedule { enabled: true, days: 0b0000_0001, start: "22:00".into(), end: "06:00".into(), limit_kib: 100 };
        assert_eq!(night.limit_at(0, 23 * 60), Some(100)); // Monday night
        assert_eq!(night.limit_at(1, 5 * 60), Some(100)); // early Tuesday, still Monday's window
        assert_eq!(night.limit_at(1, 23 * 60), None); // Tuesday isn't selected
        assert!(super::same_link("https://a.com/f.zip#x", "https://a.com/f.zip"));
        assert!(!super::same_link("https://a.com/f.zip", "https://a.com/g.zip"));
    }

    #[test]
    fn moves_the_old_library_folder_to_the_new_name() {
        let base = tempfile::tempdir().unwrap();
        let old = base.path().join("ParcelDownloads");
        std::fs::create_dir_all(&old).unwrap();
        std::fs::write(old.join("library.json"), "{\"downloads\":[]}").unwrap();
        let folder = super::storage_in(base.path());
        assert_eq!(folder, base.path().join("ByteBoost"));
        assert!(folder.join("library.json").is_file(), "the library came along");
        assert!(!old.exists());
        // Once moved, an old folder that reappears is left alone and the new one is kept.
        std::fs::create_dir_all(&old).unwrap();
        assert_eq!(super::storage_in(base.path()), folder);
        assert!(old.exists() && folder.join("library.json").is_file());
        // A fresh install just uses the new folder.
        let fresh = tempfile::tempdir().unwrap();
        assert_eq!(super::storage_in(fresh.path()), fresh.path().join("ByteBoost"));
        // A library kept under the Grabbit IDM name moves too.
        let grabbit = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(grabbit.path().join("GrabbitIDM")).unwrap();
        std::fs::write(grabbit.path().join("GrabbitIDM").join("library.json"), "{}").unwrap();
        assert!(super::storage_in(grabbit.path()).join("library.json").is_file());
        assert!(!grabbit.path().join("GrabbitIDM").exists());
    }

    use super::*;

    #[test]
    fn resolves_blender_release_pages_to_their_official_files() {
        let page = url::Url::parse(
            "https://www.blender.org/download/release/Blender5.3/blender-5.3.0-windows-x64.msi/?source=website",
        )
        .unwrap();
        let direct = blender_release_url(&page).unwrap();
        assert_eq!(
            direct.as_str(),
            "https://download.blender.org/release/Blender5.3/blender-5.3.0-windows-x64.msi"
        );
        assert_eq!(file_name(&direct), "blender-5.3.0-windows-x64.msi");
        assert!(blender_release_url(&direct).is_none());

        for page in [
            "https://www.blender.org/download/",
            "https://www.blender.org/download/release/Blender5.3/",
            "https://example.com/download/release/Blender5.3/blender-5.3.0-windows-x64.msi/",
        ] {
            assert!(blender_release_url(&url::Url::parse(page).unwrap()).is_none());
        }
    }
}

pub fn bytes(value: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut scaled = value as f64;
    for unit in UNITS {
        if scaled < 1024.0 || unit == "TiB" {
            if unit == "B" {
                return format!("{value} B");
            }
            return format!("{scaled:.1} {unit}");
        }
        scaled /= 1024.0;
    }
    unreachable!()
}
