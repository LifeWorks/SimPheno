//! Port of core/term/pattern_decompiler.ml (Phase 8d, for the
//! symmetries): the connected components of a mixture as patterns.
//!
//! The `LNK_VALUE` annotations OCaml sets to `(-1, -1)` are
//! `(usize::MAX, usize::MAX)` here (they are carried, never read).

use crate::contact_map::ContactMap;
use crate::lkappa::{Link, RuleAgent, RuleInternal, Switching};
use crate::pattern::{Cc, PreEnv};
use crate::pattern_compiler;
use kappa_ds::error::KResult;
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_sitegraph::edges::Edges;
use kappa_sitegraph::signature::Signatures;
use kappa_sitegraph::snapshot;
use std::rc::Rc;

const NO_ANNOT: (usize, usize) = (usize::MAX, usize::MAX);

/// `of_snapshot g`: the agents in reverse order (an OCaml list built by
/// prepending)
pub fn of_snapshot(g: &snapshot::ConnectedComponent) -> Vec<RuleAgent> {
    let mut out: Vec<RuleAgent> = Vec::with_capacity(g.len());
    let mut dangling: Map<(usize, usize), i64> = Map::empty();
    let mut free_id: i64 = 1;
    for (node, ag) in g.iter().enumerate() {
        let ar = ag.node_sites.len();
        let mut ra_ports = vec![((Link::LnkFree, Loc::dummy()), Switching::Maintained); ar];
        let mut ra_ints = vec![RuleInternal::IAny; ar];
        for (id, p) in ag.node_sites.iter().enumerate() {
            if let Some(i) = p.site_state {
                ra_ints[id] = RuleInternal::IValChanged(i, i);
            }
            if let Some(s) = p.site_link {
                match dangling.pop(&s) {
                    (Some(va), d2) => {
                        ra_ports[id] = ((Link::LnkValue(va, NO_ANNOT), Loc::dummy()), Switching::Maintained);
                        dangling = d2;
                    }
                    (None, d2) => {
                        ra_ports[id] = ((Link::LnkValue(free_id, NO_ANNOT), Loc::dummy()), Switching::Maintained);
                        dangling = d2.add((node, id), free_id);
                        free_id += 1;
                    }
                }
            }
        }
        out.push(RuleAgent {
            ra_type: ag.node_type,
            ra_erased: false,
            ra_syntax: Some((ra_ports.clone(), ra_ints.clone())),
            ra_ports,
            ra_ints,
        });
    }
    out.reverse();
    out
}

/// `patterns_of_mixture ~debug_mode contact_map sigs pre_env e`: the
/// patterns of the connected components (each repeated as many times as
/// it occurs), as an OCaml list
pub fn patterns_of_mixture(
    debug_mode: bool,
    contact_map: &ContactMap,
    sigs: &Signatures,
    pre_env: PreEnv,
    e: &mut Edges,
) -> KResult<(PreEnv, Vec<Rc<Cc>>)> {
    let snap = e.build_snapshot(false, sigs)?;
    // acc: OCaml list (head at the end)
    let r = snap.fold(Ok((pre_env, Vec::new())), |acc: KResult<(PreEnv, Vec<Rc<Cc>>)>, i, m| {
        let (cc_cache, mut acc) = acc?;
        let (cc_cache, l) = pattern_compiler::with_compile_mode(false, || {
            pattern_compiler::connected_components_sum_of_ambiguous_mixture(debug_mode, contact_map, cc_cache, None, &of_snapshot(m))
        })?;
        match l.as_slice() {
            [(ccs, _)] if ccs.len() == 1 => {
                let x = ccs[0].1.clone();
                for _ in 0..i.max(0) {
                    acc.push(x.clone());
                }
                Ok((cc_cache, acc))
            }
            _ => Err(kappa_ds::error::ocaml_assert_failure("core/term/pattern_decompiler.ml", 75, 15, 21)),
        }
    })?;
    let (pre_env, mut acc) = r;
    acc.reverse();
    Ok((pre_env, acc))
}
