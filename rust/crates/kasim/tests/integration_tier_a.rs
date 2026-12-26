//! Output gate on a fast subset of the integration tests
//! (docs/rust-rewrite/INTEGRATION.md): dev/oracle/integration_compare.sh
//! runs each README with the OCaml binaries and with our KaSim, and every
//! output file must be identical.
//!
//! Needs the OCaml build (`dune build @install` → `_build/install/default/bin`);
//! skipped with a message otherwise, or when `KAPPA_SKIP_ORACLE` is set.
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
    if std::env::var_os("KAPPA_SKIP_ORACLE").is_some() {
        eprintln!("KAPPA_SKIP_ORACLE set: skipped");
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
