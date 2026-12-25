//! Regression test of UB-14 (docs/rust-rewrite/UPSTREAM_BUGS.md):
//! `LKappa.rule_of_json` read the location of a unary-rate radius without
//! the file names, so the trace of any model with a rule `@ k {k_un : r}`
//! (KaSim writes the location with a file index) could not be read
//! (`Invalid_argument "index out of bounds"`): KaStor crashed at the end of
//! every such run with stories. The OCaml side of the fix is
//! dev/oracle/known_diffs/UB-14.patch.
//!
//! The fixture is the trace of the model below, written by the OCaml KaSim
//! (`KaSim -i m.ka -seed 1 -l 5 -syntax 4 -trace t.json`):
//!
//! ```text
//! %agent: A(x)
//! %init: 20 A()
//! 'b' A(x[.]), A(x[.]) -> A(x[1]), A(x[1]) @ 0.01 {1 : 3}
//! %obs: 'AA' |A(x[1]), A(x[1])|
//! %mod: [true] do $TRACK 'AA' [true];
//! ```

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_trace::read::{fold_trace_file, TraceError};

#[test]
fn radius_trace_is_readable() {
    let f = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/ub14_radius_trace.json");
    assert!(oracle_client::has_unary_radius(&std::fs::read(f).unwrap()), "the fixture has a radius rule");
    let (env, steps) =
        fold_trace_file::<usize, TraceError>(f, |_, n, _| Ok(n + 1), |_| Ok(0)).unwrap_or_else(|e| panic!("{}", e.to_ocaml()));
    assert!(steps > 0);
    let (label, _, (rule, _)) = &env.ast_rules[0];
    assert_eq!(label.as_ref().map(|l| l.0.as_str()), Some("b"));
    let (_, radius) = rule.r_un_rate.as_ref().expect("unary rate");
    let (_, loc) = radius.as_ref().expect("radius");
    assert_eq!(loc.file(), "m.ka");
    assert_eq!(env.filenames, vec!["m.ka".to_string()]);
}
