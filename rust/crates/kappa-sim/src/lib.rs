//! Port of `core/simulation`: the instance store (`Roots`, `Instances`),
//! the simulation progress keeper (`Counter`), the algebraic expression
//! interpreter (`Expr_interpreter`) (Phase 4a), the rule interpreter
//! (`Generic_rule_interpreter`), the main loop and perturbations
//! (`State_interpreter`), the `KAPPA_LOCKSTEP` trace writer and a
//! from-scratch invariant checker (Phase 4b).

pub mod counter;
pub mod data;
pub mod expr_interpreter;
pub mod instances;
pub mod invariants;
pub mod lockstep;
pub mod model_print;
pub mod roots;
pub mod rule_interpreter;
pub mod state_interpreter;
pub mod trace;
