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

/// UB-142 (fixed in Rust; OCaml rewrites `(6*k)/3` to `(3/6)*k = 0`,
/// `k/(1/3)` to `k/3`, `k mod 1` to `k`, `sin 1` and `tan 1` to `0`, and
/// raises `Division_by_zero` on `(2*k)/0`)
#[test]
fn ub142_simplify_fixed() -> kappa_ds::error::KResult<()> {
    let is_mult = |e: &Expr, c: i64, v: i64| match &e.0 {
        AlgExpr::BinAlgOp(BinAlgOp::Mult, a, b) => {
            matches!(a.0, AlgExpr::Const(Nbr::I(x)) if x == c)
                && matches!(b.0, AlgExpr::AlgVar(i) if i == v)
        }
        _ => false,
    };
    // (6*k)/3 -> 2*k ; (k*6)/3 -> 2*k
    let e = ae::simplify(ae::div(ae::mult(int(6), var(1)), int(3)))?;
    assert!(is_mult(&e, 2, 1), "{e:?}");
    let e = ae::simplify(ae::div(ae::mult(var(1), int(6)), int(3)))?;
    assert!(is_mult(&e, 2, 1), "{e:?}");
    // (2*k)/0 is left alone (no Division_by_zero)
    let e = ae::simplify(ae::div(ae::mult(int(2), var(1)), int(0)))?;
    assert!(matches!(&e.0, AlgExpr::BinAlgOp(BinAlgOp::Div, _, b) if matches!(b.0, AlgExpr::Const(Nbr::I(0)))), "{e:?}");
    // k/(1/3) -> (k*3)/1 -> k*3 ; (2*k)/(1/3) -> 6*k ; k/(1/0) unchanged
    let e: Expr = ae::simplify(ae::div(var(1), ae::div(int(1), int(3))))?;
    match &e.0 {
        AlgExpr::BinAlgOp(BinAlgOp::Mult, a, b) => {
            assert!(matches!(a.0, AlgExpr::AlgVar(1)));
            assert!(matches!(b.0, AlgExpr::Const(Nbr::I(3))));
        }
        _ => panic!("not a product: {e:?}"),
    }
    let e = ae::simplify(ae::div(ae::mult(int(2), var(1)), ae::div(int(1), int(3))))?;
    assert!(is_mult(&e, 6, 1), "{e:?}");
    let e = ae::simplify(ae::div(var(1), ae::div(int(1), int(0))))?;
    assert!(matches!(&e.0, AlgExpr::BinAlgOp(BinAlgOp::Div, a, b)
        if matches!(a.0, AlgExpr::AlgVar(1)) && matches!(b.0, AlgExpr::BinAlgOp(BinAlgOp::Div, _, _))), "{e:?}");
    // k mod 1 is not rewritten
    let e: Expr = (AlgExpr::BinAlgOp(BinAlgOp::Modulo, Box::new(var(1)), Box::new(int(1))), Loc::dummy());
    assert!(matches!(ae::simplify(e)?.0, AlgExpr::BinAlgOp(BinAlgOp::Modulo, _, _)));
    // sin 1, tan 1 kept; sin 0 = tan 0 = 0
    for op in [UnAlgOp::Sinus, UnAlgOp::Tan] {
        let e: Expr = (AlgExpr::UnAlgOp(op, Box::new(int(1))), Loc::dummy());
        assert!(matches!(ae::simplify(e)?.0, AlgExpr::UnAlgOp(_, _)));
        let e: Expr = (AlgExpr::UnAlgOp(op, Box::new(int(0))), Loc::dummy());
        assert!(matches!(ae::simplify(e)?.0, AlgExpr::Const(Nbr::I(0))));
    }
    Ok(())
}

/// UB-142: `simplify` keeps the value of the expression. Random trees over
/// variables, the constants 0, 1, 2, 3, 4, 6, 0.5 and the arithmetic
/// operators are evaluated in real arithmetic (as the ODE backends do)
/// before and after `simplify` on random valuations of the variables.
/// The unfixed (OCaml) `simplify` fails this test.
#[test]
fn ub142_simplify_keeps_values() {
    struct Rng(u64);
    impl Rng {
        fn next(&mut self, n: u64) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (self.0 >> 33) % n
        }
    }
    const BINS: [BinAlgOp; 8] =
        [BinAlgOp::Mult, BinAlgOp::Sum, BinAlgOp::Div, BinAlgOp::Minus, BinAlgOp::Pow, BinAlgOp::Modulo, BinAlgOp::Min, BinAlgOp::Max];
    const UNS: [UnAlgOp; 7] =
        [UnAlgOp::Log, UnAlgOp::Sqrt, UnAlgOp::Exp, UnAlgOp::Sinus, UnAlgOp::Cosinus, UnAlgOp::Tan, UnAlgOp::UMinus];
    fn gen(r: &mut Rng, depth: u32) -> Expr {
        let k = if depth == 0 { r.next(2) } else { r.next(6) };
        let e = match k {
            0 => AlgExpr::Const(match r.next(7) {
                6 => Nbr::F(0.5),
                i => Nbr::I([0, 1, 2, 3, 4, 6][i as usize]),
            }),
            1 => AlgExpr::AlgVar(r.next(3) as i64),
            2..=4 => {
                let op = BINS[r.next(8) as usize];
                AlgExpr::BinAlgOp(op, Box::new(gen(r, depth - 1)), Box::new(gen(r, depth - 1)))
            }
            _ => AlgExpr::UnAlgOp(UNS[r.next(7) as usize], Box::new(gen(r, depth - 1))),
        };
        (e, Loc::dummy())
    }
    // `big`: the largest magnitude of a subterm (rounding after a
    // reassociation is only small relative to it)
    fn eval(e: &Expr, v: &[f64; 3], big: &mut f64) -> f64 {
        let x = match &e.0 {
            AlgExpr::Const(Nbr::F(x)) => *x,
            AlgExpr::Const(n) => n.to_int() as f64,
            AlgExpr::AlgVar(i) => v[*i as usize],
            AlgExpr::BinAlgOp(op, a, b) => {
                let (x, y) = (eval(a, v, big), eval(b, v, big));
                match op {
                    BinAlgOp::Mult => x * y,
                    BinAlgOp::Sum => x + y,
                    BinAlgOp::Div => x / y,
                    BinAlgOp::Minus => x - y,
                    BinAlgOp::Pow => x.powf(y),
                    BinAlgOp::Modulo => x - (x / y).floor() * y,
                    _ if x.is_nan() || y.is_nan() => f64::NAN,
                    BinAlgOp::Min => x.min(y),
                    BinAlgOp::Max => x.max(y),
                }
            }
            AlgExpr::UnAlgOp(op, a) => {
                let x = eval(a, v, big);
                match op {
                    UnAlgOp::Log => x.ln(),
                    UnAlgOp::Sqrt => x.sqrt(),
                    UnAlgOp::Exp => x.exp(),
                    UnAlgOp::Sinus => x.sin(),
                    UnAlgOp::Cosinus => x.cos(),
                    UnAlgOp::Tan => x.tan(),
                    UnAlgOp::UMinus => -x,
                    UnAlgOp::Int => x.trunc(),
                }
            }
            _ => panic!("unexpected node {e:?}"),
        };
        *big = if x.is_nan() { f64::INFINITY } else { big.max(x.abs()) };
        x
    }
    let mut r = Rng(142);
    let mut checked = 0;
    for i in 0..100_000 {
        let e = gen(&mut r, 1 + (i % 4) as u32);
        let Ok(s) = ae::simplify(e.clone()) else { continue };
        for _ in 0..3 {
            let v = [0.25 + r.next(1000) as f64 / 100.0, 0.25 + r.next(1000) as f64 / 100.0, 0.25 + r.next(1000) as f64 / 100.0];
            let mut big = 0.0;
            let (x, y) = (eval(&e, &v, &mut big), eval(&s, &v, &mut big));
            if !big.is_finite() || big > 1e6 {
                continue;
            }
            checked += 1;
            assert!((x - y).abs() <= 1e-9 * big.max(1.0), "case {i}: {x} vs {y}\n{e:?}\n{s:?}");
        }
    }
    assert!(checked > 50_000, "{checked}");
}

/// Octave printing of the probe model (runs/9/L/ub1; UB-142 fixed: OCaml
/// KaDE prints `var(3)=var(1)/3` and `var(2)=0`)
#[test]
fn octave_associate() -> kappa_ds::error::KResult<()> {
    let (t, fmt) = logger(Encoding::Octave);
    let err = loggers::dummy_txt_logger();
    let h = Handler::identity();
    let sov = |i: i64| format!("var({i})");
    ol::associate(false, None, Some("b"), &sov, &t, &t, &err, V::Expr(3), &ae::div(var(1), ae::div(int(1), int(3))), &h)?;
    ol::associate(false, None, Some("a"), &sov, &t, &t, &err, V::Expr(2), &ae::div(ae::mult(int(6), var(1)), int(3)), &h)?;
    assert_eq!(text(&t, &fmt), "var(3)=var(1)*3; % b\nvar(2)=2*var(1); % a\n");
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

/// UB-148 (fixed in Rust; OCaml `Lin_comb.of_expr` scales `x / c` by the
/// integer reciprocal `1 / c`, i.e. 0 for an integer `|c| >= 2`, so the
/// DOTNET group of `|A()| / 2` is empty): each coefficient is divided,
/// with an integer result when the division is exact.
#[test]
fn ub148_lin_comb_div_by_int() -> kappa_ds::error::KResult<()> {
    use kappa_odes::lin_comb::{self, Var};
    let inst = |m: i64| -> Expr { (AlgExpr::KappaInstance(m), Loc::dummy()) };
    let flt = |f: f64| -> Expr { (AlgExpr::Const(Nbr::F(f)), Loc::dummy()) };
    let add = |a: Expr, b: Expr| -> Expr { (AlgExpr::BinAlgOp(BinAlgOp::Sum, Box::new(a), Box::new(b)), Loc::dummy()) };
    let env = |_: i64| -> Option<Expr> { None };
    let lin = |e: Expr| -> kappa_ds::error::KResult<Vec<(Var, String)>> {
        Ok(lin_comb::of_expr(&env, &e)?
            .unwrap_or_else(|| panic!("not linear: {e:?}"))
            .into_iter()
            .map(|(k, v)| (k, v.to_ocaml_string()))
            .collect())
    };
    let i = Var::Instances;
    let s = |x: &str| x.to_string();
    // x/2 -> 0.5*x (OCaml: empty)
    assert_eq!(lin(ae::div(inst(1), int(2)))?, vec![(i(1), s("0.5"))]);
    // (3*x)/2 -> 1.5*x
    assert_eq!(lin(ae::div(ae::mult(int(3), inst(1)), int(2)))?, vec![(i(1), s("1.5"))]);
    // (x+y)/4 -> 0.25*x + 0.25*y
    assert_eq!(lin(ae::div(add(inst(1), inst(2)), int(4)))?, vec![(i(1), s("0.25")), (i(2), s("0.25"))]);
    // (4*x + 2*y)/2 -> 2*x + y (integers when exact)
    let e = ae::div(add(ae::mult(int(4), inst(1)), ae::mult(int(2), inst(2))), int(2));
    let l = lin_comb::of_expr(&env, &e)?.unwrap_or_default();
    assert!(matches!(l.get(&i(1)), Some(Nbr::I(2))) && matches!(l.get(&i(2)), Some(Nbr::I(1))), "{l:?}");
    // x/-1 -> -x ; x/1 -> x ; x/2.0 -> 0.5*x (unchanged by the fix)
    assert!(matches!(lin_comb::of_expr(&env, &ae::div(inst(1), int(-1)))?.unwrap_or_default().get(&i(1)), Some(Nbr::I(-1))));
    assert!(matches!(lin_comb::of_expr(&env, &ae::div(inst(1), int(1)))?.unwrap_or_default().get(&i(1)), Some(Nbr::I(1))));
    assert_eq!(lin(ae::div(inst(1), flt(2.0)))?, vec![(i(1), s("0.5"))]);
    // x/0 is not linear
    assert!(lin_comb::of_expr(&env, &ae::div(inst(1), int(0)))?.is_none());
    Ok(())
}
