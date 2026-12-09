//! Port of `core/simulation` (Phase 4a): the instance store (`Roots`,
//! `Instances`), the simulation progress keeper (`Counter`) and the
//! algebraic expression interpreter (`Expr_interpreter`).
//! `Generic_rule_interpreter` and `State_interpreter` build on these (4b).

pub mod counter;
pub mod expr_interpreter;
pub mod instances;
pub mod roots;
