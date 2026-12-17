//! Port of core/KaSa_rep/frontend/list_tokens.ml (`List_tokens`): numbers
//! the agents, sites and states of a ckappa model (the kappa handler).

use super::cckappa_sig::KappaHandler;
use super::ckappa_sig::{
    AgentDic, AgentSig, AgentSpecification, CAgentName, CBindingState, CGuardParameter, CSiteName,
    CState, CkCompil, Counter, CounterSig, Interface, Link, Mixture, ParametricAgent, SiteDic,
    SiteList, SiteType, StateDic, StateP, DUMMY_AGENT_NAME, DUMMY_GUARD_PARAMETER, DUMMY_SITE_NAME,
    DUMMY_SITE_NAME_2, DUMMY_STATE_INDEX,
};
use super::handler;
use crate::ok;
use kappa_ds::logical_formulae::Formula;
use kappa_grammar::ast::{InitT, ModifExpr};
use kappa_logging::loggers;
use kappa_params::exception::warn;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::{
    get_called_from, get_logger, get_trace, lexical_analysis_of_tested_only_patterns, set_trace,
};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use kappa_terms::lkappa::Guard;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{
    NearlyInfImperatif, NearlyInfIntIntIntStorageImperatifImperatifImperatif,
    NearlyInfIntIntStorageImperatifImperatif, Storage,
};

pub const FILE: &str = "core/KaSa_rep/frontend/list_tokens.ml";

fn pos(line: i64) -> kappa_params::exception::Pos<'static> {
    (FILE, line)
}

pub const LOCAL_TRACE: bool = false;

/// `(error, handler)`, the `remanent` of the scans
pub type Remanent = (Errors, KappaHandler);

/// `empty_site_list`
pub fn empty_site_list() -> SiteList {
    SiteList {
        used: Vec::new(),
        declared: Vec::new(),
        creation: Vec::new(),
    }
}

/// `empty_agent_specification`
pub fn empty_agent_specification() -> AgentSpecification {
    AgentSpecification {
        binding_sites_usage: empty_site_list(),
        marked_sites_usage: empty_site_list(),
    }
}

/// `empty_handler parameters error`
pub fn empty_handler(parameters: &Parameters, error: Errors) -> Remanent {
    let (error, int_constraints) = ok(NearlyInfImperatif::create(parameters, error, 0));
    let (error, sites) = ok(NearlyInfImperatif::create(parameters, error, 0));
    let (error, agent_annotation) = ok(NearlyInfImperatif::create(parameters, error, 0));
    let (error, states_dic) = ok(NearlyInfIntIntStorageImperatifImperatif::create(
        parameters,
        error,
        (0, 0),
    ));
    let (error, dual) = ok(
        NearlyInfIntIntIntStorageImperatifImperatifImperatif::create(
            parameters,
            error,
            (0, (0, 0)),
        ),
    );
    (
        error,
        KappaHandler {
            nrules: 0,
            nvars: 0,
            nagents: DUMMY_AGENT_NAME,
            nsites: DUMMY_SITE_NAME_2,
            nguard_params: DUMMY_GUARD_PARAMETER,
            agents_dic: AgentDic::init(),
            agents_annotation: agent_annotation,
            interface_constraints: int_constraints,
            sites,
            states_dic,
            dual,
            guard_parameters_dic: Dictionary::init(),
        },
    )
}

/// `create_binding_state_dictionary parameters error`
pub fn create_binding_state_dictionary(
    parameters: &Parameters,
    error: Errors,
) -> (Errors, StateDic) {
    let dic = StateDic::init();
    let (error, output) = StateDic::allocate(
        parameters,
        error,
        &mut |_, _| DUMMY_STATE_INDEX,
        SiteType::Binding(CBindingState::CFree),
        (),
        &mut |_| (),
        &dic,
    );
    match output {
        None => (error, dic),
        Some((_, _, _, x)) => (error, x),
    }
}

/// `create_internal_state_dictionary _parameters error`
pub fn create_internal_state_dictionary(
    _parameters: &Parameters,
    error: Errors,
) -> (Errors, StateDic) {
    (error, StateDic::init())
}

/// `init_agent_declaration parameters error handler agent_id agent_string`
pub fn init_agent_declaration(
    parameters: &Parameters,
    error: Errors,
    handler: KappaHandler,
    agent_id: CAgentName,
    agent_string: &str,
) -> Remanent {
    let agent_annotation = (agent_string.to_string(), kappa_params::plist::PList::new());
    let (error, agents_annotation) = ok(NearlyInfImperatif::set(
        parameters,
        error,
        agent_id,
        agent_annotation,
        handler.agents_annotation.clone(),
    ));
    (
        error,
        KappaHandler {
            agents_annotation,
            ..handler
        },
    )
}

/// `add_agent_declaration parameters error handler agent_id pos_opt`
pub fn add_agent_declaration(
    parameters: &Parameters,
    error: Errors,
    handler: KappaHandler,
    agent_id: CAgentName,
    pos_opt: Option<&kappa_ds::loc::Loc>,
) -> Remanent {
    match pos_opt {
        None => (error, handler),
        Some(p) => {
            let (error, info_opt) = ok(NearlyInfImperatif::get(
                parameters,
                error,
                agent_id,
                &handler.agents_annotation,
            ));
            let (error, (agent_name, list)) = match info_opt {
                None => warn(
                    parameters,
                    error,
                    pos(100),
                    "",
                    Exn::Exit,
                    (String::new(), kappa_params::plist::PList::new()),
                ),
                Some(info) => (error, info),
            };
            let agent_annotation = (agent_name, list.cons(p.clone()));
            let (error, agents_annotation) = ok(NearlyInfImperatif::set(
                parameters,
                error,
                agent_id,
                agent_annotation,
                handler.agents_annotation.clone(),
            ));
            (
                error,
                KappaHandler {
                    agents_annotation,
                    ..handler
                },
            )
        }
    }
}

/// `declare_agent parameters error handler agent_string pos`
pub fn declare_agent(
    parameters: &Parameters,
    error: Errors,
    handler: KappaHandler,
    agent_string: &str,
    pos_opt: Option<&kappa_ds::loc::Loc>,
) -> (Errors, (KappaHandler, CAgentName)) {
    let (error, (b, output)) = AgentDic::allocate_bool(
        parameters,
        error,
        &mut |_, _| DUMMY_AGENT_NAME,
        agent_string.to_string(),
        (),
        &mut |_| (),
        &handler.agents_dic,
    );
    let (error, (handler, agent_name)) = match output {
        None => warn(
            parameters,
            error,
            pos(120),
            "",
            Exn::Exit,
            (handler, DUMMY_AGENT_NAME),
        ),
        Some((k, _, _, dic)) => {
            if b {
                let (error, int_constraints) = ok(NearlyInfImperatif::set(
                    parameters,
                    error,
                    k,
                    empty_agent_specification(),
                    handler.interface_constraints.clone(),
                ));
                let (error, sites) = ok(NearlyInfImperatif::set(
                    parameters,
                    error,
                    k,
                    SiteDic::init(),
                    handler.sites.clone(),
                ));
                let handler = {
                    let k2 = k + 1;
                    if k2 > handler.nagents {
                        KappaHandler {
                            nagents: k2,
                            ..handler
                        }
                    } else {
                        handler
                    }
                };
                let (error, handler) = init_agent_declaration(
                    parameters,
                    error,
                    KappaHandler {
                        agents_dic: dic,
                        interface_constraints: int_constraints,
                        sites,
                        ..handler
                    },
                    k,
                    agent_string,
                );
                (error, (handler, k))
            } else {
                (error, (handler, k))
            }
        }
    };
    let (error, handler) = add_agent_declaration(parameters, error, handler, agent_name, pos_opt);
    (error, (handler, agent_name))
}

/// `declare_guard_p parameters error handler guard_p_string`
pub fn declare_guard_p(
    parameters: &Parameters,
    error: Errors,
    handler: KappaHandler,
    guard_p_string: &str,
) -> Remanent {
    let (error, (b, output)) = Dictionary::allocate_bool(
        parameters,
        error,
        &mut |_, _| DUMMY_GUARD_PARAMETER,
        guard_p_string.to_string(),
        (),
        &mut |_| (),
        &handler.guard_parameters_dic,
    );
    match output {
        None => warn(parameters, error, pos(170), "", Exn::Exit, handler),
        Some((k, _, _, dic)) => {
            if b {
                let handler = {
                    let k2: CGuardParameter = k + 1;
                    if k2 > handler.nguard_params {
                        KappaHandler {
                            nguard_params: k2,
                            ..handler
                        }
                    } else {
                        handler
                    }
                };
                (
                    error,
                    KappaHandler {
                        guard_parameters_dic: dic,
                        ..handler
                    },
                )
            } else {
                (error, handler)
            }
        }
    }
}

/// `(agent, site, state)` triples returned by `declare_site` (last first)
pub type Declared = Vec<(CAgentName, CSiteName, CState)>;

/// `declare_site create parameters make_site make_state (error, handler) agent_name site_name list`
pub fn declare_site<T: Clone>(
    create: fn(&Parameters, Errors) -> (Errors, StateDic),
    parameters: &Parameters,
    make_site: fn(String) -> SiteType<String, String, String>,
    make_state: fn(T) -> StateP,
    (error, handler): Remanent,
    agent_name: CAgentName,
    site_name: &str,
    list: Vec<T>,
) -> (Errors, (KappaHandler, Declared, CSiteName)) {
    let site = make_site(site_name.to_string());
    let states_dic = handler.states_dic.clone();
    let (error, sites) = ok(NearlyInfImperatif::get(
        parameters,
        error,
        agent_name,
        &handler.sites,
    ));
    let sites = match sites {
        None => {
            return warn(
                parameters,
                error,
                pos(198),
                "",
                Exn::Exit,
                (handler, Vec::new(), DUMMY_SITE_NAME),
            )
        }
        Some(s) => s,
    };
    let (error, (b, output)) = SiteDic::allocate_bool(
        parameters,
        error,
        &mut |_, _| DUMMY_SITE_NAME,
        site,
        (),
        &mut |_| (),
        &sites,
    );
    let (k, sites) = match output {
        None => {
            return warn(
                parameters,
                error,
                pos(207),
                "",
                Exn::Exit,
                (handler, Vec::new(), DUMMY_SITE_NAME),
            )
        }
        Some((k, _, _, sites)) => (k, sites),
    };
    let nsites = if handler::get_nsites(&handler) == k + 1 {
        k + 2
    } else {
        handler::get_nsites(&handler)
    };
    let handler = KappaHandler { nsites, ..handler };
    let (error, (states_dic, dic_states, handler)) = if b {
        let (error, dic_states) = create(parameters, error);
        let (error, states_dic) = ok(NearlyInfIntIntStorageImperatifImperatif::set(
            parameters,
            error,
            (agent_name, k),
            dic_states.clone(),
            states_dic,
        ));
        let (error, new_sites) = ok(NearlyInfImperatif::set(
            parameters,
            error,
            agent_name,
            sites,
            handler.sites.clone(),
        ));
        (
            error,
            (
                states_dic,
                dic_states,
                KappaHandler {
                    sites: new_sites,
                    ..handler
                },
            ),
        )
    } else {
        match ok(NearlyInfIntIntStorageImperatifImperatif::get(
            parameters,
            error,
            (agent_name, k),
            &states_dic,
        )) {
            (error, None) => {
                let (error, dic) = create(parameters, error);
                warn(
                    parameters,
                    error,
                    pos(244),
                    "",
                    Exn::Exit,
                    (states_dic, dic, handler),
                )
            }
            (error, Some(_u)) => {
                let (error, dic_states) = match ok(NearlyInfIntIntStorageImperatifImperatif::get(
                    parameters,
                    error,
                    (agent_name, k),
                    &states_dic,
                )) {
                    (error, None) => {
                        let (error, dic_states) = create(parameters, error);
                        warn(parameters, error, pos(255), "", Exn::Exit, dic_states)
                    }
                    (error, Some(dic_states)) => (error, dic_states),
                };
                (error, (states_dic, dic_states, handler))
            }
        }
    };
    let mut acc: (Errors, (StateDic, Declared, bool)) = (error, (dic_states, Vec::new(), b));
    for internal in list {
        let (error, (dic_states, mut l, bool1)) = acc;
        let state = make_state(internal);
        let (error, (bool2, output)) = StateDic::allocate_bool(
            parameters,
            error,
            &mut |_, _| DUMMY_STATE_INDEX,
            state,
            (),
            &mut |_| (),
            &dic_states,
        );
        acc = match output {
            None => warn(
                parameters,
                error,
                pos(272),
                "",
                Exn::Exit,
                (dic_states, l, bool2),
            ),
            Some((state_id, _, _, dic)) => {
                l.insert(0, (agent_name, k, state_id));
                if bool2 {
                    (error, (dic, l, bool2))
                } else {
                    (error, (dic_states, l, bool1))
                }
            }
        };
    }
    let (error, (new_dic_states, l, b)) = acc;
    if b {
        let (error, states_dic) = ok(NearlyInfIntIntStorageImperatifImperatif::set(
            parameters,
            error,
            (agent_name, k),
            new_dic_states,
            states_dic,
        ));
        (
            error,
            (
                KappaHandler {
                    states_dic,
                    ..handler
                },
                l,
                k,
            ),
        )
    } else {
        (error, (handler, l, k))
    }
}

/// `declare_site_with_internal_states parameters`
pub fn declare_site_with_internal_states(
    parameters: &Parameters,
    remanent: Remanent,
    agent_name: CAgentName,
    site_name: &str,
    list: Vec<String>,
) -> (Errors, (KappaHandler, Declared, CSiteName)) {
    declare_site(
        create_internal_state_dictionary,
        parameters,
        SiteType::Internal,
        SiteType::Internal,
        remanent,
        agent_name,
        site_name,
        list,
    )
}

/// `declare_site_with_binding_states parameters`
pub fn declare_site_with_binding_states(
    parameters: &Parameters,
    remanent: Remanent,
    agent_name: CAgentName,
    site_name: &str,
    list: Vec<CBindingState>,
) -> (Errors, (KappaHandler, Declared, CSiteName)) {
    declare_site(
        create_binding_state_dictionary,
        parameters,
        SiteType::Binding,
        SiteType::Binding,
        remanent,
        agent_name,
        site_name,
        list,
    )
}

/// `declare_site_with_counter parameters (error, handler) ag site`
pub fn declare_site_with_counter(
    parameters: &Parameters,
    remanent: Remanent,
    ag: CAgentName,
    site: &str,
) -> (Errors, (KappaHandler, Declared, CSiteName)) {
    declare_site::<i64>(
        create_internal_state_dictionary,
        parameters,
        SiteType::Counter,
        SiteType::Counter,
        remanent,
        ag,
        site,
        Vec::new(),
    )
}

/// `declare_dual parameter error handler ag site state ag' site' state'`
pub fn declare_dual(
    parameter: &Parameters,
    error: Errors,
    handler: KappaHandler,
    ag: CAgentName,
    site: CSiteName,
    state: CState,
    ag2: CAgentName,
    site2: CSiteName,
    state2: CState,
) -> Remanent {
    let dual = handler.dual.clone();
    let (error, dual) = ok(NearlyInfIntIntIntStorageImperatifImperatifImperatif::set(
        parameter,
        error,
        (ag, (site, state)),
        (ag2, site2, state2),
        dual,
    ));
    let (error, dual) = ok(NearlyInfIntIntIntStorageImperatifImperatifImperatif::set(
        parameter,
        error,
        (ag2, (site2, state2)),
        (ag, site, state),
        dual,
    ));
    (error, KappaHandler { dual, ..handler })
}

/// `scan_agent ~get_counter_name parameters (error, handler) agent`
pub fn scan_agent_gen<C>(
    get_counter_name: fn(&C) -> &str,
    parameters: &Parameters,
    (error, handler): Remanent,
    agent: &ParametricAgent<C>,
) -> Remanent {
    let (mut error, (mut handler, ag_id)) = declare_agent(
        parameters,
        error,
        handler,
        &agent.agent_name,
        Some(&agent.agent_name_pos),
    );
    let mut interface = &agent.ag_intf;
    loop {
        match interface {
            Interface::EmptyIntf => return (error, handler),
            Interface::CounterSep(counter, rest) => {
                let (e, (h, _, _c)) = declare_site_with_counter(
                    parameters,
                    (error, handler),
                    ag_id,
                    get_counter_name(counter),
                );
                error = e;
                handler = h;
                interface = rest;
            }
            Interface::PortSep(port, rest) => {
                let site_name = &port.port_name;
                let (e, h) = if port.port_int.is_empty() {
                    (error, handler)
                } else {
                    let list: Vec<String> = port.port_int.iter().flatten().cloned().collect();
                    let (e, (h, _, _c)) = declare_site_with_internal_states(
                        parameters,
                        (error, handler),
                        ag_id,
                        site_name,
                        list,
                    );
                    (e, h)
                };
                let (e, h) = match &port.port_link {
                    Link::LnkMissing | Link::Free | Link::LnkAny(_) => (e, h),
                    Link::LnkValue(_, agent2, site2, _, _)
                    | Link::LnkType((agent2, _), (site2, _)) => {
                        let (e, (h, ag_id2)) = declare_agent(parameters, e, h, agent2, None);
                        let (e, (h, _, _site_id)) = declare_site_with_binding_states(
                            parameters,
                            (e, h),
                            ag_id,
                            site_name,
                            Vec::new(),
                        );
                        let (e, (h, _, site_id2)) = declare_site_with_binding_states(
                            parameters,
                            (e, h),
                            ag_id2,
                            site2,
                            Vec::new(),
                        );
                        let (e, (h, l1, site_id)) = declare_site_with_binding_states(
                            parameters,
                            (e, h),
                            ag_id,
                            site_name,
                            vec![CBindingState::CLnkType(ag_id2, site_id2)],
                        );
                        let (e, (h, l2, _site_id2)) = declare_site_with_binding_states(
                            parameters,
                            (e, h),
                            ag_id2,
                            site2,
                            vec![CBindingState::CLnkType(ag_id, site_id)],
                        );
                        match (l1.as_slice(), l2.as_slice()) {
                            (
                                [(agent_id1, site_id1, state_id1)],
                                [(agent_id2, site_id2, state_id2)],
                            ) => declare_dual(
                                parameters, e, h, *agent_id1, *site_id1, *state_id1, *agent_id2,
                                *site_id2, *state_id2,
                            ),
                            _ => warn(parameters, e, pos(394), "", Exn::Exit, h),
                        }
                    }
                    Link::LnkSome(_) => {
                        let (e, (h, _, _site_id)) = declare_site_with_binding_states(
                            parameters,
                            (e, h),
                            ag_id,
                            site_name,
                            Vec::new(),
                        );
                        (e, h)
                    }
                };
                error = e;
                handler = h;
                interface = rest;
            }
        }
    }
}

/// `get_counter_name`
pub fn get_counter_name(c: &Counter) -> &str {
    &c.counter_name
}

/// `get_counter_name_sig`
pub fn get_counter_name_sig(c: &CounterSig) -> &str {
    &c.counter_sig_name
}

/// `scan_agent_sig`
pub fn scan_agent_sig(parameters: &Parameters, remanent: Remanent, agent: &AgentSig) -> Remanent {
    scan_agent_gen(get_counter_name_sig, parameters, remanent, agent)
}

/// `scan_agent`
pub fn scan_agent(
    parameters: &Parameters,
    remanent: Remanent,
    agent: &super::ckappa_sig::Agent,
) -> Remanent {
    scan_agent_gen(get_counter_name, parameters, remanent, agent)
}

/// `scan_mixture parameters remanent mixture`
pub fn scan_mixture(parameters: &Parameters, remanent: Remanent, mixture: &Mixture) -> Remanent {
    let mut remanent = remanent;
    let mut m = mixture;
    loop {
        match m {
            Mixture::EmptyMix => return remanent,
            Mixture::Skip(rest) => m = rest,
            Mixture::Comma(agent, rest)
            | Mixture::Dot(_, agent, rest)
            | Mixture::Plus(_, agent, rest) => {
                remanent = scan_agent(parameters, remanent, agent);
                m = rest;
            }
        }
    }
}

/// `scan_token parameters remanent _alg`
pub fn scan_token(parameters: &Parameters, remanent: Remanent) -> Remanent {
    match get_called_from(parameters) {
        CalledFrom::KaSa => {
            let (error, remanent) = remanent;
            warn(
                parameters,
                error,
                pos(428),
                "Tokens are not implemented in KaSa yet",
                Exn::Exit,
                remanent,
            )
        }
        CalledFrom::KaSim | CalledFrom::Internalised | CalledFrom::Server => remanent,
    }
}

/// `Logical_formulae.get_list_of_predicates` (sorted, without duplicates)
pub fn get_list_of_predicates(guard: &Guard<String>) -> Vec<String> {
    fn aux(g: &Guard<String>, out: &mut Vec<String>) {
        match g {
            Formula::True | Formula::False => {}
            Formula::P((id, _)) => out.push(id.clone()),
            Formula::Not(g) => aux(g, out),
            Formula::And(a, b) | Formula::Or(a, b) | Formula::Imply(a, b) => {
                aux(a, out);
                aux(b, out);
            }
        }
    }
    let mut l = Vec::new();
    aux(guard, &mut l);
    l.sort();
    l.dedup();
    l
}

/// `scan_guard parameters (error, handler) guard`
pub fn scan_guard(
    parameters: &Parameters,
    (error, handler): Remanent,
    guard: Option<&Guard<String>>,
) -> Remanent {
    match guard {
        None => (error, handler),
        Some(guard) => {
            let mut r = (error, handler);
            for guardp in get_list_of_predicates(guard) {
                r = declare_guard_p(parameters, r.0, r.1, &guardp);
            }
            r
        }
    }
}

/// The `scan_mixt` argument: [`scan_mixture`] or the identity
type ScanMixt = fn(&Parameters, Remanent, &Mixture) -> Remanent;

fn scan_nothing(_parameters: &Parameters, remanent: Remanent, _mixture: &Mixture) -> Remanent {
    remanent
}

/// `scan_initial_states parameters remanent init`
pub fn scan_initial_states(
    parameters: &Parameters,
    remanent: Remanent,
    init: &[kappa_grammar::ast::InitStatement<Mixture, Mixture, String>],
) -> Remanent {
    let mut remanent = remanent;
    for (guard, _alg, init_t) in init {
        remanent = scan_guard(parameters, remanent, guard.as_ref());
        // scan_alg: nothing
        match init_t {
            InitT::InitMix((mixture, _)) => remanent = scan_mixture(parameters, remanent, mixture),
            InitT::InitTok(tk_l) => {
                for _ in tk_l {
                    remanent = scan_token(parameters, remanent);
                }
            }
        }
    }
    remanent
}

/// `scan_declarations parameters remanent signatures`
pub fn scan_declarations(parameters: &Parameters, remanent: Remanent, l: &[AgentSig]) -> Remanent {
    let mut remanent = remanent;
    for a in l {
        remanent = scan_agent_sig(parameters, remanent, a);
    }
    remanent
}

/// `scan_perts scan_mixt parameters remanent perturbations`
fn scan_perts(
    scan_mixt: ScanMixt,
    parameters: &Parameters,
    remanent: Remanent,
    perts: &CkCompilPerts,
) -> Remanent {
    let mut remanent = remanent;
    for ((_, _, m, _), _) in perts {
        for m in m {
            match m {
                ModifExpr::Apply(_, (r, _)) => {
                    let rem = scan_mixt(parameters, remanent, &r.lhs);
                    remanent = scan_mixture(parameters, rem, &r.rhs);
                }
                ModifExpr::CflowMix(_, (m, _)) | ModifExpr::SpeciesOf(_, _, (m, _)) => {
                    remanent = scan_mixt(parameters, remanent, m);
                }
                ModifExpr::Update(..)
                | ModifExpr::Stop(_)
                | ModifExpr::Snapshot(..)
                | ModifExpr::PlotEntry
                | ModifExpr::Print(..)
                | ModifExpr::CflowLabel(..)
                | ModifExpr::DinOff(_)
                | ModifExpr::Din(..) => {}
            }
        }
    }
    remanent
}

type CkCompilPerts =
    Vec<super::ckappa_sig::Perturbation<Mixture, super::ckappa_sig::Rule<Mixture>>>;

/// `scan_rules scan_mixt parameters a b`
fn scan_rules(
    scan_mixt: ScanMixt,
    parameters: &Parameters,
    a: Remanent,
    b: &[kappa_grammar::ast::RuleDef<super::ckappa_sig::Rule<Mixture>>],
) -> Remanent {
    if get_trace(parameters) {
        loggers::fprintf(get_logger(parameters), "Scan rules!", &mut []);
        loggers::print_newline(get_logger(parameters));
    }
    let mut remanent = a;
    for (_, guard, (rule, _)) in b {
        let rem = scan_mixt(parameters, remanent, &rule.lhs);
        let rem = scan_mixture(parameters, rem, &rule.rhs);
        remanent = scan_guard(parameters, rem, guard.as_ref());
    }
    remanent
}

/// `reverse_agents_annotation parameters (error, remanent)`
pub fn reverse_agents_annotation(parameters: &Parameters, (error, remanent): Remanent) -> Remanent {
    let agents_annotation = remanent.agents_annotation.clone();
    let (error, agents_annotation) = ok(NearlyInfImperatif::fold(
        parameters,
        error,
        &mut |parameters,
              error,
              i,
              (a, l): (String, kappa_params::plist::PList<kappa_ds::loc::Loc>),
              agents_annotation| {
            let mut rev = kappa_params::plist::PList::new();
            for x in l.iter() {
                rev = rev.cons(x.clone());
            }
            NearlyInfImperatif::set(parameters, error, i, (a, rev), agents_annotation)
        },
        &agents_annotation,
        agents_annotation.clone(),
    ));
    (
        error,
        KappaHandler {
            agents_annotation,
            ..remanent
        },
    )
}

/// `scan_compil parameters error compil`
pub fn scan_compil(
    parameters: &Parameters,
    error: Errors,
    compil: &CkCompil,
) -> (Errors, KappaHandler) {
    let parameters = set_trace(parameters, LOCAL_TRACE || get_trace(parameters));
    let parameters = &parameters;
    let also_explore_tested_agents = lexical_analysis_of_tested_only_patterns(parameters);
    let scan_tested_mixture: ScanMixt = if also_explore_tested_agents {
        scan_mixture
    } else {
        scan_nothing
    };
    let remanent = empty_handler(parameters, error);
    let remanent = scan_declarations(parameters, remanent, &compil.signatures);
    let remanent = scan_initial_states(parameters, remanent, &compil.init);
    // scan_observables: nothing
    let remanent = scan_perts(
        scan_tested_mixture,
        parameters,
        remanent,
        &compil.perturbations,
    );
    let remanent = scan_rules(scan_tested_mixture, parameters, remanent, &compil.rules);
    reverse_agents_annotation(parameters, remanent)
}
