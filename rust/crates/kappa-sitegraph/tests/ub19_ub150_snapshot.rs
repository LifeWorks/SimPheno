//! Regressions of UB-19 (`Snapshot.counter_value` on cyclic and very long
//! counter chains) and UB-150 (snapshots printed a counter's chain length,
//! i.e. its value minus its declared minimum): docs/rust-rewrite/UPSTREAM_BUGS.md.
//! The model-level check (KaSim `$SNAPSHOT`/`$SPECIES_OF` against the patched
//! OCaml) is in `kasim/tests/ub16_24_kasim.rs` and the probes of batch b1.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_ds::error::KappaError;
use kappa_ds::loc::Loc;
use kappa_ds::named_decls::NamedDecls;
use kappa_sitegraph::signature::{CounterInfo, Links, SiteSig, Signatures};
use kappa_sitegraph::snapshot::{cc_to_user_cc, CcNode, CcSite, ConnectedComponent};
use kappa_sitegraph::user_graph::Site;

fn site(links: Option<Links>, ci: Option<CounterInfo>) -> SiteSig<Links> {
    SiteSig { internal_state: NamedDecls::create_no_loc(None, vec![]).unwrap(), links, counter_info: ci }
}

/// agent 0: the counter agent `__counter_agent(a, b)`; agent 1: `A(c)`,
/// `c` a counter whose declared minimum is `min`
fn sigs(min: Option<i64>) -> Signatures {
    let ca = NamedDecls::create_no_loc(None, vec![("a".into(), site(None, None)), ("b".into(), site(None, None))]).unwrap();
    let ci = CounterInfo { counter_info_min: min, counter_info_max: Some(1_000_000), counter_default_value: min.unwrap_or(0) };
    let a = NamedDecls::create_no_loc(None, vec![("c".into(), site(None, Some(ci)))]).unwrap();
    Signatures::create(true, NamedDecls::create_no_loc(None, vec![("__counter_agent".into(), ca), ("A".into(), a)]).unwrap())
}

fn node(ty: usize, id: usize, links: &[Option<(usize, usize)>]) -> CcNode {
    CcNode {
        node_type: ty,
        node_id_in_witness: id,
        node_sites: links.iter().map(|l| CcSite { site_link: *l, site_state: None }).collect(),
    }
}

/// `A(c)` (node 0) followed by a chain of `k` counter agents (nodes 1..=k):
/// `A.c - ca1.b`, `ca(i).a - ca(i+1).b`, the last `a` free: `k - 1` links
/// after the first counter agent, the counter value `k - 1 + min`
fn chain(k: usize) -> ConnectedComponent {
    let mut cc = vec![node(1, 0, &[Some((1, 1))])];
    for i in 1..=k {
        let a = if i < k { Some((i + 1, 1)) } else { None };
        let b = if i == 1 { (0, 0) } else { (i - 1, 0) };
        cc.push(node(0, i, &[a, Some(b)]));
    }
    cc
}

fn counter_of(sigs: &Signatures, cc: &ConnectedComponent) -> Result<i64, KappaError> {
    let u = cc_to_user_cc(false, false, false, sigs, cc)?;
    let a = u[0][0].as_ref().unwrap();
    assert_eq!(a.node_type, "A");
    match a.node_sites[0].site_type {
        Site::Counter(v) => Ok(v),
        Site::Port(_) => panic!("not a counter: {a:?}"),
    }
}

#[test]
fn ub150_value_adds_the_declared_minimum() {
    // value 7 of `c{=5 / +=...}`: 3 counter agents, 2 links (OCaml printed 2)
    assert_eq!(counter_of(&sigs(Some(5)), &chain(3)), Ok(7));
    assert_eq!(counter_of(&sigs(Some(5)), &chain(1)), Ok(5));
    assert_eq!(counter_of(&sigs(Some(-3)), &chain(6)), Ok(2));
    assert_eq!(counter_of(&sigs(Some(0)), &chain(4)), Ok(3));
    // no declared minimum: the chain length
    assert_eq!(counter_of(&sigs(None), &chain(4)), Ok(3));
}

#[test]
fn ub19_long_chain_does_not_overflow() {
    // OCaml's non-tail recursion (and the former Rust emulation of it,
    // past 100 000 agents) raised Stack overflow here
    assert_eq!(counter_of(&sigs(Some(0)), &chain(300_000)), Ok(299_999));
}

#[test]
fn ub19_cyclic_chain_is_an_error() {
    // ca1.a -> ca2.b, ca2.a -> ca1.b: the walk comes back to ca1
    let cc = vec![node(1, 0, &[Some((1, 1))]), node(0, 1, &[Some((2, 1)), Some((0, 0))]), node(0, 2, &[Some((1, 1)), Some((1, 0))])];
    assert_eq!(counter_of(&sigs(Some(0)), &cc), Err(KappaError::internal("Cyclic chain of counter agents", &Loc::dummy())));
}
