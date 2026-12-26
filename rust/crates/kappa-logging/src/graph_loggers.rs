//! Port of core/classical_graphs/graph_loggers.ml: printing graphs (story
//! graphs, influence maps, ...) on a graph logger in DOT, HTML_Graph
//! (dagre-d3 page), Js_Graph, TXT/HTML (edge lists) and Matrix; the
//! Json/GEPHI/Js_Graph/Matrix formats accumulate nodes and edges in the
//! logger (see [`graph_loggers_sig`](crate::graph_loggers_sig)).
//!
//! Faithfulness points (OCaml behaviours kept as they are):
//! - DOT edge attributes: since the UB-40 fix the line style is separated
//!   from a preceding label by a space, like the other attributes
//!   (`label="x" style="dotted"`; upstream printed `label="x"style="dotted"`);
//! - `is_no_edge_attributes` ignores direction and arrow heads/tails: an
//!   edge whose only options are those prints no `[...]` (and an empty
//!   `Position []` never counts as an attribute);
//! - HTML_Graph node labels go through `String.escaped`; edge labels longer
//!   than 100 bytes are cut (`...`) and the full label is printed in a
//!   `<!--...-->` comment after the edge;
//! - `matrix_string_of_options` multiplies in OCaml's 63-bit integers
//!   (wrapping);
//! - `print_node` in HTML_Graph mode with only directives that leave the
//!   attributes at their defaults prints `g.setNode(i, {  });`.

use crate::graph_loggers_sig::{
    self as gs, Color, Direction, Headkind, Linestyle, Options, Shape, T,
};
use crate::loggers::{self, Encoding, Logger};
use ocaml_compat::format::Arg;
use ocaml_compat::ostr;

fn lift(t: &T) -> &Logger {
    gs::lift(t)
}

fn lp(t: &T, fmt: &str, args: &mut [Arg<'_>]) {
    loggers::fprintf(lift(t), fmt, args)
}

fn nl(t: &T) {
    loggers::print_newline(lift(t))
}

/// `dot_color_encoding`
pub fn dot_color_encoding(x: Color) -> &'static str {
    match x {
        Color::Yellow => "yellow",
        Color::Grey => "grey",
        Color::Red => "red",
        Color::Green => "green",
        Color::White => "white",
        Color::Blue => "blue",
        Color::Black => "black",
        Color::LightSkyBlue => "#87ceeb",
        Color::PaleGreen => "#98fb98",
        Color::Brown => "brown",
    }
}

/// `svg_color_encoding`
pub fn svg_color_encoding(x: Color) -> &'static str {
    match x {
        Color::Yellow => "#ff3",
        Color::Grey => "#aaa",
        Color::Red => "#f00",
        Color::Green => "#0f0",
        Color::White => "#fff",
        Color::Blue => "#00f",
        Color::Black => "#000",
        Color::LightSkyBlue => "#8ce",
        Color::PaleGreen => "#9f9",
        Color::Brown => "#fc9",
    }
}

/// `node_attribute` (positions, help and on-click only matter for
/// `is_no_node_attributes`)
#[derive(Debug, Clone, Default, PartialEq)]
struct NodeAttribute {
    color: Option<Color>,
    fillcolor: Option<Color>,
    label: Option<String>,
    width: Option<i64>,
    height: Option<i64>,
    shape: Option<Shape>,
    has_positions: bool,
    has_contextual_help: bool,
    has_on_click: bool,
}

impl NodeAttribute {
    fn is_dummy(&self) -> bool {
        *self == NodeAttribute::default()
    }
}

/// `edge_attribute`
#[derive(Debug, Clone, PartialEq)]
struct EdgeAttribute {
    color: Option<Color>,
    /// most recent first, as the OCaml list
    label: Option<Vec<String>>,
    style: Linestyle,
    direction: Direction,
    arrowhead: Headkind,
    arrowtail: Headkind,
    has_positions: bool,
    has_contextual_help: bool,
    has_on_click: bool,
}

fn dummy_edge() -> EdgeAttribute {
    EdgeAttribute {
        color: None,
        label: None,
        style: Linestyle::Plain,
        direction: Direction::Direct,
        arrowhead: Headkind::Normal,
        arrowtail: Headkind::Normal,
        has_positions: false,
        has_contextual_help: false,
        has_on_click: false,
    }
}

fn is_no_edge_attributes(a: &EdgeAttribute) -> bool {
    dummy_edge()
        == EdgeAttribute { direction: Direction::Direct, arrowhead: Headkind::Normal, arrowtail: Headkind::Normal, ..a.clone() }
}

fn between_attributes_in_dot(t: &T, b: bool) {
    if b {
        lp(t, " ", &mut [])
    }
}

fn between_attributes_in_html(t: &T, b: bool) {
    if b {
        lp(t, ", ", &mut [])
    }
}

const HTML_DEPS: [&str; 2] =
    ["http://d3js.org/d3.v3.min.js", "http://cpettitt.github.io/project/dagre-d3/latest/dagre-d3.min.js"];

fn shall_i_do_it(format: Encoding, filter_in: Option<&[Encoding]>, filter_out: &[Encoding]) -> bool {
    let b1 = match filter_in {
        None => true,
        Some(l) => l.contains(&format),
    };
    b1 && !filter_out.contains(&format)
}

fn print_preamble_shared_html_js(f: &crate::channel::Fmt, title: &str) {
    f.printf("<div class=\"container\">@,", &mut []);
    f.printf("<h1>@[%s@]</h1>@,", &mut [Arg::s(title)]);
    f.printf("<svg width=960 height=600><g/></svg>@,", &mut []);
    f.printf("<script>@,", &mut []);
    f.printf("// Create a new directed graph@,", &mut []);
    f.printf("var g = new dagreD3.graphlib.Graph().setGraph({});@,", &mut []);
}

/// `print_graph_preamble logger ?filter_in ?filter_out ?header title`
/// (`filter_in`: `None` = every format)
pub fn print_graph_preamble(
    t: &T,
    filter_in: Option<&[Encoding]>,
    filter_out: &[Encoding],
    header: &[String],
    title: &str,
) {
    let format = loggers::get_encoding_format(lift(t));
    if !shall_i_do_it(format, filter_in, filter_out) {
        return;
    }
    match format {
        Encoding::Dot => {
            for x in header {
                lp(t, "#%s", &mut [Arg::s(x.as_str())]);
                nl(t);
            }
            lp(t, "digraph G{", &mut []);
            nl(t);
        }
        Encoding::JsGraph => {
            if let Some(f) = loggers::formatter_of_logger(lift(t)) {
                print_preamble_shared_html_js(&f, title)
            }
        }
        Encoding::HtmlGraph => {
            if let Some(f) = loggers::formatter_of_logger(lift(t)) {
                lp(t, "<!--@,", &mut []);
                for x in header {
                    lp(t, "%s", &mut [Arg::s(x.as_str())]);
                    nl(t);
                }
                lp(t, "-->@,", &mut []);
                f.printf("@[<v><!doctype html>@,@,<html>@,", &mut []);
                f.printf("@[<v 2><head>@,<meta charset=\"utf-8\">@,", &mut []);
                f.printf("<title>%s</title>@,", &mut [Arg::s(title)]);
                // Pp.list ~trailing:Pp.space Pp.space dependency
                for d in HTML_DEPS {
                    f.printf("<script src=\"%s\" charset=\"utf-8\"></script>", &mut [Arg::s(d)]);
                    f.printf("@ ", &mut []);
                }
                f.printf(
                    "%t@]@,</head>@,",
                    &mut [Arg::A(&mut |f: &mut ocaml_compat::format::Formatter| {
                        let mut p = |s: &str| {
                            let r = f.printf(s, &mut []);
                            debug_assert!(r.is_ok());
                        };
                        p("@[<v 2><style>@,");
                        p("dt {float: left; clear: left; width: 20em;}@,");
                        p("dd {font-weight: bold; margin: 0 0 0 21em;}@,");
                        p(".node rect {stroke: #333; fill: #fff;}@,");
                        p(".edgePath path {stroke: #333; fill: #333; stroke-width: 1.5px;}");
                        p("@]@,</style>");
                    })],
                );
                f.printf("@[<v 2><body>@,", &mut []);
                print_preamble_shared_html_js(&f, title);
            }
        }
        _ => {}
    }
}

fn string_of_arrow_in_html(t: &T, b: bool, title: &str, style: Headkind) -> bool {
    match style {
        Headkind::Tee | Headkind::Normal | Headkind::NoHead => b,
        Headkind::Vee => {
            between_attributes_in_html(t, b);
            lp(t, "%s: \"vee\"", &mut [Arg::s(title)]);
            true
        }
    }
}

fn merge(s: Headkind, s2: Headkind) -> Headkind {
    if s == Headkind::NoHead {
        s2
    } else {
        s
    }
}

/// OCaml 63-bit integer multiplication (wrapping)
fn mul63(a: i64, b: i64) -> i64 {
    (a.wrapping_mul(b) << 1) >> 1
}

fn matrix_string_of_options(l: &[Vec<Options>]) -> String {
    let mut i: i64 = 1;
    for ol in l {
        for o in ol {
            if let Options::Color(x) = o {
                let k = match x {
                    Color::Brown => 7,
                    Color::Black | Color::White => 1,
                    Color::Green => 3,
                    Color::Red => -1,
                    Color::Blue => 5,
                    Color::LightSkyBlue => 11,
                    Color::PaleGreen => 13,
                    Color::Grey => 17,
                    Color::Yellow => 19,
                };
                i = mul63(i, k);
            }
        }
    }
    i.to_string()
}

fn print_foot_shared_html_js(t: &T) {
    for ((id1, id2), list) in gs::get_edge_map(t) {
        let id1_int = gs::int_of_string_id(t, &id1);
        let id2_int = gs::int_of_string_id(t, &id2);
        let mut a = dummy_edge();
        for ol in list.iter().rev() {
            for o in ol {
                match o {
                    Options::Label(s) => match &mut a.label {
                        None => a.label = Some(vec![s.clone()]),
                        Some(l) => {
                            l.insert(0, ",".to_string());
                            l.insert(0, s.clone());
                        }
                    },
                    Options::Color(s) => match a.color {
                        None => a.color = Some(*s),
                        Some(s2) if *s == s2 => {}
                        Some(_) => a.color = Some(Color::Brown),
                    },
                    Options::LineStyle(s) => a.style = *s,
                    Options::Direction(s) => a.direction = *s,
                    Options::ArrowTail(s) => a.arrowtail = merge(*s, a.arrowtail),
                    Options::ArrowHead(s) => a.arrowhead = merge(*s, a.arrowhead),
                    Options::Position(p) => a.has_positions |= !p.is_empty(),
                    Options::ContextualHelp(_) => a.has_contextual_help = true,
                    Options::OnClick(_) => a.has_on_click = true,
                    Options::Shape(_) | Options::Width(_) | Options::Height(_) | Options::FillColor(_) => {}
                }
            }
        }
        lp(t, "g.setEdge(%i,%i,{ ", &mut [Arg::I(id1_int), Arg::I(id2_int)]);
        match a.direction {
            Direction::Undirected => {
                a.arrowhead = Headkind::NoHead;
                a.arrowtail = Headkind::NoHead;
            }
            Direction::Direct => a.arrowtail = Headkind::NoHead,
            Direction::Reverse => a.arrowhead = Headkind::NoHead,
            Direction::Both => {}
        }
        let mut b = false;
        let mut s_opt = None;
        if let Some(l) = &a.label {
            lp(t, "label: \"", &mut []);
            let mut s: Vec<u8> = Vec::new();
            for x in l.iter().rev() {
                s.extend_from_slice(&ostr::to_bytes(x));
            }
            let s2 = if s.len() > 100 {
                let mut c = s[..100].to_vec();
                c.extend_from_slice(b"...");
                s_opt = Some(s);
                c
            } else {
                s
            };
            lp(t, "%s\"", &mut [Arg::S(std::borrow::Cow::Owned(s2))]);
            b = true;
        }
        if let Some(c) = a.color {
            between_attributes_in_html(t, b);
            let color = svg_color_encoding(c);
            lp(
                t,
                "style: \"stroke: %s; fill: white\", arrowheadStyle: \"fill: %s; stroke: %s\"",
                &mut [Arg::s(color), Arg::s(color), Arg::s(color)],
            );
            b = true;
        }
        let b = string_of_arrow_in_html(t, b, "arrowhead", a.arrowhead);
        let _ = string_of_arrow_in_html(t, b, "arrowtail", a.arrowtail);
        lp(t, " });@,", &mut []);
        if let Some(s) = s_opt {
            lp(t, "<!--%s-->\n", &mut [Arg::S(std::borrow::Cow::Owned(s))]);
        }
    }
    if let Some(f) = loggers::formatter_of_logger(lift(t)) {
        f.printf("var svg = d3.select(\"svg\"),inner = svg.select(\"g\");@,", &mut []);
        f.printf("// Set up zoom support@,", &mut []);
        f.printf("var zoom = d3.behavior.zoom().on(\"zoom\", function() {@,", &mut []);
        f.printf("inner.attr(\"transform\", \"translate(\" + d3.event.translate + \")\" +@,", &mut []);
        f.printf("\"scale(\" + d3.event.scale + \")\");@,});@,svg.call(zoom);", &mut []);
        f.printf("// Create the renderer@, var render = new dagreD3.render();@,", &mut []);
        f.printf("// Run the renderer. This is what draws the final graph.@,", &mut []);
        f.printf("render(inner, g);@,", &mut []);
        f.printf("// Center the graph@,var initialScale = 0.75;@,", &mut []);
        f.printf("zoom@,", &mut []);
        f.printf(".translate([(svg.attr(\"width\") - g.graph().width * initialScale) / 2, 20])@,", &mut []);
        f.printf(".scale(initialScale)@,.event(svg);@,", &mut []);
        f.printf("svg.attr('height', g.graph().height * initialScale + 40);", &mut []);
        f.printf("@,</script>", &mut []);
        f.printf("@,</div>", &mut []);
    }
}

/// `print_graph_foot`
pub fn print_graph_foot(t: &T) {
    let l = lift(t);
    match loggers::get_encoding_format(l) {
        Encoding::Dot => {
            lp(t, "}", &mut []);
            nl(t);
        }
        Encoding::Matrix => {
            let nodes = gs::get_nodes(t);
            lp(t, "\"rules\" :", &mut []);
            nl(t);
            loggers::open_row(l);
            let mut sep = "";
            for (s, _) in &nodes {
                lp(t, "%s\"%s\"", &mut [Arg::s(sep), Arg::s(s.as_str())]);
                sep = ", ";
            }
            loggers::close_row(l);
            lp(t, ",", &mut []);
            nl(t);
            lp(t, "\"hits\" :", &mut []);
            nl(t);
            loggers::open_row(l);
            let mut sep = "";
            for _ in &nodes {
                lp(t, "%s1", &mut [Arg::s(sep)]);
                sep = ", ";
            }
            loggers::close_row(l);
            lp(t, ",", &mut []);
            nl(t);
            lp(t, "\"fluxs\" :", &mut []);
            nl(t);
            loggers::open_row(l);
            let mut b = false;
            for (s1, _) in &nodes {
                if b {
                    lp(t, ",", &mut []);
                    nl(t);
                }
                loggers::open_row(l);
                let mut sep = "";
                for (s2, _) in &nodes {
                    let color_value = match gs::find_edge_options(t, s1, s2) {
                        None => "0".to_string(),
                        Some(o) => matrix_string_of_options(&o),
                    };
                    lp(t, "%s%s", &mut [Arg::s(sep), Arg::s(color_value.as_str())]);
                    sep = ", ";
                }
                loggers::close_row(l);
                b = true;
            }
            loggers::close_row(l);
            nl(t);
        }
        Encoding::JsGraph => print_foot_shared_html_js(t),
        Encoding::HtmlGraph => {
            if let Some(f) = loggers::formatter_of_logger(l) {
                print_foot_shared_html_js(t);
                f.printf("@,</body>@]@,</html>@]@.", &mut []);
            }
        }
        _ => {}
    }
}

/// `print_comment logger ?filter_in ?filter_out string`
pub fn print_comment(t: &T, filter_in: Option<&[Encoding]>, filter_out: &[Encoding], s: &str) {
    let format = loggers::get_encoding_format(lift(t));
    if shall_i_do_it(format, filter_in, filter_out) {
        match format {
            Encoding::Dot => lp(t, "#%s", &mut [Arg::s(s)]),
            Encoding::HtmlGraph | Encoding::JsGraph => lp(t, "%s", &mut [Arg::s(s)]),
            _ => {}
        }
    }
}

/// `open_asso`
pub fn open_asso(t: &T) {
    if let Encoding::HtmlGraph | Encoding::JsGraph = loggers::get_encoding_format(lift(t)) {
        lp(t, "\t<p><dl>\n", &mut [])
    }
}

/// `close_asso`
pub fn close_asso(t: &T) {
    if let Encoding::HtmlGraph | Encoding::JsGraph = loggers::get_encoding_format(lift(t)) {
        lp(t, "\t\t</dl></p>\n", &mut [])
    }
}

/// `print_asso`
pub fn print_asso(t: &T, s1: &str, s2: &str) {
    match loggers::get_encoding_format(lift(t)) {
        Encoding::Dot => lp(t, "/*%s %s*/", &mut [Arg::s(s1), Arg::s(s2)]),
        Encoding::HtmlGraph | Encoding::JsGraph => {
            lp(t, "\t\t\t<dt>%s</dt><dd>%s</dd>", &mut [Arg::s(s1), Arg::s(s2)])
        }
        _ => {}
    }
}

/// `shape_in_dot`
pub fn shape_in_dot(s: Shape) -> &'static str {
    match s {
        Shape::Invisible => "style=invis",
        Shape::Invhouse => "shape=invhouse",
        Shape::House => "shape=house",
        Shape::Rect => "shape=box",
        Shape::Ellipse => "shape=ellipse",
        Shape::Circle => "shape=circle",
    }
}

fn shape_in_html(s: Shape) -> &'static str {
    match s {
        Shape::Invisible => "style: \"visibility:hidden\"",
        Shape::Invhouse => "shape: \"invhouse\"",
        Shape::House => "shape: \"house\"",
        Shape::Rect => "shape: \"rect\"",
        Shape::Ellipse | Shape::Circle => "shape: \"ellipse\"",
    }
}

fn string_of_arrow_head_in_dot(s: Headkind) -> &'static str {
    match s {
        Headkind::Normal => ">",
        Headkind::Vee => "|>",
        Headkind::Tee => "|",
        Headkind::NoHead => "",
    }
}

fn string_of_arrow_tail_in_dot(s: Headkind) -> &'static str {
    match s {
        Headkind::Normal => "<",
        Headkind::Vee => "<|",
        Headkind::Tee => "|",
        Headkind::NoHead => "",
    }
}

/// OCaml `String.escaped`
pub fn string_escaped(s: &str) -> String {
    let b = ostr::to_bytes(s);
    let mut o: Vec<u8> = Vec::with_capacity(b.len());
    for &c in b.iter() {
        match c {
            b'"' => o.extend_from_slice(b"\\\""),
            b'\\' => o.extend_from_slice(b"\\\\"),
            b'\n' => o.extend_from_slice(b"\\n"),
            b'\t' => o.extend_from_slice(b"\\t"),
            b'\r' => o.extend_from_slice(b"\\r"),
            8 => o.extend_from_slice(b"\\b"),
            32..=126 => o.push(c),
            _ => o.extend_from_slice(format!("\\{c:03}").as_bytes()),
        }
    }
    ostr::of_bytes(&o)
}

/// `print_node logger ?directives id`
pub fn print_node(t: &T, directives: &[Options], id: &str) {
    let format = loggers::get_encoding_format(lift(t));
    let mut a = NodeAttribute::default();
    if let Encoding::Dot | Encoding::HtmlGraph | Encoding::JsGraph | Encoding::Txt | Encoding::Gephi = format {
        for o in directives {
            match o {
                Options::Label(s) => a.label = Some(s.clone()),
                Options::Color(s) => a.color = Some(*s),
                Options::FillColor(s) => a.fillcolor = Some(*s),
                Options::Width(i) => a.width = Some(*i),
                Options::Height(i) => a.height = Some(*i),
                Options::Shape(s) => a.shape = Some(*s),
                Options::Position(p) => a.has_positions |= !p.is_empty(),
                Options::OnClick(_) => a.has_on_click = true,
                Options::ContextualHelp(_) => a.has_contextual_help = true,
                Options::LineStyle(_) | Options::Direction(_) | Options::ArrowTail(_) | Options::ArrowHead(_) => {}
            }
        }
    }
    match format {
        Encoding::Dot => {
            lp(t, "\"%s\"", &mut [Arg::s(id)]);
            if !a.is_dummy() {
                lp(t, " [", &mut []);
                let mut b = false;
                if let Some(s) = &a.label {
                    lp(t, "label=\"%s\"", &mut [Arg::s(s.as_str())]);
                    b = true;
                }
                if let Some(s) = a.shape {
                    between_attributes_in_dot(t, b);
                    lp(t, "%s", &mut [Arg::s(shape_in_dot(s))]);
                    b = true;
                }
                if let Some(i) = a.width {
                    between_attributes_in_dot(t, b);
                    lp(t, "width=\"%ipx\"", &mut [Arg::I(i)]);
                    b = true;
                }
                if let Some(i) = a.height {
                    between_attributes_in_dot(t, b);
                    lp(t, "height=\"%ipx\"", &mut [Arg::I(i)]);
                    b = true;
                }
                if let Some(s) = a.color {
                    between_attributes_in_dot(t, b);
                    lp(t, "color=\"%s\"", &mut [Arg::s(dot_color_encoding(s))]);
                    b = true;
                }
                if let Some(s) = a.fillcolor {
                    between_attributes_in_dot(t, b);
                    lp(t, "fillcolor=\"%s\" style=filled", &mut [Arg::s(dot_color_encoding(s))]);
                }
                lp(t, "];", &mut []);
                nl(t);
            }
        }
        Encoding::HtmlGraph => {
            let id_int = gs::int_of_string_id(t, id);
            lp(t, "g.setNode(%i, { ", &mut [Arg::I(id_int)]);
            if !a.is_dummy() {
                let s = string_escaped(a.label.as_deref().unwrap_or(id));
                lp(t, "label: \"%s\"", &mut [Arg::s(s.as_str())]);
                if let Some(s) = a.shape {
                    between_attributes_in_html(t, true);
                    lp(t, "%s", &mut [Arg::s(shape_in_html(s))]);
                }
                if let Some(i) = a.width {
                    between_attributes_in_html(t, true);
                    lp(t, "width: \"%i\"", &mut [Arg::I(i)]);
                }
                if let Some(i) = a.height {
                    between_attributes_in_html(t, true);
                    lp(t, "height: \"%i\"", &mut [Arg::I(i)]);
                }
                if let Some(s) = a.color {
                    between_attributes_in_html(t, true);
                    lp(t, "color: \"%s\"", &mut [Arg::s(svg_color_encoding(s))]);
                }
                if let Some(s) = a.fillcolor {
                    between_attributes_in_html(t, true);
                    lp(t, "style: \"fill: %s\" ", &mut [Arg::s(svg_color_encoding(s))]);
                }
            }
            lp(t, " });@,", &mut []);
        }
        Encoding::Txt => {
            match &a.label {
                None => lp(t, "Node: %s", &mut [Arg::s(id)]),
                Some(label) => lp(t, "Node:%s, Label:%s", &mut [Arg::s(id), Arg::s(label.as_str())]),
            }
            nl(t);
        }
        Encoding::Gephi | Encoding::Matrix | Encoding::JsGraph | Encoding::Json => {
            gs::add_node(t, id, directives.to_vec())
        }
        _ => {}
    }
}

/// `print_edge logger ?directives ?prefix id1 id2` (`prefix` defaults to
/// `""`)
pub fn print_edge(t: &T, directives: &[Options], prefix: &str, id1: &str, id2: &str) {
    let format = loggers::get_encoding_format(lift(t));
    let mut a = dummy_edge();
    if let Encoding::Matrix
    | Encoding::Dot
    | Encoding::HtmlGraph
    | Encoding::JsGraph
    | Encoding::Json
    | Encoding::Txt
    | Encoding::Html
    | Encoding::Gephi = format
    {
        for o in directives {
            match o {
                Options::Label(s) => a.label = Some(vec![s.clone()]),
                Options::Color(s) => a.color = Some(*s),
                Options::LineStyle(s) => a.style = *s,
                Options::Direction(s) => a.direction = *s,
                Options::ArrowTail(s) => a.arrowtail = *s,
                Options::ArrowHead(s) => a.arrowhead = *s,
                Options::Position(p) => a.has_positions |= !p.is_empty(),
                Options::ContextualHelp(_) => a.has_contextual_help = true,
                Options::OnClick(_) => a.has_on_click = true,
                Options::Shape(_) | Options::Width(_) | Options::Height(_) | Options::FillColor(_) => {}
            }
        }
    }
    match format {
        Encoding::Dot => {
            let one = "-";
            let two = "--";
            let direction = match a.direction {
                Direction::Direct => format!("{one}{}", string_of_arrow_head_in_dot(Headkind::Normal)),
                Direction::Undirected => two.to_string(),
                Direction::Both => format!(
                    "{}{one}{}",
                    string_of_arrow_tail_in_dot(Headkind::Normal),
                    string_of_arrow_head_in_dot(Headkind::Normal)
                ),
                Direction::Reverse => format!("{}{one}", string_of_arrow_tail_in_dot(Headkind::Normal)),
            };
            lp(t, "\"%s\" %s \"%s\"", &mut [Arg::s(id1), Arg::s(direction.as_str()), Arg::s(id2)]);
            if !is_no_edge_attributes(&a) {
                lp(t, " [", &mut []);
                let mut b = false;
                if let Some(l) = &a.label {
                    lp(t, "label=\"", &mut []);
                    for s in l.iter().rev() {
                        lp(t, "%s", &mut [Arg::s(s.as_str())]);
                    }
                    lp(t, "\"", &mut []);
                    b = true;
                }
                // UB-40: a separator after the label (upstream wrote none)
                match a.style {
                    Linestyle::Plain => {}
                    Linestyle::Dotted => {
                        between_attributes_in_dot(t, b);
                        lp(t, "style=\"dotted\"", &mut []);
                        b = true;
                    }
                    Linestyle::Dashed => {
                        between_attributes_in_dot(t, b);
                        lp(t, "style=\"dashed\"", &mut []);
                        b = true;
                    }
                }
                if let Some(s) = a.color {
                    between_attributes_in_dot(t, b);
                    lp(t, "color=\"%s\"", &mut [Arg::s(dot_color_encoding(s))]);
                    b = true;
                }
                let head = match a.arrowhead {
                    Headkind::Normal => None,
                    Headkind::Tee => Some("arrowhead=\"tee\""),
                    Headkind::Vee => Some("arrowhead=\"vee\""),
                    Headkind::NoHead => Some("arrowhead=\"none\""),
                };
                if let Some(h) = head {
                    between_attributes_in_dot(t, b);
                    lp(t, h, &mut []);
                    b = true;
                }
                let tail = match a.arrowtail {
                    Headkind::Normal => None,
                    Headkind::Tee => Some("arrowtail=\"tee\""),
                    Headkind::Vee => Some("arrowtail=\"vee\""),
                    Headkind::NoHead => Some("arrowtail=\"none\""),
                };
                if let Some(h) = tail {
                    between_attributes_in_dot(t, b);
                    lp(t, h, &mut []);
                }
                lp(t, "];", &mut []);
                nl(t);
            }
        }
        Encoding::Txt | Encoding::Html => {
            let label = a.label.clone().unwrap_or_else(|| vec![String::new()]);
            let arrow = match a.arrowhead {
                Headkind::NoHead => "--",
                Headkind::Normal | Headkind::Vee => "->",
                Headkind::Tee => "-|",
            };
            lp(t, "%s%s %s %s", &mut [Arg::s(prefix), Arg::s(id1), Arg::s(arrow), Arg::s(id2)]);
            for s in label.iter().rev() {
                lp(t, "%s", &mut [Arg::s(s.as_str())]);
            }
            nl(t);
        }
        Encoding::Gephi | Encoding::Matrix | Encoding::Json | Encoding::HtmlGraph | Encoding::JsGraph => {
            gs::add_edge(t, id1, id2, directives.to_vec())
        }
        _ => {}
    }
}

/// `print_one_to_n_relation logger ?directives ?style_one ?style_n id
/// idlist` (styles default to `Plain`)
pub fn print_one_to_n_relation(
    t: &T,
    directives: &[Options],
    style_one: Linestyle,
    style_n: Linestyle,
    id: &str,
    idlist: &[String],
) {
    let fictitious = format!("Fictitious_{id}");
    let mut fict = directives.to_vec();
    match loggers::get_encoding_format(lift(t)) {
        Encoding::HtmlGraph => fict.extend([
            Options::FillColor(Color::Black),
            Options::Height(0),
            Options::Width(0),
            Options::Shape(Shape::Circle),
            Options::Label(String::new()),
        ]),
        _ => fict.extend([
            Options::Height(0),
            Options::Width(0),
            Options::Shape(Shape::Invisible),
            Options::Label(String::new()),
        ]),
    }
    let with_style = |s: Linestyle| {
        let mut d = directives.to_vec();
        if s != Linestyle::Plain {
            d.push(Options::LineStyle(s));
        }
        d
    };
    let d_one = with_style(style_one);
    let d_n = with_style(style_n);
    print_node(t, &fict, &fictitious);
    print_edge(t, &d_one, "", &fictitious, id);
    for id2 in idlist {
        print_edge(t, &d_n, "", &fictitious, id2);
    }
}
