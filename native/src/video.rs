//! Video sites and streams through yt-dlp: YouTube, Instagram, Pinterest, TikTok and more,
//! plus HLS (.m3u8) and DASH (.mpd) streams caught on any site, the way 1DM and IDM do.
//!
//! These sites hide or scramble their video addresses and change how often, so Parcel hands
//! the links to yt-dlp (https://github.com/yt-dlp/yt-dlp), which is kept up to date for
//! exactly that, and ffmpeg joins stream pieces into one file. Parcel runs it in the
//! background, reads its progress, and treats the result like any other download.

use crate::model::Download;
use crate::transfer::{Progress, TransferError};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::Ordering::Relaxed;
use std::sync::{mpsc, Arc};
use std::time::Duration;

/// Quality choices offered for video links: (setting value, label).
pub const QUALITIES: [(&str, &str); 6] = [
    ("", "Best available"),
    ("2160", "Up to 4K"),
    ("1080", "Up to 1080p"),
    ("720", "Up to 720p"),
    ("480", "Up to 480p"),
    ("audio", "Audio only"),
];

/// Where a video download's tools are; ffmpeg joins HD video and audio into one file.
#[derive(Clone, Debug, Default)]
pub struct Tools {
    pub ytdlp: Option<PathBuf>,
    pub ffmpeg: Option<PathBuf>,
    /// A JavaScript runtime yt-dlp needs for YouTube's player checks.
    pub deno: Option<PathBuf>,
}

/// The site a link belongs to when yt-dlp should fetch it ("YouTube", "Instagram"…,
/// or "Stream" for an HLS/DASH playlist), or None for an ordinary file link.
pub fn site(link: &str) -> Option<&'static str> {
    let url = url::Url::parse(link).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str().unwrap_or("").to_ascii_lowercase();
    let host = host.trim_start_matches("www.").trim_start_matches("m.");
    let path = url.path();
    let segments: Vec<&str> = path.split('/').filter(|part| !part.is_empty()).collect();
    let after = |prefixes: &[&str]| prefixes.iter().any(|prefix| path.len() > prefix.len() && path.starts_with(prefix));
    let found = match host {
        "youtu.be" => !segments.is_empty(),
        "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => {
            (path == "/watch" && url.query_pairs().any(|(key, value)| key == "v" && !value.is_empty()))
                || after(&["/shorts/", "/live/", "/embed/"])
        }
        "instagram.com" => after(&["/p/", "/reel/", "/reels/", "/tv/", "/stories/"]),
        "pin.it" => !segments.is_empty(),
        _ if host.contains("pinterest.") => after(&["/pin/"]),
        "tiktok.com" => path.contains("/video/") || path.contains("/photo/"),
        "vm.tiktok.com" | "vt.tiktok.com" | "fb.watch" | "v.redd.it" | "clips.twitch.tv" | "dai.ly" => !segments.is_empty(),
        "facebook.com" => path == "/watch" || after(&["/reel/", "/watch/"]) || path.contains("/videos/"),
        "x.com" | "twitter.com" | "mobile.twitter.com" => path.contains("/status/"),
        "vimeo.com" | "player.vimeo.com" => segments.iter().any(|part| part.chars().all(|c| c.is_ascii_digit())),
        "dailymotion.com" => after(&["/video/"]),
        "reddit.com" | "old.reddit.com" => path.contains("/comments/"),
        "twitch.tv" => after(&["/videos/"]) || path.contains("/clip/"),
        "soundcloud.com" => segments.len() >= 2,
        _ => false,
    };
    if found {
        return Some(match host {
            "youtu.be" | "youtube.com" | "music.youtube.com" | "youtube-nocookie.com" => "YouTube",
            "instagram.com" => "Instagram",
            "pin.it" => "Pinterest",
            _ if host.contains("pinterest.") => "Pinterest",
            "tiktok.com" | "vm.tiktok.com" | "vt.tiktok.com" => "TikTok",
            "facebook.com" | "fb.watch" => "Facebook",
            "x.com" | "twitter.com" | "mobile.twitter.com" => "X",
            "vimeo.com" | "player.vimeo.com" => "Vimeo",
            "dailymotion.com" | "dai.ly" => "Dailymotion",
            "reddit.com" | "old.reddit.com" | "v.redd.it" => "Reddit",
            "twitch.tv" | "clips.twitch.tv" => "Twitch",
            _ => "SoundCloud",
        });
    }
    let lower = path.to_ascii_lowercase();
    (lower.ends_with(".m3u8") || lower.ends_with(".mpd")).then_some("Stream")
}

/// Whether yt-dlp should fetch this link instead of Parcel's own downloader.
pub fn is_video_page(link: &str) -> bool {
    site(link).is_some()
}

/// A readable placeholder name until yt-dlp reports the real title.
pub fn placeholder_name(link: &str) -> String {
    let site = site(link).unwrap_or("Video");
    if site == "Stream" {
        return "Video stream".into();
    }
    let id = url::Url::parse(link).ok().and_then(|url| {
        url.query_pairs()
            .find(|(key, _)| key == "v")
            .map(|(_, value)| value.into_owned())
            .or_else(|| url.path_segments().and_then(|parts| parts.filter(|part| !part.is_empty()).next_back().map(str::to_owned)))
    });
    match id {
        Some(id) => format!("{site} video {id}"),
        None => format!("{site} video"),
    }
}

/// The site's cookies in the Netscape file format yt-dlp reads, scoped to the link's site.
pub fn cookie_file(link: &str, header: &str) -> Option<String> {
    let host = url::Url::parse(link).ok()?.host_str()?.to_ascii_lowercase();
    let parts: Vec<&str> = host.split('.').collect();
    // Use the site's main domain (instagram.com for www.instagram.com) so sign-in cookies apply.
    let domain = if parts.len() >= 2 { parts[parts.len() - 2..].join(".") } else { host.clone() };
    let lines: Vec<String> = header
        .split(';')
        .filter_map(|pair| pair.split_once('='))
        .map(|(name, value)| (name.trim(), value.trim()))
        .filter(|(name, _)| !name.is_empty() && !name.contains(['\t', '\n', '\r']))
        .map(|(name, value)| format!(".{domain}\tTRUE\t/\tTRUE\t0\t{name}\t{value}"))
        .collect();
    (!lines.is_empty()).then(|| format!("# Netscape HTTP Cookie File\n{}\n", lines.join("\n")))
}

/// Finds yt-dlp and ffmpeg: next to Parcel, on PATH, or where winget installs them
/// (winget's PATH change only reaches programs started after the install).
pub fn find_tools() -> Tools {
    Tools { ytdlp: find("yt-dlp"), ffmpeg: find("ffmpeg"), deno: find("deno") }
}

/// The tools for a download that is starting; fetches yt-dlp first if it's missing and
/// this system allows it.
pub fn ready_tools(proxy: &str, progress: &Progress) -> Result<Tools, TransferError> {
    let mut tools = find_tools();
    if tools.ytdlp.is_none() && crate::ytdlp_setup::AVAILABLE {
        tools.ytdlp = Some(crate::ytdlp_setup::install(proxy, progress)?);
    }
    Ok(tools)
}

pub fn find(name: &str) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    let mut places: Vec<PathBuf> = Vec::new();
    if let Some(dir) = std::env::current_exe().ok().and_then(|exe| exe.parent().map(Path::to_path_buf)) {
        places.push(dir.join("tools"));
        places.push(dir);
    }
    if let Some(path) = std::env::var_os("PATH") {
        places.extend(std::env::split_paths(&path));
    }
    // Apps opened from the Dock or app menu don't get the shell's PATH, so also look where
    // Homebrew, pipx and Deno put programs.
    if !cfg!(windows) {
        places.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/snap/bin"].map(PathBuf::from));
        if let Some(home) = std::env::var_os("HOME").map(PathBuf::from) {
            places.push(home.join(".local").join("bin"));
            places.push(home.join(".deno").join("bin"));
        }
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        let winget = local.join("Microsoft").join("WinGet");
        places.push(winget.join("Links"));
        // Portable packages keep the program a level or two inside their package folder.
        if let Ok(packages) = std::fs::read_dir(winget.join("Packages")) {
            for package in packages.flatten().map(|entry| entry.path()) {
                places.push(package.clone());
                if let Ok(inner) = std::fs::read_dir(&package) {
                    for dir in inner.flatten().map(|entry| entry.path()).filter(|path| path.is_dir()) {
                        places.push(dir.join("bin"));
                        places.push(dir);
                    }
                }
            }
        }
    }
    // Last, so a copy the person installed is preferred over the one ByteBoost fetched.
    places.push(crate::ytdlp_setup::folder());
    places.into_iter().map(|dir| dir.join(&file)).find(|path| path.is_file())
}

/// yt-dlp's format selection for a quality choice.
pub fn format_for(quality: &str, can_merge: bool) -> String {
    match (quality, can_merge) {
        ("audio", _) => "ba[ext=m4a]/ba/b".into(),
        ("", true) => "bv*+ba/b".into(),
        ("", false) => "b".into(),
        (height, true) => format!("bv*[height<={height}]+ba/b[height<={height}]/b"),
        (height, false) => format!("b[height<={height}]/b"),
    }
}

/// The arguments Parcel runs yt-dlp with.
pub fn arguments(job: &Download, tools: &Tools, limit_kib: u64, proxy: &str, cookies: Option<&Path>) -> Vec<String> {
    let quality = job.options.quality.trim();
    let mut args: Vec<String> = [
        "--newline",
        "--no-colors",
        "--no-playlist",
        "--windows-filenames",
        "--no-mtime",
        "--no-simulate",
        "--continue",
        "--progress",
        "--progress-template",
        "download:PARCEL %(progress.downloaded_bytes)s %(progress.total_bytes)s %(progress.total_bytes_estimate)s %(info.format_id)s",
        "--print",
        "after_move:PARCELFILE %(filepath)s",
    ]
    .map(String::from)
    .into();
    // A name chosen in New Task or sent by the extension (the page title for streams).
    let named = job.name.trim() != placeholder_name(&job.url) && !job.name.trim().is_empty();
    let chosen = Path::new(job.name.trim())
        .file_stem()
        .and_then(|stem| stem.to_str())
        // `%` would start a yt-dlp field; the rest are not allowed in Windows file names.
        .map(|stem| stem.replace(['%', '/', '\\', ':', '*', '?', '"', '<', '>', '|'], " ").trim().to_owned())
        .filter(|stem| named && !stem.is_empty());
    let template = match chosen {
        Some(stem) => format!("{stem}.%(ext)s"),
        None => "%(title).150B [%(id)s].%(ext)s".into(),
    };
    args.extend(["-o".into(), template]);
    if let Some(cookies) = cookies {
        args.extend(["--cookies".into(), cookies.display().to_string()]);
    }
    if !job.options.referer.trim().is_empty() {
        args.extend(["--referer".into(), job.options.referer.trim().into()]);
    }
    if !job.options.user_agent.trim().is_empty() {
        args.extend(["--user-agent".into(), job.options.user_agent.trim().into()]);
    }
    args.extend(["-P".into(), job.folder.display().to_string()]);
    args.extend(["-f".into(), format_for(quality, tools.ffmpeg.is_some())]);
    if let Some(ffmpeg) = &tools.ffmpeg {
        args.extend(["--ffmpeg-location".into(), ffmpeg.display().to_string()]);
        if quality != "audio" {
            args.extend(["--merge-output-format".into(), "mp4/mkv".into()]);
        }
    }
    if quality != "audio" {
        // At the same resolution prefer MP4 (H.264/AAC), which plays everywhere, over WebM/AV1.
        args.extend(["-S".into(), "res,vcodec:h264,acodec:aac,ext:mp4:m4a".into()]);
    }
    if let Some(deno) = &tools.deno {
        args.extend(["--js-runtimes".into(), format!("deno:{}", deno.display())]);
    }
    if limit_kib > 0 {
        args.extend(["-r".into(), format!("{limit_kib}K")]);
    }
    if !proxy.trim().is_empty() {
        args.extend(["--proxy".into(), proxy.trim().into()]);
    }
    args.push("--".into());
    args.push(job.url.clone());
    args
}

/// Running byte counts across the separate video and audio streams yt-dlp fetches.
#[derive(Default)]
pub struct Tally {
    streams: BTreeMap<String, (u64, u64)>,
}

impl Tally {
    /// Reads one line of output; returns (received, total) after a progress line.
    pub fn line(&mut self, line: &str) -> Option<(u64, Option<u64>)> {
        let rest = line.trim().strip_prefix("PARCEL ")?;
        let mut parts = rest.split_whitespace();
        let number = |text: Option<&str>| text.and_then(|text| text.parse::<f64>().ok()).map(|value| value as u64);
        let done = number(parts.next());
        let exact = number(parts.next());
        let estimate = number(parts.next());
        let stream = parts.next().unwrap_or("?").to_owned();
        let entry = self.streams.entry(stream).or_default();
        if let Some(done) = done {
            entry.0 = done;
        }
        if let Some(total) = exact.or(estimate) {
            entry.1 = total;
        }
        entry.1 = entry.1.max(entry.0);
        let received = self.streams.values().map(|(done, _)| done).sum();
        let total: u64 = self.streams.values().map(|(_, total)| total).sum();
        Some((received, (total > 0).then_some(total)))
    }
}

/// Sorts yt-dlp's error into "try again later" or "retrying will not help".
pub fn classify(message: &str) -> TransferError {
    let text = message.trim().trim_start_matches("ERROR:").trim();
    let text = if text.is_empty() { "yt-dlp stopped without saying why." } else { text };
    let lower = text.to_ascii_lowercase();
    let sign_in = ["login required", "log in", "sign in", "cookies", "rate-limit", "empty media response", "private"]
        .iter()
        .any(|word| lower.contains(word));
    let permanent = [
        "unavailable", "members-only", "members only", "copyright", "drm", "not available in your country",
        "has been removed", "unsupported url", "is not a valid url", "requested format is not available",
        "no video formats", "age",
    ];
    if sign_in {
        TransferError::Rejected(format!(
            "{text} Sign in to the site in your browser, then send the video from the ByteBoost extension so ByteBoost can use your sign-in."
        ))
    } else if permanent.iter().any(|word| lower.contains(word)) {
        TransferError::Rejected(text.to_owned())
    } else {
        TransferError::Failed(text.to_owned())
    }
}

/// The supported install suggestion for the running desktop platform.
pub fn yt_dlp_install_hint() -> &'static str {
    if cfg!(target_os = "macos") {
        "brew install yt-dlp"
    } else if cfg!(target_os = "windows") {
        "winget install yt-dlp"
    } else {
        "pipx install yt-dlp"
    }
}

/// Downloads one video with yt-dlp, reporting progress until it finishes or is paused.
pub fn run(job: &Download, tools: &Tools, limit_kib: u64, proxy: &str, progress: Arc<Progress>) -> Result<PathBuf, TransferError> {
    let Some(ytdlp) = &tools.ytdlp else {
        return Err(TransferError::Rejected(format!(
            "Video downloads need yt-dlp. Install it with \"{}\", then retry this download.",
            yt_dlp_install_hint()
        )));
    };
    std::fs::create_dir_all(&job.folder)?;
    progress.resumable.store(true, Relaxed);
    // The browser's cookies go to yt-dlp in a private file that is removed when it finishes.
    let cookies = match cookie_file(&job.url, &job.options.cookie) {
        Some(text) => {
            let path = std::env::temp_dir().join(format!("parcel-cookies-{}-{}.txt", std::process::id(), job.id));
            std::fs::write(&path, text)?;
            Some(TempFile(path))
        }
        None => None,
    };
    let mut command = Command::new(ytdlp);
    command
        .args(arguments(job, tools, limit_kib, proxy, cookies.as_ref().map(|file| file.0.as_path())))
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUTF8", "1")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    let mut child = command
        .spawn()
        .map_err(|error| TransferError::Rejected(format!("Could not start yt-dlp ({}). {error}", ytdlp.display())))?;
    let lines = forward_lines(&mut child);
    let mut tally = Tally::default();
    let mut saved = None;
    let mut errors: Vec<String> = Vec::new();
    loop {
        if progress.cancelled.load(Relaxed) {
            let _ = child.kill();
            let _ = child.wait();
            return Err(TransferError::Paused);
        }
        match lines.recv_timeout(Duration::from_millis(150)) {
            Ok(line) => {
                if std::env::var_os("PARCEL_TRACE").is_some() {
                    eprintln!("yt-dlp> {line}");
                }
                if let Some((received, total)) = tally.line(&line) {
                    progress.received.store(received, Relaxed);
                    progress.fresh.store(received, Relaxed);
                    progress.set_total(total);
                } else if let Some(path) = line.trim().strip_prefix("PARCELFILE ") {
                    saved = Some(PathBuf::from(path.trim()));
                } else if line.starts_with("ERROR:") {
                    errors.push(line.trim().to_owned());
                }
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {
                if std::env::var_os("PARCEL_TRACE").is_some() {
                    eprintln!("(waiting; child exited: {:?})", child.try_wait());
                }
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
    let status = child.wait()?;
    match saved {
        Some(path) if status.success() && path.is_file() => {
            if let Ok(meta) = path.metadata() {
                progress.received.store(meta.len(), Relaxed);
                progress.set_total(Some(meta.len()));
            }
            Ok(path)
        }
        _ => Err(classify(errors.last().map(String::as_str).unwrap_or(""))),
    }
}

/// A file deleted when it goes out of scope.
struct TempFile(PathBuf);

impl Drop for TempFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Sends stdout and stderr lines to one channel; it disconnects when both close.
fn forward_lines(child: &mut Child) -> mpsc::Receiver<String> {
    let (sender, receiver) = mpsc::channel();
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
            for line in BufReader::new(reader).lines().map_while(Result::ok) {
                if sender.send(line).is_err() {
                    break;
                }
            }
        });
    }
    receiver
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Category, State, TaskOptions};

    #[test]
    fn recognises_single_youtube_videos() {
        for link in [
            "https://www.youtube.com/watch?v=dQw4w9WgXcQ",
            "https://m.youtube.com/watch?v=dQw4w9WgXcQ&t=30",
            "https://youtu.be/dQw4w9WgXcQ",
            "https://www.youtube.com/shorts/abcdEFGhijk",
            "https://www.youtube-nocookie.com/embed/abcdEFGhijk",
            "https://music.youtube.com/watch?v=abc",
        ] {
            assert!(is_video_page(link), "{link}");
        }
        for link in ["https://www.youtube.com/", "https://www.youtube.com/watch", "https://youtu.be/", "https://example.com/watch?v=x", "https://notyoutube.com/watch?v=x"] {
            assert!(!is_video_page(link), "{link}");
        }
        assert_eq!(placeholder_name("https://www.youtube.com/watch?v=dQw4w9WgXcQ"), "YouTube video dQw4w9WgXcQ");
        assert_eq!(placeholder_name("https://youtu.be/xyz"), "YouTube video xyz");
    }

    #[test]
    fn recognises_instagram_pinterest_other_sites_and_streams() {
        for (link, expected) in [
            ("https://www.instagram.com/reel/C1a2b3c4d5e/", "Instagram"),
            ("https://www.instagram.com/p/C1a2b3c4d5e/?img_index=1", "Instagram"),
            ("https://www.instagram.com/stories/someone/3311/", "Instagram"),
            ("https://www.pinterest.com/pin/123456789012345678/", "Pinterest"),
            ("https://in.pinterest.com/pin/123456789012345678/", "Pinterest"),
            ("https://pin.it/4AbCdEf", "Pinterest"),
            ("https://www.tiktok.com/@user/video/7300000000000000000", "TikTok"),
            ("https://x.com/user/status/1700000000000000000", "X"),
            ("https://www.facebook.com/reel/123456", "Facebook"),
            ("https://vimeo.com/76979871", "Vimeo"),
            ("https://www.reddit.com/r/videos/comments/abc/title/", "Reddit"),
            ("https://cdn.example.com/hls/master.m3u8?token=1", "Stream"),
            ("https://cdn.example.com/dash/manifest.mpd", "Stream"),
        ] {
            assert_eq!(site(link), Some(expected), "{link}");
        }
        for link in [
            "https://www.instagram.com/",
            "https://www.instagram.com/someone/",
            "https://www.pinterest.com/ideas/",
            "https://x.com/user",
            "https://example.com/file.mp4",
            "https://example.com/setup.exe",
        ] {
            assert_eq!(site(link), None, "{link}");
        }
        assert_eq!(placeholder_name("https://www.instagram.com/reel/C1a2b3c4d5e/"), "Instagram video C1a2b3c4d5e");
        assert_eq!(placeholder_name("https://cdn.example.com/hls/master.m3u8"), "Video stream");
    }

    #[test]
    fn writes_cookies_for_the_whole_site() {
        let file = cookie_file("https://www.instagram.com/reel/abc/", "sessionid=123%3Aabc; csrftoken=xyz; bad").unwrap();
        assert!(file.starts_with("# Netscape HTTP Cookie File\n"));
        assert!(file.contains(".instagram.com\tTRUE\t/\tTRUE\t0\tsessionid\t123%3Aabc"));
        assert!(file.contains("\tcsrftoken\txyz"));
        assert!(!file.contains("bad"));
        assert_eq!(cookie_file("https://www.instagram.com/reel/abc/", ""), None);
    }

    #[test]
    fn picks_formats_for_each_quality() {
        assert_eq!(format_for("", true), "bv*+ba/b");
        assert_eq!(format_for("720", true), "bv*[height<=720]+ba/b[height<=720]/b");
        assert_eq!(format_for("720", false), "b[height<=720]/b");
        assert_eq!(format_for("audio", true), "ba[ext=m4a]/ba/b");
    }

    #[test]
    fn adds_up_video_and_audio_streams() {
        let mut tally = Tally::default();
        assert_eq!(tally.line("[youtube] abc: Downloading webpage"), None);
        assert_eq!(tally.line("PARCEL 1000 4000 NA 137"), Some((1000, Some(4000))));
        assert_eq!(tally.line("PARCEL 4000 4000 NA 137"), Some((4000, Some(4000))));
        // The audio stream only has an estimate, with a decimal point.
        assert_eq!(tally.line("PARCEL 500 NA 1000.5 140"), Some((4500, Some(5000))));
        assert_eq!(tally.line("PARCEL NA NA NA 140"), Some((4500, Some(5000))));
    }

    #[test]
    fn sorts_errors_into_retryable_or_not() {
        assert!(matches!(classify("ERROR: [youtube] abc: Private video. Sign in if you've been granted access"), TransferError::Rejected(_)));
        let instagram = classify("ERROR: [Instagram] C1a: Requested content is not available, rate-limit reached or login required");
        assert!(matches!(&instagram, TransferError::Rejected(message) if message.contains("Sign in to the site in your browser")));
        assert!(matches!(classify("ERROR: [youtube] abc: Video unavailable"), TransferError::Rejected(_)));
        assert!(matches!(classify("ERROR: [youtube] BaW_jenozKc: This video is unavailable"), TransferError::Rejected(_)));
        assert!(matches!(classify("ERROR: unable to download video data: HTTP Error 503"), TransferError::Failed(_)));
        assert!(matches!(classify(""), TransferError::Failed(_)));
    }

    fn job(folder: &Path, quality: &str) -> Download {
        Download {
            id: 1,
            queue: 0,
            url: "https://www.youtube.com/watch?v=abc".into(),
            name: placeholder_name("https://www.youtube.com/watch?v=abc"),
            folder: folder.into(),
            category: Category::Media,
            state: State::Downloading,
            received: 0,
            total: None,
            note: String::new(),
            saved_file: None,
            bytes_per_second: 0.0,
            options: TaskOptions { quality: quality.into(), ..Default::default() },
            created: 0,
            finished: None,
            scan: None,
        }
    }

    #[test]
    fn builds_the_command_line() {
        let folder = PathBuf::from(r"C:\Videos");
        let with_ffmpeg = Tools { ytdlp: Some("yt-dlp".into()), ffmpeg: Some(r"C:\ff\ffmpeg.exe".into()), deno: Some(r"C:\d\deno.exe".into()) };
        let args = arguments(&job(&folder, "1080"), &with_ffmpeg, 512, "http://127.0.0.1:8080", None);
        let has = |pair: [&str; 2]| args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1]);
        assert!(has(["-P", r"C:\Videos"]));
        assert!(has(["-f", "bv*[height<=1080]+ba/b[height<=1080]/b"]));
        assert!(has(["--ffmpeg-location", r"C:\ff\ffmpeg.exe"]));
        assert!(has(["-r", "512K"]));
        assert!(has(["--proxy", "http://127.0.0.1:8080"]));
        assert!(has(["--js-runtimes", r"deno:C:\d\deno.exe"]));
        assert!(has(["-S", "res,vcodec:h264,acodec:aac,ext:mp4:m4a"]));
        assert_eq!(args[args.len() - 2..], ["--".to_owned(), "https://www.youtube.com/watch?v=abc".to_owned()]);
        let audio = arguments(&job(&folder, "audio"), &with_ffmpeg, 0, "", None);
        assert!(!audio.iter().any(|a| a == "--merge-output-format"));
        assert!(has_in(&audio, ["-o", "%(title).150B [%(id)s].%(ext)s"]));

        // A stream sent from a page: its title as the name, plus the page's referrer and sign-in.
        let mut stream = job(&folder, "");
        stream.url = "https://cdn.example.com/hls/master.m3u8".into();
        stream.name = "Cooking 100% easy: pasta.mp4".into();
        stream.options.referer = "https://example.com/watch/42".into();
        stream.options.user_agent = "Browser/1.0".into();
        let args = arguments(&stream, &with_ffmpeg, 0, "", Some(Path::new(r"C:\Temp\c.txt")));
        assert!(has_in(&args, ["-o", "Cooking 100  easy  pasta.%(ext)s"]));
        assert!(has_in(&args, ["--cookies", r"C:\Temp\c.txt"]));
        assert!(has_in(&args, ["--referer", "https://example.com/watch/42"]));
        assert!(has_in(&args, ["--user-agent", "Browser/1.0"]));
    }

    fn has_in(args: &[String], pair: [&str; 2]) -> bool {
        args.windows(2).any(|w| w[0] == pair[0] && w[1] == pair[1])
    }

    #[test]
    fn explains_how_to_get_ytdlp_when_missing() {
        let folder = tempfile::tempdir().unwrap();
        let error = run(&job(folder.path(), ""), &Tools::default(), 0, "", Arc::new(Progress::new())).unwrap_err();
        let expected = if cfg!(target_os = "macos") {
            "brew install yt-dlp"
        } else if cfg!(target_os = "windows") {
            "winget install yt-dlp"
        } else {
            "pipx install yt-dlp"
        };
        assert!(matches!(error, TransferError::Rejected(message) if message.contains(expected)));
    }

    /// Runs a stand-in for yt-dlp that prints progress for two streams and saves a file.
    #[cfg(windows)]
    #[test]
    fn runs_ytdlp_and_reports_progress() {
        let dir = tempfile::tempdir().unwrap();
        let output = dir.path().join("Talk [abc].mp4");
        std::fs::write(&output, vec![0u8; 3000]).unwrap();
        let fake = dir.path().join("fake-yt-dlp.cmd");
        std::fs::write(
            &fake,
            format!(
                "@echo off\r\necho [youtube] abc: Downloading webpage\r\necho PARCEL 1000 2000 NA 137\r\necho PARCEL 2000 2000 NA 137\r\necho PARCEL 1000 1000 NA 140\r\necho PARCELFILE {}\r\nexit /b 0\r\n",
                output.display()
            ),
        )
        .unwrap();
        let tools = Tools { ytdlp: Some(fake.clone()), ..Default::default() };
        let progress = Arc::new(Progress::new());
        let saved = run(&job(dir.path(), "720"), &tools, 0, "", progress.clone()).unwrap();
        assert_eq!(saved, output);
        assert_eq!(progress.received.load(Relaxed), 3000);
        assert_eq!(progress.total(), Some(3000));

        let failing = dir.path().join("failing-yt-dlp.cmd");
        std::fs::write(&failing, "@echo off\r\necho ERROR: [youtube] abc: Video unavailable 1>&2\r\nexit /b 1\r\n").unwrap();
        let tools = Tools { ytdlp: Some(failing), ..Default::default() };
        let error = run(&job(dir.path(), ""), &tools, 0, "", Arc::new(Progress::new())).unwrap_err();
        assert!(matches!(error, TransferError::Rejected(message) if message.contains("Video unavailable")), );
    }

    /// Downloads a real video through Parcel's yt-dlp path (needs the network and yt-dlp):
    /// PARCEL_REAL_URL=<link> PARCEL_REAL_DIR=<folder> [PARCEL_REAL_QUALITY=720] [PARCEL_REAL_PAUSE=1]
    /// cargo test real_download -- --ignored --nocapture
    #[test]
    #[ignore]
    fn real_download() {
        let url = std::env::var("PARCEL_REAL_URL").unwrap();
        let folder = PathBuf::from(std::env::var("PARCEL_REAL_DIR").unwrap());
        let mut task = job(&folder, &std::env::var("PARCEL_REAL_QUALITY").unwrap_or_default());
        task.url = url.clone();
        task.name = placeholder_name(&url);
        task.options.referer = std::env::var("PARCEL_REAL_REFERER").unwrap_or_default();
        let tools = ready_tools("", &Progress::new()).unwrap();
        println!("site: {:?}\ntools: {tools:?}", site(&url));
        let watch = |progress: Arc<Progress>, stop_after: Option<u64>, done: Arc<std::sync::atomic::AtomicBool>| {
            std::thread::spawn(move || loop {
                std::thread::sleep(Duration::from_millis(500));
                let received = progress.received.load(Relaxed);
                println!("  progress: {received} of {:?}", progress.total());
                if stop_after.is_some_and(|limit| received >= limit) {
                    progress.cancelled.store(true, Relaxed);
                }
                if progress.cancelled.load(Relaxed) || done.load(Relaxed) {
                    break;
                }
            })
        };
        if std::env::var_os("PARCEL_REAL_PAUSE").is_some() {
            let progress = Arc::new(Progress::new());
            let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let watcher = watch(progress.clone(), Some(2_000_000), done.clone());
            let first = run(&task, &tools, 0, "", progress.clone());
            done.store(true, Relaxed);
            watcher.join().unwrap();
            println!("paused: {first:?} at {} bytes", progress.received.load(Relaxed));
            assert!(matches!(first, Err(TransferError::Paused)));
        }
        let progress = Arc::new(Progress::new());
        let started = std::time::Instant::now();
        let done = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let watcher = watch(progress.clone(), None, done.clone());
        let outcome = run(&task, &tools, 0, "", progress.clone());
        done.store(true, Relaxed);
        let _ = watcher.join();
        println!("outcome after {:?}: {outcome:?}", started.elapsed());
        let path = outcome.unwrap();
        println!("saved {} bytes", path.metadata().unwrap().len());
    }
}
