//! Port of core/KaSa_rep/influence_map/algebraic_construction.ml
//! (`Algebraic_construction`): the Medium accuracy influence map, which
//! keeps an influence label `[i -> j]` only when the agent `i` of the
//! first rule (rhs for the wake-up map, lhs for the inhibition map) and
//! the agent `j` of the second rule's lhs (or variable) can be glued into
//! a consistent overlap (`check`). `filter_influence_high` needs the
//! reachability analysis (Phase 8c) and is not ported here.
//!
//! Faithfulness points:
//! * The OCaml local exception `False` is raised in `check_interface` (an
//!   `Unknown_agent` on either side, a `Dead_agent` on the second side
//!   when dead agents are not allowed) with no handler around it: it
//!   escapes `filter_influence` (UB-107), as
//!   `Kappa_influence_map.Algebraic_construction.False(_)`. The `False`
//!   raised by the interface / bond checks of `deal_with` is caught there.
//! * The callbacks of the interface / bond iterations never change the
//!   error log, so the iterations are plain loops in key order with an
//!   early exit where OCaml raises `False`.
//! * Two dead agents: the result of `deal_with` is ignored and `true` is
//!   returned (UB-108).
//! * `get_var` returns the error log `filter_influence` was called with
//!   (a closure over its argument), dropping what the fold logged so far
//!   (UB-106).
//! * `with Exit` around `filter_couple` is dead code (nothing raises
//!   `Exit` there; a safe-mode warning raises `Uncaught_exception`, which
//!   escapes, as in OCaml).

use crate::frontend::cckappa_sig::{Agent, Compil, EnrichedRule, EnrichedVariable, IntervalAgent, KappaHandler, Mixture, Port, SiteAddress};
use crate::frontend::ckappa_sig::{CAgentId, CRuleId, Direction, Interval, SiteMap};
use crate::frontend::handler;
use crate::frontend::influence_labels as labels;
use crate::frontend::quark_type::InfluenceMap;
use crate::ok;
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_params::exception::{raise, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::alg_expr::AlgExpr;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::map as wmap;
use std::collections::HashMap;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/influence_map/algebraic_construction.ml";

/// `Printexc.to_string` of the escaping `False`
const FALSE: &str = "Kappa_influence_map.Algebraic_construction.False(_)";

fn escape_false() -> ! {
    raise(Exn::Other(FALSE.to_string()))
}

/// `complete_interface parameters error handler proper_agent`: a created
/// agent gets the sites of its signature it does not document (state 0,
/// free if it is a binding site)
pub fn complete_interface(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    proper_agent: &IntervalAgent,
) -> (Errors, IntervalAgent) {
    if !proper_agent.is_created {
        return (error, proper_agent.clone());
    }
    let site_list: Vec<i64> = proper_agent.agent_interface.keys();
    let (error, missing_sites) =
        handler::complementary_interface(parameters, error, handler, proper_agent.agent_name, &site_list);
    let mut interface = proper_agent.agent_interface.clone();
    let mut error = error;
    for site in missing_sites {
        let (e, is_binding_site) = handler::is_binding_site(parameters, error, handler, proper_agent.agent_name, site);
        let port = Port {
            site_name: site,
            site_position: Loc::dummy(),
            site_free: if is_binding_site { Some(true) } else { None },
            site_state: Interval { min: Some(0), max: Some(0) },
        };
        let (e, i) = wmap::add(parameters, e, site, port, &interface);
        error = e;
        interface = i;
    }
    let mut a = proper_agent.clone();
    a.agent_interface = interface;
    (error, a)
}

type Inj = Map<CAgentId, CAgentId>;
/// an OCaml list of pairs, head last
type ToDo = Vec<(CAgentId, CAgentId)>;

/// `add (n1, n2) error to_do (inj1, inj2)`
fn add(n1: CAgentId, n2: CAgentId, mut to_do: ToDo, inj1: Inj, inj2: Inj) -> Option<(ToDo, Inj, Inj)> {
    match inj1.find_option(&n1) {
        Some(&n2b) if n2 == n2b => Some((to_do, inj1, inj2)),
        Some(_) => None,
        None => match inj2.find_option(&n2) {
            Some(_) => None,
            None => {
                let i1 = inj1.add_owned(n1, n2);
                let i2 = inj2.add_owned(n2, n1);
                to_do.push((n1, n2));
                Some((to_do, i1, i2))
            }
        },
    }
}

type IPort = Port<Interval<i64>>;
type Iface = SiteMap<IPort>;

/// the range test of `deal_with`: the two state intervals overlap
fn overlap(p1: &IPort, p2: &IPort) -> bool {
    let (r1, r2) = (&p1.site_state, &p2.site_state);
    !(r1.max < r2.min || r2.max < r1.min)
}

/// `Map.iter2 parameter error f g h` (h: the range test): does no
/// callback raise `False`?
fn iter2_ok(m1: &Iface, m2: &Iface, f: &dyn Fn(i64) -> bool, g: &dyn Fn(i64) -> bool) -> bool {
    let mut ok = true;
    m1.iter(&mut |k, p1| {
        if ok {
            ok = match m2.find_option(k) {
                Some(p2) => overlap(p1, p2),
                None => f(*k),
            }
        }
    });
    if ok {
        m2.iter(&mut |k, _| {
            if ok && !m1.mem(k) {
                ok = g(*k);
            }
        });
    }
    ok
}

/// `Map.iter2_sparse` with the range test
fn iter2_sparse_ok(m1: &Iface, m2: &Iface) -> bool {
    m1.for_all(&mut |k, p1| match m2.find_option(k) {
        Some(p2) => overlap(p1, p2),
        None => true,
    })
}

enum Iter<'a> {
    Full(&'a dyn Fn(i64) -> bool, &'a dyn Fn(i64) -> bool),
    Sparse,
}

/// `(to_do, (inj1, inj2))`
struct State {
    to_do: ToDo,
    inj1: Inj,
    inj2: Inj,
}

/// `deal_with error iter2 ag1 ag2 bonds1 bonds2 (to_do, already_done)`
fn deal_with(
    error: Errors,
    iter: Iter<'_>,
    ag1: &IntervalAgent,
    ag2: &IntervalAgent,
    bonds1: &Option<SiteMap<SiteAddress>>,
    bonds2: &Option<SiteMap<SiteAddress>>,
    st: State,
) -> (Errors, (bool, State)) {
    let bool = match iter {
        Iter::Full(f, g) => iter2_ok(&ag1.agent_interface, &ag2.agent_interface, f, g),
        Iter::Sparse => iter2_sparse_ok(&ag1.agent_interface, &ag2.agent_interface),
    };
    if !bool {
        return (error, (false, st));
    }
    let empty = SiteMap::empty();
    let b1 = bonds1.as_ref().unwrap_or(&empty);
    let b2 = bonds2.as_ref().unwrap_or(&empty);
    // `fold2_sparse` over the common sites, ascending
    let mut cur: Option<(ToDo, Inj, Inj)> = Some((st.to_do.clone(), st.inj1.clone(), st.inj2.clone()));
    b1.iter(&mut |k, p1| {
        if let Some((to_do, i1, i2)) = cur.take() {
            cur = match b2.find_option(k) {
                None => Some((to_do, i1, i2)),
                Some(p2) if p1.site == p2.site => add(p1.agent_index, p2.agent_index, to_do, i1, i2),
                Some(_) => None,
            }
        }
    });
    match cur {
        Some((to_do, inj1, inj2)) => (error, (true, State { to_do, inj1, inj2 })),
        None => (error, (false, st)),
    }
}

/// `check ~allow_dead_agent parameters error handler mixture1 mixture2
/// (i, j)`: the partial injections of a consistent gluing, if any
pub fn check(
    allow_dead_agent: bool,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    mixture1: &Mixture,
    mixture2: &Mixture,
    pos: (CAgentId, CAgentId),
) -> (Errors, Option<(Inj, Inj)>) {
    match check_or_false(allow_dead_agent, parameters, error, handler, mixture1, mixture2, pos) {
        Ok(r) => r,
        Err(_) => escape_false(),
    }
}

/// [`check`], with the escaping `False error` as `Err(error)`
pub fn check_or_false(
    allow_dead_agent: bool,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    mixture1: &Mixture,
    mixture2: &Mixture,
    (i, j): (CAgentId, CAgentId),
) -> Result<(Errors, Option<(Inj, Inj)>), Errors> {
    let (inj1, inj2) = match add(i, j, Vec::new(), Map::empty(), Map::empty()) {
        None => return Ok(warn(parameters, error, (FILE, 270), "Missing rule", Exn::Exit, None)),
        Some((_, a, b)) => (a, b),
    };
    let mut error = error;
    let mut st = State { to_do: vec![(i, j)], inj1, inj2 };
    loop {
        let (h1, h2) = match st.to_do.pop() {
            None => return Ok((error, Some((st.inj1, st.inj2)))),
            Some(h) => h,
        };
        if h1 < 0 || h2 < 0 {
            continue;
        }
        let (e, view1) = ok(QuickNearlyInfImperatif::get(parameters, error, h1, &mixture1.views));
        let (e, view2) = ok(QuickNearlyInfImperatif::get(parameters, e, h2, &mixture2.views));
        let (e, bonds1) = ok(QuickNearlyInfImperatif::unsafe_get(parameters, e, h1, &mixture1.bonds));
        let (e, bonds2) = ok(QuickNearlyInfImperatif::unsafe_get(parameters, e, h2, &mixture2.bonds));
        let (e, (bool, st2)) = check_interface(
            allow_dead_agent,
            parameters,
            e,
            handler,
            view1.as_ref(),
            view2.as_ref(),
            &bonds1,
            &bonds2,
            st,
        )?;
        error = e;
        if !bool {
            return Ok((error, None));
        }
        st = st2;
    }
}

#[allow(clippy::too_many_arguments)]
fn check_interface(
    allow_dead_agent: bool,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    ag1: Option<&Agent>,
    ag2: Option<&Agent>,
    bonds1: &Option<SiteMap<SiteAddress>>,
    bonds2: &Option<SiteMap<SiteAddress>>,
    st: State,
) -> Result<(Errors, (bool, State)), Errors> {
    let (ag1, ag2) = match (ag1, ag2) {
        (Some(a), Some(b)) => (a, b),
        _ => {
            let (e, ()) = warn(parameters, error, (FILE, 160), "Should not scan empty agents...", Exn::Exit, ());
            return Ok((e, (true, st)));
        }
    };
    let ghost = |error: Errors, line: i64, st: State| {
        let (e, ()) = warn(parameters, error, (FILE, line), "Should not scan ghost agents...", Exn::Exit, ());
        Ok((e, (true, st)))
    };
    match ag1 {
        Agent::Ghost => ghost(error, 166, st),
        Agent::UnknownAgent(..) => Err(error),
        Agent::DeadAgent(a1, _, l11, l12) => {
            if !allow_dead_agent {
                return Err(error);
            }
            let (error, a1) = complete_interface(parameters, error, handler, a1);
            match ag2 {
                Agent::UnknownAgent(..) => Err(error),
                Agent::Ghost => ghost(error, 178, st),
                Agent::DeadAgent(a2, _, l21, l22) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    let f = |site: i64| !(l22.mem(&site) || l21.mem(&site));
                    let g = |site: i64| !(l12.mem(&site) || l22.mem(&site));
                    // the result is ignored (UB-108)
                    let (error, (_bool, st)) = deal_with(error, Iter::Full(&f, &g), &a1, &a2, bonds1, bonds2, st);
                    Ok((error, (true, st)))
                }
                Agent::Agent(a2) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    let f = |_site: i64| true;
                    let g = |site: i64| !(l11.mem(&site) || l12.mem(&site));
                    Ok(deal_with(error, Iter::Full(&f, &g), &a1, &a2, bonds1, bonds2, st))
                }
            }
        }
        Agent::Agent(a1) => {
            let (error, a1) = complete_interface(parameters, error, handler, a1);
            match ag2 {
                Agent::UnknownAgent(..) => Err(error),
                Agent::Ghost => ghost(error, 232, st),
                Agent::DeadAgent(a2, _, l21, l22) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    if !allow_dead_agent {
                        return Err(error);
                    }
                    let f = |site: i64| !(l22.mem(&site) || l21.mem(&site));
                    let g = |_site: i64| true;
                    Ok(deal_with(error, Iter::Full(&f, &g), &a1, &a2, bonds1, bonds2, st))
                }
                Agent::Agent(a2) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    Ok(deal_with(error, Iter::Sparse, &a1, &a2, bonds1, bonds2, st))
                }
            }
        }
    }
}

/// `is_shift_required bool rule`
fn is_shift_required(bool: bool, rule: &EnrichedRule) -> bool {
    match rule.e_rule_initial_direction {
        Direction::Direct => bool,
        Direction::Reverse => !bool,
    }
}

/// `shift_agent_id bool rule id`
fn shift_agent_id(bool: bool, rule: &EnrichedRule, id: CAgentId) -> CAgentId {
    if is_shift_required(bool, rule) && id >= rule.e_rule_c_rule.prefix {
        id + rule.e_rule_c_rule.delta
    } else {
        id
    }
}

/// the second node of an influence: a rule (its lhs) or a variable (its
/// mixture)
enum Target {
    Rule(Rc<EnrichedRule>),
    Var(Rc<EnrichedVariable>),
}

/// the OCaml `Pass of error` exception
struct Pass(Errors);

/// `filter_influence parameters error handler compilation map bool`
pub fn filter_influence(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compilation: &Compil,
    map: &InfluenceMap,
    bool: bool,
) -> (Errors, InfluenceMap) {
    let nrules = handler::nrules(parameters, &error, handler);
    let allow_dead_agent = true;
    let error0 = error.clone();
    // `Rule_nearly_Inf_Int_storage_Imperatif.get` of a present rule has no
    // effect: the rules found are kept (OCaml shares them, a Rust `get`
    // clones)
    let mut rules: HashMap<CRuleId, Rc<EnrichedRule>> = HashMap::new();
    let mut get_rule = |error: Errors, id: CRuleId| -> (Errors, Option<Rc<EnrichedRule>>) {
        if let Some(r) = rules.get(&id) {
            return (error, Some(r.clone()));
        }
        let (error, r) = ok(NearlyInfImperatif::get(parameters, error, id, &compilation.rules));
        let r = r.map(Rc::new);
        if let Some(r) = &r {
            rules.insert(id, r.clone());
        }
        (error, r)
    };
    let mut vars: HashMap<CRuleId, Rc<EnrichedVariable>> = HashMap::new();
    let mut get_var = |error: Errors, id: CRuleId| -> (Errors, Option<Rc<EnrichedVariable>>) {
        if let Some(r) = vars.get(&id) {
            return (error, Some(r.clone()));
        }
        let (error, r) = ok(NearlyInfImperatif::get(parameters, error, id, &compilation.variables));
        let r = r.map(Rc::new);
        if let Some(r) = &r {
            vars.insert(id, r.clone());
        }
        (error, r)
    };
    let mut out = InfluenceMap::empty();
    let mut error = error;
    for ((a, b), couple) in map.bindings() {
        let mut body = |error: Errors| -> Result<(Errors, Option<labels::LabelSetCouple>), Pass> {
            let (error, rule1) = get_rule(error, a);
            let r1 = match rule1 {
                None => {
                    let (e, ()) = warn(parameters, error, (FILE, 339), "Missing rule", Exn::Exit, ());
                    return Err(Pass(e));
                }
                Some(r) => r,
            };
            let (error, target): (Errors, Target) = if b < nrules {
                let (error, rule2) = get_rule(error, b);
                match rule2 {
                    None => {
                        let (e, ()) = warn(parameters, error, (FILE, 355), &format!("Missing rule{b}"), Exn::Exit, ());
                        return Err(Pass(e));
                    }
                    Some(r) => (error, Target::Rule(r)),
                }
            } else {
                let (error, var) = get_var(error, b - nrules);
                match var {
                    None => {
                        let (e, ()) = warn(parameters, error, (FILE, 371), &format!("Missing var{b}"), Exn::Exit, ());
                        return Err(Pass(e));
                    }
                    Some(v) => match &(v.e_variable.1).0 {
                        // `get_var` returns the error of the call (UB-106)
                        AlgExpr::KappaInstance(_) => (error0.clone(), Target::Var(v.clone())),
                        _ => {
                            let (e, ()) =
                                warn(parameters, error0.clone(), (FILE, 304), "Composite observable", Exn::Exit, ());
                            return Err(Pass(e));
                        }
                    },
                }
            };
            let (mixt, rule2): (&Mixture, Option<&EnrichedRule>) = match &target {
                Target::Rule(r) => (&r.e_rule_c_rule.rule_lhs, Some(r)),
                Target::Var(v) => match &(v.e_variable.1).0 {
                    AlgExpr::KappaInstance(m) => (m, None),
                    _ => unreachable!(),
                },
            };
            let m1 = if bool { &r1.e_rule_c_rule.rule_rhs } else { &r1.e_rule_c_rule.rule_lhs };
            let (error, couple2) = labels::filter_couple(
                parameters,
                error,
                &mut |error, x, y| {
                    let pos = (
                        shift_agent_id(bool, &r1, x),
                        match rule2 {
                            None => y,
                            Some(r2) => shift_agent_id(false, r2, y),
                        },
                    );
                    let (error, o) = check(allow_dead_agent, parameters, error, handler, m1, mixt, pos);
                    (error, o.is_some())
                },
                &couple,
            );
            Ok((error, if labels::is_empty_couple(&couple2) { None } else { Some(couple2) }))
        };
        match body(error) {
            Ok((e, c)) => {
                error = e;
                if let Some(c) = c {
                    out = out.add_owned((a, b), c);
                }
            }
            Err(Pass(e)) => error = e,
        }
    }
    (error, out)
}

/// `filter_influence_high maybe_reachable parameters handler error
/// compilation static dynamic map bool` (Phase 8c): keeps an influence
/// label when the pushout of the two patterns may be reachable.
/// `maybe_reachable error pattern` is the reachability analysis'
/// `maybe_reachable static dynamic error Morphisms` (its dynamic
/// information is threaded by the closure: OCaml's `dynamic_ref` always
/// holds the last one, which is the one threaded, so a `Pass` changes
/// nothing).
///
/// As in [`filter_influence`], `get_var` returns the error log of the
/// call (UB-106). Here `check` runs with `allow_dead_agent = false` and
/// its `False` is caught (the label is dropped).
#[allow(clippy::too_many_arguments)]
pub fn filter_influence_high(
    maybe_reachable: &mut dyn FnMut(Errors, &Mixture) -> (Errors, bool),
    parameters: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    compilation: &Compil,
    map: &InfluenceMap,
    bool: bool,
) -> (Errors, InfluenceMap) {
    let nrules = handler::nrules(parameters, &error, handler);
    let allow_dead_agent = false;
    let error0 = error.clone();
    let mut out = InfluenceMap::empty();
    let mut error = error;
    for ((a, b), couple) in map.bindings() {
        let mut body = |error: Errors| -> Result<(Errors, Option<labels::LabelSetCouple>), Pass> {
            let (error, rule1) = ok(NearlyInfImperatif::get(parameters, error, a, &compilation.rules));
            let r1 = match rule1 {
                None => {
                    let (e, ()) = warn(parameters, error, (FILE, 457), "Missing rule", Exn::Exit, ());
                    return Err(Pass(e));
                }
                Some(r) => r,
            };
            let (error, target): (Errors, Target) = if b < nrules {
                let (error, rule2) = ok(NearlyInfImperatif::get(parameters, error, b, &compilation.rules));
                match rule2 {
                    None => {
                        let (e, ()) = warn(parameters, error, (FILE, 473), &format!("Missing rule{b}"), Exn::Exit, ());
                        return Err(Pass(e));
                    }
                    Some(r) => (error, Target::Rule(Rc::new(r))),
                }
            } else {
                let (error, var) = ok(NearlyInfImperatif::get(parameters, error, b - nrules, &compilation.variables));
                match var {
                    None => {
                        let (e, ()) = warn(parameters, error, (FILE, 489), &format!("Missing var{b}"), Exn::Exit, ());
                        return Err(Pass(e));
                    }
                    Some(v) => match &(v.e_variable.1).0 {
                        // `get_var` returns the error of the call (UB-106)
                        AlgExpr::KappaInstance(_) => (error0.clone(), Target::Var(Rc::new(v))),
                        _ => {
                            let (e, ()) =
                                warn(parameters, error0.clone(), (FILE, 420), "Composite observable", Exn::Exit, ());
                            return Err(Pass(e));
                        }
                    },
                }
            };
            let (mixt, rule2): (&Mixture, Option<&EnrichedRule>) = match &target {
                Target::Rule(r) => (&r.e_rule_c_rule.rule_lhs, Some(r)),
                Target::Var(v) => match &(v.e_variable.1).0 {
                    AlgExpr::KappaInstance(m) => (m, None),
                    _ => unreachable!(),
                },
            };
            let m1 = if bool { &r1.e_rule_c_rule.rule_rhs } else { &r1.e_rule_c_rule.rule_lhs };
            let (error, couple2) = labels::filter_couple(
                parameters,
                error,
                &mut |error, x, y| {
                    let pos = (
                        shift_agent_id(bool, &r1, x),
                        match rule2 {
                            None => y,
                            Some(r2) => shift_agent_id(false, r2, y),
                        },
                    );
                    let (error, o) = match check_or_false(allow_dead_agent, parameters, error, handler, m1, mixt, pos) {
                        Ok(r) => r,
                        Err(error) => (error, None),
                    };
                    let inj2 = match o {
                        None => return (error, false),
                        Some((_inj1, inj2)) => inj2,
                    };
                    let (error, n) = ok(QuickNearlyInfImperatif::fold(
                        parameters,
                        error,
                        &mut |_, error, i, _: Agent, sol: CAgentId| Ok((error, if i < sol { sol } else { i })),
                        &m1.views,
                        0,
                    ));
                    let mut f = |_: &Parameters, error: Errors, i: CAgentId| match inj2.find_option(&i) {
                        None => (error, i + n + 1),
                        Some(&j) if j < 0 => (error, i + n + 1),
                        Some(&j) => (error, j),
                    };
                    let (error, join) = crate::frontend::cckappa_sig::join_mixture(
                        parameters,
                        error,
                        &mut |_, error, i| (error, i),
                        &mut f,
                        m1,
                        mixt,
                    );
                    let (error, b) = maybe_reachable(error, &join);
                    let error = if kappa_params::remanent_parameters::get_trace(parameters) {
                        let log = kappa_params::remanent_parameters::get_logger(parameters);
                        let pm = crate::frontend::print_cckappa::print_mixture;
                        kappa_logging::lfprintf!(log, "FST:\n");
                        let error = pm(parameters, error, handler, m1);
                        kappa_logging::lfprintf!(log, "SND:\n");
                        let error = pm(parameters, error, handler, mixt);
                        kappa_logging::lfprintf!(log, "PUSHOUT:\n");
                        let error = pm(parameters, error, handler, &join);
                        if b {
                            kappa_logging::lfprintf!(log, "YES!!!\n");
                        } else {
                            kappa_logging::lfprintf!(log, "NO!!!\n");
                        }
                        let error = pm(parameters, error, handler, m1);
                        let error = pm(parameters, error, handler, mixt);
                        pm(parameters, error, handler, &join)
                    } else {
                        error
                    };
                    (error, b)
                },
                &couple,
            );
            Ok((error, if labels::is_empty_couple(&couple2) { None } else { Some(couple2) }))
        };
        match body(error) {
            Ok((e, c)) => {
                error = e;
                if let Some(c) = c {
                    out = out.add_owned((a, b), c);
                }
            }
            Err(Pass(e)) => error = e,
        }
    }
    (error, out)
}
