//! The parts of `Trace` (core/simulation/trace.ml) KaSim writes: event
//! kinds, steps and their compact JSON (`write_step`), and the trace file
//! header (`init_trace_file`).

use crate::counter::SimulationInfo;
use kappa_ds::json::Json;
use kappa_sitegraph::agent::Agent as SAgent;
use kappa_terms::instantiation::{Action, BindingState, Event, Site, Test};

/// `Trace.event_kind`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Rule(usize),
    /// the `Kappa_printer.modification` text of the perturbation
    Pert(String),
    /// agent types created by the init rule (`creations_sort`)
    Init(Vec<usize>),
}

/// `Trace.print_event_kind ~env` as `force_rule` uses it. KaSim only
/// forces perturbation rules (`ITER_RULE`), so `RULE`/`INIT` never reach
/// this with an environment; they are printed as without one.
pub fn print_event_kind(k: &EventKind) -> String {
    match k {
        EventKind::Pert(s) => s.clone(),
        EventKind::Rule(i) => format!("RULE({i})"),
        EventKind::Init(l) => {
            format!("INIT({})", l.iter().map(|i| i.to_string()).collect::<Vec<_>>().join(", "))
        }
    }
}

/// `Trace.step` (the kinds KaSim produces)
#[derive(Debug, Clone)]
pub enum Step {
    Rule(usize, Event<SAgent>, SimulationInfo),
    Pert(String, Event<SAgent>, SimulationInfo),
    Init(Vec<Action<SAgent>>),
    Obs(String, Vec<Vec<Test<SAgent>>>, SimulationInfo),
}

fn int(o: &mut String, i: i64) {
    o.push_str(&i.to_string());
}

fn string(o: &mut String, s: &str) {
    Json::String(s.to_string()).write(o);
}

/// `Agent.write_json`
fn agent(o: &mut String, (id, ty): &SAgent) {
    o.push('[');
    int(o, *id as i64);
    o.push(',');
    int(o, *ty as i64);
    o.push(']');
}

fn list<T>(o: &mut String, l: &[T], f: impl Fn(&mut String, &T)) {
    o.push('[');
    for (i, x) in l.iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        f(o, x);
    }
    o.push(']');
}

fn quark(o: &mut String, (a, s): &Site<SAgent>) {
    o.push('[');
    agent(o, a);
    o.push(',');
    int(o, *s as i64);
    o.push(']');
}

fn pair(o: &mut String, (a, b): &(usize, usize)) {
    o.push('[');
    int(o, *a as i64);
    o.push(',');
    int(o, *b as i64);
    o.push(']');
}

/// `Instantiation.write_test Agent.write_json`
fn test(o: &mut String, t: &Test<SAgent>) {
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
            int(o, *i as i64);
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
fn action(o: &mut String, a: &Action<SAgent>) {
    o.push('[');
    match a {
        Action::Create(ag, info) => {
            o.push_str("0,");
            agent(o, ag);
            o.push(',');
            list(o, info, |o, (s, i)| {
                o.push('[');
                int(o, *s as i64);
                o.push(',');
                match i {
                    None => o.push_str("null"),
                    Some(i) => int(o, *i as i64),
                }
                o.push(']');
            });
        }
        Action::ModInternal(s, i) => {
            o.push_str("1,");
            quark(o, s);
            o.push(',');
            int(o, *i as i64);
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

/// `Instantiation.write_binding_state Agent.write_json`
fn binding_state(o: &mut String, b: &BindingState<SAgent>) {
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
fn event(o: &mut String, e: &Event<SAgent>) {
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

/// `Simulation_info.write_json Yojson.Basic.write_null`
fn sim_info(o: &mut String, i: &SimulationInfo) {
    o.push('[');
    int(o, i.story_id);
    o.push(',');
    o.push_str(&float_prec_13(i.story_time));
    o.push(',');
    int(o, i.story_event);
    o.push_str(",null]");
}

/// `Trace.write_step`
pub fn write_step(s: &Step) -> Vec<u8> {
    let mut o = String::new();
    o.push('[');
    match s {
        Step::Rule(x, y, z) => {
            o.push_str("1,");
            int(&mut o, *x as i64);
            o.push(',');
            event(&mut o, y);
            o.push(',');
            sim_info(&mut o, z);
        }
        Step::Pert(x, y, z) => {
            o.push_str("2,");
            string(&mut o, x);
            o.push(',');
            event(&mut o, y);
            o.push(',');
            sim_info(&mut o, z);
        }
        Step::Init(a) => {
            o.push_str("3,");
            list(&mut o, a, action);
        }
        Step::Obs(x, y, z) => {
            o.push_str("4,");
            string(&mut o, x);
            o.push(',');
            list(&mut o, y, |o, l| list(o, l, test));
            o.push(',');
            sim_info(&mut o, z);
        }
    }
    o.push(']');
    ocaml_compat::ostr::into_bytes(o)
}

/// `Trace.init_trace_file ~uuid env desc` (`model` is `Model.to_yojson`)
pub fn trace_header(uuid: i64, model: &Json) -> Vec<u8> {
    let mut o = String::from("{\n\"uuid\" : \"");
    o.push_str(&uuid.to_string());
    o.push_str("\",\n\"dict\":{");
    o.push_str("\"agent\":{\"id\":0,\"type\":1}");
    o.push(',');
    o.push_str("\"binding_type\":{\"type\":0,\"site\":1},\"quark\":{\"agent\":0,\"site\":1},\"test\":[\"Is_here\",\"Has_Internal\",\"Is_Free\",\"Is_Bound\",\"Has_Binding_type\",\"Is_Bound_to\"],\"actions\":[\"Create\",\"Mod_internal\",\"Bind\",\"Bind_to\",\"Free\",\"Remove\"],\"binding_state\":[\"ANY\",\"FREE\",\"BOUND\",\"BOUND_TYPE\",\"BOUND_to\"],\"event\":{\"tests\":0,\"actions\":1,\"side_effect_src\":2,\"side_effect_dst\":3,\"connectivity_tests\":4}");
    o.push(',');
    o.push_str("\"simulation_info\":{\"id\":0,\"time\":1,\"event\":2,\"profiling\":3}");
    o.push(',');
    o.push_str("\"step\":[\"Subs\",\"Rule\",\"Pert\",\"Init\",\"Obs\",\"Dummy\"]");
    o.push_str("},\n\"model\":");
    model.write(&mut o);
    o.push_str(",\n\"trace\":[");
    ocaml_compat::ostr::into_bytes(o)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floats() {
        assert_eq!(float_prec_13(0.0), "0.0");
        assert_eq!(float_prec_13(1.5), "1.5");
        assert_eq!(float_prec_13(0.1 + 0.2), "0.3");
        assert_eq!(float_prec_13(1e20), "1e+20");
    }
}
