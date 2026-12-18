//! The default methods shared by the domains that ignore most operations
//! (a helper for the ports of the small domains; not an OCaml module).

/// implements the `Domain` methods that only return their inputs (as the
/// OCaml `let f _static dynamic error ... = error, dynamic, ...` bodies),
/// for the method names given
#[macro_export]
macro_rules! trivial_domain_methods {
    (complete_wake_up_relation) => {
        fn complete_wake_up_relation(
            &self,
            _: &$crate::analyzer_headers::GlobalStatic,
            error: kappa_params::exception_without_parameter::Errors,
            wake_up: $crate::common_static::SiteToRulesTmp,
        ) -> (kappa_params::exception_without_parameter::Errors, $crate::common_static::SiteToRulesTmp) {
            (error, wake_up)
        }
    };
    (add_initial_state) => {
        fn add_initial_state(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: &$crate::analyzer_headers::InitialState,
        ) -> (kappa_params::exception_without_parameter::Errors, Vec<$crate::communication::Event>) {
            (error, Vec::new())
        }
    };
    (is_enabled) => {
        fn is_enabled(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: kappa_kasa::frontend::ckappa_sig::CRuleId,
            precondition: $crate::communication::Precondition,
        ) -> (kappa_params::exception_without_parameter::Errors, Option<$crate::communication::Precondition>) {
            (error, Some(precondition))
        }
    };
    (maybe_reachable) => {
        fn maybe_reachable(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: $crate::analyzer_headers::PatternMatchingFlag,
            _: &kappa_kasa::frontend::cckappa_sig::Mixture,
            precondition: $crate::communication::Precondition,
        ) -> (kappa_params::exception_without_parameter::Errors, Option<$crate::communication::Precondition>) {
            (error, Some(precondition))
        }
    };
    (apply_rule) => {
        fn apply_rule(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: kappa_kasa::frontend::ckappa_sig::CRuleId,
            precondition: $crate::communication::Precondition,
        ) -> (
            kappa_params::exception_without_parameter::Errors,
            ($crate::communication::Precondition, Vec<$crate::communication::Event>),
        ) {
            (error, (precondition, Vec::new()))
        }
    };
    (apply_one_side_effect) => {
        fn apply_one_side_effect(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: kappa_kasa::frontend::ckappa_sig::CRuleId,
            _: ($crate::analyzer_domain_sig::SideEffectSource, $crate::analyzer_domain_sig::SideEffectTarget),
            precondition: $crate::communication::Precondition,
        ) -> (
            kappa_params::exception_without_parameter::Errors,
            ($crate::communication::Precondition, Vec<$crate::communication::Event>),
        ) {
            (error, (precondition, Vec::new()))
        }
    };
    (apply_event_list) => {
        fn apply_event_list(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: &[$crate::communication::Event],
        ) -> (kappa_params::exception_without_parameter::Errors, Vec<$crate::communication::Event>) {
            (error, Vec::new())
        }
    };
    (stabilize) => {
        fn stabilize(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
        ) -> kappa_params::exception_without_parameter::Errors {
            error
        }
    };
    (export) => {
        fn export(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            kasa_state: kappa_kasa::remanent_state::State,
        ) -> (kappa_params::exception_without_parameter::Errors, kappa_kasa::remanent_state::State) {
            (error, kasa_state)
        }
    };
    (print) => {
        fn print(
            &mut self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &mut $crate::analyzer_headers::GlobalDynamic,
            error: kappa_params::exception_without_parameter::Errors,
            _: Option<&$crate::analyzer_domain_sig::DeadRulesFn>,
            _: &kappa_logging::loggers::Logger,
        ) -> kappa_params::exception_without_parameter::Errors {
            error
        }
    };
    (get_dead_rules) => {
        fn get_dead_rules(
            &self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &$crate::analyzer_headers::GlobalDynamic,
        ) -> $crate::analyzer_domain_sig::DeadRulesFn {
            $crate::analyzer_domain_sig::dummy_dead_rules()
        }
    };
    (get_side_effects) => {
        fn get_side_effects(
            &self,
            _: &$crate::analyzer_headers::GlobalStatic,
            _: &$crate::analyzer_headers::GlobalDynamic,
        ) -> $crate::analyzer_domain_sig::SideEffectsFn {
            $crate::analyzer_domain_sig::dummy_side_effects()
        }
    };
    (as_any) => {
        fn as_any(&self) -> &dyn std::any::Any {
            self
        }
    };
    ($($m:ident),+ $(,)?) => {
        $($crate::trivial_domain_methods!($m);)+
    };
}
