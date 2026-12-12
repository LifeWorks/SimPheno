//! Port of `Navigation` (core/siteGraphs/navigation.ml): paths to explore a
//! mixture (types, JSON, printer and the graph-independent functions).
//!
//! The graph-dependent functions (`check_edge`,
//! `injection_for_one_more_edge`, `imperative_edge_is_valid`, `concretize`)
//! work on [`Edges`].

use crate::agent::{self, Agent};
use crate::edges::Edges;
use crate::signature::Signatures;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_ds::loc::Loc;
use kappa_ds::renaming::Renaming;
use ocaml_compat::format::Formatter;

/// `Navigation.abstract`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Abstract {
    Existing(usize),
    Fresh(Agent),
}

/// `'a port = 'a * int`
pub type Port<A> = (A, usize);

/// `'a arrow`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Arrow<A> {
    ToNode(Port<A>),
    ToNothing,
    ToInternal(usize),
}

/// `'a step = 'a port * 'a arrow`
pub type Step<A> = (Port<A>, Arrow<A>);

/// `'a t = 'a step list`
pub type Nav<A> = Vec<Step<A>>;

/// `abstract t`
pub type AbstractNav = Nav<Abstract>;

fn nonneg(j: &Json) -> Option<usize> {
    match j {
        Json::Int(i) if *i >= 0 => Some(*i as usize),
        _ => None,
    }
}

fn id_up_to_alpha_to_yojson(a: &Abstract) -> Json {
    match a {
        Abstract::Existing(i) => Json::Int(*i as i64),
        Abstract::Fresh(f) => agent::to_json(f),
    }
}

fn id_up_to_alpha_of_yojson(j: &Json) -> JResult<Abstract> {
    match j {
        Json::Int(i) => {
            nonneg(j).map(Abstract::Existing).ok_or_else(|| type_error("negative node id", &Json::Int(*i)))
        }
        x => Ok(Abstract::Fresh(agent::of_json(x)?)),
    }
}

fn port_to_yojson((a, s): &Port<Abstract>) -> Json {
    Json::List(vec![id_up_to_alpha_to_yojson(a), Json::Int(*s as i64)])
}

fn port_of_yojson(j: &Json) -> JResult<Port<Abstract>> {
    if let Json::List(l) = j {
        if let [a, s] = l.as_slice() {
            if let Some(s) = nonneg(s) {
                return Ok((id_up_to_alpha_of_yojson(a)?, s));
            }
        }
    }
    Err(type_error("Incorrect navigation port", j))
}

fn arrow_to_yojson(a: &Arrow<Abstract>) -> Json {
    match a {
        Arrow::ToNode(p) => port_to_yojson(p),
        Arrow::ToNothing => Json::Null,
        Arrow::ToInternal(i) => Json::Int(*i as i64),
    }
}

fn arrow_of_yojson(j: &Json) -> JResult<Arrow<Abstract>> {
    match j {
        Json::Null => Ok(Arrow::ToNothing),
        Json::Int(_) => nonneg(j).map(Arrow::ToInternal).ok_or_else(|| type_error("negative internal state", j)),
        x => Ok(Arrow::ToNode(port_of_yojson(x)?)),
    }
}

/// `step_to_yojson`
pub fn step_to_yojson((p, a): &Step<Abstract>) -> Json {
    Json::List(vec![port_to_yojson(p), arrow_to_yojson(a)])
}

/// `step_of_yojson`
pub fn step_of_yojson(j: &Json) -> JResult<Step<Abstract>> {
    if let Json::List(l) = j {
        if let [p, a] = l.as_slice() {
            return Ok((port_of_yojson(p)?, arrow_of_yojson(a)?));
        }
    }
    Err(type_error("Incorrect navigation step", j))
}

/// `to_yojson`
pub fn to_yojson(l: &[Step<Abstract>]) -> Json {
    Json::List(l.iter().map(step_to_yojson).collect())
}

/// `of_yojson`
pub fn of_yojson(j: &Json) -> JResult<AbstractNav> {
    match j {
        Json::List(l) => l.iter().map(step_of_yojson).collect(),
        x => Err(type_error("Incorrect navigation", x)),
    }
}

// ---------------------------------------------------------------------------
// Printer
// ---------------------------------------------------------------------------

/// The `find_ty` closure of `print`, extended along the path (`extend`):
/// the most recent `Fresh` binding wins, then the base function.
struct FindTy<'a> {
    base: &'a dyn Fn(usize) -> KResult<usize>,
    ext: Vec<(usize, usize)>,
}

impl FindTy<'_> {
    fn get(&self, x: usize) -> KResult<usize> {
        for &(id, ty) in self.ext.iter().rev() {
            if id == x {
                return Ok(ty);
            }
        }
        (self.base)(x)
    }

    fn extend(&mut self, a: &Abstract) {
        if let Abstract::Fresh((id, ty)) = a {
            self.ext.push((*id, *ty));
        }
    }
}

fn print_id(sigs: &Signatures, f: &mut Formatter, a: &Abstract) -> KResult<()> {
    match a {
        Abstract::Existing(id) => f.print_int(*id as i64),
        Abstract::Fresh((id, ty)) => {
            f.print_string("!");
            f.print_string(sigs.agent_of_num(*ty)?);
            f.print_string(format!("-{id}"));
        }
    }
    Ok(())
}

fn id_site_ty(source: Option<&Abstract>, find_ty: &FindTy<'_>, n: &Abstract) -> KResult<usize> {
    match n {
        Abstract::Fresh((_, ty)) => Ok(*ty),
        Abstract::Existing(id) => match source {
            Some(Abstract::Fresh((id2, ty))) if id == id2 => Ok(*ty),
            _ => find_ty.get(*id),
        },
    }
}

/// `print sigs find_ty f nav` (`find_ty` gives the type of an `Existing`
/// node; it may fail like `Pattern.find_ty`).
pub fn print(
    sigs: &Signatures,
    find_ty: &dyn Fn(usize) -> KResult<usize>,
    f: &mut Formatter,
    nav: &[Step<Abstract>],
) -> KResult<()> {
    let mut ft = FindTy { base: find_ty, ext: Vec::new() };
    for ((source, site), arrow) in nav {
        match arrow {
            Arrow::ToNothing => {
                f.print_string("-");
                print_id(sigs, f, source)?;
                f.print_string("(");
                let ty = id_site_ty(None, &ft, source)?;
                f.print_string(sigs.site_of_id(ty, *site)?);
                f.print_string("[.])->");
                ft.extend(source);
            }
            Arrow::ToNode((id, port)) => {
                f.print_string("-");
                print_id(sigs, f, source)?;
                f.print_string("(");
                let ty = id_site_ty(None, &ft, source)?;
                f.print_string(sigs.site_of_id(ty, *site)?);
                f.print_string("[");
                let ty2 = id_site_ty(Some(source), &ft, id)?;
                f.print_string(sigs.site_of_id(ty2, *port)?);
                f.print_string(".");
                print_id(sigs, f, id)?;
                f.print_string("])->");
                ft.extend(id);
                ft.extend(source);
            }
            Arrow::ToInternal(i) => {
                f.print_string("-");
                print_id(sigs, f, source)?;
                f.print_string("(");
                let ty = match source {
                    Abstract::Existing(id) => ft.get(*id)?,
                    Abstract::Fresh((_, ty)) => *ty,
                };
                let s = sigs.site_of_id(ty, *site)?.to_string();
                let v = sigs.internal_state_of_id(ty, *site, *i)?;
                f.print_string(format!("{s}{{{v}}}"));
                f.print_string(")->");
                ft.extend(source);
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Pure functions
// ---------------------------------------------------------------------------

fn single(debug_mode: bool, pairs: &[(usize, usize)]) -> KResult<Option<Renaming>> {
    let inj = Renaming::empty();
    for &(a, b) in pairs {
        if !inj.imperative_add(debug_mode, a, b)? {
            return Ok(None);
        }
    }
    Ok(Some(inj))
}

/// `compatible_fresh_point ~debug_mode e (sid, sty) ssite arrow`: the
/// injection that makes `arrow` (from a fresh node) the image of `e`.
pub fn compatible_fresh_point(
    debug_mode: bool,
    e: &Step<Abstract>,
    (sid, sty): Agent,
    ssite: usize,
    arrow: &Arrow<Abstract>,
) -> KResult<Option<Renaming>> {
    use Abstract::{Existing, Fresh};
    use Arrow::{ToInternal, ToNode, ToNothing};
    match (e, arrow) {
        (_, ToNode((Existing(_), _))) => Err(KappaError::internal(
            "Navigation.compatible_fresh_point does not deal with existing arrow",
            &Loc::dummy(),
        )),
        (((Fresh((id, ty)), site), x), ToNothing) => {
            if *ty == sty && *site == ssite && *x == ToNothing {
                single(debug_mode, &[(*id, sid)])
            } else {
                Ok(None)
            }
        }
        (((Fresh((id, ty)), site), x), ToInternal(i)) => {
            if *ty == sty && *site == ssite && *x == ToInternal(*i) {
                single(debug_mode, &[(*id, sid)])
            } else {
                Ok(None)
            }
        }
        (((Fresh((id, ty)), site), ToNode((Fresh((id2, ty2)), site2))), ToNode((Fresh((sid2, sty2)), ssite2))) => {
            if *ty == sty && *site == ssite && ty2 == sty2 && site2 == ssite2 {
                single(debug_mode, &[(*id, sid), (*id2, *sid2)])
            } else if *ty == *sty2 && site == ssite2 && *ty2 == sty && *site2 == ssite {
                single(debug_mode, &[(*id, *sid2), (*id2, sid)])
            } else {
                Ok(None)
            }
        }
        (((Existing(id), site), ToNode((Fresh((id2, ty)), site2))), ToNode((Fresh((sid2, sty2)), ssite2)))
        | (((Fresh((id2, ty)), site), ToNode((Existing(id), site2))), ToNode((Fresh((sid2, sty2)), ssite2))) => {
            if ((ssite == *site && ssite2 == site2) || (ssite2 == site && ssite == *site2))
                && id == id2
                && sid == *sid2
                && *ty == sty
                && sty == *sty2
            {
                single(debug_mode, &[(*id, sid)])
            } else {
                Ok(None)
            }
        }
        (((Existing(_), _), _), _) => Ok(None),
        (((Fresh(_), _), ToNothing | ToInternal(_)), ToNode(_)) => Ok(None),
    }
}

/// `compatible_point ~debug_mode inj e e'`
fn compatible_point(
    debug_mode: bool,
    inj: &Renaming,
    e: &Step<Abstract>,
    e2: &Step<Abstract>,
) -> KResult<Option<Renaming>> {
    use Abstract::{Existing, Fresh};
    use Arrow::{ToInternal, ToNode, ToNothing};
    let app = |x: usize| inj.apply(debug_mode, x);
    match (e, e2) {
        (((Existing(id), site), ToNothing), e) => {
            if inj.mem(*id)? && *e == ((Existing(app(*id)?), *site), ToNothing) {
                Ok(Some(inj.clone()))
            } else {
                Ok(None)
            }
        }
        (((Existing(id), site), ToInternal(i)), e) => {
            if inj.mem(*id)? && *e == ((Existing(app(*id)?), *site), ToInternal(*i)) {
                Ok(Some(inj.clone()))
            } else {
                Ok(None)
            }
        }
        (((Existing(id), site), ToNode((Existing(id2), site2))), e) => {
            if inj.mem(*id)?
                && inj.mem(*id2)?
                && (*e == ((Existing(app(*id)?), *site), ToNode((Existing(app(*id2)?), *site2)))
                    || *e == ((Existing(app(*id2)?), *site2), ToNode((Existing(app(*id)?), *site))))
            {
                Ok(Some(inj.clone()))
            } else {
                Ok(None)
            }
        }
        (((Existing(id), site), ToNode((Fresh((id2, ty)), site2))), ((Existing(sid), ssite), ToNode((Fresh((sid2, ty2)), ssite2))))
        | (((Fresh((id2, ty)), site), ToNode((Existing(id), site2))), ((Existing(sid), ssite), ToNode((Fresh((sid2, ty2)), ssite2))))
        | (((Existing(id), site), ToNode((Fresh((id2, ty)), site2))), ((Fresh((sid2, ty2)), ssite), ToNode((Existing(sid), ssite2))))
        | (((Fresh((id2, ty)), site), ToNode((Existing(id), site2))), ((Fresh((sid2, ty2)), ssite), ToNode((Existing(sid), ssite2)))) => {
            if ty2 == ty
                && !inj.mem(*id2)?
                && ((ssite == site && ssite2 == site2) || (id == id2 && ssite == site2 && ssite2 == site))
            {
                match inj.add(debug_mode, *id2, *sid2)? {
                    Some(inj2) if inj2.mem(*id)? && *sid == inj2.apply(debug_mode, *id)? => Ok(Some(inj2)),
                    _ => Ok(None),
                }
            } else {
                Ok(None)
            }
        }
        (((Existing(_), _), ToNode((Fresh(_), _))), _) => Ok(None),
        (((Fresh((id, ty)), site), ToNothing), ((Fresh((id2, ty2)), site2), x)) => {
            if ty == ty2 && site == site2 && *x == ToNothing && !inj.mem(*id)? {
                inj.add(debug_mode, *id, *id2)
            } else {
                Ok(None)
            }
        }
        (((Fresh((id, ty)), site), ToInternal(i)), ((Fresh((id2, ty2)), site2), x)) => {
            if ty == ty2 && site == site2 && *x == ToInternal(*i) && !inj.mem(*id)? {
                inj.add(debug_mode, *id, *id2)
            } else {
                Ok(None)
            }
        }
        (
            ((Fresh((id, ty)), site), ToNode((Fresh((id2, ty2)), site2))),
            ((Fresh((sid, sty)), ssite), ToNode((Fresh((sid2, sty2)), ssite2))),
        ) => {
            if !inj.mem(*id)? && !inj.mem(*id2)? {
                if ty == sty && site == ssite && ty2 == sty2 && site2 == ssite2 {
                    match inj.add(debug_mode, *id, *sid)? {
                        None => Ok(None),
                        Some(i1) => i1.add(debug_mode, *id2, *sid2),
                    }
                } else if ty == sty2 && site == ssite2 && ty2 == sty && site2 == ssite {
                    match inj.add(debug_mode, *id, *sid2)? {
                        None => Ok(None),
                        Some(i1) => i1.add(debug_mode, *id2, *sid),
                    }
                } else {
                    Ok(None)
                }
            } else {
                Ok(None)
            }
        }
        (((Fresh(_), _), _), ((Fresh(_), _), _)) => Ok(None),
        (((Fresh(_), _), _), ((Existing(_), _), _)) => Ok(None),
    }
}

/// `is_subnavigation ~debug_mode inj_nav2sub nav subpart`
pub fn is_subnavigation(
    debug_mode: bool,
    inj: &Renaming,
    nav: &[Step<Abstract>],
    subpart: &[Step<Abstract>],
) -> KResult<Option<(Renaming, AbstractNav)>> {
    let mut inj = inj.clone();
    let mut nav: AbstractNav = nav.to_vec();
    for h in subpart {
        // aux_sub: first element of nav compatible with the goal h
        let mut found = None;
        for (k, x) in nav.iter().enumerate() {
            if let Some(inj2) = compatible_point(debug_mode, &inj, x, h)? {
                found = Some((k, inj2));
                break;
            }
        }
        match found {
            None => return Ok(None),
            Some((k, inj2)) => {
                // List.rev_append acc t, acc being the skipped prefix
                // reversed: the order is kept
                nav.remove(k);
                inj = inj2;
            }
        }
    }
    Ok(Some((inj, nav)))
}

fn rename_id(debug_mode: bool, inj2cc: &Renaming, a: &Abstract) -> KResult<(Renaming, Abstract)> {
    match a {
        Abstract::Existing(n) => Ok((inj2cc.clone(), Abstract::Existing(inj2cc.apply(debug_mode, *n)?))),
        Abstract::Fresh((id, ty)) => {
            let img = inj2cc.image();
            let id2 = if img.mem(id) {
                match img.max_elt() {
                    None => 1,
                    Some(i) => i + 1,
                }
            } else {
                *id
            };
            match inj2cc.add(debug_mode, *id, id2)? {
                None => Err(kappa_ds::error::ocaml_assert_failure("core/siteGraphs/navigation.ml", 289, 14, 20)),
                Some(inj) => Ok((inj, Abstract::Fresh((id2, *ty)))),
            }
        }
    }
}

/// `rename ~debug_mode inj2cc nav`
pub fn rename(debug_mode: bool, inj2cc: &Renaming, nav: &[Step<Abstract>]) -> KResult<(Renaming, AbstractNav)> {
    let mut inj = inj2cc.clone();
    let mut out = Vec::with_capacity(nav.len());
    for ((x, i), a) in nav {
        match a {
            Arrow::ToNothing | Arrow::ToInternal(_) => {
                let (inj2, x2) = rename_id(debug_mode, &inj, x)?;
                inj = inj2;
                out.push(((x2, *i), *a));
            }
            Arrow::ToNode((y, j)) => {
                let (inj2, x2) = rename_id(debug_mode, &inj, x)?;
                let (inj3, y2) = rename_id(debug_mode, &inj2, y)?;
                inj = inj3;
                out.push(((x2, *i), Arrow::ToNode((y2, *j))));
            }
        }
    }
    Ok((inj, out))
}

// ---------------------------------------------------------------------------
// Graph-dependent functions (need `Edges`)
// ---------------------------------------------------------------------------

/// `check_edge graph step`
pub fn check_edge(graph: &Edges, ((x, site), arrow): &Step<Abstract>) -> KResult<bool> {
    let id = match x {
        Abstract::Fresh((id, _)) | Abstract::Existing(id) => *id,
    };
    match arrow {
        Arrow::ToNothing => graph.is_free(id, *site),
        Arrow::ToInternal(i) => graph.is_internal(*i, id, *site),
        Arrow::ToNode((Abstract::Existing(id2) | Abstract::Fresh((id2, _)), site2)) => {
            graph.link_exists(id, *site, *id2, *site2)
        }
    }
}

/// `dst_is_okay ~debug_mode inj' graph root site dst`
fn dst_is_okay(
    debug_mode: bool,
    inj: Renaming,
    graph: &Edges,
    root: usize,
    site: usize,
    dst: &Arrow<Abstract>,
) -> KResult<Option<Renaming>> {
    match dst {
        Arrow::ToNothing => Ok(if graph.is_free(root, site)? { Some(inj) } else { None }),
        Arrow::ToInternal(i) => Ok(if graph.is_internal(*i, root, site)? { Some(inj) } else { None }),
        Arrow::ToNode((Abstract::Existing(id2), site2)) => {
            let a = inj.apply(debug_mode, *id2)?;
            Ok(if graph.link_exists(root, site, a, *site2)? { Some(inj) } else { None })
        }
        Arrow::ToNode((Abstract::Fresh((id2, ty)), site2)) => match graph.exists_fresh(root, site, *ty, *site2)? {
            None => Ok(None),
            Some(node) => inj.add(debug_mode, *id2, node),
        },
    }
}

/// `injection_for_one_more_edge ~debug_mode ?root inj graph step`
pub fn injection_for_one_more_edge(
    debug_mode: bool,
    root: Option<(usize, usize)>,
    inj: &Renaming,
    graph: &Edges,
    ((x, site), dst): &Step<Abstract>,
) -> KResult<Option<Renaming>> {
    match x {
        Abstract::Existing(id) => {
            let r = inj.apply(debug_mode, *id)?;
            dst_is_okay(debug_mode, inj.clone(), graph, r, *site, dst)
        }
        Abstract::Fresh((id, rty)) => match root {
            Some((root, rty2)) if *rty == rty2 => match inj.add(debug_mode, *id, root)? {
                None => Ok(None),
                Some(inj2) => dst_is_okay(debug_mode, inj2, graph, root, *site, dst),
            },
            _ => Ok(None),
        },
    }
}

/// `imperative_dst_is_okay ~debug_mode inj' graph root site dst`
fn imperative_dst_is_okay(
    debug_mode: bool,
    inj: &Renaming,
    graph: &Edges,
    root: usize,
    site: usize,
    dst: &Arrow<Abstract>,
) -> KResult<bool> {
    match dst {
        Arrow::ToNothing => graph.is_free(root, site),
        Arrow::ToInternal(i) => graph.is_internal(*i, root, site),
        Arrow::ToNode((Abstract::Existing(id2), site2)) => {
            let a = inj.apply(debug_mode, *id2)?;
            graph.link_exists(root, site, a, *site2)
        }
        Arrow::ToNode((Abstract::Fresh((id2, ty)), site2)) => match graph.exists_fresh(root, site, *ty, *site2)? {
            None => Ok(false),
            Some(node) => inj.imperative_add(debug_mode, *id2, node),
        },
    }
}

/// `imperative_edge_is_valid ~debug_mode ?root inj graph step` (extends
/// `inj` in place)
pub fn imperative_edge_is_valid(
    debug_mode: bool,
    root: Option<(usize, usize)>,
    inj: &Renaming,
    graph: &Edges,
    ((x, site), dst): &Step<Abstract>,
) -> KResult<bool> {
    match x {
        Abstract::Existing(id) => {
            let r = inj.apply(debug_mode, *id)?;
            imperative_dst_is_okay(debug_mode, inj, graph, r, *site, dst)
        }
        Abstract::Fresh((id, rty)) => match root {
            Some((root, rty2)) if *rty == rty2 => {
                Ok(inj.imperative_add(debug_mode, *id, root)?
                    && imperative_dst_is_okay(debug_mode, inj, graph, root, *site, dst)?)
            }
            _ => Ok(false),
        },
    }
}

fn concretize_port(debug_mode: bool, inj: &Renaming, (x, site): &Port<Abstract>) -> KResult<Port<usize>> {
    let id = match x {
        Abstract::Existing(id) | Abstract::Fresh((id, _)) => *id,
    };
    Ok((inj.apply(debug_mode, id)?, *site))
}

fn concretize_arrow(debug_mode: bool, inj: &Renaming, a: &Arrow<Abstract>) -> KResult<Arrow<usize>> {
    Ok(match a {
        Arrow::ToNothing => Arrow::ToNothing,
        Arrow::ToInternal(i) => Arrow::ToInternal(*i),
        Arrow::ToNode(p) => Arrow::ToNode(concretize_port(debug_mode, inj, p)?),
    })
}

/// `concretize ~debug_mode root graph nav`: the concrete path followed from
/// `root`, or `None` if the navigation fails.
pub fn concretize(
    debug_mode: bool,
    root: (usize, usize),
    graph: &Edges,
    nav: &[Step<Abstract>],
) -> KResult<Option<Nav<usize>>> {
    let inj = Renaming::empty();
    let mut root = Some(root);
    let mut acc = Vec::with_capacity(nav.len());
    for step in nav {
        if imperative_edge_is_valid(debug_mode, root, &inj, graph, step)? {
            // tuple components are evaluated right to left
            let a = concretize_arrow(debug_mode, &inj, &step.1)?;
            let p = concretize_port(debug_mode, &inj, &step.0)?;
            acc.push((p, a));
            root = None;
        } else {
            return Ok(None);
        }
    }
    Ok(Some(acc))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn json_roundtrip() {
        let nav: AbstractNav = vec![
            ((Abstract::Fresh((1, 0)), 0), Arrow::ToInternal(2)),
            ((Abstract::Existing(1), 1), Arrow::ToNode((Abstract::Fresh((3, 2)), 0))),
            ((Abstract::Existing(3), 1), Arrow::ToNothing),
            ((Abstract::Existing(3), 2), Arrow::ToNode((Abstract::Existing(1), 2))),
        ];
        let j = to_yojson(&nav);
        assert_eq!(j.to_compact_string(), "[[[[1,0],0],2],[[1,1],[[3,2],0]],[[3,1],null],[[3,2],[1,2]]]");
        assert_eq!(of_yojson(&j).unwrap(), nav);
    }
}
