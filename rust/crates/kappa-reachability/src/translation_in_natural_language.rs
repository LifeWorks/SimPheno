//! Port of core/KaSa_rep/reachability_analysis/translation_in_natural_language.ml:
//! the translation of a view relation (an mvbdu) into ranges, equivalences,
//! implications, partitions or plain lists, and its printing (Kappa or
//! natural language) and export (`Public_data` lemmas).

use kappa_ds::logical_formulae::Formula;
use kappa_kasa::frontend::cckappa_sig::KappaHandler;
use kappa_kasa::frontend::ckappa_sig::{
    self as ck, site_or_guard_p_of_mvbdu_var, CAgentName, CMvbduVar, CSiteName, CSiteOrGuardP, CState,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::public_data::Lemma;
use kappa_kasa::site_graphs::site_graphs as sg;
use kappa_logging::lfprintf;
use kappa_logging::loggers;
use kappa_kasa::frontend::ckappa_sig::views_bdu;
use kappa_params::exception::{check_point, warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{self as rp, get_logger, get_prefix};
use kappa_params::remanent_parameters_sig::{Parameters, ReachabilityOutput};

pub const FILE: &str = "core/KaSa_rep/reachability_analysis/translation_in_natural_language.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

pub const TRACE: bool = false;

pub type Mvbdu = kappa_mvbdu::mvbdu_sig::Mvbdu;
pub type BduHandler = kappa_mvbdu::boolean_mvbdu::Handler;

/// `token`
#[derive(Debug, Clone)]
pub enum Token {
    Range(CMvbduVar, Vec<(CState, Option<Mvbdu>)>),
    Equiv((CMvbduVar, CState), (CMvbduVar, CState)),
    Imply((CMvbduVar, CState), (CMvbduVar, CState)),
    Partition(CMvbduVar, Vec<(CState, Vec<Token>)>),
    NoKnownTranslation(Vec<(Vec<(CMvbduVar, CState)>, Option<Mvbdu>)>),
}

/// `rename_sites`
pub type RenameSites<'a> = &'a dyn Fn(&Parameters, Errors, CMvbduVar) -> (Errors, CMvbduVar);

fn cons<T>(x: T, mut v: Vec<T>) -> Vec<T> {
    v.insert(0, x);
    v
}

fn cp(parameters: &Parameters, error: Errors, error2: Errors, line: i64) -> Errors {
    check_point(parameters, error, error2, pos(line), "", Exn::Exit)
}

fn recompose(parameters: &Parameters, handler: BduHandler, error: Errors, list: &[Mvbdu]) -> (Errors, BduHandler, Mvbdu) {
    let (error, handler, mvbdu_true) = views_bdu::mvbdu_true(parameters, handler, error);
    list.iter().fold((error, handler, mvbdu_true), |(error, handler, conjunct), term| {
        views_bdu::mvbdu_and(parameters, handler, error, &conjunct, term)
    })
}

/// `non_relational parameters handler error mvbdu`
pub fn non_relational(parameters: &Parameters, handler: BduHandler, error: Errors, mvbdu: &Mvbdu) -> (Errors, BduHandler, bool) {
    let (error, handler, list) = views_bdu::mvbdu_cartesian_abstraction(parameters, handler, error, mvbdu);
    let (error, handler, recomposition) = recompose(parameters, handler, error, &list);
    let b = views_bdu::equal(mvbdu, &recomposition);
    (error, handler, b)
}

/// `non_relational_with_threshold parameters handler error ~threshold mvbdu`
pub fn non_relational_with_threshold(
    parameters: &Parameters,
    handler: BduHandler,
    error: Errors,
    threshold: i64,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler, bool) {
    let (error, handler, list) =
        views_bdu::mvbdu_cartesian_abstraction_with_threshold(parameters, handler, error, threshold, mvbdu);
    let (error, handler, recomposition) = recompose(parameters, handler, error, &list);
    let b = views_bdu::equal(mvbdu, &recomposition);
    (error, handler, b)
}

/// the part of `aux3` that turns the cartesian abstraction of `away` into
/// `Range` tokens (both branches of `try_partitioning`)
#[allow(clippy::too_many_arguments)]
fn ranges_of_cartesian(
    parameters: &Parameters,
    handler: BduHandler,
    error: Errors,
    rename_site_inverse: RenameSites<'_>,
    mvbdu_ref: &Mvbdu,
    list: &[Mvbdu],
    l_extensional: i64,
    l_warn: i64,
    l_rename: i64,
) -> (Errors, BduHandler, Vec<Token>) {
    list.iter().rev().fold((error, handler, Vec::new()), |(error, handler, list), elt| {
        let (error, handler, mvbdu_test) = views_bdu::mvbdu_and(parameters, handler, error, mvbdu_ref, elt);
        if views_bdu::equal(&mvbdu_test, mvbdu_ref) {
            return (error, handler, list);
        }
        let (error2, handler, elt) = views_bdu::extensional_of_mvbdu(parameters, handler, error.clone(), elt);
        let error = cp(parameters, error, error2, l_extensional);
        let var_list_opt = match elt.as_slice() {
            [first, q @ ..] if first.len() == 1 => {
                let (a, b) = first[0];
                // aux4
                let mut output: Vec<(CState, Option<Mvbdu>)> = vec![(b, None)];
                let mut ok = true;
                for x in q {
                    match x.as_slice() {
                        [(c, d)] if *c == a => output.insert(0, (*d, None)),
                        _ => {
                            ok = false;
                            break;
                        }
                    }
                }
                if ok {
                    Some((a, output))
                } else {
                    None
                }
            }
            _ => None,
        };
        match var_list_opt {
            None => {
                let (error, ()) = warn(parameters, error, pos(l_warn), "", Exn::Exit, ());
                (error, handler, list)
            }
            Some((a, l)) => {
                let (error2, a2) = rename_site_inverse(parameters, error.clone(), a);
                let error = cp(parameters, error, error2, l_rename);
                (error, handler, cons(Token::Range(a2, l), list))
            }
        }
    })
}

/// `try_partitioning parameters handler error handler_kappa rename_site_inverse mvbdu`
pub fn try_partitioning(
    parameters: &Parameters,
    handler: BduHandler,
    error: Errors,
    handler_kappa: &KappaHandler,
    rename_site_inverse: RenameSites<'_>,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler, Option<(CMvbduVar, Vec<(CState, Vec<Token>)>)>) {
    let i = handler::get_nr_guard_parameters(handler_kappa);
    if i == 0 {
        let (error, handler, mvbdu_true) = views_bdu::mvbdu_true(parameters, handler, error);
        let (error, handler, var_hconsed_list) = views_bdu::variables_list_of_mvbdu(parameters, handler, error, mvbdu);
        let (error, mut handler, var_list) =
            views_bdu::extensional_of_variables_list(parameters, handler, error, &var_hconsed_list);
        let mut error = error;
        for &head in var_list.iter() {
            let (error2, handler2, singleton) = views_bdu::build_variables_list(parameters, handler, error.clone(), &[head]);
            handler = handler2;
            error = cp(parameters, error, error2, 104);
            let (error2, handler2, mvbdu_ref) =
                views_bdu::mvbdu_project_abstract_away(parameters, handler, error.clone(), mvbdu, &singleton);
            handler = handler2;
            error = cp(parameters, error, error2, 112);
            let (error2, handler2, proj_in) =
                views_bdu::mvbdu_project_keep_only(parameters, handler, error.clone(), mvbdu, &singleton);
            handler = handler2;
            error = cp(parameters, error, error2, 120);
            let (error2, handler2, list_asso) = views_bdu::extensional_of_mvbdu(parameters, handler, error.clone(), &proj_in);
            handler = handler2;
            error = cp(parameters, error, error2, 128);
            // aux2
            let (error5, range) = list_asso.iter().fold((error.clone(), Vec::new()), |(error, output), l| match l.as_slice() {
                [(x, i)] if *x == head => (error, cons(*i, output)),
                _ => warn(parameters, error, pos(138), "", Exn::Exit, output),
            });
            error = cp(parameters, error, error5, 143);
            // aux3
            let mut output: Option<Vec<(CState, Vec<Token>)>> = Some(Vec::new());
            let mut error3 = error.clone();
            for h in range {
                let (error6, handler2, select) =
                    views_bdu::build_association_list(parameters, handler, error3.clone(), &[(head, h)]);
                handler = handler2;
                error3 = cp(parameters, error3, error6, 157);
                let (error7, handler2, mvbdu_case) =
                    views_bdu::mvbdu_redefine(parameters, handler, error3.clone(), &mvbdu_true, &select);
                handler = handler2;
                error3 = cp(parameters, error3, error7, 165);
                let (error8, handler2, case) = views_bdu::mvbdu_and(parameters, handler, error3.clone(), &mvbdu_case, mvbdu);
                handler = handler2;
                error3 = cp(parameters, error3, error8, 173);
                let (error9, handler2, bool) = non_relational(parameters, handler, error3.clone(), &case);
                handler = handler2;
                error3 = cp(parameters, error3, error9, 180);
                if !bool {
                    output = None;
                    break;
                }
                let (error10, handler2, away) =
                    views_bdu::mvbdu_project_abstract_away(parameters, handler, error3.clone(), &case, &singleton);
                handler = handler2;
                error3 = cp(parameters, error3, error10, 189);
                if views_bdu::equal(&away, &mvbdu_ref) {
                    continue;
                }
                let (error11, handler2, list) =
                    views_bdu::mvbdu_cartesian_abstraction(parameters, handler, error3.clone(), &away);
                handler = handler2;
                error3 = cp(parameters, error3, error11, 200);
                let (error12, handler2, list) = ranges_of_cartesian(
                    parameters,
                    handler,
                    error3,
                    rename_site_inverse,
                    &mvbdu_ref,
                    &list,
                    218,
                    237,
                    246,
                );
                handler = handler2;
                error3 = error12;
                output = output.map(|o| cons((h, list), o));
            }
            error = cp(parameters, error, error3, 259);
            match output {
                None => continue,
                Some(l) => {
                    let (error14, head) = rename_site_inverse(parameters, error.clone(), head);
                    let error = cp(parameters, error, error14, 268);
                    return (error, handler, Some((head, l)));
                }
            }
        }
        (error, handler, None)
    } else {
        let nsites = handler::get_nsites(handler_kappa);
        let threshold = nsites - 1;
        let (error, handler, mvbdu_true) = views_bdu::mvbdu_true(parameters, handler, error);
        let (error, handler, var_hconsed_list) =
            views_bdu::variables_list_of_mvbdu_with_threshold(parameters, handler, error, threshold, mvbdu);
        let (error, mut handler, var_list) =
            views_bdu::extensional_of_variables_list(parameters, handler, error, &var_hconsed_list);
        let mut error = error;
        for &head in var_list.iter() {
            let (error2, handler2, singleton) = views_bdu::build_variables_list(parameters, handler, error.clone(), &[head]);
            handler = handler2;
            error = cp(parameters, error, error2, 296);
            let (error2, handler2, mvbdu_ref) =
                views_bdu::mvbdu_project_abstract_away(parameters, handler, error.clone(), mvbdu, &singleton);
            handler = handler2;
            error = cp(parameters, error, error2, 304);
            let (error2, handler2, proj_in) = views_bdu::mvbdu_project_keep_only_with_threshold(
                parameters,
                handler,
                error.clone(),
                threshold,
                mvbdu,
                &singleton,
            );
            handler = handler2;
            error = cp(parameters, error, error2, 312);
            let (error2, handler2, list_asso) =
                views_bdu::parametric_conditions_of_mvbdu(parameters, handler, error.clone(), threshold, &proj_in);
            handler = handler2;
            error = cp(parameters, error, error2, 320);
            let (error5, range) =
                list_asso.iter().fold((error.clone(), Vec::new()), |(error, output), (l, m)| match l.as_slice() {
                    [(x, i)] if *x == head => (error, cons((*i, m.clone()), output)),
                    _ => warn(parameters, error, pos(331), "", Exn::Exit, output),
                });
            error = cp(parameters, error, error5, 336);
            let mut output: Option<Vec<(CState, Vec<Token>)>> = Some(Vec::new());
            let mut error3 = error.clone();
            for (h, m) in range {
                let (error6, handler2, select) =
                    views_bdu::build_association_list(parameters, handler, error3.clone(), &[(head, h)]);
                handler = handler2;
                error3 = cp(parameters, error3, error6, 350);
                let (error7, handler2, mvbdu_case) =
                    views_bdu::mvbdu_redefine(parameters, handler, error3.clone(), &mvbdu_true, &select);
                handler = handler2;
                error3 = cp(parameters, error3, error7, 358);
                let (error8, handler2, mvbdu_case_with_param) =
                    views_bdu::mvbdu_and(parameters, handler, error3.clone(), &mvbdu_case, &m);
                handler = handler2;
                error3 = cp(parameters, error3, error8, 366);
                let (error9, handler2, case_with_param) =
                    views_bdu::mvbdu_and(parameters, handler, error3.clone(), &mvbdu_case_with_param, mvbdu);
                handler = handler2;
                error3 = cp(parameters, error3, error9, 374);
                let (error10, handler2, bool) =
                    non_relational_with_threshold(parameters, handler, error3.clone(), threshold, &case_with_param);
                handler = handler2;
                error3 = cp(parameters, error3, error10, 382);
                if !bool {
                    output = None;
                    break;
                }
                let (error11, handler2, away) =
                    views_bdu::mvbdu_project_abstract_away(parameters, handler, error3.clone(), &case_with_param, &singleton);
                handler = handler2;
                error3 = cp(parameters, error3, error11, 391);
                if views_bdu::equal(&away, &mvbdu_ref) {
                    continue;
                }
                let (error12, handler2, list) = views_bdu::mvbdu_cartesian_abstraction_with_threshold(
                    parameters,
                    handler,
                    error3.clone(),
                    threshold,
                    &away,
                );
                handler = handler2;
                error3 = cp(parameters, error3, error12, 403);
                let (error13, handler2, list) = ranges_of_cartesian(
                    parameters,
                    handler,
                    error3,
                    rename_site_inverse,
                    &mvbdu_ref,
                    &list,
                    421,
                    440,
                    449,
                );
                handler = handler2;
                error3 = error13;
                output = output.map(|o| cons((h, list), o));
            }
            error = cp(parameters, error, error3, 462);
            match output {
                None => continue,
                Some(l) => {
                    let (error15, head) = rename_site_inverse(parameters, error.clone(), head);
                    let error = cp(parameters, error, error15, 471);
                    return (error, handler, Some((head, l)));
                }
            }
        }
        (error, handler, None)
    }
}

/// `translate parameters handler error kappa_handler rename_site_inverse mvbdu nsites restriction_bdu`
#[allow(clippy::too_many_arguments)]
pub fn translate(
    parameters: &Parameters,
    handler: BduHandler,
    error: Errors,
    kappa_handler: &KappaHandler,
    rename_site_inverse: RenameSites<'_>,
    mvbdu: &Mvbdu,
    nsites: CSiteName,
    restriction_bdu: &Mvbdu,
) -> (Errors, (BduHandler, Token)) {
    let threshold = nsites - 1;
    let (error, handler, list) = views_bdu::parametric_conditions_of_mvbdu(parameters, handler, error, threshold, mvbdu);
    let (error, handler, list, list_with_mvbdu, all_mvbdu_are_true) = list.iter().rev().fold(
        (error, handler, Vec::new(), Vec::new(), true),
        |(error, handler, list, list_with_mvbdu, all_true), (elt1, mvbdu)| {
            let (error, handler, mvbdu_is_true) =
                ck::mvbdu_is_true_for_guards(parameters, handler, error, mvbdu, restriction_bdu);
            let mvbdu_opt = if mvbdu_is_true { None } else { Some(mvbdu.clone()) };
            let (error, elt1) = elt1.iter().rev().fold((error, Vec::new()), |(error, list), (elt2, asso)| {
                let (error, elt2) = rename_site_inverse(parameters, error, *elt2);
                (error, cons((elt2, *asso), list))
            });
            (
                error,
                handler,
                cons(elt1.clone(), list),
                cons((elt1, mvbdu_opt), list_with_mvbdu),
                all_true && mvbdu_is_true,
            )
        },
    );
    let nkt = |l: &Vec<(Vec<(CMvbduVar, CState)>, Option<Mvbdu>)>| Token::NoKnownTranslation(l.clone());
    if !rp::get_post_processing(parameters) {
        return (error, (handler, nkt(&list_with_mvbdu)));
    }
    let (error, handler, vars) = views_bdu::variables_list_of_mvbdu(parameters, handler, error, mvbdu);
    let (error, handler, var_list) = views_bdu::extensional_of_variables_list(parameters, handler, error, &vars);
    let (error, var_list, guard_list) =
        var_list.iter().rev().fold((error, Vec::new(), Vec::new()), |(error, list, guard_list), elt| {
            let (error, elt) = rename_site_inverse(parameters, error, *elt);
            match site_or_guard_p_of_mvbdu_var(elt, nsites) {
                CSiteOrGuardP::Site(_) => (error, cons(elt, list), guard_list),
                CSiteOrGuardP::GuardP(_) => (error, list, cons(elt, guard_list)),
            }
        });
    let partition = |error: Errors, handler: BduHandler| -> (Errors, (BduHandler, Token)) {
        let (error, handler, guards_list_consed) = views_bdu::build_variables_list(parameters, handler, error, &guard_list);
        let (error, handler, mvbdu) =
            views_bdu::mvbdu_project_abstract_away(parameters, handler, error, mvbdu, &guards_list_consed);
        let (error, handler, output) =
            try_partitioning(parameters, handler, error, kappa_handler, rename_site_inverse, &mvbdu);
        match output {
            None => (error, (handler, nkt(&list_with_mvbdu))),
            Some((var, l)) => (error, (handler, Token::Partition(var, l))),
        }
    };
    match var_list.as_slice() {
        [] => (error, (handler, nkt(&list_with_mvbdu))),
        [x] => {
            let (error, l) = list_with_mvbdu.iter().fold((error, Vec::new()), |(error, list), (elt, mvbdu)| match elt
                .as_slice()
            {
                [(a, b)] if a == x => (error, cons((*b, mvbdu.clone()), list)),
                _ => warn(parameters, error, pos(545), "", Exn::Exit, list),
            });
            (error, (handler, Token::Range(*x, l)))
        }
        [_, _] => {
            let l: Vec<&[(CMvbduVar, CState)]> = list.iter().map(|x| x.as_slice()).collect();
            match l.as_slice() {
                [] | [_] => warn(parameters, error, pos(552), "", Exn::Exit, (handler, nkt(&list_with_mvbdu))),
                [[(site1, state1), (site2, state2)], [(site1b, state1b), (site2b, state2b)]] if all_mvbdu_are_true => {
                    if site1 == site1b && site2 == site2b {
                        if state1 > state1b {
                            (error, (handler, Token::Equiv((*site1, *state1), (*site2, *state2))))
                        } else {
                            (error, (handler, Token::Equiv((*site1, *state1b), (*site2, *state2b))))
                        }
                    } else {
                        warn(parameters, error, pos(565), "", Exn::Exit, (handler, nkt(&list_with_mvbdu)))
                    }
                }
                [[(site1, state1), (site2, state2)], [(site1b, state1b), (site2b, state2b)], [(site1c, state1c), (site2c, state2c)]]
                    if all_mvbdu_are_true =>
                {
                    if site1 == site1b && site1 == site1c && site2 == site2b && site2 == site2c {
                        let tok = if state1 == state1b {
                            if state1 < state1c {
                                Some(Token::Imply((*site1, *state1c), (*site2, *state2c)))
                            } else {
                                Some(Token::Imply(
                                    (*site2, if state2 == state2c { *state2b } else { *state2 }),
                                    (*site1, *state1),
                                ))
                            }
                        } else if state1 == state1c {
                            if state1 < state1b {
                                Some(Token::Imply((*site1, *state1b), (*site2, *state2b)))
                            } else {
                                Some(Token::Imply(
                                    (*site2, if state2 == state2b { *state2c } else { *state2 }),
                                    (*site1, *state1),
                                ))
                            }
                        } else if state1b == state1c {
                            if state1b < state1 {
                                Some(Token::Imply((*site1, *state1), (*site2, *state2)))
                            } else {
                                Some(Token::Imply(
                                    (*site2, if state2 == state2c { *state2b } else { *state2c }),
                                    (*site1, *state1b),
                                ))
                            }
                        } else {
                            None
                        };
                        match tok {
                            Some(t) => (error, (handler, t)),
                            None => (error, (handler, nkt(&list_with_mvbdu))),
                        }
                    } else {
                        warn(parameters, error, pos(618), "", Exn::Exit, (handler, nkt(&list_with_mvbdu)))
                    }
                }
                _ if all_mvbdu_are_true => partition(error, handler),
                _ => (error, (handler, nkt(&list_with_mvbdu))),
            }
        }
        _ if all_mvbdu_are_true => partition(error, handler),
        _ => (error, (handler, nkt(&list_with_mvbdu))),
    }
}

/// the optional arguments of `print`
#[derive(Debug, Clone, Copy)]
pub struct PrintOptions {
    pub beginning_of_sentence: bool,
    pub prompt_agent_type: bool,
    pub html_mode: bool,
    pub show_dep_with_dimmension_higher_than: i64,
}

impl PrintOptions {
    /// the defaults (`true`, `true`, `false`) with the given dimension
    pub fn new(dim_min: i64) -> Self {
        PrintOptions {
            beginning_of_sentence: true,
            prompt_agent_type: true,
            html_mode: false,
            show_dep_with_dimmension_higher_than: dim_min,
        }
    }
}

fn capitalize(s: &str) -> String {
    let mut b = s.as_bytes().to_vec();
    if let Some(c) = b.first_mut() {
        *c = c.to_ascii_uppercase();
    }
    ocaml_compat::ostr::of_bytes(&b)
}

/// the recursive `print` (on a site graph with the agent already added)
#[allow(clippy::too_many_arguments)]
fn print_rec(
    opts: PrintOptions,
    parameters: &Parameters,
    handler_kappa: &KappaHandler,
    bdu_handler: BduHandler,
    restriction_bdu: &Mvbdu,
    error: Errors,
    agent_string: &str,
    agent_type: CAgentName,
    agent_id: sg::AgentId,
    translation: &Token,
    t: &sg::T,
) -> (Errors, BduHandler) {
    let html_mode = opts.html_mode;
    let dim_min = opts.show_dep_with_dimmension_higher_than;
    let tab = if html_mode { "<PRE>         </PRE>" } else { "\t" };
    let endofline = if html_mode { "<Br>\n" } else { "\n" };
    let beginenumeration = if html_mode { "<UL>\n" } else { "" };
    let endenumeration = if html_mode { "</UL>\n" } else { "" };
    let beginenum = if html_mode { "<LI>" } else { "+" };
    let endenum = if html_mode { "</LI>\n" } else { "" };
    let cap = |s: &str| if opts.beginning_of_sentence { capitalize(s) } else { s.to_string() };
    let in_agent = |s: &str| if opts.prompt_agent_type { format!("in agent {s} ") } else { String::new() };
    let in_agent_comma = |s: &str| if opts.prompt_agent_type { format!("in agent {s}, ") } else { String::new() };
    let log = get_logger(parameters);
    let nsites = handler::get_nsites(handler_kappa);
    let mode = rp::get_backend_mode(parameters);
    let state_string = |error: Errors, site: CMvbduVar, state: CState| {
        handler::string_of_state_fully_deciphered_with_guard(parameters, error, handler_kappa, agent_type, site, state)
    };
    let site_nl = |error: Errors, site: CMvbduVar| {
        handler::string_of_site_or_guard_in_natural_language(parameters, error, handler_kappa, agent_type, site)
    };
    let guard_option = |error: Errors, h: BduHandler, m: &Option<Mvbdu>| {
        handler::print_guard_option(parameters, error, handler_kappa, h, m.as_ref())
    };
    match translation {
        Token::Range(site_type, state_list) => {
            if dim_min > 1 {
                return (error, bdu_handler);
            }
            match mode {
                ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {
                    let (error, t) = sg::add_site_or_guard(parameters, error, handler_kappa, agent_id, *site_type, t);
                    let error = sg::print(log, parameters, error, &t);
                    lfprintf!(log, " => ");
                    let should_use_bracket = state_list.len() > 1;
                    if should_use_bracket {
                        lfprintf!(log, "[ ");
                    }
                    let (error, bdu_handler, _) = state_list.iter().fold(
                        (error, bdu_handler, false),
                        |(error, bdu_handler, bool), (state, mvbdu)| {
                            if bool {
                                lfprintf!(log, " v ");
                            }
                            let (error, t) =
                                sg::add_state_or_guard(parameters, error, handler_kappa, agent_id, *site_type, *state, &t);
                            let error = sg::print(log, parameters, error, &t);
                            let (error, bdu_handler) = guard_option(error, bdu_handler, mvbdu);
                            (error, bdu_handler, true)
                        },
                    );
                    if should_use_bracket {
                        lfprintf!(log, " ]");
                    }
                    loggers::print_newline(log);
                    (error, bdu_handler)
                }
                ReachabilityOutput::NaturalLanguage => {
                    let (error2, site_string) = site_nl(error.clone(), *site_type);
                    let error = cp(parameters, error, error2, 768);
                    let prefix = get_prefix(parameters);
                    match state_list.as_slice() {
                        [] => warn(parameters, error, pos(809), "", Exn::Exit, bdu_handler),
                        [(state, mvbdu)] => {
                            let (error2, ss) = state_string(error.clone(), *site_type, *state);
                            let error = cp(parameters, error, error2, 817);
                            let (error, bdu_handler) = match mvbdu {
                                None => {
                                    lfprintf!(
                                        log,
                                        "%s%s %sis always %s",
                                        prefix,
                                        cap(&site_string).as_str(),
                                        in_agent(agent_string).as_str(),
                                        ss.as_str()
                                    );
                                    (error, bdu_handler)
                                }
                                Some(mvbdu) => {
                                    lfprintf!(
                                        log,
                                        "%s%s %scan only be %s but only if ",
                                        prefix,
                                        cap(&site_string).as_str(),
                                        in_agent(agent_string).as_str(),
                                        ss.as_str()
                                    );
                                    handler::print_guard_mvbdu(parameters, error, handler_kappa, bdu_handler, mvbdu)
                                }
                            };
                            lfprintf!(log, ".%s", endofline);
                            (error, bdu_handler)
                        }
                        [(state1, mvbdu1), (state2, mvbdu2)] => {
                            let (error2, ss1) = state_string(error.clone(), *site_type, *state1);
                            let error = cp(parameters, error, error2, 846);
                            let (error2, ss2) = state_string(error.clone(), *site_type, *state2);
                            let error = cp(parameters, error, error2, 854);
                            lfprintf!(
                                log,
                                "%s%s %sranges over %s",
                                prefix,
                                cap(&site_string).as_str(),
                                in_agent(agent_string).as_str(),
                                ss1.as_str()
                            );
                            let (error, bdu_handler) = guard_option(error, bdu_handler, mvbdu1);
                            lfprintf!(log, "\n             and %s", ss2.as_str());
                            let (error, bdu_handler) = guard_option(error, bdu_handler, mvbdu2);
                            lfprintf!(log, ".%s", endofline);
                            (error, bdu_handler)
                        }
                        list => {
                            lfprintf!(
                                log,
                                "%s%s %sranges over",
                                prefix,
                                cap(&site_string).as_str(),
                                in_agent(agent_string).as_str()
                            );
                            // aux
                            let mut error = error;
                            let mut bdu_handler = bdu_handler;
                            let n = list.len();
                            for (k, (state, mvbdu)) in list.iter().enumerate() {
                                let (error2, ss) = state_string(error.clone(), *site_type, *state);
                                if k + 1 == n {
                                    error = cp(parameters, error, error2, 781);
                                    lfprintf!(log, " and %s", ss.as_str());
                                    let (e, h) = guard_option(error, bdu_handler, mvbdu);
                                    lfprintf!(log, ".%s", endofline);
                                    return (e, h);
                                }
                                error = cp(parameters, error, error2, 797);
                                lfprintf!(log, " %s", ss.as_str());
                                let (e, h) = guard_option(error, bdu_handler, mvbdu);
                                error = e;
                                bdu_handler = h;
                                lfprintf!(log, ",");
                            }
                            warn(parameters, error, pos(773), "", Exn::Exit, bdu_handler)
                        }
                    }
                }
            }
        }
        Token::Equiv((site1, state1), (site2, state2)) | Token::Imply((site1, state1), (site2, state2)) => {
            if dim_min > 2 {
                return (error, bdu_handler);
            }
            let equiv = matches!(translation, Token::Equiv(_, _));
            let lines = if equiv { [924, 932, 940, 948] } else { [999, 1007, 1015, 1023] };
            match mode {
                ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {
                    let (error, t1) = sg::add_state_or_guard(parameters, error, handler_kappa, agent_id, *site1, *state1, t);
                    // Equiv adds the second state to `t`, Imply to `t'`
                    let base = if equiv { t } else { &t1 };
                    let (error, t2) = sg::add_state_or_guard(parameters, error, handler_kappa, agent_id, *site2, *state2, base);
                    let error = sg::print(log, parameters, error, &t1);
                    lfprintf!(log, if equiv { " <=> " } else { " => " });
                    let error = sg::print(log, parameters, error, &t2);
                    loggers::print_newline(log);
                    (error, bdu_handler)
                }
                ReachabilityOutput::NaturalLanguage => {
                    let (error2, site_string1) = site_nl(error.clone(), *site1);
                    let error = cp(parameters, error, error2, lines[0]);
                    let (error2, state_string1) = state_string(error.clone(), *site1, *state1);
                    let error = cp(parameters, error, error2, lines[1]);
                    let (error2, site_string2) = site_nl(error.clone(), *site2);
                    let error = cp(parameters, error, error2, lines[2]);
                    let (error2, state_string2) = state_string(error.clone(), *site2, *state2);
                    let error = cp(parameters, error, error2, lines[3]);
                    if equiv {
                        lfprintf!(
                            log,
                            "%s%s%s is %s, if and only if, %s is %s.%s",
                            get_prefix(parameters),
                            cap(&in_agent_comma(agent_string)).as_str(),
                            site_string1.as_str(),
                            state_string1.as_str(),
                            site_string2.as_str(),
                            state_string2.as_str(),
                            endofline
                        );
                    } else {
                        lfprintf!(
                            log,
                            "%s%s%s is %s whenever %s is %s.%s",
                            get_prefix(parameters),
                            cap(&in_agent_comma(agent_string)).as_str(),
                            site_string2.as_str(),
                            state_string2.as_str(),
                            site_string1.as_str(),
                            state_string1.as_str(),
                            endofline
                        );
                    }
                    (error, bdu_handler)
                }
            }
        }
        Token::Partition(v, list) => {
            let (error, site_string) = site_nl(error, *v);
            let parameters = rp::update_prefix(parameters, tab);
            list.iter().fold((error, bdu_handler), |(error, bdu_handler), (a, list)| {
                let (error, parameters) = match rp::get_backend_mode(&parameters) {
                    ReachabilityOutput::NaturalLanguage => {
                        let (error, ss) = handler::string_of_state_fully_deciphered_with_guard(
                            &parameters,
                            error,
                            handler_kappa,
                            agent_type,
                            *v,
                            *a,
                        );
                        lfprintf!(
                            log,
                            "%swhen %s is equal to %s, then:%s%s",
                            get_prefix(&parameters),
                            site_string.as_str(),
                            ss.as_str(),
                            endofline,
                            beginenumeration
                        );
                        let p = rp::update_prefix(&parameters, &format!("{tab}{beginenum} "));
                        (error, p)
                    }
                    ReachabilityOutput::Kappa | ReachabilityOutput::Raw => (error, parameters.clone()),
                };
                let (error, t2) = sg::add_state_or_guard(&parameters, error, handler_kappa, agent_id, *v, *a, t);
                let (error, bdu_handler) = list.iter().fold((error, bdu_handler), |(error, bdu_handler), token| {
                    let opts2 = PrintOptions {
                        beginning_of_sentence: false,
                        prompt_agent_type: false,
                        html_mode,
                        show_dep_with_dimmension_higher_than: 0,
                    };
                    let (error, bdu_handler) = print_rec(
                        opts2,
                        &parameters,
                        handler_kappa,
                        bdu_handler,
                        restriction_bdu,
                        error,
                        agent_string,
                        agent_type,
                        agent_id,
                        token,
                        &t2,
                    );
                    lfprintf!(log, "%s", endenum);
                    (error, bdu_handler)
                });
                lfprintf!(log, "%s", endenumeration);
                (error, bdu_handler)
            })
        }
        Token::NoKnownTranslation(list) => match mode {
            ReachabilityOutput::Kappa | ReachabilityOutput::Raw => {
                let error = sg::print(log, parameters, error, t);
                let prefix = "   ";
                lfprintf!(log, " =>\n%s[\n", prefix);
                let prefix2 = prefix;
                let prefix = "\t";
                let (error, bdu_handler, _) =
                    list.iter().fold((error, bdu_handler, false), |(error, bdu_handler, bool), (state_list, mvbdu)| {
                        lfprintf!(log, "%s%s", prefix, if bool { "v " } else { "  " });
                        let (error, t2) = state_list.iter().fold((error, t.clone()), |(error, t), (site, state)| {
                            sg::add_state_or_guard(parameters, error, handler_kappa, agent_id, *site, *state, &t)
                        });
                        let error = sg::print(log, parameters, error, &t2);
                        let (error, bdu_handler) = guard_option(error, bdu_handler, mvbdu);
                        loggers::print_newline(log);
                        (error, bdu_handler, true)
                    });
                lfprintf!(log, "%s]\n", prefix2);
                (error, bdu_handler)
            }
            ReachabilityOutput::NaturalLanguage => match list.as_slice() {
                [] => (error, bdu_handler),
                [(head, _), ..] => {
                    let n = head.len() as i64;
                    if n < dim_min {
                        return (error, bdu_handler);
                    }
                    lfprintf!(log, "%s%s", get_prefix(parameters), cap(&in_agent_comma(agent_string)).as_str());
                    let error = match head.as_slice() {
                        [] | [_] => warn(parameters, error, pos(1163), "", Exn::Exit, ()).0,
                        [(a, _), b @ ..] => {
                            let (error, string) = site_nl(error, *a);
                            lfprintf!(log, "%s", string.as_str());
                            // aux
                            let mut error = error;
                            let mut rest = b;
                            loop {
                                match rest {
                                    [(a, _)] => {
                                        let (e, string) = site_nl(error, *a);
                                        lfprintf!(log, ", and %s, ", string.as_str());
                                        break e;
                                    }
                                    [] => break warn(parameters, error, pos(1153), "", Exn::Exit, ()).0,
                                    [(a, _), tail @ ..] => {
                                        let (e, string) = site_nl(error, *a);
                                        lfprintf!(log, ", %s", string.as_str());
                                        error = e;
                                        rest = tail;
                                    }
                                }
                            }
                        }
                    };
                    lfprintf!(log, "are entangled by the following %i-d relationship:%s", n, endofline);
                    let parameters = rp::update_prefix(parameters, "\t");
                    list.iter().fold((error, bdu_handler), |(error, bdu_handler), (l, mvbdu)| {
                        let (error, bdu_handler, bool) =
                            l.iter().fold((error, bdu_handler, false), |(error, bdu_handler, bool), (site_type, state)| {
                                let (error2, site_string) = match site_or_guard_p_of_mvbdu_var(*site_type, nsites) {
                                    CSiteOrGuardP::Site(s) => handler::string_of_site(
                                        &parameters,
                                        error.clone(),
                                        handler_kappa,
                                        None,
                                        false,
                                        agent_type,
                                        s,
                                    ),
                                    CSiteOrGuardP::GuardP(_) => {
                                        warn(&parameters, error.clone(), pos(1194), "", Exn::Exit, String::new())
                                    }
                                };
                                let error = cp(&parameters, error, error2, 1199);
                                let (error2, ss) = handler::string_of_state_fully_deciphered_with_guard(
                                    &parameters,
                                    error.clone(),
                                    handler_kappa,
                                    agent_type,
                                    *site_type,
                                    *state,
                                );
                                let error = cp(&parameters, error, error2, 1208);
                                if bool {
                                    lfprintf!(log, ",");
                                } else {
                                    lfprintf!(log, "%s%s(", get_prefix(&parameters), agent_string);
                                }
                                lfprintf!(log, "%s%s", site_string.as_str(), ss.as_str());
                                (error, bdu_handler, true)
                            });
                        if bool {
                            lfprintf!(log, ")");
                        }
                        let (error, bdu_handler) =
                            handler::print_guard_option(&parameters, error, handler_kappa, bdu_handler, mvbdu.as_ref());
                        if bool {
                            lfprintf!(log, "%s", endofline);
                        }
                        (error, bdu_handler)
                    })
                }
            },
        },
    }
}

/// `convert_views_internal_constraints_list_aux`
#[allow(clippy::too_many_arguments)]
fn convert_aux(
    dim_min: i64,
    parameters: &Parameters,
    handler_kappa: &KappaHandler,
    error: Errors,
    agent_string: &str,
    agent_type: CAgentName,
    agent_id: sg::AgentId,
    translation: &Token,
    t: &sg::T,
    current_list: Vec<Lemma<sg::T>>,
    bdu_handler: BduHandler,
) -> (Errors, BduHandler, Vec<Lemma<sg::T>>) {
    let mode = rp::get_backend_mode(parameters);
    let kappa = matches!(mode, ReachabilityOutput::Kappa | ReachabilityOutput::Raw);
    let formula_opt = |error: Errors, h: BduHandler, m: &Option<Mvbdu>| -> (Errors, BduHandler, Option<Formula<String>>) {
        handler::mvbdu_to_string_formula_option(parameters, error, handler_kappa, h, m.as_ref())
    };
    match translation {
        Token::Range(site_type, state_list) => {
            if dim_min > 1 || !kappa {
                return (error, bdu_handler, current_list);
            }
            let (error, t) = sg::add_site_or_guard(parameters, error, handler_kappa, agent_id, *site_type, t);
            let (error3, bdu_handler, refinement) = state_list.iter().fold(
                (error.clone(), bdu_handler, Vec::new()),
                |(error, bdu_handler, c_list), (state, mvbdu)| {
                    let (error2, t2) =
                        sg::add_state_or_guard(parameters, error.clone(), handler_kappa, agent_id, *site_type, *state, &t);
                    let error = cp(parameters, error, error2, 1267);
                    let (error, bdu_handler, formula) = formula_opt(error, bdu_handler, mvbdu);
                    (error, bdu_handler, cons((t2, formula), c_list))
                },
            );
            let lemma = Lemma { hyp: t, refinement };
            let current_list = cons(lemma, current_list);
            let error = cp(parameters, error, error3, 1280);
            (error, bdu_handler, current_list)
        }
        Token::Equiv((site1, state1), (site2, state2)) | Token::Imply((site1, state1), (site2, state2)) => {
            if dim_min > 2 || !kappa {
                return (error, bdu_handler, current_list);
            }
            let equiv = matches!(translation, Token::Equiv(_, _));
            let (l1, l2) = if equiv { (1296, 1306) } else { (1327, 1337) };
            let (error2, t1) = sg::add_state_or_guard(parameters, error.clone(), handler_kappa, agent_id, *site1, *state1, t);
            let error = cp(parameters, error, error2, l1);
            let base = if equiv { t } else { &t1 };
            let (error3, t2) = sg::add_state_or_guard(parameters, error.clone(), handler_kappa, agent_id, *site2, *state2, base);
            let error = cp(parameters, error, error3, l2);
            let lemma = Lemma { hyp: t1, refinement: vec![(t2, None)] };
            let mut current_list = cons(lemma, current_list);
            current_list.reverse();
            (error, bdu_handler, current_list)
        }
        Token::Partition(site_type, list) => {
            list.iter().fold((error, bdu_handler, current_list), |(error, bdu_handler, current_list), (state, list)| {
                let (error2, t2) =
                    sg::add_state_or_guard(parameters, error.clone(), handler_kappa, agent_id, *site_type, *state, t);
                let error = cp(parameters, error, error2, 1359);
                let (error3, bdu_handler, current_list) =
                    list.iter().fold((error.clone(), bdu_handler, current_list), |(error, bdu_handler, current_list), token| {
                        convert_aux(
                            0,
                            parameters,
                            handler_kappa,
                            error,
                            agent_string,
                            agent_type,
                            agent_id,
                            token,
                            &t2,
                            current_list,
                            bdu_handler,
                        )
                    });
                let error = cp(parameters, error, error3, 1373);
                (error, bdu_handler, current_list)
            })
        }
        Token::NoKnownTranslation(list) => {
            if !kappa {
                return (error, bdu_handler, current_list);
            }
            let (error3, bdu_handler, refinement) =
                list.iter().fold((error.clone(), bdu_handler, Vec::new()), |(error, bdu_handler, acc), (state_list, mvbdu)| {
                    let (error, t2) = state_list.iter().fold((error, t.clone()), |(error, t2), (site, state)| {
                        let (error2, t2) =
                            sg::add_state_or_guard(parameters, error.clone(), handler_kappa, agent_id, *site, *state, &t2);
                        (cp(parameters, error, error2, 1396), t2)
                    });
                    let (error, bdu_handler, formula) = formula_opt(error, bdu_handler, mvbdu);
                    (error, bdu_handler, cons((t2, formula), acc))
                });
            let error = cp(parameters, error, error3, 1411);
            let lemma = Lemma { hyp: t.clone(), refinement };
            (error, bdu_handler, cons(lemma, current_list))
        }
    }
}

/// `convert_views_internal_constraints_list ~show_dep_with_dimmension_higher_than
/// parameters handler_kappa bdu_handler error agent_string agent_type translation current_list`
#[allow(clippy::too_many_arguments)]
pub fn convert_views_internal_constraints_list(
    dim_min: i64,
    parameters: &Parameters,
    handler_kappa: &KappaHandler,
    bdu_handler: BduHandler,
    error: Errors,
    agent_string: &str,
    agent_type: CAgentName,
    translation: &Token,
    current_list: Vec<Lemma<sg::T>>,
) -> (Errors, BduHandler, Vec<Lemma<sg::T>>) {
    let t = sg::empty();
    let (error2, agent_id, t) = sg::add_agent(parameters, error.clone(), handler_kappa, agent_type, &t);
    let error = cp(parameters, error, error2, 1433);
    match translation {
        Token::Range(site, _) => {
            let (error, t) = sg::add_site_or_guard(parameters, error, handler_kappa, agent_id, *site, &t);
            let (error, bdu_handler, current_list) = convert_aux(
                dim_min,
                parameters,
                handler_kappa,
                error,
                agent_string,
                agent_type,
                agent_id,
                translation,
                &t,
                current_list,
                bdu_handler,
            );
            (error, bdu_handler, current_list)
        }
        _ => convert_aux(
            dim_min,
            parameters,
            handler_kappa,
            error,
            agent_string,
            agent_type,
            agent_id,
            translation,
            &t,
            current_list,
            bdu_handler,
        ),
    }
}

/// `print ?beginning_of_sentence ?prompt_agent_type ?html_mode
/// ~show_dep_with_dimmension_higher_than parameters handler_kappa bdu_handler
/// restriction_bdu error agent_string agent_type translation`
#[allow(clippy::too_many_arguments)]
pub fn print(
    opts: PrintOptions,
    parameters: &Parameters,
    handler_kappa: &KappaHandler,
    bdu_handler: BduHandler,
    restriction_bdu: &Mvbdu,
    error: Errors,
    agent_string: &str,
    agent_type: CAgentName,
    translation: &Token,
) -> (Errors, BduHandler) {
    let t = sg::empty();
    let (error, id, t) = sg::add_agent(parameters, error, handler_kappa, agent_type, &t);
    print_rec(
        opts,
        parameters,
        handler_kappa,
        bdu_handler,
        restriction_bdu,
        error,
        agent_string,
        agent_type,
        id,
        translation,
        &t,
    )
}
