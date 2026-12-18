//! Port of core/KaSa_rep/reachability_analysis/product.ml: the product of
//! the selected domains, as an ordered list (see `analyzer_domain_sig`):
//! `Product (New) (Underlying)` runs `Underlying` first; the nested
//! products of `Domain_selection` flatten to a list in call order. The
//! events of a product are `List.rev new_events @ underlying_events`, so
//! the events of the list are folded the same way.

use crate::analyzer_domain_sig::{DeadRulesFn, Domain, DomainInit, SideEffectSource, SideEffectTarget, SideEffectsFn};
use crate::analyzer_headers::{GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static::SiteToRulesTmp;
use crate::communication::{Event, Precondition};
use kappa_kasa::frontend::cckappa_sig::Mixture;
use kappa_kasa::frontend::ckappa_sig::CRuleId;
use kappa_kasa::remanent_state::State;
use kappa_logging::loggers::Logger;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/reachability_analysis/product.ml";

/// `List.fold_left (fun list a -> a :: list) underlying new`
fn combine(mut underlying: Vec<Event>, new: Vec<Event>) -> Vec<Event> {
    let mut out: Vec<Event> = new.into_iter().rev().collect();
    out.append(&mut underlying);
    out
}

/// the product of the selected domains, in call order
pub struct Product {
    pub domains: Vec<Box<dyn Domain>>,
}

impl Product {
    /// `initialize`, the domains in call order
    pub fn initialize(
        inits: &[DomainInit],
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
    ) -> (Errors, Product, Vec<Event>) {
        let mut domains = Vec::with_capacity(inits.len());
        let mut error = error;
        let mut events: Option<Vec<Event>> = None;
        for init in inits {
            let (e, d, ev) = init(static_, dynamic, error);
            error = e;
            domains.push(d);
            events = Some(match events {
                None => ev,
                Some(under) => combine(under, ev),
            });
        }
        (error, Product { domains }, events.unwrap_or_default())
    }

    /// the domain of type `T`, if selected
    pub fn find<T: 'static>(&self) -> Option<&T> {
        self.domains.iter().find_map(|d| d.as_any().downcast_ref::<T>())
    }
}

impl Domain for Product {
    fn complete_wake_up_relation(
        &self,
        static_: &GlobalStatic,
        error: Errors,
        wake_up: SiteToRulesTmp,
    ) -> (Errors, SiteToRulesTmp) {
        let mut acc = (error, wake_up);
        for d in &self.domains {
            acc = d.complete_wake_up_relation(static_, acc.0, acc.1);
        }
        acc
    }

    fn add_initial_state(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        initial_state: &InitialState,
    ) -> (Errors, Vec<Event>) {
        let mut error = error;
        let mut events: Option<Vec<Event>> = None;
        for d in self.domains.iter_mut() {
            let (e, ev) = d.add_initial_state(static_, dynamic, error, initial_state);
            error = e;
            events = Some(match events {
                None => ev,
                Some(under) => combine(under, ev),
            });
        }
        (error, events.unwrap_or_default())
    }

    fn is_enabled(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let mut error = error;
        let mut precondition = precondition;
        for d in self.domains.iter_mut() {
            match d.is_enabled(static_, dynamic, error, rule_id, precondition) {
                (e, None) => return (e, None),
                (e, Some(p)) => {
                    error = e;
                    precondition = p;
                }
            }
        }
        (error, Some(precondition))
    }

    fn apply_rule(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let mut error = error;
        let mut precondition = precondition;
        let mut events: Option<Vec<Event>> = None;
        for d in self.domains.iter_mut() {
            let (e, (p, ev)) = d.apply_rule(static_, dynamic, error, rule_id, precondition);
            error = e;
            precondition = p;
            events = Some(match events {
                None => ev,
                Some(under) => combine(under, ev),
            });
        }
        (error, (precondition, events.unwrap_or_default()))
    }

    fn apply_one_side_effect(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        rule_id: CRuleId,
        side_effect: (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        let mut error = error;
        let mut precondition = precondition;
        let mut events: Option<Vec<Event>> = None;
        for d in self.domains.iter_mut() {
            let (e, (p, ev)) = d.apply_one_side_effect(static_, dynamic, error, rule_id, side_effect, precondition);
            error = e;
            precondition = p;
            events = Some(match events {
                None => ev,
                Some(under) => combine(under, ev),
            });
        }
        (error, (precondition, events.unwrap_or_default()))
    }

    fn apply_event_list(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        event_list: &[Event],
    ) -> (Errors, Vec<Event>) {
        let mut error = error;
        let mut events: Option<Vec<Event>> = None;
        for d in self.domains.iter_mut() {
            let (e, ev) = d.apply_event_list(static_, dynamic, error, event_list);
            error = e;
            events = Some(match events {
                None => ev,
                Some(under) => combine(under, ev),
            });
        }
        (error, events.unwrap_or_default())
    }

    fn stabilize(&mut self, static_: &GlobalStatic, dynamic: &mut GlobalDynamic, error: Errors) -> Errors {
        let mut error = error;
        for d in self.domains.iter_mut() {
            error = d.stabilize(static_, dynamic, error);
        }
        error
    }

    fn export(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        kasa_state: State,
    ) -> (Errors, State) {
        let mut acc = (error, kasa_state);
        for d in self.domains.iter_mut() {
            acc = d.export(static_, dynamic, acc.0, acc.1);
        }
        acc
    }

    fn print(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        dead_rules: Option<&DeadRulesFn>,
        loggers: &Logger,
    ) -> Errors {
        let mut error = error;
        for d in self.domains.iter_mut() {
            error = d.print(static_, dynamic, error, dead_rules, loggers);
        }
        error
    }

    fn maybe_reachable(
        &mut self,
        static_: &GlobalStatic,
        dynamic: &mut GlobalDynamic,
        error: Errors,
        flag: PatternMatchingFlag,
        pattern: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        let mut error = error;
        let mut precondition = precondition;
        for d in self.domains.iter_mut() {
            match d.maybe_reachable(static_, dynamic, error, flag, pattern, precondition) {
                (e, None) => return (e, None),
                (e, Some(p)) => {
                    error = e;
                    precondition = p;
                }
            }
        }
        (error, Some(precondition))
    }

    fn get_dead_rules(&self, static_: &GlobalStatic, dynamic: &GlobalDynamic) -> DeadRulesFn {
        let fs: Vec<DeadRulesFn> = self.domains.iter().map(|d| d.get_dead_rules(static_, dynamic)).collect();
        Rc::new(move |parameter, error, r_id| {
            let mut error = error;
            let mut b = false;
            for f in &fs {
                let (e, b2) = f(parameter, error, r_id);
                error = e;
                b = b || b2;
            }
            (error, b)
        })
    }

    fn get_side_effects(&self, static_: &GlobalStatic, dynamic: &GlobalDynamic) -> SideEffectsFn {
        let fs: Vec<SideEffectsFn> = self.domains.iter().map(|d| d.get_side_effects(static_, dynamic)).collect();
        Rc::new(move |parameter, error, r_id| {
            let mut acc: Option<(Errors, Option<kappa_kasa::frontend::ckappa_sig::SideEffects>)> = None;
            for f in &fs {
                acc = Some(match acc {
                    None => f(parameter, error.clone(), r_id),
                    Some((error, side_effect1)) => {
                        let (error, side_effect2) = f(parameter, error, r_id);
                        match (side_effect1, side_effect2) {
                            (None, output) => (error, output),
                            (output, None) => (error, output),
                            (Some(_), Some(_)) => warn(parameter, error, (FILE, 330), "", Exn::Exit, None),
                        }
                    }
                });
            }
            acc.unwrap_or((error, None))
        })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
