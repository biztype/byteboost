//! The browser bridge: a tiny HTTP endpoint on 127.0.0.1 that the Parcel browser
//! extension uses to hand over downloads, the way IDM's integration module does.
//!
//! Only requests sent by a browser extension are accepted (their `Origin` is a
//! `chrome-extension://` or `moz-extension://` address), so ordinary web pages
//! cannot push downloads into Parcel.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicI64, Ordering};
use std::collections::BTreeMap;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Mutex;
use std::time::Duration;

/// The port the extension looks for Parcel on.
pub const PORT: u16 = 52817;
const MAX_BODY: usize = 1024 * 1024;
const MAX_LINKS: usize = 500;

/// When a browser extension last reached the app (milliseconds; 0 = not since it started).
static LAST_SEEN: AtomicI64 = AtomicI64::new(0);

pub fn last_seen() -> i64 {
    LAST_SEEN.load(Ordering::Relaxed)
}

/// Browsers whose extension reached the app since it started, and when they last did.
static BROWSERS: Mutex<BTreeMap<&'static str, i64>> = Mutex::new(BTreeMap::new());

pub fn browsers() -> BTreeMap<&'static str, i64> {
    BROWSERS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone()
}

/// Downloads the extension caught, with what the browser knew about them.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct Handoff {
    pub urls: Vec<String>,
    /// File name the browser picked, used when a single link is sent.
    pub filename: String,
    /// File names for some of several links, by link.
    pub names: BTreeMap<String, String>,
    pub referrer: String,
    /// The site's cookies as a `Cookie` header value.
    pub cookies: String,
    pub user_agent: String,
    /// For YouTube links: "" (best), "1080", "720", "480" or "audio".
    pub quality: String,
}

#[derive(Serialize)]
struct Reply<'a> {
    ok: bool,
    app: &'a str,
    version: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

/// Starts listening in the background. Returns `None` if the port is taken,
/// for example by another copy of Parcel.
pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Option<Receiver<Handoff>> {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)).ok()?;
    Some(serve(listener, wake))
}

/// Serves requests from an already bound listener (tests use a random port).
pub fn serve(listener: TcpListener, wake: impl Fn() + Send + Sync + 'static) -> Receiver<Handoff> {
    let (sender, receiver) = mpsc::channel();
    let wake = std::sync::Arc::new(wake);
    std::thread::Builder::new()
        .name("browser-bridge".into())
        .spawn(move || {
            for stream in listener.incoming().flatten() {
                let sender = sender.clone();
                let wake = wake.clone();
                std::thread::spawn(move || {
                    if handle(stream, &sender).unwrap_or(false) {
                        wake();
                    }
                });
            }
        })
        .ok();
    receiver
}

/// Answers one request; returns true when a handoff was queued.
fn handle(stream: TcpStream, sender: &Sender<Handoff>) -> std::io::Result<bool> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    stream.set_write_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(&stream);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let (mut origin, mut length) = (String::new(), 0usize);
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            let value = value.trim();
            if name.eq_ignore_ascii_case("origin") {
                origin = value.to_owned();
            } else if name.eq_ignore_ascii_case("content-length") {
                length = value.parse().unwrap_or(usize::MAX);
            }
        }
    }
    let mut stream = &stream;
    if !from_extension(&origin) {
        respond(&mut stream, 403, "", Some(format!("Only the {} browser extension may talk to {}.", crate::model::APP_NAME, crate::model::APP_SHORT)))?;
        return Ok(false);
    }
    let now = crate::model::now_ms();
    LAST_SEEN.store(now, Ordering::Relaxed);
    if let Some(name) = path.strip_prefix("/ping?browser=").and_then(crate::browsers::known) {
        BROWSERS.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).insert(name, now);
    }
    match (method, path) {
        ("OPTIONS", _) => {
            respond(&mut stream, 204, &origin, None)?;
            Ok(false)
        }
        ("GET", "/ping") => {
            respond(&mut stream, 200, &origin, None)?;
            Ok(false)
        }
        ("POST", "/download") => {
            if length > MAX_BODY {
                respond(&mut stream, 413, &origin, Some("Request too large.".into()))?;
                return Ok(false);
            }
            let mut body = vec![0; length];
            reader.read_exact(&mut body)?;
            match parse(&body) {
                Ok(handoff) => {
                    let queued = sender.send(handoff).is_ok();
                    let error = (!queued).then(|| "ByteBoost is closing.".to_owned());
                    respond(&mut stream, if queued { 200 } else { 503 }, &origin, error)?;
                    Ok(queued)
                }
                Err(error) => {
                    respond(&mut stream, 400, &origin, Some(error))?;
                    Ok(false)
                }
            }
        }
        _ => {
            respond(&mut stream, 404, &origin, Some("Unknown request.".into()))?;
            Ok(false)
        }
    }
}

fn from_extension(origin: &str) -> bool {
    ["chrome-extension://", "moz-extension://", "extension://", "safari-web-extension://"]
        .iter()
        .any(|scheme| origin.starts_with(scheme) && origin.len() > scheme.len())
}

/// Validates the JSON body: web links only, and not too many of them.
pub fn parse(body: &[u8]) -> Result<Handoff, String> {
    let mut handoff: Handoff =
        serde_json::from_slice(body).map_err(|error| format!("Could not read the request: {error}"))?;
    handoff.urls.retain(|link| {
        url::Url::parse(link.trim()).is_ok_and(|url| matches!(url.scheme(), "http" | "https")) || crate::torrent::is_torrent(link)
    });
    handoff.urls.iter_mut().for_each(|link| *link = link.trim().to_owned());
    handoff.urls.dedup();
    if handoff.urls.is_empty() {
        return Err("No web links to download.".into());
    }
    handoff.urls.truncate(MAX_LINKS);
    // Header values must stay on one line.
    for field in [&mut handoff.filename, &mut handoff.referrer, &mut handoff.cookies, &mut handoff.user_agent] {
        field.retain(|c| c != '\r' && c != '\n');
    }
    if !crate::video::QUALITIES.iter().any(|(value, _)| *value == handoff.quality) {
        handoff.quality.clear();
    }
    handoff.filename = only_name(&handoff.filename);
    handoff.names = std::mem::take(&mut handoff.names)
        .into_iter()
        .filter(|(link, _)| handoff.urls.iter().any(|url| url == link.trim()))
        .map(|(link, name)| (link.trim().to_owned(), only_name(&name)))
        .filter(|(_, name)| !name.is_empty())
        .collect();
    Ok(handoff)
}

/// A file name without any folders or line breaks.
fn only_name(text: &str) -> String {
    let name = text.rsplit(['/', '\\']).next().unwrap_or_default();
    name.replace(['\r', '\n'], "").trim().to_owned()
}

fn respond(stream: &mut impl Write, status: u16, origin: &str, error: Option<String>) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        204 => "No Content",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        413 => "Payload Too Large",
        _ => "Service Unavailable",
    };
    let body = if status == 204 {
        String::new()
    } else {
        serde_json::to_string(&Reply { ok: error.is_none(), app: crate::model::APP_NAME, version: crate::model::VERSION, error })
            .unwrap_or_default()
    };
    let allow = if origin.is_empty() {
        String::new()
    } else {
        format!("Access-Control-Allow-Origin: {origin}\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nVary: Origin\r\n")
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n{allow}Connection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(port: u16, raw: &str) -> String {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        stream.write_all(raw.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    #[test]
    fn accepts_downloads_only_from_extensions() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let port = listener.local_addr().unwrap().port();
        let woken = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = woken.clone();
        let handoffs = serve(listener, move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        let body = r#"{"urls":["https://example.com/a.zip","javascript:alert(1)"],"filename":"C:\\evil\\a.zip","names":{"https://example.com/a.zip":"..\\up\\first.zip","https://example.com/other":"x"},"referrer":"https://example.com/","cookies":"id=1\r\nX: y","userAgent":"Test"}"#;
        let post = |origin: &str| {
            format!(
                "POST /download HTTP/1.1\r\nHost: 127.0.0.1\r\n{origin}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
        };

        // A web page (or a request with no origin) is refused.
        let refused = request(port, &post("Origin: https://evil.example\r\n"));
        assert!(refused.starts_with("HTTP/1.1 403"), "{refused}");
        assert!(request(port, &post("")).starts_with("HTTP/1.1 403"));
        assert_eq!(last_seen(), 0, "a refused request does not count as the extension");

        // The extension can check Parcel is running.
        let ping = request(port, "GET /ping HTTP/1.1\r\nOrigin: chrome-extension://abc\r\n\r\n");
        assert!(ping.starts_with("HTTP/1.1 200") && ping.contains("\"ok\":true"), "{ping}");
        assert!(ping.contains("Access-Control-Allow-Origin: chrome-extension://abc"));
        assert!(last_seen() > 0);

        // The extension says which browser it runs in; web pages and unknown names are ignored.
        let hello = |name: &str, origin: &str| request(port, &format!("OPTIONS /ping?browser={name} HTTP/1.1\r\nOrigin: {origin}\r\n\r\n"));
        assert!(hello("Edge", "https://evil.example").starts_with("HTTP/1.1 403"));
        assert!(hello("Nonsense", "chrome-extension://abc").starts_with("HTTP/1.1 204"));
        assert!(browsers().is_empty());
        assert!(hello("Brave", "chrome-extension://abc").starts_with("HTTP/1.1 204"));
        assert_eq!(browsers().into_keys().collect::<Vec<_>>(), ["Brave"]);

        // The extension's handoff arrives cleaned up.
        let sent = request(port, &post("Origin: chrome-extension://abc\r\n"));
        assert!(sent.starts_with("HTTP/1.1 200"), "{sent}");
        let handoff = handoffs.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(handoff.urls, vec!["https://example.com/a.zip"]);
        assert_eq!(handoff.filename, "a.zip");
        assert_eq!(handoff.names.into_iter().collect::<Vec<_>>(), [("https://example.com/a.zip".to_owned(), "first.zip".to_owned())]);
        assert_eq!(handoff.cookies, "id=1X: y");
        assert_eq!(handoff.user_agent, "Test");
        assert!(handoffs.try_recv().is_err(), "refused requests queue nothing");
        std::thread::sleep(Duration::from_millis(50));
        assert_eq!(woken.load(std::sync::atomic::Ordering::SeqCst), 1);
    }

    #[test]
    fn rejects_requests_without_web_links() {
        assert!(parse(br#"{"urls":["file:///C:/secret.txt"]}"#).is_err());
        assert!(parse(b"not json").is_err());
    }
}
