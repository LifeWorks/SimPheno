//! `Ast.compil_of_json` / `Ast.compil_to_json` vs OCaml: for every `*.ka`
//! file of the repository, in syntax 4 and 3, the OCaml oracle parses the
//! file and returns `Yojson.Basic.to_string (Ast.compil_to_json compil)`.
//! The Rust side reads that text back with `compil_of_json` and writes it
//! again with `compil_to_json`; the two strings must be byte-identical.
//! The oracle also reports whether OCaml's own JSON round trip is lossless.
//!
//! UB-10 (fixed: an `Absent` agent keeps its location, `{"absent":LOC}`):
//! the patched `kappa_oracle` of `$KNOWN_DIFFS_PATCHED_BIN` is used when its
//! `PATCHES` lists UB-10, so the located form is round-tripped too; the
//! unpatched oracle writes `null`, which also round-trips.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::json_read::parse;
use kappa_grammar::ast::{compil_of_json, compil_to_json, compil_to_json_string};
use oracle_client::{skip_requested, Oracle};
use serde_json::json;
use std::path::{Path, PathBuf};

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn walk(dir: &Path, root: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<_> = rd.filter_map(|e| e.ok()).map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        let rel = p.strip_prefix(root).unwrap();
        let skip = rel.starts_with("_build") || rel.starts_with("rust/target") || rel.starts_with(".git");
        if skip || p.file_name().is_some_and(|n| n == "node_modules") {
            continue;
        }
        if p.is_dir() && !p.is_symlink() {
            walk(&p, root, out);
        } else if p.extension().is_some_and(|e| e == "ka") {
            out.push(p);
        }
    }
}

/// Undo the oracle's `esc_bytes` (`\xHH` for bytes >= 0x80 and `\`).
fn unesc_bytes(s: &str) -> Vec<u8> {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' && i + 3 < b.len() && b[i + 1] == b'x' {
            out.push(u8::from_str_radix(std::str::from_utf8(&b[i + 2..i + 4]).unwrap(), 16).unwrap());
            i += 4;
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

fn run() {
    let patched = oracle_client::patched_oracle_path("kappa_oracle", "UB-10");
    eprintln!("oracle with UB-10: {}", patched.is_some());
    let mut oracle = match patched.map_or_else(Oracle::spawn, Oracle::spawn_path) {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e} (build it with `dune build dev/oracle/kappa_oracle.exe`, or set KAPPA_ORACLE=none to skip)"),
    };
    let root = repo_root();
    let mut files = Vec::new();
    walk(&root, &root, &mut files);
    assert!(files.len() > 100, "found only {} .ka files", files.len());
    let mut failures = Vec::new();
    let mut lossy = Vec::new();
    for syntax in [4, 3] {
        let (mut ok, mut errors, mut identical, mut absent) = (0, 0, 0, 0);
        for f in &files {
            let path = f.to_str().unwrap();
            let rel = f.strip_prefix(&root).unwrap().display().to_string();
            let resp = oracle.call(&json!({"cmd": "parse", "syntax": syntax, "files": [path]})).unwrap();
            let Some(text) = resp.get("ok").and_then(|v| v.as_str()) else {
                errors += 1;
                continue;
            };
            ok += 1;
            if resp.get("roundtrip") != Some(&json!(true)) {
                lossy.push(format!("v{syntax} {rel}"));
            }
            let text = ocaml_compat::ostr::of_bytes(&unesc_bytes(text));
            if text.contains("{\"absent\":") {
                absent += 1;
            }
            let j = match parse(&text) {
                Ok(j) => j,
                Err(e) => {
                    failures.push(format!("v{syntax} {rel}: JSON parse: {e}"));
                    continue;
                }
            };
            let c = match compil_of_json(&j) {
                Ok(c) => c,
                Err(e) => {
                    failures.push(format!("v{syntax} {rel}: compil_of_json: {e}"));
                    continue;
                }
            };
            let back = compil_to_json(&c).to_compact_string();
            // the direct writer (KaMoHa, KappaSwitchman, the parse driver) = the tree
            assert_eq!(compil_to_json_string(&c), back, "v{syntax} {rel}: write_compil_json != compil_to_json");
            if back == text {
                identical += 1;
            } else {
                let at = back.bytes().zip(text.bytes()).take_while(|(a, b)| a == b).count();
                let lo = at.saturating_sub(80);
                let ctx = |s: &str| s.get(lo..(at + 80).min(s.len())).unwrap_or("").to_string();
                failures.push(format!(
                    "v{syntax} {rel}: differs at byte {at}\n  ocaml: {}\n  rust:  {}",
                    ctx(&text),
                    ctx(&back)
                ));
            }
        }
        eprintln!(
            "syntax {syntax}: {} files, {ok} parsed OK ({errors} parse errors), {identical} byte-identical round trips, \
             {absent} with a located absent agent (UB-10)",
            files.len()
        );
    }
    eprintln!("OCaml JSON round trip lossy (roundtrip=false) for {} parses:", lossy.len());
    for l in &lossy {
        eprintln!("  {l}");
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.join("\n"));
}

#[test]
fn compil_json_roundtrip_matches_ocaml() {
    // deep expressions recurse; give the walker a large stack
    std::thread::Builder::new().stack_size(512 << 20).spawn(run).unwrap().join().unwrap();
}
