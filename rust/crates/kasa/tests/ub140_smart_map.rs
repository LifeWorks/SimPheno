//! UB-140 (fixed in Rust; DV-4 no longer emulated): OCaml's non-tail
//! `List_util.smart_map` overflowed its stack on the tests of a huge
//! species (DNA ladder A = 9975, above the calibrated depth 174 534, so
//! the Rust port used to raise `Stack overflow` on purpose). KaSa now
//! computes the symmetries, as OCaml KaSa with UB-140.patch does (probe
//! P18a, runs/11/ub140/p18: identical outputs). Release builds only (about
//! 20 s; much slower unoptimised).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use std::path::Path;
use std::process::Command;

#[test]
fn ub140_compute_symmetries_on_a_huge_species() {
    if cfg!(debug_assertions) {
        eprintln!("skipped: release builds only");
        return;
    }
    let d = std::env::temp_dir().join(format!("kasa-test-ub140-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let gen = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../dev/oracle/dv4_ladder.py");
    let m = Command::new("python3").arg("-I").arg(&gen).args(["9975", "0"]).output().unwrap();
    assert!(m.status.success());
    std::fs::write(d.join("m.ka"), &m.stdout).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaSa"))
        .current_dir(&d)
        .args(["m.ka", "-syntax", "3", "--compute-symmetries", "--output-directory", "o"])
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout);
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    assert!(!stderr.contains("Stack overflow") && !stdout.contains("Stack overflow"), "{stderr}");
    assert!(stdout.contains("Symmetries:"), "{stdout}");
    let _ = std::fs::remove_dir_all(&d);
}
