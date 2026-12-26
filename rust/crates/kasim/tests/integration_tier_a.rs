//! Output gate on a fast subset of the integration tests
//! (docs/rust-rewrite/INTEGRATION.md): dev/oracle/integration_compare.sh
//! runs each README with the OCaml binaries and with our KaSim, and every
//! output file must be identical.
//!
//! Needs the OCaml build (`dune build @install` → `_build/install/default/bin`);
//! skipped with a message otherwise, or when `KAPPA_ORACLE=none` is set.
//! Golden replay (`KAPPA_GOLDEN`) runs the script's replay mode in Rust
//! (module `replay`): no OCaml, no Python.
// Unix only (Phase 13): compares with the OCaml tools, whose harness
// (bash scripts, symlinked work trees) and golden records are Unix-only.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

const TESTS: &[&str] = &[
    "simulation/marshal",
    "simulation/reload",
    "simulation/clashing_instances",
    "simulation/counters_create",
    "simulation/rafinements",
    "simulation/snapshot",
    "simulation/print",
    "compiler/counters_enumerate",
    "compiler/var_overwrite",
    "compiler/symmetry",
    "compiler/tokens",
    "boolean_parameters/conflict",
    "cflows/abc",
    "cflows/abc-pert",
    "trace_analysis/side_effects",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

#[test]
fn integration_subset_matches_ocaml() {
    if oracle_client::skip_requested() {
        return;
    }
    let root = repo_root();
    let ocaml = root.join("_build/install/default/bin");
    // golden replay (KAPPA_GOLDEN): integration_compare.sh reads the OCaml
    // outputs from the set (harness `integration`, TESTING.md §6)
    if !oracle_client::golden::replaying() && !ocaml.join("KaSim").exists() {
        eprintln!("no OCaml build at {}: skipped", ocaml.display());
        return;
    }
    let rust_dir = Path::new(env!("CARGO_BIN_EXE_KaSim")).parent().unwrap().to_path_buf();
    let out = std::env::temp_dir().join(format!("kasim-integration-{}", std::process::id()));
    let tests: Vec<&str> = TESTS.iter().copied().filter(|t| root.join("tests/integration").join(t).exists()).collect();
    if oracle_client::golden::replaying() {
        // golden replay without Python (Phase 12): integration_compare.sh's
        // replay mode, in Rust
        let ok = replay::run(&root, &rust_dir, &out, &tests);
        assert!(ok, "integration outputs differ (kept in {})", out.display());
        let _ = std::fs::remove_dir_all(&out);
        return;
    }
    let o = Command::new("bash")
        .arg(root.join("dev/oracle/integration_compare.sh"))
        .arg(&ocaml)
        .arg(&rust_dir)
        .arg(&out)
        .args(&tests)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&o.stdout);
    eprintln!("{stdout}{}", String::from_utf8_lossy(&o.stderr));
    assert!(o.status.success(), "integration outputs differ (kept in {})", out.display());
    let _ = std::fs::remove_dir_all(&out);
}

/// `dev/oracle/integration_compare.sh` in golden replay (`KAPPA_GOLDEN`
/// set, RUSTBIN a directory): the OCaml side's `output/` directories and
/// exit statuses come from the golden harness `integration`, the rust side
/// runs every README with the Rust tools, and the comparison is the
/// script's (`compare_one`: statuses, every output file raw then through
/// the Makefile's filter, the uuid/date/version mask (RAWDIFF), and the
/// `.ref` check). The registry (known_diffs.py) has no rule for this gate,
/// so there is no KNOWN verdict to reproduce.
mod replay {
    use std::path::{Path, PathBuf};
    use std::process::{Command, Stdio};
    use std::sync::Mutex;

    const TOOLS: [&str; 8] = ["KaSim", "KaStor", "KaSa", "KaDE", "KaSimAgent", "KaSaAgent", "KaMoHa", "KappaSwitchman"];

    fn copy_tree(src: &Path, dst: &Path) {
        std::fs::create_dir_all(dst).unwrap();
        for e in std::fs::read_dir(src).unwrap() {
            let e = e.unwrap();
            let (s, d) = (e.path(), dst.join(e.file_name()));
            let ft = e.file_type().unwrap();
            if ft.is_dir() {
                copy_tree(&s, &d);
            } else if ft.is_symlink() {
                let t = std::fs::read_link(&s).unwrap();
                let _ = std::os::unix::fs::symlink(t, &d);
            } else {
                std::fs::copy(&s, &d).unwrap();
            }
        }
    }

    /// regular files under `d`, relative (`find . -type f`)
    fn files_under(d: &Path) -> Vec<String> {
        fn walk(base: &Path, d: &Path, out: &mut Vec<String>) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                let p = e.path();
                let Ok(ft) = e.file_type() else { continue };
                if ft.is_dir() {
                    walk(base, &p, out);
                } else if ft.is_file() {
                    out.push(p.strip_prefix(base).unwrap().to_string_lossy().to_string());
                }
            }
        }
        let mut v = Vec::new();
        walk(d, d, &mut v);
        v
    }

    /// empty `output/` but its `*.ref` (`find output -mindepth 1 -not -name '*.ref' -delete`)
    fn clear_output(o: &Path) {
        std::fs::create_dir_all(o).unwrap();
        for f in files_under(o) {
            if !f.ends_with(".ref") {
                let _ = std::fs::remove_file(o.join(&f));
            }
        }
        // the directories left empty (find -delete removes them too, the
        // .ref files keep theirs)
        fn prune(d: &Path) {
            let Ok(rd) = std::fs::read_dir(d) else { return };
            for e in rd.flatten() {
                if e.file_type().is_ok_and(|t| t.is_dir()) {
                    prune(&e.path());
                    let _ = std::fs::remove_dir(e.path());
                }
            }
        }
        prune(o);
    }

    /// the Makefile's filter: `sed '/uuid/d;/generation time/d;/Kappa Static Analyzer/d;/Analysis launched at/d'`
    fn filt(b: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for line in b.split_inclusive(|&c| c == b'\n') {
            let has = |p: &[u8]| line.windows(p.len()).any(|w| w == p);
            if has(b"uuid") || has(b"generation time") || has(b"Kappa Static Analyzer") || has(b"Analysis launched at") {
                continue;
            }
            out.extend_from_slice(line);
        }
        out
    }

    fn find(h: &[u8], p: &[u8], from: usize) -> Option<usize> {
        (from..h.len().saturating_sub(p.len()) + 1).find(|&i| h[i..].starts_with(p))
    }

    /// `uuid_mask` of the script (its four sed substitutions, per line)
    fn uuid_mask(b: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        for line in b.split_inclusive(|&c| c == b'\n') {
            let (body, nl) = match line.strip_suffix(b"\n") {
                Some(x) => (x, &b"\n"[..]),
                None => (line, &b""[..]),
            };
            // s/\(uuid[^0-9-]*\)-\{0,1\}[0-9][0-9]*/\1UUID/g
            let mut l = Vec::new();
            let mut i = 0;
            while i < body.len() {
                if body[i..].starts_with(b"uuid") {
                    let mut j = i + 4;
                    while j < body.len() && !(body[j].is_ascii_digit() || body[j] == b'-') {
                        j += 1;
                    }
                    let pre = j;
                    if j < body.len() && body[j] == b'-' {
                        j += 1;
                    }
                    if j < body.len() && body[j].is_ascii_digit() {
                        while j < body.len() && body[j].is_ascii_digit() {
                            j += 1;
                        }
                        l.extend_from_slice(&body[i..pre]);
                        l.extend_from_slice(b"UUID");
                        i = j;
                        continue;
                    }
                }
                l.push(body[i]);
                i += 1;
            }
            // s/Analysis launched at .*/Analysis launched at DATE/
            let pat: &[u8] = b"Analysis launched at ";
            if let Some(k) = find(&l, pat, 0) {
                l.truncate(k);
                l.extend_from_slice(b"Analysis launched at DATE");
            }
            // s/Kappa Static Analyzer ([^)]*)/Kappa Static Analyzer (VERSION)/g
            let pat: &[u8] = b"Kappa Static Analyzer (";
            let mut m = Vec::new();
            let mut i = 0;
            while let Some(k) = find(&l, pat, i) {
                match l[k + pat.len()..].iter().position(|&c| c == b')') {
                    Some(e) => {
                        m.extend_from_slice(&l[i..k]);
                        m.extend_from_slice(b"Kappa Static Analyzer (VERSION)");
                        i = k + pat.len() + e + 1;
                    }
                    None => break,
                }
            }
            m.extend_from_slice(&l[i..]);
            // s/generation time: *[0-9.e+-]*/generation time: T/
            let pat: &[u8] = b"generation time:";
            if let Some(k) = find(&m, pat, 0) {
                let mut j = k + pat.len();
                while j < m.len() && m[j] == b' ' {
                    j += 1;
                }
                while j < m.len() && (m[j].is_ascii_digit() || b".e+-".contains(&m[j])) {
                    j += 1;
                }
                let mut n = m[..k].to_vec();
                n.extend_from_slice(b"generation time: T");
                n.extend_from_slice(&m[j..]);
                m = n;
            }
            out.extend_from_slice(&m);
            out.extend_from_slice(nl);
        }
        out
    }

    fn restore(gdir: &Path, out: &Path, kt: &str) {
        let d = out.join("ocaml").join(kt);
        clear_output(&d.join("output"));
        let st = gdir.join(format!("{kt}.status"));
        let status_file = out.join("ocaml").join(format!("{kt}.status"));
        match std::fs::read(&st) {
            Ok(b) => {
                std::fs::write(&status_file, b).unwrap();
                let src = gdir.join(kt).join("output");
                for f in files_under(&src) {
                    let dst = d.join("output").join(&f);
                    std::fs::create_dir_all(dst.parent().unwrap()).unwrap();
                    std::fs::copy(src.join(&f), dst).unwrap();
                }
            }
            Err(_) => {
                eprintln!("golden: no recorded OCaml run of {kt}");
                std::fs::write(&status_file, "NOGOLDEN\n").unwrap();
            }
        }
    }

    fn run_side(out: &Path, kt: &str, timeout: &str) {
        let d = out.join("rust").join(kt);
        clear_output(&d.join("output"));
        let _ = std::fs::remove_file(d.join("error"));
        let log = std::fs::File::create(d.join("output/LOG")).unwrap();
        let err = std::fs::File::create(d.join("output/error.log")).unwrap();
        let st = Command::new("timeout")
            .arg(timeout)
            .arg("sh")
            .arg("README")
            .current_dir(&d)
            .env("KAPPABIN", format!("{}/", out.join(".bin").display()))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(err)
            .status()
            .unwrap();
        let code = st.code().unwrap_or(128 + 9);
        std::fs::write(out.join("rust").join(format!("{kt}.status")), format!("{code}\n")).unwrap();
    }

    fn compare_one(root: &Path, out: &Path, kt: &str) -> (bool, Vec<String>, usize) {
        let mut res = Vec::new();
        let st = |side: &str| std::fs::read_to_string(out.join(side).join(format!("{kt}.status"))).unwrap_or_default().trim().to_string();
        let (st_o, st_r) = (st("ocaml"), st("rust"));
        if st_o != st_r {
            res.push(format!("STATUS {kt} ocaml={st_o} rust={st_r}"));
        }
        if st_o == "124" {
            res.push(format!("TIMEOUT {kt} (ocaml)"));
        }
        let od = out.join("ocaml").join(kt).join("output");
        let rd = out.join("rust").join(kt).join("output");
        let mut files: Vec<String> = files_under(&od).into_iter().chain(files_under(&rd)).filter(|f| !f.ends_with(".ref")).collect();
        files.sort();
        files.dedup();
        for f in &files {
            let base = Path::new(f).file_name().unwrap().to_string_lossy().to_string();
            if ["profiling.txt", "profiling.html", "compression_status.txt"].contains(&base.as_str()) {
                continue;
            }
            let (o, r) = (od.join(f), rd.join(f));
            if !o.is_file() || !r.is_file() {
                let yn = |p: &Path| if p.is_file() { "y" } else { "n" };
                res.push(format!("MISSING {kt}/output/./{f} ocaml={} rust={}", yn(&o), yn(&r)));
                continue;
            }
            let (ob, rb) = (std::fs::read(&o).unwrap(), std::fs::read(&r).unwrap());
            if ob != rb {
                if filt(&ob) == filt(&rb) {
                    if uuid_mask(&ob) != uuid_mask(&rb) {
                        res.push(format!("RAWDIFF {kt}/output/./{f}"));
                    }
                } else {
                    res.push(format!("DIFF {kt}/output/./{f}"));
                }
            }
        }
        let refdir = root.join("tests/integration").join(kt).join("output");
        let mut refs: Vec<String> = std::fs::read_dir(&refdir)
            .map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().to_string()).filter(|n| n.ends_with(".ref")).collect())
            .unwrap_or_default();
        refs.sort();
        for r in refs {
            let base = r.trim_end_matches(".ref");
            let refb = std::fs::read(refdir.join(&r)).unwrap_or_default();
            let ok = |p: PathBuf| match std::fs::read(&p) {
                Ok(b) if p.is_file() => filt(&b) == refb,
                _ => !p.is_file() && refb.is_empty(),
            };
            if ok(od.join(base)) {
                if !ok(rd.join(base)) {
                    res.push(format!("REFFAIL {kt}/output/{base}"));
                }
            } else {
                res.push(format!("REF-OCAML-FAILS {kt}/output/{base}"));
            }
        }
        let fail = res.iter().any(|l| !(l.starts_with("REF-OCAML-FAILS") || l.starts_with("TIMEOUT")));
        (!fail, res, files.len())
    }

    pub fn run(root: &Path, rust_dir: &Path, out: &Path, tests: &[&str]) -> bool {
        let gdir = oracle_client::golden::harness_dir("integration").expect("golden replay").join("files");
        eprintln!("golden replay: OCaml side from {} ({})", gdir.display(), oracle_client::golden::flavour());
        let _ = std::fs::remove_dir_all(out);
        let bin = out.join(".bin-rust");
        std::fs::create_dir_all(&bin).unwrap();
        for t in TOOLS {
            std::fs::copy(rust_dir.join(t), bin.join(t)).unwrap_or_else(|e| panic!("no Rust {t} in {}: {e}", rust_dir.display()));
        }
        std::os::unix::fs::symlink(".bin-rust", out.join(".bin")).unwrap();
        for side in ["ocaml", "rust"] {
            copy_tree(&root.join("tests/integration"), &out.join(side));
        }
        for kt in tests {
            restore(&gdir, out, kt);
        }
        let timeout = std::env::var("TIMEOUT").unwrap_or_else(|_| "1800".into());
        let jobs: usize = std::env::var("JOBS").ok().and_then(|j| j.parse().ok()).unwrap_or(8).max(1);
        let queue = Mutex::new(tests.to_vec());
        std::thread::scope(|s| {
            for _ in 0..jobs {
                s.spawn(|| loop {
                    let Some(kt) = queue.lock().unwrap().pop() else { break };
                    run_side(out, kt, &timeout);
                });
            }
        });
        let _ = std::fs::remove_file(out.join(".bin"));
        let mut summary = Vec::new();
        let mut details = Vec::new();
        let (mut n_ok, mut n_fail, mut n_files) = (0, 0, 0);
        for kt in tests {
            let (ok, res, nf) = compare_one(root, out, kt);
            n_files += nf;
            if ok {
                n_ok += 1;
                summary.push(format!("OK       {kt}"));
            } else {
                n_fail += 1;
                summary.push(format!("FAIL     {kt}"));
            }
            details.extend(res);
        }
        summary.sort();
        summary.extend(details);
        let text = summary.join("\n") + "\n";
        let _ = std::fs::write(out.join("summary.txt"), &text);
        eprintln!("{text}tests OK: {n_ok}, FAIL: {n_fail}; output files compared: {n_files}");
        n_fail == 0
    }
}
