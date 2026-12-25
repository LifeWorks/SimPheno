//! Port of core/classical_graphs/graph_json.ml: `Graph_loggers_sig.graph`
//! to and from JSON.
//!
//! Faithfulness points:
//! - readers return `JResult` (the error is OCaml's exception text, see
//!   `kappa_ds::json_read`); evaluation order is OCaml's: `List.rev_map`
//!   readers (`JsonUtil.to_list`/`to_assoc`) read the last element first,
//!   tuples are read right to left (`edges` before `nodes`, `directives`
//!   before the ids), so the first error raised is OCaml's;
//! - `linestyle_of_json` reports "Not a correct linestyle" (fixed upstream
//!   bug UB-39: OCaml said "headkind");
//! - `Position` locations are `Loc.yojson_of_annoted JsonUtil.of_unit`
//!   without file table (`{"val":null,"loc":...}`, `{"val":null}` for a
//!   dummy location).

use crate::graph_loggers_sig::{Color, Direction, Graph, Headkind, Linestyle, Options, Shape};
use kappa_ds::json::Json;
use kappa_ds::json_read::{self as jr, catch_nf, type_error, JResult, NOT_FOUND};
use kappa_ds::loc::{self, Loc};

fn s(x: &str) -> Json {
    Json::str(x)
}

pub fn direction_to_json(d: Direction) -> Json {
    s(match d {
        Direction::Direct => "Direct",
        Direction::Reverse => "Reverse",
        Direction::Undirected => "Undirected",
        Direction::Both => "Both",
    })
}

pub fn shape_to_json(x: Shape) -> Json {
    s(match x {
        Shape::Invisible => "Invisible",
        Shape::House => "House",
        Shape::Invhouse => "Invhouse",
        Shape::Rect => "rect",
        Shape::Ellipse => "ellipse",
        Shape::Circle => "circle",
    })
}

pub fn headkind_to_json(x: Headkind) -> Json {
    s(match x {
        Headkind::Vee => "vee",
        Headkind::Tee => "Tee",
        Headkind::NoHead => "undirected",
        Headkind::Normal => "normal",
    })
}

pub fn linestyle_to_json(x: Linestyle) -> Json {
    s(match x {
        Linestyle::Plain => "Plain",
        Linestyle::Dotted => "Dotted",
        Linestyle::Dashed => "Dashed",
    })
}

pub fn color_to_json(x: Color) -> Json {
    s(match x {
        Color::Red => "red",
        Color::Green => "green",
        Color::White => "white",
        Color::Blue => "blue",
        Color::Black => "black",
        Color::LightSkyBlue => "lightskyblue",
        Color::PaleGreen => "palegreen",
        Color::Brown => "brown",
        Color::Yellow => "yellow",
        Color::Grey => "grey",
    })
}

pub fn directive_to_json(o: &Options) -> (String, Json) {
    let (k, v) = match o {
        Options::Color(c) => ("color", color_to_json(*c)),
        Options::FillColor(c) => ("fillcolor", color_to_json(*c)),
        Options::Label(x) => ("label", Json::String(x.clone())),
        Options::Width(i) => ("width", Json::Int(*i)),
        Options::Height(i) => ("height", Json::Int(*i)),
        Options::Direction(d) => ("direction", direction_to_json(*d)),
        Options::Shape(x) => ("shape", shape_to_json(*x)),
        Options::ArrowHead(h) => ("arrowhead", headkind_to_json(*h)),
        Options::ArrowTail(h) => ("arrowtail", headkind_to_json(*h)),
        Options::LineStyle(l) => ("linestyle", linestyle_to_json(*l)),
        Options::Position(p) => (
            "position",
            Json::List(p.iter().map(|l| loc::yojson_of_annoted(&[], &((), l.clone()), |_| Json::Null)).collect()),
        ),
        Options::ContextualHelp(x) => ("contextual help", Json::String(x.clone())),
        Options::OnClick(j) => ("on_click", j.clone()),
    };
    (k.to_string(), v)
}

pub fn directives_to_json(l: &[Options]) -> Json {
    Json::Assoc(l.iter().map(directive_to_json).collect())
}

pub fn node_to_json((id, d): &(String, Vec<Options>)) -> Json {
    Json::assoc(vec![("id", Json::String(id.clone())), ("directives", directives_to_json(d))])
}

pub fn edge_to_json((id1, id2, d): &(String, String, Vec<Options>)) -> Json {
    Json::assoc(vec![
        ("source", Json::String(id1.clone())),
        ("target", Json::String(id2.clone())),
        ("directives", directives_to_json(d)),
    ])
}

/// `to_json`
pub fn to_json(graph: &Graph) -> Json {
    Json::assoc(vec![
        ("nodes", Json::List(graph.0.iter().map(node_to_json).collect())),
        ("edges", Json::List(graph.1.iter().map(edge_to_json).collect())),
    ])
}

fn str_of(x: &Json) -> Option<&str> {
    match x {
        Json::String(s) => Some(s.as_str()),
        _ => None,
    }
}

pub fn linestyle_of_json(x: &Json) -> JResult<Linestyle> {
    match str_of(x) {
        Some("Plain") => Ok(Linestyle::Plain),
        Some("Dotted") => Ok(Linestyle::Dotted),
        Some("Dashed") => Ok(Linestyle::Dashed),
        _ => Err(type_error("Not a correct linestyle", x)),
    }
}

pub fn headkind_of_json(x: &Json) -> JResult<Headkind> {
    match str_of(x) {
        Some("vee") => Ok(Headkind::Vee),
        Some("Tee") => Ok(Headkind::Tee),
        Some("undirected") => Ok(Headkind::NoHead),
        Some("normal") => Ok(Headkind::Normal),
        _ => Err(type_error("Not a correct headkind", x)),
    }
}

pub fn shape_of_json(x: &Json) -> JResult<Shape> {
    match str_of(x) {
        Some("Invisible") => Ok(Shape::Invisible),
        Some("House") => Ok(Shape::House),
        Some("Invhouse") => Ok(Shape::Invhouse),
        Some("rect") => Ok(Shape::Rect),
        Some("ellipse") => Ok(Shape::Ellipse),
        Some("circle") => Ok(Shape::Circle),
        _ => Err(type_error("Not a correct shape", x)),
    }
}

pub fn direction_of_json(x: &Json) -> JResult<Direction> {
    match str_of(x) {
        Some("Direct") => Ok(Direction::Direct),
        Some("Reverse") => Ok(Direction::Reverse),
        Some("Undirected") => Ok(Direction::Undirected),
        Some("Both") => Ok(Direction::Both),
        _ => Err(type_error("Not a correct direction", x)),
    }
}

pub fn color_of_json(x: &Json) -> JResult<Color> {
    match str_of(x) {
        Some("grey") => Ok(Color::Grey),
        Some("yellow") => Ok(Color::Yellow),
        Some("red") => Ok(Color::Red),
        Some("green") => Ok(Color::Green),
        Some("white") => Ok(Color::White),
        Some("blue") => Ok(Color::Blue),
        Some("black") => Ok(Color::Black),
        Some("lightskyblue") => Ok(Color::LightSkyBlue),
        Some("palegreen") => Ok(Color::PaleGreen),
        Some("brown") => Ok(Color::Brown),
        _ => Err(type_error("Not a correct color", x)),
    }
}

pub fn directive_of_json((k, x): &(String, Json)) -> JResult<Options> {
    Ok(match (k.as_str(), x) {
        ("color", c) => Options::Color(color_of_json(c)?),
        ("fillcolor", c) => Options::FillColor(color_of_json(c)?),
        ("label", Json::String(s)) => Options::Label(s.clone()),
        ("width", Json::Int(i)) => Options::Width(*i),
        ("height", Json::Int(i)) => Options::Height(*i),
        ("direction", d) => Options::Direction(direction_of_json(d)?),
        ("shape", s) => Options::Shape(shape_of_json(s)?),
        ("arrowhead", h) => Options::ArrowHead(headkind_of_json(h)?),
        ("arrowtail", h) => Options::ArrowTail(headkind_of_json(h)?),
        ("linestyle", l) => Options::LineStyle(linestyle_of_json(l)?),
        ("position", l) => {
            let msg = jr::cant_import("position");
            Options::Position(jr::to_list(l, |j| {
                let ((), loc): ((), Loc) = jr::annoted_of_yojson(&[], j, |u| match u {
                    Json::Null => Ok(()),
                    u => Err(type_error(&msg, u)),
                })?;
                Ok(loc)
            })?)
        }
        ("contextual help", h) => Options::ContextualHelp(jr::to_string(h)?),
        ("on_click", j) => Options::OnClick(j.clone()),
        (_, x) => return Err(type_error("Not a correct directive", x)),
    })
}

/// `JsonUtil.to_assoc ~error_msg f`: the last pair first, `Not_found`
/// caught
fn to_assoc<T>(j: &Json, msg: &str, f: impl FnMut(&(String, Json)) -> JResult<T>) -> JResult<Vec<T>> {
    match j {
        Json::Assoc(l) => {
            let r: JResult<Vec<T>> = l.iter().rev().map(f).collect();
            let mut v = catch_nf(r, msg, j)?;
            v.reverse();
            Ok(v)
        }
        Json::Null => Ok(Vec::new()),
        x => Err(type_error(msg, x)),
    }
}

pub fn directives_of_json(j: &Json) -> JResult<Vec<Options>> {
    to_assoc(j, &jr::cant_import("list of directives"), directive_of_json)
}

fn id_of_json(x: &Json) -> JResult<String> {
    match x {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error("Not a correct id", x)),
    }
}

fn find<'a>(l: &'a [(String, Json)], k: &str) -> JResult<&'a Json> {
    l.iter().find(|(k2, _)| k2 == k).map(|(_, v)| v).ok_or_else(|| NOT_FOUND.to_string())
}

pub fn node_of_json(x: &Json) -> JResult<(String, Vec<Options>)> {
    match x {
        Json::Assoc(l) if l.len() == 2 => catch_nf(
            (|| {
                let d = directives_of_json(find(l, "directives")?)?;
                Ok((id_of_json(find(l, "id")?)?, d))
            })(),
            "Not a correct node",
            x,
        ),
        x => Err(type_error("Not a correct node", x)),
    }
}

pub fn edge_of_json(x: &Json) -> JResult<(String, String, Vec<Options>)> {
    match x {
        Json::Assoc(l) if l.len() == 3 => catch_nf(
            (|| {
                let d = directives_of_json(find(l, "directives")?)?;
                let t = id_of_json(find(l, "target")?)?;
                Ok((id_of_json(find(l, "source")?)?, t, d))
            })(),
            "Not a correct edge",
            x,
        ),
        x => Err(type_error("Not a correct edge", x)),
    }
}

/// `of_json`
pub fn of_json(x: &Json) -> JResult<Graph> {
    match x {
        Json::Assoc(l) if l.len() == 2 => catch_nf(
            (|| {
                let e = jr::to_list_msg(find(l, "edges")?, &jr::cant_import("edge list"), edge_of_json)?;
                let n = jr::to_list_msg(find(l, "nodes")?, &jr::cant_import("node list"), node_of_json)?;
                Ok((n, e))
            })(),
            "Not a correct environment",
            x,
        ),
        x => Err(type_error("Not a correct environment", x)),
    }
}
