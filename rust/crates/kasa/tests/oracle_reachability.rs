//! Differential test of the KaSa reachability analysis (Phase 8c) against
//! dev/oracle/oracle_kasa_reachability.exe (KaSa + a dump of the
//! reachability results stored in the state; its header documents the
//! dump): runs dev/oracle/kasa_reachability_oracle.sh with this package's
//! `kasa-reachability-oracle` binary as the Rust side.
//!
//! Environment: `KASA_REACH_SHARD` (default "0/3": the option sets 0, 3,
//! 6, ... of the script), `KASA_REACH_SOURCES` (default "integration"),
//! `KASA_REACH_EXTRA` (flags appended to every set), `KASA_REACH_OUT`
//! (default a directory under the target dir), `JOBS`. Skipped (with a
//! message) when the OCaml oracle is not built
//! (`dune build dev/oracle/oracle_kasa_reachability.exe`). With
//! `KNOWN_DIFFS_PATCHED_BIN` holding a patched KaSa (its `KASA_PATCHES`
//! lists a fix), the OCaml side is its `oracle_kasa_reachability`
//! (dev/oracle/known_diffs/patched_bin.sh `--kasa`).
//!
//! Golden replay (`KAPPA_GOLDEN`, sources `integration`) runs without the
//! scripts (module `replay`: no OCaml, no Python).

// Unix only (Phase 13): compares with the OCaml tools, whose harness
// (bash scripts, symlinked work trees) and golden records are Unix-only.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use std::path::PathBuf;

#[test]
fn reachability_vs_oracle_kasa_reachability() {
    if oracle_client::skip_requested() {
        return;
    }
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    // the patched oracle of $KNOWN_DIFFS_PATCHED_BIN when its KASA_PATCHES
    // lists a fix (docs/rust-rewrite/KNOWN_DIFFS.md, "Patched KaSa oracle")
    let default = repo.join("_build/default/dev/oracle/oracle_kasa_reachability.exe");
    // golden mode (KAPPA_GOLDEN / KAPPA_GOLDEN_RECORD, dev/oracle/golden.py):
    // kasa_compare.py records / replays the OCaml runs in this test's harness
    let replay = std::env::var_os("KAPPA_GOLDEN").is_some_and(|v| !v.is_empty());
    let sources = std::env::var("KASA_REACH_SOURCES").unwrap_or_else(|_| "integration".into());
    if replay && sources == "integration" {
        // golden replay without Python (Phase 12): kasa_reachability_oracle.sh
        // and kasa_compare.py's replay of the integration cases, in Rust
        let out = std::env::var("KASA_REACH_OUT").map(PathBuf::from).unwrap_or_else(|_| {
            PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("oracle_reachability")
        });
        let shard = std::env::var("KASA_REACH_SHARD").unwrap_or_else(|_| "0/3".into());
        let extra = std::env::var("KASA_REACH_EXTRA").unwrap_or_default();
        let ok = replay::run(&repo, &out, &shard, &extra);
        assert!(ok, "differences: see {}", out.display());
        return;
    }
    let ocaml = if replay {
        PathBuf::from("/nonexistent-ocaml-golden-replay")
    } else {
        let chosen = std::process::Command::new(repo.join("dev/oracle/known_diffs/patched_bin.sh"))
            .args(["--kasa", "oracle_kasa_reachability"])
            .arg(&default)
            .output()
            .expect("patched_bin.sh");
        assert!(chosen.status.success(), "patched_bin.sh --kasa failed");
        PathBuf::from(String::from_utf8(chosen.stdout).unwrap().trim_end())
    };
    eprintln!("OCaml oracle: {}", ocaml.display());
    if !replay && !ocaml.exists() {
        eprintln!("skipped: {} is not built", ocaml.display());
        return;
    }
    let out = std::env::var("KASA_REACH_OUT").map(PathBuf::from).unwrap_or_else(|_| {
        PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("oracle_reachability")
    });
    let status = std::process::Command::new(repo.join("dev/oracle/kasa_reachability_oracle.sh"))
        .current_dir(env!("CARGO_TARGET_TMPDIR"))
        .arg(&out)
        .arg(std::env::var("KASA_REACH_SHARD").unwrap_or_else(|_| "0/3".into()))
        .env("RUST_BIN", env!("CARGO_BIN_EXE_kasa-reachability-oracle"))
        .env("OCAML_BIN", &ocaml)
        .env("SOURCES", std::env::var("KASA_REACH_SOURCES").unwrap_or_else(|_| "integration".into()))
        .env("EXTRA", std::env::var("KASA_REACH_EXTRA").unwrap_or_default())
        .env("KASA_COMPARE_GOLDEN", "l2_oracle_reachability")
        .status()
        .expect("kasa_reachability_oracle.sh");
    assert!(status.success(), "differences: see {}", out.display());
}

/// `dev/oracle/kasa_reachability_oracle.sh` with `SOURCES=integration`, and
/// for each of its option sets `dev/oracle/kasa_compare.py`'s golden
/// replay (harness `l2_oracle_reachability`): the integration cases (every
/// `"${KAPPABIN}"KaSa` command of the READMEs), run in a symlink copy of
/// `tests/integration`, the OCaml run (exit, stdout, stderr, files) from
/// the record of the key `{"run": "KaSa", "case", "args", "inputs"}`, the
/// Rust run of `kasa-reachability-oracle`, compared after kasa_compare's
/// mask; the registry's argv substitutions and stack-overflow acceptances
/// (`oracle_client::harness`).
mod replay {
    use oracle_client::golden;
    use oracle_client::harness::{self, Accept};
    use serde_json::{json, Value};
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;

    const SETS: [&str; 26] = [
        "",
        "--verbosity-level-for-reachability-analysis Full",
        "--verbosity-level-for-reachability-analysis Low",
        "--debugging-mode",
        "--contact-map-domain static",
        "--contact-map-domain static --verbosity-level-for-reachability-analysis Full",
        "--output-mode-for-reachability-analysis raw --verbosity-level-for-reachability-analysis High",
        "--output-mode-for-reachability-analysis english",
        "--hide-one-d-relations-from-cartesian-decomposition --smash-relations",
        "--no-views-domain --no-double-bonds-domain --no-sites-across-bonds-domain --no-counters-domain",
        "--no-double-bonds-domain --no-sites-across-bonds-domain",
        "--counters-accuracy octagons",
        "--counters-accuracy octo",
        "--counters-accuracy non-relational",
        "--counters-accuracy mi",
        "--contact-map-accuracy-level High",
        "--influence-map-accuracy-level High",
        "--compute-potential-cycles",
        "--compute-potential-cycles --contact-map-accuracy-level High --polymer-detection-accuracy-level High",
        "--compute-separating-transitions",
        "--compute-local-traces",
        "--print-efficiency --backdoor-dump-nbr-dead-rules --backdoor-dump-nbr-rules --backdoor-dump-nbr-constraints --backdoor-dump-nbr-nr-constraints --backdoor-dump-nbr-non-weakly-reversible-transitions --backdoor-dump-nbr-of-rules-with-non-weakly-reversible-transitions --backdoor-dump-nbr-scc --backdoor-dump-average-scc",
        "--compute-symmetries",
        "--compute-symmetries --contact-map-accuracy-level High --verbosity-level-for-reachability-analysis Full",
        "--no-views-domain",
        "--no-views-domain --verbosity-level-for-reachability-analysis Full",
    ];

    struct Case {
        id: String,
        args: Vec<String>,
        kind: String,
        test: String,
    }

    fn list(d: &Path) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(d)
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect())
            .unwrap_or_default();
        v.sort();
        v
    }

    /// kasa_compare.py `integration_cases`
    fn integration_cases(integ: &Path, extra: &[String]) -> Vec<Case> {
        let mut cases = Vec::new();
        for kind in list(integ) {
            if !integ.join(&kind).is_dir() {
                continue;
            }
            for test in list(&integ.join(&kind)) {
                let readme = integ.join(&kind).join(&test).join("README");
                if !readme.is_file() {
                    continue;
                }
                let mut k = 0;
                for line in harness::text_lines(&readme) {
                    // re.match(r'\s*"\$\{KAPPABIN\}"KaSa\b(.*)$', line)
                    let l = line.trim_start_matches([' ', '\t', '\n', '\r', '\x0b', '\x0c']);
                    let Some(rest) = l.strip_prefix("\"${KAPPABIN}\"KaSa") else { continue };
                    if rest.chars().next().is_some_and(|c| c.is_alphanumeric() || c == '_') {
                        continue;
                    }
                    let rest = rest.strip_suffix('\n').unwrap_or(rest);
                    let cmd = rest.split("||").next().unwrap_or("");
                    let Some(mut args) = harness::shlex_split(cmd) else { continue };
                    args.extend(extra.iter().cloned());
                    cases.push(Case { id: format!("integ-{kind}-{test}-{k}"), args, kind: kind.clone(), test: test.clone() });
                    k += 1;
                }
            }
        }
        cases
    }

    /// kasa_compare.py `setup_cwd`
    fn setup_cwd(integ: &Path, root: &Path, c: &Case) -> PathBuf {
        use std::os::unix::fs::symlink;
        std::fs::create_dir_all(root).unwrap();
        for k in list(integ) {
            if k != c.kind {
                symlink(integ.join(&k), root.join(&k)).unwrap();
            }
        }
        let kd = root.join(&c.kind);
        std::fs::create_dir_all(&kd).unwrap();
        for t in list(&integ.join(&c.kind)) {
            if t != c.test {
                symlink(integ.join(&c.kind).join(&t), kd.join(&t)).unwrap();
            }
        }
        let td = kd.join(&c.test);
        std::fs::create_dir_all(&td).unwrap();
        let src = integ.join(&c.kind).join(&c.test);
        for f in list(&src) {
            if f == "output" || f == "error.log" || f == "LOG" {
                continue;
            }
            symlink(src.join(&f), td.join(&f)).unwrap();
        }
        td
    }

    /// `os.path.relpath(path, start)` of two absolute normalized paths
    fn relpath(path: &str, start: &str) -> String {
        let p: Vec<&str> = path.split('/').filter(|x| !x.is_empty()).collect();
        let s: Vec<&str> = start.split('/').filter(|x| !x.is_empty()).collect();
        let n = p.iter().zip(s.iter()).take_while(|(a, b)| a == b).count();
        let mut v: Vec<&str> = vec![".."; s.len() - n];
        v.extend(&p[n..]);
        if v.is_empty() {
            ".".into()
        } else {
            v.join("/")
        }
    }

    /// kasa_compare.py `_input_key`: `[name, bytes]` of every argument that
    /// names a file (relative to cwd, or the base name of an absolute path)
    fn input_key(cwd: &Path, args: &[String]) -> Value {
        let cwd_s = harness::normpath(&cwd.to_string_lossy());
        let mut out = Vec::new();
        for a in args {
            let p = if a.starts_with('/') { PathBuf::from(a) } else { cwd.join(a) };
            if !p.is_file() {
                continue;
            }
            let b = std::fs::read(&p).unwrap();
            let name = if a.starts_with('/') {
                p.file_name().map(|x| x.to_string_lossy().to_string()).unwrap_or_default()
            } else {
                relpath(&harness::normpath(&format!("{cwd_s}/{a}")), &cwd_s)
            };
            out.push(json!([name, golden::b(&b)]));
        }
        Value::Array(out)
    }

    /// kasa_compare.py `produced`: regular files under root (symlinks
    /// excluded), by relative path
    fn produced(root: &Path) -> std::collections::BTreeMap<String, Vec<u8>> {
        fn walk(base: &Path, d: &Path, out: &mut std::collections::BTreeMap<String, Vec<u8>>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                let Ok(ft) = e.file_type() else { continue };
                let p = e.path();
                if ft.is_dir() {
                    walk(base, &p, out);
                } else if ft.is_file() {
                    let rel = p.strip_prefix(base).unwrap().to_string_lossy().to_string();
                    out.insert(rel, std::fs::read(&p).unwrap_or_default());
                }
            }
        }
        let mut out = std::collections::BTreeMap::new();
        walk(root, root, &mut out);
        out
    }

    fn find(h: &[u8], p: &[u8], from: usize) -> Option<usize> {
        (from..(h.len() + 1).saturating_sub(p.len())).find(|&i| h[i..].starts_with(p))
    }

    /// kasa_compare.py `mask`
    fn mask(b: &[u8]) -> Vec<u8> {
        // LAUNCH_RE: whole lines containing "Analysis launched at "
        let mut a = Vec::new();
        for line in b.split_inclusive(|&c| c == b'\n') {
            if find(line, b"Analysis launched at ", 0).is_none() {
                a.extend_from_slice(line);
            }
        }
        // CPU_RE: CPU time: [0-9.e+-]+ s\.
        let num = |c: u8| c.is_ascii_digit() || b".e+-".contains(&c);
        let mut c = Vec::new();
        let mut i = 0;
        let pat: &[u8] = b"CPU time: ";
        while i < a.len() {
            if a[i..].starts_with(pat) {
                let mut j = i + pat.len();
                while j < a.len() && num(a[j]) {
                    j += 1;
                }
                if j > i + pat.len() && a[j..].starts_with(b" s.") {
                    c.extend_from_slice(b"CPU time: T s.");
                    i = j + 3;
                    continue;
                }
            }
            c.push(a[i]);
            i += 1;
        }
        // VERSION_RE: Kappa Static Analyzer \([^)\n]*\)
        let mut v = Vec::new();
        let pat: &[u8] = b"Kappa Static Analyzer (";
        let mut i = 0;
        while i < c.len() {
            if c[i..].starts_with(pat) {
                if let Some(e) = c[i + pat.len()..].iter().position(|&x| x == b')' || x == b'\n') {
                    if c[i + pat.len() + e] == b')' {
                        v.extend_from_slice(b"Kappa Static Analyzer (VERSION)");
                        i += pat.len() + e + 1;
                        continue;
                    }
                }
            }
            v.push(c[i]);
            i += 1;
        }
        v
    }

    /// run the Rust binary: (exit code, stdout, stderr, timed out)
    fn run_rust(bin: &Path, cwd: &Path, args: &[String], timeout_s: u64) -> (Option<i32>, Vec<u8>, Vec<u8>, bool) {
        use std::io::Read;
        use std::process::{Command, Stdio};
        let mut child = Command::new(bin)
            .args(args)
            .current_dir(cwd)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut so = child.stdout.take().unwrap();
        let mut se = child.stderr.take().unwrap();
        let to = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = so.read_to_end(&mut b);
            b
        });
        let te = std::thread::spawn(move || {
            let mut b = Vec::new();
            let _ = se.read_to_end(&mut b);
            b
        });
        let start = std::time::Instant::now();
        let mut timed_out = false;
        let status = loop {
            if let Some(st) = child.try_wait().unwrap() {
                break Some(st);
            }
            if start.elapsed().as_secs() >= timeout_s {
                let _ = child.kill();
                let _ = child.wait();
                timed_out = true;
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        };
        let (out, err) = (to.join().unwrap(), te.join().unwrap());
        let code = status.and_then(|s| {
            use std::os::unix::process::ExitStatusExt;
            s.code().or(s.signal().map(|n| -n))
        });
        (code, out, err, timed_out)
    }

    enum Verdict {
        Same,
        Known,
        Diff(Vec<String>),
        Unported,
        Skip,
    }

    fn compare_case(repo: &Path, integ: &Path, work: &Path, st: &golden::Store, acc: &Accept, c: &Case) -> Verdict {
        let base = work.join(&c.id);
        let _ = std::fs::remove_dir_all(&base);
        // the OCaml side: the record
        let oroot = base.join("ocaml");
        let ocwd = setup_cwd(integ, &oroot, c);
        let oargs = harness::ocaml_argv(repo, &c.args);
        let key = json!({"run": "KaSa", "case": c.id, "args": oargs, "inputs": input_key(&ocwd, &oargs)});
        let v = st.call(&key, || panic!("replay only"));
        if v["to"].as_bool() == Some(true) {
            let _ = std::fs::remove_dir_all(&base);
            return Verdict::Skip;
        }
        if let Some(files) = v["files"].as_object() {
            for (rel, b) in files {
                let p = oroot.join(rel);
                std::fs::create_dir_all(p.parent().unwrap()).unwrap();
                std::fs::write(&p, golden::unb(b)).unwrap();
            }
        }
        let ocode = v["code"].as_i64();
        // the Rust side
        let rroot = base.join("rust");
        let rcwd = setup_cwd(integ, &rroot, c);
        let (rcode, rout, rerr, rto) =
            run_rust(Path::new(env!("CARGO_BIN_EXE_kasa-reachability-oracle")), &rcwd, &c.args, 300);
        if find(&rerr, b"is not ported yet", 0).is_some() {
            let _ = std::fs::remove_dir_all(&base);
            return Verdict::Unported;
        }
        let undo = harness::ocaml_undo(repo, &c.args);
        let oout = harness::undo_bytes(&undo, &golden::unb(&v["out"]));
        let oerr = harness::undo_bytes(&undo, &golden::unb(&v["err"]));
        let mut items: Vec<(String, String)> = Vec::new();
        if rto {
            items.push(("Rust timeout".into(), "timeout".into()));
        }
        if ocode != rcode.map(i64::from) {
            let s = |x: Option<i64>| x.map_or("None".to_string(), |x| x.to_string());
            items.push((format!("exit {} vs {}", s(ocode), s(rcode.map(i64::from))), "exit".into()));
        }
        if mask(&oout) != mask(&rout) {
            items.push(("stdout".into(), "stdout".into()));
        }
        if mask(&oerr) != mask(&rerr) {
            items.push(("stderr".into(), "stderr".into()));
        }
        let fo: std::collections::BTreeMap<String, Vec<u8>> =
            produced(&oroot).into_iter().map(|(k, b)| (k, harness::undo_bytes(&undo, &b))).collect();
        let fr = produced(&rroot);
        let mut all: Vec<&String> = fo.keys().chain(fr.keys()).collect();
        all.sort();
        all.dedup();
        for p in all {
            match (fo.get(p), fr.get(p)) {
                (Some(_), None) | (None, Some(_)) => {
                    let side = if fo.contains_key(p) { "OCaml" } else { "Rust" };
                    items.push((format!("file {p} only on the {side} side"), format!("file {p}")));
                }
                (Some(a), Some(b)) => {
                    if Path::new(p).file_name().is_some_and(|n| n == "profiling.html") {
                        continue;
                    }
                    if mask(a) != mask(b) {
                        items.push((format!("file {p}"), format!("file {p}")));
                    }
                }
                (None, None) => {}
            }
        }
        let orun = [&oout[..], b"\n", &oerr[..]].concat();
        let rrun = [&rout[..], b"\n", &rerr[..]].concat();
        let bad: Vec<String> =
            items.iter().filter(|(_, art)| acc.explain(&c.id, art, &orun, &rrun).is_none()).map(|(l, _)| l.clone()).collect();
        let verdict = if items.is_empty() {
            Verdict::Same
        } else if bad.is_empty() {
            Verdict::Known
        } else {
            Verdict::Diff(items.into_iter().map(|(l, _)| l).collect())
        };
        if !matches!(verdict, Verdict::Diff(_)) {
            let _ = std::fs::remove_dir_all(&base);
        }
        verdict
    }

    pub fn run(repo: &Path, out: &Path, shard: &str, extra_env: &str) -> bool {
        let st = golden::store_for("l2_oracle_reachability").expect("golden replay");
        let integ = repo.join("tests/integration");
        let acc = Accept::load(repo, "kasa_compare");
        if !acc.unevaluated.is_empty() {
            eprintln!("known_diffs rules not evaluated in this replay (stricter than live): {:?}", acc.unevaluated);
        }
        let (s, n) = shard.split_once('/').map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap())).unwrap();
        let jobs: usize = std::env::var("JOBS").ok().and_then(|j| j.parse().ok()).unwrap_or(8).max(1);
        let _ = std::fs::remove_dir_all(out);
        std::fs::create_dir_all(out).unwrap();
        let mut ok = true;
        for (i, set) in SETS.iter().enumerate() {
            if i % n != s {
                continue;
            }
            let flags = if set.contains("influence-map-accuracy") {
                format!("{set} {extra_env}")
            } else {
                format!("--no-compute-influence-map {set} {extra_env}")
            };
            let extra: Vec<String> = flags.split_whitespace().map(str::to_string).collect();
            let cases = integration_cases(&integ, &extra);
            let work = out.join(format!("set{i}"));
            std::fs::create_dir_all(&work).unwrap();
            let results: Mutex<Vec<(String, Verdict)>> = Mutex::new(Vec::new());
            let next = Mutex::new(0usize);
            std::thread::scope(|sc| {
                for _ in 0..jobs {
                    sc.spawn(|| loop {
                        let k = {
                            let mut g = next.lock().unwrap();
                            let k = *g;
                            *g += 1;
                            k
                        };
                        let Some(c) = cases.get(k) else { break };
                        let v = compare_case(repo, &integ, &work, st, &acc, c);
                        results.lock().unwrap().push((c.id.clone(), v));
                    });
                }
            });
            let mut res = results.into_inner().unwrap();
            res.sort_by(|a, b| a.0.cmp(&b.0));
            let count = |f: fn(&Verdict) -> bool| res.iter().filter(|(_, v)| f(v)).count();
            let diffs: Vec<String> = res
                .iter()
                .filter_map(|(id, v)| match v {
                    Verdict::Diff(w) => Some(format!("FAIL {id} DIFF: {w:?}")),
                    _ => None,
                })
                .collect();
            let line = format!(
                "set {i} [{set}] exit {}: integration SAME {}  DIFF {}  UNPORTED {}  SKIP {}  KNOWN {}",
                u8::from(!diffs.is_empty()),
                count(|v| matches!(v, Verdict::Same)),
                diffs.len(),
                count(|v| matches!(v, Verdict::Unported)),
                count(|v| matches!(v, Verdict::Skip)),
                count(|v| matches!(v, Verdict::Known)),
            );
            eprintln!("{line}");
            let mut text = vec![line];
            text.extend(diffs.iter().cloned());
            let _ = std::fs::write(out.join(format!("set{i}.log")), text.join("\n") + "\n");
            for d in diffs.iter().take(20) {
                eprintln!("{d}");
            }
            if !diffs.is_empty() {
                ok = false;
            }
        }
        ok
    }
}
