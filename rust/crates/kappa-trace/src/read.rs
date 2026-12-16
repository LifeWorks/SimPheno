//! The trace readers of `Trace` (core/simulation/trace.ml): `read_step`
//! (and the `Instantiation`/`Agent`/`Simulation_info` streaming readers it
//! uses), `fold_trace`, `fold_trace_file`, `get_headers_from_file`.
//!
//! As in OCaml, the steps are read one by one from the `"trace"` array
//! (`Yojson.Basic.read_sequence`) and handed to the fold function: no JSON
//! tree is built for them (only the `"model"` value is read as a tree, then
//! `Model.of_yojson`). The file is read into memory first; OCaml reads it
//! through a 64 KiB `Lexing` buffer, which changes nothing observable (the
//! error positions are absolute in both).
//!
//! Errors: everything that escapes is an OCaml exception ([`TraceError`]):
//! `Yojson.Json_error` from the lexer (with `File <fname>, line N, bytes
//! A-B:` for files), `Yojson.Basic.Util.Type_error (msg, json)` from
//! `Model.of_yojson` (KaStor prints those as `Json error: "msg" in json`),
//! `Sys_error` when the file cannot be opened or read, and whatever else
//! `Model.of_yojson` raises (`Not_found`, `Failure "tl"`, ...).

use crate::yojson::{Exn, Lb};
use crate::{SimulationInfo, Step};
use kappa_ds::json::Json;
use kappa_ds::json_read::{is_type_error, type_error_payload, EXN};
use kappa_sitegraph::agent::Agent;
use kappa_terms::instantiation::{Action, BindingState, BindingType, Event, Site, Test};
use kappa_terms::model::Model;

/// An OCaml exception escaping a trace reader
#[derive(Debug, Clone, PartialEq)]
pub enum TraceError {
    /// `Yojson.Basic.Util.Type_error (msg, x)`
    TypeError(String, Json),
    /// `Yojson.Json_error msg` (an OCaml string: one char per byte)
    JsonError(String),
    /// any other exception, as `Printexc.to_string` prints it
    Exn(String),
}

impl From<Exn> for TraceError {
    fn from(e: Exn) -> TraceError {
        match e {
            Exn::Json(m) => TraceError::JsonError(ocaml_compat::ostr::of_bytes(&m)),
            e => TraceError::Exn(e.to_ocaml()),
        }
    }
}

impl TraceError {
    /// An error of the `kappa_ds::json_read` readers (`Model.of_yojson`)
    pub fn of_reader(e: String) -> TraceError {
        if is_type_error(&e) {
            if let Some((m, x)) = type_error_payload(&e) {
                return TraceError::TypeError(m, x);
            }
        }
        match e.strip_prefix(EXN) {
            Some(s) => TraceError::Exn(s.to_string()),
            // a `KappaError` as text (`NamedDecls.create` on duplicate names)
            None if e.starts_with("Malformed_Decl(") => {
                TraceError::Exn("Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)".into())
            }
            None if e.starts_with("Internal_Error(") => {
                TraceError::Exn("Kappa_data_structures.ExceptionDefn.Internal_Error(_)".into())
            }
            None => TraceError::Exn(e),
        }
    }

    /// `Printexc.to_string` of the exception
    pub fn to_ocaml(&self) -> String {
        let q = |s: &str| crate::yojson::ocaml_quoted_bytes(&ocaml_compat::ostr::to_bytes(s));
        match self {
            TraceError::TypeError(m, x) => {
                let arg = if matches!(x, Json::Null) { "870828711" } else { "_" };
                format!("Yojson.Basic.Util.Type_error({}, {arg})", q(m))
            }
            TraceError::JsonError(m) => format!("Yojson.Json_error({})", q(m)),
            TraceError::Exn(s) => s.clone(),
        }
    }
}

type R<T> = Result<T, TraceError>;

fn int(lb: &mut Lb) -> R<usize> {
    Ok(lb.read_int()? as usize)
}

/// `Agent.read_json`
fn read_agent(lb: &mut Lb) -> R<Agent> {
    lb.compact_pair(int, int)
}

/// `Instantiation.read_quark Agent.read_json`
fn read_quark(lb: &mut Lb) -> R<Site<Agent>> {
    lb.compact_pair(read_agent, int)
}

/// `Instantiation.read_binding_type`
fn read_binding_type(lb: &mut Lb) -> R<BindingType> {
    lb.compact_pair(int, int)
}

/// `Instantiation.read_test Agent.read_json`
fn read_test(lb: &mut Lb) -> R<Test<Agent>> {
    lb.variant(
        |lb| Ok(lb.read_int()?),
        |lb, tag| match tag {
            0 => Ok(Test::IsHere(lb.next_item(read_agent)?)),
            1 => {
                let s = lb.next_item(read_quark)?;
                let i = lb.next_item(int)?;
                Ok(Test::HasInternal(s, i))
            }
            2 => Ok(Test::IsFree(lb.next_item(read_quark)?)),
            3 => Ok(Test::IsBound(lb.next_item(read_quark)?)),
            4 => {
                let s = lb.next_item(read_quark)?;
                let b = lb.next_item(read_binding_type)?;
                Ok(Test::HasBindingType(s, b))
            }
            5 => {
                let s1 = lb.next_item(read_quark)?;
                let s2 = lb.next_item(read_quark)?;
                Ok(Test::IsBoundTo(s1, s2))
            }
            _ => Err(Exn::json_error("Wrong test").into()),
        },
    )
}

/// `Instantiation.read_action Agent.read_json`
fn read_action(lb: &mut Lb) -> R<Action<Agent>> {
    lb.variant(
        |lb| Ok(lb.read_int()?),
        |lb, tag| match tag {
            0 => {
                let ag = lb.next_item(read_agent)?;
                let info = lb.next_item(|lb| lb.read_list(|lb| lb.compact_pair(int, |lb| lb.option(int))))?;
                Ok(Action::Create(ag, info))
            }
            1 => {
                let s = lb.next_item(read_quark)?;
                let i = lb.next_item(int)?;
                Ok(Action::ModInternal(s, i))
            }
            2 => {
                let s1 = lb.next_item(read_quark)?;
                let s2 = lb.next_item(read_quark)?;
                Ok(Action::Bind(s1, s2))
            }
            3 => {
                let s1 = lb.next_item(read_quark)?;
                let s2 = lb.next_item(read_quark)?;
                Ok(Action::BindTo(s1, s2))
            }
            4 => Ok(Action::Free(lb.next_item(read_quark)?)),
            5 => Ok(Action::Remove(lb.next_item(read_agent)?)),
            _ => Err(Exn::json_error("Wrong action").into()),
        },
    )
}

/// `Instantiation.read_binding_state Agent.read_json`
fn read_binding_state(lb: &mut Lb) -> R<BindingState<Agent>> {
    lb.variant(
        |lb| Ok(lb.read_int()?),
        |lb, tag| match tag {
            0 => Ok(BindingState::Any),
            1 => Ok(BindingState::Free),
            2 => Ok(BindingState::Bound),
            3 => Ok(BindingState::BoundType(lb.next_item(read_binding_type)?)),
            4 => Ok(BindingState::BoundTo(lb.next_item(read_quark)?)),
            _ => Err(Exn::json_error("Wrong binding state").into()),
        },
    )
}

/// `Instantiation.read_event Agent.read_json`
fn read_event(lb: &mut Lb) -> R<Event<Agent>> {
    lb.variant(
        |lb| lb.read_list(|lb| lb.read_list(read_test)),
        |lb, tests| {
            let actions = lb.next_item(|lb| lb.read_list(read_action))?;
            let side_effects_src = lb.next_item(|lb| lb.read_list(|lb| lb.compact_pair(read_quark, read_binding_state)))?;
            let side_effects_dst = lb.next_item(|lb| lb.read_list(read_quark))?;
            let connectivity_tests = lb.next_item(|lb| lb.read_list(read_test))?;
            Ok(Event { tests, actions, side_effects_src, side_effects_dst, connectivity_tests })
        },
    )
}

/// `Simulation_info.read_json Yojson.Basic.read_null`
fn read_simulation_info(lb: &mut Lb) -> R<SimulationInfo<()>> {
    lb.variant(
        |lb| Ok(lb.read_int()?),
        |lb, story_id| {
            let story_time = lb.next_item(|lb| Ok::<_, TraceError>(lb.read_number()?))?;
            let story_event = lb.next_item(|lb| Ok::<_, TraceError>(lb.read_int()?))?;
            lb.next_item(|lb| Ok::<_, TraceError>(lb.read_null()?))?;
            Ok(SimulationInfo { story_id, story_time, story_event, profiling_info: () })
        },
    )
}

/// `Trace.read_step`
pub fn read_step(lb: &mut Lb) -> R<Step> {
    lb.variant(
        |lb| Ok(lb.read_int()?),
        |lb, tag| match tag {
            0 => {
                let a = lb.next_item(int)?;
                let b = lb.next_item(int)?;
                Ok(Step::Subs(a, b))
            }
            1 => {
                let x = lb.next_item(int)?;
                let y = lb.next_item(read_event)?;
                let z = lb.next_item(read_simulation_info)?;
                Ok(Step::Rule(x, std::rc::Rc::new(y), z))
            }
            2 => {
                let x = lb.next_item(|lb| Ok::<_, TraceError>(lb.read_string()?))?;
                let y = lb.next_item(read_event)?;
                let z = lb.next_item(read_simulation_info)?;
                Ok(Step::Pert(ocaml_compat::ostr::of_bytes(&x), std::rc::Rc::new(y), z))
            }
            3 => {
                let l = lb.next_item(|lb| lb.read_list(read_action))?;
                Ok(Step::Init(std::rc::Rc::new(l)))
            }
            4 => {
                let x = lb.next_item(|lb| Ok::<_, TraceError>(lb.read_string()?))?;
                let y = lb.next_item(|lb| lb.read_list(|lb| lb.read_list(read_test)))?;
                let z = lb.next_item(read_simulation_info)?;
                Ok(Step::Obs(ocaml_compat::ostr::of_bytes(&x), std::rc::Rc::new(y), z))
            }
            5 => Ok(Step::Dummy(String::new())),
            _ => Err(Exn::json_error("Invalid step").into()),
        },
    )
}

/// `Trace.step_of_string s` (`Lexing.from_string`, no file name)
pub fn step_of_string(s: &[u8]) -> R<Step> {
    let mut lb = Lb::new(s, None);
    read_step(&mut lb)
}

/// `assert_field ident x`
fn assert_field(ident: &[u8], x: &str) -> R<()> {
    if ident != x.as_bytes() {
        return Err(TraceError::JsonError(format!("trace lacks the field \"{x}\" (at the right place)")));
    }
    Ok(())
}

fn ident(lb: &mut Lb) -> R<Vec<u8>> {
    Ok(lb.read_ident()?)
}

/// `read_trace_headers`: the uuid (`None` when absent or not an integer)
fn read_trace_headers(lb: &mut Lb) -> R<Option<i64>> {
    let id = lb.between_spaces(ident)?;
    let (id2, uuid) = if id == b"uuid" {
        lb.read_colon()?;
        let uuid = lb.between_spaces(|lb| Ok::<_, TraceError>(lb.read_string()?))?;
        let uuid = crate::yojson::ocaml_int_of_string(&uuid);
        (lb.next_item(ident)?, uuid)
    } else {
        (id, None)
    };
    assert_field(&id2, "dict")?;
    lb.read_colon()?;
    lb.between_spaces(|lb| Ok::<_, TraceError>(lb.skip_json()?))?;
    Ok(uuid)
}

/// The `"model"` field: `Model.of_yojson (read_between_spaces read_json)`
fn read_model(lb: &mut Lb) -> R<Model> {
    let id = lb.next_item(ident)?;
    assert_field(&id, "model")?;
    lb.read_colon()?;
    let j = lb.between_spaces(|lb| Ok::<_, TraceError>(lb.read_json()?))?;
    Model::of_yojson(&j).map_err(TraceError::of_reader)
}

/// `Trace.fold_trace f init lex_st lex_buf`: `init env` is called once the
/// model is read, then `f env acc step` on every step, in order. `E`
/// carries both the reader's exceptions and the fold function's.
pub fn fold_trace<A, E: From<TraceError>>(
    lb: &mut Lb,
    mut f: impl FnMut(&Model, A, Step) -> Result<A, E>,
    init: impl FnOnce(&Model) -> Result<A, E>,
) -> Result<(Model, A), E> {
    lb.read_lcurl().map_err(TraceError::from)?;
    read_trace_headers(lb)?;
    let env = read_model(lb)?;
    let id = lb.next_item(ident)?;
    assert_field(&id, "trace")?;
    lb.read_colon().map_err(TraceError::from)?;
    let acc = init(&env)?;
    let out = {
        let env = &env;
        lb.read_space().map_err(TraceError::from)?;
        let out = lb.read_sequence(acc, |lb, acc| -> Result<A, SeqErr<E>> {
            let s = read_step(lb).map_err(|e| SeqErr::User(E::from(e)))?;
            f(env, acc, s).map_err(SeqErr::User)
        });
        let out = match out {
            Ok(o) => o,
            Err(SeqErr::Lexer(e)) => return Err(E::from(TraceError::from(e))),
            Err(SeqErr::User(e)) => return Err(e),
        };
        lb.read_space().map_err(TraceError::from)?;
        out
    };
    match lb.read_object_end() {
        Ok(()) | Err(Exn::EndOfObject) => {}
        Err(e) => return Err(E::from(TraceError::from(e))),
    }
    Ok((env, out))
}

/// The errors inside `read_sequence`: the lexer's or the cell's
enum SeqErr<E> {
    Lexer(Exn),
    User(E),
}

impl<E> From<Exn> for SeqErr<E> {
    fn from(e: Exn) -> Self {
        SeqErr::Lexer(e)
    }
}

/// The content of a file, as `open_in` + reading would see it:
/// `Sys_error "<fname>: <strerror>"` when it cannot be opened,
/// `Sys_error "<strerror>"` when it cannot be read (a directory)
pub fn read_file(fname: &str) -> R<Vec<u8>> {
    use std::io::Read;
    use std::os::unix::ffi::OsStrExt;
    let fb = ocaml_compat::ostr::to_bytes(fname);
    let path = std::path::Path::new(std::ffi::OsStr::from_bytes(&fb));
    // `strerror`: the `Display` of an OS error without " (os error N)"
    let strerror = |e: std::io::Error| {
        let m = e.to_string();
        match m.rfind(" (os error ") {
            Some(i) => m[..i].to_string(),
            None => m,
        }
    };
    let sys_error = |m: &[u8]| TraceError::Exn(format!("Sys_error({})", crate::yojson::ocaml_quoted_bytes(m)));
    let mut file = std::fs::File::open(path).map_err(|e| {
        let mut m = fb.to_vec();
        m.extend_from_slice(b": ");
        m.extend_from_slice(strerror(e).as_bytes());
        sys_error(&m)
    })?;
    let mut v = Vec::new();
    file.read_to_end(&mut v).map_err(|e| sys_error(strerror(e).as_bytes()))?;
    Ok(v)
}

/// `Trace.fold_trace_file f init fname`
pub fn fold_trace_file<A, E: From<TraceError>>(
    fname: &str,
    f: impl FnMut(&Model, A, Step) -> Result<A, E>,
    init: impl FnOnce(&Model) -> Result<A, E>,
) -> Result<(Model, A), E> {
    let data = read_file(fname)?;
    let fb = ocaml_compat::ostr::to_bytes(fname);
    let mut lb = Lb::new(&data, Some(&fb));
    lb.read_space().map_err(TraceError::from)?;
    let out = fold_trace(&mut lb, f, init)?;
    lb.read_space().map_err(TraceError::from)?;
    Ok(out)
}

/// `Trace.get_headers_from_file fname`: the uuid and the model
pub fn get_headers_from_file(fname: &str) -> R<(Option<i64>, Model)> {
    let data = read_file(fname)?;
    let fb = ocaml_compat::ostr::to_bytes(fname);
    let mut lb = Lb::new(&data, Some(&fb));
    lb.read_lcurl()?;
    let uuid = read_trace_headers(&mut lb)?;
    let env = read_model(&mut lb)?;
    Ok((uuid, env))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::{string_of_step, SimulationInfo};

    fn info() -> SimulationInfo<()> {
        SimulationInfo { story_id: 3, story_time: 0.125, story_event: 7, profiling_info: () }
    }

    #[test]
    fn write_then_read() {
        let ev = Event {
            tests: vec![vec![Test::IsHere((1, 0)), Test::HasInternal(((1, 0), 2), 1)], vec![]],
            actions: vec![
                Action::Create((5, 2), vec![(0, None), (1, Some(3))]),
                Action::BindTo(((1, 0), 0), ((5, 2), 1)),
                Action::Remove((4, 1)),
            ],
            side_effects_src: vec![(((2, 1), 0), BindingState::BoundType((3, 1))), (((2, 1), 1), BindingState::Any)],
            side_effects_dst: vec![((7, 0), 2)],
            connectivity_tests: vec![Test::IsBoundTo(((1, 0), 0), ((2, 1), 1))],
        };
        let steps = vec![
            Step::Subs(1, 2),
            Step::Rule(4, std::rc::Rc::new(ev.clone()), info()),
            Step::Pert("p\"q".into(), std::rc::Rc::new(ev), info()),
            Step::Init(std::rc::Rc::new(vec![Action::Create((0, 0), vec![]), Action::Free(((0, 0), 1))])),
            Step::Obs("o".into(), std::rc::Rc::new(vec![vec![Test::IsFree(((0, 0), 1))], vec![]]), info()),
            Step::Dummy(String::new()),
        ];
        for s in &steps {
            let w = string_of_step(s);
            let back = step_of_string(&ocaml_compat::ostr::to_bytes(&w)).unwrap();
            assert_eq!(&back, s, "{w}");
        }
    }

    #[test]
    fn errors() {
        let e = |s: &str| step_of_string(s.as_bytes()).unwrap_err().to_ocaml();
        assert_eq!(e("[7]"), "Yojson.Json_error(\"Invalid step\")");
        assert_eq!(e("[0,1"), "Yojson.Json_error(\"Line 1, bytes 3-4:\\nUnexpected end of input\")");
        assert_eq!(e("[3,[[9]]]"), "Yojson.Json_error(\"Wrong action\")");
        assert_eq!(
            e("[0,1,x]"),
            "Yojson.Json_error(\"Line 1, bytes 5-7:\\nExpected integer but found 'x]'\")"
        );
    }
}
