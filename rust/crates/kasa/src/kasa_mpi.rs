//! Port of core/KaSa_rep/export/kasa_mpi.ml (the message protocol of
//! `KaSaAgent`, core/agents/KaSaAgent.ml) on top of `Export_to_json`
//! (export_to_json.ml: [`crate::export_api`]).
//!
//! A request is `{"id":N,"data":request}` (the two fields in either order,
//! nothing else); the answer is `{"id":N,"code":"SUCCESS","data":...}`, or
//! `"code":"ERROR"` with the error log of the session
//! (`Exception_without_parameter.to_json`) once any error has been logged:
//! the session keeps its errors until the next `INIT`. An exception that
//! escapes an analysis ends the agent (`Fatal error: exception ...`, exit
//! 2), as the OCaml one dies in `Lwt_main.run`.

use crate::export_api as api;
use crate::Fatal;
use kappa_ds::json::Json;
use kappa_kasa::public_data::AccuracyLevel;
use kappa_kasa::public_data_json as pj;
use kappa_kasa::remanent_state::State;
use kappa_params::exception_without_parameter as ewp;
use kappa_params::exn::Exn;

/// `Export_to_json.init ?compil ()` (`called_from:Server`)
fn init(compil: kappa_grammar::ast::ParsingCompil) -> Result<State, Fatal> {
    crate::export_to::init_server(compil)
}

/// The agent: `gState`
pub struct Agent {
    state: Option<State>,
}

/// What a message does
pub enum Outcome {
    Response(Json),
    /// an exception escapes: its `Printexc` text
    Fatal(String),
}

fn fatal_text(f: Fatal) -> String {
    match f {
        Fatal::Exn(e) => e.to_printexc(),
        Fatal::Text(t) => t,
        Fatal::Exit(n) => format!("Stdlib.Exit({n})"),
        Fatal::Diverges => "Diverges".into(),
    }
}

/// `Exception_without_parameter.to_json (add_uncaught_error
/// (build_uncaught_exception ~file_name:"kasa_mpi" ?message e) empty)`
fn exception_json(message: Option<String>, e: Exn) -> Json {
    let u = ewp::build_uncaught_exception(Some("kasa_mpi".into()), message, e);
    ewp::to_json(&ewp::add_uncaught_error(None, u, &ewp::empty_exceptions_caught_and_uncaught()))
}

/// `send_exception post ?id e`
fn send_exception(id: Option<i64>, e: Exn) -> Json {
    let mut l = Vec::new();
    if let Some(id) = id {
        l.push(("id".to_string(), Json::Int(id)));
    }
    l.push(("code".to_string(), Json::str("ERROR")));
    l.push(("data".to_string(), exception_json(None, e)));
    Json::Assoc(l)
}

/// `unpack_request text`
fn unpack_request(text: &[u8]) -> Option<(i64, Json)> {
    let j = kasim::agent::yojson::Lb::new(text).basic_from_string().ok()?;
    match j {
        Json::Assoc(mut l) if l.len() == 2 => match (&l[0], &l[1]) {
            ((k1, Json::Int(id)), (k2, _)) if k1 == "id" && k2 == "data" => {
                let id = *id;
                Some((id, l.remove(1).1))
            }
            ((k1, _), (k2, Json::Int(id))) if k1 == "data" && k2 == "id" => {
                let id = *id;
                Some((id, l.remove(0).1))
            }
            _ => None,
        },
        _ => None,
    }
}

/// a request: its name and its arguments (`List [String name; args...]`
/// or `String name`, `None`: the plain string form)
fn request(data: &Json) -> Option<(&str, Option<&[Json]>)> {
    match data {
        Json::String(s) => Some((s.as_str(), None)),
        Json::List(l) => match l.first() {
            Some(Json::String(s)) => Some((s.as_str(), Some(&l[1..]))),
            _ => None,
        },
        _ => None,
    }
}

type R<T> = Result<T, Fatal>;

/// a reader error escaping
fn jerr<T>(r: kappa_ds::json_read::JResult<T>) -> R<T> {
    r.map_err(api::jfatal)
}

impl Default for Agent {
    fn default() -> Self {
        Self::new()
    }
}

impl Agent {
    /// `gState := init ~compil:Ast.empty_compil ()`
    pub fn new() -> Agent {
        Agent { state: None }
    }

    fn take(&mut self) -> R<State> {
        match self.state.take() {
            Some(s) => Ok(s),
            None => init(kappa_grammar::ast::empty_compil()),
        }
    }

    /// `send_response post id x`
    fn send_response(&self, id: i64, x: Json) -> Json {
        let errors = match &self.state {
            Some(s) => s.errors.clone(),
            None => ewp::empty_exceptions_caught_and_uncaught(),
        };
        if ewp::is_empty_exceptions_caught_and_uncaught(&errors) {
            Json::assoc(vec![("id", Json::Int(id)), ("code", Json::str("SUCCESS")), ("data", x)])
        } else {
            Json::assoc(vec![("id", Json::Int(id)), ("code", Json::str("ERROR")), ("data", ewp::to_json(&errors))])
        }
    }

    /// run `f` on `gState`, store the new state, answer
    fn run(&mut self, id: i64, f: impl FnOnce(State) -> R<(State, Json)>) -> R<Json> {
        let state = self.take()?;
        let (state, x) = f(state)?;
        self.state = Some(state);
        Ok(self.send_response(id, x))
    }

    /// `on_message post text`
    pub fn on_message(&mut self, text: &[u8]) -> Outcome {
        // the initial state is made when the module is initialised
        if self.state.is_none() {
            match init(kappa_grammar::ast::empty_compil()) {
                Ok(s) => self.state = Some(s),
                Err(f) => return Outcome::Fatal(fatal_text(f)),
            }
        }
        // an OCaml exception raised inside an analysis escapes too
        match kappa_params::exception::catch(|| self.on_message_r(text)) {
            Ok(Ok(j)) => Outcome::Response(j),
            Ok(Err(f)) => Outcome::Fatal(fatal_text(f)),
            Err(e) => Outcome::Fatal(e.to_printexc()),
        }
    }

    fn on_message_r(&mut self, text: &[u8]) -> R<Json> {
        let Some((id, data)) = unpack_request(text) else {
            let message = format!(
                "Not a valid {{ id : _int_, data : ... }} JSON message: {}",
                ocaml_compat::ostr::of_bytes(text)
            );
            return Ok(Json::assoc(vec![("code", Json::str("ERROR")), ("data", exception_json(Some(message), Exn::Exit))]));
        };
        let invalid = |data: &Json| send_exception(Some(id), Exn::TypeError("Invalid KaSa request".into(), data.clone()));
        let Some((name, args)) = request(&data) else { return Ok(invalid(&data)) };
        let acc = |j: &Json| jerr(pj::accuracy_of_json(j));
        let opt_int = |j: &Json| jerr(kappa_ds::json_read::to_option(j, |x| pj::to_int_msg(x, "bad int")));
        let opt_origin = |j: &Json| jerr(kappa_ds::json_read::to_option(j, pj::short_influence_node_of_json));
        let a: &[Json] = args.unwrap_or(&[]);
        let plain = args.is_none() || a.is_empty();
        match (name, a.len()) {
            ("INIT", 1) if args.is_some() => {
                let r = kappa_grammar::ast::compil_of_json(&a[0])
                    .map_err(|e| Fatal::Exn(Exn::of_json_read_error(&e)))
                    .and_then(init);
                match r {
                    Ok(s) => {
                        self.state = Some(s);
                        Ok(self.send_response(id, Json::Null))
                    }
                    Err(Fatal::Exn(e)) => Ok(send_exception(Some(id), e)),
                    Err(f) => Err(f),
                }
            }
            ("CONTACT_MAP", 1) if args.is_some() => {
                let level = acc(&a[0])?;
                self.run(id, |s| {
                    let (s, cm) = api::get_contact_map(level, s)?;
                    Ok((s, pj::contact_map_to_json(level, &cm)))
                })
            }
            ("CONTACT_MAP", 0) if plain => self.run(id, |s| {
                let (s, cm) = api::get_contact_map(AccuracyLevel::Low, s)?;
                Ok((s, pj::contact_map_to_json(AccuracyLevel::Low, &cm)))
            }),
            ("INFLUENCE_MAP", 5) if args.is_some() => {
                let level = acc(&a[0])?;
                let fwd = opt_int(&a[1])?;
                let bwd = opt_int(&a[2])?;
                let total = jerr(pj::to_int_msg(&a[3], "bad int"))?;
                let origin = opt_origin(&a[4])?;
                self.run(id, |s| api::json_local_influence_map(level, fwd, bwd, total, origin, s))
            }
            ("INFLUENCE_MAP", 4) if args.is_some() => {
                let fwd = opt_int(&a[0])?;
                let bwd = opt_int(&a[1])?;
                let total = jerr(pj::to_int_msg(&a[2], "bad int"))?;
                let origin = opt_origin(&a[3])?;
                self.run(id, |s| api::json_local_influence_map(AccuracyLevel::Low, fwd, bwd, total, origin, s))
            }
            ("INFLUENCE_MAP", 1) if args.is_some() => {
                let level = acc(&a[0])?;
                self.run(id, |s| {
                    let (s, im) = api::get_influence_map(level, s)?;
                    Ok((s, pj::influence_map_to_json(level, &im)))
                })
            }
            ("INFLUENCE_MAP", 0) if plain => self.run(id, |s| {
                let (s, im) = api::get_influence_map(AccuracyLevel::Low, s)?;
                Ok((s, pj::influence_map_to_json(AccuracyLevel::Low, &im)))
            }),
            ("INFLUENCE_MAP_ORIGINAL_NODE", 0) if plain => self.run(id, api::default_origin_of_influence_map),
            ("INFLUENCE_MAP_NEXT_NODE", 1) if args.is_some() => {
                let origin = opt_origin(&a[0])?;
                self.run(id, |s| api::next_node_in_influence_map(s, origin))
            }
            ("INFLUENCE_MAP_PREVIOUS_NODE", 1) if args.is_some() => {
                let origin = opt_origin(&a[0])?;
                self.run(id, |s| api::previous_node_in_influence_map(s, origin))
            }
            ("INFLUENCE_MAP_ALL_NODES", 1) if args.is_some() => {
                let level = acc(&a[0])?;
                self.run(id, |s| {
                    let (s, nodes) = api::get_all_nodes_of_influence_map(level, s)?;
                    Ok((s, pj::nodes_of_influence_map_to_json(level, &nodes)))
                })
            }
            ("INFLUENCE_MAP_ALL_NODES", 0) if plain => self.run(id, |s| {
                let (s, nodes) = api::get_all_nodes_of_influence_map(AccuracyLevel::Low, s)?;
                Ok((s, pj::nodes_of_influence_map_to_json(AccuracyLevel::Low, &nodes)))
            }),
            ("INFLUENCE_MAP_NODES_LOCATION", 0) if plain => self.run(id, |s| {
                let (s, l) = api::get_pos_of_rules_and_vars(s)?;
                Ok((s, pj::pos_of_rules_and_vars_to_json(&l)))
            }),
            ("DEAD_RULES", 0) if plain => self.run(id, |s| {
                let (s, l) = api::get_dead_rules(s)?;
                Ok((s, pj::dead_rules_to_json(&l)))
            }),
            ("DEAD_AGENTS", 0) if plain => self.run(id, |s| {
                let (s, l) = api::get_dead_agents(s)?;
                Ok((s, pj::json_of_dead_agents(&l)))
            }),
            ("CONDITIONALLY_DEAD_RULES", 0) if plain => self.run(id, |s| {
                let (s, l) = api::get_conditionally_dead_rules(s)?;
                Ok((s, pj::conditionally_dead_rules_to_json(&l)))
            }),
            ("CONDITIONALLY_DEAD_AGENTS", 0) if plain => self.run(id, |s| {
                let (s, l) = api::get_conditionally_dead_agents(s)?;
                Ok((s, pj::conditionally_dead_agents_to_json(&l)))
            }),
            ("NON_WEAKLY_REVERSIBLE_TRANSITIONS", 0) if plain => self.run(id, |s| {
                let (s, l) = api::get_separating_transitions(s)?;
                Ok((s, pj::separating_transitions_to_json(&l)))
            }),
            ("CONSTRAINTS", 0) if plain => self.run(id, api::get_constraints_list_to_json),
            ("POLYMERS", 1) if args.is_some() => {
                let cm = acc(&a[0])?;
                self.run(id, |s| {
                    let (s, scc) = api::get_scc_decomposition(cm, AccuracyLevel::Low, s)?;
                    Ok((s, pj::scc_to_json(cm, AccuracyLevel::Low, &scc)))
                })
            }
            ("POLYMERS", 2) if args.is_some() => {
                let cm = acc(&a[0])?;
                let scc_level = acc(&a[1])?;
                self.run(id, |s| {
                    let (s, scc) = api::get_scc_decomposition(cm, scc_level, s)?;
                    Ok((s, pj::scc_to_json(cm, scc_level, &scc)))
                })
            }
            ("POLYMERS", 0) if plain => self.run(id, |s| {
                let (s, scc) = api::get_scc_decomposition(AccuracyLevel::Low, AccuracyLevel::Low, s)?;
                Ok((s, pj::scc_to_json(AccuracyLevel::Low, AccuracyLevel::Low, &scc)))
            }),
            _ => Ok(invalid(&data)),
        }
    }
}

/// `Lwt_io.stdout`: a 4096-byte buffer written to the file descriptor
/// (not through the `stdout` channel of `Printf` / `Format`, whose buffer
/// is separate) when full and when the agent waits for input
#[derive(Default)]
struct LwtStdout(Vec<u8>);

impl LwtStdout {
    fn print(&mut self, s: &[u8]) {
        self.0.extend_from_slice(s);
        // every full 4096-byte buffer is written at once (linear: the
        // chunks are written in place, the rest is kept)
        let n = self.0.len() / 4096 * 4096;
        if n > 0 {
            for chunk in self.0[..n].chunks(4096) {
                kasim::agent::write_all(1, chunk);
            }
            self.0.drain(..n);
        }
    }

    fn flush(&mut self) {
        let b = std::mem::take(&mut self.0);
        kasim::agent::write_all(1, &b);
    }
}

/// `KaSaAgent`: the exit code
pub fn agent_main() -> i32 {
    const CLI: kasim::agent::AgentCli = kasim::agent::AgentCli { usage_msg: "Kappa Static Analyser agent", app_args: false };
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // `gState` is made when the module is initialised, before `Arg.parse`
    api::set_api_views(true);
    kappa_logging::channel::init_ocaml_channels();
    let mut agent = Agent::new();
    let delimiter = match kasim::agent::parse_agent_args(&CLI, &argv) {
        Ok(d) => d,
        Err(code) => return code,
    };
    let mut message: Vec<u8> = Vec::new();
    let mut lwt = LwtStdout::default();
    loop {
        // Lwt's auto-flusher writes `Lwt_io.stdout` out while the agent
        // waits for input; the responses go through its 4096-byte buffer
        // (a full buffer is written at once), the loggers through `Format`
        lwt.flush();
        let Some(data) = kasim::agent::read_stdin() else {
            lwt.flush();
            kappa_logging::channel::at_exit();
            return 0;
        };
        for c in data {
            if c != delimiter {
                message.push(c);
                continue;
            }
            let m = std::mem::take(&mut message);
            match agent.on_message(&m) {
                Outcome::Response(j) => {
                    let mut b = ocaml_compat::ostr::into_bytes(j.to_compact_string());
                    b.push(delimiter);
                    lwt.print(&b);
                }
                Outcome::Fatal(e) => {
                    lwt.flush();
                    kappa_logging::channel::at_exit();
                    kasim::agent::write_all(2, format!("Fatal error: exception {e}\n").as_bytes());
                    return 2;
                }
            }
        }
    }
}
