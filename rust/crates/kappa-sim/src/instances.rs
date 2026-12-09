//! Port of `Instances` (core/simulation/instances.ml, the `Instances_sig.S`
//! implementation KaSim uses): counting, picking and enumerating the
//! rectangular instances of a rule from [`Roots`].
//!
//! Random draws (D3/D4): `fold_picked_instance` draws one
//! `IntCollection.random` per CC, lazily (stops at the first failure);
//! `pick_unary_instance_in_cc` draws `IntSet.random` for each pattern
//! (shape-dependent). Products use OCaml 63-bit int arithmetic.

use crate::roots::{ModCcsCache, Roots};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::int_collection::IntCollection;
use kappa_ds::set::Set;
use kappa_sitegraph::edges::Edges;
use kappa_terms::pattern::{is_equal_canonicals, Env, Id};
use ocaml_compat::int63;
use ocaml_compat::random::State;

/// `Instances.t`
#[derive(Debug, Clone)]
pub struct Instances {
    pub roots: Roots,
}

fn rand_err() -> KappaError {
    KappaError::InvalidArgument("Random.int".into())
}

impl Instances {
    /// `empty env`
    pub fn empty(domain: &Env) -> Instances {
        Instances { roots: Roots::empty(domain) }
    }

    /// `incorporate_extra_pattern`
    pub fn incorporate_extra_pattern(&mut self, pattern: Id, matchings: IntCollection) {
        self.roots.incorporate_extra_pattern(pattern, matchings)
    }

    /// `break_apart_cc`
    pub fn break_apart_cc(
        &mut self,
        edges: &Edges,
        mod_connectivity_store: Option<&mut ModCcsCache>,
        ccs: Option<(usize, usize)>,
    ) -> KResult<()> {
        self.roots.break_apart_cc(edges, mod_connectivity_store, ccs)
    }

    /// `merge_cc`
    pub fn merge_cc(&mut self, mod_connectivity_store: Option<&mut ModCcsCache>, ccs: Option<(usize, usize)>) {
        self.roots.merge_cc(mod_connectivity_store, ccs)
    }

    /// `update_roots`
    pub fn update_roots(
        &mut self,
        is_add: bool,
        unary_ccs: &Set<Id>,
        edges: &Edges,
        mod_connectivity: &mut ModCcsCache,
        pattern: Id,
        root: usize,
    ) -> KResult<()> {
        self.roots.update_roots(is_add, unary_ccs, edges, mod_connectivity, pattern, root)
    }

    /// `is_valid state pat root`
    pub fn is_valid(&self, pat: Id, root: usize) -> bool {
        self.roots.of_pattern(pat).mem(root as i64)
    }

    /// `number_of_instances ?rule_id st pats`
    pub fn number_of_instances(&self, pats: &[Id]) -> i64 {
        pats.iter().fold(1, |acc, p| int63::mul(acc, self.roots.number(*p) as i64))
    }

    /// `number_of_unary_instances_in_cc ?rule_id st (pat1, pat2) cc`
    pub fn number_of_unary_instances_in_cc(&self, (pat1, pat2): (Id, Id), cc: usize) -> i64 {
        let s1 = self.roots.of_unary_pattern(pat1).find_option(&cc).map_or(0, |s| s.size());
        let s2 = self.roots.of_unary_pattern(pat2).find_option(&cc).map_or(0, |s| s.size());
        int63::mul(s1, s2)
    }

    /// `pick_unary_instance_in_cc ?rule_id st random_state (pat1, pat2) cc`:
    /// `-1` for a missing root.
    pub fn pick_unary_instance_in_cc(&self, rs: &mut State, (pat1, pat2): (Id, Id), cc: usize) -> (i64, i64) {
        let pick = |rs: &mut State, p: Id| -> i64 {
            match self.roots.of_unary_pattern(p).find_option(&cc) {
                None => -1,
                Some(s) => s.random(rs).map_or(-1, |x| *x as i64),
            }
        };
        let root1 = pick(rs, pat1);
        let root2 = pick(rs, pat2);
        (root1, root2)
    }

    /// `fold_picked_instance ?rule_id st random_state pats ~init f` with
    /// `f pat_index pat root acc`
    pub fn fold_picked_instance<A>(
        &self,
        rs: &mut State,
        pats: &[Id],
        init: A,
        mut f: impl FnMut(usize, Id, usize, A) -> KResult<Option<A>>,
    ) -> KResult<Option<A>> {
        let mut acc = init;
        for (i, &pat) in pats.iter().enumerate() {
            match self.roots.of_pattern(pat).random(rs).map_err(|_| rand_err())? {
                None => return Ok(None),
                Some(root) => match f(i, pat, root as usize, acc)? {
                    None => return Ok(None),
                    Some(a) => acc = a,
                },
            }
        }
        Ok(Some(acc))
    }

    /// `fold_instances ?rule_id ?excp st pats ~init f`: every rectangular
    /// instance (roots in `IntCollection.fold` order, last position first),
    /// `-1` where nothing is fixed. `f` gets the current root array.
    pub fn fold_instances<A>(
        &self,
        excp: Option<(Id, usize)>,
        pats: &[Id],
        init: A,
        f: &mut dyn FnMut(&[i64], A) -> KResult<A>,
    ) -> KResult<A> {
        let (excp_pat, excp_root) = match excp {
            None => (None, -1),
            Some((p, r)) => (Some(p), r as i64),
        };
        let sent = |j: usize| excp_pat.is_some_and(|p| is_equal_canonicals(p, pats[j]));
        let mut tab = vec![-1i64; pats.len()];
        #[allow(clippy::too_many_arguments)]
        fn aux<A>(
            this: &Instances,
            pats: &[Id],
            sent: &dyn Fn(usize) -> bool,
            excp_root: i64,
            tab: &mut Vec<i64>,
            i: usize,
            acc: A,
            f: &mut dyn FnMut(&[i64], A) -> KResult<A>,
        ) -> KResult<A> {
            if i >= pats.len() {
                return f(tab, acc);
            }
            if sent(i) {
                tab[i] = excp_root;
                return aux(this, pats, sent, excp_root, tab, i + 1, acc, f);
            }
            let roots = this.roots.of_pattern(pats[i]).as_slice().to_vec();
            let mut acc = acc;
            for &r in roots.iter().rev() {
                tab[i] = r;
                acc = aux(this, pats, sent, excp_root, tab, i + 1, acc, f)?;
            }
            Ok(acc)
        }
        aux(self, pats, &sent, excp_root, &mut tab, 0, init, f)
    }

    /// `fold_unary_instances ?rule_id st (pat1, pat2) ~init f`: common graph
    /// ccs in increasing order, then roots in increasing order.
    pub fn fold_unary_instances<A>(
        &self,
        (pat1, pat2): (Id, Id),
        init: A,
        f: &mut dyn FnMut((usize, usize), A) -> KResult<A>,
    ) -> KResult<A> {
        let map2 = self.roots.of_unary_pattern(pat2);
        let mut acc = init;
        for (cc, set1) in self.roots.of_unary_pattern(pat1).bindings() {
            if let Some(set2) = map2.find_option(&cc) {
                for r1 in set1.elements() {
                    for r2 in set2.elements() {
                        acc = f((r1, r2), acc)?;
                    }
                }
            }
        }
        Ok(acc)
    }
}
