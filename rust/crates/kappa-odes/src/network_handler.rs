//! Port of core/odes/network_handler.ml.

use std::rc::Rc;

/// `('a, 'b) Network_handler.t` (instantiated at `int`, as KaDE uses it)
#[derive(Clone)]
pub struct T {
    pub int_of_obs: Rc<dyn Fn(i64) -> i64>,
    pub int_of_kappa_instance: Rc<dyn Fn(i64) -> i64>,
    pub int_of_token_id: Rc<dyn Fn(i64) -> i64>,
}

impl std::fmt::Debug for T {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Network_handler.t")
    }
}

impl T {
    /// The identity handler (`Odes.handler_init`)
    pub fn identity() -> T {
        T { int_of_obs: Rc::new(|i| i), int_of_kappa_instance: Rc::new(|i| i), int_of_token_id: Rc::new(|i| i) }
    }
}
