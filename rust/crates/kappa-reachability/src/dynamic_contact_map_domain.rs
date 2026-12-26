//! Port of core/KaSa_rep/reachability_analysis/dynamic_contact_map_domain.ml:
//! the contact map discovered during the analysis.

use crate::analyzer_domain_sig::Domain;
use crate::analyzer_headers::{self, GlobalDynamic, GlobalStatic, InitialState};
use crate::common_static;
use crate::communication::{self, Event, Precondition, Prefold};
use crate::usual_domains::FlatLattice;
use kappa_kasa::frontend::cckappa_sig::SiteAddress;
use kappa_kasa::frontend::ckappa_sig::{
    AgentSiteMap, CAgentName, CRuleId, CSiteName, CState, PairAgentSiteStateMap, PairAgentSiteStateSet,
    PairAgentsSiteStateSet, RuleSet, SiteMap, StateMap,
};
use kappa_kasa::ok;
use kappa_logging::lfprintf;
use kappa_logging::loggers;
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_dump_reachability_analysis_wl, get_logger, get_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{QuickNearlyInfImperatif as Q, Storage};
use kappa_toolset::map_wrapper::{map as wmap, proj, set as wset};
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/reachability_analysis/dynamic_contact_map_domain.ml";

pub const LOCAL_TRACE: bool = false;

type Site3 = (CAgentName, CSiteName, CState);

/// `Dynamic_contact_map_domain.Domain`
pub struct DynamicContactMapDomain {
    /// `bonds_to_rules`
    pub bonds_to_rules: PairAgentSiteStateMap<RuleSet>,
    /// `contact_map_dynamic`
    pub contact_map_dynamic: PairAgentSiteStateSet,
    /// `bonds_per_site` (shared with the partner closures of the
    /// preconditions)
    pub bonds_per_site: Rc<AgentSiteMap<StateMap<Site3>>>,
}

fn add_oriented_relation(
    parameter: &Parameters,
    error: Errors,
    r_id: CRuleId,
    site1: Site3,
    site2: Site3,
    map: &PairAgentSiteStateMap<RuleSet>,
) -> (Errors, PairAgentSiteStateMap<RuleSet>) {
    let (error, old_set) = match wmap::find_option_without_logs(parameter, error, &(site1, site2), map) {
        (error, None) => (error, RuleSet::empty()),
        (error, Some(s)) => (error, s),
    };
    let (error, new_set) = wset::add_when_not_in(parameter, error, r_id, &old_set);
    wmap::add_or_overwrite(parameter, error, (site1, site2), new_set, map)
}

fn add_relation(
    parameter: &Parameters,
    error: Errors,
    r_id: CRuleId,
    site1: Site3,
    site2: Site3,
    map: &PairAgentSiteStateMap<RuleSet>,
) -> (Errors, PairAgentSiteStateMap<RuleSet>) {
    let (error, map) = add_oriented_relation(parameter, error, r_id, site1, site2, map);
    add_oriented_relation(parameter, error, r_id, site2, site1, &map)
}

/// `initialize`
pub fn initialize(static_: &GlobalStatic, _dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let parameter = analyzer_headers::get_parameter(static_);
    let bonds_lhs = analyzer_headers::get_bonds_lhs(static_);
    let p = |(_, a, b, c): &(i64, i64, i64, i64)| (*a, *b, *c);
    let (error, bonds_to_rules) = bonds_lhs.fold((error, PairAgentSiteStateMap::empty()), &mut |r_id, set, acc| {
        set.fold(
            |(site1, site2), (error, bonds_to_rules)| add_relation(parameter, error, *r_id, p(site1), p(site2), &bonds_to_rules),
            acc,
        )
    });
    (
        error,
        Box::new(DynamicContactMapDomain {
            bonds_to_rules,
            contact_map_dynamic: PairAgentSiteStateSet::empty(),
            bonds_per_site: Rc::new(AgentSiteMap::empty()),
        }),
        Vec::new(),
    )
}

impl DynamicContactMapDomain {
    fn add_oriented_bond_in_set_of_bonds(&mut self, parameters: &Parameters, error: Errors, (x, y): (Site3, Site3)) -> Errors {
        let (error, s) = wset::add_when_not_in(parameters, error, (x, y), &self.contact_map_dynamic);
        self.contact_map_dynamic = s;
        error
    }

    fn add_oriented_bond_in_map_of_bonds(&mut self, parameters: &Parameters, error: Errors, (x, y): (Site3, Site3)) -> Errors {
        let (agent_type, site_type, state) = x;
        let (error, old_map) =
            match wmap::find_option_without_logs(parameters, error, &(agent_type, site_type), &self.bonds_per_site) {
                (error, None) => (error, StateMap::empty()),
                (error, Some(m)) => (error, m),
            };
        let (error, state_map) = wmap::add_or_overwrite(parameters, error, state, y, &old_map);
        let (error, bonds_per_site) =
            wmap::add_or_overwrite(parameters, error, (agent_type, site_type), state_map, &self.bonds_per_site);
        self.bonds_per_site = Rc::new(bonds_per_site);
        error
    }

    fn add_bond_in_map_of_bonds(&mut self, parameters: &Parameters, error: Errors, (x, y): (Site3, Site3)) -> Errors {
        let error = self.add_oriented_bond_in_map_of_bonds(parameters, error, (x, y));
        self.add_oriented_bond_in_map_of_bonds(parameters, error, (y, x))
    }

    fn add_oriented_bond(&mut self, parameters: &Parameters, error: Errors, bond: (Site3, Site3)) -> Errors {
        let error = self.add_oriented_bond_in_set_of_bonds(parameters, error, bond);
        self.add_oriented_bond_in_map_of_bonds(parameters, error, bond)
    }

    fn collect_bonds_initial(&mut self, parameters: &Parameters, error: Errors, init_state: &InitialState) -> Errors {
        let views = &init_state.e_init_c_mixture.views;
        let (error, ()) = ok(Q::fold(
            parameters,
            error,
            &mut |parameters, error, agent_id, bonds_map: SiteMap<SiteAddress>, ()| {
                Ok((
                    bonds_map.fold(error, &mut |site_type_source, site_add, error| {
                        let (error, pair) = common_static::collect_fingerprint_of_bond(
                            parameters,
                            error,
                            site_add,
                            agent_id,
                            *site_type_source,
                            views,
                        );
                        self.add_oriented_bond(parameters, error, pair)
                    }),
                    (),
                ))
            },
            &init_state.e_init_c_mixture.bonds,
            (),
        ));
        error
    }

    fn collect_events(
        &self,
        static_: &GlobalStatic,
        error: Errors,
        map_diff: &PairAgentSiteStateSet,
        event_list: Vec<Event>,
    ) -> (Errors, Vec<Event>) {
        let parameter = analyzer_headers::get_parameter(static_);
        map_diff.fold(
            |pair, (error, mut event_list): (Errors, Vec<Event>)| {
                let (error, mut event_list) =
                    match wmap::find_option_without_logs(parameter, error, pair, &self.bonds_to_rules) {
                        (error, None) => (error, event_list),
                        (error, Some(r_set)) => {
                            let error = if LOCAL_TRACE || get_dump_reachability_analysis_wl(parameter) {
                                let log = get_logger(parameter);
                                let error = r_set.fold(
                                    |rule_id, error| {
                                        let compiled = analyzer_headers::get_cc_code(static_);
                                        let (error, rule_id_string) = communication::string_of_rule_or_id_in(
                                            FILE, parameter, error, compiled, *rule_id, 285,
                                        );
                                        let tab = "\t\t\t\t";
                                        lfprintf!(
                                            log,
                                            "%s%s(%s) should be investigated ",
                                            get_prefix(parameter),
                                            tab,
                                            rule_id_string
                                        );
                                        loggers::print_newline(log);
                                        error
                                    },
                                    error,
                                );
                                loggers::print_newline(log);
                                error
                            } else {
                                error
                            };
                            r_set.fold(
                                |r_id, ()| {
                                    event_list.insert(0, Event::CheckRule(*r_id));
                                },
                                (),
                            );
                            (error, event_list)
                        }
                    };
                event_list.insert(0, Event::SeeANewBond(*pair));
                (error, event_list)
            },
            (error, event_list),
        )
    }

    /// `proj_bonds_aux`
    fn proj_bonds_aux(parameters: &Parameters, error: Errors, bonds_set: &PairAgentsSiteStateSet) -> (Errors, PairAgentSiteStateSet) {
        let proj1 = |(_, b, c, d): &(i64, i64, i64, i64)| (*b, *c, *d);
        proj::proj_set(&mut |(x, y)| (proj1(x), proj1(y)), parameters, error, bonds_set)
    }
}

impl Domain for DynamicContactMapDomain {
    crate::trivial_domain_methods!(
        complete_wake_up_relation,
        maybe_reachable,
        apply_one_side_effect,
        apply_event_list,
        stabilize,
        export,
        print,
        get_dead_rules,
        get_side_effects,
        as_any
    );

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        species: &InitialState,
    ) -> (Errors, Vec<Event>) {
        let parameter = analyzer_headers::get_parameter(static_);
        let set_before = self.contact_map_dynamic.clone();
        let error = self.collect_bonds_initial(parameter, error, species);
        let (error, set_diff) = wset::minus(parameter, error, &self.contact_map_dynamic, &set_before); // UB-47: minus, the new bonds
        self.collect_events(static_, error, &set_diff, Vec::new())
    }

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = analyzer_headers::get_parameter(static_);
        let bond_lhs = analyzer_headers::get_bonds_lhs(static_);
        let (error, bond_lhs_set) = match wmap::find_option_without_logs(parameters, error, &rule_id, bond_lhs) {
            (error, None) => (error, PairAgentsSiteStateSet::empty()),
            (error, Some(s)) => (error, s),
        };
        let (error, bond_lhs_set) = Self::proj_bonds_aux(parameters, error, &bond_lhs_set);
        if wset::subset(&bond_lhs_set, &self.contact_map_dynamic) {
            let bonds_per_site = self.bonds_per_site.clone();
            let p2 = parameters.clone();
            let partner_map: communication::PartnerMapFn = Rc::new(move |error, agent_type, site_type, state| {
                match wmap::find_option_without_logs(&p2, error, &(agent_type, site_type), &bonds_per_site) {
                    (error, None) => warn(
                        &p2,
                        error,
                        (FILE, 390),
                        "state map bottop is empty",
                        Exn::Exit,
                        FlatLattice::Val((agent_type, site_type, state)),
                    ),
                    (error, Some(statemap)) => match wmap::find_option(&p2, error, &state, &statemap) {
                        (error, None) => (error, FlatLattice::Undefined),
                        (error, Some(tuple)) => (error, FlatLattice::Val(tuple)),
                    },
                }
            });
            let bonds_per_site = self.bonds_per_site.clone();
            let fold: communication::PartnerFoldFn = Rc::new(move |parameters, error, agent_type, site_type| {
                match wmap::find_option_without_logs(parameters, error, &(agent_type, site_type), &bonds_per_site) {
                    (error, None) => (error, FlatLattice::Val(Vec::new())),
                    (error, Some(statemap)) => {
                        let l = statemap.fold(Vec::new(), &mut |k, v, mut l: communication::PartnerList| {
                            l.push((*k, *v));
                            l
                        });
                        (error, FlatLattice::Val(l))
                    }
                }
            });
            let (error, precondition) =
                communication::overwrite_potential_partners_map(parameters, error, precondition, partner_map, Prefold { fold });
            (error, Some(precondition))
        } else {
            (error, None)
        }
    }

    fn apply_rule(
        &mut self,
        static_: &GlobalStatic,
        _dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let parameters = analyzer_headers::get_parameter(static_);
        let contact_map = self.contact_map_dynamic.clone();
        let bond_rhs_map = analyzer_headers::get_bonds_rhs(static_);
        let (error, bond_rhs_set) = match wmap::find_option_without_logs(parameters, error, &rule_id, bond_rhs_map) {
            (error, None) => (error, PairAgentsSiteStateSet::empty()),
            (error, Some(s)) => (error, s),
        };
        let (error, bond_rhs_set) = Self::proj_bonds_aux(parameters, error, &bond_rhs_set);
        let (error2, union) = wset::union(parameters, error.clone(), &contact_map, &bond_rhs_set);
        let error = check_point(parameters, error, error2, (FILE, 457), "", Exn::Exit);
        self.contact_map_dynamic = union;
        let (error2, map_diff) = wset::minus(parameters, error.clone(), &self.contact_map_dynamic, &contact_map); // UB-47: minus, the new bonds
        let error = check_point(parameters, error, error2, (FILE, 467), "", Exn::Exit);
        let error = map_diff.fold(|bond, error| self.add_bond_in_map_of_bonds(parameters, error, *bond), error);
        let (error, event_list) = self.collect_events(static_, error, &map_diff, Vec::new());
        (error, (precondition, event_list))
    }
}
