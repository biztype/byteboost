//! Checking a downloaded file against a published checksum (MD5, SHA-1, SHA-256 or SHA-512).

use std::io::Read;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Algorithm {
    Md5,
    Sha1,
    Sha256,
    Sha512,
}

impl Algorithm {
    pub fn label(self) -> &'static str {
        match self {
            Self::Md5 => "MD5",
            Self::Sha1 => "SHA-1",
            Self::Sha256 => "SHA-256",
            Self::Sha512 => "SHA-512",
        }
    }

    /// Recognises the algorithm from a pasted checksum's length.
    pub fn for_hash(hash: &str) -> Option<Self> {
        let hex = clean(hash);
        if hex.is_empty() || !hex.chars().all(|c| c.is_ascii_hexdigit()) {
            return None;
        }
        match hex.len() {
            32 => Some(Self::Md5),
            40 => Some(Self::Sha1),
            64 => Some(Self::Sha256),
            128 => Some(Self::Sha512),
            _ => None,
        }
    }
}

/// A checksum as typed or pasted: spaces removed, lower case. Accepts "sha256:abc…" too.
pub fn clean(hash: &str) -> String {
    let hash = hash.trim();
    let hash = hash.rsplit(':').next().unwrap_or(hash);
    hash.split_whitespace().next().unwrap_or("").to_ascii_lowercase()
}

/// Progress of a running check, shared with the window.
#[derive(Default)]
pub struct Progress {
    pub done: AtomicU64,
    pub total: AtomicU64,
    pub cancelled: AtomicBool,
}

/// Hashes a file. Returns None if cancelled.
pub fn hash_file(path: &Path, algorithm: Algorithm, progress: &Arc<Progress>) -> std::io::Result<Option<String>> {
    let mut file = std::fs::File::open(path)?;
    progress.total.store(file.metadata()?.len(), Relaxed);
    let mut buffer = vec![0u8; 1 << 20];
    let mut md5 = Md5::new();
    let mut ring_context = match algorithm {
        Algorithm::Md5 => None,
        Algorithm::Sha1 => Some(ring::digest::Context::new(&ring::digest::SHA1_FOR_LEGACY_USE_ONLY)),
        Algorithm::Sha256 => Some(ring::digest::Context::new(&ring::digest::SHA256)),
        Algorithm::Sha512 => Some(ring::digest::Context::new(&ring::digest::SHA512)),
    };
    loop {
        if progress.cancelled.load(Relaxed) {
            return Ok(None);
        }
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        match &mut ring_context {
            Some(context) => context.update(&buffer[..read]),
            None => md5.update(&buffer[..read]),
        }
        progress.done.fetch_add(read as u64, Relaxed);
    }
    let bytes = match ring_context {
        Some(context) => context.finish().as_ref().to_vec(),
        None => md5.finish().to_vec(),
    };
    Ok(Some(bytes.iter().map(|b| format!("{b:02x}")).collect()))
}

/// A small MD5 implementation (RFC 1321); MD5 is still how many sites publish checksums.
pub struct Md5 {
    state: [u32; 4],
    buffer: Vec<u8>,
    length: u64,
}

impl Md5 {
    pub fn new() -> Self {
        Self { state: [0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476], buffer: Vec::with_capacity(64), length: 0 }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.length = self.length.wrapping_add(data.len() as u64);
        if !self.buffer.is_empty() {
            let take = (64 - self.buffer.len()).min(data.len());
            self.buffer.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.buffer.len() == 64 {
                let block: [u8; 64] = self.buffer[..].try_into().unwrap();
                self.block(&block);
                self.buffer.clear();
            }
        }
        while data.len() >= 64 {
            let block: [u8; 64] = data[..64].try_into().unwrap();
            self.block(&block);
            data = &data[64..];
        }
        self.buffer.extend_from_slice(data);
    }

    pub fn finish(mut self) -> [u8; 16] {
        let bits = self.length.wrapping_mul(8);
        let mut tail = std::mem::take(&mut self.buffer);
        tail.push(0x80);
        while tail.len() % 64 != 56 {
            tail.push(0);
        }
        tail.extend_from_slice(&bits.to_le_bytes());
        for chunk in tail.chunks(64) {
            let block: [u8; 64] = chunk.try_into().unwrap();
            self.block(&block);
        }
        let mut out = [0u8; 16];
        for (i, word) in self.state.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&word.to_le_bytes());
        }
        out
    }

    fn block(&mut self, block: &[u8; 64]) {
        const S: [u32; 64] = [
            7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20, 5, 9, 14, 20,
            4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
        ];
        let k: [u32; 64] = std::array::from_fn(|i| ((i as f64 + 1.0).sin().abs() * 4294967296.0) as u32);
        let m: [u32; 16] = std::array::from_fn(|i| u32::from_le_bytes(block[i * 4..i * 4 + 4].try_into().unwrap()));
        let [mut a, mut b, mut c, mut d] = self.state;
        for i in 0..64 {
            let (f, g) = match i / 16 {
                0 => ((b & c) | (!b & d), i),
                1 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                2 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(k[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        self.state[0] = self.state[0].wrapping_add(a);
        self.state[1] = self.state[1].wrapping_add(b);
        self.state[2] = self.state[2].wrapping_add(c);
        self.state[3] = self.state[3].wrapping_add(d);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|b| format!("{b:02x}")).collect()
    }

    #[test]
    fn md5_matches_the_reference_values() {
        for (input, expected) in [
            ("", "d41d8cd98f00b204e9800998ecf8427e"),
            ("abc", "900150983cd24fb0d6963f7d28e17f72"),
            ("The quick brown fox jumps over the lazy dog", "9e107d9d372bb6826bd81d3542a419d6"),
            (&"a".repeat(1000), "cabe45dcc9ae5b66ba86600cca6b8ba8"),
        ] {
            let mut md5 = Md5::new();
            // Feed in uneven pieces to exercise the buffering.
            for piece in input.as_bytes().chunks(7) {
                md5.update(piece);
            }
            assert_eq!(hex(&md5.finish()), expected, "{input:.20}");
        }
    }

    #[test]
    fn recognises_and_checks_each_kind() {
        assert_eq!(Algorithm::for_hash("D41D8CD98F00B204E9800998ECF8427E"), Some(Algorithm::Md5));
        assert_eq!(Algorithm::for_hash("sha256: e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855  file.iso"), Some(Algorithm::Sha256));
        assert_eq!(Algorithm::for_hash("not a hash"), None);
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("abc.txt");
        std::fs::write(&path, "abc").unwrap();
        let progress = Arc::new(Progress::default());
        let check = |algorithm| hash_file(&path, algorithm, &progress).unwrap().unwrap();
        assert_eq!(check(Algorithm::Md5), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(check(Algorithm::Sha1), "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(check(Algorithm::Sha256), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(check(Algorithm::Sha512).starts_with("ddaf35a193617aba"));
    }
}
