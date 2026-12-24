//! Port of `Counters_compiler` (core/grammar/counters_compiler.ml):
//! counters are compiled into chains of `__counter_agent` agents.
//!
//! OCaml lists are `Vec`s in list order (head first). OCaml evaluates
//! function arguments, tuples and constructor arguments right to left; the
//! port keeps that order wherever an error or a warning can be raised.
//!
//! **Stack overflow:** `add_incr` and `link_incr` recurse from 0 until they
//! reach their bound; with a negative bound OCaml recurses forever and dies
//! with `Stack_overflow`. Since the UB-11 fix (values and tests below the
//! counter minimum, maximum below the minimum: located errors) a negative
//! bound is unreachable; the port keeps the emulation (it runs the first
//! step, whose errors OCaml would raise first, and returns
//! [`stack_overflow`]). Very long but finite chains still overflow OCaml's
//! stack (non-tail recursion; the depth depends on the process stack size);
//! the port computes them, up to [`MAX_CHAIN`] agents, beyond which it
//! reports [`stack_overflow`] too.

use crate::ast::{
    Agent, AgentSig, ArrowNotation, Counter, CounterTest, EditNotation, MixExpr, ParametricAgent, ParsingCompil,
    Rule, RuleContent, RuleDef, Site,
};
use crate::lkappa_compiler::{AddLink, Warning};
use kappa_ds::error::{get, KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::CompareOp;
use kappa_sitegraph::counters_info::{get_counter_sig, CounterSig, CountersInfo};
use kappa_sitegraph::signature::{self, Signatures};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::lkappa::{
    max_link_id, raise_counter_misused, raise_if_modification, raise_not_enough_specified,
    raise_several_occurence_of_site, Link, RaPort, RuleAgent, RuleInternal, RuleMixture, Switching,
};
use kappa_terms::primitives::PrintExpr;
use kappa_terms::raw_mixture::{self, RawMixture};
use ocaml_compat::int63;
use std::collections::BTreeSet;

/// The error the port reports where OCaml overflows its stack
/// (`Printexc.to_string Stack_overflow`).
pub fn stack_overflow() -> KappaError {
    KappaError::Exn("Stack overflow".to_string())
}

/// Longest counter chain built before reporting [`stack_overflow`].
pub const MAX_CHAIN: i64 = 100_000;

/// `'a with_agent_counters`.
#[derive(Debug, Clone, PartialEq)]
pub struct WithCounters<A> {
    pub agent: A,
    pub counters: Vec<Option<(Counter, Switching)>>,
}

/// `cvar_value`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CvarValue {
    pub name: String,
    pub value: i64,
}

type Setup<A> = (Vec<A>, Vec<CvarValue>);

/// `combinations_of_var_setup` (`Exit` when `ls1` is empty).
fn combinations_of_var_setup<A: Clone>(ls1: Vec<Setup<A>>, ls2: Vec<(A, Vec<CvarValue>)>) -> KResult<Vec<Setup<A>>> {
    if ls1.is_empty() {
        return Err(KappaError::Exn("Stdlib.Exit".to_string()));
    }
    // built by prepending: collect then reverse
    let mut acc = Vec::new();
    for (a, cs) in &ls1 {
        for (b, ds) in &ls2 {
            let mut l = Vec::with_capacity(a.len() + 1);
            l.push(b.clone());
            l.extend(a.iter().cloned());
            let mut v = ds.clone();
            v.extend(cs.iter().cloned());
            acc.push((l, v));
        }
    }
    acc.reverse();
    Ok(acc)
}

fn update_id(values: &[CvarValue], s: &str, k: &MixExpr) -> KResult<MixExpr> {
    let m: Vec<&CvarValue> = values.iter().filter(|v| v.name == s).collect();
    match m.as_slice() {
        [v] => Ok(AlgExpr::Const(Nbr::I(v.value))),
        [] => Ok(k.clone()),
        _ => Err(KappaError::malformed(format!("Counter variable {s} appears twice in rule"), &Loc::dummy())),
    }
}

fn update_bool_expr(values: &[CvarValue], k: &BoolExpr<crate::ast::Mixture, String>) -> KResult<BoolExpr<crate::ast::Mixture, String>> {
    Ok(match k {
        BoolExpr::True | BoolExpr::False => k.clone(),
        BoolExpr::BinBoolOp(op, x, y) => {
            let y2 = update_bool_expr(values, &y.0)?;
            let x2 = update_bool_expr(values, &x.0)?;
            BoolExpr::BinBoolOp(*op, Box::new((x2, x.1.clone())), Box::new((y2, y.1.clone())))
        }
        BoolExpr::UnBoolOp(op, x) => BoolExpr::UnBoolOp(*op, Box::new((update_bool_expr(values, &x.0)?, x.1.clone()))),
        BoolExpr::CompareOp(op, x, y) => {
            let y2 = update_expr(values, &y.0)?;
            let x2 = update_expr(values, &x.0)?;
            BoolExpr::CompareOp(*op, Box::new((x2, x.1.clone())), Box::new((y2, y.1.clone())))
        }
    })
}

fn update_expr(values: &[CvarValue], k: &MixExpr) -> KResult<MixExpr> {
    let bx = |e: MixExpr, l: &Loc| Box::new((e, l.clone()));
    Ok(match k {
        AlgExpr::BinAlgOp(op, x, y) => {
            let y2 = update_expr(values, &y.0)?;
            let x2 = update_expr(values, &x.0)?;
            AlgExpr::BinAlgOp(*op, bx(x2, &x.1), bx(y2, &y.1))
        }
        AlgExpr::UnAlgOp(op, x) => AlgExpr::UnAlgOp(*op, bx(update_expr(values, &x.0)?, &x.1)),
        AlgExpr::If(c, y, n) => {
            let n2 = update_expr(values, &n.0)?;
            let y2 = update_expr(values, &y.0)?;
            let c2 = update_bool_expr(values, &c.0)?;
            AlgExpr::If(Box::new((c2, c.1.clone())), bx(y2, &y.1), bx(n2, &n.1))
        }
        AlgExpr::DiffToken(x, t) => AlgExpr::DiffToken(bx(update_expr(values, &x.0)?, &x.1), t.clone()),
        AlgExpr::DiffKappaInstance(x, m) => AlgExpr::DiffKappaInstance(bx(update_expr(values, &x.0)?, &x.1), m.clone()),
        AlgExpr::AlgVar(id) | AlgExpr::TokenId(id) => update_id(values, id, k)?,
        AlgExpr::StateAlgOp(_) | AlgExpr::Const(_) | AlgExpr::KappaInstance(_) => k.clone(),
    })
}

/// `update_rate`.
fn update_rate(values: &[CvarValue], (k, a): &Annoted<MixExpr>) -> KResult<Annoted<MixExpr>> {
    Ok((update_expr(values, k)?, a.clone()))
}

fn collect_expr(e: &MixExpr, acc: &mut BTreeSet<String>) {
    match e {
        AlgExpr::BinAlgOp(_, a, b) => {
            collect_expr(&a.0, acc);
            collect_expr(&b.0, acc);
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) | AlgExpr::DiffKappaInstance(a, _) => collect_expr(&a.0, acc),
        AlgExpr::If(c, y, n) => {
            collect_bool(&c.0, acc);
            collect_expr(&y.0, acc);
            collect_expr(&n.0, acc);
        }
        AlgExpr::AlgVar(id) | AlgExpr::TokenId(id) => {
            acc.insert(id.clone());
        }
        AlgExpr::StateAlgOp(_) | AlgExpr::Const(_) | AlgExpr::KappaInstance(_) => {}
    }
}

fn collect_bool(e: &BoolExpr<crate::ast::Mixture, String>, acc: &mut BTreeSet<String>) {
    match e {
        BoolExpr::True | BoolExpr::False => {}
        BoolExpr::BinBoolOp(_, a, b) => {
            collect_bool(&a.0, acc);
            collect_bool(&b.0, acc);
        }
        BoolExpr::UnBoolOp(_, a) => collect_bool(&a.0, acc),
        BoolExpr::CompareOp(_, a, b) => {
            collect_expr(&a.0, acc);
            collect_expr(&b.0, acc);
        }
    }
}

/// `prepare_agent rsites lsites`.
fn prepare_agent(rsites: &[Site<Counter>], lsites: Vec<Site<Counter>>) -> Vec<Site<Counter>> {
    // counters of the rhs, in reverse order
    let counters: Vec<&Counter> = rsites
        .iter()
        .rev()
        .filter_map(|s| match s {
            Site::Counter(c) => Some(&**c),
            Site::Port(_) => None,
        })
        .collect();
    counters.into_iter().fold(lsites, |mut sites, c| {
        let hit = sites.iter().position(|s| matches!(s, Site::Counter(c2) if c2.counter_name.0 == c.counter_name.0));
        match hit {
            Some(i) => {
                if let Site::Counter(c2) = &mut sites[i] {
                    c2.counter_delta = c.counter_delta.clone();
                }
            }
            None => sites.push(Site::Counter(Box::new(c.clone()))),
        }
        sites
    })
}

fn check_syntax(sites: &[Site<Counter>], f: impl Fn(&Counter) -> bool, error: &str) -> KResult<()> {
    for s in sites {
        if let Site::Counter(c) = s {
            if f(c) {
                return Err(KappaError::malformed(format!("Counter {}{error}", c.counter_name.0), &c.counter_name.1));
            }
        }
    }
    Ok(())
}

fn prepare_lhs_rule(rhs: &[Agent], lhs: &[Agent]) -> KResult<Vec<Agent>> {
    let mut out = Vec::new();
    let (mut r, mut l) = (rhs, lhs);
    loop {
        match (r, l) {
            ([ParametricAgent::Present(rna, rsites, _), rt @ ..], [ParametricAgent::Present(lna, lsites, b), lt @ ..]) => {
                check_syntax(lsites, |c| c.counter_delta.0 != 0, " has a modif in the lhs")?;
                check_syntax(rsites, |c| c.counter_test.is_some(), " has a test in the rhs")?;
                if rna.0 == lna.0 {
                    let lsites2 = prepare_agent(rsites, lsites.clone());
                    out.push(ParametricAgent::Present(lna.clone(), lsites2, *b));
                    r = rt;
                    l = lt;
                } else {
                    out.extend(l.iter().cloned());
                    return Ok(out);
                }
            }
            ([_, rt @ ..], [lagent @ ParametricAgent::Absent(_), lt @ ..]) => {
                out.push(lagent.clone());
                r = rt;
                l = lt;
            }
            ([ParametricAgent::Absent(_), rt @ ..], [lagent @ ParametricAgent::Present(_, lsites, _), lt @ ..]) => {
                check_syntax(lsites, |c| c.counter_delta.0 != 0, " has a modif in the lhs")?;
                out.push(lagent.clone());
                r = rt;
                l = lt;
            }
            ([], x) => {
                out.extend(x.iter().cloned());
                return Ok(out);
            }
            (_, []) => return Ok(out),
        }
    }
}

/// `prepare_counters`.
fn prepare_counters(rules: &[RuleDef<Rule>]) -> KResult<Vec<RuleDef<Rule>>> {
    rules
        .iter()
        .map(|(s, g, (r, a))| {
            let r2 = match &r.rewrite {
                RuleContent::Edit(_) => r.clone(),
                RuleContent::Arrow(content) => {
                    let rhs: Vec<Agent> = content.rhs.iter().flatten().cloned().collect();
                    let lhs: Vec<Agent> = content.lhs.iter().flatten().cloned().collect();
                    let lhs2 = prepare_lhs_rule(&rhs, &lhs)?;
                    Rule {
                        rewrite: RuleContent::Arrow(ArrowNotation { lhs: vec![lhs2], ..content.clone() }),
                        ..r.clone()
                    }
                }
            };
            Ok((s.clone(), g.clone(), (r2, a.clone())))
        })
        .collect()
}

/// `counters_signature s agents` (counters in reverse order; `Not_found`
/// when the agent has no signature).
fn counters_signature(s: &Annoted<String>, agents: &[AgentSig]) -> KResult<Vec<CounterSig>> {
    let found = agents.iter().find_map(|a| match a {
        ParametricAgent::Present(s2, sites, _) if s2.0 == s.0 => Some(sites),
        _ => None,
    });
    let sites = found.ok_or(KappaError::NotFound)?;
    Ok(sites
        .iter()
        .rev()
        .filter_map(|x| match x {
            Site::Counter(c) => Some((**c).clone()),
            Site::Port(_) => None,
        })
        .collect())
}

fn bounds(c: &CounterSig) -> KResult<(i64, i64)> {
    match (&c.counter_sig_min, &c.counter_sig_max) {
        (Some((Some(min), _)), Some((Some(max), _))) => Ok((*min, *max)),
        _ => Err(KappaError::malformed(
            "Invalid counter signature - have to specify min/max bound",
            &c.counter_sig_name.1,
        )),
    }
}

/// `split_cvar_counter_in_rules_per_value`.
fn split_cvar_counter_in_rules_per_value(
    var_name: &str,
    annot: &Loc,
    counter_delta: &Annoted<i64>,
    counter_def: &CounterSig,
) -> KResult<Vec<(Site<Counter>, Vec<CvarValue>)>> {
    let (min_value, max_value) = bounds(counter_def)?;
    let mut out = Vec::new();
    let mut value = min_value;
    while value <= max_value {
        let v = int63::add(value, counter_delta.0);
        if v <= max_value && v >= min_value {
            if out.len() as i64 >= MAX_CHAIN {
                return Err(stack_overflow());
            }
            out.push((
                Site::Counter(Box::new(Counter {
                    counter_name: counter_def.counter_sig_name.clone(),
                    counter_test: Some((CounterTest::Ceq(value), annot.clone())),
                    counter_delta: counter_delta.clone(),
                })),
                vec![CvarValue { name: var_name.to_string(), value }],
            ));
        }
        if value == int63::MAX_INT {
            // OCaml: [value + 1] wraps and the recursion never ends
            return Err(stack_overflow());
        }
        value += 1;
        if value - min_value > MAX_CHAIN {
            return Err(stack_overflow());
        }
    }
    Ok(out)
}

/// `has_counters`.
pub fn has_counters(compil: &ParsingCompil) -> bool {
    compil.signatures.iter().any(|a| match a {
        ParametricAgent::Absent(_) => false,
        ParametricAgent::Present(_, sites, _) => sites.iter().any(|s| matches!(s, Site::Counter(_))),
    })
}

fn split_site(
    warning: &mut Warning,
    ids: &BTreeSet<String>,
    defs: &[CounterSig],
    s: &Site<Counter>,
) -> KResult<Vec<(Site<Counter>, Vec<CvarValue>)>> {
    let c = match s {
        Site::Port(p) => return Ok(vec![(Site::Port(p.clone()), Vec::new())]),
        Site::Counter(c) => c,
    };
    let def = defs.iter().find(|d| d.counter_sig_name.0 == c.counter_name.0).ok_or(KappaError::NotFound)?;
    let (min_value, max_value) = bounds(def)?;
    let delta = c.counter_delta.0;
    let name = &c.counter_name;
    match &c.counter_test {
        Some((CounterTest::Ceq(value), _)) => {
            let v = int63::add(*value, delta);
            if (delta > 0 || min_value <= v) && (delta < 0 || v <= max_value) {
                Ok(vec![(Site::Counter(c.clone()), Vec::new())])
            } else if delta > 0 || min_value <= v {
                Err(KappaError::malformed(
                    format!("Counter {} becomes less than the   minimal value {min_value}", name.0),
                    &name.1,
                ))
            } else {
                Err(KappaError::malformed(
                    format!("Counter {} becomes greater than the maximal value {max_value}", name.0),
                    &name.1,
                ))
            }
        }
        Some((CounterTest::Clte(_), _)) => {
            Err(KappaError::internal("<= Should have been removed not implemented", &Loc::dummy()))
        }
        Some((CounterTest::Cgte(value), annot)) => {
            if int63::add(*value, delta) < min_value {
                return Err(KappaError::malformed(
                    format!("Counter {} becomes less than tha minimal value {min_value}", name.0),
                    &name.1,
                ));
            }
            if *value == min_value {
                let error = format!("Counter {}=>{min_value}  always holds", name.0);
                warning(annot, &mut |f| f.print_string(&error));
            }
            Ok(vec![(Site::Counter(c.clone()), Vec::new())])
        }
        Some((CounterTest::Cvar(var_name), annot)) if ids.contains(var_name) => {
            split_cvar_counter_in_rules_per_value(var_name, annot, &c.counter_delta, def)
        }
        None | Some((CounterTest::Cvar(_), _)) => {
            // OCaml: [abs delta + min_value]
            let t = if delta < 0 { int63::add(int63::wrap(delta.wrapping_abs()), min_value) } else { min_value };
            Ok(vec![(
                Site::Counter(Box::new(Counter {
                    counter_test: Some((CounterTest::Cgte(t), Loc::dummy())),
                    ..(**c).clone()
                })),
                Vec::new(),
            )])
        }
    }
}

fn split_sites(
    warning: &mut Warning,
    ids: &BTreeSet<String>,
    defs: &[CounterSig],
    sites: &[Site<Counter>],
) -> KResult<Vec<Setup<Site<Counter>>>> {
    match sites {
        [] => Ok(vec![(Vec::new(), Vec::new())]),
        [s, t @ ..] => {
            // right to left: the head site first
            let head = split_site(warning, ids, defs, s)?;
            let tail = split_sites(warning, ids, defs, t)?;
            combinations_of_var_setup(tail, head)
        }
    }
}

fn split_agent(
    warning: &mut Warning,
    ids: &BTreeSet<String>,
    signatures: &[AgentSig],
    a: &Agent,
) -> KResult<Vec<(Agent, Vec<CvarValue>)>> {
    match a {
        ParametricAgent::Absent(l) => Ok(vec![(ParametricAgent::Absent(l.clone()), Vec::new())]),
        ParametricAgent::Present(name, sites, m) => {
            let defs = counters_signature(name, signatures)?;
            let l = split_sites(warning, ids, &defs, sites)?;
            Ok(l.into_iter().map(|(s, v)| (ParametricAgent::Present(name.clone(), s, *m), v)).collect())
        }
    }
}

fn split_mixture(
    warning: &mut Warning,
    ids: &BTreeSet<String>,
    signatures: &[AgentSig],
    m: &[Agent],
) -> KResult<Vec<Setup<Agent>>> {
    match m {
        [] => Ok(vec![(Vec::new(), Vec::new())]),
        [a, t @ ..] => {
            let head = split_agent(warning, ids, signatures, a)?;
            let tail = split_mixture(warning, ids, signatures, t)?;
            combinations_of_var_setup(tail, head)
        }
    }
}

type RateUnPair = crate::ast::OptRateUn;

fn update_pair_rate(values: &[CvarValue], r: &RateUnPair) -> KResult<RateUnPair> {
    match r {
        None => Ok(None),
        Some(b) => {
            let (r1, r2) = &**b;
            let r2 = match r2 {
                None => None,
                Some(r) => Some(update_rate(values, r)?),
            };
            Ok(Some(Box::new((update_rate(values, r1)?, r2))))
        }
    }
}

fn split_rule(
    warning: &mut Warning,
    signatures: &[AgentSig],
    (rule_name, rule_guard, (rule, annot)): &RuleDef<Rule>,
) -> KResult<Vec<RuleDef<Rule>>> {
    let mix_lhs = match &rule.rewrite {
        RuleContent::Edit(c) => &c.mix,
        RuleContent::Arrow(c) => &c.lhs,
    };
    let mut exprs: Vec<Option<&Annoted<MixExpr>>> = vec![Some(&rule.k_def), rule.k_op.as_ref()];
    if let Some((a, b)) = rule.k_un.as_deref() {
        exprs.push(Some(a));
        exprs.push(b.as_ref());
    }
    if let Some((a, b)) = rule.k_op_un.as_deref() {
        exprs.push(Some(a));
        exprs.push(b.as_ref());
    }
    let mut ids = BTreeSet::new();
    for e in exprs.into_iter().flatten() {
        collect_expr(&e.0, &mut ids);
    }
    let flat: Vec<Agent> = mix_lhs.iter().flatten().cloned().collect();
    let setups = split_mixture(warning, &ids, signatures, &flat)?;
    let mut out = Vec::with_capacity(setups.len());
    for (lhs, values) in setups {
        let k_def = update_rate(&values, &rule.k_def)?;
        let k_un = update_pair_rate(&values, &rule.k_un)?;
        let k_op = match &rule.k_op {
            None => None,
            Some(r) => Some(update_rate(&values, r)?),
        };
        let k_op_un = update_pair_rate(&values, &rule.k_op_un)?;
        let lhs = vec![lhs];
        let new_name = if values.is_empty() {
            rule_name.clone()
        } else {
            let s = values.iter().fold(String::new(), |acc, v| format!("{}{acc}", v.value));
            rule_name.as_ref().map(|(n, l)| (format!("{n}__{s}"), l.clone()))
        };
        let rewrite = match &rule.rewrite {
            RuleContent::Edit(c) => RuleContent::Edit(EditNotation { mix: lhs, ..c.clone() }),
            RuleContent::Arrow(c) => RuleContent::Arrow(ArrowNotation { lhs, ..c.clone() }),
        };
        out.push((
            new_name,
            rule_guard.clone(),
            (Rule { rewrite, bidirectional: rule.bidirectional, k_def, k_un, k_op, k_op_un }, annot.clone()),
        ));
    }
    Ok(out)
}

/// `split_counter_variables_into_separate_rules ~warning ~debug_mode`.
pub fn split_counter_variables_into_separate_rules(
    warning: &mut Warning,
    debug_mode: bool,
    mut compil: ParsingCompil,
) -> KResult<ParsingCompil> {
    // OCaml `{ compil with rules }` shares the rest; the old rules are dead once prepared.
    let rules = prepare_counters(&std::mem::take(&mut compil.rules))?;
    // fold_left (split @ acc) then rev
    let mut acc: Vec<RuleDef<Rule>> = Vec::new();
    for r in &rules {
        let mut s = split_rule(warning, &compil.signatures, r)?;
        s.extend(acc);
        acc = s;
    }
    acc.reverse();
    if debug_mode {
        // `Format.printf "@.ast rules@."; List.iter (Format.printf "@.%s = %a"
        // label Ast.print_ast_rule r)`
        ocaml_compat::stdio::with_out(|f| {
            f.print_newline();
            f.print_string("ast rules");
            f.print_newline();
            for (s, _, (r, _)) in &acc {
                f.print_newline();
                f.print_string(s.as_ref().map_or("", |(l, _)| l.as_str()));
                f.print_string(" = ");
                crate::ast::print_ast_rule(f, r);
            }
        });
    }
    Ok(ParsingCompil { rules: acc, ..compil })
}

/// `make_counter_agent sigs (is_first, (dst, ra_erased)) (is_last, equal) i j loc created`.
#[allow(clippy::too_many_arguments)]
fn make_counter_agent(
    sigs: &Signatures,
    (is_first, (dst, ra_erased)): (bool, ((usize, usize), bool)),
    (is_last, equal): (bool, bool),
    i: i64,
    j: i64,
    loc: &Loc,
    created: bool,
) -> KResult<RuleAgent> {
    let info = sigs.get_counter_agent_info()?;
    let (port_b, port_a) = info.ports;
    let ra_type = info.id;
    let mut ra_ports: Vec<RaPort> = vec![((Link::LnkFree, loc.clone()), Switching::Maintained); info.arity];
    let before_switch = if is_first {
        if created {
            Switching::Linked(i)
        } else if ra_erased {
            Switching::Erased
        } else {
            Switching::Maintained
        }
    } else {
        Switching::Maintained
    };
    let before = if is_first { Link::LnkValue(i, dst) } else { Link::LnkValue(i, (ra_type, port_a)) };
    *ra_ports.get_mut(port_b).ok_or_else(KappaError::index_out_of_bounds)? = ((before, loc.clone()), before_switch);
    let after = if is_last && equal {
        Link::LnkFree
    } else if is_last {
        Link::LnkAny
    } else {
        Link::LnkValue(j, (ra_type, port_b))
    };
    *ra_ports.get_mut(port_a).ok_or_else(KappaError::index_out_of_bounds)? =
        ((after, loc.clone()), if ra_erased { Switching::Erased } else { Switching::Maintained });
    let ra_ints = vec![RuleInternal::IAny; info.arity];
    Ok(RuleAgent {
        ra_type,
        ra_erased,
        ra_syntax: Some((ra_ports.clone(), ra_ints.clone())),
        ra_ports,
        ra_ints,
    })
}

#[allow(clippy::too_many_arguments)]
fn raw_counter_agent(
    (is_first, first_link): (bool, i64),
    (is_last, last_link): (bool, i64),
    i: i64,
    j: i64,
    sigs: &Signatures,
    equal: bool,
) -> KResult<raw_mixture::Agent> {
    let info = sigs.get_counter_agent_info()?;
    let (port_b, port_a) = info.ports;
    let mut ports = vec![raw_mixture::Link::Free; info.arity];
    let mut internals = Vec::with_capacity(info.arity);
    for k in 0..info.arity {
        internals.push(sigs.default_internal_state(info.id, k)?);
    }
    let before = if is_first { raw_mixture::Link::Val(first_link) } else { raw_mixture::Link::Val(i) };
    *ports.get_mut(port_b).ok_or_else(KappaError::index_out_of_bounds)? = before;
    let after = if is_last && equal {
        raw_mixture::Link::Free
    } else if is_last {
        raw_mixture::Link::Val(last_link)
    } else {
        raw_mixture::Link::Val(j)
    };
    *ports.get_mut(port_a).ok_or_else(KappaError::index_out_of_bounds)? = after;
    Ok(raw_mixture::Agent { a_type: info.id, a_ports: ports, a_ints: internals })
}

/// `add_incr i first_link last_link min_value delta equal sigs` from `i = 0`.
fn add_incr(first_link: i64, last_link: i64, delta: i64, equal: bool, sigs: &Signatures) -> KResult<RawMixture> {
    let mut out = Vec::new();
    let mut i: i64 = 0;
    while i != delta {
        if delta < 0 || i >= MAX_CHAIN {
            // OCaml never reaches [delta]: the first step's errors, then the overflow
            if i == 0 {
                raw_counter_agent((true, first_link), (i == int63::sub(delta, 1), last_link), first_link, first_link, sigs, equal)?;
            }
            return Err(stack_overflow());
        }
        let is_first = i == 0;
        let is_last = i == int63::sub(delta, 1);
        out.push(raw_counter_agent(
            (is_first, first_link),
            (is_last, last_link),
            int63::add(first_link, i),
            int63::add(int63::add(first_link, i), 1),
            sigs,
            equal,
        )?);
        i += 1;
    }
    Ok(out)
}

/// `link_incr sigs 0 nb ag_info equal link loc min_value delta`.
#[allow(clippy::too_many_arguments)]
fn link_incr(
    sigs: &Signatures,
    nb: i64,
    ag_info: ((usize, usize), bool),
    equal: bool,
    link: i64,
    loc: &Loc,
    delta: i64,
) -> KResult<RuleMixture> {
    let mut out = Vec::new();
    let mut i: i64 = 0;
    while i != nb {
        let is_first = i == 0;
        let is_last = i == int63::sub(nb, 1);
        let ra = make_counter_agent(
            sigs,
            (is_first, ag_info),
            (is_last, equal),
            int63::add(link, i),
            int63::add(int63::add(link, i), 1),
            loc,
            delta > 0,
        )?;
        if nb < 0 || i >= MAX_CHAIN {
            return Err(stack_overflow());
        }
        out.push(ra);
        i += 1;
    }
    Ok(out)
}

/// `erase_incr sigs 0 incrs delta link`, in place.
fn erase_incr(sigs: &Signatures, incrs: &mut [RuleAgent], delta: i64, link: i64) -> KResult<()> {
    let info = sigs.get_counter_agent_info()?;
    let port_b = info.ports.0;
    let abs_delta = int63::wrap(delta.wrapping_abs());
    for (i, incr) in incrs.iter_mut().enumerate() {
        if i as i64 == abs_delta {
            let p = incr.ra_ports.get_mut(port_b).ok_or_else(KappaError::index_out_of_bounds)?;
            p.1 = Switching::Linked(link);
            return Ok(());
        }
        for p in incr.ra_ports.iter_mut() {
            p.1 = Switching::Erased;
        }
        incr.ra_erased = true;
    }
    Ok(())
}

/// `counter_becomes_port sigs ra port_id counter_def counter start_link_nb`
/// (writes `ra.ra_ports.(port_id)` in place).
fn counter_becomes_port(
    sigs: &Signatures,
    ra: &mut RuleAgent,
    port_id: usize,
    counter_def: &CounterSig,
    counter: &Counter,
    start_link_nb: i64,
) -> KResult<((RuleMixture, RawMixture), i64)> {
    let (min_value, _) = bounds(counter_def)?;
    let loc = &counter.counter_name.1;
    let (delta, loc_delta) = (&counter.counter_delta.0, &counter.counter_delta.1);
    let delta = *delta;
    let counter_test = counter.counter_test.as_ref().ok_or_else(|| {
        KappaError::internal(format!("Counter {} should have a test by now", counter.counter_name.0), loc)
    })?;
    let (test, equal) = match &counter_test.0 {
        CounterTest::Cvar(_) => {
            return Err(KappaError::internal(
                format!(
                    "Counter {} defines a variable, which should have been replaced by CEQ conditions after rule splitting",
                    counter.counter_name.0
                ),
                &counter_test.1,
            ))
        }
        CounterTest::Ceq(j) => (*j, true),
        CounterTest::Cgte(j) => (*j, false),
        CounterTest::Clte(_) => {
            return Err(KappaError::internal("PORT : <= should have been removed, not implemented", &Loc::dummy()))
        }
    };
    // UB-11/UB-12: a test below the minimum made a chain of negative length
    // (Stack overflow) or of length 0 (a dangling link)
    if test < min_value {
        return Err(KappaError::malformed(
            format!("Counter {} is tested below its minimal value {min_value}", counter.counter_name.0),
            &counter_test.1,
        ));
    }
    let start_link_for_created = int63::add(start_link_nb, int63::add(int63::sub(test, min_value), 1));
    let link_for_erased = int63::add(start_link_nb, int63::wrap(delta.wrapping_abs()));
    let ag_info = ((port_id, ra.ra_type), ra.ra_erased);
    let mut test_incr =
        link_incr(sigs, int63::sub(int63::add(test, 1), min_value), ag_info, equal, start_link_nb, loc, delta)?;
    if delta < 0 {
        erase_incr(sigs, &mut test_incr, delta, link_for_erased)?;
    }
    let created = if delta > 0 { add_incr(start_link_for_created, start_link_nb, delta, false, sigs)? } else { Vec::new() };
    if int63::add(test, delta) < min_value {
        return Err(KappaError::internal("Counter test + delta should be greater than min_value", loc_delta));
    }
    let switch = if delta == 0 {
        if ra.ra_erased {
            Switching::Erased
        } else {
            Switching::Maintained
        }
    } else if delta > 0 {
        Switching::Linked(start_link_for_created)
    } else {
        Switching::Linked(link_for_erased)
    };
    let info = sigs.get_counter_agent_info()?;
    let port_b = info.ports.0;
    *ra.ra_ports.get_mut(port_id).ok_or_else(KappaError::index_out_of_bounds)? =
        ((Link::LnkValue(start_link_nb, (port_b, info.id)), loc.clone()), switch);
    let positive = if delta < 0 { 0 } else { delta };
    let new_link_nb = int63::sub(int63::add(int63::add(int63::add(start_link_nb, 1), test), positive), min_value);
    Ok(((test_incr, created), new_link_nb))
}

fn compile_counter_in_rule_agent(
    sigs: &Signatures,
    counters_defs: &[Option<CounterSig>],
    ra_: &mut WithCounters<RuleAgent>,
    lnk_nb: i64,
) -> KResult<(RuleMixture, RawMixture, i64)> {
    let mut incrs: Vec<(RuleMixture, RawMixture)> = Vec::new(); // prepended in OCaml
    let mut lnk_nb = lnk_nb;
    for id in 0..ra_.counters.len() {
        let Some((counter, _)) = ra_.counters[id].clone() else { continue };
        match get(counters_defs, id)? {
            None => {
                return Err(KappaError::internal("SIGNATURE of COUNTERS IS NOT INITIALIZED", &Loc::dummy()));
            }
            Some(cs) => {
                let (new_incrs, n) = counter_becomes_port(sigs, &mut ra_.agent, id, cs, &counter, lnk_nb)?;
                incrs.push(new_incrs);
                lnk_nb = n;
            }
        }
    }
    // List.fold_left (fun (als, bls) (a, b) -> a @ als, b @ bls) ([], []) incrs
    // with incrs = reverse of push order
    let (mut als, mut bls) = (Vec::new(), Vec::new());
    for (a, b) in incrs.into_iter().rev() {
        let mut a = a;
        a.extend(als);
        als = a;
        let mut b = b;
        b.extend(bls);
        bls = b;
    }
    Ok((als, bls, lnk_nb))
}

fn compile_counter_in_raw_agent(
    sigs: &Signatures,
    counters_info: &CountersInfo,
    raw_: &mut WithCounters<raw_mixture::Agent>,
    lnk_nb: i64,
) -> KResult<(RawMixture, i64)> {
    let mut acc: RawMixture = Vec::new();
    let mut lnk_nb = lnk_nb;
    for port_id in 0..raw_.counters.len() {
        let Some((c, _)) = raw_.counters[port_id].clone() else { continue };
        let agent_name = sigs.agent_of_num(raw_.agent.a_type)?.to_string();
        match &c.counter_test {
            None => {
                return Err(raise_not_enough_specified("counter", "left", &agent_name, &c.counter_name.0, &c.counter_name.1))
            }
            Some((test, test_loc)) => match test {
                CounterTest::Cgte(_) | CounterTest::Clte(_) | CounterTest::Cvar(_) => {
                    return Err(raise_not_enough_specified(
                        "counter",
                        "left",
                        &agent_name,
                        &c.counter_name.0,
                        &c.counter_name.1,
                    ))
                }
                CounterTest::Ceq(j) => {
                    let cs = get_counter_sig(None, sigs, counters_info, raw_.agent.a_type, port_id)?;
                    let min_value = match &cs.counter_sig_min {
                        None | Some((None, _)) => {
                            return Err(KappaError::internal(
                                format!(
                                    "Counter {} of agent {} should have a lower bound",
                                    c.counter_name.0, agent_name
                                ),
                                &Loc::dummy(),
                            ))
                        }
                        Some((Some(m), _)) => *m,
                    };
                    // UB-11/UB-12: a value below the minimum made a chain of
                    // negative length (Stack overflow) or of length 0 (a
                    // dangling link); checked before the port is written
                    if *j < min_value {
                        return Err(KappaError::malformed(
                            format!(
                                "Counter {} of agent {} is less than its minimal value {min_value}",
                                c.counter_name.0, agent_name
                            ),
                            test_loc,
                        ));
                    }
                    *raw_.agent.a_ports.get_mut(port_id).ok_or_else(KappaError::index_out_of_bounds)? =
                        raw_mixture::Link::Val(lnk_nb);
                    let corrected_j = int63::sub(*j, min_value);
                    let final_lnk_nb = int63::add(lnk_nb, corrected_j);
                    let incrs = add_incr(lnk_nb, final_lnk_nb, int63::add(corrected_j, 1), true, sigs)?;
                    acc.extend(incrs);
                    lnk_nb = int63::add(final_lnk_nb, 1);
                }
            },
        }
    }
    Ok((acc, lnk_nb))
}

/// `compile_counter_in_rule sigs counters_info mix created` (`mix` and
/// `created` in list order). With counters, OCaml returns the agents of
/// `mix` and `created` **reversed** (`rev_map_append`), reproduced.
pub fn compile_counter_in_rule(
    sigs: &Signatures,
    counters_info: &CountersInfo,
    mut mix: Vec<WithCounters<RuleAgent>>,
    mut created: Vec<WithCounters<raw_mixture::Agent>>,
) -> KResult<(RuleMixture, RawMixture)> {
    let mut has = false;
    for ra in &mix {
        if signature::has_counter(sigs.get(ra.agent.ra_type)?) {
            has = true;
            break;
        }
    }
    let has = has || created.iter().any(|r| r.counters.iter().any(Option::is_some));
    if !has {
        return Ok((mix.into_iter().map(|r| r.agent).collect(), created.into_iter().map(|r| r.agent).collect()));
    }
    let lnk_nb = mix.iter().fold(0, |m, r| m.max(max_link_id(std::slice::from_ref(&r.agent))));
    let (mut incrs, mut incrs_created, mut lnk) = (Vec::new(), Vec::new(), int63::add(lnk_nb, 1));
    for ra_ in mix.iter_mut() {
        let defs = get(counters_info, ra_.agent.ra_type)?;
        let (a, b, l) = compile_counter_in_rule_agent(sigs, defs, ra_, lnk)?;
        let mut a = a;
        a.extend(incrs);
        incrs = a;
        let mut b = b;
        b.extend(incrs_created);
        incrs_created = b;
        lnk = int63::add(l, 1);
    }
    let mut incrs_created2: RawMixture = Vec::new();
    let mut lnk2 = int63::add(lnk, 1);
    for raw_ in created.iter_mut() {
        let (n, l) = compile_counter_in_raw_agent(sigs, counters_info, raw_, lnk2)?;
        let mut n = n;
        n.extend(incrs_created2);
        incrs_created2 = n;
        lnk2 = l;
    }
    let mut r_mix: RuleMixture = mix.into_iter().rev().map(|r| r.agent).collect();
    r_mix.extend(incrs);
    let mut raw: RawMixture = created.into_iter().rev().map(|r| r.agent).collect();
    raw.extend(incrs_created);
    raw.extend(incrs_created2);
    Ok((r_mix, raw))
}

fn rule_agent_with_max_counter(sigs: &Signatures, c: &CounterSig, agent_type: &Annoted<String>) -> KResult<RuleMixture> {
    let (agent_name, loc_ag) = (&agent_type.0, &agent_type.1);
    let ag_id = sigs.num_of_agent(agent_name, loc_ag)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ports: Vec<RaPort> = vec![((Link::LnkAny, Loc::dummy()), Switching::Maintained); arity];
    let internals = vec![RuleInternal::IAny; arity];
    let c_na = &c.counter_sig_name;
    let c_id = signature::num_of_site(Some(agent_name), &c_na.0, &c_na.1, sign)?;
    let (max_val, loc) = match &c.counter_sig_max {
        Some((Some(m), l)) => (*m, l.clone()),
        _ => {
            return Err(KappaError::internal(
                format!("Counter {} in {agent_name} should have an upper bound", c_na.0),
                loc_ag,
            ))
        }
    };
    let max_val2 = int63::add(max_val, 1);
    let min_value = match &c.counter_sig_min {
        Some((Some(m), _)) => *m,
        _ => {
            return Err(KappaError::internal(
                format!("Counter {} in {agent_name} should have a lower bound", c_na.0),
                loc_ag,
            ))
        }
    };
    // UB-11: a maximum below the minimum (`c{=5/+=2}`) made a chain of
    // negative length (Stack overflow) or of length 0 (a dangling link)
    if max_val < min_value {
        return Err(KappaError::malformed(
            format!(
                "Counter {} of agent {agent_name} has a maximal value {max_val} less than its minimal value {min_value}",
                c_na.0
            ),
            &loc,
        ));
    }
    let incrs =
        link_incr(sigs, int63::sub(int63::add(max_val2, 1), min_value), ((c_id, ag_id), false), false, 1, &loc, -1)?;
    let info = sigs.get_counter_agent_info()?;
    let port_b = info.ports.0;
    *ports.get_mut(c_id).ok_or_else(KappaError::index_out_of_bounds)? =
        ((Link::LnkValue(1, (port_b, info.id)), loc), Switching::Maintained);
    let ra = RuleAgent {
        ra_type: ag_id,
        ra_erased: false,
        ra_syntax: Some((ports.clone(), internals.clone())),
        ra_ports: ports,
        ra_ints: internals,
    };
    let mut out = vec![ra];
    out.extend(incrs);
    Ok(out)
}

fn counter_perturbation(
    sigs: &Signatures,
    c: &CounterSig,
    agent_type: &Annoted<String>,
) -> KResult<crate::compiled::CompiledPerturbation> {
    use crate::ast::ModifExpr;
    let annot = &c.counter_sig_name.1;
    let filename = vec![PrintExpr::StrPexpr(("counter_perturbation.ka".to_string(), annot.clone()))];
    let stop_message = format!("Counter {} of agent {} reached maximum", c.counter_sig_name.0, agent_type.0);
    let mods = vec![
        ModifExpr::Print(Vec::new(), vec![PrintExpr::StrPexpr((String::new(), annot.clone()))]),
        ModifExpr::Print(Vec::new(), vec![PrintExpr::StrPexpr((stop_message, annot.clone()))]),
        ModifExpr::Stop(filename),
    ];
    let val = AlgExpr::KappaInstance(rule_agent_with_max_counter(sigs, c, agent_type)?);
    let pre = BoolExpr::CompareOp(
        CompareOp::Equal,
        Box::new((val, annot.clone())),
        Box::new((AlgExpr::Const(Nbr::I(1)), annot.clone())),
    );
    Ok((
        (None, Some((pre, agent_type.1.clone())), mods, Some((BoolExpr::False, Loc::dummy()))),
        agent_type.1.clone(),
    ))
}

/// `counters_perturbations sigs [ast_sigs]` (prepended: reverse order).
pub fn counters_perturbations(sigs: &Signatures, ast_sigs: &[AgentSig]) -> KResult<Vec<crate::compiled::CompiledPerturbation>> {
    let mut acc = Vec::new();
    for a in ast_sigs {
        if let ParametricAgent::Present(agent_type, sites, _) = a {
            for s in sites {
                if let Site::Counter(c) = s {
                    acc.push(counter_perturbation(sigs, c, agent_type)?);
                }
            }
        }
    }
    acc.reverse();
    Ok(acc)
}

/// `add_counter_to_contact_map sigs add_link_contact_map`.
pub fn add_counter_to_contact_map(sigs: &Signatures, add_link: &mut AddLink) -> KResult<()> {
    let info = sigs.get_counter_agent_info()?;
    let (port_b, port_a) = info.ports;
    add_link(info.id, port_a, info.id, port_b)
}

/// `annotate_dropped_counters sign ast_counters ra arity agent_name None`.
pub fn annotate_dropped_counters(
    sign: &kappa_sitegraph::signature::Signature,
    ast_counters: &[Counter],
    ra: RuleAgent,
    arity: usize,
    agent_name: &str,
) -> KResult<WithCounters<RuleAgent>> {
    let mut ra_counters: Vec<Option<(Counter, Switching)>> = vec![None; arity];
    let mut pset = BTreeSet::new();
    for c in ast_counters {
        let port_id = signature::num_of_site(Some(agent_name), &c.counter_name.0, &c.counter_name.1, sign)?;
        if signature::counter_of_site_id(port_id, sign)?.is_none() {
            return Err(raise_counter_misused(agent_name, &c.counter_name.0, &c.counter_name.1));
        }
        if !pset.insert(port_id) {
            return Err(raise_several_occurence_of_site(agent_name, &c.counter_name.0, &c.counter_name.1));
        }
        if c.counter_delta.0 != 0 {
            raise_if_modification(&c.counter_delta.1, &Some(c.counter_delta.0))?;
        }
        *ra_counters.get_mut(port_id).ok_or_else(KappaError::index_out_of_bounds)? = Some((c.clone(), Switching::Erased));
    }
    Ok(WithCounters { agent: ra, counters: ra_counters })
}

/// `annotate_edit_counters sigs agent_type counters ra add_link_contact_map`.
pub fn annotate_edit_counters(
    sigs: &Signatures,
    agent_type: &Annoted<String>,
    counters: &[Counter],
    ra: RuleAgent,
    add_link: &mut AddLink,
) -> KResult<WithCounters<RuleAgent>> {
    let agent_name = &agent_type.0;
    let ag_id = sigs.num_of_agent(agent_name, &agent_type.1)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ra_counters: Vec<Option<(Counter, Switching)>> = vec![None; arity];
    let mut pset = BTreeSet::new();
    for c in counters {
        let port_id = signature::num_of_site(Some(agent_name), &c.counter_name.0, &c.counter_name.1, sign)?;
        if signature::counter_of_site_id(port_id, sign)?.is_none() {
            return Err(raise_counter_misused(agent_name, &c.counter_name.0, &c.counter_name.1));
        }
        if !pset.insert(port_id) {
            return Err(raise_several_occurence_of_site(agent_name, &c.counter_name.0, &c.counter_name.1));
        }
        let info = sigs.get_counter_agent_info()?;
        add_link(ag_id, port_id, info.id, info.ports.0)?;
        *ra_counters.get_mut(port_id).ok_or_else(KappaError::index_out_of_bounds)? =
            Some((c.clone(), Switching::Maintained));
    }
    Ok(WithCounters { agent: ra, counters: ra_counters })
}

/// `annotate_counters_with_diff sigs agent_type lc rc ra add_link_contact_map`.
pub fn annotate_counters_with_diff(
    sigs: &Signatures,
    agent_type: &Annoted<String>,
    lc: &[Counter],
    rc: &[Counter],
    ra: RuleAgent,
    add_link: &mut AddLink,
) -> KResult<WithCounters<RuleAgent>> {
    let (agent_name, loc) = (&agent_type.0, &agent_type.1);
    let ag_id = sigs.num_of_agent(agent_name, loc)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ra_counters: Vec<Option<(Counter, Switching)>> = vec![None; arity];
    let mut rc_r: Vec<Counter> = rc.to_vec();
    let mut cset = BTreeSet::new();
    for c in lc {
        let (na, pos) = (&c.counter_name.0, &c.counter_name.1);
        let c_id = signature::num_of_site(Some(agent_name), na, pos, sign)?;
        if !cset.insert(c_id) {
            return Err(raise_several_occurence_of_site(agent_name, na, pos));
        }
        let (hit, rest): (Vec<Counter>, Vec<Counter>) = rc_r.into_iter().partition(|p| p.counter_name.0 == *na);
        rc_r = rest;
        if hit.len() >= 2 {
            return Err(raise_several_occurence_of_site(agent_name, na, pos));
        }
        let info = sigs.get_counter_agent_info()?;
        add_link(ag_id, c_id, info.id, info.ports.0)?;
        *ra_counters.get_mut(c_id).ok_or_else(KappaError::index_out_of_bounds)? =
            Some((c.clone(), Switching::Maintained));
    }
    for c in &rc_r {
        signature::num_of_site(Some(agent_name), &c.counter_name.0, &c.counter_name.1, sign)?;
    }
    if !rc.is_empty() && !rc_r.is_empty() {
        return Err(KappaError::internal(format!("Counters in {agent_name} should have tests by now"), loc));
    }
    Ok(WithCounters { agent: ra, counters: ra_counters })
}

/// `annotate_created_counters sigs agent_type counter_list add_link_contact_map ra`.
pub fn annotate_created_counters(
    sigs: &Signatures,
    agent_type: &Annoted<String>,
    counter_list: &[Counter],
    add_link: &mut AddLink,
    ra: raw_mixture::Agent,
) -> KResult<WithCounters<raw_mixture::Agent>> {
    let agent_name = &agent_type.0;
    let agent_id = sigs.num_of_agent(agent_name, &agent_type.1)?;
    let sign = sigs.get(agent_id)?;
    let arity = sigs.arity(agent_id)?;
    let mut ra_counters: Vec<Option<(Counter, Switching)>> = vec![None; arity];
    for (port_id, slot) in ra_counters.iter_mut().enumerate() {
        if let Some(ci) = signature::counter_of_site_id(port_id, sign)? {
            let counter_name = signature::site_of_num(port_id, sign)?;
            *slot = Some(match counter_list.iter().find(|c| c.counter_name.0 == counter_name) {
                Some(c) => (
                    Counter {
                        counter_name: c.counter_name.clone(),
                        counter_test: c.counter_test.clone(),
                        counter_delta: (0, Loc::dummy()),
                    },
                    Switching::Maintained,
                ),
                None => (
                    Counter {
                        counter_name: (counter_name.to_string(), Loc::dummy()),
                        counter_test: Some((CounterTest::Ceq(ci.counter_default_value), Loc::dummy())),
                        counter_delta: (0, Loc::dummy()),
                    },
                    Switching::Maintained,
                ),
            });
        }
    }
    let mut pset = BTreeSet::new();
    for c in counter_list {
        let port_id = signature::num_of_site(Some(agent_name), &c.counter_name.0, &c.counter_name.1, sign)?;
        match signature::counter_of_site_id(port_id, sign)? {
            None => return Err(raise_counter_misused(agent_name, &c.counter_name.0, &c.counter_name.1)),
            Some(_) => {
                if !pset.insert(port_id) {
                    return Err(raise_several_occurence_of_site(agent_name, &c.counter_name.0, &c.counter_name.1));
                }
                let info = sigs.get_counter_agent_info()?;
                add_link(agent_id, port_id, info.id, info.ports.0)?;
                *ra_counters.get_mut(port_id).ok_or_else(KappaError::index_out_of_bounds)? =
                    Some((c.clone(), Switching::Maintained));
            }
        }
    }
    Ok(WithCounters { agent: ra, counters: ra_counters })
}
