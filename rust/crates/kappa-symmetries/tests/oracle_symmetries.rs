//! Differential test of kappa-symmetries against
//! dev/oracle/oracle_kasa_symmetries.ml (see its header for the request).
//!
//! `KAPPA_SYM_MODELS`: a list of models ("SYNTAX<TAB>PATH" per line, the
//! kasa_compare.py --models format; default: the KaSa models of
//! tests/integration/symmetries); `KAPPA_SYM_SHARD` = "I/N" takes every
//! N-th model from the I-th; `KAPPA_SYM_OUT` (default
//! `$TMPDIR/kappa-sym-oracle`) is the working directory (KaSa's parameters
//! want an output/ directory); `KAPPA_SYM_TRACE` prints the answers.
//! Each model runs with the rate conventions kasim / biochemist /
//! divide_by_nbr_of_autos_in_lhs / common, with and without the trace.
//!
//! Fixed upstream bugs (docs/rust-rewrite/KNOWN_DIFFS.md): strict against a
//! patched `oracle_kasa_symmetries` (`$KNOWN_DIFFS_PATCHED_BIN`, its
//! `KASA_PATCHES`) that holds the fix. Against an oracle without it:
//! UB-136, a trace run whose results are the oracle's and whose trace
//! differs is KNOWN(UB-136) (the unpatched OCaml checks each orbit again
//! from each of its rules); UB-135, a run on a model with a subtraction in
//! a rule rate is KNOWN(UB-135).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::error::KappaError;
use kappa_logging::channel;
use kappa_params::config;
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, RateConvention};
use kappa_sitegraph::user_graph::{CcNode, CcPort, CcSite, ConnectedComponent, Links, Site};
use kappa_symmetries::affine_combinations::AffCombination;
use kappa_symmetries::dyn_array::DynArray;
use kappa_symmetries::lkappa_auto;
use kappa_symmetries::lkappa_group_action;
use kappa_symmetries::pattern_group_action;
use kappa_symmetries::symmetries::{self, Reduction};
use kappa_symmetries::symmetries_sig::{self, SitePartition};
use kappa_symmetries::symmetry_interface;
use kappa_terms::contact_map::ContactMap;
use kappa_terms::model::Model;
use kappa_terms::pattern::{self, Cc, PreEnv, PrintCcOpts};
use ocaml_compat::format::{asprint, Arg, Formatter};
use ocaml_compat::stdio;
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

fn ostr(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

fn s(b: Vec<u8>) -> String {
    ostr(&b)
}

fn exn_text(e: &KappaError) -> String {
    let q = |s: &str| kasim::cli_init::ocaml_string(s);
    match e {
        KappaError::NotFound => "Not_found".into(),
        KappaError::Failure(m) => format!("Failure({})", q(m)),
        KappaError::InvalidArgument(m) => format!("Invalid_argument({})", q(m)),
        KappaError::SyntaxError(..) => "Kappa_data_structures.ExceptionDefn.Syntax_Error(_)".into(),
        KappaError::MalformedDecl(..) => "Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)".into(),
        KappaError::InternalError(..) => "Kappa_data_structures.ExceptionDefn.Internal_Error(_)".into(),
        KappaError::Exn(m) => m.clone(),
    }
}

fn rate_of(r: &str) -> RateConvention {
    match r {
        "kasim" => RateConvention::NoCorrection,
        "divide_by_nbr_of_autos_in_lhs" => RateConvention::DivideByNbrOfAutosInLhs,
        "biochemist" => RateConvention::Biochemist,
        _ => RateConvention::Common,
    }
}

fn pr_cc(env: &Model, cc: &Cc) -> Result<String, String> {
    cc_line("", env, cc)
}

/// `Format.asprintf "<prefix>%a" (Pattern.print_cc ...) cc` (an exception
/// of the printer escapes)
fn cc_line(prefix: &str, env: &Model, cc: &Cc) -> Result<String, String> {
    let mut r = Ok(());
    let out = ocaml_compat::format::asprintf(
        "%s%a",
        &mut [
            Arg::s(prefix),
            Arg::A(&mut |f: &mut Formatter| {
                if r.is_ok() {
                    r = pattern::print_cc(f, &PrintCcOpts { sigs: Some(env.signatures()), ..Default::default() }, cc);
                }
            }),
        ],
    )
    .unwrap_or_default();
    r.map_err(|e| exn_text(&e))?;
    Ok(s(out))
}

fn user_contact_map(env: &Model, cm: &ContactMap) -> ConnectedComponent {
    let sigs = env.signatures();
    let name = |pr: &dyn Fn(&mut Formatter) -> kappa_ds::error::KResult<()>| s(asprint(|f| {
        let _ = pr(f);
    }));
    vec![cm
        .iter()
        .enumerate()
        .map(|(ag, sites)| {
            Some(CcNode {
                node_type: name(&|f| sigs.print_agent(f, ag)),
                node_id: None,
                node_sites: sites
                    .iter()
                    .enumerate()
                    .map(|(st, (states, links))| CcSite {
                        site_name: name(&|f| sigs.print_site(f, ag, st)),
                        site_type: Site::Port(CcPort {
                            port_states: Some(
                                states.iter().map(|i| name(&|f| sigs.print_internal_state(f, ag, st, *i))).collect(),
                            ),
                            port_links: Links::Links(links.iter().map(|(a, b)| ((0, *a as i64), *b as i64)).collect()),
                        }),
                    })
                    .collect(),
            })
        })
        .collect()]
}

fn maximal_partition(env: &Model, cm: &ContactMap) -> Vec<SitePartition<usize>> {
    fn group<K: PartialEq>(sites: &[(BTreeSetU, BTreeSet2)], key: &dyn Fn(&(BTreeSetU, BTreeSet2)) -> Option<K>) -> Vec<Vec<usize>> {
        let mut l: Vec<(usize, K)> = Vec::new();
        for (i, x) in sites.iter().enumerate() {
            if let Some(k) = key(x) {
                l.push((i, k));
            }
        }
        let mut out = Vec::new();
        while !l.is_empty() {
            let (i, k) = l.remove(0);
            let mut class = vec![i];
            let mut others = Vec::new();
            for (j, k2) in l {
                if k2 == k {
                    class.push(j);
                } else {
                    others.push((j, k2));
                }
            }
            l = others;
            out.push(class);
        }
        out
    }
    type BTreeSetU = std::collections::BTreeSet<usize>;
    type BTreeSet2 = std::collections::BTreeSet<(usize, usize)>;
    cm.iter()
        .take(env.signatures().size())
        .map(|sites| SitePartition {
            over_internal_states: group(sites, &|(st, _)| {
                if st.is_empty() {
                    None
                } else {
                    Some(st.clone())
                }
            }),
            over_binding_states: group(sites, &|(_, l)| if l.is_empty() { None } else { Some(l.clone()) }),
            over_full_states: group(sites, &|(st, l)| {
                if st.is_empty() && l.is_empty() {
                    None
                } else {
                    Some((st.clone(), l.clone()))
                }
            }),
        })
        .collect()
}

fn print_aff(aff: &AffCombination) -> String {
    let mut l: Vec<String> = aff
        .linear
        .iter()
        .map(|(k, f)| {
            let e = s(asprint(|ff| {
                kappa_terms::alg_expr::print(
                    &|ff: &mut Formatter, m: &Vec<Vec<usize>>| {
                        for a in m {
                            for i in a {
                                ff.print_string(format!("{i};"));
                            }
                            ff.print_string("|");
                        }
                    },
                    &|ff: &mut Formatter, i: &usize| ff.print_string(format!("t{i}")),
                    &|ff: &mut Formatter, i: &usize| ff.print_string(format!("v{i}")),
                    ff,
                    &k.expr.0,
                )
            }));
            format!("{}/{}*{}", f.num, f.den, e)
        })
        .collect();
    l.sort();
    format!("{} + {}/{}", l.join(" "), aff.affine.num, aff.affine.den)
}

fn run(results: &mut Vec<String>, file: &str, syntax: &str, rate: &str, trace: bool) -> Result<(), String> {
    let e = |e: KappaError| exn_text(&e);
    let args = kasim::args::Args {
        syntax: if syntax == "3" { kappa_grammar::driver::Syntax::V3 } else { kappa_grammar::driver::Syntax::V4 },
        input_files: vec![file.to_string()],
        ..kasim::args::Args::default()
    };
    let c = kasim::cli_init::get_compilation(&args, &mut Vec::new()).map_err(|f| match f {
        kasim::cli_init::Failure::Kappa(k) => exn_text(&k),
        kasim::cli_init::Failure::Exn(m) => m,
        other => format!("{other:?}"),
    })?;
    let env = &c.env;
    let rules: Vec<&kappa_terms::primitives::ElementaryRule> = env.rules.iter().rev().collect();
    let mut cache = lkappa_auto::init_cache();
    for (i, r) in env.rules.iter().enumerate() {
        let lr = &env.ast_rules.get(r.syntactic_rule.wrapping_sub(1)).ok_or("Invalid_argument(\"index out of bounds\")")?.2 .0;
        let h = lkappa_auto::cannonic_form(&mut cache, lr).map_err(e)?;
        let n: Vec<String> = [
            RateConvention::Common,
            RateConvention::NoCorrection,
            RateConvention::DivideByNbrOfAutosInLhs,
            RateConvention::Biochemist,
        ]
        .iter()
        .map(|rc| match lkappa_auto::nauto(*rc, &mut cache, lr) {
            Ok(n) => n.to_string(),
            Err(x) => exn_text(&x),
        })
        .collect();
        let ncc = lkappa_auto::n_cc(&mut cache, lr).map_err(e)?;
        results.push(format!("rule {i}: hash {h} nauto {} ncc {ncc}", n.join(",")));
    }
    for (i, r) in env.rules.iter().enumerate() {
        results.push(format!("rate {i}: {}", print_aff(&kappa_symmetries::affine_combinations::linearise(&r.rate).map_err(e)?)));
        if let Some((x, _)) = &r.unary_rate {
            results.push(format!("unary rate {i}: {}", print_aff(&kappa_symmetries::affine_combinations::linearise(x).map_err(e)?)));
        }
    }
    let preenv = PreEnv::of_env(env.domain());
    let (_, species) =
        symmetry_interface::species_of_initial_state_env(false, env, &c.contact_map, preenv, &c.init_l).map_err(e)?;
    for sp in &species {
        results.push(cc_line("species ", env, sp)?);
    }
    config::update(|cf| {
        cf.trace = trace;
        cf.rate_convention = if rate == "common" { "biochemist".into() } else { rate.into() };
    });
    let parameters = get_parameters(None, CalledFrom::KaSa).map_err(|x| x.to_printexc())?;
    let ucm = user_contact_map(env, &c.contact_map);
    let sym = symmetries::detect_symmetries(&parameters, env, &mut cache, rate_of(rate), &species, &rules, &ucm).map_err(e)?;
    symmetries::print_symmetries(&parameters, env, &sym).map_err(e)?;
    let maximal: Vec<SitePartition<usize>> = maximal_partition(env, &c.contact_map).iter().map(symmetries_sig::clean).collect();
    let lhs: Vec<usize> = env.rules.iter().flat_map(|r| r.connected_components.iter().copied()).collect();
    for (name, red) in [("detected", sym.rules.clone()), ("maximal", maximal.clone())] {
        let reduction = Reduction::Forward(red.clone());
        let mut symc = symmetries::empty_cache();
        let mut pre = PreEnv::of_env(env.domain());
        let mut seen = DynArray::create(1, false);
        for sp in &species {
            let (p, s2) = symmetries::representative(Some(&parameters), env, &mut symc, &mut cache, pre, &reduction, sp.clone()).map_err(e)?;
            pre = p;
            results.push(cc_line(&format!("{name} representative "), env, &s2)?);
        }
        for id in &lhs {
            let (p, (w, l)) =
                symmetries::equiv_class(Some(&parameters), env, &mut seen, &mut symc, &mut cache, pre, &reduction, *id).map_err(e)?;
            pre = p;
            let l: Vec<String> = l.iter().map(|(i, k)| format!("{i},{k}")).collect();
            results.push(format!("{name} equiv_class {id}: {w} [{}]", l.join(";")));
        }
        let mut seen2 = DynArray::create(1, false);
        let p = |i: usize| red.get(i).cloned().ok_or_else(KappaError::index_out_of_bounds);
        let gi = |i: usize| Ok(p(i)?.over_internal_states);
        let gb = |i: usize| Ok(p(i)?.over_binding_states);
        let gf = |i: usize| Ok(p(i)?.over_full_states);
        for sp in &species {
            let (p2, l) =
                pattern_group_action::equiv_class_of_a_species(Some(&parameters), env, &gi, &gb, &gf, &mut cache, pre, &mut seen2, sp)
                    .map_err(e)?;
            pre = p2;
            let l: Vec<String> = l.iter().map(|x| pr_cc(env, x)).collect::<Result<_, _>>()?;
            results.push(format!("{name} species class: {}", l.join(" ; ")));
        }
    }
    let mut info = symmetry_interface::init_bwd_bisim_info(maximal);
    let ccs: Vec<Vec<usize>> = env.rules.iter().map(|r| r.connected_components.clone()).collect();
    let pre = lkappa_group_action::saturate_domain_with_symmetric_patterns(false, false, env, &mut info, &ccs, PreEnv::of_env(env.domain()))
        .map_err(e)?;
    let (domain, _) = pattern::finalize(false, pattern::SharingLevel::NoSharing, pre, &env.contact_map).map_err(e)?;
    results.push(s(ocaml_compat::format::asprintf(
        "saturated %a",
        &mut [Arg::A(&mut |f: &mut Formatter| {
            let _ = domain.print(f, false);
        })],
    )
    .unwrap_or_default()));
    Ok(())
}

fn rust_answer(file: &str, syntax: &str, rate: &str, trace: bool) -> Value {
    flush_std();
    stdio::capture(true);
    let mut results = Vec::new();
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&mut results, file, syntax, rate, trace)));
    match r {
        Ok(Ok(())) => {}
        Ok(Err(x)) => results.push(format!("EXN {x}")),
        Err(_) => results.push("PANIC".into()),
    }
    flush_std();
    let (out, err) = stdio::capture(false).unwrap_or_default();
    let mut all = out;
    all.extend(err);
    json!({"results": results, "out": ostr(&all)})
}

/// the KaSa stage oracle is the patched one with the fix `ub`
fn oracle_has(ub: &str) -> bool {
    oracle_client::patched_kasa_dir().is_some_and(|d| {
        std::fs::read_to_string(d.join("KASA_PATCHES")).is_ok_and(|l| l.lines().any(|l| l.trim() == ub))
    })
}

/// UB-135: a rule rate with a subtraction (`... @ e1 - e2`)
fn has_minus_rate(file: &str) -> bool {
    std::fs::read_to_string(file).is_ok_and(|t| {
        t.lines().any(|l| {
            let l = l.split("//").next().unwrap_or("");
            !l.trim_start().starts_with('%') && l.split_once('@').is_some_and(|(_, r)| r.contains('-'))
        })
    })
}

fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return format!("{path}/{k}: missing in rust"),
                    Some(w) if v != w => return first_diff(v, w, &format!("{path}/{k}")),
                    _ => (),
                }
            }
            format!("{path}: keys differ")
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if v != w {
                    return first_diff(v, w, &format!("{path}/{i}"));
                }
            }
            format!("{path}: lengths {} vs {}", x.len(), y.len())
        }
        (Value::String(x), Value::String(y)) => {
            let i = x.bytes().zip(y.bytes()).take_while(|(c, d)| c == d).count();
            let lo = x[..i].rfind('\n').map_or(0, |k| k + 1);
            let ctx = |s: &str| s.get(lo..(i + 300).min(s.len())).unwrap_or("").to_string();
            format!("{path}: at byte {i}:\n--- ocaml\n{}\n--- rust\n{}", ctx(x), ctx(y))
        }
        _ => format!("{path}: {a} vs {b}"),
    }
}

#[test]
fn symmetries_vs_oracle_kasa_symmetries() {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(run_all)
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn run_all() {
    let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap();
    let models: Vec<(String, String)> = match std::env::var("KAPPA_SYM_MODELS") {
        Ok(f) => std::fs::read_to_string(f)
            .unwrap()
            .lines()
            .filter_map(|l| l.split_once('\t').map(|(a, b)| (a.to_string(), b.to_string())))
            .collect(),
        Err(_) => ["sym1/sym1.ka", "sym1_init/sym_init1.ka", "sym2/sym2.ka", "sym2_init/sym_init2.ka", "sym3/sym3.ka", "sym3_init/sym_init3.ka"]
            .iter()
            .map(|f| ("4".to_string(), repo.join("tests/integration/symmetries").join(f).to_string_lossy().into_owned()))
            .collect(),
    };
    let (shard, nshards) = std::env::var("KAPPA_SYM_SHARD")
        .ok()
        .and_then(|s| s.split_once('/').map(|(a, b)| (a.parse::<usize>().unwrap(), b.parse::<usize>().unwrap())))
        .unwrap_or((0, 1));
    let dir = std::env::var("KAPPA_SYM_OUT")
        .map_or_else(|_| std::env::temp_dir().join("kappa-sym-oracle"), std::path::PathBuf::from);
    std::fs::create_dir_all(dir.join("output")).unwrap();
    std::env::set_current_dir(&dir).unwrap();
    channel::init_ocaml_channels();
    let mut oracle = match Oracle::spawn_kasa("oracle_kasa_symmetries") {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let mut n = 0;
    let mut failures = Vec::new();
    let (ub135, ub136) = (oracle_has("UB-135"), oracle_has("UB-136"));
    let (mut known135, mut known136) = (0, 0);
    for (k, (syntax, file)) in models.iter().enumerate() {
        if k % nshards != shard {
            continue;
        }
        for rate in ["biochemist", "kasim", "divide_by_nbr_of_autos_in_lhs", "common"] {
            for trace in [false, true] {
                let req = json!({"file": file, "syntax": syntax, "rate": rate, "trace": trace});
                let expected = match oracle.call(&req) {
                    Ok(v) => v,
                    Err(e) => {
                        failures.push(format!("{file} {rate} {trace}: oracle failed: {e}"));
                        oracle = Oracle::spawn_kasa("oracle_kasa_symmetries").unwrap();
                        continue;
                    }
                };
                stdio::reset();
                let got = rust_answer(file, syntax, rate, trace);
                if std::env::var("KAPPA_SYM_TRACE").is_ok() {
                    eprintln!("REQ {req}\nOCAML {expected}\nRUST {got}");
                }
                n += 1;
                if expected != got && !ub135 && has_minus_rate(file) {
                    known135 += 1;
                } else if expected != got && !ub136 && trace && expected["results"] == got["results"] {
                    known136 += 1;
                } else if expected != got {
                    failures.push(format!("{file} rate={rate} trace={trace}: {}", first_diff(&expected, &got, "")));
                }
            }
        }
    }
    eprintln!(
        "symmetries_vs_oracle_kasa_symmetries: {n} runs, {} failures, {known135} KNOWN(UB-135), {known136} KNOWN(UB-136) (oracle has UB-135 {ub135}, UB-136 {ub136})",
        failures.len()
    );
    for f in failures.iter().take(8) {
        eprintln!("FAIL {f}");
    }
    assert!(failures.is_empty(), "{}", failures.iter().take(3).cloned().collect::<Vec<_>>().join("\n"));
}
