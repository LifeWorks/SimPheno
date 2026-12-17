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

// ---------------------------------------------------------------------------
// Phase 8b: influence map nodes

pub use crate::frontend::handler::RuleDirection;
use kappa_ds::loc::Loc;

/// `rule`
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub rule_id: i64,
    pub rule_label: String,
    pub rule_ast: String,
    pub rule_position: Loc,
    pub rule_direction: RuleDirection,
    pub rule_hidden: bool,
}

/// `var`
#[derive(Debug, Clone, PartialEq)]
pub struct Var {
    pub var_id: i64,
    pub var_label: String,
    pub var_ast: String,
    pub var_position: Loc,
}

/// `('rule, 'var) influence_node` (derived `Ord` = OCaml `compare` on
/// `short_influence_node`: every `Rule` before every `Var`)
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum InfluenceNode<R, V> {
    Rule(R),
    Var(V),
}

/// `short_influence_node`
pub type ShortInfluenceNode = InfluenceNode<i64, i64>;
/// `refined_influence_node`
pub type RefinedInfluenceNode = InfluenceNode<Rule, Var>;

/// `location`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Location {
    Direct(i64),
    SideEffect(i64),
}

/// `InfluenceNodeMap.t`
pub type InfluenceNodeMap<V> = kappa_ds::map::Map<ShortInfluenceNode, V>;

/// `half_influence_map`
pub type HalfInfluenceMap = InfluenceNodeMap<InfluenceNodeMap<Vec<(Location, Location)>>>;

/// `influence_map`
#[derive(Debug, Clone)]
pub struct InfluenceMap {
    pub nodes: Vec<RefinedInfluenceNode>,
    pub positive: HalfInfluenceMap,
    pub negative: HalfInfluenceMap,
}
