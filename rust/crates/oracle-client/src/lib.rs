//! Client for the OCaml oracle executable (`dev/oracle/kappa_oracle.exe`).
//!
//! The oracle is located through `KAPPA_ORACLE`, or defaults to the dune build
//! output of this repository. Tests that need the oracle **fail** when it is
//! missing (a silently skipped differential test is worse than none), and in
//! golden replay (`KAPPA_GOLDEN`) a missing record fails too.
//!
//! The one explicit way out is **`KAPPA_ORACLE=none`** (Phase 13, for CI and
//! any machine with neither OCaml nor a golden set; `KAPPA_SKIP_ORACLE=1` is
//! the older spelling): every test that compares with OCaml returns at once
//! through [`skip_requested`] and says so on stderr (`SKIP (KAPPA_ORACLE=none)
//! ...`, written past the test harness's output capture, so it shows in
//! `cargo test` logs); the other tests run as usual. It cannot be combined
//! with `KAPPA_GOLDEN` or `KAPPA_GOLDEN_RECORD`.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub mod golden;
pub mod harness;

/// A running oracle, or (golden replay, `KAPPA_GOLDEN`) its recorded
/// answers ([`golden`]): the same requests get the same answers, and no
/// OCaml process is started.
pub struct Oracle {
    live: Option<Live>,
    /// golden record/replay: the store and the oracle's role (`dev/NAME`,
    /// `patched/NAME`)
    golden: Option<(&'static golden::Store, String)>,
    /// replay: the recorded session answered "closed its output" (the
    /// process died); later requests fail as writes to a dead process do
    dead: bool,
}

struct Live {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

#[derive(Debug)]
pub enum OracleError {
    NotFound(PathBuf),
    /// `KAPPA_ORACLE=none`: a test spawned the oracle without asking
    /// [`skip_requested`] first
    Disabled(PathBuf),
    Io(std::io::Error),
    Protocol(String),
}

impl std::fmt::Display for OracleError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OracleError::NotFound(p) => write!(
                f,
                "OCaml oracle not found at {}. Build it with `dune build dev/oracle/kappa_oracle.exe` \
                 (opam switch kappa-oracle) or set KAPPA_ORACLE. Set KAPPA_SKIP_ORACLE=1 to skip.",
                p.display()
            ),
            OracleError::Disabled(p) => write!(
                f,
                "KAPPA_ORACLE=none, but this test started the OCaml oracle {} without checking \
                 oracle_client::skip_requested() first",
                p.display()
            ),
            OracleError::Io(e) => write!(f, "oracle io error: {e}"),
            OracleError::Protocol(s) => write!(f, "oracle protocol error: {s}"),
        }
    }
}

impl std::error::Error for OracleError {}

impl From<std::io::Error> for OracleError {
    fn from(e: std::io::Error) -> Self {
        OracleError::Io(e)
    }
}

pub fn oracle_path() -> PathBuf {
    if let Ok(p) = std::env::var("KAPPA_ORACLE") {
        return PathBuf::from(p);
    }
    // rust/crates/oracle-client -> repo root
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../../_build/default/dev/oracle/kappa_oracle.exe")
}

/// True in the no-oracle mode: `KAPPA_ORACLE=none` (or `KAPPA_SKIP_ORACLE=1`,
/// the older spelling, or any non-empty value of it). Panics when combined
/// with a golden mode.
pub fn oracle_none() -> bool {
    let none = std::env::var("KAPPA_ORACLE").is_ok_and(|v| v == "none")
        || std::env::var_os("KAPPA_SKIP_ORACLE").is_some_and(|v| !v.is_empty() && v != "0");
    if none && golden::mode() != golden::Mode::Live {
        #[allow(clippy::panic)]
        {
            panic!("KAPPA_ORACLE=none (or KAPPA_SKIP_ORACLE) cannot be combined with KAPPA_GOLDEN or KAPPA_GOLDEN_RECORD");
        }
    }
    none
}

/// True when the user explicitly opted out of oracle tests
/// (`KAPPA_ORACLE=none`, see the crate doc): the caller, a test that
/// compares with OCaml, returns at once. Prints `SKIP (KAPPA_ORACLE=none)
/// <test name>` on the process's stderr, past the test harness's output
/// capture.
pub fn skip_requested() -> bool {
    let none = oracle_none();
    if none {
        let t = std::thread::current();
        let name = t.name().unwrap_or("?");
        // one write, so that the line is not interleaved with other output
        let line = format!(
            "SKIP (KAPPA_ORACLE=none) {name}: compares with the OCaml oracle (run it live, or replay a golden set with KAPPA_GOLDEN)\n"
        );
        let _ = std::io::stderr().write_all(line.as_bytes());
    }
    none
}

/// Another oracle executable of `dev/oracle` (Phase 7+: one per ported
/// library, e.g. `oracle_toolset`, so that they build independently):
/// `$KAPPA_ORACLE_DIR/NAME.exe`, by default the dune build output.
pub fn named_oracle_path(name: &str) -> PathBuf {
    let dir = match std::env::var("KAPPA_ORACLE_DIR") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../_build/default/dev/oracle"),
    };
    dir.join(format!("{name}.exe"))
}

/// The patched oracle executable `$KNOWN_DIFFS_PATCHED_BIN/NAME` (built by
/// dev/oracle/known_diffs/build_patched.sh) when it exists, `KNOWN_DIFFS` is
/// not `0` and its `PATCHES` file lists the fix `ub`.
pub fn patched_oracle_path(name: &str, ub: &str) -> Option<PathBuf> {
    let d = golden::patched_bin()?;
    let p = d.join(name);
    let ok = p.exists()
        && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0")
        && std::fs::read_to_string(d.join("PATCHES")).is_ok_and(|l| l.lines().any(|l| l.trim() == ub));
    ok.then_some(p)
}

/// [`patched_oracle_path`] if there is one, else [`named_oracle_path`].
pub fn patched_or_named(name: &str, ub: &str) -> PathBuf {
    patched_oracle_path(name, ub).unwrap_or_else(|| named_oracle_path(name))
}

/// The patched-KaSa directory `$KNOWN_DIFFS_PATCHED_BIN`
/// (docs/rust-rewrite/KNOWN_DIFFS.md, "Patched KaSa oracle") when its
/// `KASA_PATCHES` file lists a fix (a registry entry with
/// `"patched_kasa": true`) and `KNOWN_DIFFS` is not `0`; `None` otherwise
/// (the KaSa oracle tests then keep the unpatched oracles, as
/// dev/oracle/known_diffs/patched_bin.sh does for the KaSa gates).
pub fn patched_kasa_dir() -> Option<PathBuf> {
    let d = golden::patched_bin()?;
    let ok = !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0")
        && std::fs::read_to_string(d.join("KASA_PATCHES")).is_ok_and(|l| l.lines().any(|l| !l.trim().is_empty()));
    ok.then_some(d)
}

/// The KaSa stage oracle `name` (e.g. `oracle_kasa_reachability`): the
/// patched `$KNOWN_DIFFS_PATCHED_BIN/NAME` when [`patched_kasa_dir`] is set
/// and holds it, else [`named_oracle_path`].
pub fn kasa_oracle_path(name: &str) -> PathBuf {
    match patched_kasa_dir().map(|d| d.join(name)) {
        Some(p) if p.exists() => {
            eprintln!("patched KaSa oracle: {}", p.display());
            p
        }
        _ => named_oracle_path(name),
    }
}

/// True when the trace (or model) JSON `bytes` has a rule with a unary-rate
/// radius (`"unary_rate":{"first":RATE,"second":RADIUS}`, the
/// `JsonUtil.of_pair` form, with a non-null `RADIUS`). The unpatched OCaml
/// cannot read such a model (UB-14, dev/oracle/known_diffs/UB-14.patch:
/// `Invalid_argument "index out of bounds"`).
pub fn has_unary_radius(bytes: &[u8]) -> bool {
    const KEY: &[u8] = b"\"unary_rate\":{";
    const SECOND: &[u8] = b"\"second\":";
    let mut from = 0;
    while let Some(k) = bytes[from..].windows(KEY.len()).position(|w| w == KEY) {
        let mut i = from + k + KEY.len();
        from = i;
        // the members of the pair object (depth 1)
        let (mut depth, mut in_str, mut esc) = (1i32, false, false);
        while i < bytes.len() && depth > 0 {
            let c = bytes[i];
            if in_str {
                if esc {
                    esc = false;
                } else if c == b'\\' {
                    esc = true;
                } else if c == b'"' {
                    in_str = false;
                }
            } else if c == b'"' && depth == 1 && bytes[i..].starts_with(SECOND) {
                let rest = &bytes[i + SECOND.len()..];
                let j = rest.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(rest.len());
                if !rest[j..].starts_with(b"null") {
                    return true;
                }
                i += SECOND.len();
                continue;
            } else {
                match c {
                    b'"' => in_str = true,
                    b'{' | b'[' => depth += 1,
                    b'}' | b']' => depth -= 1,
                    _ => {}
                }
            }
            i += 1;
        }
    }
    false
}

impl Oracle {
    pub fn spawn() -> Result<Oracle, OracleError> {
        Self::spawn_at(oracle_path())
    }

    /// The oracle executable `dev/oracle/NAME.exe` ([`named_oracle_path`]).
    pub fn spawn_named(name: &str) -> Result<Oracle, OracleError> {
        Self::spawn_at(named_oracle_path(name))
    }

    /// The KaSa stage oracle `NAME` ([`kasa_oracle_path`]: the patched one
    /// of `$KNOWN_DIFFS_PATCHED_BIN` when its `KASA_PATCHES` lists a fix,
    /// else `dev/oracle/NAME.exe`).
    pub fn spawn_kasa(name: &str) -> Result<Oracle, OracleError> {
        Self::spawn_at(kasa_oracle_path(name))
    }

    /// An oracle executable at an explicit path (e.g. the patched
    /// `kappa_oracle` of `$KNOWN_DIFFS_PATCHED_BIN`).
    pub fn spawn_path(path: PathBuf) -> Result<Oracle, OracleError> {
        Self::spawn_at(path)
    }

    fn spawn_at(path: PathBuf) -> Result<Oracle, OracleError> {
        if oracle_none() {
            return Err(OracleError::Disabled(path));
        }
        let golden = golden::store().map(|st| (st, role_of(&path)));
        if golden::replaying() {
            return Ok(Oracle { live: None, golden, dead: false });
        }
        if !path.exists() {
            return Err(OracleError::NotFound(path));
        }
        let mut child = Command::new(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| OracleError::Protocol("no stdin".into()))?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| OracleError::Protocol("no stdout".into()))?;
        Ok(Oracle { live: Some(Live { child, stdin, stdout: BufReader::new(stdout) }), golden, dead: false })
    }

    /// Send one request, get the raw response line (without the newline),
    /// byte-for-byte as OCaml's `Yojson.Basic.to_string` wrote it (one char
    /// per byte, see `ocaml_compat::ostr`). No
    /// `"error"` check.
    pub fn call_raw(&mut self, req: &Value) -> Result<String, OracleError> {
        self.exchange(req)
    }

    /// Send one request, get one response. An `{"error": ...}` answer is an Err.
    pub fn call(&mut self, req: &Value) -> Result<Value, OracleError> {
        let line = self.exchange(req)?;
        let v: Value = serde_json::from_str(&line)
            .map_err(|e| OracleError::Protocol(format!("bad json {e}: {line}")))?;
        if let Some(err) = v.get("error") {
            return Err(OracleError::Protocol(format!("oracle error: {err} for {req}")));
        }
        Ok(v)
    }

    /// One request and its answer line: live, live and recorded, or the
    /// record. The record's key is the oracle's role, the request text and
    /// the content hashes of the files the request names, all with the
    /// golden, repository and temporary directories normalized; its value
    /// is the answer line (normalized), or `{"closed": true}` when the
    /// oracle closed its output (died) instead of answering.
    fn exchange(&mut self, req: &Value) -> Result<String, OracleError> {
        let Some((st, role)) = self.golden.clone() else { return self.live_exchange(req) };
        if self.dead {
            return Err(OracleError::Io(std::io::Error::from(std::io::ErrorKind::BrokenPipe)));
        }
        let k = st.request_key(&role, req, &[]);
        let closed = || serde_json::json!({"closed": true});
        match st.mode {
            golden::Mode::Replay => {
                let v = st.call(&k, || Value::Null);
                if let Some(line) = v.as_str() {
                    return Ok(st.denorm(line));
                }
                if let Some(line) = v.get("answer").and_then(Value::as_str) {
                    // the files the oracle wrote (e.g. a compiled model the test reads)
                    if let Some(w) = v.get("wrote").and_then(Value::as_object) {
                        for (path, bytes) in w {
                            let p = std::path::PathBuf::from(st.denorm(path));
                            if let Some(d) = p.parent() {
                                let _ = std::fs::create_dir_all(d);
                            }
                            std::fs::write(&p, golden::unb(bytes))?;
                        }
                    }
                    return Ok(st.denorm(line));
                }
                self.dead = true;
                Err(OracleError::Protocol("oracle closed its output".into()))
            }
            _ => {
                let mut before = st.named_files(req);
                before.extend(st.dir_files(req));
                let before_m: Vec<_> = before.iter().map(|(p, _, _)| (p.clone(), mtime(p))).collect();
                match self.live_exchange(req) {
                    Ok(line) => {
                        // files the request names, or that are in a directory
                        // it names as `dir`, that the oracle created or wrote
                        // (also with the same content: a file a stale run left
                        // must not stand for one the oracle writes)
                        let mut wrote = serde_json::Map::new();
                        let mut after = st.named_files(req);
                        after.extend(st.dir_files(req));
                        for (path, norm, h) in after {
                            let same = before.iter().any(|(p, _, h0)| *p == path && *h0 == h)
                                && before_m.iter().any(|(p, m)| *p == path && *m == mtime(&path));
                            if !same {
                                if let Ok(bytes) = std::fs::read(&path) {
                                    wrote.insert(norm, golden::b(&bytes));
                                }
                            }
                        }
                        let answer = Value::String(st.norm(&line));
                        let v = if wrote.is_empty() {
                            answer
                        } else {
                            serde_json::json!({"answer": answer, "wrote": Value::Object(wrote)})
                        };
                        st.put(&k, &v, None);
                        Ok(line)
                    }
                    Err(OracleError::Protocol(m)) if m == "oracle closed its output" => {
                        st.put(&k, &closed(), None);
                        Err(OracleError::Protocol(m))
                    }
                    // a write to a dead process: not recorded (replay answers
                    // it from `dead`)
                    Err(e) => Err(e),
                }
            }
        }
    }

    fn live_exchange(&mut self, req: &Value) -> Result<String, OracleError> {
        let live = self.live.as_mut().ok_or_else(|| OracleError::Protocol("no oracle process".into()))?;
        writeln!(live.stdin, "{req}")?;
        live.stdin.flush()?;
        live.read_answer()
    }
}

/// a file's modification time (seconds, nanoseconds), if it exists
fn mtime(path: &str) -> Option<(i64, i64)> {
    std::fs::metadata(path).ok().map(|m| golden::mtime_of(&m))
}

/// The role of an oracle executable in golden records: `patched/REL` for
/// one of the patched oracle directory ([`golden::patched_bin`]),
/// `dev/NAME` otherwise (the dune build of `dev/oracle`, `KAPPA_ORACLE`,
/// `KAPPA_ORACLE_DIR`).
pub fn role_of(path: &std::path::Path) -> String {
    if let Some(d) = golden::patched_bin() {
        if let Ok(rel) = path.strip_prefix(&d) {
            return format!("patched/{}", rel.to_string_lossy());
        }
    }
    let name = path.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    format!("dev/{}", name.trim_end_matches(".exe"))
}

impl Live {
    /// One answer line. OCaml strings are bytes and the oracle's JSON writer
    /// echoes them raw, so the line need not be UTF-8: it is decoded as an
    /// OCaml string, one char per byte (`ocaml_compat::ostr`), the
    /// representation the port uses for every OCaml string.
    fn read_answer(&mut self) -> Result<String, OracleError> {
        let mut line = Vec::new();
        if self.stdout.read_until(b'\n', &mut line)? == 0 {
            return Err(OracleError::Protocol("oracle closed its output".into()));
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        // = ocaml_compat::ostr::of_bytes (not a dependency: ocaml-compat tests use this crate)
        Ok(line.iter().map(|&b| char::from(b)).collect())
    }
}

impl Drop for Live {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Exact float encoding used on the wire: 16 hex digits of the IEEE bits.
pub fn fbits(f: f64) -> Value {
    Value::String(format!("{:016x}", f.to_bits()))
}

#[cfg(test)]
mod tests {
    use super::has_unary_radius;

    #[test]
    fn unary_radius_detector() {
        assert!(!has_unary_radius(br#"{"unary_rate":null,"x":1}"#));
        assert!(!has_unary_radius(br#"{"unary_rate":{"first":{"val":1,"loc":{"file":1}},"second":null}}"#));
        assert!(!has_unary_radius(br#"{"unary_rate":{"first":{"val":"\"second\":1","loc":{"file":1}},"second":null}}"#));
        assert!(has_unary_radius(br#"{"unary_rate":{"first":{"val":1,"loc":{"file":1}},"second":{"val":3,"loc":{"file":1}}}}"#));
        assert!(has_unary_radius(br#"{"unary_rate":null},{"unary_rate":{"first":{"val":[1,{"second":null}]},"second": {"val":3}}}"#));
    }
}
