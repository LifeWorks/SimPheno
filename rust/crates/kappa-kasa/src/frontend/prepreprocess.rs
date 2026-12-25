//! Port of core/KaSa_rep/frontend/prepreprocess.ml (`Prepreprocess`): the
//! translation of the parsed AST (`Ast.parsing_compil`) into ckappa
//! ([`CkCompil`]): binding labels resolved, rules split into a common
//! prefix and tails, bidirectional rules duplicated, rules duplicated for
//! the declared conflicts and sequential bonds.
//!
//! Faithfulness points:
//! * the error log is threaded in OCaml order, including the folds over
//!   reversed lists (print expressions, `%init` tokens);
//! * `translate_port` checks the freshness of site names against a set
//!   that is always empty (never warns), as OCaml;
//! * when a binding label is dangling, the map updated by `pop_entry` is
//!   dropped (the warning returns the map as it was before), as OCaml;
//! * the length of an edit rule's prefix is its number of mixture lines
//!   (`List.length e.mix`), as OCaml;
//! * `Ast.split_mixture` reverses the sites of each agent (its inner
//!   `fold_left`), as OCaml.

use super::ckappa_sig::{
    self as ck, has_bound_site, has_free_site, has_site, modify_mixture, CAgentId, CLinkValue,
    CkCompil, CounterSig, Interface, LnkIdMap, LnkIdSet, Mixture, Port,
};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::logical_formulae::Formula;
use kappa_ds::nbr::Nbr;
use kappa_grammar::ast::{
    self, print_ast_rule, print_rule_content, AgentMod, ArrowNotation, InitT, ParametricAgent,
    ParsingCompil, RuleContent, Site,
};
use kappa_params::exception::{raise, warn, warn_gen};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_called_from, get_syntax_version};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters, SyntaxVersion};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::lkappa::{Guard, Link as LLink};
use kappa_terms::primitives::PrintExpr;
use kappa_toolset::map_wrapper::{map, set};
use std::collections::BTreeSet;
use std::rc::Rc;

pub const FILE: &str = "core/KaSa_rep/frontend/prepreprocess.ml";

/// `local_trace`
pub const LOCAL_TRACE: bool = false;

type StringSet = BTreeSet<String>;
/// the occurrences of a binding label: (agent name, site name, agent index)
type Occ = (String, String, CAgentId);
type LMap = LnkIdMap<Vec<Occ>>;
/// `(error, (map, set))`
type Remanent = (Errors, (LMap, LnkIdSet));

type AstAgent = ast::Agent;
type AstMixture = ast::Mixture;
type CkAlg = AlgExpr<Mixture, String>;
type AstAlg = AlgExpr<AstMixture, String>;

/// `check_freshness`
pub fn check_freshness(
    parameters: &Parameters,
    error: Errors,
    str_: &str,
    id: &str,
    id_set: StringSet,
) -> (Errors, StringSet) {
    if id_set.contains(id) {
        let message = format!("{str_} '{id}' is already used");
        warn(parameters, error, (FILE, 21), &message, Exn::Exit, id_set)
    } else {
        let mut id_set = id_set;
        id_set.insert(id.to_string());
        (error, id_set)
    }
}

/// `add_entry_link`
fn add_entry_link(
    parameters: &Parameters,
    id: CLinkValue,
    agent: &str,
    site: &str,
    index: CAgentId,
    (error, m): (Errors, LMap),
) -> (Errors, LMap) {
    let (error, old_list) = map::find_default_without_logs(parameters, error, Vec::new(), &id, &m);
    let mut l = vec![(agent.to_string(), site.to_string(), index)];
    l.extend(old_list);
    map::add_or_overwrite(parameters, error, id, l, &m)
}

/// `pop_entry`
fn pop_entry(
    parameters: &Parameters,
    error: Errors,
    id: CLinkValue,
    (m, s): &(LMap, LnkIdSet),
) -> (Errors, (Option<Occ>, LMap)) {
    let (error, list) = map::find_option(parameters, error, &id, m);
    let ib = "internal bug, link id is ignored";
    if set::mem(&id, s) {
        match list.as_deref() {
            Some([_]) => {
                let (error, m) = crate::ok(map::remove(parameters, error, &id, m));
                warn(
                    parameters,
                    error,
                    (FILE, 72),
                    "dangling bond detected",
                    Exn::Exit,
                    (None, m),
                )
            }
            Some([]) => warn(
                parameters,
                error,
                (FILE, 75),
                ib,
                Exn::Exit,
                (None, m.clone()),
            ),
            Some([_, t @ ..]) => {
                let (error, m) = map::overwrite(parameters, error, id, t.to_vec(), m);
                warn(parameters, error, (FILE, 81), ib, Exn::Exit, (None, m))
            }
            None => warn(
                parameters,
                error,
                (FILE, 84),
                ib,
                Exn::Exit,
                (None, m.clone()),
            ),
        }
    } else {
        match list.as_deref() {
            Some([a]) => {
                let (error, m) = crate::ok(map::remove(parameters, error, &id, m));
                (error, (Some(a.clone()), m))
            }
            Some([b, a]) => {
                let (error, m) = map::overwrite(parameters, error, id, vec![a.clone()], m);
                (error, (Some(b.clone()), m))
            }
            Some([_, t @ ..]) => {
                let (error, m) = map::overwrite(parameters, error, id, t.to_vec(), m);
                warn(
                    parameters,
                    error,
                    (FILE, 103),
                    "too many instances of a link identifier, ignore them",
                    Exn::Exit,
                    (None, m),
                )
            }
            Some([]) => warn(
                parameters,
                error,
                (FILE, 107),
                "internal bug, link identifier",
                Exn::Exit,
                (None, m.clone()),
            ),
            None => warn(
                parameters,
                error,
                (FILE, 109),
                "",
                Exn::Exit,
                (None, m.clone()),
            ),
        }
    }
}

/// the name of a counter (`get_counter_name` / `get_counter_name_sig`)
pub trait CounterName {
    fn counter_name(&self) -> &str;
}
impl CounterName for ast::Counter {
    fn counter_name(&self) -> &str {
        &self.counter_name.0
    }
}
impl CounterName for kappa_terms::counters_info::CounterSig {
    fn counter_name(&self) -> &str {
        &self.counter_sig_name.0
    }
}

/// `scan_interface`
fn scan_interface<C: CounterName>(
    parameters: &Parameters,
    k: CAgentId,
    agent: &str,
    interface: &[Site<C>],
    remanent: ((Errors, LMap), (StringSet, StringSet)),
) -> ((Errors, LMap), (StringSet, StringSet)) {
    let ((mut error, mut a), (mut set_sites, mut set_counters)) = remanent;
    for site in interface {
        match site {
            Site::Counter(counter) => {
                let (e, s) = check_freshness(
                    parameters,
                    error,
                    "Counter",
                    counter.counter_name(),
                    set_counters,
                );
                error = e;
                set_counters = s;
            }
            Site::Port(port) => {
                let (e, s) =
                    check_freshness(parameters, error, "Site", &port.port_name.0, set_sites);
                set_sites = s;
                let remanent = (e, a);
                let (e, m) = match port.port_link.as_slice() {
                    [(LLink::LnkValue(i, ()), _)] => {
                        add_entry_link(parameters, *i, agent, &port.port_name.0, k, remanent)
                    }
                    _ => remanent,
                };
                error = e;
                a = m;
            }
        }
    }
    ((error, a), (set_sites, set_counters))
}

/// `scan_agent`
fn scan_agent<C: CounterName>(
    parameters: &Parameters,
    k: CAgentId,
    ag: &ParametricAgent<C>,
    remanent: (Errors, LMap),
) -> (Errors, LMap) {
    match ag {
        ParametricAgent::Absent(_) => remanent,
        ParametricAgent::Present((name, _), intf, _) => {
            scan_interface(
                parameters,
                k,
                name,
                intf,
                (remanent, (StringSet::new(), StringSet::new())),
            )
            .0
        }
    }
}

/// `collect_binding_label`
fn collect_binding_label(
    parameters: &Parameters,
    mixture: &[AstAgent],
    f: &dyn Fn(CAgentId) -> CAgentId,
    k: CAgentId,
    remanent: (Errors, LMap),
) -> Remanent {
    let mut remanent = remanent;
    for (k, agent) in (k..).zip(mixture.iter()) {
        remanent = scan_agent(parameters, f(k), agent, remanent);
    }
    let (error, m) = remanent;
    let mut acc: Option<Remanent> = Some((error, (m.clone(), LnkIdSet::empty())));
    m.iter(&mut |x, l| {
        if l.len() == 1 {
            if let Some((error, (mm, s))) = acc.take() {
                let (error, mm) = crate::ok(map::remove(parameters, error, x, &mm));
                let (error, s) = set::add(parameters, error, *x, &s);
                acc = Some(warn(
                    parameters,
                    error,
                    (FILE, 177),
                    "dangling bond detected",
                    Exn::Exit,
                    (mm, s),
                ));
            }
        }
    });
    match acc {
        Some(a) => a,
        None => raise(Exn::Failure("collect_binding_label".into())),
    }
}

/// `translate_link_state`
fn translate_link_state(
    parameters: &Parameters,
    lnk_state: &[Annoted<ast::PortLink>],
    remanent: Remanent,
) -> (ck::Link, Remanent) {
    match lnk_state {
        [(LLink::LnkValue(id, ()), pos)] => {
            let (error, remanent) = remanent;
            let (error, (triple, m)) = pop_entry(parameters, error, *id, &remanent);
            match triple {
                None => {
                    let site = ck::Link::LnkSome(pos.clone());
                    let remanent = warn_gen(
                        parameters,
                        error,
                        None,
                        (FILE, 198),
                        "one dangling bond has been replaced by a wild card",
                        Some(pos),
                        Exn::Exit,
                        remanent,
                    );
                    (site, remanent)
                }
                Some((agent, site, index)) => {
                    if agent.is_empty() && site.is_empty() && index == ck::DUMMY_AGENT_ID {
                        let s = ck::Link::LnkSome(pos.clone());
                        let remanent =
                            warn(parameters, error, (FILE, 206), "", Exn::Exit, remanent);
                        (s, remanent)
                    } else {
                        (
                            ck::Link::LnkValue(index, agent, site, *id, pos.clone()),
                            (error, (m, remanent.1)),
                        )
                    }
                }
            }
        }
        [(LLink::LnkFree | LLink::AnyFree, _)] => (ck::Link::Free, remanent),
        [] => match get_syntax_version(parameters) {
            SyntaxVersion::V3 => (ck::Link::Free, remanent),
            SyntaxVersion::V4 => (ck::Link::LnkMissing, remanent),
        },
        [(LLink::LnkAny, position)] => (ck::Link::LnkAny(position.clone()), remanent),
        [(LLink::LnkSome, position)] => (ck::Link::LnkSome(position.clone()), remanent),
        [(LLink::LnkType(x, y), _)] => (ck::Link::LnkType((**y).clone(), (**x).clone()), remanent),
        [_, (_, pos), ..] => {
            let (error, va) = remanent;
            let r = warn_gen(
                parameters,
                error,
                None,
                (FILE, 224),
                "More than one link state for a single site",
                Some(pos),
                Exn::Exit,
                va,
            );
            (ck::Link::LnkAny(pos.clone()), r)
        }
    }
}

/// `translate_port`
fn translate_port(
    parameters: &Parameters,
    is_signature: bool,
    int_set: &StringSet,
    port: &ast::Port,
    remanent: Remanent,
) -> (Port, Remanent) {
    let (error, m) = remanent;
    let (error, _) = check_freshness(
        parameters,
        error,
        "Site",
        &port.port_name.0,
        int_set.clone(),
    );
    let is_free = match port.port_link.as_slice() {
        [(LLink::LnkFree | LLink::AnyFree, _)] => Some(true),
        [] => match get_syntax_version(parameters) {
            SyntaxVersion::V3 => Some(true),
            SyntaxVersion::V4 => None,
        },
        [(LLink::LnkAny, _)] => None,
        [_, ..] => Some(false),
    };
    let (lnk, remanent) = if is_signature {
        // OCaml returns the remanent it was given (with its own error)
        (ck::Link::Free, (error, m))
    } else {
        translate_link_state(parameters, &port.port_link, (error, m))
    };
    (
        Port {
            port_name: port.port_name.0.clone(),
            port_int: port.port_int.iter().map(|(x, _)| x.clone()).collect(),
            port_link: lnk,
            port_free: is_free,
        },
        remanent,
    )
}

/// `translate_counter_test`
fn translate_counter_test(test: &ast::CounterTest) -> ck::CounterTest {
    match test {
        ast::CounterTest::Ceq(i) => ck::CounterTest::Ceq(*i),
        ast::CounterTest::Cgte(i) => ck::CounterTest::Cgte(*i),
        ast::CounterTest::Cvar(x) => ck::CounterTest::Cvar(x.clone()),
        ast::CounterTest::Clte(_) => ck::CounterTest::Unknown,
    }
}

/// The translation of the counters of mixtures and signatures
pub trait TranslateCounter: CounterName + Sized {
    type Out: Clone;
    fn translate(
        parameters: &Parameters,
        error: Errors,
        int_set: &StringSet,
        c: &Self,
    ) -> (Errors, Self::Out);
}

impl TranslateCounter for ast::Counter {
    type Out = ck::Counter;
    /// `translate_counter`
    fn translate(
        parameters: &Parameters,
        error: Errors,
        int_set: &StringSet,
        counter: &Self,
    ) -> (Errors, ck::Counter) {
        let (error, _) = check_freshness(
            parameters,
            error,
            "Counters",
            &counter.counter_name.0,
            int_set.clone(),
        );
        let a = counter.counter_delta.0;
        (
            error,
            ck::Counter {
                counter_name: counter.counter_name.0.clone(),
                counter_test: counter
                    .counter_test
                    .as_ref()
                    .map(|(t, _)| translate_counter_test(t)),
                counter_delta: if a == 0 { None } else { Some(a) },
            },
        )
    }
}

impl TranslateCounter for kappa_terms::counters_info::CounterSig {
    type Out = CounterSig;
    /// `translate_counter_sig`
    fn translate(
        parameters: &Parameters,
        error: Errors,
        int_set: &StringSet,
        counter: &Self,
    ) -> (Errors, CounterSig) {
        let (error, _) = check_freshness(
            parameters,
            error,
            "Counters",
            &counter.counter_sig_name.0,
            int_set.clone(),
        );
        (
            error,
            CounterSig {
                counter_sig_name: counter.counter_sig_name.0.clone(),
                counter_sig_max: counter.counter_sig_max.as_ref().map(|(x, _)| *x),
                counter_sig_min: counter.counter_sig_min.as_ref().map(|(x, _)| *x),
                counter_sig_default: counter.counter_sig_default,
                counter_visible: counter.counter_sig_visible.clone(),
            },
        )
    }
}

/// `translate_interface` (the two freshness sets stay empty)
fn translate_interface<C: TranslateCounter>(
    parameters: &Parameters,
    is_signature: bool,
    interface: &[Site<C>],
    remanent: Remanent,
) -> (Interface<C::Out>, Remanent) {
    let empty = StringSet::new();
    match interface {
        [] => (Interface::EmptyIntf, remanent),
        [Site::Counter(counter), interface @ ..] => {
            let (error, a) = remanent;
            let (error, counter) = C::translate(parameters, error, &empty, counter);
            let (interface, remanent) =
                translate_interface(parameters, is_signature, interface, (error, a));
            (Interface::CounterSep(counter, Rc::new(interface)), remanent)
        }
        [Site::Port(port), interface @ ..] => {
            let (port, remanent) = translate_port(parameters, is_signature, &empty, port, remanent);
            let (interface, remanent) =
                translate_interface(parameters, is_signature, interface, remanent);
            (Interface::PortSep(port, Rc::new(interface)), remanent)
        }
    }
}

/// `translate_agent`
fn translate_agent<C: TranslateCounter>(
    parameters: &Parameters,
    is_signature: bool,
    ag: &ParametricAgent<C>,
    remanent: Remanent,
) -> (Option<ck::ParametricAgent<C::Out>>, Remanent) {
    match ag {
        ParametricAgent::Absent(_) => (None, remanent),
        ParametricAgent::Present((agent_name, agent_name_pos), intf, _) => {
            let (interface, remanent) =
                translate_interface(parameters, is_signature, intf, remanent);
            (
                Some(ck::ParametricAgent {
                    agent_name: agent_name.clone(),
                    ag_intf: interface,
                    agent_name_pos: agent_name_pos.clone(),
                }),
                remanent,
            )
        }
    }
}

/// `build_skip`
fn build_skip(k: i64, mixture: Mixture) -> Mixture {
    let mut m = mixture;
    let mut k = k;
    while k != 0 {
        m = Mixture::Skip(Rc::new(m));
        k -= 1;
    }
    m
}

/// `add_agent` (local)
fn add_agent_opt(agent_opt: Option<ck::Agent>, mixture: Mixture) -> Mixture {
    match agent_opt {
        None => Mixture::Skip(Rc::new(mixture)),
        Some(agent) => Mixture::Comma(agent, Rc::new(mixture)),
    }
}

/// `translate_mixture_zero_zero`
fn translate_mixture_zero_zero(
    parameters: &Parameters,
    mixture: &[AstAgent],
    remanent: Remanent,
    tail_size: i64,
) -> (Mixture, Remanent) {
    match mixture {
        [] => (build_skip(tail_size, Mixture::EmptyMix), remanent),
        [agent, mixture @ ..] => {
            let (agent_opt, remanent) = translate_agent(parameters, false, agent, remanent);
            let (mixture, remanent) =
                translate_mixture_zero_zero(parameters, mixture, remanent, tail_size);
            (add_agent_opt(agent_opt, mixture), remanent)
        }
    }
}

/// `translate_mixture_in_rule`
fn translate_mixture_in_rule(
    parameters: &Parameters,
    mixture: &[AstAgent],
    remanent: Remanent,
    prefix_size: i64,
    empty_size: i64,
    tail_size: i64,
) -> (Mixture, Remanent) {
    if prefix_size == 0 {
        let (tail, remanent) =
            translate_mixture_zero_zero(parameters, mixture, remanent, tail_size);
        (build_skip(empty_size, tail), remanent)
    } else {
        match mixture {
            [] => (Mixture::EmptyMix, remanent),
            [agent, mixture @ ..] => {
                let (agent_opt, remanent) = translate_agent(parameters, false, agent, remanent);
                let (mixture, remanent) = translate_mixture_in_rule(
                    parameters,
                    mixture,
                    remanent,
                    prefix_size - 1,
                    empty_size,
                    tail_size,
                );
                (add_agent_opt(agent_opt, mixture), remanent)
            }
        }
    }
}

/// `translate_mixture`
fn translate_mixture(
    parameters: &Parameters,
    mixture: &[AstAgent],
    remanent: Remanent,
) -> (Mixture, Remanent) {
    match mixture {
        [] => (Mixture::EmptyMix, remanent),
        [agent, mixture @ ..] => {
            let (agent_opt, remanent) = translate_agent(parameters, false, agent, remanent);
            let (mixture, remanent) = translate_mixture(parameters, mixture, remanent);
            (add_agent_opt(agent_opt, mixture), remanent)
        }
    }
}

/// `support_agent`
fn support_agent(ag: &AstAgent) -> Option<(&str, Vec<&str>)> {
    match ag {
        ParametricAgent::Absent(_) => None,
        ParametricAgent::Present((name, _), intfs, _) => {
            let mut list: Vec<&str> = intfs
                .iter()
                .filter_map(|s| match s {
                    Site::Port(p) => Some(p.port_name.0.as_str()),
                    Site::Counter(_) => None,
                })
                .collect();
            list.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
            Some((name.as_str(), list))
        }
    }
}

/// `compatible_agent`
fn compatible_agent(ag1: &AstAgent, ag2: &AstAgent) -> bool {
    match (support_agent(ag1), support_agent(ag2)) {
        (None, _) | (_, None) => true,
        (Some(a), Some(b)) => a == b,
    }
}

/// `longuest_prefix`: (common size, length of the lhs tail, length of the
/// rhs tail)
fn longuest_prefix(mixture1: &[AstAgent], mixture2: &[AstAgent]) -> (i64, i64, i64) {
    let mut k = 0usize;
    while k < mixture1.len() && k < mixture2.len() && compatible_agent(&mixture1[k], &mixture2[k]) {
        k += 1;
    }
    (
        k as i64,
        (mixture1.len() - k) as i64,
        (mixture2.len() - k) as i64,
    )
}

/// `refine_mixture_in_rule`
fn refine_mixture_in_rule(
    parameters: &Parameters,
    error: Errors,
    prefix_size: i64,
    empty_size: i64,
    tail_size: i64,
    mixture: &[AstAgent],
) -> (Errors, Mixture) {
    let f = |i: CAgentId| {
        if i > prefix_size - 1 {
            i + empty_size
        } else {
            i
        }
    };
    let remanent = collect_binding_label(
        parameters,
        mixture,
        &f,
        ck::DUMMY_AGENT_ID,
        (error, LMap::empty()),
    );
    let (mixture, (error, _)) = translate_mixture_in_rule(
        parameters,
        mixture,
        remanent,
        prefix_size,
        empty_size,
        tail_size,
    );
    (error, mixture)
}

/// `refine_mixture`
pub fn refine_mixture(
    parameters: &Parameters,
    error: Errors,
    mixture: &AstMixture,
) -> (Errors, Mixture) {
    // `List.flatten` shares the agents: no copy when there is one group
    let flat: std::borrow::Cow<'_, [AstAgent]> = match mixture.as_slice() {
        [] => std::borrow::Cow::Borrowed(&[]),
        [g] => std::borrow::Cow::Borrowed(g.as_slice()),
        _ => std::borrow::Cow::Owned(mixture.iter().flatten().cloned().collect()),
    };
    let mixture: &[AstAgent] = &flat;
    let remanent = collect_binding_label(
        parameters,
        mixture,
        &|i| i,
        ck::DUMMY_AGENT_ID,
        (error, LMap::empty()),
    );
    let (mixture, (error, _)) = translate_mixture(parameters, mixture, remanent);
    (error, mixture)
}

type MixF<'a> = dyn FnMut(Errors, &AstMixture) -> (Errors, Mixture) + 'a;

/// `alg_map`
pub fn alg_map(f: &mut MixF<'_>, error: Errors, alg: &AstAlg) -> (Errors, CkAlg) {
    match alg {
        AlgExpr::BinAlgOp(op, m1, m2) => {
            let (error, m1b) = alg_map(f, error, &m1.0);
            let (error, m2b) = alg_map(f, error, &m2.0);
            (
                error,
                AlgExpr::BinAlgOp(
                    *op,
                    Box::new((m1b, m1.1.clone())),
                    Box::new((m2b, m2.1.clone())),
                ),
            )
        }
        AlgExpr::UnAlgOp(op, m1) => {
            let (error, m1b) = alg_map(f, error, &m1.0);
            (error, AlgExpr::UnAlgOp(*op, Box::new((m1b, m1.1.clone()))))
        }
        AlgExpr::DiffKappaInstance(m1, pattern) => {
            let (error, m1b) = alg_map(f, error, &m1.0);
            let (error, p) = f(error, pattern);
            (
                error,
                AlgExpr::DiffKappaInstance(Box::new((m1b, m1.1.clone())), p),
            )
        }
        AlgExpr::DiffToken(m1, token) => {
            let (error, m1b) = alg_map(f, error, &m1.0);
            (
                error,
                AlgExpr::DiffToken(Box::new((m1b, m1.1.clone())), token.clone()),
            )
        }
        AlgExpr::StateAlgOp(s) => (error, AlgExpr::StateAlgOp(*s)),
        AlgExpr::AlgVar(s) => (error, AlgExpr::AlgVar(s.clone())),
        AlgExpr::TokenId(s) => (error, AlgExpr::TokenId(s.clone())),
        AlgExpr::KappaInstance(mixture) => {
            let (error, m) = f(error, mixture);
            (error, AlgExpr::KappaInstance(m))
        }
        AlgExpr::Const(x) => (error, AlgExpr::Const(*x)),
        AlgExpr::If(cond, yes, no) => {
            let (error, c) = bool_map(f, error, &cond.0);
            let (error, y) = alg_map(f, error, &yes.0);
            let (error, n) = alg_map(f, error, &no.0);
            (
                error,
                AlgExpr::If(
                    Box::new((c, cond.1.clone())),
                    Box::new((y, yes.1.clone())),
                    Box::new((n, no.1.clone())),
                ),
            )
        }
    }
}

/// `bool_map`
pub fn bool_map(
    f: &mut MixF<'_>,
    error: Errors,
    alg: &BoolExpr<AstMixture, String>,
) -> (Errors, BoolExpr<Mixture, String>) {
    match alg {
        BoolExpr::True => (error, BoolExpr::True),
        BoolExpr::False => (error, BoolExpr::False),
        BoolExpr::UnBoolOp(op, b1) => {
            let (error, b) = bool_map(f, error, &b1.0);
            (error, BoolExpr::UnBoolOp(*op, Box::new((b, b1.1.clone()))))
        }
        BoolExpr::BinBoolOp(op, b1, b2) => {
            let (error, x) = bool_map(f, error, &b1.0);
            let (error, y) = bool_map(f, error, &b2.0);
            (
                error,
                BoolExpr::BinBoolOp(
                    *op,
                    Box::new((x, b1.1.clone())),
                    Box::new((y, b2.1.clone())),
                ),
            )
        }
        BoolExpr::CompareOp(op, m1, m2) => {
            let (error, x) = alg_map(f, error, &m1.0);
            let (error, y) = alg_map(f, error, &m2.0);
            (
                error,
                BoolExpr::CompareOp(
                    *op,
                    Box::new((x, m1.1.clone())),
                    Box::new((y, m2.1.clone())),
                ),
            )
        }
    }
}

/// `print_expr_map`
fn print_expr_map(
    f: &mut MixF<'_>,
    error: Errors,
    alg: &PrintExpr<AstAlg>,
) -> (Errors, PrintExpr<CkAlg>) {
    match alg {
        PrintExpr::StrPexpr(s) => (error, PrintExpr::StrPexpr(s.clone())),
        PrintExpr::AlgPexpr((alg, pos)) => {
            let (error, a) = alg_map(f, error, alg);
            (error, PrintExpr::AlgPexpr((a, pos.clone())))
        }
    }
}

/// `List.fold_left (fun (error, list) elt -> ... elt' :: list) (error, [])
/// (List.rev l)`: the elements are mapped last first
fn print_expr_list_map(
    f: &mut MixF<'_>,
    error: Errors,
    l: &[PrintExpr<AstAlg>],
) -> (Errors, Vec<PrintExpr<CkAlg>>) {
    let mut error = error;
    let mut out = Vec::with_capacity(l.len());
    for x in l.iter().rev() {
        let (e, y) = print_expr_map(f, error, x);
        error = e;
        out.push(y);
    }
    out.reverse();
    (error, out)
}

/// `alg_with_pos_map`
fn alg_with_pos_map(
    f: &mut MixF<'_>,
    error: Errors,
    (x, pos): &Annoted<AstAlg>,
) -> (Errors, Annoted<CkAlg>) {
    let (error, y) = alg_map(f, error, x);
    (error, (y, pos.clone()))
}

/// `bool_with_pos_map`
fn bool_with_pos_map(
    f: &mut MixF<'_>,
    error: Errors,
    (x, pos): &Annoted<BoolExpr<AstMixture, String>>,
) -> (Errors, Annoted<BoolExpr<Mixture, String>>) {
    let (error, y) = bool_map(f, error, x);
    (error, (y, pos.clone()))
}

/// `refine_token`
fn refine_token(
    parameters: &Parameters,
    error: Errors,
    token: &Annoted<String>,
) -> (Errors, Annoted<String>) {
    match get_called_from(parameters) {
        CalledFrom::KaSa => warn(
            parameters,
            error,
            (FILE, 677),
            "Tokens are not implemented in KaSa yet",
            Exn::Exit,
            token.clone(),
        ),
        CalledFrom::KaSim | CalledFrom::Internalised | CalledFrom::Server => (error, token.clone()),
    }
}

/// `refine_init_t`
fn refine_init_t(
    parameters: &Parameters,
    error: Errors,
    init: &InitT<AstMixture, String>,
) -> (Errors, InitT<Mixture, String>) {
    match init {
        InitT::InitMix((mixture, pos)) => {
            let (error, mixture) = refine_mixture(parameters, error, mixture);
            (error, InitT::InitMix((mixture, pos.clone())))
        }
        InitT::InitTok(tk_l) => {
            // `List_util.fold_right_map`: last token first
            let mut error = error;
            let mut out = Vec::with_capacity(tk_l.len());
            for x in tk_l.iter().rev() {
                let (e, y) = refine_token(parameters, error, x);
                error = e;
                out.push(y);
            }
            out.reverse();
            (error, InitT::InitTok(out))
        }
    }
}

/// `refine_agent_sig`
fn refine_agent_sig(
    parameters: &Parameters,
    error: Errors,
    agent_set: StringSet,
    agent: &ast::AgentSig,
) -> (Errors, StringSet, Option<ck::AgentSig>) {
    let (error, agent_set) = match agent {
        ParametricAgent::Absent(_) => (error, agent_set),
        ParametricAgent::Present((name, _), _, _) => {
            check_freshness(parameters, error, "Agent", name, agent_set)
        }
    };
    let (error, m) = scan_agent(
        parameters,
        ck::DUMMY_AGENT_ID,
        agent,
        (error, LMap::empty()),
    );
    let (agent, (error, _)) =
        translate_agent(parameters, true, agent, (error, (m, LnkIdSet::empty())));
    (error, agent_set, agent)
}

/// `refine_var`
fn refine_var(
    parameters: &Parameters,
    error: Errors,
    id_set: StringSet,
    var: &ast::VariableDef<AstMixture, String>,
) -> (Errors, StringSet, ck::Variable<Mixture>) {
    let ((string, pos), (alg, pos2)) = var;
    let (error, id_set) = check_freshness(parameters, error, "Label", string, id_set);
    let (error, alg2) = alg_map(&mut |e, m| refine_mixture(parameters, e, m), error, alg);
    (
        error,
        id_set,
        ((string.clone(), pos.clone()), (alg2, pos2.clone())),
    )
}

/// `dump_rule`
fn dump_rule(rule: &ast::Rule) -> String {
    ocaml_compat::ostr::of_bytes(&ocaml_compat::format::asprint(|f| {
        print_ast_rule(f, rule);
        f.print_flush();
    }))
}

/// `dump_rule_no_rate`
fn dump_rule_no_rate(rule: &ast::Rule) -> String {
    ocaml_compat::ostr::of_bytes(&ocaml_compat::format::asprint(|f| {
        print_rule_content(f, rule.bidirectional, &rule.rewrite);
        f.print_flush();
    }))
}

/// `Ast.split_mixture`
fn split_mixture(m: &AstMixture) -> (AstMixture, AstMixture) {
    let mut lhs = Vec::with_capacity(m.len());
    let mut rhs = Vec::with_capacity(m.len());
    for l in m {
        let mut ll = Vec::new();
        let mut rr = Vec::new();
        for ag in l {
            match ag {
                ParametricAgent::Absent(_) => {}
                ParametricAgent::Present(na, intf, modif) => {
                    let pos = &na.1;
                    match modif {
                        AgentMod::Create => {
                            ll.push(ParametricAgent::Absent(pos.clone()));
                            rr.push(ParametricAgent::Present(
                                na.clone(),
                                intf.clone(),
                                AgentMod::NoMod,
                            ));
                        }
                        AgentMod::Erase => {
                            ll.push(ParametricAgent::Present(
                                na.clone(),
                                intf.clone(),
                                AgentMod::NoMod,
                            ));
                            rr.push(ParametricAgent::Absent(pos.clone()));
                        }
                        AgentMod::NoMod => {
                            // fold_left consing: the sites come out reversed
                            let mut intfl = Vec::with_capacity(intf.len());
                            let mut intfr = Vec::with_capacity(intf.len());
                            for s in intf.iter().rev() {
                                match s {
                                    Site::Port(p) => {
                                        intfl.push(Site::Port(ast::Port {
                                            port_name: p.port_name.clone(),
                                            port_int: p.port_int.clone(),
                                            port_int_mod: None,
                                            port_link: p.port_link.clone(),
                                            port_link_mod: None,
                                        }));
                                        intfr.push(Site::Port(ast::Port {
                                            port_name: p.port_name.clone(),
                                            port_int: match p.port_int_mod.as_deref() {
                                                None => p.port_int.clone(),
                                                Some((x, pos)) => {
                                                    vec![(Some(x.clone()), pos.clone())]
                                                }
                                            },
                                            port_int_mod: None,
                                            port_link: match p.port_link_mod.as_deref() {
                                                None => p.port_link.clone(),
                                                Some(None) => vec![(LLink::LnkFree, Loc::dummy())],
                                                Some(Some((i, pos))) => {
                                                    vec![(LLink::LnkValue(*i, ()), pos.clone())]
                                                }
                                            },
                                            port_link_mod: None,
                                        }));
                                    }
                                    Site::Counter(c) => {
                                        intfl.push(Site::Counter(Box::new(ast::Counter {
                                            counter_delta: (0, Loc::dummy()),
                                            ..(**c).clone()
                                        })));
                                        intfr.push(Site::Counter(Box::new(ast::Counter {
                                            counter_test: None,
                                            ..(**c).clone()
                                        })));
                                    }
                                }
                            }
                            ll.push(ParametricAgent::Present(na.clone(), intfl, AgentMod::NoMod));
                            rr.push(ParametricAgent::Present(na.clone(), intfr, AgentMod::NoMod));
                        }
                    }
                }
            }
        }
        lhs.push(ll);
        rhs.push(rr);
    }
    (lhs, rhs)
}

// DUPLICATE RULES FOR POTENTIAL CONFLICTS OR SEQUENTIAL BINDING

/// `conflict_between_sites`
fn conflict_between_sites(
    site1: &str,
    site2: &str,
    interface1: &Interface<ck::Counter>,
    interface2: &Interface<ck::Counter>,
) -> bool {
    has_free_site(site1, interface1)
        && has_bound_site(site1, interface2)
        && !has_site(site2, interface1)
        && !has_site(site2, interface2)
}

/// `add_conflict_site_to_agents`
fn add_conflict_site_to_agents(
    new_port_name: &str,
    port_link: &ck::Link,
    error: Errors,
    agent1: &ck::Agent,
    agent2: &ck::Agent,
) -> (Errors, ck::Agent, ck::Agent) {
    let new_port = Port {
        port_name: new_port_name.to_string(),
        port_link: port_link.clone(),
        port_int: Vec::new(),
        port_free: Some(true),
    };
    let interface1 = Interface::PortSep(new_port.clone(), Rc::new(agent1.ag_intf.clone()));
    let interface2 = Interface::PortSep(new_port, Rc::new(agent2.ag_intf.clone()));
    (
        error,
        ck::Agent {
            ag_intf: interface1,
            ..agent1.clone()
        },
        ck::Agent {
            ag_intf: interface2,
            ..agent2.clone()
        },
    )
}

type Traversed = (Mixture, Mixture, bool, bool);

/// `traverse_rule_and_add_site`
fn traverse_rule_and_add_site(
    parameters: &Parameters,
    error: Errors,
    lhs: &Mixture,
    rhs: &Mixture,
    agent: &str,
    there_is_a_potential_conflict: &dyn Fn(
        &Interface<ck::Counter>,
        &Interface<ck::Counter>,
    ) -> bool,
    add_conflict_site: &dyn Fn(Errors, &ck::Agent, &ck::Agent) -> (Errors, ck::Agent, ck::Agent),
    is_not_allowed: &dyn Fn(&Interface<ck::Counter>) -> bool,
) -> (Errors, Traversed) {
    use Mixture::*;
    let tail = |m: &Mixture| -> Option<(Option<ck::Agent>, Mixture)> {
        match m {
            Skip(x) => Some((None, (**x).clone())),
            Comma(a, x) | Dot(_, a, x) | Plus(_, a, x) => Some((Some(a.clone()), (**x).clone())),
            EmptyMix => None,
        }
    };
    let _ = tail;
    let skip_pair = matches!(
        (lhs, rhs),
        (Skip(_), Skip(_) | Comma(..) | Dot(..) | Plus(..))
            | (Comma(..) | Dot(..) | Plus(..), Skip(_))
    );
    if skip_pair {
        let (l2, r2) = match (lhs, rhs) {
            (
                Skip(l) | Comma(_, l) | Dot(_, _, l) | Plus(_, _, l),
                Skip(r) | Comma(_, r) | Dot(_, _, r) | Plus(_, _, r),
            ) => (l, r),
            _ => {
                return warn(
                    parameters,
                    error,
                    (FILE, 816),
                    "",
                    Exn::Exit,
                    (lhs.clone(), rhs.clone(), false, false),
                )
            }
        };
        let (error, (l3, r3, was_changed, not_allowed)) = traverse_rule_and_add_site(
            parameters,
            error,
            l2,
            r2,
            agent,
            there_is_a_potential_conflict,
            add_conflict_site,
            is_not_allowed,
        );
        return (
            error,
            (
                modify_mixture(&mut |_, _| (None, l3.clone()), lhs),
                modify_mixture(&mut |_, _| (None, r3.clone()), rhs),
                was_changed,
                not_allowed,
            ),
        );
    }
    let same = match (lhs, rhs) {
        (Comma(a1, l), Comma(a2, r))
        | (Dot(_, a1, l), Dot(_, a2, r))
        | (Plus(_, a1, l), Plus(_, a2, r))
            if a1.agent_name == a2.agent_name =>
        {
            Some((a1, l, a2, r))
        }
        _ => None,
    };
    if let Some((agent1, l, agent2, r)) = same {
        let (error, (l3, r3, was_changed, not_allowed)) = traverse_rule_and_add_site(
            parameters,
            error,
            l,
            r,
            agent,
            there_is_a_potential_conflict,
            add_conflict_site,
            is_not_allowed,
        );
        let ((error, agent1, agent2), was_changed, not_allowed) =
            if agent == agent1.agent_name && is_not_allowed(&agent2.ag_intf) {
                ((error, agent1.clone(), agent2.clone()), was_changed, true)
            } else if agent == agent1.agent_name
                && there_is_a_potential_conflict(&agent1.ag_intf, &agent2.ag_intf)
            {
                (add_conflict_site(error, agent1, agent2), true, not_allowed)
            } else {
                (
                    (error, agent1.clone(), agent2.clone()),
                    was_changed,
                    not_allowed,
                )
            };
        return (
            error,
            (
                modify_mixture(&mut |_, _| (Some(agent1.clone()), l3.clone()), lhs),
                modify_mixture(&mut |_, _| (Some(agent2.clone()), r3.clone()), rhs),
                was_changed,
                not_allowed,
            ),
        );
    }
    match (lhs, rhs) {
        (EmptyMix, EmptyMix) | (Skip(_), _) | (_, Skip(_)) => {
            (error, (lhs.clone(), rhs.clone(), false, false))
        }
        _ => warn(
            parameters,
            error,
            (FILE, 816),
            "",
            Exn::Exit,
            (lhs.clone(), rhs.clone(), false, false),
        ),
    }
}

type CkRule = ck::Rule<Mixture>;

/// `add_conflict_site_to_rule`
fn add_conflict_site_to_rule(
    parameters: &Parameters,
    error: Errors,
    agent: &str,
    site1: &str,
    site2: &str,
    rule: &CkRule,
) -> (Errors, CkRule, bool, bool) {
    let there_is_a_potential_conflict =
        |i1: &Interface<ck::Counter>, i2: &Interface<ck::Counter>| {
            conflict_between_sites(site1, site2, i1, i2)
                || conflict_between_sites(site2, site1, i1, i2)
        };
    let add_conflict_site = |error: Errors, agent1: &ck::Agent, agent2: &ck::Agent| {
        let new_port_name = if has_site(site1, &agent1.ag_intf) {
            site2
        } else {
            site1
        };
        add_conflict_site_to_agents(new_port_name, &ck::Link::Free, error, agent1, agent2)
    };
    let is_not_allowed =
        |i: &Interface<ck::Counter>| has_bound_site(site1, i) && has_bound_site(site2, i);
    let (error, (lhs, rhs, was_changed, is_not_allowed)) = traverse_rule_and_add_site(
        parameters,
        error,
        &rule.lhs,
        &rule.rhs,
        agent,
        &there_is_a_potential_conflict,
        &add_conflict_site,
        &is_not_allowed,
    );
    (
        error,
        CkRule {
            lhs,
            rhs,
            ..rule.clone()
        },
        was_changed,
        is_not_allowed,
    )
}

/// `add_sequential_site_to_rule`
fn add_sequential_site_to_rule(
    parameters: &Parameters,
    error: Errors,
    agent: &str,
    site1: &str,
    site2: &str,
    rule: &CkRule,
) -> (Errors, CkRule, bool, bool) {
    let is_not_allowed =
        |i: &Interface<ck::Counter>| has_free_site(site1, i) && has_bound_site(site2, i);
    let conflict = |i1: &Interface<ck::Counter>, i2: &Interface<ck::Counter>| {
        conflict_between_sites(site2, site1, i1, i2)
    };
    let some = ck::Link::LnkSome(Loc::dummy());
    let add = |error: Errors, a1: &ck::Agent, a2: &ck::Agent| {
        add_conflict_site_to_agents(site1, &some, error, a1, a2)
    };
    let (error, (lhs, rhs, was_changed, is_not_allowed)) = traverse_rule_and_add_site(
        parameters,
        error,
        &rule.lhs,
        &rule.rhs,
        agent,
        &conflict,
        &add,
        &is_not_allowed,
    );
    (
        error,
        CkRule {
            lhs,
            rhs,
            ..rule.clone()
        },
        was_changed,
        is_not_allowed,
    )
}

/// `conflicts_guard_p_name`
fn conflicts_guard_p_name(agent: &str, site1: &str, site2: &str) -> String {
    format!("@co-{agent}-{site1}-{site2}")
}

/// `sequential_guard_p_name`
fn sequential_guard_p_name(agent: &str, site1: &str, site2: &str) -> String {
    format!("@sq-{agent}-{site1}-{site2}")
}

/// `add_param_to_guard`
fn add_param_to_guard(
    guard_opt: &Option<Guard<String>>,
    agent: &str,
    site1: &str,
    site2: &str,
    negate: bool,
    loc: &Loc,
    guard_p_name: fn(&str, &str, &str) -> String,
) -> Option<Guard<String>> {
    let guardp = Formula::P((guard_p_name(agent, site1, site2), loc.clone()));
    let guardp = if negate {
        Formula::Not(Box::new(guardp))
    } else {
        guardp
    };
    match guard_opt {
        None => Some(guardp),
        Some(guard) => Some(Formula::And(Box::new(guard.clone()), Box::new(guardp))),
    }
}

/// `(label, guard, (rule, pos))`
type CkRuleDef = (
    Option<Annoted<String>>,
    Option<Guard<String>>,
    Annoted<CkRule>,
);
type SiteTriple = (Annoted<String>, Annoted<String>, Annoted<String>);
type AddSite = fn(&Parameters, Errors, &str, &str, &str, &CkRule) -> (Errors, CkRule, bool, bool);

/// `add_rules_with_conflicts_and_sequential`
fn add_rules_with_conflicts_and_sequential(
    parameters: &Parameters,
    error: Errors,
    rule: CkRuleDef,
    conflicts: &[SiteTriple],
    sequential_bonds: &[SiteTriple],
    index_conflict: i64,
    index_seq: i64,
) -> (Errors, Vec<CkRuleDef>, i64, i64) {
    let rename_rule = |rule_string_opt: &Option<Annoted<String>>,
                       suffix: &str,
                       i: i64|
     -> Option<Annoted<String>> {
        let suffix = format!("'{suffix}_{i}");
        match rule_string_opt {
            None => Some((suffix, Loc::dummy())),
            Some((rule_string, p)) => Some((format!("{rule_string}{suffix}"), p.clone())),
        }
    };
    let add_rules = |error: Errors,
                     add_site_to_rule: AddSite,
                     guard_p_name: fn(&str, &str, &str) -> String,
                     initial_rules: Vec<CkRuleDef>,
                     modifications: &[SiteTriple],
                     suffix: &str,
                     i: i64|
     -> (Errors, Vec<CkRuleDef>, i64) {
        let mut acc = (error, initial_rules, i);
        for ((agent, _), (site1, _), (site2, _)) in modifications {
            let (mut error, rules, mut i) = acc;
            let mut out: Vec<CkRuleDef> = Vec::new();
            // fold_left consing onto []: `out` is kept head last
            for (id, guard, (rule, p)) in rules {
                let (e, new_rule, was_changed, is_not_allowed) =
                    add_site_to_rule(parameters, error, agent, site1, site2, &rule);
                error = e;
                let guard_og_rule =
                    add_param_to_guard(&guard, agent, site1, site2, true, &p, guard_p_name);
                if is_not_allowed {
                    out.push((id, guard_og_rule, (rule, p)));
                } else if was_changed {
                    let guard_new_rule =
                        add_param_to_guard(&guard, agent, site1, site2, false, &p, guard_p_name);
                    let renamed = rename_rule(&id, suffix, i);
                    // (og :: new :: rules): new pushed first (deeper)
                    out.push((renamed, guard_new_rule, (new_rule, p.clone())));
                    out.push((id, guard_og_rule, (rule, p)));
                    i += 1;
                } else {
                    out.push((id, guard, (rule, p)));
                }
            }
            out.reverse();
            acc = (error, out, i);
        }
        acc
    };
    let (error, new_rules, index_conflict) = add_rules(
        error,
        add_conflict_site_to_rule,
        conflicts_guard_p_name,
        vec![rule],
        conflicts,
        "conflict",
        index_conflict,
    );
    let (error, new_rules, index_sequential) = add_rules(
        error,
        add_sequential_site_to_rule,
        sequential_guard_p_name,
        new_rules,
        sequential_bonds,
        "seq_bond",
        index_seq,
    );
    (error, new_rules, index_conflict, index_sequential)
}

/// `translate_rule` of `translate_compil`
fn translate_rule(
    parameters: &Parameters,
    error: Errors,
    (rule, pos): (&ast::Rule, &Loc),
) -> (Errors, Option<CkRule>) {
    let ((ast_lhs, ast_rhs), (prefix, tail_lhs, tail_rhs)) = match &rule.rewrite {
        RuleContent::Edit(e) => {
            let (l, r) = split_mixture(&e.mix);
            let l: Vec<AstAgent> = l.into_iter().flatten().collect();
            let r: Vec<AstAgent> = r.into_iter().flatten().collect();
            // the prefix is the longest compatible prefix in agents, as for
            // the arrow form (UB-83: upstream used the number of lines of
            // the edit mixture); the tails stay 0 (the mixtures are aligned)
            let (prefix, _, _) = longuest_prefix(&l, &r);
            ((l, r), (prefix, 0, 0))
        }
        RuleContent::Arrow(a) => {
            let l: Vec<AstAgent> = a.lhs.iter().flatten().cloned().collect();
            let r: Vec<AstAgent> = a.rhs.iter().flatten().cloned().collect();
            let p = longuest_prefix(&l, &r);
            ((l, r), p)
        }
    };
    if get_syntax_version(parameters) == SyntaxVersion::V4 && (tail_lhs > 0 || tail_rhs > 0) {
        return warn_gen(
            parameters,
            error,
            None,
            (FILE, 963),
            "missaligned rule: the rule is ignored",
            Some(pos),
            Exn::Exit,
            None,
        );
    }
    let (error, lhs) = refine_mixture_in_rule(parameters, error, prefix, 0, tail_rhs, &ast_lhs);
    let (error, rhs) = refine_mixture_in_rule(parameters, error, prefix, tail_lhs, 0, &ast_rhs);
    let mut rf = |e: Errors, m: &AstMixture| refine_mixture(parameters, e, m);
    let (error, k_def) = alg_with_pos_map(&mut rf, error, &rule.k_def);
    let (error, k_un) = match rule.k_un.as_ref().map(|r| r.0.clone()) {
        None => (error, None),
        Some(a) => {
            let (error, a) = alg_with_pos_map(&mut rf, error, &a);
            (error, Some(a))
        }
    };
    let original_ast = dump_rule(rule);
    let original_ast_no_rate = dump_rule_no_rate(rule);
    let rule_direct = ast::Rule {
        bidirectional: false,
        ..rule.clone()
    };
    let direct_ast = dump_rule(&rule_direct);
    let direct_ast_no_rate = dump_rule_no_rate(&rule_direct);
    (
        error,
        Some(CkRule {
            position: pos.clone(),
            prefix,
            interprete_delta: ck::Direction::Direct,
            delta: tail_lhs,
            lhs,
            rhs,
            k_def,
            k_un,
            ast: direct_ast,
            ast_no_rate: direct_ast_no_rate,
            original_ast,
            original_ast_no_rate,
            from_a_biderectional_rule: rule.bidirectional,
        }),
    )
}

/// `translate_compil`
pub fn translate_compil(
    parameters: &Parameters,
    error: Errors,
    compil: &ParsingCompil,
) -> (Errors, CkCompil) {
    let mut rf = |e: Errors, m: &AstMixture| refine_mixture(parameters, e, m);
    // variables
    let mut error = error;
    let mut id_set = StringSet::new();
    let mut variables = Vec::with_capacity(compil.variables.len());
    for var in &compil.variables {
        let (e, s, v) = refine_var(parameters, error, id_set, var);
        error = e;
        id_set = s;
        variables.push(v);
    }
    // signatures
    let mut agent_set = StringSet::new();
    let mut signatures = Vec::with_capacity(compil.signatures.len());
    for agent in &compil.signatures {
        let (e, s, agent) = refine_agent_sig(parameters, error, agent_set, agent);
        agent_set = s;
        error = match agent {
            None => {
                warn(
                    parameters,
                    e,
                    (FILE, 1026),
                    "There shall be no missing agents in agent declarations",
                    Exn::Exit,
                    (),
                )
                .0
            }
            Some(agent) => {
                signatures.push(agent);
                e
            }
        };
    }
    // observables
    let mut observables = Vec::with_capacity(compil.observables.len());
    for alg in &compil.observables {
        let (e, a) = alg_with_pos_map(&mut rf, error, alg);
        error = e;
        observables.push(a);
    }
    // rules (rules_rev: head = last)
    let mut rules_rev: Vec<CkRuleDef> = Vec::new(); // kept in order (head first = last pushed)
    for (id, guard, (rule, p)) in &compil.rules {
        if let Some(id) = id {
            let (e, s) = check_freshness(parameters, error, "Label", &id.0, id_set);
            error = e;
            id_set = s;
        }
        let (e, direct) = translate_rule(parameters, error, (rule, p));
        error = e;
        let Some(direct) = direct else { continue };
        if rule.bidirectional {
            let rewrite = match &rule.rewrite {
                RuleContent::Edit(_) => raise(Exn::Failure(
                    "bidirectional edit rules are impossible".into(),
                )),
                RuleContent::Arrow(a) => RuleContent::Arrow(ArrowNotation {
                    lhs: a.rhs.clone(),
                    rhs: a.lhs.clone(),
                    rm_token: a.add_token.clone(),
                    add_token: a.rm_token.clone(),
                }),
            };
            let reverse_rule = ast::Rule {
                rewrite,
                bidirectional: false,
                k_def: match &rule.k_op {
                    None => kappa_terms::alg_expr::const_(Nbr::I(0)),
                    Some(k) => k.clone(),
                },
                k_un: rule.k_op_un.clone(),
                k_op_un: None,
                k_op: None,
            };
            let reverse_ast = dump_rule(&reverse_rule);
            let reverse_ast_no_rate = dump_rule_no_rate(&reverse_rule);
            let k_op_src = match &rule.k_op {
                None => kappa_terms::alg_expr::const_(Nbr::I(0)),
                Some(k) => k.clone(),
            };
            let (e, k_op) = alg_with_pos_map(&mut rf, error, &k_op_src);
            let (e, k_op_un) = match rule.k_op_un.as_ref().map(|r| r.0.clone()) {
                None => (e, None),
                Some(a) => {
                    let (e, a) = alg_with_pos_map(&mut rf, e, &a);
                    (e, Some(a))
                }
            };
            error = e;
            let reverse = CkRule {
                position: p.clone(),
                prefix: direct.prefix,
                delta: direct.delta,
                interprete_delta: ck::Direction::Reverse,
                lhs: direct.rhs.clone(),
                rhs: direct.lhs.clone(),
                k_def: k_op,
                k_un: k_op_un,
                ast: reverse_ast,
                ast_no_rate: reverse_ast_no_rate,
                original_ast: direct.original_ast.clone(),
                original_ast_no_rate: direct.original_ast_no_rate.clone(),
                from_a_biderectional_rule: rule.bidirectional,
            };
            rules_rev.push((id.clone(), guard.clone(), (direct, p.clone())));
            rules_rev.push((id.clone(), guard.clone(), (reverse, p.clone())));
        } else {
            rules_rev.push((id.clone(), guard.clone(), (direct, p.clone())));
        }
    }
    // init
    let mut init = Vec::with_capacity(compil.init.len());
    for (guard, alg_ex, init_t) in &compil.init {
        let (e, alg) = alg_with_pos_map(&mut rf, error, alg_ex);
        let (e, i) = refine_init_t(parameters, e, init_t);
        error = e;
        init.push((guard.clone(), alg, i));
    }
    // perturbations
    let mut perturbations = Vec::with_capacity(compil.perturbations.len());
    for ((alarm, b, m, o), p) in &compil.perturbations {
        let (e, b2) = match b {
            None => (error, None),
            Some(b) => {
                let (e, b2) = bool_with_pos_map(&mut rf, error, b);
                (e, Some(b2))
            }
        };
        let (e, o2) = match o {
            None => (e, None),
            Some(o) => {
                let (e, o2) = bool_with_pos_map(&mut rf, e, o);
                (e, Some(o2))
            }
        };
        error = e;
        let mut m2 = Vec::new();
        for modif in m {
            match modif {
                ast::ModifExpr::Apply(a, r) => {
                    let (e, a2) = alg_with_pos_map(&mut rf, error, a);
                    let (e, tr) = translate_rule(parameters, e, (&r.0, &r.1));
                    error = e;
                    if let Some(m3) = tr {
                        m2.push(ast::ModifExpr::Apply(a2, (m3.clone(), r.1.clone())));
                        rules_rev.push((None, None, (m3, r.1.clone())));
                    }
                }
                ast::ModifExpr::Update(x, y) => {
                    let (e, y2) = alg_with_pos_map(&mut rf, error, y);
                    error = e;
                    m2.push(ast::ModifExpr::Update(x.clone(), y2));
                }
                ast::ModifExpr::Stop(l) => {
                    let (e, l2) = print_expr_list_map(&mut rf, error, l);
                    error = e;
                    m2.push(ast::ModifExpr::Stop(l2));
                }
                ast::ModifExpr::Snapshot(raw, l) => {
                    let (e, l2) = print_expr_list_map(&mut rf, error, l);
                    error = e;
                    m2.push(ast::ModifExpr::Snapshot(*raw, l2));
                }
                ast::ModifExpr::Print(..)
                | ast::ModifExpr::Din(..)
                | ast::ModifExpr::DinOff(..)
                | ast::ModifExpr::CflowMix(..)
                | ast::ModifExpr::PlotEntry
                | ast::ModifExpr::CflowLabel(..)
                | ast::ModifExpr::SpeciesOf(..) => {}
            }
        }
        perturbations.push(((*alarm, b2, m2, o2), p.clone()));
    }
    // conflicts and sequential bonds: `rules_rev` is visited in order;
    // each expansion is prepended to the accumulator
    let mut acc_rev: Vec<Vec<CkRuleDef>> = Vec::new();
    let mut index_conflict = 0;
    let mut index_seq = 0;
    for r in rules_rev {
        let (e, with_conflicts, ic, is) = add_rules_with_conflicts_and_sequential(
            parameters,
            error,
            r,
            &compil.conflicts,
            &compil.sequential_bonds,
            index_conflict,
            index_seq,
        );
        error = e;
        index_conflict = ic;
        index_seq = is;
        acc_rev.push(with_conflicts);
    }
    // final list = List.rev (expansion_n @ ... @ expansion_1)
    let mut rules: Vec<CkRuleDef> = Vec::new();
    for chunk in acc_rev.into_iter().rev() {
        rules.extend(chunk);
    }
    rules.reverse();
    (
        error,
        CkCompil {
            filenames: compil.filenames.clone(),
            variables,
            signatures,
            rules,
            observables,
            init,
            perturbations,
            configurations: compil.configurations.clone(),
            tokens: compil.tokens.clone(),
            volumes: compil.volumes.clone(),
            guard_param_values: compil.guard_param_values.clone(),
            conflicts: compil.conflicts.clone(),
            sequential_bonds: compil.sequential_bonds.clone(),
        },
    )
}
