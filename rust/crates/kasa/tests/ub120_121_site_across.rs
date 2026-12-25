//! Regressions of the site-across-bonds domain fixes UB-120 (the `Any`
//! fallback listed the states of the bond site instead of the tracked site)
//! and UB-121 (rules were not woken up by the tuples of their lhs)
//! (docs/rust-rewrite/UPSTREAM_BUGS.md, group 12). With
//! `--no-views-domain` the unfixed analysis reports a reachable rule as
//! "will never be applied" on each model below (probes p120d, p120f, p121d
//! of runs/11/ub120; p121e is dead with the per-rule rhs sets alone, the
//! entry's first proposal). The OCaml side (patched KaSa) is compared by the
//! KaSa gates (kasa_reachability_oracle.sh sets 24 and 25); these tests
//! check the fixed Rust KaSa alone.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::process::Command;

/// (name, model): every rule of each model is applicable
const MODELS: &[(&str, &str)] = &[
    // UB-120, Snd side: mod_t modifies B.t; the partner A.y (3 states) fell
    // back to the 2 binding states of A.x, so (w, q3) was lost
    (
        "p120d",
        "%agent: A(x, y{u p w})\n%agent: B(z, t{q0 q1 q2 q3})\n\
         'mod_t' A(x[1]), B(z[1], t{q0}) -> A(x[1]), B(z[1], t{q3}) @ 1\n\
         'test' A(x[1], y{w}), B(z[1], t{q3}) -> A(x[1], y{w}), B(z[1], t{q2}) @ 1\n\
         %init: 10 A(x[1], y{w}), B(z[1], t{q0})\n",
    ),
    // UB-120, Fst side: mod_y modifies A.y; the partner B.t (4 states) fell
    // back to the 2 binding states of B.z, so (p, q3) was lost
    (
        "p120f",
        "%agent: A(x, y{u p})\n%agent: B(z, t{q0 q1 q2 q3})\n\
         'mod_y' A(x[1], y{u}), B(z[1]) -> A(x[1], y{p}), B(z[1]) @ 1\n\
         'test' A(x[1], y{p}), B(z[1], t{q3}) -> A(x[1], y{p}), B(z[1], t{q2}) @ 1\n\
         %init: 10 A(x[1], y{u}), B(z[1], t{q3})\n",
    ),
    // UB-121: brk (first rule) tests a tuple it breaks; nothing woke it up
    // when mod_y added (p, q0)
    (
        "p121d",
        "%agent: A(x, y{u p})\n%agent: B(z, t{q0 q1})\n\
         'brk' A(x[1], y{p}), B(z[1], t{q0}) -> A(x[.], y{p}), B(z[.], t{q0}) @ 1\n\
         'mod_y' A(x[1], y{u}), B(z[1], t{q0}) -> A(x[1], y{p}), B(z[1], t{q0}) @ 1\n\
         %init: 10 A(x[1], y{u}), B(z[1], t{q0})\n",
    ),
    // UB-121: brk after mod_y (the cumulative set covered it upstream; the
    // per-rule rhs sets alone do not)
    (
        "p121e",
        "%agent: A(x, y{u p}, w{off on})\n%agent: B(z, t{q0 q1})\n\
         'mod_y' A(x[1], y{u}, w{on}), B(z[1], t{q0}) -> A(x[1], y{p}, w{on}), B(z[1], t{q0}) @ 1\n\
         'brk' A(x[1], y{p}), B(z[1], t{q0}) -> A(x[.], y{p}), B(z[.], t{q0}) @ 1\n\
         'act' A(x[1], w{off}), B(z[1]) -> A(x[1], w{on}), B(z[1]) @ 1\n\
         %init: 10 A(x[1], y{u}, w{off}), B(z[1], t{q0})\n",
    ),
];

fn kasa(name: &str, model: &str, flags: &[&str]) -> String {
    let dir = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("ub120_121")
        .join(format!("{name}{}", flags.join("").replace(['-', ' '], "")));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("model.ka"), model).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaSa"))
        .current_dir(&dir)
        .args(["model.ka", "-syntax", "4", "--no-compute-influence-map"])
        .args(flags)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{name} {flags:?}: exit {:?}\n{stdout}", out.status);
    stdout
}

#[test]
fn no_views_domain_keeps_reachable_rules() {
    for (name, model) in MODELS {
        for flags in [&["--no-views-domain"][..], &["--no-views-domain", "--no-double-bonds-domain", "--no-counters-domain"], &[]] {
            let out = kasa(name, model, flags);
            assert!(
                out.contains("every rule may be applied") && !out.contains("will never be applied"),
                "{name} {flags:?}: a rule is reported dead\n{out}"
            );
        }
    }
}
