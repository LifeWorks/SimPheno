//! Regressions of the stale mvbdu handler group (docs/rust-rewrite/
//! UPSTREAM_BUGS.md, group 13: UB-128, UB-126, UB-131, the
//! `Agents_domain.add_event_list` caller, UB-116). A computation that
//! resumes from an older copy of the mvbdu handler after another copy
//! allocated is detected by the memo tables' high-water mark and counted;
//! `KAPPA_MVBDU_STALE_TRACE=FILE` lists each detection (probe P13a). With
//! the callers fixed, no KaSa run below resumes a handler. The OCaml side
//! (patched KaSa) is compared by the KaSa gates; these tests check the
//! Rust KaSa alone.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::process::Command;

/// the kafuzz 9401291 model (syntax 3; tests/data/ub128.ka.txt is a copy of
/// dev/oracle/kasa_cli_models/ub128.ka, not named .ka so that the
/// repository-wide model corpora do not take it in)
const UB128: &str = include_str!("data/ub128.ka.txt");

/// (name, syntax, model): models whose analysis resumed a stale handler
/// before the fixes
const MODELS: &[(&str, &str, &str)] = &[
    ("ub128", "3", UB128),
    // UB-131: the rules create bonds of a potential double binding
    // (apply_gen allocates, then apply_rule wrote the older handler back)
    (
        "parallel",
        "4",
        "%agent: A(x, y)\n%agent: B(x, y)\n\
         'b1' A(x[.]), B(x[.]) -> A(x[1]), B(x[1]) @ 1\n\
         'b2' A(x[1], y[.]), B(x[1], y[.]) -> A(x[1], y[2]), B(x[1], y[2]) @ 1\n\
         'b3' A(x[.], y[.]), B(x[.], y[.]) -> A(x[1], y[2]), B(x[1], y[2]) @ 1\n\
         'u2' A(y[1]), B(y[1]) -> A(y[.]), B(y[.]) @ 1\n\
         %init: 10 A(), B()\n",
    ),
];

/// the option sets: default, debugging mode (traces), the backdoors that
/// call the reachability state (UB-128) with polymer detection High
const FLAGS: &[&[&str]] = &[
    &[],
    &["--debugging-mode"],
    &[
        "--contact-map-accuracy-level",
        "High",
        "--polymer-detection-accuracy-level",
        "High",
        "--backdoor-dump-nbr-constraints",
        "--backdoor-dump-nbr-nr-constraints",
        "--backdoor-dump-nbr-influences",
        "--backdoor-dump-nbr-scc",
        "--backdoor-dump-average-scc",
    ],
];

/// KaSa on `model` in a fresh directory: (stdout, the stale-resume trace
/// lines, the directory)
fn kasa(name: &str, syntax: &str, model: &str, flags: &[&str]) -> (String, Vec<String>, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join("ub116")
        .join(format!("{name}{}", flags.join("").replace(['-', ' '], "")));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("model.ka"), model).unwrap();
    let trace = dir.join("stale.trace");
    let out = Command::new(env!("CARGO_BIN_EXE_KaSa"))
        .current_dir(&dir)
        .args(["model.ka", "-syntax", syntax])
        .args(flags)
        .env("KAPPA_MVBDU_STALE_TRACE", &trace)
        .output()
        .unwrap();
    let stdout = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(out.status.success(), "{name} {flags:?}: exit {:?}\n{stdout}", out.status);
    let lines = std::fs::read_to_string(&trace).unwrap_or_default().lines().map(str::to_owned).collect();
    (stdout, lines, dir)
}

/// UB-116 callers (UB-128, UB-126, UB-131, add_event_list): no handler is
/// resumed after another copy allocated
#[test]
fn ub116_no_stale_resume() {
    for (name, syntax, model) in MODELS {
        for flags in FLAGS {
            let (_, trace, _) = kasa(name, syntax, model, flags);
            assert!(trace.is_empty(), "{name} {flags:?}: stale handler resumed\n{}", trace.join("\n"));
        }
    }
}

/// UB-128: the second SCC dump reuses the decomposition of the first, so
/// the average is a number whenever the count is positive (kafuzz 9401291
/// printed 2, then N/A). The backdoor values are printed without
/// separators: the count alone first, then the count and the average.
#[test]
fn ub128_backdoor_scc_consistent() {
    let bd = |name: &str, dumps: &[&str]| {
        let mut flags = vec!["--contact-map-accuracy-level", "High", "--polymer-detection-accuracy-level", "High"];
        flags.extend_from_slice(dumps);
        flags.extend_from_slice(&["--backdoor-directory", ".", "--backdoor-file", "bd"]);
        let (_, _, dir) = kasa(name, "3", UB128, &flags);
        std::fs::read_to_string(dir.join("bd.tex")).unwrap()
    };
    let n = bd("ub128nbr", &["--backdoor-dump-nbr-scc"]);
    let both = bd("ub128avg", &["--backdoor-dump-nbr-scc", "--backdoor-dump-average-scc"]);
    assert!(!n.is_empty() && n.chars().all(|c| c.is_ascii_digit()), "SCC count {n:?}");
    let avg = both.strip_prefix(n.as_str()).unwrap_or_else(|| panic!("count {n:?}, then {both:?}"));
    assert!(n == "0" || avg.parse::<i64>().is_ok(), "SCC count {n} but average {avg:?}");
}
