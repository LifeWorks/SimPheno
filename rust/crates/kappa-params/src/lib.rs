//! Phase 7 infrastructure: core/parameters (`Config`,
//! `Remanent_parameters_sig`, `Remanent_parameters`,
//! `Exception_without_parameter`), core/error_handlers/exception.ml,
//! core/profiling/storyProfiling.ml and the KaStor part of
//! core/cli/kappa_files.ml. See API.md of Phase 7 (infra) for a summary.

pub mod config;
pub mod exception;
pub mod exception_without_parameter;
pub mod filename;
pub mod headers;
pub mod kappa_files;
pub mod plist;
pub mod remanent_parameters;
pub mod remanent_parameters_sig;
pub mod story_profiling;
pub mod symbol_table;

/// `Exn`, the OCaml exceptions (defined in `kappa_logging::exn`)
pub mod exn {
    pub use kappa_logging::exn::*;
}
