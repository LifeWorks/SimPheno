//! Port of core/KaSa_rep/reachability_analysis (library
//! `kappa_reachability`): the static information, the abstract domains
//! (agents, rules, side effects, contact map, views, sites across bonds,
//! parallel bonds, counters), their product, the composite domain, the
//! fixpoint engine (`Analyzer`), the natural-language printer and local
//! traces, Phase 8c. `stochastic_classes` (CTMC flow) is in kappa-kasa
//! (Phase 8b). Conventions as kappa-kasa.

#![allow(
    clippy::type_complexity,
    clippy::only_used_in_recursion,
    clippy::too_many_arguments
)]

pub mod agents_domain;
pub mod analyzer;
pub mod analyzer_domain_sig;
pub mod analyzer_headers;
pub mod common_map;
pub mod common_static;
pub mod communication;
pub mod domain_selection;
pub mod mvbdu_api;
pub mod product;
pub mod rules_domain;
pub mod side_effects_domain;
pub mod static_contact_map_domain;
pub mod dynamic_contact_map_domain;
#[macro_use]
pub mod trivial_domain;
pub mod usual_domains;
pub mod translation_in_natural_language;
pub mod site_across_bonds_domain_type;
pub mod site_across_bonds_domain_static;
pub mod site_across_bonds_domain;
pub mod agent_trace;
pub mod v_mvbdu;
pub mod parallel_bonds_type;
pub mod parallel_bonds_static;
pub mod parallel_bonds_init;
pub mod parallel_bonds;
pub mod counters_domain_static;
pub mod counters_domain;
pub mod covering_classes_type;
pub mod covering_classes_main;
pub mod bdu_static_views;
pub mod bdu_dynamic_views;
pub mod v_views_deps;
pub mod views_domain;
