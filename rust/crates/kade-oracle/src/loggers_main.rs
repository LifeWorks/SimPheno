//! `kade-loggers-oracle`: the Rust twin of
//! dev/oracle/kade/oracle_kade_loggers.ml (request format and semantics
//! there; driver dev/oracle/kade_loggers_oracle.py).

use kappa_ds::error::KResult;
use kappa_ds::json::Json;
use kappa_ds::json_read;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, BinBoolOp, CompareOp, UnAlgOp};
use kappa_ds::operator_json::UnBoolOp;
use kappa_logging::channel::{Fmt, OutChannel};
use kappa_logging::loggers::{self, Encoding, Logger};
use kappa_odes::network_handler::T as Handler;
use kappa_odes::ode_loggers::{self as ol, Correct};
use kappa_odes::ode_loggers_sig::{self as sig, Side, Variable as V};
use kappa_odes::{lin_comb, sbml_backend as sb, Count, Expr};
use kappa_params::remanent_parameters_sig::RateConvention;
use kappa_terms::alg_expr;
use ocaml_compat::format::Formatter;
use ocaml_compat::stdio;
use std::collections::{BTreeMap, BTreeSet};
use std::io::BufRead;
use std::rc::Rc;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

/// a malformed request (the OCaml oracle's `Failure "oracle: ..."`)
#[derive(Debug)]
struct Bad(String);

type OR<T> = Result<T, Bad>;

fn bad<T>(s: impl Into<String>) -> OR<T> {
    Err(Bad(s.into()))
}

fn jl(j: &Json) -> OR<&Vec<Json>> {
    match j {
        Json::List(l) => Ok(l),
        _ => bad("oracle: list"),
    }
}

fn ji(j: &Json) -> OR<i64> {
    match j {
        Json::Int(i) => Ok(*i),
        _ => bad("oracle: int"),
    }
}

fn js(j: &Json) -> OR<String> {
    match j {
        Json::String(s) => Ok(s.clone()),
        _ => bad("oracle: string"),
    }
}

fn jb(j: &Json) -> OR<bool> {
    match j {
        Json::Bool(b) => Ok(*b),
        _ => bad("oracle: bool"),
    }
}

fn jf(j: &Json) -> OR<f64> {
    match j {
        Json::Float(f) => Ok(*f),
        Json::Int(i) => Ok(*i as f64),
        _ => bad("oracle: float"),
    }
}

fn opt<T>(j: &Json, f: impl Fn(&Json) -> OR<T>) -> OR<Option<T>> {
    match j {
        Json::Null => Ok(None),
        x => f(x).map(Some),
    }
}

fn member<'a>(j: &'a Json, k: &str) -> OR<&'a Json> {
    match j {
        Json::Assoc(l) => Ok(l.iter().find(|(a, _)| a == k).map(|(_, v)| v).unwrap_or(&Json::Null)),
        _ => bad("oracle: object"),
    }
}

fn encoding(s: &str) -> OR<Encoding> {
    Ok(match s {
        "Octave" => Encoding::Octave,
        "Matlab" => Encoding::Matlab,
        "Mathematica" => Encoding::Mathematica,
        "Maple" => Encoding::Maple,
        "SBML" => Encoding::Sbml,
        "DOTNET" => Encoding::Dotnet,
        "TXT" => Encoding::Txt,
        "Json" => Encoding::Json,
        "HTML" => Encoding::Html,
        "DOT" => Encoding::Dot,
        s => return bad(format!("oracle: encoding {s}")),
    })
}

fn enc_list(j: &Json) -> OR<Vec<Encoding>> {
    jl(j)?.iter().map(|x| encoding(&js(x)?)).collect()
}

fn var(j: &Json) -> OR<V> {
    let l = jl(j)?;
    let c = match l.first() {
        Some(x) => js(x)?,
        None => return bad("oracle: variable"),
    };
    let a: Vec<i64> = l[1..].iter().map(ji).collect::<OR<_>>()?;
    Ok(match (c.as_str(), a.as_slice()) {
        ("Expr", [i]) => V::Expr(*i),
        ("Init", [i]) => V::Init(*i),
        ("Initbis", [i]) => V::Initbis(*i),
        ("Concentration", [i]) => V::Concentration(*i),
        ("Deriv", [i]) => V::Deriv(*i),
        ("Obs", [i]) => V::Obs(*i),
        ("Jacobian", [i, j]) => V::Jacobian(*i, *j),
        ("Jacobian_var", [i, j]) => V::JacobianVar(*i, *j),
        ("Tinit", []) => V::Tinit,
        ("Tend", []) => V::Tend,
        ("InitialStep", []) => V::InitialStep,
        ("MaxStep", []) => V::MaxStep,
        ("RelTol", []) => V::RelTol,
        ("AbsTol", []) => V::AbsTol,
        ("Period_t_points", []) => V::PeriodTPoints,
        ("Rate", [i]) => V::Rate(*i),
        ("Rated", [i]) => V::Rated(*i),
        ("Rateun", [i]) => V::Rateun(*i),
        ("Rateund", [i]) => V::Rateund(*i),
        ("Stochiometric_coef", [i, j]) => V::StochiometricCoef(*i, *j),
        ("Jacobian_stochiometric_coef", [i, j, k]) => V::JacobianStochiometricCoef(*i, *j, *k),
        ("Jacobian_rate", [i, j]) => V::JacobianRate(*i, *j),
        ("Jacobian_rated", [i, j]) => V::JacobianRated(*i, *j),
        ("Jacobian_rateun", [i, j]) => V::JacobianRateun(*i, *j),
        ("Jacobian_rateund", [i, j]) => V::JacobianRateund(*i, *j),
        ("N_max_stoc_coef", []) => V::NMaxStocCoef,
        ("N_rules", []) => V::NRules,
        ("N_ode_var", []) => V::NOdeVar,
        ("N_var", []) => V::NVar,
        ("N_obs", []) => V::NObs,
        ("N_rows", []) => V::NRows,
        ("Tmp", []) => V::Tmp,
        ("Current_time", []) => V::CurrentTime,
        ("Time_scale_factor", []) => V::TimeScaleFactor,
        ("NonNegative", []) => V::NonNegative,
        _ => return bad(format!("oracle: variable {c}")),
    })
}

fn string_of_var(v: V) -> String {
    match v {
        V::Expr(i) => format!("Expr {i}"),
        V::Init(i) => format!("Init {i}"),
        V::Initbis(i) => format!("Initbis {i}"),
        V::Concentration(i) => format!("Concentration {i}"),
        V::Deriv(i) => format!("Deriv {i}"),
        V::Obs(i) => format!("Obs {i}"),
        V::Jacobian(i, j) => format!("Jacobian {i} {j}"),
        V::JacobianVar(i, j) => format!("Jacobian_var {i} {j}"),
        V::Tinit => "Tinit".into(),
        V::Tend => "Tend".into(),
        V::InitialStep => "InitialStep".into(),
        V::MaxStep => "MaxStep".into(),
        V::RelTol => "RelTol".into(),
        V::AbsTol => "AbsTol".into(),
        V::PeriodTPoints => "Period_t_points".into(),
        V::Rate(i) => format!("Rate {i}"),
        V::Rated(i) => format!("Rated {i}"),
        V::Rateun(i) => format!("Rateun {i}"),
        V::Rateund(i) => format!("Rateund {i}"),
        V::StochiometricCoef(i, j) => format!("Stochiometric_coef {i} {j}"),
        V::JacobianStochiometricCoef(i, j, k) => format!("Jacobian_stochiometric_coef {i} {j} {k}"),
        V::JacobianRate(i, j) => format!("Jacobian_rate {i} {j}"),
        V::JacobianRated(i, j) => format!("Jacobian_rated {i} {j}"),
        V::JacobianRateun(i, j) => format!("Jacobian_rateun {i} {j}"),
        V::JacobianRateund(i, j) => format!("Jacobian_rateund {i} {j}"),
        V::NMaxStocCoef => "N_max_stoc_coef".into(),
        V::NRules => "N_rules".into(),
        V::NOdeVar => "N_ode_var".into(),
        V::NVar => "N_var".into(),
        V::NObs => "N_obs".into(),
        V::NRows => "N_rows".into(),
        V::Tmp => "Tmp".into(),
        V::CurrentTime => "Current_time".into(),
        V::TimeScaleFactor => "Time_scale_factor".into(),
        V::NonNegative => "NonNegative".into(),
    }
}

fn expr(j: &Json) -> OR<Expr> {
    let f = |x: &Json| json_read::to_int(x);
    alg_expr::annoted_e_of_yojson(&[], &f, &f, j).map_err(|e| Bad(format!("oracle: expr {e}")))
}

fn correct(j: &Json) -> OR<Correct> {
    match j {
        Json::String(s) if s == "Nil" => Ok(Correct::Nil),
        Json::List(l) if l.len() == 2 => match (&l[0], &l[1]) {
            (Json::String(s), Json::Int(n)) if s == "Div" => Ok(Correct::Div(*n)),
            (Json::String(s), Json::Int(n)) if s == "Mul" => Ok(Correct::Mul(*n)),
            _ => bad("oracle: correct"),
        },
        _ => bad("oracle: correct"),
    }
}

fn intset(j: &Json) -> OR<BTreeSet<i64>> {
    jl(j)?.iter().map(ji).collect()
}

fn pairs<A>(j: &Json, f: impl Fn(&Json) -> OR<A>) -> OR<Vec<(A, Correct)>> {
    jl(j)?
        .iter()
        .map(|p| {
            let l = jl(p)?;
            if l.len() != 2 {
                return bad("pair");
            }
            Ok((f(&l[0])?, correct(&l[1])?))
        })
        .collect()
}

fn int_pairs(j: &Json) -> OR<Vec<(i64, i64)>> {
    jl(j)?
        .iter()
        .map(|p| {
            let l = jl(p)?;
            if l.len() != 2 {
                return bad("pair");
            }
            Ok((ji(&l[0])?, ji(&l[1])?))
        })
        .collect()
}

fn rate_of(s: &str) -> RateConvention {
    match s {
        "kasim" => RateConvention::NoCorrection,
        "divide" => RateConvention::DivideByNbrOfAutosInLhs,
        "biochemist" => RateConvention::Biochemist,
        _ => RateConvention::Common,
    }
}

fn pr_expr(f: &mut Formatter, e: &kappa_terms::alg_expr::AlgExpr<i64, i64>) {
    alg_expr::print(
        &|f: &mut Formatter, i: &i64| f.print_string(format!("s{i}")),
        &|f: &mut Formatter, i: &i64| f.print_string(format!("t{i}")),
        &|f: &mut Formatter, i: &i64| f.print_string(format!("v{i}")),
        f,
        e,
    )
}

struct Ctx {
    backend: Encoding,
    names: Vec<String>,
    handler: Handler,
    logger: sig::T,
    logger_buffer: sig::T,
    logger_err: Logger,
    log: Vec<String>,
}

impl Ctx {
    fn svi(&self, init_mode: Option<bool>, i: i64) -> String {
        if i >= 1 && i as usize <= self.names.len() {
            return self.names[i as usize - 1].clone();
        }
        match self.backend {
            Encoding::Mathematica | Encoding::Maple => {
                format!("var{i}{}", if init_mode == Some(true) { "" } else { "(t)" })
            }
            Encoding::Octave | Encoding::Matlab => format!("var({i})"),
            _ => String::new(),
        }
    }
}

/// One operation: Ok(Ok(())) done, Ok(Err(e)) an exception of the code
/// under test (logged, the sequence goes on), Err(bad) a malformed request.
fn run_op(c: &mut Ctx, op: &Json) -> OR<KResult<()>> {
    let l = jl(op)?;
    let name = match l.first() {
        Some(x) => js(x)?,
        None => return bad("oracle: empty op"),
    };
    let a = &l[1..];
    let n = a.len();
    let logger = c.logger.clone();
    let lb = c.logger_buffer.clone();
    let le = c.logger_err.clone();
    let h = c.handler.clone();
    macro_rules! arity {
        ($k:expr) => {
            if n != $k {
                return bad(format!("oracle: unknown op {name}"));
            }
        };
    }
    let r: KResult<()> = match name.as_str() {
        "preamble" => {
            arity!(7);
            let cmd = js(&a[0])?;
            let command_line = |t: &sig::T| -> KResult<()> {
                sig::print_string(t, &cmd);
                Ok(())
            };
            let count = if js(&a[2])? == "Occurrences" { Count::Occurrences } else { Count::Embeddings };
            let rrr = opt(&a[4], |x| Ok(rate_of(&js(x)?)))?;
            let fin = opt(&a[5], enc_list)?;
            let fout = enc_list(&a[6])?;
            ol::print_ode_preamble(
                &logger,
                &command_line,
                jb(&a[1])?,
                count,
                rate_of(&js(&a[3])?),
                rrr,
                fin.as_deref(),
                &fout,
            )
        }
        "declare_global" => {
            arity!(1);
            ol::declare_global(&logger, var(&a[0])?);
            Ok(())
        }
        "print_options" => {
            arity!(3);
            let pos: Vec<i64> = jl(&a[1])?.iter().map(ji).collect::<OR<_>>()?;
            ol::print_options(jb(&a[0])?, &|i| pos.contains(&i), ji(&a[2])?, &logger);
            Ok(())
        }
        "license" => {
            arity!(0);
            ol::print_license_check(&logger);
            Ok(())
        }
        "integrate" => {
            arity!(2);
            ol::print_integrate(ji(&a[0])?, ji(&a[1])?, &logger);
            Ok(())
        }
        "interpolate" => {
            arity!(0);
            ol::print_interpolate(&logger);
            Ok(())
        }
        "dump_plots" => {
            arity!(4);
            let titles: Vec<String> = jl(&a[3])?.iter().map(js).collect::<OR<_>>()?;
            ol::print_dump_plots(ji(&a[0])?, &js(&a[1])?, &js(&a[2])?, &titles, &logger);
            Ok(())
        }
        "initialize" => {
            arity!(2);
            ol::initialize(ji(&a[0])?, &logger, var(&a[1])?);
            Ok(())
        }
        "associate" => {
            arity!(5);
            let init_mode = opt(&a[1], jb)?;
            let comment = opt(&a[2], js)?;
            let (v, e) = (var(&a[3])?, expr(&a[4])?);
            let cc: &Ctx = c;
            ol::associate(jb(&a[0])?, init_mode, comment.as_deref(), &|i| cc.svi(init_mode, i), &logger, &lb, &le, v, &e, &h)
        }
        "increment" => {
            arity!(4);
            let init_mode = opt(&a[0], jb)?;
            let comment = opt(&a[1], js)?;
            let (v, e) = (var(&a[2])?, expr(&a[3])?);
            let cc: &Ctx = c;
            ol::increment(init_mode, comment.as_deref(), &|i| cc.svi(init_mode, i), &logger, &le, v, &e, &h)
        }
        "nrows" => {
            arity!(0);
            ol::associate_nrows(&logger);
            Ok(())
        }
        "assoc_t" => {
            arity!(1);
            ol::associate_t(&logger, ji(&a[0])?);
            Ok(())
        }
        "init_time" => {
            arity!(1);
            ol::init_time(&logger, ji(&a[0])?);
            Ok(())
        }
        "start_time" => {
            arity!(1);
            ol::start_time(&logger, jf(&a[0])?);
            Ok(())
        }
        "declare_init" => {
            arity!(2);
            let comment = opt(&a[0], js)?;
            ol::declare_init(comment.as_deref(), &logger, ji(&a[1])?);
            Ok(())
        }
        "nonneg" => {
            arity!(1);
            ol::associate_nonnegative(&logger, jb(&a[0])?);
            Ok(())
        }
        "time_advance" => {
            arity!(0);
            ol::show_time_advance(&logger);
            Ok(())
        }
        "launch_main" => {
            arity!(0);
            ol::launch_main(&logger);
            Ok(())
        }
        "consume" | "produce" => {
            arity!(6);
            let lst = pairs(&a[5], var)?;
            let f = if name == "consume" { ol::consume } else { ol::produce };
            f(&logger, var(&a[0])?, ji(&a[1])?, ji(&a[2])?, ji(&a[3])?, var(&a[4])?, &lst);
            Ok(())
        }
        "consume_jac" | "produce_jac" => {
            arity!(7);
            let lst = pairs(&a[5], ji)?;
            let s = intset(&a[6])?;
            let f = if name == "consume_jac" { ol::consume_jac } else { ol::produce_jac };
            f(&logger, var(&a[0])?, ji(&a[1])?, ji(&a[2])?, ji(&a[3])?, var(&a[4])?, &lst, &s)
        }
        "update_token" => {
            arity!(6);
            let lst = pairs(&a[5], var)?;
            ol::update_token(&logger, var(&a[0])?, ji(&a[1])?, ji(&a[2])?, var(&a[3])?, var(&a[4])?, &lst);
            Ok(())
        }
        "update_token_jac" => {
            arity!(9);
            let lst = pairs(&a[5], ji)?;
            ol::update_token_jac(
                &logger,
                var(&a[0])?,
                ji(&a[1])?,
                ji(&a[2])?,
                var(&a[3])?,
                var(&a[4])?,
                &lst,
                &intset(&a[6])?,
                &intset(&a[7])?,
                &intset(&a[8])?,
            )
        }
        "newline" => {
            arity!(0);
            ol::print_newline(&logger);
            Ok(())
        }
        "comment" => {
            arity!(4);
            let fin = opt(&a[1], enc_list)?;
            ol::print_comment(opt(&a[0], jb)?, &logger, fin.as_deref(), &enc_list(&a[2])?, &js(&a[3])?);
            Ok(())
        }
        "open_proc" => {
            arity!(3);
            let args: Vec<String> = jl(&a[2])?.iter().map(js).collect::<OR<_>>()?;
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            ol::open_procedure(&logger, &js(&a[0])?, &js(&a[1])?, &args);
            Ok(())
        }
        "return" => {
            arity!(1);
            ol::return_(&logger, &js(&a[0])?);
            Ok(())
        }
        "close_proc" => {
            arity!(0);
            ol::close_procedure(&logger);
            Ok(())
        }
        "print_expr" => {
            arity!(2);
            let init_mode = opt(&a[0], jb)?;
            let e = expr(&a[1])?;
            let cc: &Ctx = c;
            ol::print_alg_expr_few_parenthesis(init_mode, &|i| cc.svi(init_mode, i), &logger, &le, &e, &h)
        }
        "is_time" => {
            arity!(1);
            let b = ol::is_time(&expr(&a[0])?);
            c.log.push(b.to_string());
            Ok(())
        }
        "smash" => {
            arity!(1);
            let b = ol::smash_reactions(encoding(&js(&a[0])?)?, &());
            c.log.push(b.to_string());
            Ok(())
        }
        "set_expr" => {
            arity!(2);
            sig::set_expr(&logger, var(&a[0])?, expr(&a[1])?);
            Ok(())
        }
        "get_expr" => {
            arity!(1);
            let s = match sig::get_expr(&logger, var(&a[0])?) {
                None => "None".to_string(),
                Some(e) => {
                    let b = ocaml_compat::format::asprint(|f| {
                        f.print_string("Some ");
                        pr_expr(f, &e.0)
                    });
                    ocaml_compat::ostr::of_bytes(&b)
                }
            };
            c.log.push(s);
            Ok(())
        }
        "is_const" => {
            arity!(1);
            let b = sig::is_const(&logger, var(&a[0])?);
            c.log.push(b.to_string());
            Ok(())
        }
        "fresh_obs" => {
            arity!(0);
            let i = sig::get_fresh_obs_id(&logger);
            c.log.push(i.to_string());
            Ok(())
        }
        "fresh_reaction" => {
            arity!(0);
            let i = sig::get_fresh_reaction_id(&logger);
            c.log.push(i.to_string());
            Ok(())
        }
        "fresh_meta" => {
            arity!(0);
            let i = sig::get_fresh_meta_id(&logger);
            c.log.push(i.to_string());
            Ok(())
        }
        "set_id" => {
            arity!(2);
            sig::set_id_of_global_parameter(&logger, var(&a[0])?, &js(&a[1])?);
            Ok(())
        }
        "get_id" => {
            arity!(1);
            let s = sig::get_id_of_global_parameter(&logger, var(&a[0])?);
            c.log.push(s);
            Ok(())
        }
        "is_dangerous" => {
            arity!(1);
            let b = sig::is_dangerous_ode_variable(&logger, var(&a[0])?);
            c.log.push(b.to_string());
            Ok(())
        }
        "flag_dangerous" => {
            arity!(2);
            sig::flag_dangerous(&logger, var(&a[0])?, &js(&a[1])?);
            Ok(())
        }
        "alloc_fresh" => {
            arity!(2);
            let s = sig::allocate_fresh_name(&logger, &js(&a[0])?, &js(&a[1])?);
            c.log.push(s);
            Ok(())
        }
        "allocate" => {
            arity!(1);
            sig::allocate(&logger, &js(&a[0])?);
            Ok(())
        }
        "has_forbidden" => {
            arity!(1);
            let b = sig::has_forbidden_char(&logger, &js(&a[0])?);
            c.log.push(b.to_string());
            Ok(())
        }
        "string_of_variable" => {
            arity!(2);
            let side = if js(&a[0])? == "LHS" { Side::Lhs } else { Side::Rhs };
            let s = sig::string_of_variable(side, &logger, var(&a[1])?);
            c.log.push(s);
            Ok(())
        }
        "derived" => {
            arity!(2);
            match sig::variable_of_derived_variable(var(&a[0])?, ji(&a[1])?) {
                Ok(v) => {
                    c.log.push(string_of_var(v));
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sig_ops" => {
            arity!(0);
            c.log.push(sig::string_of_un_op(&logger, UnAlgOp::Log).to_string());
            c.log.push(sig::string_of_bin_op(&logger, BinAlgOp::Pow).to_string());
            c.log.push(sig::string_of_compare_op(&logger, CompareOp::Diff).to_string());
            c.log.push(sig::string_of_un_bool_op(&logger, UnBoolOp::Not).to_string());
            c.log.push(sig::string_of_bin_bool_op(&logger, BinBoolOp::And).to_string());
            Ok(())
        }
        "print_newline_sig" => {
            arity!(0);
            sig::print_newline(&logger);
            Ok(())
        }
        "breakable_hint" => {
            arity!(0);
            sig::print_breakable_hint(&logger);
            Ok(())
        }
        "text" => {
            arity!(1);
            sig::print_string(&logger, &js(&a[0])?);
            Ok(())
        }
        "lin" => {
            arity!(3);
            let e = expr(&a[0])?;
            let lg = logger.clone();
            match lin_comb::of_expr(&|i| sig::get_expr(&lg, V::Expr(i)), &e) {
                Err(e) => Err(e),
                Ok(None) => {
                    c.log.push("None".into());
                    Ok(())
                }
                Ok(Some(t)) => {
                    c.log.push("Some".into());
                    lin_comb::print(
                        &js(&a[1])?,
                        &js(&a[2])?,
                        &|l: &sig::T, i: i64| sig::print_string(l, &format!("s{i}")),
                        &|l: &sig::T, i: i64| sig::print_string(l, &format!("t{i}")),
                        &logger,
                        &t,
                    );
                    Ok(())
                }
            }
        }
        "sbml_print_comment" => {
            arity!(1);
            sb::print_comment(&logger, &le, &js(&a[0])?);
            Ok(())
        }
        "sbml_string_in_comment" => {
            arity!(1);
            match sb::string_in_comment(&js(&a[0])?) {
                Ok(s) => {
                    c.log.push(s);
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sbml_string_of_variable" => {
            arity!(1);
            let v = var(&a[0])?;
            let cc: &Ctx = c;
            let r = sb::string_of_variable(&logger, &|_l: &sig::T, i| cc.svi(None, i), v);
            match r {
                Ok(s) => {
                    c.log.push(s);
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sbml_unit_of_variable" => {
            arity!(1);
            let s = sb::unit_of_variable(var(&a[0])?).unwrap_or("None").to_string();
            c.log.push(s);
            Ok(())
        }
        "sbml_print_parameters" => {
            arity!(2);
            let v = var(&a[0])?;
            let nb = Nbr::of_yojson(&a[1]).map_err(Bad)?;
            let cc: &Ctx = c;
            sb::print_parameters(&|_l: &sig::T, i| cc.svi(None, i), &logger, &lb, &le, v, nb)
        }
        "sbml_print_expr" => {
            arity!(1);
            let e = expr(&a[0])?;
            let cc: &Ctx = c;
            sb::print_alg_expr_in_sbml(&|i| cc.svi(None, i), &logger, &le, &e, &h)
        }
        "sbml_eval_init" => {
            arity!(1);
            match sb::eval_init_alg_expr(&logger, &h, &expr(&a[0])?) {
                Ok(n) => {
                    c.log.push(n.to_ocaml_string());
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sbml_eval_const" => {
            arity!(1);
            match sb::eval_const_alg_expr(&logger, &h, &expr(&a[0])?) {
                Ok(None) => {
                    c.log.push("None".into());
                    Ok(())
                }
                Ok(Some(n)) => {
                    c.log.push(format!("Some {}", n.to_ocaml_string()));
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sbml_substance" => {
            arity!(1);
            match sb::substance_expr_in_sbml(&logger, &expr(&a[0])?, &h) {
                Ok(s) => {
                    c.log.push(s.into_iter().collect::<Vec<_>>().join(","));
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sbml_time_dep" => {
            arity!(1);
            let b = sb::maybe_time_dependent_alg_expr_in_sbml(&logger, &expr(&a[0])?, &h);
            c.log.push(b.to_string());
            Ok(())
        }
        "sbml_initial_species" => {
            arity!(4);
            let units = opt(&a[0], js)?;
            sb::dump_initial_species(units.as_deref(), &logger, &le, &h, ji(&a[1])?, &js(&a[2])?, &js(&a[3])?)
        }
        "sbml_species_ref" => {
            arity!(3);
            let sep = opt(&a[0], js)?.unwrap_or_default();
            sb::dump_species_reference(&sep, &logger, &le, ji(&a[1])?, ji(&a[2])?);
            Ok(())
        }
        "sbml_species_ref_list" => {
            arity!(2);
            let sep = opt(&a[0], js)?.unwrap_or_default();
            sb::dump_list_of_species_reference(&logger, &le, &sep, &int_pairs(&a[1])?);
            Ok(())
        }
        "sbml_pair" => {
            arity!(2);
            sb::dump_pair(&logger, &le, ji(&a[0])?, ji(&a[1])?)
        }
        "sbml_kinetic_law" => {
            arity!(5);
            let reactants = int_pairs(&a[1])?;
            let cc: &Ctx = c;
            sb::dump_kinetic_law(
                jb(&a[0])?,
                &|i| cc.svi(None, i),
                &logger,
                &le,
                &h,
                &reactants,
                var(&a[2])?,
                ji(&a[3])?,
                ji(&a[4])?,
            )
        }
        "sbml_token_vector" => {
            arity!(2);
            let l: Vec<i64> = jl(&a[1])?.iter().map(ji).collect::<OR<_>>()?;
            sb::dump_token_vector(&|x| x, &logger, &le, &h, ji(&a[0])?, &l)
        }
        "sbml_products_tokens" | "sbml_reactants_tokens" => {
            arity!(2);
            let l: Vec<i64> = jl(&a[1])?.iter().map(ji).collect::<OR<_>>()?;
            let f = if name == "sbml_products_tokens" {
                sb::dump_products_of_token_vector
            } else {
                sb::dump_reactants_of_token_vector
            };
            f(&logger, &le, &h, ji(&a[0])?, &l)
        }
        "sbml_has_products_tokens" | "sbml_has_reactants_tokens" => {
            arity!(2);
            let l: Vec<i64> = jl(&a[1])?.iter().map(ji).collect::<OR<_>>()?;
            let f = if name == "sbml_has_products_tokens" {
                sb::has_products_in_token_vector
            } else {
                sb::has_reactants_in_token_vector
            };
            match f(&logger, &h, ji(&a[0])?, &l) {
                Ok(b) => {
                    c.log.push(b.to_string());
                    Ok(())
                }
                Err(e) => Err(e),
            }
        }
        "sbml_time_advance" => {
            arity!(0);
            sb::time_advance(&logger, &le)
        }
        "sbml_open_box" => {
            arity!(2);
            let o = js(&a[1])?;
            sb::open_box(Some(&|| o.clone()), &logger, &le, &js(&a[0])?);
            Ok(())
        }
        "sbml_close_box" => {
            arity!(1);
            sb::close_box(&logger, &le, &js(&a[0])?);
            Ok(())
        }
        "sbml_single_box" => {
            arity!(2);
            let o = js(&a[1])?;
            sb::single_box(Some(&|| o.clone()), &logger, &le, &js(&a[0])?);
            Ok(())
        }
        "sbml_add_box" => {
            arity!(6);
            let (o, od, inner) = (js(&a[3])?, js(&a[4])?, js(&a[5])?);
            let cont = |l: &sig::T, _e: &Logger| -> KResult<()> {
                sig::print_string(l, &inner);
                Ok(())
            };
            sb::add_box(jb(&a[0])?, Some(&|| o.clone()), Some(&|| od.clone()), &logger, &le, &js(&a[1])?, &js(&a[2])?, &cont)
        }
        _ => return bad(format!("oracle: unknown op {name}")),
    };
    Ok(r)
}

fn run_request(req: &Json) -> OR<Json> {
    let backend = encoding(&js(member(req, "backend")?)?)?;
    let csv_sep = js(member(req, "csv_sep")?)?;
    let names: Vec<String> = jl(member(req, "names")?)?.iter().map(js).collect::<OR<_>>()?;
    let mut varmap = BTreeMap::new();
    for p in jl(member(req, "varmap")?)? {
        let l = jl(p)?;
        if l.len() == 2 {
            varmap.insert(ji(&l[0])?, ji(&l[1])?);
        }
    }
    let varmap = Rc::new(varmap);
    let vm = varmap.clone();
    let handler = Handler {
        int_of_obs: Rc::new(move |s| *vm.get(&s).unwrap_or(&s)),
        int_of_kappa_instance: Rc::new(|i| i),
        int_of_token_id: Rc::new(|i| i),
    };
    let dir = std::env::var("TMPDIR").unwrap_or_else(|_| "/tmp".into());
    let tmp = format!("{dir}/kade_loggers_oracle.{}.txt", std::process::id());
    let chan = OutChannel::open_out(&tmp).map_err(|e| Bad(format!("oracle: open {e:?}")))?;
    let pre_logger = loggers::open_logger_from_channel(Some(backend), &chan);
    let logger = sig::extend_logger(&csv_sep, pre_logger.clone());
    let logger_buffer = match backend {
        Encoding::Sbml => sig::extend_logger(&csv_sep, loggers::open_infinite_buffer(Some(backend))),
        _ => logger.clone(),
    };
    let logger_err = match backend {
        Encoding::Dotnet | Encoding::Sbml => loggers::open_infinite_buffer(Some(backend)),
        _ => pre_logger.clone(),
    };
    let mut c = Ctx { backend, names, handler, logger: logger.clone(), logger_buffer, logger_err, log: Vec::new() };
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
    stdio::capture(true);
    stdio::capture_writes(true);
    let mut bad_op = None;
    for (i, op) in jl(member(req, "ops")?)?.iter().enumerate() {
        let r = kappa_params::exception::catch(|| run_op(&mut c, op));
        match r {
            Ok(Ok(Ok(()))) => {}
            Ok(Ok(Err(e))) => c.log.push(format!("EXN {i}: {}", kade::exn_text(&e))),
            Ok(Err(b)) => {
                bad_op = Some(b);
                break;
            }
            Err(e) => c.log.push(format!("EXN {i}: {}", e.to_printexc())),
        }
    }
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
    let writes = stdio::capture_writes(false).unwrap_or_default();
    stdio::capture(false);
    let std: Vec<u8> = writes.into_iter().flat_map(|(_, b)| b).collect();
    sig::flush_logger(&logger);
    chan.close_out();
    let main = std::fs::read(&tmp).unwrap_or_default();
    let _ = std::fs::remove_file(&tmp);
    if let Some(b) = bad_op {
        return Err(b);
    }
    let buffer = match backend {
        Encoding::Sbml => {
            let f = Fmt::buffer();
            sig::flush_buffer(&c.logger_buffer, &f);
            f.print_flush();
            f.contents()
        }
        _ => Vec::new(),
    };
    let err = match backend {
        Encoding::Sbml | Encoding::Dotnet => {
            let f = Fmt::buffer();
            loggers::flush_buffer(&c.logger_err, &f);
            f.print_flush();
            f.contents()
        }
        _ => Vec::new(),
    };
    let s = |b: &[u8]| Json::String(ocaml_compat::ostr::of_bytes(b));
    Ok(Json::Assoc(vec![
        ("main".into(), s(&main)),
        ("buffer".into(), s(&buffer)),
        ("err".into(), s(&err)),
        ("std".into(), s(&std)),
        ("log".into(), Json::List(c.log.into_iter().map(Json::String).collect())),
        ("exn".into(), Json::Null),
    ]))
}

fn main() {
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(|| {
            let stdin = std::io::stdin();
            for line in stdin.lock().split(b'\n') {
                let Ok(line) = line else { break };
                let text = ocaml_compat::ostr::of_bytes(&line);
                let answer = match json_read::parse(&text) {
                    Err(e) => Json::Assoc(vec![("driver_error".into(), Json::String(e))]),
                    Ok(req) => match run_request(&req) {
                        Ok(a) => a,
                        Err(Bad(m)) => Json::Assoc(vec![("driver_error".into(), Json::String(format!("Failure({m:?})")))]),
                    },
                };
                stdio::print_out(answer.to_compact_string());
                stdio::print_out("\n");
                stdio::flush_out();
            }
            0
        })
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
