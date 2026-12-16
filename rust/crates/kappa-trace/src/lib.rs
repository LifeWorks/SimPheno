//! Port of `Trace` (core/simulation/trace.ml{,i}) as KaStor uses it: the
//! steps of a simulation trace, their accessors, JSON writers
//! (`step_to_yojson`, `write_step`), printers (`print_step`,
//! `print_event_kind`, `print_event_kind_dot_annot`, `print_label_of_step`)
//! and the readers of trace files ([`read`]: `fold_trace`,
//! `fold_trace_file`, `get_headers_from_file`, `read_step`) with Yojson's
//! exact error behaviour ([`yojson`]).
//!
//! Faithfulness points:
//! - OCaml `int`s read from a trace may be negative (a garbled file); they
//!   are stored wrapped in `usize` (agent ids, sites, states, rule ids) and
//!   printed and written back as `i64`, so `step_to_yojson` and the
//!   printers give OCaml's text. Orderings on such wrapped values differ
//!   from OCaml's (negative ids sort last); valid traces never have them.
//! - The printers write piece by piece into the `Formatter`, as
//!   `Format.fprintf` does, so a name lookup failing half-way (an index out
//!   of bounds) leaves OCaml's partial output and returns its exception.
//! - `Simulation_info.t` is generic over its profiling payload (`unit` in
//!   the steps; KaStor stores its profiling `log_info` there).

pub mod read;
pub mod yojson;

use kappa_ds::error::KResult;
use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{
    self as inst, action_to_json, event_to_json, test_to_json, Action, BindingState, Event, Site, Test,
};
use kappa_terms::model::{self, Model};
use ocaml_compat::format::Formatter;
use std::rc::Rc;

pub use read::{fold_trace, fold_trace_file, get_headers_from_file, read_step, TraceError};

// ---------------------------------------------------------------------------
// Simulation_info
// ---------------------------------------------------------------------------

/// `'a Simulation_info.t`: data given with observables for story
/// compression (such as the date when the observable is triggered)
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimulationInfo<P> {
    pub story_id: i64,
    pub story_time: f64,
    pub story_event: i64,
    pub profiling_info: P,
}

impl<P> SimulationInfo<P> {
    /// `Simulation_info.update_profiling_info a info`
    pub fn update_profiling_info<Q>(&self, a: Q) -> SimulationInfo<Q> {
        SimulationInfo {
            story_id: self.story_id,
            story_time: self.story_time,
            story_event: self.story_event,
            profiling_info: a,
        }
    }

    /// `Simulation_info.event`
    pub fn event(&self) -> i64 {
        self.story_event
    }

    /// `Simulation_info.story_id`
    pub fn story_id(&self) -> i64 {
        self.story_id
    }

    /// `Simulation_info.compare_by_story_id` (`Mods.int_compare`)
    pub fn compare_by_story_id<Q>(&self, y: &SimulationInfo<Q>) -> std::cmp::Ordering {
        self.story_id.cmp(&y.story_id)
    }

    /// `Simulation_info.dummy a`
    pub fn dummy(a: P) -> Self {
        SimulationInfo { story_id: 0, story_time: 0.0, story_event: 0, profiling_info: a }
    }

    /// `Simulation_info.to_json f x`
    pub fn to_json(&self, f: impl FnOnce(&P) -> Json) -> Json {
        Json::List(vec![
            Json::Int(self.story_id),
            Json::Float(self.story_time),
            Json::Int(self.story_event),
            f(&self.profiling_info),
        ])
    }

    /// `Simulation_info.of_json f x`
    pub fn of_json(j: &Json, f: impl FnOnce(&Json) -> JResult<P>) -> JResult<Self> {
        if let Json::List(l) = j {
            if let [Json::Int(story_id), Json::Float(story_time), Json::Int(story_event), info] = l.as_slice() {
                return Ok(SimulationInfo {
                    story_id: *story_id,
                    story_time: *story_time,
                    story_event: *story_event,
                    profiling_info: f(info)?,
                });
            }
        }
        Err(type_error("Not a simulation_info", j))
    }
}

/// `Simulation_info.json_dictionnary`
pub const SIMULATION_INFO_JSON_DICTIONNARY: &str = "\"simulation_info\":{\"id\":0,\"time\":1,\"event\":2,\"profiling\":3}";

// ---------------------------------------------------------------------------
// event_kind, step
// ---------------------------------------------------------------------------

/// `Trace.event_kind`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Rule(usize),
    /// the agents
    Init(Vec<usize>),
    /// the rule
    Pert(String),
}

/// `Trace.step`. The payloads are shared (`Rc`) as OCaml shares them: the
/// story engine copies steps into every story it builds, and deep copies
/// cost both time and memory (several times OCaml's on long traces).
#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Subs(usize, usize),
    Rule(usize, Rc<Event<Agent>>, SimulationInfo<()>),
    Pert(String, Rc<Event<Agent>>, SimulationInfo<()>),
    Init(Rc<Vec<Action<Agent>>>),
    Obs(String, Rc<Vec<Vec<Test<Agent>>>>, SimulationInfo<()>),
    Dummy(String),
}

/// `Trace.t = step list`
pub type T = Vec<Step>;

/// `Trace.json_dictionnary`
pub const JSON_DICTIONNARY: &str = "\"step\":[\"Subs\",\"Rule\",\"Pert\",\"Init\",\"Obs\",\"Dummy\"]";

/// `subs_step a b`
pub fn subs_step(a: usize, b: usize) -> Step {
    Step::Subs(a, b)
}

/// `dummy_step x`
pub fn dummy_step(x: impl Into<String>) -> Step {
    Step::Dummy(x.into())
}

impl Step {
    /// `step_is_obs`
    pub fn is_obs(&self) -> bool {
        matches!(self, Step::Obs(..))
    }

    /// `step_is_init`
    pub fn is_init(&self) -> bool {
        matches!(self, Step::Init(_))
    }

    /// `step_is_subs`
    pub fn is_subs(&self) -> bool {
        matches!(self, Step::Subs(..))
    }

    /// `step_is_rule`
    pub fn is_rule(&self) -> bool {
        matches!(self, Step::Rule(..))
    }

    /// `step_is_pert`
    pub fn is_pert(&self) -> bool {
        matches!(self, Step::Pert(..))
    }

    /// `simulation_info_of_step` (`Init`: `Simulation_info.dummy ()`)
    pub fn simulation_info(&self) -> Option<SimulationInfo<()>> {
        match self {
            Step::Obs(_, _, info) | Step::Rule(_, _, info) | Step::Pert(_, _, info) => Some(*info),
            Step::Init(_) => Some(SimulationInfo::dummy(())),
            Step::Subs(..) | Step::Dummy(_) => None,
        }
    }

    /// `creation_of_step`: the created agents' ids, last first
    pub fn creation(&self) -> Vec<usize> {
        match self {
            Step::Rule(_, e, _) | Step::Pert(_, e, _) => creation_of_actions(|a: &Agent| a.0, &e.actions),
            Step::Init(ac) => creation_of_actions(|a: &Agent| a.0, ac),
            Step::Obs(..) | Step::Dummy(_) | Step::Subs(..) => Vec::new(),
        }
    }

    /// `has_creation_of_step`
    pub fn has_creation(&self) -> bool {
        match self {
            Step::Rule(_, e, _) | Step::Pert(_, e, _) => e.actions.iter().any(|a| matches!(a, Action::Create(..))),
            Step::Init(ac) => ac.iter().any(|a| matches!(a, Action::Create(..))),
            Step::Obs(..) | Step::Dummy(_) | Step::Subs(..) => false,
        }
    }

    /// `tests_of_step` (`List.fold_right List.append e.tests
    /// e.connectivity_tests`: the tests, then the connectivity tests)
    pub fn tests(&self) -> Vec<Test<Agent>> {
        match self {
            Step::Subs(..) | Step::Init(_) | Step::Dummy(_) => Vec::new(),
            Step::Rule(_, e, _) | Step::Pert(_, e, _) => {
                let mut v: Vec<Test<Agent>> = e.tests.iter().flatten().copied().collect();
                v.extend_from_slice(&e.connectivity_tests);
                v
            }
            Step::Obs(_, x, _) => x.iter().flatten().copied().collect(),
        }
    }

    /// `actions_of_step`: (actions, side effects)
    #[allow(clippy::type_complexity)]
    pub fn actions(&self) -> (&[Action<Agent>], &[(Site<Agent>, BindingState<Agent>)]) {
        match self {
            Step::Rule(_, e, _) | Step::Pert(_, e, _) => (&e.actions, &e.side_effects_src),
            Step::Init(y) => (y, &[]),
            Step::Subs(..) | Step::Obs(..) | Step::Dummy(_) => (&[], &[]),
        }
    }

    /// `side_effects_of_step`
    pub fn side_effects(&self) -> &[Site<Agent>] {
        match self {
            Step::Rule(_, e, _) | Step::Pert(_, e, _) => &e.side_effects_dst,
            Step::Subs(..) | Step::Obs(..) | Step::Dummy(_) | Step::Init(_) => &[],
        }
    }
}

/// `step_is_obs`
pub fn step_is_obs(s: &Step) -> bool {
    s.is_obs()
}

/// `step_is_init`
pub fn step_is_init(s: &Step) -> bool {
    s.is_init()
}

/// `step_is_subs`
pub fn step_is_subs(s: &Step) -> bool {
    s.is_subs()
}

/// `step_is_rule`
pub fn step_is_rule(s: &Step) -> bool {
    s.is_rule()
}

/// `step_is_pert`
pub fn step_is_pert(s: &Step) -> bool {
    s.is_pert()
}

/// `simulation_info_of_step`
pub fn simulation_info_of_step(s: &Step) -> Option<SimulationInfo<()>> {
    s.simulation_info()
}

/// `creation_of_actions op actions`: `op x` of every `Create (x, _)`, the
/// last one first (a `fold_left` prepending)
pub fn creation_of_actions<A, B>(op: impl Fn(&A) -> B, actions: &[Action<A>]) -> Vec<B> {
    actions
        .iter()
        .rev()
        .filter_map(|a| match a {
            Action::Create(x, _) => Some(op(x)),
            _ => None,
        })
        .collect()
}

/// `creation_of_step`
pub fn creation_of_step(s: &Step) -> Vec<usize> {
    s.creation()
}

/// `has_creation_of_step`
pub fn has_creation_of_step(s: &Step) -> bool {
    s.has_creation()
}

/// `tests_of_step`
pub fn tests_of_step(s: &Step) -> Vec<Test<Agent>> {
    s.tests()
}

/// `actions_of_step`
#[allow(clippy::type_complexity)]
pub fn actions_of_step(s: &Step) -> (&[Action<Agent>], &[(Site<Agent>, BindingState<Agent>)]) {
    s.actions()
}

/// `side_effects_of_step`
pub fn side_effects_of_step(s: &Step) -> &[Site<Agent>] {
    s.side_effects()
}

// ---------------------------------------------------------------------------
// JSON writers
// ---------------------------------------------------------------------------

fn agent_to_json(a: &Agent) -> Json {
    Json::List(vec![Json::Int(a.0 as i64), Json::Int(a.1 as i64)])
}

/// `step_to_yojson`
pub fn step_to_yojson(s: &Step) -> Json {
    let null = |_: &()| Json::Null;
    match s {
        Step::Subs(a, b) => Json::List(vec![Json::Int(0), Json::Int(*a as i64), Json::Int(*b as i64)]),
        Step::Rule(x, y, z) => {
            Json::List(vec![Json::Int(1), Json::Int(*x as i64), event_to_json(&agent_to_json, y), z.to_json(null)])
        }
        Step::Pert(x, y, z) => {
            Json::List(vec![Json::Int(2), Json::str(x.as_str()), event_to_json(&agent_to_json, y), z.to_json(null)])
        }
        Step::Init(a) => Json::List(vec![
            Json::Int(3),
            Json::List(a.iter().map(|x| action_to_json(&agent_to_json, x)).collect()),
        ]),
        Step::Obs(x, y, z) => Json::List(vec![
            Json::Int(4),
            Json::str(x.as_str()),
            Json::List(
                y.iter().map(|l| Json::List(l.iter().map(|t| test_to_json(&agent_to_json, t)).collect())).collect(),
            ),
            z.to_json(null),
        ]),
        Step::Dummy(_) => Json::List(vec![Json::Int(5)]),
    }
}

/// `Yojson.Basic.write_float_prec 13`
pub fn float_prec_13(x: f64) -> String {
    if x.is_nan() {
        return "NaN".into();
    }
    if x.is_infinite() {
        return if x > 0.0 { "Infinity".into() } else { "-Infinity".into() };
    }
    let s = ocaml_compat::printf::format_g(x, 13, false);
    if s.bytes().all(|c| c.is_ascii_digit() || c == b'-') {
        s + ".0"
    } else {
        s
    }
}

mod write {
    use super::*;

    fn int(o: &mut String, i: usize) {
        o.push_str(&(i as i64).to_string());
    }

    fn agent(o: &mut String, (id, ty): &Agent) {
        o.push('[');
        int(o, *id);
        o.push(',');
        int(o, *ty);
        o.push(']');
    }

    pub(super) fn list<T>(o: &mut String, l: &[T], f: impl Fn(&mut String, &T)) {
        o.push('[');
        for (i, x) in l.iter().enumerate() {
            if i > 0 {
                o.push(',');
            }
            f(o, x);
        }
        o.push(']');
    }

    fn quark(o: &mut String, (a, s): &Site<Agent>) {
        o.push('[');
        agent(o, a);
        o.push(',');
        int(o, *s);
        o.push(']');
    }

    fn pair(o: &mut String, (a, b): &(usize, usize)) {
        o.push('[');
        int(o, *a);
        o.push(',');
        int(o, *b);
        o.push(']');
    }

    /// `Instantiation.write_test Agent.write_json`
    pub(super) fn test(o: &mut String, t: &Test<Agent>) {
        o.push('[');
        match t {
            Test::IsHere(a) => {
                o.push_str("0,");
                agent(o, a);
            }
            Test::HasInternal(s, i) => {
                o.push_str("1,");
                quark(o, s);
                o.push(',');
                int(o, *i);
            }
            Test::IsFree(s) => {
                o.push_str("2,");
                quark(o, s);
            }
            Test::IsBound(s) => {
                o.push_str("3,");
                quark(o, s);
            }
            Test::HasBindingType(s, b) => {
                o.push_str("4,");
                quark(o, s);
                o.push(',');
                pair(o, b);
            }
            Test::IsBoundTo(s1, s2) => {
                o.push_str("5,");
                quark(o, s1);
                o.push(',');
                quark(o, s2);
            }
        }
        o.push(']');
    }

    /// `Instantiation.write_action Agent.write_json`
    pub(super) fn action(o: &mut String, a: &Action<Agent>) {
        o.push('[');
        match a {
            Action::Create(ag, info) => {
                o.push_str("0,");
                agent(o, ag);
                o.push(',');
                list(o, info, |o, (s, i)| {
                    o.push('[');
                    int(o, *s);
                    o.push(',');
                    match i {
                        None => o.push_str("null"),
                        Some(i) => int(o, *i),
                    }
                    o.push(']');
                });
            }
            Action::ModInternal(s, i) => {
                o.push_str("1,");
                quark(o, s);
                o.push(',');
                int(o, *i);
            }
            Action::Bind(s1, s2) => {
                o.push_str("2,");
                quark(o, s1);
                o.push(',');
                quark(o, s2);
            }
            Action::BindTo(s1, s2) => {
                o.push_str("3,");
                quark(o, s1);
                o.push(',');
                quark(o, s2);
            }
            Action::Free(s) => {
                o.push_str("4,");
                quark(o, s);
            }
            Action::Remove(a) => {
                o.push_str("5,");
                agent(o, a);
            }
        }
        o.push(']');
    }

    fn binding_state(o: &mut String, b: &BindingState<Agent>) {
        match b {
            BindingState::Any => o.push_str("[0]"),
            BindingState::Free => o.push_str("[1]"),
            BindingState::Bound => o.push_str("[2]"),
            BindingState::BoundType(t) => {
                o.push_str("[3,");
                pair(o, t);
                o.push(']');
            }
            BindingState::BoundTo(s) => {
                o.push_str("[4,");
                quark(o, s);
                o.push(']');
            }
        }
    }

    /// `Instantiation.write_event Agent.write_json`
    pub(super) fn event(o: &mut String, e: &Event<Agent>) {
        o.push('[');
        list(o, &e.tests, |o, l| list(o, l, test));
        o.push(',');
        list(o, &e.actions, action);
        o.push(',');
        list(o, &e.side_effects_src, |o, (s, b)| {
            o.push('[');
            quark(o, s);
            o.push(',');
            binding_state(o, b);
            o.push(']');
        });
        o.push(',');
        list(o, &e.side_effects_dst, quark);
        o.push(',');
        list(o, &e.connectivity_tests, test);
        o.push(']');
    }

    /// `Simulation_info.write_json Yojson.Basic.write_null`
    pub(super) fn sim_info(o: &mut String, i: &SimulationInfo<()>) {
        o.push('[');
        o.push_str(&i.story_id.to_string());
        o.push(',');
        o.push_str(&float_prec_13(i.story_time));
        o.push(',');
        o.push_str(&i.story_event.to_string());
        o.push_str(",null]");
    }

    pub(super) fn string(o: &mut String, s: &str) {
        Json::String(s.to_string()).write(o);
    }
}

/// `write_step ob s`: the compact encoding KaSim writes (times with 13
/// significant digits); the result is an OCaml string (one char per byte)
pub fn write_step(o: &mut String, s: &Step) {
    o.push('[');
    match s {
        Step::Subs(a, b) => {
            o.push_str(&format!("0,{},{}", *a as i64, *b as i64));
        }
        Step::Rule(x, y, z) => {
            o.push_str(&format!("1,{},", *x as i64));
            write::event(o, y);
            o.push(',');
            write::sim_info(o, z);
        }
        Step::Pert(x, y, z) => {
            o.push_str("2,");
            write::string(o, x);
            o.push(',');
            write::event(o, y);
            o.push(',');
            write::sim_info(o, z);
        }
        Step::Init(a) => {
            o.push_str("3,");
            write::list(o, a, write::action);
        }
        Step::Obs(x, y, z) => {
            o.push_str("4,");
            write::string(o, x);
            o.push(',');
            write::list(o, y, |o, l| write::list(o, l, write::test));
            o.push(',');
            write::sim_info(o, z);
        }
        Step::Dummy(_) => o.push('5'),
    }
    o.push(']');
}

/// `string_of_step x`
pub fn string_of_step(s: &Step) -> String {
    let mut o = String::new();
    write_step(&mut o, s);
    o
}

/// `write_json ob t` (`JsonUtil.write_list write_step`)
pub fn write_json(o: &mut String, t: &[Step]) {
    write::list(o, t, write_step);
}

// ---------------------------------------------------------------------------
// Printers
// ---------------------------------------------------------------------------

/// `Model.print_agent ?env` (an id from a trace may be negative)
fn print_model_agent(f: &mut Formatter, env: Option<&Model>, i: usize) -> KResult<()> {
    match env {
        None => {
            f.print_string(format!("__agent_{}", i as i64));
            Ok(())
        }
        Some(_) => model::print_agent(f, env, i),
    }
}

/// `Model.print_rule ~noCounters:false ~env`
fn print_model_rule(f: &mut Formatter, env: &Model, i: usize) -> KResult<()> {
    model::print_rule(f, false, Some(env), i)
}

/// `Pp.list Pp.comma pr f l` (`",@ "` between the elements)
fn pp_list_comma<T>(
    f: &mut Formatter,
    l: &[T],
    mut pr: impl FnMut(&mut Formatter, &T) -> KResult<()>,
) -> KResult<()> {
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            f.print_string(",");
            f.print_space();
        }
        pr(f, x)?;
    }
    Ok(())
}

/// `print_event_kind ?env f x`
pub fn print_event_kind(f: &mut Formatter, env: Option<&Model>, x: &EventKind) -> KResult<()> {
    match env {
        None => match x {
            EventKind::Rule(i) => f.print_string(format!("RULE({})", *i as i64)),
            EventKind::Init(l) => {
                f.print_string("INIT(");
                pp_list_comma(f, l, |f, i| {
                    f.print_int(*i as i64);
                    Ok(())
                })?;
                f.print_string(")");
            }
            EventKind::Pert(s) => f.print_string(format!("PERT({s})")),
        },
        Some(env) => match x {
            EventKind::Pert(s) => f.print_string(s.as_str()),
            EventKind::Rule(r) => print_model_rule(f, env, *r)?,
            EventKind::Init(s) => {
                f.print_string("Intro ");
                f.open_hbox();
                pp_list_comma(f, s, |f, a| model::print_agent(f, Some(env), *a))?;
                f.close_box();
            }
        },
    }
    Ok(())
}

/// `print_event_kind_dot_annot env f x`
pub fn print_event_kind_dot_annot(f: &mut Formatter, env: &Model, x: &EventKind) -> KResult<()> {
    match x {
        EventKind::Rule(r) => {
            f.print_string("[label=\"");
            print_model_rule(f, env, *r)?;
            f.print_string("\", shape=invhouse, style=filled, fillcolor = lightblue]");
        }
        EventKind::Init(s) => {
            f.print_string("[label=\"Intro ");
            f.open_hbox();
            pp_list_comma(f, s, |f, a| model::print_agent(f, Some(env), *a))?;
            f.close_box();
            f.print_string("\", shape=house, style=filled, fillcolor=green]");
        }
        EventKind::Pert(s) => {
            f.print_string(format!("[label=\"{s}\", shape=invhouse, style=filled, fillcolor = green]"));
        }
    }
    Ok(())
}

/// `print_site ?env f ((ag_id, ag), s)`: `"%a_%i.%a"`
fn print_site(f: &mut Formatter, env: Option<&Model>, ((ag_id, ag), s): &Site<Agent>) -> KResult<()> {
    print_model_agent(f, env, *ag)?;
    f.print_string(format!("_{}.", *ag_id as i64));
    match env {
        Some(env) => env.signatures().print_site(f, *ag, *s),
        None => {
            f.print_int(*s as i64);
            Ok(())
        }
    }
}

/// `print_init ~compact ?env log actions`
fn print_init(f: &mut Formatter, compact: bool, env: Option<&Model>, actions: &[Action<Agent>]) -> KResult<()> {
    let sigs = env.map(|e| e.signatures());
    if compact {
        f.print_string("INIT");
        return Ok(());
    }
    f.print_string("***");
    f.open_box(1);
    f.print_string("INIT:");
    for (i, a) in actions.iter().enumerate() {
        if i > 0 {
            f.print_space();
        }
        inst::print_concrete_action(f, sigs, a)?;
    }
    f.close_box();
    f.print_string("***");
    Ok(())
}

/// `print_side_effects ?env`: `Side_effects(site,state)`, separated by " "
fn print_side_effects(
    f: &mut Formatter,
    env: Option<&Model>,
    l: &[(Site<Agent>, BindingState<Agent>)],
) -> KResult<()> {
    let sigs = env.map(|e| e.signatures());
    for (i, (site, state)) in l.iter().enumerate() {
        if i > 0 {
            f.print_string(" ");
        }
        f.print_string("Side_effects(");
        print_site(f, env, site)?;
        f.print_string(",");
        inst::print_concrete_binding_state(f, sigs, state)?;
        f.print_string(")");
    }
    Ok(())
}

/// `print_event ~compact ?env log (ev_kind, e)`
fn print_event(
    f: &mut Formatter,
    compact: bool,
    env: Option<&Model>,
    ev_kind: &EventKind,
    e: &Event<Agent>,
) -> KResult<()> {
    let sigs = env.map(|e| e.signatures());
    if compact {
        return print_event_kind(f, env, ev_kind);
    }
    f.open_box(0);
    f.print_string("***Refined event:***");
    f.print_cut();
    f.print_string("* Kappa_rule ");
    print_event_kind(f, env, ev_kind)?;
    f.print_string(" Story encoding:");
    for l in e.tests.iter().chain(std::iter::once(&e.connectivity_tests)) {
        for t in l {
            inst::print_concrete_test(f, sigs, t)?;
        }
    }
    for a in &e.actions {
        inst::print_concrete_action(f, sigs, a)?;
    }
    print_side_effects(f, env, &e.side_effects_src)?;
    f.close_box();
    Ok(())
}

/// `print_obs ~compact ?env f (ev_kind, tests, _)`
fn print_obs(
    f: &mut Formatter,
    compact: bool,
    env: Option<&Model>,
    ev_kind: &str,
    tests: &[Vec<Test<Agent>>],
) -> KResult<()> {
    let sigs = env.map(|e| e.signatures());
    if compact {
        f.print_string(format!("OBS {ev_kind}"));
        return Ok(());
    }
    f.print_string("***");
    f.open_box(1);
    f.print_string(format!("OBS {ev_kind}:"));
    for (i, l) in tests.iter().enumerate() {
        if i > 0 {
            f.print_space();
        }
        for (j, t) in l.iter().enumerate() {
            if j > 0 {
                f.print_space();
            }
            inst::print_concrete_test(f, sigs, t)?;
        }
    }
    f.close_box();
    f.print_string("***");
    Ok(())
}

/// `print_step ?(compact = false) ?env f step`
pub fn print_step(f: &mut Formatter, compact: bool, env: Option<&Model>, s: &Step) -> KResult<()> {
    match s {
        Step::Subs(..) | Step::Dummy(_) => Ok(()),
        Step::Rule(x, y, _) => print_event(f, compact, env, &EventKind::Rule(*x), y),
        Step::Pert(x, y, _) => print_event(f, compact, env, &EventKind::Pert(x.clone()), y),
        Step::Init(a) => print_init(f, compact, env, a),
        Step::Obs(a, b, _) => print_obs(f, compact, env, a, b),
    }
}

/// `get_types_from_init a`: the types of the created agents, last first
fn get_types_from_init(a: &[Action<Agent>]) -> Vec<usize> {
    creation_of_actions(|x: &Agent| x.1, a)
}

/// `print_label_of_step ?env f x`
pub fn print_label_of_step(f: &mut Formatter, env: Option<&Model>, x: &Step) -> KResult<()> {
    match env {
        None => match x {
            Step::Subs(..) | Step::Dummy(_) => {}
            Step::Rule(x, _, _) => f.print_string((*x as i64).to_string()),
            Step::Pert(x, _, _) | Step::Obs(x, _, _) => f.print_string(x.as_str()),
            Step::Init(a) => {
                let l = get_types_from_init(a);
                f.print_string("INIT(");
                pp_list_comma(f, &l, |f, i| {
                    f.print_int(*i as i64);
                    Ok(())
                })?;
                f.print_string(")");
            }
        },
        Some(env) => match x {
            Step::Subs(..) | Step::Dummy(_) => {}
            Step::Rule(x, _, _) => print_model_rule(f, env, *x)?,
            Step::Pert(x, _, _) | Step::Obs(x, _, _) => f.print_string(x.as_str()),
            Step::Init(a) => {
                let l = get_types_from_init(a);
                f.print_string("Intro ");
                f.open_hbox();
                pp_list_comma(f, &l, |f, a| model::print_agent(f, Some(env), *a))?;
                f.close_box();
            }
        },
    }
    Ok(())
}
