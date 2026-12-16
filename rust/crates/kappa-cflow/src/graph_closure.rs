//! Port of core/cflow/graph_closure.ml: transitive closure of the
//! precedence relation of a causal configuration (the causal past of
//! the observables, or of every node), and the transitive reduction used by
//! `Causal.cut`.
//!
//! Faithfulness points:
//! - The precedence relation `prec` is a `Mods.IntMap` of `Mods.IntSet`s
//!   (persistent `kappa_ds` maps/sets; folds in key order). Arrays are
//!   sized `max key + 1` (`max` starting from 0); an index out of the array
//!   (a predecessor larger than every key) raises OCaml's
//!   `Invalid_argument "index out of bounds"` (`Err`).
//! - Closure lists are OCaml lists, held as persistent shared-tail lists
//!   (`PList`): `List_util.merge_uniq` returns a tail of one of its
//!   arguments (or the argument itself) when it can (`o == t1`), so the
//!   closures of the nodes share their suffixes as in OCaml (with one
//!   `Vec` per node, the closures of a long trace took several times the
//!   memory of OCaml's). `Bottom_up` gives decreasing lists without the node
//!   itself (`Decreasing_without_last_event`), `Top_down` increasing lists
//!   ending with the node (`Increasing_with_last_event`).
//! - `closure_bottom_up_with_fold` frees the closure of a node once its
//!   last successor has been visited (`is_last_succ_of`, with slot 0
//!   cleared as in OCaml), and folds with `IntMap.fold_with_interruption`:
//!   the callback may stop the fold (`Stop::Stop`) or raise `Sys.Break`
//!   (`Err(Exn::SysBreak)`), which interrupts the fold keeping the
//!   accumulator from before that call. Other exceptions propagate.
//! - The "Transitive closure (%i nodes, %i edges)" statistics are guarded
//!   by `config.max_index > 300` (always false with the three configs,
//!   as in OCaml); the progress bar needs more than 300 nodes and
//!   `do_tick`.
//! - `closure_check` prints its timings (`NEW: %f OLD: %f`) and the
//!   differences on the `stderr` channel (`Printf.fprintf stderr`).

use crate::tick_stories::tick_stories;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_grammar::configuration::Configuration;
use kappa_logging::channel::{sys_time, OutChannel};
use kappa_logging::exn::Exn;
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters::{get_logger, save_progress_bar};
use kappa_params::remanent_parameters_sig::{Parameters, ProgressBar};
use kappa_params::story_profiling::{self, LogInfo, StepKind};
use std::rc::Rc;

pub use crate::stop::Stop;

/// `ignore_flow_from_outgoing_siphon`
pub const IGNORE_FLOW_FROM_OUTGOING_SIPHON: bool = true;
/// `check_mode`
pub const CHECK_MODE: bool = false;

/// `algo_type`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlgoType {
    TopDown,
    BottomUp,
    Check,
}

/// `order`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    IncreasingWithLastEvent,
    DecreasingWithoutLastEvent,
}

/// `config`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Config {
    pub do_tick: bool,
    pub keep_all_nodes: bool,
    pub cut_transitive_path: bool,
    pub stat_trans_closure_for_big_graphs: bool,
    pub max_index: i64,
    pub algo: AlgoType,
}

/// `config_big_graph_with_progress_bar`
pub const CONFIG_BIG_GRAPH_WITH_PROGRESS_BAR: Config = Config {
    do_tick: true,
    keep_all_nodes: false,
    cut_transitive_path: true,
    stat_trans_closure_for_big_graphs: true,
    max_index: 300,
    algo: AlgoType::BottomUp,
};

/// `config_big_graph_without_progress_bar`
pub const CONFIG_BIG_GRAPH_WITHOUT_PROGRESS_BAR: Config =
    Config { do_tick: false, ..CONFIG_BIG_GRAPH_WITH_PROGRESS_BAR };

/// `config_small_graph`
pub const CONFIG_SMALL_GRAPH: Config = Config {
    do_tick: false,
    keep_all_nodes: true,
    cut_transitive_path: false,
    stat_trans_closure_for_big_graphs: true,
    algo: AlgoType::BottomUp,
    max_index: 300,
};

/// A precedence relation: node -> its direct predecessors
pub type Prec = Map<i64, Set<i64>>;

/// The result of a closure: one list per node (OCaml list order) and the
/// order of these lists
pub type PrecStar = (Rc<Vec<PList<i64>>>, Order);

fn oob() -> Exn {
    Exn::InvalidArgument("index out of bounds".into())
}

fn idx(i: i64, len: usize) -> Result<usize, Exn> {
    usize::try_from(i).ok().filter(|i| *i < len).ok_or_else(oob)
}

/// `compare_succ p l`: `p` holds for every two consecutive elements
pub fn compare_succ(p: impl Fn(i64, i64) -> bool, l: &[i64]) -> bool {
    l.windows(2).all(|w| p(w[0], w[1]))
}

/// `strictly_increasing`
pub fn strictly_increasing(l: &[i64]) -> bool {
    compare_succ(|a, b| a < b, l)
}

/// `strictly_decreasing`
pub fn strictly_decreasing(l: &[i64]) -> bool {
    compare_succ(|a, b| a > b, l)
}

/// `concat a b` (`a @ b`)
pub fn concat(a: &[i64], b: &[i64]) -> Vec<i64> {
    let mut v = a.to_vec();
    v.extend_from_slice(b);
    v
}

/// `print_list f l`: `"@[%a@]@."` with `Pp.comma`
fn print_list(f: &mut ocaml_compat::format::Formatter, l: &[String]) {
    f.open_box(0);
    for (i, s) in l.iter().enumerate() {
        if i > 0 {
            f.print_string(",");
            f.print_space();
        }
        f.print_string(s.as_str());
    }
    f.close_box();
    f.print_newline();
}

/// `check form p f string a b` (a debugging wrapper of the list
/// operations: prints on `form` and fails when `p` does not hold)
pub fn check(
    form: &mut ocaml_compat::format::Formatter,
    p: impl Fn(&[String]) -> bool,
    f: impl Fn(&[String], &[String]) -> Vec<String>,
    string: &str,
    a: &[String],
    b: &[String],
) -> Result<Vec<String>, Exn> {
    match (p(a), p(b)) {
        (false, false) => {
            print_list(form, a);
            print_list(form, b);
            Err(Exn::Failure(format!("{string}_arg1_2")))
        }
        (true, false) => {
            print_list(form, b);
            Err(Exn::Failure(format!("{string}_arg2")))
        }
        (false, true) => {
            print_list(form, a);
            Err(Exn::Failure(format!("{string}_arg1")))
        }
        (true, true) => {
            let rep = f(a, b);
            print_list(form, &rep);
            if p(&rep) {
                Ok(rep)
            } else {
                print_list(form, a);
                print_list(form, b);
                print_list(form, &rep);
                Err(Exn::Failure(format!("{string}_output")))
            }
        }
    }
}

/// `is_strict_sublist p a b`
pub fn is_strict_sublist(p: impl Fn(i64, i64) -> bool, a: &[i64], b: &[i64]) -> bool {
    let (mut i, mut j) = (0, 0);
    loop {
        if j >= b.len() {
            return false;
        }
        if i >= a.len() {
            return true;
        }
        let (h, h2) = (a[i], b[j]);
        if h == h2 {
            i += 1;
            j += 1;
        } else if p(h, h2) {
            return false;
        } else {
            j += 1;
        }
    }
}

/// `List_util.merge_uniq cmp l1 l2`
pub fn merge_uniq(cmp: impl Fn(i64, i64) -> std::cmp::Ordering, l1: &[i64], l2: &[i64]) -> Vec<i64> {
    let mut out = Vec::with_capacity(l1.len() + l2.len());
    let (mut i, mut j) = (0, 0);
    while i < l1.len() && j < l2.len() {
        match cmp(l1[i], l2[j]) {
            std::cmp::Ordering::Less => {
                out.push(l1[i]);
                i += 1;
            }
            std::cmp::Ordering::Greater => {
                out.push(l2[j]);
                j += 1;
            }
            std::cmp::Ordering::Equal => {
                out.push(l1[i]);
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&l1[i..]);
    out.extend_from_slice(&l2[j..]);
    out
}

/// `insert_elt p e l` (`merge_uniq p [e] l`)
pub fn insert_elt(p: impl Fn(i64, i64) -> std::cmp::Ordering, e: i64, l: &[i64]) -> Vec<i64> {
    merge_uniq(p, &[e], l)
}

/// `diff_list p a b`: the elements of `a` not in `b` (both sorted along
/// `p`), the remainder of `a` kept when `b` is exhausted
pub fn diff_list(p: impl Fn(i64, i64) -> bool, a: &[i64], b: &[i64]) -> Vec<i64> {
    let mut accu = Vec::new();
    let (mut i, mut j) = (0, 0);
    loop {
        if j >= b.len() {
            accu.extend_from_slice(&a[i..]);
            return accu;
        }
        if i >= a.len() {
            return accu;
        }
        let (h, h2) = (a[i], b[j]);
        if h == h2 {
            i += 1;
            j += 1;
        } else if p(h, h2) {
            accu.push(h);
            i += 1;
        } else {
            j += 1;
        }
    }
}

/// `compare_bool a b` (`compare a b < 0`)
pub fn compare_bool(a: i64, b: i64) -> bool {
    a < b
}

/// `diff_list_decreasing`
pub fn diff_list_decreasing(a: &[i64], b: &[i64]) -> Vec<i64> {
    diff_list(|x, y| compare_bool(y, x), a, b)
}

/// `merge_list_decreasing`
pub fn merge_list_decreasing(a: &[i64], b: &[i64]) -> Vec<i64> {
    merge_uniq(|x, y| y.cmp(&x), a, b)
}

fn split(l: &PList<i64>) -> Option<(i64, &PList<i64>)> {
    Some((*l.head()?, l.tail()?))
}

/// `List_util.merge_uniq cmp l1 l2` on persistent lists, with its sharing:
/// when the merge of the tails is physically the tail the head was taken
/// from, the list holding that head is returned itself (`o == t1`)
pub fn merge_uniq_shared(cmp: impl Fn(i64, i64) -> std::cmp::Ordering, l1: &PList<i64>, l2: &PList<i64>) -> PList<i64> {
    // the heads taken, with the list each one heads
    let mut stack: Vec<(&PList<i64>, i64)> = Vec::new();
    let (mut a, mut b) = (l1, l2);
    let mut o = loop {
        match (split(a), split(b)) {
            (None, _) => break b.clone(),
            (_, None) => break a.clone(),
            (Some((h1, t1)), Some((h2, t2))) => match cmp(h1, h2) {
                std::cmp::Ordering::Less => {
                    stack.push((a, h1));
                    a = t1;
                }
                std::cmp::Ordering::Greater => {
                    stack.push((b, h2));
                    b = t2;
                }
                std::cmp::Ordering::Equal => {
                    stack.push((a, h1));
                    a = t1;
                    b = t2;
                }
            },
        }
    };
    while let Some((l, h)) = stack.pop() {
        o = match l.tail() {
            Some(t) if o.ptr_eq(t) => l.clone(),
            _ => o.cons(h),
        };
    }
    o
}

/// `merge_list_decreasing` on persistent lists (sharing as OCaml)
pub fn merge_list_decreasing_shared(a: &PList<i64>, b: &PList<i64>) -> PList<i64> {
    merge_uniq_shared(|x, y| y.cmp(&x), a, b)
}

/// `diff_list_decreasing a b` with `b` a persistent list
pub fn diff_list_decreasing_plist(a: &[i64], b: &PList<i64>) -> Vec<i64> {
    let mut accu = Vec::new();
    let mut i = 0;
    let mut b = b.iter().peekable();
    loop {
        let Some(&&h2) = b.peek() else {
            accu.extend_from_slice(&a[i..]);
            return accu;
        };
        if i >= a.len() {
            return accu;
        }
        let h = a[i];
        if h == h2 {
            i += 1;
            b.next();
        } else if compare_bool(h2, h) {
            accu.push(h);
            i += 1;
        } else {
            b.next();
        }
    }
}

fn max_index_of(prec: &Map<i64, Set<i64>>) -> i64 {
    prec.fold(0, &mut |i, _, m| (*i).max(m))
}

type Ticker<'a> = (Box<dyn Fn(ProgressBar) -> Result<ProgressBar, Exn> + 'a>, ProgressBar, Box<dyn Fn() + 'a>);

/// the `do_tick, tick, close_tick` triple of the closures
fn ticker<'a>(parameter: &'a Parameters, err_logger: &'a Logger, max_index: i64, do_tick: bool) -> Result<Ticker<'a>, Exn> {
    if max_index > 300 && do_tick {
        let conf = Configuration::default();
        let spb = |b: ProgressBar| save_progress_bar(parameter, b);
        let tick = tick_stories(err_logger, &conf, &spb, (false, 0, 0, max_index))?;
        let f = move |b: ProgressBar| {
            let conf = Configuration::default();
            let spb = |b: ProgressBar| save_progress_bar(parameter, b);
            tick_stories(err_logger, &conf, &spb, b)
        };
        let close = move || loggers::print_newline(err_logger);
        Ok((Box::new(f), tick, Box::new(close)))
    } else {
        Ok((Box::new(Ok), (false, 0, 0, 0), Box::new(|| ())))
    }
}

/// The callback of [`closure_bottom_up_with_fold`]:
/// `parameter handler log_info error node closure acc -> (error, log_info, stop)`
pub type FoldCallback<'f, H, A, B> =
    dyn FnMut(&Parameters, &H, LogInfo, Errors, i64, &PList<i64>, A) -> Result<(Errors, LogInfo, Stop<A, B>), Exn> + 'f;

/// `closure_bottom_up_with_fold parameter handler log_info error event
/// config prec is_obs f a`
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn closure_bottom_up_with_fold<H, A: Clone, B>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    event: Option<StepKind>,
    config: &Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
    f: &mut FoldCallback<'_, H, A, B>,
    a: A,
) -> Result<Stop<(Errors, LogInfo, A), (Errors, LogInfo, B)>, Exn> {
    let err_logger = get_logger(parameter);
    let keep_all = config.keep_all_nodes;
    let is_obs = |i: i64| keep_all || is_obs(i);
    let max_index = max_index_of(prec);
    if config.stat_trans_closure_for_big_graphs && config.max_index > 300 {
        let n_edges = prec.fold(0i64, &mut |_, s, n| s.fold(|_, n| n + 1, n));
        loggers::print_newline(err_logger);
        lfprintf!(err_logger, "\t\tTransitive closure (%i nodes, %i edges)", max_index, n_edges);
        loggers::print_newline(err_logger);
    }
    let (do_tick, tick, close_tick) = ticker(parameter, err_logger, max_index, config.do_tick)?;
    let size = usize::try_from(max_index + 1).map_err(|_| oob())?;
    let mut s_pred_star: Vec<PList<i64>> = vec![PList::new(); size];
    // max_succ and is_last_succ_of
    let mut max_succ: Vec<i64> = (0..size as i64).collect();
    let mut r: Result<(), Exn> = Ok(());
    prec.iter(&mut |succ, s| {
        if r.is_err() {
            return;
        }
        s.iter_in_order(&mut |pred| {
            if r.is_err() {
                return;
            }
            match idx(*pred, size) {
                Ok(p) => max_succ[p] = (*succ).max(max_succ[p]),
                Err(e) => r = Err(e),
            }
        });
    });
    r?;
    let mut is_last_succ_of: Vec<Vec<i64>> = vec![Vec::new(); size];
    for (node, ms) in max_succ.iter().enumerate() {
        let m = idx(*ms, size)?;
        // prepend
        is_last_succ_of[m].push(node as i64);
    }
    is_last_succ_of[0] = Vec::new();
    let (mut error, mut log_info) = (error, log_info);
    if let Some(e) = event.clone() {
        (error, log_info) = story_profiling::add_event(parameter, error, e, None, log_info);
    }
    // IntMap.fold_with_interruption (in key order)
    let mut state: (ProgressBar, Errors, LogInfo, i64, A) = (tick, error, log_info, 1, a);
    let mut stopped: Option<(Errors, LogInfo, B)> = None;
    for (succ, s_pred) in prec.bindings() {
        let saved = (state.0, state.1.clone(), state.2.clone(), state.3, state.4.clone());
        let (tick, error, log_info, counter, a) = state;
        let body = || -> Result<Stop<(ProgressBar, Errors, LogInfo, i64, A), (Errors, LogInfo, B)>, Exn> {
            let su = idx(succ, size)?;
            // l_pred: decreasing
            let l_pred: Vec<i64> = s_pred.elements().into_iter().rev().collect();
            let mut accu: PList<i64> = s_pred_star[su].clone();
            let mut l: Vec<i64> = l_pred;
            while let Some((&pred, t)) = l.split_first() {
                let new_l = s_pred_star[idx(pred, size)?].clone();
                let diff = if config.cut_transitive_path { diff_list_decreasing_plist(t, &new_l) } else { t.to_vec() };
                accu = merge_list_decreasing_shared(&new_l.cons(pred), &accu);
                l = diff;
            }
            let pred_star = accu;
            s_pred_star[su] = pred_star.clone();
            // clean succ (the indices are nodes, all in range)
            for k in &is_last_succ_of[su] {
                s_pred_star[*k as usize] = PList::new();
            }
            let tick = do_tick(tick)?;
            if is_obs(succ) {
                let (error, log_info, a) = f(parameter, handler, log_info, error, succ, &pred_star, a)?;
                Ok(match a {
                    Stop::Success(a) => Stop::Success((tick, error, log_info, counter + 1, a)),
                    Stop::Stop(b) => Stop::Stop((error, log_info, b)),
                })
            } else {
                Ok(Stop::Success((tick, error, log_info, counter, a)))
            }
        };
        match body() {
            Ok(Stop::Success(s)) => state = s,
            Ok(Stop::Stop(b)) => {
                stopped = Some(b);
                state = saved;
                break;
            }
            Err(Exn::SysBreak) => {
                state = saved;
                break;
            }
            Err(e) => return Err(e),
        }
    }
    close_tick();
    match stopped {
        None => {
            let (_, mut error, mut log_info, _, a) = state;
            if let Some(e) = event {
                (error, log_info) = story_profiling::close_event(parameter, error, e, None, log_info);
            }
            Ok(Stop::Success((error, log_info, a)))
        }
        Some((mut error, mut log_info, b)) => {
            if let Some(e) = event {
                (error, log_info) = story_profiling::close_event(parameter, error, e, None, log_info);
            }
            Ok(Stop::Stop((error, log_info, b)))
        }
    }
}

/// `closure_bottom_up parameter handler log_info error event_opt config
/// prec is_obs`
#[allow(clippy::too_many_arguments)]
pub fn closure_bottom_up<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    event_opt: Option<StepKind>,
    config: &Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
) -> Result<(Errors, LogInfo, PrecStar), Exn> {
    let max_index = max_index_of(prec);
    let size = usize::try_from(max_index + 1).map_err(|_| oob())?;
    // the OCaml array is mutated in place by the callback: the accumulator
    // of the fold is the same array whether it is stopped or not
    let mut s_pred_star: Vec<PList<i64>> = vec![PList::new(); size];
    let mut f = |_p: &Parameters, _h: &H, c: LogInfo, e: Errors, i: i64, s: &PList<i64>, a: ()| {
        let i = idx(i, size)?;
        s_pred_star[i] = s.clone();
        Ok((e, c, Stop::<(), ()>::Success(a)))
    };
    let output = closure_bottom_up_with_fold(parameter, handler, log_info, error, event_opt, config, prec, is_obs, &mut f, ())?;
    let (error, log_info) = match output {
        Stop::Success((e, l, ())) | Stop::Stop((e, l, ())) => (e, l),
    };
    Ok((error, log_info, (Rc::new(s_pred_star), Order::DecreasingWithoutLastEvent)))
}

fn merge_taints(l1: &[Set<i64>], l2: &[Set<i64>]) -> Vec<Set<i64>> {
    let n = l1.len().max(l2.len());
    (0..n)
        .map(|k| match (l1.get(k), l2.get(k)) {
            (Some(a), Some(b)) => Set::union(a, b),
            (Some(a), None) | (None, Some(a)) => a.clone(),
            (None, None) => Set::empty(),
        })
        .collect()
}

/// `closure_top_down parameter handler log_info error event_opt config prec
/// is_obs delta`
#[allow(clippy::too_many_arguments)]
pub fn closure_top_down<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    event_opt: Option<StepKind>,
    config: &Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
    delta: i64,
) -> Result<(Errors, LogInfo, PrecStar), Exn> {
    let (error, log_info, l) = closure_top_down_lists(parameter, handler, log_info, error, event_opt, config, prec, is_obs, delta)?;
    let l: Vec<PList<i64>> = l.iter().map(|v| PList::of_slice(v)).collect();
    Ok((error, log_info, (Rc::new(l), Order::IncreasingWithLastEvent)))
}

/// [`closure_top_down`] with the (increasing) lists as vectors
#[allow(clippy::too_many_arguments)]
fn closure_top_down_lists<H>(
    parameter: &Parameters,
    _handler: &H,
    log_info: LogInfo,
    error: Errors,
    _event_opt: Option<StepKind>,
    config: &Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
    delta: i64,
) -> Result<(Errors, LogInfo, Vec<Vec<i64>>), Exn> {
    let err_logger = get_logger(parameter);
    let keep_all = config.keep_all_nodes;
    let is_obs = |i: i64| keep_all || is_obs(i);
    let max_index = max_index_of(prec);
    // decreasing keys
    let mut prec_l = prec.bindings();
    prec_l.reverse();
    let create_taints = |i: i64| {
        let mut v = Vec::new();
        let mut d = delta;
        while d != 0 {
            v.push(Set::empty());
            d -= 1;
        }
        v.push(Set::singleton(i));
        v
    };
    let shift_taints = |l: &[Set<i64>]| -> Vec<Set<i64>> {
        if l.len() >= 2 {
            let mut v = Vec::with_capacity(l.len() - 1);
            v.push(Set::union(&l[0], &l[1]));
            v.extend_from_slice(&l[2..]);
            v
        } else {
            l.to_vec()
        }
    };
    let size = usize::try_from(max_index + 1).map_err(|_| oob())?;
    // stored reversed (OCaml prepends): flipped at the end
    let mut s_pred_star: Vec<Vec<i64>> = vec![Vec::new(); size];
    let (do_tick, mut tick, close_tick) = ticker(parameter, err_logger, max_index, config.do_tick)?;
    let mut tainting: Vec<Vec<Set<i64>>> = vec![Vec::new(); size];
    for (i, s_pred) in prec_l {
        let iu = idx(i, size)?;
        let new_taint = if is_obs(i) { create_taints(i) } else { Vec::new() };
        let taints = merge_taints(&new_taint, &tainting[iu]);
        if let Some(t) = taints.first() {
            let mut r = Ok(());
            t.iter_in_order(&mut |taint| {
                if r.is_ok() {
                    match idx(*taint, size) {
                        Ok(k) => s_pred_star[k].push(i),
                        Err(e) => r = Err(e),
                    }
                }
            });
            r?;
        }
        let shifted = shift_taints(&taints);
        let mut r = Ok(());
        s_pred.iter_in_order(&mut |x| {
            if r.is_ok() {
                match idx(*x, size) {
                    Ok(x) => tainting[x] = merge_taints(&shifted, &tainting[x]),
                    Err(e) => r = Err(e),
                }
            }
        });
        r?;
        tainting[iu] = Vec::new();
        tick = do_tick(tick)?;
    }
    close_tick();
    for l in s_pred_star.iter_mut() {
        l.reverse();
    }
    Ok((error, log_info, s_pred_star))
}

/// `get_list_in_increasing_order_with_last_event i (m, mode)`
pub fn get_list_in_increasing_order_with_last_event(i: i64, (m, mode): &PrecStar) -> Result<Vec<i64>, Exn> {
    let l = &m[idx(i, m.len())?];
    match mode {
        Order::IncreasingWithLastEvent => Ok(l.to_vec()),
        Order::DecreasingWithoutLastEvent => {
            if l.is_empty() {
                Ok(Vec::new())
            } else {
                let mut v = l.to_vec();
                v.reverse();
                v.push(i);
                Ok(v)
            }
        }
    }
}

/// `closure_check`: both algorithms, timings and differences on stderr
#[allow(clippy::too_many_arguments)]
pub fn closure_check<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    event_opt: Option<StepKind>,
    config: &Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
) -> Result<(Errors, LogInfo, PrecStar), Exn> {
    let t = sys_time();
    let (error, log_info, a) =
        closure_top_down(parameter, handler, log_info, error, event_opt.clone(), config, prec, is_obs, 0)?;
    let t2 = sys_time();
    let config2 = Config { do_tick: false, ..*config };
    let (error, log_info, b) = closure_bottom_up(parameter, handler, log_info, error, event_opt, &config2, prec, is_obs)?;
    let t3 = sys_time();
    let err = OutChannel::stderr();
    let fmt_f = |x: f64| ocaml_compat::printf::format_f(x, 6);
    err.output_string(format!("NEW: {} OLD: {} \n", fmt_f(t2 - t), fmt_f(t3 - t2)));
    for i in 0..a.0.len() {
        let s = get_list_in_increasing_order_with_last_event(i as i64, &a)?;
        let s2 = get_list_in_increasing_order_with_last_event(i as i64, &b)?;
        if s != s2 {
            err.output_string(format!("DIFFER {i}\n"));
            for x in &s {
                err.output_string(format!("{x}, "));
            }
            err.output_string("\n");
            for x in &s2 {
                err.output_string(format!("{x}, "));
            }
            err.output_string("\n");
        }
    }
    Ok((error, log_info, a))
}

/// `closure parameter handler log_info error event_opt config prec is_obs`
#[allow(clippy::too_many_arguments)]
pub fn closure<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    event_opt: Option<StepKind>,
    config: &Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
) -> Result<(Errors, LogInfo, PrecStar), Exn> {
    match config.algo {
        AlgoType::Check => closure_check(parameter, handler, log_info, error, event_opt, config, prec, is_obs),
        AlgoType::BottomUp => closure_bottom_up(parameter, handler, log_info, error, event_opt, config, prec, is_obs),
        AlgoType::TopDown => closure_top_down(parameter, handler, log_info, error, event_opt, config, prec, is_obs, 0),
    }
}

/// `reduction_top_down parameter handler log_info error prec`: removes the
/// edges implied by transitivity
pub fn reduction_top_down<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    prec: &Map<i64, Set<i64>>,
) -> Result<(Errors, LogInfo, Prec), Exn> {
    let (error, log_info) = story_profiling::add_event(parameter, error, StepKind::GraphReduction, None, log_info);
    let (error, log_info, prec_star) = closure_top_down_lists(
        parameter,
        handler,
        log_info,
        error,
        Some(StepKind::TransitiveClosure),
        &CONFIG_BIG_GRAPH_WITHOUT_PROGRESS_BAR,
        prec,
        &|_| true,
        2,
    )?;
    let mut r = Ok(());
    let output = prec.fold(prec.clone(), &mut |eid, neigh, out| {
        if r.is_err() {
            return out;
        }
        let to_remove = match idx(*eid, prec_star.len()) {
            Ok(i) => &prec_star[i],
            Err(e) => {
                r = Err(e);
                return out;
            }
        };
        // increasing
        let s = neigh.elements();
        let (mut i, mut j) = (0, 0);
        let mut output = Set::empty();
        loop {
            if j >= to_remove.len() {
                for x in &s[i..] {
                    output = output.add_owned(*x);
                }
                break;
            }
            if i >= s.len() {
                break;
            }
            let (h, h2) = (s[i], to_remove[j]);
            if h < h2 {
                output = output.add_owned(h);
                i += 1;
            } else if h == h2 {
                i += 1;
                j += 1;
            } else {
                j += 1;
            }
        }
        out.add_owned(*eid, output)
    });
    r?;
    let (error, log_info) = story_profiling::close_event(parameter, error, StepKind::GraphReduction, None, log_info);
    Ok((error, log_info, output))
}

/// `reduction` (= `reduction_top_down`)
pub fn reduction<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    prec: &Map<i64, Set<i64>>,
) -> Result<(Errors, LogInfo, Prec), Exn> {
    reduction_top_down(parameter, handler, log_info, error, prec)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn dec(mut v: Vec<i64>) -> Vec<i64> {
        v.sort_unstable_by(|a, b| b.cmp(a));
        v.dedup();
        v
    }

    proptest! {
        // same elements as the vector merge; the result is the first
        // argument itself when it holds every element (OCaml's sharing)
        #[test]
        fn merge_shared_is_merge(a in proptest::collection::vec(0i64..40, 0..20), b in proptest::collection::vec(0i64..40, 0..20)) {
            let (a, b) = (dec(a), dec(b));
            let (pa, pb) = (PList::of_slice(&a), PList::of_slice(&b));
            let m = merge_list_decreasing_shared(&pa, &pb);
            let v = merge_list_decreasing(&a, &b);
            prop_assert_eq!(m.to_vec(), v.clone());
            // the first argument wins the ties
            if v == a {
                prop_assert!(m.ptr_eq(&pa));
            } else if a.is_empty() {
                prop_assert!(m.ptr_eq(&pb));
            }
            let pa2 = pa.cons(100);
            let m2 = merge_list_decreasing_shared(&pa2, &pb);
            prop_assert_eq!(m2.to_vec(), merge_list_decreasing(&pa2.to_vec(), &b));
            prop_assert_eq!(diff_list_decreasing_plist(&a, &pb), diff_list_decreasing(&a, &b));
        }
    }
}
