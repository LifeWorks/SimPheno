//! Regression tests of the story-compression fixes of batch b3 (docs/
//! rust-rewrite/UPSTREAM_BUGS.md): UB-53/UB-55/UB-56 (every mutex wire of a
//! strong pre-blackboard is closed once at the fictitious observable), UB-54
//! (the mutex labels use the step counter), UB-58 (the levels of the events
//! are computed without fictitious wires), UB-59 (per-level counters of
//! the events `0 .. n - 1`), UB-67 (`Pseudo_inverse.cut` leaves the shared
//! predicate map empty), UB-70/UB-71 (all-stories enumeration: no debug
//! dump, `n_branch` incremented once by `compress`).
//!
//! Traces (kastor/tests/data): `bond_trace.json` (no ambiguous side
//! effect: no fictitious wire in weak compression); `ub53_trace.json`, the
//! trace of `ub53.ka` (OCaml KaSim `-u event -l 60 -seed 1`): 4 `A(x[1]),
//! B(y[1])` and 2 free `B`, unbinding with a side effect, binding, and a
//! rule creating a `C` next to a free `A` (in strong compression every `A`
//! is substitutable, so the created agents go to the opening fictitious
//! event and the substitution events have ambiguous side effects).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_cflow::blackboard as b;
use kappa_cflow::blackboard_generation::{self as pb, Mutex, PreBlackboard, PredicateInfo};
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::compression_main as cm;
use kappa_cflow::generic_branch_and_cut_solver as s;
use kappa_cflow::priority::{self, Level};
use kappa_cflow::pseudo_inverse;
use kappa_params::exception_without_parameter as ewp;
use kappa_params::plist::PList;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_trace::Step;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::rc::Rc;

fn data(name: &str) -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../kastor/tests/data").join(name).to_str().unwrap().to_string()
}

fn setup(trace: &str, sub: &str) -> (Parameter, Handler, Vec<Step>, PathBuf) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub-b3-cflow").join(sub);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    kappa_params::kappa_files::set_dir(dir.to_str().unwrap());
    let (env, steps) = kappa_trace::fold_trace_file::<Vec<Step>, kappa_trace::TraceError>(
        &data(trace),
        |_, mut v, s| {
            v.push(s);
            Ok(v)
        },
        |_| Ok(Vec::new()),
    )
    .unwrap();
    let handler = h::init_handler(Rc::new(env)).unwrap();
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    (p, handler, steps, dir)
}

/// The strong pre-blackboard of the steps, finalized
fn strong_preblackboard(p: &Parameter, handler: &Handler, steps: &[Step]) -> PreBlackboard {
    let p = h::set_compression_strong(p);
    let error = ewp::empty_exceptions_caught_and_uncaught();
    let (mut error, mut log_info, pre) = pb::init(&p, handler, cm::init_secret_log_info(), error);
    let mut acc = (pre, pb::ZERO_STEP_ID);
    for step in steps {
        let (e, l, a) = pb::add_step_up_to_iso(&p, handler, log_info, error, step, acc.0, acc.1).unwrap();
        error = e;
        log_info = l;
        acc = a;
    }
    let (error, _, pre) = pb::finalize(None, &p, handler, log_info, error, acc.0);
    assert!(ewp::is_empty_exceptions_caught_and_uncaught(&error));
    pre
}

fn mutex_of(pre: &PreBlackboard, pid: i64) -> Option<Mutex> {
    match *pre.pre_column_map_inv.get(pid as usize) {
        PredicateInfo::Mutex(m) => Some(m),
        _ => None,
    }
}

#[test]
fn ub53_ub55_ub56_mutex_wires_closed_once() {
    let (p, handler, steps, _) = setup("ub53_trace.json", "ub53");
    let pre = strong_preblackboard(&p, &handler, &steps);
    let fobs = pre.pre_fictitious_observable.expect("a fictitious observable");
    let (mut n_side_effect, mut n_agent) = (0, 0);
    for pid in 0..=pre.pre_ncolumn {
        let closing = |pid: i64| pre.pre_steps_by_column.get(pid as usize).1.iter().filter(|(eid, ..)| *eid == fobs).count();
        match mutex_of(&pre, pid) {
            Some(Mutex::LockSideEffect(..)) => {
                n_side_effect += 1;
                assert_eq!(closing(pid), 1, "side-effect mutex wire {pid}: {:?}", mutex_of(&pre, pid));
            }
            Some(Mutex::LockAgent(..)) | Some(Mutex::LockLinks(..)) => {
                n_agent += 1;
                assert_eq!(closing(pid), 1, "mutex wire {pid}: {:?}", mutex_of(&pre, pid));
            }
            Some(Mutex::LockRectangular(..)) | None => {}
        }
    }
    // the trace exercises both kinds
    assert!(n_side_effect > 0 && n_agent > 0, "{n_side_effect} {n_agent}");
    let mut l = pre.pre_fictitious_list.clone();
    l.sort();
    l.dedup();
    assert_eq!(l.len(), pre.pre_fictitious_list.len(), "duplicates in the fictitious list");
}

#[test]
fn ub54_mutex_labels_use_the_step_counter() {
    let (p, handler, steps, _) = setup("ub53_trace.json", "ub54");
    let pre = strong_preblackboard(&p, &handler, &steps);
    let n_steps = steps.len() as i64;
    let mut max_label = -1;
    for pid in 0..=pre.pre_ncolumn {
        let step_id = match mutex_of(&pre, pid) {
            Some(Mutex::LockSideEffect(s, ..))
            | Some(Mutex::LockAgent(s, _))
            | Some(Mutex::LockRectangular(s, _))
            | Some(Mutex::LockLinks(s, _)) => s,
            None => continue,
        };
        max_label = max_label.max(step_id);
    }
    // a step's labels carry its index in the trace (OCaml rebound it to an
    // event id + 1 after a step that creates agents)
    assert!(max_label >= 0);
    assert!(max_label < n_steps, "label {max_label} for a trace of {n_steps} steps");
}

#[test]
fn ub58_ub59_levels_without_fictitious_wires() {
    let (p, handler, steps, _) = setup("bond_trace.json", "ub58");
    let p = h::set_compression_weak(&p);
    let error = ewp::empty_exceptions_caught_and_uncaught();
    let (error, _, blackboard) = b::import(None, &p, &handler, cm::init_secret_log_info(), error, &steps).unwrap();
    assert!(ewp::is_empty_exceptions_caught_and_uncaught(&error));
    assert_eq!(blackboard.fictitious_observable, None);
    let n = blackboard.n_eid as usize;
    let levels: Vec<Level> = (0..n).map(|i| *blackboard.level_of_event.get(i)).collect();
    // UB-58: Priority.weak puts the Init events at High
    assert!(levels.contains(&Level::High), "{levels:?}");
    assert!(levels.contains(&priority::HIGHEST), "{levels:?}");
    // UB-59: the counters are those of the events 0 .. n - 1
    let mut expected: BTreeMap<Level, i64> = BTreeMap::new();
    for l in &levels {
        *expected.entry(*l).or_default() += 1;
    }
    for (l, c) in &expected {
        assert_eq!(blackboard.n_unresolved_events_by_level.find_default(0, l), *c, "level {l:?}");
    }
}

#[test]
fn ub67_cut_recycles_every_touched_agent() {
    let (p, handler, steps, _) = setup("bond_trace.json", "ub67");
    // the trace without its Init steps: it uses agents it does not create
    let steps: Vec<Step> = steps.into_iter().filter(|s| !kappa_trace::step_is_init(s)).collect();
    assert!(!steps.is_empty());
    let error = ewp::empty_exceptions_caught_and_uncaught();
    let (error, _, _) = pseudo_inverse::cut(&p, &handler, cm::init_secret_log_info(), error, steps).unwrap();
    assert!(ewp::is_empty_exceptions_caught_and_uncaught(&error));
    let mut n = 0;
    h::get_predicate_map(&handler).borrow().iter(&mut |_, _| n += 1);
    assert_eq!(n, 0, "entries left in the shared predicate map");
}

#[test]
fn ub70_ub71_all_stories_enumeration() {
    let (p, handler, _, dir) = setup("bond_trace.json", "ub70");
    let p = h::set_all_stories_per_obs(&h::set_compression_weak(&p));
    let error = ewp::empty_exceptions_caught_and_uncaught();
    // an empty story: solved without branching
    let (error, log_info, blackboard) = b::import(None, &p, &handler, cm::init_secret_log_info(), error, &[]).unwrap();
    assert_eq!(priority::n_branch(), 1);
    let (error, _, (_, _, stories)) = s::compress(&p, &handler, log_info, error, blackboard, PList::new()).unwrap();
    assert!(ewp::is_empty_exceptions_caught_and_uncaught(&error));
    assert_eq!(stories.len(), 1);
    // UB-71: one increment (OCaml: 1 + (n_branch + 1))
    assert_eq!(priority::n_branch(), 2);
    // UB-70: no FAIL_<n_story>_<n_branch>.sxw dump
    let files: Vec<String> =
        std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
    assert!(!files.iter().any(|f| f.starts_with("FAIL")), "{files:?}");
}
