//! Port of `core/siteGraphs`: `Signature`, `Agent`, `Counters_info`,
//! `Navigation`, the runtime graph `Edges`, `Snapshot` and the types and
//! JSON writer of `User_graph`.
//!
//! Ids (agent types, sites, internal states, agents) are `usize` indices;
//! OCaml's `Invalid_argument "index out of bounds"` on a bad index is
//! reproduced as `KappaError::InvalidArgument`.

pub mod agent;
pub mod counters_info;
pub mod edges;
pub mod navigation;
pub mod signature;
pub mod snapshot;
pub mod user_graph;
