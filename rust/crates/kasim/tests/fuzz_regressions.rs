//! Regression cases found by the random-model differential fuzzer
//! (`dev/fuzz/kafuzz.py`, docs/rust-rewrite/FUZZ.md). Each case is a
//! directory of `rust/tests/fuzz_regressions/` holding the minimised
//! `model.ka` and `cmd.json` (`{"args": [...KaSim options...], "note": ...}`).
//! Both KaSims run `KaSim ../model.ka ARGS -d out` in a fresh directory as
//! the fuzzer runs them (same `argv[0]`, lockstep trace of every event);
//! exit status, stdout, stderr, every file left in the working directory
//! and the lockstep traces must be identical (uuid values and durations
//! masked).
//!
//! Needs the OCaml build (`_build/install/default/bin`); skipped with a
//! message otherwise, or when `KAPPA_ORACLE=none` is set. With
//! `KNOWN_DIFFS_PATCHED_BIN` holding a patched OCaml KaSim
//! (dev/oracle/known_diffs/build_patched.sh; not with `KNOWN_DIFFS=0`), the
//! OCaml KaSim and KaStor come from there (docs/rust-rewrite/KNOWN_DIFFS.md,
//! "Patched KaSim oracle"). A case whose `cmd.json` has
//! `"patched_oracle": "UB-n"` needs that patched oracle (its expected
//! behaviour is the one of a fixed upstream bug) and is skipped without it.
// Unix only (Phase 13): compares with the OCaml tools, whose harness
// (bash scripts, symlinked work trees) and golden records are Unix-only.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn files(dir: &Path, base: &Path, out: &mut BTreeSet<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            files(&p, base, out);
        } else {
            out.insert(p.strip_prefix(base).unwrap().to_path_buf());
        }
    }
}

/// uuid values and durations differ between two OCaml runs too
fn mask(b: &[u8]) -> Vec<u8> {
    let s: String = b.iter().map(|&c| c as char).collect();
    let mut out = String::new();
    let mut rest = s.as_str();
    // `uuid...<digits>` -> `uuid...UUID`; `took Xs` -> `took Ts`; `time: X` -> `time: T`
    while !rest.is_empty() {
        if let Some(r) = rest.strip_prefix("uuid") {
            out.push_str("uuid");
            let skip = r.find(|c: char| c.is_ascii_digit() || c == '-').unwrap_or(r.len());
            out.push_str(&r[..skip]);
            let r2 = &r[skip..];
            let n = r2.trim_start_matches('-').trim_start_matches(|c: char| c.is_ascii_digit());
            if n.len() < r2.len() {
                out.push_str("UUID");
            }
            rest = n;
        } else if let Some(r) = rest.strip_prefix("took ") {
            out.push_str("took T");
            rest = r.trim_start_matches(|c: char| c.is_ascii_digit() || ".e+-".contains(c));
        } else if let Some(r) = rest.strip_prefix("time: ") {
            out.push_str("time: T");
            rest = r.trim_start_matches(|c: char| c.is_ascii_digit() || ".e+-".contains(c));
        } else {
            let c = rest.chars().next().unwrap();
            out.push(c);
            rest = &rest[c.len_utf8()..];
        }
    }
    out.chars().map(|c| c as u8).collect()
}

struct Run {
    /// `None`: killed by a signal, or still running after the timeout
    status: Option<i32>,
    timed_out: bool,
    stdout: Vec<u8>,
    stderr: Vec<u8>,
    trace: String,
}

fn run(w: &Path, bin: &Path, side: &str, args: &[String], timeout: Option<f64>, nofile: Option<u64>) -> Run {
    let cwd = w.join(side);
    let _ = std::fs::remove_dir_all(&cwd);
    std::fs::create_dir_all(&cwd).unwrap();
    let link = w.join("bin");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(bin, &link).unwrap();
    let trace = w.join(format!("{side}.jsonl"));
    let _ = std::fs::remove_file(&trace);
    let (so, se) = (w.join(format!("{side}.stdout")), w.join(format!("{side}.stderr")));
    // cmd.json "nofile": run under `prlimit --nofile=N` (few file descriptors)
    let mut cmd = match nofile {
        None => Command::new(link.join("KaSim")),
        Some(n) => {
            let mut c = Command::new("prlimit");
            c.arg(format!("--nofile={n}")).arg(link.join("KaSim"));
            c
        }
    };
    let mut child = cmd
        .arg("../model.ka")
        .args(args)
        .args(["-d", "out"])
        .current_dir(&cwd)
        .env("KAPPA_LOCKSTEP", &trace)
        .env("KAPPA_LOCKSTEP_EVERY", "1")
        .env_remove("KAPPA_CHECK_INVARIANTS")
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&so).unwrap())
        .stderr(std::fs::File::create(&se).unwrap())
        .spawn()
        .unwrap();
    // a case whose OCaml run never ends (cmd.json "timeout"): both runs
    // are killed after `timeout` seconds and must both still be running
    let t0 = std::time::Instant::now();
    let mut timed_out = false;
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st.code();
        }
        if timeout.is_some_and(|t| t0.elapsed().as_secs_f64() > t) {
            child.kill().unwrap();
            child.wait().unwrap();
            timed_out = true;
            break None;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    Run {
        status,
        timed_out,
        stdout: std::fs::read(&so).unwrap(),
        stderr: std::fs::read(&se).unwrap(),
        trace: std::fs::read_to_string(&trace).unwrap_or_default(),
    }
}

/// The OCaml run of a case, recorded / replayed in golden mode
/// (oracle_client::golden; key: the case's model, arguments and limits)
fn run_ocaml(w: &Path, bin: &Path, patched: bool, name: &str, args: &[String], timeout: Option<f64>, nofile: Option<u64>) -> Run {
    use oracle_client::golden;
    use serde_json::json;
    let key = json!({
        "run": if patched { "patched/KaSim" } else { "KaSim" },
        "case": name,
        "model": golden::b(&std::fs::read(w.join("model.ka")).unwrap()),
        "args": args,
        "timeout": timeout.map(|t| t.to_string()),
        "nofile": nofile,
    });
    let v = golden::call(&key, || {
        let o = run(w, bin, "ocaml", args, timeout, nofile);
        json!({
            "status": o.status,
            "timed_out": o.timed_out,
            "stdout": golden::work_out(&o.stdout, w),
            "stderr": golden::work_out(&o.stderr, w),
            "trace": golden::work_out(o.trace.as_bytes(), w),
            "files": golden::snapshot_dir(&w.join("ocaml")),
        })
    });
    if golden::replaying() {
        let cwd = w.join("ocaml");
        let _ = std::fs::remove_dir_all(&cwd);
        std::fs::create_dir_all(&cwd).unwrap();
        golden::restore_dir(&cwd, &v["files"]);
    }
    Run {
        status: v["status"].as_i64().map(|c| c as i32),
        timed_out: v["timed_out"].as_bool().unwrap(),
        stdout: golden::work_in(&v["stdout"], w),
        stderr: golden::work_in(&v["stderr"], w),
        trace: String::from_utf8(golden::work_in(&v["trace"], w)).unwrap(),
    }
}

#[test]
fn fuzz_regressions_identical() {
    if oracle_client::skip_requested() {
        return;
    }
    let root = repo_root();
    let replay = oracle_client::golden::replaying();
    // golden replay: the OCaml runs are recorded, the other tools are ours
    let ocaml_bin = if replay {
        PathBuf::from(env!("CARGO_BIN_EXE_KaSim")).parent().unwrap().to_path_buf()
    } else {
        root.join("_build/install/default/bin")
    };
    if !ocaml_bin.join("KaSim").exists() {
        eprintln!("skipped: no OCaml build in {}", ocaml_bin.display());
        return;
    }
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("fuzz_regressions");
    let _ = std::fs::remove_dir_all(&work);
    // patched oracle: the OCaml tools with KaSim and KaStor from there
    let patched = oracle_client::golden::patched_bin()
        .filter(|p| p.join("KaSim").exists() && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0"));
    let patches = patched
        .as_ref()
        .and_then(|p| std::fs::read_to_string(p.join("PATCHES")).ok())
        .unwrap_or_default();
    let ocaml_bin = match &patched {
        None => ocaml_bin,
        Some(_) if replay => ocaml_bin,
        Some(p) => {
            let d = work.join("ocaml-bin");
            std::fs::create_dir_all(&d).unwrap();
            for e in std::fs::read_dir(&ocaml_bin).unwrap().flatten() {
                let t = e.file_name();
                let src = if (t == "KaSim" || t == "KaStor") && p.join(&t).exists() { p.join(&t) } else { e.path() };
                std::os::unix::fs::symlink(src, d.join(&t)).unwrap();
            }
            eprintln!("patched OCaml KaSim/KaStor from {} (PATCHES: {})", p.display(), patches.split_whitespace().collect::<Vec<_>>().join(" "));
            d
        }
    };
    // the OCaml tools (KaStor, ...), with our KaSim
    let mixed = work.join("rust-bin");
    std::fs::create_dir_all(&mixed).unwrap();
    for e in std::fs::read_dir(&ocaml_bin).unwrap().flatten() {
        if e.file_name() != "KaSim" && e.path().is_file() {
            std::os::unix::fs::symlink(e.path(), mixed.join(e.file_name())).unwrap();
        }
    }
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_KaSim"), mixed.join("KaSim")).unwrap();
    let cases_dir = root.join("rust/tests/fuzz_regressions");
    let mut cases: Vec<PathBuf> =
        std::fs::read_dir(&cases_dir).unwrap().flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect();
    cases.sort();
    assert!(!cases.is_empty());
    let mut failures = Vec::new();
    for case in &cases {
        let name = case.file_name().unwrap().to_string_lossy().to_string();
        let cmd: serde_json::Value =
            serde_json::from_str(&std::fs::read_to_string(case.join("cmd.json")).unwrap()).unwrap();
        let args: Vec<String> =
            cmd["args"].as_array().unwrap().iter().map(|a| a.as_str().unwrap().to_string()).collect();
        if let Some(ub) = cmd["patched_oracle"].as_str() {
            if !patches.split_whitespace().any(|u| u == ub) {
                eprintln!("{name}: skipped (needs the patched OCaml oracle with {ub}: KNOWN_DIFFS_PATCHED_BIN)");
                continue;
            }
        }
        let w = work.join(&name);
        std::fs::create_dir_all(&w).unwrap();
        std::fs::copy(case.join("model.ka"), w.join("model.ka")).unwrap();
        let timeout = cmd["timeout"].as_f64();
        let nofile = cmd["nofile"].as_u64();
        let o = run_ocaml(&w, &ocaml_bin, patched.is_some(), &name, &args, timeout, nofile);
        let r = run(&w, &mixed, "rust", &args, timeout, nofile);
        let mut bad = Vec::new();
        if timeout.is_some() && !o.timed_out {
            bad.push(format!("OCaml was expected to hang but ended (status {:?})", o.status));
        }
        if o.status != r.status || o.timed_out != r.timed_out {
            bad.push(format!(
                "status ocaml={:?}{} rust={:?}{}",
                o.status,
                if o.timed_out { " (timeout)" } else { "" },
                r.status,
                if r.timed_out { " (timeout)" } else { "" }
            ));
        }
        if mask(&o.stdout) != mask(&r.stdout) {
            bad.push(format!(
                "stdout\n--- ocaml\n{}\n--- rust\n{}",
                String::from_utf8_lossy(&o.stdout),
                String::from_utf8_lossy(&r.stdout)
            ));
        }
        if mask(&o.stderr) != mask(&r.stderr) {
            bad.push(format!(
                "stderr\n--- ocaml\n{}\n--- rust\n{}",
                String::from_utf8_lossy(&o.stderr),
                String::from_utf8_lossy(&r.stderr)
            ));
        }
        let (mut fo, mut fr) = (BTreeSet::new(), BTreeSet::new());
        files(&w.join("ocaml"), &w.join("ocaml"), &mut fo);
        files(&w.join("rust"), &w.join("rust"), &mut fr);
        for f in fo.union(&fr) {
            match (std::fs::read(w.join("ocaml").join(f)), std::fs::read(w.join("rust").join(f))) {
                (Ok(a), Ok(b)) => {
                    if mask(&a) != mask(&b) {
                        bad.push(format!("file {} differs", f.display()));
                    }
                }
                _ => bad.push(format!("file {} produced by one side only", f.display())),
            }
        }
        match trace_diff::compare(&o.trace, &r.trace) {
            trace_diff::Outcome::Identical { lines } => {
                eprintln!("{name}: identical (status {:?}, {lines} trace lines)", o.status)
            }
            d => bad.push(trace_diff::render(&d)),
        }
        if !bad.is_empty() {
            failures.push(format!("{name}: {}", bad.join("\n")));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n\n"));
}
