//! Port of core/KaSa_rep/remanent_state/remanent_state.ml: the state of a
//! KaSa session (the parts the ported phases fill; Phase 8a: the
//! compilation, the handler, the c_compil and the raw contact map).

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
pub type InternalContactMap =
    kappa_ds::map::Map<CAgentName, kappa_ds::map::Map<CSiteName, (Vec<CState>, Vec<(CAgentName, CSiteName)>)>>;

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
    }
}

/// `do_event_gen` with `StoryStats.add_event`
pub fn add_event(phase: StepKind, state: State) -> State {
    let State { parameters, errors, log_info, .. } = &state;
    let (errors, log_info) = story_profiling::add_event(parameters, errors.clone(), phase, None, log_info.clone());
    State { errors, log_info, ..state }
}

/// `do_event_gen` with `StoryStats.close_event`
pub fn close_event(phase: StepKind, state: State) -> State {
    let State { parameters, errors, log_info, .. } = &state;
    let (errors, log_info) = story_profiling::close_event(parameters, errors.clone(), phase, None, log_info.clone());
    State { errors, log_info, ..state }
}

/// `get_internal_contact_map accuracy state`
pub fn get_internal_contact_map(level: AccuracyLevel, state: &State) -> Option<InternalContactMap> {
    state.internal_contact_map.find_option(&level).cloned()
}

/// `set_internal_contact_map accuracy map state`
pub fn set_internal_contact_map(level: AccuracyLevel, map: InternalContactMap, state: State) -> State {
    let internal_contact_map = state.internal_contact_map.add(level, map);
    State { internal_contact_map, ..state }
}
