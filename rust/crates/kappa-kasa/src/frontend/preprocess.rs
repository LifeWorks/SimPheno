//! Port of core/KaSa_rep/frontend/preprocess.ml (`Preprocess`): from the
//! ckappa model to the compiled model of KaSa (`translate_c_compil`), and
//! the raw (Low accuracy) contact map with its DOT and GEPHI outputs.
//!
//! OCaml lists are `Vec`s in list order (the head first) throughout the
//! compiled model (`Cckappa_sig.actions`, `mixture.plus`/`dot`, ...).
//!
//! Faithfulness points (upstream behaviour reproduced):
//! * `translate_view` records the dead internal states of a site in
//!   `dead_state_sites` (UB-100: upstream computed and dropped them, so an
//!   agent was dead only because of undefined sites or dead links);
//! * `translate_rule` marks the pair (Ghost, Ghost) as "dead" like a
//!   removed unknown agent (the flag is unused);
//! * `set_released_sites` returns the initial set (not the accumulator)
//!   for a site of the lhs that is missing in the rhs;
//! * `dot_of_contact_map` drops the errors of its second fold.

use super::cckappa_sig::{
    self as cc, CounterAction, EnrichedInit, EnrichedRule, EnrichedVariable, IntervalAgent,
    KaSimSiteSet, KappaHandler, Port, ProperAgent, SiteAddress,
};
use super::ckappa_sig::{
    self as ck, CAgentId, CAgentName, CGuardParameter, CSiteName, CState, CkCompil, CounterTest,
    Interface, Interval, Link, SiteMap, SiteType, StateDic,
};
use crate::ok;
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::logical_formulae::Formula;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_grammar::ast::{InitT, ModifExpr, PExpr, Perturbation, PerturbationBody};
use kappa_logging::graph_loggers::{dot_color_encoding, shape_in_dot};
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception::{warn, warn_gen};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::headers;
use kappa_params::remanent_parameters::{
    get_called_from, get_contact_map, get_logger, get_pure_contact, get_syntax_version,
    open_contact_map_file, set_logger,
};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters, SyntaxVersion};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::lkappa::Guard;
use kappa_terms::primitives::PrintExpr;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{
    NearlyInfImperatif as NI, NearlyInfIntIntIntStorageImperatifImperatifImperatif as AS3,
    NearlyInfIntIntStorageImperatifImperatif as AS2, QuickNearlyInfImperatif as QS, Storage,
};
use kappa_toolset::map_wrapper::{map, set};
use kappa_toolset::misc_sa;
use kappa_toolset::tools_kasa::make_id_compatible_with_dot_format;
use ocaml_compat::format::Arg;

pub const FILE: &str = "core/KaSa_rep/frontend/preprocess.ml";

/// `local_trace`
pub const LOCAL_TRACE: bool = false;

fn w<T>(p: &Parameters, e: Errors, line: i64, message: &str, default: T) -> (Errors, T) {
    warn(p, e, (FILE, line), message, Exn::Exit, default)
}

fn w_pos<T>(
    p: &Parameters,
    e: Errors,
    line: i64,
    message: &str,
    pos: &Loc,
    default: T,
) -> (Errors, T) {
    warn_gen(
        p,
        e,
        None,
        (FILE, line),
        message,
        Some(pos),
        Exn::Exit,
        default,
    )
}

/// `Exception.check_point Exception.warn parameters error error' __POS__
/// ?message ?pos exn`
fn check_point(
    p: &Parameters,
    error: Errors,
    error2: Errors,
    line: i64,
    message: &str,
    pos: Option<&Loc>,
    exn: Exn,
) -> Errors {
    if error.ptr_eq(&error2) {
        error
    } else {
        warn_gen(p, error2, None, (FILE, line), message, pos, exn, ()).0
    }
}

fn cp(p: &Parameters, error: Errors, error2: Errors, line: i64) -> Errors {
    check_point(p, error, error2, line, "", None, Exn::Exit)
}

/// `compare_unit_*` (the associated data are `()`)
fn cu(_: &(), _: &()) -> i64 {
    0
}

/// `Dictionary.allocate_bool parameters error compare_unit value ()
/// Misc_sa.const_unit dic`: (new entry?, its id)
fn allocate_bool<K: Ord + Clone>(
    p: &Parameters,
    e: Errors,
    value: K,
    dic: &Dictionary<K, (), ()>,
) -> (Errors, (bool, Option<i64>)) {
    let (e, (b, o)) = Dictionary::allocate_bool(p, e, &mut cu, value, (), &mut |_| (), dic);
    (e, (b, o.map(|(i, _, _, _)| i)))
}

// ---------------------------------------------------------------------------
// helpers of other frontend modules (`Cckappa_sig`, `Handler`,
// `Prepreprocess`) used here

use super::cckappa_sig::{build_address, dummy_init, empty_actions, map_agent, upgrade_interface};
use super::handler::{complementary_interface, is_counter, last_state_of_site, translate_site};

/// `Handler.translate_agent ~message ~ml_pos:(Some __POS__) parameter
/// error handler ag` (`ml_pos` is a line of preprocess.ml)
fn translate_agent(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    ag: CAgentName,
    message: &str,
    ml_pos: Option<(&str, i64)>,
) -> (Errors, String) {
    super::handler::translate_agent_gen(ml_pos, None, message, p, error, handler, ag)
}

type CM = cc::Mixture;
type CAlg = AlgExpr<ck::Mixture, String>;
type CcAlg = AlgExpr<CM, String>;
type CBool = BoolExpr<ck::Mixture, String>;
type CcBool = BoolExpr<CM, String>;
type MixF<'a> = dyn FnMut(Errors, &ck::Mixture) -> (Errors, CM) + 'a;

/// `Prepreprocess.alg_map f error alg`
fn alg_map(f: &mut MixF<'_>, error: Errors, alg: &CAlg) -> (Errors, CcAlg) {
    match alg {
        AlgExpr::BinAlgOp(op, m1, m2) => {
            let (error, m1p) = alg_map(f, error, &m1.0);
            let (error, m2p) = alg_map(f, error, &m2.0);
            (
                error,
                AlgExpr::BinAlgOp(
                    *op,
                    Box::new((m1p, m1.1.clone())),
                    Box::new((m2p, m2.1.clone())),
                ),
            )
        }
        AlgExpr::UnAlgOp(op, m1) => {
            let (error, m1p) = alg_map(f, error, &m1.0);
            (error, AlgExpr::UnAlgOp(*op, Box::new((m1p, m1.1.clone()))))
        }
        AlgExpr::DiffKappaInstance(m1, pattern) => {
            let (error, m1p) = alg_map(f, error, &m1.0);
            let (error, pp) = f(error, pattern);
            (
                error,
                AlgExpr::DiffKappaInstance(Box::new((m1p, m1.1.clone())), pp),
            )
        }
        AlgExpr::DiffToken(m1, token) => {
            let (error, m1p) = alg_map(f, error, &m1.0);
            (
                error,
                AlgExpr::DiffToken(Box::new((m1p, m1.1.clone())), token.clone()),
            )
        }
        AlgExpr::StateAlgOp(s) => (error, AlgExpr::StateAlgOp(*s)),
        AlgExpr::AlgVar(s) => (error, AlgExpr::AlgVar(s.clone())),
        AlgExpr::TokenId(s) => (error, AlgExpr::TokenId(s.clone())),
        AlgExpr::KappaInstance(m) => {
            let (error, mp) = f(error, m);
            (error, AlgExpr::KappaInstance(mp))
        }
        AlgExpr::Const(x) => (error, AlgExpr::Const(*x)),
        AlgExpr::If(c, y, n) => {
            let (error, cp_) = bool_map(f, error, &c.0);
            let (error, yp) = alg_map(f, error, &y.0);
            let (error, np) = alg_map(f, error, &n.0);
            (
                error,
                AlgExpr::If(
                    Box::new((cp_, c.1.clone())),
                    Box::new((yp, y.1.clone())),
                    Box::new((np, n.1.clone())),
                ),
            )
        }
    }
}

/// `Prepreprocess.bool_map f error alg`
fn bool_map(f: &mut MixF<'_>, error: Errors, b: &CBool) -> (Errors, CcBool) {
    match b {
        BoolExpr::True => (error, BoolExpr::True),
        BoolExpr::False => (error, BoolExpr::False),
        BoolExpr::UnBoolOp(op, b1) => {
            let (error, b1p) = bool_map(f, error, &b1.0);
            (
                error,
                BoolExpr::UnBoolOp(*op, Box::new((b1p, b1.1.clone()))),
            )
        }
        BoolExpr::BinBoolOp(op, b1, b2) => {
            let (error, b1p) = bool_map(f, error, &b1.0);
            let (error, b2p) = bool_map(f, error, &b2.0);
            (
                error,
                BoolExpr::BinBoolOp(
                    *op,
                    Box::new((b1p, b1.1.clone())),
                    Box::new((b2p, b2.1.clone())),
                ),
            )
        }
        BoolExpr::CompareOp(op, m1, m2) => {
            let (error, m1p) = alg_map(f, error, &m1.0);
            let (error, m2p) = alg_map(f, error, &m2.0);
            (
                error,
                BoolExpr::CompareOp(
                    *op,
                    Box::new((m1p, m1.1.clone())),
                    Box::new((m2p, m2.1.clone())),
                ),
            )
        }
    }
}

/// `Prepreprocess.print_expr_map f error alg`
fn print_expr_map(
    f: &mut MixF<'_>,
    error: Errors,
    e: &PExpr<ck::Mixture, String>,
) -> (Errors, PExpr<CM, String>) {
    match e {
        PrintExpr::StrPexpr(s) => (error, PrintExpr::StrPexpr(s.clone())),
        PrintExpr::AlgPexpr((alg, pos)) => {
            let (error, a) = alg_map(f, error, alg);
            (error, PrintExpr::AlgPexpr((a, pos.clone())))
        }
    }
}

/// `List.fold_left (fun (error, list) elt -> ... elt' :: list) (error, [])
/// (List.rev list)`: maps from the last element to the first
fn print_list_map(
    f: &mut MixF<'_>,
    error: Errors,
    l: &[PExpr<ck::Mixture, String>],
) -> (Errors, Vec<PExpr<CM, String>>) {
    let mut error = error;
    let mut out = Vec::with_capacity(l.len());
    for e in l.iter().rev() {
        let (e2, x) = print_expr_map(f, error, e);
        error = e2;
        out.push(x);
    }
    out.reverse();
    (error, out)
}

/// `Prepreprocess.modif_map f_rule f_allowing_question_marks error alg`
fn modif_map(
    f_rule: &mut dyn FnMut(Errors, &Annoted<ck::Rule<ck::Mixture>>) -> (Errors, Annoted<cc::Rule>),
    f: &mut MixF<'_>,
    error: Errors,
    m: &ModifExpr<ck::Mixture, String, ck::Rule<ck::Mixture>>,
) -> (Errors, ModifExpr<CM, String, cc::Rule>) {
    match m {
        ModifExpr::Apply((alg, pos), mixture) => {
            let (error, a) = alg_map(f, error, alg);
            let (error, r) = f_rule(error, mixture);
            (error, ModifExpr::Apply((a, pos.clone()), r))
        }
        ModifExpr::Update(id, (alg, pos)) => {
            let (error, a) = alg_map(f, error, alg);
            (error, ModifExpr::Update(id.clone(), (a, pos.clone())))
        }
        ModifExpr::Stop(l) => {
            let (error, l) = print_list_map(f, error, l);
            (error, ModifExpr::Stop(l))
        }
        ModifExpr::Snapshot(raw, l) => {
            let (error, l) = print_list_map(f, error, l);
            (error, ModifExpr::Snapshot(*raw, l))
        }
        ModifExpr::Print(l1, l2) => {
            let (error, l1) = print_list_map(f, error, l1);
            let (error, l2) = print_list_map(f, error, l2);
            (error, ModifExpr::Print(l1, l2))
        }
        ModifExpr::PlotEntry => (error, ModifExpr::PlotEntry),
        ModifExpr::CflowLabel(a, b) => (error, ModifExpr::CflowLabel(*a, b.clone())),
        ModifExpr::CflowMix(a, (mix, pos)) => {
            let (error, m) = f(error, mix);
            (error, ModifExpr::CflowMix(*a, (m, pos.clone())))
        }
        ModifExpr::Din(rel, l) => {
            let (error, l) = print_list_map(f, error, l);
            (error, ModifExpr::Din(*rel, l))
        }
        ModifExpr::DinOff(l) => {
            let (error, l) = print_list_map(f, error, l);
            (error, ModifExpr::DinOff(l))
        }
        ModifExpr::SpeciesOf(a, l, (mix, pos)) => {
            let (error, l) = print_list_map(f, error, l);
            let (error, m) = f(error, mix);
            (error, ModifExpr::SpeciesOf(*a, l, (m, pos.clone())))
        }
    }
}

// ---------------------------------------------------------------------------

/// `empty_mixture handler error`
pub fn empty_mixture(p: &Parameters, error: Errors) -> (Errors, CM) {
    let (error, views) = ok(QS::create(p, error, 0));
    let (error, bonds) = ok(QS::create(p, error, 0));
    (
        error,
        CM {
            views,
            bonds,
            plus: Vec::new(),
            dot: Vec::new(),
            c_mixture: ck::Mixture::EmptyMix,
        },
    )
}

/// `empty_rule handler error`
pub fn empty_rule(p: &Parameters, error: Errors) -> (Errors, cc::Rule) {
    let (error, empty_lhs) = empty_mixture(p, error);
    let (error, empty_rhs) = empty_mixture(p, error);
    let (error, empty_direct) = ok(QS::create(p, error, 0));
    let (error, empty_reverse) = ok(QS::create(p, error, 0));
    (
        error,
        cc::Rule {
            prefix: 0,
            delta: 0,
            rule_lhs: empty_lhs,
            rule_rhs: empty_rhs,
            diff_direct: empty_direct,
            diff_reverse: empty_reverse,
            actions: empty_actions(),
            guard: None,
        },
    )
}

/// `length_mixture`
pub fn length_mixture(mixture: &ck::Mixture) -> i64 {
    let mut m = mixture;
    let mut size = 0;
    loop {
        match m {
            ck::Mixture::EmptyMix => return size,
            ck::Mixture::Comma(_, m2)
            | ck::Mixture::Dot(_, _, m2)
            | ck::Mixture::Plus(_, _, m2)
            | ck::Mixture::Skip(m2) => {
                m = m2;
                size += 1;
            }
        }
    }
}

type Bonds = ck::QuickNearlyInf<SiteMap<SiteAddress>>;

/// `add_bond parameters error _i id_agent _agent site id_agent' agent' site'
/// bond_list`
fn add_bond(
    p: &Parameters,
    error: Errors,
    id_agent: CAgentId,
    site: CSiteName,
    id_agent2: CAgentId,
    agent2: CAgentName,
    site2: CSiteName,
    bond_list: Bonds,
) -> (Errors, Bonds) {
    let old = match ok(QS::unsafe_get(p, error.clone(), id_agent, &bond_list)) {
        (_, None) => Map::empty(),
        (_, Some(i)) => i,
    };
    let (error2, updated) = map::add(
        p,
        error.clone(),
        site,
        SiteAddress {
            agent_index: id_agent2,
            agent_type: agent2,
            site: site2,
        },
        &old,
    );
    let error = cp(p, error, error2, 153);
    ok(QS::set(p, error, id_agent, updated, bond_list))
}

type CounterDefault = Map<(CAgentName, CSiteName), Option<CState>>;

/// `translate_agent_sig parameters error handler agent kasim_id map`
pub fn translate_agent_sig(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: &ck::AgentSig,
    kasim_id: CAgentId,
    map0: CounterDefault,
) -> (Errors, cc::AgentSig, CounterDefault) {
    let (error, (b, output)) =
        allocate_bool(p, error, agent.agent_name.clone(), &handler.agents_dic);
    let (error, agent_name) = match (b, output) {
        (_, None) | (true, _) => w(p, error, 168, "", ck::DUMMY_AGENT_NAME),
        (_, Some(i)) => (error, i),
    };
    let (error, site_dic) = match ok(NI::get(p, error, agent_name, &handler.sites)) {
        (error, None) => w(p, error, 177, "", Dictionary::init()),
        (error, Some(i)) => (error, i),
    };
    let mut c_interface: SiteMap<Port<Vec<CState>>> = Map::empty();
    let mut map0 = map0;
    let mut error = error;
    let mut interface = &agent.ag_intf;
    loop {
        match interface {
            Interface::EmptyIntf => break,
            Interface::CounterSep(counter, rest) => {
                let (e, (b, output)) = allocate_bool(
                    p,
                    error,
                    SiteType::Counter(counter.counter_sig_name.clone()),
                    &site_dic,
                );
                let (e, counter_name) = match (b, output) {
                    (_, None) | (true, _) => w(
                        p,
                        e,
                        196,
                        &format!("{} {}", agent.agent_name, counter.counter_sig_name),
                        ck::DUMMY_SITE_NAME,
                    ),
                    (_, Some(i)) => (e, i),
                };
                let test = vec![counter.counter_sig_default];
                let (e2, ci) = map::add(
                    p,
                    e.clone(),
                    counter_name,
                    Port {
                        site_name: counter_name,
                        site_position: Loc::dummy(),
                        site_state: test.clone(),
                        site_free: None,
                    },
                    &c_interface,
                );
                c_interface = ci;
                let e = cp(p, e, e2, 221);
                let v = if test.len() == 1 { Some(test[0]) } else { None };
                let (e, m) = map::add(p, e, (agent_name, counter_name), v, &map0);
                map0 = m;
                error = e;
                interface = rest;
            }
            Interface::PortSep(port, rest) => {
                // internal states
                if !port.port_int.is_empty() {
                    let (e, (b, output)) = allocate_bool(
                        p,
                        error,
                        SiteType::Internal(port.port_name.clone()),
                        &site_dic,
                    );
                    let (e, site_name) = match (b, output) {
                        (_, None) | (true, _) => w(
                            p,
                            e,
                            249,
                            &format!("{} {}", agent.agent_name, port.port_name),
                            ck::DUMMY_SITE_NAME,
                        ),
                        (_, Some(i)) => (e, i),
                    };
                    let (e, state_dic) = misc_sa::unsome(
                        ok(AS2::get(p, e, (agent_name, site_name), &handler.states_dic)),
                        |e| w(p, e, 262, "", Dictionary::init()),
                    );
                    let mut e = e;
                    let mut internal_list: Vec<CState> = Vec::new();
                    for state in &port.port_int {
                        match state {
                            None => {
                                let (e2, l) = w(p, e, 270, "", internal_list);
                                e = e2;
                                internal_list = l;
                            }
                            Some(a) => {
                                let (e2, (b, output)) =
                                    allocate_bool(p, e, SiteType::Internal(a.clone()), &state_dic);
                                let (e2, internal) = match (b, output) {
                                    (_, None) | (true, _) => {
                                        w(p, e2, 280, "", ck::DUMMY_STATE_INDEX)
                                    }
                                    (_, Some(i)) => (e2, i),
                                };
                                e = e2;
                                internal_list.insert(0, internal);
                            }
                        }
                    }
                    let (e2, ci) = map::add(
                        p,
                        e.clone(),
                        site_name,
                        Port {
                            site_name,
                            site_position: Loc::dummy(),
                            site_state: internal_list,
                            site_free: port.port_free,
                        },
                        &c_interface,
                    );
                    c_interface = ci;
                    error = cp(p, e, e2, 299);
                }
                // binding state
                match &port.port_link {
                    Link::LnkAny(_) | Link::LnkMissing => {
                        error = w(p, error, 307, "", ()).0;
                    }
                    Link::Free => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) | (true, _) => error = e,
                            (_, Some(site_name)) => {
                                let (e2, ci) = map::add(
                                    p,
                                    e.clone(),
                                    site_name,
                                    Port {
                                        site_name,
                                        site_position: Loc::dummy(),
                                        site_state: vec![ck::DUMMY_STATE_INDEX],
                                        site_free: port.port_free,
                                    },
                                    &c_interface,
                                );
                                c_interface = ci;
                                error = cp(p, e, e2, 330);
                            }
                        }
                    }
                    Link::LnkSome(_) => error = w(p, error, 334, "", ()).0,
                    Link::LnkValue(..) => error = w(p, error, 336, "", ()).0,
                    Link::LnkType(..) => error = w(p, error, 338, "", ()).0,
                }
                interface = rest;
            }
        }
    }
    (
        error,
        ProperAgent {
            agent_kasim_id: kasim_id,
            agent_name,
            agent_interface: c_interface,
            agent_position: Loc::dummy(),
            is_created: false,
        },
        map0,
    )
}

type Delta = Map<(CAgentId, CAgentName, CSiteName), i64>;
type QuestionMarks = Vec<(CAgentId, CSiteName)>;
type DeadStates = SiteMap<SiteType<Option<String>, (), ()>>;
type DeadLinks = SiteMap<Link>;

fn interval(min: Option<CState>, max: Option<CState>) -> Interval<CState> {
    Interval { min, max }
}

fn iport(
    site_name: CSiteName,
    site_free: Option<bool>,
    min: Option<CState>,
    max: Option<CState>,
) -> Port<Interval<CState>> {
    Port {
        site_name,
        site_position: Loc::dummy(),
        site_free,
        site_state: interval(min, max),
    }
}

/// `translate_view parameters error handler k kasim_id ~creation agent
/// bond_list question_marks delta`
#[allow(clippy::too_many_arguments)]
pub fn translate_view(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    k: CAgentId,
    kasim_id: CAgentId,
    creation: bool,
    agent: &ck::Agent,
    bond_list: Bonds,
    question_marks: QuestionMarks,
    delta: Delta,
) -> (Errors, Bonds, QuestionMarks, Delta, cc::Agent) {
    let (error, (b, output)) =
        allocate_bool(p, error, agent.agent_name.clone(), &handler.agents_dic);
    let agent_name = match (b, output) {
        (_, None) => {
            let (error, ag) = w(
                p,
                error,
                367,
                "",
                cc::Agent::UnknownAgent(agent.agent_name.clone(), kasim_id),
            );
            return (error, bond_list, question_marks, delta, ag);
        }
        (true, _) => {
            return (
                error,
                bond_list,
                question_marks,
                delta,
                cc::Agent::UnknownAgent(agent.agent_name.clone(), kasim_id),
            )
        }
        (_, Some(a)) => a,
    };
    let (error, site_dic) = match ok(NI::get(p, error, agent_name, &handler.sites)) {
        (error, None) => w(p, error, 384, "", Dictionary::init()),
        (error, Some(i)) => (error, i),
    };
    let mut c_interface: SiteMap<Port<Interval<CState>>> = Map::empty();
    let mut error = error;
    let mut bond_list = bond_list;
    let mut question_marks = question_marks;
    let mut dead_sites: KaSimSiteSet = Set::empty();
    let mut dead_state_sites: DeadStates = Map::empty();
    let mut dead_link_sites: DeadLinks = Map::empty();
    let mut delta = delta;
    let agent_str = &agent.agent_name;
    let mut interface = &agent.ag_intf;
    loop {
        match interface {
            Interface::EmptyIntf => break,
            Interface::CounterSep(counter, rest) => {
                let (e, (b, output)) = allocate_bool(
                    p,
                    error,
                    SiteType::Counter(counter.counter_name.clone()),
                    &site_dic,
                );
                match (b, output) {
                    (_, None) => {
                        error = w(
                            p,
                            e,
                            411,
                            &format!("{} {}", agent_str, counter.counter_name),
                            (),
                        )
                        .0;
                    }
                    (true, _) => {
                        let (e, ds) = set::add(
                            p,
                            e,
                            SiteType::Counter(counter.counter_name.clone()),
                            &dead_sites,
                        );
                        dead_sites = ds;
                        error = e;
                    }
                    (_, Some(site_name)) => {
                        let mut e = e;
                        match counter.counter_delta {
                            None | Some(0) => {}
                            Some(n) => {
                                let (e2, d) = map::add(p, e, (k, agent_name, site_name), n, &delta);
                                e = e2;
                                delta = d;
                            }
                        }
                        match &counter.counter_test {
                            Some(CounterTest::Ceq(i)) => {
                                let (e2, ci) = map::add(
                                    p,
                                    e,
                                    site_name,
                                    iport(site_name, None, Some(*i), Some(*i)),
                                    &c_interface,
                                );
                                e = e2;
                                c_interface = ci;
                            }
                            Some(CounterTest::Cgte(i)) => {
                                let (e2, ci) = map::add(
                                    p,
                                    e,
                                    site_name,
                                    iport(site_name, None, Some(*i), None),
                                    &c_interface,
                                );
                                e = e2;
                                c_interface = ci;
                            }
                            None | Some(CounterTest::Unknown) | Some(CounterTest::Cvar(_)) => {}
                        }
                        error = e;
                    }
                }
                interface = rest;
            }
            Interface::PortSep(port, rest) => {
                let msg = || format!("{} {}", agent_str, port.port_name);
                // the internal state
                match port.port_int.as_slice() {
                    [] => {}
                    [None] => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Internal(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) => error = w(p, e, 482, &msg(), ()).0,
                            (true, _) => {
                                let (e, ds) = set::add(
                                    p,
                                    e,
                                    SiteType::Internal(port.port_name.clone()),
                                    &dead_sites,
                                );
                                dead_sites = ds;
                                error = e;
                            }
                            (_, Some(site_name)) => {
                                // `bool` is false here (the `true` case is above)
                                let (e, last) =
                                    last_state_of_site(p, e, handler, agent_name, site_name);
                                let (e2, ci) = map::add(
                                    p,
                                    e.clone(),
                                    site_name,
                                    iport(site_name, None, Some(ck::DUMMY_STATE_INDEX), Some(last)),
                                    &c_interface,
                                );
                                c_interface = ci;
                                error = check_point(
                                    p,
                                    e,
                                    e2,
                                    526,
                                    "a site should occur only once in an interface",
                                    None,
                                    Exn::Exit,
                                );
                                question_marks.insert(0, (k, site_name));
                            }
                        }
                    }
                    [Some(state)] => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Internal(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) => error = w(p, e, 545, &msg(), ()).0,
                            (true, _) => {
                                let (e, ds) = set::add(
                                    p,
                                    e,
                                    SiteType::Internal(port.port_name.clone()),
                                    &dead_sites,
                                );
                                dead_sites = ds;
                                error = e;
                            }
                            (_, Some(site_name)) => {
                                let (e, state_dic) = misc_sa::unsome(
                                    ok(AS2::get(
                                        p,
                                        e,
                                        (agent_name, site_name),
                                        &handler.states_dic,
                                    )),
                                    |e| w(p, e, 564, &msg(), Dictionary::init()),
                                );
                                let (e, (b, output)) = allocate_bool(
                                    p,
                                    e,
                                    SiteType::Internal(state.clone()),
                                    &state_dic,
                                );
                                match (b, output) {
                                    (_, None) | (true, _) => {
                                        // the undefined state is recorded (UB-100)
                                        let (e2, ds) = map::add(
                                            p,
                                            e.clone(),
                                            site_name,
                                            SiteType::Internal(Some(state.clone())),
                                            &dead_state_sites,
                                        );
                                        dead_state_sites = ds;
                                        error = check_point(
                                            p,
                                            e,
                                            e2,
                                            583,
                                            "a site even dead should occur only once in an interface",
                                            None,
                                            Exn::Exit,
                                        );
                                    }
                                    (_, Some(internal)) => {
                                        let (e2, ci) = map::add(
                                            p,
                                            e.clone(),
                                            site_name,
                                            iport(site_name, None, Some(internal), Some(internal)),
                                            &c_interface,
                                        );
                                        c_interface = ci;
                                        error = check_point(
                                            p,
                                            e,
                                            e2,
                                            605,
                                            "a site should occur only once in an interface",
                                            None,
                                            Exn::Exit,
                                        );
                                    }
                                }
                            }
                        }
                    }
                    _ => error = w(p, error, 612, "", ()).0,
                }
                // the binding state
                match &port.port_link {
                    Link::LnkMissing if creation => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) | (true, _) => error = e,
                            (_, Some(site_name)) => {
                                let (e2, ci) = map::add(
                                    p,
                                    e.clone(),
                                    site_name,
                                    iport(
                                        site_name,
                                        port.port_free,
                                        Some(ck::DUMMY_STATE_INDEX),
                                        Some(ck::DUMMY_STATE_INDEX),
                                    ),
                                    &c_interface,
                                );
                                c_interface = ci;
                                error = cp(p, e, e2, 654);
                            }
                        }
                    }
                    Link::LnkMissing | Link::LnkAny(_) => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (true, _) => error = e,
                            (_, None) => error = w(p, e, 679, "", ()).0,
                            (_, Some(site_name)) => {
                                let (e, state_dic) = misc_sa::unsome(
                                    ok(AS2::get(
                                        p,
                                        e,
                                        (agent_name, site_name),
                                        &handler.states_dic,
                                    )),
                                    |e| w(p, e, 693, "", Dictionary::init()),
                                );
                                let (e, max) = Dictionary::last_entry(p, e, &state_dic);
                                let state_min = if max < ck::DUMMY_STATE_INDEX {
                                    max
                                } else {
                                    ck::DUMMY_STATE_INDEX
                                };
                                let (e2, ci) = map::add(
                                    p,
                                    e.clone(),
                                    site_name,
                                    iport(site_name, port.port_free, Some(state_min), Some(max)),
                                    &c_interface,
                                );
                                c_interface = ci;
                                error = cp(p, e, e2, 726);
                                question_marks.insert(0, (k, site_name));
                            }
                        }
                    }
                    Link::Free => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) | (true, _) => error = e,
                            (_, Some(site_name)) => {
                                let (e2, ci) = map::add(
                                    p,
                                    e.clone(),
                                    site_name,
                                    iport(
                                        site_name,
                                        port.port_free,
                                        Some(ck::DUMMY_STATE_INDEX),
                                        Some(ck::DUMMY_STATE_INDEX),
                                    ),
                                    &c_interface,
                                );
                                c_interface = ci;
                                error = cp(p, e, e2, 766);
                            }
                        }
                    }
                    Link::LnkSome(pos) => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) => {
                                error = w_pos(
                                    p,
                                    e,
                                    783,
                                    &format!(
                                        "this site cannot be bound, {} {}",
                                        agent_str, port.port_name
                                    ),
                                    pos,
                                    (),
                                )
                                .0
                            }
                            (true, _) => {
                                let (e, ds) = set::add(
                                    p,
                                    e,
                                    SiteType::Binding(port.port_name.clone()),
                                    &dead_sites,
                                );
                                dead_sites = ds;
                                error = e;
                            }
                            (_, Some(site_name)) => {
                                match ok(AS2::get(
                                    p,
                                    e,
                                    (agent_name, site_name),
                                    &handler.states_dic,
                                )) {
                                    (e, None) => {
                                        let (e2, dl) = map::add(
                                            p,
                                            e.clone(),
                                            site_name,
                                            port.port_link.clone(),
                                            &dead_link_sites,
                                        );
                                        dead_link_sites = dl;
                                        error = check_point(
                                            p,
                                            e,
                                            e2,
                                            817,
                                            "a site even dead should occur only once in an interface",
                                            Some(pos),
                                            Exn::Exit,
                                        );
                                    }
                                    (e, Some(state_dic)) => {
                                        let (e, max) = Dictionary::last_entry(p, e, &state_dic);
                                        if max == ck::DUMMY_STATE_INDEX {
                                            let (e2, dl) = map::add(
                                                p,
                                                e.clone(),
                                                site_name,
                                                port.port_link.clone(),
                                                &dead_link_sites,
                                            );
                                            dead_link_sites = dl;
                                            error = check_point(
                                                p,
                                                e,
                                                e2,
                                                841,
                                                "a site even dead should occur only once in an interface",
                                                Some(pos),
                                                Exn::Exit,
                                            );
                                        } else {
                                            let state_min = if max < ck::DUMMY_STATE_INDEX_1 {
                                                max
                                            } else {
                                                ck::DUMMY_STATE_INDEX_1
                                            };
                                            let (e2, ci) = map::add(
                                                p,
                                                e.clone(),
                                                site_name,
                                                iport(
                                                    site_name,
                                                    port.port_free,
                                                    Some(state_min),
                                                    Some(max),
                                                ),
                                                &c_interface,
                                            );
                                            c_interface = ci;
                                            error = check_point(
                                                p,
                                                e,
                                                e2,
                                                879,
                                                "",
                                                Some(pos),
                                                Exn::Exit,
                                            );
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Link::LnkValue(id_agent2, agent2, site2, _i, pos) => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        match (b, output) {
                            (_, None) => {
                                error = w_pos(
                                    p,
                                    e,
                                    897,
                                    &format!(
                                        "this site cannot be bound, {} {}",
                                        agent_str, port.port_name
                                    ),
                                    pos,
                                    (),
                                )
                                .0
                            }
                            (true, _) => {
                                let (e, ds) = set::add(
                                    p,
                                    e,
                                    SiteType::Binding(port.port_name.clone()),
                                    &dead_sites,
                                );
                                dead_sites = ds;
                                error = e;
                            }
                            (_, Some(site_name)) => match ok(AS2::get(
                                p,
                                e,
                                (agent_name, site_name),
                                &handler.states_dic,
                            )) {
                                (e, None) => {
                                    let (e2, dl) = map::add(
                                        p,
                                        e.clone(),
                                        site_name,
                                        port.port_link.clone(),
                                        &dead_link_sites,
                                    );
                                    dead_link_sites = dl;
                                    error = check_point(
                                        p,
                                        e,
                                        e2,
                                        931,
                                        "a site even dead should occur only once in an interface",
                                        Some(pos),
                                        Exn::Exit,
                                    );
                                }
                                (e, Some(state_dic)) => {
                                    let (e, (b, output)) =
                                        allocate_bool(p, e, agent2.clone(), &handler.agents_dic);
                                    let (e, agent_name2) = match (b, output) {
                                        (_, None) | (true, _) => {
                                            w_pos(p, e, 949, "", pos, ck::DUMMY_AGENT_NAME)
                                        }
                                        (_, Some(i)) => (e, i),
                                    };
                                    let (e, site_dic2) =
                                        match ok(NI::get(p, e, agent_name2, &handler.sites)) {
                                            (e, None) => {
                                                w_pos(p, e, 959, "", pos, Dictionary::init())
                                            }
                                            (e, Some(i)) => (e, i),
                                        };
                                    let (e, (b, output)) = allocate_bool(
                                        p,
                                        e,
                                        SiteType::Binding(site2.clone()),
                                        &site_dic2,
                                    );
                                    let (e, site_name2) = match (b, output) {
                                        (_, None) | (true, _) => {
                                            w_pos(p, e, 971, "", pos, ck::DUMMY_SITE_NAME)
                                        }
                                        (_, Some(i)) => (e, i),
                                    };
                                    let (e, bl) = add_bond(
                                        p,
                                        e,
                                        k,
                                        site_name,
                                        *id_agent2,
                                        agent_name2,
                                        site_name2,
                                        bond_list,
                                    );
                                    bond_list = bl;
                                    let state =
                                        ck::CBindingState::CLnkType(agent_name2, site_name2);
                                    let (e, (b, output)) =
                                        allocate_bool(p, e, SiteType::Binding(state), &state_dic);
                                    match (b, output) {
                                        (_, None) | (true, _) => {
                                            error = w_pos(
                                                p,
                                                e,
                                                988,
                                                "this link can never be formed",
                                                pos,
                                                (),
                                            )
                                            .0
                                        }
                                        (_, Some(i)) => {
                                            let (e2, ci) = map::add(
                                                p,
                                                e.clone(),
                                                site_name,
                                                iport(site_name, port.port_free, Some(i), Some(i)),
                                                &c_interface,
                                            );
                                            c_interface = ci;
                                            error = check_point(
                                                p,
                                                e,
                                                e2,
                                                1009,
                                                "",
                                                Some(pos),
                                                Exn::Exit,
                                            );
                                        }
                                    }
                                }
                            },
                        }
                    }
                    Link::LnkType(agent2, site2) => {
                        let (e, (b, output)) = allocate_bool(
                            p,
                            error,
                            SiteType::Binding(port.port_name.clone()),
                            &site_dic,
                        );
                        let (e, site_name) = match (b, output) {
                            (_, None) | (true, _) => w(p, e, 1029, "", ck::DUMMY_SITE_NAME),
                            (_, Some(i)) => (e, i),
                        };
                        let (e, (b, output)) =
                            allocate_bool(p, e, agent2.0.clone(), &handler.agents_dic);
                        let (e, agent_name2) = match (b, output) {
                            (_, None) | (true, _) => w(p, e, 1041, "", ck::DUMMY_AGENT_NAME),
                            (_, Some(i)) => (e, i),
                        };
                        let (e, site_dic2) = match ok(NI::get(p, e, agent_name2, &handler.sites)) {
                            (e, None) => w(p, e, 1051, "", Dictionary::init()),
                            (e, Some(i)) => (e, i),
                        };
                        let (e, (b, output)) =
                            allocate_bool(p, e, SiteType::Binding(site2.0.clone()), &site_dic2);
                        let (e, site_name2) = match (b, output) {
                            (_, None) | (true, _) => w(p, e, 1064, "", ck::DUMMY_SITE_NAME),
                            (_, Some(i)) => (e, i),
                        };
                        let state = ck::CBindingState::CLnkType(agent_name2, site_name2);
                        let (e, state_dic) = misc_sa::unsome(
                            ok(AS2::get(p, e, (agent_name, site_name), &handler.states_dic)),
                            |e| {
                                w(
                                    p,
                                    e,
                                    1076,
                                    &format!("{agent_name2}{site_name2}"),
                                    Dictionary::init(),
                                )
                            },
                        );
                        let (e, (b, output)) =
                            allocate_bool(p, e, SiteType::Binding(state), &state_dic);
                        match (b, output) {
                            (_, None) | (true, _) => error = w(p, e, 1091, "", ()).0,
                            (_, Some(i)) => {
                                let (e2, ci) = map::add(
                                    p,
                                    e.clone(),
                                    site_name,
                                    iport(site_name, port.port_free, Some(i), Some(i)),
                                    &c_interface,
                                );
                                c_interface = ci;
                                error = cp(p, e, e2, 1106);
                            }
                        }
                    }
                }
                interface = rest;
            }
        }
    }
    let proper = ProperAgent {
        agent_kasim_id: kasim_id,
        agent_name,
        agent_interface: c_interface,
        agent_position: Loc::dummy(),
        is_created: creation,
    };
    // the physical equalities with the empty sets/maps: an `add` always
    // makes a new tree (UB-100: the dead states count too)
    let ag = if dead_link_sites.is_empty() && dead_sites.is_empty() && dead_state_sites.is_empty() {
        cc::Agent::Agent(proper)
    } else {
        cc::Agent::DeadAgent(proper, dead_sites, dead_state_sites, dead_link_sites)
    };
    (error, bond_list, question_marks, delta, ag)
}

/// `translate_guard parameters error handler guard`
pub fn translate_guard(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    guard: &Option<Guard<String>>,
) -> (Errors, Option<Guard<CGuardParameter>>) {
    fn convert_p(
        p: &Parameters,
        handler: &KappaHandler,
        error: Errors,
        g: &Guard<String>,
    ) -> (Errors, Guard<CGuardParameter>) {
        match g {
            Formula::True => (error, Formula::True),
            Formula::False => (error, Formula::False),
            Formula::P((name, loc)) => {
                let (error, (b, output)) =
                    allocate_bool(p, error, name.clone(), &handler.guard_parameters_dic);
                match (b, output) {
                    (_, None) | (true, _) => {
                        let (error, x) =
                            w(p, error, 1174, "", (ck::DUMMY_GUARD_PARAMETER, loc.clone()));
                        (error, Formula::P(x))
                    }
                    (_, Some(i)) => (error, Formula::P((i, loc.clone()))),
                }
            }
            Formula::Not(g1) => {
                let (error, c1) = convert_p(p, handler, error, g1);
                (error, Formula::Not(Box::new(c1)))
            }
            Formula::And(g1, g2) => {
                let (error, c1) = convert_p(p, handler, error, g1);
                let (error, c2) = convert_p(p, handler, error, g2);
                (error, Formula::And(Box::new(c1), Box::new(c2)))
            }
            Formula::Or(g1, g2) => {
                let (error, c1) = convert_p(p, handler, error, g1);
                let (error, c2) = convert_p(p, handler, error, g2);
                (error, Formula::Or(Box::new(c1), Box::new(c2)))
            }
            Formula::Imply(g1, g2) => {
                let (error, c1) = convert_p(p, handler, error, g1);
                let (error, c2) = convert_p(p, handler, error, g2);
                (error, Formula::Imply(Box::new(c1), Box::new(c2)))
            }
        }
    }
    match guard {
        None => (error, None),
        Some(g) => {
            let (error, g) = convert_p(p, handler, error, g);
            (error, Some(g))
        }
    }
}

/// `update parameters error creation lhs_opt k`
fn update(
    p: &Parameters,
    error: Errors,
    creation: bool,
    lhs: Option<&CM>,
    k: CAgentId,
) -> (Errors, bool) {
    if creation {
        return (error, creation);
    }
    match lhs {
        None => (error, creation),
        Some(lhs) => {
            let (error, agent) = ok(QS::unsafe_get(p, error, k, &lhs.views));
            match agent {
                None | Some(cc::Agent::Ghost) => (error, true),
                Some(_) => (error, creation),
            }
        }
    }
}

/// `translate_mixture parameters error handler ~creation ?lhs mixture`:
/// (error, mixture, question marks, counter deltas)
pub fn translate_mixture(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    creation: bool,
    lhs: Option<&CM>,
    mixture: &ck::Mixture,
) -> (Errors, CM, QuestionMarks, Delta) {
    let syntax_version = get_syntax_version(p);
    let size = length_mixture(mixture);
    let (error, array) = ok(QS::create(p, error, size));
    let (error, bonds) = ok(QS::create(p, error, size));
    let mut delta: Delta = Map::empty();
    let mut error = error;
    let mut k: CAgentId = ck::DUMMY_AGENT_ID;
    let mut kasim_id: CAgentId = ck::DUMMY_AGENT_ID;
    let mut bond_list = bonds;
    let mut questionmarks: QuestionMarks = Vec::new();
    let mut dot_list: Vec<(CAgentId, CAgentId)> = Vec::new();
    let mut plus_list: Vec<(CAgentId, CAgentId)> = Vec::new();
    let mut array = array;
    let mut m = mixture;
    loop {
        let (agent, rest) = match m {
            ck::Mixture::EmptyMix => break,
            ck::Mixture::Comma(agent, rest) => (agent, rest),
            ck::Mixture::Dot(id, agent, rest) => {
                // `update` is evaluated before the list is extended (no
                // observable difference)
                dot_list.insert(0, (k, *id));
                (agent, rest)
            }
            ck::Mixture::Plus(id, agent, rest) => {
                plus_list.insert(0, (k, *id));
                (agent, rest)
            }
            ck::Mixture::Skip(rest) => {
                let (e, a) = ok(QS::set(p, error, k, cc::Agent::Ghost, array));
                error = e;
                array = a;
                k += 1;
                if syntax_version != SyntaxVersion::V3 {
                    kasim_id += 1;
                }
                m = rest;
                continue;
            }
        };
        let (e, creation) = update(p, error, creation, lhs, k);
        let (e, bl, qm, d, view) = translate_view(
            p,
            e,
            handler,
            k,
            kasim_id,
            creation,
            agent,
            bond_list,
            questionmarks,
            delta,
        );
        bond_list = bl;
        questionmarks = qm;
        delta = d;
        let (e, a) = ok(QS::set(p, e, k, view, array));
        error = e;
        array = a;
        k += 1;
        kasim_id += 1;
        m = rest;
    }
    (
        error,
        CM {
            views: array,
            dot: dot_list,
            plus: plus_list,
            bonds: bond_list,
            c_mixture: mixture.clone(),
        },
        questionmarks,
        delta,
    )
}

/// `clean_agent`
fn clean_agent(ag: &IntervalAgent) -> ProperAgent<cc::Interface<()>> {
    map_agent(&mut |_| (), ag)
}

/// `clean_agent2` (the sites, decreasing)
fn clean_agent2(ag: &ProperAgent<cc::Interface<()>>) -> Vec<CSiteName> {
    map::fold(
        &mut |i: &CSiteName, _, mut l: Vec<CSiteName>| {
            l.insert(0, *i);
            l
        },
        &ag.agent_interface,
        Vec::new(),
    )
}

type AddressSet = Set<SiteAddress>;

/// `set_bound_sites parameters error k ag set`
fn set_bound_sites(
    p: &Parameters,
    error: Errors,
    k: CAgentId,
    ag: &IntervalAgent,
    s: AddressSet,
) -> (Errors, AddressSet) {
    map::fold(
        &mut |site: &CSiteName,
              state: &Port<Interval<CState>>,
              (error, s): (Errors, AddressSet)| {
            if state.site_free == Some(true) {
                (error, s)
            } else {
                let (e2, s) = set::add(
                    p,
                    error.clone(),
                    SiteAddress {
                        agent_index: k,
                        agent_type: ag.agent_name,
                        site: *site,
                    },
                    &s,
                );
                (cp(p, error, e2, 1319), s)
            }
        },
        &ag.agent_interface,
        (error, s),
    )
}

/// `set_released_sites parameters error k ag ag' set`
fn set_released_sites(
    p: &Parameters,
    error: Errors,
    k: CAgentId,
    ag: &IntervalAgent,
    ag2: &IntervalAgent,
    s0: AddressSet,
) -> (Errors, AddressSet) {
    let init = s0.clone();
    let agent_name = ag.agent_name;
    let add = |p: &Parameters, error: Errors, site: CSiteName, s: AddressSet, line: i64| {
        let (e2, s) = set::add(
            p,
            error.clone(),
            SiteAddress {
                agent_index: k,
                agent_type: agent_name,
                site,
            },
            &s,
        );
        (cp(p, error, e2, line), s)
    };
    map::fold2(
        p,
        error,
        &mut |p, error, _site, _state, _| w(p, error, 1329, "", init.clone()),
        &mut |p, error, site, state: &Port<Interval<CState>>, s| {
            if state.site_free == Some(true) {
                add(p, error, *site, s, 1342)
            } else {
                (error, s)
            }
        },
        &mut |p,
              error,
              site,
              state: &Port<Interval<CState>>,
              state2: &Port<Interval<CState>>,
              s| {
            if state.site_free == state2.site_free || state.site_free == Some(true) {
                (error, s)
            } else {
                add(p, error, *site, s, 1365)
            }
        },
        &ag.agent_interface,
        &ag2.agent_interface,
        s0,
    )
}

/// `equ_port`
fn equ_port(s1: &Port<Interval<CState>>, s2: &Port<Interval<CState>>) -> bool {
    s1.site_name == s2.site_name && s1.site_free == s2.site_free && s1.site_state == s2.site_state
}

/// `clean_question_marks parameters error l mixture`
pub fn clean_question_marks(
    p: &Parameters,
    error: Errors,
    l: &[(CAgentId, CSiteName)],
    mixture: &CM,
) -> (Errors, CM) {
    let mut error = error;
    let mut views = mixture.views.clone();
    for (k, s) in l {
        let (e, agent) = ok(QS::get(p, error, *k, &views));
        let (e, agent) = match agent {
            Some(cc::Agent::Ghost) => match get_syntax_version(p) {
                SyntaxVersion::V3 => w(
                    p,
                    e,
                    1392,
                    "question marks should not appear on the rhs or in introduction",
                    cc::Agent::Ghost,
                ),
                SyntaxVersion::V4 => (e, cc::Agent::Ghost),
            },
            Some(cc::Agent::UnknownAgent(..)) | None => w(
                p,
                e,
                1399,
                "question marks should not appear on the rhs or in introduction",
                cc::Agent::Ghost,
            ),
            Some(cc::Agent::DeadAgent(ag, set_, l, l2)) => {
                let (e2, interface) = ok(map::remove(p, e.clone(), s, &ag.agent_interface));
                let e = cp(p, e, e2, 1410);
                (
                    e,
                    cc::Agent::DeadAgent(upgrade_interface(&ag, interface), set_, l, l2),
                )
            }
            Some(cc::Agent::Agent(ag)) => {
                let (e2, interface) = ok(map::remove(p, e.clone(), s, &ag.agent_interface));
                let e = cp(p, e, e2, 1423);
                (e, cc::Agent::Agent(upgrade_interface(&ag, interface)))
            }
        };
        let (e, v) = ok(QS::set(p, e, *k, agent, views));
        error = e;
        views = v;
    }
    (
        error,
        CM {
            views,
            c_mixture: mixture.c_mixture.clone(),
            bonds: mixture.bonds.clone(),
            plus: mixture.plus.clone(),
            dot: mixture.dot.clone(),
        },
    )
}

/// `filter parameters error l mixture`
fn filter(
    p: &Parameters,
    error: Errors,
    l: &[(CAgentId, CSiteName)],
    mixture: &CM,
) -> (Errors, QuestionMarks) {
    let views = &mixture.views;
    let mut error = error;
    let mut output: QuestionMarks = Vec::new();
    for (k, s) in l {
        let (e, agent) = ok(QS::get(p, error, *k, views));
        let (e, keep) = match agent {
            None => w(p, e, 1452, "", false),
            Some(cc::Agent::Ghost) => (e, true),
            Some(cc::Agent::UnknownAgent(..)) | Some(cc::Agent::DeadAgent(..)) => {
                w(p, e, 1456, "there should be no dead agent in rhs", false)
            }
            Some(cc::Agent::Agent(_)) => (e, false),
        };
        error = e;
        if keep {
            output.insert(0, (*k, *s));
        }
    }
    (error, output)
}

/// `check_freeness parameters lhs source (error, half_release_set)`
fn check_freeness(
    p: &Parameters,
    lhs: &CM,
    source: &SiteAddress,
    (error, hrs): (Errors, AddressSet),
) -> (Errors, AddressSet) {
    let k = source.agent_index;
    let site = source.site;
    let (error, lhsk) = ok(QS::get(p, error, k, &lhs.views));
    match lhsk {
        None | Some(cc::Agent::UnknownAgent(..)) | Some(cc::Agent::DeadAgent(..)) => {
            w(p, error, 1478, "", hrs)
        }
        Some(cc::Agent::Ghost) => (error, hrs),
        Some(cc::Agent::Agent(lagk)) => {
            let (error, port_opt) = map::find_option(p, error, &site, &lagk.agent_interface);
            match port_opt {
                None => w(p, error, 1486, "", hrs),
                Some(port) => match port.site_free {
                    Some(true) => (error, hrs),
                    _ => set::add_when_not_in(p, error, *source, &hrs),
                },
            }
        }
    }
}

type CRuleDef = (
    Option<Annoted<String>>,
    Option<Guard<String>>,
    Annoted<ck::Rule<ck::Mixture>>,
);

/// `translate_rule parameters error handler rule`
pub fn translate_rule(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule: &CRuleDef,
) -> (Errors, EnrichedRule) {
    let (label, guard_string, (rule, position)) = rule;
    let direction = rule.interprete_delta;
    let (error, c_rule_lhs, question_marks_l, delta_l) =
        translate_mixture(p, error, handler, false, None, &rule.lhs);
    let (error, c_rule_rhs, question_marks_r, delta_r) =
        translate_mixture(p, error, handler, false, Some(&c_rule_lhs), &rule.rhs);
    let (error, guard) = translate_guard(p, error, handler, guard_string);
    let (error, delta) = map::map2(
        p,
        error,
        &mut |_, e, i: &i64| (e, *i),
        &mut |_, e, i: &i64| (e, *i),
        &mut |_, e, i: &i64, j: &i64| (e, i + j),
        &delta_l,
        &delta_r,
    );
    let (error, c_rule_lhs) = clean_question_marks(p, error, &question_marks_r, &c_rule_lhs);
    // remove ? in the lhs when they occur in the rhs
    let (error, filtered_question_marks_l) = filter(p, error, &question_marks_l, &c_rule_rhs);
    let (error, c_rule_lhs) =
        clean_question_marks(p, error, &filtered_question_marks_l, &c_rule_lhs);
    // remove ? that occur in the lhs in degraded agents
    let (error, c_rule_rhs) = clean_question_marks(p, error, &question_marks_r, &c_rule_rhs);
    type Pre = Map<(CAgentId, CAgentName, CSiteName), Interval<CState>>;
    type Acc = (
        Pre,
        Vec<(SiteAddress, CState)>,
        Vec<(SiteAddress, Interval<CState>)>,
    );
    let (error, (counter_precondition, list_new, list_removed)) = ok(QS::fold2_common(
        p,
        error,
        &mut |p: &Parameters,
              error: Errors,
              agent_id: CAgentId,
              view1: cc::Agent,
              view2: cc::Agent,
              acc: Acc| {
            let (counter_precondition, list_new, list_removed) = acc;
            Ok(match (&view1, &view2) {
                (cc::Agent::Agent(ag), cc::Agent::Ghost) => {
                    let agent_type = ag.agent_name;
                    let (error, list_removed) = map::fold(
                        &mut |site: &CSiteName,
                              port: &Port<Interval<CState>>,
                              (error, mut lr): (Errors, Vec<_>)| {
                            let (error, b) = is_counter(p, error, handler, agent_type, *site);
                            if b {
                                lr.insert(
                                    0,
                                    (build_address(agent_id, agent_type, *site), port.site_state),
                                );
                            }
                            (error, lr)
                        },
                        &ag.agent_interface,
                        (error, list_removed),
                    );
                    (error, (counter_precondition, list_new, list_removed))
                }
                (cc::Agent::Ghost, cc::Agent::Agent(ag)) => {
                    let agent_type = ag.agent_name;
                    let (error, list_new) = map::fold(
                        &mut |site: &CSiteName,
                              port: &Port<Interval<CState>>,
                              (error, mut ln): (Errors, Vec<_>)| {
                            let (error, b) = is_counter(p, error, handler, agent_type, *site);
                            if b {
                                match (port.site_state.min, port.site_state.max) {
                                    (Some(a), Some(b)) if a == b => {
                                        ln.insert(
                                            0,
                                            (build_address(agent_id, agent_type, *site), a),
                                        );
                                        (error, ln)
                                    }
                                    _ => w(p, error, 1571, "", ln),
                                }
                            } else {
                                (error, ln)
                            }
                        },
                        &ag.agent_interface,
                        (error, list_new),
                    );
                    (error, (counter_precondition, list_new, list_removed))
                }
                (cc::Agent::Agent(ag), cc::Agent::Agent(_)) => {
                    let agent_type = ag.agent_name;
                    let (error, counter_precondition) = map::fold(
                        &mut |site: &CSiteName,
                              port: &Port<Interval<CState>>,
                              (error, cpre): (Errors, Pre)| {
                            let (error, b) = is_counter(p, error, handler, agent_type, *site);
                            if b {
                                map::add(
                                    p,
                                    error,
                                    (agent_id, agent_type, *site),
                                    port.site_state,
                                    &cpre,
                                )
                            } else {
                                (error, cpre)
                            }
                        },
                        &ag.agent_interface,
                        (error, counter_precondition),
                    );
                    (error, (counter_precondition, list_new, list_removed))
                }
                _ => (error, (counter_precondition, list_new, list_removed)),
            })
        },
        &c_rule_lhs.views,
        &c_rule_rhs.views,
        (Map::empty(), Vec::new(), Vec::new()),
    ));
    let add1 = |delta: i64, b: Option<CState>| b.map(|i| i + delta);
    let add = |delta: i64, i: &Interval<CState>| interval(add1(delta, i.min), add1(delta, i.max));
    let full_interval = interval(None, None);
    let (error, counter_map) = map::map2(
        p,
        error,
        &mut |_, e, i: &Interval<CState>| (e, (*i, *i, 0)),
        &mut |_, e, i: &i64| (e, (full_interval, full_interval, *i)),
        &mut |_, e, i: &Interval<CState>, j: &i64| (e, (*i, add(*j, i), *j)),
        &counter_precondition,
        &delta,
    );
    let overwrite_counter_test = |p: &Parameters,
                                  error: Errors,
                                  site: &(CAgentId, CAgentName, CSiteName),
                                  i: &Interval<CState>,
                                  c_mixture: CM|
     -> (Errors, CM) {
        let (agent_id, _, site_name) = *site;
        let (error, view) = ok(QS::get(p, error, agent_id, &c_mixture.views));
        match view {
            Some(cc::Agent::Ghost) => (error, c_mixture),
            Some(cc::Agent::Agent(ag)) => {
                let (error, old_port) = map::find_default_without_logs(
                    p,
                    error,
                    iport(site_name, None, None, None),
                    &site_name,
                    &ag.agent_interface,
                );
                let new_port = match (i.min, i.max) {
                    (None, None) => old_port,
                    _ => Port {
                        site_state: *i,
                        ..old_port
                    },
                };
                let (error, new_interface) =
                    map::add_or_overwrite(p, error, site_name, new_port, &ag.agent_interface);
                let new_agent = upgrade_interface(&ag, new_interface);
                let (error, views) = ok(QS::set(
                    p,
                    error,
                    agent_id,
                    cc::Agent::Agent(new_agent),
                    c_mixture.views.clone(),
                ));
                (error, CM { views, ..c_mixture })
            }
            None | Some(cc::Agent::UnknownAgent(..)) | Some(cc::Agent::DeadAgent(..)) => {
                w(p, error, 1682, "", c_mixture)
            }
        }
    };
    let (error, (c_rule_lhs, c_rule_rhs, translate)) = map::fold(
        &mut |site: &(CAgentId, CAgentName, CSiteName),
              (i, j, delta): &(Interval<CState>, Interval<CState>, i64),
              (error, (lhs, rhs, mut translate)): (
            Errors,
            (CM, CM, Vec<(SiteAddress, CounterAction)>),
        )| {
            let (error, lhs) = overwrite_counter_test(p, error, site, i, lhs);
            let (error, rhs) = overwrite_counter_test(p, error, site, j, rhs);
            let (agent_id, agent_type, site_name) = *site;
            translate.insert(
                0,
                (
                    SiteAddress {
                        agent_type,
                        site: site_name,
                        agent_index: agent_id,
                    },
                    CounterAction {
                        precondition: *i,
                        postcondition: *j,
                        increment: *delta,
                    },
                ),
            );
            (error, (lhs, rhs, translate))
        },
        &counter_map,
        (error, (c_rule_lhs, c_rule_rhs, Vec::new())),
    );
    let (error, size) = ok(QS::dimension(p, error, &c_rule_lhs.views));
    let (error, direct) = ok(QS::create(p, error, size));
    let (error, reverse) = ok(QS::create(p, error, size));
    let mut actions = empty_actions();
    actions.translate_counters = translate;
    actions.removed_counters = list_removed;
    actions.new_counters = list_new;
    let mut error = error;
    let mut direct: cc::DiffViews = direct;
    let mut reverse: cc::DiffViews = reverse;
    let mut half_release_set: AddressSet = Set::empty();
    let mut full_release_set: AddressSet = Set::empty();
    let mut dead = false;
    let empty_bonds: SiteMap<SiteAddress> = Map::empty();
    let mut k: CAgentId = ck::DUMMY_AGENT_ID;
    while k < size {
        let (e, lhsk) = ok(QS::get(p, error, k, &c_rule_lhs.views));
        let (e, rhsk) = ok(QS::get(p, e, k, &c_rule_rhs.views));
        let is_dead_lhs = matches!(lhsk, Some(cc::Agent::DeadAgent(..)));
        let (e, agent_type, lbondk, rbondk) = match (&lhsk, &rhsk) {
            (Some(cc::Agent::Ghost), Some(cc::Agent::Ghost))
            | (Some(cc::Agent::UnknownAgent(..)), Some(cc::Agent::Ghost)) => {
                dead = true;
                (e, None, empty_bonds.clone(), empty_bonds.clone())
            }
            (Some(cc::Agent::Agent(lagk)), Some(cc::Agent::Ghost))
            | (Some(cc::Agent::DeadAgent(lagk, _, _, _)), Some(cc::Agent::Ghost)) => {
                // suppression
                let agent_type = lagk.agent_name;
                let (e, r) = ok(QS::set(p, e, k, lagk.clone(), reverse));
                reverse = r;
                let (e, lbondk) = ok(QS::unsafe_get(p, e, k, &c_rule_lhs.bonds));
                let lbondk = lbondk.unwrap_or_else(Map::empty);
                let rbondk = empty_bonds.clone();
                let (e, hrs) = set_bound_sites(p, e, k, lagk, half_release_set);
                half_release_set = hrs;
                actions.remove.insert(0, (k, clean_agent(lagk), Vec::new()));
                dead = dead || is_dead_lhs;
                (e, Some(agent_type), lbondk, rbondk)
            }
            (Some(cc::Agent::Ghost), Some(cc::Agent::Agent(ragk))) => {
                // creation
                let agent_type = ragk.agent_name;
                let (e, d) = ok(QS::set(p, e, k, ragk.clone(), direct));
                direct = d;
                let (e, rbondk) = ok(QS::unsafe_get(p, e, k, &c_rule_rhs.bonds));
                let rbondk = rbondk.unwrap_or_else(Map::empty);
                let lbondk = empty_bonds.clone();
                actions.creation.insert(0, (k, ragk.agent_name));
                (e, Some(agent_type), lbondk, rbondk)
            }
            (Some(cc::Agent::Agent(lagk)), Some(cc::Agent::Agent(ragk)))
            | (
                Some(cc::Agent::DeadAgent(lagk, _, _, _)),
                Some(cc::Agent::DeadAgent(ragk, _, _, _)),
            )
            | (Some(cc::Agent::DeadAgent(lagk, _, _, _)), Some(cc::Agent::Agent(ragk))) => {
                let agent_type = lagk.agent_name;
                let (e2, ldiff, rdiff) = map::diff_pred(
                    p,
                    e.clone(),
                    &equ_port,
                    &lagk.agent_interface,
                    &ragk.agent_interface,
                );
                let e = cp(p, e, e2, 1862);
                let (e, lbondk) = ok(QS::unsafe_get(p, e, k, &c_rule_lhs.bonds));
                let (e, rbondk) = ok(QS::unsafe_get(p, e, k, &c_rule_rhs.bonds));
                let lbondk = lbondk.unwrap_or_else(Map::empty);
                let rbondk = rbondk.unwrap_or_else(Map::empty);
                let (e, d) = ok(QS::set(p, e, k, upgrade_interface(lagk, rdiff), direct));
                direct = d;
                let (e, r) = ok(QS::set(p, e, k, upgrade_interface(ragk, ldiff), reverse));
                reverse = r;
                let (e, hrs) = set_released_sites(p, e, k, lagk, ragk, half_release_set);
                half_release_set = hrs;
                dead = dead || is_dead_lhs;
                (e, Some(agent_type), lbondk, rbondk)
            }
            _ => {
                let (e, ()) = w_pos(p, e, 1920, "", position, ());
                dead = true;
                (e, None, empty_bonds.clone(), empty_bonds.clone())
            }
        };
        let (e2, bond_l, bond_r) = map::diff(p, e.clone(), &lbondk, &rbondk);
        let mut e = cp(p, e, e2, 1934);
        if let Some(agent_type) = agent_type {
            let (e3, (frs, release)) = map::fold(
                &mut |site: &CSiteName,
                      target: &SiteAddress,
                      (error, (frs, mut release)): (
                    Errors,
                    (AddressSet, Vec<(SiteAddress, SiteAddress)>),
                )| {
                    let source = build_address(k, agent_type, *site);
                    let (e2, frs) = set::add(p, error.clone(), source, &frs);
                    let error = cp(p, error, e2, 1951);
                    if source < *target {
                        release.insert(0, (source, *target));
                    }
                    (error, (frs, release))
                },
                &bond_l,
                (e, (full_release_set, std::mem::take(&mut actions.release))),
            );
            e = e3;
            full_release_set = frs;
            actions.release = release;
            let bind = map::fold(
                &mut |site: &CSiteName,
                      target: &SiteAddress,
                      mut bind: Vec<(SiteAddress, SiteAddress)>| {
                    let source = build_address(k, agent_type, *site);
                    if source < *target {
                        bind.insert(0, (source, *target));
                    }
                    bind
                },
                &bond_r,
                std::mem::take(&mut actions.bind),
            );
            actions.bind = bind;
        }
        let mut acc = (e, half_release_set);
        for (source, target) in &actions.bind {
            acc = check_freeness(
                p,
                &c_rule_lhs,
                target,
                check_freeness(p, &c_rule_lhs, source, acc),
            );
        }
        error = acc.0;
        half_release_set = acc.1;
        k += 1;
    }
    let _ = dead;
    let (e2, half_release_set) = set::minus(p, error.clone(), &half_release_set, &full_release_set);
    let error = cp(p, error, e2, 2008);
    let list = set::elements(&half_release_set);
    let mut error = error;
    let mut hb: Vec<(SiteAddress, Option<Interval<CState>>)> = Vec::new();
    for add in list.iter().rev() {
        let (e, ag) = ok(QS::get(p, error, add.agent_index, &c_rule_lhs.views));
        error = match ag {
            None | Some(cc::Agent::Ghost) => {
                hb.insert(0, (*add, None));
                w(p, e, 2021, "", ()).0
            }
            Some(cc::Agent::UnknownAgent(..)) => e,
            Some(cc::Agent::DeadAgent(ag, _, _, l2)) => {
                match map::find_option_without_logs(p, e.clone(), &add.site, &ag.agent_interface) {
                    (e, None) => match map::find_option_without_logs(p, e, &add.site, &l2) {
                        (e, None) => {
                            hb.insert(0, (*add, None));
                            warn(p, e, (FILE, 2035), "dead site", Exn::NotFound, ()).0
                        }
                        (e, Some(_)) => {
                            hb.insert(0, (*add, None));
                            e
                        }
                    },
                    (e2, Some(state)) => {
                        hb.insert(0, (*add, Some(state.site_state)));
                        cp(p, e.clone(), e2, 2040)
                    }
                }
            }
            Some(cc::Agent::Agent(ag)) => {
                match map::find_option(p, e.clone(), &add.site, &ag.agent_interface) {
                    (e2, None) => {
                        let e3 = cp(p, e, e2, 2051);
                        hb.insert(0, (*add, None));
                        warn(p, e3, (FILE, 2052), "", Exn::NotFound, ()).0
                    }
                    (e2, Some(state)) => {
                        hb.insert(0, (*add, Some(state.site_state)));
                        cp(p, e, e2, 2055)
                    }
                }
            }
        };
    }
    actions.half_break = hb;
    let (error, label_dot) = match label {
        None => (error, None),
        Some((s, pos)) => {
            let (error, s) = make_id_compatible_with_dot_format(p, error, s);
            (error, Some((s, pos.clone())))
        }
    };
    (
        error,
        EnrichedRule {
            e_rule_label: label.clone(),
            e_rule_label_dot: label_dot,
            e_rule_initial_direction: direction,
            e_rule_guard_string: guard_string.clone(),
            e_rule_rule: rule.clone(),
            e_rule_c_rule: cc::Rule {
                prefix: rule.prefix,
                delta: rule.delta,
                rule_lhs: c_rule_lhs,
                rule_rhs: c_rule_rhs,
                actions,
                diff_direct: direct,
                diff_reverse: reverse,
                guard,
            },
        },
    )
}

/// `refine_removal_action parameters error handler (i, ag, _l)`
fn refine_removal_action(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    (i, ag, _l): &(CAgentId, ProperAgent<cc::Interface<()>>, Vec<CSiteName>),
) -> (
    Errors,
    (CAgentId, ProperAgent<cc::Interface<()>>, Vec<CSiteName>),
) {
    let mut l_documented = clean_agent2(ag);
    l_documented.sort();
    let (error, l_undocumented) =
        complementary_interface(p, error, handler, ag.agent_name, &l_documented);
    (error, (*i, ag.clone(), l_undocumented))
}

/// `refine_rule parameters error handler rule`
fn refine_rule(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    rule: EnrichedRule,
) -> (Errors, EnrichedRule) {
    let mut error = error;
    let mut removal_actions = Vec::new();
    for act in rule.e_rule_c_rule.actions.remove.iter().rev() {
        let (e, a) = refine_removal_action(p, error, handler, act);
        error = e;
        removal_actions.push(a);
    }
    removal_actions.reverse();
    let mut rule = rule;
    rule.e_rule_c_rule.actions.remove = removal_actions;
    (error, rule)
}

/// `lift_allowing_question_marks parameters handler error x`
fn lift_allowing_question_marks(
    p: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    x: &ck::Mixture,
) -> (Errors, CM) {
    let (a, b, c, _) = translate_mixture(p, error, handler, false, None, x);
    clean_question_marks(p, a, &c, &b)
}

/// `translate_init parameters error handler (guard_string, (alg, pos_alg),
/// init_t)`
fn translate_init(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    (guard_string, (alg, _pos_alg), init_t): &kappa_grammar::ast::InitStatement<
        ck::Mixture,
        ck::Mixture,
        String,
    >,
) -> (Errors, EnrichedInit) {
    let (error, c_alg) = alg_map(
        &mut |e, m| lift_allowing_question_marks(p, handler, e, m),
        error,
        alg,
    );
    let (error, guard) = translate_guard(p, error, handler, guard_string);
    match init_t {
        InitT::InitMix((mixture, _pos)) => {
            let (error, c_mixture, _, _) =
                translate_mixture(p, error, handler, true, None, mixture);
            (
                error,
                EnrichedInit {
                    e_init_guard: guard,
                    e_init_factor: alg.clone(),
                    e_init_c_factor: c_alg,
                    e_init_mixture: mixture.clone(),
                    e_init_c_mixture: c_mixture,
                },
            )
        }
        InitT::InitTok(_) => {
            let (error, mut dft) = dummy_init(p, error);
            dft.e_init_guard = guard;
            match get_called_from(p) {
                CalledFrom::KaSa => w(p, error, 2167, "token are not supported yet", dft),
                CalledFrom::KaSim | CalledFrom::Internalised | CalledFrom::Server => (error, dft),
            }
        }
    }
}

/// `translate_var parameters error handler (var_name, var_expr)`
fn translate_var(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    (var_name, var_expr): &(Annoted<String>, Annoted<CAlg>),
) -> (Errors, EnrichedVariable) {
    let (error, e) = alg_map(
        &mut |e, m| lift_allowing_question_marks(p, handler, e, m),
        error,
        &var_expr.0,
    );
    let var_expr2 = (e, var_expr.1.clone());
    let (error, var_name_dot) = make_id_compatible_with_dot_format(p, error, &var_name.0);
    (
        error,
        EnrichedVariable {
            e_id: var_name.clone(),
            e_id_dot: var_name_dot,
            c_variable: var_expr.0.clone(),
            e_variable: (var_name.clone(), var_expr2),
            expr_loc: var_expr.1.clone(),
        },
    )
}

/// `translate_obs parameters error handler (obs_name, obs_expr)`
fn translate_obs(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    (alg, pos): &Annoted<CAlg>,
) -> (Errors, Annoted<CcAlg>) {
    let (error, a) = alg_map(
        &mut |e, m| lift_allowing_question_marks(p, handler, e, m),
        error,
        alg,
    );
    (error, (a, pos.clone()))
}

/// `translate_perturb parameters error handler ((alarm, bool1, modif,
/// bool2), pos2)`
fn translate_perturb(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    ((alarm, bool1, modif, bool2), pos2): &Perturbation<ck::Mixture, String, ck::Rule<ck::Mixture>>,
) -> (Errors, Perturbation<CM, String, cc::Rule>) {
    let mut lift = |e: Errors, m: &ck::Mixture| lift_allowing_question_marks(p, handler, e, m);
    let (error, bool1p) = match bool1 {
        None => (error, None),
        Some((b, pos)) => {
            let (error, bp) = bool_map(&mut lift, error, b);
            (error, Some((bp, pos.clone())))
        }
    };
    let mut error = error;
    let mut modifp = Vec::with_capacity(modif.len());
    for elt in modif.iter().rev() {
        let (e, eltp) = modif_map(
            &mut |error, x: &Annoted<ck::Rule<ck::Mixture>>| {
                let (err, r) = translate_rule(p, error, handler, &(None, None, x.clone()));
                (err, (r.e_rule_c_rule, x.1.clone()))
            },
            &mut lift,
            error,
            elt,
        );
        error = e;
        modifp.push(eltp);
    }
    modifp.reverse();
    let (error, bool2p) = match bool2 {
        None => (error, None),
        Some((b, pos)) => {
            let (error, bp) = bool_map(&mut lift, error, b);
            (error, Some((bp, pos.clone())))
        }
    };
    let body: PerturbationBody<CM, String, cc::Rule> = (*alarm, bool1p, modifp, bool2p);
    (error, (body, pos2.clone()))
}

/// `translate_c_compil parameters error handler compil`
pub fn translate_c_compil(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compil: &CkCompil,
) -> (Errors, KappaHandler, cc::Compil) {
    let mut error = error;
    let mut c_signatures = Vec::with_capacity(compil.signatures.len());
    let mut counter_default: CounterDefault = Map::empty();
    for agent in &compil.signatures {
        let (e, ag, m) = translate_agent_sig(
            p,
            error,
            handler,
            agent,
            ck::DUMMY_AGENT_ID,
            counter_default,
        );
        error = e;
        counter_default = m;
        c_signatures.push(ag);
    }
    let mut c_variables = Vec::with_capacity(compil.variables.len());
    for var in &compil.variables {
        let (e, v) = translate_var(p, error, handler, var);
        error = e;
        c_variables.push(v);
    }
    let mut c_rules = Vec::with_capacity(compil.rules.len());
    for r in &compil.rules {
        let (e, c_rule) = translate_rule(p, error, handler, r);
        error = e;
        c_rules.push(c_rule);
    }
    let mut c_observables = Vec::with_capacity(compil.observables.len());
    for obs in &compil.observables {
        let (e, o) = translate_obs(p, error, handler, obs);
        error = e;
        c_observables.push(o);
    }
    let mut c_inits = Vec::with_capacity(compil.init.len());
    for init in &compil.init {
        let (e, i) = translate_init(p, error, handler, init);
        error = e;
        c_inits.push(i);
    }
    let mut c_perturbations = Vec::with_capacity(compil.perturbations.len());
    for pert in &compil.perturbations {
        let (e, x) = translate_perturb(p, error, handler, pert);
        error = e;
        c_perturbations.push(x);
    }
    let mut refined = Vec::with_capacity(c_rules.len());
    for rule in c_rules {
        let (e, r) = refine_rule(p, error, handler, rule);
        error = e;
        refined.push(r);
    }
    let n_vars = c_variables.len() as i64;
    let (error, c_variables) = array_of_list(p, error, c_variables);
    let (error, c_signatures) = array_of_list(p, error, c_signatures);
    let n_rules = refined.len() as i64;
    let (error, c_rules) = array_of_list(p, error, refined);
    let (error, c_observables) = array_of_list(p, error, c_observables);
    let (error, c_inits) = array_of_list(p, error, c_inits);
    let (error, c_perturbations) = array_of_list(p, error, c_perturbations);
    let mut handler = handler.clone();
    handler.nrules = n_rules;
    handler.nvars = n_vars;
    (
        error,
        handler,
        cc::Compil {
            variables: c_variables,
            signatures: c_signatures,
            counter_default,
            rules: c_rules,
            observables: c_observables,
            init: c_inits,
            perturbations: c_perturbations,
        },
    )
}

/// `Misc_sa.array_of_list Nearly_inf_Imperatif.create
/// Nearly_inf_Imperatif.set parameters error list` (and
/// `Ckappa_sig.array_of_list_rule_id`, the same)
fn array_of_list<A: Clone>(
    p: &Parameters,
    error: Errors,
    list: Vec<A>,
) -> (Errors, ck::NearlyInf<A>) {
    let n = list.len() as i64;
    let (mut error, mut a) = ok(NI::create(p, error, n));
    for (k, t) in list.into_iter().enumerate() {
        let (e, a2) = ok(NI::set(p, error, k as i64, t, a));
        error = e;
        a = a2;
    }
    (error, a)
}

// ---------------------------------------------------------------------------
// the contact map

/// The raw contact map: agent -> site -> (internal states, binding partners)
pub type ContactMap = Map<CAgentName, Map<CSiteName, (Vec<CState>, Vec<(CAgentName, CSiteName)>)>>;
type SiteCM = Map<CSiteName, (Vec<CState>, Vec<(CAgentName, CSiteName)>)>;

/// `declare_agent`
pub fn declare_agent(
    p: &Parameters,
    error: Errors,
    ag: CAgentName,
    sol: &ContactMap,
) -> (Errors, ContactMap) {
    map::add(p, error, ag, Map::empty(), sol)
}

/// `declare_site`
pub fn declare_site(
    p: &Parameters,
    error: Errors,
    a: CAgentName,
    b: CSiteName,
    sol: &ContactMap,
) -> (Errors, ContactMap) {
    let (error, sol_a) = map::find_default(p, error, Map::empty(), &a, sol);
    let (error, sol_a) = map::add(p, error, b, (Vec::new(), Vec::new()), &sol_a);
    map::overwrite(p, error, a, sol_a, sol)
}

/// `add_link_in_contact_map`
pub fn add_link_in_contact_map(
    p: &Parameters,
    error: Errors,
    (a, b): (CAgentName, CSiteName),
    (c, d): (CAgentName, CSiteName),
    sol: &ContactMap,
) -> (Errors, ContactMap) {
    let (error, sol_a) = map::find_default(p, error, Map::empty(), &a, sol);
    let (error, (l, mut old)) = map::find_default(p, error, (Vec::new(), Vec::new()), &b, &sol_a);
    old.insert(0, (c, d));
    let (error, sol_a2) = map::overwrite(p, error, b, (l, old), &sol_a);
    map::overwrite(p, error, a, sol_a2, sol)
}

/// `add_internal_state_in_contact_map`
pub fn add_internal_state_in_contact_map(
    p: &Parameters,
    error: Errors,
    (a, b): (CAgentName, CSiteName),
    state: CState,
    sol: &ContactMap,
) -> (Errors, ContactMap) {
    let (error, sol_a) = map::find_default_without_logs(p, error, Map::empty(), &a, sol);
    let (error, (mut old, l)) =
        map::find_default_without_logs(p, error, (Vec::new(), Vec::new()), &b, &sol_a);
    old.insert(0, state);
    let (error, sol_a2) = map::add_or_overwrite(p, error, b, (old, l), &sol_a);
    map::add_or_overwrite(p, error, a, sol_a2, sol)
}

/// `init_contact_map`
pub fn init_contact_map() -> ContactMap {
    Map::empty()
}

/// `export_contact_map parameters error handler`
pub fn export_contact_map(
    p: &Parameters,
    error: Errors,
    handler: &KappaHandler,
) -> (Errors, ContactMap) {
    let sol = init_contact_map();
    let (error, sol) = Dictionary::fold(
        &mut |_, _, agent_id, (error, sol): (Errors, ContactMap)| {
            declare_agent(p, error, agent_id, &sol)
        },
        &handler.agents_dic,
        (error, sol),
    );
    let (error, sol) = ok(NI::fold(
        p,
        error,
        &mut |p: &Parameters,
              error: Errors,
              agent_id: i64,
              site_dic: ck::SiteDic,
              sol: ContactMap| {
            Ok(Dictionary::fold(
                &mut |_, _, site_id, (error, sol): (Errors, ContactMap)| {
                    declare_site(p, error, agent_id, site_id, &sol)
                },
                &site_dic,
                (error, sol),
            ))
        },
        &handler.sites,
        sol,
    ));
    let (error, sol) = ok(AS2::fold(
        p,
        error,
        &mut |p: &Parameters, error: Errors, (i, j): (i64, i64), s: StateDic, sol: ContactMap| {
            let (error, site) = translate_site(p, error, handler, i, j);
            Ok(match site {
                SiteType::Counter(_) | SiteType::Binding(_) => (error, sol),
                SiteType::Internal(_) => Dictionary::fold(
                    &mut |_, _, state, (error, sol): (Errors, ContactMap)| {
                        add_internal_state_in_contact_map(p, error, (i, j), state, &sol)
                    },
                    &s,
                    (error, sol),
                ),
            })
        },
        &handler.states_dic,
        sol,
    ));
    let (error, sol) = ok(AS3::fold(
        p,
        error,
        &mut |p: &Parameters,
              error: Errors,
              (i, (j, _k)): (i64, (i64, i64)),
              (i2, j2, _k2): (i64, i64, i64),
              sol: ContactMap| {
            Ok(add_link_in_contact_map(p, error, (i, j), (i2, j2), &sol))
        },
        &handler.dual,
        sol,
    ));
    let sol = map::map(
        &mut |m: &SiteCM| {
            map::map(
                &mut |(l, x): &(Vec<CState>, Vec<(CAgentName, CSiteName)>)| {
                    let mut l = l.clone();
                    l.reverse();
                    let mut x = x.clone();
                    x.reverse();
                    (l, x)
                },
                m,
            )
        },
        &sol,
    );
    (error, sol)
}

/// `internal_scc_decomposition`: lists of lists of edges
pub type InternalSccDecomposition = Vec<Vec<((CAgentName, CSiteName), (CAgentName, CSiteName))>>;
/// `internal_scc_decomposition AccuracyMap.t AccuracyMap.t` (the keys are
/// the accuracy levels)
pub type SccMap<A> = Map<A, Map<A, InternalSccDecomposition>>;

type PairSet = Set<((CAgentName, CSiteName), (CAgentName, CSiteName))>;

/// `convert_scc_maps_into_set parameters error scc_map`
fn convert_scc_maps_into_set<A: Ord + Clone>(
    p: &Parameters,
    error: Errors,
    scc_map: &SccMap<A>,
) -> (Errors, PairSet) {
    let r = scc_map.fold(
        (error, None::<PairSet>),
        &mut |_, m: &Map<A, InternalSccDecomposition>, acc| {
            m.fold(
                acc,
                &mut |_,
                      list: &InternalSccDecomposition,
                      (error, set_opt): (Errors, Option<PairSet>)| {
                    let mut error = error;
                    let mut s: PairSet = Set::empty();
                    for l in list {
                        for link in l {
                            let (e, s2) = set::add_when_not_in(p, error, *link, &s);
                            error = e;
                            s = s2;
                        }
                    }
                    match set_opt {
                        None => (error, Some(s)),
                        Some(s2) => {
                            let (error, s) = set::inter(p, error, &s, &s2);
                            (error, Some(s))
                        }
                    }
                },
            )
        },
    );
    match r {
        (error, None) => (error, Set::empty()),
        (error, Some(s)) => (error, s),
    }
}

fn print_list_of_lines(p: &Parameters, list: &[String]) {
    let logger = get_logger(p);
    for line in list {
        loggers::fprintf(logger, "%s", &mut [Arg::s(line.as_str())]);
        loggers::print_newline(logger);
    }
}

/// the parameters with the logger of the output (`?logger`)
fn output_parameters(p: &Parameters, logger: Option<&Logger>) -> Parameters {
    match logger {
        None => match open_contact_map_file(p) {
            Ok(p) => p,
            Err(e) => kappa_params::exception::raise(e),
        },
        Some(l) => set_logger(p, l.clone()),
    }
}

fn close_output(p: &Parameters, logger: Option<&Logger>) {
    match logger {
        None => loggers::close_logger(get_logger(p)),
        Some(_) => loggers::flush_logger(get_logger(p)),
    }
}

/// `gexf_of_contact_map ?logger parameters error handler _scc_map
/// contact_map`
pub fn gexf_of_contact_map<A: Ord + Clone>(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    _scc_map: &SccMap<A>,
    contact_map: &ContactMap,
) -> Errors {
    let pg = output_parameters(parameters, logger);
    let pg = &pg;
    let lines = |l: &[&str]| l.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    print_list_of_lines(
        pg,
        &lines(&[
            "<?xml version='1.0' encoding='utf-8'?>",
            "<gexf version=\"1.2\" xmlns=\"http://www.gexf.net/1.2draft\" xmlns:xsi=\"http://www.w3.org/2001/XMLSchema-instance\" xsi:schemaLocation=\"http://www.w3.org/2001/XMLSchema-instance\">",
            "<graph defaultedgetype=\"undirected\" mode=\"static\" name=\"\">",
            "  <attributes class=\"node\" mode=\"static\">",
            "    <attribute id=\"0\" title=\"Type\" type=\"string\" />",
            "    <attribute id=\"1\" title=\"size\" type=\"integer\" />",
            "  </attributes>",
            "  <nodes> ",
        ]),
    );
    let error = map::fold(
        &mut |i: &CAgentName, site_map: &SiteCM, error: Errors| {
            let (error, agent_name) = translate_agent(
                pg,
                error,
                handler,
                *i,
                "unknown agent type",
                Some((FILE, 2520)),
            );
            print_list_of_lines(
                pg,
                &[
                    format!("     <node id=\"{agent_name}\" label=\"{agent_name}\">"),
                    "       <attvalues>".into(),
                    "         <attvalue for=\"0\" value=\"Agent\" />".into(),
                    "         <attvalue for=\"1\" value=\"10\" />".into(),
                    "       </attvalues>".into(),
                    "     </node>".into(),
                ],
            );
            map::fold(
                &mut |j: &CSiteName, _, error: Errors| {
                    let (error, site) = translate_site(pg, error, handler, *i, *j);
                    if let SiteType::Binding(site) = site {
                        let site_name = format!("{agent_name}:{site}");
                        print_list_of_lines(
                            pg,
                            &[
                                format!("     <node id=\"{site_name}\"  label=\"{site_name}\">"),
                                "       <attvalues>".into(),
                                "         <attvalue for=\"0\" value=\"Domaine\" />".into(),
                                "         <attvalue for=\"1\" value=\"1\" />".into(),
                                "       </attvalues>".into(),
                                "     </node>".into(),
                            ],
                        );
                    }
                    error
                },
                site_map,
                error,
            )
        },
        contact_map,
        error,
    );
    print_list_of_lines(pg, &lines(&["   </nodes>", "   <edges>"]));
    let (error, counter) = map::fold(
        &mut |i: &CAgentName, site_map: &SiteCM, (error, counter): (Errors, i64)| {
            let (error, agent_name) = translate_agent(
                pg,
                error,
                handler,
                *i,
                "unknown agent type",
                Some((FILE, 2573)),
            );
            map::fold(
                &mut |j: &CSiteName, _, (error, counter): (Errors, i64)| {
                    let (error, site) = translate_site(pg, error, handler, *i, *j);
                    match site {
                        SiteType::Counter(_) | SiteType::Internal(_) => (error, counter),
                        SiteType::Binding(site_name) => {
                            let site_name = format!("{agent_name}:{site_name}");
                            print_list_of_lines(
                                pg,
                                &[format!(
                                    "     <edge id=\"{counter}\" source =\"{agent_name}\" target=\"{site_name}\" weight=\"10\" />"
                                )],
                            );
                            (error, counter + 1)
                        }
                    }
                },
                site_map,
                (error, counter),
            )
        },
        contact_map,
        (error, 0),
    );
    let (error, _counter) = map::fold(
        &mut |i: &CAgentName, site_map: &SiteCM, (error, counter): (Errors, i64)| {
            let (error, agent_name) = translate_agent(
                pg,
                error,
                handler,
                *i,
                "unknown agent type",
                Some((FILE, 2607)),
            );
            map::fold(
                &mut |j: &CSiteName,
                      (_, b): &(Vec<CState>, Vec<(CAgentName, CSiteName)>),
                      (error, counter): (Errors, i64)| {
                    let (error, site) = translate_site(pg, error, handler, *i, *j);
                    match site {
                        SiteType::Internal(_) | SiteType::Counter(_) => (error, counter),
                        SiteType::Binding(site_name) => {
                            let mut acc = (error, counter);
                            for (i2, j2) in b {
                                let (error, counter) = acc;
                                acc = if *i < *i2 || (*i == *i2 && *j <= *j2) {
                                    let (error, agent_name2) = translate_agent(
                                        pg,
                                        error,
                                        handler,
                                        *i2,
                                        "unknown agent type",
                                        Some((FILE, 2627)),
                                    );
                                    let (error, site) =
                                        translate_site(pg, error, handler, *i2, *j2);
                                    match site {
                                        SiteType::Internal(_) | SiteType::Counter(_) => {
                                            w(pg, error, 2636, "", counter)
                                        }
                                        SiteType::Binding(site_name2) => {
                                            print_list_of_lines(
                                                pg,
                                                &[format!(
                                                    "     <edge id=\"{counter}\" source =\"{agent_name}:{site_name}\" target=\"{agent_name2}:{site_name2}\" weight=\"1\" />"
                                                )],
                                            );
                                            (error, counter + 1)
                                        }
                                    }
                                } else {
                                    (error, counter)
                                };
                            }
                            acc
                        }
                    }
                },
                site_map,
                (error, counter),
            )
        },
        contact_map,
        (error, counter),
    );
    print_list_of_lines(pg, &lines(&["    </edges>", "  </graph>", "</gexf>"]));
    close_output(pg, logger);
    error
}

/// `dot_of_contact_map ?logger parameters error handler scc_map
/// contact_map`
pub fn dot_of_contact_map<A: Ord + Clone>(
    logger: Option<&Logger>,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    scc_map: &SccMap<A>,
    contact_map: &ContactMap,
) -> Errors {
    let pd = output_parameters(parameters, logger);
    let pd = &pd;
    let (error, scc_set) = convert_scc_maps_into_set(parameters, error, scc_map);
    let log = get_logger(pd);
    for x in headers::head(pd) {
        loggers::fprintf(
            log,
            "%s%s",
            &mut [Arg::s(headers::DOT_COMMENT), Arg::s(x.as_str())],
        );
        loggers::print_newline(log);
    }
    for x in headers::HEAD_CONTACT_MAP_IN_DOT {
        loggers::fprintf(log, "%s%s", &mut [Arg::s(headers::DOT_COMMENT), Arg::s(x)]);
        loggers::print_newline(log);
    }
    loggers::fprintf(log, "graph G{ \n", &mut []);
    let cm = get_contact_map(pd);
    let error = map::fold(
        &mut |i: &CAgentName, site_map: &SiteCM, error: Errors| {
            let (error, agent_name) = translate_agent(
                pd,
                error,
                handler,
                *i,
                "unknown agent type",
                Some((FILE, 2715)),
            );
            let si = i.to_string();
            loggers::fprintf(log, "subgraph cluster%s {", &mut [Arg::s(si.as_str())]);
            loggers::print_newline(log);
            let (n_sites, error) = map::fold(
                &mut |j: &CSiteName, _, (n, error): (CSiteName, Errors)| {
                    let (error, site) = translate_site(pd, error, handler, *i, *j);
                    let sj = j.to_string();
                    let node = |name: &str, shape, color| {
                        loggers::fprintf(
                            log,
                            "   %s.%s [style = filled label = \"%s\" %s color = %s size = \"5\"]",
                            &mut [
                                Arg::s(si.as_str()),
                                Arg::s(sj.as_str()),
                                Arg::s(name),
                                Arg::s(shape_in_dot(shape)),
                                Arg::s(dot_color_encoding(color)),
                            ],
                        );
                        loggers::print_newline(log);
                    };
                    match &site {
                        SiteType::Internal(site_name) => {
                            if !get_pure_contact(pd) {
                                node(site_name, cm.internal_site_shape, cm.internal_site_color)
                            }
                        }
                        SiteType::Binding(site_name) => {
                            node(site_name, cm.binding_site_shape, cm.binding_site_color)
                        }
                        SiteType::Counter(site_name) => {
                            node(site_name, cm.counter_site_shape, cm.counter_site_color)
                        }
                    }
                    (n + 1, error)
                },
                site_map,
                (ck::DUMMY_SITE_NAME, error),
            );
            if n_sites <= ck::DUMMY_SITE_NAME {
                loggers::fprintf(
                    log,
                    "   %s.0 [shape = plaintext label = \"\"]",
                    &mut [Arg::s(si.as_str())],
                );
                loggers::print_newline(log);
            }
            let color = misc_sa::fetch_array(n_sites, &cm.agent_color_array, cm.agent_color_def);
            let shape = misc_sa::fetch_array(n_sites, &cm.agent_shape_array, cm.agent_shape_def);
            loggers::fprintf(
                log,
                "label =  \"%s\";  %s; color = %s",
                &mut [
                    Arg::s(agent_name.as_str()),
                    Arg::s(shape_in_dot(shape)),
                    Arg::s(dot_color_encoding(color)),
                ],
            );
            loggers::print_newline(log);
            loggers::fprintf(log, "} ; ", &mut []);
            loggers::print_newline(log);
            error
        },
        contact_map,
        error,
    );
    let error = map::fold(
        &mut |i: &CAgentName, site_map: &SiteCM, error: Errors| {
            map::fold(
                &mut |j: &CSiteName,
                      (_, b): &(Vec<CState>, Vec<(CAgentName, CSiteName)>),
                      error: Errors| {
                    let (error, site) = translate_site(pd, error, handler, *i, *j);
                    if let SiteType::Binding(_) = site {
                        for (i2, j2) in b {
                            if *i < *i2 || (*i == *i2 && *j <= *j2) {
                                let color = if scc_set.mem(&((*i, *j), (*i2, *j2))) {
                                    " [color=\"red\"]"
                                } else {
                                    ""
                                };
                                let (a, b_, c, d) =
                                    (i.to_string(), j.to_string(), i2.to_string(), j2.to_string());
                                loggers::fprintf(
                                    log,
                                    "%s.%s -- %s.%s%s",
                                    &mut [
                                        Arg::s(a.as_str()),
                                        Arg::s(b_.as_str()),
                                        Arg::s(c.as_str()),
                                        Arg::s(d.as_str()),
                                        Arg::s(color),
                                    ],
                                );
                                loggers::print_newline(log);
                            }
                        }
                    }
                    error
                },
                site_map,
                error,
            )
        },
        contact_map,
        error,
    );
    loggers::fprintf(log, "}", &mut []);
    loggers::print_newline(log);
    close_output(pd, logger);
    error
}
