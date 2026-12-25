//! Port of the parts of core/KaSa_rep/export/export.ml that only the API
//! uses (Phase 8d): the public (`Public_data`) views of the contact map,
//! the influence maps (whole, local, nodes, positions), the strongly
//! connected components, the dead rules and agents, the separating
//! transitions and the constraints lists, as `Export_to_json`
//! (export_to_json.ml), `Kasa_mpi` (`KaSaAgent`) and `KaSa_json` read
//! them.
//!
//! KaSa's command line never reads these views. The OCaml Medium and High
//! influence-map computations also fill some of their caches (the public
//! influence map, the positions of the rules and variables): KaSa's main
//! cannot observe it (their errors are dropped or cannot occur), so the
//! Rust `KaSa` skips them; the API mains switch them on ([`set_api_views`]).

use crate::export::{self, get_gen, Gen, Show};
use crate::Fatal;
use kappa_kasa::frontend::ckappa_sig::{CRuleId, SiteType};
use kappa_kasa::frontend::handler;
use kappa_kasa::influence_map::{bidirectional_influence_map, local_influence_map};
use kappa_kasa::public_data::{
    AccuracyLevel, InfluenceMap, InfluenceNode, InfluenceNodeMap, Location, RefinedInfluenceNode, ShortInfluenceNode,
};
use kappa_kasa::public_data_json::{self as pj, ContactMap, PosOfRulesAndVars};
use kappa_kasa::remanent_state::{self as rs, BidirectionalInfluenceMap, InternalContactMap, InternalInfluenceMap, State};
use kappa_params::exception::warn;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters as rp;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_sitegraph::user_graph::{CcNode, CcPort, CcSite, Links, Site};
use std::cell::Cell;
use std::collections::BTreeMap;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/export/export.ml";

thread_local! {
    static API_VIEWS: Cell<bool> = const { Cell::new(false) };
}

/// The API views are computed with the internal influence maps (see the
/// module documentation)
pub fn api_views() -> bool {
    API_VIEWS.with(|c| c.get())
}

pub fn set_api_views(b: bool) {
    API_VIEWS.with(|c| c.set(b));
}

/// `Printexc` text of `Assert_failure` at `line`, `col` (OCaml 5)
fn assert_failure(line: i64, col: i64) -> Fatal {
    Fatal::Text(format!("File \"{FILE}\", line {line}, characters {col}-{}: Assertion failed", col + 6))
}

/// a reader error (`JResult`) escaping as an OCaml exception
pub fn jfatal(e: String) -> Fatal {
    Fatal::Text(e.trim_start_matches(kappa_ds::json_read::EXN).to_string())
}

// ---------------------------------------------------------------------------
// rules and variables

/// `nrules state`
pub fn nrules(state: State) -> Result<(State, i64), Fatal> {
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    let n = handler::nrules(&parameters, &state.errors, &handler);
    Ok((state, n))
}

/// `nvars state`
pub fn nvars(state: State) -> Result<(State, i64), Fatal> {
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    let n = handler::nvars(&parameters, &state.errors, &handler);
    Ok((state, n))
}

/// `flattened_id_of_short_node state short_node`
pub fn flattened_id_of_short_node(state: State, n: &ShortInfluenceNode) -> Result<(State, i64), Fatal> {
    let (state, nrules) = nrules(state)?;
    Ok((
        state,
        match n {
            InfluenceNode::Rule(a) => *a,
            InfluenceNode::Var(a) => a + nrules,
        },
    ))
}

/// `flattened_id_of_short_node_opt state short_node_opt`
pub fn flattened_id_of_short_node_opt(state: State, n: &Option<ShortInfluenceNode>) -> Result<(State, i64), Fatal> {
    let parameters = state.parameters.clone();
    let error = state.errors.clone();
    let (error, (state, id)) = match n {
        Some(n) => (error, flattened_id_of_short_node(state, n)?),
        None => {
            let (error, ()) = warn(&parameters, error, (FILE, 627), "", Exn::Exit, ());
            (error, (state, 0))
        }
    };
    Ok((State { errors: error, ..state }, id))
}

/// `refined_node_of_flattened_id state flattened_id`
pub fn refined_node_of_flattened_id(state: State, id: i64) -> Result<(State, Option<RefinedInfluenceNode>), Fatal> {
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    let (state, compil) = export::get_c_compilation(state)?;
    let error = state.errors.clone();
    let (state, nrules) = nrules(state)?;
    let (state, nvars) = nvars(state)?;
    let (error, r) = if id < nrules + nvars {
        let (error, r) = handler::refined_node_of_flattened_id(&parameters, error, &handler, &compil, id as CRuleId);
        (error, Some(r))
    } else {
        warn(&parameters, error, (FILE, 647), "", Exn::Exit, None)
    };
    Ok((State { errors: error, ..state }, r))
}

/// `compute_pos_of_rules_and_vars show_title state`
pub fn compute_pos_of_rules_and_vars(show: Show<'_>, state: State) -> Result<(State, PosOfRulesAndVars), Fatal> {
    let parameters = state.parameters.clone();
    let (state, compil) = export::get_c_compilation(state)?;
    let (state, handler) = export::get_handler(state)?;
    let error = state.errors.clone();
    let nrules = handler::nrules(&parameters, &error, &handler);
    let nvars = handler::nvars(&parameters, &error, &handler);
    show(&state);
    // aux: from the last id down to 0, consing
    let mut error = error;
    let mut short_nodes: Vec<(ShortInfluenceNode, kappa_ds::loc::Loc)> = Vec::new();
    for current in (0..nvars).rev() {
        let (e, p) = handler::pos_of_var(&parameters, error, &handler, &compil, current + nrules);
        error = e;
        short_nodes.push((InfluenceNode::Var(current), p));
    }
    for current in (0..nrules).rev() {
        let (e, p) = handler::pos_of_rule(&parameters, error, &handler, &compil, current);
        error = e;
        short_nodes.push((InfluenceNode::Rule(current), p));
    }
    short_nodes.reverse();
    let mut current_state = state;
    let mut refined_nodes: PosOfRulesAndVars = Vec::with_capacity(short_nodes.len());
    for (short_node, p) in short_nodes {
        let (state, flattened_id) = flattened_id_of_short_node(current_state, &short_node)?;
        let (state, refined) = refined_node_of_flattened_id(state, flattened_id)?;
        current_state = state;
        match refined {
            Some(r) => refined_nodes.push((r, p)),
            None => return Err(Fatal::Exn(Exn::InvalidArgument("unsome_or_raise was passed a None".into()))),
        }
    }
    let state = current_state;
    // test of the json conversion
    let json = pj::pos_of_rules_and_vars_to_json(&refined_nodes);
    pj::pos_of_rules_and_vars_of_json(&json).map_err(jfatal)?;
    Ok((State { pos_of_rules_and_vars: Some(refined_nodes.clone()), errors: error, ..state }, refined_nodes))
}

/// `get_pos_of_rules_and_vars`
pub fn get_pos_of_rules_and_vars(state: State) -> Result<(State, PosOfRulesAndVars), Fatal> {
    get_gen(
        Gen {
            log_prefix: Some("Summarize the position of rules and variables"),
            log_title: Some("Summarize the position of rules and variables"),
            ..Gen::default()
        },
        |s| s.pos_of_rules_and_vars.clone(),
        compute_pos_of_rules_and_vars,
        None,
        state,
    )
}

// ---------------------------------------------------------------------------
// influence maps

/// `convert_label`
fn convert_label(a: i64) -> Location {
    if a < 0 {
        Location::SideEffect(-(a + 1))
    } else {
        Location::Direct(a)
    }
}

/// `convert_half_influence_map parameters error handler compiled influence`
fn convert_half_influence_map(
    parameters: &Parameters,
    error: kappa_params::exception_without_parameter::Errors,
    handler: &kappa_kasa::frontend::cckappa_sig::KappaHandler,
    compiled: &kappa_kasa::frontend::cckappa_sig::Compil,
    influence: &kappa_kasa::frontend::quark_type::InfluenceMap,
) -> (kappa_params::exception_without_parameter::Errors, kappa_kasa::public_data::HalfInfluenceMap) {
    influence.fold((error, InfluenceNodeMap::empty()), &mut |(x, y), list, (error, map)| {
        let (error, x) = handler::short_node_of_flattened_id(parameters, error, handler, compiled, *x);
        let (error, y) = handler::short_node_of_flattened_id(parameters, error, handler, compiled, *y);
        let old = map.find_option(&x).cloned().unwrap_or_else(InfluenceNodeMap::empty);
        let list: Vec<(Location, Location)> = kappa_kasa::frontend::influence_labels::convert_label_set_couple(list)
            .into_iter()
            .map(|(a, b)| (convert_label(a), convert_label(b)))
            .collect();
        (error, map.add(x, old.add(y, list)))
    })
}

/// `extract_all_nodes_of_influence_map state (nodes, _, _)` (its errors are
/// dropped)
pub fn extract_all_nodes_of_influence_map(state: State, nodes: &[CRuleId]) -> Result<(State, Vec<RefinedInfluenceNode>), Fatal> {
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    let (state, compiled) = export::get_c_compilation(state)?;
    let mut error = state.errors.clone();
    let mut out = Vec::with_capacity(nodes.len());
    for id in nodes {
        let (e, head) = handler::refined_node_of_flattened_id(&parameters, error, &handler, &compiled, *id);
        error = e;
        out.push(head);
    }
    Ok((state, out))
}

/// `convert_influence_map state (nodes, wake_up_map, inhibition_map)`
pub fn convert_influence_map(state: State, im: &InternalInfluenceMap) -> Result<(State, InfluenceMap), Fatal> {
    let (state, nodes) = extract_all_nodes_of_influence_map(state, &im.0)?;
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    let (state, compiled) = export::get_c_compilation(state)?;
    let error = state.errors.clone();
    let (error, positive) = convert_half_influence_map(&parameters, error, &handler, &compiled, &im.1);
    let (error, negative) = convert_half_influence_map(&parameters, error, &handler, &compiled, &im.2);
    Ok((State { errors: error, ..state }, InfluenceMap { nodes, positive, negative }))
}

/// `compute_map_gen get store convert ~accuracy_level ~do_we_show_title
/// ~log_title state`, the title printed by `compute_show_title`
fn show_title_now(title: &'static str, state: &State) {
    export::show_title(&Gen { log_title: Some(title), ..Gen::default() }, state);
}

/// `get_influence_map ?accuracy_level state` (the public one)
pub fn get_influence_map(level: AccuracyLevel, state: State) -> Result<(State, InfluenceMap), Fatal> {
    get_gen(
        Gen::default(),
        move |s| s.influence_map.find_option(&level).cloned(),
        move |_show, state| {
            let title =
                if level == AccuracyLevel::Low { "Compute the influence map" } else { "Refine the influence map" };
            show_title_now(title, &state);
            let (state, internal) = export::get_internal_influence_map(level, state)?;
            let (state, rep) = convert_influence_map(state, &internal)?;
            Ok((State { influence_map: state.influence_map.add(level, rep.clone()), ..state }, rep))
        },
        None,
        state,
    )
}

/// `get_bidirectional_influence_map ?accuracy_level state`
fn get_bidirectional_influence_map(level: AccuracyLevel, state: State) -> Result<(State, Rc<BidirectionalInfluenceMap>), Fatal> {
    get_gen(
        Gen::default(),
        move |s| s.bidirectional_influence_map.find_option(&level).cloned(),
        move |_show, state| {
            let title = if level == AccuracyLevel::Low {
                "Compute the bidirectional influence map"
            } else {
                "Refine the bidirectional influence map"
            };
            show_title_now(title, &state);
            let (state, internal) = export::get_internal_influence_map(level, state)?;
            // convert_to_birectional_influence_map (its show_title is a no-op)
            let (state, nrules) = nrules(state)?;
            let (state, nvars) = nvars(state)?;
            let rep = Rc::new(bidirectional_influence_map::convert(nrules, nvars, &internal));
            Ok((State { bidirectional_influence_map: state.bidirectional_influence_map.add(level, rep.clone()), ..state }, rep))
        },
        None,
        state,
    )
}

/// `get_influence_map_blackboard` (never stored in the state: a fresh one
/// at each call)
fn get_influence_map_blackboard(state: State) -> Result<(State, rs::LocalInfluenceMapBlackboard), Fatal> {
    get_gen(
        Gen { log_title: Some("Preparing data-structures for local influence map"), ..Gen::default() },
        |_| None,
        |show, state| {
            show(&state);
            let (state, nrules) = nrules(state)?;
            let (state, nvars) = nvars(state)?;
            Ok((state, local_influence_map::init_blackboard(nrules, nvars)))
        },
        None,
        state,
    )
}

/// `get_local_internal_influence_map ?accuracy_level ?fwd ?bwd ~total origin state`
pub fn get_local_internal_influence_map(
    level: AccuracyLevel,
    fwd: Option<i64>,
    bwd: Option<i64>,
    total: i64,
    origin: CRuleId,
    state: State,
) -> Result<(State, InternalInfluenceMap), Fatal> {
    let parameters = state.parameters.clone();
    let error = state.errors.clone();
    let (state, bidirectional) = get_bidirectional_influence_map(level, state)?;
    let (state, blackboard) = get_influence_map_blackboard(state)?;
    let (error, local, _blackboard) =
        local_influence_map::explore_influence_map(fwd, bwd, total, &parameters, error, blackboard, origin, &bidirectional);
    Ok((State { errors: error, ..state }, local))
}

/// `get_all_nodes_of_influence_map ?accuracy_level state`
pub fn get_all_nodes_of_influence_map(level: AccuracyLevel, state: State) -> Result<(State, Vec<RefinedInfluenceNode>), Fatal> {
    let (state, im) = export::get_internal_influence_map(level, state)?;
    extract_all_nodes_of_influence_map(state, &im.0)
}

// ---------------------------------------------------------------------------
// contact map

fn simplify_site(site: &kappa_kasa::frontend::ckappa_sig::Site) -> String {
    match site {
        SiteType::Counter(s) | SiteType::Binding(s) | SiteType::Internal(s) => s.clone(),
    }
}

/// `rename_links parameters handler error map links`
fn rename_links(
    parameters: &Parameters,
    handler: &kappa_kasa::frontend::cckappa_sig::KappaHandler,
    error: kappa_params::exception_without_parameter::Errors,
    map: &BTreeMap<(String, String), (i64, i64)>,
    links: &Links,
) -> (kappa_params::exception_without_parameter::Errors, Links) {
    match links {
        Links::Links(l) => {
            let mut error = error;
            let mut out = Vec::with_capacity(l.len());
            // `fold_left ... (List.rev l)` consing: the last link first
            for &((_, i), j) in l.iter().rev() {
                let (e, agent) = handler::translate_agent_gen(Some((FILE, 415)), None, "unknown agent type", parameters, error, handler, i);
                let (e, site) =
                    handler::translate_site_gen(Some((FILE, 420)), None, "unknown agent type", parameters, e, handler, i, j);
                let (e, link) = match map.get(&(agent, simplify_site(&site))) {
                    None => warn(parameters, e, (FILE, 425), "", Exn::Exit, ((0, 0), 0)),
                    Some(&(i, j)) => (e, ((0, i), j)),
                };
                error = e;
                out.push(link);
            }
            out.reverse();
            (error, Links::Links(out))
        }
        x => (error, x.clone()),
    }
}

/// `reindex parameters error handler list`
fn reindex(
    parameters: &Parameters,
    error: kappa_params::exception_without_parameter::Errors,
    handler: &kappa_kasa::frontend::cckappa_sig::KappaHandler,
    list: Vec<CcNode>,
) -> (kappa_params::exception_without_parameter::Errors, Vec<Option<CcNode>>) {
    let mut map = BTreeMap::new();
    for (counter_ag, node) in list.iter().enumerate() {
        for (counter_site, site) in node.node_sites.iter().enumerate() {
            map.insert((node.node_type.clone(), site.site_name.clone()), (counter_ag as i64, counter_site as i64));
        }
    }
    // `Array.fold_right`: the last node (and site) first
    let mut error = error;
    let mut out: Vec<Option<CcNode>> = Vec::with_capacity(list.len());
    for node in list.into_iter().rev() {
        let mut sites = Vec::with_capacity(node.node_sites.len());
        for site in node.node_sites.iter().rev() {
            let site = match &site.site_type {
                Site::Counter(_) => site.clone(),
                Site::Port(p) => {
                    let (e, new_links) = rename_links(parameters, handler, error, &map, &p.port_links);
                    error = e;
                    CcSite {
                        site_name: site.site_name.clone(),
                        site_type: Site::Port(CcPort { port_links: new_links, port_states: p.port_states.clone() }),
                    }
                }
            };
            sites.push(site);
        }
        sites.reverse();
        out.push(Some(CcNode { node_sites: sites, ..node }));
    }
    out.reverse();
    (error, out)
}

/// per site name: the internal states and the partner (agent, site) ids
type SiteMap = BTreeMap<String, (Vec<String>, Vec<(i64, i64)>)>;

/// `convert_contact_map_map_to_list sol` (ascending agent and site names)
fn convert_contact_map_map_to_list(sol: &BTreeMap<String, SiteMap>) -> Vec<CcNode> {
    sol.iter()
        .map(|(a, data)| CcNode {
            node_type: a.clone(),
            node_id: None,
            node_sites: data
                .iter()
                .map(|(s, (props, links))| CcSite {
                    site_name: s.clone(),
                    site_type: Site::Port(CcPort {
                        port_links: Links::Links(links.iter().map(|&(i, j)| ((0, i), j)).collect()),
                        port_states: Some(props.clone()),
                    }),
                })
                .collect(),
        })
        .collect()
}

/// `convert_contact_map show_title state contact_map`
fn convert_contact_map(state: State, contact_map: &InternalContactMap) -> Result<(State, ContactMap), Fatal> {
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    let mut error = state.errors.clone();
    // AgentProj.monadic_proj_map_i: the old value is ignored (`_`), the
    // last agent of a name wins
    let mut sol: BTreeMap<String, SiteMap> = BTreeMap::new();
    for (ag, sitemap) in contact_map.bindings() {
        let (e, key) = handler::translate_agent_gen(Some((FILE, 1316)), None, "unknown agent type", &parameters, error, &handler, ag);
        error = e;
        // SiteProj.monadic_proj_map_i from ([], [])
        let mut sites: SiteMap = BTreeMap::new();
        for (site, (list_a2, list_b2)) in sitemap.bindings() {
            let (e, s) = handler::translate_site(&parameters, error, &handler, ag, site);
            error = e;
            let site_key = handler::print_site_contact_map(&s);
            let (list_a, list_b) = sites.get(&site_key).cloned().unwrap_or_default();
            // fold_left over (List.rev list_a') consing onto list_a
            let mut new_a = list_a;
            for state in list_a2.iter().rev() {
                let (e, st) = handler::translate_state(&parameters, error, &handler, ag, site, *state);
                error = e;
                match st {
                    SiteType::Internal(st) => new_a.insert(0, st),
                    SiteType::Counter(_) | SiteType::Binding(_) => {
                        error = warn(&parameters, error, (FILE, 1338), "", Exn::Exit, ()).0;
                    }
                }
            }
            let mut new_b = list_b;
            for &(a, s) in list_b2.iter().rev() {
                new_b.insert(0, (a, s));
            }
            sites.insert(site_key, (new_a, new_b));
        }
        sol.insert(key, sites);
    }
    let list = convert_contact_map_map_to_list(&sol);
    let (error, list) = reindex(&parameters, error, &handler, list);
    Ok((State { errors: error, ..state }, vec![list]))
}

/// `get_contact_map ?accuracy_level state` (the public one)
pub fn get_contact_map(level: AccuracyLevel, state: State) -> Result<(State, ContactMap), Fatal> {
    get_gen(
        Gen::default(),
        move |s| s.contact_map.find_option(&level).cloned(),
        move |_show, state| {
            let title = if level == AccuracyLevel::Low { "Compute the contact map" } else { "Refine the contact map" };
            show_title_now(title, &state);
            let (state, internal) = export::get_internal_contact_map(level, state)?;
            let (state, rep) = convert_contact_map(state, &internal)?;
            Ok((State { contact_map: state.contact_map.add(level, rep.clone()), ..state }, rep))
        },
        None,
        state,
    )
}

// ---------------------------------------------------------------------------
// strongly connected components

/// `translate_scc_decomposition state internal_scc`
fn translate_scc_decomposition(state: State, internal: &rs::InternalSccDecomposition) -> Result<(State, kappa_kasa::public_data::Scc), Fatal> {
    let mut error = state.errors.clone();
    let parameters = state.parameters.clone();
    let (state, handler) = export::get_handler(state)?;
    // the components and their pairs in order, no extra empty component
    // (UB-127: upstream consed from `[ [] ]`)
    let mut scc: kappa_kasa::public_data::Scc = Vec::new();
    for list in internal {
        let mut store_list = Vec::new();
        for &((ag, st), (ag2, st2)) in list {
            let (e, agent) = handler::translate_agent_gen(Some((FILE, 1455)), None, "unknown agent type", &parameters, error, &handler, ag);
            let (e, site) = handler::translate_site(&parameters, e, &handler, ag, st);
            let site = simplify_site(&site);
            let (e, agent2) = handler::translate_agent_gen(Some((FILE, 1463)), None, "unknown agent type", &parameters, e, &handler, ag2);
            let (e, site2) = handler::translate_site(&parameters, e, &handler, ag2, st2);
            let site2 = simplify_site(&site2);
            error = e;
            store_list.push(((agent, site), (agent2, site2)));
        }
        scc.push(store_list);
    }
    Ok((State { errors: error, ..state }, scc))
}

/// `get_scc_decomposition ?accuracy_level_cm ?accuracy_level_scc state`
/// (the public one)
pub fn get_scc_decomposition(cm: AccuracyLevel, scc_level: AccuracyLevel, state: State) -> Result<(State, kappa_kasa::public_data::Scc), Fatal> {
    get_gen(
        Gen::default(),
        move |s| s.scc_decomposition.find_option(&cm).and_then(|m| m.find_option(&scc_level)).cloned(),
        move |_show, state| {
            show_title_now("Detect potential polymers", &state);
            let (state, internal) = get_internal_scc_decomposition_titled(cm, scc_level, state)?;
            let (state, rep) = translate_scc_decomposition(state, &internal)?;
            let old = state.scc_decomposition.find_option(&cm).cloned().unwrap_or_else(kappa_kasa::public_data::AccuracyMap::empty);
            let scc_decomposition = state.scc_decomposition.add(cm, old.add(scc_level, rep.clone()));
            Ok((State { scc_decomposition, ..state }, rep))
        },
        None,
        state,
    )
}

/// `get_internal_scc_decomposition` (its own title arguments are ignored
/// by `compute_internal_scc_decomposition`)
fn get_internal_scc_decomposition_titled(
    cm: AccuracyLevel,
    scc_level: AccuracyLevel,
    state: State,
) -> Result<(State, rs::InternalSccDecomposition), Fatal> {
    export::get_internal_scc_decomposition(cm, scc_level, state)
}

// ---------------------------------------------------------------------------
// reachability results

fn reach<T: Clone>(
    title: &'static str,
    get: fn(&State) -> Option<T>,
    line: i64,
    state: State,
) -> Result<(State, T), Fatal> {
    get_gen(
        Gen { do_we_show_title: export::title_only_in_kasa, log_title: Some(title), ..Gen::default() },
        get,
        |_show, state| {
            let (state, _) = export::get_reachability_analysis(state)?;
            match get(&state) {
                Some(l) => Ok((state, l)),
                None => Err(assert_failure(line, 16)),
            }
        },
        None,
        state,
    )
}

/// `get_dead_rules`
pub fn get_dead_rules(state: State) -> Result<(State, kappa_kasa::public_data::DeadRules), Fatal> {
    reach("Detecting which rules may be triggered during simulations", |s| s.dead_rules.clone(), 1852, state)
}

/// `get_conditionally_dead_rules`
pub fn get_conditionally_dead_rules(state: State) -> Result<(State, kappa_kasa::public_data::RuleDeadnessConditions), Fatal> {
    reach(
        "Detecting for which valuations of the boolean parameters each rule may be triggered during simulations",
        |s| s.conditionally_dead_rules.clone(),
        1864,
        state,
    )
}

/// `get_dead_agents`
pub fn get_dead_agents(state: State) -> Result<(State, kappa_kasa::public_data::DeadAgents), Fatal> {
    reach("Detecting which agents may occur during simulations", |s| s.dead_agents.clone(), 1900, state)
}

/// `get_conditionally_dead_agents`
pub fn get_conditionally_dead_agents(state: State) -> Result<(State, kappa_kasa::public_data::AgentDeadnessConditions), Fatal> {
    reach(
        "Detecting for which valuations of the boolean parameters each agent may occur during simulations",
        |s| s.conditionally_dead_agents.clone(),
        1912,
        state,
    )
}

/// `get_separating_transitions`: the reachability analysis is run again
/// with the separating transitions on
pub fn get_separating_transitions(state: State) -> Result<(State, kappa_kasa::public_data::SeparatingTransitions), Fatal> {
    get_gen(
        Gen {
            do_we_show_title: export::title_only_in_kasa,
            log_title: Some("Detecting separating transitions"),
            ..Gen::default()
        },
        |s| s.separating_transitions.clone(),
        |show, state| {
            let parameters = state.parameters.clone();
            let parameters2 = rp::set_compute_separating_transitions(&parameters, true);
            let state2 = State { parameters: parameters2, ..state };
            let (state2, _) = export::compute_reachability_result(show, state2)?;
            let (state2, _) = export::get_reachability_analysis(state2)?;
            let state = State { parameters, ..state2 };
            match state.separating_transitions.clone() {
                Some(l) => Ok((state, l)),
                None => Err(assert_failure(1885, 16)),
            }
        },
        None,
        state,
    )
}

/// `get_constraints_list` (the public one)
pub fn get_constraints_list(state: State) -> Result<(State, rs::ConstraintsList), Fatal> {
    get_gen(
        Gen { do_we_show_title: export::title_only_in_kasa, log_title: Some("translate refinement lemmas"), ..Gen::default() },
        |s| s.constraints_list.clone(),
        |_show, state| {
            let error = state.errors.clone();
            let (state, internal) = export::get_internal_constraints_list(state)?;
            let mut error = error;
            let mut constraints_list: rs::ConstraintsList = Vec::new();
            for (domain_name, lemma_list) in &internal {
                let mut current_list = Vec::new();
                for lem in lemma_list {
                    let string_version = kappa_kasa::site_graphs::site_graphs::get_string_version(&lem.hyp);
                    let (e, site_graph) = kappa_kasa::backend::ckappa_site_graph::site_graph_to_list(error, string_version);
                    let (e, refinement) = kappa_kasa::backend::ckappa_site_graph::site_graph_list_to_list(e, &lem.refinement);
                    error = e;
                    current_list.insert(0, kappa_kasa::public_data::Lemma { hyp: site_graph, refinement });
                }
                current_list.reverse();
                constraints_list.insert(0, (domain_name.clone(), current_list));
            }
            Ok((State { constraints_list: Some(constraints_list.clone()), errors: error, ..state }, constraints_list))
        },
        None,
        state,
    )
}

/// `get_constraints_list_to_json state`
pub fn get_constraints_list_to_json(state: State) -> Result<(State, kappa_ds::json::Json), Fatal> {
    let (state, l) = get_constraints_list(state)?;
    Ok((state, kappa_kasa::remanent_state_json::lemmas_list_to_json(&l)))
}

// ---------------------------------------------------------------------------
// Export_to_json

/// `Export_to_json.get_local_influence_map ?accuracy_level ?bwd ?fwd ~total ?origin state`
pub fn json_local_influence_map(
    level: AccuracyLevel,
    fwd: Option<i64>,
    bwd: Option<i64>,
    total: i64,
    origin: Option<ShortInfluenceNode>,
    state: State,
) -> Result<(State, kappa_ds::json::Json), Fatal> {
    let (state, flattened_id) = flattened_id_of_short_node_opt_or_default_origin(state, origin)?;
    // `Export.get_local_influence_map`: the local map and its conversion
    let (state, local) = get_local_internal_influence_map(level, fwd, bwd, total, flattened_id, state)?;
    let (state, im) = convert_influence_map(state, &local)?;
    let (state, origin) = refined_node_of_flattened_id(state, flattened_id)?;
    Ok((state, pj::local_influence_map_to_json(level, total, bwd, fwd, &origin, &im)))
}

/// `short_default_origin_of_influence_map state`
fn short_default_origin_of_influence_map(state: State) -> Result<(State, Option<ShortInfluenceNode>), Fatal> {
    let (state, o) = refined_node_of_flattened_id(state, 0)?;
    Ok((state, o.as_ref().map(pj::short_node_of_refined_node)))
}

/// `flattened_id_of_short_node_opt_or_default_origin state short_node_opt`
fn flattened_id_of_short_node_opt_or_default_origin(state: State, n: Option<ShortInfluenceNode>) -> Result<(State, i64), Fatal> {
    let (state, n) = match n {
        Some(_) => (state, n),
        None => short_default_origin_of_influence_map(state)?,
    };
    flattened_id_of_short_node_opt(state, &n)
}

/// `Export_to_json.previous_node_in_influence_map state short_node_opt`
pub fn previous_node_in_influence_map(state: State, n: Option<ShortInfluenceNode>) -> Result<(State, kappa_ds::json::Json), Fatal> {
    let (state, nrules) = nrules(state)?;
    let (state, nvars) = nvars(state)?;
    let last = nrules + nvars - 1;
    let (state, next) = if last == -1 {
        (state, None)
    } else {
        let (state, id) = flattened_id_of_short_node_opt_or_default_origin(state, n)?;
        if id == 0 {
            refined_node_of_flattened_id(state, last.max(0))?
        } else {
            refined_node_of_flattened_id(state, id - 1)?
        }
    };
    Ok((state, pj::of_option(&next, pj::refined_influence_node_to_json)))
}

/// `Export_to_json.next_node_in_influence_map state short_node_opt`
pub fn next_node_in_influence_map(state: State, n: Option<ShortInfluenceNode>) -> Result<(State, kappa_ds::json::Json), Fatal> {
    let (state, nrules) = nrules(state)?;
    let (state, nvars) = nvars(state)?;
    let last = nrules + nvars - 1;
    let (state, next) = if last == -1 {
        (state, None)
    } else {
        let (state, id) = flattened_id_of_short_node_opt_or_default_origin(state, n)?;
        if id == last {
            refined_node_of_flattened_id(state, 0)?
        } else {
            refined_node_of_flattened_id(state, id + 1)?
        }
    };
    Ok((state, pj::of_option(&next, pj::refined_influence_node_to_json)))
}

/// `Export_to_json.default_origin_of_influence_map state`
pub fn default_origin_of_influence_map(state: State) -> Result<(State, kappa_ds::json::Json), Fatal> {
    let (state, node) = refined_node_of_flattened_id(state, 0)?;
    Ok((state, pj::of_option(&node, pj::refined_influence_node_to_json)))
}
