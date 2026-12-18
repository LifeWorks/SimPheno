//! Port of core/KaSa_rep/reachability_analysis/parallel_bonds_init.ml:
//! parallel bonds in the initial states (Phase 8c, fork V).

use crate::parallel_bonds_static;
use crate::parallel_bonds_type::PairAgentSitesStates;
use crate::v_mvbdu::{self as vb, Mvbdu, MvbduHandler};
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_kasa::frontend::cckappa_sig::{EnrichedInit, KappaHandler};
use kappa_kasa::frontend::handler;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;

/// `collect_parallel_or_not_bonds_init`
#[allow(clippy::too_many_arguments)]
pub fn collect_parallel_or_not_bonds_init(
    parameters: &Parameters,
    kappa_handler: &KappaHandler,
    bdu_handler: MvbduHandler,
    error: Errors,
    tuple_of_interest: &Set<PairAgentSitesStates>,
    init_state: &EnrichedInit,
    store_result: Map<PairAgentSitesStates, Mvbdu>,
    restriction_bdu: &Mvbdu,
) -> (Errors, (MvbduHandler, Map<PairAgentSitesStates, Mvbdu>)) {
    let nsites = handler::get_nsites(kappa_handler);
    let (error, big_store) = parallel_bonds_static::collect_double_bonds_in_pattern(
        parameters,
        error,
        Some(tuple_of_interest),
        &init_state.e_init_c_mixture,
    );
    let (error, bdu_handler, mvbdu_guard) = vb::guard_to_bdu_opt(
        parameters,
        error,
        bdu_handler,
        init_state.e_init_guard.as_ref(),
        restriction_bdu,
        nsites,
    );
    parallel_bonds_static::project_away_ag_id(
        parameters,
        kappa_handler,
        bdu_handler,
        error,
        &big_store,
        store_result,
        &mvbdu_guard,
        restriction_bdu,
    )
}
