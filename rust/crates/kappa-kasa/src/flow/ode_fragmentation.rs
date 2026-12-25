//! Port of core/KaSa_rep/flow/ode_fragmentation.ml: the flow of
//! information in the ODE semantics (modified, released, anchor sites and
//! the internal / external flows), with its trace (`--trace` and
//! `do_ODE_flow_of_information`).
//!
//! Faithfulness points:
//! * The agent type stores are imperative arrays: the two components of
//!   the bond pair, external bond pair and anchor pair start as the same
//!   array (`init`), and the anchor stores are replaced by the second bond
//!   store; the Rust storages share their arrays the same way.
//! * The OCaml `try ... with _ -> Exception.warn ...` around the handler
//!   printers catch any exception (safe-mode warnings included) and warn
//!   with the error log of before the call.
//! * `scan_rule_set` keeps the error log of the per-rule trace print
//!   (UB-110: upstream dropped it, `let _ = ...`).
//! * Printf on stdout goes through the stdout channel, so that it
//!   interleaves with the logger output as in OCaml.

use super::ode_fragmentation_type::{AgentTypeStorage, OdeFrag};
use crate::frontend::cckappa_sig::{Agent, Compil, KappaHandler, Port, ProperAgent, Rule};
use crate::frontend::ckappa_sig::{CAgentName, CSiteName, CState, Interval, SiteMap, SiteSet};
use crate::frontend::handler;
use crate::ok;
use kappa_ds::map::Map;
use kappa_logging::channel::OutChannel;
use kappa_logging::lfprintf;
use kappa_logging::loggers;
use kappa_params::exception::{catch, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters::{get_do_ode_flow_of_information, get_logger, get_trace, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif as Q, Storage, R};
use kappa_toolset::map_wrapper::set as wset;

const FILE: &str = "core/KaSa_rep/flow/ode_fragmentation.ml";

type Store<A> = AgentTypeStorage<A>;
type DiffAgent = ProperAgent<SiteMap<Port<Interval<CState>>>>;
type Pair = (Store<SiteSet>, Store<SiteSet>);

fn trace_on(parameters: &Parameters) -> bool {
    get_do_ode_flow_of_information(parameters) && get_trace(parameters)
}

/// `try f error with _ -> Exception.warn parameters error __POS__ Exit
/// default`
fn try_warn(
    parameters: &Parameters,
    error: Errors,
    line: i64,
    f: impl FnOnce(Errors) -> (Errors, String),
    default: impl FnOnce() -> String,
) -> (Errors, String) {
    let e = error.clone();
    match catch(move || f(e)) {
        Ok(r) => r,
        Err(_) => warn(parameters, error, (FILE, line), "", Exn::Exit, default()),
    }
}

fn agent_string(parameters: &Parameters, error: Errors, h: &KappaHandler, line: i64, a: CAgentName) -> (Errors, String) {
    try_warn(parameters, error, line, |e| handler::string_of_agent(parameters, e, h, a), || a.to_string())
}

fn site_string(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    line: i64,
    a: CAgentName,
    s: CSiteName,
) -> (Errors, String) {
    try_warn(parameters, error, line, |e| handler::string_of_site(parameters, e, h, None, false, a, s), || s.to_string())
}

/// `unsafe_get` of a store of sets, the empty set by default
fn get_set(parameters: &Parameters, error: Errors, k: CAgentName, s: &Store<SiteSet>) -> R<(Errors, SiteSet)> {
    let (error, o) = Q::unsafe_get(parameters, error, k, s)?;
    Ok((error, o.unwrap_or_default()))
}

/// the trace of a set of sites of an agent type: the agent printed on the
/// logger, then one line per site
#[allow(clippy::too_many_arguments)]
fn print_sites(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    header: &str,
    agent_type: CAgentName,
    agent_line: i64,
    site_line: i64,
    set: &SiteSet,
) -> Errors {
    let logger = get_logger(parameters);
    lfprintf!(logger, header);
    loggers::print_newline(logger);
    let (error, s) = agent_string(parameters, error, h, agent_line, agent_type);
    lfprintf!(logger, "\tagent_type:%s:%s", agent_type.to_string().as_str(), s.as_str());
    loggers::print_newline(logger);
    print_site_lines(parameters, error, h, agent_type, site_line, set)
}

fn print_site_lines(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    agent_type: CAgentName,
    site_line: i64,
    set: &SiteSet,
) -> Errors {
    let logger = get_logger(parameters);
    set.fold(
        |&site, error| {
            let (error, s) = site_string(parameters, error, h, site_line, agent_type, site);
            lfprintf!(logger, "\t\tsite_type:%s:%s", site.to_string().as_str(), s.as_str());
            loggers::print_newline(logger);
            error
        },
        error,
    )
}

/// the keys of a site map, as a set (`Set.add` with logs)
fn key_set<V: Clone>(parameters: &Parameters, error: Errors, m: &Map<CSiteName, V>) -> (Errors, SiteSet) {
    m.fold((error, SiteSet::empty()), &mut |&site, _, (error, set)| wset::add(parameters, error, site, &set))
}

/// `collect_sites_modified_set`
fn collect_sites_modified_set(
    parameters: &Parameters,
    error: Errors,
    rule: &Rule,
    h: &KappaHandler,
    store_result: Store<SiteSet>,
) -> R<(Errors, Store<SiteSet>)> {
    Q::fold(
        parameters,
        error,
        &mut |parameters, error, _agent_id, site_modif: DiffAgent, store_result: Store<SiteSet>| {
            if site_modif.agent_interface.is_empty() {
                return Ok((error, store_result));
            }
            let agent_type = site_modif.agent_name;
            let (error, site_set) = key_set(parameters, error, &site_modif.agent_interface);
            let error = if trace_on(parameters) {
                let logger = get_logger(parameters);
                lfprintf!(logger, "Flow of information in the ODE semantics:modified sites:");
                loggers::print_newline(logger);
                let (error, s) = agent_string(parameters, error, h, 68, agent_type);
                OutChannel::stdout().output_string(format!("\tagent_type:{agent_type}:{s}\n"));
                print_site_lines(parameters, error, h, agent_type, 83, &site_set)
            } else {
                error
            };
            let (error, old_set) = get_set(parameters, error, agent_type, &store_result)?;
            let (error, new_set) = wset::union(parameters, error, &site_set, &old_set);
            Q::set(parameters, error, agent_type, new_set, store_result)
        },
        &rule.diff_reverse,
        store_result,
    )
}

/// the bound sites of an agent of the lhs
fn bond_sites(parameters: &Parameters, error: Errors, rule: &Rule, agent_id: i64) -> R<(Errors, SiteSet)> {
    let (error, m) = Q::unsafe_get(parameters, error, agent_id, &rule.rule_lhs.bonds)?;
    Ok(match m {
        None => (error, SiteSet::empty()),
        Some(m) => key_set(parameters, error, &m),
    })
}

/// `collect_sites_bond_pair_set`
fn collect_sites_bond_pair_set(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    rule: &Rule,
    store_result: Pair,
) -> R<(Errors, Pair)> {
    let (mut error, (mut s1, mut s2)) = (error, store_result);
    for (a1, a2) in &rule.actions.release {
        let agent_type1 = a1.agent_type;
        let (e, set1) = bond_sites(parameters, error, rule, a1.agent_index)?;
        let e = if trace_on(parameters) {
            print_sites(
                parameters,
                e,
                h,
                "Flow of information in the ODE semantics:bond sites (first agent):",
                agent_type1,
                181,
                201,
                &set1,
            )
        } else {
            e
        };
        let (e, t1) = Q::set(parameters, e, agent_type1, set1, s1)?;
        let agent_type2 = a2.agent_type;
        let (e, set2) = bond_sites(parameters, e, rule, a2.agent_index)?;
        let e = if trace_on(parameters) {
            print_sites(
                parameters,
                e,
                h,
                "Flow of information in the ODE semantics:bond sites (second agent):",
                agent_type2,
                270,
                290,
                &set2,
            )
        } else {
            e
        };
        let (e, old2) = get_set(parameters, e, agent_type2, &s2)?;
        let (e, new2) = wset::union(parameters, e, &set2, &old2);
        let (e, t2) = Q::set(parameters, e, agent_type2, new2, s2)?;
        error = e;
        s1 = t1;
        s2 = t2;
    }
    Ok((error, (s1, s2)))
}

/// `collect_sites_bond_pair_set_external`
fn collect_sites_bond_pair_set_external(
    parameters: &Parameters,
    error: Errors,
    rule: &Rule,
    store_result: Pair,
) -> R<(Errors, Pair)> {
    let (mut error, (mut s1, mut s2)) = (error, store_result);
    for (a1, a2) in &rule.actions.release {
        let (e, set1) = bond_sites(parameters, error, rule, a1.agent_index)?;
        let (e, t1) = Q::set(parameters, e, a1.agent_type, set1, s1)?;
        let (e, set2) = bond_sites(parameters, e, rule, a2.agent_index)?;
        let (e, t2) = Q::set(parameters, e, a2.agent_type, set2, s2)?;
        error = e;
        s1 = t1;
        s2 = t2;
    }
    Ok((error, (s1, s2)))
}

/// `collect_sites_lhs`: per agent type, the sites of its lhs occurrences
/// (each occurrence's sites in decreasing order, prepended)
fn collect_sites_lhs(
    parameters: &Parameters,
    error: Errors,
    rule: &Rule,
    store_result: Store<PList<CSiteName>>,
) -> R<(Errors, Store<PList<CSiteName>>)> {
    Q::fold(
        parameters,
        error,
        &mut |parameters, error, _agent_id, agent: Agent, store_result| {
            let agent = match &agent {
                Agent::Ghost | Agent::UnknownAgent(..) => return Ok((error, store_result)),
                Agent::DeadAgent(a, ..) | Agent::Agent(a) => a,
            };
            let agent_type = agent.agent_name;
            let (error, old) = Q::unsafe_get(parameters, error, agent_type, &store_result)?;
            // `site_list @ old_list`, site_list built by consing in increasing order
            let new_list = agent.agent_interface.fold(old.unwrap_or_default(), &mut |&site, _, l: PList<CSiteName>| l.cons(site));
            Q::set(parameters, error, agent_type, new_list, store_result)
        },
        &rule.rule_lhs.views,
        store_result,
    )
}

/// the sites of a list, last first (`List.rev`)
fn rev_vec(l: &PList<CSiteName>) -> Vec<CSiteName> {
    let mut v: Vec<CSiteName> = l.iter().copied().collect();
    v.reverse();
    v
}

/// `collect_sites_anchor_set`
#[allow(clippy::too_many_arguments)]
fn collect_sites_anchor_set(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    rule: &Rule,
    modified: &Store<SiteSet>,
    bond_pair: &Pair,
    lhs: &Store<PList<CSiteName>>,
    store_result: Pair,
) -> R<(Errors, Pair)> {
    Q::fold(
        parameters,
        error,
        &mut |parameters, error, _agent_id, agent: Agent, (sr1, sr2): Pair| {
            let agent = match &agent {
                Agent::Ghost | Agent::UnknownAgent(..) => return Ok((error, (sr1, sr2))),
                Agent::DeadAgent(a, ..) | Agent::Agent(a) => a,
            };
            let agent_type = agent.agent_name;
            let (error, modified_set) = get_set(parameters, error, agent_type, modified)?;
            let (error, bond_fst) = get_set(parameters, error, agent_type, &bond_pair.0)?;
            let (error, sites) = Q::unsafe_get(parameters, error, agent_type, lhs)?;
            let sites = sites.unwrap_or_default();
            let rev = rev_vec(&sites);
            // first case: a site connected to a modified site
            let sr1 = if rev.iter().any(|x| modified_set.mem(x) && bond_fst.mem(x)) { bond_pair.1.clone() } else { sr1 };
            let (error, anchor1) = get_set(parameters, error, agent_type, &bond_pair.0)?;
            let (error, anchor2) = get_set(parameters, error, agent_type, &bond_pair.1)?;
            let (error, anchor_set) = wset::union(parameters, error, &anchor1, &anchor2);
            // second case: for x in rev, for y in tl: x anchor, or x
            // modified and y bound (the tests have no effect)
            let tl: Vec<CSiteName> = sites.tail().map(|t| t.iter().copied().collect()).unwrap_or_default();
            let tl_bound = tl.iter().any(|y| bond_fst.mem(y));
            let sr2 = if !tl.is_empty()
                && rev.iter().any(|x| anchor_set.mem(x) || (modified_set.mem(x) && tl_bound))
            {
                bond_pair.1.clone()
            } else {
                sr2
            };
            let (error, get1) = get_set(parameters, error, agent_type, &sr1)?;
            let (error, get2) = get_set(parameters, error, agent_type, &sr2)?;
            let (error, union_set) = wset::union(parameters, error, &get1, &get2);
            let error = if trace_on(parameters) {
                print_sites(
                    parameters,
                    error,
                    h,
                    "Flow of information in the ODE semantics:anchor sites:",
                    agent_type,
                    588,
                    608,
                    &union_set,
                )
            } else {
                error
            };
            Ok((error, (sr1, sr2)))
        },
        &rule.rule_lhs.views,
        store_result,
    )
}

/// `cartesian_prod_eq i a b`
fn cartesian_prod_eq(a: &PList<CSiteName>, b: &[CSiteName]) -> Vec<(CSiteName, CSiteName)> {
    let mut out = Vec::new();
    for &x in a.iter() {
        for &y in b {
            if x != y {
                out.push((x, y));
            }
        }
    }
    out
}

type InternalPair = (
    Map<CAgentName, (PList<CSiteName>, SiteSet)>,
    Map<CAgentName, (PList<CSiteName>, SiteSet)>,
);

/// `collect_internal_flow`
#[allow(clippy::too_many_arguments)]
fn collect_internal_flow(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    rule: &Rule,
    lhs: &Store<PList<CSiteName>>,
    modified: &Store<SiteSet>,
    anchor: &Pair,
    store_result: InternalPair,
) -> R<(Errors, InternalPair)> {
    Q::fold(
        parameters,
        error,
        &mut |parameters, error, _agent_id, agent: Agent, (sr1, sr2): InternalPair| {
            let agent = match &agent {
                Agent::Ghost | Agent::UnknownAgent(..) => return Ok((error, (sr1, sr2))),
                Agent::DeadAgent(a, ..) | Agent::Agent(a) => a,
            };
            let agent_type = agent.agent_name;
            let (error, modified_set) = get_set(parameters, error, agent_type, modified)?;
            let (error, anchor1) = get_set(parameters, error, agent_type, &anchor.0)?;
            let (error, anchor2) = get_set(parameters, error, agent_type, &anchor.1)?;
            let (error, anchor_set) = wset::union(parameters, error, &anchor1, &anchor2);
            let (error, site_list) = Q::unsafe_get(parameters, error, agent_type, lhs)?;
            let site_list = site_list.unwrap_or_default();
            let a = agent_type.to_string();
            let error = if trace_on(parameters) {
                let logger = get_logger(parameters);
                lfprintf!(logger, "Flow of information in the ODE semantics:internal flow (first case):\n");
                let mut error = error;
                for (site_type, site_modif) in cartesian_prod_eq(&site_list, &modified_set.elements()) {
                    let (e, agent_s) = agent_string(parameters, error, h, 744, agent_type);
                    let (e, site_s) = site_string(parameters, e, h, 752, agent_type, site_type);
                    let (e, modif_s) = handler::string_of_site(parameters, e, h, None, false, agent_type, site_modif);
                    lfprintf!(
                        logger,
                        "Flow of information in the ODE semantics:Internal flow\n-agent_type:%s:%s:site_type:%s:%s -> agent_type:%s:%s:site_type_modified:%s:%s",
                        a.as_str(),
                        agent_s.as_str(),
                        site_type.to_string().as_str(),
                        site_s.as_str(),
                        a.as_str(),
                        agent_s.as_str(),
                        site_modif.to_string().as_str(),
                        modif_s.as_str()
                    );
                    loggers::print_newline(logger);
                    error = e;
                }
                error
            } else {
                error
            };
            let error = if trace_on(parameters) {
                let logger = get_logger(parameters);
                lfprintf!(logger, "Flow of information in the ODE semantics:internal flow (second case):");
                loggers::print_newline(logger);
                let mut error = error;
                for (site_type, site_anchor) in cartesian_prod_eq(&site_list, &anchor_set.elements()) {
                    let (e, agent_s) = agent_string(parameters, error, h, 815, agent_type);
                    let (e, site_s) = site_string(parameters, e, h, 823, agent_type, site_type);
                    let (e, anchor_s) = site_string(parameters, e, h, 831, agent_type, site_anchor);
                    lfprintf!(
                        logger,
                        "Flow of information in the ODE semantics:Internal flow\n-agent_type:%s:%s:site_type:%s:%s -> agent_type:%s:%s:site_type_anchor:%s:%s",
                        a.as_str(),
                        agent_s.as_str(),
                        site_type.to_string().as_str(),
                        site_s.as_str(),
                        a.as_str(),
                        agent_s.as_str(),
                        site_anchor.to_string().as_str(),
                        anchor_s.as_str()
                    );
                    loggers::print_newline(logger);
                    error = e;
                }
                error
            } else {
                error
            };
            let sr1 = sr1.add_owned(agent_type, (site_list.clone(), modified_set));
            let sr2 = sr2.add_owned(agent_type, (site_list, anchor_set));
            Ok((error, (sr1, sr2)))
        },
        &rule.rule_lhs.views,
        store_result,
    )
}

type ExternalMap = Map<(CAgentName, CAgentName), (SiteSet, SiteSet, SiteSet)>;

/// the union of all the sets of a store
fn union_all(parameters: &Parameters, error: Errors, s: &Store<SiteSet>) -> R<(Errors, SiteSet)> {
    Q::fold(
        parameters,
        error,
        &mut |parameters, error, _k, site_set: SiteSet, old: SiteSet| Ok(wset::union(parameters, error, &site_set, &old)),
        s,
        SiteSet::empty(),
    )
}

/// `collect_external_flow`
fn collect_external_flow(
    parameters: &Parameters,
    error: Errors,
    h: &KappaHandler,
    rule: &Rule,
    bond_pair_external: &Pair,
    anchor: &Pair,
    store_result: ExternalMap,
) -> R<(Errors, ExternalMap)> {
    let (mut error, mut store_result) = (error, store_result);
    for (a1, a2) in &rule.actions.release {
        let (agent_type1, agent_type2) = (a1.agent_type, a2.agent_type);
        let (e, bond_fst_set) = get_set(parameters, error, agent_type1, &bond_pair_external.0)?;
        let (e, bond_snd_set) = get_set(parameters, e, agent_type2, &bond_pair_external.1)?;
        let (e, anchor1) = union_all(parameters, e, &anchor.0)?;
        let (e, anchor2) = union_all(parameters, e, &anchor.1)?;
        let (e, anchor_set) = wset::union(parameters, e, &anchor1, &anchor2);
        let e = if trace_on(parameters) {
            let logger = get_logger(parameters);
            lfprintf!(logger, "Flow of information in the ODE semantics:external flow:");
            loggers::print_newline(logger);
            // `cartesian_prod_external agent_type2 anchor_set agent_type1
            // bond_fst_list bond_snd_set`
            let bond_fst_list = bond_fst_set.elements();
            let mut error = e;
            for x in anchor_set.elements() {
                if !(anchor_set.mem(&x) && bond_snd_set.mem(&x)) {
                    continue;
                }
                for &y in &bond_fst_list {
                    let (agent_type, anchor_site, agent_type_p, site_modif) = (agent_type2, x, agent_type1, y);
                    let (e, agent_s) = agent_string(parameters, error, h, 996, agent_type);
                    let (e, agent_s_p) = agent_string(parameters, e, h, 1004, agent_type_p);
                    let (e, anchor_s) = site_string(parameters, e, h, 1012, agent_type, anchor_site);
                    let (e, modif_s) = site_string(parameters, e, h, 1020, agent_type_p, site_modif);
                    lfprintf!(
                        logger,
                        "Flow of information in the ODE semantics:External flow:\n-agent-type:%s:%s:site_type_anchor:%s:%s -> agent_type:%s:%s:site_type_modified:%s:%s",
                        agent_type.to_string().as_str(),
                        agent_s.as_str(),
                        anchor_site.to_string().as_str(),
                        anchor_s.as_str(),
                        agent_type_p.to_string().as_str(),
                        agent_s_p.as_str(),
                        site_modif.to_string().as_str(),
                        modif_s.as_str()
                    );
                    loggers::print_newline(logger);
                    error = e;
                }
            }
            error
        } else {
            e
        };
        store_result = store_result.add_owned((agent_type1, agent_type2), (anchor_set, bond_fst_set, bond_snd_set));
        error = e;
    }
    Ok((error, store_result))
}

/// `scan_rule parameters error handler rule store_result`
fn scan_rule(parameters: &Parameters, error: Errors, h: &KappaHandler, rule: &Rule, s: OdeFrag) -> R<(Errors, OdeFrag)> {
    let (error, modified) = collect_sites_modified_set(parameters, error, rule, h, s.store_sites_modified_set)?;
    let (error, bond_pair) = collect_sites_bond_pair_set(parameters, error, h, rule, s.store_sites_bond_pair_set)?;
    let (error, bond_pair_external) =
        collect_sites_bond_pair_set_external(parameters, error, rule, s.store_sites_bond_pair_set_external)?;
    let (error, lhs) = collect_sites_lhs(parameters, error, rule, s.store_sites_lhs)?;
    let (error, anchor) =
        collect_sites_anchor_set(parameters, error, h, rule, &modified, &bond_pair, &lhs, s.store_sites_anchor_set)?;
    let (error, internal) =
        collect_internal_flow(parameters, error, h, rule, &lhs, &modified, &anchor, s.store_internal_flow)?;
    let (error, external) =
        collect_external_flow(parameters, error, h, rule, &bond_pair_external, &anchor, s.store_external_flow)?;
    Ok((
        error,
        OdeFrag {
            store_sites_modified_set: modified,
            store_sites_bond_pair_set: bond_pair,
            store_sites_bond_pair_set_external: bond_pair_external,
            store_sites_lhs: lhs,
            store_sites_anchor_set: anchor,
            store_internal_flow: internal,
            store_external_flow: external,
        },
    ))
}

/// `scan_rule_set parameters error handler compil`
pub fn scan_rule_set(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
) -> (Errors, OdeFrag) {
    let (error, modified) = ok(Q::create(parameters, error, 0));
    let (error, init): (Errors, Store<SiteSet>) = ok(Q::create(parameters, error, 0));
    let (error, lhs) = ok(Q::create(parameters, error, 0));
    let init_ode = OdeFrag {
        store_sites_modified_set: modified,
        store_sites_bond_pair_set: (init.clone(), init.clone()),
        store_sites_bond_pair_set_external: (init.clone(), init.clone()),
        store_sites_lhs: lhs,
        store_sites_anchor_set: (init.clone(), init),
        store_internal_flow: (Map::empty(), Map::empty()),
        store_external_flow: Map::empty(),
    };
    ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, rule_id, rule: crate::frontend::cckappa_sig::EnrichedRule, store_result| {
            // the error log of the print is kept (UB-110)
            let error = if trace_on(parameters) {
                let parameters = update_prefix(parameters, "");
                let e = error.clone();
                let (error, rule_string) = match catch(|| {
                    handler::string_of_rule(handler::InfoFlags::default(), &parameters, e, compil, rule_id)
                }) {
                    Ok(r) => r,
                    Err(_) => warn(&parameters, error, (FILE, 1171), "", Exn::Exit, rule_id.to_string()),
                };
                OutChannel::stdout().output_string(format!("{rule_string}\n"));
                error
            } else {
                error
            };
            scan_rule(parameters, error, handler, &rule.e_rule_c_rule, store_result)
        },
        &compil.rules,
        init_ode,
    ))
}
