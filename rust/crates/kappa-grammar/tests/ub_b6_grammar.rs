//! Regression tests of batch b6 in kappa-grammar
//! (docs/rust-rewrite/UPSTREAM_BUGS.md):
//! * UB-10: an `Absent` agent (`.`) keeps its location in the AST JSON
//!   (`{"absent": LOC}`; upstream wrote `null` and read it back as
//!   `Absent Loc.dummy`). OCaml side: dev/oracle/known_diffs/UB-10.patch.
//! * UB-11, long counter chains: the port used to report `Stack overflow`
//!   past 100 000 chain elements (`MAX_CHAIN`, an emulation of OCaml's
//!   native stack limit); it now builds chains of any length, as the
//!   patched OCaml (UB-11.patch: the chain builders made tail recursive).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::json_read::parse;
use kappa_grammar::ast::{compil_of_json, compil_to_json, InitT, ParametricAgent, RuleContent};
use kappa_grammar::driver::{parse_sources_compil, Syntax};
use kappa_grammar::pipeline::{compile, Options, Stages};

fn write(name: &str, src: &str) -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("kappa-ub-b6-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, src).unwrap();
    p.to_string_lossy().to_string()
}

fn run(src: &str) -> Stages {
    compile(&[write("t.ka", src)], &Options::new(Syntax::V4))
}

/// The locations of the absent agents of every rule of `c`.
fn absent_locs(c: &kappa_grammar::ast::ParsingCompil) -> Vec<String> {
    let mut out = Vec::new();
    for (_, _, r) in &c.rules {
        let mix = match &r.0.rewrite {
            RuleContent::Arrow(a) => vec![&a.lhs, &a.rhs],
            RuleContent::Edit(e) => vec![&e.mix],
        };
        for m in mix {
            for ags in m {
                for a in ags {
                    if let ParametricAgent::Absent(l) = a {
                        out.push(l.to_ocaml_string());
                    }
                }
            }
        }
    }
    out
}

#[test]
fn ub10_absent_agent_location_survives_the_json_round_trip() {
    let src = "%agent: A(x)\n%agent: B()\n'r' A(x[.]), . -> A(x[.]), B() @ 1\n";
    let c = parse_sources_compil(Syntax::V4, &[("m.ka".to_string(), src.as_bytes().to_vec())]).unwrap();
    let before = absent_locs(&c);
    assert_eq!(before.len(), 1, "{before:?}");
    assert_ne!(before[0], kappa_ds::loc::Loc::dummy().to_ocaml_string(), "parsed absent agent without location");
    let text = compil_to_json(&c).to_compact_string();
    assert!(text.contains("{\"absent\":{"), "{text}");
    let back = compil_of_json(&parse(&text).unwrap()).unwrap();
    assert_eq!(absent_locs(&back), before);
    // and the second round trip writes the same text
    assert_eq!(compil_to_json(&back).to_compact_string(), text);
    // the upstream form (null) still reads, as a dummy location
    let old = common::ub10_absent_as_null(&text);
    assert!(!old.contains("absent"), "{old}");
    let back = compil_of_json(&parse(&old).unwrap()).unwrap();
    assert_eq!(absent_locs(&back).len(), 1);
    assert_ne!(absent_locs(&back), before);
}

/// The number of agents of each `%init` mixture (counter agents included),
/// sorted.
fn init_sizes(st: &Stages) -> Vec<usize> {
    let d = st.ast_compiled.as_ref().unwrap_or_else(|| panic!("not compiled: {:?}", st.error));
    let mut v: Vec<usize> = d
        .result
        .init
        .iter()
        .map(|(_, _, i)| match i {
            InitT::InitMix(m) => m.0.len(),
            InitT::InitTok(_) => 0,
        })
        .collect();
    v.sort_unstable();
    v
}

/// `compil_of_ast` of `src` (syntax 4): the counter chains are built
/// there. (The rest of the compile path, `Eval.compile`, takes time
/// quadratic in the size of a connected component, in OCaml as in Rust:
/// the patched OCaml KaSim does not finish an explicit-signature chain of
/// 10^5 agents in 150 s either; runs/11/b6/chain.)
fn compil(src: &str) -> kappa_ds::error::KResult<kappa_grammar::compiled::AstCompiledData> {
    use kappa_grammar::ast::SyntaxVersion;
    let c = parse_sources_compil(Syntax::V4, &[("m.ka".to_string(), src.as_bytes().to_vec())]).unwrap();
    let mut warning = |_: &kappa_ds::loc::Loc, _: &mut dyn FnMut(&mut ocaml_compat::format::Formatter)| {};
    kappa_grammar::lkappa_compiler::compil_of_ast(&mut warning, false, SyntaxVersion::V4, &[], c)
}

fn mixture_sizes(d: &kappa_grammar::compiled::AstCompiledData) -> Vec<usize> {
    let mut v: Vec<usize> = d
        .result
        .init
        .iter()
        .map(|(_, _, i)| match i {
            InitT::InitMix(m) => m.0.len(),
            InitT::InitTok(_) => 0,
        })
        .collect();
    v.sort_unstable();
    v
}

/// The max-reached perturbation's mixture (one perturbation).
fn max_reached(d: &kappa_grammar::compiled::AstCompiledData) -> &kappa_terms::lkappa::RuleMixture {
    use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
    assert_eq!(d.result.perturbations.len(), 1);
    match &d.result.perturbations[0].0 .1 {
        Some((BoolExpr::CompareOp(_, l, _), _)) => match &l.0 {
            AlgExpr::KappaInstance(m) => m,
            e => panic!("{e:?}"),
        },
        e => panic!("{e:?}"),
    }
}

#[test]
fn ub11_long_counter_chains_compile() {
    const N: i64 = 150_000; // above the old MAX_CHAIN (100 000)
    // explicit signature, an %init value N above the minimum: a chain of
    // N + 1 counter agents (add_incr), and the max-reached perturbation
    // tests a chain of N + 2 (link_incr: `max_value + 1 - min_value` links)
    let d = compil(&format!("%agent: A(c{{=0/+={N}}})\n%init: 1 A(c{{={N}}})\n")).unwrap();
    assert_eq!(mixture_sizes(&d), [1 + N as usize + 1]);
    let m = max_reached(&d);
    assert_eq!(m.len(), 1 + N as usize + 2);
    // `Eval.compile` takes this mixture through `find_implicit_infos`, which
    // recursed once per agent (2 MB test-thread stack: overflow); now a loop
    let r = kappa_terms::pattern_compiler::find_implicit_infos(&d.contact_map, m).unwrap();
    assert_eq!(r.len(), 1);
    assert_eq!(r[0].0.len(), m.len());
    // (not tested: a counter variable over more than 10^5 values; it is
    // split into one rule per value k, each testing a chain of k agents,
    // N^2/2 agents in all, in OCaml as in Rust)
    // implicit signature (inferred minimum 0; no perturbation): the whole
    // compile path, as KaSim (the patched OCaml KaSim runs it, 2 s)
    let st = run(&format!("%init: 1 A(c{{={N}}})\n%init: 1 A(c{{=0}})\n"));
    assert!(st.error.is_none(), "{:?}", st.error);
    assert_eq!(init_sizes(&st), [2, 1 + N as usize + 1]);
}

/// UB-17: the models whose environment has a CC whose per-type node lists
/// are not all in decreasing order (found by `UB17_SCAN=1`, which scans
/// the whole corpus and prints them).
const UB17_MODELS: &[&str] =
    &["man/kappa/occ.ka", "tests/integration/kade/polymers/polymers.ka", "tests/integration/scc/scc4/scc4.ka"];

/// `(CCs, CCs written with "nodes_by_type")` of the model `path`; panics
/// if a read-back CC differs from the CC written.
fn ub17_check(path: &str) -> Option<(usize, usize)> {
    use kappa_sitegraph::navigation;
    use kappa_terms::pattern::{cc_of_yojson, cc_to_yojson, Env};
    let st = compile(&[path.to_string()], &Options::new(Syntax::V4));
    let env = &st.model.as_ref()?.domain;
    let (mut n, mut with_field) = (0, 0);
    for p in &env.domain {
        let j = cc_to_yojson(&p.content).unwrap();
        if j.to_compact_string().contains("\"nodes_by_type\":") {
            with_field += 1;
        }
        let back = cc_of_yojson(&env.sig_decl, &j).unwrap();
        assert_eq!(back.nodes_by_type, p.content.nodes_by_type, "{path}");
        assert_eq!(navigation::to_yojson(&back.recogn_nav), navigation::to_yojson(&p.content.recogn_nav), "{path}");
        n += 1;
    }
    // the whole environment
    let e2 = Env::of_yojson(&env.to_yojson().unwrap()).unwrap();
    for (a, b) in env.domain.iter().zip(&e2.domain) {
        assert_eq!(navigation::to_yojson(&a.content.recogn_nav), navigation::to_yojson(&b.content.recogn_nav), "{path}");
    }
    Some((n, with_field))
}

#[test]
fn ub17_read_back_ccs_keep_their_node_order() {
    let root = common::repo_root();
    if std::env::var_os("UB17_SCAN").is_some() {
        for rel in common::corpus() {
            let p = root.join(&rel).to_string_lossy().to_string();
            if let Ok(Some((n, w))) = std::panic::catch_unwind(|| ub17_check(&p)) {
                if w > 0 {
                    eprintln!("UB17 {rel} {n} {w} {}", std::fs::metadata(&p).map(|m| m.len()).unwrap_or(0));
                }
            }
        }
        return;
    }
    let mut total = 0;
    for rel in UB17_MODELS {
        let (n, w) = ub17_check(&root.join(rel).to_string_lossy()).unwrap_or_else(|| panic!("{rel} did not compile"));
        assert!(w > 0, "{rel}: no CC needs the nodes_by_type field ({n} CCs)");
        total += w;
    }
    assert!(total > 0);
}
