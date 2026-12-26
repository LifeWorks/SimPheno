//! Port of core/KaSa_rep/reachability_analysis/stochastic_classes.ml: the
//! flow of information in the CTMC semantics (the stochastic classes: the
//! sites of an agent type that are tested or created together, merged in a
//! union-find per agent type), with its trace (`--trace` and
//! `do_stochastic_flow_of_information`).
//!
//! Faithfulness points:
//! * `stochastic_classes` keeps the error log of the trace print (UB-110:
//!   upstream dropped it, `let _ = print_stochastic_class ...`).
//! * `scan_rule_set` creates (and drops) an unused store of `nagents`
//!   entries, as OCaml does.
//! * Printf / print_string on stdout go through the stdout channel, to
//!   interleave with the logger output as in OCaml.

use crate::frontend::cckappa_sig::{Agent, Compil, EnrichedRule, KappaHandler, Rule};
use crate::frontend::ckappa_sig::{CAgentName, CSiteName, NearlyInf, QuickNearlyInf, SiteDic};
use crate::frontend::handler;
use crate::ok;
use kappa_logging::channel::OutChannel;
use kappa_params::exception::{catch, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters::{get_do_stochastic_flow_of_information, get_trace, update_prefix};
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif as Q, Storage, R};
use kappa_toolset::union_find::UnionFind;
use std::collections::HashMap;

const FILE: &str = "core/KaSa_rep/reachability_analysis/stochastic_classes.ml";

/// `Ckappa_sig.Site_union_find`
type SiteUnionFind = UnionFind<NearlyInfImperatif>;

/// `Site_union_find.t`
pub type SiteUnionFindT = NearlyInf<CSiteName>;

/// `Remanent_state.flow`: per agent type, the union-find of its sites
pub type Flow = QuickNearlyInf<SiteUnionFindT>;

/// `stochastic_class`: per agent type, the sites of the rule (OCaml list)
type StochasticClass = QuickNearlyInf<PList<CSiteName>>;

/// the sites of an agent prepended (decreasing order) to the list of its
/// agent type
fn add_agent_sites(
    parameters: &Parameters,
    error: Errors,
    agent: &Agent,
    store_result: StochasticClass,
) -> R<(Errors, StochasticClass)> {
    let agent = match agent {
        Agent::UnknownAgent(..) | Agent::Ghost => return Ok((error, store_result)),
        Agent::DeadAgent(a, ..) | Agent::Agent(a) => a,
    };
    let agent_type = agent.agent_name;
    let (error, old) = Q::unsafe_get(parameters, error, agent_type, &store_result)?;
    // `site_list @ old_list`, site_list built by consing in increasing order
    let new_list = agent.agent_interface.fold(old.unwrap_or_default(), &mut |&site, _, l: PList<CSiteName>| l.cons(site));
    Q::set(parameters, error, agent_type, new_list, store_result)
}

/// `scan_rule parameters error handler rule classes`
fn scan_rule(parameters: &Parameters, error: Errors, rule: &Rule) -> R<(Errors, StochasticClass)> {
    let (mut error, mut store_result): (Errors, StochasticClass) = Q::create(parameters, error, 0)?;
    for &(agent_id, _agent_type) in &rule.actions.creation {
        let (e, agent) = Q::get(parameters, error, agent_id, &rule.rule_rhs.views)?;
        let (e, s) = match agent {
            None => (e, store_result),
            Some(a) => add_agent_sites(parameters, e, &a, store_result)?,
        };
        error = e;
        store_result = s;
    }
    Q::fold(
        parameters,
        error,
        &mut |parameters, error, _agent_id, agent: Agent, store_result| {
            add_agent_sites(parameters, error, &agent, store_result)
        },
        &rule.rule_lhs.views,
        store_result,
    )
}

/// `get_nsites parameters error key handler`; the numbers of sites found
/// are kept (a present entry is read without effect; OCaml shares the
/// dictionary, a Rust `unsafe_get` clones it)
fn get_nsites(
    parameters: &Parameters,
    error: Errors,
    key: CAgentName,
    handler: &KappaHandler,
    cache: &mut HashMap<CAgentName, i64>,
) -> R<(Errors, i64)> {
    if let Some(&n) = cache.get(&key) {
        return Ok((error, n));
    }
    let (error, dic) = NearlyInfImperatif::unsafe_get(parameters, error, key, &handler.sites)?;
    let found = dic.is_some();
    let (error, dic) = match dic {
        None => warn(parameters, error, (FILE, 120), "", Exn::Exit, SiteDic::init()),
        Some(d) => (error, d),
    };
    let (error, nsites) = SiteDic::last_entry(parameters, error, &dic);
    let n = nsites + 1;
    if found {
        cache.insert(key, n);
    }
    Ok((error, n))
}

/// `scan_rule_set parameters error handler rules`
fn scan_rule_set(parameters: &Parameters, error: Errors, handler: &KappaHandler, compil: &Compil) -> R<(Errors, Flow)> {
    let (error, _init_stochastic_class): (Errors, StochasticClass) =
        Q::create_biggest_key(parameters, error, handler.nagents)?;
    let (error, init): (Errors, Flow) = Q::create(parameters, error, 0)?;
    let mut cache = HashMap::new();
    NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, _rule_id, rule: EnrichedRule, stochastic_class: Flow| {
            let (error, map) = scan_rule(parameters, error, &rule.e_rule_c_rule)?;
            Q::fold(
                parameters,
                error,
                &mut |parameters, error, agent_type, sites_list: PList<CSiteName>, store_result: Flow| {
                    let (error, nsites) = get_nsites(parameters, error, agent_type, handler, &mut cache)?;
                    if sites_list.len() < 2 {
                        return Ok((error, store_result));
                    }
                    let (error, array) = Q::unsafe_get(parameters, error, agent_type, &store_result)?;
                    let (error, array) = match array {
                        // UB-153: keys 0 .. nsites - 1, the sites of the
                        // agent (upstream `create nsites` made the keys
                        // 0 .. nsites: a phantom site, whose dump logged
                        // two errors per agent)
                        None => SiteUnionFind::create(parameters, error, nsites - 1)?,
                        Some(a) => (error, a),
                    };
                    let sites: Vec<CSiteName> = sites_list.iter().copied().collect();
                    let (error, union_array) = SiteUnionFind::union_list(parameters, error, array, &sites)?;
                    Q::set(parameters, error, agent_type, union_array, store_result)
                },
                &map,
                stochastic_class,
            )
        },
        &compil.rules,
        init,
    )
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

/// `sprintf_array parameters error handler agent_type array`
fn sprintf_array(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_type: CAgentName,
    array: &SiteUnionFindT,
) -> R<(Errors, String)> {
    let mut acc = String::from("[|");
    let error = SiteUnionFind::iteri(
        parameters,
        error,
        &mut |parameters, error, i, site_type| {
            let (error, site_string) = try_warn(
                parameters,
                error,
                205,
                |e| handler::string_of_site(parameters, e, handler, None, false, agent_type, site_type),
                || site_type.to_string(),
            );
            if i != 0 {
                acc.push_str("; ");
            }
            acc.push_str(&format!("{site_type}:{site_string}"));
            Ok(error)
        },
        array,
    )?;
    acc.push_str("|]");
    Ok((error, acc))
}

/// `print_stochastic_class parameters error handler result`
fn print_stochastic_class(parameters: &Parameters, error: Errors, handler: &KappaHandler, result: &Flow) -> R<Errors> {
    Q::iter(
        parameters,
        error,
        &mut |parameters, error, agent_type, array| {
            if !get_do_stochastic_flow_of_information(parameters) {
                return Ok(error);
            }
            let parameters = update_prefix(parameters, "");
            if !get_trace(&parameters) {
                return Ok(error);
            }
            let (error, agent_string) = try_warn(
                &parameters,
                error,
                246,
                |e| handler::string_of_agent(&parameters, e, handler, agent_type),
                || agent_type.to_string(),
            );
            let stdout = OutChannel::stdout();
            stdout.output_string(format!("agent_type:{agent_type}:{agent_string}\n"));
            stdout.output_string("site_type:");
            let (error, output) = sprintf_array(&parameters, error, handler, agent_type, &array)?;
            stdout.output_string(format!("{output}\n"));
            Ok(error)
        },
        result,
    )
}

/// `stochastic_classes parameters error handler compil`
pub fn stochastic_classes(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &Compil,
) -> (Errors, Flow) {
    let (error, result) = ok(scan_rule_set(parameters, error, handler, compil));
    // the error log of the print is kept (UB-110)
    let error = ok(print_stochastic_class(parameters, error, handler, &result));
    (error, result)
}
