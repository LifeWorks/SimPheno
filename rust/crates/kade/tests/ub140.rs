//! UB-140 (fixed in Rust; DV-4 no longer emulated): the DNA ladder A = 9975
//! (above the calibrated smart_map depth 174 536) made the Rust KaDE raise
//! `Stack overflow` on purpose while turning the initial state into species.
//! It now writes the ODE file, as OCaml KaDE with UB-140.patch does (probe
//! P18b, runs/11/ub140/p18: identical outputs, default and
//! `--with-symmetries Forward`). Release builds only (about 30 s).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use std::path::Path;
use std::process::Command;

#[test]
fn ub140_species_of_a_huge_initial_state() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: release builds only");
        return;
    }
    let d = std::env::temp_dir().join(format!("kade-test-ub140-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let gen = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../dev/oracle/dv4_ladder.py");
    let m = Command::new("python3").arg("-I").arg(&gen).args(["9975", "0"]).output().unwrap();
    assert!(m.status.success());
    std::fs::write(d.join("m.ka"), &m.stdout).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaDE"))
        .current_dir(&d)
        .args(["m.ka", "-syntax", "3", "-d", "o"])
        .output()
        .unwrap();
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains("Stack overflow"), "{stderr}");
    assert!(d.join("o").join("ode.m").is_file());
    let _ = std::fs::remove_dir_all(&d);
}
