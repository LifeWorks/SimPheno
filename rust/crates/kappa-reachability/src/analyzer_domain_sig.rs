//! Port of core/KaSa_rep/reachability_analysis/analyzer_domain_sig.ml: the
//! signature of an abstract domain, as a Rust trait.
//!
//! Design (Phase 8c, fork E):
//! * A domain is a value implementing [`Domain`]; it holds its own static
//!   information (immutable after [`DomainInit`]) and its local dynamic
//!   information (mutated in place). The global static information
//!   (`Analyzer_headers.global_static_information`) is passed as
//!   `&GlobalStatic`, the global dynamic information (mvbdu handler, log
//!   info) as `&mut GlobalDynamic`.
//! * OCaml threads every dynamic information by value and never keeps an
//!   older copy: `Product` (product.ml) always smashes the dynamic
//!   information returned by both halves (in `gen_predicate`, when the
//!   underlying domain answers `None`, the new domain is not called and its
//!   dynamic information is kept as it was), `Composite_domain` and
//!   `Analyzer` always continue with the returned one. So `&mut` is exact.
//!   One exception: `Composite_domain.print` takes `get_dead_rules` of the
//!   dynamic information *before* printing; [`Domain::get_dead_rules`]
//!   returns an `Rc` closure that must capture (clone) what it needs, as the
//!   OCaml closure does.
//! * The selected domains form an ordered list (see `product`): a
//!   `Product (New) (Underlying)` calls `Underlying` first, then `New`, and
//!   `Domain_selection` nests the products so that the call order is: rules,
//!   agents, side effects, contact map (static or dynamic), views, sites
//!   across bonds, parallel bonds, counters (each only when selected). The
//!   event lists of a product are `List.rev new_events @ underlying_events`.
//! * Closures stored in a [`Precondition`] that need the domain's state must
//!   capture an `Rc` or a clone of it (OCaml closures capture immutable
//!   values).
//! * Error logs are threaded by value; a method returns the new log.

use crate::analyzer_headers::{GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static::SiteToRulesTmp;
use crate::communication::{Event, Precondition};
use kappa_kasa::frontend::cckappa_sig::Mixture;
use kappa_kasa::frontend::ckappa_sig::{CAgentId, CAgentName, CRuleId, CSiteName, CState, SideEffects};
use kappa_kasa::remanent_state::State;
use kappa_logging::loggers::Logger;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::remanent_parameters_sig::Parameters;
use std::rc::Rc;

/// `?dead_rules` / `get_dead_rules static dynamic`: `parameters -> error ->
/// rule_id -> error * bool`
pub type DeadRulesFn = Rc<dyn Fn(&Parameters, Errors, CRuleId) -> (Errors, bool)>;

/// `get_side_effects static dynamic`
pub type SideEffectsFn = Rc<dyn Fn(&Parameters, Errors, CRuleId) -> (Errors, Option<SideEffects>)>;

/// the source of `apply_one_side_effect`: `(agent_id, agent_name, site,
/// state) option`
pub type SideEffectSource = Option<(CAgentId, CAgentName, CSiteName, CState)>;
/// the target of `apply_one_side_effect`
pub type SideEffectTarget = (CAgentName, CSiteName, CState);

/// `initialize global_static global_dynamic error`: the domain (its static
/// and local dynamic information) and its events
pub type DomainInit = fn(&GlobalStatic, &mut GlobalDynamic, Errors) -> (Errors, Box<dyn Domain>, Vec<Event>);

/// `module type Domain`
pub trait Domain {
    /// `complete_wake_up_relation static error wake_up`
    fn complete_wake_up_relation(
        &self,
        static_: &GlobalStatic,
        error: Errors,
        wake_up: SiteToRulesTmp,
    ) -> (Errors, SiteToRulesTmp);

    /// `add_initial_state`
    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        initial_state: &InitialState,
    ) -> (Errors, Vec<Event>);

    /// `is_enabled`
    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>);

    /// `apply_rule`
    fn apply_rule(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>));

    /// `apply_one_side_effect`
    #[allow(clippy::too_many_arguments)]
    fn apply_one_side_effect(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        side_effect: (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>));

    /// `apply_event_list`
    fn apply_event_list(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        event_list: &[Event],
    ) -> (Errors, Vec<Event>);

    /// `stabilize`
    fn stabilize(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> Errors;

    /// `export`
    fn export(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        kasa_state: State,
    ) -> (Errors, State);

    /// `print ?dead_rules`
    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        dead_rules: Option<&DeadRulesFn>,
        loggers: &Logger,
    ) -> Errors;

    /// `maybe_reachable`
    #[allow(clippy::too_many_arguments)]
    fn maybe_reachable(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        flag: PatternMatchingFlag,
        pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>);

    /// `get_dead_rules static dynamic` (see the module doc)
    fn get_dead_rules(&self, static_: &GlobalStatic, dynamic: &GlobalDynamic) -> DeadRulesFn;

    /// `get_side_effects static dynamic`
    fn get_side_effects(&self, static_: &GlobalStatic, dynamic: &GlobalDynamic) -> SideEffectsFn;

    /// for the exports that need a domain's own data (e.g. the contact map
    /// or the dead rules of a domain): `self` as `Any`
    fn as_any(&self) -> &dyn std::any::Any;
}

/// `Analyzer_headers.dummy_dead_rules` as a [`DeadRulesFn`]
pub fn dummy_dead_rules() -> DeadRulesFn {
    Rc::new(|_, error, _| (error, false))
}

/// `Analyzer_headers.dummy_side_effects` as a [`SideEffectsFn`]
pub fn dummy_side_effects() -> SideEffectsFn {
    Rc::new(|_, error, _| (error, None))
}
