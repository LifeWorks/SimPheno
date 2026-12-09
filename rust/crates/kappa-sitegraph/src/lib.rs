//! Port of the parts of `core/siteGraphs` the compiler front-end needs:
//! `Signature`, `Agent` and `Counters_info` (types, lookups, JSON).
//!
//! Ids (agent types, sites, internal states) are `usize` indices; OCaml's
//! `Invalid_argument "index out of bounds"` on a bad index is reproduced as
//! `KappaError::InvalidArgument`.

pub mod agent;
pub mod counters_info;
pub mod navigation;
pub mod signature;
