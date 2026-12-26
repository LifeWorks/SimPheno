//! Differential test of `Graph_loggers`/`Graph_json` against the OCaml
//! oracle (`dev/oracle/oracle_infra.ml`, command `graph`): random graphs
//! with random node/edge directives printed in every logger mode (on a
//! formatter and on an infinite buffer), byte-compared; plus `Graph_json`
//! round trips and readers on mutated JSON.
//!
//! `INFRA_ORACLE_ROUNDS` (default 20) rounds per mode of
//! `INFRA_ORACLE_OPS` (default 60) ops.
//!
//! UB-39 (fixed): a bad line style is "Not a correct linestyle"; strict
//! against the patched `oracle_infra` of `$KNOWN_DIFFS_PATCHED_BIN`; with
//! the unpatched oracle the Rust text is mapped back to OCaml's
//! "Not a correct headkind" before the comparison.
//!
//! UB-40 (fixed): a DOT edge's line style is separated from its label by a
//! space. Strict against an `oracle_infra` whose `PATCHES` lists UB-40;
//! with another oracle a differing round is accepted (and counted) only if
//! it becomes identical once the Rust output's `" style="` is mapped back
//! to `"style="`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_ds::json::{esc_bytes, Json};
use kappa_logging::channel::Fmt;
use kappa_logging::graph_json;
use kappa_logging::graph_loggers as gl;
use kappa_logging::graph_loggers_sig::{self as gs, Linestyle, Options};
use kappa_logging::loggers::{self, Encoding};
use oracle_client::Oracle;
use serde_json::{json, Value};

/// The `oracle_infra` executable: the patched one of
/// `$KNOWN_DIFFS_PATCHED_BIN` when its `PATCHES` lists `ub` (fixes of
/// batch b2: UB-34, UB-38, UB-39; dev/oracle/known_diffs/build_patched.sh),
/// else the unpatched one; the flag says which
fn infra_oracle(ub: &str) -> (Oracle, bool) {
    match oracle_client::patched_oracle_path("oracle_infra", ub) {
        Some(p) => (Oracle::spawn_path(p).expect("patched oracle_infra"), true),
        None => (Oracle::spawn_named("oracle_infra").expect("oracle"), false),
    }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn int(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.int(v.len())]
    }
}

fn env_usize(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

const MODES: [&str; 17] = [
    "Matrix",
    "HTML_Graph",
    "Js_Graph",
    "HTML",
    "HTML_Tabular",
    "DOT",
    "TXT",
    "TXT_Tabular",
    "XLS",
    "Octave",
    "Matlab",
    "Maple",
    "Mathematica",
    "SBML",
    "DOTNET",
    "Json",
    "GEPHI",
];

fn enc(s: &str) -> Encoding {
    match s {
        "Matrix" => Encoding::Matrix,
        "HTML_Graph" => Encoding::HtmlGraph,
        "Js_Graph" => Encoding::JsGraph,
        "HTML" => Encoding::Html,
        "HTML_Tabular" => Encoding::HtmlTabular,
        "DOT" => Encoding::Dot,
        "TXT" => Encoding::Txt,
        "TXT_Tabular" => Encoding::TxtTabular,
        "XLS" => Encoding::Xls,
        "Octave" => Encoding::Octave,
        "Matlab" => Encoding::Matlab,
        "Maple" => Encoding::Maple,
        "Mathematica" => Encoding::Mathematica,
        "SBML" => Encoding::Sbml,
        "DOTNET" => Encoding::Dotnet,
        "Json" => Encoding::Json,
        "GEPHI" => Encoding::Gephi,
        o => panic!("{o}"),
    }
}

const IDS: [&str; 9] = ["a", "b", "rule 1", "x\"y", "n\tm", "\u{1}c", "obs", "back\\slash", "nl\nx"];
const WORDS: [&str; 8] = ["lbl", "A(x)", "", "a long label with words ", "\"q\"", "@", "%", "<i>"];

fn word(r: &mut Rng) -> String {
    let k = if r.int(6) == 0 { 12 } else { 2 };
    let n = 1 + r.int(k);
    (0..n).map(|_| *r.pick(&WORDS)).collect()
}

fn color(r: &mut Rng) -> &'static str {
    r.pick(&["red", "green", "white", "blue", "black", "lightskyblue", "palegreen", "brown", "yellow", "grey"])
}

fn head(r: &mut Rng) -> &'static str {
    r.pick(&["vee", "Tee", "undirected", "normal"])
}

fn loc(r: &mut Rng) -> Value {
    if r.int(4) == 0 {
        json!({"val": null})
    } else {
        let bl = r.int(5) + 1;
        let el = if r.int(2) == 0 { bl } else { bl + 1 };
        let mut l = serde_json::Map::new();
        if el != bl {
            l.insert("eline".into(), json!(el));
        }
        l.insert("file".into(), json!("f.ka"));
        l.insert("bline".into(), json!(bl));
        l.insert("bchr".into(), json!(r.int(9)));
        l.insert("echr".into(), json!(r.int(9)));
        json!({"val": null, "loc": l})
    }
}

/// Directives in Graph_json's format (an assoc list: kept as a list of
/// pairs, duplicates allowed)
fn directives(r: &mut Rng) -> Vec<(String, Value)> {
    let n = r.int(5);
    (0..n)
        .map(|_| {
            let (k, v) = match r.int(14) {
                0 | 1 => ("color", json!(color(r))),
                2 => ("fillcolor", json!(color(r))),
                3 => ("label", json!(word(r))),
                4 => ("label", json!("L".repeat(if r.int(2) == 0 { 98 + r.int(4) } else { r.int(60) }))),
                5 => ("width", json!(r.int(30))),
                6 => ("height", json!(r.int(30))),
                7 => ("direction", json!(*r.pick(&["Direct", "Reverse", "Undirected", "Both"]))),
                8 => ("shape", json!(*r.pick(&["Invisible", "House", "Invhouse", "rect", "ellipse", "circle"]))),
                9 => ("arrowhead", json!(head(r))),
                10 => ("arrowtail", json!(head(r))),
                11 => ("linestyle", json!(*r.pick(&["Plain", "Dotted", "Dashed"]))),
                12 => ("position", Value::Array((0..r.int(3)).map(|_| loc(r)).collect())),
                _ => {
                    if r.int(2) == 0 {
                        ("contextual help", json!(word(r)))
                    } else {
                        ("on_click", json!({"x": r.int(3)}))
                    }
                }
            };
            (k.to_string(), v)
        })
        .collect()
}

/// Directives in the protocol: a list of `[key, value]` pairs (JSON
/// objects would lose duplicates and order in transit)
fn pairs_text(l: &[(String, Value)]) -> String {
    let parts: Vec<String> = l.iter().map(|(k, v)| json!([k, v]).to_string()).collect();
    format!("[{}]", parts.join(","))
}

/// The JSON text of an assoc list (serde_json maps would merge duplicates)
fn assoc_text(l: &[(String, Value)]) -> String {
    let parts: Vec<String> =
        l.iter().map(|(k, v)| format!("{}:{}", serde_json::to_string(k).unwrap(), v)).collect();
    format!("{{{}}}", parts.join(","))
}

fn to_json(v: &str) -> Json {
    kappa_ds::json_read::parse(v).unwrap()
}

fn rust_directives(d: &Json) -> Vec<Options> {
    let Json::List(l) = d else { panic!() };
    let a = l
        .iter()
        .map(|p| match p {
            Json::List(kv) => (kappa_ds::json_read::to_string(&kv[0]).unwrap(), kv[1].clone()),
            _ => panic!(),
        })
        .collect();
    graph_json::directives_of_json(&Json::Assoc(a)).unwrap()
}

fn modes_value(r: &mut Rng) -> Value {
    Value::Array((0..r.int(3)).map(|_| json!(*r.pick(&MODES))).collect())
}

fn gen_ops(r: &mut Rng, n: usize, ops_text: &mut Vec<String>) {
    let id = |r: &mut Rng| *r.pick(&IDS);
    for _ in 0..n {
        let t = match r.int(26) {
            0 => {
                let fi = if r.int(2) == 0 { Value::Null } else { modes_value(r) };
                let h: Vec<String> = (0..r.int(3)).map(|_| word(r)).collect();
                format!("[\"preamble\",{fi},{},{},{}]", modes_value(r), json!(h), json!(word(r)))
            }
            1 => "[\"foot\"]".into(),
            2 => {
                let fi = if r.int(2) == 0 { Value::Null } else { modes_value(r) };
                format!("[\"comment\",{fi},{},{}]", modes_value(r), json!(word(r)))
            }
            3 => "[\"open_asso\"]".into(),
            4 => "[\"close_asso\"]".into(),
            5 => format!("[\"asso\",{},{}]", json!(word(r)), json!(word(r))),
            6..=10 => format!("[\"node\",{},{}]", pairs_text(&directives(r)), json!(id(r))),
            11..=17 => {
                let p = if r.int(3) == 0 { word(r) } else { String::new() };
                format!("[\"edge\",{},{},{},{}]", pairs_text(&directives(r)), json!(p), json!(id(r)), json!(id(r)))
            }
            18 | 19 => {
                let ids: Vec<&str> = (0..r.int(4)).map(|_| id(r)).collect();
                let st = |r: &mut Rng| *r.pick(&["Plain", "Dotted", "Dashed"]);
                format!(
                    "[\"one_to_n\",{},{},{},{},{}]",
                    pairs_text(&directives(r)),
                    json!(st(r)),
                    json!(st(r)),
                    json!(id(r)),
                    json!(ids)
                )
            }
            20 => "[\"refresh\"]".into(),
            21 => "[\"newline\"]".into(),
            22 => "[\"graph_json\"]".into(),
            23 => format!("[\"id\",{}]", json!(id(r))),
            _ => format!("[\"of_json\",{}]", json!(random_graph_json(r))),
        };
        ops_text.push(t);
    }
}

fn random_graph_json(r: &mut Rng) -> String {
    let node = |r: &mut Rng| {
        let mut f = [("id".to_string(), json!(*r.pick(&IDS))), ("directives".to_string(), json!(null))];
        let d = assoc_text(&directives(r));
        f[1].1 = serde_json::from_str(&d).unwrap_or(Value::Null);
        // directives with duplicate keys: keep the text
        let mut t = format!("{{\"id\":{},\"directives\":{d}}}", f[0].1);
        match r.int(12) {
            0 => t = "{\"id\":1,\"directives\":{}}".into(),
            1 => t = "{\"id\":\"a\"}".into(),
            2 => t = "{\"id\":\"a\",\"dir\":{}}".into(),
            3 => t = "{\"id\":\"a\",\"directives\":{\"color\":\"pink\"}}".into(),
            4 => t = "{\"id\":\"a\",\"directives\":{\"width\":\"1\"}}".into(),
            5 => t = "{\"id\":\"a\",\"directives\":{\"position\":[{\"val\":1}]}}".into(),
            6 => t = "{\"id\":\"a\",\"directives\":{\"position\":[{\"val\":null,\"loc\":{\"file\":\"x\"}}]}}".into(),
            7 => t = "{\"id\":\"a\",\"directives\":{\"linestyle\":1,\"arrowhead\":2}}".into(),
            8 => t = "{\"id\":\"a\",\"directives\":[]}".into(),
            _ => {}
        }
        t
    };
    let edge = |r: &mut Rng| {
        let d = assoc_text(&directives(r));
        let mut t = format!("{{\"source\":{},\"target\":{},\"directives\":{d}}}", json!(*r.pick(&IDS)), json!(*r.pick(&IDS)));
        match r.int(10) {
            0 => t = "{\"source\":\"a\",\"target\":2,\"directives\":{}}".into(),
            1 => t = "{\"source\":\"a\",\"target\":\"b\"}".into(),
            2 => t = "{\"source\":\"a\",\"tgt\":\"b\",\"directives\":{\"direction\":\"Up\"}}".into(),
            _ => {}
        }
        t
    };
    let nodes: Vec<String> = (0..r.int(3)).map(|_| node(r)).collect();
    let edges: Vec<String> = (0..r.int(3)).map(|_| edge(r)).collect();
    match r.int(10) {
        0 => "null".into(),
        1 => format!("{{\"nodes\":[{}]}}", nodes.join(",")),
        2 => format!("{{\"nodes\":[{}],\"edges\":{{}}}}", nodes.join(",")),
        3 => "{\"nodes\":null,\"edges\":null}".to_string(),
        4 => format!("{{\"edges\":[{}],\"nodes\":[{}]}}", edges.join(","), nodes.join(",")),
        _ => format!("{{\"nodes\":[{}],\"edges\":[{}]}}", nodes.join(","), edges.join(",")),
    }
}

fn err_text(e: &str) -> String {
    format!("raised {}", e.trim_start_matches('\u{1}'))
}

fn run_rust(mode: &str, inf: bool, ops: &[Json]) -> Value {
    let f = Fmt::buffer();
    let m = Some(enc(mode));
    let l = if inf { loggers::open_infinite_buffer(m) } else { loggers::open_logger_from_formatter(m, &f) };
    let g = gs::extend_logger(&l);
    let mut outs: Vec<Value> = Vec::new();
    let modes = |j: &Json| -> Vec<Encoding> {
        match j {
            Json::List(l) => l.iter().map(|x| enc(&kappa_ds::json_read::to_string(x).unwrap())).collect(),
            _ => panic!(),
        }
    };
    let st = |j: &Json| kappa_ds::json_read::to_string(j).unwrap();
    let ls = |s: &str| match s {
        "Plain" => Linestyle::Plain,
        "Dotted" => Linestyle::Dotted,
        _ => Linestyle::Dashed,
    };
    for op in ops {
        let Json::List(a) = op else { panic!() };
        match st(&a[0]).as_str() {
            "preamble" => {
                let fi = if a[1] == Json::Null { None } else { Some(modes(&a[1])) };
                let Json::List(h) = &a[3] else { panic!() };
                let h: Vec<String> = h.iter().map(st).collect();
                gl::print_graph_preamble(&g, fi.as_deref(), &modes(&a[2]), &h, &st(&a[4]))
            }
            "foot" => gl::print_graph_foot(&g),
            "comment" => {
                let fi = if a[1] == Json::Null { None } else { Some(modes(&a[1])) };
                gl::print_comment(&g, fi.as_deref(), &modes(&a[2]), &st(&a[3]))
            }
            "open_asso" => gl::open_asso(&g),
            "close_asso" => gl::close_asso(&g),
            "asso" => gl::print_asso(&g, &st(&a[1]), &st(&a[2])),
            "node" => gl::print_node(&g, &rust_directives(&a[1]), &st(&a[2])),
            "edge" => gl::print_edge(&g, &rust_directives(&a[1]), &st(&a[2]), &st(&a[3]), &st(&a[4])),
            "one_to_n" => {
                let Json::List(ids) = &a[5] else { panic!() };
                let ids: Vec<String> = ids.iter().map(st).collect();
                gl::print_one_to_n_relation(
                    &g,
                    &rust_directives(&a[1]),
                    ls(&st(&a[2])),
                    ls(&st(&a[3])),
                    &st(&a[4]),
                    &ids,
                )
            }
            "refresh" => gs::refresh_id(&g),
            "newline" => loggers::print_newline(&l),
            "graph_json" => {
                let j = graph_json::to_json(&gs::graph_of_logger(&g));
                let back = graph_json::to_json(&graph_json::of_json(&j).unwrap()).to_compact_string();
                outs.push(json!(esc_bytes(
                    &ocaml_compat::ostr::to_bytes(&format!("{}#{back}", j.to_compact_string()))
                )));
            }
            "of_json" => {
                let s = match graph_json::of_json(&to_json(&st(&a[1]))) {
                    Ok(gr) => graph_json::to_json(&gr).to_compact_string(),
                    Err(e) => err_text(&e),
                };
                outs.push(json!(esc_bytes(&ocaml_compat::ostr::to_bytes(&s))));
            }
            "id" => outs.push(json!(gs::int_of_string_id(&g, &st(&a[1])))),
            o => panic!("{o}"),
        }
    }
    if inf {
        loggers::flush_buffer(&l, &f);
    }
    f.print_flush();
    json!({"buf": esc_bytes(&f.contents()), "outs": outs})
}

#[test]
fn graph_vs_oracle() {
    if oracle_client::skip_requested() {
        return;
    }
    let (mut oracle, patched) = infra_oracle("UB-39");
    let ub40 = oracle_client::patched_oracle_path("oracle_infra", "UB-40").is_some();
    let mut known40 = 0;
    let rounds = env_usize("INFRA_ORACLE_ROUNDS", 20);
    let n = env_usize("INFRA_ORACLE_OPS", 60);
    let mut total = 0;
    let mut bytes = 0;
    for round in 0..rounds {
        for (mi, mode) in MODES.iter().enumerate() {
            for inf in [false, true] {
                let mut r = Rng(0x6EAF_0001 + (round * 1000 + mi * 2 + inf as usize) as u64 * 2_654_435_761);
                let mut texts = Vec::new();
                gen_ops(&mut r, n, &mut texts);
                let ops_text = format!("[{}]", texts.join(","));
                let req_text =
                    format!("{{\"cmd\":\"graph\",\"mode\":\"{mode}\",\"sink\":\"{}\",\"ops\":{ops_text}}}", if inf { "inf" } else { "fmt" });
                let req: Value = serde_json::from_str(&req_text).unwrap();
                let o = oracle.call(&req).unwrap_or_else(|e| panic!("{e}: {req}"));
                let Json::List(ops) = to_json(&ops_text) else { panic!() };
                let rr = run_rust(mode, inf, &ops);
                let rr = if patched {
                    rr
                } else {
                    serde_json::from_str(&rr.to_string().replace("Not a correct linestyle", "Not a correct headkind")).unwrap()
                };
                let unfixed40 = |v: &Value| -> Value {
                    serde_json::from_str(&v.to_string().replace("\\\" style=\\\"", "\\\"style=\\\"")).unwrap()
                };
                if o != rr && !ub40 && o == unfixed40(&rr) {
                    known40 += 1; // UB-40 not in this oracle
                } else if o != rr {
                    for (i, t) in texts.iter().enumerate() {
                        eprintln!("op {i}: {t}");
                    }
                    let (a, b) = (o["buf"].as_str().unwrap_or(""), rr["buf"].as_str().unwrap_or(""));
                    let i = a.bytes().zip(b.bytes()).take_while(|(x, y)| x == y).count();
                    let lo = i.saturating_sub(300);
                    panic!(
                        "round {round} mode {mode} inf {inf}: differ at {i}\nocaml ...{}\nrust  ...{}\nouts ocaml {}\nouts rust  {}",
                        &a[lo.min(a.len())..(i + 200).min(a.len())],
                        &b[lo.min(b.len())..(i + 200).min(b.len())],
                        o["outs"],
                        rr["outs"]
                    );
                }
                total += n;
                bytes += a_len(&o);
            }
        }
    }
    eprintln!(
        "graph_vs_oracle: {total} ops, {bytes} output bytes compared (oracle with UB-40: {ub40}; {known40} rounds KNOWN(UB-40))"
    );
}

fn a_len(o: &Value) -> usize {
    o["buf"].as_str().map_or(0, str::len)
}

#[test]
fn ub39_bad_linestyle_message() {
    let e = graph_json::linestyle_of_json(&Json::String("Wavy".into())).unwrap_err();
    assert!(e.contains("Not a correct linestyle"), "{e}");
    let e = graph_json::headkind_of_json(&Json::String("Wavy".into())).unwrap_err();
    assert!(e.contains("Not a correct headkind"), "{e}");
}
