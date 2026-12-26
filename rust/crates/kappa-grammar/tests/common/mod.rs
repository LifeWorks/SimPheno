//! Shared helpers for the grammar differential tests.
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// Every `.ka` file of the repository (sorted, repo-relative), skipping
/// build outputs.
pub fn corpus() -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !matches!(name.as_str(), "_build" | "node_modules" | "target" | ".git" | ".claude"
                        // the fuzzer's regression models (own test,
                        // kasim/tests/fuzz_regressions.rs): adding one must
                        // not shift the corpus-derived cases of these tests
                        | "fuzz_regressions"
                        // KaDE regression models (dev/oracle/kade_models)
                        | "kade_models") {
                    walk(&p, root, out);
                }
            } else if name.ends_with(".ka") {
                out.push(p.strip_prefix(root).unwrap().to_string_lossy().to_string());
            }
        }
    }
    let root = repo_root();
    let mut v = Vec::new();
    walk(&root, &root, &mut v);
    v.sort();
    v
}

/// Deterministic generator for fuzz tests.
pub struct SplitMix(pub u64);
impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// Fragments that exercise lexer and parser corner cases.
pub const FRAGMENTS: &[&str] = &[
    "\"", "'", "/*", "*/", "//", "\r", "\n", "\r\n", "é", "\u{3bb}", "[", "]", "[?]", "[ : ]", "[E]",
    "[foo]", "[ pi ]", "%agent:", "%foo:", "%init:", "$ADD", "$FOO", "$", "1e", "1.5e+3", ".5", "1.",
    "99999999999999999999", "4611686018427387904", "#[", "#", "<->", "<-", "->", "<>", "&&", "||",
    " ", "\t", "(", ")", "{", "}", "|", "@", ",", ";", ":", "\\", "_", "~x", "x-y", "'lab'", "\"str\"",
    "/* c */", "// c\n", "A(x[.])", "A(x[1]), B(y[1])", "A(s{u})", "@ 1.0", "-> ", "=", "+", "-",
    "*", "/", "^", "<", ">", ".", "0x1F", "%var: 'v' 1", "%obs: 'o' |A()|", "[true]", "[not]", "do",
    "repeat", "alarm", "INF", "inf", "[T]", "[E-]", "[Tsim]", "%mod: ", "%token: t", "|t|",
];

/// Non-UTF-8 fragments (OCaml strings are bytes: labels, strings and
/// comments may hold any byte; elsewhere they are lexer errors).
pub const BYTE_FRAGMENTS: &[&[u8]] = &[
    b"\x80", b"\xff", b"\xc3", b"\xe9", b"'\xe9\xff'", b"'l\xc3\xa9\x80'", b"\"\xc3\xa9\x80\xfe\"", b"/* \xfe\xff */",
    b"// \xe9\n",
];

/// Mutate `src`: a few insertions of fragments, deletions, and swaps.
pub fn mutate(g: &mut SplitMix, src: &[u8]) -> Vec<u8> {
    let mut v = src.to_vec();
    for _ in 0..1 + g.below(4) {
        let at = if v.is_empty() { 0 } else { g.below(v.len() + 1) };
        match g.below(4) {
            0 | 1 => {
                let k = g.below(FRAGMENTS.len() + BYTE_FRAGMENTS.len());
                let f = FRAGMENTS.get(k).map_or_else(|| BYTE_FRAGMENTS[k - FRAGMENTS.len()], |f| f.as_bytes());
                v.splice(at..at, f.iter().copied());
            }
            2 => {
                let n = (1 + g.below(8)).min(v.len().saturating_sub(at));
                v.drain(at..at + n);
            }
            _ => {
                // duplicate a random slice somewhere else
                if !v.is_empty() {
                    let a = g.below(v.len());
                    let n = (1 + g.below(40)).min(v.len() - a);
                    let piece: Vec<u8> = v[a..a + n].to_vec();
                    let at = g.below(v.len() + 1);
                    v.splice(at..at, piece);
                }
            }
        }
    }
    v
}

/// Run the OCaml oracle on one request in a fresh process with a timeout.
/// `None` means it did not answer in time (OCaml hangs).
/// Golden mode (oracle_client::golden): the answer is recorded / replayed.
pub fn oracle_with_timeout(req: &serde_json::Value, secs: u64) -> Option<serde_json::Value> {
    let Some(st) = oracle_client::golden::store() else { return oracle_with_timeout_live(req, secs) };
    let role = format!("timeout/{}", oracle_client::role_of(&oracle_bin().0));
    let k = st.request_key(&role, req, &[("secs", serde_json::json!(secs))]);
    let v = st.call(&k, || match oracle_with_timeout_live(req, secs) {
        Some(a) => serde_json::Value::String(st.norm(&a.to_string())),
        None => serde_json::Value::Null,
    });
    v.as_str().map(|a| serde_json::from_str(&st.denorm(a)).unwrap())
}

fn oracle_with_timeout_live(req: &serde_json::Value, secs: u64) -> Option<serde_json::Value> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let mut child = Command::new(oracle_bin().0)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    writeln!(child.stdin.take().unwrap(), "{req}").unwrap();
    let start = std::time::Instant::now();
    loop {
        if let Some(_status) = child.try_wait().unwrap() {
            let out = child.wait_with_output().unwrap();
            let line = String::from_utf8_lossy(&out.stdout).lines().next().map(str::to_string)?;
            return serde_json::from_str(&line).ok();
        }
        if start.elapsed().as_secs() >= secs {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// Every integration-test README (they hold the KaSim command lines).
pub fn readmes() -> Vec<PathBuf> {
    let mut v = Vec::new();
    let base = repo_root().join("tests/integration");
    for kind in std::fs::read_dir(&base).unwrap().flatten() {
        if let Ok(rd) = std::fs::read_dir(kind.path()) {
            for t in rd.flatten() {
                let r = t.path().join("README");
                if r.exists() {
                    v.push(r);
                }
            }
        }
    }
    v.sort();
    v
}

/// True when `dir/PATCHES` (a patched oracle directory built by
/// dev/oracle/known_diffs/build_patched.sh) lists the fix `ub`.
pub fn patches_have(dir: &std::path::Path, ub: &str) -> bool {
    std::fs::read_to_string(dir.join("PATCHES")).is_ok_and(|p| p.lines().any(|l| l.trim() == ub))
}

/// The `kappa_oracle` these tests compare with: the patched one of
/// `$KNOWN_DIFFS_PATCHED_BIN` when it holds the lexer fix UB-3 (with UB-4,
/// UB-5, UB-6: dev/oracle/known_diffs/UB-3.patch), else the unpatched one
/// (then [`lexer_fix_affected`] cases are skipped). Every later patched set
/// holds UB-3; whether it also holds a later parser fix (UB-7) is
/// [`oracle_has`].
pub fn oracle_bin() -> (PathBuf, bool) {
    if let Some(d) = oracle_client::golden::patched_bin() {
        if patches_have(&d, "UB-3") && d.join("kappa_oracle").exists() {
            return (d.join("kappa_oracle"), true);
        }
    }
    (oracle_client::oracle_path(), false)
}

/// True when the oracle of [`oracle_bin`] is patched and holds the fix `ub`.
pub fn oracle_has(ub: &str) -> bool {
    let (p, patched) = oracle_bin();
    patched && p.parent().is_some_and(|d| patches_have(d, ub))
}

/// The message of the syntax-4 `site_internal: error` action, whose
/// location the unpatched OCaml reads above the parser stack top (UB-7,
/// dev/oracle/known_diffs/UB-7.patch). Without an oracle holding UB-7,
/// cases with this message are skipped.
pub const UB7_MESSAGE: &str = "invalid internal state or missing '}'";

/// UB-10 (fixed): an `Absent` agent with a location is written
/// `{"absent":LOC}`; the unpatched OCaml writes `null`. Map the Rust AST
/// JSON text back to the unpatched form (a location object holds no braces).
pub fn ub10_absent_as_null(text: &str) -> String {
    const KEY: &str = "{\"absent\":{";
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find(KEY) {
        out.push_str(&rest[..i]);
        let after = &rest[i + KEY.len()..];
        let Some(j) = after.find("}}") else {
            out.push_str(&rest[i..]);
            return out;
        };
        out.push_str("null");
        rest = &after[j + 2..];
    }
    out.push_str(rest);
    out
}

/// Spawn [`oracle_bin`].
pub fn oracle() -> oracle_client::Oracle {
    oracle_client::Oracle::spawn_path(oracle_bin().0).unwrap_or_else(|e| panic!("{e}"))
}

/// True when the unpatched OCaml lexers may answer differently from the
/// fixed ones (or hang): an inline comment `/*` (UB-3, UB-5, UB-6) or an
/// integer literal of 19 digits or more (UB-4). Only such cases are
/// skipped when the patched oracle is not available.
pub fn lexer_fix_affected(src: &[u8]) -> bool {
    let mut run = 0;
    for &c in src {
        run = if c.is_ascii_digit() { run + 1 } else { 0 };
        if run >= 19 {
            return true;
        }
    }
    src.windows(2).any(|w| w == b"/*")
}

/// UB-11/UB-12 (counter values, tests or maxima below the counter minimum,
/// dev/oracle/known_diffs/UB-11.patch): the unpatched OCaml crashes with
/// `Stack overflow` or with the internal error of a dangling link
/// (`Link N is problematic! LKappa ...`). True when `text` (an OCaml error
/// or output) shows one of these crashes.
pub fn ub11_ocaml_crash(text: &str) -> bool {
    text.contains("Stack overflow") || (text.contains(" is problematic! ") && text.contains("LKappa"))
}

/// True when `text` (a Rust error or output) holds one of the located
/// errors of the UB-11 fix.
pub fn ub11_rust_error(text: &str) -> bool {
    text.contains("less than its minimal value") || text.contains("is tested below its minimal value")
}

/// True when `files` are a model without `%agent` (and `%token`) lines that
/// uses counters: its signature is inferred, and UB-11 changed the
/// inferred counter minimum (the smallest `=` value, was the first one),
/// so its compiled signature may differ from the unpatched OCaml's even
/// where OCaml does not crash at that stage.
pub fn ub11_implicit_counters(syntax: kappa_grammar::driver::Syntax, files: &[String]) -> bool {
    use kappa_grammar::ast::{ParametricAgent, Site};
    let Ok(c) = kappa_grammar::driver::parse_files_compil(syntax, files) else { return false };
    if !c.signatures.is_empty() || !c.tokens.is_empty() {
        return false;
    }
    kappa_grammar::ast::infer_agent_signatures(c).signatures.iter().any(|a| {
        matches!(a, ParametricAgent::Present(_, sites, _) if sites.iter().any(|s| matches!(s, Site::Counter(_))))
    })
}

/// UB-15 (shared port arrays in `Pattern_compiler.find_implicit_infos`,
/// dev/oracle/known_diffs/UB-15.patch): the unpatched OCaml stops with the
/// internal error of a dangling link (`Bug: Link N is problematic! LKappa
/// ...`) on a rule or pattern `A(x[_]), B(y[s.C])` where `A.x` has several
/// contact-map partners; the fixed compiler accepts it. True when `text`
/// (an OCaml error or output) shows that error.
pub fn ub15_ocaml_crash(text: &str) -> bool {
    text.contains(" is problematic! ") && text.contains("LKappa")
}
