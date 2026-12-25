//! Client for the OCaml oracle executable (`dev/oracle/kappa_oracle.exe`).
//!
//! The oracle is located through `KAPPA_ORACLE`, or defaults to the dune build
//! output of this repository. Tests that need the oracle **fail** when it is
//! missing (a silently skipped differential test is worse than none), unless
//! `KAPPA_SKIP_ORACLE=1` is set explicitly.

use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

pub struct Oracle {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

#[derive(Debug)]
pub enum OracleError {
    NotFound(PathBuf),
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

/// True when the user explicitly opted out of oracle tests.
pub fn skip_requested() -> bool {
    std::env::var("KAPPA_SKIP_ORACLE").map(|v| v == "1").unwrap_or(false)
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
    let d = PathBuf::from(std::env::var_os("KNOWN_DIFFS_PATCHED_BIN")?);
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
    let d = PathBuf::from(std::env::var_os("KNOWN_DIFFS_PATCHED_BIN")?);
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
        Ok(Oracle {
            child,
            stdin,
            stdout: BufReader::new(stdout),
        })
    }

    /// Send one request, get the raw response line (without the newline),
    /// byte-for-byte as OCaml's `Yojson.Basic.to_string` wrote it (one char
    /// per byte, see `ocaml_compat::ostr`). No
    /// `"error"` check.
    pub fn call_raw(&mut self, req: &Value) -> Result<String, OracleError> {
        writeln!(self.stdin, "{req}")?;
        self.stdin.flush()?;
        self.read_answer()
    }

    /// Send one request, get one response. An `{"error": ...}` answer is an Err.
    pub fn call(&mut self, req: &Value) -> Result<Value, OracleError> {
        writeln!(self.stdin, "{req}")?;
        self.stdin.flush()?;
        let line = self.read_answer()?;
        let v: Value = serde_json::from_str(&line)
            .map_err(|e| OracleError::Protocol(format!("bad json {e}: {line}")))?;
        if let Some(err) = v.get("error") {
            return Err(OracleError::Protocol(format!("oracle error: {err} for {req}")));
        }
        Ok(v)
    }
}

impl Oracle {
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

impl Drop for Oracle {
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
