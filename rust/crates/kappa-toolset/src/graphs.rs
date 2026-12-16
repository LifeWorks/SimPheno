//! Port of core/KaSa_rep/more_datastructures/graphs.ml (`Graphs`):
//! labelled graphs on int nodes, strongly connected components (Tarjan)
//! and bridges between them.
//!
//! Faithfulness points: node labels and edge lists live in
//! `Quick_key_list (Int_storage_imperatif)` arrays (so iteration follows
//! the order in which nodes got their first label/edge), edge lists are
//! OCaml lists (most recently added edge first, [`PList`]), the working
//! arrays are `Nearly_inf_Imperatif` and are `free_all`ed before being
//! returned, as in OCaml. Traces are printed when `get_trace` is set.

use crate::int_storage::{IntStorageImperatif, NearlyInfImperatif, QuickKeyList, Storage, R};
use kappa_ds::map::Map;
use kappa_logging::lfprintf;
use kappa_logging::loggers::print_newline;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters::{get_logger, get_trace};
use kappa_params::remanent_parameters_sig::Parameters;

const FILE: &str = "core/KaSa_rep/more_datastructures/graphs.ml";
const LOCAL_TRACE: bool = false;

/// `node`
pub type Node = i64;

pub fn node_of_int(x: i64) -> Node {
    x
}

pub fn int_of_node(x: Node) -> i64 {
    x
}

/// `NodeMap`
pub type NodeMap<V> = Map<Node, V>;

/// `Fixed_size_array`
pub type FixedSizeArray = QuickKeyList<IntStorageImperatif>;
/// `Nodearray`
pub type Nodearray = NearlyInfImperatif;
/// `'a Nodearray.t`
pub type NodeArray<A> = <Nodearray as Storage>::T<A>;
type Fixed<A> = <FixedSizeArray as Storage>::T<A>;

/// `('node_labels, 'edge_labels) graph`
#[derive(Debug)]
pub struct Graph<NL: Clone, EL: Clone> {
    node_labels: Fixed<NL>,
    edges: Fixed<PList<(Node, EL)>>,
}

impl<NL: Clone, EL: Clone> Clone for Graph<NL, EL> {
    fn clone(&self) -> Self {
        Graph {
            node_labels: self.node_labels.clone(),
            edges: self.edges.clone(),
        }
    }
}

/// `create parameters error node_of_node_label node_list edge_list`
pub fn create<NL: Clone, EL: Clone>(
    parameters: &Parameters,
    error: Errors,
    node_of_node_label: &mut dyn FnMut(Node) -> NL,
    node_list: &[Node],
    edge_list: &[(Node, EL, Node)],
) -> R<(Errors, Graph<NL, EL>)> {
    let max_node = node_list.iter().fold(0, |m, i| m.max(int_of_node(*i)));
    let (error, nodes) = FixedSizeArray::create(parameters, error, max_node)?;
    let mut error = error;
    let mut nodes = nodes;
    for i in node_list.iter().rev() {
        let (e, n) = FixedSizeArray::set(parameters, error, *i, node_of_node_label(*i), nodes)?;
        error = e;
        nodes = n;
    }
    let (error, edges) = FixedSizeArray::create::<PList<(Node, EL)>>(parameters, error, max_node)?;
    let mut error = error;
    let mut edges = edges;
    for (n1, label, n2) in edge_list {
        let (e, old) = FixedSizeArray::unsafe_get(parameters, error, *n1, &edges)?;
        let old = old.unwrap_or_default();
        let (e, ed) =
            FixedSizeArray::set(parameters, e, *n1, old.cons((*n2, label.clone())), edges)?;
        error = e;
        edges = ed;
    }
    Ok((
        error,
        Graph {
            node_labels: nodes,
            edges,
        },
    ))
}

fn get(parameters: &Parameters, error: Errors, i: Node, t: &NodeArray<i64>) -> R<(Errors, i64)> {
    Ok(match Nodearray::unsafe_get(parameters, error, i, t)? {
        (e, Some(i)) => (e, i),
        (e, None) => (e, -1),
    })
}

fn get_b(
    parameters: &Parameters,
    error: Errors,
    i: Node,
    t: &NodeArray<bool>,
) -> R<(Errors, bool)> {
    Ok(match Nodearray::unsafe_get(parameters, error, i, t)? {
        (e, Some(b)) => (e, b),
        (e, None) => (e, false),
    })
}

struct SccState {
    pre: NodeArray<i64>,
    low: NodeArray<i64>,
    counter: i64,
    on_stack: NodeArray<bool>,
    /// the OCaml list reversed (head last)
    scc_list: Vec<Vec<Node>>,
    /// the OCaml list reversed (head last)
    stack: Vec<Node>,
}

fn aux<NL: Clone, EL: Clone>(
    parameters: &Parameters,
    error: Errors,
    st: SccState,
    v: Node,
    graph: &Graph<NL, EL>,
) -> R<(Errors, SccState)> {
    let SccState {
        pre,
        low,
        counter,
        on_stack,
        scc_list,
        mut stack,
    } = st;
    let (error, pre) = Nodearray::set(parameters, error, v, counter, pre)?;
    let (error, low) = Nodearray::set(parameters, error, v, counter, low)?;
    stack.push(v);
    let (error, on_stack) = Nodearray::set(parameters, error, v, true, on_stack)?;
    let counter = counter + 1;
    let (mut error, edges_v) = match FixedSizeArray::unsafe_get(parameters, error, v, &graph.edges)?
    {
        (e, None) => (e, PList::new()),
        (e, Some(a)) => (e, a),
    };
    let mut st = SccState {
        pre,
        low,
        counter,
        on_stack,
        scc_list,
        stack,
    };
    for (w, _) in edges_v.iter() {
        let w = *w;
        let (e, pre_w) = get(parameters, error, w, &st.pre)?;
        if pre_w == -1 {
            let (e, st2) = aux(parameters, e, st, w, graph)?;
            st = st2;
            let (e, low_v) = get(parameters, e, v, &st.low)?;
            let (e, low_w) = get(parameters, e, w, &st.low)?;
            let (e, low) = Nodearray::set(parameters, e, v, low_v.min(low_w), st.low)?;
            st.low = low;
            error = e;
        } else {
            let (e, b) = get_b(parameters, e, w, &st.on_stack)?;
            if b {
                let (e, low_v) = get(parameters, e, v, &st.low)?;
                let (e, pre_w) = get(parameters, e, w, &st.pre)?;
                let (e, low) = Nodearray::set(parameters, e, v, low_v.min(pre_w), st.low)?;
                st.low = low;
                error = e;
            } else {
                error = e;
            }
        }
    }
    let (error, low_v) = get(parameters, error, v, &st.low)?;
    let (mut error, pre_v) = get(parameters, error, v, &st.pre)?;
    if low_v == pre_v {
        // aux2: pop the stack down to v
        let mut cc = Vec::new();
        while let Some(w2) = st.stack.pop() {
            let (e, on_stack) = Nodearray::set(parameters, error, w2, false, st.on_stack)?;
            st.on_stack = on_stack;
            error = e;
            cc.push(w2);
            if w2 == v {
                break;
            }
        }
        // (OCaml: assert false on an empty stack; v is always on it)
        cc.reverse();
        st.scc_list.push(cc);
    }
    Ok((error, st))
}

fn trace_on(parameters: &Parameters) -> bool {
    LOCAL_TRACE || get_trace(parameters)
}

/// `compute_scc ?low ?pre ?on_stack parameters error n_to_string graph`
/// -> `(error, pre, low, on_stack, scc_list)` (the arrays are freed)
#[allow(clippy::type_complexity)]
pub fn compute_scc<NL: Clone, EL: Clone>(
    low: Option<NodeArray<i64>>,
    pre: Option<NodeArray<i64>>,
    on_stack: Option<NodeArray<bool>>,
    parameters: &Parameters,
    error: Errors,
    n_to_string: &mut dyn FnMut(&NL) -> String,
    graph: &Graph<NL, EL>,
) -> R<(
    Errors,
    NodeArray<i64>,
    NodeArray<i64>,
    NodeArray<bool>,
    Vec<Vec<Node>>,
)> {
    let error = if trace_on(parameters) {
        let logger = get_logger(parameters);
        lfprintf!(logger, "COMPUTE BRIDGE: \n Graph: \n Nodes: \n");
        let error = FixedSizeArray::iter(
            parameters,
            error,
            &mut |p, e, i, j: NL| {
                lfprintf!(get_logger(p), "%i %s;\n", i, n_to_string(&j).as_str());
                Ok(e)
            },
            &graph.node_labels,
        )?;
        FixedSizeArray::iter(
            parameters,
            error,
            &mut |p, e, i, l: PList<(Node, EL)>| {
                let logger = get_logger(p);
                lfprintf!(logger, "%i:", i);
                for (j, _) in l.iter() {
                    lfprintf!(logger, "%i,", *j);
                }
                print_newline(logger);
                Ok(e)
            },
            &graph.edges,
        )?
    } else {
        error
    };
    let (error, low, pre, on_stack) = match (low, pre, on_stack) {
        (Some(low), Some(pre), Some(on_stack)) => (error, low, pre, on_stack),
        (low, pre, on_stack) => {
            let (error, _max_node) = FixedSizeArray::fold(
                parameters,
                error,
                &mut |_, e, i, _, j: i64| Ok((e, int_of_node(i).max(j))),
                &graph.node_labels,
                0,
            )?;
            let (error, low) = match low {
                Some(low) => (error, low),
                None => Nodearray::create(parameters, error, 1)?,
            };
            let (error, pre) = match pre {
                Some(pre) => (error, pre),
                None => Nodearray::create(parameters, error, 1)?,
            };
            let (error, on_stack) = match on_stack {
                Some(o) => (error, o),
                None => Nodearray::create(parameters, error, 1)?,
            };
            (error, low, pre, on_stack)
        }
    };
    let st = SccState {
        pre,
        low,
        counter: 1,
        on_stack,
        scc_list: Vec::new(),
        stack: Vec::new(),
    };
    let (error, st) = FixedSizeArray::fold(
        parameters,
        error,
        &mut |p, e, v, _, st: SccState| {
            let (e, pre_v) = get(p, e, v, &st.pre)?;
            if pre_v == -1 {
                aux(p, e, st, v, graph)
            } else {
                Ok((e, st))
            }
        },
        &graph.node_labels,
        st,
    )?;
    let mut scc_list = st.scc_list;
    scc_list.reverse();
    if trace_on(parameters) {
        let logger = get_logger(parameters);
        lfprintf!(logger, "SCC");
        for list in &scc_list {
            for i in list {
                lfprintf!(logger, "%i;", *i);
            }
            lfprintf!(logger, "\n");
        }
        print_newline(logger);
    }
    let (error, pre) = Nodearray::free_all(parameters, error, st.pre)?;
    let (error, low) = Nodearray::free_all(parameters, error, st.low)?;
    let (error, on_stack) = Nodearray::free_all(parameters, error, st.on_stack)?;
    Ok((error, pre, low, on_stack, scc_list))
}

#[allow(clippy::too_many_arguments)]
fn detect_bridges<NL: Clone, EL: Clone, C>(
    parameters: &Parameters,
    error: Errors,
    add: &mut dyn FnMut((NL, EL, NL), C) -> C,
    graph: &Graph<NL, EL>,
    string_of_n: &mut dyn FnMut(&NL) -> String,
    string_of_e: &mut dyn FnMut(&EL) -> String,
    scc: &NodeArray<i64>,
    bridges: C,
) -> R<(Errors, C)> {
    FixedSizeArray::fold(
        parameters,
        error,
        &mut |parameters, error, ni, l: PList<(Node, EL)>, bridges| {
            let (error, scci) = match Nodearray::get(parameters, error, ni, scc)? {
                (e, Some(s)) => (e, s),
                (e, None) => warn(parameters, e, (FILE, 254), "", Exn::Exit, -1),
            };
            let mut acc = (error, bridges);
            for (nj, label) in l.iter() {
                let (error, bridges) = acc;
                let (error, sccj) = match Nodearray::get(parameters, error, *nj, scc)? {
                    (e, Some(s)) => (e, s),
                    (e, None) => warn(parameters, e, (FILE, 261), "", Exn::Exit, -2),
                };
                acc = if scci == sccj {
                    (error, bridges)
                } else {
                    match FixedSizeArray::get(parameters, error, ni, &graph.node_labels)? {
                        (e, None) => warn(parameters, e, (FILE, 270), "", Exn::Exit, bridges),
                        (e, Some(nstringi)) => {
                            match FixedSizeArray::get(parameters, e, *nj, &graph.node_labels)? {
                                (e, None) => {
                                    warn(parameters, e, (FILE, 276), "", Exn::Exit, bridges)
                                }
                                (e, Some(nstringj)) => {
                                    if get_trace(parameters) || LOCAL_TRACE {
                                        let logger = get_logger(parameters);
                                        let a = string_of_n(&nstringi);
                                        let b = string_of_e(label);
                                        let c = string_of_n(&nstringj);
                                        lfprintf!(
                                            logger,
                                            "%s %s %s",
                                            a.as_str(),
                                            b.as_str(),
                                            c.as_str()
                                        );
                                        print_newline(logger);
                                    }
                                    (e, add((nstringi, label.clone(), nstringj), bridges))
                                }
                            }
                        }
                    }
                };
            }
            Ok(acc)
        },
        &graph.edges,
        bridges,
    )
}

/// `add_bridges ?low ?pre ?on_stack ?scc add parameters error string_of_n
/// string_of_e graph bridges` -> `(error, low, pre, on_stack, scc, bridges)`
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn add_bridges<NL: Clone, EL: Clone, C>(
    low: Option<NodeArray<i64>>,
    pre: Option<NodeArray<i64>>,
    on_stack: Option<NodeArray<bool>>,
    scc: Option<NodeArray<i64>>,
    add: &mut dyn FnMut((NL, EL, NL), C) -> C,
    parameters: &Parameters,
    error: Errors,
    string_of_n: &mut dyn FnMut(&NL) -> String,
    string_of_e: &mut dyn FnMut(&EL) -> String,
    graph: &Graph<NL, EL>,
    bridges: C,
) -> R<(
    Errors,
    NodeArray<i64>,
    NodeArray<i64>,
    NodeArray<bool>,
    NodeArray<i64>,
    C,
)> {
    let (error, scc) = match scc {
        Some(scc) => (error, scc),
        None => Nodearray::create(parameters, error, 1)?,
    };
    let (error, pre, low, on_stack, scc_list) =
        compute_scc(low, pre, on_stack, parameters, error, string_of_n, graph)?;
    let mut error = error;
    let mut scc = scc;
    for (i, cc) in scc_list.iter().enumerate() {
        let n = i as i64 + 1;
        for node in cc {
            let (e, s) = Nodearray::set(parameters, error, *node, n, scc)?;
            error = e;
            scc = s;
        }
    }
    let (error, bridges) = detect_bridges(
        parameters,
        error,
        add,
        graph,
        string_of_n,
        string_of_e,
        &scc,
        bridges,
    )?;
    let (error, scc) = Nodearray::free_all(parameters, error, scc)?;
    Ok((error, low, pre, on_stack, scc, bridges))
}
