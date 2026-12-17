//! Port of core/KaSa_rep/frontend/cckappa_sig.ml (`Cckappa_sig`): the
//! compiled model of KaSa (agents, sites and states as integers) and its
//! handler.

use super::ckappa_sig::{
    self as ck, AgentDic, AgentSiteStateStorage, AgentSiteStorage, AgentSpecification, CAgentId,
    CAgentName, CGuardParameter, CSiteName, CState, DictionaryOfGuards, NearlyInf, Position,
    QuickNearlyInf, SiteDic, SiteMap, SiteType, StateDic,
};
use crate::ok;
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_grammar::ast;
use kappa_params::exception::{check_point, warn};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::lkappa::Guard;
use kappa_toolset::int_storage::{QuickNearlyInfImperatif, Storage};
use kappa_toolset::map_wrapper::{map as wmap, set as wset};

pub const FILE: &str = "core/KaSa_rep/frontend/cckappa_sig.ml";

/// `site`
pub type Site = SiteType<CSiteName, CSiteName, CSiteName>;
/// `state_dic`
pub type StateDicC = StateDic;
/// `guard_p_dic`
pub type GuardPDic = DictionaryOfGuards<(), ()>;

/// `kappa_handler`
#[derive(Debug, Clone)]
pub struct KappaHandler {
    pub nrules: i64,
    pub nvars: i64,
    pub nagents: CAgentName,
    /// highest number of sites of any agent
    pub nsites: CSiteName,
    pub nguard_params: CGuardParameter,
    pub agents_dic: AgentDic,
    /// the positions as a persistent list (OCaml conses one per
    /// occurrence: a `Vec` copy would be quadratic)
    pub agents_annotation: NearlyInf<(String, kappa_params::plist::PList<Loc>)>,
    pub interface_constraints: NearlyInf<AgentSpecification>,
    pub sites: NearlyInf<SiteDic>,
    pub states_dic: AgentSiteStorage<StateDic>,
    pub dual: AgentSiteStateStorage<(CAgentName, CSiteName, CState)>,
    pub guard_parameters_dic: GuardPDic,
}

/// `'a interval`
pub type Interval<A> = ck::Interval<A>;

/// `'state port`
#[derive(Debug, Clone, PartialEq)]
pub struct Port<S> {
    pub site_name: CSiteName,
    pub site_position: Position,
    pub site_free: Option<bool>,
    pub site_state: S,
}

/// `'state interface`
pub type Interface<S> = SiteMap<Port<S>>;

/// `'interface proper_agent`
#[derive(Debug, Clone, PartialEq)]
pub struct ProperAgent<I> {
    pub agent_kasim_id: CAgentId,
    pub agent_name: CAgentName,
    pub agent_interface: I,
    pub agent_position: Position,
    pub is_created: bool,
}

/// `site_address`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SiteAddress {
    pub agent_index: CAgentId,
    pub site: CSiteName,
    pub agent_type: CAgentName,
}

/// `delta`
pub type Delta = i64;
/// `bond`
pub type Bond = (SiteAddress, SiteAddress);

/// `KaSim_Site_map_and_set.Set.t`
pub type KaSimSiteSet = kappa_ds::set::Set<SiteType<String, String, String>>;

/// `c_state interval interface proper_agent`
pub type IntervalAgent = ProperAgent<Interface<Interval<CState>>>;

/// `agent`
#[derive(Debug, Clone, PartialEq)]
pub enum Agent {
    Ghost,
    Agent(IntervalAgent),
    /// agent with a site or state that never occurs in the rhs or an
    /// initial state, set of the undefined sites, map of sites with
    /// undefined internal states, map of sites with undefined binding states
    DeadAgent(
        IntervalAgent,
        KaSimSiteSet,
        SiteMap<SiteType<Option<String>, (), ()>>,
        SiteMap<ck::Link>,
    ),
    UnknownAgent(String, CAgentId),
}

/// `agent_sig`
pub type AgentSig = ProperAgent<Interface<Vec<CState>>>;
/// `views`
pub type Views = QuickNearlyInf<Agent>;
/// `diff_views`
pub type DiffViews = QuickNearlyInf<ProperAgent<SiteMap<Port<Interval<CState>>>>>;

/// `mixture`
#[derive(Debug, Clone)]
pub struct Mixture {
    pub c_mixture: ck::Mixture,
    pub views: Views,
    pub bonds: QuickNearlyInf<SiteMap<SiteAddress>>,
    pub plus: Vec<(CAgentId, CAgentId)>,
    pub dot: Vec<(CAgentId, CAgentId)>,
}

/// `enriched_variable`
#[derive(Debug, Clone)]
pub struct EnrichedVariable {
    pub e_id: (String, Position),
    /// variable id cleaned to be used in dot export
    pub e_id_dot: String,
    pub c_variable: AlgExpr<ck::Mixture, String>,
    pub e_variable: ast::VariableDef<Mixture, String>,
    pub expr_loc: Loc,
}

/// `counter_action`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CounterAction {
    pub precondition: Interval<CState>,
    pub postcondition: Interval<CState>,
    pub increment: Delta,
}

/// `actions`
#[derive(Debug, Clone)]
pub struct Actions {
    pub creation: Vec<(CAgentId, CAgentName)>,
    pub remove: Vec<(CAgentId, ProperAgent<Interface<()>>, Vec<CSiteName>)>,
    pub release: Vec<Bond>,
    pub bind: Vec<Bond>,
    pub half_break: Vec<(SiteAddress, Option<Interval<CState>>)>,
    pub translate_counters: Vec<(SiteAddress, CounterAction)>,
    pub removed_counters: Vec<(SiteAddress, Interval<CState>)>,
    pub new_counters: Vec<(SiteAddress, CState)>,
    pub binder: Vec<(String, SiteAddress)>,
}

/// `rule`
#[derive(Debug, Clone)]
pub struct Rule {
    pub prefix: i64,
    pub delta: i64,
    pub rule_lhs: Mixture,
    pub rule_rhs: Mixture,
    pub diff_direct: DiffViews,
    pub diff_reverse: DiffViews,
    pub actions: Actions,
    pub guard: Option<Guard<CGuardParameter>>,
}

/// `modif_expr`
#[derive(Debug, Clone)]
#[allow(clippy::large_enum_variant)]
pub enum ModifExpr {
    Apply(AlgExpr<Mixture, String>, Rule, Position),
    Update(String, Position, AlgExpr<Mixture, String>, Position),
    Stop(Position),
    Snapshot(Position),
}

/// `perturbation`
pub type Perturbation = (
    (
        Annoted<BoolExpr<Mixture, String>>,
        Vec<ModifExpr>,
        Option<Annoted<BoolExpr<Mixture, String>>>,
    ),
    Position,
);

/// `enriched_rule`
#[derive(Debug, Clone)]
pub struct EnrichedRule {
    pub e_rule_label: Option<(String, Position)>,
    pub e_rule_label_dot: Option<(String, Position)>,
    pub e_rule_initial_direction: ck::Direction,
    pub e_rule_guard_string: Option<Guard<String>>,
    pub e_rule_rule: ck::Rule<ck::Mixture>,
    pub e_rule_c_rule: Rule,
}

/// `enriched_init`
#[derive(Debug, Clone)]
pub struct EnrichedInit {
    pub e_init_guard: Option<Guard<CGuardParameter>>,
    pub e_init_factor: AlgExpr<ck::Mixture, String>,
    pub e_init_c_factor: AlgExpr<Mixture, String>,
    pub e_init_mixture: ck::Mixture,
    pub e_init_c_mixture: Mixture,
}

/// `compil`
#[derive(Debug, Clone)]
pub struct Compil {
    pub variables: NearlyInf<EnrichedVariable>,
    pub signatures: NearlyInf<AgentSig>,
    pub counter_default: kappa_ds::map::Map<(CAgentName, CSiteName), Option<CState>>,
    pub rules: NearlyInf<EnrichedRule>,
    pub observables: NearlyInf<Annoted<AlgExpr<Mixture, String>>>,
    pub init: NearlyInf<EnrichedInit>,
    pub perturbations: NearlyInf<ck::Perturbation<Mixture, Rule>>,
}

fn pos(line: i64) -> kappa_params::exception::Pos<'static> {
    (FILE, line)
}

// ---------------------------------------------------------------------------
// EMPTY

/// `empty_actions`
pub fn empty_actions() -> Actions {
    Actions {
        creation: Vec::new(),
        remove: Vec::new(),
        release: Vec::new(),
        bind: Vec::new(),
        half_break: Vec::new(),
        translate_counters: Vec::new(),
        removed_counters: Vec::new(),
        new_counters: Vec::new(),
        binder: Vec::new(),
    }
}

/// `dummy_init parameters error`
pub fn dummy_init(parameters: &Parameters, error: Errors) -> (Errors, EnrichedInit) {
    let (error, views) = ok(QuickNearlyInfImperatif::create(parameters, error, 0));
    let (error, bonds) = ok(QuickNearlyInfImperatif::create(parameters, error, 0));
    (
        error,
        EnrichedInit {
            e_init_guard: None,
            e_init_factor: AlgExpr::Const(Nbr::I(0)),
            e_init_c_factor: AlgExpr::Const(Nbr::I(0)),
            e_init_mixture: ck::Mixture::EmptyMix,
            e_init_c_mixture: Mixture {
                c_mixture: ck::Mixture::EmptyMix,
                views,
                bonds,
                plus: Vec::new(),
                dot: Vec::new(),
            },
        },
    )
}

// ---------------------------------------------------------------------------
// JOIN

/// `state_equal a b` (`compare a b = 0`)
pub fn state_equal<S: PartialEq>(a: &S, b: &S) -> bool {
    a == b
}

/// A port of an interval interface
pub type IntervalPort = Port<Interval<CState>>;

/// `join_port parameters error a b`
pub fn join_port(
    parameters: &Parameters,
    error: Errors,
    a: &IntervalPort,
    b: &IntervalPort,
) -> (Errors, IntervalPort) {
    if a.site_name == b.site_name {
        let (error, site_free) = match (a.site_free, b.site_free) {
            (None, x) | (x, None) => (error, x),
            (Some(b1), Some(b2)) if b1 == b2 => (error, a.site_free),
            (Some(_), Some(_)) => warn(parameters, error, pos(273), "", Exn::Exit, None),
        };
        let site_state = Interval {
            min: std::cmp::max(a.site_state.min, b.site_state.min),
            max: std::cmp::min(a.site_state.max, b.site_state.max),
        };
        (
            error,
            Port {
                site_free,
                site_state,
                ..a.clone()
            },
        )
    } else {
        warn(parameters, error, pos(283), "", Exn::Exit, a.clone())
    }
}

/// `join_interface'` (`KaSim_Site_map_and_set.Set.union`)
pub fn join_interface2(
    parameters: &Parameters,
    error: Errors,
    s1: &KaSimSiteSet,
    s2: &KaSimSiteSet,
) -> (Errors, KaSimSiteSet) {
    wset::union(parameters, error, s1, s2)
}

/// `Site_map_and_set.Map.add` as a `fold2` callback
fn add_cb<V: Clone>(
    parameters: &Parameters,
    error: Errors,
    key: &CSiteName,
    v: &V,
    map: SiteMap<V>,
) -> (Errors, SiteMap<V>) {
    wmap::add(parameters, error, *key, v.clone(), &map)
}

/// `join_proper_agent parameters error agent1 agent2`
pub fn join_proper_agent(
    parameters: &Parameters,
    error: Errors,
    agent1: &IntervalAgent,
    agent2: &IntervalAgent,
) -> (Errors, IntervalAgent) {
    if agent1.agent_name == agent2.agent_name {
        let (error, map) = wmap::fold2(
            parameters,
            error,
            &mut add_cb,
            &mut add_cb,
            &mut |parameters, error, key, a, b, map| {
                let (error, c) = join_port(parameters, error, a, b);
                wmap::add(parameters, error, *key, c, &map)
            },
            &agent1.agent_interface,
            &agent2.agent_interface,
            SiteMap::empty(),
        );
        (
            error,
            ProperAgent {
                agent_interface: map,
                ..agent1.clone()
            },
        )
    } else {
        warn(parameters, error, pos(317), "", Exn::Exit, agent1.clone())
    }
}

/// The fold2 of `join_props` / `join_bonds`: equal values or a warning
fn join_equal<V: Clone + PartialEq>(
    parameters: &Parameters,
    error: Errors,
    map1: &SiteMap<V>,
    map2: &SiteMap<V>,
    line: i64,
) -> (Errors, SiteMap<V>) {
    wmap::fold2(
        parameters,
        error,
        &mut add_cb,
        &mut add_cb,
        &mut |parameters, error, key, value1, value2, map| {
            if value1 == value2 {
                wmap::add(parameters, error, *key, value1.clone(), &map)
            } else {
                warn(parameters, error, pos(line), "", Exn::Exit, map)
            }
        },
        map1,
        map2,
        SiteMap::empty(),
    )
}

/// `join_props parameters error map1 map2`
pub fn join_props(
    parameters: &Parameters,
    error: Errors,
    map1: &SiteMap<SiteType<Option<String>, (), ()>>,
    map2: &SiteMap<SiteType<Option<String>, (), ()>>,
) -> (Errors, SiteMap<SiteType<Option<String>, (), ()>>) {
    join_equal(parameters, error, map1, map2, 326)
}

/// `join_bonds' parameters error map1 map2`
pub fn join_bonds2(
    parameters: &Parameters,
    error: Errors,
    map1: &SiteMap<ck::Link>,
    map2: &SiteMap<ck::Link>,
) -> (Errors, SiteMap<ck::Link>) {
    wmap::fold2(
        parameters,
        error,
        &mut add_cb,
        &mut add_cb,
        &mut |parameters, error, key, value1, value2, map| {
            let (error, value3) = ck::join_link(parameters, error, value1, value2);
            wmap::add(parameters, error, *key, value3, &map)
        },
        map1,
        map2,
        SiteMap::empty(),
    )
}

/// `join_agent parameters error agent1 agent2`
pub fn join_agent(
    parameters: &Parameters,
    error: Errors,
    agent1: &Agent,
    agent2: &Agent,
) -> (Errors, Agent) {
    match (agent1, agent2) {
        (Agent::Ghost, _) => (error, agent2.clone()),
        (_, Agent::Ghost) => (error, agent1.clone()),
        (Agent::Agent(p1), Agent::Agent(p2)) => {
            let (error, p) = join_proper_agent(parameters, error, p1, p2);
            (error, Agent::Agent(p))
        }
        (
            Agent::DeadAgent(p1, intf1, props1, bonds1),
            Agent::DeadAgent(p2, intf2, props2, bonds2),
        ) => {
            let (error, p3) = join_proper_agent(parameters, error, p1, p2);
            let (error, intf3) = join_interface2(parameters, error, intf1, intf2);
            let (error, props3) = join_props(parameters, error, props1, props2);
            let (error, bonds3) = join_bonds2(parameters, error, bonds1, bonds2);
            (error, Agent::DeadAgent(p3, intf3, props3, bonds3))
        }
        (Agent::DeadAgent(p1, intf1, props1, bonds1), Agent::Agent(p))
        | (Agent::Agent(p), Agent::DeadAgent(p1, intf1, props1, bonds1)) => {
            let (error, p) = join_proper_agent(parameters, error, p, p1);
            (
                error,
                Agent::DeadAgent(p, intf1.clone(), props1.clone(), bonds1.clone()),
            )
        }
        (Agent::UnknownAgent(s1, id1), Agent::UnknownAgent(s2, id2)) if s1 == s2 && id1 == id2 => {
            (error, agent1.clone())
        }
        (
            Agent::Agent(_) | Agent::DeadAgent(..) | Agent::UnknownAgent(..),
            Agent::Agent(_) | Agent::DeadAgent(..) | Agent::UnknownAgent(..),
        ) => warn(parameters, error, pos(366), "", Exn::Exit, agent1.clone()),
    }
}

/// `join_views parameters error views1 views2`
pub fn join_views(
    parameters: &Parameters,
    error: Errors,
    views1: &Views,
    views2: &Views,
) -> (Errors, Views) {
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, id, agent1: Agent, v: Views| {
            let (error, agent2) =
                QuickNearlyInfImperatif::unsafe_get(parameters, error, id, views2)?;
            let (error, agent3) = match agent2 {
                None => (error, agent1),
                Some(agent2) => join_agent(parameters, error, &agent1, &agent2),
            };
            let (error2, v) =
                QuickNearlyInfImperatif::set(parameters, error.clone(), id, agent3, v)?;
            let error = check_point(parameters, error, error2, pos(386), "", Exn::Exit);
            Ok((error, v))
        },
        views1,
        views2.clone(),
    ))
}

/// `join_bonds parameters error bond1 bond2`
pub fn join_bonds(
    parameters: &Parameters,
    error: Errors,
    bond1: &QuickNearlyInf<SiteMap<SiteAddress>>,
    bond2: &QuickNearlyInf<SiteMap<SiteAddress>>,
) -> (Errors, QuickNearlyInf<SiteMap<SiteAddress>>) {
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, id, b1: SiteMap<SiteAddress>, b| {
            let (error, b2) = QuickNearlyInfImperatif::unsafe_get(parameters, error, id, bond2)?;
            let (error, bond3) = match b2 {
                None => (error, b1),
                Some(b2) => join_equal(parameters, error, &b1, &b2, 412),
            };
            let (error2, b) =
                QuickNearlyInfImperatif::set(parameters, error.clone(), id, bond3, b)?;
            let error = check_point(parameters, error, error2, pos(420), "", Exn::Exit);
            Ok((error, b))
        },
        bond1,
        bond2.clone(),
    ))
}

/// `join_rel error l1 l2`
pub fn join_rel<T: Clone + PartialEq>(error: Errors, l1: &[T], l2: &[T]) -> (Errors, Vec<T>) {
    let mut l: Vec<T> = l1.iter().chain(l2.iter()).cloned().collect();
    l.reverse();
    l.dedup();
    (error, l)
}

// ---------------------------------------------------------------------------
// UPGRADE

/// `upgrade_interface ag agent_interface`
pub fn upgrade_interface<I, J>(ag: &ProperAgent<I>, agent_interface: J) -> ProperAgent<J> {
    ProperAgent {
        agent_kasim_id: ag.agent_kasim_id,
        agent_name: ag.agent_name,
        agent_interface,
        agent_position: ag.agent_position.clone(),
        is_created: ag.is_created,
    }
}

/// `map_agent f ag`
pub fn map_agent<S: Clone, T: Clone>(
    f: &mut dyn FnMut(&S) -> T,
    ag: &ProperAgent<Interface<S>>,
) -> ProperAgent<Interface<T>> {
    upgrade_interface(
        ag,
        ag.agent_interface.map(&mut |port: &Port<S>| Port {
            site_free: port.site_free,
            site_name: port.site_name,
            site_position: port.site_position.clone(),
            site_state: f(&port.site_state),
        }),
    )
}

/// `build_address k agent site`
pub fn build_address(k: CAgentId, agent: CAgentName, site: CSiteName) -> SiteAddress {
    SiteAddress {
        agent_index: k,
        site,
        agent_type: agent,
    }
}

// ---------------------------------------------------------------------------
// RENAME

/// The renaming function of the `rename_*` functions
pub type RenameF<'a> = dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId) + 'a;

/// `rename_proper_agent parameters error f agent`
pub fn rename_proper_agent<I: Clone>(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    agent: &ProperAgent<I>,
) -> (Errors, ProperAgent<I>) {
    let (error, id) = f(parameters, error, agent.agent_kasim_id);
    (
        error,
        ProperAgent {
            agent_kasim_id: id,
            ..agent.clone()
        },
    )
}

/// `rename_site_address parameters error f site_address`
pub fn rename_site_address(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    site_address: &SiteAddress,
) -> (Errors, SiteAddress) {
    let (error, agent_index) = f(parameters, error, site_address.agent_index);
    (
        error,
        SiteAddress {
            agent_index,
            ..*site_address
        },
    )
}

/// `rename_agent parameters error f agent`
pub fn rename_agent(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    agent: &Agent,
) -> (Errors, Agent) {
    match agent {
        Agent::Ghost => (error, Agent::Ghost),
        Agent::Agent(p) => {
            let (error, p) = rename_proper_agent(parameters, error, f, p);
            (error, Agent::Agent(p))
        }
        Agent::DeadAgent(p, intf, props, bonds) => {
            let (error, p) = rename_proper_agent(parameters, error, f, p);
            let (error, bonds) = bonds.fold(
                (error, SiteMap::empty()),
                &mut |key, value, (error, map)| {
                    let (error, value) = ck::rename_link(parameters, error, f, value);
                    wmap::add(parameters, error, *key, value, &map)
                },
            );
            (
                error,
                Agent::DeadAgent(p, intf.clone(), props.clone(), bonds),
            )
        }
        Agent::UnknownAgent(s, id) => {
            let (error, id) = f(parameters, error, *id);
            (error, Agent::UnknownAgent(s.clone(), id))
        }
    }
}

/// `rename_views parameters error f views`
pub fn rename_views(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    views: &Views,
) -> (Errors, Views) {
    let (error, v_empty) = ok(QuickNearlyInfImperatif::create(parameters, error, 0));
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, id, agent: Agent, v| {
            let (error, id) = f(parameters, error, id);
            let (error, agent) = rename_agent(parameters, error, f, &agent);
            let (error2, v) =
                QuickNearlyInfImperatif::set(parameters, error.clone(), id, agent, v)?;
            let error = check_point(parameters, error, error2, pos(513), "", Exn::Exit);
            Ok((error, v))
        },
        views,
        v_empty,
    ))
}

/// `rename_bonds parameters error f bonds`
pub fn rename_bonds(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    bonds: &QuickNearlyInf<SiteMap<SiteAddress>>,
) -> (Errors, QuickNearlyInf<SiteMap<SiteAddress>>) {
    let (error, empty) = ok(QuickNearlyInfImperatif::create(parameters, error, 0));
    ok(QuickNearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters, error, key, value: SiteMap<SiteAddress>, map| {
            let (error, key) = f(parameters, error, key);
            let (error, value) = value.fold(
                (error, SiteMap::empty()),
                &mut |site, site_address, (error, value)| {
                    let (error, site_address) =
                        rename_site_address(parameters, error, f, site_address);
                    wmap::add(parameters, error, *site, site_address, &value)
                },
            );
            let (error2, map) =
                QuickNearlyInfImperatif::set(parameters, error.clone(), key, value, map)?;
            let error = check_point(parameters, error, error2, pos(544), "", Exn::Exit);
            Ok((error, map))
        },
        bonds,
        empty,
    ))
}

/// `rename_rel parameters error f l`
pub fn rename_rel(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    l: &[(CAgentId, CAgentId)],
) -> (Errors, Vec<(CAgentId, CAgentId)>) {
    let mut error = error;
    let mut list = Vec::with_capacity(l.len());
    for (a, b) in l.iter().rev() {
        let (e, a) = f(parameters, error, *a);
        let (e, b) = f(parameters, e, *b);
        error = e;
        list.push((a, b));
    }
    list.reverse();
    (error, list)
}

/// `rename_mixture parameters error f mixture`
pub fn rename_mixture(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    let (error, c_mixture) = ck::rename_mixture(parameters, error, f, &mixture.c_mixture);
    let (error, views) = rename_views(parameters, error, f, &mixture.views);
    let (error, bonds) = rename_bonds(parameters, error, f, &mixture.bonds);
    let (error, plus) = rename_rel(parameters, error, f, &mixture.plus);
    let (error, dot) = rename_rel(parameters, error, f, &mixture.dot);
    (
        error,
        Mixture {
            c_mixture,
            views,
            bonds,
            plus,
            dot,
        },
    )
}

// ---------------------------------------------------------------------------
// JOIN MIXTURE

/// `join_mixture parameters error f g mixture1 mixture2`
pub fn join_mixture(
    parameters: &Parameters,
    error: Errors,
    f: &mut RenameF<'_>,
    g: &mut RenameF<'_>,
    mixture1: &Mixture,
    mixture2: &Mixture,
) -> (Errors, Mixture) {
    let cp = |error: Errors, error2: Errors, line: i64| {
        check_point(parameters, error, error2, pos(line), "", Exn::Exit)
    };
    let (error2, mixture1) = rename_mixture(parameters, error.clone(), f, mixture1);
    let error = cp(error, error2, 575);
    let (error2, mixture2) = rename_mixture(parameters, error.clone(), g, mixture2);
    let error = cp(error, error2, 579);
    let (error2, c_mixture) = ck::join_mixture(
        parameters,
        error.clone(),
        &mixture1.c_mixture,
        &mixture2.c_mixture,
    );
    let error = cp(error, error2, 586);
    let (error2, views) = join_views(parameters, error.clone(), &mixture1.views, &mixture2.views);
    let error = cp(error, error2, 592);
    let (error2, bonds) = join_bonds(parameters, error.clone(), &mixture1.bonds, &mixture2.bonds);
    let error = cp(error, error2, 598);
    let (error2, plus) = join_rel(error.clone(), &mixture1.plus, &mixture2.plus);
    let error = cp(error, error2, 602);
    let (error2, dot) = join_rel(error.clone(), &mixture1.dot, &mixture2.dot);
    let error = cp(error, error2, 606);
    (
        error,
        Mixture {
            c_mixture,
            views,
            bonds,
            plus,
            dot,
        },
    )
}

// ---------------------------------------------------------------------------
// ADD

/// `empty_port site`
pub fn empty_port(site: CSiteName) -> IntervalPort {
    Port {
        site_name: site,
        site_free: None,
        site_state: Interval {
            min: Some(ck::DUMMY_STATE_INDEX),
            max: Some(ck::DUMMY_STATE_INDEX),
        },
        site_position: Loc::dummy(),
    }
}

/// `get_state_port_interval parameters error site agent_interface`
pub fn get_state_port_interval(
    parameters: &Parameters,
    error: Errors,
    site: CSiteName,
    agent_interface: &Interface<Interval<CState>>,
) -> (Errors, IntervalPort) {
    match wmap::find_option_without_logs(parameters, error, &site, agent_interface) {
        (error, None) => warn(parameters, error, pos(637), "", Exn::Exit, empty_port(site)),
        (error, Some(value)) => (error, value),
    }
}

/// `max_state_index_option_min a b`
pub fn max_state_index_option_min(a: Option<CState>, b: Option<CState>) -> Option<CState> {
    if ck::compare_state_index_option_min(a, b) != std::cmp::Ordering::Greater {
        b
    } else {
        a
    }
}

/// `min_state_index_option_max a b`
pub fn min_state_index_option_max(a: Option<CState>, b: Option<CState>) -> Option<CState> {
    if ck::compare_state_index_option_max(a, b) != std::cmp::Ordering::Greater {
        a
    } else {
        b
    }
}

/// `add_port parameters error site state_min state_max port`
pub fn add_port(
    parameters: &Parameters,
    error: Errors,
    site: CSiteName,
    state_min: Option<CState>,
    state_max: Option<CState>,
    port: &IntervalPort,
) -> (Errors, IntervalPort) {
    let old_min = port.site_state.min;
    let old_max = port.site_state.max;
    if ck::compare_state_index_option_min(state_min, old_min) != std::cmp::Ordering::Greater
        || ck::compare_state_index_option_max(old_max, state_max) != std::cmp::Ordering::Greater
    {
        let new_min = max_state_index_option_min(state_min, old_min);
        let new_max = min_state_index_option_max(state_max, old_max);
        if new_min == old_min && new_max == old_max {
            (error, port.clone())
        } else {
            (
                error,
                Port {
                    site_state: Interval {
                        min: new_min,
                        max: new_max,
                    },
                    ..port.clone()
                },
            )
        }
    } else {
        warn(
            parameters,
            error,
            pos(669),
            "incompatible states",
            Exn::Exit,
            empty_port(site),
        )
    }
}

/// `add_state parameters error site state port`
pub fn add_state(
    parameters: &Parameters,
    error: Errors,
    site: CSiteName,
    state: Option<CState>,
    port: &IntervalPort,
) -> (Errors, IntervalPort) {
    add_port(parameters, error, site, state, state, port)
}

/// `add_agent_interface parameters error site agent_interface`
pub fn add_agent_interface(
    parameters: &Parameters,
    error: Errors,
    site: CSiteName,
    agent_interface: &Interface<Interval<CState>>,
) -> (Errors, Interface<Interval<CState>>) {
    let (error, state) = get_state_port_interval(parameters, error, site, agent_interface);
    let (error2, agent_interface) =
        wmap::add_or_overwrite(parameters, error.clone(), site, state, agent_interface);
    let error = check_point(
        parameters,
        error,
        error2,
        pos(685),
        "this agent interface is already used",
        Exn::Exit,
    );
    (error, agent_interface)
}
