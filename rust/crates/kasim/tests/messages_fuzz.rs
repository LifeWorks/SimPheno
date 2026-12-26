//! Message gate (docs/rust-rewrite/INTEGRATION.md): every `.ka` file of the
//! repository and `KAPPA_FUZZ_CASES` (default 2000) mutants of them (the
//! Phase 3 compile-fuzz generator, kappa-grammar/tests/common) are run
//! through the OCaml and the Rust KaSim as
//!
//!   KaSim case.ka -mode batch -l 0 -d out -seed 1   (half the cases -syntax 3)
//!
//! in a scratch directory; stdout, stderr and the exit status must be
//! identical (durations, `took Xs`, masked). Both run as `<dir>/bin/KaSim`
//! (argv[0] is printed), `bin` a symlink switched between the OCaml
//! binaries and a copy of ours next to symlinks to the OCaml tools. Cases
//! on which OCaml needs more than 20s are skipped. Mutants need not be
//! valid UTF-8 (OCaml strings are bytes; see `ocaml_compat::ostr`).
//!
//! Needs the OCaml build (`_build/install/default/bin`); skipped with a
//! message otherwise, or when `KAPPA_ORACLE=none` is set. The corpus part
//! alone: `KAPPA_FUZZ_CASES=0`.
// Unix only (Phase 13): compares with the OCaml tools, whose harness
// (bash scripts, symlinked work trees) and golden records are Unix-only.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../kappa-grammar/tests/common/mod.rs"]
mod common;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

fn ocaml_bin() -> Option<PathBuf> {
    if oracle_client::skip_requested() {
        return None;
    }
    // the patched OCaml oracle when it holds the lexer fix UB-3 (UB-3..UB-6)
    if let Some(d) = oracle_client::golden::patched_bin() {
        if common::patches_have(&d, "UB-3") && d.join("KaSim").exists() {
            return Some(d);
        }
    }
    if oracle_client::golden::replaying() {
        // golden replay, unpatched flavour: the OCaml runs are recorded
        return Some(PathBuf::from("/nonexistent-ocaml-golden-replay"));
    }
    let b = common::repo_root().join("_build/install/default/bin");
    if b.join("KaSim").exists() {
        Some(b)
    } else {
        eprintln!("no OCaml build at {}: skipped", b.display());
        None
    }
}

/// `(status, stdout, stderr)`, `None` on timeout
fn run(dir: &Path, args: &[&str], secs: u64) -> Option<(Option<i32>, Vec<u8>, Vec<u8>)> {
    let _ = std::fs::remove_dir_all(dir.join("out"));
    let mut child = Command::new(dir.join("bin/KaSim"))
        .args(args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(dir.join("stdout")).unwrap())
        .stderr(std::fs::File::create(dir.join("stderr")).unwrap())
        .spawn()
        .unwrap();
    let start = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if start.elapsed() > Duration::from_secs(secs) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    Some((status.code(), std::fs::read(dir.join("stdout")).unwrap(), std::fs::read(dir.join("stderr")).unwrap()))
}

/// masks `took X.XXXs` (durations)
fn mask(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"took ") {
            out.extend_from_slice(b"took ");
            i += 5;
            let j = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if i > j && i < b.len() && b[i] == b's' {
                out.push(b'T');
            } else {
                out.extend_from_slice(&b[j..i]);
            }
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

struct Worker {
    dir: PathBuf,
    ocaml: PathBuf,
    rust: PathBuf,
    /// the OCaml KaSim holds the parser fix UB-7
    ub7: bool,
    /// the OCaml KaSim holds the counters fix UB-11 (with UB-12)
    ub11: bool,
    /// the OCaml KaSim holds the pattern compiler fix UB-15
    ub15: bool,
    /// the OCaml KaSim holds the `$PLOTENTRY` fix UB-23
    ub23: bool,
}

impl Worker {
    fn new(base: &Path, i: usize, ocaml: &Path) -> Worker {
        let dir = base.join(format!("w{i}"));
        std::fs::create_dir_all(&dir).unwrap();
        let rust = base.join("rust-bin");
        Worker { dir, ocaml: ocaml.to_path_buf(), rust, ub7: common::patches_have(ocaml, "UB-7"), ub11: common::patches_have(ocaml, "UB-11"), ub15: common::patches_have(ocaml, "UB-15"), ub23: common::patches_have(ocaml, "UB-23") }
    }

    fn link(&self, to: &Path) {
        let l = self.dir.join("bin");
        let _ = std::fs::remove_file(&l);
        std::os::unix::fs::symlink(to, &l).unwrap();
    }

    /// The OCaml run (`None`: more than 20 s), recorded / replayed in
    /// golden mode (oracle_client::golden; key: the source and arguments)
    fn run_ocaml(&self, src: &[u8], args: &[&str]) -> Option<(Option<i32>, Vec<u8>, Vec<u8>)> {
        use oracle_client::golden;
        let role = if self.ocaml.join("PATCHES").exists() { "patched/KaSim" } else { "KaSim" };
        let key = serde_json::json!({"run": role, "src": golden::b(src), "args": args, "secs": 20});
        let v = golden::call(&key, || {
            self.link(&self.ocaml);
            match run(&self.dir, args, 20) {
                None => serde_json::Value::Null,
                Some((st, o, e)) => serde_json::json!([st, golden::work_out(&o, &self.dir), golden::work_out(&e, &self.dir)]),
            }
        });
        if v.is_null() {
            return None;
        }
        Some((v[0].as_i64().map(|c| c as i32), golden::work_in(&v[1], &self.dir), golden::work_in(&v[2], &self.dir)))
    }

    /// `Err(description)` on a mismatch, `Ok(false)` if skipped
    fn check(&self, src: &[u8], syntax3: bool) -> Result<bool, String> {
        std::fs::write(self.dir.join("case.ka"), src).unwrap();
        let mut args = vec!["case.ka", "-mode", "batch", "-l", "0", "-d", "out", "-seed", "1"];
        if syntax3 {
            args.extend(["-syntax", "3"]);
        }
        let Some(o) = self.run_ocaml(src, &args) else { return Ok(false) };
        self.link(&self.rust);
        let Some(r) = run(&self.dir, &args, 120) else { return Err("Rust timed out".into()) };
        let what = if o.0 != r.0 {
            Some(format!("status ocaml={:?} rust={:?}", o.0, r.0))
        } else if mask(&o.1) != mask(&r.1) {
            Some("stdout".into())
        } else if mask(&o.2) != mask(&r.2) {
            Some("stderr".into())
        } else {
            None
        };
        let ub7_loc = || [&r.1, &r.2].iter().any(|b| String::from_utf8_lossy(b).contains(common::UB7_MESSAGE));
        match what {
            None => Ok(true),
            // UB-7: without the fix, OCaml locates this error at a stale slot
            Some(_) if !self.ub7 && ub7_loc() => Ok(false),
            // UB-11/UB-12: without the fix, OCaml crashes on counters below
            // their minimum (Rust: a located error, or the model runs)
            Some(_)
                if !self.ub11
                    && ([&o.1, &o.2].iter().any(|b| common::ub11_ocaml_crash(&String::from_utf8_lossy(b)))
                        || [&r.1, &r.2].iter().any(|b| common::ub11_rust_error(&String::from_utf8_lossy(b)))) =>
            {
                Ok(false)
            }
            // UB-15: without the fix, OCaml stops with the dangling-link
            // internal error on some rules with an ambiguous link
            Some(_) if !self.ub15 && [&o.1, &o.2].iter().any(|b| common::ub15_ocaml_crash(&String::from_utf8_lossy(b))) => Ok(false),
            // UB-23: without the fix, OCaml dies on `$PLOTENTRY` in a model
            // without observables
            Some(_) if !self.ub23 && String::from_utf8_lossy(&o.2).contains("core/cli/outputs.ml\", line 156") => Ok(false),
            Some(w) => Err(format!(
                "{w} differs ({args:?})\n--- ocaml stdout\n{}\n--- rust stdout\n{}\n--- ocaml stderr\n{}\n--- rust stderr\n{}",
                String::from_utf8_lossy(&o.1),
                String::from_utf8_lossy(&r.1),
                String::from_utf8_lossy(&o.2),
                String::from_utf8_lossy(&r.2)
            )),
        }
    }
}

#[test]
fn kasim_messages_match_ocaml() {
    let Some(ocaml) = ocaml_bin() else { return };
    let root = common::repo_root();
    let base = std::env::temp_dir().join(format!("kasim-msgfuzz-{}", oracle_client::golden::run_id()));
    let _ = std::fs::remove_dir_all(&base);
    let rust_bin = base.join("rust-bin");
    std::fs::create_dir_all(&rust_bin).unwrap();
    // the other tools: OCaml's (golden replay: ours)
    let tools = if oracle_client::golden::replaying() {
        PathBuf::from(env!("CARGO_BIN_EXE_KaSim")).parent().unwrap().to_path_buf()
    } else {
        ocaml.clone()
    };
    for e in std::fs::read_dir(&tools).unwrap().flatten() {
        let f = e.file_name();
        if f != "KaSim" && e.path().is_file() {
            std::os::unix::fs::symlink(e.path(), rust_bin.join(f)).unwrap();
        }
    }
    std::fs::copy(env!("CARGO_BIN_EXE_KaSim"), rust_bin.join("KaSim")).unwrap();

    // the cases: (description, source, syntax 3?)
    let files = common::corpus();
    let mut cases: Vec<(String, Vec<u8>, bool)> = Vec::new();
    for f in &files {
        let src = std::fs::read(root.join(f)).unwrap();
        cases.push((f.clone(), src, false));
    }
    let small: Vec<&String> =
        files.iter().filter(|f| std::fs::metadata(root.join(f)).map(|m| m.len() < 20_000).unwrap_or(false)).collect();
    let want: usize = std::env::var("KAPPA_FUZZ_CASES").ok().and_then(|v| v.parse().ok()).unwrap_or(2000);
    let mut g = common::SplitMix(0x4D53_4746);
    let mut n_mut = 0;
    let mut n_non_utf8 = 0;
    let patched = ocaml.join("PATCHES").exists();
    let mut n_lexfix = 0;
    while n_mut < want {
        let f = small[g.below(small.len())];
        let m = common::mutate(&mut g, &std::fs::read(root.join(f)).unwrap());
        let syntax3 = g.below(2) == 0;
        n_mut += 1;
        if !patched && common::lexer_fix_affected(&m) {
            n_lexfix += 1; // UB-3..UB-6: needs the patched oracle
            continue;
        }
        n_non_utf8 += usize::from(std::str::from_utf8(&m).is_err());
        cases.push((format!("mutant {n_mut} of {f}"), m, syntax3));
    }

    let jobs = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(16);
    let next = std::sync::atomic::AtomicUsize::new(0);
    let results: std::sync::Mutex<(usize, usize, Vec<String>)> = std::sync::Mutex::new((0, 0, Vec::new()));
    std::thread::scope(|s| {
        for i in 0..jobs {
            let w = Worker::new(&base, i, &ocaml);
            let (cases, next, results, base) = (&cases, &next, &results, &base);
            s.spawn(move || loop {
                let k = next.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                let Some((what, src, s3)) = cases.get(k) else { break };
                let r = w.check(src, *s3);
                let mut res = results.lock().unwrap();
                match r {
                    Ok(true) => res.0 += 1,
                    Ok(false) => res.1 += 1,
                    Err(e) => {
                        let keep = base.join(format!("fail{k}.ka"));
                        std::fs::write(&keep, src).unwrap();
                        res.2.push(format!("{what} (kept as {}): {e}", keep.display()));
                    }
                }
            });
        }
    });
    let (ok, skipped, fails) = results.into_inner().unwrap();
    eprintln!(
        "messages: {} cases ({} corpus files, {n_mut} mutants, {n_non_utf8} of them not UTF-8): {ok} identical, {skipped} skipped (OCaml timeout, or UB-7 error location / UB-11 counter crash / UB-15 dangling link / UB-23 $PLOTENTRY crash without a patched oracle holding the fix), {n_lexfix} mutants skipped (no patched oracle with UB-3), {} differ",
        cases.len(),
        files.len(),
        fails.len()
    );
    for f in fails.iter().take(5) {
        eprintln!("{f}\n");
    }
    assert!(fails.is_empty(), "{} cases differ", fails.len());
    let _ = std::fs::remove_dir_all(&base);
}
