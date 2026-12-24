//! Regression tests of the counters fix UB-11 with UB-12
//! (docs/rust-rewrite/UPSTREAM_BUGS.md): a counter value, test or maximum
//! below the counter minimum made a chain of `__counter_agent`s of negative
//! length (OCaml: `Stack overflow`) or of length 0 (a dangling link,
//! `Internal Error ... Link N is problematic`). In models without `%agent`
//! lines (e.g. KaSim's own snapshots of counter models) the inferred
//! minimum was the first `=` value seen; it is now the smallest. Elsewhere
//! the values below the minimum are located errors. The OCaml side of the
//! fix is dev/oracle/known_diffs/UB-11.patch.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::error::KappaError;
use kappa_grammar::ast::InitT;
use kappa_grammar::driver::Syntax;
use kappa_grammar::pipeline::{compile, Options, Stages};

fn write(name: &str, src: &str) -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("kappa-ub11-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, src).unwrap();
    p.to_string_lossy().to_string()
}

fn run(src: &str) -> Stages {
    compile(&[write("t.ka", src)], &Options::new(Syntax::V4))
}

/// The number of agents of each `%init` mixture (the counter agents
/// included).
fn init_sizes(st: &Stages) -> Vec<usize> {
    let d = st
        .ast_compiled
        .as_ref()
        .unwrap_or_else(|| panic!("not compiled: {:?}", st.error));
    d.result
        .init
        .iter()
        .map(|(_, _, i)| match i {
            InitT::InitMix(m) => m.0.len(),
            InitT::InitTok(_) => 0,
        })
        .collect()
}

/// `(message, (line, chr) from, (line, chr) to)` of a Malformed_Decl.
fn malformed(st: &Stages) -> (String, (i64, i64), (i64, i64)) {
    match &st.error {
        Some(KappaError::MalformedDecl(m, l)) => (
            String::from_utf8_lossy(m).to_string(),
            (l.from().line, l.from().chr),
            (l.to().line, l.to().chr),
        ),
        e => panic!("expected a Malformed_Decl, got {e:?}"),
    }
}

#[test]
fn ub11_implicit_snapshot_order_compiles() {
    // was Stack overflow: inferred minimum 4, chain length 0 - 4 + 1
    let st = run("%init: 1 A(c{=4})\n%init: 1 A(c{=0})\n");
    assert!(st.error.is_none(), "{:?}", st.error);
    // A + (value - min + 1) counter agents
    assert_eq!(init_sizes(&st), vec![6, 2]);
    assert!(st.model_batch.is_some());
}

#[test]
fn ub12_implicit_adjacent_values_compile() {
    // was Internal Error "Link 2 is problematic": chain length 0
    let st = run("%init: 1 A(c{=1})\n%init: 1 A(c{=0})\n");
    assert!(st.error.is_none(), "{:?}", st.error);
    assert_eq!(init_sizes(&st), vec![3, 2]);
}

#[test]
fn ub11_implicit_ascending_unchanged() {
    // the first value is the smallest: as before the fix
    let st = run("%init: 1 A(c{=0})\n%init: 1 A(c{=4})\n");
    assert!(st.error.is_none(), "{:?}", st.error);
    assert_eq!(init_sizes(&st), vec![2, 6]);
}

#[test]
fn ub11_corpus_snapshots_compile() {
    // KaSim's own max-reached snapshots of counter models
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for d in [
        "counters_everywhere",
        "counters_perturbation",
        "counters_signature_with_contact_map",
    ] {
        let f = root.join(format!(
            "tests/integration/compiler/{d}/output/counter_perturbation.ka"
        ));
        let st = compile(
            &[f.to_string_lossy().to_string()],
            &Options::new(Syntax::V4),
        );
        assert!(st.error.is_none(), "{d}: {:?}", st.error);
        assert!(st.model_batch.is_some(), "{d}");
    }
}

#[test]
fn ub11_explicit_init_below_min_is_located() {
    for v in ["-2", "-1"] {
        let st = run(&format!("%agent: A(c{{=0/+=5}})\n%init: 1 A(c{{={v}}})\n"));
        let (m, from, to) = malformed(&st);
        assert_eq!(
            m, "Counter c of agent A is less than its minimal value 0",
            "{v}"
        );
        // the value of the `=v` test
        assert_eq!((from, to), ((2, 14), (2, 14 + v.len() as i64)), "{v}");
    }
}

#[test]
fn ub11_rule_test_below_min_is_located() {
    // CEQ test below the minimum (was Stack overflow)
    let st = run("%agent: A(c{=0/+=5})\n%init: 1 A(c{=1})\nA(c{=-3/+=5}) @ 1\n");
    assert_eq!(
        malformed(&st).0,
        "Counter c is tested below its minimal value 0"
    );
    // CGTE test below the minimum (was Stack overflow)
    let st = run("%agent: A(c{=0/+=5})\n%init: 1 A(c{=1})\nA(c{>=-3/+=5}) @ 1\n");
    assert_eq!(
        malformed(&st).0,
        "Counter c is tested below its minimal value 0"
    );
    // CGTE test at minimum - 1 (was Internal Error, dangling link)
    let st = run("%agent: A(c{=0/+=5})\n%init: 1 A(c{=1})\nA(c{>=-1/+=1}) @ 1\n");
    let (m, from, to) = malformed(&st);
    assert_eq!(m, "Counter c is tested below its minimal value 0");
    assert_eq!((from, to), ((3, 6), (3, 8)));
    // implicit signature: the inferred minimum is 2 (was Stack overflow)
    let st = run("%init: 1 A(c{=2})\nA(c{>=0}) -> A(c{+=1}) @ 1\n");
    assert_eq!(
        malformed(&st).0,
        "Counter c is tested below its minimal value 2"
    );
}

#[test]
fn ub11_explicit_max_below_min_is_located() {
    // max < min - 2: was Stack overflow; max = min - 2: dangling link;
    // max = min - 1: ran and stopped at once ("reached maximum")
    for max in [2, 3, 4] {
        let st = run(&format!(
            "%agent: A(c{{=5/+={max}}})\n%init: 1 A(c{{=5}})\n"
        ));
        let (m, from, to) = malformed(&st);
        assert_eq!(
            m,
            format!("Counter c of agent A has a maximal value {max} less than its minimal value 5")
        );
        // the `max` of the signature's `+=max`
        assert_eq!((from, to), ((1, 17), (1, 18)), "{max}");
    }
    // max = min: a valid counter
    let st = run("%agent: A(c{=5/+=5})\n%init: 1 A(c{=5})\n");
    assert!(st.error.is_none(), "{:?}", st.error);
}
