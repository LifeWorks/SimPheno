//! Port of core/KaSa_rep/reachability_analysis/usual_domains.ml.

use kappa_toolset::misc_sa;

/// `'a bot_or_not`
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum BotOrNot<A> {
    Bot,
    NotBot(A),
}

/// `maybe_bool`
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum MaybeBool {
    SureValue(bool),
    Maybe,
}

/// `'a top_or_not`
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum TopOrNot<A> {
    Top,
    NotTop(A),
}

/// `'a flat_lattice`
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum FlatLattice<A> {
    Val(A),
    Any,
    Undefined,
}

/// `lub`
pub fn lub<A: PartialEq + Clone>(a: &FlatLattice<A>, b: &FlatLattice<A>) -> FlatLattice<A> {
    use FlatLattice::*;
    match (a, b) {
        (Undefined, _) => b.clone(),
        (_, Undefined) => a.clone(),
        (Any, _) | (_, Any) => Any,
        (Val(x), Val(y)) if x == y => a.clone(),
        (Val(_), Val(_)) => Any,
    }
}

/// `glb_list`
pub fn glb_list<A: Ord + Clone>(a: &FlatLattice<Vec<A>>, b: &FlatLattice<Vec<A>>) -> FlatLattice<Vec<A>> {
    use FlatLattice::*;
    match (a, b) {
        (Undefined, _) | (_, Undefined) => Undefined,
        (Any, Val(l)) | (Val(l), Any) => Val(l.clone()),
        (Any, Any) => Any,
        (Val(l), Val(l2)) => Val(misc_sa::inter_list(&mut |a: &A, b: &A| a.cmp(b), l, l2)),
    }
}
