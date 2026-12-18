//! Port of core/KaSa_rep/reachability_analysis/rules_domain.ml: for each
//! rule, the values of the guard parameters for which it has been applied.

use crate::analyzer_domain_sig::{dummy_side_effects, DeadRulesFn, Domain, SideEffectsFn};
use crate::analyzer_headers::{self, GlobalDynamic, GlobalStatic};
use crate::communication::{self, Event, Precondition};
use crate::mvbdu_api as views_bdu;
use crate::mvbdu_api::{Mvbdu, MvbduHandler};
use kappa_kasa::frontend::ckappa_sig::CRuleId;
use kappa_kasa::frontend::handler::{self, InfoFlags};
use kappa_kasa::ok;
use kappa_kasa::remanent_state::{self, State};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_dump_reachability_analysis_iteration, get_dump_reachability_analysis_result,
    get_hide_reverse_rule_without_label_from_dead_rules, get_logger, get_trace, update_prefix,
};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, Storage};
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/reachability_analysis/rules_domain.ml";

pub const LOCAL_TRACE: bool = false;

type DeadRuleArray = <NearlyInfImperatif as Storage>::T<Mvbdu>;

/// `Rules_domain.Domain`
pub struct RulesDomain {
    /// `local_dynamic_information`
    pub local: DeadRuleArray,
}

fn take_handler(dynamic: &mut GlobalDynamic) -> MvbduHandler {
    analyzer_headers::get_mvbdu_handler(dynamic).clone()
}

fn is_false_mvbdu(parameters: &Parameters, error: Errors, dynamic: &mut GlobalDynamic, mvbdu: &Mvbdu) -> (Errors, bool) {
    let h = take_handler(dynamic);
    let (error, h, is_false) = views_bdu::mvbdu_is_false_for_guards(parameters, h, error, mvbdu);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    (error, is_false)
}

fn is_true_mvbdu(
    parameters: &Parameters,
    error: Errors,
    dynamic: &mut GlobalDynamic,
    mvbdu: &Mvbdu,
    restriction: &Mvbdu,
) -> (Errors, bool) {
    let h = take_handler(dynamic);
    let (error, h, is_true) = views_bdu::mvbdu_is_true_for_guards(parameters, h, error, mvbdu, restriction);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    (error, is_true)
}

/// `initialize`
pub fn initialize(static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let kappa_handler = analyzer_headers::get_kappa_handler(static_);
    let parameters = analyzer_headers::get_parameter(static_);
    let nrules = handler::nrules(parameters, &error, kappa_handler);
    let h = take_handler(dynamic);
    let (error, h, mvbdu_false) = views_bdu::mvbdu_false(parameters, h, error);
    analyzer_headers::set_mvbdu_handler(h, dynamic);
    let (error, init) = if nrules == 0 {
        ok(NearlyInfImperatif::create(parameters, error, 0))
    } else {
        ok(NearlyInfImperatif::init(parameters, error, nrules - 1, &mut |_, error, _| {
            Ok((error, mvbdu_false.clone()))
        }))
    };
    (error, Box::new(RulesDomain { local: init }), Vec::new())
}

impl RulesDomain {
    fn print_dead_rule(&self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        let parameters = analyzer_headers::get_parameter(static_);
        let result = &self.local;
        let compiled = analyzer_headers::get_cc_code(static_);
        let kappa_handler = analyzer_headers::get_kappa_handler(static_);
        let restriction = analyzer_headers::get_restriction_mvbdu(static_);
        if !get_dump_reachability_analysis_result(parameters) {
            return error;
        }
        let (error, all_true) = ok(NearlyInfImperatif::fold(
            parameters,
            error,
            &mut |_, error, _k, mvbdu: Mvbdu, b: bool| {
                let (error, is_true) = is_true_mvbdu(parameters, error, dynamic, &mvbdu, restriction);
                Ok((error, if is_true { b } else { false }))
            },
            result,
            true,
        ));
        if !all_true {
            let parameters = update_prefix(parameters, "");
            let log = get_logger(&parameters);
            loggers::print_newline(log);
            lfprintf!(log, "------------------------------------------------------------");
            loggers::print_newline(log);
            lfprintf!(log, "* There are some non applyable rules");
            loggers::print_newline(log);
            lfprintf!(log, "------------------------------------------------------------");
            loggers::print_newline(log);
            let (error, ()) = ok(NearlyInfImperatif::fold(
                &parameters,
                error,
                &mut |parameters, error, k, mvbdu: Mvbdu, ()| {
                    let (error, is_true) = is_true_mvbdu(parameters, error, dynamic, &mvbdu, restriction);
                    if is_true {
                        return Ok((error, ()));
                    }
                    let (error2, rule_string) = communication::string_of_rule_or_id_with(
                        FILE,
                        InfoFlags {
                            with_ast: false,
                            ..Default::default()
                        },
                        parameters,
                        error.clone(),
                        compiled,
                        k,
                        443,
                    );
                    let error = check_point(parameters, error, error2, (FILE, 448), "", Exn::Exit);
                    let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &mvbdu);
                    let log = get_logger(parameters);
                    let error = if is_false {
                        lfprintf!(log, "%s will never be applied.", rule_string);
                        error
                    } else {
                        lfprintf!(log, "%s could be applied if ", rule_string);
                        let h = take_handler(dynamic);
                        let (error, h, f) = views_bdu::mvbdu_to_string_formula(parameters, error, kappa_handler, h, &mvbdu);
                        handler::print_formula(parameters, &f);
                        analyzer_headers::set_mvbdu_handler(h, dynamic);
                        lfprintf!(log, ".");
                        error
                    };
                    loggers::print_newline(log);
                    Ok((error, ()))
                },
                result,
                (),
            ));
            error
        } else {
            let log = get_logger(parameters);
            lfprintf!(log, "------------------------------------------------------------");
            loggers::print_newline(log);
            lfprintf!(log, "every rule may be applied");
            loggers::print_newline(log);
            error
        }
    }
}

impl Domain for RulesDomain {
    crate::trivial_domain_methods!(
        complete_wake_up_relation,
        add_initial_state,
        maybe_reachable,
        apply_one_side_effect,
        apply_event_list,
        stabilize,
        as_any
    );

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let parameters = analyzer_headers::get_parameter(static_);
        let (error, mvbdu) = ok(NearlyInfImperatif::get(parameters, error, rule_id, &self.local));
        match mvbdu {
            None => {
                let (error, precondition) =
                    communication::the_rule_is_applied_for_the_first_time(parameters, error, precondition);
                (error, Some(precondition))
            }
            Some(mvbdu) => {
                let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &mvbdu);
                let guard_mvbdus = analyzer_headers::get_guard_mvbdus(static_);
                let h = take_handler(dynamic);
                let (error, h, guard_bdu) = views_bdu::get_bdu_guard(guard_mvbdus, rule_id, parameters, h, error);
                let (error, h, precondition) =
                    communication::update_state_of_guard_parameters(parameters, error, h, precondition, &guard_bdu);
                analyzer_headers::set_mvbdu_handler(h, dynamic);
                let (error, precondition) = if is_false {
                    communication::the_rule_is_applied_for_the_first_time(parameters, error, precondition)
                } else {
                    communication::the_rule_is_not_applied_for_the_first_time(parameters, error, precondition)
                };
                (error, Some(precondition))
            }
        }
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
        let compil = analyzer_headers::get_cc_code(static_);
        let (error, rule_id_string) = communication::string_of_rule_or_id_in(FILE, parameters, error, compil, rule_id, 252);
        let error = match ok(NearlyInfImperatif::get(parameters, error, rule_id, &self.local)) {
            (error, Some(mvbdu)) => {
                let h = take_handler(dynamic);
                let (error, h, state_guard_parameters) =
                    communication::get_state_of_guard_parameters(parameters, h, error, &precondition);
                let restriction_mvbdu = analyzer_headers::get_restriction_mvbdu(static_);
                let (error, h, bdu_union) =
                    views_bdu::mvbdu_or_for_guards(parameters, h, error, &mvbdu, &state_guard_parameters, restriction_mvbdu);
                analyzer_headers::set_mvbdu_handler(h, dynamic);
                let (error, dead_rule_array) =
                    ok(NearlyInfImperatif::set(parameters, error, rule_id, bdu_union, self.local.clone()));
                let error = if LOCAL_TRACE || get_trace(parameters) || get_dump_reachability_analysis_iteration(parameters) {
                    let log = get_logger(parameters);
                    let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &mvbdu);
                    if is_false {
                        loggers::print_newline(log);
                        lfprintf!(log, "\t\t%s is applied for the first time", rule_id_string);
                        loggers::print_newline(log);
                    }
                    error
                } else {
                    error
                };
                self.local = dead_rule_array;
                error
            }
            (error, None) => warn(parameters, error, (FILE, 302), "", Exn::Exit, ()).0,
        };
        (error, (precondition, Vec::new()))
    }

    fn export(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        let parameters = analyzer_headers::get_parameter(static_);
        let hide_reverse_rule = get_hide_reverse_rule_without_label_from_dead_rules(parameters);
        let original = hide_reverse_rule;
        let compil = analyzer_headers::get_cc_code(static_);
        let restriction_bdu = analyzer_headers::get_restriction_mvbdu(static_);
        let kappa_handler = analyzer_headers::get_kappa_handler(static_);
        let (error, (dead_rules_list, conditionally_dead_rules_list)) = ok(NearlyInfImperatif::fold(
            parameters,
            error,
            &mut |_, error, i, mvbdu: Mvbdu, (mut dead, mut cond): (Vec<_>, Vec<_>)| {
                let (error, is_true) = is_true_mvbdu(parameters, error, dynamic, &mvbdu, restriction_bdu);
                if is_true {
                    return Ok((error, (dead, cond)));
                }
                let (error, info) = handler::info_of_rule(parameters, false, original, error, compil, i);
                let (error, b1) = handler::is_reverse(parameters, error, compil, i);
                let (error, b2) = handler::has_no_label(parameters, error, compil, i);
                let rule = remanent_state::info_to_rule(info);
                let rule = if b1 && b2 && hide_reverse_rule { handler::hide(rule) } else { rule };
                let (error, is_false) = is_false_mvbdu(parameters, error, dynamic, &mvbdu);
                if is_false {
                    dead.insert(0, rule);
                    Ok((error, (dead, cond)))
                } else {
                    let h = take_handler(dynamic);
                    let (error, h, formula) = views_bdu::mvbdu_to_string_formula(parameters, error, kappa_handler, h, &mvbdu);
                    analyzer_headers::set_mvbdu_handler(h, dynamic);
                    cond.insert(0, (rule, formula));
                    Ok((error, (dead, cond)))
                }
            },
            &self.local,
            (Vec::new(), Vec::new()),
        ));
        (
            error,
            remanent_state::set_conditionally_dead_rules(
                conditionally_dead_rules_list,
                remanent_state::set_dead_rules(dead_rules_list, kasa_state),
            ),
        )
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        _dead_rules: Option<&DeadRulesFn>,
        _loggers: &Logger,
    ) -> Errors {
        self.print_dead_rule(static_, dynamic, error)
    }

    fn get_dead_rules(&self, static_: &GlobalStatic, dynamic: &GlobalDynamic) -> DeadRulesFn {
        let local = self.local.clone();
        let handler = analyzer_headers::get_mvbdu_handler(dynamic).clone();
        let static_parameters = analyzer_headers::get_parameter(static_).clone();
        Rc::new(move |parameters, error, r_id| match ok(NearlyInfImperatif::get(parameters, error, r_id, &local)) {
            (error, None) => warn(parameters, error, (FILE, 521), "", Exn::Exit, false),
            (error, Some(b)) => {
                let (error, _, is_false) =
                    views_bdu::mvbdu_is_false_for_guards(&static_parameters, handler.clone(), error, &b);
                (error, is_false)
            }
        })
    }

    fn get_side_effects(&self, _: &GlobalStatic, _: &GlobalDynamic) -> SideEffectsFn {
        dummy_side_effects()
    }
}
