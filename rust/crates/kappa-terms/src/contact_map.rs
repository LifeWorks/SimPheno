//! Port of `Contact_map` (core/term/contact_map.ml) without the printers.
//!
//! `to_yojson` builds every list by prepending inside `fold_left`, so the
//! agent array, each site array *and* each set come out reversed (sets in
//! descending order). UB-13 (fixed): `of_yojson` reverses both array levels
//! back, so it is the inverse of `to_yojson` (upstream it kept the order
//! given, which swapped the agents and each agent's sites). The JSON format
//! is unchanged.

use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use std::collections::BTreeSet;

/// One site: `(internal states, (agent_type, site) link targets)`.
pub type SiteContact = (BTreeSet<usize>, BTreeSet<(usize, usize)>);

/// `Contact_map.t = (Mods.IntSet.t * Mods.Int2Set.t) array array`.
pub type ContactMap = Vec<Vec<SiteContact>>;

/// `Contact_map.to_yojson` (reversed arrays, descending sets).
pub fn to_yojson(c: &ContactMap) -> Json {
    let site = |(is, ls): &SiteContact| {
        Json::List(vec![
            Json::List(is.iter().rev().map(|b| Json::Int(*b as i64)).collect()),
            Json::List(ls.iter().rev().map(|(b, c)| Json::List(vec![Json::Int(*b as i64), Json::Int(*c as i64)])).collect()),
        ])
    };
    Json::List(c.iter().rev().map(|a| Json::List(a.iter().rev().map(site).collect())).collect())
}

fn nat(j: &Json, msg: &str) -> JResult<usize> {
    match j {
        Json::Int(i) if *i >= 0 => Ok(*i as usize),
        x => Err(type_error(msg, x)),
    }
}

/// `Contact_map.of_yojson` with the UB-13 fix: the inverse of [`to_yojson`]
/// (both array levels reversed back; `of_yojson (to_yojson c) = c`). OCaml
/// raises a bare `Not_found` on a site that is a list but not a pair of
/// lists.
pub fn of_yojson(j: &Json) -> JResult<ContactMap> {
    let site = |x: &Json| -> JResult<SiteContact> {
        match x {
            Json::List(ls) => match ls.as_slice() {
                [Json::List(a), Json::List(b)] => {
                    let mut is = BTreeSet::new();
                    for v in a {
                        is.insert(nat(v, "bla1")?);
                    }
                    let mut ps = BTreeSet::new();
                    for v in b {
                        match v {
                            Json::List(p) if p.len() == 2 => {
                                ps.insert((nat(&p[0], "bla2").map_err(|_| type_error("bla2", v))?, nat(&p[1], "bla2").map_err(|_| type_error("bla2", v))?));
                            }
                            v => return Err(type_error("bla2", v)),
                        }
                    }
                    Ok((is, ps))
                }
                _ => Err("Not_found".to_string()),
            },
            x => Err(type_error("bla3", x)),
        }
    };
    // OCaml: `Tools.array_map_of_list f (List.rev l)` at both levels (the
    // elements are read last to first)
    match j {
        Json::List(a1) => a1
            .iter()
            .rev()
            .map(|a2| match a2 {
                Json::List(a2) => a2.iter().rev().map(site).collect(),
                x => Err(type_error("bla4", x)),
            })
            .collect(),
        x => Err(type_error("Not a correct contact map", x)),
    }
}

/// One edge of a cycle: `((agent, site), (agent', site'))`.
pub type CycleEdge = ((usize, usize), (usize, usize));

fn cut_at(i: usize, s_: i64, l: &[CycleEdge]) -> Option<Vec<CycleEdge>> {
    // `l` and the result are OCaml lists (index 0 = head)
    let mut o: Vec<CycleEdge> = Vec::new();
    for h in l {
        let ((j, s), _) = *h;
        if i == j {
            if s as i64 >= s_ {
                return None;
            }
            o.insert(0, *h);
            return Some(o);
        }
        o.insert(0, *h);
    }
    None
}

/// `Contact_map.get_cycles` (used by `print_cycles`): the cycles found by
/// the depth-first search, each as an OCaml list (head first).
pub fn get_cycles(contact_map: &ContactMap) -> Vec<Vec<CycleEdge>> {
    struct St<'a> {
        cm: &'a ContactMap,
        known: BTreeSet<usize>,
        out: Vec<Vec<CycleEdge>>, // OCaml list, head first
    }
    fn dfs(st: &mut St, path: &[CycleEdge], i: usize, last_s: i64) {
        if st.known.contains(&i) {
            if let Some(x) = cut_at(i, last_s, path) {
                st.out.insert(0, x);
            }
        } else {
            st.known.insert(i);
            let cm = st.cm;
            for (s, (_, l)) in cm.get(i).map(|v| v.as_slice()).unwrap_or(&[]).iter().enumerate() {
                if s as i64 == last_s {
                    continue;
                }
                for &(ty, s2) in l {
                    let mut p = Vec::with_capacity(path.len() + 1);
                    p.push(((i, s), (ty, s2)));
                    p.extend_from_slice(path);
                    dfs(st, &p, ty, s2 as i64);
                }
            }
        }
    }
    let mut st = St { cm: contact_map, known: BTreeSet::new(), out: Vec::new() };
    for i in (0..contact_map.len()).rev() {
        if !st.known.contains(&i) {
            dfs(&mut st, &[], i, -1);
        }
    }
    st.out
}

use kappa_ds::error::KResult;
use kappa_sitegraph::signature::Signatures;
use ocaml_compat::format::{BoxType, Formatter};

/// `Contact_map.print_kappa ~noCounters sigs f c`. As `Pp.array` prints
/// its separator between all elements, a skipped counter agent still gets
/// its space.
pub fn print_kappa(f: &mut Formatter, no_counters: bool, sigs: &Signatures, c: &ContactMap) -> KResult<()> {
    f.open_box_gen(0, BoxType::VBox);
    for (ag, intf) in c.iter().enumerate() {
        if !sigs.is_counter_agent(ag) || no_counters {
            f.open_box_gen(2, BoxType::HvBox);
            f.print_string("%agent:");
            f.print_space();
            sigs.print_agent(f, ag)?;
            f.print_string("(");
            f.open_box(0);
            for (s, (is, ls)) in intf.iter().enumerate() {
                if sigs.site_is_counter(ag, s)? && !no_counters {
                    f.open_box(0);
                    sigs.print_site(f, ag, s)?;
                    sigs.print_counter(f, ag, s)?;
                    f.close_box();
                } else {
                    f.open_box(0);
                    sigs.print_site(f, ag, s)?;
                    if !is.is_empty() {
                        f.print_string("{");
                        f.open_box(0);
                        for (k, i) in is.iter().enumerate() {
                            if k > 0 {
                                f.print_space();
                            }
                            sigs.print_internal_state(f, ag, s, *i)?;
                        }
                        f.close_box();
                        f.print_string("}");
                    }
                    if !ls.is_empty() {
                        f.print_cut();
                        f.print_string("[");
                        f.open_box(0);
                        for (k, (ad, sd)) in ls.iter().enumerate() {
                            if k > 0 {
                                f.print_space();
                            }
                            sigs.print_site(f, *ad, *sd)?;
                            f.print_string(".");
                            sigs.print_agent(f, *ad)?;
                        }
                        f.close_box();
                        f.print_string("]");
                    }
                    f.close_box();
                }
                if s + 1 < intf.len() {
                    f.print_space();
                }
            }
            f.close_box();
            f.print_string(")");
            f.close_box();
        }
        if ag + 1 < c.len() {
            f.print_space();
        }
    }
    f.close_box();
    Ok(())
}

/// `Contact_map.print_cycles sigs form contact_map`
pub fn print_cycles(f: &mut Formatter, sigs: &Signatures, c: &ContactMap) -> KResult<()> {
    let o = get_cycles(c);
    for (k, l) in o.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        for ((ag, s), (ag2, s2)) in l {
            sigs.print_agent(f, *ag)?;
            f.print_string(".");
            sigs.print_site(f, *ag, *s)?;
            f.print_string("-");
            sigs.print_site(f, *ag2, *s2)?;
            f.print_string(".");
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cm() -> ContactMap {
        let s = |is: &[usize], ls: &[(usize, usize)]| -> SiteContact {
            (is.iter().copied().collect(), ls.iter().copied().collect())
        };
        vec![
            vec![s(&[0, 1], &[(1, 0)]), s(&[], &[(0, 1)])],
            vec![s(&[], &[(0, 0), (1, 1)]), s(&[2], &[(1, 0)])],
        ]
    }

    /// UB-13: `of_yojson` inverts `to_yojson` (upstream swapped the agents
    /// and each agent's sites); the JSON format is unchanged.
    #[test]
    fn ub13_json_round_trip() {
        let c = cm();
        let j = to_yojson(&c);
        assert_eq!(
            j.to_compact_string(),
            "[[[[2],[[1,0]]],[[],[[1,1],[0,0]]]],[[[],[[0,1]]],[[1,0],[[1,0]]]]]"
        );
        assert_eq!(of_yojson(&j).unwrap(), c);
        // an agent with fewer sites than the other (%agent: A(x), B(y, z))
        let ab: ContactMap = vec![
            vec![(BTreeSet::new(), BTreeSet::new())],
            vec![([1].into_iter().collect(), BTreeSet::new()), (BTreeSet::new(), [(0, 0)].into_iter().collect())],
        ];
        let back = of_yojson(&to_yojson(&ab)).unwrap();
        assert_eq!(back, ab);
        assert_eq!(back[0].len(), 1);
    }

    #[test]
    fn cycles() {
        let e = BTreeSet::new;
        // A(x[1]), A(y[1]) style: x-y on the same agent type is one cycle
        let xy: ContactMap = vec![vec![(e(), [(0, 1)].into_iter().collect()), (e(), [(0, 0)].into_iter().collect())]];
        assert_eq!(get_cycles(&xy), vec![vec![((0, 0), (0, 1))]]);
        // a site bound to itself is not
        let selfb: ContactMap = vec![vec![(e(), [(0, 0)].into_iter().collect())]];
        assert!(get_cycles(&selfb).is_empty());
        assert!(get_cycles(&vec![vec![(BTreeSet::new(), BTreeSet::new())]]).is_empty());
    }
}
