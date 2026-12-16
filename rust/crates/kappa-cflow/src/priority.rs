//! Port of core/cflow/priority.ml: the priority levels of the events
//! (which events the branch-and-cut engine tries to remove first) and the
//! priority records of the three compression modes.
//!
//! `min_level` uses OCaml's polymorphic `compare` on the constant
//! constructors, i.e. their declaration order (the derived `Ord`).

use std::cell::Cell;

/// `selection_strategy`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SelectionStrategy {
    AllRemainingEvents,
    WireWithTheLeastNumberOfEvents,
    WireWithTheMostNumberOfEvents,
}

/// `try_to_remove_first`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum TryToRemoveFirst {
    LateEvents,
    EarlyEvents,
}

/// `level` (declaration order = OCaml `compare` order)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Highest,
    High,
    AboveAverage,
    Average,
    BellowAverage,
    Low,
    Lowest,
}

/// `weight`
pub fn weight(x: Level) -> i64 {
    match x {
        Level::Highest => 0,
        Level::High => 1,
        Level::AboveAverage => 2,
        Level::Average => 3,
        Level::BellowAverage => 4,
        Level::Low => 5,
        Level::Lowest => 6,
    }
}

/// `_compare_level`
pub fn compare_level(a: Level, b: Level) -> std::cmp::Ordering {
    weight(a).cmp(&weight(b))
}

/// `min_level a b`
pub fn min_level(a: Level, b: Level) -> Level {
    if a <= b {
        a
    } else {
        b
    }
}

/// `_max_level a b`
pub fn max_level(a: Level, b: Level) -> Level {
    if a <= b {
        b
    } else {
        a
    }
}

pub const HIGHEST: Level = Level::Highest;
pub const HIGH: Level = Level::High;
pub const ABOVE_AVERAGE: Level = Level::AboveAverage;
pub const AVERAGE: Level = Level::Average;
pub const BELLOW_AVERAGE: Level = Level::BellowAverage;
pub const LOW: Level = Level::Low;
pub const LOWEST: Level = Level::Lowest;

/// `string_of_level`
pub fn string_of_level(level: Level) -> &'static str {
    match level {
        Level::Highest => "highest",
        Level::High => "high",
        Level::AboveAverage => "above average",
        Level::Average => "average",
        Level::BellowAverage => "bellow average",
        Level::Low => "low",
        Level::Lowest => "lowest",
    }
}

/// `lower`
pub fn lower(level: Level) -> Option<Level> {
    match level {
        Level::Highest => Some(Level::High),
        Level::High => Some(Level::AboveAverage),
        Level::AboveAverage => Some(Level::Average),
        Level::Average => Some(Level::BellowAverage),
        Level::BellowAverage => Some(Level::Low),
        Level::Low => Some(Level::Lowest),
        Level::Lowest => None,
    }
}

/// `higher`
pub fn higher(level: Level) -> Option<Level> {
    match level {
        Level::Highest => None,
        Level::High => Some(Level::Highest),
        Level::AboveAverage => Some(Level::High),
        Level::Average => Some(Level::AboveAverage),
        Level::BellowAverage => Some(Level::Average),
        Level::Low => Some(Level::BellowAverage),
        Level::Lowest => Some(Level::Low),
    }
}

/// `LevelMap` (`LevelSetMap.Map`): an OCaml `SetMap` keyed by levels
pub type LevelMap<V> = kappa_ds::map::Map<Level, V>;

/// `priorities`: each event is associated with a level corresponding to its
/// actions (the least level of its actions); events with the least level
/// are removed first, among them the choice is driven by
/// `candidate_set_of_events` and `try_to_remove_first`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Priorities {
    pub creation: Level,
    pub unbinding: Level,
    pub removal: Level,
    pub other_events: Level,
    pub substitution: Level,
    pub side_effects: Level,
    pub candidate_set_of_events: SelectionStrategy,
    pub try_to_remove_first: TryToRemoveFirst,
}

/// `causal`
pub const CAUSAL: Priorities = Priorities {
    creation: Level::Highest,
    unbinding: Level::Highest,
    removal: Level::Highest,
    other_events: Level::Highest,
    substitution: Level::Highest,
    side_effects: Level::Highest,
    candidate_set_of_events: SelectionStrategy::WireWithTheLeastNumberOfEvents,
    try_to_remove_first: TryToRemoveFirst::LateEvents,
};

/// `weak`
pub const WEAK: Priorities = Priorities {
    creation: Level::Highest,
    unbinding: Level::Highest,
    removal: Level::Highest,
    other_events: Level::Highest,
    substitution: Level::High,
    side_effects: Level::High,
    candidate_set_of_events: SelectionStrategy::WireWithTheLeastNumberOfEvents,
    try_to_remove_first: TryToRemoveFirst::LateEvents,
};

/// `strong`
pub const STRONG: Priorities = Priorities {
    creation: Level::Highest,
    unbinding: Level::High,
    removal: Level::AboveAverage,
    other_events: Level::Average,
    substitution: Level::BellowAverage,
    side_effects: Level::Low,
    candidate_set_of_events: SelectionStrategy::WireWithTheLeastNumberOfEvents,
    try_to_remove_first: TryToRemoveFirst::LateEvents,
};

thread_local! {
    static N_STORY: Cell<i64> = const { Cell::new(1) };
    static N_BRANCH: Cell<i64> = const { Cell::new(1) };
}

/// `!n_story`
pub fn n_story() -> i64 {
    N_STORY.with(|c| c.get())
}
/// `n_story := x`
pub fn set_n_story(x: i64) {
    N_STORY.with(|c| c.set(x))
}
/// `!n_branch`
pub fn n_branch() -> i64 {
    N_BRANCH.with(|c| c.get())
}
/// `n_branch := x`
pub fn set_n_branch(x: i64) {
    N_BRANCH.with(|c| c.set(x))
}
