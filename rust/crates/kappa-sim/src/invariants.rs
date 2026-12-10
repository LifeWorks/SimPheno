//! Rust-only consistency checks (`KaSim --check-invariants`): the state
//! maintained incrementally by the rule interpreter is recomputed from
//! scratch and compared.
//!
//! * roots of every connected-component pattern of the domain
//!   (full navigation of the pattern from every agent) vs
//!   `Roots.of_patterns`;
//! * roots by graph connected component of the unary patterns vs
//!   `Roots.of_unary_patterns`;
//! * connected components of the site graph (graph search) vs the CC ids
//!   stored in `Edges` (when they are tracked);
//! * the activity of every rule (binary: rate × product of root counts;
//!   unary: unary rate × Σ_cc |roots₁ in cc| × |roots₂ in cc|) vs the
//!   weights stored in the activity tree. Rules whose rate depends
//!   directly on time or on the event number are skipped: their stored
//!   activity is, by design, the one of their last update. After repeated
//!   clashes the activity of a rule is the exact number of its matchings
//!   (`adjust_rule_instances`, `adjust_unary_rule_instances`): the cached
//!   matchings are then counted instead (a unary activity adjusted to 0 is
//!   not cached, so 0 is always accepted for a unary rule). The ccs cached
//!   in `nb_rectangular_instances_by_cc` are compared to the recount (keys
//!   only: the cached weights drift, UB-1). A unary activity equal to the
//!   unary rate × the drifted cached total (UB-1) is accepted.

use crate::rule_interpreter::Graph;
use crate::state_interpreter::Sim;
use kappa_ds::error::KResult;
use kappa_ds::operator::RevDep;
use std::collections::{BTreeMap, BTreeSet};

fn sorted(v: &[i64]) -> Vec<i64> {
    let mut v = v.to_vec();
    v.sort_unstable();
    v
}

/// Graph-search connected components: agent -> representative (smallest
/// agent id of its component).
fn components(g: &Graph) -> KResult<BTreeMap<usize, usize>> {
    let agents = g.edges.all_agents_where(|_| Ok(true))?;
    let mut comp: BTreeMap<usize, usize> = BTreeMap::new();
    for a in sorted(agents.as_slice()) {
        let a = a as usize;
        if comp.contains_key(&a) {
            continue;
        }
        let mut stack = vec![a];
        comp.insert(a, a);
        while let Some(x) = stack.pop() {
            let mut ns = Vec::new();
            g.edges.iter_neighbors(x, |(n, _)| ns.push(n))?;
            for n in ns {
                if let std::collections::btree_map::Entry::Vacant(e) = comp.entry(n) {
                    e.insert(a);
                    stack.push(n);
                }
            }
        }
    }
    Ok(comp)
}

/// The roots of `pat` in the graph, by a *full* navigation of the pattern
/// (`Pattern.Env.to_navigation`: every test). `Matching.roots_of` is not
/// usable here: it follows the reconstruction navigation, which only spans
/// the pattern and skips its other tests.
fn full_roots_of(sim: &Sim, pat: usize) -> KResult<Vec<i64>> {
    let g = &sim.graph;
    let domain = sim.env.domain();
    let point = domain.get(pat)?;
    let nav = domain.to_navigation(pat)?;
    let rty = point.roots.as_ref().map(|(_, t)| *t);
    let agents = g.edges.all_agents_where(|x| {
        if nav.is_empty() {
            return Ok(Some(x.1) == rty);
        }
        let inj = kappa_ds::renaming::Renaming::empty();
        let mut r = Some(x);
        for step in &nav {
            if !kappa_sitegraph::navigation::imperative_edge_is_valid(sim.debug_mode, r, &inj, &g.edges, step)? {
                return Ok(false);
            }
            r = None;
        }
        Ok(true)
    })?;
    Ok(sorted(agents.as_slice()))
}

/// All the checks; `Err` describes the first mismatch.
pub fn check(sim: &Sim) -> Result<(), String> {
    check_graph(sim).map_err(|e| match e {
        Mismatch::Msg(m) => m,
        Mismatch::Kappa(e) => format!("error while checking: {e}"),
    })
}

enum Mismatch {
    Msg(String),
    Kappa(kappa_ds::error::KappaError),
}

impl From<kappa_ds::error::KappaError> for Mismatch {
    fn from(e: kappa_ds::error::KappaError) -> Self {
        Mismatch::Kappa(e)
    }
}

fn fail<T>(m: String) -> Result<T, Mismatch> {
    Err(Mismatch::Msg(m))
}

fn check_graph(sim: &Sim) -> Result<(), Mismatch> {
    let g = &sim.graph;
    let env = sim.env;
    let domain = env.domain();
    let roots = &g.imp.instances.roots;
    // connected components
    let comp = components(g)?;
    let mut stored_of_rep: BTreeMap<usize, usize> = BTreeMap::new();
    let mut rep_of_stored: BTreeMap<usize, usize> = BTreeMap::new();
    // Edges track connected components iff there are unary patterns
    let tracked = !g.imp.precomputed.unary_patterns.is_empty();
    if tracked {
        for (&a, &rep) in &comp {
            let Some(c) = g.edges.get_connected_component(a)? else {
                return fail(format!("agent {a} has no connected component id"));
            };
            if *stored_of_rep.entry(rep).or_insert(c) != c {
                return fail(format!("agent {a}: cc id {c}, but its component has cc id {}", stored_of_rep[&rep]));
            }
            if *rep_of_stored.entry(c).or_insert(rep) != rep {
                return fail(format!("cc id {c} is shared by two connected components (agents {a} and {})", rep_of_stored[&c]));
            }
        }
    }
    // roots
    let mut fresh_roots: Vec<Vec<i64>> = Vec::with_capacity(domain.domain.len());
    for pat in 0..domain.domain.len() {
        // only the registered connected components have their roots kept
        if domain.domain[pat].roots.is_none() {
            fresh_roots.push(Vec::new());
            continue;
        }
        let fresh = full_roots_of(sim, pat)?;
        let stored = if pat < roots.nb_patterns() { sorted(roots.of_pattern(pat).as_slice()) } else { Vec::new() };
        if fresh != stored {
            let f: BTreeSet<_> = fresh.iter().collect();
            let s: BTreeSet<_> = stored.iter().collect();
            let mut pf = ocaml_compat::format::Formatter::new();
            let _ = kappa_terms::pattern::print(&mut pf, false, Some(domain), true, pat);
            pf.print_flush();
            // the species of the first differing root
            let mut species = String::new();
            if let Some(r) = f.symmetric_difference(&s).next() {
                let mut e = g.edges.copy()?;
                let cc = e.species(sim.debug_mode, env.signatures(), **r as usize)?;
                let mut sf = ocaml_compat::format::Formatter::new();
                crate::data::print_cc(&mut sf, &cc);
                sf.print_flush();
                species = format!("; species of {r}: {}", ocaml_compat::ostr::of_bytes(&sf.take_buffer()));
            }
            return fail(format!(
                "roots of pattern {pat} ({}): missing {:?}, spurious {:?}{species}",
                ocaml_compat::ostr::of_bytes(&pf.take_buffer()),
                f.difference(&s).collect::<Vec<_>>(),
                s.difference(&f).collect::<Vec<_>>()
            ));
        }
        fresh_roots.push(fresh);
    }
    // unary roots by cc
    let mut unary_by_cc: BTreeMap<usize, BTreeMap<usize, BTreeSet<usize>>> = BTreeMap::new();
    for pat in g.imp.precomputed.unary_patterns.elements() {
        let mut fresh: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
        for r in fresh_roots.get(pat).map_or(&[][..], |v| v.as_slice()) {
            let r = *r as usize;
            let Some(c) = g.edges.get_connected_component(r)? else {
                return fail(format!("root {r} of unary pattern {pat} has no cc id"));
            };
            fresh.entry(c).or_default().insert(r);
        }
        let stored: BTreeMap<usize, BTreeSet<usize>> = roots
            .of_unary_pattern(pat)
            .bindings()
            .into_iter()
            .map(|(c, s)| (c, s.elements().into_iter().collect()))
            .collect();
        if fresh != stored {
            return fail(format!("unary roots of pattern {pat} by cc: stored {stored:?}, recomputed {fresh:?}"));
        }
        unary_by_cc.insert(pat, fresh);
    }
    // activities
    if g.outdated {
        return fail("graph left outdated".into());
    }
    let stale = |i: usize| {
        env.dependencies_in_time.mem(&RevDep::Rule(i as i64)) || env.dependencies_in_event.mem(&RevDep::Rule(i as i64))
    };
    let mut activities = g.imp.activities.copy();
    for (i, rule) in env.rules.iter().enumerate() {
        if stale(i) {
            continue;
        }
        // after too many clashes, the activity is the exact number of
        // matchings (`adjust_rule_instances`) until the rule is updated
        let count: f64 = match g.matchings_of_rule.get(&i) {
            Some(m) => m.len() as f64,
            None => rule
                .connected_components
                .iter()
                .map(|cc| fresh_roots.get(*cc).map_or(0., |v| v.len() as f64))
                .product(),
        };
        let rate = g.value_alg(&sim.counter, &rule.rate.0)?.to_float();
        let expected = match rate {
            None => {
                if count == 0. {
                    0.
                } else {
                    f64::INFINITY
                }
            }
            Some(r) => r * count,
        };
        let stored = activities.find(2 * i as i64).map_err(crate::rule_interpreter::tree_err)?;
        if stored.to_bits() != expected.to_bits() && !(stored == expected) {
            return fail(format!("activity of rule {i}: stored {stored}, recomputed {expected}"));
        }
        if let Some((unrate, _)) = &rule.unary_rate {
            let (p1, p2) = (rule.connected_components[0], rule.connected_components[1]);
            let empty = BTreeMap::new();
            let m1 = unary_by_cc.get(&p1).unwrap_or(&empty);
            let m2 = unary_by_cc.get(&p2).unwrap_or(&empty);
            let mut by_cc: Vec<(i64, i64)> = Vec::new();
            for (c, s1) in m1 {
                if let Some(s2) = m2.get(c) {
                    by_cc.push((*c as i64, (s1.len() * s2.len()) as i64));
                }
            }
            let total: i64 = by_cc.iter().map(|(_, n)| n).sum();
            // keys only: the cached weights may drift (UB-1)
            let cached: Vec<i64> = g
                .nb_rectangular_instances_by_cc
                .get(&i)
                .map_or_else(Vec::new, |m| m.bindings().into_iter().map(|(c, _)| c).collect());
            let fresh_ccs: Vec<i64> = by_cc.iter().filter(|(_, n)| *n > 0).map(|(c, _)| *c).collect();
            if cached != fresh_ccs {
                return fail(format!("unary instances of rule {i} by cc: cached {cached:?}, recomputed {by_cc:?}"));
            }
            if !stale(i) {
                let r = g.value_alg(&sim.counter, &unrate.0)?.to_float();
                let expected = match r {
                    None => {
                        if total == 0 {
                            0.
                        } else {
                            f64::INFINITY
                        }
                    }
                    Some(r) => r * total as f64,
                };
                // `adjust_unary_rule_instances`: the exact number of
                // candidates (cached, or 0 and not cached)
                let adjusted = match g.unary_candidates.get(&i) {
                    Some(c) => r.map_or(f64::INFINITY, |r| r * c.len() as f64),
                    None => 0.,
                };
                let stored = activities.find(2 * i as i64 + 1).map_err(crate::rule_interpreter::tree_err)?;
                let same = |a: f64, b: f64| a.to_bits() == b.to_bits() || a == b;
                // UB-1: the activity uses the cached `ValMap` total, which
                // drifts once a key with a drifted weight is removed
                let drifted = g.nb_rectangular_instances_by_cc.get(&i).map(|m| m.total()).unwrap_or(0);
                let with_drift = r.map_or(f64::INFINITY, |r| r * drifted as f64);
                if !same(stored, expected) && !same(stored, adjusted) && !same(stored, with_drift) {
                    return fail(format!("unary activity of rule {i}: stored {stored}, recomputed {expected}"));
                }
            }
        }
    }
    Ok(())
}
