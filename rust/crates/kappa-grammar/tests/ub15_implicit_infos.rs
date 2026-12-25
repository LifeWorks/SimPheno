//! Regression tests of UB-15 (docs/rust-rewrite/UPSTREAM_BUGS.md):
//! `Pattern_compiler.find_implicit_infos` wrote into the port arrays of the
//! agents not yet processed, which all the branches of an earlier
//! `LNK_SOME` fork shared, so `A(x[_]), B(y[s.C])` (two contact-map
//! partners of `A.x`) stopped with "Bug: Link N is problematic!" while
//! `B(y[s.C]), A(x[_])` compiled. The OCaml side of the fix is
//! dev/oracle/known_diffs/UB-15.patch.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::loc::Loc;
use kappa_grammar::driver::Syntax;
use kappa_grammar::pipeline::{compile, Options, Stages};
use kappa_sitegraph::signature::Signatures;
use kappa_terms::contact_map::ContactMap;
use kappa_terms::lkappa::{Link as L, RuleAgent, RuleInternal, RuleMixture, Switching};
use kappa_terms::pattern_compiler as pc;
use std::collections::BTreeMap;

fn write(name: &str, src: &str) -> String {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("kappa-ub15-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let p = dir.join(name);
    std::fs::write(&p, src).unwrap();
    p.to_string_lossy().to_string()
}

fn run(src: &str) -> Stages {
    compile(&[write("t.ka", src)], &Options::new(Syntax::V4))
}

/// A.x binds C.s and D.z, B.y binds C.s, E.w binds C.s.
const BASE: &str = "%agent: A(x)\n%agent: B(y)\n%agent: C(s)\n%agent: D(z)\n%agent: E(w)\n\
'ac' A(x[.]), C(s[.]) -> A(x[1]), C(s[1]) @ 1\n\
'ad' A(x[.]), D(z[.]) -> A(x[1]), D(z[1]) @ 1\n\
'bc' B(y[.]), C(s[.]) -> B(y[1]), C(s[1]) @ 1\n\
'ec' E(w[.]), C(s[.]) -> E(w[1]), C(s[1]) @ 1\n\
%init: 100 A(), B(), C(), D(), E()\n";

fn base() -> (Signatures, ContactMap) {
    let st = run(BASE);
    let d = st.ast_compiled.unwrap_or_else(|| panic!("base model: {:?}", st.error));
    (d.agents_sig, d.contact_map)
}

fn ty(sigs: &Signatures, n: &str) -> usize {
    sigs.num_of_agent(n, &Loc::dummy()).unwrap()
}

fn agent(t: usize, l: L<usize, (usize, usize)>, s: Switching) -> RuleAgent {
    let ports = vec![((l, Loc::dummy()), s)];
    let ints = vec![RuleInternal::IAny];
    RuleAgent { ra_type: t, ra_erased: false, ra_ports: ports.clone(), ra_ints: ints.clone(), ra_syntax: Some((ports, ints)) }
}

/// Every link id of the mixture has exactly two ends.
fn links_closed(m: &RuleMixture) -> bool {
    let mut n: BTreeMap<i64, usize> = BTreeMap::new();
    for a in m {
        for ((l, _), _) in &a.ra_ports {
            if let L::LnkValue(i, _) = l {
                *n.entry(*i).or_default() += 1;
            }
        }
    }
    n.values().all(|&k| k == 2)
}

/// The mixture up to agent order and link renumbering: per agent its type
/// and, per port, the partner's type and site (or the link state).
fn canon(sigs: &Signatures, m: &RuleMixture) -> String {
    let mut ends: BTreeMap<i64, Vec<(usize, usize)>> = BTreeMap::new();
    for (j, a) in m.iter().enumerate() {
        for (k, ((l, _), _)) in a.ra_ports.iter().enumerate() {
            if let L::LnkValue(i, _) = l {
                ends.entry(*i).or_default().push((j, k));
            }
        }
    }
    let mut v: Vec<String> = m
        .iter()
        .enumerate()
        .map(|(j, a)| {
            let ports: Vec<String> = a
                .ra_ports
                .iter()
                .enumerate()
                .map(|(k, ((l, _), s))| {
                    let l = match l {
                        L::LnkValue(i, _) => {
                            match ends[i].iter().find(|e| **e != (j, k)) {
                                Some(&(oj, ok)) => format!("{}.{ok}", sigs.agent_of_num(m[oj].ra_type).unwrap()),
                                None => format!("dangling {i}"),
                            }
                        }
                        l => format!("{l:?}"),
                    };
                    format!("{l}/{s:?}")
                })
                .collect();
            format!("{}({})", sigs.agent_of_num(a.ra_type).unwrap(), ports.join(","))
        })
        .collect();
    v.sort();
    v.join(" ")
}

fn mixtures(sigs: &Signatures, cm: &ContactMap, ags: &[RuleAgent]) -> Vec<String> {
    let l = pc::find_implicit_infos(cm, ags).unwrap();
    let l = pc::add_implicit_infos(sigs, l).unwrap_or_else(|e| panic!("add_implicit_infos: {e:?}"));
    for (m, _) in &l {
        assert!(links_closed(m), "dangling link in {}", canon(sigs, m));
    }
    let mut v: Vec<String> = l.iter().map(|(m, _)| canon(sigs, m)).collect();
    v.sort();
    v
}

#[test]
fn some_then_type_gives_one_mixture_per_partner() {
    let (sigs, cm) = base();
    let (a, b, c) = (ty(&sigs, "A"), ty(&sigs, "B"), ty(&sigs, "C"));
    let ag_a = agent(a, L::LnkSome, Switching::Maintained);
    let ag_b = agent(b, L::LnkType(0, c), Switching::Freed);
    let fwd = mixtures(&sigs, &cm, &[ag_a.clone(), ag_b.clone()]);
    assert_eq!(fwd.len(), 2, "{fwd:?}");
    let rev = mixtures(&sigs, &cm, &[ag_b, ag_a]);
    assert_eq!(fwd, rev);
    assert!(fwd.iter().any(|m| m.contains("A(D.0/")) && fwd.iter().any(|m| m.contains("A(C.0/")), "{fwd:?}");
}

/// Branch 2 of the fork reused the free link id of the skipped `LNK_TYPE`
/// for a later `LNK_SOME`: every mixture must still have closed links.
#[test]
fn some_type_some_free_id_reuse() {
    let (sigs, cm) = base();
    let (a, b, c, e) = (ty(&sigs, "A"), ty(&sigs, "B"), ty(&sigs, "C"), ty(&sigs, "E"));
    let ags = [
        agent(a, L::LnkSome, Switching::Maintained),
        agent(b, L::LnkType(0, c), Switching::Freed),
        agent(e, L::LnkSome, Switching::Freed),
    ];
    let fwd = mixtures(&sigs, &cm, &ags);
    assert_eq!(fwd.len(), 2, "{fwd:?}");
    let rev = mixtures(&sigs, &cm, &[ags[2].clone(), ags[1].clone(), ags[0].clone()]);
    assert_eq!(fwd, rev);
}

fn bug_rule_count(src: &str) -> usize {
    let st = run(src);
    let m = st.model.as_ref().unwrap_or_else(|| panic!("not compiled: {:?}", st.error));
    let last = m.rules.iter().map(|r| r.syntactic_rule).max().unwrap();
    m.rules.iter().filter(|r| r.syntactic_rule == last).count()
}

#[test]
fn model_compiles_in_both_agent_orders() {
    let fwd = format!("{BASE}'bug' A(x[_]), B(y[s.C]) -> A(x[_]), B(y[.]) @ 1\n");
    let rev = format!("{BASE}'bug' B(y[s.C]), A(x[_]) -> B(y[.]), A(x[_]) @ 1\n");
    assert_eq!(bug_rule_count(&fwd), 2);
    assert_eq!(bug_rule_count(&rev), 2);
    let reuse = format!("{BASE}'bug' A(x[_]), B(y[s.C]), E(w[_]) -> A(x[_]), B(y[.]), E(w[.]) @ 1\n");
    assert_eq!(bug_rule_count(&reuse), 2);
    // an observable with the same pattern
    let obs = format!("{BASE}%obs: 'o' |A(x[_]), B(y[s.C])|\n");
    let st = run(&obs);
    assert!(st.model.is_some(), "observable: {:?}", st.error);
}
