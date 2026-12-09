//! `Signature` / `NamedDecls` lookups and their exceptions vs OCaml: the
//! oracle's `signature` command runs each lookup on `Signature.of_json` of
//! a Rust-built signature and returns the result or the exception.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::named_decls::NamedDecls;
use kappa_sitegraph::signature::{
    internal_state_of_site_id, num_of_internal_state, num_of_site, site_of_num, CounterInfo, Links, SiteSig,
    Signatures,
};
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};

fn site(states: &[&str], links: Option<Links>, ci: Option<CounterInfo>) -> SiteSig<Links> {
    SiteSig {
        internal_state: NamedDecls::create_no_loc(None, states.iter().map(|s| (s.to_string(), ())).collect()).unwrap(),
        links,
        counter_info: ci,
    }
}

fn sigs() -> Signatures {
    let ag = |l: Vec<(&str, SiteSig<Links>)>| {
        NamedDecls::create_no_loc(None, l.into_iter().map(|(n, s)| (n.to_string(), s)).collect()).unwrap()
    };
    let ci = Some(CounterInfo { counter_info_min: Some(0), counter_info_max: Some(4), counter_default_value: 0 });
    let counter = ag(vec![("a", site(&[], None, None)), ("b", site(&[], None, None))]);
    let a = ag(vec![
        ("x", site(&["u", "p"], Some(vec![vec![], vec![true, false], vec![false, true, true]]), None)),
        ("y", site(&[], Some(vec![vec![], vec![true]]), None)),
    ]);
    let b = ag(vec![("x", site(&["q"], Some(vec![vec![false, true], vec![true]]), None)), ("c", site(&[], None, ci))]);
    let c = ag(vec![("z", site(&[], Some(vec![vec![true]]), None))]);
    let agents = vec![("__counter_agent", counter), ("A", a), ("B", b), ("C", c)];
    Signatures::create(
        true,
        NamedDecls::create_no_loc(None, agents.into_iter().map(|(n, s)| (n.to_string(), s)).collect()).unwrap(),
    )
}

fn res<T>(r: KResult<T>, f: impl FnOnce(T) -> Value) -> Value {
    match r {
        Ok(x) => f(x),
        Err(KappaError::MalformedDecl(m, _)) => json!(["Malformed_Decl", String::from_utf8(m).unwrap()]),
        Err(e) => json!(["exn", e.to_string()]),
    }
}

#[test]
fn signature_lookups_match_ocaml() {
    let mut oracle = match Oracle::spawn() {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let s = sigs();
    let d = Loc::dummy();
    let agents = ["A", "B", "C", "__counter_agent", "D"];
    let sites = ["x", "y", "c", "a", "z", "w"];
    let states = ["u", "p", "q", "r"];
    let (mut ops, mut expect): (Vec<Value>, Vec<Value>) = (Vec::new(), Vec::new());
    let mut op = |o: Value, e: Value| {
        ops.push(o);
        expect.push(e);
    };
    for a in agents {
        op(json!(["num_of_agent", a]), res(s.num_of_agent(a, &d), |x| json!(x)));
        for st in sites {
            op(json!(["id_of_site", a, st]), res(s.id_of_site((a, &d), (st, &d)), |x| json!(x)));
            for v in states {
                op(
                    json!(["id_of_internal_state", a, st, v]),
                    res(s.id_of_internal_state((a, &d), (st, &d), (v, &d)), |x| json!(x)),
                );
            }
        }
    }
    for a in 0..6usize {
        op(json!(["agent_of_num", a]), res(s.agent_of_num(a), |x| json!(x)));
        op(json!(["arity", a]), res(s.arity(a), |x| json!(x)));
        for st in sites {
            op(json!(["num_of_site", a, st]), res(s.get(a).and_then(|g| num_of_site(None, st, &d, g)), |x| json!(x)));
        }
        for si in 0..4usize {
            op(json!(["site_of_id", a, si]), res(s.get(a).and_then(|g| site_of_num(si, g)), |x| json!(x)));
            op(json!(["internal_states_number", a, si]), res(s.internal_states_number(a, si), |x| json!(x)));
            op(json!(["default_internal_state", a, si]), res(s.default_internal_state(a, si), |x| json!(x)));
            op(json!(["site_is_counter", a, si]), res(s.site_is_counter(a, si), |x| json!(x)));
            for v in states {
                op(
                    json!(["num_of_internal_state", a, si, v]),
                    res(s.get(a).and_then(|g| num_of_internal_state(si, v, &d, g)), |x| json!(x)),
                );
            }
            for v in 0..3usize {
                op(
                    json!(["internal_state_of_id", a, si, v]),
                    res(s.get(a).and_then(|g| internal_state_of_site_id(si, v, g)), |x| json!(x)),
                );
            }
            for b in 0..5usize {
                for t in 0..4usize {
                    op(json!(["allowed_link", a, si, b, t]), res(s.allowed_link(a, si, b, t), |x| json!(x)));
                }
            }
        }
    }
    op(json!(["counter_agent"]), res(s.get_counter_agent_info(), |c| json!([c.id, c.ports.0, c.ports.1])));
    for l in [vec!["a", "b"], vec!["a", "b", "a"], vec!["x", "x"], vec![]] {
        let nd = NamedDecls::create_no_loc(None, l.iter().map(|x| (x.to_string(), ())).collect());
        op(json!(["named_decls", l]), res(nd, |n| json!(n.size())));
    }
    // as text: serde_json would reorder object keys, and OCaml's readers
    // match on key order
    let sig_json = s.to_json().to_compact_string();
    let r = oracle.call(&json!({"cmd": "signature", "sig": sig_json, "ops": ops})).unwrap();
    let got = r["results"].as_array().unwrap();
    assert_eq!(got.len(), expect.len());
    let mut bad = Vec::new();
    for ((o, g), e) in ops.iter().zip(got).zip(&expect) {
        if g != e {
            bad.push(format!("{o}: ocaml {g}, rust {e}"));
        }
    }
    let n_err = expect.iter().filter(|e| e.is_array() && e.as_array().is_some_and(|a| a.len() == 2 && a[0].is_string())).count();
    eprintln!("{} ops ({} raising) compared", expect.len(), n_err);
    assert!(bad.is_empty(), "{} mismatches:\n{}", bad.len(), bad.join("\n"));
}
