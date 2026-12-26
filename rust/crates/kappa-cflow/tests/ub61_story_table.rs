//! Regression tests of the bucket story table (`Dag.BucketTable`) for
//! UB-61 (an empty prehash suffix on a leaf merged the new story without
//! comparing it) and UB-62 (a `To_inner` node dropped its outer map), on
//! graphs built directly (docs/rust-rewrite/UPSTREAM_BUGS.md, the repros
//! of both entries). Every story ends with an observable `O` (the root);
//! the rule labels `A < B < C < D` order the prehashes. The model of the
//! checked-in trace `tests/integration/cflows/side-effects3` only provides
//! a handler (the table does not read it).
//!
//! `bucket_table_equals_list_table` cross-checks the fixed bucket table
//! against `Dag.ListTable` (sort by prehash, then by canonical form; the
//! table OCaml uses with `use_fusion_sort`), which has neither bug: on
//! random sequences of story graphs (random DAGs, each added several times
//! renumbered along a random topological order), both tables must merge the
//! stories into the same classes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_cflow::causal;
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::dag::{bucket_table as bt, list_table as lt, Graph, NodeKind, StoryInfo};
use kappa_ds::dyn_array::DynArray;
use kappa_params::exception_without_parameter as ewp;
use kappa_params::kappa_files;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_params::story_profiling as sp;
use kappa_trace::read::{fold_trace_file, TraceError};
use kappa_trace::SimulationInfo;
use kappa_logging::exn::Exn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::story_profiling::LogInfo;
use std::collections::BTreeSet;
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

/// xorshift64*: deterministic, no dependency
struct Rng(u64);

impl Rng {
    fn below(&mut self, n: usize) -> usize {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 33) as usize % n
    }
}

/// A random story DAG: `n` rule events (labels from `alphabet`) and the
/// observable `O` (the root, last); every event is a cause of a later node,
/// plus random extra causal and conflict edges (from earlier to later
/// nodes)
fn random_dag(r: &mut Rng, alphabet: &[&str]) -> Graph {
    let n = 1 + r.below(6);
    let total = n + 1;
    let mut labels = DynArray::make(total, Rc::new((NodeKind::Fictitious, String::new())));
    let mut pred = DynArray::make(total, Vec::<i64>::new());
    let mut conflict = DynArray::make(total, Vec::<i64>::new());
    for i in 0..n {
        labels.set(i, Rc::new((NodeKind::Rule, alphabet[r.below(alphabet.len())].to_string())));
    }
    labels.set(n, Rc::new((NodeKind::Obs, "O".to_string())));
    let add = |v: &mut DynArray<Vec<i64>>, j: usize, k: usize| {
        let mut l = v.get(k).clone();
        if !l.contains(&(j as i64)) {
            l.push(j as i64);
            l.sort_unstable();
            v.set(k, l);
        }
    };
    for j in 0..n {
        let k = j + 1 + r.below(total - j - 1);
        add(&mut pred, j, k);
    }
    for _ in 0..r.below(3) {
        let j = r.below(total - 1);
        let k = j + 1 + r.below(total - j - 1);
        add(&mut pred, j, k);
    }
    for _ in 0..r.below(2) {
        let j = r.below(total - 1);
        let k = j + 1 + r.below(total - j - 1);
        add(&mut conflict, j, k);
    }
    Graph { root: n as i64, labels, pred, conflict_pred: conflict }
}

/// The same story renumbered along a random topological order (an
/// isomorphic graph)
fn renumber(r: &mut Rng, g: &Graph) -> Graph {
    let total = g.root as usize + 1;
    let preds = |i: usize| g.pred.get(i).iter().chain(g.conflict_pred.get(i).iter()).map(|&j| j as usize).collect::<Vec<_>>();
    let mut placed = vec![false; total];
    let mut order = Vec::with_capacity(total);
    while order.len() < total {
        let ready: Vec<usize> = (0..total).filter(|&i| !placed[i] && preds(i).iter().all(|&j| placed[j])).collect();
        let i = ready[r.below(ready.len())];
        placed[i] = true;
        order.push(i);
    }
    let mut new_id = vec![0usize; total];
    for (k, &i) in order.iter().enumerate() {
        new_id[i] = k;
    }
    let mut labels = DynArray::make(total, Rc::new((NodeKind::Fictitious, String::new())));
    let mut pred = DynArray::make(total, Vec::<i64>::new());
    let mut conflict = DynArray::make(total, Vec::<i64>::new());
    for i in 0..total {
        labels.set(new_id[i], g.labels.get(i).clone());
        let mut p: Vec<i64> = g.pred.get(i).iter().map(|&j| new_id[j as usize] as i64).collect();
        p.sort_unstable();
        pred.set(new_id[i], p);
        let mut c: Vec<i64> = g.conflict_pred.get(i).iter().map(|&j| new_id[j as usize] as i64).collect();
        c.sort_unstable();
        conflict.set(new_id[i], c);
    }
    Graph { root: new_id[g.root as usize] as i64, labels, pred, conflict_pred: conflict }
}

fn info(id: usize) -> StoryInfo {
    vec![SimulationInfo { story_id: id as i64, story_time: id as f64, story_event: id as i64, profiling_info: sp::init_log_info() }]
}

/// The classes (story ids merged together) of a table, through `fold_table`
type Classes = BTreeSet<Vec<i64>>;

fn bucket_classes(stories: &[Graph]) -> (i64, Classes) {
    let (p, hd) = setup();
    let (mut e, mut l, mut table) = bt::init_table(&p, &hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught()).unwrap();
    for (i, g) in stories.iter().enumerate() {
        (e, l, table) =
            bt::add_story_graph(&p, &hd, l, e, Rc::new(causal::empty_grid()), g.clone(), Rc::new(Vec::new()), info(i), table).unwrap();
    }
    let (e, l, table) = bt::hash_list(&p, &hd, l, e, table).unwrap();
    let mut f = |_: &Parameter, _: &Handler, l: LogInfo, e: Errors, _: &Rc<Vec<kappa_trace::Step>>, i: &StoryInfo, mut acc: Classes| -> Result<(Errors, LogInfo, Classes), Exn> {
        acc.insert(i.iter().map(|x| x.story_id).collect());
        Ok((e, l, acc))
    };
    let (_, _, c) = bt::fold_table(&p, &hd, l, e, &mut f, &table, Classes::new()).unwrap();
    (bt::count_stories(&table), c)
}

fn list_classes(stories: &[Graph]) -> (i64, Classes) {
    let (p, hd) = setup();
    let (mut e, l, mut table) = lt::init_table(&p, &hd, sp::init_log_info(), ewp::empty_exceptions_caught_and_uncaught());
    for (i, g) in stories.iter().enumerate() {
        (e, table) = lt::add_story_graph(&p, &hd, e, Rc::new(causal::empty_grid()), g.clone(), Rc::new(Vec::new()), info(i), table);
    }
    let (e, l, table) = lt::hash_list(&p, &hd, l, e, table);
    let mut f = |_: &Parameter, _: &Handler, l: LogInfo, e: Errors, _: &Rc<Vec<kappa_trace::Step>>, i: &StoryInfo, mut acc: Classes| -> Result<(Errors, LogInfo, Classes), Exn> {
        acc.insert(i.iter().map(|x| x.story_id).collect());
        Ok((e, l, acc))
    };
    let (_, _, c) = lt::fold_table(&p, &hd, l, e, &mut f, &table, Classes::new()).unwrap();
    (lt::count_stories(&table), c)
}

#[test]
fn bucket_table_equals_list_table() {
    let mut r = Rng(0x005E_ED61);
    let rounds: usize = std::env::var("KAPPA_UB61_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(400);
    let (mut merged, mut stories_total) = (0i64, 0usize);
    for round in 0..rounds {
        // few labels: many stories share a prehash without being isomorphic
        let alphabet: &[&str] = if round % 2 == 0 { &["A", "B"] } else { &["A", "B", "C", "D"] };
        let pool: Vec<Graph> = (0..1 + r.below(6)).map(|_| random_dag(&mut r, alphabet)).collect();
        let mut stories: Vec<Graph> = Vec::new();
        for _ in 0..1 + r.below(12) {
            let k = r.below(pool.len());
            stories.push(renumber(&mut r, &pool[k]));
        }
        let (nb, cb) = bucket_classes(&stories);
        let (nl, cl) = list_classes(&stories);
        assert_eq!((nb, &cb), (nl, &cl), "round {round}: bucket table != list table on {} stories", stories.len());
        merged += stories.len() as i64 - nb;
        stories_total += stories.len();
    }
    eprintln!("{rounds} rounds, {stories_total} stories, {merged} merged into an isomorphic story, bucket = list table");
    assert!(merged > 0);
    // the UB-61/UB-62 sequences of the tests above
    for seq in [
        vec![chain(&["A", "B", "C"]), chain(&["A", "D"]), chain(&["A", "B"])],
        vec![chain(&["A", "B", "C"]), chain(&["A", "D"]), chain(&["D", "A"]), chain(&["A", "D"]), chain(&["D", "A"])],
        vec![chain(&["A"]), chain(&[]), chain(&[]), chain(&["B"]), chain(&["A"])],
    ] {
        assert_eq!(bucket_classes(&seq), list_classes(&seq));
    }
}
