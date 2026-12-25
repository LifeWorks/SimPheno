//! Regression tests of the story-engine fixes of batch b2 (docs/rust-rewrite/
//! UPSTREAM_BUGS.md): UB-63 (maximal depth of an enriched grid), UB-64
//! (`graph_of_grid` closes its profiling event on an empty grid), UB-72
//! (`next_choice` warning text). The model is the one of the KaStor test
//! trace `kastor/tests/data/bond_trace.json`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_cflow::blackboard as b;
use kappa_cflow::causal::{self, Config};
use kappa_cflow::cflow_handler::{self as h, Handler, Parameter};
use kappa_cflow::compression_main as cm;
use kappa_cflow::dag;
use kappa_cflow::propagation_heuristics as ph;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_params::exception_without_parameter as ewp;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_trace::Step;
use std::path::PathBuf;
use std::rc::Rc;

fn bond() -> String {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../kastor/tests/data/bond_trace.json").to_str().unwrap().to_string()
}

fn setup() -> (Parameter, Handler, Vec<Step>) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub-b2-cflow");
    std::fs::create_dir_all(&dir).unwrap();
    kappa_params::kappa_files::set_dir(dir.to_str().unwrap());
    let (env, steps) = kappa_trace::fold_trace_file::<Vec<Step>, kappa_trace::TraceError>(
        &bond(),
        |_, mut v, s| {
            v.push(s);
            Ok(v)
        },
        |_| Ok(Vec::new()),
    )
    .unwrap();
    let handler = h::init_handler(Rc::new(env)).unwrap();
    let p = h::build_parameter(CalledFrom::KaSim, None, true, true, true).unwrap();
    (p, handler, steps)
}

#[test]
fn ub63_depth_is_the_maximum() {
    // prec_1 = {0 -> {}; 1 -> {0}; 2 -> {1}; 3 -> {}}: depths 0 1 2 0
    let set = |l: &[i64]| l.iter().fold(Set::empty(), |s, x| s.add(*x));
    let prec_1 = Map::empty().add(0, set(&[])).add(1, set(&[0])).add(2, set(&[1])).add(3, set(&[]));
    let config = Config { events_kind: Map::empty(), prec_1, conflict: Map::empty() };
    let (emap, depth) = causal::depth_and_size_of_event(&config);
    assert_eq!(depth, 2);
    assert_eq!(emap.find_default(-1, &2), 2);
    assert_eq!(emap.find_default(-1, &3), 0);
}

#[test]
fn ub64_empty_grid_closes_graph_conversion() {
    let (p, handler, _) = setup();
    let log_info = cm::init_secret_log_info();
    let depth = log_info.next_depth();
    let error = ewp::empty_exceptions_caught_and_uncaught();
    let (error, log_info, _) = dag::graph_of_grid(&p, &handler, log_info, error, &causal::empty_grid()).unwrap();
    assert_eq!(log_info.next_depth(), depth);
    assert!(ewp::is_empty_exceptions_caught_and_uncaught(&error));
}

#[test]
fn ub72_no_compression_mode_warning() {
    let (p, handler, steps) = setup();
    let p = h::set_compression_weak(&p);
    let error = ewp::empty_exceptions_caught_and_uncaught();
    let (error, log_info, blackboard) = b::import(None, &p, &handler, cm::init_secret_log_info(), error, &steps).unwrap();
    assert!(ewp::is_empty_exceptions_caught_and_uncaught(&error));
    let p = Parameter { current_compression_mode: None, ..p };
    let (error, _, _) = ph::next_choice(&p, &handler, log_info, error, &blackboard).unwrap();
    let j = ewp::to_json(&error).to_compact_string();
    assert!(j.contains("Compression mode has not been selected"), "{j}");
    assert!(!j.contains("has to been"), "{j}");
}
