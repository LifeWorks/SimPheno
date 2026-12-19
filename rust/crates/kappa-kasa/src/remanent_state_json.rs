//! The JSON half of core/KaSa_rep/remanent_state/remanent_state.ml
//! (Phase 8d): `interface_to_json` / `interface_of_json`,
//! `lemmas_list_to_json` / `lemmas_list_of_json`, `to_json` / `of_json`.

use crate::public_data::{AccuracyLevel, AccuracyMap, DeadRules, InfluenceMap, SeparatingTransitions};
use crate::public_data_json::{self as pj, of_option, of_pair, of_triple, to_pair, to_triple, ContactMap};
use crate::remanent_state::{ConstraintsList, State};
use crate::site_graphs::site_graphs::{binding_state_of_json, binding_state_to_json, SiteDescr};
use kappa_ds::json::Json;
use kappa_ds::json_read::{self as jr, cant_import, type_error, JResult, NOT_FOUND};
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_toolset::wrapped_modules::LoggedStringMap;

const CONTACTMAP: &str = "contact map";
const CONTACTMAPS: &str = "contact maps";
const INFLUENCEMAPS: &str = "influence maps";
const DEAD_RULES: &str = "dead rules";
const CONDITIONALLY_DEAD_RULES: &str = "conditionally dead rules";
const SEPARATING_TRANSITIONS: &str = "separating transitions";
const ERRORS: &str = "errors";
const SCC_CONTACT_MAPS: &str = "scc contact maps";
const SCC_CONTACT_MAP: &str = "scc contact map";

/// `interface_to_json`
pub fn interface_to_json(intf: &LoggedStringMap<SiteDescr>) -> Json {
    pj::map_to_json(pj::SITE, pj::STATESLIST, intf, &mut |k: &String| Json::str(k.as_str()), &mut |(a, b, c): &SiteDescr| {
        of_triple(
            pj::PROP,
            pj::BIND,
            pj::COUNTER,
            of_option(a, |s| Json::str(s.as_str())),
            of_option(b, binding_state_to_json),
            of_option(c, |(x, y)| of_pair(pj::INF, pj::SUP, of_option(x, |i| Json::Int(*i)), of_option(y, |i| Json::Int(*i)))),
        )
    })
}

/// `interface_of_json`
pub fn interface_of_json(j: &Json) -> JResult<LoggedStringMap<SiteDescr>> {
    pj::map_of_json(
        pj::SITE,
        pj::STATESLIST,
        pj::INTERFACE,
        j,
        &mut |x| pj::to_string_msg(x, pj::SITE),
        &mut |x| {
            to_triple(
                x,
                (pj::PROP, pj::BIND, pj::COUNTER),
                "wrong binding state",
                |y| jr::to_option(y, |z| pj::to_string_msg(z, pj::PROP)),
                |y| jr::to_option(y, |z| binding_state_of_json(z).map_err(|(m, v)| type_error(&m, &v))),
                |y| {
                    jr::to_option(y, |z| {
                        to_pair(
                            z,
                            pj::INF,
                            pj::SUP,
                            "wrong counter state",
                            |w| jr::to_option(w, |q| pj::to_int_msg(q, "wrong counter bound")),
                            |w| jr::to_option(w, |q| pj::to_int_msg(q, "wrong counter bound")),
                        )
                    })
                },
            )
        },
    )
}

/// `lemmas_list_to_json`
pub fn lemmas_list_to_json(l: &ConstraintsList) -> Json {
    pj::lemmas_list_to_json_gen(l, &mut interface_to_json)
}

/// `lemmas_list_of_json`
pub fn lemmas_list_of_json(j: &Json) -> JResult<ConstraintsList> {
    pj::lemmas_list_of_json_gen(j, &mut interface_of_json)
}

/// `add_map get title label to_json state l` (ascending accuracies)
fn add_map<V: Clone>(
    map: &AccuracyMap<V>,
    title: &str,
    label: &str,
    to_json: &dyn Fn(AccuracyLevel, &V) -> Json,
    l: &mut Vec<(String, Json)>,
) -> JResult<()> {
    if map.is_empty() {
        return Ok(());
    }
    let mut entries = Vec::new();
    map.iter(&mut |x, y| entries.push((*x, y.clone())));
    // `JsonUtil.of_list` converts the last element first
    let mut out: Vec<Json> = Vec::new();
    for (x, y) in entries.iter().rev() {
        let m = match to_json(*x, y) {
            Json::Assoc(mut a) if a.len() == 1 && a[0].0 == label => a.remove(0).1,
            x => return Err(type_error(&cant_import(title), &x)),
        };
        out.push(of_pair(pj::ACCURACY_STRING, label, pj::accuracy_to_json(*x), m));
    }
    out.reverse();
    l.insert(0, (title.to_string(), Json::List(out)));
    Ok(())
}

/// `to_json state` (`Err`: the `Type_error` raised when the scc map is not
/// empty, see `add_scc_map`)
pub fn to_json(state: &State) -> JResult<Json> {
    let mut l: Vec<(String, Json)> = Vec::new();
    // add_errors
    l.insert(0, (ERRORS.to_string(), ewp::to_json(&state.errors)));
    // add_lemmas_to_json
    if let Some(c) = &state.constraints_list {
        l.insert(0, (pj::REFINEMENT_LEMMAS.to_string(), lemmas_list_to_json(c)));
    }
    if let Some(r) = &state.dead_rules {
        l.insert(0, (DEAD_RULES.to_string(), pj::dead_rules_to_json(r)));
    }
    if let Some(r) = &state.conditionally_dead_rules {
        l.insert(0, (CONDITIONALLY_DEAD_RULES.to_string(), pj::conditionally_dead_rules_to_json(r)));
    }
    add_map(&state.influence_map, INFLUENCEMAPS, pj::INFLUENCEMAP, &|x, y: &InfluenceMap| pj::influence_map_to_json(x, y), &mut l)?;
    add_map(&state.contact_map, CONTACTMAPS, CONTACTMAP, &|x, y: &ContactMap| pj::contact_map_to_json(x, y), &mut l)?;
    // add_scc_map_to_json: the title and the label are swapped in OCaml
    // (`add_scc_map get scc_contact_map scc_contact_maps ...`): the label
    // "scc contact maps" never matches the "contact map scc" field written
    // by `scc_to_json`, so a non-empty map raises (UB-138)
    if !state.scc_decomposition.is_empty() {
        let mut first: Option<Json> = None;
        state.scc_decomposition.iter(&mut |_, m| {
            m.iter(&mut |x, scc| {
                if first.is_none() {
                    first = Some(pj::scc_to_json(*x, *x, scc));
                }
            })
        });
        if let Some(x) = first {
            return Err(type_error(&cant_import(SCC_CONTACT_MAP), &x));
        }
        // only empty inner maps (never built): one empty list per contact
        // map accuracy, plus the initial `[]` of the fold
        let n = state.scc_decomposition.size() as usize + 1;
        let _ = SCC_CONTACT_MAPS;
        l.insert(0, (SCC_CONTACT_MAP.to_string(), Json::List(vec![Json::List(Vec::new()); n])));
    }
    if let Some(s) = &state.separating_transitions {
        l.insert(0, (SEPARATING_TRANSITIONS.to_string(), pj::separating_transitions_to_json(s)));
    }
    Ok(Json::Assoc(l))
}

/// What `of_json` reads back
pub type OfJson = (
    Errors,
    AccuracyMap<ContactMap>,
    AccuracyMap<InfluenceMap>,
    Option<DeadRules>,
    Option<ConstraintsList>,
    Option<SeparatingTransitions>,
);

/// `get_map empty add of_json label json`
fn get_map<V: Clone>(j: &Json, label: &str, of_json: &dyn Fn(&Json) -> JResult<(AccuracyLevel, V)>) -> JResult<AccuracyMap<V>> {
    let l = jr::to_list(j, |x| {
        to_pair(x, pj::ACCURACY_STRING, label, "pair11", pj::accuracy_of_json, |y| {
            of_json(&Json::Assoc(vec![(label.to_string(), y.clone())]))
        })
    })?;
    let mut m = AccuracyMap::empty();
    for (x, (_, y)) in l {
        m = m.add(x, y);
    }
    Ok(m)
}

/// `try f with Not_found -> default`
fn or_not_found<T>(r: JResult<T>, default: T) -> JResult<T> {
    match r {
        Err(e) if e == NOT_FOUND => Ok(default),
        r => r,
    }
}

/// `of_json` (sequential `let`s: the errors first)
pub fn of_json(json: &Json) -> JResult<OfJson> {
    let Json::Assoc(l) = json else { return Err(type_error(&cant_import("remanent state"), json)) };
    let find = |k: &str| jr::assoc(l, k).ok_or_else(|| NOT_FOUND.to_string());
    let errors = match find(ERRORS) {
        Ok(j) => match ewp::of_json(j) {
            Err(e) if e == NOT_FOUND => return Err(type_error(&cant_import("no error handler"), json)),
            r => r?,
        },
        Err(_) => return Err(type_error(&cant_import("no error handler"), json)),
    };
    let contact_maps =
        or_not_found(find(CONTACTMAPS).and_then(|j| get_map(j, CONTACTMAP, &pj::contact_map_of_json)), AccuracyMap::empty())?;
    let influence_maps = or_not_found(
        find(INFLUENCEMAPS).and_then(|j| get_map(j, pj::INFLUENCEMAP, &pj::influence_map_of_json)),
        AccuracyMap::empty(),
    )?;
    let dead_rules = or_not_found(find(DEAD_RULES).and_then(pj::dead_rules_of_json).map(Some), None)?;
    let constraints = or_not_found(find(pj::REFINEMENT_LEMMAS).and_then(lemmas_list_of_json).map(Some), None)?;
    let separating_transitions =
        or_not_found(find(SEPARATING_TRANSITIONS).and_then(pj::separating_transitions_of_json).map(Some), None)?;
    Ok((errors, contact_maps, influence_maps, dead_rules, constraints, separating_transitions))
}
