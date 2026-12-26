//! Port of core/KaSa_rep/reachability_analysis/covering_classes_main.ml:
//! the covering classes of each agent (the sites some rule tests
//! together), cleaned of the classes included in another one, and the
//! site <-> mvbdu variable correspondence of each class.

use crate::common_map;
use crate::covering_classes_type::{
    self as cct, AgentCvMap, CoveringClasses, CvId, CvIdNearlyInfIntStorageImperatif as CvS, CvSet,
    DUMMY_CV_ID, PairDic, PredicateCoveringClasses, Remanent, get_pair_agent_cv,
};
use kappa_kasa::frontend::cckappa_sig::{Agent, Compil, DiffViews, KappaHandler, Views};
use kappa_kasa::frontend::ckappa_sig::{
    AgentSiteOrGuardMap, CGuardParameter, CMvbduVar, CSiteName, CSiteOrGuardP, DUMMY_MVBDU_VAR_1,
    QuickNearlyInf, SiteMap, SiteOrGuardSet, get_list_of_guard_parameters,
};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_logger, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif as N, QuickNearlyInfImperatif as Q, Storage};
use kappa_toolset::map_wrapper::{map as wmap, set as wset};
use kappa_logging::lfprintf;

const FILE: &str = "core/KaSa_rep/reachability_analysis/covering_classes_main.ml";

type DiffAgent = kappa_kasa::frontend::cckappa_sig::ProperAgent<
    SiteMap<
        kappa_kasa::frontend::cckappa_sig::Port<
            kappa_kasa::frontend::cckappa_sig::Interval<kappa_kasa::frontend::ckappa_sig::CState>,
        >,
    >,
>;

pub const TRACE: bool = false;

/// `compare_unit_covering_class_id _ _`
fn compare_unit_covering_class_id<A>(_: &A, _: &A) -> i64 {
    DUMMY_CV_ID
}

/// `collect_modified_map parameters error kappa_handler diff_reverse store_modified_map`
pub fn collect_modified_map(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    diff_reverse: &DiffViews,
    store_modified_map: QuickNearlyInf<SiteMap<CSiteName>>,
) -> (Errors, QuickNearlyInf<SiteMap<CSiteName>>) {
    ok(Q::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              _agent_id,
              site_modif: DiffAgent,
              store_modified_map: QuickNearlyInf<SiteMap<CSiteName>>| {
            let agent_type = site_modif.agent_name;
            let (error, old_map) =
                match Q::unsafe_get(parameters, error, agent_type, &store_modified_map)? {
                    (error, None) => (error, SiteMap::empty()),
                    (error, Some(m)) => (error, m),
                };
            let (error2, new_map) =
                site_modif
                    .agent_interface
                    .fold(
                        (error.clone(), old_map),
                        &mut |site, _port, (error, current_map)| {
                            let (error, b) = handler::is_counter(
                                parameters,
                                error,
                                kappa_handler,
                                agent_type,
                                *site,
                            );
                            if b {
                                (error, current_map)
                            } else {
                                wmap::add_or_overwrite(
                                    parameters,
                                    error,
                                    *site,
                                    *site,
                                    &current_map,
                                )
                            }
                        },
                    );
            let error = check_point(parameters, error, error2, (FILE, 53), "", Exn::Exit);
            let (error2, store_modified_map) = if new_map.is_empty() {
                (error.clone(), store_modified_map)
            } else {
                Q::set(
                    parameters,
                    error.clone(),
                    agent_type,
                    new_map,
                    store_modified_map,
                )?
            };
            let error = check_point(parameters, error, error2, (FILE, 66), "", Exn::Exit);
            Ok((error, store_modified_map))
        },
        diff_reverse,
        store_modified_map,
    ))
}

/// `collect_covering_classes_regular parameters error kappa_handler views diff_reverse store_result`
pub fn collect_covering_classes_regular(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    views: &Views,
    diff_reverse: &DiffViews,
    store_result: QuickNearlyInf<Vec<Vec<CSiteName>>>,
) -> (Errors, QuickNearlyInf<Vec<Vec<CSiteName>>>) {
    type St = QuickNearlyInf<Vec<Vec<CSiteName>>>;
    ok(Q::fold2_common(
        parameters,
        error,
        &mut |parameters,
              error,
              _agent_id,
              agent: Agent,
              site_modif: DiffAgent,
              store_result: St| {
            if site_modif.agent_interface.is_empty() {
                return Ok((error, store_result));
            }
            match agent {
                Agent::Ghost | Agent::UnknownAgent(..) => Ok((error, store_result)),
                Agent::DeadAgent(agent, ..) | Agent::Agent(agent) => {
                    let agent_type = agent.agent_name;
                    // the sites, decreasing
                    let (error, site_list) = agent.agent_interface.fold(
                        (error, Vec::new()),
                        &mut |site, _, (error, mut current_list)| {
                            let (error, b) = handler::is_counter(
                                parameters,
                                error,
                                kappa_handler,
                                agent_type,
                                *site,
                            );
                            if !b {
                                current_list.insert(0, *site);
                            }
                            (error, current_list)
                        },
                    );
                    if site_list.is_empty() {
                        return Ok((error, store_result));
                    }
                    let (error, mut old_list) =
                        match Q::unsafe_get(parameters, error, agent_type, &store_result)? {
                            (error, None) => (error, Vec::new()),
                            (error, Some(l)) => (error, l),
                        };
                    let mut rev = site_list;
                    rev.reverse();
                    old_list.insert(0, rev);
                    Q::set(parameters, error, agent_type, old_list, store_result)
                }
            }
        },
        views,
        diff_reverse,
        store_result,
    ))
}

/// `collect_covering_classes_side_effects parameters error _kappa_handler remove store_result`
pub fn collect_covering_classes_side_effects(
    parameters: &Parameters,
    error: Errors,
    remove: &[(
        kappa_kasa::frontend::ckappa_sig::CAgentId,
        kappa_kasa::frontend::cckappa_sig::ProperAgent<
            kappa_kasa::frontend::cckappa_sig::Interface<()>,
        >,
        Vec<CSiteName>,
    )],
    store_result: QuickNearlyInf<Vec<Vec<CSiteName>>>,
) -> (Errors, QuickNearlyInf<Vec<Vec<CSiteName>>>) {
    let mut acc = (error, store_result);
    for (_, agent, list) in remove {
        let (error, store_result) = acc;
        // increasing
        let declared: Vec<CSiteName> =
            agent
                .agent_interface
                .fold(Vec::new(), &mut |site, _, mut l| {
                    l.push(*site);
                    l
                });
        let (error, mut new_list) = match ok(Q::unsafe_get(
            parameters,
            error,
            agent.agent_name,
            &store_result,
        )) {
            (error, None) => (error, Vec::new()),
            (error, Some(l)) => (error, l),
        };
        for site in list {
            // List.merge compare declared [site]
            let pos = declared.iter().take_while(|d| *d <= site).count();
            let mut merged = declared.clone();
            merged.insert(pos, *site);
            new_list.insert(0, merged);
        }
        acc = ok(Q::set(
            parameters,
            error,
            agent.agent_name,
            new_list,
            store_result,
        ));
    }
    acc
}

/// `scan_rule_covering_classes parameters error kappa_handler rule classes`
pub fn scan_rule_covering_classes(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    rule: &kappa_kasa::frontend::cckappa_sig::Rule,
    classes: CoveringClasses,
) -> (Errors, CoveringClasses) {
    let (error, store_modified_map) = collect_modified_map(
        parameters,
        error,
        kappa_handler,
        &rule.diff_reverse,
        classes.store_modified_map,
    );
    let (error, store_covering_classes) = collect_covering_classes_regular(
        parameters,
        error,
        kappa_handler,
        &rule.rule_lhs.views,
        &rule.diff_reverse,
        classes.store_covering_classes,
    );
    let (error, store_covering_classes) = collect_covering_classes_side_effects(
        parameters,
        error,
        &rule.actions.remove,
        store_covering_classes,
    );
    (
        error,
        CoveringClasses {
            store_modified_map,
            store_covering_classes,
        },
    )
}

/// `scan_rule_set_covering_classes parameters error handler rules`
pub fn scan_rule_set_covering_classes(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rules: &<N as Storage>::T<kappa_kasa::frontend::cckappa_sig::EnrichedRule>,
) -> (Errors, CoveringClasses) {
    let n_agents = handler.nagents;
    let (error, init_modif_map) = ok(Q::create_biggest_key(parameters, error, n_agents));
    let (error, init_class) = ok(Q::create_biggest_key(parameters, error, n_agents));
    // add each singleton as a covering class
    let (error, init_class) = ok(N::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              agent_type,
              b: kappa_kasa::frontend::ckappa_sig::SiteDic,
              init_class: QuickNearlyInf<Vec<Vec<CSiteName>>>| {
            type St = QuickNearlyInf<Vec<Vec<CSiteName>>>;
            let r = kappa_kasa::frontend::ckappa_sig::SiteDic::fold(
                &mut |_, _, b, acc: Result<(Errors, St), Exn>| {
                    let (error, init_class) = acc?;
                    let (error, bool) =
                        handler::is_counter(parameters, error, handler, agent_type, b);
                    if bool {
                        Ok((error, init_class))
                    } else {
                        let (error, l2) =
                            match Q::unsafe_get(parameters, error, agent_type, &init_class)? {
                                (error, None) => (error, vec![vec![b]]),
                                (error, Some(mut l)) => {
                                    l.insert(0, vec![b]);
                                    (error, l)
                                }
                            };
                        Q::set(parameters, error, agent_type, l2, init_class)
                    }
                },
                &b,
                Ok((error, init_class)),
            );
            let (error, init_class) = r?;
            Ok((error, init_class))
        },
        &handler.sites,
        init_class,
    ));
    let init_class = CoveringClasses {
        store_modified_map: init_modif_map,
        store_covering_classes: init_class,
    };
    ok(N::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              _rule_id,
              rule: kappa_kasa::frontend::cckappa_sig::EnrichedRule,
              classes| {
            Ok(scan_rule_covering_classes(
                parameters,
                error,
                handler,
                &rule.e_rule_c_rule,
                classes,
            ))
        },
        rules,
        init_class,
    ))
}

/// `length_sorted l`
pub fn length_sorted(l: &[Vec<CSiteName>]) -> Vec<Vec<CSiteName>> {
    // List.rev_map, List.sort (stable) on the length, List.rev_map
    let mut v: Vec<Vec<CSiteName>> = l.iter().rev().cloned().collect();
    v.sort_by_key(|x| x.len());
    v.reverse();
    v
}

/// `store_remanent parameters error covering_class _modified_map remanent nr_guard_parameters`
pub fn store_remanent(
    parameters: &Parameters,
    error: Errors,
    covering_class: &[CSiteName],
    remanent: &Remanent,
    nr_guard_parameters: CGuardParameter,
) -> (Errors, Remanent) {
    let guard_p_list = get_list_of_guard_parameters(nr_guard_parameters);
    let covering_class_with_guard_p: Vec<CSiteOrGuardP> = covering_class
        .iter()
        .map(|x| CSiteOrGuardP::Site(*x))
        .chain(guard_p_list.into_iter().map(CSiteOrGuardP::GuardP))
        .collect();
    let pointer_backward = remanent.store_pointer_backward.clone();
    let good_covering_class = &remanent.store_dic;
    let (error, output) = PairDic::allocate(
        parameters,
        error,
        &mut compare_unit_covering_class_id,
        covering_class_with_guard_p,
        (),
        &mut |_| (),
        good_covering_class,
    );
    let (error, (cv_id, store_dic)) = match output {
        Some((id, _, _, dic)) => (error, (id, dic)),
        None => warn(
            parameters,
            error,
            (FILE, 301),
            "",
            Exn::Exit,
            (DUMMY_CV_ID, good_covering_class.clone()),
        ),
    };
    let mut acc = (error, pointer_backward);
    for old_cv_id in covering_class {
        let (error, pointer_backward) = acc;
        let (error, old_cv_set) = match ok(N::unsafe_get(
            parameters,
            error,
            *old_cv_id,
            &pointer_backward,
        )) {
            (error, None) => (error, CvSet::empty()),
            (error, Some(s)) => (error, s),
        };
        let (error2, new_cv_set) = wset::add(parameters, error.clone(), cv_id, &old_cv_set);
        let error = check_point(parameters, error, error2, (FILE, 322), "", Exn::Exit);
        acc = ok(N::set(
            parameters,
            error,
            *old_cv_id,
            new_cv_set,
            pointer_backward,
        ));
    }
    let (error, pointer_backward) = acc;
    (
        error,
        Remanent {
            store_pointer_backward: pointer_backward,
            store_dic,
        },
    )
}

/// `clean_classes parameters error covering_classes modified_map nr_guard_parameters`
pub fn clean_classes(
    parameters: &Parameters,
    error: Errors,
    covering_classes: &[Vec<CSiteName>],
    nr_guard_parameters: CGuardParameter,
) -> (Errors, Remanent) {
    let (error, init_pointer) = ok(N::create(parameters, error, 0));
    let init_store_dic = PairDic::init();
    let init_remanent = Remanent {
        store_pointer_backward: init_pointer,
        store_dic: init_store_dic,
    };
    let current_covering_classes = length_sorted(covering_classes);
    let mut acc = (error, init_remanent);
    for covering_class in &current_covering_classes {
        let (error, remanent) = acc;
        acc = match covering_class.split_first() {
            None => (error, remanent),
            Some((t, tl)) => {
                let pointer_backward = &remanent.store_pointer_backward;
                let (error, potential_supersets) =
                    match ok(N::unsafe_get(parameters, error, *t, pointer_backward)) {
                        (error, None) => (error, CvSet::empty()),
                        (error, Some(set)) => (error, set),
                    };
                if potential_supersets.is_empty() {
                    store_remanent(
                        parameters,
                        error,
                        covering_class,
                        &remanent,
                        nr_guard_parameters,
                    )
                } else {
                    // `aux error to_visit potential_supersets`: the error
                    // log is threaded through the iterations (UB-115;
                    // upstream each one restarted from the closure's log,
                    // dropping the errors of the previous ones)
                    let mut to_visit = tl;
                    let mut potential_supersets = potential_supersets;
                    let mut error = error;
                    loop {
                        match to_visit.split_first() {
                            None => break (error, remanent),
                            Some((t2, tl2)) => {
                                let (e, potential_supersets2) = match ok(N::unsafe_get(
                                    parameters,
                                    error,
                                    *t2,
                                    pointer_backward,
                                )) {
                                    (error, None) => (error, CvSet::empty()),
                                    (error, Some(set)) => (error, set),
                                };
                                let (error2, potential_superset) = wset::inter(
                                    parameters,
                                    e.clone(),
                                    &potential_supersets,
                                    &potential_supersets2,
                                );
                                error = check_point(
                                    parameters,
                                    e,
                                    error2,
                                    (FILE, 417),
                                    "",
                                    Exn::Exit,
                                );
                                if potential_superset.is_empty() {
                                    break store_remanent(
                                        parameters,
                                        error,
                                        covering_class,
                                        &remanent,
                                        nr_guard_parameters,
                                    );
                                }
                                to_visit = tl2;
                                potential_supersets = potential_superset;
                            }
                        }
                    }
                }
            }
        };
    }
    acc
}

/// `scan_rule_set_remanent parameters error handler rules`
pub fn scan_rule_set_remanent(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rules: &<N as Storage>::T<kappa_kasa::frontend::cckappa_sig::EnrichedRule>,
) -> (Errors, QuickNearlyInf<Remanent>) {
    let (error, init_result) = ok(Q::create(parameters, error, 0));
    let (error, store_covering_classes) =
        scan_rule_set_covering_classes(parameters, error, handler, rules);
    let result_covering_classes = &store_covering_classes.store_covering_classes;
    ok(Q::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              agent_type,
              covering_class: Vec<Vec<CSiteName>>,
              init_remanent: QuickNearlyInf<Remanent>| {
            let (error, _modified_map) = match Q::unsafe_get(
                parameters,
                error,
                agent_type,
                &store_covering_classes.store_modified_map,
            )? {
                (error, None) => (error, SiteMap::empty()),
                (error, Some(m)) => (error, m),
            };
            let (error, store_remanent_dic) = clean_classes(
                parameters,
                error,
                &covering_class,
                handler::get_nr_guard_parameters(handler),
            );
            let (error, get_number_cv) =
                PairDic::last_entry(parameters, error, &store_remanent_dic.store_dic);
            let number_cv = cct::int_of_cv_id(get_number_cv) + 1;
            // UB-115: the errors of the dump are kept and it prints on the
            // logger (upstream: dropped, and printed on stdout)
            let error = if parameters.marshalisable_parameters.dump_site_dependencies {
                let parameters = update_prefix(parameters, "");
                let logger = get_logger(&parameters);
                let (error, agent_string) =
                    handler::string_of_agent(&parameters, error, handler, agent_type);
                PairDic::iter(
                    &parameters,
                    error,
                    &mut |parameters, error, elt_id, site_type_list, _, _| {
                        lfprintf!(
                            logger,
                            "%s",
                            format!("Potential dependencies between sites:Number of covering classes:{number_cv}\n")
                                .as_str()
                        );
                        lfprintf!(
                            logger,
                            "%s",
                            format!(
                                "Potential dependencies between sites:\nagent_type:{agent_type}:{agent_string}:covering_class_id:{}\n",
                                cct::int_of_cv_id(elt_id)
                            )
                            .as_str()
                        );
                        let mut error = error;
                        for site_type in site_type_list {
                            let (e, site_string) = handler::string_of_site_or_guard(
                                parameters, error, handler, None, false, agent_type, *site_type,
                            );
                            error = e;
                            match site_type {
                                CSiteOrGuardP::Site(s) => {
                                    lfprintf!(logger, "%s", format!("site_type:{s}:{site_string}\n").as_str())
                                }
                                CSiteOrGuardP::GuardP(g) => {
                                    lfprintf!(logger, "%s", format!("guard_parameter:{g}:{site_string}\n").as_str())
                                }
                            }
                        }
                        error
                    },
                    &store_remanent_dic.store_dic,
                )
            } else {
                error
            };
            Q::set(
                parameters,
                error,
                agent_type,
                store_remanent_dic,
                init_remanent,
            )
        },
        result_covering_classes,
        init_result,
    ))
}

/// `covering_classes parameters error handler cc_compil`
pub fn covering_classes(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    cc_compil: &Compil,
) -> (Errors, QuickNearlyInf<Remanent>) {
    let parameters = update_prefix(parameters, "agent_type:");
    scan_rule_set_remanent(&parameters, error, handler, &cc_compil.rules)
}

/// `init_predicate_covering_classes parameters error`
pub fn init_predicate_covering_classes(
    parameters: &Parameters,
    error: Errors,
) -> (Errors, PredicateCoveringClasses) {
    let (error, init_covering_classes) = ok(Q::create(parameters, error, 0));
    let (error, init_remanent_triple) = ok(Q::create(parameters, error, 0));
    let (error, init_site_correspondence) = ok(Q::create(parameters, error, 0));
    (
        error,
        PredicateCoveringClasses {
            store_covering_classes_predicate: init_covering_classes,
            store_list_of_site_type_in_covering_classes: AgentCvMap::empty(),
            store_covering_classes_id: AgentSiteOrGuardMap::empty(),
            store_remanent_triple: init_remanent_triple,
            site_correspondence: init_site_correspondence,
        },
    )
}

/// `site_covering_classes parameters error covering_classes`
pub fn site_covering_classes(
    parameters: &Parameters,
    error: Errors,
    covering_classes: &QuickNearlyInf<Remanent>,
) -> (Errors, AgentSiteOrGuardMap<Vec<CvId>>) {
    let (error, store_result) = ok(Q::fold(
        parameters,
        error,
        &mut |_parameters,
              error,
              agent_type_cv,
              remanent: Remanent,
              store_result: AgentSiteOrGuardMap<Vec<CvId>>| {
            let cv_dic = &remanent.store_dic;
            Ok(PairDic::fold(
                &mut |list_of_site_type, _, cv_id, (error, store_result): (Errors, AgentSiteOrGuardMap<Vec<CvId>>)| {
                    // UB-115: the inner fold threads its error log
                    // (upstream: it restarted from the error of the
                    // dictionary fold at each site)
                    let mut acc = (error, store_result);
                    for site_type_cv in list_of_site_type {
                        let (error, store_result) = acc;
                        acc = common_map::add_dependency_pair_sites_cv(
                            parameters,
                            error,
                            (agent_type_cv, *site_type_cv),
                            cv_id,
                            &store_result,
                        );
                    }
                    acc
                },
                cv_dic,
                (error, store_result),
            ))
        },
        covering_classes,
        AgentSiteOrGuardMap::empty(),
    ));
    let store_result = wmap::map(&mut |x: &Vec<CvId>| x.clone(), &store_result);
    (error, store_result)
}

/// `list_of_site_type_in_covering_class parameters error covering_classes`
pub fn list_of_site_type_in_covering_class(
    parameters: &Parameters,
    error: Errors,
    covering_classes: &QuickNearlyInf<Remanent>,
) -> (Errors, AgentCvMap<Vec<CSiteOrGuardP>>) {
    let (error, store_result) = ok(Q::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              agent_type_cv,
              remenent: Remanent,
              store_result: AgentCvMap<Vec<CSiteOrGuardP>>| {
            Ok(PairDic::fold(
                &mut |list_of_site_type, _, cv_id, (error, store_result): (Errors, AgentCvMap<Vec<CSiteOrGuardP>>)| {
                    let (error, old) = get_pair_agent_cv(parameters, error, (agent_type_cv, cv_id), &store_result);
                    let mut new_list = list_of_site_type.clone();
                    new_list.extend(old);
                    wmap::add_or_overwrite(parameters, error, (agent_type_cv, cv_id), new_list, &store_result)
                },
                &remenent.store_dic,
                (error, store_result),
            ))
        },
        covering_classes,
        AgentCvMap::empty(),
    ));
    let store_result = wmap::map(&mut |x: &Vec<CSiteOrGuardP>| x.clone(), &store_result);
    (error, store_result)
}

/// `collect_remanent_triple parameters error store_remanent`
pub fn collect_remanent_triple(
    parameters: &Parameters,
    error: Errors,
    store_remanent: &QuickNearlyInf<Remanent>,
) -> (
    Errors,
    QuickNearlyInf<Vec<(CvId, Vec<CSiteOrGuardP>, SiteOrGuardSet)>>,
) {
    let (error, empty_array) = ok(Q::create(parameters, error, 0));
    ok(Q::fold(
        parameters,
        error,
        &mut |parameters, error, agent_type, remanent: Remanent, store_result| {
            // `(cv_id, list, set) :: current_list`, then List.rev: the
            // order of the fold
            let (error, triple_list) = PairDic::fold(
                &mut |list, _, cv_id, (error, mut current_list): (Errors, Vec<_>)| {
                    let (error, set) = common_map::list2set(parameters, error, list);
                    current_list.push((cv_id, list.clone(), set));
                    (error, current_list)
                },
                &remanent.store_dic,
                (error, Vec::new()),
            );
            Q::set(parameters, error, agent_type, triple_list, store_result)
        },
        store_remanent,
        empty_array,
    ))
}

/// `scan_predicate_covering_classes parameters error handler_kappa compil`
pub fn scan_predicate_covering_classes(
    parameters: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    compil: &Compil,
) -> (Errors, PredicateCoveringClasses) {
    let (error, store_covering_classes) =
        covering_classes(parameters, error, handler_kappa, compil);
    let (error, store_list_of_site_type_in_covering_classes) =
        list_of_site_type_in_covering_class(parameters, error, &store_covering_classes);
    let (error, store_covering_classes_id) =
        site_covering_classes(parameters, error, &store_covering_classes);
    let (error, store_remanent_triple) =
        collect_remanent_triple(parameters, error, &store_covering_classes);
    let (error, init_array) = ok(Q::create(parameters, error, 0));
    let (error, site_correspondence) = ok(Q::fold(
        parameters,
        error,
        &mut |parameters, error, ag, list: Vec<(CvId, Vec<CSiteOrGuardP>, SiteOrGuardSet)>, map| {
            let (error, last_site) =
                handler::last_site_of_agent(parameters, error, handler_kappa, ag);
            let size_map1 = 1 + last_site;
            let size_map2 = 1 + list.len() as i64;
            let mut acc = CvS::create(parameters, error, 0)?;
            for (cv_id, list, _) in &list {
                let (error, array) = acc;
                let (error, mut map1) = N::create(parameters, error, size_map1)?;
                let (mut error, mut map2) = N::create(parameters, error, size_map2)?;
                let mut k: CMvbduVar = DUMMY_MVBDU_VAR_1;
                for x in list {
                    match x {
                        CSiteOrGuardP::GuardP(_) => break,
                        CSiteOrGuardP::Site(h) => {
                            let (e, m1) = N::set(parameters, error, *h, k, map1)?;
                            let (e, m2) = N::set(parameters, e, k, *h, map2)?;
                            error = e;
                            map1 = m1;
                            map2 = m2;
                            k += 1;
                        }
                    }
                }
                acc = CvS::set(parameters, error, *cv_id, (map1, map2), array)?;
            }
            let (error, array) = acc;
            Q::set(parameters, error, ag, array, map)
        },
        &store_remanent_triple,
        init_array,
    ));
    (
        error,
        PredicateCoveringClasses {
            store_covering_classes_predicate: store_covering_classes,
            store_list_of_site_type_in_covering_classes,
            store_covering_classes_id,
            store_remanent_triple,
            site_correspondence,
        },
    )
}
