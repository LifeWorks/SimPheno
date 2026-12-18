//! Port of core/KaSa_rep/reachability_analysis/agents_domain.ml: for each
//! agent type, the values of the guard parameters for which it has been
//! seen.

use crate::analyzer_domain_sig::Domain;
use crate::analyzer_headers::{self, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::communication::{self, Event, Precondition};
use crate::mvbdu_api as views_bdu;
use crate::mvbdu_api::{Mvbdu, MvbduHandler};
use crate::usual_domains::BotOrNot;
use kappa_kasa::frontend::cckappa_sig::{Agent, Mixture, Rule};
use kappa_kasa::frontend::ckappa_sig::{AgentMap, CAgentName, CRuleId, RuleMap};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_kasa::public_data::AgentKind;
use kappa_kasa::remanent_state::{self, State};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::{catch, check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_dump_reachability_analysis_result, get_dump_reachability_analysis_wl, get_logger, get_prefix,
    update_prefix,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif as Q, Storage};
use kappa_toolset::map_wrapper::map as wmap;

const FILE: &str = "core/KaSa_rep/reachability_analysis/agents_domain.ml";

pub const LOCAL_TRACE: bool = false;

type SeenAgentArray = <NearlyInfImperatif as Storage>::T<Mvbdu>;

/// `Agents_domain.Domain`
pub struct AgentsDomain {
    /// `domain_static_information`
    pub domain_static_information: RuleMap<(BotOrNot<Vec<CAgentName>>, Vec<CAgentName>)>,
    /// `agents_without_interface`
    pub agents_without_interface: AgentMap<Vec<CRuleId>>,
    /// `local_dynamic_information`
    pub local: SeenAgentArray,
}

fn handler_of(dynamic: &GlobalDynamic) -> MvbduHandler {
    analyzer_headers::get_mvbdu_handler(dynamic).clone()
}

fn is_false_mvbdu(parameters: &Parameters, error: Errors, dynamic: &mut GlobalDynamic, mvbdu: &Mvbdu) -> (Errors, bool) {
    let (error, h, b) = views_bdu::mvbdu_is_false_for_guards(parameters, handler_of(dynamic), error, mvbdu);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    (error, b)
}

fn is_true_mvbdu(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    mvbdu: &Mvbdu,
    restriction: &Mvbdu,
) -> (Errors, bool) {
    let (error, h, b) = views_bdu::mvbdu_is_true_for_guards(parameters, handler_of(dynamic), error, mvbdu, restriction);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    (error, b)
}

fn get_state_of_guard_parameters(
    parameters: &Parameters,
    dynamic: &mut GlobalDynamic,
    error: Errors,
    precondition: &Precondition,
) -> (Errors, Mvbdu) {
    let (error, h, m) = communication::get_state_of_guard_parameters(parameters, handler_of(dynamic), error, precondition);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    (error, m)
}

fn update_state_of_guard_parameters(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    precondition: Precondition,
    m: &Mvbdu,
) -> (Errors, Precondition) {
    let (error, h, p) = communication::update_state_of_guard_parameters(parameters, error, handler_of(dynamic), precondition, m);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    (error, p)
}

/// `map_to_list`: the agents of the views, in decreasing id order
fn map_to_list(parameters: &Parameters, error: Errors, map: &<Q as Storage>::T<Agent>) -> (Errors, Vec<Agent>) {
    let (error, mut l) = ok(Q::fold(
        parameters,
        error,
        &mut |_, error, _, a: Agent, mut l: Vec<Agent>| {
            l.push(a);
            Ok((error, l))
        },
        map,
        Vec::new(),
    ));
    l.reverse();
    (error, l)
}

/// the `aux` of `collect_agents` / `collect_agents_without_interface`
fn lhs_agent_types(l: &[Agent]) -> BotOrNot<Vec<CAgentName>> {
    let mut output = Vec::new();
    for agent in l {
        match agent {
            Agent::Ghost => {}
            Agent::UnknownAgent(..) | Agent::DeadAgent(..) => return BotOrNot::Bot,
            Agent::Agent(agent) => output.insert(0, agent.agent_name),
        }
    }
    BotOrNot::NotBot(output)
}

/// `collect_agents`
fn collect_agents(parameters: &Parameters, error: Errors, rule: &Rule) -> (Errors, (BotOrNot<Vec<CAgentName>>, Vec<CAgentName>)) {
    let (error, list_lhs_views) = map_to_list(parameters, error, &rule.rule_lhs.views);
    let agents_test_list = lhs_agent_types(&list_lhs_views);
    let mut agents_created_list = Vec::new();
    for (_agent_id, agent_type) in &rule.actions.creation {
        agents_created_list.insert(0, *agent_type);
    }
    (error, (agents_test_list, agents_created_list))
}

/// `collect_agents_without_interface`
fn collect_agents_without_interface(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    rule: &Rule,
    map: AgentMap<Vec<CRuleId>>,
) -> (Errors, AgentMap<Vec<CRuleId>>) {
    let (error, agents_lhs_list) = map_to_list(parameters, error, &rule.rule_lhs.views);
    match lhs_agent_types(&agents_lhs_list) {
        BotOrNot::Bot => (error, map),
        BotOrNot::NotBot(l) => {
            let mut acc = (error, map);
            for agent_type in l {
                let (error, map) = acc;
                let (error, old_list) = match wmap::find_option_without_logs(parameters, error, &agent_type, &map) {
                    (error, None) => (error, Vec::new()),
                    (error, Some(l)) => (error, l),
                };
                let mut rule_id_list = old_list;
                rule_id_list.insert(0, rule_id);
                acc = wmap::add_or_overwrite(parameters, error, agent_type, rule_id_list, &map);
            }
            acc
        }
    }
}

/// `initialize`
pub fn initialize(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let parameters = analyzer_headers::get_parameter(static_);
    let kappa_handler = analyzer_headers::get_kappa_handler(static_);
    let nagents = handler::nagents(parameters, &error, kappa_handler) - 1;
    let (error, h, mvbdu_false) = views_bdu::mvbdu_false(parameters, handler_of(dynamic), error);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    let (error, init) = if nagents < 0 {
        ok(NearlyInfImperatif::create(parameters, error, 0))
    } else {
        ok(NearlyInfImperatif::init(parameters, error, nagents, &mut |_, error, _| {
            Ok((error, mvbdu_false.clone()))
        }))
    };
    // scan_rule_set
    let compil = analyzer_headers::get_cc_code(static_);
    let (error, (result, agents)) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, rule_id, rule: kappa_kasa::frontend::cckappa_sig::EnrichedRule, (store_result, agents)| {
            let (error, lists) = collect_agents(parameters, error, &rule.e_rule_c_rule);
            let (error, result) = wmap::add_or_overwrite(parameters, error, rule_id, lists, &store_result);
            let (error, agents) =
                collect_agents_without_interface(parameters, error, rule_id, &rule.e_rule_c_rule, agents);
            Ok((error, (result, agents)))
        },
        &compil.rules,
        (RuleMap::empty(), AgentMap::empty()),
    ));
    (
        error,
        Box::new(AgentsDomain {
            domain_static_information: result,
            agents_without_interface: agents,
            local: init,
        }),
        Vec::new(),
    )
}

impl AgentsDomain {
    /// `add_event_list`
    fn add_event_list(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        agent_type: CAgentName,
        mut event_list: Vec<Event>,
        bdu_guard: &Mvbdu,
    ) -> (Errors, Vec<Event>) {
        let parameters = analyzer_headers::get_parameter(static_);
        let log = get_logger(parameters);
        let (error, mvbdu_opt) = ok(NearlyInfImperatif::get(parameters, error, agent_type, &self.local));
        let bdu_handler = handler_of(dynamic);
        match mvbdu_opt {
            None => warn(parameters, error, (FILE, 358), "", Exn::Exit, event_list),
            Some(old_mvbdu) => {
                let restriction_bdu = analyzer_headers::get_restriction_mvbdu(static_);
                let (error, is_true) = is_true_mvbdu(parameters, error, dynamic, &old_mvbdu, restriction_bdu);
                if is_true {
                    return (error, event_list);
                }
                // OCaml uses the handler read before is_true_mvbdu
                let (error, bdu_handler, new_mvbdu) =
                    views_bdu::mvbdu_or_for_guards(parameters, bdu_handler, error, &old_mvbdu, bdu_guard, restriction_bdu);
                let (error, local) =
                    ok(NearlyInfImperatif::set(parameters, error, agent_type, new_mvbdu, self.local.clone()));
                analyzer_headers::set_mvbdu_handler(bdu_handler, dynamic);
                self.local = local;
                let (error, rule_id_list) =
                    match wmap::find_option_without_logs(parameters, error, &agent_type, &self.agents_without_interface) {
                        (error, None) => (error, Vec::new()),
                        (error, Some(l)) => (error, l),
                    };
                let (error, b) = if LOCAL_TRACE || get_dump_reachability_analysis_wl(parameters) {
                    let mut acc = (error, false);
                    for rule_id in &rule_id_list {
                        let (error, _) = acc;
                        let compiled = analyzer_headers::get_cc_code(static_);
                        let (error, rule_id_string) =
                            communication::string_of_rule_or_id_in(FILE, parameters, error, compiled, *rule_id, 400);
                        let tab = "\t\t\t\t";
                        lfprintf!(log, "%s%s(%s) should be investigated ", get_prefix(parameters), tab, rule_id_string);
                        loggers::print_newline(log);
                        acc = (error, true);
                    }
                    acc
                } else {
                    (error, false)
                };
                if b {
                    loggers::print_newline(log);
                }
                for rule_id in &rule_id_list {
                    event_list.insert(0, Event::CheckRule(*rule_id));
                }
                (error, event_list)
            }
        }
    }

    /// `refine_mvbdu_of_agent`
    fn refine_mvbdu_of_agent(
        &self,
        parameters: &Parameters,
        error: Errors,
        agent_type: CAgentName,
        dynamic: &mut GlobalDynamic,
        new_mvbdu: &Mvbdu,
    ) -> (Errors, Mvbdu) {
        let (error, mvbdu) = ok(NearlyInfImperatif::get(parameters, error, agent_type, &self.local));
        let bdu_handler = handler_of(dynamic);
        let (error, bdu_handler, bdu_result) = match mvbdu {
            Some(mvbdu) => views_bdu::mvbdu_and_for_guards(parameters, bdu_handler, error, &mvbdu, new_mvbdu),
            None => {
                let (error, ()) = warn(parameters, error, (FILE, 504), "", Exn::Exit, ());
                views_bdu::mvbdu_false(parameters, bdu_handler, error)
            }
        };
        analyzer_headers::set_mvbdu_handler(bdu_handler, dynamic);
        (error, bdu_result)
    }

    /// `print_dead_agent`
    fn print_dead_agent(&self, loggers: &Logger, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        let parameters = analyzer_headers::get_parameter(static_);
        let result = &self.local;
        let handler = analyzer_headers::get_kappa_handler(static_);
        let restriction_bdu = analyzer_headers::get_restriction_mvbdu(static_);
        if !get_dump_reachability_analysis_result(parameters) {
            return error;
        }
        // the first fold drops the updated dynamic information
        let first_handler = handler_of(dynamic);
        let (error, b) = ok(NearlyInfImperatif::fold(
            parameters,
            error,
            &mut |_, error, _k, mvbdu: Mvbdu, b: bool| {
                if !b {
                    Ok((error, false))
                } else {
                    let (error, _, is_true) =
                        views_bdu::mvbdu_is_true_for_guards(parameters, first_handler.clone(), error, &mvbdu, restriction_bdu);
                    Ok((error, if is_true { b } else { false }))
                }
            },
            result,
            true,
        ));
        if !b {
            let parameters = update_prefix(parameters, "");
            loggers::print_newline(loggers);
            lfprintf!(loggers, "------------------------------------------------------------");
            loggers::print_newline(loggers);
            lfprintf!(loggers, "* There are some non creatable agents ");
            loggers::print_newline(loggers);
            lfprintf!(loggers, "------------------------------------------------------------");
            loggers::print_newline(loggers);
            let (error, ()) = ok(NearlyInfImperatif::fold(
                &parameters,
                error,
                &mut |parameters, error, k, mvbdu: Mvbdu, ()| {
                    let (error, is_true) = is_true_mvbdu(parameters, error, dynamic, &mvbdu, restriction_bdu);
                    if is_true {
                        return Ok((error, ()));
                    }
                    let e = error.clone();
                    let (error2, agent_string) =
                        match catch(move || handler::string_of_agent(parameters, e, handler, k)) {
                            Ok(r) => r,
                            Err(_) => warn(parameters, error.clone(), (FILE, 758), "", Exn::Exit, k.to_string()),
                        };
                    let error = check_point(parameters, error, error2, (FILE, 763), "", Exn::Exit);
                    let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &mvbdu);
                    let error = if is_false {
                        lfprintf!(loggers, "%s cannot occur in the model", agent_string);
                        error
                    } else {
                        lfprintf!(loggers, "%s can occur in the model if ", agent_string);
                        let (error, h, f) =
                            views_bdu::mvbdu_to_string_formula(parameters, error, handler, handler_of(dynamic), &mvbdu);
                        handler::print_formula(parameters, &f);
                        analyzer_headers::set_mvbdu_handler(h, dynamic);
                        lfprintf!(loggers, ".");
                        error
                    };
                    loggers::print_newline(loggers);
                    Ok((error, ()))
                },
                result,
                (),
            ));
            error
        } else {
            lfprintf!(loggers, "------------------------------------------------------------");
            loggers::print_newline(get_logger(parameters));
            lfprintf!(loggers, "every agent may occur in the model");
            loggers::print_newline(get_logger(parameters));
            error
        }
    }
}

impl Domain for AgentsDomain {
    crate::trivial_domain_methods!(
        complete_wake_up_relation,
        apply_one_side_effect,
        apply_event_list,
        stabilize,
        get_dead_rules,
        get_side_effects,
        as_any
    );

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        init_state: &InitialState,
    ) -> (Errors, Vec<Event>) {
        let parameters = analyzer_headers::get_parameter(static_);
        let restriction_bdu = analyzer_headers::get_restriction_mvbdu(static_);
        let nsites = analyzer_headers::get_nsites(static_);
        ok(Q::fold(
            parameters,
            error,
            &mut |parameters, error, _, agent: Agent, event_list: Vec<Event>| match agent {
                Agent::UnknownAgent(..) | Agent::Ghost | Agent::DeadAgent(..) => {
                    Ok(warn(parameters, error, (FILE, 447), "", Exn::Exit, event_list))
                }
                Agent::Agent(agent) => {
                    let (error, h, mvbdu_guard) = views_bdu::guard_to_bdu_opt(
                        parameters,
                        error,
                        handler_of(dynamic),
                        init_state.e_init_guard.as_ref(),
                        restriction_bdu,
                        nsites,
                    );
                    analyzer_headers::set_mvbdu_handler(h, dynamic);
                    Ok(self.add_event_list(static_, dynamic, error, agent.agent_name, event_list, &mvbdu_guard))
                }
            },
            &init_state.e_init_c_mixture.views,
            Vec::new(),
        ))
    }

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = analyzer_headers::get_parameter(static_);
        let (error, bot_or_not) =
            match wmap::find_option_without_logs(parameters, error, &rule_id, &self.domain_static_information) {
                (error, None) => (error, BotOrNot::NotBot(Vec::new())),
                (error, Some((l1, _))) => (error, l1),
            };
        let (error, state_guard_parameters) = get_state_of_guard_parameters(parameters, dynamic, error, &precondition);
        let guard_mvbdus = analyzer_headers::get_guard_mvbdus(static_);
        let (error, h, guard_bdu) = views_bdu::get_bdu_guard(guard_mvbdus, rule_id, parameters, handler_of(dynamic), error);
        let (error, h, guard_bdu_inter) =
            views_bdu::mvbdu_and_for_guards(parameters, h, error, &guard_bdu, &state_guard_parameters);
        analyzer_headers::set_mvbdu_handler(h, dynamic);
        match bot_or_not {
            BotOrNot::Bot => (error, None),
            BotOrNot::NotBot(l) => {
                let mut acc = (error, guard_bdu_inter);
                for agent_type in l {
                    let (error, guard_bdu) = acc;
                    acc = self.refine_mvbdu_of_agent(parameters, error, agent_type, dynamic, &guard_bdu);
                }
                let (error, state_guard_parameters) = acc;
                let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &state_guard_parameters);
                if is_false {
                    (error, None)
                } else {
                    let (error, precondition) =
                        update_state_of_guard_parameters(parameters, error, dynamic, precondition, &state_guard_parameters);
                    (error, Some(precondition))
                }
            }
        }
    }

    fn maybe_reachable(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _flag: PatternMatchingFlag,
        pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = analyzer_headers::get_parameter(static_);
        let (error, state_guard_parameters) = get_state_of_guard_parameters(parameters, dynamic, error, &precondition);
        // `raise (False (error, dynamic))`: stop the fold
        let mut stopped: Option<Errors> = None;
        let (error, current) = ok(Q::fold(
            parameters,
            error,
            &mut |parameters, error, _agent_id, agent: Agent, current_mvbdu: Mvbdu| {
                if stopped.is_some() {
                    return Ok((error, current_mvbdu));
                }
                match agent {
                    Agent::UnknownAgent(..) | Agent::Ghost | Agent::DeadAgent(..) => Ok((error, current_mvbdu)),
                    Agent::Agent(agent) => {
                        let (error, current_mvbdu) =
                            self.refine_mvbdu_of_agent(parameters, error, agent.agent_name, dynamic, &current_mvbdu);
                        let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &current_mvbdu);
                        if is_false {
                            stopped = Some(error.clone());
                        }
                        Ok((error, current_mvbdu))
                    }
                }
            },
            &pattern.views,
            state_guard_parameters,
        ));
        if let Some(error) = stopped {
            return (error, None);
        }
        let (error, precondition) = update_state_of_guard_parameters(parameters, error, dynamic, precondition, &current);
        (error, Some(precondition))
    }

    fn apply_rule(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let parameters = analyzer_headers::get_parameter(static_);
        let (error, state_guard_parameters) = get_state_of_guard_parameters(parameters, dynamic, error, &precondition);
        let (error, list_created) =
            match wmap::find_option_without_logs(parameters, error, &rule_id, &self.domain_static_information) {
                (error, None) => (error, Vec::new()),
                (error, Some((_, l2))) => (error, l2),
            };
        let mut acc = (error, Vec::new());
        for agent_type in list_created {
            let (error, event_list) = acc;
            acc = self.add_event_list(static_, dynamic, error, agent_type, event_list, &state_guard_parameters);
        }
        let (error, event_list) = acc;
        (error, (precondition, event_list))
    }

    fn export(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let parameters = analyzer_headers::get_parameter(static_);
        let handler = analyzer_headers::get_kappa_handler(static_);
        let compil = analyzer_headers::get_cc_code(static_);
        let restriction_bdu = analyzer_headers::get_restriction_mvbdu(static_);
        let (error, (dead, cond)) = ok(NearlyInfImperatif::fold(
            parameters,
            error,
            &mut |_, error, agent, mvbdu: Mvbdu, (mut dead, mut cond): (Vec<AgentKind>, Vec<_>)| {
                let (error, is_true) = is_true_mvbdu(parameters, error, dynamic, &mvbdu, restriction_bdu);
                if is_true {
                    return Ok((error, (dead, cond)));
                }
                let (error, info) = handler::info_of_agent(parameters, error, handler, compil, agent);
                let agent = remanent_state::info_to_agent(info);
                let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &mvbdu);
                if is_false {
                    dead.insert(0, agent);
                    Ok((error, (dead, cond)))
                } else {
                    let (error, h, formula) =
                        views_bdu::mvbdu_to_string_formula(parameters, error, handler, handler_of(dynamic), &mvbdu);
                    analyzer_headers::set_mvbdu_handler(h, dynamic);
                    cond.insert(0, (agent, formula));
                    Ok((error, (dead, cond)))
                }
            },
            &self.local,
            (Vec::new(), Vec::new()),
        ));
        (
            error,
            remanent_state::set_conditionally_dead_agents(cond, remanent_state::set_dead_agents(dead, kasa_state)),
        )
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _dead_rules: Option<&crate::analyzer_domain_sig::DeadRulesFn>,
        loggers: &Logger,
    ) -> Errors {
        // OCaml returns the dynamic information it was given
        let saved = handler_of(dynamic);
        let error = self.print_dead_agent(loggers, static_, dynamic, error);
        analyzer_headers::set_mvbdu_handler(saved, dynamic);
        error
    }
}
