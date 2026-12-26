//! Port of core/KaSa_rep/frontend/ckappa_sig.ml (`Ckappa_sig`): the
//! ckappa language (the KaSa view of the AST) and the integer ids of the
//! compiled model, with the storage, dictionary and map modules built on
//! them.
//!
//! The integer ids (`c_agent_name`, `c_site_name`, ...) are all OCaml
//! `int`s: `i64` here. Derived `Ord` follows the OCaml `compare` of the
//! types (constructor order, then fields in order).

use kappa_ds::loc::{Annoted, Loc};
use kappa_grammar::ast;
use kappa_terms::alg_expr::AlgExpr;
use kappa_terms::counters_info::Origin;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{
    Extend, NearlyInfImperatif, NearlyInfIntIntIntStorageImperatifImperatifImperatif,
    NearlyInfIntIntStorageImperatifImperatif, QuickNearlyInfImperatif, Storage,
};
use std::rc::Rc;

pub const FILE: &str = "core/KaSa_rep/frontend/ckappa_sig.ml";

pub type Position = Loc;
pub type AgentName = String;
pub type GuardName = String;
pub type SiteName = String;
pub type InternalState = String;
pub type CounterName = String;
pub type CounterState = i64;
pub type CAgentName = i64;
pub type CAgentId = i64;
pub type CSiteName = i64;
pub type CState = i64;
pub type CRuleId = i64;
pub type CLinkValue = i64;
pub type CCounterName = i64;
pub type CGuardParameter = i64;
/// the first n values are sites, the last ones boolean parameters
pub type CMvbduVar = i64;

/// `binding_state`
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum BindingState {
    Free,
    LnkType(AgentName, SiteName),
}

/// `c_site_or_guard_p`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CSiteOrGuardP {
    Site(CSiteName),
    GuardP(CGuardParameter),
}

/// `mixture` (a list with separators)
#[derive(Debug, Clone, PartialEq)]
pub enum Mixture {
    Skip(Rc<Mixture>),
    Comma(Agent, Rc<Mixture>),
    Dot(CAgentId, Agent, Rc<Mixture>),
    Plus(CAgentId, Agent, Rc<Mixture>),
    EmptyMix,
}

/// `'counter parametric_agent`
#[derive(Debug, Clone, PartialEq)]
pub struct ParametricAgent<C> {
    pub agent_name: String,
    pub ag_intf: Interface<C>,
    pub agent_name_pos: Position,
}

/// `agent`
pub type Agent = ParametricAgent<Counter>;
/// `agent_sig`
pub type AgentSig = ParametricAgent<CounterSig>;

/// `'counter interface`
#[derive(Debug, Clone, PartialEq)]
pub enum Interface<C> {
    EmptyIntf,
    PortSep(Port, Rc<Interface<C>>),
    CounterSep(C, Rc<Interface<C>>),
}

/// `port`
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub port_name: String,
    pub port_int: Internal,
    pub port_link: Link,
    pub port_free: Option<bool>,
}

/// `counter`
#[derive(Debug, Clone, PartialEq)]
pub struct Counter {
    pub counter_name: String,
    pub counter_test: Option<CounterTest>,
    pub counter_delta: Option<i64>,
}

/// `counter_sig`
#[derive(Debug, Clone, PartialEq)]
pub struct CounterSig {
    pub counter_sig_name: String,
    pub counter_sig_default: i64,
    pub counter_sig_min: Option<Option<i64>>,
    pub counter_sig_max: Option<Option<i64>>,
    pub counter_visible: Origin,
}

/// `counter_test`
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum CounterTest {
    Ceq(i64),
    Cgte(i64),
    Cvar(String),
    Unknown,
}

/// `internal`
pub type Internal = Vec<Option<String>>;

/// `link`
#[derive(Debug, Clone, PartialEq)]
pub enum Link {
    LnkValue(CAgentId, AgentName, SiteName, CLinkValue, Position),
    Free,
    LnkAny(Position),
    LnkSome(Position),
    LnkType(Annoted<String>, Annoted<String>),
    LnkMissing,
}

/// `direction`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Direction {
    Direct,
    Reverse,
}

/// `'pattern rule`
#[derive(Debug, Clone, PartialEq)]
pub struct Rule<P> {
    pub position: Loc,
    pub prefix: i64,
    pub interprete_delta: Direction,
    pub delta: i64,
    pub lhs: P,
    pub rhs: P,
    pub k_def: Annoted<AlgExpr<P, String>>,
    pub k_un: Option<Annoted<AlgExpr<P, String>>>,
    pub ast: String,
    pub ast_no_rate: String,
    pub original_ast: String,
    pub original_ast_no_rate: String,
    pub from_a_biderectional_rule: bool,
}

/// `('pattern, 'rule) perturbation`
pub type Perturbation<P, R> = ast::Perturbation<P, String, R>;
/// `('pattern, 'rule) modif_expr`
pub type ModifExpr<P, R> = ast::ModifExpr<P, String, R>;
/// `'pattern variable`
pub type Variable<P> = ast::VariableDef<P, String>;
/// `('agent, 'agent_sig, 'pattern, 'mixture, 'rule) compil` (no `'agent`)
pub type Compil<AS, P, Mx, R> = ast::Compil<AS, P, Mx, String, R>;

/// `('a, 'b, 'c) site_type`
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum SiteType<A, B, C> {
    Internal(A),
    Binding(B),
    Counter(C),
}

/// `site`
pub type Site = SiteType<SiteName, SiteName, SiteName>;
/// `state`
pub type State = SiteType<InternalState, BindingState, CounterState>;

pub const DUMMY_AGENT_NAME: CAgentName = 0;
pub const DUMMY_SITE_NAME: CSiteName = 0;
pub const DUMMY_GUARD_PARAMETER: CGuardParameter = 0;
pub const DUMMY_MVBDU_VAR: CMvbduVar = 0;
pub const DUMMY_MVBDU_VAR_1: CMvbduVar = 1;
pub const DUMMY_STATE_INDEX: CState = 0;
pub const DUMMY_STATE_INDEX_TRUE: CState = 1;
pub const DUMMY_STATE_INDEX_FALSE: CState = 0;
pub const DUMMY_RULE_ID: CRuleId = 0;
pub const DUMMY_AGENT_ID: CAgentId = 0;
pub const DUMMY_SITE_NAME_2: CSiteName = 2;
pub const DUMMY_SITE_NAME_MINUS1: CSiteName = -1;
pub const DUMMY_STATE_INDEX_1: CState = 1;
pub const DUMMY_LINK_VALUE: CLinkValue = 1;
pub const FST_SITE: CSiteName = 1;
pub const SND_SITE: CSiteName = 2;

/// `dummy_agent`
pub fn dummy_agent() -> Agent {
    ParametricAgent {
        agent_name: String::new(),
        ag_intf: Interface::EmptyIntf,
        agent_name_pos: Loc::dummy(),
    }
}

// ---------------------------------------------------------------------------
// TYPE C

/// `c_binding_state`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum CBindingState {
    CFree,
    CLnkType(CAgentName, CSiteName),
}

/// `state'`
pub type StateP = SiteType<InternalState, CBindingState, CounterState>;

/// `Dictionary_of_States` (keys `c_state`)
pub type DictionaryOfStates<A, B> = Dictionary<StateP, A, B>;
/// `Dictionary_of_agents` (keys `c_agent_name`)
pub type DictionaryOfAgents<A, B> = Dictionary<AgentName, A, B>;
/// `Dictionary_of_guards` (keys `c_guard_parameter`)
pub type DictionaryOfGuards<A, B> = Dictionary<GuardName, A, B>;
/// `Dictionary_of_sites` (keys `c_site_name`)
pub type DictionaryOfSites<A, B> = Dictionary<Site, A, B>;

/// `internal_state_specification`
#[derive(Debug, Clone, PartialEq)]
pub struct InternalStateSpecification {
    pub string: Option<InternalState>,
}

/// `site_list`
#[derive(Debug, Clone, PartialEq)]
pub struct SiteList {
    pub used: Vec<(Vec<SiteName>, Position)>,
    pub declared: Vec<(Vec<SiteName>, Position)>,
    pub creation: Vec<(Vec<SiteName>, Position)>,
}

/// `agent_dic`
pub type AgentDic = DictionaryOfAgents<(), ()>;
/// `site_dic`
pub type SiteDic = DictionaryOfSites<(), ()>;
/// `state_dic`
pub type StateDic = DictionaryOfStates<(), ()>;

/// `agent_specification`
#[derive(Debug, Clone, PartialEq)]
pub struct AgentSpecification {
    pub binding_sites_usage: SiteList,
    pub marked_sites_usage: SiteList,
}

/// `Int_storage.Nearly_inf_Imperatif.t`
pub type NearlyInf<A> = <NearlyInfImperatif as Storage>::T<A>;
/// `Int_storage.Quick_Nearly_inf_Imperatif.t`
pub type QuickNearlyInf<A> = <QuickNearlyInfImperatif as Storage>::T<A>;

/// `kappa_handler` (of ckappa_sig, unused by the KaSa pipeline)
#[derive(Debug, Clone)]
pub struct KappaHandler {
    pub agents_dic: AgentDic,
    pub interface_constraints: NearlyInf<AgentSpecification>,
    pub sites: NearlyInf<SiteDic>,
    pub states_dic: NearlyInf<NearlyInf<StateDic>>,
}

/// `'a interval`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Interval<A> {
    pub min: Option<A>,
    pub max: Option<A>,
}

// The storage modules: `Int_storage.Storage` instances keyed by the ids.
pub type AgentTypeNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type AgentTypeQuickNearlyInfIntStorageImperatif = QuickNearlyInfImperatif;
pub type RuleIdNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type RuleIdQuickNearlyInfIntStorageImperatif = QuickNearlyInfImperatif;
pub type AgentTypeSiteNearlyInfIntIntStorageImperatifImperatif =
    NearlyInfIntIntStorageImperatifImperatif;
pub type AgentTypeMvbduVarNearlyInfIntIntStorageImperatifImperatif =
    NearlyInfIntIntStorageImperatifImperatif;
/// `Quick_key_list (Agent_type_site_nearly_Inf_Int_Int_storage_Imperatif_Imperatif)`
pub type AgentTypeSiteQuickNearlyInfIntIntStorageImperatifImperatif =
    kappa_toolset::int_storage::QuickKeyList<NearlyInfIntIntStorageImperatifImperatif>;
pub type AgentTypeSiteStateNearlyInfIntIntIntStorageImperatifImperatifImperatif =
    NearlyInfIntIntIntStorageImperatifImperatifImperatif;
pub type SiteTypeNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type SiteTypeQuickNearlyInfIntStorageImperatif = QuickNearlyInfImperatif;
pub type MvbduVarNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type StateIndexNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type StateIndexQuickNearlyInfIntStorageImperatif = QuickNearlyInfImperatif;
pub type RuleNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type RuleQuickNearlyInfIntStorageImperatif = QuickNearlyInfImperatif;
pub type AgentIdNearlyInfIntStorageImperatif = NearlyInfImperatif;
pub type AgentIdQuickNearlyInfIntStorageImperatif = QuickNearlyInfImperatif;

/// `Agent_type_site_nearly_Inf_Int_Int_storage_Imperatif_Imperatif.t`
pub type AgentSiteStorage<A> = <NearlyInfIntIntStorageImperatifImperatif as Storage>::T<A>;
/// `Agent_type_site_state_nearly_Inf_..._Imperatif.t`
pub type AgentSiteStateStorage<A> =
    <NearlyInfIntIntIntStorageImperatifImperatifImperatif as Storage>::T<A>;

// keep the generic `Extend` reachable for the 2/3-dimension storages
#[allow(dead_code)]
type _Extend = Extend<NearlyInfImperatif, NearlyInfImperatif>;

/// `Site_map_and_set.Map.t` (and the other `*_map_and_set` maps: a
/// `kappa_ds::map::Map` keyed by the OCaml key type, with the functions of
/// `kappa_toolset::map_wrapper::map`)
pub type SiteMap<V> = kappa_ds::map::Map<CSiteName, V>;
/// `Site_map_and_set.Set.t`
pub type SiteSet = kappa_ds::set::Set<CSiteName>;

/// `c_port`
#[derive(Debug, Clone, PartialEq)]
pub struct CPort {
    pub c_site_name: CSiteName,
    pub c_site_position: Position,
    pub c_site_interval: Interval<CState>,
}

/// The ckappa model: `(agent, agent_sig, mixture, mixture, mixture rule)
/// compil` (the result of `Prepreprocess.translate_compil`)
pub type CkCompil = Compil<AgentSig, Mixture, Mixture, Rule<Mixture>>;

// ---------------------------------------------------------------------------
// Functions

use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{get_contact_map, get_symbols};
use kappa_params::remanent_parameters_sig::Parameters;
use std::collections::BTreeMap;

/// `skip_only`
pub fn skip_only(mix: &Mixture) -> bool {
    let mut m = mix;
    loop {
        match m {
            Mixture::EmptyMix => return true,
            Mixture::Skip(x) => m = x,
            Mixture::Comma(..) | Mixture::Dot(..) | Mixture::Plus(..) => return false,
        }
    }
}

/// `rule_id_to_json`
pub fn rule_id_to_json(x: CRuleId) -> kappa_ds::json::Json {
    kappa_ds::json::Json::Assoc(vec![("rule_id".into(), kappa_ds::json::Json::Int(x))])
}

/// `string_of_*` of the integer ids (`string_of_int`)
pub fn string_of_agent_name(a: CAgentName) -> String {
    a.to_string()
}
pub fn string_of_site_name(a: CSiteName) -> String {
    a.to_string()
}
pub fn string_of_mvbdu_var(a: CMvbduVar) -> String {
    a.to_string()
}
pub fn string_of_state_index(a: CState) -> String {
    a.to_string()
}
pub fn string_of_rule_id(a: CRuleId) -> String {
    a.to_string()
}
pub fn string_of_agent_id(a: CAgentId) -> String {
    a.to_string()
}
pub fn string_of_c_link_value(a: CLinkValue) -> String {
    a.to_string()
}
/// `string_of_site_or_guard`
pub fn string_of_site_or_guard(a: CSiteOrGuardP) -> String {
    match a {
        CSiteOrGuardP::Site(s) | CSiteOrGuardP::GuardP(s) => s.to_string(),
    }
}

/// `mvbdu_var_of_guard`
pub fn mvbdu_var_of_guard(a: CGuardParameter, nsites: CSiteName) -> CMvbduVar {
    a + nsites
}

/// `mvbdu_var_of_site_or_guard_p`
pub fn mvbdu_var_of_site_or_guard_p(a: CSiteOrGuardP, nsites: CSiteName) -> CMvbduVar {
    match a {
        CSiteOrGuardP::Site(s) => s,
        CSiteOrGuardP::GuardP(s) => mvbdu_var_of_guard(s, nsites),
    }
}

/// `site_or_guard_p_of_mvbdu_var`
pub fn site_or_guard_p_of_mvbdu_var(a: CMvbduVar, nsites: CSiteName) -> CSiteOrGuardP {
    if a < nsites {
        CSiteOrGuardP::Site(a)
    } else {
        CSiteOrGuardP::GuardP(a - nsites)
    }
}

/// `string_of_state_index_option_min`
pub fn string_of_state_index_option_min(parameters: &Parameters, a: Option<CState>) -> String {
    match a {
        Some(a) => string_of_state_index(a),
        None => get_symbols(parameters).minus_infinity.to_string(),
    }
}

/// `string_of_state_index_option_max`
pub fn string_of_state_index_option_max(parameters: &Parameters, a: Option<CState>) -> String {
    match a {
        Some(a) => string_of_state_index(a),
        None => get_symbols(parameters).plus_infinity.to_string(),
    }
}

/// `bool_of_state_index`
pub fn bool_of_state_index(parameter: &Parameters, error: Errors, a: CState) -> (Errors, bool) {
    match a {
        0 => (error, false),
        1 => (error, true),
        _ => warn(parameter, error, (FILE, 248), "", Exn::Exit, false),
    }
}

/// `get_agent_shape n_sites parameters`
pub fn get_agent_shape(
    n_sites: CSiteName,
    parameters: &Parameters,
) -> kappa_logging::graph_loggers_sig::Shape {
    let cm = get_contact_map(parameters);
    kappa_toolset::misc_sa::fetch_array(n_sites, &cm.agent_shape_array, cm.agent_shape_def)
}

/// `get_agent_color n_sites parameters`
pub fn get_agent_color(
    n_sites: CSiteName,
    parameters: &Parameters,
) -> kappa_logging::graph_loggers_sig::Color {
    let cm = get_contact_map(parameters);
    kappa_toolset::misc_sa::fetch_array(n_sites, &cm.agent_color_array, cm.agent_color_def)
}

/// `get_list_of_guard_parameters`
pub fn get_list_of_guard_parameters(nr_guard_parameters: CGuardParameter) -> Vec<CGuardParameter> {
    (0..nr_guard_parameters.max(0)).collect()
}

// RENAME

/// `rename_link`
pub fn rename_link(
    parameters: &Parameters,
    error: Errors,
    f: &mut dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId),
    link: &Link,
) -> (Errors, Link) {
    match link {
        Link::LnkValue(ag, x, y, value, position) => {
            let (error, ag) = f(parameters, error, *ag);
            (
                error,
                Link::LnkValue(ag, x.clone(), y.clone(), *value, position.clone()),
            )
        }
        Link::LnkMissing | Link::Free | Link::LnkAny(_) | Link::LnkSome(_) | Link::LnkType(..) => {
            (error, link.clone())
        }
    }
}

/// `rename_port`
pub fn rename_port(
    parameters: &Parameters,
    error: Errors,
    f: &mut dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId),
    port: &Port,
) -> (Errors, Port) {
    let (error, port_link) = rename_link(parameters, error, f, &port.port_link);
    (
        error,
        Port {
            port_link,
            ..port.clone()
        },
    )
}

/// `rename_interface`
pub fn rename_interface(
    parameters: &Parameters,
    error: Errors,
    f: &mut dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId),
    interface: &Interface<Counter>,
) -> (Errors, Interface<Counter>) {
    match interface {
        Interface::EmptyIntf => (error, Interface::EmptyIntf),
        Interface::CounterSep(counter, interface) => {
            let (error, interface) = rename_interface(parameters, error, f, interface);
            (
                error,
                Interface::CounterSep(counter.clone(), Rc::new(interface)),
            )
        }
        Interface::PortSep(port, interface) => {
            let (error, port) = rename_port(parameters, error, f, port);
            let (error, interface) = rename_interface(parameters, error, f, interface);
            (error, Interface::PortSep(port, Rc::new(interface)))
        }
    }
}

/// `rename_agent`
pub fn rename_agent(
    parameters: &Parameters,
    error: Errors,
    f: &mut dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId),
    agent: &Agent,
) -> (Errors, Agent) {
    let (error, interface) = rename_interface(parameters, error, f, &agent.ag_intf);
    (
        error,
        Agent {
            ag_intf: interface,
            ..agent.clone()
        },
    )
}

type IntMap<V> = BTreeMap<i64, V>;

/// `rename_mixture`
pub fn rename_mixture(
    parameters: &Parameters,
    error: Errors,
    f: &mut dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId),
    mixture: &Mixture,
) -> (Errors, Mixture) {
    type Acc = (Errors, IntMap<Agent>, IntMap<i64>, IntMap<i64>);
    fn aux(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&Parameters, Errors, CAgentId) -> (Errors, CAgentId),
        pos: i64,
        mixture: &Mixture,
    ) -> Acc {
        let (id, agent, rest, is_dot) = match mixture {
            Mixture::Skip(m) => return aux(parameters, error, f, pos + 1, m),
            Mixture::Comma(agent, m) => {
                let (error, agent) = rename_agent(parameters, error, f, agent);
                let (error, mut m, dot, plus) = aux(parameters, error, f, pos + 1, m);
                let (error, pos) = f(parameters, error, pos);
                m.insert(pos, agent);
                return (error, m, dot, plus);
            }
            Mixture::EmptyMix => return (error, IntMap::new(), IntMap::new(), IntMap::new()),
            Mixture::Dot(id, agent, rest) => (*id, agent, rest, true),
            Mixture::Plus(id, agent, rest) => (*id, agent, rest, false),
        };
        let (error, id) = f(parameters, error, id);
        let (error, agent) = rename_agent(parameters, error, f, agent);
        let (error, mut m, mut dot, mut plus) = aux(parameters, error, f, pos + 1, rest);
        let (error, pos) = f(parameters, error, pos);
        let (min, max) = if id < pos { (id, pos) } else { (pos, id) };
        m.insert(pos, agent);
        if is_dot {
            dot.insert(min, max);
        } else {
            plus.insert(min, max);
        }
        (error, m, dot, plus)
    }
    let (error, m, dot, plus) = aux(parameters, error, f, 0, mixture);
    let list_m: Vec<(i64, Agent)> = m.into_iter().collect();
    let dot: Vec<(i64, i64)> = dot.into_iter().collect();
    let plus: Vec<(i64, i64)> = plus.into_iter().collect();
    fn aux2(
        parameters: &Parameters,
        error: Errors,
        pos: i64,
        list_m: &[(i64, Agent)],
        dot: &[(i64, i64)],
        plus: &[(i64, i64)],
    ) -> (Errors, Mixture) {
        match list_m {
            [] => (error, Mixture::EmptyMix),
            [(pos2, agent), tail @ ..] => {
                if pos >= *pos2 {
                    let (opt1, dot) = match dot {
                        [(p1, p2), q @ ..] if pos == *p1 => (Some(*p2), q),
                        _ => (None, dot),
                    };
                    let (opt2, plus) = match plus {
                        [(p1, p2), q @ ..] if pos == *p1 => (Some(*p2), q),
                        _ => (None, plus),
                    };
                    let (error, mixture) = aux2(parameters, error, pos + 1, tail, dot, plus);
                    match (opt1, opt2) {
                        (Some(_), Some(_)) => warn(
                            parameters,
                            error,
                            (FILE, 354),
                            "",
                            Exn::Exit,
                            Mixture::Skip(Rc::new(mixture)),
                        ),
                        (Some(p), None) => {
                            (error, Mixture::Dot(p, agent.clone(), Rc::new(mixture)))
                        }
                        (None, Some(p)) => {
                            (error, Mixture::Plus(p, agent.clone(), Rc::new(mixture)))
                        }
                        (None, None) => (error, Mixture::Comma(agent.clone(), Rc::new(mixture))),
                    }
                } else {
                    let (error, mixture) = aux2(parameters, error, pos + 1, list_m, dot, plus);
                    (error, Mixture::Skip(Rc::new(mixture)))
                }
            }
        }
    }
    aux2(parameters, error, 0, &list_m, &dot, &plus)
}

// JOIN

fn link_eq(a: &Link, b: &Link) -> bool {
    // OCaml structural equality (positions included)
    a == b
}

/// `join_link`
pub fn join_link(
    parameters: &Parameters,
    error: Errors,
    link1: &Link,
    link2: &Link,
) -> (Errors, Link) {
    use Link::*;
    if link_eq(link1, link2) {
        return (error, link1.clone());
    }
    match (link1, link2) {
        (LnkAny(_) | LnkMissing, _) => (error, link2.clone()),
        (_, LnkAny(_) | LnkMissing) => (error, link1.clone()),
        (Free, _) | (_, Free) => warn(
            parameters,
            error,
            (FILE, 377),
            "",
            Exn::Exit,
            LnkAny(Loc::dummy()),
        ),
        (LnkSome(_), _) => (error, link2.clone()),
        (_, LnkSome(_)) => (error, link1.clone()),
        (LnkType((a, _), (b, _)), LnkType((a2, _), (b2, _))) if a == a2 && b == b2 => {
            (error, link1.clone())
        }
        (LnkType(..), LnkType(..)) => warn(
            parameters,
            error,
            (FILE, 384),
            "",
            Exn::Exit,
            LnkAny(Loc::dummy()),
        ),
        (LnkValue(_, x, y, _, _), LnkType((a, _), (b, _))) if x == a && b == y => {
            (error, link1.clone())
        }
        (LnkType((a, _), (b, _)), LnkValue(_, x, y, _, _)) if x == a && b == y => {
            (error, link2.clone())
        }
        (LnkValue(ag, x, y, _, _), LnkValue(ag2, x2, y2, _, _))
            if ag == ag2 && x == x2 && y == y2 =>
        {
            (error, link1.clone())
        }
        (LnkValue(..) | LnkType(..), LnkValue(..) | LnkType(..)) => warn(
            parameters,
            error,
            (FILE, 395),
            "",
            Exn::Exit,
            LnkAny(Loc::dummy()),
        ),
    }
}

/// `join_port`
pub fn join_port(
    parameters: &Parameters,
    error: Errors,
    port1: &Port,
    port2: &Port,
) -> (Errors, Port) {
    if port1.port_name == port2.port_name
        && port1.port_int == port2.port_int
        && port1.port_free == port2.port_free
    {
        let (error, lnk) = join_link(parameters, error, &port1.port_link, &port2.port_link);
        (
            error,
            Port {
                port_link: lnk,
                ..port1.clone()
            },
        )
    } else {
        warn(parameters, error, (FILE, 409), "", Exn::Exit, port1.clone())
    }
}

/// `join_counter_test`
pub fn join_counter_test(
    parameters: &Parameters,
    error: Errors,
    test1: &Option<CounterTest>,
    test2: &Option<CounterTest>,
) -> (Errors, Option<CounterTest>) {
    match (test1, test2) {
        (None, None) => (error, None),
        (None, _) => (error, test2.clone()),
        (_, None) => (error, test1.clone()),
        (Some(a), Some(b)) if a == b => (error, test1.clone()),
        (Some(_), Some(_)) => warn(parameters, error, (FILE, 417), "", Exn::Exit, test1.clone()),
    }
}

/// `join_counter`
pub fn join_counter(
    parameters: &Parameters,
    error: Errors,
    counter1: &Counter,
    counter2: &Counter,
) -> (Errors, Counter) {
    if counter1.counter_name == counter2.counter_name
        && counter1.counter_delta == counter2.counter_delta
    {
        let (error, test) = join_counter_test(
            parameters,
            error,
            &counter1.counter_test,
            &counter2.counter_test,
        );
        (
            error,
            Counter {
                counter_test: test,
                ..counter1.clone()
            },
        )
    } else {
        warn(
            parameters,
            error,
            (FILE, 430),
            "",
            Exn::Exit,
            counter1.clone(),
        )
    }
}

/// `interface_elt`
#[derive(Debug, Clone, PartialEq)]
pub enum InterfaceElt {
    Port(Port),
    CounterP(Counter),
}

/// `rev_list_of_interface`
pub fn rev_list_of_interface(x: &Interface<Counter>) -> Vec<InterfaceElt> {
    let mut output = Vec::new();
    let mut x = x;
    loop {
        match x {
            Interface::PortSep(port, i) => {
                output.push(InterfaceElt::Port(port.clone()));
                x = i;
            }
            Interface::CounterSep(c, i) => {
                output.push(InterfaceElt::CounterP(c.clone()));
                x = i;
            }
            Interface::EmptyIntf => break,
        }
    }
    output.reverse();
    output
}

/// `rev_interface_of_list` (the list head first)
pub fn rev_interface_of_list(list: Vec<InterfaceElt>) -> Interface<Counter> {
    let mut x = Interface::EmptyIntf;
    for e in list {
        x = match e {
            InterfaceElt::Port(t) => Interface::PortSep(t, Rc::new(x)),
            InterfaceElt::CounterP(t) => Interface::CounterSep(t, Rc::new(x)),
        };
    }
    x
}

/// `join_interface`
pub fn join_interface(
    parameters: &Parameters,
    error: Errors,
    interface1: &Interface<Counter>,
    interface2: &Interface<Counter>,
) -> (Errors, Interface<Counter>) {
    fn collect(
        interface: &Interface<Counter>,
    ) -> (BTreeMap<String, Port>, BTreeMap<String, Counter>) {
        let mut ports = BTreeMap::new();
        let mut counters = BTreeMap::new();
        let mut x = interface;
        loop {
            match x {
                Interface::EmptyIntf => break,
                Interface::CounterSep(c, i) => {
                    counters.insert(c.counter_name.clone(), c.clone());
                    x = i;
                }
                Interface::PortSep(p, i) => {
                    ports.insert(p.port_name.clone(), p.clone());
                    x = i;
                }
            }
        }
        (ports, counters)
    }
    let (p1, c1) = collect(interface1);
    let (p2, c2) = collect(interface2);
    // `monadic_fold2` visits the keys in increasing order
    fn fold2<V: Clone>(
        parameters: &Parameters,
        mut error: Errors,
        m1: &BTreeMap<String, V>,
        m2: &BTreeMap<String, V>,
        join: &dyn Fn(&Parameters, Errors, &V, &V) -> (Errors, V),
    ) -> (Errors, BTreeMap<String, V>) {
        let mut out = BTreeMap::new();
        let keys: std::collections::BTreeSet<&String> = m1.keys().chain(m2.keys()).collect();
        for k in keys {
            let v = match (m1.get(k), m2.get(k)) {
                (Some(a), Some(b)) => {
                    let (e, v) = join(parameters, error, a, b);
                    error = e;
                    v
                }
                (Some(a), None) | (None, Some(a)) => a.clone(),
                (None, None) => continue,
            };
            out.insert(k.clone(), v);
        }
        (error, out)
    }
    let (error, p3) = fold2(parameters, error, &p1, &p2, &join_port);
    let (error, c3) = fold2(parameters, error, &c1, &c2, &join_counter);
    // list_ports = rev_map Port (bindings p3); then counters consed in
    // increasing order on top
    let mut list: Vec<InterfaceElt> = p3.into_values().rev().map(InterfaceElt::Port).collect();
    // `list` is head first: prepend each counter
    for c in c3.into_values() {
        list.insert(0, InterfaceElt::CounterP(c));
    }
    (error, rev_interface_of_list(list))
}

/// `join_agent`
pub fn join_agent(
    parameters: &Parameters,
    error: Errors,
    agent1: &Agent,
    agent2: &Agent,
) -> (Errors, Agent) {
    if agent1.agent_name == agent2.agent_name {
        let (error, interface) =
            join_interface(parameters, error, &agent1.ag_intf, &agent2.ag_intf);
        (
            error,
            Agent {
                ag_intf: interface,
                ..agent1.clone()
            },
        )
    } else {
        let message = format!("{}{}", agent1.agent_name, agent2.agent_name);
        warn(
            parameters,
            error,
            (FILE, 511),
            &message,
            Exn::Exit,
            dummy_agent(),
        )
    }
}

/// `join_mixture`
pub fn join_mixture(
    parameters: &Parameters,
    error: Errors,
    mixture1: &Mixture,
    mixture2: &Mixture,
) -> (Errors, Mixture) {
    use Mixture::*;
    match (mixture1, mixture2) {
        (EmptyMix, _) => (error, mixture2.clone()),
        (_, EmptyMix) => (error, mixture1.clone()),
        (Skip(m), Skip(m2)) => {
            let (error, m3) = join_mixture(parameters, error, m, m2);
            (error, Skip(Rc::new(m3)))
        }
        (Skip(m), Comma(ag, m2)) | (Comma(ag, m), Skip(m2)) => {
            let (error, m3) = join_mixture(parameters, error, m, m2);
            (error, Comma(ag.clone(), Rc::new(m3)))
        }
        (Skip(m), Dot(id, ag, m2)) | (Dot(id, ag, m), Skip(m2)) => {
            let (error, m3) = join_mixture(parameters, error, m, m2);
            (error, Dot(*id, ag.clone(), Rc::new(m3)))
        }
        (Skip(m), Plus(id, ag, m2)) | (Plus(id, ag, m), Skip(m2)) => {
            let (error, m3) = join_mixture(parameters, error, m, m2);
            (error, Plus(*id, ag.clone(), Rc::new(m3)))
        }
        (Comma(ag, m), Comma(ag2, m2)) => {
            let (error, ag) = join_agent(parameters, error, ag, ag2);
            let (error, m3) = join_mixture(parameters, error, m, m2);
            (error, Comma(ag, Rc::new(m3)))
        }
        (Dot(..), _) | (Plus(..), _) | (_, Dot(..)) | (_, Plus(..)) => {
            warn(parameters, error, (FILE, 536), "", Exn::Exit, EmptyMix)
        }
    }
}

/// `add_agent` (UB-80 fixed: an agent added at a `SKIP` position fills
/// the gap; upstream the recursion diverged until `Stack_overflow`)
pub fn add_agent(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    agent_name: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    use Mixture::*;
    let agent = Agent {
        agent_name: agent_name.to_string(),
        ..dummy_agent()
    };
    fn aux(
        parameters: &Parameters,
        error: Errors,
        agent: &Agent,
        k: i64,
        mixture: &Mixture,
    ) -> (Errors, Mixture) {
        match mixture {
            // UB-80: at `k = 0` the gap is filled without recursing
            // (upstream recursed with -1 first and overflowed the stack),
            // and before it the updated tail is kept (upstream returned
            // the old tail, dropping the insertion)
            Skip(m) => {
                if k == 0 {
                    (error, Comma(agent.clone(), m.clone()))
                } else {
                    let (error, m2) = aux(parameters, error, agent, k - 1, m);
                    (error, Skip(Rc::new(m2)))
                }
            }
            Comma(a, m) => {
                if k == 0 {
                    warn(
                        parameters,
                        error,
                        (FILE, 551),
                        "",
                        Exn::Exit,
                        mixture.clone(),
                    )
                } else {
                    let (error, m2) = aux(parameters, error, agent, k - 1, m);
                    (error, Comma(a.clone(), Rc::new(m2)))
                }
            }
            Dot(id, a, m) => {
                if k == 0 {
                    warn(
                        parameters,
                        error,
                        (FILE, 558),
                        "",
                        Exn::Exit,
                        mixture.clone(),
                    )
                } else {
                    let (error, m2) = aux(parameters, error, agent, k - 1, m);
                    (error, Dot(*id, a.clone(), Rc::new(m2)))
                }
            }
            Plus(id, a, m) => {
                if k == 0 {
                    warn(
                        parameters,
                        error,
                        (FILE, 565),
                        "",
                        Exn::Exit,
                        mixture.clone(),
                    )
                } else {
                    let (error, m2) = aux(parameters, error, agent, k - 1, m);
                    (error, Plus(*id, a.clone(), Rc::new(m2)))
                }
            }
            EmptyMix => {
                // `k >= 0` here (negative ids are refused at entry, UB-80)
                let mut m = Comma(agent.clone(), Rc::new(EmptyMix));
                for _ in 0..k {
                    m = Skip(Rc::new(m));
                }
                (error, m)
            }
        }
    }
    if agent_id < 0 {
        // UB-80: a negative id is a warning, as in `mod_agent_gen`
        // (upstream overflowed the stack)
        return warn(parameters, error, (FILE, 541), "", Exn::Exit, mixture.clone());
    }
    aux(parameters, error, &agent, agent_id, mixture)
}

/// `mod_agent_gen`
pub fn mod_agent_gen(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    f: &mut dyn FnMut(&Parameters, Errors, &Agent) -> (Errors, Agent),
    mixture: &Mixture,
) -> (Errors, Mixture) {
    use Mixture::*;
    fn aux(
        parameters: &Parameters,
        error: Errors,
        f: &mut dyn FnMut(&Parameters, Errors, &Agent) -> (Errors, Agent),
        k: i64,
        mixture: &Mixture,
    ) -> (Errors, Mixture) {
        match mixture {
            Skip(m) => {
                if k == 0 {
                    warn(
                        parameters,
                        error,
                        (FILE, 589),
                        "",
                        Exn::Exit,
                        mixture.clone(),
                    )
                } else {
                    let (error, m2) = aux(parameters, error, f, k - 1, m);
                    (error, Skip(Rc::new(m2)))
                }
            }
            Comma(a, m) => {
                if k == 0 {
                    let (error, a) = f(parameters, error, a);
                    (error, Comma(a, m.clone()))
                } else {
                    let (error, m2) = aux(parameters, error, f, k - 1, m);
                    (error, Comma(a.clone(), Rc::new(m2)))
                }
            }
            Dot(id, a, m) => {
                if k == 0 {
                    let (error, a) = f(parameters, error, a);
                    (error, Dot(*id, a, m.clone()))
                } else {
                    let (error, m2) = aux(parameters, error, f, k - 1, m);
                    (error, Dot(*id, a.clone(), Rc::new(m2)))
                }
            }
            Plus(id, a, m) => {
                if k == 0 {
                    let (error, a) = f(parameters, error, a);
                    (error, Plus(*id, a, m.clone()))
                } else {
                    let (error, m2) = aux(parameters, error, f, k - 1, m);
                    (error, Plus(*id, a.clone(), Rc::new(m2)))
                }
            }
            EmptyMix => warn(
                parameters,
                error,
                (FILE, 618),
                "",
                Exn::Exit,
                mixture.clone(),
            ),
        }
    }
    aux(parameters, error, f, agent_id, mixture)
}

/// `has_site_condition`
pub fn has_site_condition(
    condition: &dyn Fn(&Port) -> bool,
    interface: &Interface<Counter>,
) -> bool {
    let mut x = interface;
    loop {
        match x {
            Interface::EmptyIntf => return false,
            Interface::CounterSep(_, i) => x = i,
            Interface::PortSep(p, i) => {
                if condition(p) {
                    return true;
                }
                x = i
            }
        }
    }
}

/// `has_site`
pub fn has_site(x: &str, interface: &Interface<Counter>) -> bool {
    has_site_condition(&|p| p.port_name == x, interface)
}

/// `has_free_site`
pub fn has_free_site(x: &str, interface: &Interface<Counter>) -> bool {
    has_site_condition(
        &|p| p.port_name == x && p.port_free != Some(false),
        interface,
    )
}

/// `has_bound_site`
pub fn has_bound_site(x: &str, interface: &Interface<Counter>) -> bool {
    has_site_condition(
        &|p| p.port_name == x && p.port_free == Some(false),
        interface,
    )
}

/// `has_counter` (UB-81 fixed: upstream, after a port, it looked for a
/// *site* named `x` in the rest of the interface)
pub fn has_counter(x: &str, interface: &Interface<Counter>) -> bool {
    match interface {
        Interface::EmptyIntf => false,
        // UB-81: keep looking for a counter (upstream looked for a site)
        Interface::PortSep(_, intf) => has_counter(x, intf),
        Interface::CounterSep(c, intf) => c.counter_name == x || has_counter(x, intf),
    }
}

/// `add_site`
pub fn add_site(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    mod_agent_gen(
        parameters,
        error,
        agent_id,
        &mut |_parameters, error, agent| {
            if has_site(site_name, &agent.ag_intf) {
                (error, agent.clone())
            } else {
                let port = Port {
                    port_name: site_name.to_string(),
                    port_link: Link::LnkAny(Loc::dummy()),
                    port_int: Vec::new(),
                    port_free: None,
                };
                let interface = Interface::PortSep(port, Rc::new(agent.ag_intf.clone()));
                (
                    error,
                    Agent {
                        ag_intf: interface,
                        ..agent.clone()
                    },
                )
            }
        },
        mixture,
    )
}

/// `modify_mixture f mixture` (`f` gets the head agent, if any, and the
/// tail; returns the new head agent, if any, and the new tail)
pub fn modify_mixture(
    f: &mut dyn FnMut(Option<&Agent>, &Mixture) -> (Option<Agent>, Mixture),
    mixture: &Mixture,
) -> Mixture {
    use Mixture::*;
    match mixture {
        Skip(m) => {
            let (_, m2) = f(None, m);
            Skip(Rc::new(m2))
        }
        Comma(agent, m) => {
            let (a, m2) = f(Some(agent), m);
            Comma(a.unwrap_or_else(|| agent.clone()), Rc::new(m2))
        }
        Dot(id, agent, m) => {
            let (a, m2) = f(Some(agent), m);
            Dot(*id, a.unwrap_or_else(|| agent.clone()), Rc::new(m2))
        }
        Plus(id, agent, m) => {
            let (a, m2) = f(Some(agent), m);
            Plus(*id, a.unwrap_or_else(|| agent.clone()), Rc::new(m2))
        }
        EmptyMix => EmptyMix,
    }
}

/// `add_counter`
pub fn add_counter(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    counter_name: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    mod_agent_gen(
        parameters,
        error,
        agent_id,
        &mut |_parameters, error, agent| {
            if has_counter(counter_name, &agent.ag_intf) {
                (error, agent.clone())
            } else {
                let counter = Counter {
                    counter_name: counter_name.to_string(),
                    counter_test: None,
                    counter_delta: None,
                };
                let interface = Interface::CounterSep(counter, Rc::new(agent.ag_intf.clone()));
                (
                    error,
                    Agent {
                        ag_intf: interface,
                        ..agent.clone()
                    },
                )
            }
        },
        mixture,
    )
}

/// `mod_site_gen`
pub fn mod_site_gen(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    f: &mut dyn FnMut(&Parameters, Errors, &Port) -> (Errors, Port),
    mixture: &Mixture,
) -> (Errors, Mixture) {
    mod_agent_gen(
        parameters,
        error,
        agent_id,
        &mut |parameters, error, agent| {
            fn aux(
                parameters: &Parameters,
                error: Errors,
                site_name: &str,
                f: &mut dyn FnMut(&Parameters, Errors, &Port) -> (Errors, Port),
                interface: &Interface<Counter>,
            ) -> (Errors, Interface<Counter>) {
                match interface {
                    Interface::EmptyIntf => (error, Interface::EmptyIntf),
                    Interface::CounterSep(c, intf) => {
                        let (error, intf) = aux(parameters, error, site_name, f, intf);
                        (error, Interface::CounterSep(c.clone(), Rc::new(intf)))
                    }
                    Interface::PortSep(port, intf) => {
                        if port.port_name == site_name {
                            let (error, port) = f(parameters, error, port);
                            (error, Interface::PortSep(port, intf.clone()))
                        } else {
                            let (error, intf) = aux(parameters, error, site_name, f, intf);
                            (error, Interface::PortSep(port.clone(), Rc::new(intf)))
                        }
                    }
                }
            }
            let (error, interface) = aux(parameters, error, site_name, f, &agent.ag_intf);
            (
                error,
                Agent {
                    ag_intf: interface,
                    ..agent.clone()
                },
            )
        },
        mixture,
    )
}

/// `add_binding_state`
pub fn add_binding_state(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    p: &dyn Fn(&Link) -> bool,
    state: &Link,
    bool_opt: Option<bool>,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    mod_site_gen(
        parameters,
        error,
        agent_id,
        site_name,
        &mut |parameters, error, port| {
            if p(&port.port_link) {
                (
                    error,
                    Port {
                        port_link: state.clone(),
                        port_free: bool_opt,
                        ..port.clone()
                    },
                )
            } else {
                warn(parameters, error, (FILE, 735), "", Exn::Exit, port.clone())
            }
        },
        mixture,
    )
}

/// `add_free`
pub fn add_free(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    add_binding_state(
        parameters,
        error,
        agent_id,
        site_name,
        &|lnk| matches!(lnk, Link::LnkMissing | Link::LnkAny(_)),
        &Link::Free,
        Some(true),
        mixture,
    )
}

/// `add_binding_type`
pub fn add_binding_type(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    agent_name2: &str,
    site_name2: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    add_binding_state(
        parameters,
        error,
        agent_id,
        site_name,
        &|lnk| matches!(lnk, Link::LnkMissing | Link::LnkSome(_) | Link::LnkAny(_)),
        &Link::LnkType(
            (agent_name2.to_string(), Loc::dummy()),
            (site_name2.to_string(), Loc::dummy()),
        ),
        Some(false),
        mixture,
    )
}

/// `add_bound`
pub fn add_bound(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    add_binding_state(
        parameters,
        error,
        agent_id,
        site_name,
        &|lnk| matches!(lnk, Link::LnkMissing | Link::LnkAny(_)),
        &Link::LnkSome(Loc::dummy()),
        Some(false),
        mixture,
    )
}

/// `add_pointer`
pub fn add_pointer(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    agent_id2: CAgentId,
    agent_name2: &str,
    site_name2: &str,
    lnk_value: CLinkValue,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    add_binding_state(
        parameters,
        error,
        agent_id,
        site_name,
        &|lnk| match lnk {
            Link::LnkMissing | Link::LnkSome(_) | Link::LnkAny(_) => true,
            Link::LnkType((a, _), (s, _)) => a == agent_name2 && s == site_name2,
            Link::Free | Link::LnkValue(..) => false,
        },
        &Link::LnkValue(
            agent_id2,
            agent_name2.to_string(),
            site_name2.to_string(),
            lnk_value,
            Loc::dummy(),
        ),
        Some(false),
        mixture,
    )
}

/// `get_agent_name ?agent_name parameters error k mixture`
pub fn get_agent_name(
    agent_name: Option<&str>,
    parameters: &Parameters,
    error: Errors,
    k: i64,
    mixture: &Mixture,
) -> (Errors, String) {
    if let Some(ag) = agent_name {
        return (error, ag.to_string());
    }
    let mut k = k;
    let mut m = mixture;
    loop {
        match m {
            Mixture::Skip(mm) => {
                if k == 0 {
                    return warn(parameters, error, (FILE, 780), "", Exn::Exit, String::new());
                }
                k -= 1;
                m = mm;
            }
            Mixture::Comma(agent, mm)
            | Mixture::Dot(_, agent, mm)
            | Mixture::Plus(_, agent, mm) => {
                if k == 0 {
                    return (error, agent.agent_name.clone());
                }
                k -= 1;
                m = mm;
            }
            Mixture::EmptyMix => {
                return warn(parameters, error, (FILE, 789), "", Exn::Exit, String::new())
            }
        }
    }
}

/// `add_link parameters error agent_id ?agent_name site_name agent_id'
/// ?agent_name' site_name' lnk_value mixture`
pub fn add_link(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    agent_name: Option<&str>,
    site_name: &str,
    agent_id2: CAgentId,
    agent_name2: Option<&str>,
    site_name2: &str,
    lnk_value: CLinkValue,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    let (error, agent_name) = get_agent_name(agent_name, parameters, error, agent_id, mixture);
    let (error, agent_name2) = get_agent_name(agent_name2, parameters, error, agent_id2, mixture);
    let (error, mixture) = add_pointer(
        parameters,
        error,
        agent_id,
        site_name,
        agent_id2,
        &agent_name2,
        site_name2,
        lnk_value,
        mixture,
    );
    add_pointer(
        parameters,
        error,
        agent_id2,
        site_name2,
        agent_id,
        &agent_name,
        site_name,
        lnk_value,
        &mixture,
    )
}

/// `add_internal_state`
pub fn add_internal_state(
    parameters: &Parameters,
    error: Errors,
    agent_id: CAgentId,
    site_name: &str,
    state: &str,
    mixture: &Mixture,
) -> (Errors, Mixture) {
    mod_site_gen(
        parameters,
        error,
        agent_id,
        site_name,
        &mut |parameters, error, port| {
            if port.port_int.is_empty() {
                (
                    error,
                    Port {
                        port_int: vec![Some(state.to_string())],
                        ..port.clone()
                    },
                )
            } else {
                warn(parameters, error, (FILE, 817), "", Exn::Exit, port.clone())
            }
        },
        mixture,
    )
}

// compare / successor helpers (all `compare` / `succ` / `pred` on ints)

/// `compare_state_index_option_min`
pub fn compare_state_index_option_min(a: Option<CState>, b: Option<CState>) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (None, None) => Equal,
        (None, _) => Less,
        (_, None) => Greater,
        (Some(a), Some(b)) => a.cmp(&b),
    }
}

/// `compare_state_index_option_max`
pub fn compare_state_index_option_max(a: Option<CState>, b: Option<CState>) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    match (a, b) {
        (None, None) => Equal,
        (None, _) => Greater,
        (_, None) => Less,
        (Some(a), Some(b)) => a.cmp(&b),
    }
}

/// `to_site_list`
pub fn to_site_list(site_or_guard_list: &[CSiteOrGuardP]) -> Vec<CSiteName> {
    site_or_guard_list
        .iter()
        .filter_map(|x| match x {
            CSiteOrGuardP::Site(s) => Some(*s),
            CSiteOrGuardP::GuardP(_) => None,
        })
        .collect()
}

/// `array_of_list_rule_id create set parameters error list`
pub fn array_of_list_rule_id<T, A>(
    create: &dyn Fn(&Parameters, Errors, i64) -> (Errors, T),
    set: &dyn Fn(&Parameters, Errors, CRuleId, A, T) -> (Errors, T),
    parameters: &Parameters,
    error: Errors,
    list: Vec<A>,
) -> (Errors, T) {
    let n = list.len() as i64;
    let mut a = create(parameters, error, n);
    for (k, t) in list.into_iter().enumerate() {
        a = set(parameters, a.0, k as i64, t, a.1);
    }
    a
}

// The `*_map_and_set` modules: `kappa_ds` maps and sets keyed by the
// OCaml key types (use the functions of `kappa_toolset::map_wrapper`).

/// `pp_print_site_or_guard_p`
pub fn string_of_site_or_guard_p_debug(site: CSiteOrGuardP) -> String {
    match site {
        CSiteOrGuardP::Site(s) => format!("Site {s}"),
        CSiteOrGuardP::GuardP(g) => format!("Guard_p {g}"),
    }
}

pub type SiteOrGuardMap<V> = kappa_ds::map::Map<CSiteOrGuardP, V>;
pub type SiteOrGuardSet = kappa_ds::set::Set<CSiteOrGuardP>;
pub type GuardPMap<V> = kappa_ds::map::Map<CGuardParameter, V>;
pub type GuardPSet = kappa_ds::set::Set<CGuardParameter>;
pub type MvbduVarMap<V> = kappa_ds::map::Map<CMvbduVar, V>;
pub type MvbduVarSet = kappa_ds::set::Set<CMvbduVar>;
/// `Agent_map_and_set` (keys `c_agent_name`)
pub type AgentMap<V> = kappa_ds::map::Map<CAgentName, V>;
pub type AgentSet = kappa_ds::set::Set<CAgentName>;
/// `Agent_id_map_and_set`
pub type AgentIdMap<V> = kappa_ds::map::Map<CAgentId, V>;
pub type AgentIdSet = kappa_ds::set::Set<CAgentId>;
/// `Lnk_id_map_and_set`
pub type LnkIdMap<V> = kappa_ds::map::Map<CLinkValue, V>;
pub type LnkIdSet = kappa_ds::set::Set<CLinkValue>;
/// `Rule_map_and_set`
pub type RuleMap<V> = kappa_ds::map::Map<CRuleId, V>;
pub type RuleSet = kappa_ds::set::Set<CRuleId>;
/// `State_map_and_set`
pub type StateMap<V> = kappa_ds::map::Map<CState, V>;
pub type StateSet = kappa_ds::set::Set<CState>;
/// `AgentRule_map_and_set` (`c_agent_name * c_rule_id`)
pub type AgentRuleMap<V> = kappa_ds::map::Map<(CAgentName, CRuleId), V>;
pub type AgentRuleSet = kappa_ds::set::Set<(CAgentName, CRuleId)>;
/// `RuleAgent_map_and_set` (`c_rule_id * c_agent_id`)
pub type RuleAgentMap<V> = kappa_ds::map::Map<(CRuleId, CAgentId), V>;
pub type RuleAgentSet = kappa_ds::set::Set<(CRuleId, CAgentId)>;
/// `SiteState_map_and_set`
pub type SiteStateMap<V> = kappa_ds::map::Map<(CSiteName, CState), V>;
pub type SiteStateSet = kappa_ds::set::Set<(CSiteName, CState)>;
/// `AgentSiteState_map_and_set`
pub type AgentSiteStateMap<V> = kappa_ds::map::Map<(CAgentName, CSiteName, CState), V>;
pub type AgentSiteStateSet = kappa_ds::set::Set<(CAgentName, CSiteName, CState)>;
/// `AgentSite_map_and_set`
pub type AgentSiteMap<V> = kappa_ds::map::Map<(CAgentName, CSiteName), V>;
pub type AgentSiteSet = kappa_ds::set::Set<(CAgentName, CSiteName)>;
/// `AgentSiteOrGuard_map_and_set`
pub type AgentSiteOrGuardMap<V> = kappa_ds::map::Map<(CAgentName, CSiteOrGuardP), V>;
pub type AgentSiteOrGuardSet = kappa_ds::set::Set<(CAgentName, CSiteOrGuardP)>;
/// `Agents_map_and_set` (`c_agent_id * c_agent_name`)
pub type AgentsMap<V> = kappa_ds::map::Map<(CAgentId, CAgentName), V>;
pub type AgentsSet = kappa_ds::set::Set<(CAgentId, CAgentName)>;
/// `AgentsSite_map_and_set` (`c_agent_id * c_agent_name * c_site_name`)
pub type AgentsSiteMap<V> = kappa_ds::map::Map<(CAgentId, CAgentName, CSiteName), V>;
pub type AgentsSiteSet = kappa_ds::set::Set<(CAgentId, CAgentName, CSiteName)>;
/// `AgentsSiteState_map_and_set`
pub type AgentsSiteStateMap<V> = kappa_ds::map::Map<(CAgentId, CAgentName, CSiteName, CState), V>;
pub type AgentsSiteStateSet = kappa_ds::set::Set<(CAgentId, CAgentName, CSiteName, CState)>;
/// `pair_of_states`
pub type PairOfStates = (Option<CState>, Option<CState>);
/// `AgentsSitePState_map_and_set`
pub type AgentsSitePStateMap<V> =
    kappa_ds::map::Map<(CAgentId, CAgentName, CSiteName, PairOfStates), V>;
pub type AgentsSitePStateSet = kappa_ds::set::Set<(CAgentId, CAgentName, CSiteName, PairOfStates)>;
/// `PairAgentSite_map_and_set`
pub type PairAgentSiteMap<V> =
    kappa_ds::map::Map<((CAgentName, CSiteName), (CAgentName, CSiteName)), V>;
pub type PairAgentSiteSet = kappa_ds::set::Set<((CAgentName, CSiteName), (CAgentName, CSiteName))>;
type AgentsSiteStateKey = (CAgentId, CAgentName, CSiteName, CState);
/// `PairAgentsSiteState_map_and_set`
pub type PairAgentsSiteStateMap<V> =
    kappa_ds::map::Map<(AgentsSiteStateKey, AgentsSiteStateKey), V>;
pub type PairAgentsSiteStateSet = kappa_ds::set::Set<(AgentsSiteStateKey, AgentsSiteStateKey)>;
/// `PairAgentSiteState_map_and_set`
pub type PairAgentSiteStateMap<V> = kappa_ds::map::Map<
    (
        (CAgentName, CSiteName, CState),
        (CAgentName, CSiteName, CState),
    ),
    V,
>;
pub type PairAgentSiteStateSet = kappa_ds::set::Set<(
    (CAgentName, CSiteName, CState),
    (CAgentName, CSiteName, CState),
)>;
type AgentSitesStateKey = (CAgentName, CSiteName, CSiteName, CState);
/// `PairAgentSitesState_map_and_set`
pub type PairAgentSitesStateMap<V> =
    kappa_ds::map::Map<(AgentSitesStateKey, AgentSitesStateKey), V>;
pub type PairAgentSitesStateSet = kappa_ds::set::Set<(AgentSitesStateKey, AgentSitesStateKey)>;

/// `side_effects` (Phase 8c, reachability)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SideEffects {
    pub not_seen_yet: AgentsSiteStateMap<(CAgentName, CSiteName, CState)>,
    pub seen: AgentSiteStateSet,
}

/// `empty_side_effects`
pub fn empty_side_effects() -> SideEffects {
    SideEffects::default()
}

/// `Views_bdu = Mvbdu_wrapper.Mvbdu` (Phase 8c: `views_bdu::mvbdu_and
/// parameters handler error a b`, ...)
pub use kappa_mvbdu::mvbdu_wrapper::mvbdu as views_bdu;
/// `Views_intbdu = Mvbdu_wrapper.Internalize (Views_bdu)`
pub use kappa_mvbdu::mvbdu_wrapper::ViewsIntbdu;

// ---- Phase 8c: the mvbdu helpers of the tail of ckappa_sig.ml ----

type BduHandler = kappa_mvbdu::boolean_mvbdu::Handler;
type BduR<T> = (Errors, BduHandler, T);
use kappa_mvbdu::mvbdu_sig::Mvbdu;

/// `mvbdu_or_for_guards parameters handler_bdu error mvbdu1 mvbdu2 bdu_restriction`
pub fn mvbdu_or_for_guards(
    parameters: &Parameters,
    handler_bdu: BduHandler,
    error: Errors,
    mvbdu1: &Mvbdu,
    mvbdu2: &Mvbdu,
    bdu_restriction: &Mvbdu,
) -> BduR<Mvbdu> {
    let (error, handler_bdu, or_bdu) = views_bdu::mvbdu_or(parameters, handler_bdu, error, mvbdu1, mvbdu2);
    views_bdu::mvbdu_and(parameters, handler_bdu, error, &or_bdu, bdu_restriction)
}

/// `mvbdu_and_for_guards parameters handler_bdu error mvbdu1 mvbdu2`
pub fn mvbdu_and_for_guards(
    parameters: &Parameters,
    handler_bdu: BduHandler,
    error: Errors,
    mvbdu1: &Mvbdu,
    mvbdu2: &Mvbdu,
) -> BduR<Mvbdu> {
    views_bdu::mvbdu_and(parameters, handler_bdu, error, mvbdu1, mvbdu2)
}

/// `mvbdu_not_for_guards parameters handler_bdu error mvbdu bdu_restriction`
pub fn mvbdu_not_for_guards(
    parameters: &Parameters,
    handler_bdu: BduHandler,
    error: Errors,
    mvbdu: &Mvbdu,
    bdu_restriction: &Mvbdu,
) -> BduR<Mvbdu> {
    let (error, handler_bdu, not_bdu) = views_bdu::mvbdu_not(parameters, handler_bdu, error, mvbdu);
    views_bdu::mvbdu_and(parameters, handler_bdu, error, &not_bdu, bdu_restriction)
}

/// `mvbdu_is_true_for_guards parameters handler_bdu error mvbdu bdu_restriction`
pub fn mvbdu_is_true_for_guards(
    parameters: &Parameters,
    handler_bdu: BduHandler,
    error: Errors,
    mvbdu: &Mvbdu,
    bdu_restriction: &Mvbdu,
) -> BduR<bool> {
    let (error, handler_bdu, inter_mvbdu) = views_bdu::mvbdu_and(parameters, handler_bdu, error, mvbdu, bdu_restriction);
    let b = views_bdu::equal(&inter_mvbdu, bdu_restriction);
    (error, handler_bdu, b)
}

/// `mvbdu_is_false_for_guards parameters handler_bdu error mvbdu`
pub fn mvbdu_is_false_for_guards(parameters: &Parameters, handler_bdu: BduHandler, error: Errors, mvbdu: &Mvbdu) -> BduR<bool> {
    let (error, handler_bdu, mvbdu_false) = views_bdu::mvbdu_false(parameters, handler_bdu, error);
    let b = views_bdu::equal(mvbdu, &mvbdu_false);
    (error, handler_bdu, b)
}

/// `guard_to_bdu parameters error handler_bdu guard bdu_restriction nsites`
pub fn guard_to_bdu(
    parameters: &Parameters,
    error: Errors,
    handler_bdu: BduHandler,
    guard: &kappa_terms::lkappa::Guard<CGuardParameter>,
    bdu_restriction: &Mvbdu,
    nsites: CSiteName,
) -> BduR<Mvbdu> {
    use kappa_ds::logical_formulae::Formula;
    fn aux(
        parameters: &Parameters,
        bdu_restriction: &Mvbdu,
        nsites: CSiteName,
        error: Errors,
        handler_bdu: BduHandler,
        guard: &kappa_terms::lkappa::Guard<CGuardParameter>,
    ) -> BduR<Mvbdu> {
        let rec = |error, handler_bdu, g| aux(parameters, bdu_restriction, nsites, error, handler_bdu, g);
        match guard {
            Formula::True => views_bdu::mvbdu_true(parameters, handler_bdu, error),
            Formula::False => views_bdu::mvbdu_false(parameters, handler_bdu, error),
            Formula::P(a) => {
                let (error, handler_bdu, association_list) = views_bdu::build_association_list(
                    parameters,
                    handler_bdu,
                    error,
                    &[(mvbdu_var_of_guard(a.0, nsites), DUMMY_STATE_INDEX_TRUE)],
                );
                views_bdu::mvbdu_of_hconsed_asso(parameters, handler_bdu, error, &association_list)
            }
            Formula::Not(g1) => {
                let (error, handler_bdu, mvbdu1) = rec(error, handler_bdu, g1);
                mvbdu_not_for_guards(parameters, handler_bdu, error, &mvbdu1, bdu_restriction)
            }
            Formula::And(g1, g2) => {
                let (error, handler_bdu, mvbdu1) = rec(error, handler_bdu, g1);
                let (error, handler_bdu, mvbdu2) = rec(error, handler_bdu, g2);
                mvbdu_and_for_guards(parameters, handler_bdu, error, &mvbdu1, &mvbdu2)
            }
            Formula::Or(g1, g2) => {
                let (error, handler_bdu, mvbdu1) = rec(error, handler_bdu, g1);
                let (error, handler_bdu, mvbdu2) = rec(error, handler_bdu, g2);
                mvbdu_or_for_guards(parameters, handler_bdu, error, &mvbdu1, &mvbdu2, bdu_restriction)
            }
            Formula::Imply(g1, g2) => {
                let (error, handler_bdu, mvbdu1) = rec(error, handler_bdu, g1);
                let (error, handler_bdu, not_mvbdu1) =
                    mvbdu_not_for_guards(parameters, handler_bdu, error, &mvbdu1, bdu_restriction);
                let (error, handler_bdu, mvbdu2) = rec(error, handler_bdu, g2);
                mvbdu_or_for_guards(parameters, handler_bdu, error, &not_mvbdu1, &mvbdu2, bdu_restriction)
            }
        }
    }
    aux(parameters, bdu_restriction, nsites, error, handler_bdu, guard)
}

/// `guard_to_bdu_opt parameters error handler_bdu guard bdu_restriction nsites`
pub fn guard_to_bdu_opt(
    parameters: &Parameters,
    error: Errors,
    handler_bdu: BduHandler,
    guard: Option<&kappa_terms::lkappa::Guard<CGuardParameter>>,
    bdu_restriction: &Mvbdu,
    nsites: CSiteName,
) -> BduR<Mvbdu> {
    match guard {
        None => views_bdu::mvbdu_true(parameters, handler_bdu, error),
        Some(g) => guard_to_bdu(parameters, error, handler_bdu, g, bdu_restriction, nsites),
    }
}
