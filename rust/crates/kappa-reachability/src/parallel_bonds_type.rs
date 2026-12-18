//! Port of core/KaSa_rep/reachability_analysis/parallel_bonds_type.ml:
//! the tuples of the parallel bonds domain, their maps and sets, the
//! "first variable" of the parallel-bond mvbdus and the printers of the
//! constraints (Phase 8c, fork V).
//!
//! The OCaml sets and maps are `SetMap.Make` on tuples of ints with the
//! polymorphic `compare`: Rust tuples of `i64` have the same order.

use crate::usual_domains::FlatLattice;
use crate::v_mvbdu::{self as vb, Mvbdu, MvbduHandler};
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_kasa::frontend::cckappa_sig::KappaHandler;
use kappa_kasa::frontend::ckappa_sig::{
    string_of_agent_id, CAgentId, CAgentName, CSiteName, CState, DUMMY_MVBDU_VAR,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::loggers::{fprintf, print_newline};
use kappa_params::exception::check_point;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_backend_mode, get_dump_reachability_analysis_diff, get_logger, get_prefix};
use kappa_params::remanent_parameters_sig::{Parameters, ReachabilityOutput};
use kappa_toolset::map_wrapper::{map, set};
use ocaml_compat::format::Arg;

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/parallel_bonds_type.ml";

/// `agent_site`
pub type AgentSite = (CAgentName, CSiteName, CState);
/// `agent_id_site`
pub type AgentIdSite = (CAgentId, CAgentName, CSiteName, CState);
/// `agent_two_sites`
pub type AgentTwoSites = (CAgentName, CSiteName, CSiteName, CState, CState);
/// `agent_id_two_sites`
pub type AgentIdTwoSites = (CAgentId, CAgentName, CSiteName, CSiteName, CState, CState);

/// `PairAgentsSiteState_map_and_set` keys
pub type PairAgentsSiteState = (AgentIdSite, AgentIdSite);
/// `PairAgentsSitesStates_map_and_set` keys
pub type PairAgentsSitesStates = (CAgentId, (AgentTwoSites, AgentTwoSites));
/// `PairAgentSitesStates_map_and_set` keys
pub type PairAgentSitesStates = (AgentTwoSites, AgentTwoSites);
/// `PairAgentSite_map_and_set` keys
pub type PairAgentSite = ((CAgentName, CSiteName), (CAgentName, CSiteName), (CAgentName, CSiteName), (CAgentName, CSiteName));
/// `AgentSite_map_and_set` keys
pub type AgentSiteKey = (CAgentName, CSiteName);

/// The first variable of the mvbdu represents the question "if there is a
/// bond, is it parallel?"
pub const FIRST_VARIABLE: i64 = DUMMY_MVBDU_VAR;

/// `convert_tuple`
pub fn convert_tuple(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    tuple: &PairAgentSitesStates,
) -> (Errors, (String, String, String, String, String, String)) {
    let ((agent, site, site1, _, _), (agent2, site2, site3, _, _)) = *tuple;
    let (error, site_s) = handler::string_of_site_contact_map(parameters, error, kappa_handler, agent, site);
    let (error, site1_s) = handler::string_of_site_contact_map(parameters, error, kappa_handler, agent, site1);
    let (error, agent_s) = handler::translate_agent_gen(
        Some((FILE, 149)),
        None,
        "unknown agent type",
        parameters,
        error,
        kappa_handler,
        agent,
    );
    let (error, site2_s) = handler::string_of_site_contact_map(parameters, error, kappa_handler, agent2, site2);
    let (error, site3_s) = handler::string_of_site_contact_map(parameters, error, kappa_handler, agent2, site3);
    let (error, agent2_s) = handler::translate_agent_gen(
        Some((FILE, 161)),
        None,
        "unknown agent type",
        parameters,
        error,
        kappa_handler,
        agent2,
    );
    (error, (agent_s, site_s, site1_s, agent2_s, site2_s, site3_s))
}

/// `convert_refined_tuple`
pub fn convert_refined_tuple(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    tuple: &PairAgentsSitesStates,
) -> (Errors, (String, String, String, String, String, String, String)) {
    let (error, (a, b, c, d, e, f)) = convert_tuple(parameters, error, kappa_handler, &tuple.1);
    (error, (string_of_agent_id(tuple.0), a, b, c, d, e, f))
}

/// `cons_opt`
pub fn cons_opt<A>(a: Option<A>, mut l: Vec<A>) -> Vec<A> {
    if let Some(a) = a {
        l.insert(0, a);
    }
    l
}

/// `add_first_variable_to_mvbdu`
pub fn add_first_variable_to_mvbdu(
    parameters: &Parameters,
    bdu_handler: MvbduHandler,
    error: Errors,
    b: bool,
    mvbdu: &Mvbdu,
) -> (Errors, MvbduHandler, Mvbdu) {
    let pair_list = [(FIRST_VARIABLE, b as i64)];
    let (error, bdu_handler, is_parallel_bond_mvbdu) =
        vb::mvbdu_of_association_list(parameters, bdu_handler, error, &pair_list);
    vb::mvbdu_and_for_guards(parameters, bdu_handler, error, mvbdu, &is_parallel_bond_mvbdu)
}

/// `add_parallel_bond_lattice_variable_to_mvbdu`
pub fn add_parallel_bond_lattice_variable_to_mvbdu(
    parameters: &Parameters,
    bdu_handler: MvbduHandler,
    error: Errors,
    value: &FlatLattice<bool>,
    mvbdu: &Mvbdu,
) -> (Errors, MvbduHandler, Mvbdu) {
    match value {
        FlatLattice::Val(b) => add_first_variable_to_mvbdu(parameters, bdu_handler, error, *b, mvbdu),
        FlatLattice::Any => (error, bdu_handler, mvbdu.clone()),
        FlatLattice::Undefined => vb::mvbdu_false(parameters, bdu_handler, error),
    }
}

/// `mvbdu_project_abstract_away_first_variable`
pub fn mvbdu_project_abstract_away_first_variable(
    parameters: &Parameters,
    bdu_handler: MvbduHandler,
    error: Errors,
    mvbdu: &Mvbdu,
) -> (Errors, MvbduHandler, Mvbdu) {
    let (error, bdu_handler, variable_list) =
        vb::build_variables_list(parameters, bdu_handler, error, &[FIRST_VARIABLE]);
    vb::mvbdu_project_abstract_away(parameters, bdu_handler, error, mvbdu, &variable_list)
}

/// the result of `compute_mvbdus_and_parallel_constraints`
pub struct ParallelConstraints {
    pub parallel_bond_mvbdu: Mvbdu,
    pub non_parallel_bond_mvbdu: Mvbdu,
    pub depends_on_parameters: bool,
    pub parallel_is_true: bool,
    pub non_parallel_is_true: bool,
    pub parallel_is_false: bool,
    pub non_parallel_is_false: bool,
}

/// `compute_mvbdus_and_parallel_constraints`
pub fn compute_mvbdus_and_parallel_constraints(
    parameters: &Parameters,
    bdu_handler: MvbduHandler,
    error: Errors,
    mvbdu: &Mvbdu,
    restriction_bdu: &Mvbdu,
) -> (Errors, MvbduHandler, ParallelConstraints) {
    let (error, h, parallel_bond_mvbdu) = add_first_variable_to_mvbdu(parameters, bdu_handler, error, true, mvbdu);
    let (error, h, non_parallel_bond_mvbdu) = add_first_variable_to_mvbdu(parameters, h, error, false, mvbdu);
    let (error, h, parallel_bond_mvbdu) =
        mvbdu_project_abstract_away_first_variable(parameters, h, error, &parallel_bond_mvbdu);
    let (error, h, non_parallel_bond_mvbdu) =
        mvbdu_project_abstract_away_first_variable(parameters, h, error, &non_parallel_bond_mvbdu);
    let (error, h, parallel_is_true) =
        vb::mvbdu_is_true_for_guards(parameters, h, error, &parallel_bond_mvbdu, restriction_bdu);
    let (error, h, parallel_is_false) = vb::mvbdu_is_false_for_guards(parameters, h, error, &parallel_bond_mvbdu);
    let (error, h, non_parallel_is_true) =
        vb::mvbdu_is_true_for_guards(parameters, h, error, &non_parallel_bond_mvbdu, restriction_bdu);
    let (error, h, non_parallel_is_false) =
        vb::mvbdu_is_false_for_guards(parameters, h, error, &non_parallel_bond_mvbdu);
    let depends_on_parameters =
        !((parallel_is_true || parallel_is_false) && (non_parallel_is_true || non_parallel_is_false));
    (
        error,
        h,
        ParallelConstraints {
            parallel_bond_mvbdu,
            non_parallel_bond_mvbdu,
            depends_on_parameters,
            parallel_is_true,
            non_parallel_is_true,
            parallel_is_false,
            non_parallel_is_false,
        },
    )
}

/// the strings of a tuple, as `convert_tuple` returns them
pub struct TupleStrings {
    pub agent: String,
    pub site: String,
    pub site1: String,
    pub agent2: String,
    pub site2: String,
    pub site3: String,
}

/// `print_without_formula`
#[allow(clippy::too_many_arguments)]
pub fn print_without_formula(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    list_site_graph: &[sg::T],
    site_graph: &sg::T,
    t_precondition: &sg::T,
    prefix: &str,
    verbose: bool,
    s: &TupleStrings,
    modalite: &str,
    sites_adjectve: &str,
) -> Errors {
    let log = get_logger(parameters);
    let error = match get_backend_mode(parameters) {
        ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {
            let error = if verbose {
                let error = sg::print(log, parameters, error, t_precondition);
                fprintf(log, " => ", &mut []);
                error
            } else {
                fprintf(log, "%s", &mut [Arg::s(prefix)]);
                error
            };
            sg::print_list(log, parameters, error, kappa_handler, list_site_graph)
        }
        ReachabilityOutput::NaturalLanguage => {
            if verbose {
                fprintf(
                    log,
                    "%sWhen the agent %s has its site %s bound to the site %s of a %s, and its site %s bound to the site %s of a %s, then both instances of %s %s %s.",
                    &mut [
                        Arg::s(prefix),
                        Arg::s(&s.agent),
                        Arg::s(&s.site),
                        Arg::s(&s.site2),
                        Arg::s(&s.agent2),
                        Arg::s(&s.site1),
                        Arg::s(&s.site3),
                        Arg::s(&s.agent2),
                        Arg::s(&s.agent2),
                        Arg::s(modalite),
                        Arg::s(sites_adjectve),
                    ],
                );
                error
            } else {
                fprintf(log, "%s", &mut [Arg::s(prefix)]);
                sg::print(log, parameters, error, site_graph)
            }
        }
    };
    print_newline(log);
    error
}

/// `print_with_formula`
#[allow(clippy::too_many_arguments)]
pub fn print_with_formula(
    parameters: &Parameters,
    bdu_handler: MvbduHandler,
    error: Errors,
    kappa_handler: &KappaHandler,
    mvbdu: &Mvbdu,
    list_site_graph: &[sg::T],
    site_graph: &sg::T,
    prefix: &str,
    verbose: bool,
    s: &TupleStrings,
    sites_adjectve: &str,
) -> (Errors, MvbduHandler) {
    let log = get_logger(parameters);
    let (error, handler) = match get_backend_mode(parameters) {
        ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {
            let error = sg::print_list(log, parameters, error, kappa_handler, list_site_graph);
            fprintf(log, " => ", &mut []);
            vb::print_guard_mvbdu(parameters, error, kappa_handler, bdu_handler, mvbdu)
        }
        ReachabilityOutput::NaturalLanguage => {
            if verbose {
                fprintf(
                    log,
                    "%sThe agent %s can have its site %s bound to the site %s of a %s, and its site %s bound to the site %s of %s %s, only if: ",
                    &mut [
                        Arg::s(prefix),
                        Arg::s(&s.agent),
                        Arg::s(&s.site),
                        Arg::s(&s.site2),
                        Arg::s(&s.agent2),
                        Arg::s(&s.site1),
                        Arg::s(&s.site3),
                        Arg::s(sites_adjectve),
                        Arg::s(&s.agent2),
                    ],
                );
                vb::print_guard_mvbdu(parameters, error, kappa_handler, bdu_handler, mvbdu)
            } else {
                let error = sg::print(log, parameters, error, site_graph);
                fprintf(log, " only if ", &mut []);
                vb::print_guard_mvbdu(parameters, error, kappa_handler, bdu_handler, mvbdu)
            }
        }
    };
    print_newline(log);
    (error, handler)
}

/// `print_any_bond`
#[allow(clippy::too_many_arguments)]
pub fn print_any_bond(
    parameters: &Parameters,
    error: Errors,
    prefix: &str,
    dump_any: bool,
    verbose: bool,
    s: &TupleStrings,
    t_same: &sg::T,
    t_distinct: &sg::T,
) -> Errors {
    let log = get_logger(parameters);
    let error = if dump_any {
        if verbose {
            match get_backend_mode(parameters) {
                ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {}
                ReachabilityOutput::NaturalLanguage => fprintf(
                    log,
                    "%sWhen the agent %s has its site %s bound to the site %s of a %s, and its site %s bound to the site %s of a %s, then both instances of %s may be  different or not.",
                    &mut [
                        Arg::s(prefix),
                        Arg::s(&s.agent),
                        Arg::s(&s.site),
                        Arg::s(&s.site2),
                        Arg::s(&s.agent2),
                        Arg::s(&s.site1),
                        Arg::s(&s.site3),
                        Arg::s(&s.agent2),
                        Arg::s(&s.agent2),
                    ],
                ),
            }
            error
        } else {
            let error = sg::print(log, parameters, error, t_same);
            print_newline(log);
            sg::print(log, parameters, error, t_distinct)
        }
    } else {
        error
    };
    print_newline(log);
    error
}

/// the site graphs of a tuple (shared by `print_parallel_constraint` and
/// `Parallel_bonds.export`)
pub struct TupleGraphs {
    pub t_precondition: sg::T,
    pub t_same: sg::T,
    pub t_distinct: sg::T,
    pub list_same: Vec<sg::T>,
    pub list_distinct: Vec<sg::T>,
}

/// the site-graph construction common to `print_parallel_constraint` and
/// `Parallel_bonds.export` (same calls in the same order)
pub fn build_tuple_graphs(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    tuple: &PairAgentSitesStates,
) -> (Errors, TupleGraphs) {
    let ((agent, site, site1, _, _), (agent2, site2, site3, _, _)) = *tuple;
    let t_precondition = sg::empty();
    let (error, agent_id, t_precondition) = sg::add_agent(parameters, error, kappa_handler, agent, &t_precondition);
    let (error, t_precondition) =
        sg::add_bond_type(parameters, error, kappa_handler, agent_id, site, agent2, site2, &t_precondition);
    let (error, t_precondition) =
        sg::add_bond_type(parameters, error, kappa_handler, agent_id, site1, agent2, site3, &t_precondition);
    let (error, t_same_self) = if agent == agent2 && site != site2 && site1 != site3 {
        let (error, t) = sg::add_bond(parameters, error, kappa_handler, agent_id, site, agent_id, site2, &t_precondition);
        (error, Some(t))
    } else {
        (error, None)
    };
    let (error, agent_id2, t_same) = sg::add_agent(parameters, error, kappa_handler, agent2, &t_precondition);
    let (error, t_distinct_self1) = if agent == agent2 && site != site2 && site != site1 && site1 != site2 {
        let (error, t) = sg::add_bond(parameters, error, kappa_handler, agent_id, site1, agent_id2, site3, &t_same);
        let (error, t) = sg::add_bond(parameters, error, kappa_handler, agent_id, site, agent_id, site2, &t);
        (error, Some(t))
    } else {
        (error, None)
    };
    let (error, t_same) = sg::add_bond(parameters, error, kappa_handler, agent_id, site, agent_id2, site2, &t_same);
    let (error, t_distinct_self2) = if agent == agent2 && site1 != site3 && site1 != site && site != site3 {
        let (error, t) = sg::add_bond(parameters, error, kappa_handler, agent_id, site1, agent_id, site3, &t_same);
        (error, Some(t))
    } else {
        (error, None)
    };
    let (error, agent_id3, t_distinct) = sg::add_agent(parameters, error, kappa_handler, agent2, &t_same);
    let (error, t_distinct) =
        sg::add_bond(parameters, error, kappa_handler, agent_id, site1, agent_id3, site3, &t_distinct);
    let (error, t_same) = sg::add_bond(parameters, error, kappa_handler, agent_id, site1, agent_id2, site3, &t_same);
    let list_same = cons_opt(Some(t_same.clone()), cons_opt(t_same_self, Vec::new()));
    let list_distinct = cons_opt(
        Some(t_distinct.clone()),
        cons_opt(t_distinct_self1, cons_opt(t_distinct_self2, Vec::new())),
    );
    (
        error,
        TupleGraphs {
            t_precondition,
            t_same,
            t_distinct,
            list_same,
            list_distinct,
        },
    )
}

/// `print_parallel_constraint ?verbose ?sparse ?final_resul ?dump_any`
#[allow(clippy::too_many_arguments)]
pub fn print_parallel_constraint(
    verbose: bool,
    sparse: bool,
    final_result: bool,
    dump_any: bool,
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    tuple: &PairAgentSitesStates,
    value: &Mvbdu,
    bdu_handler: MvbduHandler,
    restriction_bdu: &Mvbdu,
) -> (Errors, MvbduHandler) {
    let modalite = if final_result { "are necessarily" } else { "may be" };
    let prefix = get_prefix(parameters).to_string();
    let (error, (agent, site, site1, agent2, site2, site3)) = convert_tuple(parameters, error, kappa_handler, tuple);
    let s = TupleStrings {
        agent,
        site,
        site1,
        agent2,
        site2,
        site3,
    };
    let ((_, site_, site1_, _, _), _) = *tuple;
    let (error, g) = build_tuple_graphs(parameters, error, kappa_handler, tuple);
    if sparse && site_ > site1_ {
        return (error, bdu_handler);
    }
    let (error, bdu_handler, c) =
        compute_mvbdus_and_parallel_constraints(parameters, bdu_handler, error, value, restriction_bdu);
    // printing for which values of the guards all double bonds are parallel
    let (error, bdu_handler) = if c.depends_on_parameters {
        if !c.parallel_is_true {
            print_with_formula(
                parameters,
                bdu_handler,
                error,
                kappa_handler,
                &c.parallel_bond_mvbdu,
                &g.list_same,
                &g.t_same,
                &prefix,
                verbose,
                &s,
                "the same",
            )
        } else {
            (error, bdu_handler)
        }
    } else {
        let error = if c.parallel_is_true && c.non_parallel_is_false {
            print_without_formula(
                parameters,
                error,
                kappa_handler,
                &g.list_same,
                &g.t_same,
                &g.t_precondition,
                &prefix,
                verbose,
                &s,
                modalite,
                "the same",
            )
        } else {
            error
        };
        (error, bdu_handler)
    };
    // for which values of the guards all double bonds are non-parallel
    let (error, bdu_handler) = if c.depends_on_parameters {
        if !c.non_parallel_is_true {
            print_with_formula(
                parameters,
                bdu_handler,
                error,
                kappa_handler,
                &c.non_parallel_bond_mvbdu,
                &g.list_distinct,
                &g.t_distinct,
                &prefix,
                verbose,
                &s,
                "a different",
            )
        } else {
            (error, bdu_handler)
        }
    } else {
        let error = if c.parallel_is_false && c.non_parallel_is_true {
            print_without_formula(
                parameters,
                error,
                kappa_handler,
                &g.list_distinct,
                &g.t_distinct,
                &g.t_precondition,
                &prefix,
                verbose,
                &s,
                modalite,
                "different",
            )
        } else {
            error
        };
        (error, bdu_handler)
    };
    let error = if c.depends_on_parameters {
        error
    } else if c.parallel_is_true && c.non_parallel_is_true {
        print_any_bond(parameters, error, &prefix, dump_any, verbose, &s, &g.t_same, &g.t_distinct)
    } else {
        error
    };
    (error, bdu_handler)
}

/// `add_value_lattice`
pub fn add_value_lattice(
    parameters: &Parameters,
    error: Errors,
    x: &PairAgentSitesStates,
    value: &FlatLattice<bool>,
    store_result: Map<PairAgentSitesStates, FlatLattice<bool>>,
) -> (Errors, Map<PairAgentSitesStates, FlatLattice<bool>>) {
    let (error, old_value) = match map::find_option_without_logs(parameters, error, x, &store_result) {
        (error, None) => (error, FlatLattice::Undefined),
        (error, Some(v)) => (error, v),
    };
    let new_value = crate::usual_domains::lub(&old_value, value);
    if new_value == old_value {
        (error, store_result)
    } else {
        map::add_or_overwrite(parameters, error, *x, new_value, &store_result)
    }
}

/// `add_value_mvbdu`
pub fn add_value_mvbdu(
    parameters: &Parameters,
    error: Errors,
    x: &PairAgentSitesStates,
    bdu_handler: MvbduHandler,
    store_result: Map<PairAgentSitesStates, Mvbdu>,
    mvbdu: &Mvbdu,
    restriction_mvbdu: &Mvbdu,
) -> (Errors, (MvbduHandler, Map<PairAgentSitesStates, Mvbdu>)) {
    let (error, bdu_handler, mvbdu_false) = vb::mvbdu_false(parameters, bdu_handler, error);
    let (error, old_mvbdu) = match map::find_option_without_logs(parameters, error, x, &store_result) {
        (error, None) => (error, mvbdu_false),
        (error, Some(m)) => (error, m),
    };
    let (error, bdu_handler, new_mvbdu) =
        vb::mvbdu_or_for_guards(parameters, bdu_handler, error, &old_mvbdu, mvbdu, restriction_mvbdu);
    let (error, store_result) = map::add_or_overwrite(parameters, error, *x, new_mvbdu, &store_result);
    (error, (bdu_handler, store_result))
}

/// `add_value_bool`
#[allow(clippy::too_many_arguments)]
pub fn add_value_bool(
    parameters: &Parameters,
    error: Errors,
    x: &PairAgentSitesStates,
    bdu_handler: MvbduHandler,
    b: bool,
    store_result: Map<PairAgentSitesStates, Mvbdu>,
    mvbdu: &Mvbdu,
    restriction_mvbdu: &Mvbdu,
) -> (Errors, (MvbduHandler, Map<PairAgentSitesStates, Mvbdu>)) {
    let (error, bdu_handler, mvbdu_refined) = add_first_variable_to_mvbdu(parameters, bdu_handler, error, b, mvbdu);
    add_value_mvbdu(parameters, error, x, bdu_handler, store_result, &mvbdu_refined, restriction_mvbdu)
}

/// `add_value_and_event`
#[allow(clippy::too_many_arguments)]
pub fn add_value_and_event(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    x: &PairAgentSitesStates,
    value: &FlatLattice<bool>,
    store_set: Set<PairAgentSite>,
    store_result: Map<PairAgentSitesStates, Mvbdu>,
    guard_mvbdu: &Mvbdu,
    bdu_handler: MvbduHandler,
    restriction_mvbdu: &Mvbdu,
) -> (Errors, (MvbduHandler, Set<PairAgentSite>, Map<PairAgentSitesStates, Mvbdu>)) {
    let (error, bdu_handler, value_mvbdu) =
        add_parallel_bond_lattice_variable_to_mvbdu(parameters, bdu_handler, error, value, guard_mvbdu);
    let (error, bdu_handler, mvbdu_false) = vb::mvbdu_false(parameters, bdu_handler, error);
    let (error, old_value) = match map::find_option_without_logs(parameters, error, x, &store_result) {
        (error, None) => (error, mvbdu_false),
        (error, Some(v)) => (error, v),
    };
    let proj = |a: &AgentTwoSites| (a.0, a.1);
    let proj2 = |a: &AgentTwoSites| (a.0, a.2);
    let pair = |(x, y): &PairAgentSitesStates| (proj(x), proj2(x), proj(y), proj2(y));
    let (error, bdu_handler, new_value) =
        vb::mvbdu_or_for_guards(parameters, bdu_handler, error, &old_value, &value_mvbdu, restriction_mvbdu);
    if vb::equal(&new_value, &old_value) {
        (error, (bdu_handler, store_set, store_result))
    } else {
        let (error, bdu_handler) = if get_dump_reachability_analysis_diff(parameters) {
            print_parallel_constraint(
                false,
                false,
                false,
                true,
                parameters,
                error,
                kappa_handler,
                x,
                &value_mvbdu,
                bdu_handler,
                restriction_mvbdu,
            )
        } else {
            (error, bdu_handler)
        };
        let (error, store_result) = map::add_or_overwrite(parameters, error, *x, new_value, &store_result);
        let (error2, new_set) = set::add_when_not_in(parameters, error.clone(), pair(x), &store_set);
        let error = check_point(parameters, error, error2, (FILE, 674), "", Exn::Exit);
        (error, (bdu_handler, new_set, store_result))
    }
}

/// `project (_, b, c, d, e, f) = b, c, d, e, f`
pub fn project(a: &AgentIdTwoSites) -> AgentTwoSites {
    (a.1, a.2, a.3, a.4, a.5)
}

/// `get_id`
pub fn get_id(t: &(AgentIdTwoSites, AgentIdTwoSites)) -> CAgentId {
    t.0 .0
}

/// `get_tuple`
pub fn get_tuple(t: &(AgentIdTwoSites, AgentIdTwoSites)) -> PairAgentSitesStates {
    (project(&t.0), project(&t.1))
}

/// `project2 = snd`
pub fn project2(t: &PairAgentsSitesStates) -> PairAgentSitesStates {
    t.1
}

/// `add_value_from_refined_tuple parameters error x`
pub fn add_value_from_refined_tuple(
    parameters: &Parameters,
    error: Errors,
    x: &PairAgentsSitesStates,
    value: &FlatLattice<bool>,
    store_result: Map<PairAgentSitesStates, FlatLattice<bool>>,
) -> (Errors, Map<PairAgentSitesStates, FlatLattice<bool>>) {
    add_value_lattice(parameters, error, &project2(x), value, store_result)
}

/// `swap_sites_in_tuple`
pub fn swap_sites_in_tuple(t: &AgentIdTwoSites) -> AgentIdTwoSites {
    (t.0, t.1, t.3, t.2, t.5, t.4)
}

/// `add_symmetric_tuple_pair f parameters error (x, y) remanent`
pub fn add_symmetric_tuple_pair<R>(
    f: &mut dyn FnMut(&Parameters, Errors, PairAgentsSitesStates, R) -> (Errors, R),
    parameters: &Parameters,
    error: Errors,
    (x, y): &(AgentIdTwoSites, AgentIdTwoSites),
    remanent: R,
) -> (Errors, R) {
    let x2 = swap_sites_in_tuple(x);
    let y2 = swap_sites_in_tuple(y);
    let mut acc = (error, remanent);
    for t in [(*x, *y), (x2, y2)] {
        acc = f(parameters, acc.0, (get_id(&t), get_tuple(&t)), acc.1);
    }
    acc
}
