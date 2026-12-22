//! The other instances of the `Export` functor (Phase 8d):
//! export_to_KaDE.ml, export_to_KaSim.ml, export_to_Trace_Checker.ml.
//! Their entry points are `Export`'s ([`crate::export`],
//! [`crate::export_api`]); what they add is here. Nothing calls them yet
//! (KaDE: Phase 9; `Eval`'s use of `Export_to_KaSim` is commented out
//! upstream; `Export_to_Trace_Checker` has no caller).

use crate::Fatal;
use kappa_kasa::remanent_state::{self as rs, Init, State};
use kappa_params::exception;
use kappa_params::remanent_parameters as rp;
use kappa_params::remanent_parameters_sig::CalledFrom;

/// `init ?compil ~called_from ()` with a compilation (`Export.init`: the
/// parameters of `called_from`, no command line)
pub fn init_with_compil(compil: kappa_grammar::ast::ParsingCompil, called_from: CalledFrom) -> Result<State, Fatal> {
    let parameters = rp::get_parameters(None, called_from).map_err(Fatal::Exn)?;
    Ok(rs::create_state(None, parameters, Init::Compil(std::rc::Rc::new(compil))))
}

/// `Export_to_KaDE.init ?compil ()` / `Export_to_Trace_Checker.init`
/// (`called_from:Server`)
pub fn init_server(compil: kappa_grammar::ast::ParsingCompil) -> Result<State, Fatal> {
    init_with_compil(compil, CalledFrom::Server)
}

/// `dump_errors_light state` (Export_to_KaSim)
pub fn dump_errors_light(state: &State) {
    exception::print_errors_light_for_kasim(&state.parameters, &state.errors);
}

/// `dump_errors state`
pub fn dump_errors(state: &State) {
    exception::print(&state.parameters, &state.errors);
}

/// `flush_errors state`
pub fn flush_errors(state: State) -> State {
    State { errors: exception::empty_exceptions_caught_and_uncaught(), ..state }
}
