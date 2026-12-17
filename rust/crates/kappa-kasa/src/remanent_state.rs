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
    Compil(Box<ParsingCompil>),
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
}

/// `create_state ?errors parameters init` (the mvbdu handler is created
/// in Phase 8c)
pub fn create_state(errors: Option<Errors>, parameters: Parameters, init: Init) -> State {
    State {
        parameters,
        log_info: story_profiling::init_log_info(),
        handler: None,
        init,
        compilation: None,
        refined_compilation: None,
        c_compil: None,
        internal_contact_map: AccuracyMap::empty(),
        internal_scc_decomposition: AccuracyMap::empty(),
        errors: errors.unwrap_or_else(empty_exceptions_caught_and_uncaught),
        quark_map: None,
        internal_influence_map: AccuracyMap::empty(),
        ode_flow: None,
        ctmc_flow: None,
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
