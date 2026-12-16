//! Port of core/cflow (KaStor's causal-story engine), Phase 7.
//!
//! The OCaml functor stack `S.PH.B.PB.CI.Po.K.H` becomes plain modules with
//! the OCaml function names: [`cflow_handler`] (`H`), [`kappa_instantiation`]
//! (`K`), [`po_cut`] (`Po`), [`pseudo_inverse`] (`CI`), ... See
//! `cflow_handler` for the calling conventions (parameter/handler by
//! reference, error log and profiling information threaded by value).

pub mod black_list;
pub mod blackboard;
pub mod blackboard_generation;
pub mod cache;
pub mod causal;
pub mod cflow_handler;
pub mod cflow_js_interface;
pub mod dag;
pub mod generic_branch_and_cut_solver;
pub mod graph_closure;
pub mod kappa_instantiation;
pub mod ohashtbl;
pub mod parameter;
pub mod po_cut;
pub mod predicate_maps;
pub mod priority;
pub mod propagation_heuristics;
pub mod pseudo_inverse;
pub mod stop;
pub mod story_json;
pub mod tick_stories;
pub mod utilities;
pub mod utilities_expert;
pub mod compression_main;
pub mod kastor_mpi;

use kappa_ds::error::KappaError;
use kappa_logging::exn::Exn;

/// The OCaml exception a `KappaError` of the term/site-graph crates stands
/// for (`Not_found`, `Invalid_argument`, `Failure`; anything else by its
/// `Printexc` text)
pub fn exn_of_kappa_error(e: KappaError) -> Exn {
    match e {
        KappaError::NotFound => Exn::NotFound,
        KappaError::InvalidArgument(s) => Exn::InvalidArgument(s),
        KappaError::Failure(s) => Exn::Failure(s),
        KappaError::Exn(s) => Exn::Other(s),
        e => Exn::Other(e.to_string()),
    }
}
