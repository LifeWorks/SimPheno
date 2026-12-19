//! Port of core/KaSa_rep/main/KaSa_json.ml: KaSa's analyses through
//! `Export_to_json` (contact map, influence map, dead rules, constraints),
//! each JSON value read back, then the error log and the whole state as
//! JSON on stdout. OCaml does not build it as an executable (it is a module
//! of the `kappa_staticanalyses` library that nothing references);
//! dev/oracle/oracle_kasa_json.ml links it, and `kasa-json-oracle` is the
//! Rust twin.

use crate::export;
use crate::export_api::{self as api, jfatal};
use crate::Fatal;
use kappa_kasa::public_data::AccuracyLevel;
use kappa_kasa::public_data_json as pj;
use kappa_kasa::remanent_state_json as rsj;
use kappa_params::exception_without_parameter as ewp;

/// `main ()` after the first `get_option`
pub fn main_body(args: &[String], input: &mut Vec<String>) -> Result<(), Fatal> {
    api::set_api_views(true);
    let state = export::init(args, input)?;
    let (state, cm) = api::get_contact_map(AccuracyLevel::Low, state)?;
    let cm = pj::contact_map_to_json(AccuracyLevel::Low, &cm);
    pj::contact_map_of_json(&cm).map_err(jfatal)?;
    let (state, im) = api::get_influence_map(AccuracyLevel::Low, state)?;
    let im = pj::influence_map_to_json(AccuracyLevel::Low, &im);
    pj::influence_map_of_json(&im).map_err(jfatal)?;
    let (state, dr) = api::get_dead_rules(state)?;
    let dr = pj::dead_rules_to_json(&dr);
    pj::dead_rules_of_json(&dr).map_err(jfatal)?;
    let (state, constraints) = api::get_constraints_list_to_json(state)?;
    rsj::lemmas_list_of_json(&constraints).map_err(jfatal)?;
    let error_json = ewp::to_json(&state.errors);
    let json = rsj::to_json(&state).map_err(jfatal)?;
    ocaml_compat::stdio::print_out(format!("{}\n{}\n", error_json.to_compact_string(), json.to_compact_string()));
    rsj::of_json(&json).map_err(jfatal)?;
    Ok(())
}
