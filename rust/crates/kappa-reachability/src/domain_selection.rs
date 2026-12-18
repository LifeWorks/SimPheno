//! Port of core/KaSa_rep/reachability_analysis/domain_selection.ml: the
//! domains of the analysis, selected at run time.
//!
//! OCaml builds nested `Product.Product (New) (Underlying)` modules; the
//! product calls the underlying domain first, so the selection is the list
//! of the domain constructors in call order (see [`crate::product`]):
//! rules, agents, side effects, the (static or dynamic) contact map, views,
//! site across bonds, parallel bonds, counters.

use crate::analyzer_domain_sig::DomainInit;
use kappa_params::remanent_parameters::get_reachability_analysis_parameters;
use kappa_params::remanent_parameters_sig::{CountersDomain, Parameters, ReachabilityParameters};

/// the constructors of the domains that are not ported yet, by OCaml
/// module name (filled in by the forks porting them)
fn views_domain() -> Option<DomainInit> {
    Some(crate::views_domain::initialize)
}
fn site_across_bonds_domain() -> Option<DomainInit> {
    Some(crate::site_across_bonds_domain::initialize)
}
fn parallel_bonds_domain() -> Option<DomainInit> {
    Some(crate::parallel_bonds::initialize)
}
fn counters_domain(d: CountersDomain) -> Option<DomainInit> {
    use crate::counters_domain as cd;
    Some(match d {
        CountersDomain::Mi => cd::initialize_affine_equalities_and_intervalles,
        CountersDomain::NonRelational => cd::initialize_non_relational,
        CountersDomain::Octagons => cd::initialize_octagons,
        CountersDomain::AbstractMultiset => cd::initialize_abstract_multisets,
    })
}

/// `select_domain ~reachability_parameters ()`: the domain constructors in
/// call order, or the name of the first selected domain that is not
/// ported yet
pub fn select_domain(parameters: &Parameters) -> Result<Vec<DomainInit>, &'static str> {
    select_domain_of(get_reachability_analysis_parameters(parameters))
}

/// [`select_domain`] from the reachability parameters
pub fn select_domain_of(p: &ReachabilityParameters) -> Result<Vec<DomainInit>, &'static str> {
    let mut l: Vec<DomainInit> = vec![
        crate::rules_domain::initialize,
        crate::agents_domain::initialize,
        crate::side_effects_domain::initialize,
    ];
    if p.dynamic_contact_map {
        l.push(crate::dynamic_contact_map_domain::initialize);
    } else {
        l.push(crate::static_contact_map_domain::initialize);
    }
    if p.views {
        l.push(views_domain().ok_or("Views_domain")?);
    }
    if p.site_across_bonds {
        l.push(site_across_bonds_domain().ok_or("Site_across_bonds_domain")?);
    }
    if p.parallel_bonds {
        l.push(parallel_bonds_domain().ok_or("Parallel_bonds")?);
    }
    if p.counters {
        l.push(counters_domain(p.counter_domain).ok_or("Counters_domain")?);
    }
    Ok(l)
}
