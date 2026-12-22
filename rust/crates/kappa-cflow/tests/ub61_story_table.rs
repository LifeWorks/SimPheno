//! Regression tests of the bucket story table (`Dag.BucketTable`) for
//! UB-61 (an empty prehash suffix on a leaf merged the new story without
//! comparing it) and UB-62 (a `To_inner` node dropped its outer map), on
//! graphs built directly (docs/rust-rewrite/UPSTREAM_BUGS.md, the repros
//! of both entries). Every story ends with an observable `O` (the root);
//! the rule labels `A < B < C < D` order the prehashes. The model of the
//! checked-in trace `tests/integration/cflows/side-effects3` only provides
//! a handler (the table does not read it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::causal;
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::dag::{bucket_table as bt, Graph, NodeKind};
use kappa_ds::dyn_array::DynArray;
use kappa_params::exception_without_parameter as ewp;
use kappa_params::kappa_files;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_params::story_profiling as sp;
use kappa_trace::read::{fold_trace_file, TraceError};
use std::path::PathBuf;
use std::rc::Rc;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

fn setup() -> (Parameter, Handler) {
    let dir = std::env::temp_dir().join(format!("ub61_story_table_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    kappa_files::set_dir(dir.to_str().unwrap());
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    let p = h::set_log_step(&p, false);
    let p = h::use_bucket_sort(&p);
    let trace = repo().join("tests/integration/cflows/side-effects3/output/trace.json.ref");
    let (env, _) = fold_trace_file::<(), TraceError>(trace.to_str().unwrap(), |_, (), _| Ok(()), |_| Ok(())).unwrap();
    let hd = h::init_handler(Rc::new(env)).unwrap();
    (p, hd)
}

/// A story: the rule events `chain` in causal order (each one the cause of
/// the next), the last one the cause of the observable `O` (the root)
fn chain(events: &[&str]) -> Graph {
    let n = events.len() + 1;
    let mut labels = DynArray::make(n, Rc::new((NodeKind::Fictitious, String::new())));
    let mut pred = DynArray::make(n, Vec::new());
    for (i, e) in events.iter().enumerate() {
        labels.set(i, Rc::new((NodeKind::Rule, (*e).to_string())));
        if i > 0 {
            pred.set(i, vec![i as i64 - 1]);
        }
    }
    labels.set(n - 1, Rc::new((NodeKind::Obs, "O".to_string())));
    if n > 1 {
        pred.set(n - 1, vec![n as i64 - 2]);
    }
    Graph { root: n as i64 - 1, labels, pred, conflict_pred: DynArray::make(n, Vec::new()) }
}

/// Adds the stories in order; the number of stories after each add
fn counts(stories: &[Graph]) -> Vec<i64> {
    let (p, hd) = setup();
    let (mut e, mut l, mut table) = bt::init_table(&p, &hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught()).unwrap();
    let mut out = Vec::new();
    for g in stories {
        let (e2, l2, t2) = bt::add_story_graph(
            &p,
            &hd,
            l,
            e,
            Rc::new(causal::empty_grid()),
            g.clone(),
            Rc::new(Vec::new()),
            Vec::new(),
            table,
        )
        .unwrap();
        (e, l, table) = (e2, l2, t2);
        out.push(bt::count_stories(&table));
    }
    out
}

#[test]
fn ub61_shorter_story_not_merged() {
    // S0 = {A,B,C}, S1 = {A,D} (splits the leaf of S0), S2 = {A,B}: S2
    // reaches the leaf of S0 with an empty suffix (upstream: merged into S0)
    let c = counts(&[chain(&["A", "B", "C"]), chain(&["A", "D"]), chain(&["A", "B"])]);
    assert_eq!(c, vec![1, 2, 3]);
}

#[test]
fn ub61_equal_prehash_compared() {
    // S0 = {A,B,C}, S1 = A -> D, S2 = D -> A (same prehash as S1, not
    // isomorphic: upstream merged into S1), S3 = A -> D (isomorphic to S1:
    // merged), S4 = D -> A (isomorphic to S2: merged)
    let c = counts(&[
        chain(&["A", "B", "C"]),
        chain(&["A", "D"]),
        chain(&["D", "A"]),
        chain(&["A", "D"]),
        chain(&["D", "A"]),
    ]);
    assert_eq!(c, vec![1, 2, 3, 3, 3]);
}

#[test]
fn ub62_to_inner_keeps_outer_map() {
    // prehashes S0 = [O;A], S1 = [O], S2 = [O] (isomorphic to S1: makes
    // To_inner({A -> leaf S0}, inner)), S3 = [O;B] (upstream: dropped the A
    // binding), S4 isomorphic to S0 (upstream: stored again)
    let c = counts(&[chain(&["A"]), chain(&[]), chain(&[]), chain(&["B"]), chain(&["A"])]);
    assert_eq!(c, vec![1, 2, 2, 3, 3]);
}
