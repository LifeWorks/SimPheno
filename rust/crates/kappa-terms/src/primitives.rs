//! Port of `Primitives` (core/term/primitives.ml): `print_expr`,
//! `din_kind`, `Transformation`, elementary rules, modifications,
//! perturbations, their JSON writers and the expression maps used by
//! `Model.propagate_constant`.
//!
//! **Evaluation order reproduced:** OCaml evaluates the fields of a record
//! and the arguments of a constructor right to left, so `map_expr_rule`
//! maps `delta_tokens`, then `unary_rate`, then `rate`, and
//! `map_expr_perturbation` maps `repeat`, then `effect`, then
//! `precondition`. The mapped function may emit warnings, whose order is
//! observable.

use crate::alg_expr::{annoted_e_of_yojson, annoted_e_to_yojson, AlgExpr, OfJson, ToJson};
use kappa_ds::json::Json;
use kappa_ds::json_read::{is_type_error, string_annoted_of_json, type_error, JResult};
use kappa_ds::loc::{string_annoted_to_json, Annoted};
use std::rc::Rc;

/// `'alg_expr Primitives.print_expr`.
#[derive(Debug, Clone, PartialEq)]
pub enum PrintExpr<A> {
    StrPexpr(Annoted<String>),
    AlgPexpr(Annoted<A>),
}

/// `Primitives.din_kind`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DinKind {
    Absolute,
    Relative,
    Probability,
}

impl DinKind {
    /// `Primitives.din_kind_to_yojson`.
    pub fn to_yojson(self) -> Json {
        Json::str(match self {
            DinKind::Absolute => "ABSOLUTE",
            DinKind::Relative => "RELATIVE",
            DinKind::Probability => "PROBABILITY",
        })
    }

    /// `Primitives.din_kind_of_yojson`.
    pub fn of_yojson(j: &Json) -> JResult<DinKind> {
        match j {
            Json::String(s) if s == "ABSOLUTE" => Ok(DinKind::Absolute),
            Json::String(s) if s == "RELATIVE" => Ok(DinKind::Relative),
            Json::String(s) if s == "PROBABILITY" => Ok(DinKind::Probability),
            x => Err(type_error("Incorrect din_kind", x)),
        }
    }
}

/// `Primitives.print_expr_to_yojson ~filenames f_mix f_var`.
pub fn print_expr_to_yojson<M, I>(
    files: &[String],
    f_mix: ToJson<M>,
    f_var: ToJson<I>,
    p: &PrintExpr<AlgExpr<M, I>>,
) -> Json {
    match p {
        PrintExpr::StrPexpr(s) => string_annoted_to_json(files, s),
        PrintExpr::AlgPexpr(a) => Json::assoc(vec![("A", annoted_e_to_yojson(files, f_mix, f_var, a))]),
    }
}

/// `Primitives.print_expr_of_yojson ~filenames f_mix f_var`.
pub fn print_expr_of_yojson<M, I>(
    filenames: &[Rc<str>],
    f_mix: OfJson<M>,
    f_var: OfJson<I>,
    j: &Json,
) -> JResult<PrintExpr<AlgExpr<M, I>>> {
    match j {
        // only `Type_error` is caught
        Json::Assoc(l) if l.len() == 1 && l[0].0 == "A" => annoted_e_of_yojson(filenames, f_mix, f_var, &l[0].1)
            .map(PrintExpr::AlgPexpr)
            .map_err(|e| if is_type_error(&e) { type_error("Incorrect print expr", &l[0].1) } else { e }),
        x => string_annoted_of_json(filenames, x)
            .map(PrintExpr::StrPexpr)
            .map_err(|e| if is_type_error(&e) { type_error("Incorrect print expr", x) } else { e }),
    }
}

/// `Primitives.Transformation` (types, `to_yojson`, `rename`).
pub mod transformation {
    use crate::instantiation::Site;
    use crate::matching::Place;
    use kappa_ds::error::KResult;
    use kappa_ds::json::Json;
    use kappa_ds::renaming::Renaming;

    /// `'a Transformation.t`
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
    pub enum Transformation<A> {
        Agent(A),
        Freed(Site<A>),
        Linked(Site<A>, Site<A>),
        NegativeWhatEver(Site<A>),
        PositiveInternalized(A, usize, usize),
        NegativeInternalized(Site<A>),
    }

    impl Transformation<Place> {
        /// `Transformation.to_yojson`
        pub fn to_yojson(&self) -> Json {
            let i = |n: usize| Json::Int(n as i64);
            let (k, v) = match self {
                Transformation::Agent(a) => return Json::assoc(vec![("Agent", a.to_yojson())]),
                Transformation::Freed((a, s)) => ("Freed", vec![a.to_yojson(), i(*s)]),
                Transformation::Linked((a, s), (b, t)) => ("Linked", vec![a.to_yojson(), i(*s), b.to_yojson(), i(*t)]),
                Transformation::NegativeWhatEver((a, s)) => ("NegativeWhatEver", vec![a.to_yojson(), i(*s)]),
                Transformation::PositiveInternalized(a, s, v) => {
                    ("PositiveInternalized", vec![a.to_yojson(), i(*s), i(*v)])
                }
                Transformation::NegativeInternalized((a, s)) => ("NegativeInternalized", vec![a.to_yojson(), i(*s)]),
            };
            Json::assoc(vec![(k, Json::List(v))])
        }

        /// `Transformation.rename ~debug_mode id inj`
        pub fn rename(&self, debug_mode: bool, id: usize, inj: &Renaming) -> KResult<Self> {
            let r = |p: &Place| p.rename(debug_mode, id, inj);
            Ok(match self {
                Transformation::Freed((p, s)) => Transformation::Freed((r(p)?, *s)),
                Transformation::NegativeWhatEver((p, s)) => Transformation::NegativeWhatEver((r(p)?, *s)),
                Transformation::Linked((p1, s1), (p2, s2)) => {
                    let p1 = r(p1)?;
                    Transformation::Linked((p1, *s1), (r(p2)?, *s2))
                }
                Transformation::PositiveInternalized(p, s, i) => Transformation::PositiveInternalized(r(p)?, *s, *i),
                Transformation::NegativeInternalized((p, s)) => Transformation::NegativeInternalized((r(p)?, *s)),
                Transformation::Agent(p) => Transformation::Agent(r(p)?),
            })
        }

        /// `Transformation.concretize ~debug_mode inj2graph` (the two ends
        /// of `Linked` are concretized right to left, as OCaml evaluates
        /// tuples)
        pub fn concretize(
            &self,
            debug_mode: bool,
            inj_nodes: &crate::matching::Matching,
            inj_fresh: &kappa_ds::map::Map<usize, usize>,
        ) -> KResult<Transformation<kappa_sitegraph::agent::Agent>> {
            let c = |p: &Place| p.concretize(debug_mode, inj_nodes, inj_fresh);
            Ok(match self {
                Transformation::Agent(n) => Transformation::Agent(c(n)?),
                Transformation::Freed((n, s)) => Transformation::Freed((c(n)?, *s)),
                Transformation::Linked((n, s), (n2, s2)) => {
                    let b = c(n2)?;
                    Transformation::Linked((c(n)?, *s), (b, *s2))
                }
                Transformation::NegativeWhatEver((n, s)) => Transformation::NegativeWhatEver((c(n)?, *s)),
                Transformation::PositiveInternalized(n, s, i) => Transformation::PositiveInternalized(c(n)?, *s, *i),
                Transformation::NegativeInternalized((n, s)) => Transformation::NegativeInternalized((c(n)?, *s)),
            })
        }
    }
}

// ---------------------------------------------------------------------------
// Elementary rules, modifications, perturbations
// ---------------------------------------------------------------------------

use crate::alg_expr::BoolExpr;
use crate::instantiation::{event_to_json, test_to_json, Event, Test};
use crate::matching::Place;
use crate::pattern::{id_to_yojson, Id};
use kappa_ds::error::KResult;
use kappa_ds::loc::yojson_of_annoted;
use kappa_ds::nbr::Nbr;
use transformation::Transformation;

/// `Primitives.alg_expr = (Pattern.id array list, int) Alg_expr.e`.
pub type PAlgExpr = AlgExpr<Vec<Vec<Id>>, usize>;
/// `(Pattern.id array list, int) Alg_expr.bool`.
pub type PBoolExpr = BoolExpr<Vec<Vec<Id>>, usize>;
/// `alg_expr print_expr`.
pub type PPrintExpr = PrintExpr<PAlgExpr>;

/// `Primitives.elementary_rule`.
#[derive(Debug, Clone, PartialEq)]
pub struct ElementaryRule {
    pub rate: Annoted<PAlgExpr>,
    pub unary_rate: Option<(Annoted<PAlgExpr>, Option<PAlgExpr>)>,
    /// id -> cc
    pub connected_components: Vec<Id>,
    pub removed: Vec<Transformation<Place>>,
    pub inserted: Vec<Transformation<Place>>,
    pub delta_tokens: Vec<(Annoted<PAlgExpr>, usize)>,
    /// `0` means generated for a perturbation (or an initial state).
    pub syntactic_rule: usize,
    pub instantiations: Event<Place>,
}

/// `Primitives.modification`.
#[derive(Debug, Clone, PartialEq)]
pub enum Modification {
    IterRule(Annoted<PAlgExpr>, Box<ElementaryRule>),
    Update(usize, Annoted<PAlgExpr>),
    Snapshot(bool, Vec<PPrintExpr>),
    Stop(Vec<PPrintExpr>),
    Cflow(Option<String>, Vec<Id>, Vec<Vec<Test<Place>>>),
    Din(DinKind, Vec<PPrintExpr>),
    DinOff(Vec<PPrintExpr>),
    CflowOff(Option<String>, Vec<Id>),
    PlotEntry,
    /// `PRINT (file, text)`
    Print(Vec<PPrintExpr>, Vec<PPrintExpr>),
    Species(Vec<PPrintExpr>, Vec<Id>, Vec<Vec<Test<Place>>>),
    SpeciesOff(Vec<PPrintExpr>),
}

/// `Primitives.perturbation`.
#[derive(Debug, Clone, PartialEq)]
pub struct Perturbation {
    pub alarm: Option<Nbr>,
    pub precondition: Annoted<PBoolExpr>,
    pub effect: Vec<Modification>,
    pub repeat: Annoted<PBoolExpr>,
    pub needs_backtrack: bool,
}

fn mix_json(m: &[Vec<Id>]) -> Json {
    Json::List(m.iter().map(|a| Json::List(a.iter().map(|&i| id_to_yojson(i)).collect())).collect())
}

fn id_json(i: &usize) -> Json {
    Json::Int(*i as i64)
}

fn ids_json(ids: &[Id]) -> Json {
    Json::List(ids.iter().map(|&i| id_to_yojson(i)).collect())
}

/// `Primitives.alg_expr_to_yojson ~filenames`.
pub fn alg_expr_to_yojson(files: &[String], e: &PAlgExpr) -> Json {
    crate::alg_expr::e_to_yojson(files, &|m: &Vec<Vec<Id>>| mix_json(m), &id_json, e)
}

/// `Loc.yojson_of_annoted (alg_expr_to_yojson ~filenames)`.
pub fn annoted_alg_expr_to_yojson(files: &[String], e: &Annoted<PAlgExpr>) -> Json {
    yojson_of_annoted(files, e, |x| alg_expr_to_yojson(files, x))
}

/// `Primitives.bool_expr_to_yojson ~filenames`, annotated.
pub fn annoted_bool_expr_to_yojson(files: &[String], e: &Annoted<PBoolExpr>) -> Json {
    yojson_of_annoted(files, e, |x| crate::alg_expr::bool_to_yojson(files, &|m: &Vec<Vec<Id>>| mix_json(m), &id_json, x))
}

/// `Primitives.rule_to_yojson ~filenames`.
pub fn rule_to_yojson(files: &[String], r: &ElementaryRule) -> Json {
    smart_assoc(vec![
        ("rate", annoted_alg_expr_to_yojson(files, &r.rate)),
        (
            "unary_rate",
            kappa_ds::json::of_option(&r.unary_rate, |(x, d)| {
                kappa_ds::json::of_pair(
                    annoted_alg_expr_to_yojson(files, x),
                    kappa_ds::json::of_option(d, |d| alg_expr_to_yojson(files, d)),
                )
            }),
        ),
        ("connected_components", ids_json(&r.connected_components)),
        ("removed", Json::List(r.removed.iter().map(|t| t.to_yojson()).collect())),
        ("inserted", Json::List(r.inserted.iter().map(|t| t.to_yojson()).collect())),
        (
            "delta_tokens",
            Json::List(
                r.delta_tokens
                    .iter()
                    .map(|(e, t)| Json::assoc(vec![("val", annoted_alg_expr_to_yojson(files, e)), ("tok", id_json(t))]))
                    .collect(),
            ),
        ),
        ("syntactic_rule", Json::Int(r.syntactic_rule as i64)),
        ("instantiations", event_to_json(&|p: &Place| p.to_yojson(), &r.instantiations)),
    ])
}

/// `JsonUtil.smart_assoc`: drops `null`, `{}` and `[]` fields.
fn smart_assoc(l: Vec<(&str, Json)>) -> Json {
    Json::assoc(
        l.into_iter()
            .filter(|(_, v)| !matches!(v, Json::Null) && !matches!(v, Json::Assoc(a) if a.is_empty())
                && !matches!(v, Json::List(a) if a.is_empty()))
            .collect(),
    )
}

fn print_t_expr_to_yojson(files: &[String], p: &PPrintExpr) -> Json {
    print_expr_to_yojson(files, &|m: &Vec<Vec<Id>>| mix_json(m), &id_json, p)
}

fn pexprs(files: &[String], l: &[PPrintExpr]) -> Json {
    Json::List(l.iter().map(|p| print_t_expr_to_yojson(files, p)).collect())
}

fn tests_json(t: &[Vec<Test<Place>>]) -> Json {
    let f = |p: &Place| p.to_yojson();
    Json::List(t.iter().map(|l| Json::List(l.iter().map(|x| test_to_json(&f, x)).collect())).collect())
}

/// `Primitives.modification_to_yojson ~filenames`.
pub fn modification_to_yojson(files: &[String], m: &Modification) -> Json {
    let act = |s: &str| Json::str(s);
    let name = |n: &Option<String>| kappa_ds::json::of_option(n, |s| Json::str(s.as_str()));
    match m {
        Modification::IterRule(n, r) => Json::assoc(vec![
            ("action", act("ITER")),
            ("repeats", annoted_alg_expr_to_yojson(files, n)),
            ("rule", rule_to_yojson(files, r)),
        ]),
        Modification::Update(v, e) => Json::assoc(vec![
            ("action", act("UPDATE")),
            ("var", id_json(v)),
            ("value", annoted_alg_expr_to_yojson(files, e)),
        ]),
        Modification::Snapshot(raw, f) => smart_assoc(vec![
            ("action", act("SNAPSHOT")),
            ("raw", Json::Bool(*raw)),
            ("file", pexprs(files, f)),
        ]),
        Modification::Stop(f) => smart_assoc(vec![("action", act("STOP")), ("file", pexprs(files, f))]),
        Modification::Cflow(n, ids, tests) => smart_assoc(vec![
            ("action", act("CFLOW")),
            ("name", name(n)),
            ("pattern", ids_json(ids)),
            ("tests", tests_json(tests)),
        ]),
        Modification::CflowOff(n, ids) => {
            Json::assoc(vec![("action", act("CFLOWOFF")), ("name", name(n)), ("pattern", ids_json(ids))])
        }
        Modification::Din(k, f) => {
            Json::assoc(vec![("action", act("DIN")), ("kind", k.to_yojson()), ("file", pexprs(files, f))])
        }
        Modification::DinOff(f) => smart_assoc(vec![("action", act("DINOFF")), ("file", pexprs(files, f))]),
        Modification::PlotEntry => Json::assoc(vec![("action", act("PLOTNOW"))]),
        Modification::Print(f, t) => {
            Json::assoc(vec![("action", act("PRINT")), ("text", pexprs(files, t)), ("file", pexprs(files, f))])
        }
        Modification::Species(f, ids, tests) => smart_assoc(vec![
            ("action", act("SPECIES")),
            ("file", pexprs(files, f)),
            ("pattern", ids_json(ids)),
            ("tests", tests_json(tests)),
        ]),
        Modification::SpeciesOff(f) => Json::assoc(vec![("action", act("SPECIES_OFF")), ("file", pexprs(files, f))]),
    }
}

/// `Primitives.perturbation_to_yojson ~filenames`.
pub fn perturbation_to_yojson(files: &[String], p: &Perturbation) -> Json {
    Json::assoc(vec![
        ("alarm", kappa_ds::json::of_option(&p.alarm, |n| n.to_yojson())),
        ("condition", annoted_bool_expr_to_yojson(files, &p.precondition)),
        ("effect", Json::List(p.effect.iter().map(|m| modification_to_yojson(files, m)).collect())),
        ("repeat", annoted_bool_expr_to_yojson(files, &p.repeat)),
        ("needs_backtrack", Json::Bool(p.needs_backtrack)),
    ])
}

/// `Primitives.exists_modification check l`.
pub fn exists_modification(check: impl Fn(&Modification) -> bool, l: &[Perturbation]) -> bool {
    l.iter().any(|p| p.effect.iter().any(&check))
}

/// A fallible `alg_expr Loc.annoted -> alg_expr Loc.annoted` map.
pub type MapAlg<'a> = dyn FnMut(&Annoted<PAlgExpr>) -> KResult<Annoted<PAlgExpr>> + 'a;
/// A fallible map on annotated boolean expressions.
pub type MapBool<'a> = dyn FnMut(&Annoted<PBoolExpr>) -> KResult<Annoted<PBoolExpr>> + 'a;

/// `Primitives.map_expr_rule f x` (fields mapped right to left:
/// `delta_tokens`, `unary_rate`, `rate`).
pub fn map_expr_rule(f: &mut MapAlg, x: &ElementaryRule) -> KResult<ElementaryRule> {
    let delta_tokens = x.delta_tokens.iter().map(|(e, t)| Ok((f(e)?, *t))).collect::<KResult<Vec<_>>>()?;
    let unary_rate = match &x.unary_rate {
        None => None,
        Some((e, d)) => Some((f(e)?, d.clone())),
    };
    let rate = f(&x.rate)?;
    Ok(ElementaryRule {
        rate,
        unary_rate,
        connected_components: x.connected_components.clone(),
        removed: x.removed.clone(),
        inserted: x.inserted.clone(),
        delta_tokens,
        syntactic_rule: x.syntactic_rule,
        instantiations: x.instantiations.clone(),
    })
}

fn map_expr_print(f: &mut MapAlg, x: &[PPrintExpr]) -> KResult<Vec<PPrintExpr>> {
    x.iter()
        .map(|p| match p {
            PrintExpr::StrPexpr(_) => Ok(p.clone()),
            PrintExpr::AlgPexpr(e) => Ok(PrintExpr::AlgPexpr(f(e)?)),
        })
        .collect()
}

/// `Primitives.map_expr_modification f` (constructor arguments mapped right
/// to left).
pub fn map_expr_modification(f: &mut MapAlg, m: &Modification) -> KResult<Modification> {
    Ok(match m {
        Modification::IterRule(e, r) => {
            let r = map_expr_rule(f, r)?;
            Modification::IterRule(f(e)?, Box::new(r))
        }
        Modification::Update(i, e) => Modification::Update(*i, f(e)?),
        Modification::Snapshot(raw, p) => Modification::Snapshot(*raw, map_expr_print(f, p)?),
        Modification::Stop(p) => Modification::Stop(map_expr_print(f, p)?),
        Modification::Print(fname, p) => {
            let p = map_expr_print(f, p)?;
            Modification::Print(map_expr_print(f, fname)?, p)
        }
        Modification::Din(b, p) => Modification::Din(*b, map_expr_print(f, p)?),
        Modification::DinOff(p) => Modification::DinOff(map_expr_print(f, p)?),
        Modification::Cflow(..) | Modification::CflowOff(..) | Modification::SpeciesOff(_) | Modification::PlotEntry => {
            m.clone()
        }
        Modification::Species(p, x, t) => Modification::Species(map_expr_print(f, p)?, x.clone(), t.clone()),
    })
}

/// `Primitives.map_expr_perturbation f_alg f_bool x` (`repeat`, then
/// `effect`, then `precondition`).
pub fn map_expr_perturbation(f_alg: &mut MapAlg, f_bool: &mut MapBool, x: &Perturbation) -> KResult<Perturbation> {
    let repeat = f_bool(&x.repeat)?;
    let effect = x.effect.iter().map(|m| map_expr_modification(f_alg, m)).collect::<KResult<Vec<_>>>()?;
    let precondition = f_bool(&x.precondition)?;
    Ok(Perturbation { alarm: x.alarm, precondition, effect, repeat, needs_backtrack: x.needs_backtrack })
}

// ---------------------------------------------------------------------------
// Readers (`rule_of_yojson`, `modification_of_yojson`,
// `perturbation_of_yojson`), for `Model.of_yojson`. Evaluation order as in
// OCaml: record fields in reverse order of the type definition, the
// components of a tuple or a constructor right to left, `List.map` first to
// last, `JsonUtil.to_list` last to first. Integers are taken as they are
// (negative ones wrapped in `usize`).
// ---------------------------------------------------------------------------

use kappa_ds::json_read::{
    assoc_nf, catch_nf, member, to_array, to_int, to_list, to_option, to_string as json_to_string,
};

/// `Pattern.id_of_yojson` (any integer)
fn id_of(j: &Json) -> JResult<Id> {
    match j {
        Json::Int(i) => Ok(*i as usize),
        x => Err(type_error("Not a pattern id", x)),
    }
}

/// `JsonUtil.to_list (JsonUtil.to_array Pattern.id_of_yojson)`
fn mix_of(j: &Json) -> JResult<Vec<Vec<Id>>> {
    to_list(j, |x| to_array(x, id_of))
}

/// `JsonUtil.to_int ?error_msg:None`
fn var_of(j: &Json) -> JResult<usize> {
    to_int(j).map(|i| i as usize)
}

/// `Primitives.alg_expr_of_yojson ~filenames`
pub fn alg_expr_of_yojson(filenames: &[Rc<str>], j: &Json) -> JResult<PAlgExpr> {
    crate::alg_expr::e_of_yojson(filenames, &mix_of, &var_of, j)
}

/// `Loc.annoted_of_yojson ~filenames (alg_expr_of_yojson ~filenames)`
pub fn annoted_alg_expr_of_yojson(filenames: &[Rc<str>], j: &Json) -> JResult<Annoted<PAlgExpr>> {
    annoted_e_of_yojson(filenames, &mix_of, &var_of, j)
}

/// `Loc.annoted_of_yojson ~filenames (bool_expr_of_yojson ~filenames)`
pub fn annoted_bool_expr_of_yojson(filenames: &[Rc<str>], j: &Json) -> JResult<Annoted<PBoolExpr>> {
    crate::alg_expr::annoted_bool_of_yojson(filenames, &mix_of, &var_of, j)
}

/// `print_t_expr_of_yojson ~filenames`
pub fn print_t_expr_of_yojson(filenames: &[Rc<str>], j: &Json) -> JResult<PPrintExpr> {
    print_expr_of_yojson(filenames, &mix_of, &var_of, j)
}

impl Transformation<Place> {
    /// `Transformation.of_yojson`
    pub fn of_yojson(j: &Json) -> JResult<Self> {
        if let Json::Assoc(l) = j {
            if let [(k, v)] = l.as_slice() {
                match (k.as_str(), v) {
                    ("Agent", a) => return Ok(Transformation::Agent(Place::of_yojson(a)?)),
                    (k, Json::List(p)) => match (k, p.as_slice()) {
                        ("Freed", [a, Json::Int(s)]) => {
                            return Ok(Transformation::Freed((Place::of_yojson(a)?, *s as usize)))
                        }
                        ("Linked", [a, Json::Int(s), b, Json::Int(t)]) => {
                            let b = Place::of_yojson(b)?;
                            return Ok(Transformation::Linked((Place::of_yojson(a)?, *s as usize), (b, *t as usize)));
                        }
                        ("NegativeWhatEver", [a, Json::Int(s)]) => {
                            return Ok(Transformation::NegativeWhatEver((Place::of_yojson(a)?, *s as usize)))
                        }
                        ("PositiveInternalized", [a, Json::Int(s), Json::Int(i)]) => {
                            return Ok(Transformation::PositiveInternalized(
                                Place::of_yojson(a)?,
                                *s as usize,
                                *i as usize,
                            ))
                        }
                        ("NegativeInternalized", [a, Json::Int(s)]) => {
                            return Ok(Transformation::NegativeInternalized((Place::of_yojson(a)?, *s as usize)))
                        }
                        _ => {}
                    },
                    _ => {}
                }
            }
        }
        Err(type_error("Invalid agent", j))
    }
}

/// `Primitives.rule_of_yojson ~filenames`
pub fn rule_of_yojson(filenames: &[Rc<str>], r: &Json) -> JResult<ElementaryRule> {
    const MSG: &str = "Not a correct elementary rule";
    let Json::Assoc(l) = r else { return Err(type_error(MSG, r)) };
    let res = (|| {
        let instantiations =
            crate::instantiation::event_of_json(&Place::of_yojson, assoc_nf(l, "instantiations")?)?;
        let syntactic_rule = to_int(assoc_nf(l, "syntactic_rule")?)? as usize;
        let delta_tokens = to_list(member("delta_tokens", r)?, |x| {
            // `JsonUtil.to_pair ~lab1:"val" ~lab2:"tok"`
            const PMSG: &str = "Not a correct `pair`: couldn't import from json.";
            match x {
                Json::Assoc(p) if p.len() == 2 => catch_nf(
                    (|| {
                        let t = var_of(assoc_nf(p, "tok")?)?;
                        let v = annoted_alg_expr_of_yojson(filenames, assoc_nf(p, "val")?)?;
                        Ok((v, t))
                    })(),
                    PMSG,
                    x,
                ),
                x => Err(type_error(PMSG, x)),
            }
        })?;
        let inserted = to_list(member("inserted", r)?, Transformation::of_yojson)?;
        let removed = to_list(member("removed", r)?, Transformation::of_yojson)?;
        let connected_components = to_array(member("connected_components", r)?, id_of)?;
        let unary_rate = to_option(member("unary_rate", r)?, |x| {
            kappa_ds::json_read::to_pair(
                x,
                |a| annoted_alg_expr_of_yojson(filenames, a),
                |b| to_option(b, |b| alg_expr_of_yojson(filenames, b)),
            )
        })?;
        let rate = annoted_alg_expr_of_yojson(filenames, assoc_nf(l, "rate")?)?;
        Ok(ElementaryRule {
            rate,
            unary_rate,
            connected_components,
            removed,
            inserted,
            delta_tokens,
            syntactic_rule,
            instantiations,
        })
    })();
    catch_nf(res, MSG, r)
}

/// `[(k1, v1); ...]` is a permutation of the keys of `spec` (distinct);
/// the values in `spec` order
fn perm<'a, const N: usize>(l: &'a [(String, Json)], spec: [&str; N]) -> Option<[&'a Json; N]> {
    if l.len() != N {
        return None;
    }
    let mut out: [Option<&Json>; N] = [None; N];
    for (k, v) in l {
        let i = spec.iter().position(|s| s == k)?;
        if out[i].is_some() {
            return None;
        }
        out[i] = Some(v);
    }
    let mut r: [&Json; N] = [&Json::Null; N];
    for (o, x) in r.iter_mut().zip(out) {
        *o = x?;
    }
    Some(r)
}

fn is_str(j: &Json, s: &str) -> bool {
    matches!(j, Json::String(t) if t == s)
}

/// `Primitives.modification_of_yojson ~filenames` (OCaml lists every
/// permutation of the fields of each case; the cases are tried in order)
pub fn modification_of_yojson(filenames: &[Rc<str>], j: &Json) -> JResult<Modification> {
    let pexprs = |l: &[Json]| l.iter().map(|x| print_t_expr_of_yojson(filenames, x)).collect::<JResult<Vec<_>>>();
    let pattern = |x: &Json| to_array(member("pattern", x)?, id_of);
    let tests = |x: &Json| {
        to_list(member("tests", x)?, |y| to_list(y, |t| crate::instantiation::test_of_json(&Place::of_yojson, t)))
    };
    let name = |x: &Json| to_option(member("name", x)?, json_to_string);
    if let Json::Assoc(l) = j {
        let act = |v: &Json, s: &str| is_str(v, s);
        // PRINT, file a list
        if let Some([a, Json::List(f), Json::List(t)]) = perm(l, ["action", "file", "text"]) {
            if act(a, "PRINT") {
                let t = pexprs(t)?;
                return Ok(Modification::Print(pexprs(f)?, t));
            }
        }
        if let Some([a, Json::Null, Json::List(t)]) = perm(l, ["action", "file", "text"]) {
            if act(a, "PRINT") {
                return Ok(Modification::Print(Vec::new(), pexprs(t)?));
            }
        }
        if let Some([a, Json::List(t)]) = perm(l, ["action", "text"]) {
            if act(a, "PRINT") {
                return Ok(Modification::Print(Vec::new(), pexprs(t)?));
            }
        }
        if let Some([a, Json::List(f), kind]) = perm(l, ["action", "file", "kind"]) {
            if act(a, "DIN") {
                let f = pexprs(f)?;
                return Ok(Modification::Din(DinKind::of_yojson(kind)?, f));
            }
        }
        if let Some([a, Json::Int(v), e]) = perm(l, ["action", "var", "value"]) {
            if act(a, "UPDATE") {
                return Ok(Modification::Update(*v as usize, annoted_alg_expr_of_yojson(filenames, e)?));
            }
        }
        if let Some([a, n, r]) = perm(l, ["action", "repeats", "rule"]) {
            if act(a, "ITER") {
                let r = rule_of_yojson(filenames, r)?;
                return Ok(Modification::IterRule(annoted_alg_expr_of_yojson(filenames, n)?, Box::new(r)));
            }
        }
        if let Some([a]) = perm(l, ["action"]) {
            if act(a, "PLOTNOW") {
                return Ok(Modification::PlotEntry);
            }
        }
        if let Some([a, Json::List(f)]) = perm(l, ["action", "file"]) {
            if act(a, "DINOFF") {
                return Ok(Modification::DinOff(pexprs(f)?));
            }
        }
        if let Some([a, Json::Null]) = perm(l, ["action", "file"]) {
            if act(a, "DINOFF") {
                return Ok(Modification::DinOff(Vec::new()));
            }
        }
        if let Some([a]) = perm(l, ["action"]) {
            if act(a, "DINOFF") {
                return Ok(Modification::DinOff(Vec::new()));
            }
        }
        if let Some([a, Json::List(f)]) = perm(l, ["action", "file"]) {
            if act(a, "SNAPSHOT") {
                return Ok(Modification::Snapshot(false, pexprs(f)?));
            }
        }
        if let Some([a, Json::Bool(raw), Json::List(f)]) = perm(l, ["action", "raw", "file"]) {
            if act(a, "SNAPSHOT") {
                return Ok(Modification::Snapshot(*raw, pexprs(f)?));
            }
        }
        if let Some([a, Json::Bool(raw), Json::Null]) = perm(l, ["action", "raw", "file"]) {
            if act(a, "SNAPSHOT") {
                return Ok(Modification::Snapshot(*raw, Vec::new()));
            }
        }
        if let Some([a, Json::Bool(raw)]) = perm(l, ["action", "raw"]) {
            if act(a, "SNAPSHOT") {
                return Ok(Modification::Snapshot(*raw, Vec::new()));
            }
        }
        if let Some([a, Json::Null]) = perm(l, ["action", "file"]) {
            if act(a, "SNAPSHOT") {
                return Ok(Modification::Snapshot(false, Vec::new()));
            }
        }
        if let Some([a]) = perm(l, ["action"]) {
            if act(a, "SNAPSHOT") {
                return Ok(Modification::Snapshot(false, Vec::new()));
            }
        }
        if let Some([a, Json::List(f)]) = perm(l, ["action", "file"]) {
            if act(a, "STOP") {
                return Ok(Modification::Stop(pexprs(f)?));
            }
        }
        if let Some([a, Json::Null]) = perm(l, ["action", "file"]) {
            if act(a, "STOP") {
                return Ok(Modification::Stop(Vec::new()));
            }
        }
        if let Some([a]) = perm(l, ["action"]) {
            if act(a, "STOP") {
                return Ok(Modification::Stop(Vec::new()));
            }
        }
        let action = member("action", j)?;
        if act(action, "CFLOW") {
            let t = tests(j)?;
            let p = pattern(j)?;
            return Ok(Modification::Cflow(name(j)?, p, t));
        }
        if act(action, "CFLOWOFF") {
            let p = pattern(j)?;
            return Ok(Modification::CflowOff(name(j)?, p));
        }
        if let Some([a, p]) = perm(l, ["action", "file"]) {
            if act(a, "SPECIES_OFF") {
                return Ok(Modification::SpeciesOff(to_list(p, |x| print_t_expr_of_yojson(filenames, x))?));
            }
        }
        if act(action, "SPECIES") {
            let t = tests(j)?;
            let p = pattern(j)?;
            let f = to_list(member("file", j)?, |x| print_t_expr_of_yojson(filenames, x))?;
            return Ok(Modification::Species(f, p, t));
        }
    }
    Err(type_error("Invalid modification", j))
}

/// `Primitives.perturbation_of_yojson ~filenames`
pub fn perturbation_of_yojson(filenames: &[Rc<str>], j: &Json) -> JResult<Perturbation> {
    const MSG: &str = "Invalid perturbation";
    match j {
        Json::Assoc(l) if l.len() == 5 => {
            let r = (|| {
                let needs_backtrack = match assoc_nf(l, "needs_backtrack")? {
                    Json::Bool(b) => *b,
                    x => return Err(type_error("Incorrect bool", x)),
                };
                let repeat = annoted_bool_expr_of_yojson(filenames, assoc_nf(l, "repeat")?)?;
                let effect = to_list(assoc_nf(l, "effect")?, |x| modification_of_yojson(filenames, x))?;
                let precondition = annoted_bool_expr_of_yojson(filenames, assoc_nf(l, "condition")?)?;
                let alarm = to_option(assoc_nf(l, "alarm")?, Nbr::of_yojson)?;
                Ok(Perturbation { alarm, precondition, effect, repeat, needs_backtrack })
            })();
            catch_nf(r, MSG, j)
        }
        x => Err(type_error(MSG, x)),
    }
}
