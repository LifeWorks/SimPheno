//! Port of `LKappa` (core/term/lKappa.ml) without the printers: types,
//! JSON both ways, the pure helpers and the `raise_*` error builders.
//!
//! Ids (agent types, sites, internal states, variables, tokens) are
//! `usize`; link numbers are `i64`.
//!
//! **Aliasing:** OCaml's `to_maintained` and `rule_agent_of_json` set
//! `ra_syntax = Some (ports, ints)` with the *same* arrays as
//! `ra_ports`/`ra_ints`, so a later in-place write to `ra_ports.(i)` is also
//! seen through `ra_syntax`. Here they are copies; code porting such writes
//! (e.g. `lKappa_compiler.ml:831`, `counters_compiler.ml`) must update
//! `ra_syntax` too when it came from one of these functions.

use crate::alg_expr::{annoted_e_of_yojson, annoted_e_to_yojson, e_of_yojson, e_to_yojson, AlgExpr};
use crate::raw_mixture::{self, RawMixture};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::{of_option, of_pair, Json};
use kappa_ds::json_read::{annoted_of_yojson, assoc, to_list, to_option, to_pair, type_error, JResult};
use kappa_ds::loc::{yojson_of_annoted, Annoted, Loc};
use kappa_ds::logical_formulae::{formula_of_json, formula_to_json, Formula};
use kappa_sitegraph::signature::Signatures;
use std::rc::Rc;

/// `('a, 'annot) LKappa.link`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Link<A, Annot> {
    AnyFree,
    LnkValue(i64, Annot),
    LnkFree,
    LnkAny,
    LnkSome,
    /// port * agent_type
    LnkType(A, A),
}

/// `'id LKappa.guard = 'id Loc.annoted Logical_formulae.formula`.
pub type Guard<Id> = Formula<Annoted<Id>>;

/// `LKappa.link_to_json port_to_json type_to_json annot_to_json`;
/// `port_to_json` receives the agent type first, like OCaml.
pub fn link_to_json<A, An>(
    port_to_json: &dyn Fn(&A, &A) -> Json,
    type_to_json: &dyn Fn(&A) -> Json,
    annot_to_json: &dyn Fn(&An) -> Vec<Json>,
    l: &Link<A, An>,
) -> Json {
    match l {
        Link::AnyFree => Json::str("ANY_FREE"),
        Link::LnkFree => Json::str("FREE"),
        Link::LnkType(p, a) => Json::List(vec![port_to_json(a, p), type_to_json(a)]),
        Link::LnkAny => Json::Null,
        Link::LnkSome => Json::str("SOME"),
        Link::LnkValue(i, a) => {
            let mut v = vec![Json::Int(*i)];
            v.extend(annot_to_json(a));
            Json::List(v)
        }
    }
}

/// `LKappa.link_of_json port_of_json type_of_json annoted_of_json`. A
/// two-element list is always `LNK_TYPE` (so `LNK_VALUE` annotations must
/// serialise to 0 or >= 2 items).
pub fn link_of_json<A, An>(
    port_of_json: &dyn Fn(&A, &Json) -> JResult<A>,
    type_of_json: &dyn Fn(&Json) -> JResult<A>,
    annot_of_json: &dyn Fn(&[Json]) -> JResult<An>,
    j: &Json,
) -> JResult<Link<A, An>> {
    match j {
        Json::String(s) if s == "ANY_FREE" => Ok(Link::AnyFree),
        Json::String(s) if s == "FREE" => Ok(Link::LnkFree),
        Json::List(l) if l.len() == 2 => {
            let x = type_of_json(&l[1])?;
            let p = port_of_json(&x, &l[0])?;
            Ok(Link::LnkType(p, x))
        }
        Json::Null => Ok(Link::LnkAny),
        Json::String(s) if s == "SOME" => Ok(Link::LnkSome),
        Json::List(l) if !l.is_empty() && l.len() != 2 => match &l[0] {
            Json::Int(i) => Ok(Link::LnkValue(*i, annot_of_json(&l[1..])?)),
            _ => Err(type_error("Uncorrect link", j)),
        },
        x => Err(type_error("Uncorrect link", x)),
    }
}

/// `LKappa.print_link pr_port pr_type pr_annot` (`pr_port` receives the
/// agent type first, like OCaml).
pub fn print_link<A, An>(
    pr_port: &dyn Fn(&mut ocaml_compat::format::Formatter, &A, &A),
    pr_type: &dyn Fn(&mut ocaml_compat::format::Formatter, &A),
    pr_annot: &dyn Fn(&mut ocaml_compat::format::Formatter, &An),
    f: &mut ocaml_compat::format::Formatter,
    l: &Link<A, An>,
) {
    match l {
        Link::AnyFree | Link::LnkAny => f.print_string("#"),
        Link::LnkType(p, a) => {
            pr_port(f, a, p);
            f.print_string(".");
            pr_type(f, a);
        }
        Link::LnkFree => f.print_string("."),
        Link::LnkSome => f.print_string("_"),
        Link::LnkValue(i, a) => {
            f.print_string(i.to_string());
            pr_annot(f, a);
        }
    }
}

/// `LKappa.string_guard_option_to_json ~filenames`.
pub fn string_guard_option_to_json(files: &[String], g: &Option<Guard<String>>) -> Json {
    of_option(g, |g| formula_to_json(&|x| yojson_of_annoted(files, x, |s: &String| Json::str(s.as_str())), g))
}

/// `LKappa.string_guard_option_of_json ~filenames`.
pub fn string_guard_option_of_json(filenames: &[Rc<str>], j: &Json) -> JResult<Option<Guard<String>>> {
    let string_of_json = |x: &Json| match x {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error("Not a correct string", x)),
    };
    to_option(j, |j| formula_of_json(&|x| annoted_of_yojson(filenames, x, string_of_json), j))
}

// ---------------------------------------------------------------------------
// Compiled rules
// ---------------------------------------------------------------------------

/// `LKappa.switching`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Switching {
    Linked(i64),
    Freed,
    Maintained,
    Erased,
}

/// `LKappa.rule_internal`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RuleInternal {
    IAny,
    IAnyChanged(usize),
    IAnyErased,
    IValChanged(usize, usize),
    IValErased(usize),
}

/// `(int, int * int) link`: `LNK_TYPE (port, agent_type)`,
/// `LNK_VALUE (i, (dst_site, dst_agent_type))`.
pub type RaLink = Link<usize, (usize, usize)>;

/// One entry of `ra_ports`.
pub type RaPort = (Annoted<RaLink>, Switching);

/// `LKappa.rule_agent`.
#[derive(Debug, Clone, PartialEq)]
pub struct RuleAgent {
    pub ra_type: usize,
    pub ra_erased: bool,
    pub ra_ports: Vec<RaPort>,
    pub ra_ints: Vec<RuleInternal>,
    pub ra_syntax: Option<(Vec<RaPort>, Vec<RuleInternal>)>,
}

/// `LKappa.rule_mixture`.
pub type RuleMixture = Vec<RuleAgent>;

/// `(rule_mixture, int) Alg_expr.e`.
pub type LAlgExpr = AlgExpr<RuleMixture, usize>;

/// `r_un_rate`: rate and optional radius.
pub type UnRate = (Annoted<LAlgExpr>, Option<Annoted<LAlgExpr>>);

/// `LKappa.rule`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub r_mix: RuleMixture,
    pub r_created: RawMixture,
    pub r_delta_tokens: Vec<(Annoted<LAlgExpr>, usize)>,
    pub r_rate: Annoted<LAlgExpr>,
    pub r_un_rate: Option<UnRate>,
    pub r_edit_style: bool,
}

/// `LKappa.rule_internal_to_json`.
pub fn rule_internal_to_json(r: &RuleInternal) -> Json {
    let n = |i: &usize| Json::Int(*i as i64);
    match r {
        RuleInternal::IAny => Json::Null,
        RuleInternal::IAnyChanged(j) => Json::List(vec![Json::str("ANY"), n(j)]),
        RuleInternal::IAnyErased => Json::str("ERASED"),
        RuleInternal::IValChanged(i, j) => Json::List(vec![n(i), n(j)]),
        RuleInternal::IValErased(i) => Json::List(vec![n(i), Json::str("ERASED")]),
    }
}

fn nat(i: i64) -> Option<usize> {
    usize::try_from(i).ok()
}

/// `LKappa.rule_internal_of_json`.
pub fn rule_internal_of_json(j: &Json) -> JResult<RuleInternal> {
    let r = match j {
        Json::Null => Some(RuleInternal::IAny),
        Json::String(s) if s == "ERASED" => Some(RuleInternal::IAnyErased),
        Json::List(l) => match l.as_slice() {
            [Json::String(s), Json::Int(j)] if s == "ANY" => nat(*j).map(RuleInternal::IAnyChanged),
            [Json::Int(i), Json::Int(j)] => nat(*i).zip(nat(*j)).map(|(i, j)| RuleInternal::IValChanged(i, j)),
            [Json::Int(i), Json::String(s)] if s == "ERASED" => nat(*i).map(RuleInternal::IValErased),
            _ => None,
        },
        _ => None,
    };
    r.ok_or_else(|| type_error("Uncorrect rule_internal", j))
}

/// `LKappa.switching_to_json`.
pub fn switching_to_json(s: &Switching) -> Json {
    match s {
        Switching::Freed => Json::str("Freed"),
        Switching::Maintained => Json::str("Maintained"),
        Switching::Erased => Json::str("Erased"),
        Switching::Linked(i) => Json::Int(*i),
    }
}

/// `LKappa.switching_of_json`.
pub fn switching_of_json(j: &Json) -> JResult<Switching> {
    match j {
        Json::String(s) if s == "Freed" => Ok(Switching::Freed),
        Json::String(s) if s == "Maintained" => Ok(Switching::Maintained),
        Json::String(s) if s == "Erased" => Ok(Switching::Erased),
        Json::Int(i) => Ok(Switching::Linked(*i)),
        x => Err(type_error("Invalid Switching", x)),
    }
}

fn usize_json(i: &usize) -> Json {
    Json::Int(*i as i64)
}

/// `Yojson.Basic.Util.to_int` into an id.
fn to_id(j: &Json) -> JResult<usize> {
    match j {
        Json::Int(i) if *i >= 0 => Ok(*i as usize),
        x => Err(type_error("Expected int", x)),
    }
}

/// `JsonUtil.to_int` into an id.
fn to_id_util(j: &Json) -> JResult<usize> {
    match j {
        Json::Int(i) if *i >= 0 => Ok(*i as usize),
        x => Err(type_error("Not a correct `int`: couldn't import from json.", x)),
    }
}

fn ra_port_to_json(files: &[String], (e, s): &RaPort) -> Json {
    let l = yojson_of_annoted(files, e, |l| {
        link_to_json(&|_, i| usize_json(i), &usize_json, &|(s, a): &(usize, usize)| vec![usize_json(s), usize_json(a)], l)
    });
    Json::List(vec![l, switching_to_json(s)])
}

/// `LKappa.rule_agent_to_json` (`ra_syntax` is not serialised).
pub fn rule_agent_to_json(files: &[String], a: &RuleAgent) -> Json {
    Json::assoc(vec![
        ("type", usize_json(&a.ra_type)),
        ("bindings", Json::List(a.ra_ports.iter().map(|p| ra_port_to_json(files, p)).collect())),
        ("states", Json::List(a.ra_ints.iter().map(rule_internal_to_json).collect())),
        ("erased", Json::Bool(a.ra_erased)),
    ])
}

/// `LKappa.rule_agent_of_json`: `ra_syntax` is `Some (ports, ints)`.
pub fn rule_agent_of_json(names: &[Rc<str>], j: &Json) -> JResult<RuleAgent> {
    let bad = || type_error("Invalid rule_agent", j);
    let Json::Assoc(l) = j else { return Err(bad()) };
    if l.len() != 4 {
        return Err(bad());
    }
    // OCaml's `Not_found` cases (missing keys, bad shapes) become `bad()`;
    // other errors propagate
    let Some(Json::List(bindings)) = assoc(l, "bindings") else { return Err(bad()) };
    let mut ports = Vec::with_capacity(bindings.len());
    for b in bindings {
        let Json::List(b) = b else { return Err(bad()) };
        let [e, s] = b.as_slice() else { return Err(bad()) };
        let not_found = std::cell::Cell::new(false);
        let link = annoted_of_yojson(names, e, |x| {
            link_of_json(&|_, p| to_id(p), &to_id, &|a| match a {
                [Json::Int(s), Json::Int(a)] if *s >= 0 && *a >= 0 => Ok((*s as usize, *a as usize)),
                _ => {
                    not_found.set(true);
                    Err(String::new())
                }
            }, x)
        });
        let link = match link {
            Ok(l) => l,
            Err(_) if not_found.get() => return Err(bad()),
            Err(e) => return Err(e),
        };
        ports.push((link, switching_of_json(s)?));
    }
    let Some(Json::List(states)) = assoc(l, "states") else { return Err(bad()) };
    let ints = states.iter().map(rule_internal_of_json).collect::<JResult<Vec<_>>>()?;
    let ra_type = to_id(assoc(l, "type").ok_or_else(bad)?)?;
    let ra_erased = match assoc(l, "erased").ok_or_else(bad)? {
        Json::Bool(b) => *b,
        x => return Err(type_error("Expected bool", x)),
    };
    Ok(RuleAgent { ra_type, ra_erased, ra_syntax: Some((ports.clone(), ints.clone())), ra_ports: ports, ra_ints: ints })
}

/// `LKappa.rule_mixture_to_json`.
pub fn rule_mixture_to_json(files: &[String], m: &[RuleAgent]) -> Json {
    Json::List(m.iter().map(|a| rule_agent_to_json(files, a)).collect())
}

/// `LKappa.rule_mixture_of_json`.
pub fn rule_mixture_of_json(names: &[Rc<str>], j: &Json) -> JResult<RuleMixture> {
    to_list(j, |a| rule_agent_of_json(names, a))
}

/// `LKappa.lalg_expr_to_json`.
pub fn lalg_expr_to_json(files: &[String], e: &LAlgExpr) -> Json {
    e_to_yojson(files, &|m: &RuleMixture| rule_mixture_to_json(files, m), &usize_json, e)
}

/// `LKappa.lalg_expr_of_json`.
pub fn lalg_expr_of_json(names: &[Rc<str>], j: &Json) -> JResult<LAlgExpr> {
    e_of_yojson(names, &|m| rule_mixture_of_json(names, m), &to_id_util, j)
}

/// `Loc.yojson_of_annoted ~filenames (lalg_expr_to_json filenames)`.
pub fn annoted_lalg_expr_to_json(files: &[String], e: &Annoted<LAlgExpr>) -> Json {
    annoted_e_to_yojson(files, &|m: &RuleMixture| rule_mixture_to_json(files, m), &usize_json, e)
}

/// `Loc.annoted_of_yojson ~filenames (lalg_expr_of_json filenames)`.
pub fn annoted_lalg_expr_of_json(names: &[Rc<str>], j: &Json) -> JResult<Annoted<LAlgExpr>> {
    annoted_e_of_yojson(names, &|m| rule_mixture_of_json(names, m), &to_id_util, j)
}

/// `LKappa.rule_to_json ~filenames guard r`.
pub fn rule_to_json(files: &[String], guard: &Option<Guard<String>>, r: &Rule) -> Json {
    let ae = |e: &Annoted<LAlgExpr>| annoted_lalg_expr_to_json(files, e);
    Json::assoc(vec![
        ("guard", string_guard_option_to_json(files, guard)),
        ("mixture", rule_mixture_to_json(files, &r.r_mix)),
        ("created", raw_mixture::to_json(&r.r_created)),
        (
            "delta_tokens",
            Json::List(
                r.r_delta_tokens
                    .iter()
                    .map(|(e, t)| Json::assoc(vec![("val", ae(e)), ("tok", usize_json(t))]))
                    .collect(),
            ),
        ),
        ("rate", ae(&r.r_rate)),
        ("unary_rate", of_option(&r.r_un_rate, |(a, b)| of_pair(ae(a), of_option(b, ae)))),
        ("edit_style", Json::Bool(r.r_edit_style)),
    ])
}

/// `LKappa.rule_of_json ~filenames`.
///
/// **Upstream quirk (UB-14):** OCaml reads the unary-rate *radius* with
/// `Loc.annoted_of_yojson` without `~filenames`, so any location with a
/// file index in it fails (`Invalid_argument "index out of bounds"`).
/// Reproduced here; [`rule_of_json_fixed`] reads it with `filenames`.
pub fn rule_of_json(names: &[Rc<str>], j: &Json) -> JResult<(Option<Guard<String>>, Rule)> {
    rule_of_json_gen(names, &[], j)
}

/// [`rule_of_json`] without the radius quirk: the inverse of
/// [`rule_to_json`].
pub fn rule_of_json_fixed(names: &[Rc<str>], j: &Json) -> JResult<(Option<Guard<String>>, Rule)> {
    rule_of_json_gen(names, names, j)
}

fn rule_of_json_gen(
    names: &[Rc<str>],
    radius_names: &[Rc<str>],
    j: &Json,
) -> JResult<(Option<Guard<String>>, Rule)> {
    let bad = || type_error("Incorrect rule", j);
    let Json::Assoc(l) = j else { return Err(bad()) };
    if l.len() >= 8 {
        return Err(bad());
    }
    let get = |k: &str| assoc(l, k).ok_or_else(bad);
    let guard = string_guard_option_of_json(names, get("guard")?)?;
    let r_mix = rule_mixture_of_json(names, get("mixture")?)?;
    let r_created = raw_mixture::of_json(get("created")?)?;
    let r_delta_tokens = to_list(get("delta_tokens")?, |x| {
        const MSG: &str = "Not a correct `pair`: couldn't import from json.";
        match x {
            Json::Assoc(p) if p.len() == 2 => {
                let v = assoc(p, "val").ok_or_else(|| type_error(MSG, x))?;
                let t = assoc(p, "tok").ok_or_else(|| type_error(MSG, x))?;
                Ok((annoted_lalg_expr_of_json(names, v)?, to_id_util(t)?))
            }
            x => Err(type_error(MSG, x)),
        }
    })?;
    let r_rate = annoted_lalg_expr_of_json(names, get("rate")?)?;
    let r_un_rate = match assoc(l, "unary_rate") {
        None => None,
        Some(u) => to_option(u, |p| {
            to_pair(
                p,
                |a| annoted_lalg_expr_of_json(names, a),
                |b| {
                    to_option(b, |b| {
                        annoted_of_yojson(radius_names, b, |x| lalg_expr_of_json(names, x))
                    })
                },
            )
        })?,
    };
    let r_edit_style = match get("edit_style")? {
        Json::Bool(b) => *b,
        x => return Err(type_error("Expected bool", x)),
    };
    Ok((guard, Rule { r_mix, r_created, r_delta_tokens, r_rate, r_un_rate, r_edit_style }))
}

// ---------------------------------------------------------------------------
// Errors (`raise_*`): each returns the exception OCaml raises
// ---------------------------------------------------------------------------

/// `LKappa.raise_if_modification pos x`.
pub fn raise_if_modification<T>(pos: &Loc, x: &Option<T>) -> KResult<()> {
    match x {
        None => Ok(()),
        Some(_) => Err(KappaError::malformed("A modification is forbidden here.", pos)),
    }
}

/// `LKappa.raise_several_internal_states pos`.
pub fn raise_several_internal_states(pos: &Loc) -> KappaError {
    KappaError::malformed("In a pattern, a site cannot have several internal states.", pos)
}

/// `LKappa.raise_not_enough_specified ~status ~side agent_name (na, pos)`.
pub fn raise_not_enough_specified(status: &str, side: &str, agent_name: &str, na: &str, pos: &Loc) -> KappaError {
    KappaError::malformed(
        format!("The {status} state of agent '{agent_name}', site '{na}' on the {side} hand side is underspecified"),
        pos,
    )
}

/// `LKappa.raise_several_occurence_of_site agent_name (na, pos)`.
pub fn raise_several_occurence_of_site(agent_name: &str, na: &str, pos: &Loc) -> KappaError {
    KappaError::malformed(format!("Site '{na}' occurs more than once in this agent '{agent_name}'"), pos)
}

/// `LKappa.raise_counter_misused agent_name (na, pos)`.
pub fn raise_counter_misused(agent_name: &str, na: &str, pos: &Loc) -> KappaError {
    KappaError::malformed(format!("Site '{na}' occurs both as port and as counter in '{agent_name}'"), pos)
}

/// `LKappa.raise_link_only_one_occurence i pos`.
pub fn raise_link_only_one_occurence(i: i64, pos: &Loc) -> KappaError {
    KappaError::malformed(format!("The link '{i}' occurs only one time in the mixture."), pos)
}

/// `LKappa.raise_link_should_be_removed i agent_name (na, pos)`.
pub fn raise_link_should_be_removed(i: i64, agent_name: &str, na: &str, pos: &Loc) -> KappaError {
    KappaError::malformed(
        format!(
            "The link '{i}' should be made free in the site '{na}' of agent '{agent_name}', since it will made be free by side-effect."
        ),
        pos,
    )
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// `LKappa.copy_rule_agent`: `ra_syntax`, if any, becomes a copy of the
/// *current* ports and internal states.
pub fn copy_rule_agent(a: &RuleAgent) -> RuleAgent {
    RuleAgent {
        ra_type: a.ra_type,
        ra_erased: a.ra_erased,
        ra_ports: a.ra_ports.clone(),
        ra_ints: a.ra_ints.clone(),
        ra_syntax: a.ra_syntax.as_ref().map(|_| (a.ra_ports.clone(), a.ra_ints.clone())),
    }
}

/// `LKappa.agent_to_erased sigs r` (errors of
/// `Signature.default_internal_state`).
pub fn agent_to_erased(sigs: &Signatures, r: &RuleAgent) -> KResult<RuleAgent> {
    let ra_ports: Vec<RaPort> = r.ra_ports.iter().map(|(a, _)| (a.clone(), Switching::Erased)).collect();
    let mut ra_ints = Vec::with_capacity(r.ra_ints.len());
    for (j, x) in r.ra_ints.iter().enumerate() {
        ra_ints.push(match x {
            RuleInternal::IValChanged(i, _) | RuleInternal::IValErased(i) => RuleInternal::IValErased(*i),
            RuleInternal::IAny | RuleInternal::IAnyChanged(_) | RuleInternal::IAnyErased => {
                match sigs.default_internal_state(r.ra_type, j)? {
                    Some(_) => RuleInternal::IAnyErased,
                    None => RuleInternal::IAny,
                }
            }
        });
    }
    Ok(RuleAgent {
        ra_type: r.ra_type,
        ra_erased: true,
        ra_syntax: r.ra_syntax.as_ref().map(|_| (ra_ports.clone(), ra_ints.clone())),
        ra_ports,
        ra_ints,
    })
}

/// `LKappa.to_erased`.
pub fn to_erased(sigs: &Signatures, x: &[RuleAgent]) -> KResult<RuleMixture> {
    x.iter().map(|r| agent_to_erased(sigs, r)).collect()
}

/// `LKappa.to_maintained` (see the aliasing note in the module docs).
pub fn to_maintained(x: &[RuleAgent]) -> RuleMixture {
    x.iter()
        .map(|r| {
            let ports: Vec<RaPort> = r.ra_ports.iter().map(|(a, _)| (a.clone(), Switching::Maintained)).collect();
            let ints: Vec<RuleInternal> = r
                .ra_ints
                .iter()
                .map(|x| match x {
                    RuleInternal::IValChanged(i, _) | RuleInternal::IValErased(i) => RuleInternal::IValChanged(*i, *i),
                    RuleInternal::IAny | RuleInternal::IAnyChanged(_) | RuleInternal::IAnyErased => RuleInternal::IAny,
                })
                .collect();
            RuleAgent {
                ra_type: r.ra_type,
                ra_erased: false,
                ra_syntax: r.ra_syntax.as_ref().map(|_| (ports.clone(), ints.clone())),
                ra_ports: ports,
                ra_ints: ints,
            }
        })
        .collect()
}

/// `LKappa.to_raw_mixture sigs x`. A `LNK_SOME`/`LNK_TYPE` port raises
/// `raise_not_enough_specified ~status:"linking" ~side:"left"`.
pub fn to_raw_mixture(sigs: &Signatures, x: &[RuleAgent]) -> KResult<RawMixture> {
    x.iter()
        .map(|r| {
            let mut a_ints = Vec::with_capacity(r.ra_ints.len());
            for (j, x) in r.ra_ints.iter().enumerate() {
                a_ints.push(match x {
                    RuleInternal::IValChanged(i, _) | RuleInternal::IValErased(i) => Some(*i),
                    RuleInternal::IAny | RuleInternal::IAnyChanged(_) | RuleInternal::IAnyErased => {
                        sigs.default_internal_state(r.ra_type, j)?
                    }
                });
            }
            let mut a_ports = Vec::with_capacity(r.ra_ports.len());
            for (j, ((l, pos), _)) in r.ra_ports.iter().enumerate() {
                a_ports.push(match l {
                    Link::LnkSome | Link::LnkType(..) => {
                        let agent_name = sigs.agent_of_num(r.ra_type)?;
                        let port_name = sigs.site_of_id(r.ra_type, j)?;
                        return Err(raise_not_enough_specified("linking", "left", agent_name, port_name, pos));
                    }
                    Link::LnkValue(i, _) => raw_mixture::Link::Val(*i),
                    Link::LnkAny | Link::AnyFree | Link::LnkFree => raw_mixture::Link::Free,
                });
            }
            Ok(raw_mixture::Agent { a_type: r.ra_type, a_ports, a_ints })
        })
        .collect()
}

/// `LKappa.max_link_id`.
pub fn max_link_id(r: &[RuleAgent]) -> i64 {
    let max_s = |m: i64, s: &Switching| match s {
        Switching::Linked(i) => (*i).max(m),
        Switching::Freed | Switching::Maintained | Switching::Erased => m,
    };
    r.iter().fold(0, |max_id, ag| {
        ag.ra_ports.iter().fold(max_id, |max_id, ((l, _), s)| match l {
            Link::LnkValue(j, _) => max_s((*j).max(max_id), s),
            _ => max_s(max_id, s),
        })
    })
}

// ---------------------------------------------------------------------------
// Printers
// ---------------------------------------------------------------------------

use crate::alg_expr::{try_print as alg_print, TPr};
use kappa_sitegraph::counters_info::{get_counter_sig, CountersInfo};
use ocaml_compat::format::{BoxType, Formatter};
use raw_mixture::IncrT;

fn comma(f: &mut Formatter) {
    f.print_string(",");
    f.print_space();
}

/// `print_link_annot ~ltypes sigs f (s, a)`
fn print_link_annot(f: &mut Formatter, ltypes: bool, sigs: &Signatures, (s, a): &(usize, usize)) -> KResult<()> {
    if ltypes {
        f.print_string("/*");
        sigs.print_site(f, *a, *s)?;
        f.print_string(".");
        sigs.print_agent(f, *a)?;
        f.print_string("*/");
    }
    Ok(())
}

/// `print_link (Signature.print_site sigs) (Signature.print_agent sigs) pr_annot`
fn print_ra_link(
    f: &mut Formatter,
    sigs: &Signatures,
    pr_annot: TPr<(usize, usize)>,
    l: &RaLink,
) -> KResult<()> {
    match l {
        Link::AnyFree | Link::LnkAny => f.print_string("#"),
        Link::LnkType(p, a) => {
            sigs.print_site(f, *a, *p)?;
            f.print_string(".");
            sigs.print_agent(f, *a)?;
        }
        Link::LnkFree => f.print_string("."),
        Link::LnkSome => f.print_string("_"),
        Link::LnkValue(i, a) => {
            f.print_string(i.to_string());
            pr_annot(f, a)?;
        }
    }
    Ok(())
}

/// `print_rule_internal sigs ~show_erased ag_ty site f i`
fn print_rule_internal(
    f: &mut Formatter,
    sigs: &Signatures,
    show_erased: bool,
    ag_ty: usize,
    site: usize,
    i: &RuleInternal,
) -> KResult<()> {
    match i {
        RuleInternal::IAny => {}
        RuleInternal::IAnyChanged(j) => {
            f.print_string("{#/");
            sigs.print_internal_state(f, ag_ty, site, *j)?;
            f.print_string("}");
        }
        RuleInternal::IAnyErased => {
            f.print_string("{#");
            if show_erased {
                f.print_string("--");
            }
            f.print_string("}");
        }
        RuleInternal::IValChanged(i, j) => {
            f.print_string("{");
            sigs.print_internal_state(f, ag_ty, site, *i)?;
            if i != j {
                f.print_string("/");
                sigs.print_internal_state(f, ag_ty, site, *j)?;
            }
            f.print_string("}");
        }
        RuleInternal::IValErased(i) => {
            f.print_string("{");
            sigs.print_internal_state(f, ag_ty, site, *i)?;
            if show_erased {
                f.print_string("--");
            }
            f.print_string("}");
        }
    }
    Ok(())
}

/// `print_switching ~show_erased f s`
fn print_switching(f: &mut Formatter, show_erased: bool, s: &Switching) {
    match s {
        Switching::Linked(i) => f.print_string(format!("/{i}")),
        Switching::Freed => f.print_string("/."),
        Switching::Maintained => {}
        Switching::Erased => {
            if show_erased {
                f.print_string("--")
            }
        }
    }
}

/// `print_rule_link sigs ~show_erased ~ltypes f ((e, _), s)`
fn print_rule_link(f: &mut Formatter, sigs: &Signatures, show_erased: bool, ltypes: bool, p: &RaPort) -> KResult<()> {
    f.print_string("[");
    print_ra_link(f, sigs, &|f, a| print_link_annot(f, ltypes, sigs, a), &p.0 .0)?;
    print_switching(f, show_erased, &p.1);
    f.print_string("]");
    Ok(())
}

/// `print_counter_delta counters _convert j f switch`
fn print_counter_delta(f: &mut Formatter, counters: &mut IncrT, j: i64, switch: &Switching) -> KResult<()> {
    match switch {
        Switching::Linked(i) => {
            let root = raw_mixture::find(counters, *i);
            let (s, (_, is_counter)) = counters.rank.get(root);
            let delta = if is_counter { s - 1 } else { j - i };
            f.print_string(format!("/+={delta}"));
            Ok(())
        }
        Switching::Freed => Err(KappaError::internal("Cannot erase all increment agents", &Loc::dummy())),
        Switching::Maintained | Switching::Erased => Ok(()),
    }
}

/// `print_rule_intf ~noCounters sigs counters_info ~show_erased ~ltypes
/// ag_ty f (ports, ints, counters, created_counters)`
#[allow(clippy::too_many_arguments)]
fn print_rule_intf(
    f: &mut Formatter,
    no_counters: bool,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    show_erased: bool,
    ltypes: bool,
    ag_ty: usize,
    ports: &[RaPort],
    ints: &[RuleInternal],
    counters: &mut IncrT,
    created_counters: &mut IncrT,
) -> KResult<()> {
    let mut empty = true;
    for (i, port) in ports.iter().enumerate() {
        let shown = match port {
            ((Link::LnkAny, _), Switching::Maintained) => *kappa_ds::error::get(ints, i)? != RuleInternal::IAny,
            _ => true,
        };
        if !shown {
            continue;
        }
        let ((e, _), switch) = port;
        let is_counter = match e {
            Link::AnyFree | Link::LnkFree | Link::LnkAny | Link::LnkType(..) | Link::LnkSome => false,
            Link::LnkValue(j, _) => {
                let mut attempt = || -> KResult<bool> {
                    let root = raw_mixture::find(counters, *j);
                    let (c, (eq, is_counter2)) = counters.rank.get(root);
                    if is_counter2 && !no_counters {
                        let cs = get_counter_sig(None, sigs, counters_info, ag_ty, i)?;
                        let min_value = match &cs.counter_sig_min {
                            None | Some((None, _)) => {
                                let mut g = Formatter::new();
                                g.print_string("Counter ");
                                sigs.print_site(&mut g, ag_ty, i)?;
                                g.print_string(" in agent ");
                                sigs.print_agent(&mut g, ag_ty)?;
                                g.print_string(" should have a lower bound");
                                g.print_flush();
                                return Err(KappaError::SyntaxError(g.take_buffer(), Loc::dummy()));
                            }
                            Some((Some(m), _)) => *m,
                        };
                        if !empty {
                            f.print_space();
                        }
                        sigs.print_site(f, ag_ty, i)?;
                        f.print_string("{");
                        // print_counter_test (c - 1, min_value, eq, visible):
                        // both conversions print `>=`
                        let v = (c - 1).wrapping_add(min_value);
                        if eq {
                            f.print_string(format!("={v}"));
                        } else {
                            f.print_string(format!(">={v}"));
                        }
                        print_counter_delta(f, created_counters, *j, switch)?;
                        f.print_string("}");
                        Ok(true)
                    } else {
                        Ok(false)
                    }
                };
                // `try ... with Invalid_argument _ -> false`
                match attempt() {
                    Ok(b) => b,
                    Err(KappaError::InvalidArgument(_)) => false,
                    Err(e) => return Err(e),
                }
            }
        };
        if !is_counter {
            let int_i = *kappa_ds::error::get(ints, i)?;
            if !empty {
                f.print_space();
            }
            sigs.print_site(f, ag_ty, i)?;
            print_rule_internal(f, sigs, show_erased, ag_ty, i, &int_i)?;
            print_rule_link(f, sigs, show_erased, ltypes, port)?;
        }
        empty = false;
    }
    Ok(())
}

/// `LKappa.union_find_counters sigs mix`
pub fn union_find_counters(sigs: Option<&Signatures>, mix: &[RuleAgent]) -> KResult<IncrT> {
    let mut t = raw_mixture::create(1);
    if let Some(sigs) = sigs {
        for ag in mix {
            if let Some((before, after)) = sigs.ports_if_counter_agent(ag.ra_type) {
                let a = &kappa_ds::error::get(&ag.ra_ports, after)?.0 .0;
                let b = &kappa_ds::error::get(&ag.ra_ports, before)?.0 .0;
                match b {
                    Link::AnyFree | Link::LnkFree | Link::LnkAny | Link::LnkType(..) | Link::LnkSome => {}
                    Link::LnkValue(lnk_b, _) => match a {
                        Link::LnkValue(lnk_a, _) => raw_mixture::union(&mut t, *lnk_b, *lnk_a),
                        Link::AnyFree | Link::LnkFree => {
                            let root = raw_mixture::find(&mut t, *lnk_b);
                            let (s, _) = t.rank.get(root);
                            t.rank.set(root, (s, (true, true)));
                        }
                        Link::LnkAny => {
                            let root = raw_mixture::find(&mut t, *lnk_b);
                            let (s, _) = t.rank.get(root);
                            t.rank.set(root, (s, (false, true)));
                        }
                        Link::LnkType(..) | Link::LnkSome => {
                            return Err(KappaError::internal(
                                "Port a of __counter_agent agent not well specified",
                                &Loc::dummy(),
                            ))
                        }
                    },
                }
            }
        }
    }
    Ok(t)
}

/// `print_rule_agent ~noCounters sigs counters_info ~ltypes counters
/// created_counters f ag`
#[allow(clippy::too_many_arguments)]
pub fn print_rule_agent(
    f: &mut Formatter,
    no_counters: bool,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    ltypes: bool,
    counters: &mut IncrT,
    created_counters: &mut IncrT,
    ag: &RuleAgent,
) -> KResult<()> {
    sigs.print_agent(f, ag.ra_type)?;
    f.print_string("(");
    f.open_box_gen(0, BoxType::HBox);
    print_rule_intf(
        f,
        no_counters,
        sigs,
        counters_info,
        false,
        ltypes,
        ag.ra_type,
        &ag.ra_ports,
        &ag.ra_ints,
        counters,
        created_counters,
    )?;
    f.close_box();
    f.print_string(")");
    if ag.ra_erased {
        f.print_string("-");
    }
    Ok(())
}

/// `print_rule_mixture ~noCounters sigs counters_info ~ltypes created f mix`
pub fn print_rule_mixture(
    f: &mut Formatter,
    no_counters: bool,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    ltypes: bool,
    created: &[raw_mixture::Agent],
    mix: &[RuleAgent],
) -> KResult<()> {
    let mut counter_agents = union_find_counters(Some(sigs), mix)?;
    let mut created_incr = raw_mixture::union_find_counters(Some(sigs), created)?;
    let mut some = false;
    for h in mix {
        if sigs.is_counter_agent(h.ra_type) && !no_counters {
            continue;
        }
        if some {
            comma(f);
        }
        print_rule_agent(f, no_counters, sigs, counters_info, ltypes, &mut counter_agents, &mut created_incr, h)?;
        some = true;
    }
    Ok(())
}

fn print_internal_lhs(f: &mut Formatter, sigs: &Signatures, ag_ty: usize, site: usize, i: &RuleInternal) -> KResult<()> {
    match i {
        RuleInternal::IAny => {}
        RuleInternal::IAnyChanged(_) | RuleInternal::IAnyErased => f.print_string("{#}"),
        RuleInternal::IValChanged(i, _) | RuleInternal::IValErased(i) => {
            f.print_string("{");
            sigs.print_internal_state(f, ag_ty, site, *i)?;
            f.print_string("}");
        }
    }
    Ok(())
}

fn print_internal_rhs(f: &mut Formatter, sigs: &Signatures, ag_ty: usize, site: usize, i: &RuleInternal) -> KResult<()> {
    match i {
        RuleInternal::IAny => {}
        RuleInternal::IAnyChanged(j) | RuleInternal::IValChanged(_, j) => {
            f.print_string("{");
            sigs.print_internal_state(f, ag_ty, site, *j)?;
            f.print_string("}");
        }
        RuleInternal::IAnyErased | RuleInternal::IValErased(_) => {
            return Err(kappa_ds::error::ocaml_assert_failure("core/term/lKappa.ml", 334, 37, 43))
        }
    }
    Ok(())
}

fn print_link_rhs(f: &mut Formatter, ltypes: bool, sigs: &Signatures, p: &RaPort) -> KResult<()> {
    match &p.1 {
        Switching::Linked(i) => f.print_string(i.to_string()),
        Switching::Freed => f.print_string("."),
        Switching::Maintained => print_ra_link(f, sigs, &|f, a| print_link_annot(f, ltypes, sigs, a), &p.0 .0)?,
        Switching::Erased => return Err(kappa_ds::error::ocaml_assert_failure("core/term/lKappa.ml", 359, 14, 20)),
    }
    Ok(())
}

fn print_intf_lhs(f: &mut Formatter, ltypes: bool, sigs: &Signatures, ag: &RuleAgent) -> KResult<()> {
    let ag_ty = ag.ra_type;
    let mut empty = true;
    for (i, p) in ag.ra_ports.iter().enumerate() {
        let shown = match &p.0 .0 {
            Link::LnkAny => match kappa_ds::error::get(&ag.ra_ints, i)? {
                RuleInternal::IAny | RuleInternal::IAnyErased | RuleInternal::IAnyChanged(_) => false,
                RuleInternal::IValChanged(..) | RuleInternal::IValErased(_) => true,
            },
            _ => true,
        };
        if shown {
            let int_i = *kappa_ds::error::get(&ag.ra_ints, i)?;
            if !empty {
                f.print_space();
            }
            sigs.print_site(f, ag_ty, i)?;
            print_internal_lhs(f, sigs, ag_ty, i, &int_i)?;
            f.print_string("[");
            print_ra_link(f, sigs, &|f, a| print_link_annot(f, ltypes, sigs, a), &p.0 .0)?;
            f.print_string("]");
            empty = false;
        }
    }
    Ok(())
}

fn print_intf_rhs(f: &mut Formatter, ltypes: bool, sigs: &Signatures, ag: &RuleAgent) -> KResult<()> {
    let ag_ty = ag.ra_type;
    let mut empty = true;
    for (i, p) in ag.ra_ports.iter().enumerate() {
        let shown = match p {
            ((Link::LnkAny, _), Switching::Maintained) => match kappa_ds::error::get(&ag.ra_ints, i)? {
                RuleInternal::IAny => false,
                RuleInternal::IValChanged(i, j) => i != j,
                RuleInternal::IAnyErased | RuleInternal::IAnyChanged(_) | RuleInternal::IValErased(_) => true,
            },
            _ => true,
        };
        if shown {
            let int_i = *kappa_ds::error::get(&ag.ra_ints, i)?;
            if !empty {
                f.print_space();
            }
            sigs.print_site(f, ag_ty, i)?;
            print_internal_rhs(f, sigs, ag_ty, i, &int_i)?;
            f.print_string("[");
            print_link_rhs(f, ltypes, sigs, p)?;
            f.print_string("]");
            empty = false;
        }
    }
    Ok(())
}

/// `print_agent_lhs ~ltypes sigs f ag`
fn print_agent_lhs(f: &mut Formatter, ltypes: bool, sigs: &Signatures, ag: &RuleAgent) -> KResult<()> {
    sigs.print_agent(f, ag.ra_type)?;
    f.print_string("(");
    f.open_box_gen(0, BoxType::HBox);
    print_intf_lhs(f, ltypes, sigs, ag)?;
    f.close_box();
    f.print_string(")");
    Ok(())
}

/// `print_agent_rhs ~ltypes sigs f ag`
fn print_agent_rhs(f: &mut Formatter, ltypes: bool, sigs: &Signatures, ag: &RuleAgent) -> KResult<()> {
    if !ag.ra_erased {
        sigs.print_agent(f, ag.ra_type)?;
        f.print_string("(");
        f.open_box_gen(0, BoxType::HBox);
        print_intf_rhs(f, ltypes, sigs, ag)?;
        f.close_box();
        f.print_string(")");
    }
    Ok(())
}

/// `print_rhs ~noCounters ~ltypes sigs counters_info created f mix`
fn print_rhs(
    f: &mut Formatter,
    no_counters: bool,
    ltypes: bool,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    created: &[raw_mixture::Agent],
    mix: &[RuleAgent],
) -> KResult<()> {
    let mut empty = true;
    for h in mix {
        if !empty {
            comma(f);
        }
        if h.ra_erased {
            f.print_string(".");
        } else {
            print_agent_rhs(f, ltypes, sigs, h)?;
        }
        empty = false;
    }
    raw_mixture::print(f, no_counters, false, !empty, Some(sigs), Some(counters_info), created)
}

/// `|%a|` of `print_rule_mixture ~ltypes:false []`, the mixture printer of
/// rule rates and token amounts.
fn rule_mixture_pr<'a>(
    no_counters: bool,
    sigs: &'a Signatures,
    counters_info: &'a CountersInfo,
) -> impl Fn(&mut Formatter, &RuleMixture) -> KResult<()> + 'a {
    move |f: &mut Formatter, m: &RuleMixture| {
        f.print_string("|");
        print_rule_mixture(f, no_counters, sigs, counters_info, false, &[], m)?;
        f.print_string("|");
        Ok(())
    }
}

/// `print_rates ~noCounters sigs counters_info pr_tok pr_var f r`
fn print_rates(
    f: &mut Formatter,
    no_counters: bool,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    pr_tok: TPr<usize>,
    pr_var: TPr<usize>,
    r: &Rule,
) -> KResult<()> {
    let pm = rule_mixture_pr(no_counters, sigs, counters_info);
    f.print_string(" @ ");
    alg_print(&pm, pr_tok, pr_var, f, &r.r_rate.0)?;
    if let Some(((ra, _), max_dist)) = &r.r_un_rate {
        f.print_string(" {");
        alg_print(&pm, pr_tok, pr_var, f, ra)?;
        if let Some((md, _)) = max_dist {
            // `Pp.option` (with_space defaults to true)
            f.print_space();
            f.print_string(":");
            alg_print(&pm, pr_tok, pr_var, f, md)?;
        }
        f.print_string("}");
    }
    Ok(())
}

fn print_guard_inner(f: &mut Formatter, g: &Guard<String>) {
    match g {
        Formula::True => f.print_string("TRUE"),
        Formula::False => f.print_string("FALSE"),
        Formula::P((i, _)) => f.print_string(i),
        Formula::And(a, b) => {
            f.open_box(0);
            print_guard_inner(f, a);
            f.print_string(" && ");
            print_guard_inner(f, b);
            f.close_box();
        }
        Formula::Or(a, b) => {
            f.open_box(0);
            f.print_string("(");
            print_guard_inner(f, a);
            f.print_string(" || ");
            print_guard_inner(f, b);
            f.print_string(")");
            f.close_box();
        }
        Formula::Not(a) => {
            f.open_box(0);
            f.print_string("[not] ");
            print_guard_inner(f, a);
            f.close_box();
        }
        Formula::Imply(a, b) => {
            f.open_box(0);
            f.print_string("(");
            print_guard_inner(f, a);
            f.print_string(" => ");
            print_guard_inner(f, b);
            f.print_string(")");
            f.close_box();
        }
    }
}

/// `print_rule ~noCounters ~full sigs counters_info pr_tok pr_var f guard r`
#[allow(clippy::too_many_arguments)]
pub fn print_rule(
    f: &mut Formatter,
    no_counters: bool,
    full: bool,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    pr_tok: TPr<usize>,
    pr_var: TPr<usize>,
    guard: &Option<Guard<String>>,
    r: &Rule,
) -> KResult<()> {
    f.open_box_gen(0, BoxType::HBox);
    if let Some(g) = guard {
        f.print_string("#[ ");
        print_guard_inner(f, g);
        f.print_string(" ]");
        f.print_space();
    }
    if full || r.r_edit_style {
        print_rule_mixture(f, no_counters, sigs, counters_info, false, &r.r_created, &r.r_mix)?;
        raw_mixture::print(f, no_counters, true, !r.r_mix.is_empty(), Some(sigs), Some(counters_info), &r.r_created)?;
    } else {
        for (k, a) in r.r_mix.iter().enumerate() {
            if k > 0 {
                comma(f);
            }
            print_agent_lhs(f, false, sigs, a)?;
        }
        if !r.r_mix.is_empty() && !r.r_created.is_empty() {
            comma(f);
        }
        for k in 0..r.r_created.len() {
            if k > 0 {
                comma(f);
            }
            f.print_string(".");
        }
        f.print_string(" -> ");
        print_rhs(f, no_counters, false, sigs, counters_info, &r.r_created, &r.r_mix)?;
    }
    if !r.r_delta_tokens.is_empty() {
        f.print_string(" | ");
    }
    let pm = rule_mixture_pr(no_counters, sigs, counters_info);
    for (k, ((nb, _), tk)) in r.r_delta_tokens.iter().enumerate() {
        if k > 0 {
            comma(f);
        }
        alg_print(&pm, pr_tok, pr_var, f, nb)?;
        f.print_string(" ");
        pr_tok(f, tk)?;
    }
    if full {
        print_rates(f, no_counters, sigs, counters_info, pr_tok, pr_var, r)?;
    }
    f.close_box();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use kappa_ds::json_read::to_string;
    use kappa_ds::loc::Loc;

    #[test]
    fn link_roundtrip() {
        let pt = |_: &String, p: &String| Json::str(p.as_str());
        let ty = |a: &String| Json::str(a.as_str());
        let an = |_: &()| Vec::new();
        let pr = |_: &String, j: &Json| to_string(j);
        let ar = |_: &[Json]| Ok(());
        for l in [
            Link::AnyFree,
            Link::LnkValue(3, ()),
            Link::LnkFree,
            Link::LnkAny,
            Link::LnkSome,
            Link::LnkType("p".to_string(), "A".to_string()),
        ] {
            let j = link_to_json(&pt, &ty, &an, &l);
            assert_eq!(link_of_json(&pr, &to_string, &ar, &j).unwrap(), l);
        }
    }

    #[test]
    fn guard_roundtrip() {
        let g: Option<Guard<String>> =
            Some(Formula::And(Box::new(Formula::P(("@rule-1".into(), Loc::dummy()))), Box::new(Formula::True)));
        let j = string_guard_option_to_json(&[], &g);
        assert_eq!(string_guard_option_of_json(&[], &j).unwrap(), g);
        assert_eq!(string_guard_option_to_json(&[], &None), Json::Null);
    }

    fn sigs() -> Signatures {
        use kappa_ds::named_decls::NamedDecls;
        use kappa_sitegraph::signature::SiteSig;
        let site = |states: &[&str]| SiteSig {
            internal_state: NamedDecls::create_no_loc(None, states.iter().map(|s| (s.to_string(), ())).collect())
                .unwrap(),
            links: None,
            counter_info: None,
        };
        let a = NamedDecls::create_no_loc(None, vec![("x".into(), site(&["u", "p"])), ("y".into(), site(&[]))]).unwrap();
        Signatures::create(false, NamedDecls::create_no_loc(None, vec![("A".into(), a)]).unwrap())
    }

    fn agent() -> RuleAgent {
        let ports = vec![
            ((Link::LnkValue(4, (1, 0)), Loc::dummy()), Switching::Linked(7)),
            ((Link::LnkAny, Loc::dummy()), Switching::Freed),
        ];
        let ints = vec![RuleInternal::IValChanged(0, 1), RuleInternal::IAny];
        RuleAgent { ra_type: 0, ra_erased: false, ra_syntax: Some((ports.clone(), ints.clone())), ra_ports: ports, ra_ints: ints }
    }

    #[test]
    fn rule_json_roundtrip() {
        let files: Vec<String> = vec!["".into(), "m.ka".into()];
        let names: Vec<Rc<str>> = files.iter().map(|s| Rc::from(s.as_str())).collect();
        let l = Loc { file: names[1].clone(), from: kappa_ds::loc::Position { line: 2, chr: 0 }, to: kappa_ds::loc::Position { line: 2, chr: 5 } };
        let mut a = agent();
        a.ra_ports.push(((Link::LnkType(1, 0), l.clone()), Switching::Erased));
        a.ra_ints.extend([RuleInternal::IAnyChanged(1), RuleInternal::IAnyErased, RuleInternal::IValErased(0)]);
        a.ra_syntax = Some((a.ra_ports.clone(), a.ra_ints.clone()));
        let rate: Annoted<LAlgExpr> = (AlgExpr::KappaInstance(vec![a.clone()]), l.clone());
        let r = Rule {
            r_mix: vec![a],
            r_created: vec![raw_mixture::Agent { a_type: 0, a_ports: vec![raw_mixture::Link::Free], a_ints: vec![Some(1)] }],
            r_delta_tokens: vec![((AlgExpr::TokenId(3), Loc::dummy()), 2)],
            r_rate: rate.clone(),
            r_un_rate: Some((rate.clone(), Some(rate))),
            r_edit_style: true,
        };
        let g: Option<Guard<String>> = Some(Formula::P(("p".into(), l)));
        let j = rule_to_json(&files, &g, &r);
        assert_eq!(rule_of_json_fixed(&names, &j).unwrap(), (g.clone(), r.clone()));
        // UB-14: the radius location has a file index, OCaml's reader fails
        assert!(rule_of_json(&names, &j).is_err());
        let r2 = Rule { r_un_rate: None, ..r };
        assert_eq!(rule_of_json(&names, &rule_to_json(&files, &None, &r2)).unwrap(), (None, r2));
        let txt = rule_agent_to_json(&files, &agent()).to_compact_string();
        assert_eq!(txt, r#"{"type":0,"bindings":[[{"val":[4,1,0]},7],[{"val":null},"Freed"]],"states":[[0,1],null],"erased":false}"#);
    }

    #[test]
    fn helpers() {
        let s = sigs();
        let a = agent();
        let m = to_maintained(std::slice::from_ref(&a));
        assert_eq!(m[0].ra_ints, vec![RuleInternal::IValChanged(0, 0), RuleInternal::IAny]);
        assert!(m[0].ra_ports.iter().all(|(_, s)| *s == Switching::Maintained));
        assert_eq!(m[0].ra_syntax, Some((m[0].ra_ports.clone(), m[0].ra_ints.clone())));
        let e = agent_to_erased(&s, &a).unwrap();
        assert_eq!(e.ra_ints, vec![RuleInternal::IValErased(0), RuleInternal::IAny]);
        assert!(e.ra_erased);
        let mut b = a.clone();
        b.ra_ints[1] = RuleInternal::IAny;
        b.ra_ints.swap(0, 1);
        // site 0 has states: I_ANY becomes I_ANY_ERASED
        assert_eq!(agent_to_erased(&s, &b).unwrap().ra_ints[0], RuleInternal::IAnyErased);
        let raw = to_raw_mixture(&s, std::slice::from_ref(&a)).unwrap();
        assert_eq!(raw[0].a_ports, vec![raw_mixture::Link::Val(4), raw_mixture::Link::Free]);
        assert_eq!(raw[0].a_ints, vec![Some(0), None]);
        let mut c = a.clone();
        c.ra_ports[1].0 .0 = Link::LnkSome;
        assert_eq!(
            to_raw_mixture(&s, &[c]),
            Err(KappaError::MalformedDecl(
                b"The linking state of agent 'A', site 'y' on the left hand side is underspecified".to_vec(),
                Loc::dummy()
            ))
        );
        assert_eq!(max_link_id(std::slice::from_ref(&a)), 7);
        let mut cp = a.clone();
        cp.ra_ports.pop();
        assert_eq!(copy_rule_agent(&cp).ra_syntax.unwrap().0.len(), 1);
        assert_eq!(
            raise_link_should_be_removed(3, "A", "x", &Loc::dummy()).message().unwrap(),
            b"The link '3' should be made free in the site 'x' of agent 'A', since it will made be free by side-effect."
        );
        assert_eq!(raise_if_modification(&Loc::dummy(), &Some(1)).unwrap_err().message().unwrap(), b"A modification is forbidden here.");
    }
}
