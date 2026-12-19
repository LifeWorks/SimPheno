//! Port of the parts of `core/term` the compiler front-end needs, with
//! OCaml-exact JSON (de)serialisers.

pub mod alg_expr;
pub mod contact_map;
pub mod instantiation;
pub mod kappa_printer;
pub mod lkappa;
pub mod matching;
pub mod model;
pub mod pattern;
pub mod pattern_compiler;
pub mod pattern_decompiler;
pub mod primitives;
pub mod raw_mixture;

/// `Counters_info` lives in `core/siteGraphs`, see `kappa_sitegraph`.
pub use kappa_sitegraph::counters_info;
