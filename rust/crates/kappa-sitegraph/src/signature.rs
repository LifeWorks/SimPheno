//! Port of `Signature` (core/siteGraphs/signature.ml) without the printers.
//!
//! OCaml `t` (one agent's sites) is [`Signature`], OCaml `s` (all agents) is
//! [`Signatures`]. Every lookup returns the exception OCaml raises, with the
//! same `try ... with Invalid_argument _ -> raise Not_found` conversions.

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::{of_option, Json};
use kappa_ds::json_read::{to_option, type_error, JResult};
use kappa_ds::loc::Loc;
use kappa_ds::named_decls::NamedDecls;

/// `Signature.counter_info`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CounterInfo {
    pub counter_info_min: Option<i64>,
    pub counter_info_max: Option<i64>,
    pub counter_default_value: i64,
}

/// `'links Signature.site_sig`.
#[derive(Debug, Clone, PartialEq)]
pub struct SiteSig<L> {
    pub internal_state: NamedDecls<()>,
    pub links: Option<L>,
    pub counter_info: Option<CounterInfo>,
}

/// `bool array array`: `links.(ag2 - ag1).(s2)`, see [`Signatures::allowed_link`].
pub type Links = Vec<Vec<bool>>;

/// `Signature.t = bool array array site_sig NamedDecls.t` (one agent).
pub type Signature = NamedDecls<SiteSig<Links>>;

/// `Signature.counter_agent_info`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CounterAgentInfo {
    pub id: usize,
    pub arity: usize,
    pub ports: (usize, usize),
}

/// `Signature.s`.
#[derive(Debug, Clone, PartialEq)]
pub struct Signatures {
    pub agent_sigs: NamedDecls<Signature>,
    pub counter_agent_info: Option<CounterAgentInfo>,
}

/// `Signature.fold f` (`f i name acc`).
pub fn fold<A>(sig: &Signature, acc: A, mut f: impl FnMut(usize, &str, A) -> A) -> A {
    sig.fold(acc, |i, n, acc, _| f(i, n, acc))
}

/// `Signature.num_of_site ?agent_name site_name signature`.
pub fn num_of_site(agent_name: Option<&str>, site_name: &str, pos: &Loc, sig: &Signature) -> KResult<usize> {
    let kind = match agent_name {
        None => "site name".to_string(),
        Some(a) => format!("site name for agent {a}"),
    };
    sig.elt_id(&kind, site_name, pos)
}

/// `Signature.site_of_num` (`Not_found`).
pub fn site_of_num(addr: usize, sig: &Signature) -> KResult<&str> {
    sig.elt_name(addr).map_err(|_| KappaError::NotFound)
}

/// `Signature.num_of_internal_state site_id state signature`: a bad
/// `site_id` is `Not_found`, an unknown state `Malformed_Decl`.
pub fn num_of_internal_state(site_id: usize, state: &str, pos: &Loc, sig: &Signature) -> KResult<usize> {
    let (site_name, site_sig) = sig.decls().get(site_id).ok_or(KappaError::NotFound)?;
    site_sig.internal_state.elt_id(&format!("internal state for site {site_name}"), state, pos)
}

/// `Signature.internal_state_of_site_id site_id val_id signature` (`Not_found`).
pub fn internal_state_of_site_id(site_id: usize, val_id: usize, sig: &Signature) -> KResult<&str> {
    let site_sig = sig.elt_val(site_id).map_err(|_| KappaError::NotFound)?;
    site_sig.internal_state.elt_name(val_id).map_err(|_| KappaError::NotFound)
}

/// `Signature.counter_of_site_id` (`Not_found`).
pub fn counter_of_site_id(site_id: usize, sig: &Signature) -> KResult<Option<&CounterInfo>> {
    sig.elt_val(site_id).map(|s| s.counter_info.as_ref()).map_err(|_| KappaError::NotFound)
}

/// `Signature.has_counter`.
pub fn has_counter(sig: &Signature) -> bool {
    sig.decls().iter().any(|(_, s)| s.counter_info.is_some())
}

fn one_to_json(sig: &Signature) -> Json {
    sig.to_json(|s| {
        Json::assoc(vec![
            ("internal_state", s.internal_state.to_json(|()| Json::Null)),
            (
                "links",
                of_option(&s.links, |l| {
                    Json::List(l.iter().map(|a| Json::List(a.iter().map(|b| Json::Bool(*b)).collect())).collect())
                }),
            ),
            (
                "counter_info",
                of_option(&s.counter_info, |c| {
                    Json::assoc(vec![
                        ("min", of_option(&c.counter_info_min, |x| Json::Int(*x))),
                        ("max", of_option(&c.counter_info_max, |x| Json::Int(*x))),
                        ("default", Json::Int(c.counter_default_value)),
                    ])
                }),
            ),
        ])
    })
}

const PB: &str = "Problematic agent signature";

fn one_of_json(j: &Json) -> JResult<Signature> {
    NamedDecls::of_json(j, |x| {
        let Json::Assoc(f) = x else { return Err(type_error(PB, x)) };
        let [(k1, a), (k2, b), (k3, c)] = f.as_slice() else { return Err(type_error(PB, x)) };
        if (k1.as_str(), k2.as_str(), k3.as_str()) != ("internal_state", "links", "counter_info") {
            return Err(type_error(PB, x));
        }
        let internal_state = NamedDecls::of_json(a, |y| match y {
            Json::Null => Ok(()),
            y => Err(type_error(PB, y)),
        })?;
        let links = to_option(b, |l| match l {
            Json::List(l) => l
                .iter()
                .map(|l2| match l2 {
                    Json::List(l2) => l2
                        .iter()
                        .map(|v| match v {
                            Json::Bool(b) => Ok(*b),
                            v => Err(type_error(PB, v)),
                        })
                        .collect::<JResult<Vec<bool>>>(),
                    v => Err(type_error(PB, v)),
                })
                .collect::<JResult<Links>>(),
            v => Err(type_error(PB, v)),
        })?;
        let counter_info = to_option(c, |ci| {
            let int_opt = |v: &Json| {
                to_option(v, |w| match w {
                    Json::Int(i) => Ok(*i),
                    w => Err(type_error(PB, w)),
                })
            };
            match ci {
                Json::Assoc(f) => match f.as_slice() {
                    [(k1, c1), (k2, c2), (k3, Json::Int(c3))] if k1 == "min" && k2 == "max" && k3 == "default" => {
                        Ok(CounterInfo {
                            counter_info_min: int_opt(c1)?,
                            counter_info_max: int_opt(c2)?,
                            counter_default_value: *c3,
                        })
                    }
                    _ => Err(type_error(PB, ci)),
                },
                _ => Err(type_error(PB, ci)),
            }
        })?;
        Ok(SiteSig { internal_state, links, counter_info })
    })
}

/// `Signature.inverted_counter_suffix`.
pub const INVERTED_COUNTER_SUFFIX: &str = "__inverted";

/// `Signature.is_inverted_counter`.
pub fn is_inverted_counter(counter_name: &str) -> bool {
    counter_name.ends_with(INVERTED_COUNTER_SUFFIX)
}

impl Signatures {
    /// `Signature.create ~counters_per_agent agent_sigs`: with counters the
    /// counter agent is agent 0 with ports 0 (`a`) and 1 (`b`).
    pub fn create(has_counters_per_agent: bool, agent_sigs: NamedDecls<Signature>) -> Signatures {
        Signatures {
            agent_sigs,
            counter_agent_info: has_counters_per_agent.then_some(CounterAgentInfo { id: 0, arity: 2, ports: (0, 1) }),
        }
    }

    /// `Signature.size`.
    pub fn size(&self) -> usize {
        self.agent_sigs.size()
    }

    /// `Signature.get` (`Invalid_argument "index out of bounds"`).
    pub fn get(&self, agent_id: usize) -> KResult<&Signature> {
        self.agent_sigs.elt_val(agent_id)
    }

    /// `Signature.arity` (`Invalid_argument "index out of bounds"`).
    pub fn arity(&self, agent_id: usize) -> KResult<usize> {
        self.get(agent_id).map(|s| s.size())
    }

    /// `Signature.max_arity`.
    pub fn max_arity(&self) -> usize {
        self.agent_sigs.fold(0, |_, _, x, a| x.max(a.size()))
    }

    /// `Signature.agent_of_num` (`Invalid_argument "index out of bounds"`).
    pub fn agent_of_num(&self, i: usize) -> KResult<&str> {
        self.agent_sigs.elt_name(i)
    }

    /// `Signature.num_of_agent`: `"\"<name>\" is not a declared agent."`.
    pub fn num_of_agent(&self, name: &str, pos: &Loc) -> KResult<usize> {
        self.agent_sigs.elt_id("agent", name, pos)
    }

    /// `Signature.id_of_site (agent_name, pos) site_name sigs`.
    pub fn id_of_site(&self, agent: (&str, &Loc), site: (&str, &Loc)) -> KResult<usize> {
        let n = self.num_of_agent(agent.0, agent.1)?;
        num_of_site(Some(agent.0), site.0, site.1, self.get(n)?)
    }

    /// `Signature.site_of_id agent_id site_id sigs`: a bad agent is
    /// `Invalid_argument`, a bad site `Not_found`.
    pub fn site_of_id(&self, agent_id: usize, site_id: usize) -> KResult<&str> {
        site_of_num(site_id, self.get(agent_id)?)
    }

    /// `Signature.id_of_internal_state agent site state sigs`.
    pub fn id_of_internal_state(&self, agent: (&str, &Loc), site: (&str, &Loc), state: (&str, &Loc)) -> KResult<usize> {
        let n = self.num_of_agent(agent.0, agent.1)?;
        let sig = self.get(n)?;
        let site_id = num_of_site(Some(agent.0), site.0, site.1, sig)?;
        num_of_internal_state(site_id, state.0, state.1, sig)
    }

    /// `Signature.internal_state_of_id agent_id site_id state_id sigs`.
    pub fn internal_state_of_id(&self, agent_id: usize, site_id: usize, state_id: usize) -> KResult<&str> {
        internal_state_of_site_id(site_id, state_id, self.get(agent_id)?)
    }

    /// `Signature.internal_states_number` (`Not_found`).
    pub fn internal_states_number(&self, agent_id: usize, site_id: usize) -> KResult<usize> {
        self.get(agent_id)
            .and_then(|s| s.elt_val(site_id))
            .map(|s| s.internal_state.size())
            .map_err(|_| KappaError::NotFound)
    }

    /// `Signature.default_internal_state`.
    pub fn default_internal_state(&self, agent_id: usize, site_id: usize) -> KResult<Option<usize>> {
        match self.get(agent_id).and_then(|s| s.elt_val(site_id)) {
            Ok(s) => Ok((s.internal_state.size() != 0).then_some(0)),
            Err(_) => Err(KappaError::InvalidArgument("Signature.default_num_value: invalid site identifier".into())),
        }
    }

    /// `Signature.allowed_link ag1 s1 ag2 s2 sigs`.
    pub fn allowed_link(&self, ag1: usize, s1: usize, ag2: usize, s2: usize) -> KResult<bool> {
        if ag1 > ag2 {
            return self.allowed_link(ag2, s2, ag1, s1);
        }
        let site = self.get(ag1).and_then(|s| s.elt_val(s1));
        let r = site.and_then(|site| match &site.links {
            None => Ok(true),
            Some(l) => l.get(ag2 - ag1).and_then(|a| a.get(s2)).copied().ok_or_else(KappaError::index_out_of_bounds),
        });
        r.map_err(|_| KappaError::InvalidArgument("Signature.allowed_link: invalid site identifier".into()))
    }

    /// `Signature.is_counter_agent`.
    pub fn is_counter_agent(&self, agent_id: usize) -> bool {
        self.counter_agent_info.is_some_and(|i| i.id == agent_id)
    }

    /// `Signature.ports_if_counter_agent`.
    pub fn ports_if_counter_agent(&self, agent_id: usize) -> Option<(usize, usize)> {
        self.counter_agent_info.filter(|i| i.id == agent_id).map(|i| i.ports)
    }

    /// `Signature.site_is_counter sigs ag_ty id`: a bad agent is
    /// `Invalid_argument`, a bad site `Not_found`.
    pub fn site_is_counter(&self, ag_ty: usize, id: usize) -> KResult<bool> {
        Ok(counter_of_site_id(id, self.get(ag_ty)?)?.is_some())
    }

    /// `Signature.get_counter_agent_info` (`Failure "No counter agent"`).
    pub fn get_counter_agent_info(&self) -> KResult<CounterAgentInfo> {
        self.counter_agent_info.ok_or_else(|| KappaError::Failure("No counter agent".into()))
    }

    /// `Signature.to_json`.
    pub fn to_json(&self) -> Json {
        self.agent_sigs.to_json(one_to_json)
    }

    /// `Signature.of_json`: the agent `__counter_agent`, if declared, is the
    /// counter agent with ports `a` and `b`.
    pub fn of_json(j: &Json) -> JResult<Signatures> {
        let agent_sigs = NamedDecls::of_json(j, one_of_json)?;
        let counter_agent_info = match agent_sigs.find_option("__counter_agent") {
            Some(id) => {
                let sig = agent_sigs.elt_val(id).map_err(|e| e.to_string())?;
                let a = num_of_site(None, "a", &Loc::dummy(), sig).map_err(|e| e.to_string())?;
                let b = num_of_site(None, "b", &Loc::dummy(), sig).map_err(|e| e.to_string())?;
                Some(CounterAgentInfo { id, arity: 2, ports: (a, b) })
            }
            None => None,
        };
        Ok(Signatures { agent_sigs, counter_agent_info })
    }
}


// ---------------------------------------------------------------------------
// Printers (`Signature.print_*`): the name is looked up (and may raise)
// before anything is printed, as in OCaml.
// ---------------------------------------------------------------------------

use ocaml_compat::format::Formatter;

impl Signatures {
    /// `Signature.print_agent sigs f ag_ty`
    pub fn print_agent(&self, f: &mut Formatter, ag_ty: usize) -> KResult<()> {
        let n = self.agent_of_num(ag_ty)?;
        f.print_string(n);
        Ok(())
    }

    /// `Signature.print_site sigs ag_ty f id`
    pub fn print_site(&self, f: &mut Formatter, ag_ty: usize, id: usize) -> KResult<()> {
        let n = self.site_of_id(ag_ty, id)?;
        f.print_string(n);
        Ok(())
    }

    /// `Signature.print_internal_state sigs ag_ty site f id`
    pub fn print_internal_state(&self, f: &mut Formatter, ag_ty: usize, site: usize, id: usize) -> KResult<()> {
        let n = self.internal_state_of_id(ag_ty, site, id)?;
        f.print_string(n);
        Ok(())
    }

    /// `Signature.print_site_internal_state sigs ag_ty site f i`
    pub fn print_site_internal_state(&self, f: &mut Formatter, ag_ty: usize, site: usize, i: Option<usize>) -> KResult<()> {
        match i {
            None => self.print_site(f, ag_ty, site),
            Some(id) => {
                // `Format.fprintf f "%s{%s}" (site_of_id ..) (internal_state_of_id ..)`:
                // arguments are evaluated right to left
                let st = self.internal_state_of_id(ag_ty, site, id)?;
                let si = self.site_of_id(ag_ty, site)?;
                f.print_string(format!("{si}{{{st}}}"));
                Ok(())
            }
        }
    }

    /// `Signature.print_counter sigs ag_ty f id`
    pub fn print_counter(&self, f: &mut Formatter, ag_ty: usize, id: usize) -> KResult<()> {
        let c = counter_of_site_id(id, self.get(ag_ty)?)?;
        print_counter_info(f, c);
        Ok(())
    }
}

/// `Signature.print_counter_info f c`
pub fn print_counter_info(f: &mut Formatter, c: Option<&CounterInfo>) {
    let Some(c) = c else { return };
    match (c.counter_info_min, c.counter_info_max) {
        (Some(i), Some(j)) if i == c.counter_default_value => f.print_string(format!("{{={i}/+={j}}}")),
        (i, j) => {
            let o = |x: Option<i64>| x.map_or("-oo".to_string(), |i| i.to_string());
            f.print_string(format!("{{-={}/={}/+={}}}", o(i), c.counter_default_value, o(j)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kappa_ds::json_read::parse;
    use kappa_ds::loc::Position;
    use std::rc::Rc;

    fn site(states: &[&str], links: Option<Links>, ci: Option<CounterInfo>) -> SiteSig<Links> {
        let internal_state = NamedDecls::create_no_loc(None, states.iter().map(|s| (s.to_string(), ())).collect());
        SiteSig { internal_state: internal_state.unwrap(), links, counter_info: ci }
    }

    fn sigs() -> Signatures {
        let a = NamedDecls::create_no_loc(
            None,
            vec![
                ("x".into(), site(&["u", "p"], Some(vec![vec![false, true], vec![true]]), None)),
                ("y".into(), site(&[], None, None)),
            ],
        )
        .unwrap();
        let b = NamedDecls::create_no_loc(
            None,
            vec![(
                "c".into(),
                site(&[], None, Some(CounterInfo { counter_info_min: Some(0), counter_info_max: None, counter_default_value: 0 })),
            )],
        )
        .unwrap();
        Signatures::create(false, NamedDecls::create_no_loc(None, vec![("A".into(), a), ("B".into(), b)]).unwrap())
    }

    fn l() -> Loc {
        Loc { file: Rc::from("m.ka"), from: Position { line: 3, chr: 1 }, to: Position { line: 3, chr: 2 } }
    }

    fn md(m: &str) -> KappaError {
        KappaError::MalformedDecl(m.as_bytes().to_vec(), l())
    }

    #[test]
    fn lookups_and_errors() {
        let s = sigs();
        assert_eq!(s.size(), 2);
        assert_eq!(s.max_arity(), 2);
        assert_eq!(s.num_of_agent("B", &l()), Ok(1));
        assert_eq!(s.num_of_agent("C", &l()), Err(md("\"C\" is not a declared agent.")));
        assert_eq!(s.id_of_site(("A", &l()), ("y", &l())), Ok(1));
        assert_eq!(s.id_of_site(("A", &l()), ("z", &l())), Err(md("\"z\" is not a declared site name for agent A.")));
        assert_eq!(num_of_site(None, "z", &l(), s.get(0).unwrap()), Err(md("\"z\" is not a declared site name.")));
        assert_eq!(s.id_of_internal_state(("A", &l()), ("x", &l()), ("p", &l())), Ok(1));
        assert_eq!(
            s.id_of_internal_state(("A", &l()), ("x", &l()), ("q", &l())),
            Err(md("\"q\" is not a declared internal state for site x."))
        );
        assert_eq!(num_of_internal_state(5, "u", &l(), s.get(0).unwrap()), Err(KappaError::NotFound));
        assert_eq!(s.internal_state_of_id(0, 0, 1), Ok("p"));
        assert_eq!(s.internal_state_of_id(0, 1, 0), Err(KappaError::NotFound));
        assert_eq!(s.internal_state_of_id(7, 0, 0), Err(KappaError::index_out_of_bounds()));
        assert_eq!(s.site_of_id(0, 9), Err(KappaError::NotFound));
        assert_eq!(s.site_of_id(9, 0), Err(KappaError::index_out_of_bounds()));
        assert_eq!(s.internal_states_number(9, 0), Err(KappaError::NotFound));
        assert_eq!(s.default_internal_state(0, 0), Ok(Some(0)));
        assert_eq!(s.default_internal_state(0, 1), Ok(None));
        assert_eq!(
            s.default_internal_state(0, 2),
            Err(KappaError::InvalidArgument("Signature.default_num_value: invalid site identifier".into()))
        );
        assert_eq!(s.allowed_link(0, 0, 0, 1), Ok(true));
        assert_eq!(s.allowed_link(1, 0, 0, 0), Ok(true)); // swapped, then l.(1).(0)
        assert_eq!(s.allowed_link(0, 0, 0, 0), Ok(false));
        assert_eq!(
            s.allowed_link(0, 0, 1, 1),
            Err(KappaError::InvalidArgument("Signature.allowed_link: invalid site identifier".into()))
        );
        assert_eq!(s.site_is_counter(1, 0), Ok(true));
        assert_eq!(s.site_is_counter(0, 3), Err(KappaError::NotFound));
        assert!(has_counter(s.get(1).unwrap()) && !has_counter(s.get(0).unwrap()));
        assert_eq!(s.get_counter_agent_info(), Err(KappaError::Failure("No counter agent".into())));
        assert!(is_inverted_counter("c__inverted"));
    }

    #[test]
    fn json_roundtrip() {
        let s = sigs();
        let j = s.to_json();
        assert_eq!(Signatures::of_json(&j).unwrap(), s);
        let txt = j.to_compact_string();
        assert!(txt.starts_with(r#"[{"name":"A","decl":[{"name":"x","decl":{"internal_state":[{"name":"u","decl":null},"#));
        let c = parse(r#"[{"name":"__counter_agent","decl":[{"name":"b","decl":{"internal_state":[],"links":null,"counter_info":null}},{"name":"a","decl":{"internal_state":[],"links":null,"counter_info":null}}]}]"#).unwrap();
        let s = Signatures::of_json(&c).unwrap();
        assert_eq!(s.counter_agent_info, Some(CounterAgentInfo { id: 0, arity: 2, ports: (1, 0) }));
        let bad = parse(r#"[{"name":"__counter_agent","decl":[]}]"#).unwrap();
        assert!(Signatures::of_json(&bad).unwrap_err().contains("\"a\" is not a declared site name."));
    }
}
