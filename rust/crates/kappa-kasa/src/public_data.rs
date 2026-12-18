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

/// `'site_graph lemma` (Phase 8c)
#[derive(Debug, Clone, PartialEq)]
pub struct Lemma<S> {
    pub hyp: S,
    pub refinement: Vec<(S, Option<kappa_ds::logical_formulae::Formula<String>>)>,
}

/// `'site_graph poly_constraints_list`
pub type PolyConstraintsList<S> = Vec<(String, Vec<Lemma<S>>)>;

pub fn get_hyp<S>(h: &Lemma<S>) -> &S {
    &h.hyp
}

pub fn get_refinement<S>(r: &Lemma<S>) -> &[(S, Option<kappa_ds::logical_formulae::Formula<String>>)] {
    &r.refinement
}

// ---- Phase 8c (fork E): reachability results ----

/// `dead_rules`
pub type DeadRules = Vec<Rule>;
/// `rule_deadness_conditions`
pub type RuleDeadnessConditions = Vec<(Rule, kappa_ds::logical_formulae::Formula<String>)>;

/// `agent_kind`
#[derive(Debug, Clone, PartialEq)]
pub struct AgentKind {
    pub agent_id: i64,
    pub agent_ast: String,
    pub agent_position: Vec<Loc>,
}
/// `dead_agents`
pub type DeadAgents = Vec<AgentKind>;
/// `agent_deadness_conditions`
pub type AgentDeadnessConditions = Vec<(AgentKind, kappa_ds::logical_formulae::Formula<String>)>;
/// `separating_transitions`
pub type SeparatingTransitions = Vec<(Rule, Vec<(String, String)>)>;
/// `scc`
pub type Scc = Vec<Vec<((String, String), (String, String))>>;
