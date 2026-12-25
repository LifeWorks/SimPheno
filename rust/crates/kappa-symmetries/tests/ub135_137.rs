//! Regressions of the fixed upstream bugs UB-135 (`Affine_combinations`
//! `minus`) and UB-137 (KaDE's `print_binding_type_symbol`)
//! (docs/rust-rewrite/UPSTREAM_BUGS.md). Rust only: the differential tests
//! against the patched OCaml are oracle_symmetries.rs and the KaSa / KaDE
//! gates (models dev/oracle/kasa_cli_models/ub135.ka, ub137.ka).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::loc::Loc;
use kappa_ds::operator::{BinAlgOp, UnAlgOp};
use kappa_params::symbol_table::SYMBOL_TABLE_V4;
use kappa_symmetries::affine_combinations::{linearise, minus, sum, AffCombination, Expr};
use kappa_symmetries::fractions::Fraction;
use kappa_symmetries::kade_backend::utils::print_binding_type_symbol;
use kappa_terms::alg_expr::AlgExpr;
use ocaml_compat::format::asprint;

type E = (Expr, Loc);

fn var(i: usize) -> E {
    (AlgExpr::AlgVar(i), Loc::dummy())
}

fn bin(op: BinAlgOp, a: E, b: E) -> E {
    (AlgExpr::BinAlgOp(op, Box::new(a), Box::new(b)), Loc::dummy())
}

fn coefs(a: &AffCombination) -> Vec<(i64, i64)> {
    a.linear.values().map(|f| (f.num, f.den)).collect()
}

/// UB-135: `k - a` is `{k: 1, a: -1}` (the unpatched OCaml: `{k: 1, a: 1}`,
/// the term only the second operand has kept its coefficient), so the
/// rates `k - a` and `k + a` differ
#[test]
fn ub135_minus_negates_the_terms_of_the_second_operand() {
    let k_minus_a = linearise(&bin(BinAlgOp::Minus, var(0), var(1))).unwrap();
    let k_plus_a = linearise(&bin(BinAlgOp::Sum, var(0), var(1))).unwrap();
    let k_plus_minus_a = linearise(&bin(BinAlgOp::Sum, var(0), (AlgExpr::UnAlgOp(UnAlgOp::UMinus, Box::new(var(1))), Loc::dummy()))).unwrap();
    assert_eq!(coefs(&k_minus_a), vec![(1, 1), (-1, 1)]);
    assert_eq!(coefs(&k_plus_a), vec![(1, 1), (1, 1)]);
    assert_eq!(k_minus_a, k_plus_minus_a);
    assert_ne!(k_minus_a, k_plus_a);
    // the library functions: `minus(atom k, atom a)`, `sum` unchanged
    let k = linearise(&var(0)).unwrap();
    let a = linearise(&var(1)).unwrap();
    assert_eq!(minus(&k, &a).unwrap(), k_minus_a);
    assert_eq!(sum(&k, &a).unwrap(), k_plus_a);
    // `a - a` and `0 - a`
    let zero = minus(&a, &a).unwrap();
    assert!(zero.linear.is_empty() && zero.affine == Fraction::ZERO);
    let neg = linearise(&bin(BinAlgOp::Minus, (AlgExpr::Const(kappa_ds::nbr::Nbr::I(0)), Loc::dummy()), var(1))).unwrap();
    assert_eq!(coefs(&neg), vec![(-1, 1)]);
}

/// UB-137: a binding type `x[y.B]` prints the agent type `a` after the
/// port `p` of `a` (the unpatched OCaml printed the agent whose id is the
/// port id: another name, or `Invalid_argument "index out of bounds"`)
#[test]
fn ub137_binding_type_prints_the_agent_type() {
    let agents = ["A", "B"];
    let sites: [&[&str]; 2] = [&["x"], &["a", "b", "c", "y"]];
    let st = &SYMBOL_TABLE_V4;
    let pr_port = |f: &mut ocaml_compat::format::Formatter, a: usize, p: usize| {
        f.print_string(sites[a][p]);
        Ok(())
    };
    let pr_type = |f: &mut ocaml_compat::format::Formatter, a: usize| {
        f.print_string(*agents.get(a).ok_or_else(kappa_ds::error::KappaError::index_out_of_bounds)?);
        Ok(())
    };
    let mut res = Ok(());
    let out = asprint(|f| res = print_binding_type_symbol(st, &pr_port, &pr_type, 3, f, 1));
    res.unwrap();
    assert_eq!(String::from_utf8(out).unwrap(), format!("{}y{}B", st.bound, st.btype_sep));
}
