//! Port of core/KaSa_rep/influence_map/algebraic_construction.ml
//! (`Algebraic_construction`): the Medium accuracy influence map, which
//! keeps an influence label `[i -> j]` only when the agent `i` of the
//! first rule (rhs for the wake-up map, lhs for the inhibition map) and
//! the agent `j` of the second rule's lhs (or variable) can be glued into
//! a consistent overlap (`check`). `filter_influence_high` needs the
//! reachability analysis (Phase 8c) and is not ported here.
//!
//! Faithfulness points:
//! * `check_interface` discards the influence (`false`) on an
//!   `Unknown_agent` on either side and on a `Dead_agent` when dead agents
//!   are not allowed (UB-107: upstream raised the local exception `False`
//!   there, which escaped `filter_influence` and stopped KaSa). The
//!   `False` raised by the interface / bond checks of `deal_with` is
//!   caught there.
//! * The callbacks of the interface / bond iterations never change the
//!   error log, so the iterations are plain loops in key order with an
//!   early exit where OCaml raises `False`.
//! * Two dead agents: the result of `deal_with` is returned (UB-108:
//!   upstream ignored it and returned `true`).
//! * `get_var` reads the current error log (UB-106: upstream returned the
//!   log `filter_influence` was called with).
//! * A composite variable (any expression but a bare Kappa instance) is
//!   checked against each of its Kappa instances that has an agent of the
//!   same type at the label's position: the positive instances (against
//!   the map's side of the first rule), then the negative ones (against
//!   the other side: removing an instance of `|m|` in `- |m|` increases
//!   the variable), each in the order of the expression; the label is
//!   kept if one check succeeds (UB-105: upstream warned "Composite
//!   observable" and dropped the influence).
//! * `with Exit` around `filter_couple` is dead code (nothing raises
//!   `Exit` there; a safe-mode warning raises `Uncaught_exception`, which
//!   escapes, as in OCaml).

use crate::frontend::cckappa_sig::{Agent, Compil, EnrichedRule, EnrichedVariable, IntervalAgent, KappaHandler, Mixture, Port, SiteAddress};
use crate::frontend::ckappa_sig::{CAgentId, CAgentName, CRuleId, Direction, Interval, SiteMap};
use crate::frontend::handler;
use crate::frontend::influence_labels as labels;
use crate::frontend::quark_type::InfluenceMap;
use crate::ok;
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::alg_expr::AlgExpr;
use kappa_toolset::int_storage::{NearlyInfImperatif, QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::map as wmap;
use std::collections::HashMap;
use std::rc::Rc;

const FILE: &str = "core/KaSa_rep/influence_map/algebraic_construction.ml";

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
    (i, j): (CAgentId, CAgentId),
) -> (Errors, Option<(Inj, Inj)>) {
    let (inj1, inj2) = match add(i, j, Vec::new(), Map::empty(), Map::empty()) {
        None => return warn(parameters, error, (FILE, 270), "Missing rule", Exn::Exit, None),
        Some((_, a, b)) => (a, b),
    };
    let mut error = error;
    let mut st = State { to_do: vec![(i, j)], inj1, inj2 };
    loop {
        let (h1, h2) = match st.to_do.pop() {
            None => return (error, Some((st.inj1, st.inj2))),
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
        );
        error = e;
        if !bool {
            return (error, None);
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
) -> (Errors, (bool, State)) {
    let (ag1, ag2) = match (ag1, ag2) {
        (Some(a), Some(b)) => (a, b),
        _ => {
            let (e, ()) = warn(parameters, error, (FILE, 160), "Should not scan empty agents...", Exn::Exit, ());
            return (e, (true, st));
        }
    };
    let ghost = |error: Errors, line: i64, st: State| {
        let (e, ()) = warn(parameters, error, (FILE, line), "Should not scan ghost agents...", Exn::Exit, ());
        (e, (true, st))
    };
    // an unknown agent, or a dead agent where none is allowed, discards the
    // influence (UB-107: upstream raised `False` with no handler)
    match ag1 {
        Agent::Ghost => ghost(error, 166, st),
        Agent::UnknownAgent(..) => (error, (false, st)),
        Agent::DeadAgent(a1, _, l11, l12) => {
            if !allow_dead_agent {
                return (error, (false, st));
            }
            let (error, a1) = complete_interface(parameters, error, handler, a1);
            match ag2 {
                Agent::UnknownAgent(..) => (error, (false, st)),
                Agent::Ghost => ghost(error, 178, st),
                Agent::DeadAgent(a2, _, l21, l22) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    let f = |site: i64| !(l22.mem(&site) || l21.mem(&site));
                    let g = |site: i64| !(l12.mem(&site) || l22.mem(&site));
                    // the result of `deal_with` counts (UB-108: upstream
                    // ignored it and returned `true`)
                    deal_with(error, Iter::Full(&f, &g), &a1, &a2, bonds1, bonds2, st)
                }
                Agent::Agent(a2) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    let f = |_site: i64| true;
                    let g = |site: i64| !(l11.mem(&site) || l12.mem(&site));
                    deal_with(error, Iter::Full(&f, &g), &a1, &a2, bonds1, bonds2, st)
                }
            }
        }
        Agent::Agent(a1) => {
            let (error, a1) = complete_interface(parameters, error, handler, a1);
            match ag2 {
                Agent::UnknownAgent(..) => (error, (false, st)),
                Agent::Ghost => ghost(error, 232, st),
                Agent::DeadAgent(a2, _, l21, l22) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    if !allow_dead_agent {
                        return (error, (false, st));
                    }
                    let f = |site: i64| !(l22.mem(&site) || l21.mem(&site));
                    let g = |_site: i64| true;
                    deal_with(error, Iter::Full(&f, &g), &a1, &a2, bonds1, bonds2, st)
                }
                Agent::Agent(a2) => {
                    let (error, a2) = complete_interface(parameters, error, handler, a2);
                    deal_with(error, Iter::Sparse, &a1, &a2, bonds1, bonds2, st)
                }
            }
        }
    }
}

/// `agent_type_of parameters error mixture id` (UB-105): the agent type
/// of the agent `id` of a mixture, if it is a proper (or dead) agent
fn agent_type_of(parameters: &Parameters, error: Errors, mixture: &Mixture, id: CAgentId) -> (Errors, Option<CAgentName>) {
    // unsafe_get: a label may name no agent of the mixture (no log)
    let (error, a) = ok(QuickNearlyInfImperatif::unsafe_get(parameters, error, id, &mixture.views));
    match a {
        Some(Agent::Agent(ag)) | Some(Agent::DeadAgent(ag, ..)) => (error, Some(ag.agent_name)),
        None | Some(Agent::Ghost) | Some(Agent::UnknownAgent(..)) => (error, None),
    }
}

/// the mixtures the labels of an influence towards `target` are checked
/// against: `(composite, [(mixture, flip)], rule)`; a rule or a bare Kappa
/// instance gives one mixture, a composite variable its positive instances
/// then its negative ones (`flip`: checked against the other side of the
/// first rule), each in the order of the expression (UB-105)
type Mixts<'a> = Vec<(&'a Mixture, bool)>;
fn target_mixtures(target: &Target) -> (bool, Mixts<'_>, Option<&EnrichedRule>) {
    match target {
        Target::Rule(r) => (false, vec![(&r.e_rule_c_rule.rule_lhs, false)], Some(r)),
        Target::Var(v) => match &(v.e_variable.1).0 {
            AlgExpr::KappaInstance(m) => (false, vec![(m, false)], None),
            e => {
                let mut acc = (Vec::new(), Vec::new());
                crate::influence_map::quark::mixtures_of_alg_expr(Some(true), &mut acc, e);
                let (lp, ln) = acc;
                (true, lp.into_iter().map(|m| (m, false)).chain(ln.into_iter().map(|m| (m, true))).collect(), None)
            }
        },
    }
}

/// the side of the first rule a label is checked on: the map's side
/// (`bool`: rhs for the wake-up map, lhs for the inhibition map), the other
/// one for a negative instance of a variable (UB-105)
fn rule_side(bool: bool, flip: bool, r1: &EnrichedRule) -> (bool, &Mixture) {
    let side = bool != flip;
    (side, if side { &r1.e_rule_c_rule.rule_rhs } else { &r1.e_rule_c_rule.rule_lhs })
}

/// `check_influence_rule_mixts error rule1 (composite, mixts) rule2_opt
/// pos` (UB-105): the first successful `check` of the label `pos` against
/// the mixtures; for a composite variable only the mixtures whose agent at
/// `snd pos` has the type of the agent of rule1 at `fst pos` are tried
#[allow(clippy::too_many_arguments)]
fn check_mixts(
    allow_dead_agent: bool,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    bool: bool,
    r1: &EnrichedRule,
    (composite, mixts): (bool, &[(&Mixture, bool)]),
    rule2: Option<&EnrichedRule>,
    (x, y): (CAgentId, CAgentId),
) -> (Errors, Option<(Inj, Inj)>) {
    let mut error = error;
    for &(mixt, flip) in mixts {
        let (bool, m1) = rule_side(bool, flip, r1);
        if composite {
            let (e, t1) = agent_type_of(parameters, error, m1, shift_agent_id(bool, r1, x));
            let (e, t2) = agent_type_of(parameters, e, mixt, y);
            error = e;
            if !(t1.is_some() && t1 == t2) {
                continue;
            }
        }
        let pos = (
            shift_agent_id(bool, r1, x),
            match rule2 {
                None => y,
                Some(r2) => shift_agent_id(false, r2, y),
            },
        );
        let (e, o) = check(allow_dead_agent, parameters, error, handler, m1, mixt, pos);
        if o.is_some() {
            return (e, o);
        }
        error = e;
    }
    (error, None)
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
                    // `get_var` reads the current error log (UB-106)
                    Some(v) => (error, Target::Var(v.clone())),
                }
            };
            let (composite, mixts, rule2) = target_mixtures(&target);
            let (error, couple2) = labels::filter_couple(
                parameters,
                error,
                &mut |error, x, y| {
                    let (error, o) = check_mixts(
                        allow_dead_agent,
                        parameters,
                        error,
                        handler,
                        bool,
                        &r1,
                        (composite, &mixts),
                        rule2,
                        (x, y),
                    );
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
/// As in [`filter_influence`], `get_var` reads the current error log
/// (UB-106) and a composite variable is tried instance by instance
/// (UB-105; the label is kept if one pushout may be reachable). Here
/// `check` runs with `allow_dead_agent = false` (a dead agent drops the
/// label).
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
                    // `get_var` reads the current error log (UB-106)
                    Some(v) => (error, Target::Var(Rc::new(v))),
                }
            };
            let (composite, mixts, rule2) = target_mixtures(&target);
            let mut high_one = |error: Errors, mixt: &Mixture, flip: bool, x: CAgentId, y: CAgentId| -> (Errors, bool) {
                    let (_, m1) = rule_side(bool, flip, &r1);
                    let (error, o) = check_mixts(
                        allow_dead_agent,
                        parameters,
                        error,
                        handler,
                        bool,
                        &r1,
                        (composite, &[(mixt, flip)]),
                        rule2,
                        (x, y),
                    );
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
            };
            let (error, couple2) = labels::filter_couple(
                parameters,
                error,
                &mut |error, x, y| {
                    // the first instance whose pushout may be reachable
                    // (one instance unless the variable is composite, UB-105)
                    let mut error = error;
                    for &(mixt, flip) in &mixts {
                        let (e, b) = high_one(error, mixt, flip, x, y);
                        if b {
                            return (e, true);
                        }
                        error = e;
                    }
                    (error, false)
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
