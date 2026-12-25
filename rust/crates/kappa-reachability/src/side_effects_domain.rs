//! Port of core/KaSa_rep/reachability_analysis/side_effects_domain.ml: the
//! side effects of each rule that have not been seen yet.

use crate::analyzer_domain_sig::{
    dummy_dead_rules, DeadRulesFn, Domain, SideEffectSource, SideEffectTarget, SideEffectsFn,
};
use crate::analyzer_headers::{self, GlobalDynamic, GlobalStatic, InitialState, PatternMatchingFlag};
use crate::common_static::SiteToRulesTmp;
use crate::communication::{Event, Precondition};
use kappa_kasa::frontend::cckappa_sig::Mixture;
use kappa_kasa::frontend::ckappa_sig::{empty_side_effects, AgentsSiteStateMap, CRuleId, SideEffects};
use kappa_kasa::frontend::handler;
use kappa_kasa::ok;
use kappa_kasa::remanent_state::State;
use kappa_logging::loggers::Logger;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_toolset::int_storage::{NearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map as wmap, set as wset};
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/reachability_analysis/side_effects_domain.ml";

type SideEffectsArray = <NearlyInfImperatif as Storage>::T<SideEffects>;

/// `Side_effects_domain.Domain`
pub struct SideEffectsDomain {
    /// `local_dynamic_information` (an imperative array: clones share it)
    pub local: SideEffectsArray,
}

/// `initialize`
pub fn initialize(
    static_: &GlobalStatic,
    _dynamic: &mut GlobalDynamic,
    error: Errors,
) -> (Errors, Box<dyn Domain>, Vec<Event>) {
    let kappa_handler = analyzer_headers::get_kappa_handler(static_);
    let parameters = analyzer_headers::get_parameter(static_);
    let nrules = handler::nrules(parameters, &error, kappa_handler);
    let potential_side_effects = analyzer_headers::get_potential_side_effects_per_rule(static_);
    let (error, init) = if nrules == 0 {
        ok(NearlyInfImperatif::create(parameters, error, 0))
    } else {
        ok(NearlyInfImperatif::init(
            parameters,
            error,
            nrules - 1,
            &mut |_, error, r_id| {
                let (error, side_effects) =
                    wmap::find_default_without_logs(parameters, error, Vec::new(), &r_id, potential_side_effects);
                let mut acc = (error, AgentsSiteStateMap::empty());
                for (source, target) in &side_effects {
                    let (error, map) = acc;
                    acc = wmap::add_or_overwrite(parameters, error, *source, *target, &map);
                }
                let (error, map) = acc;
                Ok((
                    error,
                    SideEffects {
                        not_seen_yet: map,
                        seen: Default::default(),
                    },
                ))
            },
        ))
    };
    (error, Box::new(SideEffectsDomain { local: init }), Vec::new())
}

impl Domain for SideEffectsDomain {
    fn complete_wake_up_relation(&self, _: &GlobalStatic, error: Errors, wake_up: SiteToRulesTmp) -> (Errors, SiteToRulesTmp) {
        (error, wake_up)
    }

    fn add_initial_state(&mut self, _: &GlobalStatic, _: &mut GlobalDynamic, error: Errors, _: &InitialState) -> (Errors, Vec<Event>) {
        (error, Vec::new())
    }

    fn is_enabled(
        &mut self,
        _: &GlobalStatic,
        _: &mut GlobalDynamic,
        error: Errors,
        _: CRuleId,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        (error, Some(precondition))
    }

    fn apply_rule(
        &mut self,
        _: &GlobalStatic,
        _: &mut GlobalDynamic,
        error: Errors,
        _: CRuleId,
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        (error, (precondition, Vec::new()))
    }

    fn apply_one_side_effect(
        &mut self,
        static_: &GlobalStatic,
        _: &mut GlobalDynamic,
        error: Errors,
        r_id: CRuleId,
        (source_opt, target): (SideEffectSource, SideEffectTarget),
        precondition: Precondition,
    ) -> (Errors, (Precondition, Vec<Event>)) {
        match source_opt {
            None => (error, (precondition, Vec::new())),
            Some(source) => {
                let parameter = analyzer_headers::get_parameter(static_);
                let (error, side_effects_r_id) = match ok(NearlyInfImperatif::get(parameter, error, r_id, &self.local)) {
                    (error, None) => warn(parameter, error, (FILE, 171), "", Exn::Exit, empty_side_effects()),
                    (error, Some(side_effects)) => (error, side_effects),
                };
                let already_seen = wset::mem(&target, &side_effects_r_id.seen);
                let (error, seen) = wset::add_when_not_in(parameter, error, target, &side_effects_r_id.seen);
                // "already seen" is a membership test (UB-129: upstream
                // tested `seen == side_effects_r_id.seen`, physical equality,
                // which `add_when_not_in` only keeps when the target is the
                // root of the set)
                if already_seen {
                    (error, (precondition, Vec::new()))
                } else {
                    let (error, not_seen_yet) =
                        ok(wmap::remove(parameter, error, &source, &side_effects_r_id.not_seen_yet));
                    let local = self.local.clone();
                    let (error, local) =
                        ok(NearlyInfImperatif::set(parameter, error, r_id, SideEffects { seen, not_seen_yet }, local));
                    self.local = local;
                    (error, (precondition, Vec::new()))
                }
            }
        }
    }

    fn apply_event_list(&mut self, _: &GlobalStatic, _: &mut GlobalDynamic, error: Errors, _: &[Event]) -> (Errors, Vec<Event>) {
        (error, Vec::new())
    }

    fn stabilize(&mut self, _: &GlobalStatic, _: &mut GlobalDynamic, error: Errors) -> Errors {
        error
    }

    fn export(&mut self, _: &GlobalStatic, _: &mut GlobalDynamic, error: Errors, kasa_state: State) -> (Errors, State) {
        (error, kasa_state)
    }

    fn print(&mut self, _: &GlobalStatic, _: &mut GlobalDynamic, error: Errors, _: Option<&DeadRulesFn>, _: &Logger) -> Errors {
        error
    }

    fn maybe_reachable(
        &mut self,
        _: &GlobalStatic,
        _: &mut GlobalDynamic,
        error: Errors,
        _: PatternMatchingFlag,
        _: &Mixture,
        precondition: Precondition,
    ) -> (Errors, Option<Precondition>) {
        (error, Some(precondition))
    }

    fn get_dead_rules(&self, _: &GlobalStatic, _: &GlobalDynamic) -> DeadRulesFn {
        dummy_dead_rules()
    }

    fn get_side_effects(&self, _: &GlobalStatic, _: &GlobalDynamic) -> SideEffectsFn {
        let local = self.local.clone();
        Rc::new(move |parameters, error, r_id| match ok(NearlyInfImperatif::get(parameters, error, r_id, &local)) {
            (error, None) => warn(parameters, error, (FILE, 215), "", Exn::Exit, None),
            (error, Some(b)) => (error, Some(b)),
        })
    }

    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
}
