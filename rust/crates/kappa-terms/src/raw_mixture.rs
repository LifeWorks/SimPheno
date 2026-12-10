//! Port of `Raw_mixture` (core/term/raw_mixture.ml): types, JSON,
//! `copy_agent`, the counter union-find and the printers.

use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_sitegraph::signature::Signatures;

/// `Raw_mixture.internal`.
pub type Internal = Option<usize>;

/// `Raw_mixture.link`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Link {
    Free,
    Val(i64),
}

/// `Raw_mixture.agent`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Agent {
    pub a_type: usize,
    pub a_ports: Vec<Link>,
    pub a_ints: Vec<Internal>,
}

/// `Raw_mixture.t = agent list`.
pub type RawMixture = Vec<Agent>;

/// `Raw_mixture.copy_agent`.
pub fn copy_agent(a: &Agent) -> Agent {
    a.clone()
}

/// `agent_to_json`.
pub fn agent_to_json(a: &Agent) -> Json {
    Json::assoc(vec![
        ("type", Json::Int(a.a_type as i64)),
        (
            "sites",
            Json::List(
                a.a_ports
                    .iter()
                    .map(|x| match x {
                        Link::Free => Json::Null,
                        Link::Val(i) => Json::Int(*i),
                    })
                    .collect(),
            ),
        ),
        (
            "internals",
            Json::List(a.a_ints.iter().map(|x| x.map_or(Json::Null, |i| Json::Int(i as i64))).collect()),
        ),
    ])
}

/// `agent_of_json`: exactly the keys `type` (int), `sites` and `internals`
/// (lists), in any order.
pub fn agent_of_json(j: &Json) -> JResult<Agent> {
    let bad = || type_error("Invalid raw_agent", j);
    let Json::Assoc(f) = j else { return Err(bad()) };
    if f.len() != 3 {
        return Err(bad());
    }
    let (mut t, mut s, mut i) = (None, None, None);
    for (k, v) in f {
        match (k.as_str(), v) {
            ("type", Json::Int(x)) if t.is_none() => t = Some(*x),
            ("sites", Json::List(x)) if s.is_none() => s = Some(x),
            ("internals", Json::List(x)) if i.is_none() => i = Some(x),
            _ => return Err(bad()),
        }
    }
    let (Some(t), Some(s), Some(i)) = (t, s, i) else { return Err(bad()) };
    let a_type = usize::try_from(t).map_err(|_| bad())?;
    let a_ports = s
        .iter()
        .map(|x| match x {
            Json::Null => Ok(Link::Free),
            Json::Int(p) => Ok(Link::Val(*p)),
            x => Err(type_error("Invalid site link", x)),
        })
        .collect::<JResult<_>>()?;
    let a_ints = i
        .iter()
        .map(|x| match x {
            Json::Null => Ok(None),
            Json::Int(p) if *p >= 0 => Ok(Some(*p as usize)),
            x => Err(type_error("Invalid internal state", x)),
        })
        .collect::<JResult<_>>()?;
    Ok(Agent { a_type, a_ports, a_ints })
}

/// `Raw_mixture.to_json`.
pub fn to_json(m: &[Agent]) -> Json {
    Json::List(m.iter().map(agent_to_json).collect())
}

/// `Raw_mixture.of_json`.
pub fn of_json(j: &Json) -> JResult<RawMixture> {
    match j {
        Json::List(l) => l.iter().map(agent_of_json).collect(),
        x => Err(type_error("Invalid raw_mixture", x)),
    }
}

/// `Mods.DynArray` over `LargeArray`: reads past the end give
/// `default i`, writes past the end grow the array (`max (n+1) (2n)`).
#[derive(Debug, Clone)]
pub struct DynArray<T> {
    array: Vec<T>,
    default: fn(i64) -> T,
}

impl<T: Clone> DynArray<T> {
    /// `DynArray.init n f`.
    pub fn init(n: usize, f: fn(i64) -> T) -> Self {
        DynArray { array: (0..n as i64).map(f).collect(), default: f }
    }

    /// `DynArray.length`.
    pub fn length(&self) -> usize {
        self.array.len()
    }

    /// `DynArray.get` (negative indices, undefined behaviour in OCaml, read
    /// the default).
    pub fn get(&self, i: i64) -> T {
        match usize::try_from(i).ok().and_then(|u| self.array.get(u)) {
            Some(x) => x.clone(),
            None => (self.default)(i),
        }
    }

    /// `DynArray.set` (negative indices are ignored).
    pub fn set(&mut self, i: i64, v: T) {
        let Ok(u) = usize::try_from(i) else { return };
        while self.array.len() <= u {
            let n = self.array.len();
            let n2 = (n + 1).max(n * 2);
            let d = self.default;
            self.array.extend((n as i64..n2 as i64).map(d));
        }
        self.array[u] = v;
    }
}

/// `Raw_mixture.incr_t`: `rank` is `(size, (is CEQ, is_incr))`.
#[derive(Debug, Clone)]
pub struct IncrT {
    pub father: DynArray<i64>,
    pub rank: DynArray<(i64, (bool, bool))>,
}

/// `Raw_mixture.create n`.
pub fn create(n: usize) -> IncrT {
    IncrT { father: DynArray::init(n, |i| i), rank: DynArray::init(n, |_| (1, (true, false))) }
}

fn find_aux(a: &mut DynArray<i64>, i: i64) -> i64 {
    let ai = if a.length() as i64 <= i { i } else { a.get(i) };
    if ai == i {
        i
    } else {
        let root = find_aux(a, ai);
        a.set(i, root);
        root
    }
}

/// `Raw_mixture.find` (with path compression).
pub fn find(h: &mut IncrT, x: i64) -> i64 {
    find_aux(&mut h.father, x)
}

fn combine_ranks((ix, (bx, _)): (i64, (bool, bool)), (iy, (by, _)): (i64, (bool, bool))) -> (i64, (bool, bool)) {
    (ix + iy, (bx && by, true))
}

/// `Raw_mixture.union`.
pub fn union(h: &mut IncrT, x: i64, y: i64) {
    let root_x = find(h, x);
    let root_y = find(h, y);
    if root_x != root_y {
        let rank_x = h.rank.get(root_x);
        let rank_y = h.rank.get(root_y);
        if rank_x.0 < rank_y.0 {
            h.rank.set(root_y, combine_ranks(rank_x, rank_y));
            h.father.set(root_x, root_y);
        } else {
            h.rank.set(root_x, combine_ranks(rank_x, rank_y));
            h.father.set(root_y, root_x);
        }
    }
}

/// `Raw_mixture.union_find_counters sigs mix`. OCaml raises
/// `Invalid_argument "index out of bounds"` on a counter agent with too few
/// ports; reproduced as an error.
pub fn union_find_counters(sigs: Option<&Signatures>, mix: &[Agent]) -> kappa_ds::error::KResult<IncrT> {
    let mut t = create(1);
    if let Some(sigs) = sigs {
        for ag in mix {
            if let Some((before, after)) = sigs.ports_if_counter_agent(ag.a_type) {
                let a = *kappa_ds::error::get(&ag.a_ports, after)?;
                let b = *kappa_ds::error::get(&ag.a_ports, before)?;
                match (b, a) {
                    (Link::Free, _) => {}
                    (Link::Val(lnk_b), Link::Free) => {
                        // the end of the chain of increments is raw: the agent
                        // is created with a counter value
                        let root = find(&mut t, lnk_b);
                        let (s, _) = t.rank.get(root);
                        t.rank.set(root, (s - 1, (true, true)));
                    }
                    (Link::Val(lnk_b), Link::Val(lnk_a)) => union(&mut t, lnk_b, lnk_a),
                }
            }
        }
    }
    Ok(t)
}


// ---------------------------------------------------------------------------
// Printers
// ---------------------------------------------------------------------------

use kappa_ds::error::KResult;
use kappa_sitegraph::counters_info::{get_counter_sig, CountersInfo};
use ocaml_compat::format::{BoxType, Formatter};

/// `Pp.comma`
fn comma(f: &mut Formatter) {
    f.print_string(",");
    f.print_space();
}

fn print_link(f: &mut Formatter, no_counters: bool, min_value: Option<i64>, counter_agents: &mut IncrT, l: &Link) {
    match l {
        Link::Free => f.print_string("[.]"),
        Link::Val(i) => {
            let root = find(counter_agents, *i);
            let (counter, (_, is_counter)) = counter_agents.rank.get(root);
            if is_counter && !no_counters {
                f.print_string(format!("{{={}}}", min_value.map_or(counter, |m| m + counter)));
            } else {
                f.print_string(format!("[{i}]"));
            }
        }
    }
}

fn aux_pp_si(f: &mut Formatter, sigs: Option<&Signatures>, a: usize, s: usize, i: Internal) -> KResult<()> {
    match sigs {
        Some(sigs) => sigs.print_site_internal_state(f, a, s, i),
        None => {
            match i {
                Some(i) => f.print_string(format!("{s}{{{i}}}")),
                None => f.print_int(s as i64),
            }
            Ok(())
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn print_intf(
    f: &mut Formatter,
    no_counters: bool,
    with_link: bool,
    sigs: Option<&Signatures>,
    counters_info: Option<&CountersInfo>,
    counter_agents: &mut IncrT,
    ag_ty: usize,
    ports: &[Link],
    ints: &[Internal],
) -> KResult<()> {
    for (i, &port) in ports.iter().enumerate() {
        let min_value = if no_counters {
            None
        } else {
            match (sigs, counters_info) {
                (Some(sigs), Some(ci)) => {
                    if sigs.site_is_counter(ag_ty, i)? {
                        let cs = get_counter_sig(None, sigs, ci, ag_ty, i)?;
                        match &cs.counter_sig_min {
                            None | Some((None, _)) => None,
                            Some((Some(i), _)) => Some(*i),
                        }
                    } else {
                        None
                    }
                }
                _ => None,
            }
        };
        let int = *kappa_ds::error::get(ints, i)?;
        if i > 0 {
            f.print_space();
        }
        aux_pp_si(f, sigs, ag_ty, i, int)?;
        if with_link {
            print_link(f, no_counters, min_value, counter_agents, &port);
        }
    }
    Ok(())
}

fn aux_pp_ag(f: &mut Formatter, sigs: Option<&Signatures>, a: usize) -> KResult<()> {
    match sigs {
        Some(sigs) => sigs.print_agent(f, a),
        None => {
            f.print_int(a as i64);
            Ok(())
        }
    }
}

/// `Raw_mixture.print_agent ~noCounters created link ?sigs ?counters_info
/// counter_agents f ag`
#[allow(clippy::too_many_arguments)]
pub fn print_agent(
    f: &mut Formatter,
    no_counters: bool,
    created: bool,
    link: bool,
    sigs: Option<&Signatures>,
    counters_info: Option<&CountersInfo>,
    counter_agents: &mut IncrT,
    ag: &Agent,
) -> KResult<()> {
    aux_pp_ag(f, sigs, ag.a_type)?;
    f.print_string("(");
    f.open_box_gen(0, BoxType::HBox);
    print_intf(f, no_counters, link, sigs, counters_info, counter_agents, ag.a_type, &ag.a_ports, &ag.a_ints)?;
    f.close_box();
    f.print_string(")");
    if created {
        f.print_string("+");
    }
    Ok(())
}

/// `Raw_mixture.print ~noCounters ~created ~initial_comma ?sigs
/// ?counters_info f mix`
pub fn print(
    f: &mut Formatter,
    no_counters: bool,
    created: bool,
    initial_comma: bool,
    sigs: Option<&Signatures>,
    counters_info: Option<&CountersInfo>,
    mix: &[Agent],
) -> KResult<()> {
    let mut counter_agents = union_find_counters(sigs, mix)?;
    let mut some = initial_comma;
    for h in mix {
        if sigs.is_some_and(|s| s.is_counter_agent(h.a_type)) && !no_counters {
            continue;
        }
        if some {
            comma(f);
        }
        print_agent(f, no_counters, created, true, sigs, counters_info, &mut counter_agents, h)?;
        some = true;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json() {
        let m = vec![
            Agent { a_type: 2, a_ports: vec![Link::Free, Link::Val(3)], a_ints: vec![None, Some(1)] },
            Agent { a_type: 0, a_ports: vec![], a_ints: vec![] },
        ];
        let j = to_json(&m);
        assert_eq!(
            j.to_compact_string(),
            r#"[{"type":2,"sites":[null,3],"internals":[null,1]},{"type":0,"sites":[],"internals":[]}]"#
        );
        assert_eq!(of_json(&j).unwrap(), m);
        let perm = kappa_ds::json_read::parse(r#"[{"internals":[],"type":1,"sites":[]}]"#).unwrap();
        assert_eq!(of_json(&perm).unwrap()[0].a_type, 1);
        let dup = kappa_ds::json_read::parse(r#"[{"type":1,"type":1,"sites":[]}]"#).unwrap();
        assert!(of_json(&dup).is_err());
    }

    #[test]
    fn union_find() {
        let mut t = create(1);
        union(&mut t, 3, 5);
        union(&mut t, 5, 9);
        assert_eq!(find(&mut t, 9), find(&mut t, 3));
        let r = find(&mut t, 3);
        assert_eq!(t.rank.get(r), (3, (true, true)));
        assert_eq!(find(&mut t, 100), 100);
        assert_eq!(t.father.length(), 16);
    }
}
