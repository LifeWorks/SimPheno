//! The JSON half of core/KaSa_rep/type_interface/public_data.ml (Phase 8d):
//! every `*_to_json` / `*_of_json` (`Yojson.Basic.t`, [`Json`]), with the
//! JSON labels, the public contact map (`User_graph.connected_component`)
//! and the light constraint interfaces.
//!
//! Readers return `kappa_ds::json_read::JResult` (the error is the
//! `Printexc` text of the OCaml exception after `\u{1}`) and follow OCaml's
//! evaluation order (`JsonUtil.to_pair`: the second component first,
//! `to_triple`: the third first, `to_list`: the last element first) and its
//! `Not_found` handlers, so that the first error met is OCaml's.

use crate::public_data::*;
use kappa_ds::json::Json;
use kappa_ds::json_read::{self as jr, cant_import, catch_nf, type_error, JResult, NOT_FOUND};
use kappa_ds::loc::Loc;
use kappa_ds::logical_formulae::{formula_of_json, formula_to_json, Formula};
use kappa_ds::map::Map;
use kappa_sitegraph::user_graph::{CcNode, CcPort, CcSite, ConnectedComponent, Links, Site};

// ---------------------------------------------------------------------------
// JSON labels

pub const AGENT: &str = "agent name";
pub const CONTACTMAP: &str = "contact map";
pub const ACCURACY_STRING: &str = "accuracy";
pub const DEAD_RULES: &str = "dead rules";
pub const CONDITIONALLY_DEAD_RULES: &str = "conditionally dead rules";
pub const DEAD_AGENTS: &str = "dead agents";
pub const CONDITIONALLY_DEAD_AGENTS: &str = "conditionally dead agents";
pub const MAP: &str = "map";
pub const INTERFACE: &str = "interface";
pub const SITE: &str = "site name";
pub const STATESLIST: &str = "states list";
pub const SITENAME: &str = "site_name";
pub const SITETYPE: &str = "site_type";
pub const SITELINKS: &str = "port_links";
pub const SITESTATES: &str = "port_states";
pub const SITENODENAME: &str = "node_type";
pub const SITENODEID: &str = "node_id";
pub const SITENODESITES: &str = "node_sites";
pub const HYP: &str = "site graph";
pub const REFINEMENT: &str = "site graph list";
pub const DOMAIN_NAME: &str = "domain name";
pub const REFINEMENTS_LIST: &str = "refinements list";
pub const REFINEMENT_LEMMAS: &str = "refinement lemmas";
pub const RULE_ID: &str = "id";
pub const AGENT_ID: &str = "id";
pub const LABEL: &str = "label";
pub const AST: &str = "ast";
pub const POSITION: &str = "location";
pub const POSITION_LIST: &str = "location list";
pub const VARIABLE: &str = "variable";
pub const RULE: &str = "rule";
pub const DIRECT: &str = "direct";
pub const SIDE_EFFECT: &str = "side effect";
pub const SOURCE: &str = "source";
pub const TARGET_MAP: &str = "target map";
pub const TARGET: &str = "target";
pub const LOCATION_PAIR_LIST: &str = "location pair list";
pub const RHS: &str = "RHS";
pub const LHS: &str = "LHS";
pub const INFLUENCEMAP: &str = "influence map";
pub const NODESOFINFLUENCEMAP: &str = "nodes of influence map";
pub const WAKEUP: &str = "wake-up map";
pub const INHIBITION: &str = "inhibition map";
pub const NODES: &str = "nodes";
pub const TOTAL_STRING: &str = "total";
pub const FWD_STRING: &str = "fwd";
pub const BWD_STRING: &str = "bwd";
pub const ORIGIN: &str = "origin";
pub const DIRECTION: &str = "direction";
pub const RULE_HIDDEN: &str = "hidden";
pub const ACCURACY_CM: &str = "accuracy_cm";
pub const ACCURACY_SCC: &str = "accuracy_scc";
pub const CONTACTMAPSCC: &str = "contact map scc";
pub const COUNTER: &str = "counter";
pub const INF: &str = "min";
pub const SUP: &str = "max";
pub const KEY: &str = "key";
pub const LOCALITY: &str = "locality";
pub const PROP: &str = "property state";
pub const BIND: &str = "binding state";
pub const FREE: &str = "";
pub const WILDCARD: &str = "?";
pub const BOND_ID: &str = "bond id";
pub const BOUND_TO: &str = "bound to";
pub const BINDING_TYPE: &str = "binding type";

/// `contact_map` (= `User_graph.connected_component`)
pub type ContactMap = ConnectedComponent;

// ---------------------------------------------------------------------------
// JsonUtil with labels

/// `JsonUtil.of_pair ~lab1 ~lab2`
pub fn of_pair(lab1: &str, lab2: &str, a: Json, b: Json) -> Json {
    Json::Assoc(vec![(lab1.to_string(), a), (lab2.to_string(), b)])
}

/// `JsonUtil.of_triple ~lab1 ~lab2 ~lab3`
pub fn of_triple(lab1: &str, lab2: &str, lab3: &str, a: Json, b: Json, c: Json) -> Json {
    Json::Assoc(vec![(lab1.to_string(), a), (lab2.to_string(), b), (lab3.to_string(), c)])
}

/// `JsonUtil.to_pair ~lab1 ~lab2 ~error_msg f1 f2` (the second component
/// first; `Not_found` becomes `Type_error (error_msg, x)`)
pub fn to_pair<A, B>(
    j: &Json,
    lab1: &str,
    lab2: &str,
    msg: &str,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
) -> JResult<(A, B)> {
    match j {
        Json::Assoc(l) if l.len() == 2 => catch_nf(
            (|| {
                let b = f2(jr::assoc_nf(l, lab2)?)?;
                let a = f1(jr::assoc_nf(l, lab1)?)?;
                Ok((a, b))
            })(),
            msg,
            j,
        ),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.to_triple ~lab1 ~lab2 ~lab3 ~error_msg f1 f2 f3`
pub fn to_triple<A, B, C>(
    j: &Json,
    labs: (&str, &str, &str),
    msg: &str,
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
    f3: impl FnOnce(&Json) -> JResult<C>,
) -> JResult<(A, B, C)> {
    match j {
        Json::Assoc(l) if l.len() == 3 => catch_nf(
            (|| {
                let c = f3(jr::assoc_nf(l, labs.2)?)?;
                let b = f2(jr::assoc_nf(l, labs.1)?)?;
                let a = f1(jr::assoc_nf(l, labs.0)?)?;
                Ok((a, b, c))
            })(),
            msg,
            j,
        ),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.to_string ~error_msg`
pub fn to_string_msg(j: &Json, msg: &str) -> JResult<String> {
    match j {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.to_int ~error_msg`
pub fn to_int_msg(j: &Json, msg: &str) -> JResult<i64> {
    match j {
        Json::Int(i) => Ok(*i),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.to_unit ~error_msg`
fn to_unit_msg(j: &Json, msg: &str) -> JResult<()> {
    match j {
        Json::Null => Ok(()),
        x => Err(type_error(msg, x)),
    }
}

/// `JsonUtil.of_option f`: `Failure "ambiguous JsonUtil.of_option"` when
/// `Some x` is written `null` (never with the writers of this module)
pub fn of_option<T>(o: &Option<T>, f: impl FnOnce(&T) -> Json) -> Json {
    match o {
        None => Json::Null,
        Some(x) => f(x),
    }
}

/// `JsonUtil.of_list f` (`List.rev_map f (List.rev l)`: pure writers, so
/// in order)
pub fn of_list<T>(l: &[T], f: impl FnMut(&T) -> Json) -> Json {
    Json::List(l.iter().map(f).collect())
}

/// `SetMap.Map.to_json ~lab_key ~lab_value` (ascending keys)
pub fn map_to_json<K: Ord + Clone, V: Clone>(
    lab_key: &str,
    lab_value: &str,
    m: &Map<K, V>,
    fk: &mut dyn FnMut(&K) -> Json,
    fv: &mut dyn FnMut(&V) -> Json,
) -> Json {
    let mut l = Vec::new();
    m.iter(&mut |k, v| l.push(of_pair(lab_key, lab_value, fk(k), fv(v))));
    Json::List(l)
}

/// `SetMap.Map.of_json ~lab_key ~lab_value ~error_msg` (`JsonUtil.to_map`
/// with `add`: the value is read before the key)
pub fn map_of_json<K: Ord + Clone, V: Clone>(
    lab_key: &str,
    lab_value: &str,
    msg: &str,
    j: &Json,
    fk: &mut dyn FnMut(&Json) -> JResult<K>,
    fv: &mut dyn FnMut(&Json) -> JResult<V>,
) -> JResult<Map<K, V>> {
    match j {
        Json::List(l) => {
            let mut m = Map::empty();
            for x in l {
                match x {
                    Json::Assoc(a) if a.len() == 2 => {
                        let (k, v) = catch_nf(
                            (|| {
                                let v = fv(jr::assoc_nf(a, lab_value)?)?;
                                let k = fk(jr::assoc_nf(a, lab_key)?)?;
                                Ok((k, v))
                            })(),
                            msg,
                            x,
                        )?;
                        m = m.add(k, v);
                    }
                    x => return Err(type_error(msg, x)),
                }
            }
            Ok(m)
        }
        x => Err(type_error(msg, x)),
    }
}

/// `Loc.yojson_of_annoted JsonUtil.of_unit ((), loc)` (no file table)
pub fn loc_to_json(loc: &Loc) -> Json {
    kappa_ds::loc::yojson_of_annoted(&[], &((), loc.clone()), |()| Json::Null)
}

/// `snd (Loc.annoted_of_yojson (JsonUtil.to_unit ~error_msg:"...locality...") x)`
pub fn loc_of_json(j: &Json) -> JResult<Loc> {
    jr::annoted_of_yojson(&[], j, |x| to_unit_msg(x, &cant_import("locality"))).map(|(_, l)| l)
}

// ---------------------------------------------------------------------------
// accuracy levels

pub fn accuracy_to_string(a: AccuracyLevel) -> &'static str {
    match a {
        AccuracyLevel::Low => "low",
        AccuracyLevel::Medium => "medium",
        AccuracyLevel::High => "high",
        AccuracyLevel::Full => "full",
    }
}

pub fn accuracy_to_json(a: AccuracyLevel) -> Json {
    Json::str(accuracy_to_string(a))
}

pub fn accuracy_of_string(s: &str) -> Option<AccuracyLevel> {
    match s {
        "low" => Some(AccuracyLevel::Low),
        "medium" => Some(AccuracyLevel::Medium),
        "high" => Some(AccuracyLevel::High),
        "full" => Some(AccuracyLevel::Full),
        _ => None,
    }
}

/// `accuracy_of_json`
pub fn accuracy_of_json(j: &Json) -> JResult<AccuracyLevel> {
    match accuracy_of_string(&jr::to_string(j)?) {
        Some(x) => Ok(x),
        None => Err(type_error(&cant_import("accuracy level"), j)),
    }
}

// ---------------------------------------------------------------------------
// contact map

fn site_type_to_json(t: &Site) -> Json {
    match t {
        Site::Counter(i) => Json::List(vec![Json::str("counter"), Json::Int(*i)]),
        Site::Port(p) => {
            let links = match &p.port_links {
                Links::Links(l) => Json::List(
                    l.iter()
                        .map(|((xl, xr), y)| Json::List(vec![Json::List(vec![Json::Int(*xl), Json::Int(*xr)]), Json::Int(*y)]))
                        .collect(),
                ),
                Links::Whatever => Json::Null,
                Links::Some => Json::Bool(true),
                Links::Type(si, ty) => {
                    Json::assoc(vec![("site_name", Json::str(si.as_str())), ("port_name", Json::str(ty.as_str()))])
                }
            };
            let states = of_option(&p.port_states, |l| of_list(l, |s| Json::str(s.as_str())));
            Json::List(vec![Json::str("port"), Json::assoc(vec![(SITELINKS, links), (SITESTATES, states)])])
        }
    }
}

fn site_to_json(s: &CcSite) -> Json {
    Json::assoc(vec![(SITENAME, Json::str(s.site_name.as_str())), (SITETYPE, site_type_to_json(&s.site_type))])
}

/// `User_graph.links_of_yojson`
fn links_of_yojson(j: &Json) -> JResult<Links> {
    match j {
        Json::Null => Ok(Links::Whatever),
        Json::Bool(true) => Ok(Links::Some),
        Json::Assoc(l) if l.len() == 2 => {
            let get = |k: &str| match jr::assoc(l, k) {
                Some(Json::String(s)) => Some(s.clone()),
                _ => None,
            };
            match (l[0].0.as_str(), l[1].0.as_str()) {
                ("site_name", "agent_type") | ("agent_type", "site_name") => match (get("site_name"), get("agent_type")) {
                    (Some(si), Some(ty)) => Ok(Links::Type(si, ty)),
                    _ => Err(type_error("Invalid link", j)),
                },
                _ => Err(type_error("Invalid link", j)),
            }
        }
        Json::List(l) => {
            let r: JResult<Vec<((i64, i64), i64)>> = l
                .iter()
                .rev()
                .map(|x| match x {
                    Json::List(v) if v.len() == 2 => match (&v[0], &v[1]) {
                        (Json::List(p), Json::Int(y)) if p.len() == 2 => match (&p[0], &p[1]) {
                            (Json::Int(a), Json::Int(b)) => Ok(((*a, *b), *y)),
                            _ => Err(type_error("Invalid link", x)),
                        },
                        _ => Err(type_error("Invalid link", x)),
                    },
                    _ => Err(type_error("Invalid link", x)),
                })
                .collect();
            let mut v = r?;
            v.reverse();
            Ok(Links::Links(v))
        }
        x => Err(type_error("Invalid link", x)),
    }
}

fn site_type_of_json(j: &Json) -> JResult<Site> {
    let bad = || type_error(&cant_import("site node type"), j);
    match j {
        Json::List(v) if v.len() == 2 => match (&v[0], &v[1]) {
            (Json::String(s), Json::Int(i)) if s == "counter" => Ok(Site::Counter(*i)),
            (Json::String(s), Json::Assoc(l)) if s == "port" => (|| {
                let port_links = links_of_yojson(jr::assoc_nf(l, SITELINKS)?)?;
                let port_states = jr::to_option(jr::assoc_nf(l, SITESTATES)?, |x| {
                    jr::to_list_msg(x, "state list", |s| to_string_msg(s, "state"))
                })?;
                Ok(Site::Port(CcPort { port_links, port_states }))
            })()
            .map_err(|_: String| bad()),
            _ => Err(bad()),
        },
        _ => Err(bad()),
    }
}

fn site_of_json(j: &Json) -> JResult<CcSite> {
    let bad = || type_error(&cant_import("site node"), j);
    match j {
        Json::Assoc(l) => (|| {
            let site_name = jr::to_string(jr::assoc_nf(l, SITENAME)?)?;
            let site_type = site_type_of_json(jr::assoc_nf(l, SITETYPE)?)?;
            Ok(CcSite { site_name, site_type })
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

fn site_node_to_json(n: &Option<CcNode>) -> Json {
    match n {
        None => Json::Null,
        Some(node) => Json::assoc(vec![
            (SITENODENAME, Json::str(node.node_type.as_str())),
            (SITENODESITES, Json::List(node.node_sites.iter().map(site_to_json).collect())),
        ]),
    }
}

fn site_node_of_json(j: &Json) -> JResult<Option<CcNode>> {
    let bad = || type_error(&cant_import("site node"), j);
    match j {
        Json::Assoc(l) => (|| {
            let node_id = match jr::assoc(l, SITENODEID) {
                None => None,
                Some(x) => Some(jr::to_int(x)?),
            };
            let node_type = jr::to_string(jr::assoc_nf(l, SITENODENAME)?)?;
            let node_sites = jr::to_array(jr::assoc_nf(l, SITENODESITES)?, site_of_json)?;
            Ok(Some(CcNode { node_type, node_id, node_sites }))
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

/// `contact_map_to_json (accuracy, contact_map)`
pub fn contact_map_to_json(accuracy: AccuracyLevel, cm: &ContactMap) -> Json {
    Json::assoc(vec![(
        CONTACTMAP,
        of_pair(
            ACCURACY_STRING,
            MAP,
            accuracy_to_json(accuracy),
            Json::List(cm.iter().map(|line| Json::List(line.iter().map(site_node_to_json).collect())).collect()),
        ),
    )])
}

/// `contact_map_of_json`
pub fn contact_map_of_json(j: &Json) -> JResult<(AccuracyLevel, ContactMap)> {
    let bad = || type_error(&cant_import("contact map"), j);
    match j {
        Json::Assoc(l) => (|| {
            let json = jr::assoc_nf(l, CONTACTMAP)?;
            to_pair(json, ACCURACY_STRING, MAP, &cant_import("contact map"), accuracy_of_json, |x| {
                to_array_msg(x, &cant_import("site nodes list"), |y| {
                    to_array_msg(y, &cant_import("site nodes list"), site_node_of_json)
                })
            })
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

/// `JsonUtil.to_array ~error_msg`
fn to_array_msg<T>(j: &Json, msg: &str, f: impl FnMut(&Json) -> JResult<T>) -> JResult<Vec<T>> {
    match j {
        Json::List(l) => l.iter().map(f).collect(),
        Json::Null => Ok(Vec::new()),
        x => Err(type_error(msg, x)),
    }
}

// ---------------------------------------------------------------------------
// strongly connected components

fn string_pair_to_json((a, b): &(String, String)) -> Json {
    of_pair(AGENT, SITENAME, Json::str(a.as_str()), Json::str(b.as_str()))
}

fn string_pair_of_json(j: &Json) -> JResult<(String, String)> {
    to_pair(j, AGENT, SITENAME, "site", |x| to_string_msg(x, "agent name"), |x| to_string_msg(x, "site_name"))
}

fn string_pair_pair_to_json((a, b): &((String, String), (String, String))) -> Json {
    of_pair("first", "second", string_pair_to_json(a), string_pair_to_json(b))
}

fn string_pair_pair_of_json(j: &Json) -> JResult<((String, String), (String, String))> {
    to_pair(j, "first", "second", "bond", string_pair_of_json, string_pair_of_json)
}

/// `scc_to_json (cm_acc, scc_acc, scc)`
pub fn scc_to_json(cm_acc: AccuracyLevel, scc_acc: AccuracyLevel, scc: &Scc) -> Json {
    Json::assoc(vec![(
        CONTACTMAPSCC,
        of_triple(
            ACCURACY_CM,
            ACCURACY_SCC,
            MAP,
            accuracy_to_json(cm_acc),
            accuracy_to_json(scc_acc),
            of_list(scc, |l| of_list(l, string_pair_pair_to_json)),
        ),
    )])
}

/// `scc_of_json`
pub fn scc_of_json(j: &Json) -> JResult<(AccuracyLevel, AccuracyLevel, Scc)> {
    let bad = || type_error(&cant_import("scc decomposition"), j);
    match j {
        Json::Assoc(l) => (|| {
            let json = jr::assoc_nf(l, CONTACTMAPSCC)?;
            to_triple(json, (ACCURACY_CM, ACCURACY_SCC, MAP), "scc decomposition", accuracy_of_json, accuracy_of_json, |x| {
                jr::to_list_msg(x, "list_of_lists_of_bonds", |y| {
                    jr::to_list_msg(y, "list_of_bonds", string_pair_pair_of_json)
                })
            })
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

// ---------------------------------------------------------------------------
// rules, variables, influence nodes

pub fn direction_to_json(d: RuleDirection) -> Json {
    Json::str(match d {
        RuleDirection::DirectRule => "direct",
        RuleDirection::ReverseRule => "reverse",
        RuleDirection::BothDirections => "both",
        RuleDirection::DummyRuleDirection => "dummy",
        RuleDirection::Variable => "variable",
    })
}

pub fn json_to_direction(j: &Json) -> JResult<RuleDirection> {
    match j {
        Json::String(s) if s == "direct" => Ok(RuleDirection::DirectRule),
        Json::String(s) if s == "reverse" => Ok(RuleDirection::ReverseRule),
        Json::String(s) if s == "both" => Ok(RuleDirection::BothDirections),
        Json::String(s) if s == "dummy" => Ok(RuleDirection::DummyRuleDirection),
        Json::String(s) if s == "variable" => Ok(RuleDirection::Variable),
        x => Err(type_error("rule direction", x)),
    }
}

pub fn rule_to_json(r: &Rule) -> Json {
    Json::assoc(vec![
        (RULE_ID, Json::Int(r.rule_id)),
        (LABEL, Json::str(r.rule_label.as_str())),
        (AST, Json::str(r.rule_ast.as_str())),
        (POSITION, loc_to_json(&r.rule_position)),
        (DIRECTION, direction_to_json(r.rule_direction)),
        (RULE_HIDDEN, kappa_ds::json::of_bool(r.rule_hidden)),
    ])
}

/// `json_to_rule` (a record: its fields are read last to first)
pub fn json_to_rule(j: &Json) -> JResult<Rule> {
    match j {
        Json::Assoc(l) if l.len() == 6 => catch_nf(
            (|| {
                let rule_hidden = jr::to_bool(jr::assoc_nf(l, RULE_HIDDEN)?)?;
                let rule_direction = json_to_direction(jr::assoc_nf(l, DIRECTION)?)?;
                let rule_position = loc_of_json(jr::assoc_nf(l, POSITION)?)?;
                let rule_ast = jr::to_string(jr::assoc_nf(l, AST)?)?;
                let rule_label = jr::to_string(jr::assoc_nf(l, LABEL)?)?;
                let rule_id = jr::to_int(jr::assoc_nf(l, RULE_ID)?)?;
                Ok(Rule { rule_id, rule_label, rule_ast, rule_position, rule_direction, rule_hidden })
            })(),
            &cant_import(" rule"),
            j,
        ),
        x => Err(type_error("rule", x)),
    }
}

pub fn var_to_json(v: &Var) -> Json {
    Json::assoc(vec![
        (RULE_ID, Json::Int(v.var_id)),
        (LABEL, Json::str(v.var_label.as_str())),
        (AST, Json::str(v.var_ast.as_str())),
        (POSITION, loc_to_json(&v.var_position)),
    ])
}

pub fn json_to_var(j: &Json) -> JResult<Var> {
    match j {
        Json::Assoc(l) if l.len() == 4 => catch_nf(
            (|| {
                let var_position = loc_of_json(jr::assoc_nf(l, POSITION)?)?;
                let var_ast = jr::to_string(jr::assoc_nf(l, AST)?)?;
                let var_label = jr::to_string(jr::assoc_nf(l, LABEL)?)?;
                let var_id = jr::to_int(jr::assoc_nf(l, RULE_ID)?)?;
                Ok(Var { var_id, var_label, var_ast, var_position })
            })(),
            &cant_import(" var"),
            j,
        ),
        x => Err(type_error("var", x)),
    }
}

fn influence_node_to_json<R, V>(n: &InfluenceNode<R, V>, fr: impl FnOnce(&R) -> Json, fv: impl FnOnce(&V) -> Json) -> Json {
    match n {
        InfluenceNode::Var(i) => Json::assoc(vec![(VARIABLE, fv(i))]),
        InfluenceNode::Rule(i) => Json::assoc(vec![(RULE, fr(i))]),
    }
}

fn influence_node_of_json<R, V>(
    j: &Json,
    fr: impl FnOnce(&Json) -> JResult<R>,
    fv: impl FnOnce(&Json) -> JResult<V>,
) -> JResult<InfluenceNode<R, V>> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == VARIABLE => fv(&l[0].1).map(InfluenceNode::Var),
        Json::Assoc(l) if l.len() == 1 && l[0].0 == RULE => fr(&l[0].1).map(InfluenceNode::Rule),
        x => Err(type_error("Not a correct influence node", x)),
    }
}

pub fn short_influence_node_to_json(n: &ShortInfluenceNode) -> Json {
    influence_node_to_json(n, |i| Json::Int(*i), |i| Json::Int(*i))
}

/// `short_influence_node_of_json`
pub fn short_influence_node_of_json(j: &Json) -> JResult<ShortInfluenceNode> {
    influence_node_of_json(j, |x| to_int_msg(x, &cant_import("rule id")), |x| to_int_msg(x, &cant_import("var id")))
}

pub fn refined_influence_node_to_json(n: &RefinedInfluenceNode) -> Json {
    influence_node_to_json(n, rule_to_json, var_to_json)
}

pub fn refined_influence_node_of_json(j: &Json) -> JResult<RefinedInfluenceNode> {
    influence_node_of_json(j, json_to_rule, json_to_var)
}

/// `pos_of_rules_and_vars`
pub type PosOfRulesAndVars = Vec<(RefinedInfluenceNode, Loc)>;

pub fn pos_of_rules_and_vars_to_json(l: &PosOfRulesAndVars) -> Json {
    of_list(l, |(n, loc)| of_pair(KEY, LOCALITY, refined_influence_node_to_json(n), loc_to_json(loc)))
}

pub fn pos_of_rules_and_vars_of_json(j: &Json) -> JResult<PosOfRulesAndVars> {
    jr::to_list(j, |x| to_pair(x, KEY, LOCALITY, &cant_import("pair"), refined_influence_node_of_json, loc_of_json))
}

pub fn short_node_of_refined_node(n: &RefinedInfluenceNode) -> ShortInfluenceNode {
    match n {
        InfluenceNode::Rule(r) => InfluenceNode::Rule(r.rule_id),
        InfluenceNode::Var(v) => InfluenceNode::Var(v.var_id),
    }
}

// ---------------------------------------------------------------------------
// influence maps

pub fn location_to_json(a: &Location) -> Json {
    match a {
        Location::Direct(i) => Json::assoc(vec![(DIRECT, Json::Int(*i))]),
        Location::SideEffect(i) => Json::assoc(vec![(SIDE_EFFECT, Json::Int(*i))]),
    }
}

pub fn location_of_json(j: &Json, msg: &str) -> JResult<Location> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == DIRECT => jr::to_int(&l[0].1).map(Location::Direct),
        Json::Assoc(l) if l.len() == 1 && l[0].0 == SIDE_EFFECT => jr::to_int(&l[0].1).map(Location::SideEffect),
        x => Err(type_error(msg, x)),
    }
}

pub fn half_influence_map_to_json(m: &HalfInfluenceMap) -> Json {
    map_to_json(SOURCE, TARGET_MAP, m, &mut short_influence_node_to_json, &mut |inner| {
        map_to_json(TARGET, LOCATION_PAIR_LIST, inner, &mut short_influence_node_to_json, &mut |l: &Vec<(Location, Location)>| {
            of_list(l, |(a, b)| of_pair(RHS, LHS, location_to_json(a), location_to_json(b)))
        })
    })
}

pub fn half_influence_map_of_json(j: &Json) -> JResult<HalfInfluenceMap> {
    let loc_msg = cant_import("location");
    map_of_json(
        SOURCE,
        TARGET_MAP,
        &cant_import("activation or inhibition map"),
        j,
        &mut short_influence_node_of_json,
        &mut |x| {
            map_of_json(
                TARGET,
                LOCATION_PAIR_LIST,
                "map of lists of pairs of locations",
                x,
                &mut short_influence_node_of_json,
                &mut |y| {
                    jr::to_list_msg(y, "list of pair of locations", |z| {
                        to_pair(z, RHS, LHS, "", |a| location_of_json(a, &loc_msg), |b| location_of_json(b, &loc_msg))
                    })
                },
            )
        },
    )
}

fn nodes_list_to_json(l: &[RefinedInfluenceNode]) -> Json {
    of_list(l, refined_influence_node_to_json)
}

fn nodes_list_of_json(j: &Json) -> JResult<Vec<RefinedInfluenceNode>> {
    jr::to_list(j, refined_influence_node_of_json)
}

fn im_body_to_json(im: &InfluenceMap) -> Json {
    Json::assoc(vec![
        (NODES, nodes_list_to_json(&im.nodes)),
        (WAKEUP, half_influence_map_to_json(&im.positive)),
        (INHIBITION, half_influence_map_to_json(&im.negative)),
    ])
}

/// `influence_map_to_json (accuracy, influence_map)`
pub fn influence_map_to_json(accuracy: AccuracyLevel, im: &InfluenceMap) -> Json {
    Json::assoc(vec![(INFLUENCEMAP, of_pair(ACCURACY_STRING, MAP, accuracy_to_json(accuracy), im_body_to_json(im)))])
}

pub fn nodes_of_influence_map_to_json(accuracy: AccuracyLevel, nodes: &[RefinedInfluenceNode]) -> Json {
    Json::assoc(vec![(
        NODESOFINFLUENCEMAP,
        of_pair(ACCURACY_STRING, MAP, accuracy_to_json(accuracy), Json::assoc(vec![(NODES, nodes_list_to_json(nodes))])),
    )])
}

pub fn nodes_of_influence_map_of_json(j: &Json) -> JResult<(AccuracyLevel, Vec<RefinedInfluenceNode>)> {
    let msg = cant_import("nodes of influence map");
    let bad = || type_error(&msg, j);
    match j {
        Json::Assoc(l) => (|| {
            let json = jr::assoc_nf(l, NODESOFINFLUENCEMAP)?;
            to_pair(json, ACCURACY_STRING, MAP, &cant_import("nodes of influence map1"), accuracy_of_json, |x| match x {
                Json::Assoc(l) if l.len() == 1 => catch_nf(
                    (|| nodes_list_of_json(jr::assoc_nf(l, NODES)?))(),
                    &msg,
                    x,
                ),
                x => Err(type_error(&msg, x)),
            })
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

fn im_body_of_json(x: &Json, what: &str) -> JResult<InfluenceMap> {
    match x {
        Json::Assoc(l) if l.len() == 3 => catch_nf(
            (|| {
                let negative = half_influence_map_of_json(jr::assoc_nf(l, INHIBITION)?)?;
                let positive = half_influence_map_of_json(jr::assoc_nf(l, WAKEUP)?)?;
                let nodes = nodes_list_of_json(jr::assoc_nf(l, NODES)?)?;
                Ok(InfluenceMap { nodes, positive, negative })
            })(),
            &cant_import(what),
            x,
        ),
        x => Err(type_error(&cant_import(what), x)),
    }
}

/// `influence_map_of_json`
pub fn influence_map_of_json(j: &Json) -> JResult<(AccuracyLevel, InfluenceMap)> {
    let bad = || type_error(&cant_import("influence map"), j);
    match j {
        Json::Assoc(l) => (|| {
            let json = jr::assoc_nf(l, INFLUENCEMAP)?;
            to_pair(json, ACCURACY_STRING, MAP, &cant_import("influence map1"), accuracy_of_json, |x| {
                im_body_of_json(x, "influence map")
            })
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

/// `local_influence_map_to_json (accuracy, total, bwd, fwd, origin, map)`
pub fn local_influence_map_to_json(
    accuracy: AccuracyLevel,
    total: i64,
    bwd: Option<i64>,
    fwd: Option<i64>,
    origin: &Option<RefinedInfluenceNode>,
    im: &InfluenceMap,
) -> Json {
    Json::assoc(vec![(
        INFLUENCEMAP,
        Json::assoc(vec![
            (ACCURACY_STRING, accuracy_to_json(accuracy)),
            (TOTAL_STRING, Json::Int(total)),
            (FWD_STRING, of_option(&fwd, |i| Json::Int(*i))),
            (BWD_STRING, of_option(&bwd, |i| Json::Int(*i))),
            (ORIGIN, of_option(origin, refined_influence_node_to_json)),
            (MAP, im_body_to_json(im)),
        ]),
    )])
}

/// `local_influence_map_of_json`: (accuracy, total, bwd, fwd, origin, map),
/// the order of [`local_influence_map_to_json`] (UB-147, fixed: OCaml
/// returned fwd before bwd, so a decode and re-encode swapped them)
#[allow(clippy::type_complexity)]
pub fn local_influence_map_of_json(
    j: &Json,
) -> JResult<(AccuracyLevel, i64, Option<i64>, Option<i64>, Option<RefinedInfluenceNode>, InfluenceMap)> {
    let bad = || type_error(&cant_import("influence map"), j);
    match j {
        Json::Assoc(l) => (|| {
            let json = jr::assoc_nf(l, INFLUENCEMAP)?;
            match json {
                Json::Assoc(l2) => {
                    let accuracy = accuracy_of_json(jr::assoc_nf(l2, ACCURACY_STRING)?)?;
                    let total = jr::to_int(jr::assoc_nf(l2, TOTAL_STRING)?)?;
                    let m = cant_import("fwd radius");
                    let fwd = jr::to_option(jr::assoc_nf(l2, FWD_STRING)?, |x| to_int_msg(x, &m))?;
                    let m = cant_import("bwd radius");
                    let bwd = jr::to_option(jr::assoc_nf(l2, BWD_STRING)?, |x| to_int_msg(x, &m))?;
                    let origin = jr::to_option(jr::assoc_nf(l2, ORIGIN)?, refined_influence_node_of_json)?;
                    let im = im_body_of_json(jr::assoc_nf(l2, MAP)?, "local influence map")?;
                    Ok((accuracy, total, bwd, fwd, origin, im))
                }
                _ => Err(bad()),
            }
        })()
        .map_err(|_: String| bad()),
        _ => Err(bad()),
    }
}

// ---------------------------------------------------------------------------
// dead rules / agents, separating transitions

fn string_formula_to_json(f: &Formula<String>) -> Json {
    formula_to_json(&|s: &String| Json::str(s.as_str()), f)
}

fn string_formula_of_json(j: &Json, msg: &str) -> JResult<Formula<String>> {
    formula_of_json(&|x: &Json| to_string_msg(x, msg), j)
}

pub fn dead_rules_to_json(l: &DeadRules) -> Json {
    Json::assoc(vec![(DEAD_RULES, of_list(l, rule_to_json))])
}

pub fn dead_rules_of_json(j: &Json) -> JResult<DeadRules> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == DEAD_RULES => {
            catch_nf(jr::to_list(&l[0].1, json_to_rule), &cant_import(DEAD_RULES), j)
        }
        x => Err(type_error(&cant_import(DEAD_RULES), x)),
    }
}

pub fn conditionally_dead_rules_to_json(l: &RuleDeadnessConditions) -> Json {
    Json::assoc(vec![(
        CONDITIONALLY_DEAD_RULES,
        of_list(l, |(r, f)| of_pair("first", "second", rule_to_json(r), string_formula_to_json(f))),
    )])
}

pub fn conditionally_dead_rules_of_json(j: &Json) -> JResult<RuleDeadnessConditions> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == CONDITIONALLY_DEAD_RULES => catch_nf(
            jr::to_list(&l[0].1, |x| {
                to_pair(x, "first", "second", &cant_import("pair"), json_to_rule, |f| {
                    string_formula_of_json(f, "wrong condition for dead rule")
                })
            }),
            &cant_import(CONDITIONALLY_DEAD_RULES),
            j,
        ),
        x => Err(type_error(&cant_import(CONDITIONALLY_DEAD_RULES), x)),
    }
}

pub fn agent_kind_to_json(a: &AgentKind) -> Json {
    Json::assoc(vec![
        (AGENT_ID, Json::Int(a.agent_id)),
        (AST, Json::str(a.agent_ast.as_str())),
        (POSITION_LIST, of_list(&a.agent_position, loc_to_json)),
    ])
}

pub fn json_to_agent_kind(j: &Json) -> JResult<AgentKind> {
    match j {
        Json::Assoc(l) if l.len() == 3 => catch_nf(
            (|| {
                let agent_position =
                    jr::to_list_msg(jr::assoc_nf(l, POSITION_LIST)?, &cant_import("locality list"), loc_of_json)?;
                let agent_ast = jr::to_string(jr::assoc_nf(l, AST)?)?;
                let agent_id = jr::to_int(jr::assoc_nf(l, AGENT_ID)?)?;
                Ok(AgentKind { agent_id, agent_ast, agent_position })
            })(),
            &cant_import("agent kind"),
            j,
        ),
        x => Err(type_error("agent kind", x)),
    }
}

pub fn json_of_dead_agents(l: &DeadAgents) -> Json {
    Json::assoc(vec![(DEAD_AGENTS, of_list(l, agent_kind_to_json))])
}

pub fn json_to_dead_agents(j: &Json) -> JResult<DeadAgents> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == DEAD_AGENTS => {
            catch_nf(jr::to_list(&l[0].1, json_to_agent_kind), &cant_import(DEAD_AGENTS), j)
        }
        x => Err(type_error(&cant_import(DEAD_AGENTS), x)),
    }
}

pub fn conditionally_dead_agents_to_json(l: &AgentDeadnessConditions) -> Json {
    Json::assoc(vec![(
        CONDITIONALLY_DEAD_AGENTS,
        of_list(l, |(a, f)| of_pair("first", "second", agent_kind_to_json(a), string_formula_to_json(f))),
    )])
}

pub fn conditionally_dead_agents_of_json(j: &Json) -> JResult<AgentDeadnessConditions> {
    match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == CONDITIONALLY_DEAD_AGENTS => catch_nf(
            jr::to_list(&l[0].1, |x| {
                to_pair(x, "first", "second", &cant_import("pair"), json_to_agent_kind, |f| {
                    string_formula_of_json(f, "wrong condition for dead agents")
                })
            }),
            &cant_import(CONDITIONALLY_DEAD_AGENTS),
            j,
        ),
        x => Err(type_error(&cant_import(CONDITIONALLY_DEAD_AGENTS), x)),
    }
}

pub fn separating_transitions_to_json(l: &SeparatingTransitions) -> Json {
    of_list(l, |(r, ctx)| {
        of_pair(
            "rule",
            "potential-contexts",
            rule_to_json(r),
            of_list(ctx, |(a, b)| of_pair("s1", "s2", Json::str(a.as_str()), Json::str(b.as_str()))),
        )
    })
}

pub fn separating_transitions_of_json(j: &Json) -> JResult<SeparatingTransitions> {
    jr::to_list_msg(j, "separating transitions list", |x| {
        to_pair(x, "rule", "potential-contexts", "separating transition", json_to_rule, |y| {
            jr::to_list_msg(y, "separating transitions", |z| {
                to_pair(z, "s1", "s2", "transition", jr::to_string, jr::to_string)
            })
        })
    })
}

// ---------------------------------------------------------------------------
// constraints

fn opt_formula_to_json(f: &Option<Formula<String>>) -> Json {
    of_option(f, string_formula_to_json)
}

/// `lemma_to_json site_graph_to_json`
pub fn lemma_to_json<S>(l: &Lemma<S>, sg: &mut dyn FnMut(&S) -> Json) -> Json {
    let hyp = sg(&l.hyp);
    let refinement = Json::List(
        l.refinement.iter().map(|(s, f)| of_pair("first", "second", sg(s), opt_formula_to_json(f))).collect(),
    );
    of_pair(HYP, REFINEMENT, hyp, refinement)
}

/// `lemma_of_json site_graph_of_json`
pub fn lemma_of_json<S>(j: &Json, sg: &mut dyn FnMut(&Json) -> JResult<S>) -> JResult<Lemma<S>> {
    // to_pair evaluates the second component first: both closures need `sg`
    let sg = std::cell::RefCell::new(sg);
    let (hyp, refinement) = to_pair(
        j,
        HYP,
        REFINEMENT,
        "lemma",
        |x| (sg.borrow_mut())(x),
        |x| {
            jr::to_list_msg(x, "refinements list", |y| {
                to_pair(y, "first", "second", &cant_import("pair"), |s| (sg.borrow_mut())(s), |f| {
                    jr::to_option(f, |g| string_formula_of_json(g, "boolean parameter"))
                })
            })
        },
    )?;
    Ok(Lemma { hyp, refinement })
}

/// `poly_constraints_list_to_json site_graph_to_json`
pub fn poly_constraints_list_to_json<S>(l: &PolyConstraintsList<S>, sg: &mut dyn FnMut(&S) -> Json) -> Json {
    Json::List(
        l.iter()
            .map(|(name, lemmas)| {
                of_pair(DOMAIN_NAME, REFINEMENTS_LIST, Json::str(name.as_str()), Json::List(lemmas.iter().map(|x| lemma_to_json(x, sg)).collect()))
            })
            .collect(),
    )
}

/// `poly_constraints_list_of_json site_graph_of_json`
pub fn poly_constraints_list_of_json<S>(j: &Json, sg: &mut dyn FnMut(&Json) -> JResult<S>) -> JResult<PolyConstraintsList<S>> {
    jr::to_list(j, |x| {
        to_pair(x, DOMAIN_NAME, REFINEMENTS_LIST, "constraints list", |n| to_string_msg(n, "abstract domain"), |y| {
            jr::to_list(y, |z| lemma_of_json(z, sg))
        })
    })
}

/// `agent_gen_to_json interface_to_json`
pub fn agent_gen_to_json<I>(name: &str, intf: &I, f: &mut dyn FnMut(&I) -> Json) -> Json {
    of_pair(AGENT, INTERFACE, Json::str(name), f(intf))
}

/// `lemmas_list_to_json_gen interface_to_json constraints`
pub fn lemmas_list_to_json_gen<I>(l: &PolyConstraintsList<Vec<(String, I)>>, f: &mut dyn FnMut(&I) -> Json) -> Json {
    Json::assoc(vec![(
        REFINEMENT_LEMMAS,
        poly_constraints_list_to_json(l, &mut |sg: &Vec<(String, I)>| {
            Json::List(sg.iter().map(|(n, i)| agent_gen_to_json(n, i, f)).collect())
        }),
    )])
}

/// `lemmas_list_of_json_gen interface_of_json`
pub fn lemmas_list_of_json_gen<I>(
    j: &Json,
    f: &mut dyn FnMut(&Json) -> JResult<I>,
) -> JResult<PolyConstraintsList<Vec<(String, I)>>> {
    let msg = cant_import("refinement lemmas list");
    match j {
        Json::Assoc(l) => (|| {
            let json = jr::assoc_nf(l, REFINEMENT_LEMMAS)?;
            poly_constraints_list_of_json(json, &mut |x| {
                jr::to_list_msg(x, "site graph", |a| {
                    to_pair(a, AGENT, INTERFACE, "agent", |n| to_string_msg(n, "agent name"), &mut *f)
                })
            })
        })()
        .map_err(|_: String| type_error(&msg, j)),
        x => Err(type_error(&msg, x)),
    }
}

/// `binding_state` of the light interfaces
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BindingState {
    Free,
    Wildcard,
    BoundToUnknown,
    BoundTo(i64),
    BindingType(String, String),
}

pub fn binding_state_light_to_json(b: &BindingState) -> Json {
    match b {
        BindingState::Free => Json::assoc(vec![(FREE, Json::Null)]),
        BindingState::Wildcard => Json::assoc(vec![(WILDCARD, Json::Null)]),
        BindingState::BoundToUnknown => Json::assoc(vec![(BOUND_TO, Json::Null)]),
        BindingState::BoundTo(i) => Json::assoc(vec![(BOND_ID, Json::Int(*i))]),
        BindingState::BindingType(a, s) => {
            Json::assoc(vec![(BINDING_TYPE, of_pair("agent", "site", Json::str(a.as_str()), Json::str(s.as_str())))])
        }
    }
}

pub fn binding_state_light_of_json(j: &Json) -> JResult<BindingState> {
    match j {
        Json::Assoc(l) if l.len() == 1 => {
            let (s, v) = &l[0];
            match v {
                Json::Null if s == FREE => Ok(BindingState::Free),
                Json::Null if s == WILDCARD => Ok(BindingState::Wildcard),
                Json::Null if s == BOUND_TO => Ok(BindingState::BoundToUnknown),
                _ if s == BOND_ID => to_int_msg(v, "wrong binding id").map(BindingState::BoundTo),
                _ if s == BINDING_TYPE => to_pair(v, "agent", "site", "binding type", |x| to_string_msg(x, "agent name"), |x| {
                    to_string_msg(x, "site name")
                })
                .map(|(a, b)| BindingState::BindingType(a, b)),
                _ => Err(type_error("wrong binding state", j)),
            }
        }
        x => Err(type_error("wrong binding state", x)),
    }
}

/// a site of a light interface: name, internal state, binding state,
/// counter range
pub type LightSite = (String, Option<String>, Option<BindingState>, Option<(Option<i64>, Option<i64>)>);

fn counter_light_to_json(c: &(Option<i64>, Option<i64>)) -> Json {
    of_pair(INF, SUP, of_option(&c.0, |i| Json::Int(*i)), of_option(&c.1, |i| Json::Int(*i)))
}

/// `interface_light_to_json`
pub fn interface_light_to_json(intf: &[LightSite]) -> Json {
    // `JsonUtil.of_map ~fold` with a fold that conses then `List.rev`
    Json::List(
        intf.iter()
            .map(|(k, a, b, c)| {
                of_pair(
                    SITE,
                    STATESLIST,
                    Json::str(k.as_str()),
                    of_triple(
                        PROP,
                        BIND,
                        COUNTER,
                        of_option(a, |s| Json::str(s.as_str())),
                        of_option(b, binding_state_light_to_json),
                        of_option(c, counter_light_to_json),
                    ),
                )
            })
            .collect(),
    )
}

/// `interface_light_of_json`
pub fn interface_light_of_json(j: &Json) -> JResult<Vec<LightSite>> {
    match j {
        Json::List(l) => {
            let mut out: Vec<LightSite> = Vec::new();
            for x in l {
                match x {
                    Json::Assoc(a) if a.len() == 2 => {
                        let ((p, b, c), k) = catch_nf(
                            (|| {
                                let v = to_triple(
                                    jr::assoc_nf(a, STATESLIST)?,
                                    (PROP, BIND, COUNTER),
                                    "wrong binding state",
                                    |y| jr::to_option(y, |z| to_string_msg(z, PROP)),
                                    |y| jr::to_option(y, binding_state_light_of_json),
                                    |y| {
                                        jr::to_option(y, |z| {
                                            to_pair(
                                                z,
                                                INF,
                                                SUP,
                                                "wrong counter state",
                                                |w| jr::to_option(w, |q| to_int_msg(q, COUNTER)),
                                                |w| jr::to_option(w, |q| to_int_msg(q, COUNTER)),
                                            )
                                        })
                                    },
                                )?;
                                let k = to_string_msg(jr::assoc_nf(a, SITE)?, SITE)?;
                                Ok((v, k))
                            })(),
                            INTERFACE,
                            x,
                        )?;
                        out.insert(0, (k, p, b, c));
                    }
                    x => return Err(type_error(INTERFACE, x)),
                }
            }
            Ok(out)
        }
        x => Err(type_error(INTERFACE, x)),
    }
}

/// `Not_found` as a reader error (for callers that mimic `List.assoc`)
pub fn not_found<T>() -> JResult<T> {
    Err(NOT_FOUND.to_string())
}
