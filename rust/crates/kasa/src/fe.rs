//! The kappa-kasa frontend entry points KaSa calls (one place to adapt
//! to their exact Rust signatures).

use kappa_grammar::ast::ParsingCompil;
use kappa_kasa::frontend::cckappa_sig::{Compil, KappaHandler};
use kappa_kasa::frontend::ckappa_sig::CkCompil;
use kappa_kasa::remanent_state::{InternalContactMap, InternalSccDecompositionMap};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;

/// `Prepreprocess.translate_compil parameters error compil`
pub fn translate_compil(parameters: &Parameters, error: Errors, compil: &ParsingCompil) -> (Errors, CkCompil) {
    kappa_kasa::frontend::prepreprocess::translate_compil(parameters, error, compil)
}

/// `List_tokens.scan_compil parameters error compil`
pub fn scan_compil(parameters: &Parameters, error: Errors, compil: &CkCompil) -> (Errors, KappaHandler) {
    kappa_kasa::frontend::list_tokens::scan_compil(parameters, error, compil)
}

/// `Print_handler.print_handler parameters error handler`
pub fn print_handler(parameters: &Parameters, error: Errors, handler: &KappaHandler) -> Errors {
    kappa_kasa::frontend::print_handler::print_handler(parameters, error, handler)
}

/// `Preprocess.translate_c_compil parameters error handler compil`
pub fn translate_c_compil(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &CkCompil,
) -> (Errors, KappaHandler, Compil) {
    kappa_kasa::frontend::preprocess::translate_c_compil(parameters, error, handler, compil)
}

/// `Print_cckappa.print_compil parameters error handler compil`
pub fn print_compil(parameters: &Parameters, error: Errors, handler: &KappaHandler, compil: &Compil) -> Errors {
    kappa_kasa::frontend::print_cckappa::print_compil(parameters, error, handler, compil)
}

/// `Preprocess.export_contact_map parameters error handler`
pub fn export_contact_map(parameters: &Parameters, error: Errors, handler: &KappaHandler) -> (Errors, InternalContactMap) {
    kappa_kasa::frontend::preprocess::export_contact_map(parameters, error, handler)
}

/// `Preprocess.dot_of_contact_map parameters error handler scc_map
/// contact_map` (no `?logger`)
pub fn dot_of_contact_map(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    scc: &InternalSccDecompositionMap,
    contact_map: &InternalContactMap,
) -> Errors {
    kappa_kasa::frontend::preprocess::dot_of_contact_map(None, parameters, error, handler, scc, contact_map)
}

/// `Preprocess.gexf_of_contact_map parameters error handler scc_map
/// contact_map` (no `?logger`)
pub fn gexf_of_contact_map(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    scc: &InternalSccDecompositionMap,
    contact_map: &InternalContactMap,
) -> Errors {
    kappa_kasa::frontend::preprocess::gexf_of_contact_map(None, parameters, error, handler, scc, contact_map)
}
