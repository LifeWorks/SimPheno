//! Regressions of the KaSa fixes of batch b4 (docs/rust-rewrite/
//! UPSTREAM_BUGS.md: UB-83, UB-100, UB-102, UB-105, UB-107, UB-118,
//! UB-125, UB-127, UB-149). Each model is one of the probes of
//! runs/11/b4/probes; the outputs of KaSa built with the registry patches
//! (dev/oracle/known_diffs/UB-n.patch) are identical. The assertions are
//! the visible part of each fix and fail on the sources before it.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use std::path::PathBuf;
use std::process::Command;

struct Run {
    stdout: String,
    stderr: String,
    ok: bool,
    dir: PathBuf,
}

impl Run {
    fn file(&self, name: &str) -> String {
        std::fs::read_to_string(self.dir.join(name)).unwrap_or_default()
    }
}

/// KaSa on `model` (written to `<tmp>/<name>/model.ka`) with `flags`
fn kasa(name: &str, model: &str, flags: &[&str]) -> Run {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ub_b4_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("model.ka"), model).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaSa")).current_dir(&dir).arg("model.ka").args(flags).output().unwrap();
    Run {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        ok: out.status.success(),
        dir,
    }
}

const UB83: &str = "%agent: A(x{u p})
%agent: B(y{u p})
'r1' A(x{u/p}), B(y{#/p}) @ 1
'r2' B(y{p/u}) @ 1
%init: 10 A(x{u}), B(y{u})
";

#[test]
fn ub83_edit_rule_tests_and_modifies_the_same_sites_as_its_arrow_form() {
    // `B(y{#/p})` only sets y: r1 cannot inhibit r2 (upstream: the edit
    // notation got the lhs prefix of the arrow form wrong and drew the arc)
    for flags in [&[][..], &["--influence-map-accuracy-level", "Low"][..]] {
        let r = kasa("ub83", UB83, flags);
        assert!(r.ok, "{}", r.stderr);
        let dot = r.file("output/influence.dot");
        assert!(dot.contains("\"r1\" -> \"r2\" [label=\"[1->0]\" color=\"green\"]"), "{dot}");
        assert!(!dot.contains("\"r1\" -> \"r2\" [label=\"[1->0]\" color=\"red\""), "{dot}");
    }
}

#[test]
fn ub100_a_rule_with_an_undeclared_state_is_dead() {
    let m = "'r1' A(x{u}) -> A(x{p}) @ 1
'r2' A(x{q}) -> A(x{u}) @ 1
%init: 10 A(x{u})
";
    let r = kasa("ub100", m, &["--no-compute-influence-map", "--contact-map-accuracy-level", "High"]);
    assert!(r.ok, "{}", r.stderr);
    assert!(r.stdout.contains("will never be applied."), "{}", r.stdout);
    assert!(r.stdout.contains("execution finished without any exception"), "{}", r.stdout);
}

#[test]
fn ub102_removed_counters_print_plus_infinity() {
    let m = "%agent: A(c{=0 / += 5})
'tick' . -> A(c{=0}) @ 1
'inc' A(c{<=4}) -> A(c{+=1}) @ 1
'r' A(c{>=2}) -> . @ 1
%init: 1 A(c{=0})
";
    let r = kasa("ub102", m, &["--debugging-mode"]);
    assert!(r.ok, "{}", r.stderr);
    assert!(r.stdout.contains("([2 .. +oo[)"), "{}", r.stdout);
    assert!(!r.stdout.contains("-oo[)"), "{}", r.stdout);
}

#[test]
fn ub105_composite_variables_get_influences() {
    let m = "%agent: A(x{u p})
%agent: B(y{u p})
%var: 'sum' |A(x{p})| + |B(y{u})|
%var: 'neg' - |A(x{u})|
'phos' A(x{u}) -> A(x{p}) @ 1
'dephos' A(x{p}) -> A(x{u}) @ 1
'mb' B(y{u}) -> B(y{p}) @ 1
%init: 10 A(x{u}), B(y{u})
";
    let r = kasa("ub105", m, &["--influence-map-accuracy-level", "Low"]);
    assert!(r.ok, "{}", r.stderr);
    let dot = r.file("output/influence.dot");
    for arc in [
        "\"phos\" -> \"sum\" [label=\"[0->0]\" color=\"green\"]",
        "\"mb\" -> \"sum\" [label=\"[0->0]\" color=\"red\" arrowhead=\"tee\"]",
        // a negative instance: removing an A(x{u}) increases 'neg'
        "\"phos\" -> \"neg\" [label=\"[0->0]\" color=\"green\"]",
        "\"dephos\" -> \"neg\" [label=\"[0->0]\" color=\"red\" arrowhead=\"tee\"]",
    ] {
        assert!(dot.contains(arc), "{arc}\n{dot}");
    }
}

#[test]
fn ub107_unknown_agent_in_a_variable_does_not_abort() {
    let m = "'r' B(y[.]), A(z[.], x[.]), D(w[.]) -> B(y[1]), A(z[1], x[2]), D(w[2]) @ 1
%init: 1 B(), A(), D()
%obs: 'o' |B(y[1]), A(z[1], x[2]), C(w[2])|
";
    let r = kasa("ub107", m, &[]);
    assert!(r.ok, "{}", r.stderr);
    assert!(!r.stderr.contains("False"), "{}", r.stderr);
    assert!(r.file("output/influence.dot").contains("digraph G{"));
}

#[test]
fn ub118_octagon_matrices_are_printed_on_the_log() {
    let m = "%agent: A(c{=0 / += 10}, d{=0 / += 10})
%agent: B()
'tick' . -> A(c{=0}, d{=0}) @ 1
'inc' A(c{<=9}) -> A(c{+=1}) @ 1
'incd' A(d{<=9}, c{>=1}) -> A(d{+=1}, c{-=1}) @ 1
%init: 1 A(c{=0}, d{=0})
";
    let r = kasa("ub118", m, &["--counters-accuracy", "octo", "--verbosity-level-for-reachability-analysis", "High"]);
    assert!(r.ok, "{}", r.stderr);
    assert!(!r.stdout.contains("<HR>") && !r.stdout.contains("<BR>"), "{}", r.stdout);
    assert!(r.stdout.contains("Counter_0: [|0;1|]"), "{}", r.stdout);
}

const UB149: &str = "%obs: 'o0' |D(s1[.], l[.])|
%mod: [true] do ($DIN \"out_1.dot\" \"probability\" [true]) repeat [true]
'r6' D(a[.], s1[.], l[.], r[.])+ @ 0.0067921
%agent: D(a, s1, l, r)
%mod: |D(a[.], l[1], r[.]), D(s1[.], r[1])| = 0 do $PRINTF [T]; repeat [false]
'r3' . -> D(a[.], s1[.], l[.], r[.]) @ 0.0439054
'r5' D(a[.], s1[.]), D(a[.], l[1], r[.]), D(s1[#], r[1]) @ (0.195 * 0.0174397)
'r7' D(a[.], s1[_], l[1], r[.]), D(a[.], s1[2], l[2], r[1]) -> D(a[.], s1[_], l[1], r[.]), D(a[.], s1[2], l[2], r[1]) @ 0.107
D(a[.], s1[s1.D], l[.]) -> D(a[.], s1[s1.D], l[.]) @ ([T] / [min] (|D(a[.])|) (0.268))
'r1' D(a[.], s1[.], r[.]), D(a[.], s1[.]) -> D(a[.], s1[101], r[.]), D(a[.], s1[101]) @ 12.7
'r0' D(a[.], s1[.], l[.], r[_]), D(s1[1], l[1]) -> D(a[.], s1[.], l[.], r[.]), D(s1[.], l[.]) @ 0
'r4' D(a[.], s1[.], l[.], r[1]), D(s1[.], r[.]), D(a[#], s1[.], l[_], r[1]) -> D(a[.], s1[.], l[.], r[1]), D(s1[102], r[.]), D(a[#], s1[102], l[.], r[1]) @ 2.5e8
%mod: alarm 7 [E] > 10 do $PRINT [E] > \"f_\".[E].\".txt\";
'poly' D(r[./1]), D(l[./1]) @ 2.5e8 {0.292}
'depoly' D(r[1/.]), D(l[1/.]) @ 10.4
%mod: [E] = 100 do $ADD 11 D(a[.], s1[101], r[102]), D(s1[101], l[102], r[.]);
%mod: [E-] > 2000 do $STOP;
%mod: [E] > 20000 do $STOP;
%mod: alarm 150 do $STOP;
";

#[test]
fn ub149_parallel_bonds_of_a_site_with_itself_are_not_added_twice() {
    let r = kasa("ub149", UB149, &["--no-views-domain"]);
    assert!(r.ok, "{}", r.stderr);
    assert!(!r.stdout.contains("Attempt to add an association"), "{}", r.stdout);
    assert!(r.stdout.contains("execution finished without any exception"), "{}", r.stdout);
}

const UB125: &str = "%agent: A(a{on}, r{on off ph}, c{off u}, y, s1{=0 / +=2})
%token: T_x
%token: t1
%token: t2
%var: 'v0' |A(a{on}[.], r{ph}[2], c{off}[2], y[1]), A(r{off}[.], c[1], s1{>=1})|
'r0' A(a{on}, r[.], c[.], s1{=1}) @ 0.0291074
A(a{on/on}[.], r{ph}[.], y[.], s1{+=1}) | 0.00205673 T_x, -(20) t1 @ 0.00301134
'r2' A(a[_], r[2], c{off}[1], y[1]), A(y[.], s1{=2}), A(c{#}[2]), . -> A(a[_], r[2], c{off}[1], y[1]), A(y[.], s1{+=0}), A(c{off}[2]), A(a{on}[.], y[.], s1{=0}) @ 0.0502456
'r3' A(a{on}[.], y[1], s1{=cv}), A(a{on}[#], r{off}[.], c{#}[1], y[_]) -> A(a{on}[.], y[.], s1{-=1}), A(a{on}[#], r{off}[.], c{#}[.], y[_]) @ 0.00302917
A(r[.]), A(r{#}[.], c, y[#]) -> A(r[101], s1{+=1}), A(r{#}[101], c, y[#]) @ 1.1 {0.0:3}
%obs: 'o0' ([E] > 50 [?] [sqrt] (13) [:] (18.8))
%obs: 'o1' |A(c[.]), A(y[.], s1{=2})|
%init: 10 A(a{on}[.], c{u}[102], y[101], s1{=0}), A(a{on}[.], r{ph}[102], c{u}[.], y[.], s1{=0}), A(r{on}[.], c{u}[101], y[.], s1{=0})
%init: 0.214 T_x
%init: 15 t1
%init: 0.0 t2
%mod: |t2| < 10 do ($SNAPSHOT \"f\") repeat [false]
%mod: [true] do $APPLY 18 . -> A(a{on}[.], r{ph}[.], c{u}[.], y[.]);
%mod: alarm 1 ([E] = 50 || |T_x| = 10) do (t1 <- (5 ^ 0.0))
%mod: alarm 1 do $ADD (1.04 - 4.36) A(r{ph}[102], c{off}[103]), A(r{on}[.], c{u}[101], y[103], s1{=2}), A(a{on}[.], r{ph}[101], c{off}[102], s1{=0});
%mod: [E-] > 2000 do $STOP;
%mod: [E] > 20000 do $STOP;
%mod: alarm 150 do $STOP;
";

#[test]
fn ub125_high_influence_map_keeps_the_reachability_error_log() {
    // the error log of the reachability analysis run for the High
    // influence map was dropped (upstream read `error` before computing
    // it); on this model the analysis logs errors (as with the Low map)
    let low = kasa("ub125_low", UB125, &[]);
    let high = kasa("ub125", UB125, &["--influence-map-accuracy-level", "High"]);
    assert!(low.ok && high.ok, "{}{}", low.stderr, high.stderr);
    let msg = "common_static.ml; message: line 563; exception:Exit";
    assert!(low.stdout.contains(msg), "{}", low.stdout);
    assert!(high.stdout.contains(msg), "{}", high.stdout);
}

#[test]
fn ub127_scc_decomposition_has_no_extra_empty_component() {
    use kappa_kasa::public_data::AccuracyLevel;
    use kasa::export_api::get_scc_decomposition;
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub_b4_ub127");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let model = dir.join("model.ka");
    std::fs::write(&model, "'b' A(x[.]), A(y[.]) -> A(x[1]), A(y[1]) @ 1\n%init: 10 A()\n").unwrap();
    let args = vec![
        model.to_string_lossy().into_owned(),
        "--output-directory".to_string(),
        dir.join("o").to_string_lossy().into_owned(),
    ];
    let state = kasa::export::init(&args, &mut Vec::new()).unwrap_or_else(|_| panic!("init"));
    let (_state, scc) = get_scc_decomposition(AccuracyLevel::Low, AccuracyLevel::Low, state).unwrap_or_else(|_| panic!("scc"));
    assert!(!scc.is_empty(), "{scc:?}");
    assert!(scc.iter().all(|c| !c.is_empty()), "{scc:?}");
}
