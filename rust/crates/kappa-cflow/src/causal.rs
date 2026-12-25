//! Port of core/cflow/causal.ml (module `Causal`): causal grids of traces,
//! their configurations (events, direct causes, conflicts), the causal
//! past of events and the story printers.
//!
//! Part 1 (agent cflow1): the grid data structures (`grid`, `config`,
//! `enriched_grid`, atoms and attributes) and the functions that build a
//! grid from the steps of a trace (`record`, `record_obs`, `record_init`,
//! `add_*`, `grid_find`/`grid_add`, `push`, `ids_of_grid`, the
//! sub-configurations). Part 2 (agent causal): `cut`/`config_of_grid`,
//! `prec_star_of_config`, `depth_and_size_of_event`, `enrich_grid`,
//! `fold_over_causal_past_of_obs`, the debug printers, `dot_of_grid`,
//! `js_of_grid`, `html_of_grid` (with `Pp_html.graph_page`),
//! `json_of_grid`/`log_event`/`check_*_quarks`, `pretty_print`,
//! `print_stat`, `_dump`.
//!
//! Faithfulness points:
//! - The tables of `grid` are OCaml `Hashtbl`s (mutable, iteration order
//!   observable): [`crate::ohashtbl::Hashtbl`] with OCaml's hash and bucket
//!   layout. A `grid` is updated in place (`&mut Grid`); the OCaml record
//!   copies (`{ grid with obs = .. }`) share the tables anyway.
//! - An attribute is an OCaml list (most recent atom first): a persistent
//!   [`PList`]. `grid.obs` likewise.
//! - Atom kinds are shared (`Rc`), as in OCaml, so that a big `INIT` label
//!   is not copied into every atom.
//! - `push` raises `Assert_failure` (causal.ml line 196) when two atoms of
//!   the same event have different kinds.
//! - `Signature.get` / `Signature.default_internal_state` errors escape as
//!   in OCaml (`Invalid_argument`).
//! - `cut` raises `Invalid_argument "Causal.cut"` for a quark not in the
//!   grid. Fixed upstream bug UB-65: `fold_over_causal_past_of_obs` no
//!   longer opens a second `Build_configuration` profiling event around
//!   `cut`, which opens its own.
//! - `depth_and_size_of_event` returns the maximal depth (fixed upstream
//!   bug UB-63; OCaml returned the depth of the last event): this is the
//!   `depth` of the enriched grid (`Summary.dat`).
//! - Printers: `Format` boxes and breaks as in OCaml (`%a`/`%t` printed in
//!   place); `Pp.list`/`Pp.set` separators and trailing breaks; the conflict
//!   edges skip the conflicts implied by the causal past (`aux` on the
//!   decreasing `prec_star` list, `[]` when out of the array);
//!   `JsonUtil.of_list` converts the last node first (which exception
//!   escapes); the node list of `json_of_grid` is deepest first, decreasing
//!   ids within a depth; the edges come from `ls'' @ ls` folds (last event
//!   first).
//! - `pretty_print`: does nothing without a formatter logger; the average
//!   time sums the story times last first (float rounding); every story
//!   file is opened before its content is computed (`with_cflow_file`), the
//!   `.json` story file before the `.dot`; the `Dot generation time` is
//!   `Sys.time` (CPU) based.

use crate::graph_closure::{self, FoldCallback, Order, PrecStar, Stop};
use crate::ohashtbl::Hashtbl;
use kappa_ds::error::KappaError;
use kappa_ds::json::Json;
use kappa_ds::loc::Loc;
use kappa_ds::map::Map;
use kappa_ds::set::Set;
use kappa_logging::channel::{sys_time, Fmt};
use kappa_logging::exn::Exn;
use kappa_logging::loggers;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::kappa_files;
use kappa_params::remanent_parameters::get_logger;
use kappa_params::remanent_parameters_sig::Parameters;
use kappa_params::story_profiling::{self, LogInfo, StepKind};
use kappa_trace::{SimulationInfo, Step};
use ocaml_compat::format::{Arg, Formatter};
use std::borrow::Borrow;
use kappa_params::plist::PList;
use kappa_sitegraph::agent::Agent;
use kappa_sitegraph::signature;
use kappa_terms::instantiation::{Action, Event, Site, Test};
use kappa_terms::model::Model;
use kappa_trace::EventKind as TraceEventKind;
use std::rc::Rc;

/// `quark_lists`
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct QuarkLists {
    pub site_tested: Vec<(i64, i64)>,
    pub site_modified: Vec<(i64, i64)>,
    pub internal_state_tested: Vec<(i64, i64)>,
    pub internal_state_modified: Vec<(i64, i64)>,
}

/// `event_kind`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EventKind {
    Obs(String),
    Event(TraceEventKind),
}

pub const ATOM_TESTED: i64 = 1;
pub const ATOM_MODIFIED: i64 = 2;
pub const ATOM_TESTEDMODIFIED: i64 = 3;

/// `atom`
#[derive(Debug, Clone, PartialEq)]
pub struct Atom {
    /// (1) tested (2) modified, (3) tested + modified
    pub causal_impact: i64,
    /// event identifier
    pub eid: i64,
    pub kind: Rc<EventKind>,
}

/// `attribute`: vertical sequence of atoms, the most recent first
pub type Attribute = PList<Atom>;

/// `(n_i, s_i, q_i)`: node id, site id (`-1`: the agent itself), link (1)
/// or internal state (0)
pub type Quark = (i64, i64, i64);

/// `grid`
#[derive(Debug, Clone)]
pub struct Grid {
    pub flow: Hashtbl<Quark, Attribute>,
    pub pid_to_init: Hashtbl<Quark, i64>,
    pub obs: PList<i64>,
    /// decreasing
    pub init_tbl: Hashtbl<i64, Set<i64>>,
    pub init_to_eidmax: Hashtbl<i64, i64>,
}

/// `config`
#[derive(Debug, Clone)]
pub struct Config {
    pub events_kind: Map<i64, Rc<EventKind>>,
    pub prec_1: Map<i64, Set<i64>>,
    pub conflict: Map<i64, Set<i64>>,
}

/// `enriched_grid`
#[derive(Debug, Clone)]
pub struct EnrichedGrid {
    pub config: Config,
    pub depth: i64,
    /// `int list array * Graph_closure.order` (decreasing); the array is
    /// shared by the sub-grids
    pub prec_star: PrecStar,
    pub depth_of_event: Map<i64, i64>,
    pub size: i64,
}

/// `formatCflow`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FormatCflow {
    Dot,
    Html,
    Json,
}

/// `empty_config`
pub fn empty_config() -> Config {
    Config { events_kind: Map::empty(), conflict: Map::empty(), prec_1: Map::empty() }
}

/// `empty_grid ()`
pub fn empty_grid() -> Grid {
    let n = crate::parameter::default_ext_array_size();
    Grid {
        flow: Hashtbl::create(n),
        pid_to_init: Hashtbl::create(n),
        obs: PList::new(),
        init_tbl: Hashtbl::create(n),
        init_to_eidmax: Hashtbl::create(n),
    }
}

/// `build_subs l`: the i-th element of `l` (from 1) is mapped to i
pub fn build_subs(l: &[i64]) -> Map<i64, i64> {
    let mut map = Map::empty();
    for (n, a) in l.iter().enumerate() {
        map = map.add(*a, n as i64 + 1);
    }
    map
}

/// `submap subs l m default` (`Not_found` for an element without
/// substitute, or without binding and no default)
pub fn submap<V: Clone>(subs: &Map<i64, i64>, l: &[i64], m: &Map<i64, V>, default: Option<&V>) -> Result<Map<i64, V>, Exn> {
    let mut m2 = Map::empty();
    for a in l {
        let new_a = *subs.find_option(a).ok_or(Exn::NotFound)?;
        let v = match m.find_option(a) {
            Some(x) => x.clone(),
            None => default.ok_or(Exn::NotFound)?.clone(),
        };
        m2 = m2.add(new_a, v);
    }
    Ok(m2)
}

/// `add_init_pid eid pid grid`
pub fn add_init_pid(eid: i64, pid: &Quark, grid: &mut Grid) -> Result<(), Exn> {
    let eid_init = *grid.pid_to_init.find(pid).ok_or(Exn::NotFound)?;
    let old = grid.init_tbl.find(&eid).cloned().unwrap_or_else(Set::empty);
    grid.init_tbl.replace(eid, old.add(eid_init));
    grid.init_to_eidmax.replace(eid_init, eid);
    Ok(())
}

/// `subconfig_with_subs subs config l`
pub fn subconfig_with_subs(subs: &Map<i64, i64>, config: &Config, l: &[i64]) -> Result<Config, Exn> {
    // record fields right to left
    let conflict = submap(subs, l, &config.conflict, Some(&Set::empty()))?;
    let prec_1 = submap(subs, l, &config.prec_1, Some(&Set::empty()))?;
    let events_kind = submap(subs, l, &config.events_kind, None)?;
    Ok(Config { events_kind, prec_1, conflict })
}

/// `subenriched_grid_with_subs subs grid l`
pub fn subenriched_grid_with_subs(subs: &Map<i64, i64>, grid: &EnrichedGrid, l: &[i64]) -> Result<EnrichedGrid, Exn> {
    let depth_of_event = submap(subs, l, &grid.depth_of_event, Some(&0))?;
    let depth = depth_of_event.fold(0, &mut |_, d, acc| (*d).max(acc));
    let config = subconfig_with_subs(subs, &grid.config, l)?;
    Ok(EnrichedGrid { prec_star: grid.prec_star.clone(), config, depth_of_event, depth, size: l.len() as i64 })
}

/// `_subconfig config l`
pub fn subconfig(config: &Config, l: &[i64]) -> Result<Config, Exn> {
    subconfig_with_subs(&build_subs(l), config, l)
}

/// `_subenriched_grid grid l`
pub fn subenriched_grid(grid: &EnrichedGrid, l: &[i64]) -> Result<EnrichedGrid, Exn> {
    subenriched_grid_with_subs(&build_subs(l), grid, l)
}

/// `add_obs_eid eid grid`
pub fn add_obs_eid(eid: i64, grid: &mut Grid) {
    grid.obs = grid.obs.cons(eid);
}

/// `grid_find (node_id, site_id, quark) grid` (`None` = `Not_found`)
pub fn grid_find<'a>(quark: &Quark, grid: &'a Grid) -> Option<&'a Attribute> {
    grid.flow.find(quark)
}

/// `_is_empty_grid`
pub fn is_empty_grid(grid: &Grid) -> bool {
    grid.flow.length() == 0
}

/// `grid_add quark eid attribute grid`
pub fn grid_add(quark: Quark, eid: i64, attribute: Attribute, grid: &mut Grid) {
    if !grid.flow.mem(&quark) {
        grid.pid_to_init.add(quark, eid);
    }
    grid.flow.replace(quark, attribute);
}

/// `_last_event`
pub fn last_event(attribute: &Attribute) -> Option<i64> {
    attribute.head().map(|a| a.eid)
}

/// `assert (a'.kind = a.kind)` of `push`
fn push_assert_failure() -> Exn {
    Exn::Other("File \"core/cflow/causal.ml\", line 196, characters 15-21: Assertion failed".into())
}

/// `push a att`: adds atom `a` to attribute `att`, merging it with the last
/// atom if it bears the same event id (a non atomic action)
pub fn push(a: Atom, att: &Attribute) -> Result<Attribute, Exn> {
    match att.head() {
        None => Ok(PList::new().cons(a)),
        Some(a2) => {
            if a2.eid == a.eid {
                if *a2.kind != *a.kind {
                    return Err(push_assert_failure());
                }
                let merged = Atom { causal_impact: a.causal_impact | a2.causal_impact, ..a2.clone() };
                let tail = att.tail().cloned().unwrap_or_default();
                Ok(tail.cons(merged))
            } else {
                Ok(att.cons(a))
            }
        }
    }
}

/// `add ((node_id, _), site_id) is_link va grid event_number kind`
pub fn add(
    node_id: i64,
    site_id: i64,
    is_link: bool,
    va: i64,
    grid: &mut Grid,
    event_number: i64,
    kind: &Rc<EventKind>,
) -> Result<(), Exn> {
    let q = if is_link { ATOM_TESTED } else { 0 };
    let quark = (node_id, site_id, q);
    let att = grid_find(&quark, grid).cloned().unwrap_or_default();
    let att = push(Atom { causal_impact: va, eid: event_number, kind: kind.clone() }, &att)?;
    grid_add(quark, event_number, att, grid);
    add_init_pid(event_number, &quark, grid)
}

fn site_ids(s: &Site<Agent>) -> (i64, i64) {
    ((s.0).0 as i64, s.1 as i64)
}

/// `add_actions env grid event_number kind actions`
pub fn add_actions(
    env: &Model,
    grid: &mut Grid,
    event_number: i64,
    kind: &Rc<EventKind>,
    actions: &[Action<Agent>],
) -> Result<(), Exn> {
    for action in actions {
        match action {
            Action::ModInternal(site, _) => {
                let (n, s) = site_ids(site);
                add(n, s, false, ATOM_MODIFIED, grid, event_number, kind)?;
            }
            Action::Bind(site1, site2) => {
                let (n2, s2) = site_ids(site2);
                add(n2, s2, true, ATOM_MODIFIED, grid, event_number, kind)?;
                let (n1, s1) = site_ids(site1);
                add(n1, s1, true, ATOM_MODIFIED, grid, event_number, kind)?;
            }
            Action::BindTo(site1, _) | Action::Free(site1) => {
                let (n1, s1) = site_ids(site1);
                add(n1, s1, true, ATOM_MODIFIED, grid, event_number, kind)?;
            }
            Action::Create(ag, _) | Action::Remove(ag) => {
                let (id, na) = *ag;
                let sigs = env.signatures();
                let ag_intf = sigs.get(na).map_err(crate::exn_of_kappa_error)?;
                add(id as i64, -1, true, ATOM_MODIFIED, grid, event_number, kind)?;
                let mut r = Ok(());
                signature::fold(ag_intf, (), |site, _, ()| {
                    if r.is_err() {
                        return;
                    }
                    r = (|| {
                        match sigs.default_internal_state(na, site).map_err(crate::exn_of_kappa_error)? {
                            None => {}
                            Some(_) => add(id as i64, site as i64, false, ATOM_MODIFIED, grid, event_number, kind)?,
                        }
                        add(id as i64, site as i64, true, ATOM_MODIFIED, grid, event_number, kind)
                    })();
                });
                r?;
            }
        }
    }
    Ok(())
}

/// `add_tests grid event_number kind tests`
pub fn add_tests(grid: &mut Grid, event_number: i64, kind: &Rc<EventKind>, tests: &[Vec<Test<Agent>>]) -> Result<(), Exn> {
    for l in tests {
        add_test_list(grid, event_number, kind, l)?;
    }
    Ok(())
}

fn add_test_list(grid: &mut Grid, event_number: i64, kind: &Rc<EventKind>, tests: &[Test<Agent>]) -> Result<(), Exn> {
    for t in tests {
        match t {
            Test::IsHere(ag) => add(ag.0 as i64, -1, true, ATOM_TESTED, grid, event_number, kind)?,
            Test::HasInternal(site, _) => {
                let (n, s) = site_ids(site);
                add(n, s, false, ATOM_TESTED, grid, event_number, kind)?
            }
            Test::IsFree(site) | Test::IsBound(site) | Test::HasBindingType(site, _) => {
                let (n, s) = site_ids(site);
                add(n, s, true, ATOM_TESTED, grid, event_number, kind)?
            }
            Test::IsBoundTo(site1, site2) => {
                let (n2, s2) = site_ids(site2);
                add(n2, s2, true, ATOM_TESTED, grid, event_number, kind)?;
                let (n1, s1) = site_ids(site1);
                add(n1, s1, true, ATOM_TESTED, grid, event_number, kind)?
            }
        }
    }
    Ok(())
}

/// `record (kind, event, _) event_number env grid`
pub fn record(kind: TraceEventKind, event: &Event<Agent>, event_number: i64, env: &Model, grid: &mut Grid) -> Result<(), Exn> {
    let kind = Rc::new(EventKind::Event(kind));
    add_tests(grid, event_number, &kind, &event.tests)?;
    add_test_list(grid, event_number, &kind, &event.connectivity_tests)?;
    add_actions(env, grid, event_number, &kind, &event.actions)?;
    for site in &event.side_effects_dst {
        let (n, s) = site_ids(site);
        add(n, s, true, ATOM_MODIFIED, grid, event_number, &kind)?;
        add(n, -1, true, ATOM_TESTED, grid, event_number, &kind)?;
    }
    Ok(())
}

/// `record_obs (kind, tests, _) side_effects event_number grid`
pub fn record_obs(
    kind: &str,
    tests: &[Vec<Test<Agent>>],
    side_effects: &[Site<Agent>],
    event_number: i64,
    grid: &mut Grid,
) -> Result<(), Exn> {
    let kind = Rc::new(EventKind::Obs(kind.to_string()));
    add_obs_eid(event_number, grid);
    add_tests(grid, event_number, &kind, tests)?;
    for site in side_effects {
        let (n, s) = site_ids(site);
        add(n, s, true, ATOM_MODIFIED, grid, event_number, &kind)?;
    }
    Ok(())
}

/// `record_init (lbl, actions) event_number env grid`
pub fn record_init(lbl: Vec<usize>, actions: &[Action<Agent>], event_number: i64, env: &Model, grid: &mut Grid) -> Result<(), Exn> {
    let kind = Rc::new(EventKind::Event(TraceEventKind::Init(lbl)));
    add_actions(env, grid, event_number, &kind, actions)
}

/// `add_pred eid atom config`
pub fn add_pred(eid: i64, atom: &Atom, config: Config) -> Config {
    // (the configuration is threaded linearly: `add_owned`)
    let Config { events_kind, prec_1, conflict } = config;
    let events_kind = events_kind.add_owned(atom.eid, atom.kind.clone());
    let pred_set = prec_1.find_default(Set::empty(), &eid);
    let prec_1 = prec_1.add_owned(eid, pred_set.add(atom.eid));
    Config { prec_1, events_kind, conflict }
}

/// `add_conflict eid atom config`
pub fn add_conflict(eid: i64, atom: &Atom, config: Config) -> Config {
    let Config { events_kind, prec_1, conflict } = config;
    let events_kind = events_kind.add_owned(atom.eid, atom.kind.clone());
    let cflct_set = conflict.find_default(Set::empty(), &eid);
    let conflict = conflict.add_owned(eid, cflct_set.add(atom.eid));
    Config { conflict, events_kind, prec_1 }
}

/// `parse_attribute last_modif last_tested attribute config` (`last_tested`
/// in OCaml list order)
pub fn parse_attribute(last_modif: Option<i64>, last_tested: Vec<i64>, attribute: &Attribute, config: Config) -> Config {
    let mut last_modif = last_modif;
    // the OCaml list `last_tested`, stored reversed (head = last element)
    let mut last_tested: Vec<i64> = last_tested.into_iter().rev().collect();
    let mut config = config;
    for atom in attribute.iter() {
        let Config { events_kind, prec_1, conflict } = config;
        let events_kind = events_kind.add_owned(atom.eid, atom.kind.clone());
        let preds = prec_1.find_default(Set::empty(), &atom.eid);
        let prec_1 = prec_1.add_owned(atom.eid, preds);
        config = Config { events_kind, prec_1, conflict };
        if atom.causal_impact == ATOM_MODIFIED || atom.causal_impact == ATOM_TESTEDMODIFIED {
            for pred_id in last_tested.iter().rev() {
                config = add_pred(*pred_id, atom, config);
            }
            let tested = if atom.causal_impact == ATOM_TESTED || atom.causal_impact == (ATOM_TESTED | ATOM_MODIFIED) {
                vec![atom.eid]
            } else {
                vec![]
            };
            last_modif = Some(atom.eid);
            last_tested = tested;
        } else {
            if let Some(eid) = last_modif {
                config = add_conflict(eid, atom, config);
            }
            last_tested.push(atom.eid);
        }
    }
    config
}

/// `ids_of_grid grid`: the quarks of `grid.flow`, in the reverse of the
/// `Hashtbl.fold` order (a fold prepending)
pub fn ids_of_grid(grid: &Grid) -> Vec<Quark> {
    let mut v: Vec<Quark> = grid.flow.iter().map(|(k, _)| *k).collect();
    v.reverse();
    v
}

// ---------------------------------------------------------------------------
// Part 2 (configuration, closure, printers): ported by the "causal" agent.
// ---------------------------------------------------------------------------

/// `print_event_kind ?env f k`
pub fn print_event_kind(f: &mut Formatter, env: Option<&Model>, k: &EventKind) -> Result<(), Exn> {
    match k {
        EventKind::Event(e) => kappa_trace::print_event_kind(f, env, e).map_err(crate::exn_of_kappa_error),
        EventKind::Obs(i) => {
            match env {
                None => {
                    f.print_string("OBS(");
                    f.print_string(i.as_str());
                    f.print_string(")");
                }
                Some(_) => f.print_string(i.as_str()),
            }
            Ok(())
        }
    }
}

/// `debug_print_causal f i`
pub fn debug_print_causal(f: &mut Formatter, i: i64) {
    f.print_string(if i == ATOM_TESTED {
        "tested"
    } else if i == ATOM_MODIFIED {
        "modified"
    } else if i == ATOM_TESTED | ATOM_MODIFIED {
        "tested&modified"
    } else {
        "CAUSAL IMPACT UNDEFINED"
    });
}

/// `debug_print_atom f a`: `"{#%i: %a %a}"`
pub fn debug_print_atom(f: &mut Formatter, a: &Atom) -> Result<(), Exn> {
    pf(f, "{#%i: ", &mut [Arg::I(a.eid)]);
    debug_print_causal(f, a.causal_impact);
    f.print_string(" ");
    print_event_kind(f, None, &a.kind)?;
    f.print_string("}");
    Ok(())
}

/// `debug_print_grid f g`
pub fn debug_print_grid(f: &mut Formatter, g: &Grid) -> Result<(), Exn> {
    pf(f, "@[<v>Flow:@,", &mut []);
    for ((node_id, site_id, q), l) in g.flow.iter() {
        let s = if *q == 0 {
            "~"
        } else if *q == 1 {
            ""
        } else {
            "UNDEFINED"
        };
        pf(f, "@[<2>%i.%i%s:@,", &mut [Arg::I(*node_id), Arg::I(*site_id), Arg::s(s)]);
        for (k, a) in l.iter().enumerate() {
            if k > 0 {
                f.print_space();
            }
            debug_print_atom(f, a)?;
        }
        pf(f, "@]@,", &mut []);
    }
    pf(f, "@]@.", &mut []);
    Ok(())
}

/// `Format.fprintf` on a formatter (the format strings of this module are
/// well formed)
fn pf(f: &mut Formatter, fmt: &str, args: &mut [Arg<'_>]) {
    let r = f.printf(fmt, args);
    debug_assert!(r.is_ok(), "bad format {fmt:?}: {r:?}");
}

/// `cut ?with_reduction parameter handler log_info error attribute_ids
/// grid`: the configuration (events, direct precedence, conflicts) of the
/// given quarks of `grid`, transitively reduced when `with_reduction`
/// (`Invalid_argument "Causal.cut"` for a quark not in the grid)
#[allow(clippy::too_many_arguments)]
pub fn cut<H>(
    with_reduction: bool,
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    attribute_ids: &[Quark],
    grid: &Grid,
) -> Result<(Errors, LogInfo, Config), Exn> {
    let (error, log_info) = story_profiling::add_event(parameter, error, StepKind::BuildConfiguration, None, log_info);
    let mut cfg = empty_config();
    for quark in attribute_ids {
        let attribute = grid_find(quark, grid).ok_or_else(|| Exn::InvalidArgument("Causal.cut".into()))?;
        if let Some(atom) = attribute.head() {
            let Config { events_kind, prec_1, conflict } = cfg;
            let events_kind = events_kind.add_owned(atom.eid, atom.kind.clone());
            let preds = prec_1.find_default(Set::empty(), &atom.eid);
            let prec_1 = prec_1.add_owned(atom.eid, preds);
            let tested = if atom.causal_impact == ATOM_TESTED || atom.causal_impact == ATOM_TESTEDMODIFIED {
                vec![atom.eid]
            } else {
                vec![]
            };
            let modif = if atom.causal_impact == ATOM_MODIFIED || atom.causal_impact == ATOM_TESTEDMODIFIED {
                Some(atom.eid)
            } else {
                None
            };
            let tail = attribute.tail().cloned().unwrap_or_default();
            cfg = parse_attribute(modif, tested, &tail, Config { prec_1, events_kind, conflict });
        }
    }
    let (error, log_info) = story_profiling::close_event(parameter, error, StepKind::BuildConfiguration, None, log_info);
    let (error, log_info, reduction) = if with_reduction {
        graph_closure::reduction(parameter, handler, log_info, error, &cfg.prec_1)?
    } else {
        let p = cfg.prec_1.clone();
        (error, log_info, p)
    };
    Ok((error, log_info, Config { prec_1: reduction, ..cfg }))
}

/// `pp_atom f atom` (`Invalid_argument "Causal.string_of_atom"` for an
/// undefined causal impact)
pub fn pp_atom(f: &mut Formatter, atom: &Atom) -> Result<(), Exn> {
    let imp_str = match atom.causal_impact {
        1 => "o",
        2 => "x",
        3 => "%",
        _ => return Err(Exn::InvalidArgument("Causal.string_of_atom".into())),
    };
    pf(f, "%s_%d", &mut [Arg::s(imp_str), Arg::I(atom.eid)]);
    Ok(())
}

/// `_dump grid fic`: the grid in `<fic without extension>.txt`
/// (`Invalid_argument "Filename.chop_extension"` if `fic` has none)
pub fn dump(grid: &Grid, fic: &str) -> Result<(), Exn> {
    let base = kappa_params::filename::remove_extension(fic);
    if base.len() == fic.len() {
        return Err(Exn::InvalidArgument("Filename.chop_extension".into()));
    }
    let d_chan = kappa_files::open_out(&format!("{base}.txt"))?;
    let d = Fmt::of_channel(&d_chan);
    d.with(|f| -> Result<(), Exn> {
        f.open_vbox(0);
        for ((n_id, s_id, q), att) in grid.flow.iter() {
            let c = if *q == 0 { "~" } else { "!" };
            pf(f, "#%i.%i%s:", &mut [Arg::I(*n_id), Arg::I(*s_id), Arg::s(c)]);
            for a in att.iter() {
                pp_atom(f, a)?;
            }
            pf(f, "@,", &mut []);
        }
        pf(f, "@]@.", &mut []);
        Ok(())
    })?;
    d_chan.close_out();
    Ok(())
}

/// `config_of_grid` (= `cut`)
#[allow(clippy::too_many_arguments)]
pub fn config_of_grid<H>(
    with_reduction: bool,
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    attribute_ids: &[Quark],
    grid: &Grid,
) -> Result<(Errors, LogInfo, Config), Exn> {
    cut(with_reduction, parameter, handler, log_info, error, attribute_ids, grid)
}

/// `prec_star_of_config` (= `Graph_closure.closure`)
#[allow(clippy::too_many_arguments)]
pub fn prec_star_of_config<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    event_opt: Option<StepKind>,
    config: &graph_closure::Config,
    prec: &Map<i64, Set<i64>>,
    is_obs: &dyn Fn(i64) -> bool,
) -> Result<(Errors, LogInfo, PrecStar), Exn> {
    graph_closure::closure(parameter, handler, log_info, error, event_opt, config, prec, is_obs)
}

/// `depth_and_size_of_event config`: the depth of each event, and the
/// maximal depth (fixed upstream bug UB-63, dev/oracle/known_diffs/
/// UB-63.patch: OCaml's fold dropped the running value and returned the
/// depth of the last event of `prec_1`)
pub fn depth_and_size_of_event(config: &Config) -> (Map<i64, i64>, i64) {
    config.prec_1.fold((Map::empty(), 0), &mut |eid, prec_eids, (emap, dmax)| {
        let d = prec_eids.fold(|eid2, d: i64| (emap.find_default(0, eid2) + 1).max(d), 0);
        (emap.add(*eid, d), d.max(dmax))
    })
}

fn obs_set(grid: &Grid) -> Set<i64> {
    // List.fold_left over grid.obs (head first)
    let mut s = Set::empty();
    for x in grid.obs.iter() {
        s = s.add(*x);
    }
    s
}

/// `enrich_grid parameter handler log_info error config_closure grid`
pub fn enrich_grid<H>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    config_closure: &graph_closure::Config,
    grid: &Grid,
) -> Result<(Errors, LogInfo, EnrichedGrid), Exn> {
    let keep_l = obs_set(grid);
    let to_keep = |i: i64| keep_l.mem(&i);
    let ids = ids_of_grid(grid);
    let (error, log_info, config) = config_of_grid(true, parameter, handler, log_info, error, &ids, grid)?;
    let (error, log_info, prec_star) = prec_star_of_config(
        parameter,
        handler,
        log_info,
        error,
        Some(StepKind::TransitiveClosure),
        config_closure,
        &config.prec_1,
        &to_keep,
    )?;
    let (depth_of_event, depth) = depth_and_size_of_event(&config);
    let size = config.prec_1.size();
    Ok((error, log_info, EnrichedGrid { config, prec_star, depth, depth_of_event, size }))
}

/// `fold_over_causal_past_of_obs parameter handler log_info error
/// config_closure grid f a`
#[allow(clippy::too_many_arguments, clippy::type_complexity)]
pub fn fold_over_causal_past_of_obs<H, A: Clone, B>(
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    config_closure: &graph_closure::Config,
    grid: &Grid,
    f: &mut FoldCallback<'_, H, A, B>,
    a: A,
) -> Result<Stop<(Errors, LogInfo, A), (Errors, LogInfo, B)>, Exn> {
    let keep_l = obs_set(grid);
    let to_keep = |i: i64| keep_l.mem(&i);
    let ids = ids_of_grid(grid);
    // UB-65 (fixed; dev/oracle/known_diffs/UB-65.patch): no second
    // Build_configuration bracket around `cut`, which opens its own
    let (error, log_info, config) = config_of_grid(false, parameter, handler, log_info, error, &ids, grid)?;
    graph_closure::closure_bottom_up_with_fold(
        parameter,
        handler,
        log_info,
        error,
        Some(StepKind::CollectTraces),
        config_closure,
        &config.prec_1,
        &to_keep,
        f,
        a,
    )
}

/// `print_event_kind_dot_annot env f k`
pub fn print_event_kind_dot_annot(f: &mut Formatter, env: &Model, k: &EventKind) -> Result<(), Exn> {
    match k {
        EventKind::Obs(name) => {
            pf(f, "[label=\"%s\", style=filled, fillcolor=red]", &mut [Arg::s(name)]);
            Ok(())
        }
        EventKind::Event(e) => kappa_trace::print_event_kind_dot_annot(f, env, e).map_err(crate::exn_of_kappa_error),
    }
}

/// depth -> events at that depth
fn sorted_events(depth_of_event: &Map<i64, i64>) -> Map<i64, Set<i64>> {
    depth_of_event.fold(Map::empty(), &mut |eid, d, dmap| {
        let set = dmap.find_default(Set::empty(), d);
        dmap.add(*d, set.add(*eid))
    })
}

/// the `aux` of the conflict edges: is `eid2` NOT in the (decreasing)
/// list `prec` (from `pos`); advances `pos`
fn not_in_prec(prec: &mut std::iter::Peekable<kappa_params::plist::Iter<'_, i64>>, eid2: i64) -> bool {
    while let Some(&&h) = prec.peek() {
        if h == eid2 {
            prec.next();
            return false;
        } else if h > eid2 {
            prec.next();
        } else {
            return true;
        }
    }
    true
}

/// `(fst prec_star).(eid)` or `[]` (any exception)
fn prec_star_of(prec_star: &PrecStar, eid: i64) -> std::iter::Peekable<kappa_params::plist::Iter<'_, i64>> {
    match usize::try_from(eid).ok().and_then(|i| prec_star.0.get(i)) {
        Some(l) => l.iter().peekable(),
        None => kappa_params::plist::Iter::empty().peekable(),
    }
}

/// `dot_of_grid profiling env enriched_grid form`
pub fn dot_of_grid(
    profiling: &mut dyn FnMut(&mut Formatter),
    env: &Model,
    enriched_grid: &EnrichedGrid,
    form: &mut Formatter,
) -> Result<(), Exn> {
    let t = sys_time();
    let config = &enriched_grid.config;
    let prec_star = &enriched_grid.prec_star;
    let sorted_events = sorted_events(&enriched_grid.depth_of_event);
    pf(form, "@[<v>%t@,digraph G{@, ranksep=.5 ;@,", &mut [Arg::A(profiling)]);
    for (d, eids_at_d) in sorted_events.bindings() {
        pf(form, "@[<hv>{ rank = same ; \"%d\" [shape=plaintext] ;@,", &mut [Arg::I(d)]);
        for eid in eids_at_d.elements() {
            let atom_kind = config.events_kind.find_option(&eid).ok_or(Exn::NotFound)?;
            if eid != 0 {
                pf(form, "node_%d ", &mut [Arg::I(eid)]);
                print_event_kind_dot_annot(form, env, atom_kind)?;
                pf(form, " ;@,", &mut []);
            }
        }
        pf(form, "}@]@,", &mut []);
    }
    let mut cpt = 0;
    while cpt + 1 < sorted_events.size() {
        pf(form, "\"%d\" -> \"%d\" [style=\"invis\"];@,", &mut [Arg::I(cpt), Arg::I(cpt + 1)]);
        cpt += 1;
    }
    config.prec_1.iter(&mut |eid, pred_set| {
        if *eid != 0 {
            pred_set.iter_in_order(&mut |eid2| {
                if *eid2 != 0 {
                    pf(form, "node_%d -> node_%d@,", &mut [Arg::I(*eid2), Arg::I(*eid)]);
                }
            });
        }
    });
    config.conflict.iter(&mut |eid, cflct_set| {
        if *eid != 0 {
            let mut prec = prec_star_of(prec_star, *eid);
            // fold_inv: decreasing
            for eid2 in cflct_set.elements().iter().rev() {
                if not_in_prec(&mut prec, *eid2) {
                    pf(form, "node_%d -> node_%d [style=dotted, arrowhead = tee]@ ", &mut [Arg::I(*eid), Arg::I(*eid2)]);
                }
            }
        }
    });
    pf(form, "}@,", &mut []);
    pf(form, "/*@, Dot generation time: %f@,*/@]@.", &mut [Arg::F(sys_time() - t)]);
    Ok(())
}

/// `js_of_grid env enriched_grid f`
pub fn js_of_grid(env: &Model, enriched_grid: &EnrichedGrid, f: &mut Formatter) -> Result<(), Exn> {
    pf(f, "// Create a new directed graph@,", &mut []);
    pf(f, "var g = new dagreD3.graphlib.Graph().setGraph({});@,", &mut []);
    let nodes = enriched_grid.config.events_kind.bindings();
    for (k, (eid, atom_kind)) in nodes.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        pf(f, "g.setNode(%i, { label: \"", &mut [Arg::I(*eid)]);
        print_event_kind(f, Some(env), atom_kind)?;
        let color = match &**atom_kind {
            EventKind::Obs(_) => "#f77",
            EventKind::Event(TraceEventKind::Init(_) | TraceEventKind::Pert(_)) => "#7f7",
            EventKind::Event(TraceEventKind::Rule(_)) => "#77f",
        };
        pf(f, "\", style: \"fill: %s\" });", &mut [Arg::s(color)]);
    }
    if !nodes.is_empty() {
        f.print_space();
    }
    enriched_grid.config.prec_1.iter(&mut |eid, set| {
        let l = set.elements();
        for (k, eid2) in l.iter().enumerate() {
            if k > 0 {
                f.print_space();
            }
            pf(f, "g.setEdge(%i,%i,{});", &mut [Arg::I(*eid2), Arg::I(*eid)]);
        }
        if !l.is_empty() {
            f.print_space();
        }
    });
    pf(f, "var svg = d3.select(\"svg\"),inner = svg.select(\"g\");@,", &mut []);
    pf(f, "// Set up zoom support@,", &mut []);
    pf(f, "var zoom = d3.behavior.zoom().on(\"zoom\", function() {@,", &mut []);
    pf(f, "inner.attr(\"transform\", \"translate(\" + d3.event.translate + \")\" +@,", &mut []);
    pf(f, "\"scale(\" + d3.event.scale + \")\");@,});@,svg.call(zoom);", &mut []);
    pf(f, "// Create the renderer@, var render = new dagreD3.render();@,", &mut []);
    pf(f, "// Run the renderer. This is what draws the final graph.@,", &mut []);
    pf(f, "render(inner, g);@,", &mut []);
    pf(f, "// Center the graph@,var initialScale = 0.75;@,", &mut []);
    pf(f, "zoom@,", &mut []);
    pf(f, ".translate([(svg.attr(\"width\") - g.graph().width * initialScale) / 2, 20])@,", &mut []);
    pf(f, ".scale(initialScale)@,.event(svg);@,", &mut []);
    pf(f, "svg.attr('height', g.graph().height * initialScale + 40);", &mut []);
    Ok(())
}

/// `Pp_html.graph_page title ?subtitle deps header core f` (without
/// subtitle)
fn graph_page(
    title: &dyn Fn(&mut Formatter),
    deps: &[&str],
    header: &mut dyn FnMut(&mut Formatter),
    core: &mut dyn FnMut(&mut Formatter) -> Result<(), Exn>,
    f: &mut Formatter,
) -> Result<(), Exn> {
    pf(f, "@[<v><!doctype html>@,@,<html>@,", &mut []);
    pf(f, "@[<v 2><head>@,<meta charset=\"utf-8\">@,", &mut []);
    pf(f, "<title>", &mut []);
    title(f);
    pf(f, "</title>@,", &mut []);
    for t in deps {
        pf(f, "<script src=\"%s\" charset=\"utf-8\"></script>", &mut [Arg::s(*t)]);
        f.print_space();
    }
    header(f);
    pf(f, "@]@,</head>@,", &mut []);
    pf(f, "@[<v 2><body>@,<div class=\"container\">@,", &mut []);
    pf(f, "<h1>@[", &mut []);
    title(f);
    pf(f, "@]</h1>@,", &mut []);
    core(f)?;
    pf(f, "@,</div>@]@,</body>@,</html>@]@.", &mut []);
    Ok(())
}

/// `html_of_grid profiling compression_type cpt env enriched_grid f`
pub fn html_of_grid(
    profiling: &mut dyn FnMut(&mut Formatter),
    compression_type: &str,
    cpt: i64,
    env: &Model,
    enriched_grid: &EnrichedGrid,
    f: &mut Formatter,
) -> Result<(), Exn> {
    let title = |f: &mut Formatter| {
        pf(f, "%s compressed story number %i", &mut [Arg::s(compression_type), Arg::I(cpt)]);
    };
    let mut header = |f: &mut Formatter| {
        pf(f, "@[<v 2><style>@,", &mut []);
        pf(f, "dt {float: left; clear: left; width: 20em;}@,", &mut []);
        pf(f, "dd {font-weight: bold; margin: 0 0 0 21em;}@,", &mut []);
        pf(f, ".node rect {stroke: #333; fill: #fff;}@,", &mut []);
        pf(f, ".edgePath path {stroke: #333; fill: #333; stroke-width: 1.5px;}", &mut []);
        pf(f, "@]@,</style>", &mut []);
    };
    let mut core = |f: &mut Formatter| -> Result<(), Exn> {
        pf(f, "<svg width=\"960\"><g></g></svg>@,", &mut []);
        pf(f, "<p>@[%t@]</p>@,", &mut [Arg::A(profiling)]);
        pf(f, "@[<v 2><script>@,", &mut []);
        js_of_grid(env, enriched_grid, f)?;
        pf(f, "@]@,</script>", &mut []);
        Ok(())
    };
    graph_page(
        &title,
        &["http://d3js.org/d3.v3.min.js", "http://cpettitt.github.io/project/dagre-d3/latest/dagre-d3.min.js"],
        &mut header,
        &mut core,
        f,
    )
}

/// `(causal impact, quark)` of an event (`Hashtbl.find_all` order)
pub type ImpactQuark = (i64, Quark);

/// `check_create_quarks aid sites quarks`
pub fn check_create_quarks(aid: i64, sites: &[(usize, Option<usize>)], quarks: &[ImpactQuark]) -> bool {
    sites.iter().all(|(site, internal)| {
        let site = *site as i64;
        match internal {
            Some(_) => {
                quarks.contains(&(ATOM_MODIFIED, (aid, site, 0))) && quarks.contains(&(ATOM_MODIFIED, (aid, site, 1)))
            }
            None => quarks.contains(&(ATOM_MODIFIED, (aid, site, 1))),
        }
    })
}

/// `check_modified_quarks ((aid, _), site) modif quarks`
pub fn check_modified_quarks(asite: &Site<Agent>, modif: i64, quarks: &[ImpactQuark]) -> bool {
    let (aid, site) = site_ids(asite);
    quarks
        .iter()
        .any(|(c, (n, s, m))| (*c == ATOM_MODIFIED || *c == ATOM_TESTEDMODIFIED) && *n == aid && *s == site && *m == modif)
}

/// `check_tested_quarks ((aid, _), site) modif quarks`
pub fn check_tested_quarks(asite: &Site<Agent>, modif: i64, quarks: &[ImpactQuark]) -> bool {
    let (aid, site) = site_ids(asite);
    quarks
        .iter()
        .any(|(c, (n, s, m))| (*c == ATOM_TESTED || *c == ATOM_TESTEDMODIFIED) && *n == aid && *s == site && *m == modif)
}

/// `check_event_quarks actions tests quarks` (`tests` = the connectivity
/// tests then the tests of the event)
pub fn check_event_quarks(actions: &[Action<Agent>], tests: &[&[Test<Agent>]], quarks: &[ImpactQuark]) -> bool {
    actions.iter().all(|a| match a {
        Action::Create((aid, _), sites) => check_create_quarks(*aid as i64, sites, quarks),
        Action::Free(asite) => check_modified_quarks(asite, 1, quarks),
        Action::BindTo(a1, a2) | Action::Bind(a1, a2) => {
            check_modified_quarks(a1, 1, quarks) && check_modified_quarks(a2, 1, quarks)
        }
        Action::ModInternal(asite, _) => check_modified_quarks(asite, 0, quarks),
        Action::Remove((aid, _)) => {
            let aid = *aid as i64;
            quarks.iter().any(|(c, (n, _, _))| (*c == ATOM_MODIFIED || *c == ATOM_TESTEDMODIFIED) && *n == aid)
        }
    }) && tests.iter().all(|l| {
        l.iter().all(|t| match t {
            Test::IsHere((aid, _)) => {
                let aid = *aid as i64;
                quarks.iter().any(|(c, (n, _, _))| (*c == ATOM_TESTED || *c == ATOM_TESTEDMODIFIED) && *n == aid)
            }
            Test::HasInternal(asite, _) => check_tested_quarks(asite, 0, quarks),
            Test::IsFree(asite) | Test::IsBound(asite) | Test::HasBindingType(asite, _) => {
                check_tested_quarks(asite, 1, quarks)
            }
            Test::IsBoundTo(a1, a2) => check_tested_quarks(a1, 1, quarks) && check_tested_quarks(a2, 1, quarks),
        })
    })
}

fn event_tests(e: &Event<Agent>) -> Vec<&[Test<Agent>]> {
    let mut v: Vec<&[Test<Agent>]> = Vec::with_capacity(e.tests.len() + 1);
    v.push(&e.connectivity_tests);
    for t in &e.tests {
        v.push(t);
    }
    v
}

/// `log_event id quarks event_kind steps`: `[id, step]` for the first step
/// of `steps` matching the event (`Not_found` if none)
pub fn log_event(id: i64, quarks: &[ImpactQuark], event_kind: &EventKind, steps: &[Step]) -> Result<Json, Exn> {
    let mut found: Option<&Step> = None;
    match event_kind {
        EventKind::Event(TraceEventKind::Init(_)) => {
            for stp in steps {
                let ok = match stp {
                    Step::Init(actions) => {
                        let mut ok = true;
                        for a in actions.iter() {
                            let r = match a {
                                Action::Create((aid, _), sites) => check_create_quarks(*aid as i64, sites, quarks),
                                Action::Free(_) | Action::BindTo(..) | Action::Bind(..) | Action::ModInternal(..) => true,
                                Action::Remove(_) => {
                                    return Err(crate::exn_of_kappa_error(KappaError::internal(
                                        "init event has actions not allowed",
                                        &Loc::dummy(),
                                    )))
                                }
                            };
                            if !r {
                                ok = false;
                                break;
                            }
                        }
                        ok
                    }
                    _ => false,
                };
                if ok {
                    found = Some(stp);
                    break;
                }
            }
        }
        EventKind::Event(TraceEventKind::Rule(rid)) => {
            found = steps.iter().find(|stp| match stp {
                Step::Rule(rid2, e, _) => rid == rid2 && check_event_quarks(&e.actions, &event_tests(e), quarks),
                _ => false,
            });
        }
        EventKind::Obs(_) => {
            found = steps.iter().find(|stp| matches!(stp, Step::Obs(..)));
        }
        EventKind::Event(TraceEventKind::Pert(pert)) => {
            found = steps.iter().find(|stp| match stp {
                Step::Pert(pert2, e, _) => pert == pert2 && check_event_quarks(&e.actions, &event_tests(e), quarks),
                _ => false,
            });
        }
    }
    let stp = found.ok_or(Exn::NotFound)?;
    Ok(Json::List(vec![Json::Int(id), kappa_trace::step_to_yojson(stp)]))
}

/// `JsonUtil.of_list f l` (`List.rev_map f (List.rev l)`: the elements are
/// converted last first, which decides which exception escapes)
fn json_of_list<T>(l: &[T], mut f: impl FnMut(&T) -> Result<Json, Exn>) -> Result<Json, Exn> {
    let mut v = Vec::with_capacity(l.len());
    for x in l.iter().rev() {
        v.push(f(x)?);
    }
    v.reverse();
    Ok(Json::List(v))
}

/// `json_of_grid enriched_grid grid_story steps`
pub fn json_of_grid(enriched_grid: &EnrichedGrid, grid_story: &Grid, steps: &[Step]) -> Result<Json, Exn> {
    let config = &enriched_grid.config;
    let prec_star = &enriched_grid.prec_star;
    let mut tbl: Hashtbl<i64, ImpactQuark> = Hashtbl::create(crate::parameter::default_ext_array_size());
    for (quark, att_ls) in grid_story.flow.iter() {
        for atom in att_ls.iter() {
            tbl.add(atom.eid, (atom.causal_impact, *quark));
        }
    }
    let sorted_events = sorted_events(&enriched_grid.depth_of_event);
    let node_to_json = |eid: &i64| -> Result<Json, Exn> {
        let atom_kind = config.events_kind.find_option(eid).ok_or(Exn::NotFound)?;
        if *eid != 0 {
            let quarks: Vec<ImpactQuark> = tbl.find_all(eid).into_iter().copied().collect();
            log_event(*eid, &quarks, atom_kind, steps)
        } else {
            Ok(Json::Null)
        }
    };
    // deepest first, decreasing ids within a depth
    let mut nodes_to_list: Vec<i64> = Vec::new();
    for (_, eids_at_d) in sorted_events.bindings().iter().rev() {
        nodes_to_list.extend(eids_at_d.elements().iter().rev());
    }
    let nodes_to_json = json_of_list(&nodes_to_list, node_to_json)?;
    let edge_to_json = |(eid, eid2): &(i64, i64)| Json::assoc(vec![("from", Json::Int(*eid2)), ("to", Json::Int(*eid))]);
    // ls'' @ ls over increasing eids: the last eid first
    let mut prec_edges: Vec<(i64, i64)> = Vec::new();
    for (eid, pred_set) in config.prec_1.bindings().iter().rev() {
        if *eid != 0 {
            for eid2 in pred_set.elements().iter().rev() {
                if *eid2 != 0 {
                    prec_edges.push((*eid, *eid2));
                }
            }
        }
    }
    let prec_edges_to_json = Json::List(prec_edges.iter().map(edge_to_json).collect());
    // the conflicts are prepended to the running list: built reversed
    let mut confl_rev: Vec<(i64, i64)> = Vec::new();
    for (eid, cflct_set) in config.conflict.bindings() {
        if eid != 0 {
            let mut prec = prec_star_of(prec_star, eid);
            for eid2 in cflct_set.elements().iter().rev() {
                if not_in_prec(&mut prec, *eid2) {
                    confl_rev.push((eid, *eid2));
                }
            }
        }
    }
    let confl_edges_to_json = Json::List(confl_rev.iter().rev().map(edge_to_json).collect());
    Ok(Json::assoc(vec![
        ("nodes", nodes_to_json),
        ("cause", prec_edges_to_json),
        ("inhibit", confl_edges_to_json),
    ]))
}

/// `Pp.list (fun f -> fprintf f ";@,") pp_print_int`
fn print_ids(f: &mut Formatter, ids: &[i64]) {
    for (k, i) in ids.iter().enumerate() {
        if k > 0 {
            pf(f, ";@,", &mut []);
        }
        f.print_int(*i);
    }
}

/// `pretty_print ~dotFormat parameter handler log_info error env
/// config_closure compression_type label grid_list`: one story file per
/// grid (`cflow_<type>_<n>.dot/.html`, plus `.json` in JSON mode), the
/// environment (JSON mode) and `cflow_<type>_Summary.dat`
#[allow(clippy::too_many_arguments)]
pub fn pretty_print<H, T: Borrow<Vec<Step>>, G: Borrow<Grid>, P>(
    dot_format: FormatCflow,
    parameter: &Parameters,
    handler: &H,
    log_info: LogInfo,
    error: Errors,
    env: &Model,
    config_closure: &graph_closure::Config,
    compression_type: &str,
    label: &str,
    grid_list: &[(T, G, Vec<SimulationInfo<P>>)],
) -> Result<(Errors, LogInfo), Exn> {
    let Some(err_fmt) = loggers::formatter_of_logger(get_logger(parameter)) else {
        return Ok((error, log_info));
    };
    let n = grid_list.len() as i64;
    let plural = if n > 1 { "s" } else { "" };
    if compression_type.is_empty() {
        err_fmt.printf("+ Pretty printing %d flow%s@.", &mut [Arg::I(n), Arg::s(plural)]);
    } else {
        err_fmt.printf("+ Pretty printing %d %scompressed flow%s@.", &mut [Arg::I(n), Arg::s(label), Arg::s(plural)]);
    }
    let compression_type = if compression_type.is_empty() { "none" } else { compression_type };
    let (mut error, mut log_info) = (error, log_info);
    let mut story_list: Vec<EnrichedGrid> = Vec::with_capacity(grid_list.len());
    for (_, x, _) in grid_list {
        let (e, l, x) = enrich_grid(parameter, handler, log_info, error, config_closure, x.borrow())?;
        error = e;
        log_info = l;
        story_list.push(x);
    }
    for (cpt, ((steps, grid_story, stories), enriched_config)) in grid_list.iter().zip(story_list.iter()).enumerate() {
        let mut av_t = 0.0;
        let mut ids: Vec<i64> = Vec::with_capacity(stories.len());
        let mut nn: i64 = 0;
        for info in stories.iter().rev() {
            av_t += info.story_time;
            ids.push(info.story_id);
            nn += 1;
        }
        ids.reverse();
        let cpt_s = cpt.to_string();
        let names = [compression_type.to_string(), cpt_s];
        if dot_format == FormatCflow::Json {
            kappa_files::with_cflow_file(&names, ".json", |f: &Fmt| -> Result<(), Exn> {
                let j = json_of_grid(enriched_config, grid_story.borrow(), steps.borrow())?;
                f.printf("%s@.", &mut [Arg::s(&j.to_compact_string())]);
                Ok(())
            })?;
        }
        let avg = av_t / nn as f64;
        match dot_format {
            FormatCflow::Dot | FormatCflow::Json => {
                let mut profiling = |desc: &mut Formatter| {
                    pf(desc, "/* @[Compression of %d causal flows", &mut [Arg::I(nn)]);
                    pf(desc, "@ obtained in average at %E t.u@] */@,", &mut [Arg::F(avg)]);
                    pf(desc, "@[/* Compressed causal flows were:@ [", &mut []);
                    print_ids(desc, &ids);
                    pf(desc, "] */@]", &mut []);
                };
                kappa_files::with_cflow_file(&names, ".dot", |f: &Fmt| {
                    f.with(|form| dot_of_grid(&mut profiling, env, enriched_config, form))
                })?;
            }
            FormatCflow::Html => {
                let mut profiling = |desc: &mut Formatter| {
                    pf(desc, "@[<v 2><dl>@,<dt>Compression of</dt><dd>%d causal flows</dd>", &mut [Arg::I(nn)]);
                    pf(desc, "@,<dt>obtained in average at</dt><dd>%E t.u</dd>@,", &mut [Arg::F(avg)]);
                    pf(desc, "<dt>Compressed causal flows were:</dt>", &mut []);
                    pf(desc, "@ <dd>[@[", &mut []);
                    print_ids(desc, &ids);
                    pf(desc, "@]]</dd>@]@,</dl>", &mut []);
                };
                kappa_files::with_cflow_file(&names, ".html", |f: &Fmt| {
                    f.with(|form| html_of_grid(&mut profiling, compression_type, cpt as i64, env, enriched_config, form))
                })?;
            }
        }
    }
    if dot_format == FormatCflow::Json {
        kappa_files::with_cflow_file(&[compression_type.to_string(), "env".to_string()], ".json", |f: &Fmt| -> Result<(), Exn> {
            let j = env.to_yojson().map_err(crate::exn_of_kappa_error)?;
            f.printf("%s@.", &mut [Arg::s(&j.to_compact_string())]);
            Ok(())
        })?;
    }
    kappa_files::with_cflow_file(&[compression_type.to_string(), "Summary".to_string()], ".dat", |form: &Fmt| -> Result<(), Exn> {
        form.with(|f| {
            pf(f, "@[<v>#id\tE\tT\t\tdepth\tsize\t@,", &mut []);
            for (cpt, ((_, _, story), enriched_config)) in grid_list.iter().zip(story_list.iter()).enumerate() {
                for info in story {
                    pf(
                        f,
                        "%i\t%i\t%E\t%i\t%i\t@,",
                        &mut [
                            Arg::I(cpt as i64),
                            Arg::I(info.story_event),
                            Arg::F(info.story_time),
                            Arg::I(enriched_config.depth),
                            Arg::I(enriched_config.size),
                        ],
                    );
                }
            }
            pf(f, "@]@?", &mut []);
        });
        Ok(())
    })?;
    Ok((error, log_info))
}

/// `print_stat f parameter handler enriched_grid`
pub fn print_stat(f: &mut Formatter, enriched_grid: &EnrichedGrid) {
    let inc = enriched_grid.prec_star.1 == Order::DecreasingWithoutLastEvent;
    let (mut n_step, mut longest_story, mut n_nonempty, mut length_sum, mut length_square_sum) = (0i64, 0i64, 0i64, 0i64, 0i64);
    for l in enriched_grid.prec_star.0.iter() {
        let cc = l.len() as i64;
        let cc2 = if cc > 0 && inc { cc + 1 } else { cc };
        n_step += 1;
        longest_story = longest_story.max(cc2);
        if cc > 0 {
            n_nonempty += 1;
        }
        length_sum += cc2;
        length_square_sum += cc2 * cc2;
    }
    pf(f, "@[<v>Stats:@,", &mut []);
    pf(f, " number of step   : %i@,", &mut [Arg::I(n_step)]);
    pf(f, " longest story    : %i@,", &mut [Arg::I(longest_story)]);
    pf(f, " average length   : %.4g@,", &mut [Arg::F(length_sum as f64 / n_nonempty as f64)]);
    pf(f, " geometric mean   : %.4g@,", &mut [Arg::F((length_square_sum as f64 / n_nonempty as f64).sqrt())]);
    pf(f, "@]@.", &mut []);
}
