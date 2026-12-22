//! Port of core/KaSa_rep/remanent_state/remanent_state.ml: the state of a
//! KaSa session (the parts the ported phases fill; Phase 8a: the
//! compilation, the handler, the c_compil and the raw contact map; 8b: the
//! quarks, the internal influence maps and the flows of information).

use crate::frontend::cckappa_sig::{Compil, KappaHandler};
use crate::frontend::ckappa_sig::{CAgentName, CSiteName, CState, CkCompil};
use crate::public_data::{AccuracyLevel, AccuracyMap};
use kappa_grammar::ast::ParsingCompil;
use kappa_params::exception::empty_exceptions_caught_and_uncaught;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_params::story_profiling::{self, LogInfo, StepKind};

/// `internal_contact_map`: per agent type, per site, the states and the
/// partner sites
pub type InternalContactMap = kappa_ds::map::Map<
    CAgentName,
    kappa_ds::map::Map<CSiteName, (Vec<CState>, Vec<(CAgentName, CSiteName)>)>,
>;

/// `internal_scc_decomposition`
pub type InternalSccDecomposition = Vec<Vec<((CAgentName, CSiteName), (CAgentName, CSiteName))>>;

/// `Remanent_state.get_internal_scc_decomposition_map`: per contact-map
/// accuracy, per scc accuracy
pub type InternalSccDecompositionMap = AccuracyMap<AccuracyMap<InternalSccDecomposition>>;

/// `init`
#[derive(Debug, Clone)]
pub enum Init {
    /// shared, never copied (OCaml shares the compil)
    Compil(std::rc::Rc<ParsingCompil>),
    Files(Vec<String>),
}

/// `state` (the fields of the ported phases)
#[derive(Clone)]
pub struct State {
    pub parameters: Parameters,
    pub log_info: LogInfo,
    // shared (OCaml shares these values; a deep copy per access costs time)
    pub handler: Option<std::rc::Rc<KappaHandler>>,
    pub init: Init,
    pub compilation: Option<std::rc::Rc<ParsingCompil>>,
    pub refined_compilation: Option<std::rc::Rc<CkCompil>>,
    pub c_compil: Option<std::rc::Rc<Compil>>,
    pub internal_contact_map: AccuracyMap<InternalContactMap>,
    pub internal_scc_decomposition: InternalSccDecompositionMap,
    pub errors: Errors,
    // Phase 8b
    pub quark_map: Option<std::rc::Rc<crate::frontend::quark_type::Quarks>>,
    pub internal_influence_map: AccuracyMap<std::rc::Rc<InternalInfluenceMap>>,
    pub ode_flow: Option<std::rc::Rc<crate::flow::ode_fragmentation_type::OdeFrag>>,
    pub ctmc_flow: Option<std::rc::Rc<crate::reachability_analysis::stochastic_classes::Flow>>,
    // Phase 8c
    /// `bdu_handler`
    pub bdu_handler: kappa_mvbdu::boolean_mvbdu::Handler,
    /// `reachability_state`: the analyzer (`kappa_reachability::analyzer::Analyzer`
    /// in an `Rc<RefCell<_>>`)
    pub reachability_state: Option<std::rc::Rc<dyn std::any::Any>>,
    pub dead_rules: Option<crate::public_data::DeadRules>,
    pub conditionally_dead_rules: Option<crate::public_data::RuleDeadnessConditions>,
    pub dead_agents: Option<crate::public_data::DeadAgents>,
    pub conditionally_dead_agents: Option<crate::public_data::AgentDeadnessConditions>,
    pub internal_constraints_list: Option<InternalConstraintsList>,
    pub constraints_list: Option<ConstraintsList>,
    pub separating_transitions: Option<crate::public_data::SeparatingTransitions>,
    pub transition_system_length: Option<Vec<i64>>,
    pub scc_decomposition: AccuracyMap<AccuracyMap<crate::public_data::Scc>>,
    // Phase 8d (the API views: `Export_to_json`, `Kasa_mpi`)
    /// `contact_map`: the public contact maps
    pub contact_map: AccuracyMap<crate::public_data_json::ContactMap>,
    /// `influence_map`: the public influence maps
    pub influence_map: AccuracyMap<crate::public_data::InfluenceMap>,
    pub bidirectional_influence_map: AccuracyMap<std::rc::Rc<BidirectionalInfluenceMap>>,
    pub pos_of_rules_and_vars: Option<crate::public_data_json::PosOfRulesAndVars>,
    // Phase 8d (the symmetries, fork S)
    /// `env`: the KaSim compilation of the model (`Model.t option option`)
    pub env: Option<Option<std::rc::Rc<kappa_terms::model::Model>>>,
    /// `contact_map_int` (`Contact_map.t option option`)
    pub contact_map_int: Option<Option<std::rc::Rc<kappa_terms::contact_map::ContactMap>>>,
    /// `init_state`: the initial states of the KaSim compilation
    pub init_state: Option<std::rc::Rc<Vec<kappa_grammar::eval::Init>>>,
    /// `symmetric_sites` (a `kappa_symmetries::symmetries::SymmetriesT`
    /// option, per accuracy)
    pub symmetric_sites: AccuracyMap<Option<std::rc::Rc<dyn std::any::Any>>>,
}

/// `create_state ?errors parameters init` (the mvbdu handler is created
/// in Phase 8c)
pub fn create_state(errors: Option<Errors>, parameters: Parameters, init: Init) -> State {
    let error = errors.unwrap_or_else(empty_exceptions_caught_and_uncaught);
    let (error, handler_bdu) = if kappa_mvbdu::mvbdu_wrapper::mvbdu::is_init() {
        kappa_mvbdu::mvbdu_wrapper::mvbdu::get_handler(&parameters, error)
    } else {
        kappa_mvbdu::mvbdu_wrapper::mvbdu::init(&parameters, error)
    };
    State {
        bdu_handler: handler_bdu,
        parameters,
        log_info: story_profiling::init_log_info(),
        handler: None,
        init,
        compilation: None,
        refined_compilation: None,
        c_compil: None,
        internal_contact_map: AccuracyMap::empty(),
        internal_scc_decomposition: AccuracyMap::empty(),
        errors: error,
        quark_map: None,
        internal_influence_map: AccuracyMap::empty(),
        ode_flow: None,
        ctmc_flow: None,
        reachability_state: None,
        dead_rules: None,
        conditionally_dead_rules: None,
        dead_agents: None,
        conditionally_dead_agents: None,
        internal_constraints_list: None,
        constraints_list: None,
        separating_transitions: None,
        transition_system_length: None,
        scc_decomposition: AccuracyMap::empty(),
        contact_map: AccuracyMap::empty(),
        influence_map: AccuracyMap::empty(),
        bidirectional_influence_map: AccuracyMap::empty(),
        pos_of_rules_and_vars: None,
        env: None,
        contact_map_int: None,
        init_state: None,
        symmetric_sites: AccuracyMap::empty(),
    }
}

/// `do_event_gen` with `StoryStats.add_event`
pub fn add_event(phase: StepKind, state: State) -> State {
    let State {
        parameters,
        errors,
        log_info,
        ..
    } = &state;
    let (errors, log_info) =
        story_profiling::add_event(parameters, errors.clone(), phase, None, log_info.clone());
    State {
        errors,
        log_info,
        ..state
    }
}

/// `do_event_gen` with `StoryStats.close_event`
pub fn close_event(phase: StepKind, state: State) -> State {
    let State {
        parameters,
        errors,
        log_info,
        ..
    } = &state;
    let (errors, log_info) =
        story_profiling::close_event(parameters, errors.clone(), phase, None, log_info.clone());
    State {
        errors,
        log_info,
        ..state
    }
}

/// `get_internal_contact_map accuracy state`
pub fn get_internal_contact_map(level: AccuracyLevel, state: &State) -> Option<InternalContactMap> {
    state.internal_contact_map.find_option(&level).cloned()
}

/// `set_internal_contact_map accuracy map state`
pub fn set_internal_contact_map(
    level: AccuracyLevel,
    map: InternalContactMap,
    state: State,
) -> State {
    let internal_contact_map = state.internal_contact_map.add(level, map);
    State {
        internal_contact_map,
        ..state
    }
}

// ---------------------------------------------------------------------------
// Phase 8b: influence map and flow

/// `internal_influence_map`: the nodes (flattened rule ids: rules, then
/// variables), the wake-up (positive) and the inhibition (negative) maps
pub type InternalInfluenceMap = (
    Vec<crate::frontend::ckappa_sig::CRuleId>,
    crate::frontend::quark_type::InfluenceMap,
    crate::frontend::quark_type::InfluenceMap,
);

/// `influence_edge`
pub type InfluenceEdge = crate::frontend::influence_labels::LabelSetCouple;

/// `bidirectional_influence_map`: four arrays (one slot per flattened
/// node) of OCaml lists, head first
#[derive(Clone, Debug)]
pub struct BidirectionalInfluenceMap {
    pub positive_influence_fwd: Vec<Vec<(crate::frontend::ckappa_sig::CRuleId, InfluenceEdge)>>,
    pub positive_influence_bwd: Vec<Vec<(crate::frontend::ckappa_sig::CRuleId, InfluenceEdge)>>,
    pub negative_influence_fwd: Vec<Vec<(crate::frontend::ckappa_sig::CRuleId, InfluenceEdge)>>,
    pub negative_influence_bwd: Vec<Vec<(crate::frontend::ckappa_sig::CRuleId, InfluenceEdge)>>,
}

/// `distance`
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Distance {
    pub fwd: i64,
    pub bwd: i64,
    pub total: i64,
}

/// `local_influence_map_blackboard` (OCaml arrays, mutated in place by
/// `Local_influence_map.explore_influence_map`)
#[derive(Clone, Debug)]
pub struct LocalInfluenceMapBlackboard {
    pub blackboard_distance: Vec<Option<Distance>>,
    pub blackboard_is_done: Vec<bool>,
    pub blackboard_to_be_explored: Vec<bool>,
}

// ---------------------------------------------------------------------------
// Phase 8c: reachability results

/// `agent` (agent name, `interface`)
pub type ConstraintAgent = crate::site_graphs::site_graphs::Agent;

/// `constraints_list`
pub type ConstraintsList = crate::public_data::PolyConstraintsList<Vec<ConstraintAgent>>;

/// `internal_constraints_list`
pub type InternalConstraintsList = crate::public_data::PolyConstraintsList<crate::site_graphs::site_graphs::T>;

/// `get_data state`
pub fn get_data(
    state: &State,
) -> (
    Option<&std::rc::Rc<KappaHandler>>,
    Option<&crate::public_data::DeadRules>,
    Option<&crate::public_data::SeparatingTransitions>,
    Option<&Vec<i64>>,
) {
    (
        state.handler.as_ref(),
        state.dead_rules.as_ref(),
        state.separating_transitions.as_ref(),
        state.transition_system_length.as_ref(),
    )
}

pub fn get_internal_constraints_list(state: &State) -> Option<&InternalConstraintsList> {
    state.internal_constraints_list.as_ref()
}
pub fn set_internal_constraints_list(l: InternalConstraintsList, state: State) -> State {
    State {
        internal_constraints_list: Some(l),
        ..state
    }
}
pub fn get_constraints_list(state: &State) -> Option<&ConstraintsList> {
    state.constraints_list.as_ref()
}
pub fn set_constraints_list(l: ConstraintsList, state: State) -> State {
    State {
        constraints_list: Some(l),
        ..state
    }
}
pub fn get_dead_rules(state: &State) -> Option<&crate::public_data::DeadRules> {
    state.dead_rules.as_ref()
}
pub fn set_dead_rules(l: crate::public_data::DeadRules, state: State) -> State {
    State {
        dead_rules: Some(l),
        ..state
    }
}
pub fn set_conditionally_dead_rules(l: crate::public_data::RuleDeadnessConditions, state: State) -> State {
    State {
        conditionally_dead_rules: Some(l),
        ..state
    }
}
pub fn set_dead_agents(l: crate::public_data::DeadAgents, state: State) -> State {
    State {
        dead_agents: Some(l),
        ..state
    }
}
pub fn set_conditionally_dead_agents(l: crate::public_data::AgentDeadnessConditions, state: State) -> State {
    State {
        conditionally_dead_agents: Some(l),
        ..state
    }
}
pub fn get_separating_transitions(state: &State) -> Option<&crate::public_data::SeparatingTransitions> {
    state.separating_transitions.as_ref()
}
pub fn set_separating_transitions(l: crate::public_data::SeparatingTransitions, state: State) -> State {
    State {
        separating_transitions: Some(l),
        ..state
    }
}
pub fn set_transition_system_length(l: Vec<i64>, state: State) -> State {
    State {
        transition_system_length: Some(l),
        ..state
    }
}
/// `add_dead_rule`-like helpers are in the domains (they use the setters)
pub fn get_transition_system_length(state: &State) -> Option<&Vec<i64>> {
    state.transition_system_length.as_ref()
}

/// `info_to_rule (s1, loc, direction, s2, _guard, id)`
pub fn info_to_rule(info: crate::frontend::handler::Info) -> crate::public_data::Rule {
    let (s1, loc, direction, s2, _guard, id) = info;
    crate::public_data::Rule {
        rule_id: id,
        rule_position: loc,
        rule_label: s1,
        rule_ast: s2,
        rule_direction: direction,
        rule_hidden: false,
    }
}

/// `info_to_agent (agent_name, pos, agent_id)`
pub fn info_to_agent(
    info: (String, Vec<kappa_ds::loc::Loc>, crate::frontend::ckappa_sig::CAgentName),
) -> crate::public_data::AgentKind {
    let (agent_name, pos, agent_id) = info;
    crate::public_data::AgentKind {
        agent_id,
        agent_ast: agent_name,
        agent_position: pos,
    }
}

pub fn get_bdu_handler(state: &State) -> &kappa_mvbdu::boolean_mvbdu::Handler {
    &state.bdu_handler
}
pub fn set_bdu_handler(bdu_handler: kappa_mvbdu::boolean_mvbdu::Handler, state: State) -> State {
    State { bdu_handler, ..state }
}
