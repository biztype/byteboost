//! Phone remote: a small web page on the home network for sending links to ByteBoost and
//! pausing or resuming downloads from a phone.
//!
//! It is off until turned on. A phone pairs once with a 6-digit code shown in ByteBoost
//! (single use, valid 10 minutes, cancelled after 5 wrong tries) and then holds its own key.
//! Only a hash of each key is kept.

use serde::{Deserialize, Serialize};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

pub const PORT: u16 = 52818;
const CODE_LIFETIME: Duration = Duration::from_secs(600);
const MAX_WRONG: u32 = 5;

/// One download as the phone sees it.
#[derive(Clone, Debug, Serialize, PartialEq)]
pub struct Item {
    pub id: u64,
    pub name: String,
    pub state: String,
    /// 0 to 100, or -1 when the size is unknown.
    pub percent: f32,
    pub speed: String,
    pub size: String,
}

/// What the phone asked for; the window carries these out.
#[derive(Debug, PartialEq)]
pub enum Command {
    Add(Vec<String>),
    Pause(u64),
    Resume(u64),
    /// A phone paired: its name and the hash of its key, to remember.
    Paired { device: String, key_hash: String },
}

#[derive(Default)]
struct Shared {
    code: Option<(String, Instant, u32)>,
    keys: Vec<String>,
    items: Vec<Item>,
}

pub struct Remote {
    shared: Arc<Mutex<Shared>>,
    stop: Arc<AtomicBool>,
    pub port: u16,
}

pub fn hash_key(key: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, key.as_bytes()).as_ref().iter().map(|b| format!("{b:02x}")).collect()
}

fn random_hex(bytes: usize) -> String {
    let mut buffer = vec![0u8; bytes];
    getrandom::getrandom(&mut buffer).expect("the system random source failed");
    buffer.iter().map(|b| format!("{b:02x}")).collect()
}

fn random_code() -> String {
    let mut buffer = [0u8; 4];
    getrandom::getrandom(&mut buffer).expect("the system random source failed");
    format!("{:06}", u32::from_le_bytes(buffer) % 1_000_000)
}

/// This computer's address on the home network (no traffic is sent to find it).
pub fn lan_address() -> Option<String> {
    let socket = std::net::UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).ok()?;
    socket.connect(("192.168.0.1", 80)).ok()?;
    let ip = socket.local_addr().ok()?.ip();
    (!ip.is_loopback() && !ip.is_unspecified()).then(|| ip.to_string())
}

impl Remote {
    /// Starts listening on the home network. `keys` are the hashes of phones already paired.
    pub fn start(port: u16, keys: Vec<String>, wake: impl Fn() + Send + Sync + 'static) -> std::io::Result<(Self, Receiver<Command>)> {
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
        Ok(Self::serve(listener, keys, wake))
    }

    pub fn serve(listener: TcpListener, keys: Vec<String>, wake: impl Fn() + Send + Sync + 'static) -> (Self, Receiver<Command>) {
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let shared = Arc::new(Mutex::new(Shared { keys, ..Default::default() }));
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, receiver) = mpsc::channel();
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let (thread_shared, thread_stop) = (shared.clone(), stop.clone());
        let _ = listener.set_nonblocking(true);
        std::thread::Builder::new()
            .name("phone-remote".into())
            .spawn(move || {
                while !thread_stop.load(Relaxed) {
                    match listener.accept() {
                        Ok((stream, _)) => {
                            let (shared, sender, wake) = (thread_shared.clone(), sender.clone(), wake.clone());
                            std::thread::spawn(move || {
                                if handle(stream, &shared, &sender).unwrap_or(false) {
                                    wake();
                                }
                            });
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(50)),
                        Err(_) => std::thread::sleep(Duration::from_millis(200)),
                    }
                }
            })
            .ok();
        (Self { shared, stop, port }, receiver)
    }

    /// A fresh single-use pairing code, valid for 10 minutes.
    pub fn new_code(&self) -> String {
        let code = random_code();
        self.shared.lock().unwrap().code = Some((code.clone(), Instant::now(), 0));
        code
    }

    /// The current code and seconds left, if one is active.
    pub fn code(&self) -> Option<(String, u64)> {
        let shared = self.shared.lock().unwrap();
        let (code, since, wrong) = shared.code.as_ref()?;
        let left = CODE_LIFETIME.checked_sub(since.elapsed())?;
        (*wrong < MAX_WRONG).then(|| (code.clone(), left.as_secs()))
    }

    pub fn set_items(&self, items: Vec<Item>) {
        self.shared.lock().unwrap().items = items;
    }

    pub fn set_keys(&self, keys: Vec<String>) {
        self.shared.lock().unwrap().keys = keys;
    }
}

impl Drop for Remote {
    fn drop(&mut self) {
        self.stop.store(true, Relaxed);
    }
}

#[derive(Deserialize)]
struct PairRequest {
    code: String,
    #[serde(default)]
    device: String,
}

#[derive(Deserialize)]
struct AddRequest {
    urls: Vec<String>,
}

#[derive(Deserialize)]
struct IdRequest {
    id: u64,
}

/// Answers one request; returns true when the window should wake up.
fn handle(stream: TcpStream, shared: &Mutex<Shared>, sender: &Sender<Command>) -> std::io::Result<bool> {
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(Duration::from_secs(5)))?;
    let mut reader = BufReader::new(&stream);
    let mut first = String::new();
    reader.read_line(&mut first)?;
    let mut parts = first.split_whitespace();
    let (method, path) = (parts.next().unwrap_or(""), parts.next().unwrap_or("").split('?').next().unwrap_or(""));
    let (mut length, mut key) = (0usize, String::new());
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse().unwrap_or(usize::MAX);
            } else if name.eq_ignore_ascii_case("authorization") {
                key = value.trim().trim_start_matches("Bearer ").trim().to_owned();
            }
        }
    }
    let mut out = &stream;
    if length > 256 * 1024 {
        return reply(&mut out, 413, "application/json", r#"{"error":"Too large"}"#).map(|_| false);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    let authorised = !key.is_empty() && shared.lock().unwrap().keys.contains(&hash_key(&key));
    match (method, path) {
        ("GET", "/") => reply(&mut out, 200, "text/html; charset=utf-8", PAGE).map(|_| false),
        ("GET", "/icon.png") => reply_bytes(&mut out, 200, "image/png", include_bytes!("../assets/byteboost-64.png")).map(|_| false),
        ("POST", "/api/pair") => {
            let Ok(request) = serde_json::from_slice::<PairRequest>(&body) else {
                return reply(&mut out, 400, "application/json", r#"{"error":"Bad request"}"#).map(|_| false);
            };
            let mut state = shared.lock().unwrap();
            let valid = match &mut state.code {
                Some((code, since, wrong)) if since.elapsed() < CODE_LIFETIME && *wrong < MAX_WRONG => {
                    if request.code.trim() == code.as_str() {
                        true
                    } else {
                        *wrong += 1;
                        false
                    }
                }
                _ => false,
            };
            if !valid {
                return reply(&mut out, 403, "application/json", r#"{"error":"That code isn't right, or it has expired. Get a new one in ByteBoost."}"#).map(|_| false);
            }
            state.code = None; // single use
            let new_key = random_hex(32);
            let key_hash = hash_key(&new_key);
            state.keys.push(key_hash.clone());
            drop(state);
            let device = request.device.chars().filter(|c| !c.is_control()).take(40).collect::<String>();
            let _ = sender.send(Command::Paired { device: if device.trim().is_empty() { "Phone".into() } else { device }, key_hash });
            reply(&mut out, 200, "application/json", &format!(r#"{{"key":"{new_key}"}}"#)).map(|_| true)
        }
        (_, path) if path.starts_with("/api/") && !authorised => {
            reply(&mut out, 401, "application/json", r#"{"error":"This phone isn't paired."}"#).map(|_| false)
        }
        ("GET", "/api/downloads") => {
            let items = shared.lock().unwrap().items.clone();
            reply(&mut out, 200, "application/json", &serde_json::to_string(&items).unwrap_or_else(|_| "[]".into())).map(|_| false)
        }
        ("POST", "/api/add") => match serde_json::from_slice::<AddRequest>(&body) {
            Ok(request) if !request.urls.is_empty() => {
                let urls = request.urls.into_iter().map(|u| u.trim().to_owned()).filter(|u| !u.is_empty()).take(500).collect();
                let _ = sender.send(Command::Add(urls));
                reply(&mut out, 200, "application/json", r#"{"ok":true}"#).map(|_| true)
            }
            _ => reply(&mut out, 400, "application/json", r#"{"error":"Send at least one link."}"#).map(|_| false),
        },
        ("POST", "/api/pause") | ("POST", "/api/resume") => match serde_json::from_slice::<IdRequest>(&body) {
            Ok(request) => {
                let _ = sender.send(if path.ends_with("pause") { Command::Pause(request.id) } else { Command::Resume(request.id) });
                reply(&mut out, 200, "application/json", r#"{"ok":true}"#).map(|_| true)
            }
            Err(_) => reply(&mut out, 400, "application/json", r#"{"error":"Bad request"}"#).map(|_| false),
        },
        _ => reply(&mut out, 404, "application/json", r#"{"error":"Not found"}"#).map(|_| false),
    }
}

fn reply(stream: &mut impl Write, status: u16, kind: &str, body: &str) -> std::io::Result<()> {
    reply_bytes(stream, status, kind, body.as_bytes())
}

fn reply_bytes(stream: &mut impl Write, status: u16, kind: &str, body: &[u8]) -> std::io::Result<()> {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        413 => "Payload Too Large",
        _ => "Not Found",
    };
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\nConnection: close\r\n\r\n",
        body.len()
    )?;
    stream.write_all(body)?;
    stream.flush()
}

/// The phone page: pair once, then send links and watch downloads.
const PAGE: &str = r##"<!DOCTYPE html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="theme-color" content="#0D0F14"><title>ByteBoost</title><link rel="icon" type="image/png" href="/icon.png">
<style>
:root{--bg:#0D0F14;--card:#161A23;--line:#2A303E;--text:#F0F2F8;--muted:#8D94A5;--teal:#618BFF;--deep:#2563EB;--good:#4AE176;--warn:#FFB95F;--bad:#FF8982}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text);font:15px/1.45 system-ui,-apple-system,"Segoe UI",sans-serif;padding:18px;max-width:560px;margin:auto}
header{display:flex;align-items:center;gap:10px;margin-bottom:18px}h1{font-size:19px;margin:0;flex:1}
.logo{width:30px;height:30px}
.card{background:var(--card);border:1px solid var(--line);border-radius:14px;padding:14px;margin-bottom:12px}
label{display:block;color:var(--muted);font-size:13px;margin-bottom:6px}
input,textarea{width:100%;background:var(--bg);color:var(--text);border:1px solid var(--line);border-radius:10px;padding:11px;font:inherit}
textarea{min-height:84px;resize:vertical}input:focus,textarea:focus{outline:none;border-color:var(--teal)}
button{background:var(--deep);color:#fff;border:0;border-radius:10px;padding:11px 16px;font:600 15px system-ui;margin-top:10px;width:100%}
button.small{width:auto;margin:0;padding:7px 12px;font-size:13px;background:#232936}
.code{letter-spacing:.5em;text-align:center;font-size:24px;font-family:ui-monospace,Consolas,monospace}
.msg{font-size:13px;margin-top:8px;min-height:18px}.ok{color:var(--good)}.err{color:var(--bad)}
.item{display:flex;align-items:center;gap:10px;padding:10px 0;border-top:1px solid var(--line)}.item:first-child{border-top:0}
.item .t{flex:1;min-width:0}.item b{display:block;white-space:nowrap;overflow:hidden;text-overflow:ellipsis;font-weight:600;font-size:14px}
.item small{color:var(--muted)}.bar{height:5px;background:#232936;border-radius:3px;margin-top:6px;overflow:hidden}.bar i{display:block;height:100%;background:var(--teal)}
.hidden{display:none}
</style></head><body>
<header><svg class="logo" viewBox="0 0 256 256" aria-hidden="true"><rect width="256" height="256" rx="57" fill="#1557FF"/><path class="byteboost-mark" d="M53.50 50.00A12.00 12.00 0 0 1 65.50 38.00L94.60 38.00A5.00 5.00 0 0 1 99.50 43.98L82.46 129.22A4.00 4.00 0 0 0 86.38 134.00L116.62 134.00A4.00 4.00 0 0 1 120.54 138.78L105.82 212.39A2.00 2.00 0 0 1 103.86 214.00L90.47 214.00A12.00 12.00 0 0 1 81.99 210.49L57.01 185.51A12.00 12.00 0 0 1 53.50 177.03ZM138.24 41.14A5.00 5.00 0 0 1 142.89 38.00L160.53 38.00A12.00 12.00 0 0 1 169.01 41.51L193.99 66.49A12.00 12.00 0 0 1 197.50 74.97L197.50 101.03A12.00 12.00 0 0 1 193.99 109.51L183.16 120.34A8.00 8.00 0 0 0 183.16 131.66L201.99 150.49A12.00 12.00 0 0 1 205.50 158.97L205.50 177.03A12.00 12.00 0 0 1 201.99 185.51L177.01 210.49A12.00 12.00 0 0 1 168.53 214.00L112.05 214.00A2.00 2.00 0 0 1 110.20 211.26L145.31 123.49A4.00 4.00 0 0 0 141.59 118.00L113.41 118.00A4.00 4.00 0 0 1 109.69 112.51Z" fill="#fff"/></svg><h1>ByteBoost</h1><span id="who" class="msg"></span></header>
<section id="pair" class="card hidden">
 <label for="code">Pairing code shown in ByteBoost (⋯ menu → Connect phone)</label>
 <input id="code" class="code" inputmode="numeric" maxlength="6" autocomplete="one-time-code" placeholder="••••••">
 <button id="pairBtn">Pair this phone</button><p id="pairMsg" class="msg"></p>
</section>
<section id="main" class="hidden">
 <div class="card"><label for="links">Links to download (one per line)</label><textarea id="links" placeholder="https://…"></textarea>
 <button id="addBtn">Download on PC</button><p id="addMsg" class="msg"></p></div>
 <div class="card"><label>Downloads</label><div id="list"><small class="msg">Loading…</small></div></div>
 <button class="small" id="forget">Unpair this phone</button>
</section>
<script>
const $=id=>document.getElementById(id);let key=localStorage.getItem('bytebooster-key');
function show(){ $('pair').classList.toggle('hidden',!!key); $('main').classList.toggle('hidden',!key); if(key) load(); }
async function api(path,body){ const r=await fetch(path,{method:body?'POST':'GET',headers:{'Content-Type':'application/json','Authorization':'Bearer '+(key||'')},body:body?JSON.stringify(body):undefined});
 const data=await r.json().catch(()=>({})); if(r.status===401){ localStorage.removeItem('bytebooster-key'); key=null; show(); } if(!r.ok) throw new Error(data.error||('Error '+r.status)); return data; }
$('pairBtn').onclick=async()=>{ const m=$('pairMsg'); m.className='msg'; m.textContent='Pairing…';
 try{ const d=await api('/api/pair',{code:$('code').value,device:(navigator.userAgentData&&navigator.userAgentData.platform)||navigator.platform||'Phone'}); key=d.key; localStorage.setItem('bytebooster-key',key); show(); }
 catch(e){ m.className='msg err'; m.textContent=e.message; } };
$('addBtn').onclick=async()=>{ const m=$('addMsg'); const urls=$('links').value.split('\n').map(s=>s.trim()).filter(Boolean);
 if(!urls.length){ m.className='msg err'; m.textContent='Paste at least one link.'; return; }
 try{ await api('/api/add',{urls}); m.className='msg ok'; m.textContent='Sent to ByteBoost.'; $('links').value=''; load(); } catch(e){ m.className='msg err'; m.textContent=e.message; } };
$('forget').onclick=()=>{ localStorage.removeItem('bytebooster-key'); key=null; show(); };
function esc(s){ const d=document.createElement('span'); d.textContent=s; return d.innerHTML; }
async function load(){ try{ const items=await api('/api/downloads'); const list=$('list');
 if(!items.length){ list.innerHTML='<small class="msg">No downloads yet.</small>'; return; }
 list.innerHTML=items.map(i=>`<div class="item"><div class="t"><b>${esc(i.name)}</b><small>${esc(i.state)} · ${esc(i.size)}${i.speed?' · '+esc(i.speed):''}</small>
 <div class="bar"><i style="width:${i.percent<0?0:i.percent}%"></i></div></div>
 ${i.state==='Downloading'?`<button class="small" data-a="pause" data-id="${i.id}">Pause</button>`:(['Paused','Failed','Queued'].includes(i.state)?`<button class="small" data-a="resume" data-id="${i.id}">Resume</button>`:'')}</div>`).join('');
 list.querySelectorAll('button').forEach(b=>b.onclick=async()=>{ await api('/api/'+b.dataset.a,{id:Number(b.dataset.id)}).catch(()=>{}); load(); });
 }catch(e){} }
setInterval(()=>{ if(key) load(); },2000); show();
</script></body></html>"##;

#[cfg(test)]
mod tests {
    use super::*;

    fn call(port: u16, method: &str, path: &str, key: &str, body: &str) -> (u16, String) {
        let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, port)).unwrap();
        let auth = if key.is_empty() { String::new() } else { format!("Authorization: Bearer {key}\r\n") };
        write!(stream, "{method} {path} HTTP/1.1\r\nHost: x\r\n{auth}Content-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        let mut response = String::new();
        stream.read_to_string(&mut response).unwrap();
        let status = response[9..12].parse().unwrap();
        let body = response.split("\r\n\r\n").nth(1).unwrap_or("").to_owned();
        (status, body)
    }

    #[test]
    fn pairs_with_a_code_then_accepts_commands() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (remote, commands) = Remote::serve(listener, Vec::new(), || {});
        let port = remote.port;
        assert_eq!(call(port, "GET", "/", "", "").0, 200);
        // Nothing works before pairing.
        assert_eq!(call(port, "GET", "/api/downloads", "", "").0, 401);
        assert_eq!(call(port, "POST", "/api/add", "guess", r#"{"urls":["https://a.com/x"]}"#).0, 401);
        // No code is active until ByteBoost shows one.
        assert_eq!(call(port, "POST", "/api/pair", "", r#"{"code":"123456"}"#).0, 403);
        let code = remote.new_code();
        assert_eq!(code.len(), 6);
        let wrong = if code == "000000" { "111111" } else { "000000" };
        assert_eq!(call(port, "POST", "/api/pair", "", &format!(r#"{{"code":"{wrong}"}}"#)).0, 403);
        let (status, body) = call(port, "POST", "/api/pair", "", &format!(r#"{{"code":"{code}","device":"Pixel"}}"#));
        assert_eq!(status, 200, "{body}");
        let key: serde_json::Value = serde_json::from_str(&body).unwrap();
        let key = key["key"].as_str().unwrap().to_owned();
        assert!(matches!(commands.recv_timeout(Duration::from_secs(2)).unwrap(), Command::Paired { device, key_hash } if device == "Pixel" && key_hash == hash_key(&key)));
        // The code was single use.
        assert_eq!(call(port, "POST", "/api/pair", "", &format!(r#"{{"code":"{code}"}}"#)).0, 403);
        remote.set_items(vec![Item { id: 4, name: "a.zip".into(), state: "Downloading".into(), percent: 40.0, speed: "1 MiB/s".into(), size: "10 MiB".into() }]);
        let (status, body) = call(port, "GET", "/api/downloads", &key, "");
        assert_eq!(status, 200);
        assert!(body.contains("a.zip"));
        assert_eq!(call(port, "POST", "/api/add", &key, r#"{"urls":["https://a.com/x"," "]}"#).0, 200);
        assert_eq!(commands.recv_timeout(Duration::from_secs(2)).unwrap(), Command::Add(vec!["https://a.com/x".into()]));
        assert_eq!(call(port, "POST", "/api/pause", &key, r#"{"id":4}"#).0, 200);
        assert_eq!(commands.recv_timeout(Duration::from_secs(2)).unwrap(), Command::Pause(4));
    }

    #[test]
    fn a_code_stops_working_after_five_wrong_tries() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let (remote, _commands) = Remote::serve(listener, Vec::new(), || {});
        let code = remote.new_code();
        let wrong = if code == "000000" { "111111" } else { "000000" };
        for _ in 0..5 {
            call(remote.port, "POST", "/api/pair", "", &format!(r#"{{"code":"{wrong}"}}"#));
        }
        assert_eq!(call(remote.port, "POST", "/api/pair", "", &format!(r#"{{"code":"{code}"}}"#)).0, 403);
        assert!(remote.code().is_none());
    }
}
