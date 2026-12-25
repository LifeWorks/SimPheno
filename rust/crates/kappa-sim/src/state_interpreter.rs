//! Port of `State_interpreter` (core/simulation/state_interpreter.ml): the
//! main loop (`a_loop`), perturbations (with backtracking), stopping
//! times, and the initial state (`initialize`, plus
//! `Eval.build_initial_state`).
//!
//! Exact-port notes:
//! * `perturbate` tests `alive && not_done_yet && precondition && mod_alarm`
//!   left to right (the precondition is only evaluated when the first two
//!   hold).
//! * Stopping times are an OCaml list sorted with `List.sort` (stable) and
//!   updated with `List_util.merge_uniq`, which keeps the element of its
//!   first argument on ties (`I 2` and `F 2.` compare equal).
//! * Every evaluation that OCaml performs for an output (plot points,
//!   printed expressions, snapshots) is performed too, as it can raise.

use crate::trace::EventKind;
use crate::counter::Counter;
use crate::data::{warning, CounterWarning, Data, DinData, Outputs};
use crate::expr_interpreter::nbr_error;
use crate::lockstep;
use crate::rule_interpreter::{Graph, Instance};
use kappa_ds::error::{assert_failure, get, KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{CompareOp, RevDep};
use kappa_terms::alg_expr::{has_progress_dep, BoolExpr};
use kappa_terms::instantiation::Action;
use kappa_terms::model::Model;
use kappa_terms::pattern::DepSet;
use kappa_terms::primitives::transformation::Transformation;
use kappa_terms::primitives::{DinKind, ElementaryRule, Modification, PAlgExpr, PBoolExpr, PPrintExpr, PrintExpr};
use ocaml_compat::format::Formatter;
use ocaml_compat::random::State as RandomState;
use std::cmp::Ordering;

const ML: &str = "state_interpreter.ml";

/// `State_interpreter.t`
#[derive(Debug, Clone)]
pub struct State {
    pub init_stopping_times: Vec<(Nbr, usize)>,
    pub stopping_times: Vec<(Nbr, usize)>,
    pub perturbations_alive: Vec<bool>,
    pub time_dependent_perts: Vec<usize>,
    pub force_test_perturbations: Vec<usize>,
    pub perturbations_not_done_yet: Vec<bool>,
    /// DIN trackings: (file, data), most recent first
    pub flux: Vec<(String, DinData)>,
    pub with_delta_activities: bool,
}

fn compare_stops(a: &(Nbr, usize), b: &(Nbr, usize)) -> Ordering {
    match a.0.compare(b.0) {
        Ordering::Equal => a.1.cmp(&b.1),
        t => t,
    }
}

/// `List_util.merge_uniq cmp l1 l2` (on ties, the element of `l1` is kept)
fn merge_uniq<T: Clone>(cmp: impl Fn(&T, &T) -> Ordering, l1: &[T], l2: &[T]) -> Vec<T> {
    let (mut i, mut j) = (0, 0);
    let mut out = Vec::with_capacity(l1.len() + l2.len());
    while i < l1.len() && j < l2.len() {
        match cmp(&l1[i], &l2[j]) {
            Ordering::Less => {
                out.push(l1[i].clone());
                i += 1;
            }
            Ordering::Greater => {
                out.push(l2[j].clone());
                j += 1;
            }
            Ordering::Equal => {
                out.push(l1[i].clone());
                i += 1;
                j += 1;
            }
        }
    }
    out.extend_from_slice(&l1[i..]);
    out.extend_from_slice(&l2[j..]);
    out
}

/// `Alg_expr.is_equality_test_time vars_deps b`
fn is_equality_test_time(env: &Model, b: &PBoolExpr) -> KResult<bool> {
    Ok(match b {
        BoolExpr::True | BoolExpr::False => false,
        BoolExpr::UnBoolOp(_, a) => is_equality_test_time(env, &a.0)?,
        BoolExpr::BinBoolOp(_, a, b) => is_equality_test_time(env, &a.0)? || is_equality_test_time(env, &b.0)?,
        BoolExpr::CompareOp(op, a, b) => {
            let in_t = &env.dependencies_in_time;
            let deps = &env.algs_reverse_dependencies;
            *op == CompareOp::Equal
                && (has_progress_dep(true, in_t, deps, a)? || has_progress_dep(true, in_t, deps, b)?)
        }
    })
}

/// `print_expr_val alg_val` in an `@[<h>...@]` box: the pieces, concatenated
fn print_expr_val(graph: &Graph, counter: &Counter, e: &[PPrintExpr]) -> KResult<String> {
    let mut s = String::new();
    for x in e {
        match x {
            PrintExpr::StrPexpr((str, _)) => s.push_str(str),
            PrintExpr::AlgPexpr((alg, _)) => s.push_str(&graph.value_alg(counter, alg)?.to_ocaml_string()),
        }
    }
    Ok(s)
}

/// `observables_values env graph counter` (at an optional fake time)
pub fn observables_values(env: &Model, graph: &Graph, counter: &Counter, time: Option<f64>) -> KResult<Vec<Nbr>> {
    env.observables.iter().map(|(o, _)| graph.value_alg_at(counter, time, o)).collect()
}

/// `Counter.fill ~outputs counter ~dt` with the plot callback of the loop
fn fill(env: &Model, graph: &Graph, counter: &mut Counter, outputs: &mut Outputs, dt: f64) -> KResult<()> {
    let mut err = None;
    counter.fill(dt, &mut |c, time| {
        if err.is_some() {
            return;
        }
        match observables_values(env, graph, c, Some(time)) {
            Ok(cand) => {
                if cand.len() > 1 {
                    if let Err(e) = crate::data::emit(outputs, Data::Plot(cand)) {
                        err = Some(e)
                    }
                }
            }
            Err(e) => err = Some(e),
        }
    })?;
    match err {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

/// The warning of an infinite or NaN flux variation
fn infinite_variation(ct: f64) -> Data {
    warning(
        None,
        &format!("An infinite (or NaN) activity variation has been ignored at t={}", ocaml_compat::printf::format_f(ct, 6)),
    )
}

impl State {
    /// `empty ~with_delta_activities counter env`
    pub fn empty(with_delta_activities: bool, counter: &Counter, env: &Model) -> KResult<State> {
        let t0 = counter.init_time();
        let mut stopping_times = Vec::new();
        for (i, x) in env.interventions.iter().enumerate() {
            match x.alarm {
                Some(n) => {
                    let k = 1. + (t0 / n.to_float().unwrap_or(0.)).floor();
                    stopping_times.insert(0, (Nbr::F(k).mult(n).map_err(nbr_error)?, i));
                }
                None => {
                    if is_equality_test_time(env, &x.precondition.0)? {
                        return Err(KappaError::malformed("Equality test on time requires an alarm", &x.precondition.1));
                    }
                    if is_equality_test_time(env, &x.repeat.0)? {
                        return Err(KappaError::malformed("Equality test on time requires an alarm", &x.repeat.1));
                    }
                }
            }
        }
        stopping_times.sort_by(compare_stops);
        fn aux(env: &Model, dep: &DepSet, perts: Vec<usize>) -> KResult<Vec<usize>> {
            let mut perts = perts;
            for d in dep.elements() {
                match d {
                    RevDep::Alg(j) => {
                        let j = usize::try_from(j).map_err(|_| KappaError::index_out_of_bounds())?;
                        perts = aux(env, get(&env.algs_reverse_dependencies, j)?, perts)?;
                    }
                    RevDep::Modif(p) => {
                        let p = usize::try_from(p).map_err(|_| KappaError::index_out_of_bounds())?;
                        perts = merge_uniq(|a: &usize, b: &usize| a.cmp(b), &[p], &perts);
                    }
                    RevDep::Rule(_) => {}
                }
            }
            Ok(perts)
        }
        let time_dependent_perts = aux(env, &env.dependencies_in_time, Vec::new())?;
        let n = env.interventions.len();
        Ok(State {
            init_stopping_times: stopping_times.clone(),
            stopping_times,
            perturbations_alive: vec![true; n],
            force_test_perturbations: Vec::new(),
            time_dependent_perts,
            perturbations_not_done_yet: vec![true; n],
            flux: Vec::new(),
            with_delta_activities,
        })
    }

    fn reset_not_done(&mut self) {
        for x in self.perturbations_not_done_yet.iter_mut() {
            *x = true;
        }
    }
}

/// The simulation: model, graph, perturbation state, counter, options.
pub struct Sim<'m> {
    pub env: &'m Model,
    pub debug_mode: bool,
    pub max_consecutive_clash: i64,
    pub dump_if_deadlocked: bool,
    pub graph: Graph,
    pub state: State,
    pub counter: Counter,
}

/// `Format.asprintf "@[<h>%a@]" (Kappa_printer.modification
/// ~noCounters:debug_mode ~env) m`: the `Trace.PERT` text of a
/// perturbation
fn modification_text(env: &Model, dm: bool, m: &Modification) -> KResult<String> {
    let mut r = Ok(());
    let b = ocaml_compat::format::asprint(|f| {
        f.open_box_gen(0, ocaml_compat::format::BoxType::HBox);
        r = kappa_terms::kappa_printer::modification(f, dm, Some(env), m);
        f.close_box();
    });
    r?;
    Ok(ocaml_compat::ostr::of_bytes(&b))
}

impl<'m> Sim<'m> {
    /// `do_modification ~debug_mode ~outputs env counter graph state extra
    /// modification`: `(stop, extra)`
    fn do_modification(&mut self, outputs: &mut Outputs, extra: Vec<usize>, m: &Modification) -> KResult<(bool, Vec<usize>)> {
        let env = self.env;
        let dm = self.debug_mode;
        match m {
            Modification::IterRule((v, vloc), r) => {
                let ek = EventKind::Pert(modification_text(env, dm, m)?);
                let mut n = self.graph.value_alg(&self.counter, v)?;
                // an infinite (or >= 2^53: `n - 1 = n`) number of applications
                // ends only if each application removes more agents than it
                // creates (`$DEL inf`); OCaml looped until out of memory (UB-28)
                if let Nbr::F(x) = n {
                    let nb_agents = |l: &[Transformation<_>]| l.iter().filter(|t| matches!(t, Transformation::Agent(_))).count();
                    if x >= 9007199254740992. && nb_agents(&r.removed) <= nb_agents(&r.inserted) {
                        return Err(KappaError::malformed("Cannot apply an intervention an infinite number of times", vloc));
                    }
                }
                while n.is_strictly_positive() {
                    if !self.graph.force_rule(dm, outputs, env, &mut self.counter, None, &ek, r)? {
                        break;
                    }
                    n = n.pred().map_err(nbr_error)?;
                }
                let extra2 = self.graph.update_outdated_activities(&mut |_, _, _| (), env, &self.counter, extra)?;
                Ok((false, extra2))
            }
            Modification::Update(i, (expr, _)) => {
                self.graph.overwrite_var(*i, &self.counter, expr)?;
                let extra2 = self.graph.update_outdated_activities(&mut |_, _, _| (), env, &self.counter, extra)?;
                Ok((false, extra2))
            }
            Modification::Stop(pexpr) => {
                if !pexpr.is_empty() {
                    let file = print_expr_val(&self.graph, &self.counter, pexpr)?;
                    let s = self.graph.snapshot(dm, false, env, &self.counter)?;
                    crate::data::emit(outputs, Data::Snapshot(file, s))?;
                }
                Ok((true, extra))
            }
            Modification::Print(pe_file, pe_expr) => {
                let file = if pe_file.is_empty() {
                    None
                } else {
                    Some(print_expr_val(&self.graph, &self.counter, pe_file)?)
                };
                let line = print_expr_val(&self.graph, &self.counter, pe_expr)?;
                crate::data::emit(outputs, Data::Print(file, line))?;
                Ok((false, extra))
            }
            Modification::PlotEntry => {
                let v = observables_values(env, &self.graph, &self.counter, None)?;
                crate::data::emit(outputs, Data::Plot(v))?;
                Ok((false, extra))
            }
            Modification::Snapshot(raw, pexpr) => {
                let file = if pexpr.is_empty() {
                    "snap.ka".to_string()
                } else {
                    print_expr_val(&self.graph, &self.counter, pexpr)?
                };
                let s = self.graph.snapshot(dm, *raw, env, &self.counter)?;
                crate::data::emit(outputs, Data::Snapshot(file, s))?;
                Ok((false, extra))
            }
            Modification::Cflow(name, cc, tests) => {
                let name = match name {
                    Some(s) => s.clone(),
                    None => {
                        let mut f = Formatter::new();
                        f.open_hbox();
                        for (k, id) in cc.iter().enumerate() {
                            if k > 0 {
                                f.print_string(",");
                                f.print_space();
                            }
                            kappa_terms::pattern::print(&mut f, dm, Some(env.domain()), false, *id)?;
                        }
                        f.close_box();
                        f.print_flush();
                        ocaml_compat::ostr::of_bytes(&f.take_buffer())
                    }
                };
                self.graph.add_tracked(outputs, cc, &name, tests)?;
                Ok((false, extra))
            }
            Modification::CflowOff(name, cc) => {
                self.graph.remove_tracked(cc, name.as_deref())?;
                Ok((false, extra))
            }
            Modification::SpeciesOff(fname) => {
                let file = print_expr_val(&self.graph, &self.counter, fname)?;
                self.graph.remove_tracked_species(&file);
                Ok((false, extra))
            }
            Modification::Din(rel, s) => {
                let file = print_expr_val(&self.graph, &self.counter, s)?;
                if self.state.flux.iter().any(|(name, k)| *name == file && k.kind == *rel) {
                    let w = CounterWarning::DinAlreadyOn(file.clone());
                    outputs(Data::Warning(w.render(self.counter.current_time(), self.counter.current_event())));
                }
                let d = DinData::create(env.ast_rules.len(), self.counter.current_time(), *rel);
                self.state.flux.insert(0, (file, d));
                Ok((false, extra))
            }
            Modification::DinOff(s) => {
                let file = print_expr_val(&self.graph, &self.counter, s)?;
                let (these, others): (Vec<_>, Vec<_>) = self.state.flux.drain(..).partition(|(name, _)| *name == file);
                for (name, mut x) in these {
                    x.stop();
                    crate::data::emit(outputs, Data::Din(name, x, self.counter.current_time()))?;
                }
                self.state.flux = others;
                Ok((false, extra))
            }
            Modification::Species(s, cc, tests) => {
                let file = print_expr_val(&self.graph, &self.counter, s)?;
                self.graph.add_tracked_species(cc, &file, tests);
                Ok((false, extra))
            }
        }
    }

    /// `perturbate ~debug_mode ~outputs ~is_alarm env counter graph state
    /// mix_changed list`: `(stop, mix_changed)`
    fn perturbate(&mut self, outputs: &mut Outputs, is_alarm: bool, mix_changed: bool, list: Vec<usize>) -> KResult<(bool, bool)> {
        let env = self.env;
        let mut is_alarm = is_alarm;
        let mut mix_changed = mix_changed;
        let mut list = list;
        loop {
            if list.is_empty() {
                return Ok((false, mix_changed));
            }
            let i = list.remove(0);
            let tail = list;
            let pert = get(&env.interventions, i)?;
            let mod_alarm = match pert.alarm {
                None => true,
                Some(_) => is_alarm,
            };
            if *get(&self.state.perturbations_alive, i)?
                && *get(&self.state.perturbations_not_done_yet, i)?
                && self.graph.value_bool(&self.counter, &pert.precondition.0)?
                && mod_alarm
            {
                let mc = mix_changed && pert.needs_backtrack;
                let mut stop = false;
                let mut extra = tail;
                for effect in &pert.effect {
                    if stop {
                        break;
                    }
                    let (s, e) = self.do_modification(outputs, extra, effect)?;
                    stop = s;
                    extra = e;
                }
                self.state.perturbations_not_done_yet[i] = false;
                let alive = self.graph.value_bool(&self.counter, &pert.repeat.0)?;
                if alive && pert.alarm.is_none() {
                    self.state.force_test_perturbations.insert(0, i);
                }
                self.state.perturbations_alive[i] = alive;
                let mc2 = mc || pert.needs_backtrack;
                if stop {
                    return Ok((stop, mc2));
                }
                is_alarm = false;
                mix_changed = mc2;
                list = extra;
            } else {
                is_alarm = false;
                list = tail;
            }
        }
    }

    /// `do_modifications ~debug_mode ~outputs env counter graph state
    /// list` (interventions typed at KaSim's toplevel or sent to the
    /// simulation agent): whether the simulation must stop
    pub fn do_modifications(&mut self, outputs: &mut Outputs, list: &[Modification]) -> KResult<bool> {
        let mut stop = false;
        let mut extra = Vec::new();
        for effect in list {
            if stop {
                break;
            }
            let (s, e) = self.do_modification(outputs, extra, effect)?;
            stop = s;
            extra = e;
        }
        if stop {
            Ok(true)
        } else {
            Ok(self.perturbate(outputs, false, false, extra)?.0)
        }
    }

    /// `initialize ~bind ~return ~debug_mode ~outputs env counter graph0
    /// state0 init_l`: whether the simulation must stop
    pub fn initialize(&mut self, outputs: &mut Outputs, init_l: &[(PAlgExpr, ElementaryRule)]) -> KResult<bool> {
        let env = self.env;
        let dm = self.debug_mode;
        for (alg, compiled_rule) in init_l {
            let value = self.graph.value_alg(&self.counter, alg)?;
            let creations: Vec<usize> = compiled_rule
                .instantiations
                .actions
                .iter()
                .rev()
                .filter_map(|a| match a {
                    Action::Create(x, _) => Some(x.get_type()),
                    _ => None,
                })
                .collect();
            let ek = EventKind::Init(creations);
            let mut n = value;
            while n.is_strictly_positive() {
                match self.graph.apply_given_rule(dm, outputs, None, env, &mut self.counter, &ek, compiled_rule)? {
                    crate::rule_interpreter::Outcome::Success => {}
                    _ => return Err(KappaError::internal("Bugged initial rule", &Loc::dummy())),
                }
                n = n.pred().map_err(nbr_error)?;
            }
        }
        self.graph.update_outdated_activities(&mut |_, _, _| (), env, &self.counter, Vec::new())?;
        let mut stop = false;
        let mut mix_changed = false;
        for i in 0..self.state.perturbations_alive.len() {
            if !stop {
                let (s, m) = self.perturbate(outputs, true, mix_changed, vec![i])?;
                stop = s;
                mix_changed = m;
            }
        }
        self.state.reset_not_done();
        Ok(stop)
    }

    /// `one_rule ~debug_mode ~outputs ~maxConsecutiveClash env counter
    /// graph state instance`: whether to stop
    fn one_rule(&mut self, outputs: &mut Outputs, instance: &Instance) -> KResult<bool> {
        let env = self.env;
        let prev_activity = self.graph.activity();
        let (applied, final_step) =
            self.graph.apply_instance(self.debug_mode, outputs, self.max_consecutive_clash, env, &mut self.counter, instance)?;
        match applied {
            None => Ok(final_step),
            Some(syntax_rid) => {
                let force_tested = std::mem::take(&mut self.state.force_test_perturbations);
                let registering = !self.state.flux.is_empty() || self.state.with_delta_activities;
                let mut act_stack: Vec<(usize, (f64, f64))> = Vec::new();
                let mut warnings: Vec<Data> = Vec::new();
                let mut err = None;
                let extra_pert = {
                    let flux = &mut self.state.flux;
                    let ct = self.counter.current_time();
                    let mut register = |syntax_rd_id: usize, old_act: f64, new_act: f64| {
                        if !registering {
                            return;
                        }
                        act_stack.insert(0, (syntax_rd_id, (old_act, new_act)));
                        for (_, fl) in flux.iter_mut() {
                            let cand = match fl.kind {
                                DinKind::Absolute => new_act - old_act,
                                DinKind::Probability => -(old_act / prev_activity),
                                DinKind::Relative => {
                                    if old_act != 0. && old_act.is_finite() {
                                        (new_act - old_act) / old_act
                                    } else {
                                        new_act - old_act
                                    }
                                }
                            };
                            let v = if cand.is_finite() {
                                cand
                            } else {
                                warnings.push(infinite_variation(ct));
                                0.
                            };
                            if let Err(e) = fl.incr_flux(syntax_rid, syntax_rd_id, v) {
                                err.get_or_insert(e);
                            }
                        }
                    };
                    self.graph.update_outdated_activities(&mut register, env, &self.counter, force_tested)
                };
                // OCaml emits each warning from inside the callback: those
                // of the rules updated before a failing one (e.g. a negative
                // activity) are out when the exception escapes
                for w in warnings.drain(..) {
                    outputs(w);
                }
                let extra_pert = extra_pert?;
                if let Some(e) = err {
                    return Err(e);
                }
                // finalize_registration
                if registering {
                    if self.state.with_delta_activities {
                        outputs(Data::DeltaActivities(syntax_rid, act_stack.clone()));
                    }
                    let n_activity = self.graph.activity();
                    let ct = self.counter.current_time();
                    for (_, fl) in self.state.flux.iter_mut() {
                        fl.incr_hit(syntax_rid)?;
                        if fl.kind == DinKind::Probability {
                            for (syntax_rd_id, (_, new_act)) in &act_stack {
                                let cand = new_act / n_activity;
                                let v = if cand.is_finite() {
                                    cand
                                } else {
                                    outputs(infinite_variation(ct));
                                    0.
                                };
                                fl.incr_flux(syntax_rid, *syntax_rd_id, v)?;
                            }
                        }
                    }
                }
                let (stop, _) = self.perturbate(outputs, false, false, extra_pert)?;
                self.state.reset_not_done();
                if self.debug_mode {
                    let mut r = Ok(());
                    let graph = &mut self.graph;
                    let mut pr = |f: &mut Formatter| r = crate::model_print::print_graph(f, env, graph);
                    ocaml_compat::stdio::with_out(|f| {
                        let _ = f.printf("@[<v>Obtained@ %a@]@.", &mut [ocaml_compat::format::Arg::A(&mut pr)]);
                    });
                    r?;
                }
                Ok(final_step || stop)
            }
        }
    }

    /// `perturbate_until_first_backtrack`: `(stop, dt, needs_backtrack)`
    fn perturbate_until_first_backtrack(&mut self, outputs: &mut Outputs, stop: bool, dt: f64) -> KResult<(bool, f64, bool)> {
        let env = self.env;
        let (mut stop, mut dt) = (stop, dt);
        loop {
            let Some(&(ti, pe)) = self.state.stopping_times.first() else { return Ok((stop, dt, false)) };
            if !ti.is_smaller(Nbr::F(self.counter.current_time() + dt)) {
                return Ok((stop, dt, false));
            }
            let pert = get(&env.interventions, pe)?;
            if pert.needs_backtrack {
                return Ok((stop, dt, true));
            }
            let tail: Vec<(Nbr, usize)> = self.state.stopping_times[1..].to_vec();
            match ti.sub(Nbr::F(self.counter.current_time())).map_err(nbr_error)?.to_float() {
                // as OCaml (unreachable: a non-finite `ti` is never smaller
                // than `t + dt`)
                None => stop = false,
                Some(dti) => {
                    let dt2 = dt - dti;
                    if self.counter.one_time_advance(dti) {
                        let (s2, _) = self.perturbate(outputs, true, false, vec![pe])?;
                        let tail2 = match pert.alarm {
                            None => tail,
                            Some(n) => {
                                if self.state.perturbations_alive[pe] {
                                    merge_uniq(compare_stops, &[(ti.add(n).map_err(nbr_error)?, pe)], &tail)
                                } else {
                                    tail
                                }
                            }
                        };
                        self.state.stopping_times = tail2;
                        self.state.perturbations_not_done_yet[pe] = true;
                        stop = s2;
                        dt = dt2;
                    } else {
                        // the alarm lies past the time limit: stop here
                        // (OCaml retried the same alarm forever: UB-27)
                        return Ok((true, dt2, false));
                    }
                }
            }
        }
    }

    /// `perturbate_with_backtrack`: whether to stop
    fn perturbate_with_backtrack(&mut self, outputs: &mut Outputs) -> KResult<bool> {
        let env = self.env;
        let Some(&(ti, pe)) = self.state.stopping_times.first() else { return Err(assert_failure(ML, 529)) };
        let tail: Vec<(Nbr, usize)> = self.state.stopping_times[1..].to_vec();
        let tail2 = match get(&env.interventions, pe)?.alarm {
            None => tail,
            Some(n) => merge_uniq(compare_stops, &[(ti.add(n).map_err(nbr_error)?, pe)], &tail),
        };
        self.state.stopping_times = tail2;
        if self.counter.one_time_correction_event(Some(ti)) {
            fill(env, &self.graph, &mut self.counter, outputs, 0.)?;
            let (stop, _) = self.perturbate(outputs, true, false, vec![pe])?;
            self.state.reset_not_done();
            Ok(stop)
        } else {
            Ok(true)
        }
    }

    /// `regular_loop_body`: whether to stop
    fn regular_loop_body(&mut self, outputs: &mut Outputs, dt: f64) -> KResult<bool> {
        let env = self.env;
        fill(env, &self.graph, &mut self.counter, outputs, dt)?;
        let cont = self.counter.one_time_advance(dt);
        let picked = self.graph.pick_an_instance(self.debug_mode, env)?;
        let tdp = self.state.time_dependent_perts.clone();
        let (stop, mix_changed) = self.perturbate(outputs, false, false, tdp)?;
        if !cont || stop {
            lockstep::set_outcome("stop");
            Ok(true)
        } else if !mix_changed || self.graph.is_correct_instance(env, &picked)? {
            self.one_rule(outputs, &picked)
        } else {
            lockstep::set_outcome("correction");
            Ok(self.counter.one_time_correction_event(None))
        }
    }

    /// `a_loop ~debug_mode ~outputs ~dumpIfDeadlocked ~maxConsecutiveClash
    /// env counter graph state`: whether the simulation stops
    pub fn a_loop(&mut self, outputs: &mut Outputs) -> KResult<bool> {
        let env = self.env;
        let activity = self.graph.activity();
        let rd = self.graph.imp.random_state.float(1.0);
        let dt = (rd.ln() / activity).abs();
        lockstep::begin_iteration(self.counter.current_event(), self.counter.current_time(), activity, rd, dt);
        let out = if activity.partial_cmp(&0.) != Some(Ordering::Greater) || dt.is_infinite() {
            let mut needs_bt = false;
            for (_, pe) in &self.state.stopping_times {
                if get(&env.interventions, *pe)?.needs_backtrack {
                    needs_bt = true;
                    break;
                }
            }
            if needs_bt {
                self.perturbate_with_backtrack(outputs)?
            } else {
                if self.dump_if_deadlocked {
                    let s = self.graph.snapshot(self.debug_mode, false, env, &self.counter)?;
                    crate::data::emit(outputs, Data::Snapshot("deadlock.ka".into(), s))?;
                }
                let w = CounterWarning::Deadlock(activity);
                outputs(Data::Warning(w.render(self.counter.current_time(), self.counter.current_event())));
                true
            }
        } else {
            match self.state.stopping_times.first() {
                Some(&(ti, _)) if ti.is_smaller(Nbr::F(self.counter.current_time() + dt)) => {
                    let (stop, dt2, needs_backtrack) = self.perturbate_until_first_backtrack(outputs, false, dt)?;
                    if needs_backtrack {
                        self.perturbate_with_backtrack(outputs)?
                    } else if stop {
                        stop
                    } else {
                        self.regular_loop_body(outputs, dt2)?
                    }
                }
                _ => self.regular_loop_body(outputs, dt)?,
            }
        };
        if lockstep::enabled() {
            let (rng, g, a) = if lockstep::full_hash_due() {
                self.graph.lockstep_fingerprints(env)
            } else {
                (ocaml_compat::lockstep::rng_fingerprint(&self.graph.imp.random_state), "-".into(), "-".into())
            };
            lockstep::next_iteration();
            lockstep::end_iteration(
                self.counter.current_event(),
                self.counter.current_time(),
                self.counter.nb_null_event(),
                &rng,
                &g,
                &a,
            );
        }
        Ok(out)
    }

    /// `end_of_simulation ~outputs env counter graph state`
    pub fn end_of_simulation(&mut self, outputs: &mut Outputs) -> KResult<()> {
        fill(self.env, &self.graph, &mut self.counter, outputs, 0.)?;
        for (name, e) in &mut self.state.flux {
            outputs(warning(None, &format!("Tracking DIN into \"{name}\" was not stopped before end of simulation")));
            e.stop();
            crate::data::emit(outputs, Data::Din(name.clone(), e.clone(), self.counter.current_time()))?;
        }
        Ok(())
    }
}

/// `Eval.build_initial_state ~debug_mode ~outputs counter env ~with_trace
/// ~with_delta_activities random_state init_l`: the simulation and whether
/// it must stop right away
#[allow(clippy::too_many_arguments)]
pub fn build_initial_state<'m>(
    outputs: &mut Outputs,
    debug_mode: bool,
    counter: Counter,
    env: &'m Model,
    with_trace: bool,
    with_delta_activities: bool,
    random_state: RandomState,
    init_l: &[(PAlgExpr, ElementaryRule)],
    max_consecutive_clash: i64,
    dump_if_deadlocked: bool,
) -> KResult<(Sim<'m>, bool)> {
    build_initial_state_or_back(
        outputs,
        debug_mode,
        counter,
        env,
        with_trace,
        with_delta_activities,
        random_state,
        init_l,
        max_consecutive_clash,
        dump_if_deadlocked,
    )
    .map_err(|b| b.0)
}

/// the error of [`build_initial_state_or_back`], with the counter and the
/// random state as the build left them
pub type BuildFailure = (KappaError, Counter, RandomState);

/// [`build_initial_state`] that gives back, when it raises, the counter
/// and the random state as it left them (OCaml's are imperative and
/// shared with the caller)
#[allow(clippy::too_many_arguments)]
pub fn build_initial_state_or_back<'m>(
    outputs: &mut Outputs,
    debug_mode: bool,
    counter: Counter,
    env: &'m Model,
    with_trace: bool,
    with_delta_activities: bool,
    random_state: RandomState,
    init_l: &[(PAlgExpr, ElementaryRule)],
    max_consecutive_clash: i64,
    dump_if_deadlocked: bool,
) -> Result<(Sim<'m>, bool), Box<BuildFailure>> {
    let rs0 = random_state.clone();
    let mut graph = match Graph::empty(outputs, with_trace, random_state, env, &counter) {
        Ok(g) => g,
        Err(e) => return Err(Box::new((e, counter, rs0))),
    };
    graph.debug_mode = debug_mode;
    let state = match State::empty(with_delta_activities, &counter, env) {
        Ok(s) => s,
        Err(e) => return Err(Box::new((e, counter, graph.imp.random_state))),
    };
    let mut sim = Sim { env, debug_mode, max_consecutive_clash, dump_if_deadlocked, graph, state, counter };
    match sim.initialize(outputs, init_l) {
        Ok(stop) => Ok((sim, stop)),
        Err(e) => Err(Box::new((e, sim.counter, sim.graph.imp.random_state))),
    }
}
