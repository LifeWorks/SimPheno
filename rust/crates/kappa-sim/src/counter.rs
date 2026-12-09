//! Port of `Counter` (core/simulation/counter.ml): simulation time, event
//! count, null-event statistics and plot points.
//!
//! Exact-port notes: event counters are OCaml 63-bit ints; plot times in
//! `DT` mode are obtained by *repeated subtraction* of `dT` from
//! `init_time + next * dT` (float rounding reproduced); `Stdlib.min` on
//! floats is `if a <= b then a else b`. `fake_time` shares the
//! efficiency record in OCaml; it is only read through the copy, so the
//! Rust copy clones it.

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::Json;
use kappa_ds::nbr::Nbr;
use kappa_grammar::configuration::Period;
use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::int63;

/// `Counter.Efficiency.t`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Efficiency {
    pub consecutive: Vec<i64>,
    pub consecutive_blocked: i64,
    pub no_more_binary: i64,
    pub no_more_unary: i64,
    pub clashing_instance: i64,
    pub time_correction: i64,
}

fn oob() -> KappaError {
    KappaError::index_out_of_bounds()
}

impl Efficiency {
    /// `init size`
    pub fn init(size: usize) -> Efficiency {
        Efficiency {
            consecutive: vec![0; size],
            consecutive_blocked: 0,
            no_more_binary: 0,
            no_more_unary: 0,
            clashing_instance: 0,
            time_correction: 0,
        }
    }

    /// `nb t`
    pub fn nb(&self) -> i64 {
        int63::add(
            int63::add(int63::add(self.no_more_binary, self.no_more_unary), self.clashing_instance),
            self.time_correction,
        )
    }

    fn consecutive_mut(&mut self, rule_id: usize) -> KResult<&mut i64> {
        self.consecutive.get_mut(rule_id).ok_or_else(oob)
    }

    /// `to_yojson`
    pub fn to_yojson(&self) -> Json {
        Json::assoc(vec![
            ("consecutive", Json::List(self.consecutive.iter().map(|x| Json::Int(*x)).collect())),
            ("consecutive_blocked", Json::Int(self.consecutive_blocked)),
            ("no_more_binary", Json::Int(self.no_more_binary)),
            ("no_more_unary", Json::Int(self.no_more_unary)),
            ("clashing_instance", Json::Int(self.clashing_instance)),
            ("time_correction", Json::Int(self.time_correction)),
        ])
    }

    /// `string_of_t`
    pub fn string_of_t(&self) -> String {
        self.to_yojson().to_compact_string()
    }

    /// `print_detail ~current_event f t`
    pub fn print_detail(&self, current_event: i64, f: &mut Formatter) {
        let all = self.nb() as f64;
        let events = current_event as f64;
        f.open_vbox(0);
        let pct = |x: f64| ocaml_compat::printf::format_f(x, 2);
        let p = |f: &mut Formatter, fmt: &str, x: f64| {
            let s = pct(x);
            let _ = f.printf(fmt, &mut [Arg::s(&s)]);
        };
        if all > 0. {
            p(f, "@[%s%% of event loops were productive.@ Null event cause:@]@,", 100. * events / (all + events));
        }
        if self.no_more_unary > 0 {
            p(
                f,
                "\tValid embedding but no longer unary when required: %s%%@,",
                100. * self.no_more_unary as f64 / all,
            );
        }
        if self.no_more_binary > 0 {
            p(f, "\tValid embedding but not binary when required: %s%%@,", 100. * self.no_more_binary as f64 / all);
        }
        if self.clashing_instance > 0 {
            p(f, "\tClashing instance: %s%%@,", 100. * self.clashing_instance as f64 / all);
        }
        if self.time_correction > 0 {
            p(f, "\tPerturbation interrupting time advance: %s%%@,", 100. * self.time_correction as f64 / all);
        }
        f.close_box();
    }
}

/// `Trace.Simulation_info.t` with `unit` profiling info
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SimulationInfo {
    pub story_id: i64,
    pub story_time: f64,
    pub story_event: i64,
}

/// `Counter.t`
#[derive(Debug, Clone)]
pub struct Counter {
    time: f64,
    events: i64,
    stories: i64,
    last_point: i64,
    stat_null: Efficiency,
    init_time: f64,
    init_event: i64,
    plot_period: Period,
    max_time: Option<f64>,
    max_event: Option<i64>,
}

impl Counter {
    /// `create ?init_t ?init_e ?max_time ?max_event ~plot_period ~nb_rules ()`
    pub fn create(
        init_t: Option<f64>,
        init_e: Option<i64>,
        max_time: Option<f64>,
        max_event: Option<i64>,
        plot_period: Period,
        nb_rules: usize,
    ) -> Counter {
        let init_t = init_t.unwrap_or(0.);
        let init_e = init_e.unwrap_or(0);
        Counter {
            time: init_t,
            events: init_e,
            stories: -1,
            last_point: 0,
            stat_null: Efficiency::init(nb_rules),
            init_time: init_t,
            init_event: init_e,
            plot_period,
            max_time,
            max_event,
        }
    }

    /// `reinitialize`
    pub fn reinitialize(&mut self) {
        self.time = self.init_time;
        self.events = self.init_event;
        self.stories = -1;
        self.last_point = 0;
        self.stat_null = Efficiency::init(self.stat_null.consecutive.len());
    }

    pub fn current_story(&self) -> i64 {
        self.stories
    }
    pub fn current_time(&self) -> f64 {
        self.time
    }
    pub fn current_event(&self) -> i64 {
        self.events
    }
    pub fn nb_null_event(&self) -> i64 {
        self.stat_null.nb()
    }
    /// `consecutive_null_event ~rule_id`
    pub fn consecutive_null_event(&self, rule_id: usize) -> KResult<i64> {
        self.stat_null.consecutive.get(rule_id).copied().ok_or_else(oob)
    }
    pub fn consecutive_blocked(&self) -> i64 {
        self.stat_null.consecutive_blocked
    }
    pub fn inc_stories(&mut self) {
        self.stories = int63::add(self.stories, 1);
    }

    fn check_time(&self) -> bool {
        match self.max_time {
            None => true,
            Some(max) => self.time <= max,
        }
    }

    fn check_output_time(&self, ot: f64) -> bool {
        match self.max_time {
            None => true,
            Some(max) => ot <= max,
        }
    }

    fn check_events(&self) -> bool {
        match self.max_event {
            None => true,
            Some(max) => self.events < max,
        }
    }

    /// `one_time_advance c dt`
    pub fn one_time_advance(&mut self, dt: f64) -> bool {
        self.time += dt;
        self.check_time()
    }

    /// `one_constructive_event ~rule_id c`
    pub fn one_constructive_event(&mut self, rule_id: usize) -> KResult<bool> {
        *self.stat_null.consecutive_mut(rule_id)? = 0;
        self.stat_null.consecutive_blocked = 0;
        self.events = int63::add(self.events, 1);
        Ok(self.check_time() && self.check_events())
    }

    fn incr(&mut self, rule_id: usize, which: fn(&mut Efficiency) -> &mut i64) -> KResult<bool> {
        // the global counter is incremented before the array access
        let w = which(&mut self.stat_null);
        *w = int63::add(*w, 1);
        let c = self.stat_null.consecutive_mut(rule_id)?;
        *c = int63::add(*c, 1);
        Ok(self.check_time() && self.check_events())
    }

    /// `one_no_more_binary_event ~rule_id c`
    pub fn one_no_more_binary_event(&mut self, rule_id: usize) -> KResult<bool> {
        self.incr(rule_id, |e| &mut e.no_more_binary)
    }

    /// `one_no_more_unary_event ~rule_id c`
    pub fn one_no_more_unary_event(&mut self, rule_id: usize) -> KResult<bool> {
        self.incr(rule_id, |e| &mut e.no_more_unary)
    }

    /// `one_clashing_instance_event ~rule_id c`
    pub fn one_clashing_instance_event(&mut self, rule_id: usize) -> KResult<bool> {
        self.incr(rule_id, |e| &mut e.clashing_instance)
    }

    /// `one_time_correction_event ?ti c`
    pub fn one_time_correction_event(&mut self, ti: Option<Nbr>) -> bool {
        match ti.and_then(|n| n.to_float()) {
            None => false,
            Some(ti) => {
                self.time = ti;
                self.stat_null.time_correction = int63::add(self.stat_null.time_correction, 1);
                self.check_time() && self.check_events()
            }
        }
    }

    /// `one_blocked_event c`
    pub fn one_blocked_event(&mut self) -> bool {
        self.stat_null.consecutive_blocked = int63::add(self.stat_null.consecutive_blocked, 1);
        self.check_time() && self.check_events()
    }

    pub fn get_efficiency(&self) -> &Efficiency {
        &self.stat_null
    }

    /// `print_efficiency f c`
    pub fn print_efficiency(&self, f: &mut Formatter) {
        self.stat_null.print_detail(self.events, f)
    }

    pub fn init_time(&self) -> f64 {
        self.init_time
    }
    pub fn max_time(&self) -> Option<f64> {
        self.max_time
    }
    pub fn max_events(&self) -> Option<i64> {
        self.max_event
    }
    pub fn plot_period(&self) -> Period {
        self.plot_period
    }
    pub fn set_max_time(&mut self, t: Option<f64>) {
        self.max_time = t
    }
    pub fn set_max_events(&mut self, e: Option<i64>) {
        self.max_event = e
    }
    pub fn set_plot_period(&mut self, p: Period) {
        self.plot_period = p
    }

    /// `time_ratio`
    pub fn time_ratio(&self) -> Option<f64> {
        match self.max_time {
            Some(tmax) if tmax > self.init_time => Some((self.time - self.init_time) / (tmax - self.init_time)),
            _ => None,
        }
    }

    /// `event_ratio`
    pub fn event_ratio(&self) -> Option<f64> {
        match self.max_event {
            None | Some(0) => None,
            Some(emax) => Some(
                int63::sub(self.events, self.init_event) as f64 / int63::sub(emax, self.init_event) as f64,
            ),
        }
    }

    /// `tracked_events`
    pub fn tracked_events(&self) -> Option<i64> {
        if self.stories >= 0 {
            Some(self.stories)
        } else {
            None
        }
    }

    /// `next_step_simulation_info`
    pub fn next_step_simulation_info(&self) -> SimulationInfo {
        SimulationInfo { story_id: self.stories, story_time: self.time, story_event: int63::add(self.events, 1) }
    }

    /// `current_simulation_info`
    pub fn current_simulation_info(&self) -> SimulationInfo {
        SimulationInfo { story_id: self.stories, story_time: self.time, story_event: self.events }
    }

    /// `next_story`
    pub fn next_story(&mut self) -> SimulationInfo {
        self.inc_stories();
        self.next_step_simulation_info()
    }

    /// `positive_plot_period`
    pub fn positive_plot_period(&self) -> bool {
        match self.plot_period {
            Period::DE(e) => e > 0,
            Period::DT(t) => t > 0.,
        }
    }

    fn next_point(&self, dt: f64) -> KResult<i64> {
        Ok(match self.plot_period {
            Period::DT(d) => {
                if d <= 0. {
                    0
                } else {
                    let m = int63::min_float(self.max_time.unwrap_or(f64::INFINITY), dt + self.time);
                    int63::int_of_float((m - self.init_time) / d)
                }
            }
            Period::DE(e) => {
                if e <= 0 {
                    0
                } else {
                    int63::div(int63::sub(self.events, self.init_event), e)
                        .map_err(|_| KappaError::Exn("Division_by_zero".into()))?
                }
            }
        })
    }

    /// `to_plot_points counter dt`
    fn plot_points(&mut self, dt: f64) -> KResult<Vec<f64>> {
        let next = self.next_point(dt)?;
        let last = self.last_point;
        self.last_point = next;
        let n = int63::sub(next, last);
        match self.plot_period {
            Period::DT(d) => {
                let mut time = self.init_time + next as f64 * d;
                let mut acc = Vec::new();
                let mut i = n;
                while 0 < i {
                    i -= 1;
                    if self.check_output_time(time) {
                        acc.push(time);
                    }
                    time -= d;
                }
                acc.reverse();
                Ok(acc)
            }
            Period::DE(_) => match n {
                1 => Ok(vec![self.time]),
                0 => Ok(Vec::new()),
                _ => Err(KappaError::InvalidArgument(format!("Counter.to_plot_points: invalid increment {n}"))),
            },
        }
    }

    /// `fill ~outputs counter ~dt`
    pub fn fill(&mut self, dt: f64, outputs: &mut dyn FnMut(&Counter, f64)) -> KResult<()> {
        for t in self.plot_points(dt)? {
            outputs(self, t);
        }
        Ok(())
    }

    /// `fake_time t time`
    pub fn fake_time(&self, time: f64) -> Counter {
        Counter { time, ..self.clone() }
    }
}
