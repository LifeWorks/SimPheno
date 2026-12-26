//! Golden files for the Rust tests (PLAN.md §12 Phase 11, step 11b;
//! docs/rust-rewrite/TESTING.md §6).
//!
//! The same switch, key and archive format as `dev/oracle/golden.py`, so
//! that one golden set serves the CLI harnesses (11a) and the Layer-2
//! `oracle_*` tests (11b):
//!
//! | Variable | Meaning |
//! |---|---|
//! | neither of the two below | live mode: the tests run OCaml as before |
//! | `KAPPA_GOLDEN=SET` | replay: the OCaml answers come from the set `SET` (`SET/<flavour>/<harness>.tar.xz`, checked against `dev/oracle/golden/<basename SET>.json`); no OCaml process is started |
//! | `KAPPA_GOLDEN_RECORD=STAGE` | record: run OCaml and also write its answers to `STAGE/<flavour>/<harness>/` |
//! | `KAPPA_GOLDEN_FLAVOUR` | `patched` (default) or `unpatched` |
//! | `KAPPA_GOLDEN_CACHE` | where archives are extracted (default `$TMPDIR/kappa-golden`) |
//! | `KAPPA_GOLDEN_NOVERIFY=1` | skip the sha256 check of the archives |
//! | `KAPPA_GOLDEN_MANIFESTS` | the manifest directory (default `dev/oracle/golden`) |
//!
//! Each test binary is one harness, `l2_<test binary name>` (e.g.
//! `l2_oracle_kastor`). A record is `{"key": INPUT, "value": OUTPUT}`
//! named by the sha256 of the canonical JSON of `INPUT` (sorted keys,
//! ASCII, no spaces, bytes as `{"$b": base64}`: [`canon`], [`key`]).
//! golden.py's records are one file each (`rec/<hh>/<sha>.json`); the
//! Layer-2 tests make far more, so record mode appends them to
//! `recs-stage/<pid>.jsonl` and `golden.py pack` sorts them into 256 shards
//! `recs/<hh>.jsonl` (one record per line, `{"k": SHA, "key", "value"}`).
//! Replay reads both forms. A replayed input without a record is an error
//! (the test fails, it is never skipped).
//!
//! The archives are read in Rust (`lzma-rs` and a small tar reader): no
//! Python and no OCaml are needed to replay.
//!
//! Paths in keys and answers: the harness directory, the repository and
//! the temporary directory are written `@GOLDEN@`, `@REPO@`, `@TMP@` in the
//! records (record mode replaces them, replay puts the current ones back).

#![allow(clippy::panic)] // a missing record must fail the test that asked for it

use serde_json::{Map, Value};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

/// A file's modification time (seconds and nanoseconds since the epoch;
/// `st_mtime`/`st_mtime_nsec` on Unix), (0, 0) when unknown.
pub fn mtime_of(md: &std::fs::Metadata) -> (i64, i64) {
    match md.modified().ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()) {
        Some(d) => (d.as_secs() as i64, i64::from(d.subsec_nanos())),
        None => (0, 0),
    }
}

/// The golden-file mode
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Live,
    Replay,
    Record,
}

fn env_set(v: &str) -> bool {
    std::env::var_os(v).is_some_and(|x| !x.is_empty())
}

/// The mode of the environment (`KAPPA_GOLDEN`, `KAPPA_GOLDEN_RECORD`).
pub fn mode() -> Mode {
    match (env_set("KAPPA_GOLDEN"), env_set("KAPPA_GOLDEN_RECORD")) {
        (true, true) => panic!("golden: KAPPA_GOLDEN and KAPPA_GOLDEN_RECORD are exclusive"),
        (true, false) => Mode::Replay,
        (false, true) => Mode::Record,
        (false, false) => Mode::Live,
    }
}

/// True in replay mode (no OCaml may run).
pub fn replaying() -> bool {
    mode() == Mode::Replay
}

/// `patched` or `unpatched` (golden.py `flavour()`).
pub fn flavour() -> String {
    let patched_env = || env_set("KNOWN_DIFFS_PATCHED_BIN") && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0");
    match std::env::var("KAPPA_GOLDEN_FLAVOUR").ok().filter(|f| !f.is_empty()) {
        None if mode() == Mode::Record => if patched_env() { "patched" } else { "unpatched" }.to_string(),
        None => "patched".to_string(),
        Some(f) => {
            if f != "patched" && f != "unpatched" {
                panic!("golden: KAPPA_GOLDEN_FLAVOUR must be patched or unpatched, not {f:?}");
            }
            if mode() == Mode::Record && (f == "patched") != patched_env() {
                panic!("golden: record mode: flavour {f} but KNOWN_DIFFS_PATCHED_BIN is {}", if patched_env() { "set" } else { "unset" });
            }
            f
        }
    }
}

/// The repository root.
pub fn repo() -> PathBuf {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    p.canonicalize().unwrap_or(p)
}

// ---------------------------------------------------------------------------
// encoding: canonical JSON (= Python json.dumps(sort_keys=True,
// separators=(",", ":"), ensure_ascii=True)), sha256, base64

/// Bytes as a golden value: `{"$b": base64}` (golden.py `enc`).
pub fn b(bytes: &[u8]) -> Value {
    let mut m = Map::new();
    m.insert("$b".into(), Value::String(b64_encode(bytes)));
    Value::Object(m)
}

/// The bytes of a [`b`] value (a plain string gives its UTF-8 bytes).
pub fn unb(v: &Value) -> Vec<u8> {
    match v {
        Value::Object(m) if m.len() == 1 => match m.get("$b").and_then(Value::as_str) {
            Some(s) => b64_decode(s).unwrap_or_else(|| panic!("golden: bad base64 in a record")),
            None => panic!("golden: not a bytes value: {v}"),
        },
        Value::String(s) => s.as_bytes().to_vec(),
        _ => panic!("golden: not a bytes value: {v}"),
    }
}

/// The canonical JSON text of `v` (the text whose sha256 names a record).
pub fn canon(v: &Value) -> String {
    let mut s = String::new();
    canon_into(v, &mut s);
    s
}

fn canon_into(v: &Value, out: &mut String) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => {
            if let Some(f) = n.as_f64().filter(|_| n.is_f64()) {
                out.push_str(&py_float(f))
            } else {
                out.push_str(&n.to_string())
            }
        }
        Value::String(s) => canon_str(s, out),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon_into(x, out);
            }
            out.push(']');
        }
        Value::Object(m) => {
            let mut keys: Vec<&String> = m.keys().collect();
            keys.sort();
            out.push('{');
            for (i, k) in keys.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                canon_str(k, out);
                out.push(':');
                if let Some(x) = m.get(*k) {
                    canon_into(x, out);
                }
            }
            out.push('}');
        }
    }
}

fn canon_str(s: &str, out: &mut String) {
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 || (c as u32) > 0x7e => {
                let mut buf = [0u16; 2];
                for u in c.encode_utf16(&mut buf) {
                    out.push_str(&format!("\\u{:04x}", u));
                }
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

/// Python's `repr` of a float.
fn py_float(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let e = format!("{f:e}"); // shortest digits: "-1.5e-5"
    let (mant, exp) = e.split_once('e').unwrap_or((&e, "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let (neg, mant) = mant.strip_prefix('-').map_or((false, mant), |m| (true, m));
    let digits: String = mant.chars().filter(|c| *c != '.').collect();
    let sign = if neg { "-" } else { "" };
    if (-4..16).contains(&exp) {
        let n = digits.len() as i32;
        let s = if exp < 0 {
            format!("0.{}{}", "0".repeat((-exp - 1) as usize), digits)
        } else if exp + 1 >= n {
            format!("{}{}.0", digits, "0".repeat((exp + 1 - n) as usize))
        } else {
            format!("{}.{}", &digits[..(exp + 1) as usize], &digits[(exp + 1) as usize..])
        };
        format!("{sign}{s}")
    } else {
        let m = if digits.len() > 1 { format!("{}.{}", &digits[..1], &digits[1..]) } else { digits };
        format!("{sign}{m}e{}{:02}", if exp < 0 { '-' } else { '+' }, exp.abs())
    }
}

/// The sha256 (hex) of the canonical JSON of `v`: the record name.
pub fn key(v: &Value) -> String {
    hex(&sha256(canon(v).as_bytes()))
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64_encode(data: &[u8]) -> String {
    let mut s = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for i in 0..4 {
            if i <= c.len() {
                s.push(char::from(B64[((n >> (18 - 6 * i)) & 63) as usize]));
            } else {
                s.push('=');
            }
        }
    }
    s
}

fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let (mut acc, mut bits) = (0u32, 0);
    for c in s.bytes() {
        if c == b'=' {
            break;
        }
        let v = B64.iter().position(|&x| x == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}

/// SHA-256 (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(data);
    h.finish()
}

struct Sha256 {
    st: [u32; 8],
    buf: Vec<u8>,
    len: u64,
}

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98,
    0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786,
    0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8,
    0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13,
    0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819,
    0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a,
    0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
    0xc67178f2,
];

impl Sha256 {
    fn new() -> Sha256 {
        Sha256 {
            st: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19],
            buf: Vec::with_capacity(64),
            len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.buf.is_empty() {
            let n = (64 - self.buf.len()).min(data.len());
            self.buf.extend_from_slice(&data[..n]);
            data = &data[n..];
            if self.buf.len() == 64 {
                let blk = std::mem::take(&mut self.buf);
                self.block(&blk);
                self.buf = blk;
                self.buf.clear();
            }
        }
        while data.len() >= 64 {
            self.block(&data[..64]);
            data = &data[64..];
        }
        self.buf.extend_from_slice(data);
    }

    fn block(&mut self, blk: &[u8]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([blk[4 * i], blk[4 * i + 1], blk[4 * i + 2], blk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.st;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        for (s, x) in self.st.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *s = s.wrapping_add(x);
        }
    }

    fn finish(mut self) -> [u8; 32] {
        let bits = self.len.wrapping_mul(8);
        let mut pad = vec![0x80u8];
        while (self.len as usize + pad.len()) % 64 != 56 {
            pad.push(0);
        }
        pad.extend_from_slice(&bits.to_be_bytes());
        let len = self.len;
        self.update(&pad);
        self.len = len;
        let mut out = [0u8; 32];
        for (i, s) in self.st.iter().enumerate() {
            out[4 * i..4 * i + 4].copy_from_slice(&s.to_be_bytes());
        }
        out
    }
}

fn sha256_file(p: &Path) -> std::io::Result<String> {
    let mut f = std::fs::File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finish()))
}

// ---------------------------------------------------------------------------
// sets: manifest, extraction (tar.xz, in Rust)

fn set_dir() -> PathBuf {
    let p = PathBuf::from(std::env::var_os("KAPPA_GOLDEN").unwrap_or_default());
    p.canonicalize().unwrap_or(p)
}

fn manifest_dir() -> PathBuf {
    std::env::var_os("KAPPA_GOLDEN_MANIFESTS")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| repo().join("dev/oracle/golden"))
}

fn cache_dir() -> PathBuf {
    match std::env::var_os("KAPPA_GOLDEN_CACHE").filter(|v| !v.is_empty()) {
        Some(c) => PathBuf::from(c),
        None => std::env::temp_dir().join("kappa-golden"),
    }
}

fn fail<T>(msg: String) -> T {
    panic!("golden: {msg}")
}

/// Replay: the extracted directory of `harness` (flavour [`flavour`]),
/// extracted once per cache directory under a file lock after its sha256
/// was checked against the checked-in manifest (golden.py `extracted`).
pub fn extracted(harness: &str) -> PathBuf {
    extracted_fl(harness, &flavour())
}

fn extracted_fl(harness: &str, fl: &str) -> PathBuf {
    let set = set_dir();
    let rel = format!("{fl}/{harness}.tar.xz");
    let arc = set.join(&rel);
    if !arc.is_file() {
        fail::<()>(format!("golden set {} has no {rel}", set.display()));
    }
    let sid = set.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let mp = manifest_dir().join(format!("{sid}.json"));
    let m: Value = std::fs::read(&mp)
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_else(|| fail(format!("no manifest {} for the golden set {sid}", mp.display())));
    let sha = m["archives"][&rel]["sha256"]
        .as_str()
        .unwrap_or_else(|| fail(format!("manifest {} does not list {rel}", mp.display())))
        .to_string();
    let cache = cache_dir();
    let dest = cache.join(&sha[..24]);
    let root = dest.join(harness);
    if dest.join(".complete").exists() {
        return root;
    }
    std::fs::create_dir_all(&cache).unwrap_or_else(|e| fail(format!("{}: {e}", cache.display())));
    let lock = std::fs::File::create(cache.join(format!("{}.lock", &sha[..24])))
        .unwrap_or_else(|e| fail(format!("lock in {}: {e}", cache.display())));
    lock.lock().unwrap_or_else(|e| fail(format!("lock: {e}")));
    if !dest.join(".complete").exists() {
        if std::env::var("KAPPA_GOLDEN_NOVERIFY").as_deref() != Ok("1") {
            let s = sha256_file(&arc).unwrap_or_else(|e| fail(format!("{}: {e}", arc.display())));
            if s != sha {
                fail::<()>(format!("{}: sha256 {s}, manifest says {sha}", arc.display()));
            }
        }
        let tmp = cache.join(format!("{}.part", &sha[..24]));
        if tmp.exists() {
            let _ = std::fs::remove_dir_all(&tmp);
        }
        std::fs::create_dir_all(&tmp).unwrap_or_else(|e| fail(format!("{}: {e}", tmp.display())));
        let f = std::fs::File::open(&arc).unwrap_or_else(|e| fail(format!("{}: {e}", arc.display())));
        let mut sink = TarSink::new(tmp.clone());
        lzma_rs::xz_decompress(&mut std::io::BufReader::new(f), &mut sink)
            .unwrap_or_else(|e| fail(format!("{}: xz: {e:?}", arc.display())));
        sink.finish().unwrap_or_else(|e| fail(format!("{}: tar: {e}", arc.display())));
        std::fs::rename(&tmp, &dest).unwrap_or_else(|e| fail(format!("{}: {e}", dest.display())));
        std::fs::write(dest.join(".complete"), format!("{sha}\n")).unwrap_or_else(|e| fail(format!("{e}")));
    }
    let _ = lock.unlock();
    root
}

/// A streaming tar reader (ustar + PAX `path`/`size`, GNU long names),
/// fed with the decompressed bytes; writes regular files, directories and
/// symbolic links under `dest`.
struct TarSink {
    dest: PathBuf,
    buf: Vec<u8>,
    /// the current member: (path, remaining bytes, padded size, open file)
    cur: Option<(usize, usize, Option<std::fs::File>)>,
    pax_path: Option<String>,
    pax_size: Option<usize>,
    /// a PAX or GNU long-name member being read: (kind, size)
    meta: Option<(u8, usize)>,
    done: bool,
}

impl TarSink {
    fn new(dest: PathBuf) -> TarSink {
        TarSink { dest, buf: Vec::new(), cur: None, pax_path: None, pax_size: None, meta: None, done: false }
    }

    fn safe(&self, name: &str) -> std::io::Result<PathBuf> {
        let name = name.trim_start_matches("./");
        if name.starts_with('/') || name.split('/').any(|c| c == "..") {
            return Err(std::io::Error::other(format!("bad member {name}")));
        }
        Ok(self.dest.join(name))
    }

    fn process(&mut self) -> std::io::Result<()> {
        let mut pos = 0;
        loop {
            if self.done {
                pos = self.buf.len();
                break;
            }
            if let Some((rem, pad, file)) = &mut self.cur {
                let avail = self.buf.len() - pos;
                if *rem > 0 {
                    let n = (*rem).min(avail);
                    if let Some(f) = file {
                        f.write_all(&self.buf[pos..pos + n])?;
                    }
                    pos += n;
                    *rem -= n;
                    *pad -= n;
                    if *rem > 0 {
                        break;
                    }
                }
                let avail = self.buf.len() - pos;
                let n = (*pad).min(avail);
                pos += n;
                *pad -= n;
                if *pad > 0 {
                    break;
                }
                self.cur = None;
                continue;
            }
            if let Some((kind, size)) = self.meta {
                let padded = size.div_ceil(512) * 512;
                if self.buf.len() - pos < padded {
                    break;
                }
                let data = self.buf[pos..pos + size].to_vec();
                pos += padded;
                self.meta = None;
                if kind == b'L' {
                    let s = String::from_utf8_lossy(&data);
                    self.pax_path = Some(s.trim_end_matches('\0').to_string());
                } else if kind == b'x' {
                    self.pax(&data);
                }
                continue;
            }
            if self.buf.len() - pos < 512 {
                break;
            }
            let h = self.buf[pos..pos + 512].to_vec();
            pos += 512;
            if h.iter().all(|&c| c == 0) {
                self.done = true;
                continue;
            }
            let field = |a: usize, n: usize| -> String {
                let f = &h[a..a + n];
                let e = f.iter().position(|&c| c == 0).unwrap_or(n);
                String::from_utf8_lossy(&f[..e]).to_string()
            };
            let size = if h[124] & 0x80 != 0 {
                h[125..136].iter().fold(0usize, |a, &c| (a << 8) | c as usize)
            } else {
                usize::from_str_radix(field(124, 12).trim_matches(|c: char| c == ' ' || c == '\0'), 8).unwrap_or(0)
            };
            let size = self.pax_size.take().unwrap_or(size);
            let kind = h[156];
            if kind == b'x' || kind == b'L' {
                self.meta = Some((kind, size));
                continue;
            }
            if kind == b'g' {
                self.meta = Some((b'g', size));
                continue;
            }
            let name = match self.pax_path.take() {
                Some(p) => p,
                None => {
                    let (n, pre) = (field(0, 100), field(345, 155));
                    if &h[257..262] == b"ustar" && !pre.is_empty() {
                        format!("{pre}/{n}")
                    } else {
                        n
                    }
                }
            };
            let path = self.safe(&name)?;
            let mode = u32::from_str_radix(field(100, 8).trim_matches(|c: char| c == ' ' || c == '\0'), 8).unwrap_or(0o644);
            let mut file = None;
            match kind {
                b'5' => std::fs::create_dir_all(&path)?,
                b'2' => {
                    if let Some(d) = path.parent() {
                        std::fs::create_dir_all(d)?;
                    }
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(field(157, 100), &path)?;
                    #[cfg(not(unix))]
                    return Err(std::io::Error::new(std::io::ErrorKind::Unsupported, "golden archive with a symlink: Unix only"));
                }
                b'0' | 0 | b'7' => {
                    if let Some(d) = path.parent() {
                        std::fs::create_dir_all(d)?;
                    }
                    let f = std::fs::File::create(&path)?;
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::PermissionsExt;
                        f.set_permissions(std::fs::Permissions::from_mode(mode & 0o777 | 0o600))?;
                    }
                    #[cfg(not(unix))]
                    let _ = mode;
                    file = Some(f);
                }
                _ => {}
            }
            self.cur = Some((size, size.div_ceil(512) * 512, file));
        }
        self.buf.drain(..pos);
        Ok(())
    }

    fn pax(&mut self, data: &[u8]) {
        let mut rest = data;
        while !rest.is_empty() {
            let Some(sp) = rest.iter().position(|&c| c == b' ') else { break };
            let len: usize = std::str::from_utf8(&rest[..sp]).ok().and_then(|s| s.parse().ok()).unwrap_or(0);
            if len == 0 || len > rest.len() {
                break;
            }
            let rec = &rest[sp + 1..len - 1];
            if let Some(eq) = rec.iter().position(|&c| c == b'=') {
                let (k, v) = (&rec[..eq], &rec[eq + 1..]);
                match k {
                    b"path" => self.pax_path = Some(String::from_utf8_lossy(v).to_string()),
                    b"size" => self.pax_size = std::str::from_utf8(v).ok().and_then(|s| s.parse().ok()),
                    _ => {}
                }
            }
            rest = &rest[len..];
        }
    }

    fn finish(mut self) -> std::io::Result<()> {
        self.process()?;
        if self.cur.is_some() || self.meta.is_some() {
            return Err(std::io::Error::other("truncated archive"));
        }
        Ok(())
    }
}

impl Write for TarSink {
    fn write(&mut self, data: &[u8]) -> std::io::Result<usize> {
        self.buf.extend_from_slice(data);
        if self.buf.len() >= 1 << 16 {
            self.process()?;
        }
        Ok(data.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// Record mode: the staging directory of `harness` (created).
pub fn staging(harness: &str) -> PathBuf {
    let s = PathBuf::from(std::env::var_os("KAPPA_GOLDEN_RECORD").unwrap_or_default());
    let d = std::path::absolute(&s).unwrap_or(s).join(flavour()).join(harness);
    std::fs::create_dir_all(&d).unwrap_or_else(|e| fail(format!("{}: {e}", d.display())));
    d
}

/// The directory of `harness`: replay the extracted one, record the
/// staging one; `None` in live mode.
pub fn harness_dir(harness: &str) -> Option<PathBuf> {
    match mode() {
        Mode::Live => None,
        Mode::Replay => Some(extracted(harness)),
        Mode::Record => Some(staging(harness)),
    }
}

// ---------------------------------------------------------------------------
// the store of a harness

/// The records of one harness.
pub struct Store {
    pub harness: String,
    pub mode: Mode,
    pub root: PathBuf,
    /// record mode: the sha256 of each recorded key's value (one line per
    /// key, a second different value is a conflict)
    seen: Mutex<HashMap<String, String>>,
    out: Mutex<Option<std::fs::File>>,
    /// replay: the loaded shards `recs/<hh>.jsonl` (bytes, line ranges by key)
    shards: Mutex<HashMap<String, Arc<Shard>>>,
    subst: Vec<(String, &'static str)>,
    /// record mode: the content hashes of input files, by (path, mtime, size)
    file_memo: Mutex<HashMap<(PathBuf, i64, i64, u64), String>>,
}

struct Shard {
    data: Vec<u8>,
    index: HashMap<String, (usize, usize)>,
}

fn path_str(p: &Path) -> String {
    p.to_string_lossy().trim_end_matches('/').to_string()
}

impl Store {
    fn new(harness: &str) -> Store {
        let mode = mode();
        let root = match mode {
            Mode::Replay => extracted(harness),
            _ => staging(harness),
        };
        let mut subst: Vec<(String, &'static str)> = Vec::new();
        let mut add = |p: PathBuf, m: &'static str| {
            for q in [p.clone(), p.canonicalize().unwrap_or(p)] {
                let s = path_str(&q);
                if s.len() > 1 && !subst.iter().any(|(x, _)| *x == s) {
                    subst.push((s, m));
                }
            }
        };
        add(root.clone(), "@GOLDEN@");
        add(repo(), "@REPO@");
        add(std::env::temp_dir(), "@TMP@");
        // longest first: a directory inside another one is replaced first
        subst.sort_by_key(|a| std::cmp::Reverse(a.0.len()));
        Store {
            harness: harness.to_string(),
            mode,
            root,
            seen: Mutex::new(HashMap::new()),
            out: Mutex::new(None),
            shards: Mutex::new(HashMap::new()),
            subst,
            file_memo: Mutex::new(HashMap::new()),
        }
    }

    /// `files/REL` of the harness (frozen inputs).
    pub fn files(&self, rel: &str) -> PathBuf {
        let p = self.root.join("files");
        if rel.is_empty() {
            p
        } else {
            p.join(rel)
        }
    }

    /// `text` with the harness, repository and temporary directories as
    /// `@GOLDEN@`, `@REPO@`, `@TMP@` (paths followed by `/` or the end of
    /// a path component).
    pub fn norm(&self, text: &str) -> String {
        let mut t = text.to_string();
        for (from, to) in &self.subst {
            if t.contains(from.as_str()) {
                t = replace_dir(&t, from, to);
            }
        }
        t
    }

    /// The inverse of [`Store::norm`] (the first path of each marker).
    pub fn denorm(&self, text: &str) -> String {
        let mut t = text.to_string();
        for m in ["@GOLDEN@", "@REPO@", "@TMP@"] {
            if t.contains(m) {
                if let Some((from, _)) = self.subst.iter().find(|(_, x)| *x == m) {
                    t = t.replace(m, from);
                }
            }
        }
        t
    }

    /// Normalize every string of a JSON value ([`Store::norm`]).
    pub fn norm_value(&self, v: &Value) -> Value {
        map_strings(v, &|s| self.norm(s))
    }

    /// [`Store::denorm`] on every string of a JSON value.
    pub fn denorm_value(&self, v: &Value) -> Value {
        map_strings(v, &|s| self.denorm(s))
    }

    fn rec_path(&self, k: &str) -> PathBuf {
        self.root.join("rec").join(&k[..2]).join(format!("{k}.json"))
    }

    fn shard(&self, hh: &str) -> Arc<Shard> {
        let mut g = self.shards.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(s) = g.get(hh) {
            return s.clone();
        }
        let data = std::fs::read(self.root.join("recs").join(format!("{hh}.jsonl"))).unwrap_or_default();
        let mut index = HashMap::new();
        let mut a = 0;
        while a < data.len() {
            let e = data[a..].iter().position(|&c| c == b'\n').map_or(data.len(), |i| a + i);
            // a line starts with {"k":"<64 hex>"
            if e - a > 72 && data[a..].starts_with(b"{\"k\":\"") {
                index.insert(String::from_utf8_lossy(&data[a + 6..a + 70]).to_string(), (a, e));
            }
            a = e + 1;
        }
        let s = Arc::new(Shard { data, index });
        g.insert(hh.to_string(), s.clone());
        s
    }

    /// Replay: the recorded value of `keyobj` (`None` when there is none).
    pub fn get(&self, keyobj: &Value) -> Option<Value> {
        let k = key(keyobj);
        if let Ok(b) = std::fs::read(self.rec_path(&k)) {
            let v: Value = serde_json::from_slice(&b).ok()?;
            return v.get("value").cloned();
        }
        let sh = self.shard(&k[..2]);
        let &(a, e) = sh.index.get(&k)?;
        let v: Value = serde_json::from_slice(&sh.data[a..e]).ok()?;
        v.get("value").cloned()
    }

    /// Record: append a record (once per key; a second, different value
    /// for the same key is reported as a conflict and also written, so
    /// that `golden.py pack` refuses the stage).
    pub fn put(&self, keyobj: &Value, value: &Value, name: Option<&str>) {
        let k = key(keyobj);
        let vh = key(value);
        {
            let mut seen = self.seen.lock().unwrap_or_else(|e| e.into_inner());
            match seen.get(&k) {
                Some(h) if *h == vh => return,
                Some(_) => eprintln!("golden: CONFLICT in {}: key {k} recorded with two values: {}", self.harness, &canon(keyobj)[..canon(keyobj).len().min(300)]),
                None => {}
            }
            seen.insert(k.clone(), vh);
        }
        let mut line = String::from("{\"k\":\"");
        line.push_str(&k);
        line.push_str("\",\"key\":");
        line.push_str(&serde_json::to_string(keyobj).unwrap_or_default());
        line.push_str(",\"value\":");
        line.push_str(&serde_json::to_string(value).unwrap_or_default());
        if let Some(n) = name {
            line.push_str(",\"name\":");
            line.push_str(&serde_json::to_string(n).unwrap_or_default());
        }
        line.push_str("}\n");
        let mut g = self.out.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            let d = self.root.join("recs-stage");
            std::fs::create_dir_all(&d).unwrap_or_else(|e| fail(format!("{}: {e}", d.display())));
            let p = d.join(format!("{}.jsonl", std::process::id()));
            *g = Some(
                std::fs::OpenOptions::new()
                    .create(true)
                    .append(true)
                    .open(&p)
                    .unwrap_or_else(|e| fail(format!("{}: {e}", p.display()))),
            );
        }
        if let Some(f) = g.as_mut() {
            f.write_all(line.as_bytes()).unwrap_or_else(|e| fail(format!("record write: {e}")));
        }
    }

    /// The value for `keyobj`: `live()` recorded (record mode) or the
    /// record (replay; a missing record panics: the test fails).
    pub fn call(&self, keyobj: &Value, live: impl FnOnce() -> Value) -> Value {
        match self.mode {
            Mode::Replay => self.get(keyobj).unwrap_or_else(|| {
                panic!(
                    "golden {}: no record {} for {}",
                    self.harness,
                    key(keyobj),
                    canon(keyobj).chars().take(4000).collect::<String>()
                )
            }),
            _ => {
                let v = live();
                self.put(keyobj, &v, None);
                v
            }
        }
    }

    /// The key of one oracle request: `{"oracle": ROLE, "req": TEXT,
    /// "files": {PATH: SHA}}` (normalized; `files` only when the request
    /// names existing files), plus `extra` members.
    pub fn request_key(&self, role: &str, req: &Value, extra: &[(&str, Value)]) -> Value {
        let mut k = Map::new();
        k.insert("oracle".into(), Value::String(role.to_string()));
        k.insert("req".into(), Value::String(self.norm(&req.to_string())));
        let files = self.file_hashes(req);
        if !files.is_empty() {
            k.insert("files".into(), Value::Object(files));
        }
        for (n, v) in extra {
            k.insert((*n).to_string(), v.clone());
        }
        Value::Object(k)
    }

    /// The content hashes of the files that strings of `req` name
    /// (relative to the current directory or absolute), by normalized path.
    /// The members named `out` (files the oracle writes) are not inputs.
    pub fn file_hashes(&self, req: &Value) -> Map<String, Value> {
        let mut outs = Vec::new();
        collect_member_strings(req, "out", &mut outs);
        self.named_files(req).into_iter().filter(|(p, _, _)| !outs.contains(&p.as_str())).map(|(_, n, h)| (n, Value::String(h))).collect()
    }

    /// The files under the directories that members named `dir` of `req`
    /// name (output directories of the oracles): (path, normalized path,
    /// sha256).
    pub fn dir_files(&self, req: &Value) -> Vec<(String, String, String)> {
        let mut dirs = Vec::new();
        collect_member_strings(req, "dir", &mut dirs);
        let mut out = Vec::new();
        fn walk(d: &Path, out: &mut Vec<PathBuf>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, out);
                } else {
                    out.push(p);
                }
            }
        }
        for d in dirs {
            let mut fs = Vec::new();
            walk(Path::new(d), &mut fs);
            fs.sort();
            // KaSa's profiling.html holds timings (no test compares it)
            fs.retain(|f| f.file_name().is_none_or(|n| n != "profiling.html"));
            for f in fs {
                let Ok(bytes) = std::fs::read(&f) else { continue };
                let ps = f.to_string_lossy().to_string();
                let n = self.norm(&ps);
                out.push((ps, n, hex(&sha256(&bytes))));
            }
        }
        out
    }

    /// The files that strings of `req` name: (path, normalized path, sha256).
    pub fn named_files(&self, req: &Value) -> Vec<(String, String, String)> {
        let mut out = Vec::new();
        let mut strs = Vec::new();
        collect_strings(req, &mut strs);
        for s in strs {
            if s.len() > 1024 || s.contains('\n') || s.contains('\0') || !(s.contains('/') || s.contains('.')) {
                continue;
            }
            let p = Path::new(s);
            let Ok(md) = std::fs::metadata(p) else { continue };
            if !md.is_file() {
                continue;
            }
            let (ms, mns) = mtime_of(&md);
            let id = (std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf()), ms, mns, md.len());
            let memo = self.file_memo.lock().unwrap_or_else(|e| e.into_inner()).get(&id).cloned();
            let h = match memo {
                Some(h) => h,
                None => {
                    let Ok(h) = sha256_file(p) else { continue };
                    self.file_memo.lock().unwrap_or_else(|e| e.into_inner()).insert(id, h.clone());
                    h
                }
            };
            if !out.iter().any(|(x, _, _): &(String, String, String)| x == s) {
                out.push((s.to_string(), self.norm(s), h));
            }
        }
        out
    }
}

fn replace_dir(t: &str, from: &str, to: &str) -> String {
    let mut out = String::with_capacity(t.len());
    let mut rest = t;
    while let Some(i) = rest.find(from) {
        let after = &rest[i + from.len()..];
        let boundary = after.is_empty() || !after.starts_with(|c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.');
        out.push_str(&rest[..i]);
        out.push_str(if boundary { to } else { from });
        rest = after;
    }
    out.push_str(rest);
    out
}

fn map_strings(v: &Value, f: &dyn Fn(&str) -> String) -> Value {
    match v {
        Value::String(s) => Value::String(f(s)),
        Value::Array(a) => Value::Array(a.iter().map(|x| map_strings(x, f)).collect()),
        Value::Object(m) => Value::Object(m.iter().map(|(k, x)| (f(k), map_strings(x, f))).collect()),
        x => x.clone(),
    }
}

/// The string values (or string elements of list values) of the members
/// named `name`, at any depth.
fn collect_member_strings<'a>(v: &'a Value, name: &str, out: &mut Vec<&'a str>) {
    match v {
        Value::Array(a) => a.iter().for_each(|x| collect_member_strings(x, name, out)),
        Value::Object(m) => {
            for (k, x) in m {
                if k == name {
                    match x {
                        Value::String(s) => out.push(s),
                        Value::Array(a) => out.extend(a.iter().filter_map(Value::as_str)),
                        _ => {}
                    }
                }
                collect_member_strings(x, name, out);
            }
        }
        _ => {}
    }
}

fn collect_strings<'a>(v: &'a Value, out: &mut Vec<&'a str>) {
    match v {
        Value::String(s) => out.push(s),
        Value::Array(a) => a.iter().for_each(|x| collect_strings(x, out)),
        Value::Object(m) => m.values().for_each(|x| collect_strings(x, out)),
        _ => {}
    }
}

static STORES: OnceLock<Mutex<HashMap<String, &'static Store>>> = OnceLock::new();

/// The [`Store`] of `harness` in replay or record mode, `None` live.
pub fn store_for(harness: &str) -> Option<&'static Store> {
    if mode() == Mode::Live {
        return None;
    }
    let mut g = STORES.get_or_init(|| Mutex::new(HashMap::new())).lock().unwrap_or_else(|e| e.into_inner());
    if let Some(s) = g.get(harness) {
        return Some(s);
    }
    let s: &'static Store = Box::leak(Box::new(Store::new(harness)));
    g.insert(harness.to_string(), s);
    Some(s)
}

/// The harness name of this test binary: `l2_` and the executable's name
/// without cargo's `-<hash>` suffix (`KAPPA_GOLDEN_HARNESS` overrides it).
pub fn this_harness() -> String {
    if let Ok(h) = std::env::var("KAPPA_GOLDEN_HARNESS") {
        if !h.is_empty() {
            return h;
        }
    }
    let exe = std::env::current_exe().ok().and_then(|p| p.file_name().map(|n| n.to_string_lossy().to_string())).unwrap_or_default();
    let base = match exe.rsplit_once('-') {
        Some((a, h)) if h.len() == 16 && h.bytes().all(|c| c.is_ascii_hexdigit()) => a.to_string(),
        _ => exe,
    };
    format!("l2_{base}")
}

/// A name for this run's scratch files: the process id live, `golden` in
/// record and replay mode (the paths a test sends to the oracle are part
/// of the record keys, and OCaml's answers may quote them).
pub fn run_id() -> String {
    match mode() {
        Mode::Live => std::process::id().to_string(),
        _ => "golden".to_string(),
    }
}

/// The [`Store`] of this test binary ([`this_harness`]).
pub fn store() -> Option<&'static Store> {
    store_for(&this_harness())
}

/// The OCaml output for `keyobj`: `live()` in live mode, `live()` recorded
/// in record mode, the record in replay mode (missing: the test fails).
/// The key and value are recorded as given (see [`Store::norm_value`]).
pub fn call(keyobj: &Value, live: impl FnOnce() -> Value) -> Value {
    match store() {
        None => live(),
        Some(s) => s.call(keyobj, live),
    }
}

/// The frozen input directory `files/REL` of this test binary (record:
/// in the stage, to be filled; replay: extracted). `None` live.
pub fn files(rel: &str) -> Option<PathBuf> {
    store().map(|s| s.files(rel))
}

/// An OCaml run whose result is one file `out` (e.g. a trace written by
/// the OCaml KaSim): `live()` runs it (live and record mode: the file's
/// bytes, or its absence, are recorded under `keyobj`); replay writes the
/// recorded file. True when `out` exists afterwards.
pub fn ocaml_file(keyobj: &Value, out: &Path, live: impl FnOnce()) -> bool {
    let Some(st) = store() else {
        live();
        return out.exists();
    };
    let v = st.call(keyobj, || {
        live();
        std::fs::read(out).map_or(Value::Null, |bytes| b(&bytes))
    });
    if st.mode == Mode::Replay && !v.is_null() {
        if let Some(d) = out.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        // threads of one test may ask for the same file while another reads
        // (hashes) it: leave identical content alone, replace atomically
        let bytes = unb(&v);
        if std::fs::read(out).ok().as_deref() != Some(&bytes[..]) {
            let tmp = out.with_extension(format!("golden-tmp-{}-{:?}", std::process::id(), std::thread::current().id()));
            std::fs::write(&tmp, &bytes)
                .and_then(|()| std::fs::rename(&tmp, out))
                .unwrap_or_else(|e| fail(format!("{}: {e}", out.display())));
        }
    }
    !v.is_null()
}

/// `[relative or given path, sha256]` of a file: a golden key part
/// standing for a file's content.
pub fn file_key(path: &Path) -> Value {
    let h = std::fs::read(path).map(|b| hex(&sha256(&b))).unwrap_or_default();
    let s = store().map_or_else(|| path.to_string_lossy().to_string(), |st| st.norm(&path.to_string_lossy()));
    Value::Array(vec![Value::String(s), Value::String(h)])
}

/// `s` with every `from` replaced by `to`.
pub fn replace_bytes(s: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    if from.is_empty() {
        return s.to_vec();
    }
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

/// Bytes an OCaml run wrote, as a golden value, with its work directory
/// `dir` written `@WORK@` (the inverse is [`work_in`]).
pub fn work_out(bytes: &[u8], dir: &Path) -> Value {
    b(&replace_bytes(bytes, dir.as_os_str().as_encoded_bytes(), b"@WORK@"))
}

/// The bytes of a [`work_out`] value, with `@WORK@` replaced by `dir`.
pub fn work_in(v: &Value, dir: &Path) -> Vec<u8> {
    replace_bytes(&unb(v), b"@WORK@", dir.as_os_str().as_encoded_bytes())
}

/// The files under `dir` as `{relative path: bytes}` (sorted).
pub fn snapshot_dir(dir: &Path) -> Value {
    fn walk(d: &Path, root: &Path, out: &mut Map<String, Value>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        let mut es: Vec<_> = rd.flatten().map(|e| e.path()).collect();
        es.sort();
        for p in es {
            if p.is_dir() {
                walk(&p, root, out);
            } else if let Ok(bytes) = std::fs::read(&p) {
                let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().to_string();
                out.insert(rel, b(&bytes));
            }
        }
    }
    let mut m = Map::new();
    walk(dir, dir, &mut m);
    Value::Object(m)
}

/// Write a [`snapshot_dir`] value under `dir`.
pub fn restore_dir(dir: &Path, v: &Value) {
    if let Some(m) = v.as_object() {
        for (rel, bytes) in m {
            let p = dir.join(rel);
            if let Some(d) = p.parent() {
                let _ = std::fs::create_dir_all(d);
            }
            std::fs::write(&p, unb(bytes)).unwrap_or_else(|e| fail(format!("{}: {e}", p.display())));
        }
    }
}

/// Record mode, patched flavour: write the patched oracle's metadata
/// (PATCHES, KASA_PATCHES, the list of its executables) into the `meta`
/// harness, as golden.py `record-meta` does.
fn record_meta(p: &Path) {
    let d = staging("meta").join("files").join("patched-bin");
    if d.join("LISTING").exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&d);
    let mut names = Vec::new();
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let q = e.path();
            if q.is_dir() {
                if e.file_name() != "src" {
                    walk(&q, root, out);
                }
            } else {
                #[cfg(unix)]
                let exec = {
                    use std::os::unix::fs::PermissionsExt;
                    q.metadata().is_ok_and(|m| m.permissions().mode() & 0o111 != 0)
                };
                #[cfg(not(unix))]
                let exec = q.extension().is_some_and(|e| e == "exe");
                if exec {
                    out.push(q.strip_prefix(root).unwrap_or(&q).to_string_lossy().to_string());
                }
            }
        }
    }
    walk(p, p, &mut names);
    names.sort();
    let _ = std::fs::write(d.join("LISTING"), names.join("\n") + "\n");
    for f in ["PATCHES", "KASA_PATCHES"] {
        if let Ok(b) = std::fs::read(p.join(f)) {
            let _ = std::fs::write(d.join(f), b);
        }
    }
}

/// The patched oracle directory, for the tests: `$KNOWN_DIFFS_PATCHED_BIN`
/// (live and record mode), or in replay mode (patched flavour) a directory
/// of stub executables made from the recorded metadata (`PATCHES`,
/// `KASA_PATCHES` and the names of the executables: golden.py
/// `stub-patched-bin`); `None` without one (unpatched flavour).
pub fn patched_bin() -> Option<PathBuf> {
    match mode() {
        Mode::Replay => {
            static STUB: OnceLock<Option<PathBuf>> = OnceLock::new();
            STUB.get_or_init(stub_patched_bin).clone()
        }
        m => {
            let p = PathBuf::from(std::env::var_os("KNOWN_DIFFS_PATCHED_BIN").filter(|v| !v.is_empty())?);
            if m == Mode::Record && p.is_dir() && flavour() == "patched" {
                record_meta(&p);
            }
            Some(p)
        }
    }
}

fn stub_patched_bin() -> Option<PathBuf> {
    let fl = flavour();
    if !set_dir().join(&fl).join("meta.tar.xz").is_file() {
        return None;
    }
    let root = extracted_fl("meta", &fl);
    let src = root.join("files").join("patched-bin");
    let dest = root.parent().map_or_else(|| root.join("stub"), |d| d.join("stub-patched-bin"));
    if dest.is_dir() {
        return Some(dest);
    }
    let tmp = PathBuf::from(format!("{}.{}", dest.display(), std::process::id()));
    let _ = std::fs::create_dir_all(&tmp);
    let listing = std::fs::read_to_string(src.join("LISTING")).unwrap_or_default();
    for n in listing.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let p = tmp.join(n);
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&p, format!("#!/bin/sh\necho 'golden stub of the patched OCaml {n}: not runnable' >&2\nexit 125\n"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755));
        }
    }
    for f in ["PATCHES", "KASA_PATCHES"] {
        if let Ok(b) = std::fs::read(src.join(f)) {
            let _ = std::fs::write(tmp.join(f), b);
        }
    }
    if std::fs::rename(&tmp, &dest).is_err() {
        let _ = std::fs::remove_dir_all(&tmp);
    }
    Some(dest)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn sha256_vectors() {
        assert_eq!(hex(&sha256(b"")), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
        assert_eq!(hex(&sha256(b"abc")), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        let long = vec![b'a'; 1_000_000];
        assert_eq!(hex(&sha256(&long)), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
        let mut h = Sha256::new();
        for c in long.chunks(77) {
            h.update(c);
        }
        assert_eq!(hex(&h.finish()), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    }

    #[test]
    fn base64_round_trip() {
        for n in 0..20 {
            let d: Vec<u8> = (0..n).map(|i| (i * 37 + 5) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&d)).unwrap(), d);
        }
        assert_eq!(b64_encode(b"\x00\xff"), "AP8=");
    }

    #[test]
    fn canonical_json_is_python_s() {
        // python3 -c 'import json; print(json.dumps(X, sort_keys=True, separators=(",",":"), ensure_ascii=True))'
        let v = json!({"b": [1, -2, 2.5, 1e-5, 1e16, 100.0, true, null], "a": "x\"\\\n\t\u{1}é\u{1F600}\u{7f}/"});
        assert_eq!(
            canon(&v),
            r#"{"a":"x\"\\\n\t\u0001\u00e9\ud83d\ude00\u007f/","b":[1,-2,2.5,1e-05,1e+16,100.0,true,null]}"#
        );
        // golden.py: key({"in": b"q"}) (python3 -c 'import sys; sys.path.insert(0,"dev/oracle"); import golden; print(golden.key({"in": b"q"}))')
        assert_eq!(canon(&json!({"in": b(b"q")})), r#"{"in":{"$b":"cQ=="}}"#);
    }

    #[test]
    fn replace_dir_boundaries() {
        assert_eq!(replace_dir("/a/b/c /a/bc /a/b", "/a/b", "@R@"), "@R@/c /a/bc @R@");
    }
}
