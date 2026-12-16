//! Port of core/classical_graphs/graph_loggers_sig.ml: the vocabulary of
//! graph outputs (shapes, colors, arrow heads, node/edge options) and the
//! graph logger `t` (a [`Logger`] plus the node/edge accumulators used by
//! the buffered formats).
//!
//! Faithfulness: `t`'s fields are OCaml `ref`s shared by every copy of the
//! record, so [`T`] is a reference-counted handle; `id_map` and
//! `edges_map` are `Mods.StringMap`/`Mods.String2Map` (only `find_option`
//! and `add` are used, so a `BTreeMap` with OCaml's string order --
//! byte-wise -- behaves the same).

use crate::loggers::Logger;
use kappa_ds::json::Json;
use kappa_ds::loc::Loc;
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Direction {
    Direct,
    Reverse,
    Undirected,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Shape {
    Invisible,
    House,
    Rect,
    Ellipse,
    Circle,
    Invhouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Headkind {
    Normal,
    Vee,
    Tee,
    NoHead,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Linestyle {
    Plain,
    Dotted,
    Dashed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Color {
    Red,
    Green,
    White,
    Blue,
    Black,
    LightSkyBlue,
    PaleGreen,
    Brown,
    Yellow,
    Grey,
}

/// `Graph_loggers_sig.options`
#[derive(Debug, Clone, PartialEq)]
pub enum Options {
    Color(Color),
    FillColor(Color),
    Label(String),
    /// pixels
    Width(i64),
    /// pixels
    Height(i64),
    Direction(Direction),
    Shape(Shape),
    ArrowHead(Headkind),
    ArrowTail(Headkind),
    LineStyle(Linestyle),
    OnClick(Json),
    ContextualHelp(String),
    Position(Vec<Loc>),
}

/// One entry of `get_edge_map`: `((s1, s2), option lists most recent first)`
pub type EdgeMapEntry = ((String, String), Vec<Vec<Options>>);

type EdgesMap = BTreeMap<(Vec<u8>, Vec<u8>), Vec<Vec<Options>>>;

/// `graph`: nodes and edges in insertion order
pub type Graph = (Vec<(String, Vec<Options>)>, Vec<(String, String, Vec<Options>)>);

#[derive(Debug)]
struct Inner {
    logger: Logger,
    id_map: RefCell<BTreeMap<Vec<u8>, i64>>,
    fresh_id: RefCell<i64>,
    /// most recent first, as the OCaml lists
    nodes: RefCell<Vec<(String, Vec<Options>)>>,
    edges: RefCell<Vec<(String, String, Vec<Options>)>>,
    /// per (s1, s2): option lists, most recent first
    edges_map: RefCell<EdgesMap>,
}

/// `Graph_loggers_sig.t`
#[derive(Debug, Clone)]
pub struct T(Rc<Inner>);

fn key(s: &str) -> Vec<u8> {
    ocaml_compat::ostr::to_bytes(s).into_owned()
}

/// `extend_logger`
pub fn extend_logger(logger: &Logger) -> T {
    T(Rc::new(Inner {
        logger: logger.clone(),
        id_map: RefCell::new(BTreeMap::new()),
        fresh_id: RefCell::new(1),
        nodes: RefCell::new(Vec::new()),
        edges: RefCell::new(Vec::new()),
        edges_map: RefCell::new(BTreeMap::new()),
    }))
}

/// `lift`
pub fn lift(t: &T) -> &Logger {
    &t.0.logger
}

/// `refresh_id` (keeps `edges_map`, as OCaml does)
pub fn refresh_id(t: &T) {
    t.0.id_map.borrow_mut().clear();
    t.0.nodes.borrow_mut().clear();
    t.0.edges.borrow_mut().clear();
    *t.0.fresh_id.borrow_mut() = 1;
}

/// `add_node`
pub fn add_node(t: &T, s: &str, d: Vec<Options>) {
    t.0.nodes.borrow_mut().push((s.to_string(), d));
}

/// `add_edge`
pub fn add_edge(t: &T, s1: &str, s2: &str, d: Vec<Options>) {
    t.0.edges.borrow_mut().push((s1.to_string(), s2.to_string(), d.clone()));
    t.0.edges_map.borrow_mut().entry((key(s1), key(s2))).or_default().insert(0, d);
}

/// `graph_of_logger`: nodes and edges in insertion order
pub fn graph_of_logger(t: &T) -> Graph {
    (t.0.nodes.borrow().clone(), t.0.edges.borrow().clone())
}

/// `get_edge_map`: for each `(s1, s2)` (ascending), the option lists most
/// recent first
pub fn get_edge_map(t: &T) -> Vec<EdgeMapEntry> {
    t.0.edges_map
        .borrow()
        .iter()
        .map(|((a, b), l)| ((ocaml_compat::ostr::of_bytes(a), ocaml_compat::ostr::of_bytes(b)), l.clone()))
        .collect()
}

/// `find_option (s1, s2)` in `get_edge_map t`
pub fn find_edge_options(t: &T, s1: &str, s2: &str) -> Option<Vec<Vec<Options>>> {
    t.0.edges_map.borrow().get(&(key(s1), key(s2))).cloned()
}

/// `get_nodes`: most recent first (the OCaml list)
pub fn get_nodes(t: &T) -> Vec<(String, Vec<Options>)> {
    t.0.nodes.borrow().iter().rev().cloned().collect()
}

/// `int_of_string_id`
pub fn int_of_string_id(t: &T, s: &str) -> i64 {
    if let Some(a) = t.0.id_map.borrow().get(&key(s)) {
        return *a;
    }
    let i = {
        let mut r = t.0.fresh_id.borrow_mut();
        let i = *r;
        *r += 1;
        i
    };
    t.0.id_map.borrow_mut().insert(key(s), i);
    i
}
