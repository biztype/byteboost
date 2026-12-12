//! MEGA (mega.nz) public links. MEGA stores files encrypted; the key is the part of the link after
//! `#`, which never leaves this PC. We ask MEGA's API where the file is, download the encrypted
//! bytes in parallel parts like any other file, then decrypt them (AES-128-CTR) while joining the
//! parts and check MEGA's integrity code (a CBC-MAC) before the file is saved.
//!
//! MEGA's transfer quota is respected: when it is used up the download waits and continues by itself.

use crate::transfer::TransferError;
use aes::cipher::generic_array::GenericArray;
use aes::cipher::{BlockDecrypt, BlockEncrypt, KeyInit, KeyIvInit, StreamCipher};
use aes::Aes128;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

const API: &str = "https://g.api.mega.co.nz/cs";
/// Name shown for a MEGA task until its real file name is known.
pub const PLACEHOLDER_FILE: &str = "MEGA file";
pub const PLACEHOLDER_FOLDER: &str = "MEGA folder";

type Ctr = ctr::Ctr128BE<Aes128>;

/// What a MEGA link points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    File { handle: String, key: [u8; 32] },
    /// A shared folder; `file` picks one file inside it.
    Folder { handle: String, key: [u8; 16], file: Option<String> },
}

/// A file ready to download: where the encrypted bytes are and how to decrypt them.
#[derive(Clone, Debug)]
pub struct Remote {
    /// Stable id for resuming: the file's handle.
    pub id: String,
    pub name: String,
    pub size: u64,
    pub url: String,
    pub key: [u8; 32],
}

/// One file of a shared folder, added as its own download.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub link: String,
    /// Folders inside the shared folder, starting with the shared folder's own name.
    pub folder: PathBuf,
    pub name: String,
    pub size: u64,
}

pub enum Resolved {
    File(Remote),
    Folder(Vec<Entry>),
}

pub fn is_link(link: &str) -> bool {
    parse(link).is_some()
}

pub fn placeholder_name(link: &str) -> String {
    match parse(link) {
        Some(Link::Folder { file: None, .. }) => PLACEHOLDER_FOLDER.into(),
        _ => PLACEHOLDER_FILE.into(),
    }
}

pub fn is_placeholder(name: &str) -> bool {
    name == PLACEHOLDER_FILE || name == PLACEHOLDER_FOLDER
}

/// What two MEGA links must share to be the same download (the part before `#` is not enough).
pub fn identity(link: &str) -> Option<String> {
    Some(match parse(link)? {
        Link::File { handle, .. } => format!("file:{handle}"),
        Link::Folder { handle, file, .. } => format!("folder:{handle}:{}", file.unwrap_or_default()),
    })
}

/// Reads mega.nz / mega.co.nz links, new (`/file/h#key`) and old (`/#!h!key`, `/#F!h!key`) styles.
pub fn parse(link: &str) -> Option<Link> {
    let url = url::Url::parse(link.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_ascii_lowercase();
    if !matches!(host.trim_start_matches("www."), "mega.nz" | "mega.co.nz" | "mega.io") {
        return None;
    }
    let fragment = url.fragment().unwrap_or("");
    let segments: Vec<&str> = url.path().split('/').filter(|part| !part.is_empty()).collect();
    match segments.as_slice() {
        ["file" | "embed", handle] => file_link(handle, fragment.split('/').next()?),
        ["folder", handle] => {
            let mut parts = fragment.split('/');
            let key = parts.next()?;
            let file = match (parts.next(), parts.next()) {
                (Some("file"), Some(node)) if valid_handle(node) => Some(node.to_owned()),
                (None, _) | (Some("folder"), Some(_)) => None,
                _ => return None,
            };
            folder_link(handle, key, file)
        }
        [] => {
            let mut parts = fragment.split('!');
            match parts.next()? {
                "" => file_link(parts.next()?, parts.next()?),
                "F" => {
                    let (handle, key) = (parts.next()?, parts.next()?);
                    let file = parts.next().filter(|node| valid_handle(node)).map(str::to_owned);
                    folder_link(handle, key, file)
                }
                _ => None,
            }
        }
        _ => None,
    }
}

fn file_link(handle: &str, key: &str) -> Option<Link> {
    let key: [u8; 32] = base64(key)?.try_into().ok()?;
    valid_handle(handle).then(|| Link::File { handle: handle.into(), key })
}

fn folder_link(handle: &str, key: &str, file: Option<String>) -> Option<Link> {
    let key: [u8; 16] = base64(key)?.try_into().ok()?;
    valid_handle(handle).then(|| Link::Folder { handle: handle.into(), key, file })
}

fn valid_handle(handle: &str) -> bool {
    handle.len() == 8 && handle.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

/// MEGA's base64: URL-safe alphabet, no padding (standard alphabet and padding also accepted).
pub fn base64(text: &str) -> Option<Vec<u8>> {
    let mut bits = 0_u32;
    let mut count = 0;
    let mut out = Vec::with_capacity(text.len() * 3 / 4);
    for byte in text.trim().trim_end_matches('=').bytes() {
        let value = match byte {
            b'A'..=b'Z' => byte - b'A',
            b'a'..=b'z' => byte - b'a' + 26,
            b'0'..=b'9' => byte - b'0' + 52,
            b'-' | b'+' => 62,
            b'_' | b'/' => 63,
            _ => return None,
        };
        bits = bits << 6 | u32::from(value);
        count += 6;
        if count >= 8 {
            count -= 8;
            out.push((bits >> count) as u8);
        }
    }
    Some(out)
}

pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let value = chunk.iter().enumerate().fold(0_u32, |acc, (i, &b)| acc | u32::from(b) << (16 - 8 * i));
        for i in 0..=chunk.len() {
            out.push(ALPHABET[(value >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// The AES key of a 32-byte file key: its two halves XORed together.
fn file_aes_key(key: &[u8; 32]) -> [u8; 16] {
    std::array::from_fn(|i| key[i] ^ key[i + 16])
}

/// Decrypts a file or folder's attributes (`MEGA{"n":"name"}`) and returns the name.
fn attribute_name(encoded: &str, aes_key: &[u8; 16]) -> Option<String> {
    let mut data = base64(encoded)?;
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let cipher = Aes128::new(GenericArray::from_slice(aes_key));
    let mut previous = [0_u8; 16];
    for block in data.chunks_mut(16) {
        let encrypted: [u8; 16] = block.try_into().ok()?;
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
        for (byte, prev) in block.iter_mut().zip(previous) {
            *byte ^= prev;
        }
        previous = encrypted;
    }
    let text = std::str::from_utf8(data.strip_prefix(b"MEGA")?).ok()?.trim_end_matches('\0');
    let value: Value = serde_json::from_str(text).ok()?;
    let name = crate::model::clean_name(value.get("n")?.as_str()?);
    (!name.is_empty()).then_some(name)
}

/// Decrypts a node key from a shared folder listing with the folder's key (AES-ECB).
fn node_key(encoded: &str, folder_key: &[u8; 16]) -> Option<Vec<u8>> {
    let mut data = base64(encoded)?;
    if data.is_empty() || data.len() % 16 != 0 {
        return None;
    }
    let cipher = Aes128::new(GenericArray::from_slice(folder_key));
    for block in data.chunks_mut(16) {
        cipher.decrypt_block(GenericArray::from_mut_slice(block));
    }
    Some(data)
}

fn api_error(code: i64) -> TransferError {
    match code {
        -9 => TransferError::Rejected("This MEGA file or folder no longer exists, or the link is incomplete.".into()),
        -11 => TransferError::Rejected("MEGA refused access to this link.".into()),
        -14 => TransferError::Rejected("The key in this MEGA link is wrong. Copy the whole link, including the part after #.".into()),
        -16 => TransferError::Rejected("MEGA has taken this file down.".into()),
        -17 => TransferError::Quota(None),
        -2 => TransferError::Rejected("MEGA did not accept this link.".into()),
        -3 | -4 | -6 | -18 | -19 => TransferError::Failed("MEGA is busy right now.".into()),
        _ => TransferError::Failed(format!("MEGA returned error {code}.")),
    }
}

/// Sends one command to MEGA's API, retrying while MEGA says it is busy.
fn api(agent: &ureq::Agent, folder: Option<&str>, command: Value) -> Result<Value, TransferError> {
    let mut wait = Duration::from_millis(500);
    for attempt in 0..5 {
        let mut request = agent.post(API).query("id", &rand_id().to_string());
        if let Some(folder) = folder {
            request = request.query("n", folder);
        }
        let result = match request.set("Content-Type", "application/json").send_string(&json!([command]).to_string()) {
            Ok(response) => response.into_string().map_err(TransferError::from).and_then(|text| {
                serde_json::from_str::<Value>(&text).map_err(|_| TransferError::Failed("MEGA sent a reply ByteBoost could not read.".into()))
            }),
            Err(ureq::Error::Status(code, _)) if code >= 500 => Err(TransferError::Failed(format!("MEGA's server returned HTTP {code}."))),
            Err(error) => Err(error.into()),
        };
        let reply = match result {
            Ok(Value::Array(mut items)) if !items.is_empty() => items.swap_remove(0),
            Ok(other) => other,
            Err(error) if attempt < 4 && matches!(error, TransferError::Failed(_)) => {
                std::thread::sleep(wait);
                wait *= 2;
                continue;
            }
            Err(error) => return Err(error),
        };
        let code = reply.as_i64().or_else(|| reply.get("e").and_then(Value::as_i64));
        match code {
            Some(-3 | -4 | -6 | -18) if attempt < 4 => {
                std::thread::sleep(wait);
                wait *= 2;
            }
            Some(code) if code < 0 => return Err(api_error(code)),
            _ => return Ok(reply),
        }
    }
    Err(TransferError::Failed("MEGA is busy right now.".into()))
}

fn rand_id() -> u32 {
    let mut bytes = [0_u8; 4];
    let _ = getrandom::getrandom(&mut bytes);
    u32::from_le_bytes(bytes)
}

/// Asks MEGA for a temporary download address for a file.
fn download_address(agent: &ureq::Agent, folder: Option<&str>, command: Value) -> Result<(u64, String, Option<String>), TransferError> {
    let reply = api(agent, folder, command)?;
    let size = reply.get("s").and_then(Value::as_u64).ok_or_else(|| TransferError::Failed("MEGA did not say how big the file is.".into()))?;
    match reply.get("g").and_then(Value::as_str).filter(|url| url.starts_with("http")) {
        Some(url) => Ok((size, url.to_owned(), reply.get("at").and_then(Value::as_str).map(str::to_owned))),
        None => {
            let wait = reply.get("tl").and_then(Value::as_u64).filter(|&secs| secs > 0);
            if wait.is_some() {
                return Err(TransferError::Quota(wait));
            }
            Err(TransferError::Failed("MEGA did not give a download address for this file.".into()))
        }
    }
}

/// Finds what a MEGA link points to.
pub fn resolve(agent: &ureq::Agent, link: &str) -> Result<Resolved, TransferError> {
    match parse(link).ok_or_else(|| TransferError::Rejected("This MEGA link is incomplete. Copy the whole link, including the part after #.".into()))? {
        Link::File { handle, key } => {
            let (size, url, attributes) = download_address(agent, None, json!({"a": "g", "g": 1, "ssl": 1, "p": handle}))?;
            let name = attributes
                .and_then(|text| attribute_name(&text, &file_aes_key(&key)))
                .ok_or_else(|| TransferError::Rejected("The key in this MEGA link is wrong. Copy the whole link, including the part after #.".into()))?;
            Ok(Resolved::File(Remote { id: handle, name, size, url, key }))
        }
        Link::Folder { handle, key, file } => {
            let listing = api(agent, Some(&handle), json!({"a": "f", "c": 1, "ca": 1, "r": 1}))?;
            let nodes = folder_nodes(&listing, &key)?;
            match file {
                Some(node) => {
                    let found = nodes.iter().find(|item| item.handle == node && !item.folder)
                        .ok_or_else(|| TransferError::Rejected("This file is no longer in the shared MEGA folder.".into()))?;
                    let file_key: [u8; 32] = found.key.clone().try_into().map_err(|_| TransferError::Rejected("MEGA sent a damaged key for this file.".into()))?;
                    let (size, url, _) = download_address(agent, Some(&handle), json!({"a": "g", "g": 1, "ssl": 1, "n": node}))?;
                    Ok(Resolved::File(Remote { id: node, name: found.name.clone(), size, url, key: file_key }))
                }
                None => {
                    let entries = folder_entries(&handle, &key, &nodes);
                    if entries.is_empty() {
                        return Err(TransferError::Rejected("This shared MEGA folder is empty.".into()));
                    }
                    Ok(Resolved::Folder(entries))
                }
            }
        }
    }
}

#[derive(Clone, Debug)]
struct Node {
    handle: String,
    parent: String,
    folder: bool,
    name: String,
    size: u64,
    key: Vec<u8>,
}

fn folder_nodes(listing: &Value, folder_key: &[u8; 16]) -> Result<Vec<Node>, TransferError> {
    let items = listing.get("f").and_then(Value::as_array).ok_or_else(|| TransferError::Failed("MEGA sent a folder listing ByteBoost could not read.".into()))?;
    let mut nodes = Vec::new();
    for item in items {
        let text = |field: &str| item.get(field).and_then(Value::as_str).unwrap_or("").to_owned();
        let kind = item.get("t").and_then(Value::as_u64).unwrap_or(9);
        if kind > 1 {
            continue;
        }
        // "owner:key" pairs separated by '/'; a public folder's nodes have one we can open.
        let Some(key) = text("k")
            .split('/')
            .filter_map(|pair| pair.split_once(':').map(|(_, key)| key.to_owned()))
            .find_map(|encrypted| node_key(&encrypted, folder_key))
        else {
            continue;
        };
        let aes_key: [u8; 16] = match (kind, key.len()) {
            (0, 32) => file_aes_key(&key.clone().try_into().unwrap()),
            (1, 16) => key.clone().try_into().unwrap(),
            _ => continue,
        };
        let Some(name) = attribute_name(&text("a"), &aes_key) else { continue };
        nodes.push(Node {
            handle: text("h"),
            parent: text("p"),
            folder: kind == 1,
            name,
            size: item.get("s").and_then(Value::as_u64).unwrap_or(0),
            key,
        });
    }
    if nodes.is_empty() {
        return Err(TransferError::Rejected("The key in this MEGA folder link is wrong. Copy the whole link, including the part after #.".into()));
    }
    Ok(nodes)
}

/// Every file in a shared folder, with the folders it sits in, as links to each file.
fn folder_entries(handle: &str, key: &[u8; 16], nodes: &[Node]) -> Vec<Entry> {
    let by_handle: HashMap<&str, &Node> = nodes.iter().map(|node| (node.handle.as_str(), node)).collect();
    let mut entries: Vec<Entry> = nodes
        .iter()
        .filter(|node| !node.folder)
        .map(|node| {
            let mut folders = Vec::new();
            let mut parent = by_handle.get(node.parent.as_str());
            while let Some(folder) = parent.filter(|folder| folder.folder && folders.len() < 64) {
                folders.push(folder.name.clone());
                parent = by_handle.get(folder.parent.as_str());
            }
            Entry {
                link: format!("https://mega.nz/folder/{handle}#{}/file/{}", base64_encode(key), node.handle),
                folder: folders.iter().rev().collect(),
                name: node.name.clone(),
                size: node.size,
            }
        })
        .collect();
    entries.sort_by(|a, b| (&a.folder, &a.name).cmp(&(&b.folder, &b.name)));
    entries
}

/// How long MEGA says to wait before its transfer quota allows more, from a 509 reply.
pub fn time_left(response: &ureq::Response) -> Option<u64> {
    response.header("X-MEGA-Time-Left").and_then(|value| value.trim().parse().ok()).filter(|&secs| secs > 0)
}

/// Decrypts a file from its first byte to its last, checking MEGA's integrity code on the way.
pub struct Decryptor {
    stream: Ctr,
    block: Aes128,
    nonce: [u8; 8],
    expected: [u8; 8],
    position: u64,
    chunk_end: u64,
    chunk_mac: [u8; 16],
    file_mac: [u8; 16],
    pending: Vec<u8>,
    chunk_has_data: bool,
}

impl Decryptor {
    pub fn new(key: &[u8; 32]) -> Self {
        let aes_key = file_aes_key(key);
        let nonce: [u8; 8] = key[16..24].try_into().unwrap();
        let mut iv = [0_u8; 16];
        iv[..8].copy_from_slice(&nonce);
        let mut decryptor = Self {
            stream: Ctr::new(GenericArray::from_slice(&aes_key), GenericArray::from_slice(&iv)),
            block: Aes128::new(GenericArray::from_slice(&aes_key)),
            nonce,
            expected: key[24..32].try_into().unwrap(),
            position: 0,
            chunk_end: chunk_size(0),
            chunk_mac: [0; 16],
            file_mac: [0; 16],
            pending: Vec::with_capacity(16),
            chunk_has_data: false,
        };
        decryptor.chunk_mac = decryptor.chunk_start_mac();
        decryptor
    }

    fn chunk_start_mac(&self) -> [u8; 16] {
        let mut mac = [0; 16];
        mac[..8].copy_from_slice(&self.nonce);
        mac[8..].copy_from_slice(&self.nonce);
        mac
    }

    /// Decrypts `data` in place; call with the file's bytes in order.
    pub fn apply(&mut self, data: &mut [u8]) {
        self.stream.apply_keystream(data);
        let mut rest: &[u8] = data;
        while !rest.is_empty() {
            let room = (16 - self.pending.len()).min((self.chunk_end - self.position) as usize);
            let take = room.min(rest.len());
            self.pending.extend_from_slice(&rest[..take]);
            rest = &rest[take..];
            self.position += take as u64;
            self.chunk_has_data = true;
            if self.pending.len() == 16 {
                self.mac_block();
            }
            if self.position == self.chunk_end {
                self.end_chunk();
            }
        }
    }

    fn mac_block(&mut self) {
        let mut block = [0_u8; 16];
        block[..self.pending.len()].copy_from_slice(&self.pending);
        for (mac, byte) in self.chunk_mac.iter_mut().zip(block) {
            *mac ^= byte;
        }
        self.block.encrypt_block(GenericArray::from_mut_slice(&mut self.chunk_mac));
        self.pending.clear();
    }

    fn end_chunk(&mut self) {
        if !self.pending.is_empty() {
            self.mac_block();
        }
        if self.chunk_has_data {
            for (file, chunk) in self.file_mac.iter_mut().zip(self.chunk_mac) {
                *file ^= chunk;
            }
            self.block.encrypt_block(GenericArray::from_mut_slice(&mut self.file_mac));
        }
        self.chunk_end = self.position + chunk_size(self.position);
        self.chunk_mac = self.chunk_start_mac();
        self.chunk_has_data = false;
    }

    /// True when the decrypted file matches the integrity code in the link.
    pub fn verify(mut self) -> bool {
        if self.chunk_has_data {
            self.end_chunk();
        }
        let mac = self.file_mac;
        let condensed: [u8; 8] = std::array::from_fn(|i| if i < 4 { mac[i] ^ mac[i + 4] } else { mac[i + 4] ^ mac[i + 8] });
        condensed == self.expected
    }
}

/// MEGA's integrity chunks: 128 KiB, 256 KiB, … up to 1 MiB, then 1 MiB each.
fn chunk_size(start: u64) -> u64 {
    const K: u64 = 128 * 1024;
    let mut offset = 0;
    for step in 1..=8 {
        if start == offset {
            return step * K;
        }
        offset += step * K;
    }
    8 * K
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Encrypts like MEGA's uploader does, so tests can check decryption and the integrity code.
    fn encrypt(plain: &[u8], aes_key: [u8; 16], nonce: [u8; 8]) -> (Vec<u8>, [u8; 32]) {
        let mut iv = [0_u8; 16];
        iv[..8].copy_from_slice(&nonce);
        let mut data = plain.to_vec();
        Ctr::new(GenericArray::from_slice(&aes_key), GenericArray::from_slice(&iv)).apply_keystream(&mut data);
        // Integrity code computed independently: whole chunks at known boundaries.
        let block = Aes128::new(GenericArray::from_slice(&aes_key));
        let mut file_mac = [0_u8; 16];
        let mut start = 0;
        while start < plain.len() {
            let end = (start as u64 + chunk_size(start as u64)).min(plain.len() as u64) as usize;
            let mut mac = [0_u8; 16];
            mac[..8].copy_from_slice(&nonce);
            mac[8..].copy_from_slice(&nonce);
            for piece in plain[start..end].chunks(16) {
                for (m, b) in mac.iter_mut().zip(piece.iter().copied().chain(std::iter::repeat(0))) {
                    *m ^= b;
                }
                block.encrypt_block(GenericArray::from_mut_slice(&mut mac));
            }
            for (f, m) in file_mac.iter_mut().zip(mac) {
                *f ^= m;
            }
            block.encrypt_block(GenericArray::from_mut_slice(&mut file_mac));
            start = end;
        }
        let meta: [u8; 8] = std::array::from_fn(|i| if i < 4 { file_mac[i] ^ file_mac[i + 4] } else { file_mac[i + 4] ^ file_mac[i + 8] });
        // Build the 32-byte link key so that halves XOR back to aes_key.
        let mut key = [0_u8; 32];
        key[16..24].copy_from_slice(&nonce);
        key[24..].copy_from_slice(&meta);
        for i in 0..16 {
            key[i] = aes_key[i] ^ key[i + 16];
        }
        (data, key)
    }

    #[test]
    fn reads_every_link_style() {
        let file_key = base64_encode(&[7; 32]);
        let folder_key = base64_encode(&[9; 16]);
        assert_eq!(
            parse(&format!("https://mega.nz/file/AbCd1234#{file_key}")),
            Some(Link::File { handle: "AbCd1234".into(), key: [7; 32] })
        );
        assert_eq!(
            parse(&format!("https://mega.co.nz/#!AbCd1234!{file_key}")),
            Some(Link::File { handle: "AbCd1234".into(), key: [7; 32] })
        );
        assert_eq!(
            parse(&format!("https://mega.nz/folder/Fold_-99#{folder_key}")),
            Some(Link::Folder { handle: "Fold_-99".into(), key: [9; 16], file: None })
        );
        assert_eq!(
            parse(&format!("https://mega.nz/folder/Fold_-99#{folder_key}/file/Node1234")),
            Some(Link::Folder { handle: "Fold_-99".into(), key: [9; 16], file: Some("Node1234".into()) })
        );
        assert_eq!(
            parse(&format!("https://mega.nz/#F!Fold_-99!{folder_key}")),
            Some(Link::Folder { handle: "Fold_-99".into(), key: [9; 16], file: None })
        );
        assert_eq!(parse("https://mega.nz/file/AbCd1234"), None, "a link without its key cannot be opened");
        assert_eq!(parse(&format!("https://example.com/file/AbCd1234#{file_key}")), None);
        assert_eq!(parse("https://mega.nz/file/AbCd1234#short"), None);
    }

    #[test]
    fn tells_files_in_one_folder_apart() {
        let key = base64_encode(&[9; 16]);
        let a = format!("https://mega.nz/folder/Fold1234#{key}/file/AAAA1111");
        let b = format!("https://mega.nz/folder/Fold1234#{key}/file/BBBB2222");
        assert!(!crate::model::same_link(&a, &b));
        assert!(crate::model::same_link(&a, &a.replace("https://mega.nz", "https://www.mega.nz")));
    }

    #[test]
    fn base64_round_trips() {
        for length in 0..40 {
            let bytes: Vec<u8> = (0..length).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(base64(&base64_encode(&bytes)).unwrap(), bytes);
        }
        assert_eq!(base64("SGVsbG8"), Some(b"Hello".to_vec()));
        assert_eq!(base64("bad!"), None);
    }

    #[test]
    fn decrypts_and_checks_files_of_any_size() {
        let aes_key: [u8; 16] = std::array::from_fn(|i| i as u8 * 3 + 1);
        let nonce = [0xA5, 1, 2, 3, 4, 5, 6, 0x7F];
        // Sizes around block and chunk edges, and past several growing chunks.
        for size in [1, 15, 16, 17, 131_072, 131_073, 393_216, 1_000_003, 5_242_880 + 77] {
            let plain: Vec<u8> = (0..size).map(|i| (i * 7 % 251) as u8).collect();
            let (mut data, key) = encrypt(&plain, aes_key, nonce);
            let mut decryptor = Decryptor::new(&key);
            // Feed in uneven pieces, like parts read from disk.
            let mut offset = 0;
            for (n, piece) in [5000_usize, 1, 70_000, 333_333].iter().cycle().enumerate() {
                if offset >= data.len() || n > 10_000 {
                    break;
                }
                let end = (offset + piece).min(data.len());
                decryptor.apply(&mut data[offset..end]);
                offset = end;
            }
            assert_eq!(data, plain, "size {size}");
            assert!(decryptor.verify(), "integrity code for size {size}");
        }
    }

    #[test]
    fn notices_a_damaged_file() {
        let plain = vec![42_u8; 300_000];
        let (mut data, key) = encrypt(&plain, [1; 16], [2; 8]);
        data[200_000] ^= 1;
        let mut decryptor = Decryptor::new(&key);
        decryptor.apply(&mut data);
        assert!(!decryptor.verify());
    }

    #[test]
    fn reads_names_and_folders_from_a_shared_folder_listing() {
        let folder_key = [5_u8; 16];
        let ecb = |key: &[u8]| {
            let cipher = Aes128::new(GenericArray::from_slice(&folder_key));
            let mut data = key.to_vec();
            for block in data.chunks_mut(16) {
                cipher.encrypt_block(GenericArray::from_mut_slice(block));
            }
            base64_encode(&data)
        };
        let attributes = |name: &str, aes_key: [u8; 16]| {
            let mut data = format!("MEGA{{\"n\":\"{name}\"}}").into_bytes();
            data.resize(data.len().div_ceil(16) * 16, 0);
            let cipher = Aes128::new(GenericArray::from_slice(&aes_key));
            let mut previous = [0_u8; 16];
            for block in data.chunks_mut(16) {
                for (b, p) in block.iter_mut().zip(previous) {
                    *b ^= p;
                }
                cipher.encrypt_block(GenericArray::from_mut_slice(block));
                previous = block.try_into().unwrap();
            }
            base64_encode(&data)
        };
        let root_key = [8_u8; 16];
        let sub_key = [4_u8; 16];
        let file_key = [6_u8; 32];
        let listing = json!({"f": [
            {"h": "Root0000", "p": "Owner000", "t": 1, "a": attributes("Photos", root_key), "k": format!("Owner000:{}", ecb(&root_key))},
            {"h": "Sub00000", "p": "Root0000", "t": 1, "a": attributes("Trip", sub_key), "k": format!("Owner000:{}", ecb(&sub_key))},
            {"h": "File0000", "p": "Sub00000", "t": 0, "s": 1234, "a": attributes("beach.jpg", file_aes_key(&file_key)), "k": format!("Owner000:{}", ecb(&file_key))},
            {"h": "Bad00000", "p": "Root0000", "t": 0, "s": 9, "a": "AAAA", "k": "Owner000:AAAA"}
        ]});
        let nodes = folder_nodes(&listing, &folder_key).unwrap();
        let entries = folder_entries("Root0000", &folder_key, &nodes);
        assert_eq!(entries.len(), 1, "a node whose key cannot be read is skipped");
        assert_eq!(entries[0].name, "beach.jpg");
        assert_eq!(entries[0].size, 1234);
        assert_eq!(entries[0].folder, PathBuf::from("Photos").join("Trip"));
        assert_eq!(
            parse(&entries[0].link),
            Some(Link::Folder { handle: "Root0000".into(), key: folder_key, file: Some("File0000".into()) })
        );
    }

    /// Downloads a real public MEGA file. Run with a link of your own:
    /// `MEGA_TEST_LINK=https://mega.nz/file/...#... cargo test real_mega -- --ignored`
    #[test]
    #[ignore]
    fn real_mega_link() {
        let link = std::env::var("MEGA_TEST_LINK").expect("set MEGA_TEST_LINK");
        let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).build();
        match resolve(&agent, &link).unwrap_or_else(|e| panic!("{e:?}")) {
            Resolved::File(remote) => {
                println!("{} ({} bytes)", remote.name, remote.size);
                let mut data = Vec::new();
                std::io::Read::read_to_end(&mut agent.get(&format!("{}/0-{}", remote.url, remote.size - 1)).call().unwrap().into_reader(), &mut data).unwrap();
                assert_eq!(data.len() as u64, remote.size);
                let mut decryptor = Decryptor::new(&remote.key);
                decryptor.apply(&mut data);
                assert!(decryptor.verify(), "integrity code");
            }
            Resolved::Folder(entries) => {
                for entry in &entries {
                    println!("{} / {} ({} bytes)", entry.folder.display(), entry.name, entry.size);
                }
                assert!(!entries.is_empty());
            }
        }
    }
}
