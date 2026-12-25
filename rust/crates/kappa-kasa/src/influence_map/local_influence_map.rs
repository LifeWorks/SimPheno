//! Port of core/KaSa_rep/influence_map/local_influence_map.ml: the part of
//! the influence map around a node, explored breadth first up to given
//! forward / backward / total distances.
//!
//! The blackboard arrays are mutated in place (and cleaned at the end) as
//! in OCaml; the Rust version owns them and hands them back.
//!
//! The backward influences, positive and negative, are explored with the
//! backward distance `distance_prev` (UB-109: upstream used the forward
//! distance `distance_next` for the negative ones).

use crate::frontend::ckappa_sig::CRuleId;
use crate::frontend::quark_type::InfluenceMap;
use crate::remanent_state::{
    BidirectionalInfluenceMap, Distance, InfluenceEdge, InternalInfluenceMap, LocalInfluenceMapBlackboard,
};
use kappa_params::exception::{warn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;

const FILE: &str = "core/KaSa_rep/influence_map/local_influence_map.ml";

fn oob() -> Exn {
    Exn::InvalidArgument("index out of bounds".into())
}

/// `'a cleanable_array`
struct Cleanable<A> {
    array: Vec<A>,
    default: A,
    /// OCaml list, head last
    list: Vec<i64>,
}

/// `set parameters error ~pos i im array`
fn set<A: Clone + PartialEq>(parameters: &Parameters, error: Errors, pos: Pos<'_>, i: i64, im: A, a: &mut Cleanable<A>) -> Errors {
    if i < 0 || i as usize >= a.array.len() {
        return warn(parameters, error, pos, "", oob(), ()).0;
    }
    let old = std::mem::replace(&mut a.array[i as usize], im.clone());
    if old == a.default && im != a.default {
        a.list.push(i);
    }
    error
}

/// `get parameters error ~pos i array`
fn get<A: Clone>(parameters: &Parameters, error: Errors, pos: Pos<'_>, i: i64, a: &Cleanable<A>) -> (Errors, A) {
    if i < 0 || i as usize >= a.array.len() {
        return warn(parameters, error, pos, "", oob(), a.default.clone());
    }
    (error, a.array[i as usize].clone())
}

/// `clean array`
fn clean<A: Clone>(a: &mut Cleanable<A>) {
    for &i in &a.list {
        a.array[i as usize] = a.default.clone();
    }
}

/// `origin`
pub const ORIGIN: Distance = Distance { fwd: 0, bwd: 0, total: 0 };

/// `init_blackboard nrules nvars`
pub fn init_blackboard(nrules: i64, nvars: i64) -> LocalInfluenceMapBlackboard {
    let n = nrules + nvars;
    if n < 0 {
        kappa_params::exception::raise(Exn::InvalidArgument("Array.make".into()));
    }
    let n = n as usize;
    LocalInfluenceMapBlackboard {
        blackboard_distance: vec![None; n],
        blackboard_is_done: vec![false; n],
        blackboard_to_be_explored: vec![false; n],
    }
}

struct RState {
    /// OCaml lists, head first (popped from the front)
    waiting_list: std::collections::VecDeque<i64>,
    /// head last
    next_round: Vec<i64>,
    distance: Cleanable<Option<Distance>>,
    is_done: Cleanable<bool>,
    to_be_explored: Vec<bool>,
    /// the nodes, head last
    nodes: Vec<CRuleId>,
    pos: InfluenceMap,
    neg: InfluenceMap,
}

fn is_empty(s: &RState) -> bool {
    s.waiting_list.is_empty() && s.next_round.is_empty()
}

/// `pop ~pos parameters error remanent_state`
fn pop(parameters: &Parameters, error: Errors, pos: Pos<'_>, s: &mut RState) -> (Errors, i64) {
    loop {
        if let Some(h) = s.waiting_list.pop_front() {
            return (error, h);
        }
        if s.next_round.is_empty() {
            return warn(parameters, error, pos, "", Exn::InvalidArgument("empty waiting list".into()), 0);
        }
        // `waiting_list = next_round` (head first)
        s.waiting_list = s.next_round.drain(..).rev().collect();
    }
}

fn go_fwd(d: Distance) -> Distance {
    Distance { fwd: d.fwd + 1, total: d.total + 1, ..d }
}

fn go_bwd(d: Distance) -> Distance {
    Distance { bwd: d.bwd + 1, total: d.total + 1, ..d }
}

fn leq(i: i64, r: Option<i64>) -> bool {
    match r {
        None => true,
        Some(r) => i <= r,
    }
}

fn has_improved(new: &Distance, old: &Option<Distance>) -> bool {
    match old {
        None => true,
        Some(o) => new.fwd < o.fwd || new.bwd < o.bwd || new.total < o.total,
    }
}

fn best_distance(new: Distance, old: &Option<Distance>) -> Distance {
    match old {
        None => new,
        Some(o) => Distance { fwd: new.fwd.min(o.fwd), bwd: new.bwd.min(o.bwd), total: new.total.min(o.total) },
    }
}

#[derive(Clone, Copy)]
enum Which {
    Pos,
    Neg,
}

/// `add_positive_influence` / `add_negative_influence`, possibly reversed
fn add_influence(s: &mut RState, which: Which, rev: bool, source: i64, target: i64, label: &InfluenceEdge) {
    let key = if rev { (target, source) } else { (source, target) };
    match which {
        Which::Pos => s.pos = std::mem::take(&mut s.pos).add_owned(key, label.clone()),
        Which::Neg => s.neg = std::mem::take(&mut s.neg).add_owned(key, label.clone()),
    }
}

/// `explore_one_map good_distance add_influence parameters error
/// remanent_state source is_done new_distance list`
#[allow(clippy::too_many_arguments)]
fn explore_one_map(
    good_distance: &dyn Fn(&Distance) -> bool,
    which: Which,
    rev: bool,
    parameters: &Parameters,
    mut error: Errors,
    s: &mut RState,
    source: i64,
    is_done: bool,
    new_distance: Distance,
    list: &[(CRuleId, InfluenceEdge)],
) -> Errors {
    for (target, label) in list {
        let target = *target;
        let (e, target_done) = get(parameters, error, (FILE, 135), target, &s.is_done);
        error = e;
        if !is_done && (target_done || target == source) {
            add_influence(s, which, rev, source, target, label);
        }
        if good_distance(&new_distance) {
            let (e, old) = get(parameters, error, (FILE, 144), target, &s.distance);
            error = e;
            let nd = best_distance(new_distance, &old);
            if good_distance(&nd) && has_improved(&nd, &old) {
                error = set(parameters, error, (FILE, 152), target, Some(nd), &mut s.distance);
                let t = target as usize;
                // `to_be_explored.(target)`: an out-of-bounds index raises
                if t >= s.to_be_explored.len() {
                    kappa_params::exception::raise(oob());
                }
                if !s.to_be_explored[t] {
                    s.to_be_explored[t] = true;
                    s.next_round.push(target);
                }
            }
        }
    }
    error
}

/// `visit parameters error node distance remanent_state good_distance
/// bidirectional_influence_map`
fn visit(
    parameters: &Parameters,
    error: Errors,
    node: i64,
    distance: Distance,
    s: &mut RState,
    good_distance: &dyn Fn(&Distance) -> bool,
    b: &BidirectionalInfluenceMap,
) -> Errors {
    // the tuple is evaluated right to left: the arrays first
    let n = node as usize;
    let lists = [&b.negative_influence_bwd, &b.negative_influence_fwd, &b.positive_influence_bwd, &b.positive_influence_fwd];
    if node < 0 || lists.iter().any(|a| n >= a.len()) {
        kappa_params::exception::raise(oob());
    }
    let (error, is_done) = get(parameters, error, (FILE, 175), node, &s.is_done);
    let distance_next = go_fwd(distance);
    let distance_prev = go_bwd(distance);
    if !is_done {
        s.nodes.push(node);
    }
    let error = explore_one_map(
        good_distance,
        Which::Pos,
        false,
        parameters,
        error,
        s,
        node,
        is_done,
        distance_next,
        &b.positive_influence_fwd[n],
    );
    let error = explore_one_map(
        good_distance,
        Which::Neg,
        false,
        parameters,
        error,
        s,
        node,
        is_done,
        distance_next,
        &b.negative_influence_fwd[n],
    );
    let error = explore_one_map(
        good_distance,
        Which::Pos,
        true,
        parameters,
        error,
        s,
        node,
        is_done,
        distance_prev,
        &b.positive_influence_bwd[n],
    );
    // the backward budget, `distance_prev` (UB-109: upstream used
    // `distance_next`)
    let error = explore_one_map(
        good_distance,
        Which::Neg,
        true,
        parameters,
        error,
        s,
        node,
        is_done,
        distance_prev,
        &b.negative_influence_bwd[n],
    );
    let error = set(parameters, error, (FILE, 208), node, true, &mut s.is_done);
    if n < s.to_be_explored.len() {
        s.to_be_explored[n] = false;
        error
    } else {
        warn(parameters, error, (FILE, 215), "", Exn::Exit, ()).0
    }
}

/// `explore_influence_map ?fwd ?bwd ~total parameters error blackboard
/// initial_node bidirectional_influence_map`
#[allow(clippy::too_many_arguments)]
pub fn explore_influence_map(
    fwd: Option<i64>,
    bwd: Option<i64>,
    total: i64,
    parameters: &Parameters,
    error: Errors,
    blackboard: LocalInfluenceMapBlackboard,
    initial_node: CRuleId,
    map: &BidirectionalInfluenceMap,
) -> (Errors, InternalInfluenceMap, LocalInfluenceMapBlackboard) {
    let n = blackboard.blackboard_is_done.len() as i64;
    if initial_node >= n {
        return (error, (Vec::new(), InfluenceMap::empty(), InfluenceMap::empty()), blackboard);
    }
    let good_distance = |d: &Distance| leq(d.fwd, fwd) && leq(d.bwd, bwd) && leq(d.total, Some(total));
    let LocalInfluenceMapBlackboard { blackboard_distance, blackboard_is_done, blackboard_to_be_explored } = blackboard;
    let mut distance = Cleanable { array: blackboard_distance, default: None, list: Vec::new() };
    let is_done = Cleanable { array: blackboard_is_done, default: false, list: Vec::new() };
    let error = set(parameters, error, (FILE, 249), initial_node, Some(ORIGIN), &mut distance);
    let mut s = RState {
        waiting_list: std::iter::once(initial_node).collect(),
        next_round: Vec::new(),
        distance,
        is_done,
        to_be_explored: blackboard_to_be_explored,
        nodes: Vec::new(),
        pos: InfluenceMap::empty(),
        neg: InfluenceMap::empty(),
    };
    let mut error = error;
    while !is_empty(&s) {
        let (e, node) = pop(parameters, error, (FILE, 268), &mut s);
        let (e, d) = get(parameters, e, (FILE, 271), node, &s.distance);
        let (e, d) = match d {
            None => warn(parameters, e, (FILE, 275), "", Exn::Exit, ORIGIN),
            Some(d) => (e, d),
        };
        error = visit(parameters, e, node, d, &mut s, &good_distance, map);
    }
    clean(&mut s.distance);
    clean(&mut s.is_done);
    let mut nodes = s.nodes;
    nodes.reverse();
    (
        error,
        (nodes, s.pos, s.neg),
        LocalInfluenceMapBlackboard {
            blackboard_distance: s.distance.array,
            blackboard_is_done: s.is_done.array,
            blackboard_to_be_explored: s.to_be_explored,
        },
    )
}
