//! Port of core/symmetries/rule_modes.ml.

use kappa_ds::error::KResult;
use std::collections::{BTreeMap, BTreeSet};

/// `arity` (derived order = OCaml `compare`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Arity {
    Usual,
    Unary,
    UnaryRefinement,
}

/// `direction`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Direct,
    Op,
}

/// `RuleModeIdSet`
pub type RuleModeIdSet = BTreeSet<(usize, Arity, Direction)>;

/// `RuleModeMap`
pub type RuleModeMap<T> = BTreeMap<(Arity, Direction), T>;

/// `sum_map add map1 map2`: keys of both maps, `add a1 a2` where both have
/// one
pub fn sum_map<T: Clone>(
    add: &mut dyn FnMut(&T, &T) -> KResult<T>,
    map1: &RuleModeMap<T>,
    map2: &RuleModeMap<T>,
) -> KResult<RuleModeMap<T>> {
    let mut out = map2.clone();
    for (k, a1) in map1 {
        let v = match map2.get(k) {
            Some(a2) => add(a1, a2)?,
            None => a1.clone(),
        };
        out.insert(*k, v);
    }
    Ok(out)
}
