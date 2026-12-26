//! Lockstep gate on a fast subset of the Tier-A integration tests
//! (docs/rust-rewrite/LOCKSTEP.md): each test README is run twice, with
//! the OCaml oracle's KaSim and with ours (other tools, e.g. KaSa, come
//! from the OCaml build in both runs), with `KAPPA_LOCKSTEP_EVERY=1`, and
//! the traces must be identical. The Rust runs also check the invariants
//! after every event (`KAPPA_CHECK_INVARIANTS=1`).
//!
//! Needs the OCaml build (`dune build @install` → `_build/install/default/bin`);
//! skipped with a message otherwise, or when `KAPPA_ORACLE=none` is set.
//! With `KNOWN_DIFFS_PATCHED_BIN`, the OCaml KaSim comes from the patched
//! oracle (dev/oracle/known_diffs/patched_bin.sh; KNOWN_DIFFS.md, "Patched
//! KaSim oracle").
// Unix only (Phase 13): compares with the OCaml tools, whose harness
// (bash scripts, symlinked work trees) and golden records are Unix-only.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::Command;

const TESTS: &[&str] = &[
    "simulation/counters_create",
    "simulation/side_effect",
    "compiler/lpc1",
    "simulation/counters_deg",
    "simulation/marshal",
    "compiler/counters_everywhere",
    "compiler/site_twice_in_agent",
    "compiler/counters_perturbation",
    "simulation/del_pert",
    "simulation/perturbation_after_deadlock",
    "simulation/clash",
    "compiler/counters_syntax_errors",
    "compiler/counters_init_pert",
    "compiler/counters_smaller_than",
    "simulation/mix_changing_pert",
    "simulation/swapping_unary",
    "simulation/perturbation_null_event",
    "compiler/counters_signature_with_contact_map",
    "simulation/self_loop",
    "simulation/reload",
    "simulation/clashing_instances",
    "simulation/distance2_unary_abbc",
];

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn copy_dir(src: &Path, dst: &Path) {
    std::fs::create_dir_all(dst).unwrap();
    for e in std::fs::read_dir(src).unwrap().flatten() {
        let p = e.path();
        let d = dst.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &d);
        } else {
            std::fs::copy(&p, &d).unwrap();
        }
    }
}

/// Runs `kind/name`'s README with the given bin dir; returns the trace and
/// the combined output.
fn run(root: &Path, work: &Path, bin: &Path, test: &str, tag: &str, check: bool) -> (String, String) {
    let name = test.replace('/', "__");
    // the directory name shows in some command lines: same on both sides
    let dir = work.join(tag).join(test.rsplit('/').next().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
    copy_dir(&root.join("tests/integration").join(test), &dir);
    let out = dir.join("output");
    std::fs::create_dir_all(&out).unwrap();
    for e in std::fs::read_dir(&out).unwrap().flatten() {
        if !e.file_name().to_string_lossy().ends_with(".ref") {
            let p = e.path();
            if p.is_dir() {
                std::fs::remove_dir_all(p).unwrap();
            } else {
                std::fs::remove_file(p).unwrap();
            }
        }
    }
    let _ = std::fs::remove_file(dir.join("error"));
    let trace = work.join(format!("{name}.{tag}.jsonl"));
    let _ = std::fs::remove_file(&trace);
    let mut cmd = Command::new("sh");
    cmd.arg("README")
        .current_dir(&dir)
        .env("KAPPABIN", format!("{}/", bin.display()))
        .env("KAPPA_LOCKSTEP", &trace)
        .env("KAPPA_LOCKSTEP_EVERY", "1");
    if check {
        cmd.env("KAPPA_CHECK_INVARIANTS", "1");
    } else {
        cmd.env_remove("KAPPA_CHECK_INVARIANTS");
    }
    let o = cmd.output().unwrap();
    let log = format!("{}{}", String::from_utf8_lossy(&o.stdout), String::from_utf8_lossy(&o.stderr));
    (std::fs::read_to_string(&trace).unwrap_or_default(), log)
}

#[test]
fn tier_a_subset_traces_identical() {
    if oracle_client::skip_requested() {
        return;
    }
    let root = repo_root();
    let replay = oracle_client::golden::replaying();
    let ocaml_bin = root.join("_build/install/default/bin");
    if !replay && !ocaml_bin.join("KaSim").exists() {
        eprintln!("skipped: no OCaml build in {}", ocaml_bin.display());
        return;
    }
    let work = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("lockstep_tier_a");
    let _ = std::fs::remove_dir_all(&work);
    if replay {
        // golden replay: the OCaml traces are recorded, every tool is ours
        let rust = PathBuf::from(env!("CARGO_BIN_EXE_KaSim")).parent().unwrap().to_path_buf();
        let role = if oracle_client::golden::patched_bin().is_some() { "patched/KaSim" } else { "KaSim" };
        return compare(&root, &work, None, &rust, role);
    }
    // patched OCaml oracle (KNOWN_DIFFS_PATCHED_BIN): its simulating tools
    let o = Command::new("bash")
        .arg(root.join("dev/oracle/known_diffs/patched_bin.sh"))
        .arg(&ocaml_bin)
        .arg(work.join("ocaml-bin"))
        .output()
        .unwrap();
    assert!(o.status.success(), "patched_bin.sh: {}", String::from_utf8_lossy(&o.stderr));
    let ocaml_bin = PathBuf::from(String::from_utf8(o.stdout).unwrap().trim());
    // the OCaml tools, with our KaSim
    let mixed = work.join("bin");
    std::fs::create_dir_all(&mixed).unwrap();
    for e in std::fs::read_dir(&ocaml_bin).unwrap().flatten() {
        if e.file_name() != "KaSim" {
            std::os::unix::fs::symlink(e.path(), mixed.join(e.file_name())).unwrap();
        }
    }
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_KaSim"), mixed.join("KaSim")).unwrap();
    let role = if ocaml_bin.starts_with(root.join("_build")) { "KaSim" } else { "patched/KaSim" };
    compare(&root, &work, Some(&ocaml_bin), &mixed, role);
}

/// The test directory's files as `[relative path, sha256]` (part of the
/// golden key of its OCaml trace)
fn tree_key(dir: &Path) -> Vec<serde_json::Value> {
    fn walk(d: &Path, root: &Path, out: &mut Vec<serde_json::Value>) {
        let mut es: Vec<PathBuf> = std::fs::read_dir(d).unwrap().flatten().map(|e| e.path()).collect();
        es.sort();
        for p in es {
            let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
            // outputs of earlier runs are not inputs (the run copies the
            // directory and empties output/ but for the `.ref` files)
            if rel == "error" || (rel.starts_with("output/") && !rel.ends_with(".ref")) {
                continue;
            }
            if p.is_dir() {
                walk(&p, root, out);
            } else {
                let rel = p.strip_prefix(root).unwrap().to_string_lossy().to_string();
                let h: String = oracle_client::golden::sha256(&std::fs::read(&p).unwrap()).iter().map(|b| format!("{b:02x}")).collect();
                out.push(serde_json::json!([rel, h]));
            }
        }
    }
    let mut v = Vec::new();
    walk(dir, dir, &mut v);
    v
}

/// OCaml (live, or recorded in golden mode: oracle_client::golden) against
/// the Rust KaSim on every test of `TESTS`
fn compare(root: &Path, work: &Path, ocaml_bin: Option<&Path>, mixed: &Path, role: &str) {
    let mut failures = Vec::new();
    for t in TESTS {
        let key = serde_json::json!({"run": role, "lockstep": t, "files": tree_key(&root.join("tests/integration").join(t))});
        let tdir = work.join("ocaml").join(t.rsplit('/').next().unwrap());
        let v = oracle_client::golden::call(&key, || {
            let (trace, _) = run(root, work, ocaml_bin.unwrap(), t, "ocaml", false);
            oracle_client::golden::work_out(trace.as_bytes(), &tdir)
        });
        let ocaml = String::from_utf8(oracle_client::golden::work_in(&v, &tdir)).unwrap();
        let (rust, log) = run(root, work, mixed, t, "rust", true);
        assert!(ocaml.lines().count() > 1, "{t}: the OCaml run simulated nothing");
        match trace_diff::compare(&ocaml, &rust) {
            trace_diff::Outcome::Identical { lines } => eprintln!("{t}: identical ({lines} lines)"),
            o => failures.push(format!("{t}: {}", trace_diff::render(&o))),
        }
        if log.contains("Invariant violated") {
            failures.push(format!("{t}: {}", log.lines().find(|l| l.contains("Invariant violated")).unwrap()));
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
