//! The JSON half of core/KaSa_rep/remanent_state/remanent_state.ml
//! (Phase 8d): `interface_to_json` / `interface_of_json`,
//! `lemmas_list_to_json` / `lemmas_list_of_json`, `to_json` / `of_json`.

use crate::public_data::{AccuracyLevel, AccuracyMap, DeadRules, InfluenceMap, Scc, SeparatingTransitions};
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
const ACCURACY_SCC: &str = "accuracy scc";
const SCC: &str = "scc";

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

/// `to_json state` (`Err`: a `Type_error` of `add_map`; since UB-138 the
/// scc map no longer raises)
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
    // add_scc_map_to_json (UB-138 fixed): under the key "scc contact maps",
    // one list per contact-map accuracy (ascending) of the triples
    // {"accuracy": cm_acc, "accuracy scc": scc_acc, "scc": <the body of
    // `scc_to_json`>} (ascending scc accuracies). Upstream passed the
    // title and the label swapped, the label never matched the field
    // "contact map scc" written by `scc_to_json`, so the first scc raised
    // a `Type_error`; `annotate_map_triple` also wrote the inner accuracy
    // twice and started its fold from `[ [] ]`.
    if !state.scc_decomposition.is_empty() {
        let mut outer: Vec<Json> = Vec::new();
        state.scc_decomposition.iter(&mut |cm_acc, inner| {
            let mut l: Vec<Json> = Vec::new();
            inner.iter(&mut |scc_acc, scc| {
                let body = match pj::scc_to_json(*cm_acc, *scc_acc, scc) {
                    Json::Assoc(mut a) if a.len() == 1 && a[0].0 == pj::CONTACTMAPSCC => a.remove(0).1,
                    x => x,
                };
                l.push(of_triple(pj::ACCURACY_STRING, ACCURACY_SCC, SCC, pj::accuracy_to_json(*cm_acc), pj::accuracy_to_json(*scc_acc), body));
            });
            outer.push(Json::List(l));
        });
        l.insert(0, (SCC_CONTACT_MAPS.to_string(), Json::List(outer)));
    }
    if let Some(s) = &state.separating_transitions {
        l.insert(0, (SEPARATING_TRANSITIONS.to_string(), pj::separating_transitions_to_json(s)));
    }
    Ok(Json::Assoc(l))
}

/// What `of_json` reads back (the scc decompositions last: UB-138)
pub type OfJson = (
    Errors,
    AccuracyMap<ContactMap>,
    AccuracyMap<InfluenceMap>,
    Option<DeadRules>,
    Option<ConstraintsList>,
    Option<SeparatingTransitions>,
    AccuracyMap<AccuracyMap<Scc>>,
);

/// the reader of the "scc contact maps" entry of `to_json` (UB-138)
fn get_scc_map(j: &Json) -> JResult<AccuracyMap<AccuracyMap<Scc>>> {
    let ll = jr::to_list(j, |x| {
        jr::to_list(x, |y| {
            to_triple(y, (pj::ACCURACY_STRING, ACCURACY_SCC, SCC), "scc decomposition", pj::accuracy_of_json, pj::accuracy_of_json, |z| {
                pj::scc_of_json(&Json::Assoc(vec![(pj::CONTACTMAPSCC.to_string(), z.clone())])).map(|(_, _, scc)| scc)
            })
        })
    })?;
    let mut map: AccuracyMap<AccuracyMap<Scc>> = AccuracyMap::empty();
    for l in ll {
        for (cm_acc, scc_acc, scc) in l {
            let inner = map.find_option(&cm_acc).cloned().unwrap_or_else(AccuracyMap::empty);
            map = map.add(cm_acc, inner.add(scc_acc, scc));
        }
    }
    Ok(map)
}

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
    let scc_decomposition = or_not_found(find(SCC_CONTACT_MAPS).and_then(get_scc_map), AccuracyMap::empty())?;
    Ok((errors, contact_maps, influence_maps, dead_rules, constraints, separating_transitions, scc_decomposition))
}
