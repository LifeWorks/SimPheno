//! Phase 12 check of `oracle_client::harness` against the Python it
//! replaces: `KAPPA_HARNESS_DUMP=DIR cargo test -p oracle-client --test
//! harness_dump -- --ignored` writes what `dev/oracle/kasa_models.py
//! integration|examples` and `dev/oracle/dv4_ladder.py` print, for a diff
//! with the scripts' outputs (runs/11/p12).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use oracle_client::harness;
use std::path::PathBuf;

#[test]
#[ignore]
fn dump_for_a_diff_with_the_python() {
    let d = PathBuf::from(std::env::var("KAPPA_HARNESS_DUMP").expect("KAPPA_HARNESS_DUMP"));
    std::fs::create_dir_all(&d).unwrap();
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let fmt = |v: Vec<(String, Vec<String>)>| -> String {
        v.iter().map(|(s, f)| format!("{s}\t{}\n", f.join(" "))).collect()
    };
    std::fs::write(d.join("integration.txt"), fmt(harness::kasa_models_integration(&repo))).unwrap();
    std::fs::write(d.join("examples.txt"), fmt(harness::kasa_models_examples(&repo))).unwrap();
    for (a, nb) in [(9975, 0), (101, 3), (2, 0), (1, 0), (7, 2)] {
        std::fs::write(d.join(format!("dv4_{a}_{nb}.ka")), harness::dv4_ladder(a, nb)).unwrap();
    }
}
