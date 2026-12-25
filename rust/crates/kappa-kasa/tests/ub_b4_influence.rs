//! Regression of the KaSa influence-map fix UB-109 (batch b4,
//! docs/rust-rewrite/UPSTREAM_BUGS.md): `Local_influence_map.visit`
//! explored the backward negative influences with the forward budget
//! (`distance_next`). The OCaml side (patched KaSa) is compared by the
//! `local` stage of `oracle_influence.rs` and by `kasa_agent_compare.sh`;
//! this test checks the fixed Rust function alone.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_kasa::frontend::influence_labels as labels;
use kappa_kasa::influence_map::local_influence_map::{explore_influence_map, init_blackboard};
use kappa_kasa::remanent_state::BidirectionalInfluenceMap;
use kappa_params::exception::empty_exceptions_caught_and_uncaught;
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::CalledFrom;

/// two rules, `r0` inhibits `r1` (no positive influence)
fn r0_inhibits_r1() -> BidirectionalInfluenceMap {
    let couple = labels::empty_couple().add((0, 0));
    BidirectionalInfluenceMap {
        positive_influence_fwd: vec![vec![], vec![]],
        positive_influence_bwd: vec![vec![], vec![]],
        negative_influence_fwd: vec![vec![(1, couple.clone())], vec![]],
        negative_influence_bwd: vec![vec![], vec![(0, couple)]],
    }
}

/// the nodes of the local map around `origin` with the given radii
fn local_nodes(fwd: Option<i64>, bwd: Option<i64>, origin: i64) -> Vec<i64> {
    // Server: no output/profiling.html in the package directory
    let p = get_parameters(None, CalledFrom::Server).unwrap();
    let map = r0_inhibits_r1();
    let (_e, (nodes, _pos, _neg), _bb) = explore_influence_map(
        fwd,
        bwd,
        10,
        &p,
        empty_exceptions_caught_and_uncaught(),
        init_blackboard(2, 0),
        origin,
        &map,
    );
    let mut nodes = nodes;
    nodes.sort();
    nodes
}

#[test]
fn ub109_backward_inhibitors_use_the_backward_radius() {
    // r0 is a predecessor of r1 (through an inhibition arc): it is in the
    // local map of r1 with one backward step and no forward step ...
    assert_eq!(local_nodes(Some(0), Some(1), 1), vec![0, 1]);
    // ... and not with one forward step and no backward step (upstream:
    // the reverse)
    assert_eq!(local_nodes(Some(1), Some(0), 1), vec![1]);
    // forward, from r0: r1 is a successor
    assert_eq!(local_nodes(Some(1), Some(0), 0), vec![0, 1]);
    assert_eq!(local_nodes(Some(0), Some(1), 0), vec![0]);
}
