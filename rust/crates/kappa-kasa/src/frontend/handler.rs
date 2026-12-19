//! Port of core/KaSa_rep/frontend/handler.ml (`Handler`): primitives on the
//! kappa handler (names of agents, sites and states, rule and variable
//! information).
//!
//! The optional arguments `?ml_pos ?ka_pos ?message` are the explicit
//! arguments of the `*_gen` functions; the plain functions pass none.
//!
//! Left for later sub-phases (they need modules that are not ported yet):
//! * TODO-8b: `print_labels` (`Quark_type.Labels`), `print_rule_txt`,
//!   `print_var_txt`, `print_rule_dot`, `print_var_dot`,
//!   `print_rule_or_var` (`Print_ckappa` printers of the influence map),
//!   `short_node_of_flattened_id` / `refined_node_of_flattened_id` /
//!   `hide` (`Public_data` rule and var records);
//! * TODO-8c: `mvbdu_to_formula`, `mvbdu_var_to_string`,
//!   `mvbdu_to_string_formula(_option)`, `print_formula`,
//!   `print_guard_mvbdu`, `print_guard_option` (mvbdu, `Logical_formulae`
//!   printing).

use super::cckappa_sig::{Compil, KappaHandler};
use super::ckappa_sig::{
    AgentDic, CAgentName, CBindingState, CGuardParameter, CMvbduVar, CRuleId, CSiteName,
    CSiteOrGuardP, CState, Direction, Site, SiteDic, SiteType, StateDic, StateP, DUMMY_RULE_ID,
    DUMMY_SITE_NAME, DUMMY_STATE_INDEX,
};
use crate::ok;
use kappa_ds::loc::Loc;
use kappa_ds::logical_formulae::Formula;
use kappa_params::exception::{warn, warn_with_exn, Pos};
use kappa_params::exception_without_parameter::Errors;
use kappa_params::exn::Exn;
use kappa_params::remanent_parameters::get_symbols;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_terms::lkappa::Guard;
use kappa_toolset::dictionary::Dictionary;
use kappa_toolset::int_storage::{
    NearlyInfImperatif, NearlyInfIntIntIntStorageImperatifImperatifImperatif,
    NearlyInfIntIntStorageImperatifImperatif, Storage,
};
use kappa_toolset::misc_sa;

pub const FILE: &str = "core/KaSa_rep/frontend/handler.ml";

fn pos(line: i64) -> Pos<'static> {
    (FILE, line)
}

pub const LOCAL_TRACE: bool = false;

/// `nrules`
pub fn nrules(_parameter: &Parameters, _error: &Errors, handler: &KappaHandler) -> i64 {
    handler.nrules
}

/// `nvars`
pub fn nvars(_parameter: &Parameters, _error: &Errors, handler: &KappaHandler) -> i64 {
    handler.nvars
}

/// `nagents`
pub fn nagents(_parameter: &Parameters, _error: &Errors, handler: &KappaHandler) -> CAgentName {
    handler.nagents
}

/// `get_nsites`
pub fn get_nsites(handler: &KappaHandler) -> CSiteName {
    handler.nsites
}

/// `get_nr_guard_parameters`
pub fn get_nr_guard_parameters(handler: &KappaHandler) -> CGuardParameter {
    handler.nguard_params
}

/// `check_pos parameter ka_pos ml_pos message error error'`
pub fn check_pos(
    parameter: &Parameters,
    ka_pos: Option<&Loc>,
    ml_pos: Option<Pos<'_>>,
    message: &str,
    error: Errors,
    error2: Errors,
) -> Errors {
    match ml_pos {
        None => error2,
        Some(ml_pos) => {
            // Exception.check_point Exception.warn parameter ~message ?pos:ka_pos error error' ml_pos Exit
            if error.ptr_eq(&error2) {
                error
            } else {
                warn_with_exn(
                    parameter,
                    error2,
                    None,
                    ml_pos,
                    message,
                    ka_pos,
                    Exn::Exit,
                    || (),
                )
                .0
            }
        }
    }
}

/// `translate_agent ?ml_pos ?ka_pos ?message parameter error handler ag`
pub fn translate_agent_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    ag: CAgentName,
) -> (Errors, String) {
    let (error2, (a, (), ())) = misc_sa::unsome(
        AgentDic::translate(parameter, error.clone(), ag, &handler.agents_dic),
        |error| {
            warn(
                parameter,
                error,
                pos(35),
                "",
                Exn::Exit,
                (String::new(), (), ()),
            )
        },
    );
    (
        check_pos(parameter, ka_pos, ml_pos, message, error, error2),
        a,
    )
}

/// `translate_agent parameter error handler ag`
pub fn translate_agent(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    ag: CAgentName,
) -> (Errors, String) {
    translate_agent_gen(None, None, "", parameter, error, handler, ag)
}

/// `get` in the agent-indexed storage of the sites, with the default of
/// `Misc_sa.unsome ... (fun error -> warn ... (Dictionary_of_sites.init ()))`
fn site_dic_of(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    line: i64,
) -> (Errors, SiteDic) {
    misc_sa::unsome(
        ok(NearlyInfImperatif::get(
            parameter,
            error,
            agent,
            &handler.sites,
        )),
        |error| warn(parameter, error, pos(line), "", Exn::Exit, SiteDic::init()),
    )
}

fn state_dic_of(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
    line: i64,
) -> (Errors, StateDic) {
    misc_sa::unsome(
        ok(NearlyInfIntIntStorageImperatifImperatif::get(
            parameter,
            error,
            (agent, site),
            &handler.states_dic,
        )),
        |error| warn(parameter, error, pos(line), "", Exn::Exit, StateDic::init()),
    )
}

/// `translate_site ?ml_pos ?ka_pos ?message parameter error handler agent_name site`
pub fn translate_site_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
    site: CSiteName,
) -> (Errors, Site) {
    let (error2, dic) = site_dic_of(parameter, error.clone(), handler, agent_name, 45);
    let (error2, (a, (), ())) =
        misc_sa::unsome(SiteDic::translate(parameter, error2, site, &dic), |error| {
            warn(
                parameter,
                error,
                pos(52),
                "",
                Exn::Exit,
                (SiteType::Internal(String::new()), (), ()),
            )
        });
    (
        check_pos(parameter, ka_pos, ml_pos, message, error, error2),
        a,
    )
}

/// `translate_site parameter error handler agent_name site`
pub fn translate_site(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
    site: CSiteName,
) -> (Errors, Site) {
    translate_site_gen(None, None, "", parameter, error, handler, agent_name, site)
}

/// `translate_state ?ml_pos ?ka_pos ?message parameter error handler agent site state`
pub fn translate_state_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
    state: CState,
) -> (Errors, StateP) {
    let (error2, dic) = state_dic_of(parameter, error.clone(), handler, agent, site, 64);
    let (error2, (a, (), ())) = misc_sa::unsome(
        StateDic::translate(parameter, error2, state, &dic),
        |error| {
            warn(
                parameter,
                error,
                pos(71),
                "",
                Exn::Exit,
                (SiteType::Internal(String::new()), (), ()),
            )
        },
    );
    (
        check_pos(parameter, ka_pos, ml_pos, message, error, error2),
        a,
    )
}

/// `translate_state parameter error handler agent site state`
pub fn translate_state(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
    state: CState,
) -> (Errors, StateP) {
    translate_state_gen(
        None, None, "", parameter, error, handler, agent, site, state,
    )
}

/// `Public_data.string_of_binding_type ~binding_type_symbol ~agent_name ~site_name ()`
pub fn string_of_binding_type(
    binding_type_symbol: &str,
    agent_name: &str,
    site_name: &str,
) -> String {
    format!("{site_name}{binding_type_symbol}{agent_name}")
}

/// `translate_binding_type parameter error handler agent site`
pub fn translate_binding_type(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, String) {
    let (error, agent_name) = translate_agent(parameter, error, handler, agent);
    let (error, site_name) = match translate_site(parameter, error, handler, agent, site) {
        (error, SiteType::Binding(s)) => (error, s),
        (error, SiteType::Internal(s) | SiteType::Counter(s)) => {
            warn(parameter, error, pos(82), "", Exn::Exit, s)
        }
    };
    let binding_type_symbol = get_symbols(parameter).at;
    (
        error,
        string_of_binding_type(binding_type_symbol, &agent_name, &site_name),
    )
}

/// `dual ?ml_pos ?ka_pos ?message parameter error handler agent site state`
pub fn dual_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
    state: CState,
) -> (Errors, Option<(CAgentName, CSiteName, CState)>) {
    let (error2, a) = ok(
        NearlyInfIntIntIntStorageImperatifImperatifImperatif::unsafe_get(
            parameter,
            error.clone(),
            (agent, (site, state)),
            &handler.dual,
        ),
    );
    (
        check_pos(parameter, ka_pos, ml_pos, message, error, error2),
        a,
    )
}

/// `dual parameter error handler agent site state`
pub fn dual(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
    state: CState,
) -> (Errors, Option<(CAgentName, CSiteName, CState)>) {
    dual_gen(
        None, None, "", parameter, error, handler, agent, site, state,
    )
}

/// `is_binding_site ?ml_pos ?ka_pos ?message ...`
pub fn is_binding_site_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    let (error, site) = translate_site_gen(
        ml_pos, ka_pos, message, parameter, error, handler, agent, site,
    );
    (error, matches!(site, SiteType::Binding(_)))
}

/// `is_binding_site parameter error handler agent site`
pub fn is_binding_site(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    is_binding_site_gen(None, None, "", parameter, error, handler, agent, site)
}

/// `is_internal_site ?ml_pos ?ka_pos ?message ...`
pub fn is_internal_site_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    let (error, site) = translate_site_gen(
        ml_pos, ka_pos, message, parameter, error, handler, agent, site,
    );
    (error, matches!(site, SiteType::Internal(_)))
}

/// `is_internal_site parameter error handler agent site`
pub fn is_internal_site(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    is_internal_site_gen(None, None, "", parameter, error, handler, agent, site)
}

/// `is_counter ?ml_pos ?ka_pos ?message ...`
pub fn is_counter_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    let (error, site) = translate_site_gen(
        ml_pos, ka_pos, message, parameter, error, handler, agent, site,
    );
    (error, matches!(site, SiteType::Counter(_)))
}

/// `is_counter parameter error handler agent site`
pub fn is_counter(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    is_counter_gen(None, None, "", parameter, error, handler, agent, site)
}

/// `last_site_of_agent ?ml_pos ?ka_pos ?message parameters error handler agent_name`
pub fn last_site_of_agent_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
) -> (Errors, CSiteName) {
    let (error2, dic) = site_dic_of(parameters, error.clone(), handler, agent_name, 133);
    let (error2, last_entry) = SiteDic::last_entry(parameters, error2, &dic);
    (
        check_pos(parameters, ka_pos, ml_pos, message, error, error2),
        last_entry,
    )
}

/// `last_site_of_agent parameters error handler agent_name`
pub fn last_site_of_agent(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
) -> (Errors, CSiteName) {
    last_site_of_agent_gen(None, None, "", parameters, error, handler, agent_name)
}

/// `last_state_of_site ?ml_pos ?ka_pos ?message parameters error handler agent_name site_name`
pub fn last_state_of_site_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
    site_name: CSiteName,
) -> (Errors, CState) {
    let (error2, dic) = state_dic_of(
        parameters,
        error.clone(),
        handler,
        agent_name,
        site_name,
        149,
    );
    let (error2, last_entry) = StateDic::last_entry(parameters, error2, &dic);
    (
        check_pos(parameters, ka_pos, ml_pos, message, error, error2),
        last_entry,
    )
}

/// `last_state_of_site parameters error handler agent_name site_name`
pub fn last_state_of_site(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
    site_name: CSiteName,
) -> (Errors, CState) {
    last_state_of_site_gen(
        None, None, "", parameters, error, handler, agent_name, site_name,
    )
}

/// `complementary_interface ?ml_pos ?ka_pos ?message parameters error handler agent_name interface`
pub fn complementary_interface_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
    interface: &[CSiteName],
) -> (Errors, Vec<CSiteName>) {
    let (error, last_entry) = last_site_of_agent_gen(
        ml_pos, ka_pos, message, parameters, error, handler, agent_name,
    );
    let mut l = Vec::new();
    let mut k = last_entry;
    while k >= DUMMY_SITE_NAME {
        l.push(k);
        k -= 1;
    }
    l.reverse();
    (error, misc_sa::list_minus(&l, interface))
}

/// `complementary_interface parameters error handler agent_name interface`
pub fn complementary_interface(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    agent_name: CAgentName,
    interface: &[CSiteName],
) -> (Errors, Vec<CSiteName>) {
    complementary_interface_gen(
        None, None, "", parameters, error, handler, agent_name, interface,
    )
}

/// `is_reverse parameters error compiled rule_id`
pub fn is_reverse(
    parameters: &Parameters,
    error: Errors,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, bool) {
    let (error, rule) = ok(NearlyInfImperatif::get(
        parameters,
        error,
        rule_id,
        &compiled.rules,
    ));
    match rule {
        None => warn(parameters, error, pos(181), "", Exn::Exit, false),
        Some(rule) => (error, rule.e_rule_initial_direction == Direction::Reverse),
    }
}

/// `has_no_label parameters error compiled rule_id`
pub fn has_no_label(
    parameters: &Parameters,
    error: Errors,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, bool) {
    let (error, rule) = ok(NearlyInfImperatif::get(
        parameters,
        error,
        rule_id,
        &compiled.rules,
    ));
    match rule {
        None => warn(parameters, error, pos(192), "", Exn::Exit, true),
        Some(rule) => (error, rule.e_rule_label.is_none()),
    }
}

/// `string_of_guard parameters guardp kappa_handler error`
pub fn string_of_guard(
    parameters: &Parameters,
    guardp: CGuardParameter,
    kappa_handler: &KappaHandler,
    error: Errors,
) -> (Errors, String) {
    let (error, output) = Dictionary::translate(
        parameters,
        error,
        guardp,
        &kappa_handler.guard_parameters_dic,
    );
    match output {
        None => warn(parameters, error, pos(207), "", Exn::Exit, String::new()),
        Some((guard_param_name, (), ())) => (error, guard_param_name),
    }
}

/// `Public_data.rule_direction`
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum RuleDirection {
    DirectRule,
    ReverseRule,
    Variable,
    DummyRuleDirection,
    /// `Both_directions` (never built by KaSa; read back by
    /// `Public_data.json_to_direction`)
    BothDirections,
}

/// `(label, position, direction, ast, guard, id)` of `info_of_rule` / `info_of_var`
pub type Info = (
    String,
    Loc,
    RuleDirection,
    String,
    Option<Guard<String>>,
    CRuleId,
);

/// `Loc.merge b e`
pub fn loc_merge(b: &Loc, e: &Loc) -> Loc {
    if b.is_dummy() {
        e.clone()
    } else if e.is_dummy() {
        b.clone()
    } else {
        if b.file != e.file {
            kappa_params::exception::raise(Exn::Other(
                "Assert_failure(\"core/dataStructures/loc.ml\", 186, 11)".into(),
            ));
        }
        Loc {
            file: b.file.clone(),
            from: b.from,
            to: e.to,
        }
    }
}

/// `info_of_rule parameters ?with_rates ?original error compiled rule_id`
pub fn info_of_rule(
    parameters: &Parameters,
    with_rates: bool,
    original: bool,
    error: Errors,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, Info) {
    let (error, rule) = ok(NearlyInfImperatif::get(
        parameters,
        error,
        rule_id,
        &compiled.rules,
    ));
    match rule {
        None => warn(
            parameters,
            error,
            pos(221),
            "",
            Exn::Exit,
            (
                String::new(),
                Loc::dummy(),
                RuleDirection::DummyRuleDirection,
                String::new(),
                None,
                DUMMY_RULE_ID,
            ),
        ),
        Some(rule) => {
            let (label, label_annot) = match &rule.e_rule_label {
                None => (String::new(), Loc::dummy()),
                Some((l, a)) => (l.clone(), a.clone()),
            };
            let label = if label.is_empty() {
                String::new()
            } else {
                match rule.e_rule_initial_direction {
                    Direction::Direct => label,
                    Direction::Reverse => kappa_grammar::ast::flip_label(&label),
                }
            };
            let position = loc_merge(&label_annot, &rule.e_rule_rule.position);
            let direction = match rule.e_rule_initial_direction {
                Direction::Direct => RuleDirection::DirectRule,
                Direction::Reverse => RuleDirection::ReverseRule,
            };
            let r = &rule.e_rule_rule;
            let ast = match (original, with_rates) {
                (true, true) => r.original_ast.clone(),
                (true, false) => r.original_ast_no_rate.clone(),
                (false, true) => r.ast.clone(),
                (false, false) => r.ast_no_rate.clone(),
            };
            let guard = rule.e_rule_guard_string.clone();
            (error, (label, position, direction, ast, guard, rule_id))
        }
    }
}

/// `info_of_agent parameters error handler _compiled agent`
pub fn info_of_agent<C: ?Sized>(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    _compiled: &C,
    agent: CAgentName,
) -> (Errors, (String, Vec<Loc>, CAgentName)) {
    let (error, info_opt) = ok(NearlyInfImperatif::get(
        parameters,
        error,
        agent,
        &handler.agents_annotation,
    ));
    let (error, (agent_name, positions)) = match info_opt {
        None => warn(
            parameters,
            error,
            pos(272),
            "",
            Exn::Exit,
            (String::new(), kappa_params::plist::PList::new()),
        ),
        Some(x) => (error, x),
    };
    (error, (agent_name, positions.to_vec(), agent))
}

/// `info_of_var parameters error handler compiled rule_id`
pub fn info_of_var(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, Info) {
    let nrules = nrules(parameters, &error, handler);
    let var_id = rule_id - nrules;
    let (error, var) = ok(NearlyInfImperatif::get(
        parameters,
        error,
        var_id,
        &compiled.variables,
    ));
    match var {
        None => warn(
            parameters,
            error,
            pos(288),
            "",
            Exn::Exit,
            (
                format!("VAR {var_id}"),
                Loc::dummy(),
                RuleDirection::Variable,
                String::new(),
                None,
                var_id,
            ),
        ),
        Some(var) => (
            error,
            (
                var.e_id_dot.clone(),
                loc_merge(&var.e_id.1, &var.expr_loc),
                RuleDirection::Variable,
                String::new(),
                None,
                var_id,
            ),
        ),
    }
}

/// `LKappa.string_of_guard`
pub fn lkappa_string_of_guard(g: &Guard<String>) -> String {
    match g {
        Formula::True => "TRUE".into(),
        Formula::False => "FALSE".into(),
        Formula::P((i, _)) => i.clone(),
        Formula::And(a, b) => format!(
            "{} && {}",
            lkappa_string_of_guard(a),
            lkappa_string_of_guard(b)
        ),
        Formula::Or(a, b) => format!(
            "{} || {}",
            lkappa_string_of_guard(a),
            lkappa_string_of_guard(b)
        ),
        Formula::Not(a) => format!("[not] {}", lkappa_string_of_guard(a)),
        Formula::Imply(a, b) => format!(
            "{} => {}",
            lkappa_string_of_guard(a),
            lkappa_string_of_guard(b)
        ),
    }
}

/// The optional flags of `string_of_info` / `string_of_rule` / `string_of_var`
#[derive(Debug, Clone, Copy)]
pub struct InfoFlags {
    pub with_rule: bool,
    pub with_rule_name: bool,
    pub with_rule_id: bool,
    pub with_loc: bool,
    pub with_ast: bool,
}

impl Default for InfoFlags {
    fn default() -> Self {
        InfoFlags {
            with_rule: true,
            with_rule_name: true,
            with_rule_id: true,
            with_loc: true,
            with_ast: true,
        }
    }
}

/// `string_of_info ?with_rule ?with_rule_name ?with_rule_id ?with_loc ?with_ast ?kind info`
pub fn string_of_info(flags: InfoFlags, kind: &str, info: &Info) -> String {
    let (label, pos, _direction, ast, guard, id) = info;
    let label = if flags.with_rule_name {
        label.clone()
    } else {
        String::new()
    };
    let pos = if !flags.with_loc || pos.is_dummy() {
        String::new()
    } else {
        pos.to_ocaml_string()
    };
    let ast = if !flags.with_ast {
        String::new()
    } else {
        ast.clone()
    };
    let id = if !flags.with_rule_id {
        String::new()
    } else {
        id.to_string()
    };
    let prefix = if !flags.with_rule { "" } else { kind };
    let guard = if flags.with_ast {
        match guard {
            None => String::new(),
            Some(g) => format!("#[{}]", lkappa_string_of_guard(g)),
        }
    } else {
        String::new()
    };
    match (label.as_str(), pos.as_str(), ast.as_str(), id.as_str()) {
        ("", "", "", s) | ("", "", s, _) | ("", s, "", _) | (s, "", _, _) => {
            format!("{prefix}{guard}{s}")
        }
        ("", s2, s1, _) | (s1, s2, _, _) => format!("{prefix}{guard}{s1} ({s2})"),
    }
}

/// `pos_of_info`
pub fn pos_of_info(info: &Info) -> Loc {
    info.1.clone()
}

/// `string_of_rule ?with_rule ?with_rule_name ?with_rule_id ?with_loc ?with_ast parameters error compiled rule_id`
///
/// (`with_rule` only selects the kind: `string_of_info` gets its default)
pub fn string_of_rule(
    flags: InfoFlags,
    parameters: &Parameters,
    error: Errors,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, String) {
    let kind = if flags.with_rule { "rule " } else { "" };
    let (error, info) = info_of_rule(parameters, false, false, error, compiled, rule_id);
    (
        error,
        string_of_info(
            InfoFlags {
                with_rule: true,
                ..flags
            },
            kind,
            &info,
        ),
    )
}

/// `pos_of_rule parameters error _ compiled rule_id`
pub fn pos_of_rule(
    parameters: &Parameters,
    error: Errors,
    _h: &KappaHandler,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, Loc) {
    let (error, info) = info_of_rule(parameters, false, false, error, compiled, rule_id);
    (error, pos_of_info(&info))
}

/// `string_of_var ?with_rule ?with_rule_name ?with_rule_id ?with_loc ?with_ast parameters error handler compiled rule_id`
pub fn string_of_var(
    flags: InfoFlags,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, String) {
    let kind = if flags.with_rule { "var " } else { "" };
    let (error, info) = info_of_var(parameters, error, handler, compiled, rule_id);
    (
        error,
        string_of_info(
            InfoFlags {
                with_rule: true,
                ..flags
            },
            kind,
            &info,
        ),
    )
}

/// `pos_of_var parameters error handler compiled rule_id`
pub fn pos_of_var(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, Loc) {
    let (error, info) = info_of_var(parameters, error, handler, compiled, rule_id);
    (error, pos_of_info(&info))
}

/// `string_of_rule_or_var ?with_rule ... parameters error handler compiled rule_id`
pub fn string_of_rule_or_var(
    flags: InfoFlags,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    rule_id: CRuleId,
) -> (Errors, String) {
    let nrules = nrules(parameters, &error, handler);
    if rule_id < nrules {
        string_of_rule(flags, parameters, error, compiled, rule_id)
    } else {
        string_of_var(flags, parameters, error, handler, compiled, rule_id)
    }
}

/// `string_of_agent parameter error handler_kappa agent_type`
pub fn string_of_agent(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_type: CAgentName,
) -> (Errors, String) {
    let (error, output) =
        AgentDic::translate(parameter, error, agent_type, &handler_kappa.agents_dic);
    match output {
        None => warn(parameter, error, pos(455), "", Exn::Exit, String::new()),
        Some((agent_name, _, _)) => (error, agent_name),
    }
}

/// `print_site parameter ?state ?add_parentheses site`
pub fn print_site(
    parameter: &Parameters,
    state: Option<&str>,
    add_parentheses: bool,
    site: &Site,
) -> String {
    let state = match state {
        None => {
            if add_parentheses {
                Some("")
            } else {
                None
            }
        }
        Some(s) => Some(s),
    };
    let sy = get_symbols(parameter);
    match (site, state) {
        (SiteType::Counter(a), Some(state)) => {
            format!(
                "{a}{}{}{state}{}",
                sy.open_counterval, sy.counterval_symbol, sy.close_counterval
            )
        }
        (SiteType::Internal(a), Some(state)) => {
            format!(
                "{a}{}{}{state}{}",
                sy.open_internal_state, sy.internal_state_symbol, sy.close_internal_state
            )
        }
        (SiteType::Binding(a), Some(state)) => {
            format!(
                "{a}{}{}{state}{}",
                sy.open_binding_state, sy.bound, sy.close_binding_state
            )
        }
        (SiteType::Binding(a) | SiteType::Internal(a) | SiteType::Counter(a), None) => a.clone(),
    }
}

/// `print_site_contact_map site`
pub fn print_site_contact_map(site: &Site) -> String {
    match site {
        SiteType::Internal(a) | SiteType::Binding(a) | SiteType::Counter(a) => a.clone(),
    }
}

/// `print_state parameter error handler state`
pub fn print_state(
    parameter: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    state: &StateP,
) -> (Errors, String) {
    match state {
        SiteType::Internal(a) => (error, a.clone()),
        SiteType::Counter(a) => (error, a.to_string()),
        SiteType::Binding(CBindingState::CFree) => (error, get_symbols(parameter).free.to_string()),
        SiteType::Binding(CBindingState::CLnkType(a, b)) => {
            translate_binding_type(parameter, error, handler, *a, *b)
        }
    }
}

/// `print_state_fully_deciphered parameter error handler_kappa state`
pub fn print_state_fully_deciphered(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    state: &StateP,
) -> (Errors, String) {
    let sy = get_symbols(parameter);
    match state {
        SiteType::Internal(a) => (
            error,
            format!(
                "{}{}{a}{}",
                sy.open_internal_state, sy.internal_state_symbol, sy.close_internal_state
            ),
        ),
        SiteType::Counter(a) => (
            error,
            format!(
                "{}{}{a}{}",
                sy.open_counterval, sy.counterval_symbol, sy.close_counterval
            ),
        ),
        SiteType::Binding(CBindingState::CFree) => (
            error,
            format!(
                "{}{}{}",
                sy.open_binding_state, sy.free, sy.close_binding_state
            ),
        ),
        SiteType::Binding(CBindingState::CLnkType(agent_name, b)) => {
            let (error, s) =
                translate_binding_type(parameter, error, handler_kappa, *agent_name, *b);
            (
                error,
                format!("{}{s}{}", sy.open_binding_state, sy.close_binding_state),
            )
        }
    }
}

type PrintStateF = fn(&Parameters, Errors, &KappaHandler, &StateP) -> (Errors, String);

/// `string_of_state_gen print_state parameter error handler_kappa agent_name site_name state`
pub fn string_of_state_gen(
    print_state: PrintStateF,
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_name: CSiteName,
    state: CState,
) -> (Errors, String) {
    let (error, b_counter) = is_counter(parameter, error, handler_kappa, agent_name, site_name);
    if b_counter {
        print_state(parameter, error, handler_kappa, &SiteType::Counter(state))
    } else {
        let (error, state_dic) = match ok(NearlyInfIntIntStorageImperatifImperatif::get(
            parameter,
            error,
            (agent_name, site_name),
            &handler_kappa.states_dic,
        )) {
            (error, None) => warn(parameter, error, pos(556), "", Exn::Exit, StateDic::init()),
            (error, Some(i)) => (error, i),
        };
        let (error, value) = match StateDic::translate(parameter, error, state, &state_dic) {
            (error, None) => warn(
                parameter,
                error,
                pos(566),
                "",
                Exn::Exit,
                SiteType::Internal(String::new()),
            ),
            (error, Some((value, _, _))) => (error, value),
        };
        print_state(parameter, error, handler_kappa, &value)
    }
}

/// `string_of_state`
pub fn string_of_state(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_name: CSiteName,
    state: CState,
) -> (Errors, String) {
    string_of_state_gen(
        print_state,
        parameter,
        error,
        handler_kappa,
        agent_name,
        site_name,
        state,
    )
}

/// `string_of_state_fully_deciphered`
pub fn string_of_state_fully_deciphered(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_name: CSiteName,
    state: CState,
) -> (Errors, String) {
    string_of_state_gen(
        print_state_fully_deciphered,
        parameter,
        error,
        handler_kappa,
        agent_name,
        site_name,
        state,
    )
}

/// `Ckappa_sig.site_or_guard_p_of_mvbdu_var`
fn site_or_guard_p_of_mvbdu_var(a: CMvbduVar, nsites: CSiteName) -> CSiteOrGuardP {
    if a < nsites {
        CSiteOrGuardP::Site(a)
    } else {
        CSiteOrGuardP::GuardP(a - nsites)
    }
}

/// `Ckappa_sig.bool_of_state_index` (its `__POS__`: line 248 of ckappa_sig.ml)
fn bool_of_state_index(parameter: &Parameters, error: Errors, a: CState) -> (Errors, bool) {
    match a {
        0 => (error, false),
        1 => (error, true),
        _ => warn(
            parameter,
            error,
            (super::ckappa_sig::FILE, 248),
            "",
            Exn::Exit,
            false,
        ),
    }
}

/// `string_of_state_fully_deciphered_with_guard parameter error handler_kappa agent_name site_or_guard state`
pub fn string_of_state_fully_deciphered_with_guard(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_or_guard: CMvbduVar,
    state: CState,
) -> (Errors, String) {
    let nsites = get_nsites(handler_kappa);
    match site_or_guard_p_of_mvbdu_var(site_or_guard, nsites) {
        CSiteOrGuardP::Site(site_name) => string_of_state_gen(
            print_state_fully_deciphered,
            parameter,
            error,
            handler_kappa,
            agent_name,
            site_name,
            state,
        ),
        CSiteOrGuardP::GuardP(_) => {
            let (error, b) = bool_of_state_index(parameter, error, state);
            (error, b.to_string())
        }
    }
}

/// `string_of_site_aux ?ml_pos ?ka_pos ?message parameter error handler_kappa ?state agent_name site_int`
pub fn string_of_site_aux(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    state: Option<CState>,
    agent_name: CAgentName,
    site_int: CSiteName,
) -> (Errors, Site, Option<String>) {
    let (error2, site_type) = translate_site(
        parameter,
        error.clone(),
        handler_kappa,
        agent_name,
        site_int,
    );
    let (error2, state) = match state {
        None => (error2, None),
        Some(a) => {
            let (error2, s) =
                string_of_state(parameter, error2, handler_kappa, agent_name, site_int, a);
            (error2, Some(s))
        }
    };
    (
        check_pos(parameter, ka_pos, ml_pos, message, error, error2),
        site_type,
        state,
    )
}

/// `string_of_site parameter error handler_kappa ?state ?add_parentheses agent_type site_int`
pub fn string_of_site(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    state: Option<CState>,
    add_parentheses: bool,
    agent_type: CAgentName,
    site_int: CSiteName,
) -> (Errors, String) {
    let (error, site_type, state) = string_of_site_aux(
        None,
        None,
        "",
        parameter,
        error,
        handler_kappa,
        state,
        agent_type,
        site_int,
    );
    (
        error,
        print_site(parameter, state.as_deref(), add_parentheses, &site_type),
    )
}

/// `string_of_site_or_guard parameter error handler_kappa ?state ?add_parentheses agent_type site_int`
pub fn string_of_site_or_guard(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    state: Option<CState>,
    add_parentheses: bool,
    agent_type: CAgentName,
    site_int: CSiteOrGuardP,
) -> (Errors, String) {
    match site_int {
        CSiteOrGuardP::Site(s) => string_of_site(
            parameter,
            error,
            handler_kappa,
            state,
            add_parentheses,
            agent_type,
            s,
        ),
        CSiteOrGuardP::GuardP(g) => string_of_guard(parameter, g, handler_kappa, error),
    }
}

/// `string_of_site_update_views parameter error handler_kappa agent_type site_int`
pub fn string_of_site_update_views(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_type: CAgentName,
    site_int: CSiteName,
) -> (Errors, String) {
    let (error, site_type, _) = string_of_site_aux(
        None,
        None,
        "",
        parameter,
        error,
        handler_kappa,
        None,
        agent_type,
        site_int,
    );
    (error, print_site(parameter, None, true, &site_type))
}

/// `string_of_site_in_natural_language parameter error handler_kapp agent_type site_int`
pub fn string_of_site_in_natural_language(
    parameter: &Parameters,
    error: Errors,
    handler_kapp: &KappaHandler,
    agent_type: CAgentName,
    site_int: CSiteName,
) -> (Errors, String) {
    let (error, site_type, _) = string_of_site_aux(
        None,
        None,
        "",
        parameter,
        error,
        handler_kapp,
        None,
        agent_type,
        site_int,
    );
    match site_type {
        SiteType::Internal(x) => (error, format!("the internal state of site {x}")),
        SiteType::Binding(x) => (error, format!("the binding state of site {x}")),
        SiteType::Counter(x) => (error, format!("the value of counter {x}")),
    }
}

/// `string_of_site_or_guard_in_natural_language parameter error handler_kapp agent_type site_or_guard_int`
pub fn string_of_site_or_guard_in_natural_language(
    parameter: &Parameters,
    error: Errors,
    handler_kapp: &KappaHandler,
    agent_type: CAgentName,
    site_or_guard_int: CMvbduVar,
) -> (Errors, String) {
    let nsites = get_nsites(handler_kapp);
    match site_or_guard_p_of_mvbdu_var(site_or_guard_int, nsites) {
        CSiteOrGuardP::Site(site_int) => {
            string_of_site_in_natural_language(parameter, error, handler_kapp, agent_type, site_int)
        }
        CSiteOrGuardP::GuardP(guardp) => {
            let (error, string) = string_of_guard(parameter, guardp, handler_kapp, error);
            (error, format!("the value of the guard parameter {string}"))
        }
    }
}

/// `string_of_site_in_file_name parameter error handler_kapp agent_type site_int`
pub fn string_of_site_in_file_name(
    parameter: &Parameters,
    error: Errors,
    handler_kapp: &KappaHandler,
    agent_type: CAgentName,
    site_int: CSiteName,
) -> (Errors, String) {
    let (error, site_type, _) = string_of_site_aux(
        None,
        None,
        "",
        parameter,
        error,
        handler_kapp,
        None,
        agent_type,
        site_int,
    );
    match site_type {
        SiteType::Internal(x) => (error, format!("{x}_")),
        SiteType::Binding(x) => (error, format!("{x}^")),
        SiteType::Counter(x) => (error, format!("{x}=")),
    }
}

/// `string_of_site_contact_map ?ml_pos ?ka_pos ?message parameter error handler_kappa agent_name site_int`
pub fn string_of_site_contact_map_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_int: CSiteName,
) -> (Errors, String) {
    let (error, site_type, _) = string_of_site_aux(
        ml_pos,
        ka_pos,
        message,
        parameter,
        error,
        handler_kappa,
        None,
        agent_name,
        site_int,
    );
    (error, print_site_contact_map(&site_type))
}

/// `string_of_site_contact_map parameter error handler_kappa agent_name site_int`
pub fn string_of_site_contact_map(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_int: CSiteName,
) -> (Errors, String) {
    string_of_site_contact_map_gen(
        None,
        None,
        "",
        parameter,
        error,
        handler_kappa,
        agent_name,
        site_int,
    )
}

/// `string_of_site_or_guard_contact_map ?ml_pos ?ka_pos ?message parameter error handler_kappa agent_name site_or_guard_int`
pub fn string_of_site_or_guard_contact_map_gen(
    ml_pos: Option<Pos<'_>>,
    ka_pos: Option<&Loc>,
    message: &str,
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_name: CAgentName,
    site_or_guard_int: CMvbduVar,
) -> (Errors, String) {
    let nsites = get_nsites(handler_kappa);
    match site_or_guard_p_of_mvbdu_var(site_or_guard_int, nsites) {
        CSiteOrGuardP::Site(s) => string_of_site_contact_map_gen(
            ml_pos,
            ka_pos,
            message,
            parameter,
            error,
            handler_kappa,
            agent_name,
            s,
        ),
        CSiteOrGuardP::GuardP(g) => string_of_guard(parameter, g, handler_kappa, error),
    }
}

/// `print_labels parameters error handler couple` (the errors of the dump
/// are dropped, as in OCaml)
pub fn print_labels(
    parameters: &Parameters,
    error: Errors,
    _handler: &KappaHandler,
    couple: &super::influence_labels::LabelSetCouple,
) -> Errors {
    let _ = super::influence_labels::dump_couple(parameters, error.clone(), couple);
    error
}

/// `get_label_of_rule_txt _parameters error rule`
pub fn get_label_of_rule_txt(
    _parameters: &Parameters,
    error: Errors,
    rule: &super::cckappa_sig::EnrichedRule,
) -> (Errors, Option<(String, Loc)>) {
    (error, rule.e_rule_label.clone())
}

/// `get_label_of_rule_dot _parameters error rule`
pub fn get_label_of_rule_dot(
    _parameters: &Parameters,
    error: Errors,
    rule: &super::cckappa_sig::EnrichedRule,
) -> (Errors, Option<(String, Loc)>) {
    (error, rule.e_rule_label_dot.clone())
}

/// `get_label_of_var_txt _parameters error rule`
pub fn get_label_of_var_txt(
    _parameters: &Parameters,
    error: Errors,
    rule: &super::cckappa_sig::EnrichedVariable,
) -> (Errors, String) {
    (error, rule.e_id.0.clone())
}

/// `get_label_of_var_dot _parameters error rule`
pub fn get_label_of_var_dot(
    _parameters: &Parameters,
    error: Errors,
    rule: &super::cckappa_sig::EnrichedVariable,
) -> (Errors, String) {
    (error, rule.e_id_dot.clone())
}

/// `has_a_binding_state parameter error kappa_handler agent_type site`
pub fn has_a_binding_state(
    parameter: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    agent_type: CAgentName,
    site: CSiteName,
) -> (Errors, bool) {
    let (error, site) = translate_site(parameter, error, kappa_handler, agent_type, site);
    match site {
        SiteType::Internal(s) | SiteType::Counter(s) => {
            let new_site = SiteType::Binding(s);
            let (error, dic_opt) = ok(NearlyInfImperatif::get(
                parameter,
                error,
                agent_type,
                &kappa_handler.sites,
            ));
            match dic_opt {
                None => warn(parameter, error, pos(890), "", Exn::Exit, false),
                Some(dic) => SiteDic::member(parameter, error, &new_site, &dic),
            }
        }
        SiteType::Binding(_) => warn(parameter, error, pos(893), "", Exn::Exit, false),
    }
}

/// `id_of_binding_type parameter error handler_kappa agent_type site agent_type' site'`
pub fn id_of_binding_type(
    parameter: &Parameters,
    error: Errors,
    handler_kappa: &KappaHandler,
    agent_type: CAgentName,
    site: CSiteName,
    agent_type2: CAgentName,
    site2: CSiteName,
) -> (Errors, CState) {
    let state = CBindingState::CLnkType(agent_type2, site2);
    let (error, state_dic) = ok(NearlyInfIntIntStorageImperatifImperatif::get(
        parameter,
        error,
        (agent_type, site),
        &handler_kappa.states_dic,
    ));
    match state_dic {
        None => warn(parameter, error, pos(904), "", Exn::Exit, DUMMY_STATE_INDEX),
        Some(state_dic) => {
            let (error, b) =
                StateDic::member(parameter, error, &SiteType::Binding(state), &state_dic);
            if !b {
                let message =
                    format!("agent {agent_type} site{site}agent {agent_type2} site{site2}");
                warn(
                    parameter,
                    error,
                    pos(911),
                    &message,
                    Exn::Exit,
                    DUMMY_STATE_INDEX,
                )
            } else {
                match StateDic::allocate_bool(
                    parameter,
                    error,
                    &mut |_, _| DUMMY_STATE_INDEX,
                    SiteType::Binding(state),
                    (),
                    &mut |_| (),
                    &state_dic,
                ) {
                    (error, (_b, None)) => {
                        warn(parameter, error, pos(929), "", Exn::Exit, DUMMY_STATE_INDEX)
                    }
                    (error, (_b, Some((a, _, _, _)))) => (error, a),
                }
            }
        }
    }
}

/// `state_list parameter handler error agent_type site_type`
pub fn state_list(
    parameter: &Parameters,
    handler: &KappaHandler,
    error: Errors,
    agent_type: CAgentName,
    site_type: CSiteName,
) -> (Errors, Vec<CState>) {
    let (error, n) = last_state_of_site(parameter, error, handler, agent_type, site_type);
    let mut l = Vec::new();
    let mut k = n;
    while DUMMY_STATE_INDEX <= k {
        l.push(k);
        k -= 1;
    }
    l.reverse();
    (error, l)
}

// ---------------------------------------------------------------------------
// Phase 8b: the rule / variable printers of the influence map and the
// influence-map nodes

/// `print_rule` argument of `print_rule_or_var`
pub type PrintRuleF = fn(&Parameters, Errors, CRuleId, &str, &str, &super::ckappa_sig::Rule<super::ckappa_sig::Mixture>) -> Errors;
/// `print_var` argument of `print_rule_or_var`
pub type PrintVarF = fn(&Parameters, Errors, CRuleId, &str, &str, &kappa_terms::alg_expr::AlgExpr<super::ckappa_sig::Mixture, String>) -> Errors;
/// `get_label_of_rule` argument of `print_rule_or_var`
pub type LabelOfRuleF = fn(&Parameters, Errors, &super::cckappa_sig::EnrichedRule) -> (Errors, Option<(String, Loc)>);
/// `get_label_of_var` argument of `print_rule_or_var`
pub type LabelOfVarF = fn(&Parameters, Errors, &super::cckappa_sig::EnrichedVariable) -> (Errors, String);

/// `print_rule_txt parameters error rule_id m1 _m2 rule` (`m` is never
/// empty: always the `"rule(id):'m1' "` branch)
pub fn print_rule_txt(
    parameters: &Parameters,
    error: Errors,
    rule_id: CRuleId,
    m1: &str,
    _m2: &str,
    rule: &super::ckappa_sig::Rule<super::ckappa_sig::Mixture>,
) -> Errors {
    let m = format!("'{m1}' ");
    let s = format!("rule({}):{}", super::ckappa_sig::string_of_rule_id(rule_id), m);
    kappa_logging::lfprintf!(kappa_params::remanent_parameters::get_logger(parameters), "%s", s.as_str());
    super::print_ckappa::print_rule(parameters, error, rule)
}

/// `print_var_txt parameters error var_id m1 _m2 var`
pub fn print_var_txt(
    parameters: &Parameters,
    error: Errors,
    var_id: CRuleId,
    m1: &str,
    _m2: &str,
    var: &kappa_terms::alg_expr::AlgExpr<super::ckappa_sig::Mixture, String>,
) -> Errors {
    let m = format!("'{m1}' ");
    let s = format!("var({}):{}", super::ckappa_sig::string_of_rule_id(var_id), m);
    kappa_logging::lfprintf!(kappa_params::remanent_parameters::get_logger(parameters), "%s", s.as_str());
    super::print_ckappa::print_alg(parameters, error, var)
}

/// `print_rule_dot parameters error _rule_id m1 m2 rule`
pub fn print_rule_dot(
    parameters: &Parameters,
    error: Errors,
    _rule_id: CRuleId,
    m1: &str,
    m2: &str,
    rule: &super::ckappa_sig::Rule<super::ckappa_sig::Mixture>,
) -> Errors {
    let log = kappa_params::remanent_parameters::get_logger(parameters);
    if !m1.is_empty() && !kappa_params::remanent_parameters::get_influence_map(parameters).prompt_full_rule_def {
        kappa_logging::lfprintf!(log, "%s", m1);
        error
    } else {
        kappa_logging::lfprintf!(log, "%s:", m2);
        super::print_ckappa::print_rule(parameters, error, rule)
    }
}

/// `print_var_dot parameters error _var_id m1 m2 var`
pub fn print_var_dot(
    parameters: &Parameters,
    error: Errors,
    _var_id: CRuleId,
    m1: &str,
    m2: &str,
    var: &kappa_terms::alg_expr::AlgExpr<super::ckappa_sig::Mixture, String>,
) -> Errors {
    let log = kappa_params::remanent_parameters::get_logger(parameters);
    if !m1.is_empty() && !kappa_params::remanent_parameters::get_influence_map(parameters).prompt_full_var_def {
        kappa_logging::lfprintf!(log, "%s", m1);
        error
    } else {
        kappa_logging::lfprintf!(log, "%s:", m2);
        super::print_ckappa::print_alg(parameters, error, var)
    }
}

/// `print_rule_or_var parameters error handler compiled print_rule
/// print_var get_label_of_rule get_label_of_var rule_id`: the error log
/// and whether something was printed
pub fn print_rule_or_var(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    print_rule: PrintRuleF,
    print_var: PrintVarF,
    get_label_of_rule: LabelOfRuleF,
    get_label_of_var: LabelOfVarF,
    rule_id: CRuleId,
) -> (Errors, bool) {
    let nrules = nrules(parameters, &error, handler);
    if rule_id < nrules {
        let (error, rule) = ok(NearlyInfImperatif::get(parameters, error, rule_id, &compiled.rules));
        match rule {
            None => (warn(parameters, error, pos(837), "", Exn::Exit, ()).0, false),
            Some(rule) => {
                let (error, label) = get_label_of_rule(parameters, error, &rule);
                let (error, (m1, _)) = misc_sa::unsome((error, label), |e| (e, (String::new(), Loc::dummy())));
                let m1 = if m1.is_empty() {
                    m1
                } else {
                    match rule.e_rule_initial_direction {
                        super::ckappa_sig::Direction::Direct => m1,
                        super::ckappa_sig::Direction::Reverse => kappa_grammar::ast::flip_label(&m1),
                    }
                };
                let error = print_rule(
                    parameters,
                    error,
                    rule_id,
                    &m1,
                    &super::ckappa_sig::string_of_rule_id(rule_id),
                    &rule.e_rule_rule,
                );
                (error, true)
            }
        }
    } else {
        let var_id = rule_id - nrules;
        let (error, var) = ok(NearlyInfImperatif::get(parameters, error, var_id, &compiled.variables));
        match var {
            None => (warn(parameters, error, pos(868), "", Exn::Exit, ()).0, false),
            Some(var) => {
                let (error, m1) = get_label_of_var(parameters, error, &var);
                let m2 = super::ckappa_sig::string_of_rule_id(var_id);
                let error = print_var(parameters, error, var_id, &m1, &m2, &var.c_variable);
                (error, true)
            }
        }
    }
}

/// `node_of_flattened_id_using rule var parameters error handler compiled id`
pub fn node_of_flattened_id_using<R, V>(
    rule: &dyn Fn(CRuleId, Loc, String, String, RuleDirection) -> R,
    var: &dyn Fn(CRuleId, Loc, String, String, RuleDirection) -> V,
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    id: CRuleId,
) -> (Errors, crate::public_data::InfluenceNode<R, V>) {
    let nrules = nrules(parameters, &error, handler);
    if id < nrules {
        let (error, (a, b, c, d, _, e)) = info_of_rule(parameters, false, false, error, compiled, id);
        (error, crate::public_data::InfluenceNode::Rule(rule(e, b, a, d, c)))
    } else {
        let (error, (a, b, c, d, _, e)) = info_of_var(parameters, error, handler, compiled, id);
        (error, crate::public_data::InfluenceNode::Var(var(e, b, a, d, c)))
    }
}

/// `short_node_of_flattened_id`
pub fn short_node_of_flattened_id(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    id: CRuleId,
) -> (Errors, crate::public_data::ShortInfluenceNode) {
    node_of_flattened_id_using(&|a, _, _, _, _| a, &|a, _, _, _, _| a, parameters, error, handler, compiled, id)
}

/// `refined_node_of_flattened_id`
pub fn refined_node_of_flattened_id(
    parameters: &Parameters,
    error: Errors,
    handler: &KappaHandler,
    compiled: &Compil,
    id: CRuleId,
) -> (Errors, crate::public_data::RefinedInfluenceNode) {
    node_of_flattened_id_using(
        &|a, b, d, e, c| crate::public_data::Rule {
            rule_id: a,
            rule_position: b,
            rule_direction: c,
            rule_label: d,
            rule_ast: e,
            rule_hidden: false,
        },
        &|a, b, d, e, _| crate::public_data::Var { var_id: a, var_position: b, var_label: d, var_ast: e },
        parameters,
        error,
        handler,
        compiled,
        id,
    )
}

/// `print_formula parameters formula` (Phase 8c)
pub fn print_formula(parameters: &Parameters, formula: &Formula<String>) {
    let logger = kappa_params::remanent_parameters::get_logger(parameters);
    kappa_ds::logical_formulae::print_formula(
        (),
        &mut |s, ()| kappa_logging::lfprintf!(logger, "%s", s),
        &mut |s: &String, ()| kappa_logging::lfprintf!(logger, "%s", s.as_str()),
        formula,
    )
}

/// `hide rule` (Phase 8c)
pub fn hide(rule: crate::public_data::Rule) -> crate::public_data::Rule {
    crate::public_data::Rule {
        rule_hidden: true,
        ..rule
    }
}

/// `Ckappa_sig.Views_bdu` handler and mvbdu (Phase 8c)
type BduHandler = kappa_mvbdu::boolean_mvbdu::Handler;
type Mvbdu = kappa_mvbdu::mvbdu_sig::Mvbdu;

/// `mvbdu_to_formula parameters error kappa_handler bdu_handler mvbdu` (Phase 8c)
pub fn mvbdu_to_formula(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bdu_handler: BduHandler,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler, Formula<i64>) {
    let nr = get_nr_guard_parameters(kappa_handler);
    let b = nr < 12;
    kappa_mvbdu::mvbdu_wrapper::mvbdu::mvbdu_to_formula(b, parameters, bdu_handler, error, mvbdu)
}

/// `mvbdu_var_to_string parameters kappa_handler guard_name error`
pub fn mvbdu_var_to_string(
    parameters: &Parameters,
    kappa_handler: &KappaHandler,
    guard_name: CMvbduVar,
    error: Errors,
) -> (Errors, String) {
    let nsites = get_nsites(kappa_handler);
    match site_or_guard_p_of_mvbdu_var(guard_name, nsites) {
        CSiteOrGuardP::GuardP(g) => string_of_guard(parameters, g, kappa_handler, error),
        CSiteOrGuardP::Site(_) => warn(parameters, error, pos(688), "", Exn::Exit, String::new()),
    }
}

/// `Logical_formulae.convert_p convert error g`
fn convert_p<A, B>(convert: &mut dyn FnMut(&A, Errors) -> (Errors, B), error: Errors, g: &Formula<A>) -> (Errors, Formula<B>) {
    match g {
        Formula::True => (error, Formula::True),
        Formula::False => (error, Formula::False),
        Formula::P(p) => {
            let (error, c) = convert(p, error);
            (error, Formula::P(c))
        }
        Formula::Not(g1) => {
            let (error, c1) = convert_p(convert, error, g1);
            (error, Formula::Not(Box::new(c1)))
        }
        Formula::And(g1, g2) => {
            let (error, c1) = convert_p(convert, error, g1);
            let (error, c2) = convert_p(convert, error, g2);
            (error, Formula::And(Box::new(c1), Box::new(c2)))
        }
        Formula::Or(g1, g2) => {
            let (error, c1) = convert_p(convert, error, g1);
            let (error, c2) = convert_p(convert, error, g2);
            (error, Formula::Or(Box::new(c1), Box::new(c2)))
        }
        Formula::Imply(g1, g2) => {
            let (error, c1) = convert_p(convert, error, g1);
            let (error, c2) = convert_p(convert, error, g2);
            (error, Formula::Imply(Box::new(c1), Box::new(c2)))
        }
    }
}

/// `mvbdu_to_string_formula parameters error kappa_handler bdu_handler mvbdu`
pub fn mvbdu_to_string_formula(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bdu_handler: BduHandler,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler, Formula<String>) {
    let (error, bdu_handler, formula) = mvbdu_to_formula(parameters, error, kappa_handler, bdu_handler, mvbdu);
    let (error, formula) = convert_p(
        &mut |g: &i64, error| mvbdu_var_to_string(parameters, kappa_handler, *g, error),
        error,
        &kappa_ds::logical_formulae::simplify(&formula),
    );
    (error, bdu_handler, formula)
}

/// `mvbdu_to_string_formula_option parameters error kappa_handler bdu_handler mvbdu`
pub fn mvbdu_to_string_formula_option(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bdu_handler: BduHandler,
    mvbdu: Option<&Mvbdu>,
) -> (Errors, BduHandler, Option<Formula<String>>) {
    match mvbdu {
        None => (error, bdu_handler, None),
        Some(mvbdu) => {
            let (error, h, f) = mvbdu_to_string_formula(parameters, error, kappa_handler, bdu_handler, mvbdu);
            (error, h, Some(f))
        }
    }
}

/// `print_guard_mvbdu parameters error kappa_handler bdu_handler mvbdu`
pub fn print_guard_mvbdu(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bdu_handler: BduHandler,
    mvbdu: &Mvbdu,
) -> (Errors, BduHandler) {
    let (error, bdu_handler, formula) = mvbdu_to_string_formula(parameters, error, kappa_handler, bdu_handler, mvbdu);
    let formula = kappa_ds::logical_formulae::simplify(&formula);
    print_formula(parameters, &formula);
    (error, bdu_handler)
}

/// `print_guard_option parameters error kappa_handler bdu_handler mvbdu`
pub fn print_guard_option(
    parameters: &Parameters,
    error: Errors,
    kappa_handler: &KappaHandler,
    bdu_handler: BduHandler,
    mvbdu: Option<&Mvbdu>,
) -> (Errors, BduHandler) {
    match mvbdu {
        None => (error, bdu_handler),
        Some(mvbdu) => {
            let logger = kappa_params::remanent_parameters::get_logger(parameters);
            kappa_logging::lfprintf!(logger, " [ only if ");
            let (error, bdu_handler) = print_guard_mvbdu(parameters, error, kappa_handler, bdu_handler, mvbdu);
            kappa_logging::lfprintf!(logger, " ]");
            (error, bdu_handler)
        }
    }
}
