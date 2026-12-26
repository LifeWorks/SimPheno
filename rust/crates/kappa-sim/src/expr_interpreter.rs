//! Port of `Expr_interpreter` (core/simulation/expr_interpreter.ml).
//!
//! OCaml uses an explicit continuation stack; the evaluation order it
//! implies is reproduced: binary operands left then right, the condition of
//! `IF` before the chosen branch only, `&&`/`||` short-circuit, `get_mix`/
//! `get_alg`/`get_tok` called in that order (observable through errors such
//! as `Division_by_zero`). `[Tsim]`'s `CPUTIME` is `Sys.time ()` (process
//! user + system time), not reproducible by nature.

use crate::counter::Counter;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::nbr::{Nbr, NbrError};
use kappa_ds::operator::{BinBoolOp, StateAlgOp};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::pattern::Id;
use kappa_terms::primitives::{PAlgExpr, PBoolExpr};

/// The callbacks of `value_alg`/`value_bool`.
pub struct Getters<'a> {
    /// `get_alg i`: the expression of variable `i`
    pub get_alg: &'a dyn Fn(usize) -> KResult<PAlgExpr>,
    /// `get_mix [interp1; ...; interpn]`
    pub get_mix: &'a dyn Fn(&[Vec<Id>]) -> KResult<Nbr>,
    /// `get_tok i`
    pub get_tok: &'a dyn Fn(usize) -> KResult<Nbr>,
}

/// `Nbr` errors as the OCaml exceptions.
pub fn nbr_error(e: NbrError) -> KappaError {
    match e {
        NbrError::DivisionByZero => KappaError::Exn("Division_by_zero".into()),
        NbrError::InvalidArgument(s) => KappaError::InvalidArgument(s.into()),
        NbrError::Failure(s) => KappaError::Failure(s.into()),
    }
}

/// `Sys.time ()`
pub fn sys_time() -> f64 {
    #[cfg(not(unix))]
    return ocaml_compat::sys::process_time();
    // SAFETY: getrusage only writes into the zeroed struct we pass.
    #[cfg(unix)]
    unsafe {
        let mut ru: libc::rusage = std::mem::zeroed();
        if libc::getrusage(libc::RUSAGE_SELF, &mut ru) != 0 {
            return 0.;
        }
        let t = |tv: libc::timeval| tv.tv_sec as f64 + tv.tv_usec as f64 / 1e6;
        t(ru.ru_utime) + t(ru.ru_stime)
    }
}

fn value_state_alg_op(counter: &Counter, time: Option<f64>, op: StateAlgOp) -> Nbr {
    let time = time.unwrap_or_else(|| counter.current_time());
    match op {
        StateAlgOp::CpuTime => Nbr::F(sys_time()),
        StateAlgOp::TimeVar => Nbr::F(time),
        StateAlgOp::EventVar => Nbr::I(counter.current_event()),
        StateAlgOp::NullEventVar => Nbr::I(counter.nb_null_event()),
        StateAlgOp::EmaxVar => match counter.max_events() {
            Some(n) => Nbr::I(n),
            None => Nbr::F(f64::INFINITY),
        },
        StateAlgOp::TmaxVar => match counter.max_time() {
            Some(t) => Nbr::F(t),
            None => Nbr::F(f64::INFINITY),
        },
    }
}

fn exec_alg(counter: &Counter, time: Option<f64>, g: &Getters<'_>, alg: &PAlgExpr) -> KResult<Nbr> {
    match alg {
        AlgExpr::BinAlgOp(op, a, b) => {
            let n1 = exec_alg(counter, time, g, &a.0)?;
            let n2 = exec_alg(counter, time, g, &b.0)?;
            Nbr::of_bin_alg_op(*op, n1, n2).map_err(nbr_error)
        }
        AlgExpr::UnAlgOp(op, a) => {
            let n = exec_alg(counter, time, g, &a.0)?;
            Nbr::of_un_alg_op(*op, n).map_err(nbr_error)
        }
        AlgExpr::StateAlgOp(op) => Ok(value_state_alg_op(counter, time, *op)),
        AlgExpr::AlgVar(i) => {
            let e = (g.get_alg)(*i)?;
            exec_alg(counter, time, g, &e)
        }
        AlgExpr::KappaInstance(ccs) => (g.get_mix)(ccs),
        AlgExpr::TokenId(i) => (g.get_tok)(*i),
        AlgExpr::Const(n) => Ok(*n),
        AlgExpr::If(cond, yes, no) => {
            if exec_bool(counter, time, g, &cond.0)? {
                exec_alg(counter, time, g, &yes.0)
            } else {
                exec_alg(counter, time, g, &no.0)
            }
        }
        AlgExpr::DiffToken(..) | AlgExpr::DiffKappaInstance(..) => {
            Err(KappaError::internal("Cannot evalutate derivatives in expression", &Loc::dummy()))
        }
    }
}

fn exec_bool(counter: &Counter, time: Option<f64>, g: &Getters<'_>, expr: &PBoolExpr) -> KResult<bool> {
    match expr {
        BoolExpr::True => Ok(true),
        BoolExpr::False => Ok(false),
        BoolExpr::UnBoolOp(_, a) => Ok(!exec_bool(counter, time, g, &a.0)?),
        BoolExpr::BinBoolOp(op, a, b) => {
            let n = exec_bool(counter, time, g, &a.0)?;
            match op {
                BinBoolOp::Or if n => Ok(true),
                BinBoolOp::And if !n => Ok(false),
                _ => exec_bool(counter, time, g, &b.0),
            }
        }
        BoolExpr::CompareOp(op, a, b) => {
            let n1 = exec_alg(counter, time, g, &a.0)?;
            let n2 = exec_alg(counter, time, g, &b.0)?;
            Ok(Nbr::of_compare_op(*op, n1, n2))
        }
    }
}

/// `value_alg counter ?time ~get_alg ~get_mix ~get_tok alg`
pub fn value_alg(counter: &Counter, time: Option<f64>, g: &Getters<'_>, alg: &PAlgExpr) -> KResult<Nbr> {
    exec_alg(counter, time, g, alg)
}

/// `value_bool counter ?time ~get_alg ~get_mix ~get_tok expr`
pub fn value_bool(counter: &Counter, time: Option<f64>, g: &Getters<'_>, expr: &PBoolExpr) -> KResult<bool> {
    exec_bool(counter, time, g, expr)
}
