//! core/KaSa_rep/influence_map (Phase 8b): quarks, the influence map at
//! Low and Medium accuracy, its bidirectional and local views, and its
//! printers (text dumps, DOT / HTML / DIM).

pub mod algebraic_construction;
pub mod bidirectional_influence_map;
#[allow(clippy::module_inception)]
pub mod influence_map;
pub mod local_influence_map;
pub mod print_quarks;
pub mod quark;
