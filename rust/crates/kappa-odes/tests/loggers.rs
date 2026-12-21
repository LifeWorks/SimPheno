//! Unit tests of kappa-odes (expected texts taken from OCaml KaDE outputs:
//! tests/integration/kade/*/output/*.ref and runs/9/L probes).

#![allow(clippy::panic)]
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, UnAlgOp};
use kappa_logging::channel::Fmt;
use kappa_logging::loggers::{self, Encoding};
use kappa_odes::alg_expr_extra::{self as ae};
use kappa_odes::network_handler::T as Handler;
use kappa_odes::ode_loggers::{self as ol};
use kappa_odes::ode_loggers_sig::{self as sig, Variable as V};
use kappa_odes::sbml_backend;
use kappa_odes::{Count, Expr};
use kappa_params::remanent_parameters_sig::RateConvention;
use kappa_terms::alg_expr::AlgExpr;

fn var(i: i64) -> Expr {
    (AlgExpr::AlgVar(i), Loc::dummy())
}
fn int(i: i64) -> Expr {
    ae::int(i)
}

fn logger(enc: Encoding) -> (sig::T, Fmt) {
    let fmt = Fmt::buffer();
    let l = loggers::open_logger_from_formatter(Some(enc), &fmt);
    (sig::extend_logger(" ", l), fmt)
}

fn text(t: &sig::T, fmt: &Fmt) -> String {
    sig::flush_logger(t);
    String::from_utf8_lossy(&fmt.contents()).into_owned()
}

/// UB-142: `Alg_expr_extra.simplify` rewrites wrongly
#[test]
fn ub142_simplify_bugs() -> kappa_ds::error::KResult<()> {
    // (6*k)/3 -> (3/6)*k -> 0*k -> 0
    let e = ae::div(ae::mult(int(6), var(1)), int(3));
    assert!(matches!(ae::simplify(e)?.0, AlgExpr::Const(Nbr::I(0))));
    // k/(1/3) -> k/(1*3)
    let e: Expr = ae::div(var(1), ae::div(int(1), int(3)));
    match ae::simplify(e)?.0 {
        AlgExpr::BinAlgOp(BinAlgOp::Div, a, b) => {
            assert!(matches!(a.0, AlgExpr::AlgVar(1)));
            assert!(matches!(b.0, AlgExpr::Const(Nbr::I(3))));
        }
        _ => panic!("not a division"),
    }
    // k mod 1 -> k ; sin 1 -> 0 ; tan 1 -> 0
    let e: Expr = (AlgExpr::BinAlgOp(BinAlgOp::Modulo, Box::new(var(1)), Box::new(int(1))), Loc::dummy());
    assert!(matches!(ae::simplify(e)?.0, AlgExpr::AlgVar(1)));
    let e: Expr = (AlgExpr::UnAlgOp(UnAlgOp::Sinus, Box::new(int(1))), Loc::dummy());
    assert!(matches!(ae::simplify(e)?.0, AlgExpr::Const(Nbr::I(0))));
    let e: Expr = (AlgExpr::UnAlgOp(UnAlgOp::Tan, Box::new(int(1))), Loc::dummy());
    assert!(matches!(ae::simplify(e)?.0, AlgExpr::Const(Nbr::I(0))));
    // (2*k)/0: OCaml raises Division_by_zero (Nbr.rem 2 0)
    let e = ae::div(ae::mult(int(2), var(1)), int(0));
    assert!(ae::simplify(e).is_err());
    Ok(())
}

/// Octave printing of the probe model (runs/9/L/ub1, OCaml KaDE 2026-12-19)
#[test]
fn octave_associate() -> kappa_ds::error::KResult<()> {
    let (t, fmt) = logger(Encoding::Octave);
    let err = loggers::dummy_txt_logger();
    let h = Handler::identity();
    let sov = |i: i64| format!("var({i})");
    ol::associate(false, None, Some("b"), &sov, &t, &t, &err, V::Expr(3), &ae::div(var(1), ae::div(int(1), int(3))), &h)?;
    ol::associate(false, None, Some("a"), &sov, &t, &t, &err, V::Expr(2), &ae::div(ae::mult(int(6), var(1)), int(3)), &h)?;
    assert_eq!(text(&t, &fmt), "var(3)=var(1)/3; % b\nvar(2)=0; % a\n");
    Ok(())
}

/// SBML preamble: OCaml draws the unit meta ids right to left
/// (tests/integration/kade/abc/output/network.xml.ref: CMD2 mole, CMD1 litre)
#[test]
fn sbml_preamble_meta_ids() -> kappa_ds::error::KResult<()> {
    let (t, fmt) = logger(Encoding::Sbml);
    ol::print_ode_preamble(
        &t,
        &|_| Ok(()),
        false,
        Count::Embeddings,
        RateConvention::DivideByNbrOfAutosInLhs,
        Some(RateConvention::DivideByNbrOfAutosInLhs),
        None,
        &[],
    )?;
    let s = text(&t, &fmt);
    assert!(s.contains("<unit metaid=\"CMD2\"  kind=\"mole\"/>\n"), "{s}");
    assert!(s.contains("<unit metaid=\"CMD1\" kind=\"litre\"/>\n"), "{s}");
    assert_eq!(sbml_backend::meta_id_of_logger(&t), "CMD3");
    Ok(())
}

#[test]
fn string_in_comment() -> kappa_ds::error::KResult<()> {
    assert_eq!(sbml_backend::string_in_comment("a---b'c")?, "a  -b c");
    assert!(sbml_backend::string_in_comment("").is_err());
    Ok(())
}

#[test]
fn ode_file_names() {
    assert_eq!(sig::get_ode(Encoding::Dotnet), "network.net");
    sig::set_ode(Encoding::Json, "x");
    assert_eq!(sig::get_ode(Encoding::Json), "");
    sig::set_ode(Encoding::Maple, "m.mws");
    assert_eq!(sig::get_ode(Encoding::Maple), "m.mws");
}

/// `simplify_ref` (borrowed, no rebuild of unchanged subtrees; Phase 9
/// perf) gives the result and the error of `simplify` on random trees,
/// derivatives included (constants 0, 1, 2, 3, 4, 6 and 0.5 so that every
/// rewrite rule fires); and the fused `simplify_diff_*` give `simplify` of
/// `diff_*` (results and errors).
#[test]
fn simplify_ref_matches_simplify() {
    use kappa_ds::operator::CompareOp;
    use kappa_terms::alg_expr::BoolExpr;
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }
    const BINS: [BinAlgOp; 8] =
        [BinAlgOp::Mult, BinAlgOp::Sum, BinAlgOp::Div, BinAlgOp::Minus, BinAlgOp::Pow, BinAlgOp::Modulo, BinAlgOp::Min, BinAlgOp::Max];
    const UNS: [UnAlgOp; 8] =
        [UnAlgOp::Log, UnAlgOp::Sqrt, UnAlgOp::Exp, UnAlgOp::Sinus, UnAlgOp::Cosinus, UnAlgOp::Tan, UnAlgOp::Int, UnAlgOp::UMinus];
    fn gen(r: &mut Rng, depth: u32) -> Expr {
        let k = if depth == 0 { r.next(4) } else { r.next(10) };
        let e = match k {
            0 => AlgExpr::Const(match r.next(7) {
                6 => Nbr::F(0.5),
                i => Nbr::I([0, 1, 2, 3, 4, 6][i as usize]),
            }),
            1 => AlgExpr::KappaInstance(r.next(3) as i64),
            2 => AlgExpr::AlgVar(r.next(3) as i64),
            3 => match r.next(3) {
                0 => AlgExpr::StateAlgOp(kappa_ds::operator::StateAlgOp::TimeVar),
                _ => AlgExpr::TokenId(r.next(2) as i64),
            },
            4..=7 => {
                let op = BINS[r.next(8) as usize];
                AlgExpr::BinAlgOp(op, Box::new(gen(r, depth - 1)), Box::new(gen(r, depth - 1)))
            }
            8 => AlgExpr::UnAlgOp(UNS[r.next(8) as usize], Box::new(gen(r, depth - 1))),
            _ => AlgExpr::If(
                Box::new((
                    BoolExpr::CompareOp(CompareOp::Smaller, Box::new(gen(r, depth - 1)), Box::new(gen(r, depth - 1))),
                    Loc::dummy(),
                )),
                Box::new(gen(r, depth - 1)),
                Box::new(gen(r, depth - 1)),
            ),
        };
        (e, Loc::dummy())
    }
    let mut r = Rng(42);
    let mut changed = 0;
    for i in 0..200_000 {
        let e = gen(&mut r, 1 + (i % 5) as u32);
        let e = match i % 3 {
            0 => e,
            1 => match ae::diff_mixture(Some(&2), &e, &(r.next(3) as i64)) {
                Ok(d) => d,
                Err(_) => continue,
            },
            _ => match ae::diff_token(&e, &(r.next(2) as i64)) {
                Ok(d) => d,
                Err(_) => continue,
            },
        };
        if i % 2 == 0 {
            // fused `simplify (diff ...)`, with and without a time variable
            let m = r.next(3) as i64;
            let tv = if i % 4 == 0 { None } else { Some(2) };
            let plain = ae::diff_mixture(tv.as_ref(), &e, &m).and_then(ae::simplify);
            let memo = ae::DiffMemo::default();
            let fused = ae::simplify_diff_mixture(&memo, tv.as_ref(), &e, &m);
            // the memo is shared by the derivatives of one expression
            let m2 = (m + 1) % 3;
            let plain2 = ae::diff_mixture(tv.as_ref(), &e, &m2).and_then(ae::simplify);
            let fused2 = ae::simplify_diff_mixture(&memo, tv.as_ref(), &e, &m2);
            assert_eq!(format!("{plain2:?}"), format!("{fused2:?}"), "diff_mixture (memo) case {i}: {e:?}");
            assert_eq!(format!("{plain:?}"), format!("{fused:?}"), "diff_mixture case {i}: {e:?}");
            let t = r.next(2) as i64;
            let plain = ae::diff_token(&e, &t).and_then(ae::simplify);
            let fused = ae::simplify_diff_token(&memo, &e, &t);
            assert_eq!(format!("{plain:?}"), format!("{fused:?}"), "diff_token case {i}: {e:?}");
        }
        let owned = ae::simplify(e.clone());
        let borrowed = ae::simplify_ref(&e).map(|o| {
            if o.is_some() {
                changed += 1;
            }
            o.unwrap_or_else(|| e.clone())
        });
        assert_eq!(format!("{owned:?}"), format!("{borrowed:?}"), "case {i}: {e:?}");
    }
    assert!(changed > 1000);
}
