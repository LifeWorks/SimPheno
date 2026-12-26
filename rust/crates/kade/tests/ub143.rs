//! UB-143 (fixed in Rust): the unary applications of a binary rule (`@ k
//! {k1}`) whose patterns embed several ways into one species. OCaml applied
//! every embedding to the same mixture and died on the second one
//! (`Assertion failed`, core/siteGraphs/edges.ml line 664, exit 2, no ODE
//! file); KaDE with UB-143.patch and the Rust port write the ODE file.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use std::path::PathBuf;
use std::process::Command;

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kade-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run(name: &str, model: &str, args: &[&str]) -> (PathBuf, String) {
    let d = tmpdir(name);
    std::fs::write(d.join("model.ka"), model).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaDE"))
        .current_dir(&d)
        .arg("model.ka")
        .args(args)
        .args(["-d", "out"])
        .output()
        .unwrap();
    let err = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "{name}: {err}");
    assert!(!err.contains("Assertion failed"), "{name}: {err}");
    let ode = std::fs::read_to_string(d.join("out").join("ode.m")).unwrap();
    (d, ode)
}

/// Two embeddings of `A(x[.]), A(x[.])` into the dimer `A(x[.],y[1]),
/// A(x[.],y[1])`: each unary application closes the ring (probe P143 m1:
/// the unpatched OCaml exits 2; the patched OCaml writes the same ode.m).
#[test]
fn ub143_unary_embeddings_of_one_species() {
    let model = "%agent: A(x, y)\n%init: 10 A(x[.], y[1]), A(x[.], y[1])\n\
'ring' A(x[./1]), A(x[./1]) @ 1 {2}\n";
    let (d, ode) = run("ub143-ring", model, &["--truncate", "3"]);
    let ode_part = ode.split("dydt=zeros").nth(1).unwrap().split("jacobian").next().unwrap();
    let r = "% reaction: A(x[.],y[1]).A(x[.],y[1]) -> A(x[1],y[2]).A(x[1],y[2])";
    // the unary reactions, one per embedding (as the patched OCaml KaDE)
    assert_eq!(ode_part.matches(r).count(), 4, "{ode}");
    assert_eq!(ode_part.matches("kun(1)*y(1)").count(), 8, "{ode}");
    let _ = std::fs::remove_dir_all(&d);
}

/// kafuzz KaDE round 2, case5020 (runs/9/O/round2/kfz/divergences),
/// with `--truncate 3` (at 4 the network does not finish in 120 s, with the
/// patched OCaml KaDE either; the unpatched OCaml crashed at once).
#[test]
fn ub143_kafuzz_case5020() {
    // a copy of dev/oracle/kade_models/ub143_case5020.ka (Phase 12: rust/
    // reads nothing outside it at build time); not named .ka, so that the
    // repository-wide model corpora (whose golden records are keyed on
    // their file lists) do not take it in
    let model = include_str!("data/ub143_case5020.ka.txt");
    let (d, ode) = run(
        "ub143-case5020",
        model,
        &["-syntax", "V4", "--rule-rate-convention", "Biochemist", "--no-site-across-bonds-domain", "--truncate", "3"],
    );
    assert!(ode.contains("% rule    : poly"), "{ode}");
    let _ = std::fs::remove_dir_all(&d);
}
