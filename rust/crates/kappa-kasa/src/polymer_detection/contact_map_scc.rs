//! Port of core/KaSa_rep/polymer_detection/contact_map_scc.ml: the
//! strongly connected components of the graph whose nodes are the bonds of
//! the contact map, with an edge from `(A,s)--(B,t)` to `(B,u)--(C,v)` when
//! `u <> t` (potential polymers).
//!
//! OCaml lists are `Vec`s with the head first.

use crate::frontend::build_graph;
use crate::frontend::cckappa_sig::{KappaHandler, Mixture};
use crate::frontend::ckappa_sig::{CAgentName, CSiteName, PairAgentSiteMap, PairAgentSiteSet};
use crate::frontend::preprocess;
use crate::remanent_state::{InternalContactMap, InternalSccDecomposition};
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_toolset::graphs::{self, Nodearray};
use kappa_toolset::int_storage::Storage;
use kappa_toolset::map_wrapper::{map as wmap, set as wset};

const FILE: &str = "core/KaSa_rep/polymer_detection/contact_map_scc.ml";

/// `site`
pub type Site = (CAgentName, CSiteName);
/// `node`
pub type Node = (Site, Site);
/// `converted_contact_map`
pub type ConvertedContactMap = PairAgentSiteMap<Vec<Node>>;

fn ok<T>(r: Result<T, Exn>) -> T {
    crate::ok(r)
}

/// `add_edges parameters error (agent_name, site_name, agent_name', site_name') site_name_list graph`
fn add_edges(
    parameters: &Parameters,
    error: Errors,
    (agent_name, site_name, agent_name2, site_name2): (CAgentName, CSiteName, CAgentName, CSiteName),
    site_name_list: &[(CSiteName, Vec<Site>)],
    graph: &ConvertedContactMap,
) -> (Errors, ConvertedContactMap) {
    let edge = ((agent_name, site_name), (agent_name2, site_name2));
    let (error, mut old) = wmap::find_default_without_logs(parameters, error, Vec::new(), &edge, graph);
    for (site_name3, partners) in site_name_list {
        for &(agent_name4, site_name4) in partners {
            old.insert(0, ((agent_name2, *site_name3), (agent_name4, site_name4)));
        }
    }
    wmap::add_or_overwrite(parameters, error, edge, old, graph)
}

/// `convert_contact_map parameters error contact_map`
pub fn convert_contact_map(
    parameters: &Parameters,
    error: Errors,
    contact_map: &InternalContactMap,
) -> (Errors, ConvertedContactMap) {
    let mut error = error;
    let mut graph = ConvertedContactMap::empty();
    for (agent_name, interface) in contact_map.bindings() {
        for (site_name, (_, partners)) in interface.bindings() {
            for &(agent_name2, site_name2) in &partners {
                let (e, pair_opt) = wmap::find_option(parameters, error, &agent_name2, contact_map);
                let (e, g) = match pair_opt {
                    None => warn(parameters, e, (FILE, 98), "", Exn::Exit, graph),
                    Some(interface2) => {
                        let mut others: Vec<(CSiteName, Vec<Site>)> = Vec::new();
                        for (site_name3, (_, partners3)) in interface2.bindings() {
                            if !(partners3.is_empty() || site_name3 == site_name2) {
                                others.insert(0, (site_name3, partners3));
                            }
                        }
                        add_edges(parameters, e, (agent_name, site_name, agent_name2, site_name2), &others, &graph)
                    }
                };
                error = e;
                graph = g;
            }
        }
    }
    (error, graph)
}

/// `mixture_of_edge parameters error handler edge`
fn mixture_of_edge(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    (((ag, st), (ag1, st1)), ((ag2, st2), (ag3, st3))): (Node, Node),
) -> (Errors, Mixture) {
    if ag1 != ag2 || st1 == st2 {
        let (error, mixture) = preprocess::empty_mixture(parameters, error);
        warn(parameters, error, (FILE, 122), "", Exn::Exit, mixture)
    } else {
        let (error, mixture) = build_graph::init(parameters, error, handler);
        let (error, ag_id, mixture) = build_graph::add_agent(parameters, error, ag, mixture);
        let (error, ag_id1, mixture) = build_graph::add_agent(parameters, error, ag1, mixture);
        let (error, ag_id2, mixture) = build_graph::add_agent(parameters, error, ag3, mixture);
        let (error, mixture) = build_graph::add_site(parameters, error, ag_id, st, mixture);
        let (error, mixture) = build_graph::add_site(parameters, error, ag_id1, st1, mixture);
        let (error, mixture) = build_graph::add_site(parameters, error, ag_id1, st2, mixture);
        let (error, mixture) = build_graph::add_site(parameters, error, ag_id2, st3, mixture);
        let (error, mixture) = build_graph::add_link(parameters, error, ag_id, st, ag_id1, st1, mixture);
        let (error, mixture) = build_graph::add_link(parameters, error, ag_id1, st2, ag_id2, st3, mixture);
        (error, build_graph::export(mixture))
    }
}

/// `filter_edges_in_converted_contact_map parameters error handler static
/// dynamic is_reachable converted_contact_map` (the static and dynamic
/// information are threaded by `is_reachable`)
pub fn filter_edges_in_converted_contact_map(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    is_reachable: &mut dyn FnMut(&Parameters, Errors, &Mixture) -> (Errors, bool),
    converted_contact_map: &ConvertedContactMap,
) -> (Errors, ConvertedContactMap) {
    let mut error = error;
    let mut map = ConvertedContactMap::empty();
    for (node1, potential_sites) in converted_contact_map.bindings() {
        let mut potential_sites2: Vec<Node> = Vec::new();
        for node2 in &potential_sites {
            let (e, mixture) = mixture_of_edge(parameters, error, handler, (node1, *node2));
            let (e, b) = is_reachable(parameters, e, &mixture);
            if b {
                potential_sites2.insert(0, *node2);
            }
            error = e;
        }
        if !potential_sites2.is_empty() {
            let (error2, map2) = wmap::add(parameters, error.clone(), node1, potential_sites2, &map);
            error = check_point(parameters, error, error2, (FILE, 210), "", Exn::Exit);
            map = map2;
        }
    }
    (error, map)
}

/// `keep_list parameters error self l`
fn keep_list(parameters: &Parameters, error: Errors, self_: &graphs::NodeArray<bool>, l: &[graphs::Node]) -> (Errors, bool) {
    match l {
        [] => (error, false),
        [x] => match ok(Nodearray::unsafe_get(parameters, error, *x, self_)) {
            (error, Some(true)) => (error, true),
            (error, _) => (error, false),
        },
        _ => (error, true),
    }
}

/// `compute_graph_scc parameters error contact_map_converted`
pub fn compute_graph_scc(
    parameters: &Parameters,
    error: Errors,
    contact_map_converted: &ConvertedContactMap,
) -> (Errors, InternalSccDecomposition) {
    // `edges_list`, in the order of the fold (OCaml's list reversed)
    let mut error = error;
    let mut nodes = PairAgentSiteSet::empty();
    let mut edges_in_order: Vec<(Node, Node)> = Vec::new();
    for (node1, potential_sites) in contact_map_converted.bindings() {
        let (e, n) = wset::add_when_not_in(parameters, error, node1, &nodes);
        error = e;
        nodes = n;
        for node2 in &potential_sites {
            let (e, n) = wset::add_when_not_in(parameters, error, *node2, &nodes);
            error = e;
            nodes = n;
            edges_in_order.push((node1, *node2));
        }
    }
    let nodes = wset::elements(&nodes);
    let n_nodes = nodes.len() as i64;
    let nodes_array: Vec<Node> = nodes.clone();
    let (e, mut self_) = ok(Nodearray::create(parameters, error, n_nodes));
    error = e;
    let mut nodes_map: PairAgentSiteMap<graphs::Node> = PairAgentSiteMap::empty();
    for (i, node) in nodes.iter().enumerate() {
        let (e, m) = wmap::add(parameters, error, *node, graphs::node_of_int(i as i64), &nodes_map);
        error = e;
        nodes_map = m;
    }
    // `nodes`: the node ids, head = the last one
    let node_list: Vec<graphs::Node> = (0..n_nodes).rev().map(graphs::node_of_int).collect();
    // the fold over `edges_list` (OCaml: reversed order of the fold above)
    // conses: the result is in the order of the first fold, head first
    let mut edges: Vec<(graphs::Node, (), graphs::Node)> = Vec::new();
    for (a, b) in edges_in_order.iter().rev() {
        let (e, node_opt) = wmap::find_option(parameters, error, a, &nodes_map);
        let (e, node_opt2) = wmap::find_option(parameters, e, b, &nodes_map);
        error = e;
        match (node_opt, node_opt2) {
            (Some(a), Some(b)) => {
                if a == b {
                    let (e, s) = ok(Nodearray::set(parameters, error, a, true, self_));
                    error = e;
                    self_ = s;
                }
                edges.insert(0, (a, (), b));
            }
            _ => {
                let (e, ()) = warn(parameters, error, (FILE, 286), "", Exn::Exit, ());
                error = e;
            }
        }
    }
    let (e, graph) = ok(graphs::create(parameters, error, &mut |_| (), &node_list, &edges));
    let (e, _low, _pre, _on_stack, scc) = ok(graphs::compute_scc(None, None, None, parameters, e, &mut |_| String::new(), &graph));
    error = e;
    // the fold over `List.rev scc` conses the kept components: they stay
    // in the order of `scc`
    let mut kept: Vec<Vec<graphs::Node>> = Vec::new();
    for a in scc.into_iter().rev() {
        let (e, b) = keep_list(parameters, error, &self_, &a);
        error = e;
        if b {
            kept.insert(0, a);
        }
    }
    let scc = kept
        .into_iter()
        .map(|a| a.into_iter().map(|b| nodes_array[graphs::int_of_node(b) as usize]).collect())
        .collect();
    (error, scc)
}
