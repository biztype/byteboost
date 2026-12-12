//! Site grabber: reads a web page (and optionally pages it links to on the same site) and
//! lists the files it links to, sorted by kind, so they can be picked and downloaded.

use std::collections::{HashSet, VecDeque};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed};
use std::sync::Arc;
use std::time::Duration;
use url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Image,
    Video,
    Audio,
    Document,
    Archive,
    Program,
    Page,
    Other,
}

impl Kind {
    pub const FILES: [Kind; 7] = [Kind::Video, Kind::Audio, Kind::Image, Kind::Document, Kind::Archive, Kind::Program, Kind::Other];

    pub fn label(self) -> &'static str {
        match self {
            Self::Image => "Images",
            Self::Video => "Videos",
            Self::Audio => "Audio",
            Self::Document => "Documents",
            Self::Archive => "Archives",
            Self::Program => "Programs",
            Self::Page => "Pages",
            Self::Other => "Other files",
        }
    }

    /// What a link points at, from its file extension.
    pub fn of(url: &Url) -> Self {
        let last = url.path_segments().and_then(|mut parts| parts.next_back()).unwrap_or("");
        let extension = last.rsplit_once('.').map(|(_, ext)| ext.to_ascii_lowercase()).unwrap_or_default();
        match extension.as_str() {
            "jpg" | "jpeg" | "png" | "gif" | "webp" | "bmp" | "svg" | "tif" | "tiff" | "avif" | "heic" | "ico" => Self::Image,
            "mp4" | "m4v" | "webm" | "mkv" | "mov" | "avi" | "wmv" | "flv" | "mpg" | "mpeg" | "3gp" | "ts" => Self::Video,
            "mp3" | "m4a" | "aac" | "ogg" | "oga" | "opus" | "wav" | "flac" | "wma" => Self::Audio,
            "pdf" | "doc" | "docx" | "xls" | "xlsx" | "ppt" | "pptx" | "odt" | "ods" | "odp" | "txt" | "csv" | "epub" | "rtf" | "md" => Self::Document,
            "zip" | "rar" | "7z" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "zst" | "iso" | "img" | "cab" => Self::Archive,
            "exe" | "msi" | "msix" | "appx" | "apk" | "dmg" | "pkg" | "deb" | "rpm" | "appimage" | "jar" => Self::Program,
            "" | "html" | "htm" | "php" | "asp" | "aspx" | "jsp" | "shtml" | "cgi" => Self::Page,
            "css" | "js" | "json" | "xml" | "rss" | "woff" | "woff2" | "ttf" | "map" => Self::Other,
            _ => Self::Other,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Found {
    pub url: String,
    pub kind: Kind,
    /// The page it was found on, sent as the Referer when downloading.
    pub page: String,
}

/// Links in a page's HTML (href, src and srcset), resolved against the page's address.
pub fn links_in(html: &str, base: &Url) -> Vec<Url> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let lower = html.to_ascii_lowercase();
    for attribute in ["href", "src", "data-src", "srcset", "content"] {
        let pattern = format!("{attribute}=");
        let mut from = 0;
        while let Some(found) = lower[from..].find(&pattern) {
            let start = from + found + pattern.len();
            from = start;
            // The attribute name must stand alone ("src=" not "data-src=" when looking for src).
            let before = lower[..start - pattern.len()].chars().next_back().unwrap_or(' ');
            if before.is_ascii_alphanumeric() || before == '-' || before == '_' {
                continue;
            }
            let rest = &html[start..];
            let (value, _) = match rest.chars().next() {
                Some(quote @ ('"' | '\'')) => match rest[1..].find(quote) {
                    Some(end) => (&rest[1..1 + end], ()),
                    None => continue,
                },
                _ => (rest.split(|c: char| c.is_whitespace() || c == '>').next().unwrap_or(""), ()),
            };
            let candidates: Vec<&str> = if attribute == "srcset" {
                value.split(',').filter_map(|part| part.split_whitespace().next()).collect()
            } else {
                vec![value]
            };
            for candidate in candidates {
                let candidate = candidate.trim().replace("&amp;", "&");
                if candidate.is_empty() || candidate.starts_with('#') || candidate.starts_with("javascript:") || candidate.starts_with("mailto:") || candidate.starts_with("data:") {
                    continue;
                }
                if attribute == "content" && !candidate.contains('/') {
                    continue;
                }
                if let Ok(mut url) = base.join(&candidate) {
                    if !matches!(url.scheme(), "http" | "https") {
                        continue;
                    }
                    url.set_fragment(None);
                    if seen.insert(url.to_string()) {
                        out.push(url);
                    }
                }
            }
        }
    }
    out
}

/// Progress shared with the window while a scan runs.
#[derive(Default)]
pub struct Scan {
    pub pages: AtomicUsize,
    pub files: AtomicUsize,
    pub cancelled: AtomicBool,
}

/// Reads `start` and, up to `depth` levels, other pages on the same site; returns the files found.
pub fn crawl(start: &str, depth: u8, max_pages: usize, user_agent: &str, scan: &Arc<Scan>) -> Result<Vec<Found>, String> {
    let start = Url::parse(start.trim()).map_err(|_| "Enter a full web address, starting with https://".to_owned())?;
    if !matches!(start.scheme(), "http" | "https") {
        return Err("Enter a web address starting with http:// or https://".into());
    }
    let agent = ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(12))
        .timeout_read(Duration::from_secs(20))
        .user_agent(user_agent)
        .build();
    let host = start.host_str().unwrap_or("").to_owned();
    let mut queue = VecDeque::from([(start.clone(), 0u8)]);
    let mut visited = HashSet::new();
    let mut files = Vec::new();
    let mut seen_files = HashSet::new();
    let mut first_error = None;
    while let Some((page, level)) = queue.pop_front() {
        if scan.cancelled.load(Relaxed) || visited.len() >= max_pages {
            break;
        }
        if !visited.insert(page.to_string()) {
            continue;
        }
        let html = match agent.request_url("GET", &page).call() {
            Ok(response) if response.content_type().contains("html") => {
                let mut text = String::new();
                use std::io::Read;
                let _ = response.into_reader().take(8 * 1024 * 1024).read_to_string(&mut text);
                text
            }
            Ok(_) => continue,
            Err(error) => {
                first_error.get_or_insert_with(|| error.to_string());
                continue;
            }
        };
        scan.pages.fetch_add(1, Relaxed);
        for link in links_in(&html, &page) {
            let kind = Kind::of(&link);
            if kind == Kind::Page {
                if level < depth && link.host_str() == Some(host.as_str()) {
                    queue.push_back((link, level + 1));
                }
            } else if seen_files.insert(link.to_string()) {
                files.push(Found { url: link.to_string(), kind, page: page.to_string() });
                scan.files.fetch_add(1, Relaxed);
            }
        }
    }
    if files.is_empty() {
        if let Some(error) = first_error {
            return Err(format!("Couldn't read the page: {error}"));
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};

    #[test]
    fn finds_and_sorts_links_on_a_page() {
        let base = Url::parse("https://example.com/gallery/index.html").unwrap();
        let html = r##"<a href="photo1.jpg">1</a><img src='/img/photo2.PNG'><a href="https://cdn.example.net/v.mp4#t=3">v</a>
            <img data-src="lazy.webp"><img srcset="s.jpg 1x, l.jpg 2x"><a href="#top">top</a><a href="mailto:x@y.z">m</a>
            <a href="next.html">next</a><a href="report.pdf?dl=1&amp;x=2">pdf</a>"##;
        let links: Vec<String> = links_in(html, &base).iter().map(|u| u.to_string()).collect();
        assert!(links.contains(&"https://example.com/gallery/photo1.jpg".to_owned()));
        assert!(links.contains(&"https://example.com/img/photo2.PNG".to_owned()));
        assert!(links.contains(&"https://cdn.example.net/v.mp4".to_owned()));
        assert!(links.contains(&"https://example.com/gallery/lazy.webp".to_owned()));
        assert!(links.contains(&"https://example.com/gallery/l.jpg".to_owned()));
        assert!(links.contains(&"https://example.com/gallery/report.pdf?dl=1&x=2".to_owned()));
        assert!(!links.iter().any(|l| l.contains("mailto") || l.ends_with('#')));
        let kinds: Vec<Kind> = links_in(html, &base).iter().map(Kind::of).collect();
        assert!(kinds.contains(&Kind::Image) && kinds.contains(&Kind::Video) && kinds.contains(&Kind::Document) && kinds.contains(&Kind::Page));
    }

    #[test]
    fn follows_pages_on_the_same_site() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let mut stream = stream;
                let mut buffer = [0u8; 2048];
                let n = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..n]);
                let body = if request.starts_with("GET /two.html") {
                    r#"<a href="b.zip">b</a><a href="three.html">deeper</a>"#
                } else if request.starts_with("GET /three.html") {
                    r#"<a href="c.zip">c</a>"#
                } else {
                    r#"<a href="a.pdf">a</a><a href="two.html">two</a><a href="https://elsewhere.example/x.html">off-site</a>"#
                };
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let start = format!("http://{address}/");
        let scan = Arc::new(Scan::default());
        let one = crawl(&start, 0, 50, "test", &scan).unwrap();
        assert_eq!(one.iter().map(|f| f.url.rsplit('/').next().unwrap()).collect::<Vec<_>>(), ["a.pdf"]);
        let two = crawl(&start, 1, 50, "test", &scan).unwrap();
        let names: Vec<&str> = two.iter().map(|f| f.url.rsplit('/').next().unwrap()).collect();
        assert_eq!(names, ["a.pdf", "b.zip"]);
        assert_eq!(two[1].page, format!("http://{address}/two.html"));
        assert!(crawl("not a link", 0, 5, "test", &scan).is_err());
    }
}
