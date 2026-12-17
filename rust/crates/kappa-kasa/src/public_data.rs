//! Port of the parts of core/KaSa_rep/type_interface/public_data.ml used so
//! far (Phase 8a): `accuracy_level` and `AccuracyMap`.

/// `accuracy_level` (derived `Ord` = OCaml `compare`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum AccuracyLevel {
    Low,
    Medium,
    High,
    Full,
}

/// `AccuracyMap.t`
pub type AccuracyMap<V> = kappa_ds::map::Map<AccuracyLevel, V>;
