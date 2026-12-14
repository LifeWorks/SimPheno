//! Port of `Kappa_facade` (core/api/kappa_facade.ml): one parsed model and
//! the simulation run on it.
//!
//! OCaml runs the simulation as an Lwt thread that yields
//! (`Lwt.pause`) every 0.1s of CPU time (`Sys.time`); here the thread is
//! a [`RunTask`] that the agent's loop resumes ([`Facade::resume`]) when
//! no request is waiting, with the same CPU-time slices. The parse
//! (`Eval.compile`, which also yields in OCaml) and
//! `Eval.build_initial_state` are run to completion at once: in OCaml
//! the requests that may arrive in between only see the result.

use super::proto::{Message, SimParam};
use crate::evaluator::{self, Held, Parts};
use crate::outputs::Colors;
use kappa_ds::error::KappaError;
use kappa_grammar::ast::{ParsingCompil, SyntaxVersion};
use kappa_grammar::configuration::{self, Configuration, Period};
use kappa_grammar::eval::{self, Init};
use kappa_grammar::lkappa_compiler;
use kappa_ds::nbr::Nbr;
use kappa_sim::counter::Counter;
use kappa_sim::data::{CounterWarning, Data, DinData, Snapshot};
use kappa_sim::rule_interpreter::Graph;
use kappa_sim::state_interpreter::{build_initial_state_or_back, observables_values, State};
use kappa_terms::alg_expr::BoolExpr;
use kappa_terms::contact_map::ContactMap;
use kappa_terms::model::Model;
use kappa_terms::pattern::SharingLevel;
use kappa_terms::primitives::PBoolExpr;
use ocaml_compat::format::{BoxType, Formatter};
use ocaml_compat::random::State as Random;
use std::collections::BTreeMap;
use std::rc::Rc;

/// `system_process#min_run_duration ()` of KaSimAgent
const MIN_RUN_DURATION: f64 = 0.1;

/// `Sys.time ()`
pub fn sys_time() -> f64 {
    crate::progress::sys_time()
}

/// `catch_error`: the message of an exception
pub fn catch_error(e: &KappaError) -> Message {
    match e {
        KappaError::SyntaxError(m, l) | KappaError::MalformedDecl(m, l) | KappaError::InternalError(m, l) => {
            Message { text: ocaml_compat::ostr::of_bytes(m), range: Some(l.clone()) }
        }
        KappaError::InvalidArgument(s) => Message::new(format!("Runtime error {s}")),
        e => Message::new(e.to_string()),
    }
}

/// The text of the parse failure of a standalone entry: `Ok` for the
/// `Syntax_Error` that `start`/`continue`/`perturbation` catch themselves,
/// `Err` for the exceptions that go to `catch_error`
fn parse_failure(o: kappa_grammar::driver::ParseOutcome) -> Result<Message, KappaError> {
    use kappa_grammar::driver::ParseOutcome;
    match o {
        ParseOutcome::Errors(mut l) if !l.is_empty() => {
            let (m, loc) = l.swap_remove(0);
            Ok(Message { text: ocaml_compat::ostr::of_bytes(&m), range: Some(loc) })
        }
        ParseOutcome::InternalError(m, l) => Err(KappaError::InternalError(m, l)),
        ParseOutcome::Escaped(s) if s == "Parse_error" => Err(KappaError::Exn("Stdlib.Parsing.Parse_error".into())),
        ParseOutcome::Escaped(s) => Err(KappaError::Failure(s)),
        o => Err(KappaError::Exn(format!("{o:?}"))),
    }
}

/// A log formatter's text, with the warnings whose OCaml printer reads the
/// counter rendered at the end of the current simulation step
#[derive(Default)]
pub struct LogBuf {
    pub bytes: Vec<u8>,
    pending: Vec<(usize, CounterWarning)>,
}

impl LogBuf {
    fn push(&mut self, b: &[u8]) {
        self.bytes.extend_from_slice(b);
    }

    fn line(&mut self, s: &str) {
        self.bytes.extend(ocaml_compat::ostr::to_bytes(s).iter());
        self.bytes.push(b'\n');
    }

    fn render(&mut self, time: f64, event: i64) {
        for (at, w) in std::mem::take(&mut self.pending).into_iter().rev() {
            let r = w.render(time, event);
            self.bytes.splice(at..at, r);
        }
    }
}

/// A flux map and the rule names of the model it was stopped on
pub struct Din {
    pub data: DinData,
    pub end: f64,
    pub rules: Vec<String>,
}

/// What `outputs t` stores
#[derive(Default)]
pub struct Sink {
    pub log: LogBuf,
    /// `interactive_outputs log_form t`: the messages go there instead
    redirect: Option<LogBuf>,
    pub legend: Vec<String>,
    /// oldest line first (`plot_series` is newest first)
    pub series: Vec<Vec<Option<f64>>>,
    pub snapshots: BTreeMap<String, Snapshot>,
    /// oldest first (`dins` is newest first)
    pub dins: Vec<(String, Din)>,
    /// lines oldest first
    pub files: BTreeMap<String, Vec<String>>,
    pub trace: Vec<u8>,
}

impl Sink {
    fn logbuf(&mut self) -> &mut LogBuf {
        match &mut self.redirect {
            Some(b) => b,
            None => &mut self.log,
        }
    }

    /// `outputs t d` (and `interactive_outputs` when redirected)
    fn go(&mut self, env: &Model, d: Data) {
        match d {
            Data::Din(name, data, end) => {
                let rules = crate::printers::ast_rule_names(env).unwrap_or_default();
                self.dins.push((name, Din { data, end, rules }));
            }
            Data::DeltaActivities(..) | Data::Species(..) => {}
            Data::Plot(v) => self.series.push(v.into_iter().map(Nbr::to_float).collect()),
            Data::Print(None, text) => self.logbuf().line(&text),
            Data::Print(Some(na), text) => self.files.entry(na).or_default().push(text),
            Data::Snapshot(filename, s) => {
                let name = find_available_name(|x| self.snapshots.contains_key(x), &filename, &s.event.to_string());
                self.snapshots.insert(name, s);
            }
            Data::Log(s) => self.logbuf().line(&s),
            Data::Warning(w) => self.logbuf().push(&w),
            Data::CounterWarning(c) => {
                let b = self.logbuf();
                let at = b.bytes.len();
                b.pending.push((at, c));
            }
            Data::TraceStep(st) => {
                if !self.trace.is_empty() {
                    self.trace.push(b',');
                }
                self.trace.extend_from_slice(&st);
            }
        }
    }
}

/// `Tools.find_available_name ~already_there name ~facultative ~ext:None`
fn find_available_name(already_there: impl Fn(&str) -> bool, name: &str, facultative: &str) -> String {
    let base0 = crate::kappa_files::remove_extension(name);
    let ext = &name[base0.len()..];
    let base = crate::kappa_files::chop_suffix_or_extension(name, ext);
    if !already_there(&format!("{base}{ext}")) {
        return format!("{base}{ext}");
    }
    let base2 = if facultative.is_empty() { base } else { format!("{base}_{facultative}") };
    if !already_there(&format!("{base2}{ext}")) {
        return format!("{base2}{ext}");
    }
    let mut v = 0;
    while already_there(&format!("{base2}~{v}{ext}")) {
        v += 1;
    }
    format!("{base2}~{v}{ext}")
}

/// `Data.init_plot env`: the legend
fn init_plot(env: &Model) -> Vec<String> {
    env.observables
        .iter()
        .map(|(o, _)| {
            let mut f = Formatter::new();
            f.open_box_gen(0, BoxType::Box);
            let _ = kappa_terms::kappa_printer::alg_expr(&mut f, false, Some(env), o);
            f.close_box();
            f.print_flush();
            ocaml_compat::ostr::of_bytes(&f.take_buffer())
        })
        .collect()
}

/// A paused `run_simulation` thread (its `rstop`)
pub struct RunTask {
    rstop: bool,
}

/// `Kappa_facade.t`
pub struct Facade {
    pub is_running: bool,
    pub run_finalize: bool,
    pause_condition: PBoolExpr,
    parsed_seed: Option<i64>,
    dump_if_deadlocked: bool,
    max_consecutive_clash: i64,
    sharing: SharingLevel,
    /// the counter while there is no simulation (then it is in `held`)
    counter0: Counter,
    pub sink: Sink,
    pub inputs: Vec<u8>,
    contact_map: ContactMap,
    pub env: Model,
    held: Held,
    init_l: Vec<Init>,
    lastyield: f64,
    pub error_messages: Vec<Message>,
}

/// `Kappa_facade.parse` failing: the messages (`Err`) or an exception
/// escaping the agent (`Configuration.parse` is called outside of the
/// `Lwt.catch`)
pub enum ParseError {
    Messages(Vec<Message>),
    Fatal(String),
}

impl Facade {
    /// `Kappa_facade.parse ~patternSharing ast var_overwrite`
    pub fn parse(sharing: SharingLevel, ast: &ParsingCompil, var_overwrite: &[(String, Nbr)]) -> Result<Facade, ParseError> {
        let (conf, _, _, _): (Configuration, _, _, _) = configuration::parse(&ast.configurations)
            .map_err(|e| ParseError::Fatal(fatal_text(&e)))?;
        let mut log = LogBuf::default();
        let r = (|| {
            let d = {
                let mut warning = |pos: &kappa_ds::loc::Loc, pr: &mut dyn FnMut(&mut Formatter)| {
                    log.push(&kappa_sim::data::render_warning(Some(pos), pr));
                };
                lkappa_compiler::compil_of_ast(&mut warning, false, SyntaxVersion::V4, var_overwrite, ast.clone())?
            };
            let lastyield = sys_time();
            let (env, _, init_l) = {
                // warnings and logs both go to log_form, in their order
                let order = std::cell::RefCell::new(Vec::<Vec<u8>>::new());
                let mut warning2 = |pos: &kappa_ds::loc::Loc, pr: &mut dyn FnMut(&mut Formatter)| {
                    order.borrow_mut().push(kappa_sim::data::render_warning(Some(pos), pr));
                };
                let mut logf = |s: &str| {
                    let mut b = ocaml_compat::ostr::to_bytes(s).into_owned();
                    b.push(b'\n');
                    order.borrow_mut().push(b);
                };
                let r = eval::compile(
                    &mut warning2,
                    &mut logf,
                    sharing,
                    false,
                    false,
                    None,
                    None,
                    None,
                    Rc::new(d.agents_sig.clone()),
                    Rc::new(d.counters_info.clone()),
                    &d.token_names,
                    &d.contact_map,
                    &d.result,
                );
                for b in order.into_inner() {
                    log.push(&b);
                }
                r?
            };
            let counter = Counter::create(Some(0.), Some(0), None, None, Period::DT(1.), env.nb_rules());
            let mut f = Formatter::new();
            kappa_sim::model_print::print_initial_inputs(&mut f, None, &conf, &env, &init_l)?;
            f.print_flush();
            let inputs = f.take_buffer();
            Ok::<_, KappaError>((d.contact_map, env, init_l, counter, inputs, lastyield))
        })();
        let (contact_map, env, init_l, counter, inputs, lastyield) = r.map_err(|e| ParseError::Messages(vec![catch_error(&e)]))?;
        let sink = Sink { log, legend: init_plot(&env), ..Sink::default() };
        Ok(Facade {
            is_running: false,
            run_finalize: false,
            pause_condition: BoolExpr::False,
            parsed_seed: conf.seed,
            dump_if_deadlocked: conf.dump_if_deadlocked,
            max_consecutive_clash: conf.max_consecutive_clash,
            sharing,
            counter0: counter,
            sink,
            inputs,
            contact_map,
            env,
            held: Held::empty(),
            init_l,
            lastyield,
            error_messages: Vec::new(),
        })
    }

    fn counter(&self) -> &Counter {
        match self.held.parts() {
            Ok(p) => &p.counter,
            Err(_) => &self.counter0,
        }
    }

    fn take_counter(&mut self) -> Counter {
        match self.held.take() {
            Some(p) => p.counter,
            None => std::mem::replace(&mut self.counter0, Counter::create(None, None, None, None, Period::DT(1.), 0)),
        }
    }

    /// `reinitialize ~outputs random_state t`
    fn reinitialize(&mut self, random_state: &Random) -> Result<(), KappaError> {
        let mut counter = self.take_counter();
        counter.reinitialize();
        self.is_running = false;
        self.run_finalize = false;
        self.pause_condition = BoolExpr::False;
        self.sink.legend = init_plot(&self.env);
        self.sink.series.clear();
        self.sink.snapshots.clear();
        self.sink.dins.clear();
        self.sink.files.clear();
        self.error_messages.clear();
        let env = &self.env;
        let sink = &mut self.sink;
        let mut out = |d: Data| sink.go(env, d);
        let graph = match Graph::empty(&mut out, false, random_state.clone(), env, &counter) {
            Ok(g) => g,
            Err(e) => {
                self.counter0 = counter;
                return Err(e);
            }
        };
        let state = match State::empty(false, &counter, env) {
            Ok(s) => s,
            Err(e) => {
                self.counter0 = counter;
                return Err(e);
            }
        };
        self.held = Held::new(Parts {
            graph,
            state,
            counter,
            debug_mode: false,
            max_consecutive_clash: self.max_consecutive_clash,
            dump_if_deadlocked: self.dump_if_deadlocked,
        });
        Ok(())
    }

    /// `Evaluator.get_pause_criteria` on the simulation, updating `env`
    /// and the pause condition
    fn set_pause(&mut self, b: &kappa_ds::loc::Annoted<BoolExpr<kappa_grammar::ast::Mixture, String>>) -> Result<(), KappaError> {
        let env = &self.env;
        let sink = &mut self.sink;
        let mut out = |d: Data| sink.go(env, d);
        let graph = &mut self.held.parts_mut()?.graph;
        graph.checkpoint();
        let r = evaluator::get_pause_criteria(false, &mut out, self.sharing, SyntaxVersion::V4, &self.contact_map, env, graph, b);
        let (env2, b2) = match r {
            Ok(x) => {
                graph.commit();
                x
            }
            Err(e) => {
                graph.rollback();
                return Err(e);
            }
        };
        if let Some(e) = env2 {
            self.env = e;
        }
        self.pause_condition = b2.0;
        Ok(())
    }

    /// `Kappa_facade.start`: the seed (and the started thread)
    pub fn start(&mut self, p: &SimParam, global: &mut Colors) -> (Result<i64, Vec<Message>>, Option<RunTask>) {
        let seed = match p.seed {
            Some(user_seed) => {
                self.sink.log.line(&format!("User-set seed used for simulation: {user_seed}"));
                if let Some(ps) = self.parsed_seed {
                    self.sink.log.line(&format!("WARNING: ignored seed from parsing: {ps}"));
                }
                user_seed
            }
            None => match self.parsed_seed {
                Some(ps) => {
                    self.sink.log.line(&format!("Parsed seed set for simulation: {ps}"));
                    ps
                }
                None => {
                    global.random = self_init();
                    let s = global.random.bits();
                    self.sink.log.line(&format!("Random seed used for simulation: {s}"));
                    s
                }
            },
        };
        let random_state = Random::make(&[seed]);
        let r = (|| {
            self.reinitialize(&random_state)?;
            let pause = match kappa_grammar::driver::standalone_bool_expr(&ocaml_compat::ostr::to_bytes(&p.pause_condition)) {
                Ok(b) => b,
                Err(o) => return Ok(Err(parse_failure(o)?)),
            };
            self.set_pause(&pause)?;
            self.counter_mut()?.set_plot_period(Period::DT(p.plot_period));
            Ok::<_, KappaError>(Ok(()))
        })();
        match r {
            Err(e) => {
                let m = catch_error(&e);
                self.error_messages = vec![m.clone()];
                (Err(vec![m]), None)
            }
            Ok(Err(m)) => (Err(vec![m]), None),
            Ok(Ok(())) => {
                // Lwt.async (build_initial_state ... >>= run_simulation)
                let task = match self.build(p.store_trace, random_state) {
                    Ok(stop) => self.run_simulation(stop),
                    Err(e) => {
                        self.error_messages = vec![catch_error(&e)];
                        None
                    }
                };
                (Ok(seed), task)
            }
        }
    }

    fn counter_mut(&mut self) -> Result<&mut Counter, KappaError> {
        Ok(&mut self.held.parts_mut()?.counter)
    }

    /// `Eval.build_initial_state` and the first plot line: whether the
    /// simulation must stop
    fn build(&mut self, with_trace: bool, random_state: Random) -> Result<bool, KappaError> {
        let parts = self.held.take().ok_or_else(|| KappaError::Failure("No rule interpreter info ready: simulation not started properly".into()))?;
        let env = &self.env;
        let sink = &mut self.sink;
        let mut out = |d: Data| sink.go(env, d);
        match build_initial_state_or_back(
            &mut out,
            false,
            parts.counter,
            env,
            with_trace,
            false,
            random_state,
            &self.init_l,
            self.max_consecutive_clash,
            self.dump_if_deadlocked,
        ) {
            Ok((sim, stop)) => {
                let (t, e) = (sim.counter.current_time(), sim.counter.current_event());
                let first = observables_values(env, &sim.graph, &sim.counter, None);
                self.held = Held::new(Parts::of_sim(sim));
                self.sink.log.render(t, e);
                let first = first?;
                self.sink.series.push(first.into_iter().map(Nbr::to_float).collect());
                Ok(stop)
            }
            Err(b) => {
                let (e, counter, random_state) = *b;
                // OCaml: the counter and the random state are those of
                // `t`, shared with the graph of `reinitialize`
                let mut graph = parts.graph;
                graph.imp.random_state = random_state;
                self.held = Held::new(Parts { counter, ..parts_without_counter(graph, parts.state, &parts_meta(self)) });
                Err(e)
            }
        }
    }

    /// `run_simulation ~system_process ~t stopped`: runs until the first
    /// yield; the thread if it is paused
    pub fn run_simulation(&mut self, stopped: bool) -> Option<RunTask> {
        self.is_running = true;
        let mut task = RunTask { rstop: stopped };
        if self.iter(&mut task) {
            Some(task)
        } else {
            None
        }
    }

    /// The thread resumed after its yield
    pub fn resume(&mut self, task: &mut RunTask) -> bool {
        self.lastyield = sys_time();
        self.iter(task)
    }

    /// `iter ()`: `true` if the thread yields
    fn iter(&mut self, task: &mut RunTask) -> bool {
        let r = (|| {
            while !task.rstop && sys_time() - self.lastyield < MIN_RUN_DURATION {
                let env = &self.env;
                let sink = &mut self.sink;
                let mut out = |d: Data| sink.go(env, d);
                // OCaml: `set_graph t graph'` after `a_loop` and the pause
                // test; an exception keeps the graph of before the step
                let (stop, t, e) = self.held.with(env, |sim| {
                    sim.graph.checkpoint();
                    let stop = sim.a_loop(&mut out);
                    Ok::<_, KappaError>((stop, sim.counter.current_time(), sim.counter.current_event()))
                })?;
                self.sink.log.render(t, e);
                let p = self.held.parts_mut()?;
                let r = stop.and_then(|stop| Ok(stop || p.graph.value_bool(&p.counter, &self.pause_condition)?));
                match r {
                    Ok(stop) => {
                        p.graph.commit();
                        task.rstop = stop;
                    }
                    Err(e) => {
                        p.graph.rollback();
                        return Err(e);
                    }
                }
            }
            if task.rstop {
                self.is_running = false;
            } else if self.is_running {
                return Ok(true);
            }
            if self.run_finalize {
                self.finalize()?;
            }
            Ok::<_, KappaError>(false)
        })();
        match r {
            Ok(b) => b,
            Err(e) => {
                self.is_running = false;
                self.error_messages = vec![catch_error(&e)];
                false
            }
        }
    }

    /// `finalize_simulation ~t`
    fn finalize(&mut self) -> Result<(), KappaError> {
        let env = &self.env;
        let sink = &mut self.sink;
        let mut out = |d: Data| sink.go(env, d);
        let (r, t, e) = self.held.with(env, |sim| {
            let r = sim.end_of_simulation(&mut out);
            Ok::<_, KappaError>((r, sim.counter.current_time(), sim.counter.current_event()))
        })?;
        self.sink.log.render(t, e);
        r
    }

    /// `Kappa_facade.pause`
    pub fn pause(&mut self) {
        if self.is_running {
            self.is_running = false;
        }
    }

    /// `Kappa_facade.stop`
    pub fn stop(&mut self) -> Result<(), Vec<Message>> {
        self.run_finalize = true;
        if self.is_running {
            self.pause();
            Ok(())
        } else {
            self.finalize().map_err(|e| vec![catch_error(&e)])
        }
    }

    /// `Kappa_facade.perturbation`
    pub fn perturbation(&mut self, text: &str) -> Result<String, Vec<Message>> {
        if self.is_running {
            return Err(vec![Message::new("process not paused")]);
        }
        let r = (|| {
            let e = match kappa_grammar::driver::standalone_effect_list(&ocaml_compat::ostr::to_bytes(text)) {
                Ok(e) => e,
                Err(o) => return Ok(Err(parse_failure(o)?)),
            };
            self.sink.redirect = Some(LogBuf::default());
            if let Ok(p) = self.held.parts_mut() {
                p.graph.checkpoint();
            }
            let r = {
                let env = &self.env;
                let sink = &mut self.sink;
                let mut out = |d: Data| sink.go(env, d);
                evaluator::do_interactive_directives(
                    false,
                    &mut out,
                    self.sharing,
                    SyntaxVersion::V4,
                    &self.contact_map,
                    env,
                    &mut self.held,
                    &e,
                )
            };
            let mut local = self.sink.redirect.take().unwrap_or_default();
            if let Ok(p) = self.held.parts() {
                local.render(p.counter.current_time(), p.counter.current_event());
            }
            if let Ok(p) = self.held.parts_mut() {
                if r.is_ok() {
                    p.graph.commit();
                } else {
                    p.graph.rollback();
                }
            }
            let (e2, env2, _) = r?;
            if let Some(env2) = env2 {
                self.env = env2;
            }
            let event = self.counter().current_event();
            let mut pr = Ok(());
            let line = ocaml_compat::format::asprint(|f| {
                f.print_string(format!("%mod: [E] = {event} do "));
                for m in &e2 {
                    if pr.is_ok() {
                        pr = kappa_terms::kappa_printer::modification(f, false, Some(&self.env), m);
                    }
                    f.print_string(";");
                    f.print_space();
                }
                f.print_newline();
            });
            pr?;
            self.sink.log.push(&line);
            self.inputs.extend_from_slice(&line);
            Ok::<_, KappaError>(Ok(ocaml_compat::ostr::of_bytes(&local.bytes)))
        })();
        match r {
            Ok(Ok(s)) => Ok(s),
            Ok(Err(m)) => Err(vec![m]),
            Err(e) => Err(vec![catch_error(&e)]),
        }
    }

    /// `Kappa_facade.continue`: the started thread
    pub fn continue_(&mut self, pause_condition: &str) -> (Result<(), Vec<Message>>, Option<RunTask>) {
        if self.is_running {
            return (Ok(()), None);
        }
        let r = (|| {
            let pause = match kappa_grammar::driver::standalone_bool_expr(&ocaml_compat::ostr::to_bytes(pause_condition)) {
                Ok(b) => b,
                Err(o) => return Ok(Err(parse_failure(o)?)),
            };
            self.set_pause(&pause)?;
            Ok::<_, KappaError>(Ok(()))
        })();
        match r {
            Err(e) => (Err(vec![catch_error(&e)]), None),
            Ok(Err(m)) => (Err(vec![m]), None),
            Ok(Ok(())) => {
                let task = self.run_simulation(false);
                (Ok(()), task)
            }
        }
    }

    /// `Kappa_facade.progress`
    pub fn progress(&self) -> Result<String, Vec<Message>> {
        if !self.error_messages.is_empty() {
            return Err(self.error_messages.clone());
        }
        let c = self.counter();
        let pct = |x: Option<f64>| super::proto::int_nullable(x.map(|x| (x * 100.) as i64));
        let time = super::proto::std_float(c.current_time()).map_err(|e| vec![Message::new(e)])?;
        Ok(format!(
            "{{\"simulation_progress_time\":{},\"simulation_progress_time_percentage\":{},\"simulation_progress_event\":{},\"simulation_progress_event_percentage\":{},\"simulation_progress_tracked_events\":{},\"simulation_progress_is_running\":{}}}",
            time,
            pct(c.time_ratio()),
            c.current_event(),
            pct(c.event_ratio()),
            super::proto::int_nullable(c.tracked_events()),
            self.is_running
        ))
    }

    /// `Kappa_facade.outputs` (the check of `error_messages`)
    pub fn outputs(&self) -> Result<(), Vec<Message>> {
        if self.error_messages.is_empty() {
            Ok(())
        } else {
            Err(self.error_messages.clone())
        }
    }

    /// `Kappa_facade.efficiency` (`Counter.Efficiency.write_t`)
    pub fn efficiency(&self) -> String {
        self.counter().get_efficiency().to_yojson().to_compact_string()
    }

    /// `Kappa_facade.get_raw_trace`
    pub fn raw_trace(&self) -> Result<String, KappaError> {
        let mut o = String::from("{\"dict\":{");
        o.push_str("\"agent\":{\"id\":0,\"type\":1}");
        o.push(',');
        o.push_str("\"binding_type\":{\"type\":0,\"site\":1},\"quark\":{\"agent\":0,\"site\":1},\"test\":[\"Is_here\",\"Has_Internal\",\"Is_Free\",\"Is_Bound\",\"Has_Binding_type\",\"Is_Bound_to\"],\"actions\":[\"Create\",\"Mod_internal\",\"Bind\",\"Bind_to\",\"Free\",\"Remove\"],\"binding_state\":[\"ANY\",\"FREE\",\"BOUND\",\"BOUND_TYPE\",\"BOUND_to\"],\"event\":{\"tests\":0,\"actions\":1,\"side_effect_src\":2,\"side_effect_dst\":3,\"connectivity_tests\":4}");
        o.push(',');
        o.push_str("\"simulation_info\":{\"id\":0,\"time\":1,\"event\":2,\"profiling\":3}");
        o.push(',');
        o.push_str("\"step\":[\"Subs\",\"Rule\",\"Pert\",\"Init\",\"Obs\",\"Dummy\"]");
        o.push_str("},\"model\":");
        self.env.to_yojson()?.write(&mut o);
        o.push_str(",\"trace\":[");
        o.push_str(&ocaml_compat::ostr::of_bytes(&self.sink.trace));
        o.push_str("]}");
        Ok(o)
    }
}

struct Meta {
    mcc: i64,
    dump: bool,
}

fn parts_meta(f: &Facade) -> Meta {
    Meta { mcc: f.max_consecutive_clash, dump: f.dump_if_deadlocked }
}

fn parts_without_counter(graph: Graph, state: State, m: &Meta) -> Parts {
    Parts {
        graph,
        state,
        counter: Counter::create(None, None, None, None, Period::DT(1.), 0),
        debug_mode: false,
        max_consecutive_clash: m.mcc,
        dump_if_deadlocked: m.dump,
    }
}

/// `Random.self_init ()`: the new global state
fn self_init() -> Random {
    let mut b = [0u8; 48];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    let seeds: Vec<i64> = b.chunks(4).map(|c| i64::from(u32::from_le_bytes([c[0], c[1], c[2], c[3]]))).collect();
    Random::make(&seeds)
}

/// `Printexc.to_string` of an exception escaping the agent
pub fn fatal_text(e: &KappaError) -> String {
    match e {
        KappaError::MalformedDecl(..) => "Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)".into(),
        KappaError::InternalError(..) => "Kappa_data_structures.ExceptionDefn.Internal_Error(_)".into(),
        KappaError::SyntaxError(..) => "Kappa_data_structures.ExceptionDefn.Syntax_Error(_)".into(),
        KappaError::InvalidArgument(s) => format!("Invalid_argument({})", crate::cli_init::ocaml_string(s)),
        KappaError::Failure(s) => format!("Failure({})", crate::cli_init::ocaml_string(s)),
        e => e.to_string(),
    }
}
