//! Port of core/cflow/dag.ml: canonical forms of stories (graphs of
//! grids, a canonical depth-first encoding) and the story tables that
//! merge isomorphic stories (`ListTable`, `BucketTable`, `Choice`, and
//! `StoryTable` = bucket table when `do_we_use_bucket_sort`, list table
//! otherwise).
//!
//! The OCaml module only uses `Generic_branch_and_cut_solver.Solver` for its
//! `H` (= [`crate::cflow_handler`]), which is used directly here.
//!
//! Faithfulness points:
//! - Two orders on keys: `compare_elt` (canonical forms: `Stop < Former <
//!   Fresh`) and OCaml's polymorphic `compare` (the `KeyMap` of the bucket
//!   tree: `Stop < Fresh < Former`, implemented by `Ord for Key`). Nodes
//!   and prehash elements compare like OCaml tuples (kinds in constructor
//!   order, then labels bytewise).
//! - `List.sort` is a stable merge sort: `sort_by` (stable) everywhere.
//! - `graph_of_grid` closes the `Graph_conversion` profiling event also
//!   when the configuration is empty (dummy graph): fixed upstream bug
//!   UB-64 (OCaml left it open).
//! - `ListTable`: OCaml lists built by prepending are stored in push
//!   order where noted; the grouping loops (`hash_list`/`hash_inner`)
//!   reproduce the order flips of OCaml's accumulators exactly.
//! - `BucketTable`: the story array is an `Int_storage.Nearly_inf_Imperatif`
//!   (shared and mutated in place: older table values see the updates);
//!   the prefix trees are persistent (`Rc`), physical equality (`==`) is
//!   `Rc::ptr_eq`. Upstream bugs reproduced:
//!   * `aux_outer`, suffix `[]` on `Outer_leave (q, id')` with `q <> []`
//!     (dag.ml line 976): the story is merged with story `id'` although its
//!     prehash is a strict prefix of the other one (no canonical form
//!     comparison);
//!   * `aux_outer`, suffix `t :: q` on `To_inner (map, inner)` (dag.ml lines
//!     1023-1032): the outer map is dropped and replaced by the single
//!     binding `t -> Outer_leave (q, id)`.
//! - `Exception.warn` calls carry the OCaml file/line (712, 771, 807, 955).

use crate::causal::{self, EventKind, Grid};
use crate::cflow_handler::{self as h, Handler, Parameter};
use crate::story_json::{CurrentCompressionMode, Message, NewStory, OneCompression, Story};
use kappa_ds::dyn_array::DynArray;
use kappa_ds::map::Map;
use kappa_logging::exn::Exn;
use kappa_logging::graph_loggers;
use kappa_logging::graph_loggers_sig::{self as gls, Color, Headkind, Linestyle, Options, Shape};
use kappa_logging::lfprintf;
use kappa_logging::loggers::{self, Logger};
use kappa_params::exception;
use kappa_params::exception_without_parameter::Errors;
use kappa_params::story_profiling::{self, LogInfo, StepKind};
use kappa_toolset::int_storage::{NearlyInfImperatif, Storage};
use kappa_trace::{EventKind as TraceEventKind, SimulationInfo, Step};
use std::cmp::Ordering;
use std::rc::Rc;

const FILE: &str = "core/cflow/dag.ml";

/// `warn parameter error pos ?message exn default` (on the KaSa
/// parameters of `parameter`)
fn warn<T>(parameter: &Parameter, error: Errors, line: i64, message: &str, exn: Exn, default: T) -> (Errors, T) {
    exception::warn(h::get_kasa_parameters(parameter), error, (FILE, line), message, exn, default)
}

/// `label`
pub type Label = String;

/// `node_kind` (`Ord` = OCaml `compare`: constructor order)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum NodeKind {
    Obs,
    Pert,
    Rule,
    Init,
    Fictitious,
}

/// `node`
pub type Node = (NodeKind, Label);

/// `graph`
#[derive(Debug, Clone)]
pub struct Graph {
    pub root: i64,
    /// shared (`Rc`) as OCaml shares them: the canonical forms point to them
    pub labels: DynArray<Rc<Node>>,
    pub pred: DynArray<Vec<i64>>,
    pub conflict_pred: DynArray<Vec<i64>>,
}

/// `dummy_graph`
pub fn dummy_graph() -> Graph {
    Graph {
        root: 0,
        labels: DynArray::make(1, Rc::new((NodeKind::Fictitious, String::new()))),
        pred: DynArray::make(1, Vec::new()),
        conflict_pred: DynArray::make(1, Vec::new()),
    }
}

/// `position`
pub type Position = i64;

/// `key`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Key {
    Fresh(Rc<Node>),
    Former(Position),
    Stop,
}

impl Key {
    /// OCaml polymorphic `compare`: the constant constructor first, then
    /// the blocks by tag (`Fresh` before `Former`)
    fn rank(&self) -> u8 {
        match self {
            Key::Stop => 0,
            Key::Fresh(_) => 1,
            Key::Former(_) => 2,
        }
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (Key::Fresh(a), Key::Fresh(b)) => a.cmp(b),
            (Key::Former(a), Key::Former(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// `canonical_form`
pub type CanonicalForm = Vec<Key>;
/// `prehash_elt`
pub type PrehashElt = (Node, i64);
/// `prehash`
pub type Prehash = Vec<PrehashElt>;
/// The information list of a story
pub type StoryInfo = Vec<SimulationInfo<LogInfo>>;

/// `_print_story_info logger parameter json`
pub fn print_story_info(logger: &Logger, json: &kappa_ds::json::Json) {
    if let Some(channel) = loggers::channel_of_logger(logger) {
        channel.output_string(json.to_compact_string());
    }
    loggers::print_newline(logger);
}

fn story_mode(parameter: &Parameter) -> CurrentCompressionMode {
    h::get_current_compression_mode(parameter).unwrap_or(CurrentCompressionMode::Causal)
}

/// `print_graph logger parameter handler error id story_info graph`: the
/// story as a graph on `logger`, then pushed as a JSON message
pub fn print_graph(
    logger: &Logger,
    parameter: &Parameter,
    _handler: &Handler,
    error: Errors,
    id: i64,
    story_info: &StoryInfo,
    graph: &Graph,
) -> Errors {
    let logger = gls::extend_logger(logger);
    gls::refresh_id(&logger);
    graph_loggers::print_graph_preamble(&logger, None, &[], &[], "story");
    for (i, n) in graph.labels.as_slice().iter().enumerate() {
        let (node_kind, j) = &**n;
        if i == 0 && j.is_empty() {
            continue;
        }
        let directives = match node_kind {
            NodeKind::Obs => vec![Options::Color(Color::Red)],
            NodeKind::Pert => vec![Options::Color(Color::Green), Options::Shape(Shape::Invhouse)],
            NodeKind::Rule => vec![Options::Color(Color::LightSkyBlue), Options::Shape(Shape::Invhouse)],
            NodeKind::Init => vec![Options::Color(Color::Green), Options::Shape(Shape::House)],
            NodeKind::Fictitious => vec![Options::Shape(Shape::Invisible)],
        };
        let mut d = vec![Options::Label(j.clone())];
        d.extend(directives);
        graph_loggers::print_node(&logger, &d, &i.to_string());
    }
    for (i, l) in graph.pred.as_slice().iter().enumerate() {
        for j in l {
            graph_loggers::print_edge(&logger, &[], "", &j.to_string(), &i.to_string());
        }
    }
    for (i, l) in graph.conflict_pred.as_slice().iter().enumerate() {
        for j in l {
            graph_loggers::print_edge(
                &logger,
                &[Options::LineStyle(Linestyle::Dotted), Options::ArrowHead(Headkind::Tee)],
                "",
                &i.to_string(),
                &j.to_string(),
            );
        }
    }
    let result = OneCompression {
        log_info: story_info.clone(),
        story_mode: story_mode(parameter),
        story: Story::New(NewStory { graph: gls::graph_of_logger(&logger), id }),
    };
    h::push_json(parameter, Message::Story(result));
    error
}

/// `print_elt log elt`
pub fn print_elt(log: &Logger, elt: &Key) {
    match elt {
        Key::Stop => lfprintf!(log, "STOP"),
        Key::Former(i) => lfprintf!(log, "Pointer %i", *i),
        Key::Fresh(n) => lfprintf!(log, "Event %s", &n.1),
    }
    loggers::print_newline(log);
}

/// `_print_canonical_form parameter handler error dag`
pub fn print_canonical_form(parameter: &Parameter, _handler: &Handler, error: Errors, dag: &[Key]) -> Errors {
    for k in dag {
        print_elt(h::get_debugging_channel(parameter), k);
    }
    loggers::print_newline(h::get_debugging_channel(parameter));
    error
}

/// `_print_prehash parameter handler error representation`
pub fn print_prehash(parameter: &Parameter, _handler: &Handler, error: Errors, representation: &[PrehashElt]) -> Errors {
    for ((_, b), i) in representation {
        lfprintf!(h::get_debugging_channel(parameter), "%s:%i,", b, *i);
    }
    loggers::print_newline(h::get_debugging_channel(parameter));
    error
}

/// `label handler k`
pub fn label(handler: &Handler, k: &EventKind) -> Result<Label, Exn> {
    match k {
        EventKind::Event(TraceEventKind::Rule(i)) => Ok(h::string_of_rule_id(handler, *i)?.to_string()),
        EventKind::Event(TraceEventKind::Init(l)) if l.len() == 1 => Ok(h::string_of_agent_id(handler, l[0])?.to_string()),
        EventKind::Event(x) => {
            let mut r = Ok(());
            let b = ocaml_compat::format::asprint(|f| {
                r = kappa_trace::print_event_kind(f, Some(&handler.env), x);
            });
            r.map_err(crate::exn_of_kappa_error)?;
            Ok(ocaml_compat::ostr::of_bytes(&b))
        }
        EventKind::Obs(name) => Ok(name.clone()),
    }
}

/// `kind node`
pub fn kind(node: &EventKind) -> NodeKind {
    match node {
        EventKind::Event(TraceEventKind::Init(_)) => NodeKind::Init,
        EventKind::Event(TraceEventKind::Rule(_)) => NodeKind::Rule,
        EventKind::Event(TraceEventKind::Pert(_)) => NodeKind::Pert,
        EventKind::Obs(_) => NodeKind::Obs,
    }
}

/// `compare_elt x y` (`Stop < Former < Fresh`)
pub fn compare_elt(x: &Key, y: &Key) -> Ordering {
    match (x, y) {
        (Key::Stop, Key::Stop) => Ordering::Equal,
        (Key::Stop, _) => Ordering::Less,
        (_, Key::Stop) => Ordering::Greater,
        (Key::Former(i), Key::Former(j)) => i.cmp(j),
        (Key::Former(_), _) => Ordering::Less,
        (_, Key::Former(_)) => Ordering::Greater,
        (Key::Fresh(s), Key::Fresh(s2)) => s.cmp(s2),
    }
}

/// `aux compare_elt l1 l2`: lexicographic order of lists
fn aux_compare<T>(cmp: impl Fn(&T, &T) -> Ordering, l1: &[T], l2: &[T]) -> Ordering {
    for (a, b) in l1.iter().zip(l2.iter()) {
        let c = cmp(a, b);
        if c != Ordering::Equal {
            return c;
        }
    }
    l1.len().cmp(&l2.len())
}

/// `compare_canonic`
pub fn compare_canonic(x: &[Key], y: &[Key]) -> Ordering {
    aux_compare(compare_elt, x, y)
}

/// `compare_canonic_opt`
pub fn compare_canonic_opt(x: Option<&[Key]>, y: Option<&[Key]>) -> Ordering {
    match (x, y) {
        (None, None) => Ordering::Equal,
        (None, _) => Ordering::Less,
        (_, None) => Ordering::Greater,
        (Some(x), Some(y)) => compare_canonic(x, y),
    }
}

/// `compare_prehash`
pub fn compare_prehash(x: &[PrehashElt], y: &[PrehashElt]) -> Ordering {
    aux_compare(|a: &PrehashElt, b: &PrehashElt| a.cmp(b), x, y)
}

/// `graph_of_grid parameter handler log_info error grid`
pub fn graph_of_grid(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    grid: &Grid,
) -> Result<(Errors, LogInfo, Graph), Exn> {
    let kasa = h::get_kasa_parameters(parameter);
    let (error, log_info) = story_profiling::add_event(kasa, error, StepKind::GraphConversion, None, log_info);
    let ids = causal::ids_of_grid(grid);
    let (error, log_info, config) = causal::cut(true, kasa, handler, log_info, error, &ids, grid)?;
    let Some(size) = config.prec_1.max_key().copied() else {
        // UB-64 (fixed; dev/oracle/known_diffs/UB-64.patch): close the
        // Graph_conversion event on an empty grid too
        let (error, log_info) = story_profiling::close_event(kasa, error, StepKind::GraphConversion, None, log_info);
        return Ok((error, log_info, dummy_graph()));
    };
    let succ_size = usize::try_from(size + 1).map_err(|_| Exn::InvalidArgument("index out of bounds".into()))?;
    let mut labels = DynArray::make(succ_size, Rc::new((NodeKind::Fictitious, String::new())));
    let mut pred = DynArray::make(succ_size, Vec::new());
    let mut conflict_pred = DynArray::make(succ_size, Vec::new());
    let to_index = |i: i64| usize::try_from(i).map_err(|_| Exn::InvalidArgument("index out of bounds".into()));
    for (i, atom_kind) in config.events_kind.bindings() {
        let k = kind(&atom_kind);
        let l = label(handler, &atom_kind)?;
        labels.set(to_index(i)?, Rc::new((k, l)));
    }
    for (i, s) in config.prec_1.bindings() {
        if !s.is_empty() {
            pred.set(to_index(i)?, s.elements());
        }
    }
    for (i, s) in config.conflict.bindings() {
        if !s.is_empty() {
            conflict_pred.set(to_index(i)?, s.elements());
        }
    }
    let (error, log_info) = story_profiling::close_event(kasa, error, StepKind::GraphConversion, None, log_info);
    Ok((error, log_info, Graph { root: size, labels, pred, conflict_pred }))
}

/// `smash l`: merges the consecutive equal nodes, adding their weights
pub fn smash(l: &[PrehashElt]) -> Prehash {
    let mut out: Prehash = Vec::new();
    for (t, wt) in l {
        match out.last_mut() {
            Some((former, weight)) if former == t => *weight += wt,
            _ => out.push((t.clone(), *wt)),
        }
    }
    out
}

/// `prehash parameter handler error graph`: the multiset of the nodes
/// (kind, label), sorted, with multiplicities
pub fn prehash(_parameter: &Parameter, _handler: &Handler, error: Errors, graph: &Graph) -> (Errors, Prehash) {
    let mut l: Vec<PrehashElt> = Vec::new();
    for a in graph.labels.as_slice().iter().rev() {
        if a.0 != NodeKind::Fictitious {
            l.push(((**a).clone(), 1));
        }
    }
    l.sort_by(|(a, _), (b, _)| a.cmp(b));
    (error, smash(&l))
}

/// The suffix of a `to_beat` key list (shared vector + start)
#[derive(Debug, Clone)]
struct Suffix {
    v: Rc<Vec<Key>>,
    start: usize,
}

type ToBeat = Option<Suffix>;

/// `pop [x] to_beat`
fn pop(t: &Key, to_beat: &ToBeat) -> Option<ToBeat> {
    match to_beat {
        None => Some(None),
        Some(s) => match s.v.get(s.start) {
            None => None,
            Some(tr) => match compare_elt(t, tr) {
                Ordering::Less => Some(None),
                Ordering::Equal => Some(Some(Suffix { v: s.v.clone(), start: s.start + 1 })),
                Ordering::Greater => None,
            },
        },
    }
}

/// a successful visit: (encoding, map, fresh position, residue)
type Visit = (Vec<Key>, Map<i64, i64>, i64, ToBeat);

/// the result of `aux`: (map, fresh position, encoding, residue)
type AuxOut = (Map<i64, i64>, i64, Vec<Key>, ToBeat);

struct Canon<'a> {
    graph: &'a Graph,
}

impl Canon<'_> {
    fn label(&self, i: i64) -> Rc<Node> {
        match usize::try_from(i) {
            Ok(i) => self.graph.labels.get(i).clone(),
            Err(_) => Rc::new((NodeKind::Fictitious, String::new())),
        }
    }

    fn sibblings(a: &DynArray<Vec<i64>>, i: i64) -> Vec<i64> {
        match usize::try_from(i) {
            Ok(i) => a.get(i).clone(),
            Err(_) => Vec::new(),
        }
    }

    fn g(&self, map: &Map<i64, i64>, x: i64) -> Key {
        match map.find_option(&x) {
            Some(x) => Key::Former(*x),
            None => Key::Fresh(self.label(x)),
        }
    }

    fn sort_sibblings(&self, map: &Map<i64, i64>, mut l: Vec<i64>) -> Vec<i64> {
        l.sort_by(|a, b| compare_elt(&self.g(map, *a), &self.g(map, *b)));
        l
    }

    /// `best_sibbling m f candidates not_best to_beat record`;
    /// `not_best` is stored in push order (OCaml prepends)
    fn best_sibbling(
        &self,
        m: &Map<i64, i64>,
        f: i64,
        candidates: &[i64],
        mut not_best: Vec<i64>,
        mut to_beat: ToBeat,
    ) -> Option<(Vec<i64>, Visit)> {
        let mut record: Option<(i64, Visit)> = None;
        for t in candidates {
            match self.visit(*t, m, f, &to_beat) {
                None => not_best.push(*t),
                Some((encoding, map, fresh, residue)) => {
                    if residue.is_none() {
                        to_beat = Some(Suffix { v: Rc::new(encoding.clone()), start: 0 });
                    }
                    if let Some((best, _)) = &record {
                        not_best.push(*best);
                    }
                    record = Some((*t, (encoding, map, fresh, residue)));
                }
            }
        }
        record.map(|(_, r)| {
            not_best.reverse();
            (not_best, r)
        })
    }

    /// `aux m f l sol to_beat`
    fn aux(&self, m: Map<i64, i64>, f: i64, l: Vec<i64>, sol: Vec<Key>, to_beat: ToBeat) -> Option<AuxOut> {
        let (mut m, mut f, mut l, mut sol, mut to_beat) = (m, f, l, sol, to_beat);
        loop {
            if l.is_empty() {
                return Some((m, f, sol, to_beat));
            }
            let (not_best, (best, map, fresh_pos, to_beat_after)) = self.best_sibbling(&m, f, &l, Vec::new(), to_beat)?;
            m = map;
            f = fresh_pos;
            l = not_best;
            sol.extend(best);
            to_beat = to_beat_after;
        }
    }

    /// `visit i map fresh_pos to_beat`
    fn visit(&self, i: i64, map: &Map<i64, i64>, fresh_pos: i64, to_beat: &ToBeat) -> Option<Visit> {
        if let Some(j) = map.find_option(&i) {
            let k = Key::Former(*j);
            let to_beat = pop(&k, to_beat)?;
            return Some((vec![k], map.clone(), fresh_pos, to_beat));
        }
        let map = map.add(i, fresh_pos);
        let fresh_pos = fresh_pos + 1;
        let fresh = Key::Fresh(self.label(i));
        let to_beat = pop(&fresh, to_beat)?;
        let sibbling1 = Self::sibblings(&self.graph.pred, i);
        let sibbling2 = Self::sibblings(&self.graph.conflict_pred, i);
        let sibbling1 = self.sort_sibblings(&map, sibbling1);
        let (map, fresh_pos, mut list, to_beat) = self.aux(map, fresh_pos, sibbling1, vec![fresh], to_beat)?;
        let to_beat = pop(&Key::Stop, &to_beat)?;
        list.push(Key::Stop);
        let sibbling2 = self.sort_sibblings(&map, sibbling2);
        let (map, fresh_pos, mut list, to_beat) = self.aux(map, fresh_pos, sibbling2, list, to_beat)?;
        let to_beat = pop(&Key::Stop, &to_beat)?;
        list.push(Key::Stop);
        Some((list, map, fresh_pos, to_beat))
    }
}

/// `canonicalize parameter handler log_info error graph`
pub fn canonicalize(
    parameter: &Parameter,
    _handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    graph: &Graph,
) -> (Errors, LogInfo, CanonicalForm) {
    let kasa = h::get_kasa_parameters(parameter);
    let (error, log_info) = story_profiling::add_event(kasa, error, StepKind::CannonicFormComputation, None, log_info);
    let c = Canon { graph };
    let output = match c.visit(graph.root, &Map::empty(), 0, &None) {
        Some((rep, _, _, _)) => rep,
        None => Vec::new(),
    };
    let (error, log_info) = story_profiling::close_event(kasa, error, StepKind::CannonicFormComputation, None, log_info);
    (error, log_info, output)
}

/// A story of a table: `(grid, graph, canonical form, trace, info)`
#[derive(Debug, Clone)]
pub struct StoryEntry {
    pub grid: Rc<Grid>,
    pub graph: Rc<Graph>,
    pub canonic: Option<Rc<CanonicalForm>>,
    pub trace: Rc<Vec<Step>>,
    pub info: StoryInfo,
}

/// The callback of `fold_table`: `parameter handler log_info error trace
/// info a -> (error, log_info, a)` (`Err(Exn::SysBreak)` interrupts the
/// fold of a bucket table)
pub type FoldTableF<'f, A> =
    dyn FnMut(&Parameter, &Handler, LogInfo, Errors, &Rc<Vec<Step>>, &StoryInfo, A) -> Result<(Errors, LogInfo, A), Exn> + 'f;

/// A sorted story: `(trace, grid, info)`
pub type SortedStory = (Rc<Vec<Step>>, Rc<Grid>, StoryInfo);

// ---------------------------------------------------------------------------
// ListTable

/// `ListTable`
pub mod list_table {
    use super::*;

    /// `(prehash * story list) list`, stored in REVERSE order (the OCaml
    /// head is the last element: `add_story` prepends)
    #[derive(Debug, Clone, Default)]
    pub struct Table {
        pub rev: Vec<(Prehash, Vec<StoryEntry>)>,
    }

    /// `init_table`
    pub fn init_table(_parameter: &Parameter, _handler: &Handler, log_info: LogInfo, error: Errors) -> (Errors, LogInfo, Table) {
        (error, log_info, Table::default())
    }

    /// `add_story parameter handler log_info error grid pretrace info table`
    #[allow(clippy::too_many_arguments)]
    pub fn add_story(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        grid: Rc<Grid>,
        pretrace: Rc<Vec<Step>>,
        info: StoryInfo,
        table: Table,
    ) -> Result<(Errors, LogInfo, Table), Exn> {
        let (error, log_info, graph) = graph_of_grid(parameter, handler, log_info, error, &grid)?;
        let (error, table) = add_story_graph(parameter, handler, error, grid, graph, pretrace, info, table);
        Ok((error, log_info, table))
    }

    /// The part of `add_story` after `graph_of_grid`: adds a story given its
    /// graph (the cross-check of the bucket table against this one, in
    /// kappa-cflow/tests/ub61_story_table.rs, builds graphs directly)
    #[allow(clippy::too_many_arguments)]
    pub fn add_story_graph(
        parameter: &Parameter,
        handler: &Handler,
        error: Errors,
        grid: Rc<Grid>,
        graph: Graph,
        pretrace: Rc<Vec<Step>>,
        info: StoryInfo,
        mut table: Table,
    ) -> (Errors, Table) {
        let (error, prehash) = prehash(parameter, handler, error, &graph);
        table.rev.push((prehash, vec![StoryEntry { grid, graph: Rc::new(graph), canonic: None, trace: pretrace, info }]));
        (error, table)
    }

    /// `rev_onto(last, list)` = `List.fold_left (fun l a -> a :: l) list last`
    fn rev_onto<T: Clone>(last: &[T], list: &[T]) -> Vec<T> {
        let mut v: Vec<T> = last.iter().rev().cloned().collect();
        v.extend_from_slice(list);
        v
    }

    fn sort_info(mut l: StoryInfo) -> StoryInfo {
        l.sort_by(|a, b| a.compare_by_story_id(b));
        l
    }

    /// `hash_inner parameter handler error cmp list`
    fn hash_inner(error: Errors, list: Vec<StoryEntry>) -> (Errors, Vec<StoryEntry>) {
        let mut list = list;
        list.sort_by(|a, b| compare_canonic_opt(a.canonic.as_deref().map(|v| v.as_slice()), b.canonic.as_deref().map(|v| v.as_slice())));
        let mut stored: Vec<StoryEntry> = Vec::new();
        let mut last: Option<StoryEntry> = None;
        let mut occ: StoryInfo = Vec::new();
        for e in list {
            match &last {
                Some(old) if e.canonic == old.canonic => {
                    occ = rev_onto(&occ, &e.info);
                }
                Some(old) => {
                    stored.push(StoryEntry { info: sort_info(std::mem::take(&mut occ)), ..old.clone() });
                    occ = e.info.clone();
                    last = Some(e);
                }
                None => {
                    occ = e.info.iter().rev().cloned().collect();
                    last = Some(e);
                }
            }
        }
        match last {
            None => (error, Vec::new()),
            Some(old) => {
                stored.push(StoryEntry { info: sort_info(occ), ..old });
                (error, stored)
            }
        }
    }

    /// `hash_list parameter handler log_info error list`
    pub fn hash_list(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        table: Table,
    ) -> (Errors, LogInfo, Table) {
        // sort_outer (List.rev list): the stored order
        let mut list = table.rev;
        list.sort_by(|(a, _), (b, _)| compare_prehash(a, b));
        let mut stored: Vec<(Prehash, Vec<StoryEntry>)> = Vec::new();
        let mut last: Option<Prehash> = None;
        let mut occ: Vec<StoryEntry> = Vec::new();
        for (t, l) in list {
            match &last {
                Some(old) if *old == t => occ = rev_onto(&occ, &l),
                Some(_) => {
                    if let Some(a) = last.take() {
                        stored.push((a, std::mem::take(&mut occ)));
                    }
                    last = Some(t);
                    occ = l;
                }
                None => {
                    last = Some(t);
                    occ = l.into_iter().rev().collect();
                }
            }
        }
        if let Some(a) = last {
            stored.push((a, occ));
        }
        // visit2: the groups come out reversed
        let (mut error, mut log_info) = (error, log_info);
        let mut acc: Vec<(Prehash, Vec<StoryEntry>)> = Vec::with_capacity(stored.len());
        for (t, list) in stored {
            if list.len() == 1 {
                acc.push((t, list));
            } else {
                // fold_left prepending: list' reversed
                let mut list2: Vec<StoryEntry> = Vec::with_capacity(list.len());
                for e in list {
                    let dag = match &e.canonic {
                        None => {
                            let (e2, l2, d) = canonicalize(parameter, handler, log_info, error, &e.graph);
                            error = e2;
                            log_info = l2;
                            Rc::new(d)
                        }
                        Some(d) => d.clone(),
                    };
                    list2.push(StoryEntry { canonic: Some(dag), ..e });
                }
                list2.reverse();
                let (e2, list2) = hash_inner(error, list2);
                error = e2;
                acc.push((t, list2));
            }
        }
        // acc is the OCaml list (last group first) in push order = the
        // reversed storage convention
        (error, log_info, Table { rev: acc })
    }

    /// `sort_list parameter handler log_info error list`
    pub fn sort_list(
        _parameter: &Parameter,
        _handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        table: &Table,
    ) -> Result<(Errors, LogInfo, Vec<SortedStory>), Exn> {
        // flat_list: prepending over the OCaml order (last stored first)
        let mut flat: Vec<(SimulationInfo<LogInfo>, SortedStory)> = Vec::new();
        for (_, list) in table.rev.iter().rev() {
            for e in list {
                let hd = e.info.first().ok_or_else(|| Exn::Failure("hd".into()))?.clone();
                flat.push((hd, (e.trace.clone(), e.grid.clone(), e.info.clone())));
            }
        }
        flat.reverse();
        flat.sort_by(|(a, _), (c, _)| a.compare_by_story_id(c));
        Ok((error, log_info, flat.into_iter().map(|(_, s)| s).collect()))
    }

    /// `count_stories list`
    pub fn count_stories(table: &Table) -> i64 {
        table.rev.iter().map(|(_, l)| l.len() as i64).sum()
    }

    /// `fold_table parameter handler log_info error g list a` (over
    /// `List.rev list`, i.e. the stored order)
    pub fn fold_table<A>(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        g: &mut FoldTableF<'_, A>,
        table: &Table,
        a: A,
    ) -> Result<(Errors, LogInfo, A), Exn> {
        let (mut error, mut log_info, mut a) = (error, log_info, a);
        for (_, l) in &table.rev {
            for e in l {
                (error, log_info, a) = g(parameter, handler, log_info, error, &e.trace, &e.info, a)?;
            }
        }
        Ok((error, log_info, a))
    }
}

// ---------------------------------------------------------------------------
// BucketTable

/// `BucketTable`
pub mod bucket_table {
    use super::*;
    use kappa_params::plist::PList;

    /// `story_id`
    pub type StoryId = i64;

    /// The information list of a stored story, as chunks: `add_story_info`
    /// computes `story_info @ info`, which costs O(|story_info|) in OCaml
    /// (the tail is shared); a flat vector would make the repeated
    /// appends to a story seen many times quadratic
    #[derive(Debug, Clone)]
    pub struct Info(PList<Rc<StoryInfo>>);

    impl Info {
        fn of_vec(v: StoryInfo) -> Self {
            Info(PList::new().cons(Rc::new(v)))
        }

        /// `story_info @ self`
        fn prepend(&self, story_info: Rc<StoryInfo>) -> Self {
            Info(self.0.cons(story_info))
        }

        /// The list
        pub fn to_vec(&self) -> StoryInfo {
            let mut v = Vec::new();
            for c in self.0.iter() {
                v.extend(c.iter().cloned());
            }
            v
        }
    }

    /// A story of the table: `(grid, graph, canonical form, trace, info)`
    #[derive(Debug, Clone)]
    pub struct StoryEntry {
        pub grid: Rc<Grid>,
        pub graph: Rc<Graph>,
        pub canonic: Option<Rc<CanonicalForm>>,
        pub trace: Rc<Vec<Step>>,
        pub info: Info,
    }

    /// `inner_tree`
    #[derive(Debug, Clone)]
    pub enum InnerTree {
        Node(Map<Key, Rc<InnerTree>>, Option<StoryId>),
        Leave(Vec<Key>, StoryId),
    }

    /// `outer_tree`
    #[derive(Debug, Clone)]
    pub enum OuterTree {
        Empty,
        Node(Map<PrehashElt, Rc<OuterTree>>, Option<StoryId>),
        Leave(Vec<PrehashElt>, StoryId),
        ToInner(Map<PrehashElt, Rc<OuterTree>>, Rc<InnerTree>),
    }

    /// The story array (`Int_storage.Nearly_inf_Imperatif.t`, shared)
    pub type StoryArray = <NearlyInfImperatif as Storage>::T<StoryEntry>;

    /// `table`
    #[derive(Debug, Clone)]
    pub struct Table {
        pub tree: Rc<OuterTree>,
        pub array: StoryArray,
        pub fresh_id: StoryId,
    }

    /// `init_table parameters handler log_info error`
    pub fn init_table(parameter: &Parameter, _handler: &Handler, log_info: LogInfo, error: Errors) -> Result<(Errors, LogInfo, Table), Exn> {
        let (error, array) = NearlyInfImperatif::create(h::get_kasa_parameters(parameter), error, 0)?;
        Ok((error, log_info, Table { tree: Rc::new(OuterTree::Empty), array, fresh_id: 0 }))
    }

    /// `get_cannonical_form parameter handler log_info error id table`
    #[allow(clippy::type_complexity)]
    pub fn get_cannonical_form(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        id: StoryId,
        table: Table,
    ) -> Result<(Errors, LogInfo, (Table, Rc<CanonicalForm>)), Exn> {
        let kasa = h::get_kasa_parameters(parameter);
        let (error, assoc) = NearlyInfImperatif::get(kasa, error, id, &table.array)?;
        match assoc {
            None => {
                let (error, a) = warn(
                    parameter,
                    error,
                    712,
                    "unknown story id",
                    Exn::Failure("Inconsistent story id".into()),
                    (table, Rc::new(Vec::new())),
                );
                Ok((error, log_info, a))
            }
            Some(StoryEntry { canonic: Some(c), .. }) => Ok((error, log_info, (table, c))),
            Some(e) => {
                let (error, log_info, cannonic) = canonicalize(parameter, handler, log_info, error, &e.graph);
                let cannonic = Rc::new(cannonic);
                let (error, array) =
                    NearlyInfImperatif::set(kasa, error, id, StoryEntry { canonic: Some(cannonic.clone()), ..e }, table.array)?;
                Ok((error, log_info, (Table { array, ..table }, cannonic)))
            }
        }
    }

    struct Ctx<'a> {
        parameter: &'a Parameter,
        handler: &'a Handler,
        graph: Rc<Graph>,
        story_info: Rc<StoryInfo>,
        /// `(grid, graph, None, pretrace, story_info)`
        assoc: StoryEntry,
    }

    type Out<T> = Result<(Errors, LogInfo, Table, Rc<T>), Exn>;

    impl Ctx<'_> {
        fn kasa(&self) -> &kappa_params::remanent_parameters_sig::Parameters {
            h::get_kasa_parameters(self.parameter)
        }

        /// the local `add_story error x table`
        fn add_story(&self, error: Errors, log_info: LogInfo, x: StoryEntry, table: Table) -> Result<(Errors, LogInfo, StoryId, Table), Exn> {
            let (error, array) = NearlyInfImperatif::set(self.kasa(), error, table.fresh_id, x, table.array)?;
            let error = if h::is_server_mode(self.parameter) && h::is_server_channel_on(self.parameter) {
                print_graph(
                    h::get_server_channel(self.parameter),
                    self.parameter,
                    self.handler,
                    error,
                    table.fresh_id,
                    &self.story_info,
                    &self.graph,
                )
            } else {
                error
            };
            let id = table.fresh_id;
            Ok((error, log_info, id, Table { array, fresh_id: id + 1, tree: table.tree }))
        }

        /// `add_story_info error story_info id table`
        fn add_story_info(&self, error: Errors, id: StoryId, table: Table) -> Result<(Errors, Table), Exn> {
            let (error, asso_opt) = NearlyInfImperatif::get(self.kasa(), error, id, &table.array)?;
            match asso_opt {
                None => Ok(warn(self.parameter, error, 771, "Unknown story id", Exn::Failure("Unknown story id".into()), table)),
                Some(e) => {
                    if h::is_server_mode(self.parameter) && h::is_server_channel_on(self.parameter) {
                        let result = OneCompression {
                            story_mode: story_mode(self.parameter),
                            log_info: (*self.story_info).clone(),
                            story: Story::SameAs(id),
                        };
                        h::push_json(self.parameter, Message::Story(result));
                    }
                    let info = e.info.prepend(self.story_info.clone());
                    let (error, array) = NearlyInfImperatif::set(self.kasa(), error, id, StoryEntry { info, ..e }, table.array)?;
                    Ok((error, Table { array, ..table }))
                }
            }
        }

        /// `update_assoc error canonic_form assoc`
        fn update_assoc(&self, error: Errors, canonic_form: Rc<CanonicalForm>, assoc: StoryEntry) -> (Errors, StoryEntry) {
            match &assoc.canonic {
                None => (error, StoryEntry { canonic: Some(canonic_form), ..assoc }),
                Some(_) => warn(
                    self.parameter,
                    error,
                    807,
                    "the canonical form of this story should not have been computed yet",
                    Exn::Failure("the canonical form of stories  should not have been computed yet".into()),
                    assoc,
                ),
            }
        }

        /// `aux_inner2 log_info error canonic_form canonic_form' id' assoc table`
        #[allow(clippy::too_many_arguments)]
        fn aux_inner2(
            &self,
            log_info: LogInfo,
            error: Errors,
            cf: &[Key],
            cf2: &[Key],
            id2: StoryId,
            assoc: StoryEntry,
            table: Table,
        ) -> Out<InnerTree> {
            match (cf.split_first(), cf2.split_first()) {
                (None, None) => {
                    let (error, table) = self.add_story_info(error, id2, table)?;
                    Ok((error, log_info, table, Rc::new(InnerTree::Leave(Vec::new(), id2))))
                }
                (Some((t, q)), None) => {
                    let (error, log_info, id, table) = self.add_story(error, log_info, assoc, table)?;
                    let m = Map::empty().add(t.clone(), Rc::new(InnerTree::Leave(q.to_vec(), id)));
                    Ok((error, log_info, table, Rc::new(InnerTree::Node(m, Some(id2)))))
                }
                (None, Some((t2, q2))) => {
                    let (error, log_info, id, table) = self.add_story(error, log_info, assoc, table)?;
                    let m = Map::empty().add(t2.clone(), Rc::new(InnerTree::Leave(q2.to_vec(), id2)));
                    Ok((error, log_info, table, Rc::new(InnerTree::Node(m, Some(id)))))
                }
                (Some((t, q)), Some((t2, q2))) if t == t2 => {
                    let (error, log_info, table, tree) = self.aux_inner2(log_info, error, q, q2, id2, assoc, table)?;
                    let m = Map::empty().add(t.clone(), tree);
                    Ok((error, log_info, table, Rc::new(InnerTree::Node(m, None))))
                }
                (Some((t, q)), Some((t2, q2))) => {
                    let (error, log_info, id, table) = self.add_story(error, log_info, assoc, table)?;
                    let m = Map::empty()
                        .add(t2.clone(), Rc::new(InnerTree::Leave(q2.to_vec(), id2)))
                        .add(t.clone(), Rc::new(InnerTree::Leave(q.to_vec(), id)));
                    Ok((error, log_info, table, Rc::new(InnerTree::Node(m, None))))
                }
            }
        }

        /// the canonical form comparison with story `id2` (`[], []` of
        /// `aux_outer2` and the `Outer_node (map, Some id')` case)
        fn compare_with(&self, log_info: LogInfo, error: Errors, id2: StoryId, table: Table) -> Out<InnerTree> {
            let (error, log_info, cannonic_form) = canonicalize(self.parameter, self.handler, log_info, error, &self.graph);
            let cannonic_form = Rc::new(cannonic_form);
            let (error, assoc) = self.update_assoc(error, cannonic_form.clone(), self.assoc.clone());
            let (error, log_info, (table, cannonic_form2)) =
                get_cannonical_form(self.parameter, self.handler, log_info, error, id2, table)?;
            self.aux_inner2(log_info, error, &cannonic_form, &cannonic_form2, id2, assoc, table)
        }

        /// `aux_outer2 log_info error prehash prehash' id' table`
        fn aux_outer2(
            &self,
            log_info: LogInfo,
            error: Errors,
            p: &[PrehashElt],
            p2: &[PrehashElt],
            id2: StoryId,
            table: Table,
        ) -> Out<OuterTree> {
            match (p.split_first(), p2.split_first()) {
                (None, None) => {
                    let (error, log_info, table, inner) = self.compare_with(log_info, error, id2, table)?;
                    Ok((error, log_info, table, Rc::new(OuterTree::ToInner(Map::empty(), inner))))
                }
                (Some((t, q)), None) => {
                    let (error, log_info, id, table) = self.add_story(error, log_info, self.assoc.clone(), table)?;
                    let m = Map::empty().add(t.clone(), Rc::new(OuterTree::Leave(q.to_vec(), id)));
                    Ok((error, log_info, table, Rc::new(OuterTree::Node(m, Some(id2)))))
                }
                (None, Some((t2, q2))) => {
                    let (error, log_info, id, table) = self.add_story(error, log_info, self.assoc.clone(), table)?;
                    let m = Map::empty().add(t2.clone(), Rc::new(OuterTree::Leave(q2.to_vec(), id2)));
                    Ok((error, log_info, table, Rc::new(OuterTree::Node(m, Some(id)))))
                }
                (Some((t, q)), Some((t2, q2))) if t == t2 => {
                    let (error, log_info, table, tree) = self.aux_outer2(log_info, error, q, q2, id2, table)?;
                    let m = Map::empty().add(t.clone(), tree);
                    Ok((error, log_info, table, Rc::new(OuterTree::Node(m, None))))
                }
                (Some((t, q)), Some((t2, q2))) => {
                    let (error, log_info, id, table) = self.add_story(error, log_info, self.assoc.clone(), table)?;
                    let m = Map::empty()
                        .add(t2.clone(), Rc::new(OuterTree::Leave(q2.to_vec(), id2)))
                        .add(t.clone(), Rc::new(OuterTree::Leave(q.to_vec(), id)));
                    Ok((error, log_info, table, Rc::new(OuterTree::Node(m, None))))
                }
            }
        }

        /// `aux_inner log_info error assoc story_info suffix inner_tree table`
        fn aux_inner(
            &self,
            log_info: LogInfo,
            error: Errors,
            assoc: &StoryEntry,
            suffix: &[Key],
            inner_tree: &Rc<InnerTree>,
            table: Table,
        ) -> Out<InnerTree> {
            match suffix.split_first() {
                None => match &**inner_tree {
                    InnerTree::Node(map, None) => {
                        let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                        Ok((error, log_info, table, Rc::new(InnerTree::Node(map.clone(), Some(id)))))
                    }
                    InnerTree::Node(_, Some(id2)) => {
                        let (error, table) = self.add_story_info(error, *id2, table)?;
                        Ok((error, log_info, table, inner_tree.clone()))
                    }
                    InnerTree::Leave(l, id2) if l.is_empty() => {
                        let (error, table) = self.add_story_info(error, *id2, table)?;
                        Ok((error, log_info, table, inner_tree.clone()))
                    }
                    InnerTree::Leave(l, id2) => {
                        let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                        let m = Map::empty().add(l[0].clone(), Rc::new(InnerTree::Leave(l[1..].to_vec(), *id2)));
                        Ok((error, log_info, table, Rc::new(InnerTree::Node(m, Some(id)))))
                    }
                },
                Some((t, q)) => match &**inner_tree {
                    InnerTree::Node(map, assoc2) => match map.find_option(t) {
                        None => {
                            let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                            let m = map.add(t.clone(), Rc::new(InnerTree::Leave(q.to_vec(), id)));
                            Ok((error, log_info, table, Rc::new(InnerTree::Node(m, *assoc2))))
                        }
                        Some(inner_tree2) => {
                            let (error, log_info, table2, inner_tree3) =
                                self.aux_inner(log_info, error, assoc, q, inner_tree2, table)?;
                            if Rc::ptr_eq(&inner_tree3, inner_tree2) {
                                Ok((error, log_info, table2, inner_tree.clone()))
                            } else {
                                let m = map.add(t.clone(), inner_tree3);
                                Ok((error, log_info, table2, Rc::new(InnerTree::Node(m, *assoc2))))
                            }
                        }
                    },
                    InnerTree::Leave(l2, id2) => self.aux_inner2(log_info, error, suffix, l2, *id2, assoc.clone(), table),
                },
            }
        }

        /// `aux_outer log_info error assoc story_info suffix outer_tree table`
        fn aux_outer(
            &self,
            log_info: LogInfo,
            error: Errors,
            assoc: &StoryEntry,
            suffix: &[PrehashElt],
            outer_tree: &Rc<OuterTree>,
            table: Table,
        ) -> Out<OuterTree> {
            match suffix.split_first() {
                None => match &**outer_tree {
                    OuterTree::Empty => {
                        let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                        Ok((error, log_info, table, Rc::new(OuterTree::Leave(suffix.to_vec(), id))))
                    }
                    OuterTree::Node(map, None) => {
                        let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                        Ok((error, log_info, table, Rc::new(OuterTree::Node(map.clone(), Some(id)))))
                    }
                    OuterTree::Node(map, Some(id2)) => {
                        let (error, graph) = match &assoc.canonic {
                            None => (error, assoc.graph.clone()),
                            Some(_) => warn(
                                self.parameter,
                                error,
                                955,
                                "the canonical form of stories in the outer tree should not have been computed yet",
                                Exn::Failure(
                                    "the canonical form of stories in the outer tree should not have been compute yet"
                                        .into(),
                                ),
                                assoc.graph.clone(),
                            ),
                        };
                        let (error, log_info, cannonic_form) =
                            canonicalize(self.parameter, self.handler, log_info, error, &graph);
                        let cannonic_form = Rc::new(cannonic_form);
                        let (error, assoc) = self.update_assoc(error, cannonic_form.clone(), assoc.clone());
                        let (error, log_info, (table, cannonic_form2)) =
                            get_cannonical_form(self.parameter, self.handler, log_info, error, *id2, table)?;
                        let (error, log_info, table, inner) =
                            self.aux_inner2(log_info, error, &cannonic_form, &cannonic_form2, *id2, assoc, table)?;
                        Ok((error, log_info, table, Rc::new(OuterTree::ToInner(map.clone(), inner))))
                    }
                    // UB-61: the stored story is compared (canonical forms
                    // when the rest is empty, a new story otherwise) instead
                    // of being merged unconditionally
                    OuterTree::Leave(l2, id2) => self.aux_outer2(log_info, error, &[], l2, *id2, table),
                    OuterTree::ToInner(map, inner) => {
                        let (error, log_info, suffix2) =
                            canonicalize(self.parameter, self.handler, log_info, error, &assoc.graph);
                        let suffix2 = Rc::new(suffix2);
                        let (error, assoc) = self.update_assoc(error, suffix2.clone(), assoc.clone());
                        let (error, log_info, table, inner) = self.aux_inner(log_info, error, &assoc, &suffix2, inner, table)?;
                        Ok((error, log_info, table, Rc::new(OuterTree::ToInner(map.clone(), inner))))
                    }
                },
                Some((t, q)) => match &**outer_tree {
                    OuterTree::Empty => {
                        let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                        Ok((error, log_info, table, Rc::new(OuterTree::Leave(suffix.to_vec(), id))))
                    }
                    OuterTree::Node(map, assoc2) => match map.find_option(t) {
                        None => {
                            let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                            let m = map.add(t.clone(), Rc::new(OuterTree::Leave(q.to_vec(), id)));
                            Ok((error, log_info, table, Rc::new(OuterTree::Node(m, *assoc2))))
                        }
                        Some(outer_tree2) => {
                            let (error, log_info, table2, outer_tree3) =
                                self.aux_outer(log_info, error, assoc, q, outer_tree2, table)?;
                            if Rc::ptr_eq(&outer_tree3, outer_tree2) {
                                Ok((error, log_info, table2, outer_tree.clone()))
                            } else {
                                let m = map.add(t.clone(), outer_tree3);
                                Ok((error, log_info, table2, Rc::new(OuterTree::Node(m, *assoc2))))
                            }
                        }
                    },
                    OuterTree::Leave(l2, id2) if l2.first().is_some_and(|t2| t2 != t) => {
                        let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                        let m = Map::empty()
                            .add(l2[0].clone(), Rc::new(OuterTree::Leave(l2[1..].to_vec(), *id2)))
                            .add(t.clone(), Rc::new(OuterTree::Leave(q.to_vec(), id)));
                        Ok((error, log_info, table, Rc::new(OuterTree::Node(m, None))))
                    }
                    OuterTree::Leave(l2, id2) => self.aux_outer2(log_info, error, suffix, l2, *id2, table),
                    // UB-62: the outer map is kept and searched, like the
                    // map of an `Outer_node`
                    OuterTree::ToInner(map, inner) => match map.find_option(t) {
                        None => {
                            let (error, log_info, id, table) = self.add_story(error, log_info, assoc.clone(), table)?;
                            let m = map.add(t.clone(), Rc::new(OuterTree::Leave(q.to_vec(), id)));
                            Ok((error, log_info, table, Rc::new(OuterTree::ToInner(m, inner.clone()))))
                        }
                        Some(outer_tree2) => {
                            let (error, log_info, table2, outer_tree3) =
                                self.aux_outer(log_info, error, assoc, q, outer_tree2, table)?;
                            if Rc::ptr_eq(&outer_tree3, outer_tree2) {
                                Ok((error, log_info, table2, outer_tree.clone()))
                            } else {
                                let m = map.add(t.clone(), outer_tree3);
                                Ok((error, log_info, table2, Rc::new(OuterTree::ToInner(m, inner.clone()))))
                            }
                        }
                    },
                },
            }
        }
    }

    /// `add_story parameter handler log_info error grid pretrace story_info
    /// table`
    #[allow(clippy::too_many_arguments)]
    pub fn add_story(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        grid: Rc<Grid>,
        pretrace: Rc<Vec<Step>>,
        story_info: StoryInfo,
        table: Table,
    ) -> Result<(Errors, LogInfo, Table), Exn> {
        let (error, log_info, graph) = graph_of_grid(parameter, handler, log_info, error, &grid)?;
        add_story_graph(parameter, handler, log_info, error, grid, graph, pretrace, story_info, table)
    }

    /// The part of `add_story` after `graph_of_grid`: adds a story given its
    /// graph (the story-table regression tests build graphs directly)
    #[allow(clippy::too_many_arguments)]
    pub fn add_story_graph(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        grid: Rc<Grid>,
        graph: Graph,
        pretrace: Rc<Vec<Step>>,
        story_info: StoryInfo,
        table: Table,
    ) -> Result<(Errors, LogInfo, Table), Exn> {
        let (error, prehash) = prehash(parameter, handler, error, &graph);
        let graph = Rc::new(graph);
        let story_info = Rc::new(story_info);
        let assoc = StoryEntry { grid, graph: graph.clone(), canonic: None, trace: pretrace, info: Info::of_vec((*story_info).clone()) };
        let ctx = Ctx { parameter, handler, graph, story_info, assoc: assoc.clone() };
        let tree = table.tree.clone();
        let (error, log_info, table, tree) = ctx.aux_outer(log_info, error, &assoc, &prehash, &tree, table)?;
        Ok((error, log_info, Table { tree, ..table }))
    }

    /// `hash_list parameter handler log_info error table`: sorts the
    /// information list of every story by story id
    pub fn hash_list(parameter: &Parameter, _handler: &Handler, log_info: LogInfo, error: Errors, table: Table) -> Result<(Errors, LogInfo, Table), Exn> {
        let kasa = h::get_kasa_parameters(parameter);
        let (error, array) = NearlyInfImperatif::fold(
            kasa,
            error,
            &mut |p2, error, i, e: StoryEntry, array| {
                let mut info = e.info.to_vec();
                info.sort_by(|a, b| a.compare_by_story_id(b));
                NearlyInfImperatif::set(p2, error, i, StoryEntry { info: Info::of_vec(info), ..e }, array)
            },
            &table.array,
            table.array.clone(),
        )?;
        Ok((error, log_info, Table { array, ..table }))
    }

    /// `sort_list parameter handler log_info error table`: the stories,
    /// last id first
    pub fn sort_list(parameter: &Parameter, _handler: &Handler, log_info: LogInfo, error: Errors, table: &Table) -> Result<(Errors, LogInfo, Vec<SortedStory>), Exn> {
        let kasa = h::get_kasa_parameters(parameter);
        let (error, mut l) = NearlyInfImperatif::fold(
            kasa,
            error,
            &mut |_p, error, _, e: StoryEntry, mut l: Vec<SortedStory>| {
                l.push((e.trace, e.grid, e.info.to_vec()));
                Ok((error, l))
            },
            &table.array,
            Vec::new(),
        )?;
        l.reverse();
        Ok((error, log_info, l))
    }

    /// `count_stories table`
    pub fn count_stories(table: &Table) -> i64 {
        table.fresh_id
    }

    /// `fold_table parameter handler log_info error f table a`
    pub fn fold_table<A: Clone>(
        parameter: &Parameter,
        handler: &Handler,
        log_info: LogInfo,
        error: Errors,
        f: &mut FoldTableF<'_, A>,
        table: &Table,
        a: A,
    ) -> Result<(Errors, LogInfo, A), Exn> {
        let kasa = h::get_kasa_parameters(parameter);
        let (a, (b, c)) = NearlyInfImperatif::fold_with_interruption(
            kasa,
            error,
            &mut |p2, error, _, e: StoryEntry, (log_info, a): (LogInfo, A)| {
                let (a, b, c) = f(&h::set_kasa_parameters(p2, parameter), handler, log_info, error, &e.trace, &e.info.to_vec(), a)?;
                Ok((a, (b, c)))
            },
            &table.array,
            (log_info, a),
        )?;
        Ok((a, b, c))
    }
}

// ---------------------------------------------------------------------------
// Choice / StoryTable

/// `StoryTable` (= `Choice (do_we_use_bucket_sort) (BucketTable)
/// (ListTable)`)
#[derive(Debug, Clone)]
pub enum StoryTable {
    A(bucket_table::Table),
    B(list_table::Table),
}

/// `init_table parameter handler log_info error`
pub fn init_table(parameter: &Parameter, handler: &Handler, log_info: LogInfo, error: Errors) -> Result<(Errors, LogInfo, StoryTable), Exn> {
    if h::do_we_use_bucket_sort(parameter) {
        let (e, l, t) = bucket_table::init_table(parameter, handler, log_info, error)?;
        Ok((e, l, StoryTable::A(t)))
    } else {
        let (e, l, t) = list_table::init_table(parameter, handler, log_info, error);
        Ok((e, l, StoryTable::B(t)))
    }
}

/// `add_story parameter handler log_info error grid pretrace info table`
#[allow(clippy::too_many_arguments)]
pub fn add_story(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    grid: Rc<Grid>,
    pretrace: Rc<Vec<Step>>,
    info: StoryInfo,
    table: StoryTable,
) -> Result<(Errors, LogInfo, StoryTable), Exn> {
    match table {
        StoryTable::A(t) => {
            let (e, l, t) = bucket_table::add_story(parameter, handler, log_info, error, grid, pretrace, info, t)?;
            Ok((e, l, StoryTable::A(t)))
        }
        StoryTable::B(t) => {
            let (e, l, t) = list_table::add_story(parameter, handler, log_info, error, grid, pretrace, info, t)?;
            Ok((e, l, StoryTable::B(t)))
        }
    }
}

/// `hash_list parameter handler log_info error table`
pub fn hash_list(parameter: &Parameter, handler: &Handler, log_info: LogInfo, error: Errors, table: StoryTable) -> Result<(Errors, LogInfo, StoryTable), Exn> {
    match table {
        StoryTable::A(t) => {
            let (e, l, t) = bucket_table::hash_list(parameter, handler, log_info, error, t)?;
            Ok((e, l, StoryTable::A(t)))
        }
        StoryTable::B(t) => {
            let (e, l, t) = list_table::hash_list(parameter, handler, log_info, error, t);
            Ok((e, l, StoryTable::B(t)))
        }
    }
}

/// `sort_list parameter handler log_info error table`
pub fn sort_list(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    table: &StoryTable,
) -> Result<(Errors, LogInfo, Vec<SortedStory>), Exn> {
    match table {
        StoryTable::A(t) => bucket_table::sort_list(parameter, handler, log_info, error, t),
        StoryTable::B(t) => list_table::sort_list(parameter, handler, log_info, error, t),
    }
}

/// `count_stories table`
pub fn count_stories(table: &StoryTable) -> i64 {
    match table {
        StoryTable::A(t) => bucket_table::count_stories(t),
        StoryTable::B(t) => list_table::count_stories(t),
    }
}

/// `fold_table parameter handler log_info error g table a`
pub fn fold_table<A: Clone>(
    parameter: &Parameter,
    handler: &Handler,
    log_info: LogInfo,
    error: Errors,
    g: &mut FoldTableF<'_, A>,
    table: &StoryTable,
    a: A,
) -> Result<(Errors, LogInfo, A), Exn> {
    match table {
        StoryTable::A(t) => bucket_table::fold_table(parameter, handler, log_info, error, g, t, a),
        StoryTable::B(t) => list_table::fold_table(parameter, handler, log_info, error, g, t, a),
    }
}
