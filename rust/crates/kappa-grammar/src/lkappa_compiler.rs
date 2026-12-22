//! Port of `LKappa_compiler` (core/grammar/lKappa_compiler.ml):
//! `compil_of_ast` turns the parsed `Ast.compil` into
//! [`AstCompiledData`]: signatures, contact map, counters, rules as
//! `LKappa` rules, initial states as `Raw_mixture`s, integer ids.
//!
//! Faithfulness notes:
//! * OCaml lists are `Vec`s in list order (head first). Where OCaml builds a
//!   list by prepending, the port pushes and reverses, or iterates the `Vec`
//!   backwards, so that every traversal (and hence the order of warnings
//!   and of the first error) is OCaml's.
//! * OCaml evaluates function arguments, tuples, records and constructor
//!   arguments **right to left** (e.g. `BIN_ALG_OP (op, a, b)` compiles `b`
//!   first); the port does the same where it is observable.
//! * Link maps are `Mods.IntMap`s ported with their AVL shape
//!   ([`kappa_ds::map::Map`]): the error "link occurs only one time"
//!   reports the link at the *root* of the map.
//! * Unpaired links are first written `LNK_VALUE (i, (-1, -1))`; the port
//!   uses `usize::MAX` (serialised as `-1`).
//! * `ra_syntax` is a copy of the ports/internals made when the agent is
//!   built (`Array.copy` in OCaml), so the later in-place writes of
//!   `refer_links_annot` and `Counters_compiler.counter_becomes_port` only
//!   change `ra_ports`, in both.
//! * Warnings go through a [`Warning`] callback receiving the location and a
//!   `Format` printer, like OCaml's `~warning`.

use crate::ast::{
    flip_label, infer_agent_signatures, no_more_site_on_right, print_ast_rule, AgentMod, AgentSig, ArrowNotation,
    Counter, CounterTest, EditNotation, InitT, Mixture, MixExpr, ModifExpr, ParametricAgent, ParsingCompil,
    ParsingModif, ParsingPerturbation, Port, PortLink, Rule as AstRule, RuleContent, Site, SyntaxVersion, TokenDelta,
};
use crate::compiled::{AstCompiledData, CompiledCompil, CompiledModif, CompiledPerturbation};
use crate::counters_compiler::{self as cc, WithCounters};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::logical_formulae::Formula;
use kappa_ds::map::Map;
use kappa_ds::named_decls::NamedDecls;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::UnAlgOp;
use kappa_sitegraph::counters_info::{self, ConversionInfo, CounterSig, CountersInfo, Origin, TranslateInt};
use kappa_sitegraph::signature::{
    self, is_inverted_counter, CounterInfo, Signature, Signatures, SiteSig, INVERTED_COUNTER_SUFFIX,
};
use kappa_terms::alg_expr::{has_mix, map_bool_on_mixture, map_on_mixture, AlgExpr, BoolExpr};
use kappa_terms::contact_map::ContactMap;
use kappa_terms::lkappa::{
    raise_counter_misused, raise_if_modification, raise_link_only_one_occurence, raise_link_should_be_removed,
    raise_not_enough_specified, raise_several_internal_states, raise_several_occurence_of_site, Guard, LAlgExpr,
    Link, RaPort, Rule, RuleAgent, RuleInternal, RuleMixture, Switching,
};
use kappa_terms::primitives::PrintExpr;
use kappa_terms::raw_mixture::{self, RawMixture};
use ocaml_compat::format::Formatter;
use std::collections::{BTreeMap, BTreeSet};

/// `~warning:(pos:Loc.t -> (Format.formatter -> unit) -> unit)`.
pub type Warning<'a> = dyn FnMut(&Loc, &mut dyn FnMut(&mut Formatter)) + 'a;

/// `add_link_contact_map ?contact_map` partially applied.
pub type AddLink<'a> = dyn FnMut(usize, usize, usize, usize) -> KResult<()> + 'a;

/// The `(-1, -1)` of a link whose other end is not known yet.
const UNSET: usize = usize::MAX;

type OneEnd = (usize, usize, Option<i64>, Loc, Switching);
type LinksOne = Map<i64, OneEnd>;
type LinksTwo = Map<i64, (usize, usize, bool)>;
type Side = (LinksOne, LinksTwo);
type Both = (Side, Side);

fn empty_side() -> Side {
    (Map::empty(), Map::empty())
}

type RaWc = WithCounters<RuleAgent>;
type RawWc = WithCounters<raw_mixture::Agent>;

fn idx<T>(v: &mut [T], i: usize) -> KResult<&mut T> {
    v.get_mut(i).ok_or_else(KappaError::index_out_of_bounds)
}

fn raise_if_modification_agent(pos: &Loc, m: AgentMod) -> KResult<()> {
    match m {
        AgentMod::NoMod => Ok(()),
        AgentMod::Erase | AgentMod::Create => Err(KappaError::malformed("A modification is forbidden here.", pos)),
    }
}

fn build_l_type(
    sigs: &Signatures,
    pos: &Loc,
    dst_ty: &Annoted<String>,
    dst_p: &Annoted<String>,
    switch: Switching,
) -> KResult<RaPort> {
    let ty_id = sigs.num_of_agent(&dst_ty.0, &dst_ty.1)?;
    let p_id = sigs.id_of_site((&dst_ty.0, &dst_ty.1), (&dst_p.0, &dst_p.1))?;
    Ok(((Link::LnkType(p_id, ty_id), pos.clone()), switch))
}

/// `add_link_contact_map ?contact_map sty sp dty dp`.
pub fn add_link_contact_map(cm: Option<&mut ContactMap>, sty: usize, sp: usize, dty: usize, dp: usize) -> KResult<()> {
    let Some(cm) = cm else { return Ok(()) };
    LINK_ADDS.with(|c| c.set(c.get() + 1));
    let get = |cm: &ContactMap, a: usize, s: usize| {
        cm.get(a).and_then(|x| x.get(s)).cloned().ok_or_else(KappaError::index_out_of_bounds)
    };
    let (si, mut sl) = get(cm, sty, sp)?;
    let (di, mut dl) = get(cm, dty, dp)?;
    sl.insert((dty, dp));
    *idx(idx(cm, sty)?, sp)? = (si, sl);
    dl.insert((sty, sp));
    *idx(idx(cm, dty)?, dp)? = (di, dl);
    Ok(())
}

fn rule_induces_link_permutation(
    warning: &mut Warning,
    pos: &Loc,
    dst_ty: Option<usize>,
    sigs: &Signatures,
    sort: usize,
    site: usize,
) -> KResult<()> {
    let counters = sigs.is_counter_agent(sort) || dst_ty.is_some_and(|s| sigs.is_counter_agent(s));
    if !counters {
        let site_name = sigs.site_of_id(sort, site)?.to_string();
        let agent = sigs.agent_of_num(sort)?.to_string();
        warning(pos, &mut |f| {
            f.print_string(format!("rule induces a link permutation on site '{site_name}' of agent '{agent}'"))
        });
    }
    Ok(())
}

fn site_should_made_be_free(i: i64, sigs: &Signatures, ag_ty: usize, p_id: usize, pos: &Loc) -> KappaError {
    let site = match sigs.site_of_id(ag_ty, p_id) {
        Ok(s) => s.to_string(),
        Err(e) => return e,
    };
    match sigs.agent_of_num(ag_ty) {
        Ok(a) => raise_link_should_be_removed(i, a, &site, pos),
        Err(e) => e,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_link(
    warn_on_swap: Option<&mut Warning>,
    sigs: &Signatures,
    cm: Option<&mut ContactMap>,
    pos: &Loc,
    i: i64,
    ag_ty: usize,
    p_id: usize,
    switch: Switching,
    (one, two): Side,
) -> KResult<(RaPort, Side)> {
    if two.mem(&i) {
        return Err(KappaError::malformed(
            format!("This is the third occurence of link '{i}' in the same mixture."),
            pos,
        ));
    }
    match one.pop(&i) {
        (None, one2) => {
            let new_link = match switch {
                Switching::Linked(j) => Some(j),
                Switching::Freed | Switching::Erased | Switching::Maintained => None,
            };
            Ok((
                ((Link::LnkValue(i, (UNSET, UNSET)), pos.clone()), switch),
                (one2.add(i, (ag_ty, p_id, new_link, pos.clone(), switch)), two),
            ))
        }
        (Some((dst_ty, dst_p, dst_id, pos2, switch2)), one2) => {
            if sigs.allowed_link(ag_ty, p_id, dst_ty, dst_p)? {
                add_link_contact_map(cm, ag_ty, p_id, dst_ty, dst_p)?;
                let maintained = match switch {
                    Switching::Linked(j) => {
                        let link_swap = Some(j) != dst_id;
                        if link_swap {
                            if let Some(w) = warn_on_swap {
                                rule_induces_link_permutation(w, pos, Some(dst_ty), sigs, ag_ty, p_id)?;
                            }
                        }
                        !link_swap
                    }
                    Switching::Freed | Switching::Erased | Switching::Maintained => false,
                };
                match (switch, switch2) {
                    (Switching::Maintained, Switching::Maintained) => {}
                    (Switching::Maintained, _) => return Err(site_should_made_be_free(i, sigs, ag_ty, p_id, pos)),
                    (_, Switching::Maintained) => {
                        return Err(site_should_made_be_free(i, sigs, dst_ty, dst_p, &pos2))
                    }
                    _ => {}
                }
                Ok((
                    (
                        (Link::LnkValue(i, (dst_p, dst_ty)), pos.clone()),
                        if maintained { Switching::Maintained } else { switch },
                    ),
                    (one2, two.add(i, (ag_ty, p_id, maintained))),
                ))
            } else {
                let site = sigs.site_of_id(dst_ty, dst_p)?.to_string();
                let agent = sigs.agent_of_num(dst_ty)?;
                Err(KappaError::malformed(
                    format!("Forbidden link to a {site}.{agent} from signature declaration"),
                    pos,
                ))
            }
        }
    }
}

fn semi_link_warning(warning: &mut Warning, pos: &Loc, port_name: &str) {
    warning(pos, &mut |f| {
        f.print_string(format!("breaking a semi-link on site '{port_name}' will induce a side effect"))
    });
}

#[allow(clippy::too_many_arguments)]
fn annotate_dropped_agent(
    warning: &mut Warning,
    sv: SyntaxVersion,
    r_edit_style: bool,
    sigs: &Signatures,
    links_annot: Side,
    ag_ty: &Annoted<String>,
    ports_l: &[Port],
    counters: &[Counter],
) -> KResult<(RaWc, Side)> {
    let agent_name = ag_ty.0.as_str();
    let ag_id = sigs.num_of_agent(agent_name, &ag_ty.1)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ports: Vec<RaPort> = vec![((Link::LnkAny, Loc::dummy()), Switching::Erased); arity];
    let mut internals = Vec::with_capacity(arity);
    for i in 0..arity {
        internals.push(match sigs.default_internal_state(ag_id, i)? {
            None => RuleInternal::IAny,
            Some(_) => RuleInternal::IAnyErased,
        });
    }
    let mut lannot = links_annot;
    let mut pset = BTreeSet::new();
    for p in ports_l {
        let (pn, p_pos) = (&p.port_name.0, &p.port_name.1);
        let p_id = signature::num_of_site(Some(agent_name), pn, p_pos, sign)?;
        if signature::counter_of_site_id(p_id, sign)?.is_some() {
            return Err(raise_counter_misused(agent_name, pn, p_pos));
        }
        if !pset.insert(p_id) {
            return Err(raise_several_occurence_of_site(agent_name, pn, p_pos));
        }
        match (p.port_link_mod.as_deref(), p.port_link.as_slice()) {
            (None, _) => {}
            (Some(None), [(Link::LnkValue(_, ()), _)]) => {}
            (Some(_), _) => raise_if_modification(p_pos, &p.port_link_mod)?,
        }
        raise_if_modification(p_pos, &p.port_int_mod)?;
        match p.port_int.as_slice() {
            [] | [(None, _)] => {}
            [(Some(va), pos)] => {
                *idx(&mut internals, p_id)? =
                    RuleInternal::IValErased(signature::num_of_internal_state(p_id, va, pos, sign)?)
            }
            [_, (_, pos), ..] => return Err(raise_several_internal_states(pos)),
        }
        match p.port_link.as_slice() {
            [(Link::LnkAny, pos)] => *idx(&mut ports, p_id)? = ((Link::AnyFree, pos.clone()), Switching::Erased),
            [(Link::LnkSome, pos_link)] => {
                semi_link_warning(warning, p_pos, pn);
                *idx(&mut ports, p_id)? = ((Link::LnkSome, pos_link.clone()), Switching::Erased);
            }
            [(Link::LnkType(dst_p, dst_ty), pos_link)] => {
                semi_link_warning(warning, p_pos, pn);
                *idx(&mut ports, p_id)? = build_l_type(sigs, pos_link, dst_ty, dst_p, Switching::Erased)?;
            }
            [(Link::AnyFree, _)] | [] if sv == SyntaxVersion::V3 => {
                *idx(&mut ports, p_id)? = ((Link::LnkFree, Loc::dummy()), Switching::Erased)
            }
            [(Link::AnyFree, _)] | [] => *idx(&mut ports, p_id)? = ((Link::AnyFree, Loc::dummy()), Switching::Erased),
            [(Link::LnkFree, _)] => *idx(&mut ports, p_id)? = ((Link::LnkFree, Loc::dummy()), Switching::Erased),
            [(Link::LnkValue(i, ()), pos)] => {
                let w = if r_edit_style { None } else { Some(&mut *warning) };
                let (va, l2) = build_link(w, sigs, None, pos, *i, ag_id, p_id, Switching::Erased, lannot)?;
                lannot = l2;
                *idx(&mut ports, p_id)? = va;
            }
            [_, (_, pos), ..] => {
                return Err(KappaError::malformed("Several link state for a single site", pos));
            }
        }
    }
    let ra = RuleAgent {
        ra_type: ag_id,
        ra_erased: true,
        ra_syntax: Some((ports.clone(), internals.clone())),
        ra_ports: ports,
        ra_ints: internals,
    };
    Ok((cc::annotate_dropped_counters(sign, counters, ra, arity, agent_name)?, lannot))
}

#[allow(clippy::too_many_arguments)]
fn annotate_created_agent(
    warning: &mut Warning,
    sv: SyntaxVersion,
    r_edit_style: bool,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    rannot: Side,
    ag_ty: &Annoted<String>,
    ports_l: &[Port],
) -> KResult<(Side, raw_mixture::Agent)> {
    let agent_name = ag_ty.0.as_str();
    let ag_id = sigs.num_of_agent(agent_name, &ag_ty.1)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ports = vec![raw_mixture::Link::Free; arity];
    let mut internals = Vec::with_capacity(arity);
    for i in 0..arity {
        internals.push(sigs.default_internal_state(ag_id, i)?);
    }
    let mut rannot = rannot;
    let mut pset = BTreeSet::new();
    for p in ports_l {
        let (pn, p_pos) = (&p.port_name.0, &p.port_name.1);
        let p_id = signature::num_of_site(Some(agent_name), pn, p_pos, sign)?;
        if signature::counter_of_site_id(p_id, sign)?.is_some() {
            return Err(raise_counter_misused(agent_name, pn, p_pos));
        }
        if !pset.insert(p_id) {
            return Err(raise_several_occurence_of_site(agent_name, pn, p_pos));
        }
        raise_if_modification(p_pos, &p.port_link_mod)?;
        raise_if_modification(p_pos, &p.port_int_mod)?;
        match p.port_int.as_slice() {
            [] => {}
            [(None, _)] => return Err(raise_not_enough_specified("internal", "left", agent_name, pn, p_pos)),
            [(Some(va), pos)] => {
                *idx(&mut internals, p_id)? = Some(signature::num_of_internal_state(p_id, va, pos, sign)?)
            }
            [_, (_, pos), ..] => return Err(raise_several_internal_states(pos)),
        }
        match p.port_link.as_slice() {
            [(Link::LnkAny, _)] | [(Link::LnkSome, _)] | [(Link::LnkType(..), _)] | [_, _, ..] => {
                return Err(raise_not_enough_specified("linking", "left", agent_name, pn, p_pos))
            }
            [(Link::AnyFree, _)] if sv == SyntaxVersion::V4 => {
                return Err(raise_not_enough_specified("linking", "left", agent_name, pn, p_pos))
            }
            [(Link::LnkValue(i, ()), pos)] => {
                *idx(&mut ports, p_id)? = raw_mixture::Link::Val(*i);
                let w = if r_edit_style { None } else { Some(&mut *warning) };
                let (_, r2) = build_link(w, sigs, cm.as_deref_mut(), pos, *i, ag_id, p_id, Switching::Freed, rannot)?;
                rannot = r2;
            }
            [(Link::AnyFree | Link::LnkFree, _)] | [] => {}
        }
    }
    Ok((rannot, raw_mixture::Agent { a_type: ag_id, a_ports: ports, a_ints: internals }))
}

#[allow(clippy::too_many_arguments)]
fn translate_modification(
    warning: &mut Warning,
    sigs: &Signatures,
    cm: Option<&mut ContactMap>,
    ag_id: usize,
    p_id: usize,
    warn_info: Option<(&str, &Loc)>,
    links: Both,
    x: Option<&Option<Annoted<i64>>>,
) -> KResult<(Switching, Both)> {
    match x {
        None => Ok((Switching::Maintained, links)),
        Some(x) => {
            if let Some((site_name, pos)) = warn_info {
                semi_link_warning(warning, pos, site_name);
            }
            match x {
                None => Ok((Switching::Freed, links)),
                Some((j, pos_j)) => {
                    let (lhs, rhs) = links;
                    let (_, rhs2) = build_link(None, sigs, cm, pos_j, *j, ag_id, p_id, Switching::Freed, rhs)?;
                    Ok((Switching::Linked(*j), (lhs, rhs2)))
                }
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn annotate_edit_agent(
    warning: &mut Warning,
    sv: SyntaxVersion,
    is_rule: bool,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    ag_ty: &Annoted<String>,
    links_annot: Both,
    ports_l: &[Port],
    counters: &[Counter],
) -> KResult<(RaWc, Both)> {
    let agent_name = ag_ty.0.as_str();
    let ag_id = sigs.num_of_agent(agent_name, &ag_ty.1)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ports: Vec<RaPort> = vec![((Link::LnkAny, Loc::dummy()), Switching::Maintained); arity];
    let mut internals = vec![RuleInternal::IAny; arity];
    let mut links = links_annot;
    let mut pset = BTreeSet::new();
    for p in ports_l {
        let (pn, p_pos) = (&p.port_name.0, &p.port_name.1);
        let p_id = signature::num_of_site(Some(agent_name), pn, p_pos, sign)?;
        if signature::counter_of_site_id(p_id, sign)?.is_some() {
            return Err(raise_counter_misused(agent_name, pn, p_pos));
        }
        if !pset.insert(p_id) {
            return Err(raise_several_occurence_of_site(agent_name, pn, p_pos));
        }
        let lm = p.port_link_mod.as_deref();
        links = match p.port_link.as_slice() {
            [(Link::LnkSome, pos)] => {
                let (m, l2) =
                    translate_modification(warning, sigs, cm.as_deref_mut(), ag_id, p_id, Some((pn, pos)), links, lm)?;
                *idx(&mut ports, p_id)? = ((Link::LnkSome, pos.clone()), m);
                l2
            }
            [(Link::LnkAny, pos)] => {
                let (m, l2) =
                    translate_modification(warning, sigs, cm.as_deref_mut(), ag_id, p_id, Some((pn, pos)), links, lm)?;
                *idx(&mut ports, p_id)? = ((Link::AnyFree, pos.clone()), m);
                l2
            }
            [] | [(Link::AnyFree, _)] if sv == SyntaxVersion::V3 => {
                let (m, l2) = translate_modification(warning, sigs, cm.as_deref_mut(), ag_id, p_id, None, links, lm)?;
                *idx(&mut ports, p_id)? = ((Link::LnkFree, Loc::dummy()), m);
                l2
            }
            [] if lm.is_none() => links,
            [(Link::AnyFree, _)] | [] => {
                return Err(raise_not_enough_specified("linking", "left", agent_name, pn, p_pos));
            }
            [(Link::LnkFree, _)] => {
                let (m, l2) = translate_modification(warning, sigs, cm.as_deref_mut(), ag_id, p_id, None, links, lm)?;
                *idx(&mut ports, p_id)? = ((Link::LnkFree, Loc::dummy()), m);
                l2
            }
            [(Link::LnkType(dst_p, dst_ty), pos)] => {
                let (m, l2) =
                    translate_modification(warning, sigs, cm.as_deref_mut(), ag_id, p_id, Some((pn, pos)), links, lm)?;
                *idx(&mut ports, p_id)? = build_l_type(sigs, pos, dst_ty, dst_p, m)?;
                l2
            }
            [(Link::LnkValue(i, ()), pos)] => {
                let (m, (lhs, rhs)) =
                    translate_modification(warning, sigs, cm.as_deref_mut(), ag_id, p_id, None, links, lm)?;
                let cm2 = if is_rule { None } else { cm.as_deref_mut() };
                let (va, lhs2) = build_link(None, sigs, cm2, pos, *i, ag_id, p_id, m, lhs)?;
                *idx(&mut ports, p_id)? = va;
                (lhs2, rhs)
            }
            [_, (_, pos), ..] => return Err(KappaError::malformed("Several link state for a single site", pos)),
        };
        match (p.port_int.as_slice(), p.port_int_mod.as_deref()) {
            ([(None, _)] | [], None) => {}
            ([(Some(va), pos)], Some(va2)) => {
                // right to left
                let b = signature::num_of_internal_state(p_id, &va2.0, &va2.1, sign)?;
                let a = signature::num_of_internal_state(p_id, va, pos, sign)?;
                *idx(&mut internals, p_id)? = RuleInternal::IValChanged(a, b);
            }
            ([], Some(va)) => {
                let pos = &va.1;
                if sv == SyntaxVersion::V3 {
                    warning(pos, &mut |f| {
                        f.print_string(format!(
                            "internal state of site '{pn}' of agent '{agent_name}' is modified although it is left unpecified in the left hand side"
                        ))
                    });
                } else {
                    return Err(KappaError::malformed("Modified internal state must appear on the left", pos));
                }
                *idx(&mut internals, p_id)? =
                    RuleInternal::IAnyChanged(signature::num_of_internal_state(p_id, &va.0, &va.1, sign)?);
            }
            ([(None, _)], Some(va)) => {
                *idx(&mut internals, p_id)? =
                    RuleInternal::IAnyChanged(signature::num_of_internal_state(p_id, &va.0, &va.1, sign)?);
            }
            ([(Some(va), pos)], None) => {
                let i_id = signature::num_of_internal_state(p_id, va, pos, sign)?;
                *idx(&mut internals, p_id)? = RuleInternal::IValChanged(i_id, i_id);
            }
            ([_, (_, pos), ..], _) => return Err(raise_several_internal_states(pos)),
        }
    }
    let ra = RuleAgent {
        ra_type: ag_id,
        ra_erased: false,
        ra_syntax: Some((ports.clone(), internals.clone())),
        ra_ports: ports,
        ra_ints: internals,
    };
    let mut add = |a, b, c, d| add_link_contact_map(cm.as_deref_mut(), a, b, c, d);
    Ok((cc::annotate_edit_counters(sigs, ag_ty, counters, ra, &mut add)?, links))
}

#[allow(clippy::too_many_arguments)]
fn annotate_agent_with_diff(
    warning: &mut Warning,
    sv: SyntaxVersion,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    ag_ty: &Annoted<String>,
    links_annot: Both,
    lp: &[Port],
    rp: &[Port],
    lc: &[Counter],
    rc: &[Counter],
) -> KResult<(RaWc, Both)> {
    let agent_name = ag_ty.0.as_str();
    let ag_id = sigs.num_of_agent(agent_name, &ag_ty.1)?;
    let sign = sigs.get(ag_id)?;
    let arity = sigs.arity(ag_id)?;
    let mut ports: Vec<RaPort> = vec![((Link::LnkAny, Loc::dummy()), Switching::Maintained); arity];
    let mut internals = vec![RuleInternal::IAny; arity];
    let v3 = sv == SyntaxVersion::V3;

    let register_port_modif = |warning: &mut Warning,
                                   cm: Option<&mut ContactMap>,
                                   ports: &mut Vec<RaPort>,
                                   p_id: usize,
                                   lnk1: &[Annoted<PortLink>],
                                   p2: &Port,
                                   (lhs, rhs): Both|
     -> KResult<Both> {
        raise_if_modification(&p2.port_name.1, &p2.port_link_mod)?;
        let (na, npos) = (&p2.port_name.0, &p2.port_name.1);
        let set = |ports: &mut Vec<RaPort>, v: RaPort| -> KResult<()> {
            *idx(ports, p_id)? = v;
            Ok(())
        };
        let dummy = Loc::dummy;
        use Link::*;
        match (lnk1, p2.port_link.as_slice()) {
            ([(LnkAny, pos)], [(LnkAny, _)]) => set(ports, ((AnyFree, pos.clone()), Switching::Maintained))?,
            ([(LnkSome, pos)], [(LnkSome, _)]) => set(ports, ((LnkSome, pos.clone()), Switching::Maintained))?,
            ([(LnkType(dst_p, dst_ty), pos)], [(LnkType(dst_p2, dst_ty2), _)])
                if dst_p.0 == dst_p2.0 && dst_ty.0 == dst_ty2.0 =>
            {
                set(ports, build_l_type(sigs, pos, dst_ty, dst_p, Switching::Maintained)?)?
            }
            (_, [(LnkAny, _)] | [(LnkSome, _)] | [(LnkType(..), _)]) => {
                return Err(raise_not_enough_specified("linking", "right", agent_name, na, npos))
            }
            ([(LnkAny, pos)], []) if v3 => set(ports, ((LnkAny, pos.clone()), Switching::Freed))?,
            ([(LnkAny, pos)], [(LnkFree | AnyFree, _)]) => set(ports, ((LnkAny, pos.clone()), Switching::Freed))?,
            ([(LnkSome, pos_link)], [(LnkFree | AnyFree, _)]) => {
                semi_link_warning(warning, npos, na);
                set(ports, ((LnkSome, pos_link.clone()), Switching::Freed))?
            }
            ([(LnkType(dst_p, dst_ty), pos_link)], [(LnkFree | AnyFree, _)]) => {
                semi_link_warning(warning, npos, na);
                set(ports, build_l_type(sigs, pos_link, dst_ty, dst_p, Switching::Freed)?)?
            }
            ([(LnkSome, pos_link)], []) if v3 => {
                semi_link_warning(warning, npos, na);
                set(ports, ((LnkSome, pos_link.clone()), Switching::Freed))?
            }
            ([(LnkType(dst_p, dst_ty), pos_link)], []) if v3 => {
                semi_link_warning(warning, npos, na);
                set(ports, build_l_type(sigs, pos_link, dst_ty, dst_p, Switching::Freed)?)?
            }
            ([(LnkFree | AnyFree, _)] | [], [(LnkFree | AnyFree, _)] | []) if v3 => {
                set(ports, ((LnkFree, dummy()), Switching::Maintained))?
            }
            ([(LnkFree | AnyFree, _)], [(LnkFree | AnyFree, _)]) => {
                set(ports, ((LnkFree, dummy()), Switching::Maintained))?
            }
            ([], []) => set(ports, ((LnkAny, dummy()), Switching::Maintained))?,
            ([(LnkValue(i, ()), pos)], [(LnkFree | AnyFree, _)]) => {
                let (va, lhs2) = build_link(Some(warning), sigs, None, pos, *i, ag_id, p_id, Switching::Freed, lhs)?;
                set(ports, va)?;
                return Ok((lhs2, rhs));
            }
            ([(LnkValue(i, ()), pos)], []) if v3 => {
                let (va, lhs2) = build_link(Some(warning), sigs, None, pos, *i, ag_id, p_id, Switching::Freed, lhs)?;
                set(ports, va)?;
                return Ok((lhs2, rhs));
            }
            ([(LnkAny, pos_link)], [(LnkValue(i, ()), pos)]) => {
                set(ports, ((LnkAny, pos_link.clone()), Switching::Linked(*i)))?;
                let (_, rhs2) = build_link(Some(warning), sigs, cm, pos, *i, ag_id, p_id, Switching::Freed, rhs)?;
                return Ok((lhs, rhs2));
            }
            ([(LnkSome, pos_link)], [(LnkValue(i, ()), pos2)]) => {
                semi_link_warning(warning, npos, na);
                set(ports, ((LnkSome, pos_link.clone()), Switching::Linked(*i)))?;
                let (_, rhs2) = build_link(Some(warning), sigs, cm, pos2, *i, ag_id, p_id, Switching::Freed, rhs)?;
                return Ok((lhs, rhs2));
            }
            ([(LnkType(dst_p, dst_ty), pos_link)], [(LnkValue(i, ()), pos2)]) => {
                semi_link_warning(warning, npos, na);
                set(ports, build_l_type(sigs, pos_link, dst_ty, dst_p, Switching::Linked(*i))?)?;
                let (_, rhs2) = build_link(Some(warning), sigs, cm, pos2, *i, ag_id, p_id, Switching::Freed, rhs)?;
                return Ok((lhs, rhs2));
            }
            ([(LnkFree | AnyFree, _)], [(LnkValue(i, ()), pos)]) => {
                set(ports, ((LnkFree, dummy()), Switching::Linked(*i)))?;
                let (_, rhs2) = build_link(Some(warning), sigs, cm, pos, *i, ag_id, p_id, Switching::Freed, rhs)?;
                return Ok((lhs, rhs2));
            }
            ([], [(LnkValue(i, ()), pos)]) if v3 => {
                set(ports, ((LnkFree, dummy()), Switching::Linked(*i)))?;
                let (_, rhs2) = build_link(Some(warning), sigs, cm, pos, *i, ag_id, p_id, Switching::Freed, rhs)?;
                return Ok((lhs, rhs2));
            }
            ([(LnkValue(i, ()), pos_i)], [(LnkValue(j, ()), pos_j)]) => {
                let (va, lhs2) =
                    build_link(Some(&mut *warning), sigs, None, pos_i, *i, ag_id, p_id, Switching::Linked(*j), lhs)?;
                let (_, rhs2) = build_link(Some(warning), sigs, cm, pos_j, *j, ag_id, p_id, Switching::Freed, rhs)?;
                set(ports, va)?;
                return Ok((lhs2, rhs2));
            }
            ([_], []) => return Err(raise_not_enough_specified("linking", "right", agent_name, na, npos)),
            ([], [(AnyFree | LnkFree | LnkValue(..), _)]) => {
                return Err(raise_not_enough_specified("linking", "left", agent_name, na, npos))
            }
            ([_, (_, pos), ..], _) | (_, [_, (_, pos), ..]) => {
                return Err(KappaError::malformed("Several link state for a single site", pos))
            }
        }
        Ok((lhs, rhs))
    };

    let register_internal_modif = |warning: &mut Warning,
                                   internals: &mut Vec<RuleInternal>,
                                   p_id: usize,
                                   int1: &[Annoted<Option<String>>],
                                   p2: &Port|
     -> KResult<()> {
        raise_if_modification(&p2.port_name.1, &p2.port_int_mod)?;
        let (na, npos) = (&p2.port_name.0, &p2.port_name.1);
        match (int1, p2.port_int.as_slice()) {
            ([], []) | ([(None, _)], [(None, _)]) => {}
            ([(Some(va), pos)], [(Some(va2), pos2)]) => {
                let b = signature::num_of_internal_state(p_id, va2, pos2, sign)?;
                let a = signature::num_of_internal_state(p_id, va, pos, sign)?;
                *idx(internals, p_id)? = RuleInternal::IValChanged(a, b);
            }
            ([], [(Some(va), vapos)]) if v3 => {
                warning(npos, &mut |f| {
                    f.print_string(format!(
                        "internal state of site '{na}' of agent '{agent_name}' is modified although it is left unpecified in the left hand side"
                    ))
                });
                *idx(internals, p_id)? =
                    RuleInternal::IAnyChanged(signature::num_of_internal_state(p_id, va, vapos, sign)?);
            }
            ([(None, _)], [(Some(va), vapos)]) => {
                *idx(internals, p_id)? =
                    RuleInternal::IAnyChanged(signature::num_of_internal_state(p_id, va, vapos, sign)?);
            }
            ([], [_]) => return Err(raise_not_enough_specified("internal", "left", agent_name, na, npos)),
            ([_], [(None, _)] | []) => {
                return Err(raise_not_enough_specified("internal", "right", agent_name, na, npos))
            }
            ([_, (_, pos), ..], _) | (_, [_, (_, pos), ..]) => return Err(raise_several_internal_states(pos)),
        }
        Ok(())
    };

    let mut rp_rest: Vec<Port> = rp.to_vec();
    let mut annoted = links_annot;
    let mut pset = BTreeSet::new();
    for p in lp {
        let (pn, p_pos) = (&p.port_name.0, &p.port_name.1);
        let p_id = signature::num_of_site(Some(agent_name), pn, p_pos, sign)?;
        if !pset.insert(p_id) {
            return Err(raise_several_occurence_of_site(agent_name, pn, p_pos));
        }
        raise_if_modification(p_pos, &p.port_link_mod)?;
        raise_if_modification(p_pos, &p.port_int_mod)?;
        // find_in_r
        let (hit, rest): (Vec<Port>, Vec<Port>) = rp_rest.into_iter().partition(|q| q.port_name.0 == *pn);
        let p2 = match hit.as_slice() {
            [p2] => p2.clone(),
            [] => return Err(raise_not_enough_specified("linking", "right", agent_name, pn, p_pos)),
            _ => return Err(raise_several_occurence_of_site(agent_name, pn, p_pos)),
        };
        rp_rest = rest;
        annoted = register_port_modif(warning, cm.as_deref_mut(), &mut ports, p_id, &p.port_link, &p2, annoted)?;
        register_internal_modif(warning, &mut internals, p_id, &p.port_int, &p2)?;
    }
    for p in &rp_rest {
        let p_id = signature::num_of_site(Some(agent_name), &p.port_name.0, &p.port_name.1, sign)?;
        register_internal_modif(warning, &mut internals, p_id, &[], p)?;
        annoted = register_port_modif(
            warning,
            cm.as_deref_mut(),
            &mut ports,
            p_id,
            &[(Link::LnkAny, Loc::dummy())],
            p,
            annoted,
        )?;
    }
    let ra = RuleAgent {
        ra_type: ag_id,
        ra_erased: false,
        ra_syntax: Some((ports.clone(), internals.clone())),
        ra_ports: ports,
        ra_ints: internals,
    };
    let mut add = |a, b, c, d| add_link_contact_map(cm.as_deref_mut(), a, b, c, d);
    Ok((cc::annotate_counters_with_diff(sigs, ag_ty, lc, rc, ra, &mut add)?, annoted))
}

/// `refer_links_annot ?warning sigs links_annot mix` where `mix` is the
/// OCaml list in *reverse* push order: iterate `pushed` backwards.
fn refer_links_annot(
    mut warning: Option<&mut Warning>,
    sigs: &Signatures,
    links_annot: &LinksTwo,
    pushed: &mut [RaWc],
) -> KResult<()> {
    for ra_ in pushed.iter_mut().rev() {
        let ra = &mut ra_.agent;
        for i in 0..ra.ra_ports.len() {
            let ((l, pos), mods) = &ra.ra_ports[i];
            let (Link::LnkValue(j, (UNSET, UNSET)), mods) = (l, *mods) else { continue };
            let j = *j;
            let pos = pos.clone();
            if let Some((dst_ty, dst_p, maintained)) = links_annot.find_option(&j).cloned() {
                let mods2 = if maintained { Switching::Maintained } else { mods };
                if let Switching::Linked(_) = mods2 {
                    if let Some(w) = warning.as_deref_mut() {
                        rule_induces_link_permutation(w, &pos, Some(dst_ty), sigs, ra.ra_type, i)?;
                    }
                }
                ra.ra_ports[i] = ((Link::LnkValue(j, (dst_p, dst_ty)), pos), mods2);
            }
        }
    }
    Ok(())
}

/// `separate_simple_ports_from_counters`: ports in order, counters reversed.
fn separate(ls: &[Site<Counter>]) -> (Vec<Port>, Vec<Counter>) {
    let ports = ls
        .iter()
        .filter_map(|s| match s {
            Site::Port(p) => Some(p.clone()),
            Site::Counter(_) => None,
        })
        .collect();
    let counters = ls
        .iter()
        .rev()
        .filter_map(|s| match s {
            Site::Counter(c) => Some((**c).clone()),
            Site::Port(_) => None,
        })
        .collect();
    (ports, counters)
}

fn final_rule_sanity(warning: Option<&mut Warning>, sigs: &Signatures, links: &Both, pushed: &mut [RaWc]) -> KResult<()> {
    let ((lhs_one, lhs_two), (rhs_one, _)) = links;
    if let Some((i, (_, _, _, pos, _))) = lhs_one.root() {
        return Err(raise_link_only_one_occurence(*i, pos));
    }
    refer_links_annot(warning, sigs, lhs_two, pushed)?;
    if let Some((i, (_, _, _, pos, _))) = rhs_one.root() {
        return Err(raise_link_only_one_occurence(*i, pos));
    }
    Ok(())
}

type Annotated = (Vec<RaWc>, Vec<RawWc>);

fn annotate_lhs_with_diff_v3(
    warning: &mut Warning,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    lhs: &Mixture,
    rhs: &Mixture,
) -> KResult<Annotated> {
    let sv = SyntaxVersion::V3;
    let lhs: Vec<&ParametricAgent<Counter>> = lhs.iter().flatten().collect();
    let rhs: Vec<&ParametricAgent<Counter>> = rhs.iter().flatten().collect();
    let mut links: Both = (empty_side(), empty_side());
    let mut acc: Vec<RaWc> = Vec::new();
    let (mut l, mut r) = (lhs.as_slice(), rhs.as_slice());
    loop {
        if let [ParametricAgent::Absent(pos), ..] = l {
            return Err(KappaError::malformed("Absent agent are KaSim > 3 syntax", pos));
        }
        if let [ParametricAgent::Absent(pos), ..] = r {
            return Err(KappaError::malformed("Absent agent are KaSim > 3 syntax", pos));
        }
        if let (
            [ParametricAgent::Present(ag_ty, lag_s, lmod), lt @ ..],
            [ParametricAgent::Present((rname, rpos), rag_s, rmod), rt @ ..],
        ) = (l, r)
        {
            if ag_ty.0 == *rname && no_more_site_on_right(true, lag_s, rag_s)? {
                raise_if_modification_agent(&ag_ty.1, *lmod)?;
                raise_if_modification_agent(rpos, *rmod)?;
                let (lag_p, lag_c) = separate(lag_s);
                let (rag_p, rag_c) = separate(rag_s);
                let (ra, links2) = annotate_agent_with_diff(
                    warning,
                    sv,
                    sigs,
                    cm.as_deref_mut(),
                    ag_ty,
                    links,
                    &lag_p,
                    &rag_p,
                    &lag_c,
                    &rag_c,
                )?;
                links = links2;
                acc.push(ra);
                l = lt;
                r = rt;
                continue;
            }
        }
        break;
    }
    let (erased, added) = (l, r);
    if !added.is_empty() {
        for a in erased {
            if let ParametricAgent::Present((lag, pos), lag_p, _) = a {
                let mut found = false;
                for b in added {
                    if let ParametricAgent::Present((rag, _), rag_p, _) = b {
                        if lag == rag && no_more_site_on_right(false, lag_p, rag_p)? {
                            found = true;
                            break;
                        }
                    }
                }
                if found {
                    warning(pos, &mut |f| {
                        f.print_string(format!("Rule induced deletion AND creation of the agent {lag}"))
                    });
                }
            }
        }
    }
    let (llinks0, rlinks0) = links;
    let mut llinks = llinks0;
    for a in erased {
        match a {
            ParametricAgent::Absent(pos) => {
                return Err(KappaError::malformed("Absent agent are KaSim > 3 syntax", pos))
            }
            ParametricAgent::Present(agent_name, sites, modif) => {
                raise_if_modification_agent(&agent_name.1, *modif)?;
                let (sp, cl) = separate(sites);
                let (ra, l2) = annotate_dropped_agent(warning, sv, false, sigs, llinks, agent_name, &sp, &cl)?;
                llinks = l2;
                acc.push(ra);
            }
        }
    }
    let mut cmix: Vec<RawWc> = Vec::new();
    let mut rlinks = rlinks0;
    for a in added {
        match a {
            ParametricAgent::Absent(pos) => {
                return Err(KappaError::malformed("Absent agent are KaSim > 3 syntax", pos))
            }
            ParametricAgent::Present(agent_name, sites, modif) => {
                raise_if_modification_agent(&agent_name.1, *modif)?;
                let (sp, cl) = separate(sites);
                let (r2, x) = annotate_created_agent(warning, sv, false, sigs, cm.as_deref_mut(), rlinks, agent_name, &sp)?;
                rlinks = r2;
                let mut add = |a, b, c, d| add_link_contact_map(cm.as_deref_mut(), a, b, c, d);
                cmix.push(cc::annotate_created_counters(sigs, agent_name, &cl, &mut add, x)?);
            }
        }
    }
    let links = (llinks, rlinks);
    final_rule_sanity(Some(warning), sigs, &links, &mut acc)?;
    Ok((acc, cmix))
}

fn agent_pos(a: &ParametricAgent<Counter>) -> &Loc {
    match a {
        ParametricAgent::Present((_, pos), _, _) | ParametricAgent::Absent(pos) => pos,
    }
}

fn annotate_lhs_with_diff_v4(
    warning: &mut Warning,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    lhs: &Mixture,
    rhs: &Mixture,
) -> KResult<Annotated> {
    let sv = SyntaxVersion::V4;
    let mismatch = |pos: &Loc| KappaError::malformed("Left hand side/right hand side agent mismatch", pos);
    let mut links: Both = (empty_side(), empty_side());
    let (mut mix, mut cmix): (Vec<RaWc>, Vec<RawWc>) = (Vec::new(), Vec::new());
    let mut li = 0;
    loop {
        match (lhs.get(li), rhs.get(li)) {
            (None, None) => break,
            (Some(hl), Some(hr)) => {
                let (mut l, mut r) = (hl.as_slice(), hr.as_slice());
                loop {
                    match (l, r) {
                        ([], []) => break,
                        ([ParametricAgent::Absent(_), lt @ ..], [ParametricAgent::Absent(_), rt @ ..]) => {
                            l = lt;
                            r = rt;
                        }
                        ([ParametricAgent::Present(agent_type, sites, lmod), lt @ ..], [ParametricAgent::Absent(_), rt @ ..]) => {
                            raise_if_modification_agent(&agent_type.1, *lmod)?;
                            let (sp, cl) = separate(sites);
                            let (ll, rl) = links;
                            let (ra, l2) = annotate_dropped_agent(warning, sv, false, sigs, ll, agent_type, &sp, &cl)?;
                            links = (l2, rl);
                            mix.push(ra);
                            l = lt;
                            r = rt;
                        }
                        ([ParametricAgent::Absent(_), lt @ ..], [ParametricAgent::Present(agent_type, sites, rmod), rt @ ..]) => {
                            raise_if_modification_agent(&agent_type.1, *rmod)?;
                            let (sp, cl) = separate(sites);
                            let (ll, rl) = links;
                            let (r2, x) =
                                annotate_created_agent(warning, sv, false, sigs, cm.as_deref_mut(), rl, agent_type, &sp)?;
                            let mut add = |a, b, c, d| add_link_contact_map(cm.as_deref_mut(), a, b, c, d);
                            let x2 = cc::annotate_created_counters(sigs, agent_type, &cl, &mut add, x)?;
                            links = (ll, r2);
                            cmix.push(x2);
                            l = lt;
                            r = rt;
                        }
                        (
                            [ParametricAgent::Present(ag_ty, lag_s, lmod), lt @ ..],
                            [ParametricAgent::Present((rname, rpos), rag_s, rmod), rt @ ..],
                        ) => {
                            if ag_ty.0 == *rname && no_more_site_on_right(true, lag_s, rag_s)? {
                                raise_if_modification_agent(&ag_ty.1, *lmod)?;
                                raise_if_modification_agent(rpos, *rmod)?;
                                let (lag_p, lag_c) = separate(lag_s);
                                let (rag_p, rag_c) = separate(rag_s);
                                let (ra, l2) = annotate_agent_with_diff(
                                    warning,
                                    sv,
                                    sigs,
                                    cm.as_deref_mut(),
                                    ag_ty,
                                    links,
                                    &lag_p,
                                    &rag_p,
                                    &lag_c,
                                    &rag_c,
                                )?;
                                links = l2;
                                mix.push(ra);
                                l = lt;
                                r = rt;
                            } else {
                                return Err(mismatch(rpos));
                            }
                        }
                        ([x, ..], []) | ([], [x, ..]) => return Err(mismatch(agent_pos(x))),
                    }
                }
            }
            (Some(hl), None) => match hl.first() {
                Some(x) => return Err(mismatch(agent_pos(x))),
                None => {
                    return Err(KappaError::internal("Invariant violation in annotate_lhs_with...", &Loc::dummy()))
                }
            },
            (None, Some(hr)) => match hr.first() {
                Some(x) => return Err(mismatch(agent_pos(x))),
                None => {
                    return Err(KappaError::internal("Invariant violation in annotate_lhs_with...", &Loc::dummy()))
                }
            },
        }
        li += 1;
    }
    final_rule_sanity(Some(warning), sigs, &links, &mut mix)?;
    Ok((mix, cmix))
}

fn annotate_lhs_with_diff(
    warning: &mut Warning,
    sv: SyntaxVersion,
    sigs: &Signatures,
    cm: Option<&mut ContactMap>,
    lhs: &Mixture,
    rhs: &Mixture,
) -> KResult<Annotated> {
    match sv {
        SyntaxVersion::V3 => annotate_lhs_with_diff_v3(warning, sigs, cm, lhs, rhs),
        SyntaxVersion::V4 => annotate_lhs_with_diff_v4(warning, sigs, cm, lhs, rhs),
    }
}

fn annotate_edit_mixture(
    warning: &mut Warning,
    sv: SyntaxVersion,
    is_rule: bool,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    m: &Mixture,
) -> KResult<Annotated> {
    let mut links: Both = (empty_side(), empty_side());
    let (mut mix, mut news): (Vec<RaWc>, Vec<RawWc>) = (Vec::new(), Vec::new());
    for a in m.iter().flatten() {
        let ParametricAgent::Present(agent_type, sites, modif) = a else { continue };
        let (sp, cl) = separate(sites);
        match modif {
            AgentMod::NoMod => {
                let (ra, l2) =
                    annotate_edit_agent(warning, sv, is_rule, sigs, cm.as_deref_mut(), agent_type, links, &sp, &cl)?;
                links = l2;
                mix.push(ra);
            }
            AgentMod::Create => {
                let (ll, rl) = links;
                let (r2, x) = annotate_created_agent(warning, sv, true, sigs, cm.as_deref_mut(), rl, agent_type, &sp)?;
                let mut add = |a, b, c, d| add_link_contact_map(cm.as_deref_mut(), a, b, c, d);
                let x2 = cc::annotate_created_counters(sigs, agent_type, &cl, &mut add, x)?;
                links = (ll, r2);
                news.push(x2);
            }
            AgentMod::Erase => {
                let (ll, rl) = links;
                let (ra, l2) = annotate_dropped_agent(warning, sv, true, sigs, ll, agent_type, &sp, &cl)?;
                links = (l2, rl);
                mix.push(ra);
            }
        }
    }
    final_rule_sanity(None, sigs, &links, &mut mix)?;
    Ok((mix, news))
}

fn annotate_created_mixture(
    warning: &mut Warning,
    sv: SyntaxVersion,
    sigs: &Signatures,
    mut cm: Option<&mut ContactMap>,
    m: &Mixture,
) -> KResult<Vec<RawWc>> {
    let mut rannot = empty_side();
    let mut news = Vec::new();
    for a in m.iter().flatten() {
        match a {
            ParametricAgent::Absent(pos) => {
                return Err(KappaError::malformed("Absent agent cannot occurs in created mixtures", pos))
            }
            ParametricAgent::Present(agent_type, sites, _) => {
                let (sp, cl) = separate(sites);
                let (r2, x) = annotate_created_agent(warning, sv, true, sigs, cm.as_deref_mut(), rannot, agent_type, &sp)?;
                rannot = r2;
                let mut add = |a, b, c, d| add_link_contact_map(cm.as_deref_mut(), a, b, c, d);
                news.push(cc::annotate_created_counters(sigs, agent_type, &cl, &mut add, x)?);
            }
        }
    }
    if let Some((i, (_, _, _, pos, _))) = rannot.0.root() {
        return Err(raise_link_only_one_occurence(*i, pos));
    }
    Ok(news)
}

fn give_rule_label(
    bidirectional: bool,
    (id, set): (i64, BTreeSet<String>),
    r: &AstRule,
    label: &Option<Annoted<String>>,
) -> KResult<((i64, BTreeSet<String>), String)> {
    match label {
        None => {
            let mut f = Formatter::new();
            f.print_string(format!("r{id}: "));
            print_ast_rule(&mut f, r);
            f.print_flush();
            let s = ocaml_compat::ostr::of_bytes(&f.take_buffer());
            Ok(((id + 1, set), s))
        }
        Some((lab, pos)) => {
            let mut set = set;
            if !set.insert(lab.clone()) {
                return Err(KappaError::malformed(format!("A rule named '{lab}' already exists."), pos));
            }
            if bidirectional {
                let fl = flip_label(lab);
                if !set.insert(fl.clone()) {
                    return Err(KappaError::malformed(format!("A rule named '{fl}' already exists."), pos));
                }
            }
            Ok(((id, set), lab.clone()))
        }
    }
}

/// The read-only part of the compilation environment.
struct Env<'a> {
    sv: SyntaxVersion,
    sigs: &'a Signatures,
    ci: &'a CountersInfo,
    tok: &'a BTreeMap<String, usize>,
    algs: &'a BTreeMap<String, usize>,
}

fn mixture_of_ast(warning: &mut Warning, env: &Env, pos: &Loc, mix: &Mixture) -> KResult<RuleMixture> {
    let (r, c) = annotate_edit_mixture(warning, env.sv, false, env.sigs, None, mix)?;
    if !c.is_empty() {
        return Err(KappaError::internal("A mixture cannot create agents", pos));
    }
    Ok(cc::compile_counter_in_rule(env.sigs, env.ci, r, Vec::new())?.0)
}

fn raw_mixture_of_ast(warning: &mut Warning, env: &Env, cm: &mut ContactMap, mix: &Mixture) -> KResult<RawMixture> {
    let b = annotate_created_mixture(warning, env.sv, env.sigs, Some(cm), mix)?;
    Ok(cc::compile_counter_in_rule(env.sigs, env.ci, Vec::new(), b)?.1)
}

fn convert_alg_var(max_allowed_var: Option<i64>, algs: &BTreeMap<String, usize>, lab: &str, pos: &Loc) -> KResult<usize> {
    let i = *algs
        .get(lab)
        .ok_or_else(|| KappaError::malformed(format!("{lab} is not a declared variable"), pos))?;
    if let Some(j) = max_allowed_var {
        if j < i as i64 {
            return Err(KappaError::malformed(format!("Reference to not yet defined '{lab}' is forbidden."), pos));
        }
    }
    Ok(i)
}

fn convert_token_name(tk: &str, tok: &BTreeMap<String, usize>, pos: &Loc) -> KResult<usize> {
    tok.get(tk).copied().ok_or_else(|| KappaError::malformed(format!("{tk} is not a declared token"), pos))
}

type LBool = BoolExpr<RuleMixture, usize>;

fn alg_expr_of_ast(
    warning: &mut Warning,
    env: &Env,
    mav: Option<i64>,
    (alg, pos): &Annoted<MixExpr>,
) -> KResult<Annoted<LAlgExpr>> {
    let bx = |x: Annoted<LAlgExpr>| Box::new(x);
    let e = match alg {
        AlgExpr::KappaInstance(ast) => AlgExpr::KappaInstance(mixture_of_ast(warning, env, pos, ast)?),
        AlgExpr::AlgVar(lab) => AlgExpr::AlgVar(convert_alg_var(mav, env.algs, lab, pos)?),
        AlgExpr::TokenId(tk) => AlgExpr::TokenId(convert_token_name(tk, env.tok, pos)?),
        AlgExpr::DiffKappaInstance(expr, ast) => {
            let m = mixture_of_ast(warning, env, pos, ast)?;
            AlgExpr::DiffKappaInstance(bx(alg_expr_of_ast(warning, env, mav, expr)?), m)
        }
        AlgExpr::DiffToken(expr, tk) => {
            let t = convert_token_name(tk, env.tok, pos)?;
            AlgExpr::DiffToken(bx(alg_expr_of_ast(warning, env, mav, expr)?), t)
        }
        AlgExpr::StateAlgOp(o) => AlgExpr::StateAlgOp(*o),
        AlgExpr::Const(n) => AlgExpr::Const(*n),
        AlgExpr::BinAlgOp(op, a, b) => {
            let b2 = alg_expr_of_ast(warning, env, mav, b)?;
            AlgExpr::BinAlgOp(*op, bx(alg_expr_of_ast(warning, env, mav, a)?), bx(b2))
        }
        AlgExpr::UnAlgOp(op, a) => AlgExpr::UnAlgOp(*op, bx(alg_expr_of_ast(warning, env, mav, a)?)),
        AlgExpr::If(c, y, n) => {
            let n2 = alg_expr_of_ast(warning, env, mav, n)?;
            let y2 = alg_expr_of_ast(warning, env, mav, y)?;
            AlgExpr::If(Box::new(bool_expr_of_ast(warning, env, mav, c)?), bx(y2), bx(n2))
        }
    };
    Ok((e, pos.clone()))
}

fn bool_expr_of_ast(
    warning: &mut Warning,
    env: &Env,
    mav: Option<i64>,
    (b, pos): &Annoted<BoolExpr<Mixture, String>>,
) -> KResult<Annoted<LBool>> {
    let e = match b {
        BoolExpr::True => BoolExpr::True,
        BoolExpr::False => BoolExpr::False,
        BoolExpr::BinBoolOp(op, x, y) => {
            let y2 = bool_expr_of_ast(warning, env, mav, y)?;
            BoolExpr::BinBoolOp(*op, Box::new(bool_expr_of_ast(warning, env, mav, x)?), Box::new(y2))
        }
        BoolExpr::UnBoolOp(op, x) => BoolExpr::UnBoolOp(*op, Box::new(bool_expr_of_ast(warning, env, mav, x)?)),
        BoolExpr::CompareOp(op, x, y) => {
            let y2 = alg_expr_of_ast(warning, env, mav, y)?;
            BoolExpr::CompareOp(*op, Box::new(alg_expr_of_ast(warning, env, mav, x)?), Box::new(y2))
        }
    };
    Ok((e, pos.clone()))
}

type PExprIn = PrintExpr<MixExpr>;
type PExprOut = PrintExpr<LAlgExpr>;

fn print_expr_of_ast(warning: &mut Warning, env: &Env, p: &PExprIn) -> KResult<PExprOut> {
    match p {
        PrintExpr::StrPexpr(s) => Ok(PrintExpr::StrPexpr(s.clone())),
        PrintExpr::AlgPexpr(x) => Ok(PrintExpr::AlgPexpr(alg_expr_of_ast(warning, env, None, x)?)),
    }
}

fn print_exprs(warning: &mut Warning, env: &Env, l: &[PExprIn]) -> KResult<Vec<PExprOut>> {
    l.iter().map(|p| print_expr_of_ast(warning, env, p)).collect()
}

/// `rule_inter_rep`.
#[derive(Debug, Clone)]
struct RuleInterRep {
    label_opt: Option<Annoted<String>>,
    bidirectional: bool,
    mixture: Vec<RaWc>,
    created_mix: Vec<RawWc>,
    rm_token: Vec<TokenDelta>,
    add_token: Vec<TokenDelta>,
    k_def: Annoted<MixExpr>,
    k_un: Option<(Annoted<MixExpr>, Option<Annoted<MixExpr>>)>,
    pos: Loc,
}

fn assemble_rule(warning: &mut Warning, env: &Env, rule: RuleInterRep) -> KResult<Rule> {
    let (r_mix, r_created) = cc::compile_counter_in_rule(env.sigs, env.ci, rule.mixture, rule.created_mix)?;
    let mut r_delta_tokens = Vec::new();
    for (al, (tk, pos)) in &rule.rm_token {
        let t = convert_token_name(tk, env.tok, pos)?;
        let e = alg_expr_of_ast(
            warning,
            env,
            None,
            &(AlgExpr::UnAlgOp(UnAlgOp::UMinus, Box::new(al.clone())), Loc::dummy()),
        )?;
        r_delta_tokens.push((e, t));
    }
    for (al, (tk, pos)) in &rule.add_token {
        let t = convert_token_name(tk, env.tok, pos)?;
        let e = alg_expr_of_ast(warning, env, None, al)?;
        r_delta_tokens.push((e, t));
    }
    let r_rate = alg_expr_of_ast(warning, env, None, &rule.k_def)?;
    let r_un_rate = match &rule.k_un {
        None => None,
        Some((un, dist)) => {
            let un2 = alg_expr_of_ast(warning, env, None, un)?;
            let d = match dist {
                Some(d) => Some(alg_expr_of_ast(warning, env, None, d)?),
                None => None,
            };
            Some((un2, d))
        }
    };
    Ok(Rule { r_mix, r_created, r_edit_style: rule.bidirectional, r_delta_tokens, r_rate, r_un_rate })
}

fn modif_expr_of_ast(
    warning: &mut Warning,
    env: &Env,
    cm: &mut ContactMap,
    modif: &ParsingModif,
    mut acc: Vec<usize>,
) -> KResult<(CompiledModif, Vec<usize>)> {
    let m = match modif {
        ModifExpr::Apply(nb, (ast_rule, pos)) => {
            let rule = match &ast_rule.rewrite {
                RuleContent::Edit(rc) => {
                    let (mixture, created_mix) =
                        annotate_edit_mixture(warning, SyntaxVersion::V4, true, env.sigs, Some(&mut *cm), &rc.mix)?;
                    RuleInterRep {
                        label_opt: None,
                        bidirectional: true,
                        mixture,
                        created_mix,
                        rm_token: Vec::new(),
                        add_token: rc.delta_token.clone(),
                        k_def: ast_rule.k_def.clone(),
                        k_un: ast_rule.k_un.clone(),
                        pos: pos.clone(),
                    }
                }
                RuleContent::Arrow(rc) => {
                    let (mixture, created_mix) =
                        annotate_lhs_with_diff(warning, env.sv, env.sigs, Some(&mut *cm), &rc.lhs, &rc.rhs)?;
                    RuleInterRep {
                        label_opt: None,
                        bidirectional: false,
                        mixture,
                        created_mix,
                        rm_token: rc.rm_token.clone(),
                        add_token: rc.add_token.clone(),
                        k_def: ast_rule.k_def.clone(),
                        k_un: ast_rule.k_un.clone(),
                        pos: pos.clone(),
                    }
                }
            };
            let r = assemble_rule(warning, env, rule)?;
            ModifExpr::Apply(alg_expr_of_ast(warning, env, None, nb)?, (r, pos.clone()))
        }
        ModifExpr::Update((lab, pos), how) => {
            let i = *env
                .algs
                .get(lab)
                .ok_or_else(|| KappaError::malformed(format!("Variable {lab} is not defined"), pos))?;
            let e = alg_expr_of_ast(warning, env, None, how)?;
            acc.insert(0, i);
            ModifExpr::Update((i, pos.clone()), e)
        }
        ModifExpr::Stop(p) => ModifExpr::Stop(print_exprs(warning, env, p)?),
        ModifExpr::Snapshot(raw, p) => ModifExpr::Snapshot(*raw, print_exprs(warning, env, p)?),
        ModifExpr::Din(rel, p) => ModifExpr::Din(*rel, print_exprs(warning, env, p)?),
        ModifExpr::DinOff(p) => ModifExpr::DinOff(print_exprs(warning, env, p)?),
        ModifExpr::PlotEntry => ModifExpr::PlotEntry,
        ModifExpr::CflowLabel(b, l) => ModifExpr::CflowLabel(*b, l.clone()),
        ModifExpr::Print(p, p2) => {
            let b = print_exprs(warning, env, p2)?;
            ModifExpr::Print(print_exprs(warning, env, p)?, b)
        }
        ModifExpr::CflowMix(b, (m, pos)) => ModifExpr::CflowMix(*b, (mixture_of_ast(warning, env, pos, m)?, pos.clone())),
        ModifExpr::SpeciesOf(b, p, (m, pos)) => {
            let mm = mixture_of_ast(warning, env, pos, m)?;
            ModifExpr::SpeciesOf(*b, print_exprs(warning, env, p)?, (mm, pos.clone()))
        }
    };
    Ok((m, acc))
}

fn perturbation_of_ast(
    warning: &mut Warning,
    env: &Env,
    cm: &mut ContactMap,
    ((alarm, pre, mods, post), pos): &ParsingPerturbation,
    up_vars: Vec<usize>,
) -> KResult<(CompiledPerturbation, Vec<usize>)> {
    // List_util.fold_right_map: last modification first
    let mut up = up_vars;
    let mut mods2 = Vec::with_capacity(mods.len());
    for m in mods.iter().rev() {
        let (m2, u) = modif_expr_of_ast(warning, env, cm, m, up)?;
        up = u;
        mods2.push(m2);
    }
    mods2.reverse();
    let post2 = match post {
        None => None,
        Some(b) => Some(bool_expr_of_ast(warning, env, None, b)?),
    };
    let pre2 = match pre {
        None => None,
        Some(b) => Some(bool_expr_of_ast(warning, env, None, b)?),
    };
    Ok((((*alarm, pre2, mods2, post2), pos.clone()), up))
}

type UnRate = Option<(Annoted<MixExpr>, Option<Annoted<MixExpr>>)>;
type VarDecls = Vec<(Annoted<String>, Annoted<MixExpr>)>;

/// `acc` is kept in reversed list order (see `AccRules`).
fn add_un_variable(k_un: &UnRate, mut acc: VarDecls, rate_var: String) -> (VarDecls, UnRate) {
    match k_un {
        None => (acc, None),
        Some((k, dist)) => {
            let k2 = if has_mix(&k.0) {
                acc.push(((rate_var.clone(), Loc::dummy()), k.clone()));
                (AlgExpr::AlgVar(rate_var), Loc::dummy())
            } else {
                k.clone()
            };
            (acc, Some((k2, dist.clone())))
        }
    }
}

struct AccRules {
    rule_names: (i64, BTreeSet<String>),
    /// reversed OCaml list order (oldest first: OCaml's prepends are pushes)
    extra_vars: Vec<(Annoted<String>, Annoted<MixExpr>)>,
    /// reversed OCaml list order (oldest first)
    cleaned_rules: Vec<(Option<Guard<String>>, RuleInterRep)>,
}

fn name_and_purify_rule(
    warning: &mut Warning,
    sv: SyntaxVersion,
    sigs: &Signatures,
    cm: &mut ContactMap,
    acc: AccRules,
    (label_opt, guard, (ast_rule, r_pos)): &crate::ast::RuleDef<AstRule>,
) -> KResult<AccRules> {
    let (rule_names, rule_label) = give_rule_label(ast_rule.bidirectional, acc.rule_names, ast_rule, label_opt)?;
    let mut extra = acc.extra_vars;
    let k_def = if has_mix(&ast_rule.k_def.0) {
        let rate_var = format!("{rule_label}_rate");
        extra.push(((rate_var.clone(), Loc::dummy()), ast_rule.k_def.clone()));
        (AlgExpr::AlgVar(rate_var), Loc::dummy())
    } else {
        ast_rule.k_def.clone()
    };
    let (extra, k_un) = add_un_variable(&ast_rule.k_un, extra, format!("{rule_label}_un_rate"));
    let mut cleaned = acc.cleaned_rules;
    match &ast_rule.rewrite {
        RuleContent::Edit(e) => {
            if ast_rule.bidirectional || ast_rule.k_op.is_some() || ast_rule.k_op_un.is_some() {
                return Err(KappaError::malformed("Rules in edit notation cannot be bidirectional", r_pos));
            }
            let (mixture, created_mix) = annotate_edit_mixture(warning, sv, true, sigs, Some(cm), &e.mix)?;
            cleaned.push(
                (
                    guard.clone(),
                    RuleInterRep {
                        label_opt: label_opt.clone(),
                        bidirectional: true,
                        mixture,
                        created_mix,
                        rm_token: Vec::new(),
                        add_token: e.delta_token.clone(),
                        k_def,
                        k_un,
                        pos: r_pos.clone(),
                    },
                ),
            );
            Ok(AccRules { rule_names, extra_vars: extra, cleaned_rules: cleaned })
        }
        RuleContent::Arrow(a) => {
            let (mixture, created_mix) = annotate_lhs_with_diff(warning, sv, sigs, Some(&mut *cm), &a.lhs, &a.rhs)?;
            cleaned.push(
                (
                    guard.clone(),
                    RuleInterRep {
                        label_opt: label_opt.clone(),
                        bidirectional: false,
                        mixture,
                        created_mix,
                        rm_token: a.rm_token.clone(),
                        add_token: a.add_token.clone(),
                        k_def,
                        k_un,
                        pos: r_pos.clone(),
                    },
                ),
            );
            let flipped = label_opt.as_ref().map(|(l, p)| (flip_label(l), p.clone()));
            let extra = match (ast_rule.bidirectional, &ast_rule.k_op) {
                (true, Some(k)) => {
                    let mixed = has_mix(&k.0);
                    let rate_var_un = format!("{}_un_rate", flip_label(&rule_label));
                    let (acc_un, k_op_un) = add_un_variable(&ast_rule.k_op_un, extra, rate_var_un);
                    let (mixture, created_mix) =
                        annotate_lhs_with_diff(warning, sv, sigs, Some(&mut *cm), &a.rhs, &a.lhs)?;
                    let (extra, k_def) = if mixed {
                        let rate_var = format!("{}_rate", flip_label(&rule_label));
                        let mut acc_un = acc_un;
                        acc_un.push(((rate_var.clone(), Loc::dummy()), k.clone()));
                        (acc_un, (AlgExpr::AlgVar(rate_var), Loc::dummy()))
                    } else {
                        (acc_un, k.clone())
                    };
                    cleaned.push(
                        (
                            guard.clone(),
                            RuleInterRep {
                                label_opt: flipped,
                                bidirectional: false,
                                mixture,
                                created_mix,
                                rm_token: a.add_token.clone(),
                                add_token: a.rm_token.clone(),
                                k_def,
                                k_un: k_op_un,
                                pos: r_pos.clone(),
                            },
                        ),
                    );
                    extra
                }
                (false, None) => extra,
                _ => {
                    return Err(KappaError::malformed(
                        "Incompatible arrow and kinectic rate for inverse definition",
                        r_pos,
                    ))
                }
            };
            Ok(AccRules { rule_names, extra_vars: extra, cleaned_rules: cleaned })
        }
    }
}

// ---------------------------------------------------------------------------
// Signatures
// ---------------------------------------------------------------------------

type ListLinks = Vec<(Annoted<String>, Annoted<String>)>;
type PreSite = SiteSig<ListLinks>;

fn empty_states() -> KResult<NamedDecls<()>> {
    NamedDecls::create(None, Vec::new())
}

fn prepare_agent_sig(sites: &[Site<CounterSig>]) -> KResult<(NamedDecls<PreSite>, Vec<Annoted<String>>)> {
    let mut site_sigs: Vec<(Annoted<String>, PreSite)> = Vec::new();
    let mut counter_names: Vec<Annoted<String>> = Vec::new();
    // List.fold_right: last site first; results prepended
    for site in sites.iter().rev() {
        match site {
            Site::Port(p) => {
                // record fields right to left: links first
                let mut links: ListLinks = Vec::new();
                for (l, pos) in &p.port_link {
                    match l {
                        Link::LnkFree | Link::AnyFree | Link::LnkAny => {}
                        Link::LnkSome | Link::LnkValue(..) => {
                            return Err(KappaError::malformed(
                                "Forbidden link status inside signature definition",
                                pos,
                            ))
                        }
                        Link::LnkType(a, b) => links.insert(0, (a.clone(), b.clone())),
                    }
                }
                let mut states = Vec::with_capacity(p.port_int.len());
                for (x, pos) in &p.port_int {
                    match x {
                        Some(x) => states.push(((x.clone(), pos.clone()), ())),
                        None => {
                            return Err(KappaError::malformed(
                                "Forbidden internal state inside signature definition",
                                pos,
                            ))
                        }
                    }
                }
                let internal_state = NamedDecls::create(None, states)?;
                site_sigs.push((p.port_name.clone(), SiteSig { internal_state, links: Some(links), counter_info: None }));
            }
            Site::Counter(c) => {
                let v = |x: &Option<Annoted<Option<i64>>>| match x {
                    Some((Some(i), _)) => Some(*i),
                    _ => None,
                };
                site_sigs.push((
                    c.counter_sig_name.clone(),
                    SiteSig {
                        internal_state: empty_states()?,
                        links: Some(vec![(("b".to_string(), Loc::dummy()), ("__counter_agent".to_string(), Loc::dummy()))]),
                        counter_info: Some(CounterInfo {
                            counter_info_min: v(&c.counter_sig_min),
                            counter_info_max: v(&c.counter_sig_max),
                            counter_default_value: c.counter_sig_default,
                        }),
                    },
                ));
                counter_names.push(c.counter_sig_name.clone());
            }
        }
    }
    site_sigs.reverse();
    counter_names.reverse();
    Ok((NamedDecls::create_from_list(None, site_sigs)?, counter_names))
}

type AgentPre = (Annoted<String>, NamedDecls<PreSite>);

fn make_counter_agent_site_sigs(counters_per_agent: &[(Annoted<String>, Vec<Annoted<String>>)]) -> KResult<AgentPre> {
    let ca = ("__counter_agent".to_string(), Loc::dummy());
    let a = ("a".to_string(), Loc::dummy());
    let b = ("b".to_string(), Loc::dummy());
    let a_sig = SiteSig { internal_state: empty_states()?, links: Some(vec![(b.clone(), ca.clone())]), counter_info: None };
    let mut b_links: ListLinks = Vec::new();
    for (agent_name, counters) in counters_per_agent {
        for c in counters {
            b_links.push((c.clone(), agent_name.clone()));
        }
    }
    b_links.push((a.clone(), ca.clone()));
    let b_sig = SiteSig { internal_state: empty_states()?, links: Some(b_links), counter_info: None };
    Ok((ca, NamedDecls::create(None, vec![(a, a_sig), (b, b_sig)])?))
}

fn agent_sigs_of_lists(build_contact_map: bool, pre: &NamedDecls<NamedDecls<PreSite>>) -> KResult<NamedDecls<Signature>> {
    let size_sigs = pre.size();
    let mut err: Option<KappaError> = None;
    let out = pre.mapi(|ag_id, ag_name, sites| {
        sites.map(|site_name_ag1, site_sig| {
            let none = SiteSig { internal_state: site_sig.internal_state.clone(), links: None, counter_info: site_sig.counter_info.clone() };
            if err.is_some() || !build_contact_map {
                return none;
            }
            let r = (|| -> KResult<SiteSig<signature::Links>> {
                let mut site_links = Vec::with_capacity(size_sigs - ag_id);
                for i in 0..(size_sigs - ag_id) {
                    site_links.push(vec![false; pre.elt_val(i + ag_id)?.size()]);
                }
                let links = site_sig
                    .links
                    .as_ref()
                    .ok_or_else(|| KappaError::InvalidArgument("unsome_or_raise was passed a None".into()))?;
                for ((site_name_ag2, pos), (ag2_name, ag2_pos)) in links {
                    let ag2_id = pre.elt_id("ag", ag2_name, ag2_pos)?;
                    let ag2 = pre.elt_val(ag2_id)?;
                    let site_id = ag2.elt_id("site name", site_name_ag2, pos)?;
                    if ag2_id >= ag_id {
                        *idx(idx(&mut site_links, ag2_id - ag_id)?, site_id)? = true;
                    }
                    let other = ag2
                        .elt_val(site_id)?
                        .links
                        .as_ref()
                        .ok_or_else(|| KappaError::InvalidArgument("unsome_or_raise was passed a None".into()))?;
                    if !other.iter().any(|((x, _), (y, _))| x == site_name_ag1 && y == ag_name) {
                        return Err(KappaError::malformed(
                            format!("No link to {site_name_ag1}.{ag_name} from {site_name_ag2}.{ag2_name}."),
                            pos,
                        ));
                    }
                }
                Ok(SiteSig {
                    internal_state: site_sig.internal_state.clone(),
                    links: Some(site_links),
                    counter_info: site_sig.counter_info.clone(),
                })
            })();
            match r {
                Ok(s) => s,
                Err(e) => {
                    err = Some(e);
                    none
                }
            }
        })
    });
    match err {
        Some(e) => Err(e),
        None => Ok(out),
    }
}

/// `create_sigs`.
fn create_sigs(l: &[AgentSig]) -> KResult<Signatures> {
    let mut build_contact_map = false;
    for a in l {
        match a {
            ParametricAgent::Absent(pos) => {
                return Err(KappaError::malformed("Absent agent are forbidden in signature", pos))
            }
            ParametricAgent::Present(_, sites, _) => {
                for s in sites {
                    if let Site::Port(p) = s {
                        for (lk, pos) in &p.port_link {
                            match lk {
                                Link::LnkFree | Link::AnyFree | Link::LnkAny => {}
                                Link::LnkSome | Link::LnkValue(..) => {
                                    return Err(KappaError::malformed(
                                        "Forbidden link status inside a definition of signature",
                                        pos,
                                    ))
                                }
                                Link::LnkType(..) => build_contact_map = true,
                            }
                        }
                    }
                }
            }
        }
    }
    let mut sigs_lists: Vec<AgentPre> = Vec::new();
    let mut counters_per_agent: Vec<(Annoted<String>, Vec<Annoted<String>>)> = Vec::new();
    for a in l.iter().rev() {
        if let ParametricAgent::Present(agent_name, sites, _) = a {
            let (nd, counters) = prepare_agent_sig(sites)?;
            if !counters.is_empty() {
                counters_per_agent.push((agent_name.clone(), counters));
            }
            sigs_lists.push((agent_name.clone(), nd));
        }
    }
    sigs_lists.reverse();
    counters_per_agent.reverse();
    if !counters_per_agent.is_empty() {
        sigs_lists.insert(0, make_counter_agent_site_sigs(&counters_per_agent)?);
    }
    let pre = NamedDecls::create_from_list(None, sigs_lists)?;
    let agent_sigs = agent_sigs_of_lists(build_contact_map, &pre)?;
    Ok(Signatures::create(!counters_per_agent.is_empty(), agent_sigs))
}

enum BoolOrError {
    Value(bool),
    Error(Loc),
}

fn evaluate_guard(g: &Guard<String>, values: &BTreeMap<String, bool>) -> BoolOrError {
    use BoolOrError::*;
    match g {
        Formula::True => Value(true),
        Formula::False => Value(false),
        Formula::P((p, pos)) => match values.get(p) {
            None => Error(pos.clone()),
            Some(v) => Value(*v),
        },
        Formula::Not(g) => match evaluate_guard(g, values) {
            Value(v) => Value(!v),
            e => e,
        },
        Formula::And(g1, g2) => match (evaluate_guard(g1, values), evaluate_guard(g2, values)) {
            (Value(v1), Value(v2)) => Value(v1 && v2),
            (Value(false), _) | (_, Value(false)) => Value(false),
            (Error(p), _) | (_, Error(p)) => Error(p),
        },
        Formula::Or(g1, g2) => match (evaluate_guard(g1, values), evaluate_guard(g2, values)) {
            (Value(v1), Value(v2)) => Value(v1 || v2),
            (Value(true), _) | (_, Value(true)) => Value(true),
            (Error(p), _) | (_, Error(p)) => Error(p),
        },
        Formula::Imply(g1, g2) => match (evaluate_guard(g1, values), evaluate_guard(g2, values)) {
            (Value(v1), Value(v2)) => Value(!v1 || v2),
            (Value(false), _) | (_, Value(true)) => Value(true),
            (Error(p), _) | (_, Error(p)) => Error(p),
        },
    }
}

fn evaluate_guard_opt(g: &Option<Guard<String>>, values: &BTreeMap<String, bool>) -> KResult<bool> {
    match g {
        None => Ok(true),
        Some(g) => match evaluate_guard(g, values) {
            BoolOrError::Error(pos) => Err(KappaError::malformed("Undefined value for guard parameter ", &pos)),
            BoolOrError::Value(v) => Ok(v),
        },
    }
}

// ---------------------------------------------------------------------------
// translate_clte_into_cgte
// ---------------------------------------------------------------------------

type CounterFold<'a> = dyn FnMut(&str, &Counter) -> KResult<()> + 'a;

fn fold_mixture(f: &mut CounterFold, m: &Mixture) -> KResult<()> {
    for a in m.iter().flatten() {
        if let ParametricAgent::Present(name, sites, _) = a {
            for s in sites {
                if let Site::Counter(c) = s {
                    f(&name.0, c)?;
                }
            }
        }
    }
    Ok(())
}

fn fold_expr(f: &mut CounterFold, e: &Annoted<MixExpr>) -> KResult<()> {
    match &e.0 {
        AlgExpr::BinAlgOp(_, a, b) => {
            fold_expr(f, a)?;
            fold_expr(f, b)
        }
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffToken(a, _) => fold_expr(f, a),
        AlgExpr::StateAlgOp(_) | AlgExpr::AlgVar(_) | AlgExpr::TokenId(_) | AlgExpr::Const(_) => Ok(()),
        AlgExpr::KappaInstance(m) => fold_mixture(f, m),
        AlgExpr::If(c, a, b) => {
            fold_expr(f, a)?;
            fold_expr(f, b)?;
            fold_bexpr(f, c)
        }
        AlgExpr::DiffKappaInstance(a, m) => {
            fold_mixture(f, m)?;
            fold_expr(f, a)
        }
    }
}

fn fold_bexpr(f: &mut CounterFold, e: &Annoted<BoolExpr<Mixture, String>>) -> KResult<()> {
    match &e.0 {
        BoolExpr::True | BoolExpr::False => Ok(()),
        BoolExpr::BinBoolOp(_, a, b) => {
            fold_bexpr(f, a)?;
            fold_bexpr(f, b)
        }
        BoolExpr::UnBoolOp(_, a) => fold_bexpr(f, a),
        BoolExpr::CompareOp(_, a, b) => {
            fold_expr(f, a)?;
            fold_expr(f, b)
        }
    }
}

fn fold_rule(f: &mut CounterFold, r: &AstRule) -> KResult<()> {
    if let RuleContent::Arrow(c) = &r.rewrite {
        fold_mixture(f, &c.lhs)?;
    }
    let un = |f: &mut CounterFold, k: &Option<(Annoted<MixExpr>, Option<Annoted<MixExpr>>)>| -> KResult<()> {
        match k {
            None => Ok(()),
            Some((e, Some(e2))) => {
                fold_expr(f, e2)?;
                fold_expr(f, e)
            }
            Some((e, None)) => fold_expr(f, e),
        }
    };
    un(f, &r.k_un)?;
    fold_expr(f, &r.k_def)?;
    un(f, &r.k_op_un)?;
    if let Some(e) = &r.k_op {
        fold_expr(f, e)?;
    }
    Ok(())
}

fn fold_print(f: &mut CounterFold, p: &PExprIn) -> KResult<()> {
    match p {
        PrintExpr::StrPexpr(_) => Ok(()),
        PrintExpr::AlgPexpr(e) => fold_expr(f, e),
    }
}

fn fold_mod(f: &mut CounterFold, m: &ParsingModif) -> KResult<()> {
    match m {
        ModifExpr::Apply(e, (r, _)) => {
            fold_rule(f, r)?;
            fold_expr(f, e)
        }
        ModifExpr::Update(_, e) => fold_expr(f, e),
        ModifExpr::Stop(l) | ModifExpr::Snapshot(_, l) | ModifExpr::Din(_, l) | ModifExpr::DinOff(l) => {
            l.iter().try_for_each(|p| fold_print(f, p))
        }
        ModifExpr::Print(l, l2) => {
            l2.iter().try_for_each(|p| fold_print(f, p))?;
            l.iter().try_for_each(|p| fold_print(f, p))
        }
        ModifExpr::PlotEntry | ModifExpr::CflowLabel(..) => Ok(()),
        ModifExpr::CflowMix(_, (m, _)) => fold_mixture(f, m),
        ModifExpr::SpeciesOf(_, l, (m, _)) => {
            fold_mixture(f, m)?;
            l.iter().try_for_each(|p| fold_print(f, p))
        }
    }
}

fn inverted_counter_name(name: &str) -> String {
    format!("{name}{INVERTED_COUNTER_SUFFIX}")
}

type ConvMap = BTreeMap<String, BTreeMap<String, CounterSig>>;

fn conversion_of(c: &CounterSig) -> KResult<ConversionInfo> {
    counters_info::get_conversion_info(None, c).cloned()
}

fn replace_counter_by_invert(conv: &ConvMap, mix: &Mixture) -> KResult<Mixture> {
    replace_counter_by_invert_owned(conv, mix.clone())
}

/// [`replace_counter_by_invert`] on a mixture that is not needed afterwards
/// (moves its agents)
fn replace_counter_by_invert_owned(conv: &ConvMap, mix: Mixture) -> KResult<Mixture> {
    let empty = BTreeMap::new();
    let mut out = Vec::with_capacity(mix.len());
    for line in mix {
        let mut l2 = Vec::with_capacity(line.len());
        for a in line {
            match a {
                ParametricAgent::Absent(_) => l2.push(a),
                ParametricAgent::Present(name, sites, m) => {
                    let map = conv.get(&name.0).unwrap_or(&empty);
                    let mut added: Vec<Site<Counter>> = Vec::new(); // prepended
                    let mut mapped = Vec::with_capacity(sites.len());
                    for site in sites {
                        let Site::Counter(c) = &site else {
                            mapped.push(site);
                            continue;
                        };
                        let Some(sig2) = map.get(&c.counter_name.0) else {
                            mapped.push(site);
                            continue;
                        };
                        let ci = conversion_of(sig2)?;
                        let inv_name = (inverted_counter_name(&c.counter_name.0), c.counter_name.1.clone());
                        let inv_delta = (ci.convert_delta.apply(c.counter_delta.0), c.counter_delta.1.clone());
                        let clte = match &c.counter_test {
                            Some((CounterTest::Clte(v), _)) => Some(*v),
                            _ => None,
                        };
                        match clte {
                            None => {
                                if c.counter_delta.0 != 0 {
                                    added.insert(
                                        0,
                                        Site::Counter(Box::new(Counter {
                                            counter_name: inv_name,
                                            counter_test: None,
                                            counter_delta: inv_delta,
                                        })),
                                    );
                                }
                                mapped.push(site);
                            }
                            Some(value) => {
                                let tloc = c.counter_test.as_ref().map(|t| t.1.clone()).unwrap_or_else(Loc::dummy);
                                let new_site = Site::Counter(Box::new(Counter {
                                    counter_name: inv_name,
                                    counter_test: Some((CounterTest::Cgte(ci.convert_value.apply(value)), tloc)),
                                    counter_delta: inv_delta,
                                }));
                                if c.counter_delta.0 != 0 {
                                    added.insert(0, Site::Counter(Box::new(Counter { counter_test: None, ..(**c).clone() })));
                                }
                                mapped.push(new_site);
                            }
                        }
                    }
                    mapped.extend(added);
                    l2.push(ParametricAgent::Present(name, mapped, m));
                }
            }
        }
        out.push(l2);
    }
    Ok(out)
}

fn add_inverted_counter_to_init_mixture(conv: &ConvMap, mix: Mixture) -> KResult<Mixture> {
    let empty = BTreeMap::new();
    let mut out = Vec::with_capacity(mix.len());
    for line in mix {
        let mut l2 = Vec::with_capacity(line.len());
        for a in line {
            match a {
                ParametricAgent::Absent(_) => l2.push(a),
                ParametricAgent::Present(name, sites, m) => {
                    let map = conv.get(&name.0).unwrap_or(&empty);
                    let mut added: Vec<Site<Counter>> = Vec::new();
                    for site in &sites {
                        let Site::Counter(c) = site else { continue };
                        let Some(sig) = map.get(&c.counter_name.0) else { continue };
                        let ci = conversion_of(sig)?;
                        const MSG: &str = "Counter should have CEQ test value in init statement";
                        match &c.counter_test {
                            None => return Err(KappaError::malformed(MSG, &c.counter_name.1)),
                            Some((t, tloc)) => match t {
                                CounterTest::Cgte(_) | CounterTest::Clte(_) | CounterTest::Cvar(_) => {
                                    return Err(KappaError::malformed(MSG, tloc))
                                }
                                CounterTest::Ceq(value) => {
                                    if c.counter_delta.0 != 0 {
                                        return Err(KappaError::malformed(
                                            "Counter delta should be 0 in init statement",
                                            tloc,
                                        ));
                                    }
                                    added.insert(
                                        0,
                                        Site::Counter(Box::new(Counter {
                                            counter_name: (inverted_counter_name(&c.counter_name.0), c.counter_name.1.clone()),
                                            counter_test: Some((CounterTest::Ceq(ci.convert_value.apply(*value)), tloc.clone())),
                                            counter_delta: c.counter_delta.clone(),
                                        })),
                                    );
                                }
                            },
                        }
                    }
                    let mut s2 = sites;
                    s2.extend(added);
                    l2.push(ParametricAgent::Present(name, s2, m));
                }
            }
        }
        out.push(l2);
    }
    Ok(out)
}

fn failure(e: String) -> KappaError {
    KappaError::Failure(e)
}

fn translate_clte_into_cgte(mut c: ParsingCompil) -> KResult<ParsingCompil> {
    // counters with CLTE tests, per agent
    let mut clte: BTreeMap<String, BTreeSet<String>> = BTreeMap::new();
    {
        let mut f = |agent: &str, counter: &Counter| -> KResult<()> {
            let name = &counter.counter_name.0;
            if is_inverted_counter(name) {
                return Err(KappaError::malformed(
                    format!("cannot end counter name by \"{INVERTED_COUNTER_SUFFIX}\""),
                    &counter.counter_name.1,
                ));
            }
            if let Some((CounterTest::Clte(_), _)) = &counter.counter_test {
                clte.entry(agent.to_string()).or_default().insert(name.clone());
            }
            Ok(())
        };
        for (_, _, (r, _)) in &c.rules {
            fold_rule(&mut f, r)?;
        }
        for (_, e) in &c.variables {
            fold_expr(&mut f, e)?;
        }
        for e in &c.observables {
            fold_expr(&mut f, e)?;
        }
        for (_, e, _) in &c.init {
            fold_expr(&mut f, e)?;
        }
        for ((_, b1, mods, b2), _) in &c.perturbations {
            for m in mods {
                fold_mod(&mut f, m)?;
            }
            if let Some(b) = b2 {
                fold_bexpr(&mut f, b)?;
            }
            if let Some(b) = b1 {
                fold_bexpr(&mut f, b)?;
            }
        }
    }
    // inverted counters in the signatures (processed last to first)
    let mut conv: ConvMap = BTreeMap::new();
    let mut signatures: Vec<AgentSig> = Vec::with_capacity(c.signatures.len());
    for agent in c.signatures.iter().rev() {
        match agent {
            ParametricAgent::Absent(_) => signatures.push(agent.clone()),
            ParametricAgent::Present(agent_name, site_list, agent_mod) => {
                let empty = BTreeSet::new();
                let set = clte.get(&agent_name.0).unwrap_or(&empty);
                let mut new_sites: Vec<Site<CounterSig>> = Vec::new(); // prepended
                for counter_name in set {
                    let orig = site_list
                        .iter()
                        .find_map(|s| match s {
                            Site::Counter(cs) if cs.counter_sig_name.0 == *counter_name => Some(cs),
                            _ => None,
                        })
                        .ok_or_else(|| KappaError::InvalidArgument("unsome_or_raise was passed a None".into()))?;
                    let name = (inverted_counter_name(&orig.counter_sig_name.0), orig.counter_sig_name.1.clone());
                    match (&orig.counter_sig_min, &orig.counter_sig_max) {
                        (Some((Some(_), _)), Some((Some(_), _))) => {}
                        _ => {
                            return Err(KappaError::malformed(
                                "Cannot take the opposite of an unbounded counters  ",
                                &orig.counter_sig_name.1,
                            ))
                        }
                    }
                    let cv = TranslateInt::BasisMinusInput(0);
                    let update = |x: &Option<Annoted<Option<i64>>>| match x {
                        None => None,
                        Some((None, l)) => Some((None, l.clone())),
                        Some((Some(i), l)) => Some((Some(cv.apply(*i)), l.clone())),
                    };
                    let (ref_min, ref_max) = cv.reorder_bounds((&orig.counter_sig_min, &orig.counter_sig_max));
                    let counter = CounterSig {
                        counter_sig_name: name,
                        counter_sig_min: update(ref_min),
                        counter_sig_max: update(ref_max),
                        counter_sig_default: cv.apply(orig.counter_sig_default),
                        counter_sig_visible: Origin::FromClteElimination(ConversionInfo {
                            from_sig_name: orig.counter_sig_name.clone(),
                            convert_value: cv,
                            convert_delta: cv,
                        }),
                    };
                    conv.entry(agent_name.0.clone())
                        .or_default()
                        .insert(orig.counter_sig_name.0.clone(), counter.clone());
                    new_sites.insert(0, Site::Counter(Box::new(counter)));
                }
                let mut s2 = site_list.clone();
                s2.extend(new_sites);
                signatures.push(ParametricAgent::Present(agent_name.clone(), s2, *agent_mod));
            }
        }
    }
    signatures.reverse();

    let map_expr = |e: &Annoted<MixExpr>| -> KResult<Annoted<MixExpr>> {
        let mut err = None;
        let r = map_on_mixture(
            &mut |x: &Mixture| match replace_counter_by_invert(&conv, x) {
                Ok(m) => AlgExpr::KappaInstance(m),
                Err(e) => {
                    err.get_or_insert(e);
                    AlgExpr::KappaInstance(Vec::new())
                }
            },
            e,
        )
        .map_err(failure)?;
        match err {
            Some(e) => Err(e),
            None => Ok(r),
        }
    };
    let map_bexpr = |e: &Annoted<BoolExpr<Mixture, String>>| -> KResult<Annoted<BoolExpr<Mixture, String>>> {
        let mut err = None;
        let r = map_bool_on_mixture(
            &mut |x: &Mixture| match replace_counter_by_invert(&conv, x) {
                Ok(m) => AlgExpr::KappaInstance(m),
                Err(e) => {
                    err.get_or_insert(e);
                    AlgExpr::KappaInstance(Vec::new())
                }
            },
            e,
        )
        .map_err(failure)?;
        match err {
            Some(e) => Err(e),
            None => Ok(r),
        }
    };
    let map_un = |k: &Option<(Annoted<MixExpr>, Option<Annoted<MixExpr>>)>| -> KResult<_> {
        Ok(match k {
            None => None,
            Some((a, b)) => {
                let b2 = match b {
                    None => None,
                    Some(b) => Some(map_expr(b)?),
                };
                Some((map_expr(a)?, b2))
            }
        })
    };
    let map_rule = |r: &AstRule| -> KResult<AstRule> {
        let rewrite = match &r.rewrite {
            RuleContent::Edit(c) => {
                RuleContent::Edit(EditNotation { mix: replace_counter_by_invert(&conv, &c.mix)?, ..c.clone() })
            }
            RuleContent::Arrow(c) => {
                let rhs = replace_counter_by_invert(&conv, &c.rhs)?;
                let lhs = replace_counter_by_invert(&conv, &c.lhs)?;
                RuleContent::Arrow(ArrowNotation { lhs, rhs, ..c.clone() })
            }
        };
        let k_def = map_expr(&r.k_def)?;
        let k_op = match &r.k_op {
            None => None,
            Some(e) => Some(map_expr(e)?),
        };
        let k_un = map_un(&r.k_un)?;
        let k_op_un = map_un(&r.k_op_un)?;
        Ok(AstRule { rewrite, k_def, k_op, k_un, k_op_un, bidirectional: r.bidirectional })
    };
    // the rules are moved, not copied (`map_rule` on an owned rule)
    let map_rule_owned = |r: AstRule| -> KResult<AstRule> {
        let AstRule { rewrite, k_def, k_op, k_un, k_op_un, bidirectional } = r;
        let rewrite = match rewrite {
            RuleContent::Edit(c) => {
                RuleContent::Edit(EditNotation { mix: replace_counter_by_invert_owned(&conv, c.mix)?, ..c })
            }
            RuleContent::Arrow(ArrowNotation { lhs, rm_token, rhs, add_token }) => {
                let rhs = replace_counter_by_invert_owned(&conv, rhs)?;
                let lhs = replace_counter_by_invert_owned(&conv, lhs)?;
                RuleContent::Arrow(ArrowNotation { lhs, rm_token, rhs, add_token })
            }
        };
        let k_def = map_expr(&k_def)?;
        let k_op = match &k_op {
            None => None,
            Some(e) => Some(map_expr(e)?),
        };
        let k_un = map_un(&k_un)?;
        let k_op_un = map_un(&k_op_un)?;
        Ok(AstRule { rewrite, k_def, k_op, k_un, k_op_un, bidirectional })
    };
    let mut rules = Vec::with_capacity(c.rules.len());
    for (n, g, (r, p)) in std::mem::take(&mut c.rules).into_iter().rev() {
        rules.push((n, g, (map_rule_owned(r)?, p)));
    }
    rules.reverse();
    let mut init = Vec::with_capacity(c.init.len());
    // the (big) initial mixtures are moved, not copied
    for (g, q, k) in std::mem::take(&mut c.init) {
        let k2 = match k {
            InitT::InitTok(_) => k,
            InitT::InitMix((m, p)) => InitT::InitMix((add_inverted_counter_to_init_mixture(&conv, m)?, p)),
        };
        init.push((g, q, k2));
    }
    let mut variables = Vec::with_capacity(c.variables.len());
    for (a, b) in c.variables.iter().rev() {
        variables.push((a.clone(), map_expr(b)?));
    }
    variables.reverse();
    let mut observables = Vec::with_capacity(c.observables.len());
    for e in c.observables.iter().rev() {
        observables.push(map_expr(e)?);
    }
    observables.reverse();
    let map_print = |p: &PExprIn| -> KResult<PExprIn> {
        Ok(match p {
            PrintExpr::StrPexpr(_) => p.clone(),
            PrintExpr::AlgPexpr(e) => PrintExpr::AlgPexpr(map_expr(e)?),
        })
    };
    let map_prints = |l: &[PExprIn]| -> KResult<Vec<PExprIn>> {
        let mut v = Vec::with_capacity(l.len());
        for p in l.iter().rev() {
            v.push(map_print(p)?);
        }
        v.reverse();
        Ok(v)
    };
    let map_modif = |m: &ParsingModif| -> KResult<ParsingModif> {
        Ok(match m {
            ModifExpr::Apply(a, (r, p)) => {
                let r2 = map_rule(r)?;
                ModifExpr::Apply(map_expr(a)?, (r2, p.clone()))
            }
            ModifExpr::Update(a, e) => ModifExpr::Update(a.clone(), map_expr(e)?),
            ModifExpr::Stop(l) => ModifExpr::Stop(map_prints(l)?),
            ModifExpr::Snapshot(b, l) => ModifExpr::Snapshot(*b, map_prints(l)?),
            ModifExpr::Print(l, l2) => {
                let b = map_prints(l2)?;
                ModifExpr::Print(map_prints(l)?, b)
            }
            ModifExpr::PlotEntry | ModifExpr::CflowLabel(..) => m.clone(),
            ModifExpr::CflowMix(b, (mx, p)) => ModifExpr::CflowMix(*b, (replace_counter_by_invert(&conv, mx)?, p.clone())),
            ModifExpr::Din(a, l) => ModifExpr::Din(*a, map_prints(l)?),
            ModifExpr::DinOff(l) => ModifExpr::DinOff(map_prints(l)?),
            ModifExpr::SpeciesOf(b, l, (mx, p)) => {
                let m2 = replace_counter_by_invert(&conv, mx)?;
                // OCaml: [List.rev_map map_print l]: the list is reversed (sic, UB-16)
                let mut l2 = Vec::with_capacity(l.len());
                for x in l {
                    l2.insert(0, map_print(x)?);
                }
                ModifExpr::SpeciesOf(*b, l2, (m2, p.clone()))
            }
        })
    };
    let mut perturbations = Vec::with_capacity(c.perturbations.len());
    for ((a, b, mods, d), ext) in c.perturbations.iter().rev() {
        let d2 = match d {
            None => None,
            Some(x) => Some(map_bexpr(x)?),
        };
        let mut mods2 = Vec::with_capacity(mods.len());
        for m in mods.iter().rev() {
            mods2.push(map_modif(m)?);
        }
        mods2.reverse();
        let b2 = match b {
            None => None,
            Some(x) => Some(map_bexpr(x)?),
        };
        perturbations.push(((*a, b2, mods2, d2), ext.clone()));
    }
    perturbations.reverse();
    Ok(ParsingCompil { signatures, rules, init, variables, observables, perturbations, ..c })
}

/// `LKappa_compiler.compil_of_ast ~warning ~debug_mode:false ~syntax_version
/// ~var_overwrite ast_compil`.
type CompiledInit = crate::ast::InitStatement<RuleMixture, RawMixture, usize>;

fn inits_of_ast(
    warning: &mut Warning,
    env: &Env,
    contact_map: &mut ContactMap,
    inits: &[crate::ast::ParsingInitStatement],
    guard_param_values: &BTreeMap<String, bool>,
) -> KResult<Vec<CompiledInit>> {
    let mut init = Vec::new();
    for (guard, expr, ini) in inits {
        if evaluate_guard_opt(guard, guard_param_values)? {
            let i2 = match ini {
                InitT::InitMix((who, pos)) => InitT::InitMix((raw_mixture_of_ast(warning, env, contact_map, who)?, pos.clone())),
                InitT::InitTok(labs) => InitT::InitTok(
                    labs.iter()
                        .map(|(lab, pos)| {
                            env.tok
                                .get(lab)
                                .map(|x| (*x, pos.clone()))
                                .ok_or_else(|| KappaError::malformed(format!("{lab} is not a declared token"), pos))
                        })
                        .collect::<KResult<Vec<_>>>()?,
                ),
            };
            let e = alg_expr_of_ast(warning, env, None, expr)?;
            init.push((guard.clone(), e, i2));
        }
    }
    Ok(init)
}

thread_local! {
    static LINK_ADDS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times `add_link_contact_map` stored into a contact map so far
/// (on this thread). OCaml stores a fresh pair each time, so a caller that
/// compares the contact map entries physically (`Evaluator`'s "Creating new
/// link type is forbidden") sees a change at each call, even when the link
/// type was already there.
pub fn contact_map_link_adds() -> u64 {
    LINK_ADDS.with(|c| c.get())
}

/// `LKappa_compiler.bool_expr_of_ast ~warning ~syntax_version sigs
/// counters_info tok algs b` (no `max_allowed_var`)
#[allow(clippy::too_many_arguments)]
pub fn bool_expr_of_ast_pub(
    warning: &mut Warning,
    syntax_version: SyntaxVersion,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    tok: &BTreeMap<String, usize>,
    algs: &BTreeMap<String, usize>,
    b: &Annoted<BoolExpr<Mixture, String>>,
) -> KResult<Annoted<LBool>> {
    let env = Env { sv: syntax_version, sigs, ci: counters_info, tok, algs };
    bool_expr_of_ast(warning, &env, None, b)
}

/// `List_util.fold_right_map (LKappa_compiler.modif_expr_of_ast ~warning
/// ~syntax_version sigs counters_info tok algs contact_map) l []`: the
/// compiled modifications (in order) and the updated variables.
#[allow(clippy::too_many_arguments)]
pub fn modif_exprs_of_ast(
    warning: &mut Warning,
    syntax_version: SyntaxVersion,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    tok: &BTreeMap<String, usize>,
    algs: &BTreeMap<String, usize>,
    contact_map: &mut ContactMap,
    l: &[ParsingModif],
) -> KResult<(Vec<CompiledModif>, Vec<usize>)> {
    let env = Env { sv: syntax_version, sigs, ci: counters_info, tok, algs };
    let mut up = Vec::new();
    let mut out = Vec::with_capacity(l.len());
    for m in l.iter().rev() {
        let (m2, u) = modif_expr_of_ast(warning, &env, contact_map, m, up)?;
        up = u;
        out.push(m2);
    }
    out.reverse();
    Ok((out, up))
}

/// `LKappa_compiler.init_of_ast ~warning ~syntax_version sigs counters_info
/// contact_map tok algs inits guard_param_values` (the initial states of a
/// `-mixture` file; `contact_map` is updated in place, as OCaml's arrays)
#[allow(clippy::too_many_arguments)]
pub fn init_of_ast(
    warning: &mut Warning,
    syntax_version: SyntaxVersion,
    sigs: &Signatures,
    counters_info: &CountersInfo,
    contact_map: &mut ContactMap,
    tok: &BTreeMap<String, usize>,
    algs: &BTreeMap<String, usize>,
    inits: &[crate::ast::ParsingInitStatement],
    guard_param_values: &BTreeMap<String, bool>,
) -> KResult<Vec<CompiledInit>> {
    let env = Env { sv: syntax_version, sigs, ci: counters_info, tok, algs };
    inits_of_ast(warning, &env, contact_map, inits, guard_param_values)
}

pub fn compil_of_ast(
    warning: &mut Warning,
    debug_mode: bool,
    syntax_version: SyntaxVersion,
    var_overwrite: &[(String, Nbr)],
    ast_compil: ParsingCompil,
) -> KResult<AstCompiledData> {
    let sv = syntax_version;
    let ast_compil = translate_clte_into_cgte(ast_compil)?;
    let has_counters = cc::has_counters(&ast_compil);
    let implicit = ast_compil.signatures.is_empty() && ast_compil.tokens.is_empty();
    let ast_compil = if implicit && has_counters {
        return Err(KappaError::malformed("implicit signature is incompatible with counters", &Loc::dummy()));
    } else if implicit {
        infer_agent_signatures(ast_compil)
    } else {
        ast_compil
    };
    let ast_compil = if has_counters {
        cc::split_counter_variables_into_separate_rules(warning, debug_mode, ast_compil)?
    } else {
        ast_compil
    };
    let agents_sig = create_sigs(&ast_compil.signatures)?;
    let size = agents_sig.size();
    let mut counters_info: CountersInfo = Vec::with_capacity(size);
    for k in 0..size {
        counters_info.push(vec![None; agents_sig.arity(k)?]);
    }
    for a in &ast_compil.signatures {
        if let ParametricAgent::Present(agent_name, interface, _) = a {
            let agent_id = agents_sig.num_of_agent(&agent_name.0, &agent_name.1)?;
            for s in interface {
                if let Site::Counter(cs) = s {
                    let site_id = agents_sig
                        .id_of_site((&agent_name.0, &agent_name.1), (&cs.counter_sig_name.0, &cs.counter_sig_name.1))?;
                    *idx(idx(&mut counters_info, agent_id)?, site_id)? = Some((**cs).clone());
                }
            }
        }
    }
    let mut contact_map: ContactMap = Vec::with_capacity(size);
    for i in 0..size {
        let mut a = Vec::new();
        for s in 0..agents_sig.arity(i)? {
            let n = agents_sig.internal_states_number(i, s)?;
            a.push(((0..n).collect::<BTreeSet<usize>>(), BTreeSet::new()));
        }
        contact_map.push(a);
    }
    let mut acc = AccRules { rule_names: (0, BTreeSet::new()), extra_vars: Vec::new(), cleaned_rules: Vec::new() };
    for r in &ast_compil.rules {
        acc = name_and_purify_rule(warning, sv, &agents_sig, &mut contact_map, acc, r)?;
    }
    let rule_names = acc.rule_names.1;
    // back to OCaml list order
    let mut extra_vars = acc.extra_vars;
    extra_vars.reverse();
    let mut cleaned_rules = acc.cleaned_rules;
    cleaned_rules.reverse();

    // overwrite_vars
    let mut remaining: Vec<(String, Nbr)> = var_overwrite.to_vec();
    let mut alg_vars: Vec<(Annoted<String>, Annoted<MixExpr>)> = Vec::new();
    for var in ast_compil.variables.iter().chain(extra_vars.iter()) {
        let x = &var.0 .0;
        let (matchs, others): (Vec<_>, Vec<_>) = remaining.into_iter().partition(|(x2, _)| x2 == x);
        match matchs.as_slice() {
            [] => alg_vars.push(var.clone()),
            [(x, v)] => alg_vars.push(((x.clone(), Loc::dummy()), (AlgExpr::Const(*v), Loc::dummy()))),
            [(x, _), ..] => {
                return Err(KappaError::malformed(format!("variable '{x}' is overwritten more than once"), &Loc::dummy()))
            }
        }
        remaining = others;
    }
    let mut alg_vars_array: Vec<(Annoted<String>, Annoted<MixExpr>)> = remaining
        .iter()
        .rev()
        .map(|(x, v)| ((x.clone(), Loc::dummy()), (AlgExpr::Const(*v), Loc::dummy())))
        .collect();
    alg_vars_array.extend(alg_vars);
    let alg_vars_finder = NamedDecls::create(
        Some(&rule_names),
        alg_vars_array.iter().map(|(n, _)| (n.clone(), ())).collect(),
    )?
    .finder()
    .clone();
    let token_names = NamedDecls::create(None, ast_compil.tokens.iter().map(|t| (t.clone(), ())).collect())?;
    let tokens_finder = token_names.finder().clone();
    if has_counters {
        let mut add = |a, b, c, d| add_link_contact_map(Some(&mut contact_map), a, b, c, d);
        cc::add_counter_to_contact_map(&agents_sig, &mut add)?;
    }
    let env = Env { sv, sigs: &agents_sig, ci: &counters_info, tok: &tokens_finder, algs: &alg_vars_finder };
    // fold_right_map: last perturbation first
    let mut updated_alg_vars: Vec<usize> = Vec::new();
    let mut perts: Vec<CompiledPerturbation> = Vec::with_capacity(ast_compil.perturbations.len());
    for p in ast_compil.perturbations.iter().rev() {
        let (p2, u) = perturbation_of_ast(warning, &env, &mut contact_map, p, updated_alg_vars)?;
        updated_alg_vars = u;
        perts.push(p2);
    }
    perts.reverse();
    let perturbations = if has_counters {
        let mut v = cc::counters_perturbations(&agents_sig, &ast_compil.signatures)?;
        v.extend(perts);
        v
    } else {
        perts
    };
    // cleaned_rules is most-recent first; filter_map then rev
    let mut rules = Vec::new();
    for (guard, rule) in cleaned_rules {
        if evaluate_guard_opt(&guard, &ast_compil.guard_param_values)? {
            let label = rule.label_opt.clone();
            let pos = rule.pos.clone();
            let r = assemble_rule(warning, &env, rule)?;
            rules.push((label, guard, (r, pos)));
        }
    }
    rules.reverse();
    let mut variables = Vec::with_capacity(alg_vars_array.len());
    for (i, (lab, expr)) in alg_vars_array.iter().enumerate().rev() {
        variables.push((lab.clone(), alg_expr_of_ast(warning, &env, Some(i as i64 - 1), expr)?));
    }
    variables.reverse();
    let mut observables = Vec::with_capacity(ast_compil.observables.len());
    for e in ast_compil.observables.iter().rev() {
        observables.push(alg_expr_of_ast(warning, &env, None, e)?);
    }
    observables.reverse();
    let conflicts_to_id = |l: &[(Annoted<String>, Annoted<String>, Annoted<String>)]| -> KResult<Vec<_>> {
        l.iter()
            .map(|(agent, s1, s2)| {
                let a = agents_sig.num_of_agent(&agent.0, &agent.1)?;
                let i1 = agents_sig.id_of_site((&agent.0, &agent.1), (&s1.0, &s1.1))?;
                let i2 = agents_sig.id_of_site((&agent.0, &agent.1), (&s2.0, &s2.1))?;
                Ok(((a, agent.1.clone()), (i1, s1.1.clone()), (i2, s2.1.clone())))
            })
            .collect()
    };
    let conflicts = conflicts_to_id(&ast_compil.conflicts)?;
    let sequential_bonds = conflicts_to_id(&ast_compil.sequential_bonds)?;
    let init = inits_of_ast(warning, &env, &mut contact_map, &ast_compil.init, &ast_compil.guard_param_values)?;
    let result: CompiledCompil = CompiledCompil {
        filenames: ast_compil.filenames,
        variables,
        rules: rules.into(),
        observables,
        init,
        perturbations,
        volumes: ast_compil.volumes,
        tokens: ast_compil.tokens,
        signatures: ast_compil.signatures,
        configurations: ast_compil.configurations,
        guard_param_values: ast_compil.guard_param_values,
        conflicts,
        sequential_bonds,
    };
    Ok(AstCompiledData {
        agents_sig,
        contact_map,
        counters_info,
        token_names,
        alg_vars_finder,
        updated_alg_vars,
        result,
    })
}
