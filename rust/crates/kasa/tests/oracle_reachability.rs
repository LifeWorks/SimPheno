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
//! (`dune build dev/oracle/oracle_kasa_reachability.exe`).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use std::path::PathBuf;

#[test]
fn reachability_vs_oracle_kasa_reachability() {
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let ocaml = repo.join("_build/default/dev/oracle/oracle_kasa_reachability.exe");
    if !ocaml.exists() {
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
        .status()
        .expect("kasa_reachability_oracle.sh");
    assert!(status.success(), "differences: see {}", out.display());
}
