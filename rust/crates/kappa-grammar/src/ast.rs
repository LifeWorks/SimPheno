//! Port of `Ast` (core/grammar/ast.ml): the parsing AST types and the JSON
//! (de)serialisers reachable from `Ast.compil_to_json` / `Ast.compil_of_json`.
//!
//! Generic parameters follow OCaml's type parameters, except that the
//! phantom ones OCaml never uses are dropped: `'mixture` of `modif_expr`,
//! `perturbation` and `command`, and `'agent` of `instruction` and `compil`.
//!
//! All `compil` lists are kept in OCaml list order (head first). Note that
//! `Cst.append_to_ast_compil` *prepends*, so a parsed compil holds its items
//! in reverse source order, exactly like OCaml.
//!
//! JSON quirks reproduced (they make `compil_to_json` lossy, see the
//! `oracle_ast_json` test):
//! * (UB-10, fixed) an `Absent loc` agent serialises to `{"absent": loc}`
//!   (`null` when `loc` is dummy) and reads back with its location; `null`
//!   still reads as `Absent Loc.dummy`.
//! * `volumes` are not serialised (read back as `[]`).
//! * `JsonUtil.smart_assoc` drops `null`, `{}` and `[]` fields.
//! * `counter_sig_visible` is not serialised (read back as `From_original_ast`).

use kappa_ds::json::{of_bool, of_list, of_option, of_pair, of_triple, Json};
use kappa_ds::json_read::{
    assoc_nf, cant_import, catch_nf, failure, to_list_msg, to_triple_msg, yo_to_int, yo_to_string,
    annoted_of_yojson, exact_fields, member, of_map, string_annoted_of_json,
    string_option_annoted_of_json, to_array, to_int, to_json_bool, to_list, to_map, to_option, to_pair,
    to_string, to_triple, type_error, JResult,
};
use kappa_ds::loc::{string_annoted_to_json, string_option_annoted_to_json, yojson_of_annoted, Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_terms::alg_expr::{
    annoted_bool_of_yojson, annoted_bool_to_yojson, annoted_e_of_yojson, annoted_e_to_yojson, AlgExpr, BoolExpr,
};
use kappa_terms::counters_info::{CounterSig, Origin};
use kappa_terms::lkappa::{link_of_json, link_to_json, string_guard_option_of_json, string_guard_option_to_json, Guard, Link};
use kappa_terms::primitives::{print_expr_of_yojson, print_expr_to_yojson, DinKind, PrintExpr};
use kappa_ds::error::{KResult, KappaError};
use kappa_terms::alg_expr::print as alg_print;
use kappa_terms::lkappa::print_link;
use ocaml_compat::format::Formatter;
use std::collections::BTreeMap;
use std::rc::Rc;

// ---------------------------------------------------------------------------
// Types
// ---------------------------------------------------------------------------

/// `syntax_version`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum SyntaxVersion {
    V3,
    V4,
}

/// `Ast.merge_version`.
pub fn merge_version(a: SyntaxVersion, b: SyntaxVersion) -> SyntaxVersion {
    match (a, b) {
        (SyntaxVersion::V4, _) | (_, SyntaxVersion::V4) => SyntaxVersion::V4,
        (SyntaxVersion::V3, SyntaxVersion::V3) => SyntaxVersion::V3,
    }
}

/// `internal = string option Loc.annoted list`.
pub type Internal = Vec<Annoted<Option<String>>>;

/// `(string Loc.annoted, unit) LKappa.link`. The two names of a
/// `LNK_TYPE` (`s.A`) are boxed: that variant is rare, and inline it made
/// every link 128 B (now 24 B; `Annoted<PortLink>` 48 B).
pub type PortLink = Link<LinkEnd, ()>;

/// A site or agent name of a `LNK_TYPE` link.
pub type LinkEnd = Box<Annoted<String>>;

/// `Ast.port`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
///
/// Layout (S3): the two `*_mod` fields are boxed. They are `None` in almost
/// every site (always in a pattern without `/` modifications), and inline they
/// were 136 of the 256 bytes of a `Port`; boxed, a `Port` is 136 bytes.
pub struct Port {
    pub port_name: Annoted<String>,
    pub port_int: Internal,
    pub port_int_mod: Option<Box<Annoted<String>>>,
    pub port_link: Vec<Annoted<PortLink>>,
    pub port_link_mod: Option<Box<Option<Annoted<i64>>>>,
}

/// `Ast.counter_test`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CounterTest {
    Ceq(i64),
    Cgte(i64),
    Clte(i64),
    Cvar(String),
}

/// `Ast.counter`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Counter {
    pub counter_name: Annoted<String>,
    pub counter_test: Option<Annoted<CounterTest>>,
    pub counter_delta: Annoted<i64>,
}

/// `Ast.counter_sig_of_counter`.
pub fn counter_sig_of_counter(c: &Counter) -> CounterSig {
    let (counter_sig_min, counter_sig_default) = match &c.counter_test {
        Some((CounterTest::Ceq(i), loc)) => (Some((Some(*i), loc.clone())), *i),
        None | Some(_) => (None, 0),
    };
    let (i, loc) = &c.counter_delta;
    CounterSig {
        counter_sig_name: c.counter_name.clone(),
        counter_sig_min,
        counter_sig_max: Some((Some(*i), loc.clone())),
        counter_sig_default,
        counter_sig_visible: Origin::FromOriginalAst,
    }
}

/// `'counter Ast.site`.
///
/// Layout (S3): the counter is boxed (counters are rare, and `Counter` /
/// `CounterSig` are larger than a `Port`), so a `Site` is the size of a `Port`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Site<C> {
    Port(Port),
    Counter(Box<C>),
}

/// `Ast.agent_mod`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AgentMod {
    NoMod,
    Erase,
    Create,
}

/// `'counter Ast.parametric_agent`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ParametricAgent<C> {
    Present(Annoted<String>, Vec<Site<C>>, AgentMod),
    Absent(Loc),
}

pub type Agent = ParametricAgent<Counter>;
pub type AgentSig = ParametricAgent<CounterSig>;
pub type Mixture = Vec<Vec<Agent>>;

/// `(mixture, string) Alg_expr.e`.
pub type MixExpr = AlgExpr<Mixture, String>;
/// `((mixture, string) Alg_expr.e Loc.annoted * string Loc.annoted)`.
pub type TokenDelta = (Annoted<MixExpr>, Annoted<String>);
/// Rate with optional radius: `(e Loc.annoted * e Loc.annoted option)`.
pub type RateUn = (Annoted<MixExpr>, Option<Annoted<MixExpr>>);
/// `rate_un option`, boxed in `Rule`: the `{un}` rates are rare and were
/// 2 x 128 B inline in every rule.
pub type OptRateUn = Option<Box<RateUn>>;

/// `Ast.edit_notation`.
#[derive(Debug, Clone, PartialEq)]
pub struct EditNotation {
    pub mix: Mixture,
    pub delta_token: Vec<TokenDelta>,
}

/// `Ast.arrow_notation`.
#[derive(Debug, Clone, PartialEq)]
pub struct ArrowNotation {
    pub lhs: Mixture,
    pub rm_token: Vec<TokenDelta>,
    pub rhs: Mixture,
    pub add_token: Vec<TokenDelta>,
}

/// `Ast.rule_content`.
#[derive(Debug, Clone, PartialEq)]
pub enum RuleContent {
    Edit(EditNotation),
    Arrow(ArrowNotation),
}

/// `Ast.rule`.
#[derive(Debug, Clone, PartialEq)]
pub struct Rule {
    pub rewrite: RuleContent,
    pub bidirectional: bool,
    pub k_def: Annoted<MixExpr>,
    pub k_un: OptRateUn,
    pub k_op: Option<Annoted<MixExpr>>,
    pub k_op_un: OptRateUn,
}

/// `Ast.flip_label`.
pub fn flip_label(s: &str) -> String {
    format!("{s}_op")
}

/// `('pattern, 'id) Alg_expr.e Primitives.print_expr`.
pub type PExpr<P, Id> = PrintExpr<AlgExpr<P, Id>>;

/// `('pattern, 'mixture, 'id, 'rule) Ast.modif_expr` (without `'mixture`).
#[derive(Debug, Clone, PartialEq)]
pub enum ModifExpr<P, Id, R> {
    Apply(Annoted<AlgExpr<P, Id>>, Annoted<R>),
    Update(Annoted<Id>, Annoted<AlgExpr<P, Id>>),
    Stop(Vec<PExpr<P, Id>>),
    Snapshot(bool, Vec<PExpr<P, Id>>),
    Print(Vec<PExpr<P, Id>>, Vec<PExpr<P, Id>>),
    PlotEntry,
    CflowLabel(bool, Annoted<String>),
    CflowMix(bool, Annoted<P>),
    Din(DinKind, Vec<PExpr<P, Id>>),
    DinOff(Vec<PExpr<P, Id>>),
    SpeciesOf(bool, Vec<PExpr<P, Id>>, Annoted<P>),
}

/// The body of a perturbation: `(alarm, pre, effects, post)`.
pub type PerturbationBody<P, Id, R> = (
    Option<Nbr>,
    Option<Annoted<BoolExpr<P, Id>>>,
    Vec<ModifExpr<P, Id, R>>,
    Option<Annoted<BoolExpr<P, Id>>>,
);

/// `Ast.perturbation`.
pub type Perturbation<P, Id, R> = Annoted<PerturbationBody<P, Id, R>>;

/// `Ast.configuration`.
pub type Configuration = (Annoted<String>, Vec<Annoted<String>>);

/// `Ast.variable_def`.
pub type VariableDef<P, Id> = (Annoted<String>, Annoted<AlgExpr<P, Id>>);

/// `Ast.init_t`.
#[derive(Debug, Clone, PartialEq)]
pub enum InitT<Mx, Id> {
    InitMix(Annoted<Mx>),
    InitTok(Vec<Annoted<Id>>),
}

/// `Ast.init_statement`: `(guard, quantity, init_t)`.
pub type InitStatement<P, Mx, Id> = (Option<Guard<String>>, Annoted<AlgExpr<P, Id>>, InitT<Mx, Id>);

/// `Ast.instruction` (without the phantom `'agent`).
#[derive(Debug, Clone, PartialEq)]
pub enum Instruction<AS, P, Mx, Id, R> {
    Sig(AS),
    TokenSig(Annoted<String>),
    /// type, volume, parameter
    VolSig(String, f64, String),
    Init(InitStatement<P, Mx, Id>),
    Declare(VariableDef<P, Id>),
    /// for backward compatibility
    Obs(VariableDef<P, Id>),
    Plot(Annoted<AlgExpr<P, Id>>),
    Pert(Perturbation<P, Id, R>),
    Config(Configuration),
    /// label, guard, rule, is_in_working_set
    Rule(Option<Annoted<String>>, Option<Guard<String>>, Annoted<R>, bool),
    GuardParam(Annoted<String>, bool),
    Conflict(Annoted<String>, Annoted<String>, Annoted<String>),
    SequentialBond(Annoted<String>, Annoted<String>, Annoted<String>),
}

/// `Ast.command` (without `'mixture`).
#[derive(Debug, Clone, PartialEq)]
pub enum Command<P, Id, R> {
    Run(Annoted<BoolExpr<P, Id>>),
    Modify(Vec<ModifExpr<P, Id, R>>),
    Quit,
}

/// One entry of `compil.rules`: `(label, guard, rule)`.
pub type RuleDef<R> = (Option<Annoted<String>>, Option<Guard<String>>, Annoted<R>);

/// `Ast.compil` (without the phantom `'agent`). `Rs` is the container of
/// the rules: a `Vec` while parsing, an `Rc<[_]>` once compiled, where OCaml
/// shares the rule list with `Model.ast_rules`.
#[derive(Debug, Clone, PartialEq)]
pub struct Compil<AS, P, Mx, Id, R, Rs = Vec<RuleDef<R>>> {
    pub filenames: Vec<String>,
    pub variables: Vec<VariableDef<P, Id>>,
    pub signatures: Vec<AS>,
    pub rules: Rs,
    pub observables: Vec<Annoted<AlgExpr<P, Id>>>,
    pub init: Vec<InitStatement<P, Mx, Id>>,
    pub perturbations: Vec<Perturbation<P, Id, R>>,
    pub configurations: Vec<Configuration>,
    pub tokens: Vec<Annoted<String>>,
    pub volumes: Vec<(String, f64, String)>,
    /// `bool Mods.StringMap.t` (byte-wise key order = OCaml `String.compare`).
    pub guard_param_values: BTreeMap<String, bool>,
    pub conflicts: Vec<(Annoted<Id>, Annoted<Id>, Annoted<Id>)>,
    pub sequential_bonds: Vec<(Annoted<Id>, Annoted<Id>, Annoted<Id>)>,
}

impl<AS, P, Mx, Id, R, Rs: Default> Default for Compil<AS, P, Mx, Id, R, Rs> {
    fn default() -> Self {
        Compil {
            filenames: Vec::new(),
            variables: Vec::new(),
            signatures: Vec::new(),
            rules: Rs::default(),
            observables: Vec::new(),
            init: Vec::new(),
            perturbations: Vec::new(),
            configurations: Vec::new(),
            tokens: Vec::new(),
            volumes: Vec::new(),
            guard_param_values: BTreeMap::new(),
            conflicts: Vec::new(),
            sequential_bonds: Vec::new(),
        }
    }
}

pub type ParsingCompil = Compil<AgentSig, Mixture, Mixture, String, Rule>;
pub type ParsingInstruction = Instruction<AgentSig, Mixture, Mixture, String, Rule>;
pub type ParsingCommand = Command<Mixture, String, Rule>;
pub type ParsingModif = ModifExpr<Mixture, String, Rule>;
pub type ParsingPerturbation = Perturbation<Mixture, String, Rule>;
pub type ParsingInitStatement = InitStatement<Mixture, Mixture, String>;

/// `Ast.empty_compil`.
pub fn empty_compil() -> ParsingCompil {
    Compil::default()
}

fn with_mod(m: &Mixture, md: AgentMod) -> Mixture {
    m.iter()
        .map(|l| {
            l.iter()
                .map(|a| match a {
                    ParametricAgent::Absent(pos) => ParametricAgent::Absent(pos.clone()),
                    ParametricAgent::Present(n, s, _) => ParametricAgent::Present(n.clone(), s.clone(), md),
                })
                .collect()
        })
        .collect()
}

/// `Ast.to_erased_mixture`.
pub fn to_erased_mixture(m: &Mixture) -> Mixture {
    with_mod(m, AgentMod::Erase)
}

/// `Ast.to_created_mixture`.
pub fn to_created_mixture(m: &Mixture) -> Mixture {
    with_mod(m, AgentMod::Create)
}

// ---------------------------------------------------------------------------
// JSON helpers
// ---------------------------------------------------------------------------

/// The writer's file index (`"" :: compil.filenames`), see
/// `Loc::to_compact_yojson`.
pub type Files = [String];
/// The reader's file table (the `"filenames"` array).
pub type Names = [Rc<str>];

/// `JsonUtil.smart_assoc`: drops `null`, `{}` and `[]` fields.
pub fn smart_assoc(l: Vec<(&str, Json)>) -> Json {
    Json::assoc(
        l.into_iter()
            .filter(|(_, v)| !matches!(v, Json::Null) && !matches!(v, Json::Assoc(x) if x.is_empty())
                && !matches!(v, Json::List(x) if x.is_empty()))
            .collect(),
    )
}

#[allow(clippy::ptr_arg)] // used as `&dyn Fn(&String) -> Json`
fn str_json(s: &String) -> Json {
    Json::str(s.as_str())
}

fn int_json(i: &i64) -> Json {
    Json::Int(*i)
}

/// `Loc.yojson_of_annoted ~filenames JsonUtil.of_string`.
fn sa(files: &Files, x: &Annoted<String>) -> Json {
    string_annoted_to_json(files, x)
}

fn sa_of(names: &Names, j: &Json) -> JResult<Annoted<String>> {
    string_annoted_of_json(names, j)
}

// ---------------------------------------------------------------------------
// Sites and agents
// ---------------------------------------------------------------------------

/// `Ast.counter_test_to_json`.
pub fn counter_test_to_json(t: &CounterTest) -> Json {
    let (test, v) = match t {
        CounterTest::Ceq(x) => ("eq", Json::Int(*x)),
        CounterTest::Cgte(x) => ("gte", Json::Int(*x)),
        CounterTest::Clte(x) => ("lte", Json::Int(*x)),
        CounterTest::Cvar(x) => ("eq", Json::str(x.as_str())),
    };
    Json::assoc(vec![("test", Json::str(test)), ("val", v)])
}

/// `Ast.counter_test_of_json`.
pub fn counter_test_of_json(j: &Json) -> JResult<CounterTest> {
    if let Some([Json::String(t), v]) = exact_fields(j, ["test", "val"]) {
        match (t.as_str(), v) {
            ("eq", Json::Int(x)) => return Ok(CounterTest::Ceq(*x)),
            ("gte", Json::Int(x)) => return Ok(CounterTest::Cgte(*x)),
            ("lte", Json::Int(x)) => return Ok(CounterTest::Clte(*x)),
            ("eq", Json::String(x)) => return Ok(CounterTest::Cvar(x.clone())),
            _ => {}
        }
    }
    Err(type_error("Incorrect counter test", j))
}

fn port_link_to_json(files: &Files, l: &PortLink) -> Json {
    link_to_json(&|_, p: &LinkEnd| sa(files, p), &|a: &LinkEnd| sa(files, a), &|_: &()| Vec::new(), l)
}

fn port_link_of_json(names: &Names, j: &Json) -> JResult<PortLink> {
    link_of_json(&|_, p| sa_of(names, p).map(Box::new), &|a| sa_of(names, a).map(Box::new), &|_| Ok(()), j)
}

/// `Ast.port_to_json`.
pub fn port_to_json(files: &Files, p: &Port) -> Json {
    let mod_l = of_option(&p.port_link_mod, |m| match &**m {
        None => Json::str("FREE"),
        Some(x) => yojson_of_annoted(files, x, int_json),
    });
    let mod_i = of_option(&p.port_int_mod, |x| sa(files, x));
    smart_assoc(vec![
        ("port_name", sa(files, &p.port_name)),
        (
            "port_int",
            smart_assoc(vec![
                ("state", of_list(&p.port_int, |x| string_option_annoted_to_json(files, x))),
                ("mod", mod_i),
            ]),
        ),
        (
            "port_link",
            smart_assoc(vec![
                (
                    "state",
                    of_list(&p.port_link, |x| yojson_of_annoted(files, x, |l| port_link_to_json(files, l))),
                ),
                ("mod", mod_l),
            ]),
        ),
    ])
}

/// `Ast.build_port_of_json`.
pub fn build_port_of_json<C>(names: &Names, n: &Json, i: &Json, l: &Json) -> JResult<Site<C>> {
    let mod_l = |m: &Json| {
        to_option(m, |x| match x {
            Json::String(s) if s == "FREE" => Ok(None),
            x => annoted_of_yojson(names, x, to_int).map(Some),
        })
    };
    let mod_i = |m: &Json| to_option(m, |x| sa_of(names, x));
    let states_i = |s: &Json| to_list(s, |x| string_option_annoted_of_json(names, x));
    let states_l = |s: &Json| to_list(s, |x| annoted_of_yojson(names, x, |y| port_link_of_json(names, y)));
    let empty = |x: &Json| matches!(x, Json::Null) || matches!(x, Json::Assoc(v) if v.is_empty());
    let (port_int, port_int_mod) = if empty(i) {
        (Vec::new(), None)
    } else if let Some([s]) = exact_fields(i, ["state"]) {
        (states_i(s)?, None)
    } else if let Some([m]) = exact_fields(i, ["mod"]) {
        (Vec::new(), mod_i(m)?.map(Box::new))
    } else if let Some([s, m]) = exact_fields(i, ["state", "mod"]) {
        let m = mod_i(m)?.map(Box::new);
        (states_i(s)?, m)
    } else {
        return Err(type_error("Not internal states", i));
    };
    let (port_link, port_link_mod) = if empty(l) {
        (Vec::new(), None)
    } else if let Some([s]) = exact_fields(l, ["state"]) {
        (states_l(s)?, None)
    } else if let Some([m]) = exact_fields(l, ["mod"]) {
        (Vec::new(), mod_l(m)?.map(Box::new))
    } else if let Some([s, m]) = exact_fields(l, ["state", "mod"]) {
        let m = mod_l(m)?.map(Box::new);
        (states_l(s)?, m)
    } else {
        return Err(type_error("Not link states", i));
    };
    Ok(Site::Port(Port { port_name: sa_of(names, n)?, port_int, port_int_mod, port_link, port_link_mod }))
}

/// The port cases shared by `site_of_json` and `site_sig_of_json`.
fn port_of_json<C>(names: &Names, j: &Json) -> Option<JResult<Site<C>>> {
    const NULL: Json = Json::Null;
    if let Some([n, i, l]) = exact_fields(j, ["port_name", "port_int", "port_link"]) {
        Some(build_port_of_json(names, n, i, l))
    } else if let Some([n, i]) = exact_fields(j, ["port_name", "port_int"]) {
        Some(build_port_of_json(names, n, i, &NULL))
    } else if let Some([n, l]) = exact_fields(j, ["port_name", "port_link"]) {
        Some(build_port_of_json(names, n, &NULL, l))
    } else {
        exact_fields(j, ["port_name"]).map(|[n]| build_port_of_json(names, n, &NULL, &NULL))
    }
}

/// `Ast.site_sig_of_json`.
pub fn site_sig_of_json(names: &Names, j: &Json) -> JResult<Site<CounterSig>> {
    if let Some([n, min, max, default]) =
        exact_fields(j, ["counter_sig_name", "counter_min", "counter_max", "counter_default"])
    {
        // Yojson.Basic.Util readers; the record right to left
        let bound = |x: &Json| to_option(x, |y| annoted_of_yojson(names, y, |z| to_option(z, yo_to_int)));
        let counter_sig_default = yo_to_int(default)?;
        let counter_sig_max = bound(max)?;
        let counter_sig_min = bound(min)?;
        return Ok(Site::Counter(Box::new(CounterSig {
            counter_sig_name: annoted_of_yojson(names, n, yo_to_string)?,
            counter_sig_min,
            counter_sig_max,
            counter_sig_default,
            counter_sig_visible: Origin::FromOriginalAst,
        })));
    }
    port_of_json(names, j).unwrap_or_else(|| Err(type_error("Not an AST agent", j)))
}

/// `Ast.site_of_json`.
pub fn site_of_json(names: &Names, j: &Json) -> JResult<Site<Counter>> {
    if let Some([n, t, d]) = exact_fields(j, ["counter_name", "counter_test", "counter_delta"]) {
        let counter_delta = annoted_of_yojson(names, d, yo_to_int)?;
        let counter_test = to_option(t, |x| annoted_of_yojson(names, x, counter_test_of_json))?;
        return Ok(Site::Counter(Box::new(Counter {
            counter_name: annoted_of_yojson(names, n, yo_to_string)?,
            counter_test,
            counter_delta,
        })));
    }
    port_of_json(names, j).unwrap_or_else(|| Err(type_error("Not an AST agent", j)))
}

/// `Ast.counter_to_json`.
pub fn counter_to_json(files: &Files, c: &Counter) -> Json {
    Json::assoc(vec![
        ("counter_name", sa(files, &c.counter_name)),
        ("counter_test", of_option(&c.counter_test, |t| yojson_of_annoted(files, t, counter_test_to_json))),
        ("counter_delta", yojson_of_annoted(files, &c.counter_delta, int_json)),
    ])
}

/// `Ast.counter_sig_to_json`.
pub fn counter_sig_to_json(files: &Files, c: &CounterSig) -> Json {
    let bound = |b: &Option<Annoted<Option<i64>>>| {
        of_option(b, |x| yojson_of_annoted(files, x, |o| of_option(o, int_json)))
    };
    Json::assoc(vec![
        ("counter_sig_name", sa(files, &c.counter_sig_name)),
        ("counter_min", bound(&c.counter_sig_min)),
        ("counter_max", bound(&c.counter_sig_max)),
        ("counter_default", Json::Int(c.counter_sig_default)),
    ])
}

/// `Ast.site_to_json ~counter_to_json`.
pub fn site_to_json<C>(files: &Files, counter_to_json: &dyn Fn(&Files, &C) -> Json, s: &Site<C>) -> Json {
    match s {
        Site::Port(p) => port_to_json(files, p),
        Site::Counter(c) => counter_to_json(files, &**c),
    }
}

/// `Ast.agent_mod_to_yojson`.
pub fn agent_mod_to_yojson(m: AgentMod) -> Json {
    Json::str(match m {
        AgentMod::Create => "created",
        AgentMod::Erase => "erase",
        AgentMod::NoMod => "no_mod",
    })
}

/// `Ast.agent_mod_of_yojson`.
pub fn agent_mod_of_yojson(j: &Json) -> JResult<AgentMod> {
    match j {
        Json::String(s) if s == "created" => Ok(AgentMod::Create),
        Json::String(s) if s == "erase" => Ok(AgentMod::Erase),
        Json::String(s) if s == "no_mod" => Ok(AgentMod::NoMod),
        x => Err(type_error("Incorrect agent modification", x)),
    }
}

/// The generic `Ast.agent_to_json ~counter_to_json`.
pub fn parametric_agent_to_json<C>(
    files: &Files,
    counter_to_json: &dyn Fn(&Files, &C) -> Json,
    a: &ParametricAgent<C>,
) -> Json {
    match a {
        // UB-10: the location is kept (upstream wrote `null`)
        ParametricAgent::Absent(pos) => match pos.to_compact_yojson(files) {
            Json::Null => Json::Null,
            l => Json::assoc(vec![("absent", l)]),
        },
        ParametricAgent::Present(na, l, m) => smart_assoc(vec![
            ("name", sa(files, na)),
            ("sig", of_list(l, |s| site_to_json(files, counter_to_json, s))),
            ("mod", agent_mod_to_yojson(*m)),
        ]),
    }
}

/// The generic `Ast.agent_of_json ~site_of_json`.
pub fn parametric_agent_of_json<C>(
    names: &Names,
    site_of_json: &dyn Fn(&Names, &Json) -> JResult<Site<C>>,
    j: &Json,
) -> JResult<ParametricAgent<C>> {
    let sites = |s: &Json| to_list(s, |x| site_of_json(names, x));
    if let Json::Null = j {
        Ok(ParametricAgent::Absent(Loc::dummy()))
    } else if let Some([l]) = exact_fields(j, ["absent"]) {
        // UB-10
        Ok(ParametricAgent::Absent(Loc::of_compact_yojson(l, names)?))
    } else if let Some([n, s, m]) = exact_fields(j, ["name", "sig", "mod"]) {
        // right to left
        let m = agent_mod_of_yojson(m)?;
        let s = sites(s)?;
        Ok(ParametricAgent::Present(sa_of(names, n)?, s, m))
    } else if let Some([n, m]) = exact_fields(j, ["name", "mod"]) {
        let m = agent_mod_of_yojson(m)?;
        Ok(ParametricAgent::Present(sa_of(names, n)?, Vec::new(), m))
    } else if let Some([n, s]) = exact_fields(j, ["name", "sig"]) {
        let s = sites(s)?;
        Ok(ParametricAgent::Present(sa_of(names, n)?, s, AgentMod::NoMod))
    } else if let Some([n]) = exact_fields(j, ["name"]) {
        Ok(ParametricAgent::Present(sa_of(names, n)?, Vec::new(), AgentMod::NoMod))
    } else {
        Err(type_error("Not an AST agent", j))
    }
}

/// `Ast.agent_to_json`.
pub fn agent_to_json(files: &Files, a: &Agent) -> Json {
    parametric_agent_to_json(files, &counter_to_json, a)
}

/// `Ast.agent_of_json`.
pub fn agent_of_json(names: &Names, j: &Json) -> JResult<Agent> {
    parametric_agent_of_json(names, &site_of_json, j)
}

/// `Ast.agent_sig_to_json`.
pub fn agent_sig_to_json(files: &Files, a: &AgentSig) -> Json {
    parametric_agent_to_json(files, &counter_sig_to_json, a)
}

/// `Ast.agent_sig_of_json`.
pub fn agent_sig_of_json(names: &Names, j: &Json) -> JResult<AgentSig> {
    parametric_agent_of_json(names, &site_sig_of_json, j)
}

/// `JsonUtil.of_list (JsonUtil.of_list (agent_to_json filenames))`.
pub fn mixture_to_json(files: &Files, m: &Mixture) -> Json {
    of_list(m, |l| of_list(l, |a| agent_to_json(files, a)))
}

/// `JsonUtil.to_list (JsonUtil.to_list (agent_of_json filenames))`.
pub fn mixture_of_json(names: &Names, j: &Json) -> JResult<Mixture> {
    to_list(j, |l| to_list(l, |a| agent_of_json(names, a)))
}

// ---------------------------------------------------------------------------
// Expressions over parsing mixtures
// ---------------------------------------------------------------------------

/// `Loc.yojson_of_annoted (Alg_expr.e_to_yojson ~filenames mix_to_json JsonUtil.of_string)`.
pub fn mix_expr_to_json(files: &Files, e: &Annoted<MixExpr>) -> Json {
    annoted_e_to_yojson(files, &|m| mixture_to_json(files, m), &str_json, e)
}

/// Reader counterpart of [`mix_expr_to_json`].
pub fn mix_expr_of_json(names: &Names, j: &Json) -> JResult<Annoted<MixExpr>> {
    annoted_e_of_yojson(names, &|m| mixture_of_json(names, m), &to_string, j)
}

fn mix_bool_to_json(files: &Files, e: &Annoted<BoolExpr<Mixture, String>>) -> Json {
    annoted_bool_to_yojson(files, &|m| mixture_to_json(files, m), &str_json, e)
}

fn mix_bool_of_json(names: &Names, j: &Json) -> JResult<Annoted<BoolExpr<Mixture, String>>> {
    annoted_bool_of_yojson(names, &|m| mixture_of_json(names, m), &to_string, j)
}

fn pexpr_to_json(files: &Files, p: &PExpr<Mixture, String>) -> Json {
    print_expr_to_yojson(files, &|m| mixture_to_json(files, m), &str_json, p)
}

fn pexpr_of_json(names: &Names, j: &Json) -> JResult<PExpr<Mixture, String>> {
    print_expr_of_yojson(names, &|m| mixture_of_json(names, m), &to_string, j)
}

fn tokens_to_json(files: &Files, l: &[TokenDelta]) -> Json {
    of_list(l, |(e, t)| of_pair(mix_expr_to_json(files, e), sa(files, t)))
}

fn tokens_of_json(names: &Names, j: &Json) -> JResult<Vec<TokenDelta>> {
    to_list(j, |x| to_pair(x, |e| mix_expr_of_json(names, e), |t| sa_of(names, t)))
}

// ---------------------------------------------------------------------------
// Init, rules, modifications
// ---------------------------------------------------------------------------

/// `Ast.init_to_json ~filenames mix_to_json JsonUtil.of_string`.
pub fn init_to_json(files: &Files, i: &InitT<Mixture, String>) -> Json {
    match i {
        InitT::InitMix(m) => {
            Json::List(vec![Json::str("mixture"), yojson_of_annoted(files, m, |m| mixture_to_json(files, m))])
        }
        InitT::InitTok(t) => Json::List(vec![Json::str("token"), of_list(t, |x| sa(files, x))]),
    }
}

/// `Ast.init_of_json`.
pub fn init_of_json(names: &Names, j: &Json) -> JResult<InitT<Mixture, String>> {
    match j {
        Json::List(l) if l.len() == 2 => match &l[0] {
            Json::String(s) if s == "mixture" => {
                Ok(InitT::InitMix(annoted_of_yojson(names, &l[1], |m| mixture_of_json(names, m))?))
            }
            Json::String(s) if s == "token" => {
                Ok(InitT::InitTok(to_list_msg(&l[1], &cant_import("INIT_TOK"), |x| sa_of(names, x))?))
            }
            _ => Err(type_error("Invalid Ast init statement", j)),
        },
        x => Err(type_error("Invalid Ast init statement", x)),
    }
}

/// `Ast.arrow_notation_to_yojson`.
pub fn arrow_notation_to_yojson(files: &Files, r: &ArrowNotation) -> Json {
    smart_assoc(vec![
        ("lhs", mixture_to_json(files, &r.lhs)),
        ("rm_token", tokens_to_json(files, &r.rm_token)),
        ("rhs", mixture_to_json(files, &r.rhs)),
        ("add_token", tokens_to_json(files, &r.add_token)),
    ])
}

/// `Ast.arrow_notation_of_yojson`.
pub fn arrow_notation_of_yojson(names: &Names, j: &Json) -> JResult<ArrowNotation> {
    match j {
        Json::Assoc(l) if l.len() <= 4 => {
            // the record right to left
            let add_token = tokens_of_json(names, member("add_token", j)?)?;
            let rhs = mixture_of_json(names, member("rhs", j)?)?;
            let rm_token = tokens_of_json(names, member("rm_token", j)?)?;
            Ok(ArrowNotation { lhs: mixture_of_json(names, member("lhs", j)?)?, rm_token, rhs, add_token })
        }
        x => Err(type_error("Incorrect AST arrow_notation", x)),
    }
}

/// `Ast.edit_notation_to_yojson`.
pub fn edit_notation_to_yojson(files: &Files, r: &EditNotation) -> Json {
    smart_assoc(vec![("mix", mixture_to_json(files, &r.mix)), ("delta_token", tokens_to_json(files, &r.delta_token))])
}

/// `Ast.edit_notation_of_yojson`.
pub fn edit_notation_of_yojson(names: &Names, j: &Json) -> JResult<EditNotation> {
    match j {
        Json::Assoc(l) if l.len() < 3 => {
            let delta_token = tokens_of_json(names, member("delta_token", j)?)?;
            Ok(EditNotation { mix: mixture_of_json(names, member("mix", j)?)?, delta_token })
        }
        x => Err(type_error("Incorrect AST edit_notation", x)),
    }
}

/// `Ast.rule_content_to_yojson`.
pub fn rule_content_to_yojson(files: &Files, r: &RuleContent) -> Json {
    match r {
        RuleContent::Edit(r) => Json::List(vec![Json::str("edit"), edit_notation_to_yojson(files, r)]),
        RuleContent::Arrow(r) => Json::List(vec![Json::str("arrow"), arrow_notation_to_yojson(files, r)]),
    }
}

/// `Ast.rule_content_of_yojson`.
pub fn rule_content_of_yojson(names: &Names, j: &Json) -> JResult<RuleContent> {
    match j {
        Json::List(l) if l.len() == 2 => match &l[0] {
            Json::String(s) if s == "edit" => Ok(RuleContent::Edit(edit_notation_of_yojson(names, &l[1])?)),
            Json::String(s) if s == "arrow" => Ok(RuleContent::Arrow(arrow_notation_of_yojson(names, &l[1])?)),
            _ => Err(type_error("Incorrect AST rule content", j)),
        },
        x => Err(type_error("Incorrect AST rule content", x)),
    }
}

fn rate_un_to_json(files: &Files, r: Option<&RateUn>) -> Json {
    of_option(&r, |(a, b)| of_pair(mix_expr_to_json(files, a), of_option(b, |b| mix_expr_to_json(files, b))))
}

fn rate_un_of_json(names: &Names, j: &Json) -> JResult<OptRateUn> {
    to_option(j, |x| {
        to_pair(x, |a| mix_expr_of_json(names, a), |b| to_option(b, |b| mix_expr_of_json(names, b))).map(Box::new)
    })
}

/// `Ast.rule_to_json`.
pub fn rule_to_json(files: &Files, r: &Rule) -> Json {
    smart_assoc(vec![
        ("rewrite", rule_content_to_yojson(files, &r.rewrite)),
        ("bidirectional", Json::Bool(r.bidirectional)),
        ("k_def", mix_expr_to_json(files, &r.k_def)),
        ("k_un", rate_un_to_json(files, r.k_un.as_deref())),
        ("k_op", of_option(&r.k_op, |e| mix_expr_to_json(files, e))),
        ("k_op_un", rate_un_to_json(files, r.k_op_un.as_deref())),
    ])
}

/// `Ast.rule_of_json`.
pub fn rule_of_json(names: &Names, j: &Json) -> JResult<Rule> {
    match j {
        // the record right to left, `Not_found` caught
        Json::Assoc(l) if l.len() <= 6 => catch_nf(
            (|| {
                let k_op_un = rate_un_of_json(names, member("k_op_un", j)?)?;
                let k_op = to_option(member("k_op", j)?, |e| mix_expr_of_json(names, e))?;
                let k_un = rate_un_of_json(names, member("k_un", j)?)?;
                let k_def = mix_expr_of_json(names, member("k_def", j)?)?;
                let bidirectional = to_json_bool(member("bidirectional", j)?)?;
                Ok(Rule {
                    rewrite: rule_content_of_yojson(names, member("rewrite", j)?)?,
                    bidirectional,
                    k_def,
                    k_un,
                    k_op,
                    k_op_un,
                })
            })(),
            "Incorrect AST rule",
            j,
        ),
        x => Err(type_error("Incorrect AST rule", x)),
    }
}

/// `Ast.modif_to_json filenames mix_to_json JsonUtil.of_string`.
pub fn modif_to_json(files: &Files, m: &ParsingModif) -> Json {
    let pl = |l: &[PExpr<Mixture, String>]| of_list(l, |p| pexpr_to_json(files, p));
    let tagged = |tag: &str, l: &[PExpr<Mixture, String>]| {
        let mut v = vec![Json::str(tag)];
        v.extend(l.iter().map(|p| pexpr_to_json(files, p)));
        Json::List(v)
    };
    let mix = |m: &Annoted<Mixture>| yojson_of_annoted(files, m, |m| mixture_to_json(files, m));
    match m {
        ModifExpr::Apply(alg, r) => Json::List(vec![
            Json::str("APPLY"),
            mix_expr_to_json(files, alg),
            yojson_of_annoted(files, r, |r| rule_to_json(files, r)),
        ]),
        ModifExpr::Update(id, alg) => Json::List(vec![
            Json::str("UPDATE"),
            yojson_of_annoted(files, id, str_json),
            mix_expr_to_json(files, alg),
        ]),
        ModifExpr::Stop(l) => tagged("STOP", l),
        ModifExpr::Snapshot(raw, l) => tagged(if *raw { "RAW_SNAPSHOT" } else { "SNAPSHOT" }, l),
        ModifExpr::Print(file, expr) => Json::List(vec![Json::str("PRINT"), pl(file), pl(expr)]),
        ModifExpr::PlotEntry => Json::str("PLOTENTRY"),
        ModifExpr::CflowLabel(b, id) => Json::List(vec![Json::str("CFLOWLABEL"), Json::Bool(*b), sa(files, id)]),
        ModifExpr::CflowMix(b, m) => Json::List(vec![Json::str("CFLOW"), Json::Bool(*b), mix(m)]),
        ModifExpr::Din(k, file) => Json::List(vec![Json::str("DIN"), k.to_yojson(), pl(file)]),
        ModifExpr::DinOff(file) => tagged("DINOFF", file),
        ModifExpr::SpeciesOf(b, l, m) => Json::List(vec![Json::str("SPECIES_OF"), Json::Bool(*b), pl(l), mix(m)]),
    }
}

/// `Ast.modif_of_json`.
pub fn modif_of_json(names: &Names, j: &Json) -> JResult<ParsingModif> {
    let bad = || type_error("Invalid modification", j);
    let pl = |x: &Json| to_list(x, |p| pexpr_of_json(names, p));
    let pm = |l: &[Json]| l.iter().map(|p| pexpr_of_json(names, p)).collect::<JResult<Vec<_>>>();
    let mix = |x: &Json| annoted_of_yojson(names, x, |m| mixture_of_json(names, m));
    match j {
        Json::String(s) if s == "PLOTENTRY" => Ok(ModifExpr::PlotEntry),
        Json::List(l) => {
            let Some(Json::String(tag)) = l.first() else { return Err(bad()) };
            match (tag.as_str(), &l[1..]) {
                // the constructors' arguments right to left
                ("APPLY", [alg, r]) => {
                    let r = annoted_of_yojson(names, r, |r| rule_of_json(names, r))?;
                    Ok(ModifExpr::Apply(mix_expr_of_json(names, alg)?, r))
                }
                ("UPDATE", [id, alg]) => {
                    let alg = mix_expr_of_json(names, alg)?;
                    Ok(ModifExpr::Update(annoted_of_yojson(names, id, to_string)?, alg))
                }
                ("STOP", rest) => Ok(ModifExpr::Stop(pm(rest)?)),
                ("SNAPSHOT", rest) => Ok(ModifExpr::Snapshot(false, pm(rest)?)),
                ("RAW_SNAPSHOT", rest) => Ok(ModifExpr::Snapshot(true, pm(rest)?)),
                ("PRINT", [file, expr]) => {
                    let expr = pl(expr)?;
                    Ok(ModifExpr::Print(pl(file)?, expr))
                }
                ("CFLOWLABEL", [Json::Bool(b), id]) => Ok(ModifExpr::CflowLabel(*b, sa_of(names, id)?)),
                ("CFLOW", [Json::Bool(b), m]) => Ok(ModifExpr::CflowMix(*b, mix(m)?)),
                ("DIN", [k, file]) => {
                    let file = pl(file)?;
                    Ok(ModifExpr::Din(DinKind::of_yojson(k)?, file))
                }
                ("DINOFF", rest) => Ok(ModifExpr::DinOff(pm(rest)?)),
                ("SPECIES_OF", [Json::Bool(b), file, m]) => {
                    let m = mix(m)?;
                    Ok(ModifExpr::SpeciesOf(*b, pl(file)?, m))
                }
                _ => Err(bad()),
            }
        }
        _ => Err(bad()),
    }
}

// ---------------------------------------------------------------------------
// compil
// ---------------------------------------------------------------------------

fn perturbation_to_json(files: &Files, p: &ParsingPerturbation) -> Json {
    yojson_of_annoted(files, p, |(alarm, pre, modif, post)| {
        Json::List(vec![
            of_option(alarm, |n| n.to_yojson()),
            of_option(pre, |b| mix_bool_to_json(files, b)),
            of_list(modif, |m| modif_to_json(files, m)),
            of_option(post, |b| mix_bool_to_json(files, b)),
        ])
    })
}

fn perturbation_of_json(names: &Names, j: &Json) -> JResult<ParsingPerturbation> {
    annoted_of_yojson(names, j, |x| match x {
        Json::List(l) if l.len() == 4 => {
            // right to left
            let post = to_option(&l[3], |b| mix_bool_of_json(names, b))?;
            let modif = to_list(&l[2], |m| modif_of_json(names, m))?;
            let pre = to_option(&l[1], |b| mix_bool_of_json(names, b))?;
            Ok((to_option(&l[0], Nbr::of_yojson)?, pre, modif, post))
        }
        x => Err(type_error("Not a perturbation", x)),
    })
}

fn sa_triple_to_json(files: &Files, (a, b, c): &(Annoted<String>, Annoted<String>, Annoted<String>)) -> Json {
    of_triple(sa(files, a), sa(files, b), sa(files, c))
}

type SaTriple = (Annoted<String>, Annoted<String>, Annoted<String>);


/// The writer's file index of a compil: `"" :: c.filenames`.
pub fn compil_files(c: &ParsingCompil) -> Vec<String> {
    let mut files = vec![String::new()];
    files.extend(c.filenames.iter().cloned());
    files
}

/// `Ast.compil_to_json`.
pub fn compil_to_json(c: &ParsingCompil) -> Json {
    let files = compil_files(c);
    let files = files.as_slice();
    Json::assoc(vec![
        ("filenames", of_list(files, str_json)),
        ("signatures", of_list(&c.signatures, |a| agent_sig_to_json(files, a))),
        ("tokens", of_list(&c.tokens, |t| sa(files, t))),
        ("variables", of_list(&c.variables, |(n, e)| of_pair(sa(files, n), mix_expr_to_json(files, e)))),
        (
            "rules",
            of_list(&c.rules, |(label, guard, r)| {
                of_triple(
                    of_option(label, |l| sa(files, l)),
                    string_guard_option_to_json(files, guard),
                    yojson_of_annoted(files, r, |r| rule_to_json(files, r)),
                )
            }),
        ),
        ("observables", of_list(&c.observables, |e| mix_expr_to_json(files, e))),
        (
            "init",
            of_list(&c.init, |(guard, e, i)| {
                of_triple(string_guard_option_to_json(files, guard), mix_expr_to_json(files, e), init_to_json(files, i))
            }),
        ),
        ("perturbations", of_list(&c.perturbations, |p| perturbation_to_json(files, p))),
        (
            "configurations",
            of_list(&c.configurations, |(n, l)| of_pair(sa(files, n), of_list(l, |x| sa(files, x)))),
        ),
        ("guard_param_values", of_map(&c.guard_param_values, str_json, |b| of_bool(*b))),
        ("conflicts", of_list(&c.conflicts, |t| sa_triple_to_json(files, t))),
        ("sequential_bonds", of_list(&c.sequential_bonds, |t| sa_triple_to_json(files, t))),
    ])
}

/// [`compil_to_json`] written straight into `out` (Yojson compact format,
/// byte-identical to `compil_to_json(c).write(out)`): the twelve fields are
/// written one list element at a time, so only one element's `Json` tree
/// is alive at once instead of the whole compil's.
pub fn write_compil_json(c: &ParsingCompil, out: &mut String) {
    fn list<T>(out: &mut String, key: &str, l: &[T], mut f: impl FnMut(&T) -> Json) {
        out.push_str(key);
        out.push('[');
        for (i, x) in l.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            f(x).write(out);
        }
        out.push(']');
    }
    let files = compil_files(c);
    let files = files.as_slice();
    list(out, "{\"filenames\":", files, str_json);
    list(out, ",\"signatures\":", &c.signatures, |a| agent_sig_to_json(files, a));
    list(out, ",\"tokens\":", &c.tokens, |t| sa(files, t));
    list(out, ",\"variables\":", &c.variables, |(n, e)| of_pair(sa(files, n), mix_expr_to_json(files, e)));
    list(out, ",\"rules\":", &c.rules, |(label, guard, r)| {
        of_triple(
            of_option(label, |l| sa(files, l)),
            string_guard_option_to_json(files, guard),
            yojson_of_annoted(files, r, |r| rule_to_json(files, r)),
        )
    });
    list(out, ",\"observables\":", &c.observables, |e| mix_expr_to_json(files, e));
    list(out, ",\"init\":", &c.init, |(guard, e, i)| {
        of_triple(string_guard_option_to_json(files, guard), mix_expr_to_json(files, e), init_to_json(files, i))
    });
    list(out, ",\"perturbations\":", &c.perturbations, |p| perturbation_to_json(files, p));
    list(out, ",\"configurations\":", &c.configurations, |(n, l)| {
        of_pair(sa(files, n), of_list(l, |x| sa(files, x)))
    });
    out.push_str(",\"guard_param_values\":");
    of_map(&c.guard_param_values, str_json, |b| of_bool(*b)).write(out);
    list(out, ",\"conflicts\":", &c.conflicts, |t| sa_triple_to_json(files, t));
    list(out, ",\"sequential_bonds\":", &c.sequential_bonds, |t| sa_triple_to_json(files, t));
    out.push('}');
}

/// `Yojson.Basic.to_string (Ast.compil_to_json c)`, through [`write_compil_json`].
pub fn compil_to_json_string(c: &ParsingCompil) -> String {
    let mut out = String::new();
    write_compil_json(c, &mut out);
    out
}

/// `Ast.compil_of_json`: `filenames` first, then the record's fields in
/// the order OCaml's native code evaluates them (measured on
/// `KaSimAgent`: not quite right to left), the `List.tl` of the file names
/// last, `Not_found` caught.
pub fn compil_of_json(j: &Json) -> JResult<ParsingCompil> {
    const NF: &str = "Incorrect AST";
    let Json::Assoc(l) = j else { return Err(type_error(NF, j)) };
    if l.len() != 12 {
        return Err(type_error(NF, j));
    }
    let get = |k: &str| assoc_nf(l, k);
    catch_nf(
        (|| {
            let names: Vec<Rc<str>> = to_array(get("filenames")?, |x| to_string(x).map(|s| Rc::from(s.as_str())))?;
            let names = names.as_slice();
            let triples = |k: &str, what: &str| -> JResult<Vec<SaTriple>> {
                let msg = cant_import(what);
                to_list_msg(get(k)?, &msg, |t| {
                    to_triple_msg(t, &msg, |a| sa_of(names, a), |b| sa_of(names, b), |c| sa_of(names, c))
                })
            };
            let sequential_bonds = triples("sequential_bonds", "AST sequential_bonds sig")?;
            let conflicts = triples("conflicts", "AST conflicts sig")?;
            let guard_param_values = {
                let x = get("guard_param_values")?;
                to_map(
                    x,
                    |k| match k {
                        Json::String(s) => Ok(s.clone()),
                        k => Err(type_error(&cant_import("AST guard_param_values sig"), k)),
                    },
                    |v| match v {
                        Json::String(s) if s == "true" => Ok(true),
                        Json::String(s) if s == "false" => Ok(false),
                        v => Err(type_error(&cant_import("AST guard_param_values boolean value"), v)),
                    },
                )?
            };
            let tokens = to_list_msg(get("tokens")?, &cant_import("AST token sig"), |t| sa_of(names, t))?;
            let configurations = to_list_msg(get("configurations")?, &cant_import("AST configuration"), |x| {
                to_pair(x, |n| sa_of(names, n), |v| to_list(v, |s| sa_of(names, s)))
            })?;
            let perturbations = to_list_msg(get("perturbations")?, &cant_import("AST perturbations"), |p| {
                perturbation_of_json(names, p)
            })?;
            let init = to_list_msg(get("init")?, &cant_import("AST init"), |x| {
                to_triple(
                    x,
                    |g| string_guard_option_of_json(names, g),
                    |e| mix_expr_of_json(names, e),
                    |i| init_of_json(names, i),
                )
            })?;
            let observables =
                to_list_msg(get("observables")?, &cant_import("AST observables"), |e| mix_expr_of_json(names, e))?;
            let rules = to_list_msg(get("rules")?, &cant_import("AST rules"), |x| {
                to_triple(
                    x,
                    |lab| to_option(lab, |s| sa_of(names, s)),
                    |g| string_guard_option_of_json(names, g),
                    |r| annoted_of_yojson(names, r, |r| rule_of_json(names, r)),
                )
            })?;
            let signatures =
                to_list_msg(get("signatures")?, &cant_import("AST signature"), |a| agent_sig_of_json(names, a))?;
            let variables = to_list_msg(get("variables")?, &cant_import("AST variables"), |x| {
                to_pair(x, |n| sa_of(names, n), |e| mix_expr_of_json(names, e))
            })?;
            let Some((_, rest)) = names.split_first() else { return Err(failure("tl")) };
            Ok(Compil {
                filenames: rest.iter().map(|s| s.to_string()).collect(),
                signatures,
                tokens,
                variables,
                rules,
                observables,
                init,
                perturbations,
                configurations,
                volumes: Vec::new(),
                guard_param_values,
                conflicts,
                sequential_bonds,
            })
        })(),
        NF,
        j,
    )
}

// ---------------------------------------------------------------------------
// Checks, signature inference and printers used by LKappa_compiler
// ---------------------------------------------------------------------------

/// `Ast.no_more_site_on_right error left right`: every port of `right`
/// is in `left`; otherwise `false`, or with `error` the
/// `Malformed_Decl` "Site '..' was not mentionned in the left-hand side.".
pub fn no_more_site_on_right<A, B>(error: bool, left: &[Site<A>], right: &[Site<B>]) -> KResult<bool> {
    for s in right {
        if let Site::Port(p) = s {
            let found = left.iter().any(|l| matches!(l, Site::Port(p2) if p2.port_name.0 == p.port_name.0));
            if !found {
                if error {
                    return Err(KappaError::malformed(
                        format!("Site '{}' was not mentionned in the left-hand side.", p.port_name.0),
                        &p.port_name.1,
                    ));
                }
                return Ok(false);
            }
        }
    }
    Ok(true)
}

fn merge_internal_mod(mut acc: Internal, m: Option<&Annoted<String>>) -> Internal {
    if let Some((x, pos)) = m {
        if !acc.iter().any(|(x2, _)| x2.as_deref() == Some(x.as_str())) {
            acc.insert(0, (Some(x.clone()), pos.clone()));
        }
    }
    acc
}

fn merge_internals(mut acc: Internal, l: &Internal) -> Internal {
    for y in l {
        if y.0.is_none() || acc.iter().any(|(x2, _)| *x2 == y.0) {
            continue;
        }
        acc.insert(0, y.clone());
    }
    acc
}

fn merge_sites_counter(c: CounterSig, mut l: Vec<Site<CounterSig>>) -> Vec<Site<CounterSig>> {
    let same = l.iter().position(|s| matches!(s, Site::Counter(c2) if c2.counter_sig_name.0 == c.counter_sig_name.0));
    if let Some(k) = same {
        // UB-11/UB-12: the inferred minimum is the smallest CEQ value seen
        // (OCaml kept the first one, so a smaller later value made a chain
        // of negative length); the default (first value) and the maximum
        // are kept
        if let Site::Counter(c2) = &mut l[k] {
            let smaller = matches!(
                (&c.counter_sig_min, &c2.counter_sig_min),
                (Some((Some(i), _)), Some((Some(i2), _))) if i < i2
            );
            if smaller {
                c2.counter_sig_min = c.counter_sig_min;
            }
        }
        return l;
    }
    // OCaml stops at the first counter of the same name; a port of the same
    // name does not stop the search
    l.push(Site::Counter(Box::new(c)));
    l
}

fn merge_sites_port(p: &Port, mut l: Vec<Site<CounterSig>>) -> Vec<Site<CounterSig>> {
    for s in l.iter_mut() {
        if let Site::Port(h) = s {
            if h.port_name.0 == p.port_name.0 {
                let ints = merge_internals(h.port_int.clone(), &p.port_int);
                h.port_int = merge_internal_mod(ints, p.port_int_mod.as_deref());
                return l;
            }
        }
    }
    l.push(Site::Port(Port { port_link: Vec::new(), ..p.clone() }));
    l
}

fn merge_sites(acc: Vec<Site<CounterSig>>, s: &[Site<Counter>]) -> Vec<Site<CounterSig>> {
    s.iter().fold(acc, |acc, x| match x {
        Site::Port(p) => merge_sites_port(p, acc),
        Site::Counter(c) => merge_sites_counter(counter_sig_of_counter(c), acc),
    })
}

fn merge_agents(mut acc: Vec<AgentSig>, m: &Mixture) -> Vec<AgentSig> {
    for line in m {
        for a in line {
            let ParametricAgent::Present(x, s, _) = a else { continue };
            let pos = acc.iter().position(|h| matches!(h, ParametricAgent::Present((na, _), _, _) if *na == x.0));
            match pos {
                Some(i) => {
                    let ParametricAgent::Present(_, s2, _) = &acc[i] else { continue };
                    let merged = merge_sites(s2.clone(), s);
                    acc[i] = ParametricAgent::Present(x.clone(), merged, AgentMod::NoMod);
                }
                None => {
                    let sites = s
                        .iter()
                        .map(|site| match site {
                            Site::Port(p) => Site::Port(Port { port_link: Vec::new(), ..p.clone() }),
                            Site::Counter(c) => Site::Counter(Box::new(counter_sig_of_counter(c))),
                        })
                        .collect();
                    acc.push(ParametricAgent::Present(x.clone(), sites, AgentMod::NoMod));
                }
            }
        }
    }
    acc
}

fn merge_tokens<'a>(mut acc: Vec<Annoted<String>>, l: impl IntoIterator<Item = &'a Annoted<String>>) -> Vec<Annoted<String>> {
    for tok in l {
        if !acc.iter().any(|(na, _)| *na == tok.0) {
            acc.push(tok.clone());
        }
    }
    acc
}

type SigAcc = (Vec<AgentSig>, Vec<Annoted<String>>);

fn sig_from_rule((ags, toks): SigAcc, r: &Rule) -> SigAcc {
    match &r.rewrite {
        RuleContent::Edit(e) => (merge_agents(ags, &e.mix), merge_tokens(toks, e.delta_token.iter().map(|(_, t)| t))),
        RuleContent::Arrow(a) => {
            let (ags, toks) = if r.bidirectional {
                (merge_agents(ags, &a.rhs), merge_tokens(toks, a.add_token.iter().map(|(_, t)| t)))
            } else {
                (ags, toks)
            };
            (merge_agents(ags, &a.lhs), merge_tokens(toks, a.rm_token.iter().map(|(_, t)| t)))
        }
    }
}

/// `Ast.infer_agent_signatures`.
pub fn infer_agent_signatures(mut r: ParsingCompil) -> ParsingCompil {
    // OCaml `{ r with signatures; tokens }` shares the rest of `r`: take it by value.
    let mut acc: SigAcc = (std::mem::take(&mut r.signatures), std::mem::take(&mut r.tokens));
    for (_, _, i) in &r.init {
        acc = match i {
            InitT::InitMix((m, _)) => (merge_agents(acc.0, m), acc.1),
            InitT::InitTok(l) => (acc.0, merge_tokens(acc.1, l)),
        };
    }
    for (_, _, (rule, _)) in &r.rules {
        acc = sig_from_rule(acc, rule);
    }
    for ((_, _, ms, _), _) in &r.perturbations {
        for m in ms {
            if let ModifExpr::Apply(_, (rule, _)) = m {
                acc = sig_from_rule(acc, rule);
            }
        }
    }
    Compil { signatures: acc.0, tokens: acc.1, ..r }
}

fn pr_sep_space(f: &mut Formatter) {
    f.print_space();
}

fn print_ast_link(f: &mut Formatter, mod_l: Option<&Option<Annoted<i64>>>, l: &[Annoted<PortLink>]) {
    if !l.is_empty() || mod_l.is_some() {
        f.print_string("[");
        for (k, (x, _)) in l.iter().enumerate() {
            if k > 0 {
                pr_sep_space(f);
            }
            print_link(
                &|f: &mut Formatter, _: &LinkEnd, p: &LinkEnd| f.print_string(&p.0),
                &|f: &mut Formatter, a: &LinkEnd| f.print_string(&a.0),
                &|_: &mut Formatter, _: &()| {},
                f,
                x,
            );
        }
        if let Some(x) = mod_l {
            f.print_string("/");
            match x {
                Some((l, _)) => f.print_string(l.to_string()),
                None => f.print_string("."),
            }
        }
        f.print_string("]");
    }
}

fn print_ast_internal(f: &mut Formatter, mod_i: Option<&Annoted<String>>, l: &Internal) {
    if !l.is_empty() || mod_i.is_some() {
        f.print_string("{");
        for (k, (x, _)) in l.iter().enumerate() {
            if k > 0 {
                pr_sep_space(f);
            }
            f.print_string(x.as_deref().unwrap_or("#"));
        }
        if let Some((i, _)) = mod_i {
            f.print_string("/");
            f.print_string(i);
        }
        f.print_string("}");
    }
}

fn print_counter(f: &mut Formatter, c: &Counter) {
    f.print_string(&c.counter_name.0);
    f.print_string("{");
    if let Some((t, _)) = &c.counter_test {
        f.print_string(match t {
            CounterTest::Ceq(x) => format!("={x}"),
            CounterTest::Cgte(x) => format!(">={x}"),
            CounterTest::Clte(x) => format!("<={x}"),
            CounterTest::Cvar(x) => format!("={x}"),
        });
    }
    if c.counter_delta.0 != 0 {
        if c.counter_test.is_some() {
            f.print_string("/");
        }
        f.print_string(format!("+={}", c.counter_delta.0));
    }
    f.print_string("}");
}

fn print_ast_agent(f: &mut Formatter, a: &Agent) {
    print_ast_agent_gen(f, a, &print_counter)
}

/// `Ast.print_ast_agent ~print_counter`
fn print_ast_agent_gen<C>(f: &mut Formatter, a: &ParametricAgent<C>, print_counter: &dyn Fn(&mut Formatter, &C)) {
    match a {
        ParametricAgent::Absent(_) => f.print_string("."),
        ParametricAgent::Present((name, _), l, m) => {
            f.print_string(name);
            f.print_string("(");
            for (k, s) in l.iter().enumerate() {
                if k > 0 {
                    f.print_string(" ");
                }
                match s {
                    Site::Port(p) => {
                        f.print_string(&p.port_name.0);
                        print_ast_internal(f, p.port_int_mod.as_deref(), &p.port_int);
                        print_ast_link(f, p.port_link_mod.as_deref(), &p.port_link);
                    }
                    Site::Counter(c) => print_counter(f, c),
                }
            }
            f.print_string(")");
            f.print_string(match m {
                AgentMod::Create => "+",
                AgentMod::Erase => "-",
                AgentMod::NoMod => "",
            });
        }
    }
}

/// `Ast.print_ast_mix`.
pub fn print_ast_mix(f: &mut Formatter, m: &Mixture) {
    for (k, line) in m.iter().enumerate() {
        if k > 0 {
            f.print_string("\\");
            f.print_space();
        }
        for (j, a) in line.iter().enumerate() {
            if j > 0 {
                f.print_string(",");
                f.print_space();
            }
            print_ast_agent(f, a);
        }
    }
}

fn pr_mix_bars(f: &mut Formatter, m: &Mixture) {
    f.print_string("|");
    print_ast_mix(f, m);
    f.print_string("|");
}

#[allow(clippy::ptr_arg)]
fn pr_tok_plain(f: &mut Formatter, t: &String) {
    f.print_string(t);
}

#[allow(clippy::ptr_arg)]
fn pr_var_quoted(f: &mut Formatter, x: &String) {
    f.print_string("'");
    f.print_string(x);
    f.print_string("'");
}

/// `Ast.print_ast_alg_expr`.
pub fn print_ast_alg_expr(f: &mut Formatter, e: &MixExpr) {
    alg_print(&pr_mix_bars, &pr_tok_plain, &pr_var_quoted, f, e);
}

fn print_one_size(f: &mut Formatter, tk: &[TokenDelta], mix: &Mixture) {
    print_ast_mix(f, mix);
    if !tk.is_empty() {
        f.print_string(" | ");
    }
    for (k, ((nb, _), (n, _))) in tk.iter().enumerate() {
        if k > 0 {
            f.print_string(" + ");
        }
        print_ast_alg_expr(f, nb);
        f.print_string(" ");
        f.print_string(n);
    }
}

fn print_rates_one_dir(f: &mut Formatter, un: Option<&RateUn>, def: &MixExpr) {
    print_ast_alg_expr(f, def);
    if let Some(((d, _), max_dist)) = un {
        f.print_string(" {");
        print_ast_alg_expr(f, d);
        if let Some((md, _)) = max_dist {
            f.print_space();
            f.print_string(":");
            print_ast_alg_expr(f, md);
        }
        f.print_string("}");
    }
}

/// `Ast.print_rule_content ~bidirectional` (used by KaSa's
/// `Prepreprocess.dump_rule_no_rate`).
pub fn print_rule_content(f: &mut Formatter, bidirectional: bool, rewrite: &RuleContent) {
    match rewrite {
        RuleContent::Edit(e) => {
            f.open_hbox();
            print_one_size(f, &e.delta_token, &e.mix);
            f.print_string(" ");
            f.close_box();
        }
        RuleContent::Arrow(a) => {
            f.open_hbox();
            print_one_size(f, &a.rm_token, &a.lhs);
            f.print_string(" ");
            f.print_string(if bidirectional { "<->" } else { "->" });
            f.print_space();
            print_one_size(f, &a.add_token, &a.rhs);
            f.close_box();
        }
    }
}

/// `Ast.print_ast_rule`.
pub fn print_ast_rule(f: &mut Formatter, r: &Rule) {
    f.open_hbox();
    match &r.rewrite {
        RuleContent::Edit(e) => {
            f.open_hbox();
            print_one_size(f, &e.delta_token, &e.mix);
            f.print_string(" ");
            f.close_box();
        }
        RuleContent::Arrow(a) => {
            f.open_hbox();
            print_one_size(f, &a.rm_token, &a.lhs);
            f.print_string(" ");
            f.print_string(if r.bidirectional { "<->" } else { "->" });
            f.print_space();
            print_one_size(f, &a.add_token, &a.rhs);
            f.close_box();
        }
    }
    f.print_string(" @ ");
    print_rates_one_dir(f, r.k_un.as_deref(), &r.k_def.0);
    match (&r.k_op, &r.k_op_un) {
        (None, None) => {}
        (None, _) => {
            f.print_string(" , ");
            print_rates_one_dir(f, r.k_op_un.as_deref(), &AlgExpr::Const(Nbr::I(0)));
        }
        (Some(a), _) => {
            f.print_string(" , ");
            print_rates_one_dir(f, r.k_op_un.as_deref(), &a.0);
        }
    }
    f.close_box();
}

// ---------------------------------------------------------------------
// `Ast.print_parsing_compil_kappa` and the printers it uses (Phase 10:
// `KaMoHa`'s `ProjectOverwrite` writes the AST back as Kappa text).
// ---------------------------------------------------------------------

fn fmt(f: &mut Formatter, s: &str, args: &mut [ocaml_compat::format::Arg<'_>]) {
    // the format strings are constants matching their arguments
    let _ = f.printf(s, args);
}

/// `Ast.print_counter_sig`
fn print_counter_sig(f: &mut Formatter, c: &CounterSig) {
    f.print_string(&c.counter_sig_name.0);
    f.print_string("{");
    if let Some((x, _)) = &c.counter_sig_min {
        match x {
            Some(x) => f.print_string(format!("={x}")),
            None => f.print_string("=-oo"),
        }
    }
    if let Some((x, _)) = &c.counter_sig_max {
        match x {
            Some(x) => f.print_string(format!("/{x}")),
            None => f.print_string("/+oo"),
        }
    }
    f.print_string("}");
    match &c.counter_sig_min {
        Some((Some(i), _)) if *i == c.counter_sig_default => {}
        _ => f.print_string(format!("({})", c.counter_sig_default)),
    }
}

/// `Ast.print_ast_agent ~print_counter:print_counter_sig`
pub fn print_ast_agent_sig(f: &mut Formatter, a: &AgentSig) {
    print_ast_agent_gen(f, a, &print_counter_sig)
}

/// `LKappa.print_guard` (the inner, recursive one)
fn print_guard_rec(f: &mut Formatter, g: &Guard<String>) {
    use kappa_ds::logical_formulae::Formula;
    match g {
        Formula::True => f.print_string("TRUE"),
        Formula::False => f.print_string("FALSE"),
        Formula::P((i, _)) => f.print_string(i),
        Formula::And(a, b) => fmt(
            f,
            "@[%a && %a@]",
            &mut [
                ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, a)),
                ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, b)),
            ],
        ),
        Formula::Or(a, b) => fmt(
            f,
            "@[(%a || %a)@]",
            &mut [
                ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, a)),
                ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, b)),
            ],
        ),
        Formula::Not(a) => {
            fmt(f, "@[[not] %a@]", &mut [ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, a))])
        }
        Formula::Imply(a, b) => fmt(
            f,
            "@[(%a => %a)@]",
            &mut [
                ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, a)),
                ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, b)),
            ],
        ),
    }
}

/// `Ast.print_guard` (`Pp.option ~with_space:false LKappa.print_guard`)
fn print_guard_opt(f: &mut Formatter, g: &Option<Guard<String>>) {
    if let Some(g) = g {
        fmt(f, "#[ %a ]@ ", &mut [ocaml_compat::format::Arg::A(&mut |f: &mut Formatter| print_guard_rec(f, g))]);
    }
}

/// `Ast.print_ast_bool_expr`
fn print_ast_bool_expr(f: &mut Formatter, b: &BoolExpr<Mixture, String>) {
    kappa_terms::alg_expr::print_bool(&pr_mix_bars, &pr_tok_plain, &pr_var_quoted, f, b);
}

/// `Ast.print_print_expr`
fn print_print_expr(f: &mut Formatter, e: &[PExpr<Mixture, String>]) {
    use kappa_terms::primitives::PrintExpr;
    match e {
        [] => {}
        [PrintExpr::StrPexpr((s, _))] => fmt(f, " \"%s\"", &mut [ocaml_compat::format::Arg::s(s)]),
        _ => {
            let mut pr = |f: &mut Formatter| {
                for (k, x) in e.iter().enumerate() {
                    if k > 0 {
                        f.print_string(".");
                    }
                    match x {
                        PrintExpr::StrPexpr((s, _)) => fmt(f, "\"%s\"", &mut [ocaml_compat::format::Arg::s(s)]),
                        PrintExpr::AlgPexpr((a, _)) => print_ast_alg_expr(f, a),
                    }
                }
            };
            fmt(f, "@ (@[%a@])", &mut [ocaml_compat::format::Arg::A(&mut pr)]);
        }
    }
}

/// `Ast.print_modif`
fn print_modif(f: &mut Formatter, m: &ParsingModif) {
    use ocaml_compat::format::Arg;
    match m {
        ModifExpr::Apply((n, _), (r, _)) => fmt(
            f,
            "$APPLY @[%a@] @[%a@];",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_ast_alg_expr(f, n)),
                Arg::A(&mut |f: &mut Formatter| print_rule_content(f, false, &r.rewrite)),
            ],
        ),
        ModifExpr::Update((s, _), (n, _)) => fmt(
            f,
            "$UPDATE '%s@' @[%a@];",
            &mut [Arg::s(s), Arg::A(&mut |f: &mut Formatter| print_ast_alg_expr(f, n))],
        ),
        ModifExpr::Stop(p) => fmt(f, "$STOP%a;", &mut [Arg::A(&mut |f: &mut Formatter| print_print_expr(f, p))]),
        ModifExpr::Snapshot(raw, p) => fmt(
            f,
            "$SNAPSHOT%a%t;",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_print_expr(f, p)),
                Arg::A(&mut |f: &mut Formatter| {
                    if *raw {
                        f.print_string(" [true]")
                    }
                }),
            ],
        ),
        ModifExpr::Print(file, x) if file.is_empty() => {
            fmt(f, "$PRINTF%a", &mut [Arg::A(&mut |f: &mut Formatter| print_print_expr(f, x))])
        }
        ModifExpr::Print(file, x) => fmt(
            f,
            "$PRINTF%a >%a",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_print_expr(f, x)),
                Arg::A(&mut |f: &mut Formatter| print_print_expr(f, file)),
            ],
        ),
        ModifExpr::PlotEntry => f.print_string("$PLOTNOW;"),
        ModifExpr::CflowLabel(on, (s, _)) => fmt(
            f,
            "$TRACK '%s' %s;",
            &mut [Arg::s(s), Arg::s(if *on { "[true]" } else { "[false]" })],
        ),
        ModifExpr::CflowMix(on, (p, _)) => fmt(
            f,
            "$TRACK @[%a@] %s;",
            &mut [Arg::A(&mut |f: &mut Formatter| print_ast_mix(f, p)), Arg::s(if *on { "[true]" } else { "[false]" })],
        ),
        ModifExpr::Din(k, p) => fmt(
            f,
            "$DIN%a %t[true]",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_print_expr(f, p)),
                Arg::A(&mut |f: &mut Formatter| match k {
                    DinKind::Absolute => f.print_string("\"absolute\" "),
                    DinKind::Relative => {}
                    DinKind::Probability => f.print_string("\"probability\" "),
                }),
            ],
        ),
        ModifExpr::DinOff(p) => fmt(f, "$DIN%a [false]", &mut [Arg::A(&mut |f: &mut Formatter| print_print_expr(f, p))]),
        ModifExpr::SpeciesOf(on, p, (m, _)) => fmt(
            f,
            "$SPECIES_OF @[%a@] %s >%a;",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_ast_mix(f, m)),
                Arg::s(if *on { "[true]" } else { "[false]" }),
                Arg::A(&mut |f: &mut Formatter| print_print_expr(f, p)),
            ],
        ),
    }
}

/// `Ast.print_perturbation`
fn print_perturbation(f: &mut Formatter, p: &ParsingPerturbation) {
    use ocaml_compat::format::Arg;
    let ((alarm, cond, modif, rep), _) = p;
    fmt(
        f,
        "@[%%mod:%a%a do@ @[%a@]%a@]",
        &mut [
            Arg::A(&mut |f: &mut Formatter| {
                if let Some(i) = alarm {
                    f.print_space();
                    fmt(f, "alarm %s", &mut [Arg::s(&i.to_ocaml_string())]);
                }
            }),
            Arg::A(&mut |f: &mut Formatter| {
                if let Some((r, _)) = cond {
                    f.print_space();
                    fmt(f, "@[%a@]", &mut [Arg::A(&mut |f: &mut Formatter| print_ast_bool_expr(f, r))]);
                }
            }),
            Arg::A(&mut |f: &mut Formatter| {
                for (k, m) in modif.iter().enumerate() {
                    if k > 0 {
                        f.print_space();
                    }
                    print_modif(f, m);
                }
            }),
            Arg::A(&mut |f: &mut Formatter| {
                if let Some((r, _)) = rep {
                    f.print_space();
                    fmt(f, "repeat @[%a@]", &mut [Arg::A(&mut |f: &mut Formatter| print_ast_bool_expr(f, r))]);
                }
            }),
        ],
    )
}

/// `Ast.print_init`
fn print_init(f: &mut Formatter, i: &ParsingInitStatement) {
    use ocaml_compat::format::Arg;
    let (g, (n, _), t) = i;
    match t {
        InitT::InitMix((m, _)) => fmt(
            f,
            "@[%%init: @[%a@]@ @[%a@]@ @[%a@]@]",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_guard_opt(f, g)),
                Arg::A(&mut |f: &mut Formatter| print_ast_alg_expr(f, n)),
                Arg::A(&mut |f: &mut Formatter| print_ast_mix(f, m)),
            ],
        ),
        InitT::InitTok(t) => fmt(
            f,
            "@[%%init: @[%a@]@ %a %a@]",
            &mut [
                Arg::A(&mut |f: &mut Formatter| print_guard_opt(f, g)),
                Arg::A(&mut |f: &mut Formatter| print_ast_alg_expr(f, n)),
                Arg::A(&mut |f: &mut Formatter| {
                    for (k, (x, _)) in t.iter().enumerate() {
                        if k > 0 {
                            f.print_space();
                        }
                        f.print_string(x);
                    }
                }),
            ],
        ),
    }
}

/// `Pp.list Pp.space pr`
fn pp_list_space<T>(f: &mut Formatter, l: &[T], pr: &mut dyn FnMut(&mut Formatter, &T)) {
    for (k, x) in l.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        pr(f, x);
    }
}

/// `Ast.print_parsing_compil_kappa`
pub fn print_parsing_compil_kappa(f: &mut Formatter, c: &ParsingCompil) {
    use ocaml_compat::format::Arg;
    fmt(
        f,
        "@[<v>%a@,@,%a@,%a@,@,%a@,@,%a@,%a@,@,%a@,@,%a@,%a@,%a@,%a@,@]@.",
        &mut [
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.configurations, &mut |f, ((n, _), l)| {
                    fmt(
                        f,
                        "@[%%def: \"%s\" @[%a@]@]",
                        &mut [
                            Arg::s(n),
                            Arg::A(&mut |f: &mut Formatter| {
                                pp_list_space(f, l, &mut |f, (x, _)| fmt(f, "\"%s\"", &mut [Arg::s(x)]))
                            }),
                        ],
                    )
                })
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.signatures, &mut |f, a| {
                    fmt(f, "@[%%agent:@ @[%a@]@]", &mut [Arg::A(&mut |f: &mut Formatter| print_ast_agent_sig(f, a))])
                })
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.tokens, &mut |f, (s, _)| fmt(f, "%%token: %s", &mut [Arg::s(s)]))
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.variables, &mut |f, ((s, _), (a, _))| {
                    fmt(
                        f,
                        "@[%%var: '%s'@ @[%a@]@]",
                        &mut [Arg::s(s), Arg::A(&mut |f: &mut Formatter| print_ast_alg_expr(f, a))],
                    )
                })
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.observables, &mut |f, (a, _)| {
                    fmt(f, "@[%%plot:@ @[%a@]@]", &mut [Arg::A(&mut |f: &mut Formatter| print_ast_alg_expr(f, a))])
                })
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.rules, &mut |f, (s, guard, (r, _))| {
                    fmt(
                        f,
                        "@[@[%a%a%a@]@]",
                        &mut [
                            Arg::A(&mut |f: &mut Formatter| {
                                if let Some((s, _)) = s {
                                    fmt(f, "'%s'@ ", &mut [Arg::s(s)])
                                }
                            }),
                            Arg::A(&mut |f: &mut Formatter| print_guard_opt(f, guard)),
                            Arg::A(&mut |f: &mut Formatter| print_ast_rule(f, r)),
                        ],
                    )
                })
            }),
            Arg::A(&mut |f: &mut Formatter| pp_list_space(f, &c.perturbations, &mut |f, p| print_perturbation(f, p))),
            Arg::A(&mut |f: &mut Formatter| pp_list_space(f, &c.init, &mut |f, i| print_init(f, i))),
            Arg::A(&mut |f: &mut Formatter| {
                let l: Vec<(&String, &bool)> = c.guard_param_values.iter().collect();
                pp_list_space(f, &l, &mut |f, (s, b)| {
                    fmt(f, "%%guard_param: %s -> %b", &mut [Arg::s(*s), Arg::B(**b)])
                })
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.conflicts, &mut |f, ((a, _), (s1, _), (s2, _))| {
                    fmt(f, "%%conflict: %s %s %s", &mut [Arg::s(a), Arg::s(s1), Arg::s(s2)])
                })
            }),
            Arg::A(&mut |f: &mut Formatter| {
                pp_list_space(f, &c.sequential_bonds, &mut |f, ((a, _), (s1, _), (s2, _))| {
                    fmt(f, "%%sequential_bond: %s %s %s", &mut [Arg::s(a), Arg::s(s1), Arg::s(s2)])
                })
            }),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use kappa_ds::loc::Position;

    fn loc(f: &str, l: i64, c1: i64, c2: i64) -> Loc {
        Loc::new(f, Position { line: l, chr: c1 }, Position { line: l, chr: c2 })
    }

    /// Layout guard for the S3 compact AST (one `Site` per parsed site).
    #[test]
    fn site_layout() {
        use std::mem::size_of;
        assert_eq!(size_of::<Loc>(), 20);
        assert_eq!(size_of::<Port>(), 112);
        assert_eq!(size_of::<Annoted<PortLink>>(), 48);
        assert!(size_of::<Site<Counter>>() <= 120, "{}", size_of::<Site<Counter>>());
        assert!(size_of::<Site<CounterSig>>() <= 120, "{}", size_of::<Site<CounterSig>>());
        assert!(size_of::<Rule>() <= 256, "{}", size_of::<Rule>());
    }

    #[test]
    fn port_and_agent_roundtrip() {
        let files: Vec<String> = vec!["".into(), "m.ka".into()];
        let names: Vec<Rc<str>> = files.iter().map(|s| Rc::from(s.as_str())).collect();
        let l = || loc("m.ka", 1, 0, 3);
        let p = Port {
            port_name: ("x".into(), l()),
            port_int: vec![(Some("u".into()), l()), (None, Loc::dummy())],
            port_int_mod: Some(Box::new(("p".into(), l()))),
            port_link: vec![
                (Link::LnkValue(1, ()), l()),
                (Link::LnkAny, l()),
                (Link::LnkType(Box::new(("s".into(), l())), Box::new(("B".into(), l()))), l()),
            ],
            port_link_mod: Some(Box::new(None)),
        };
        let c = Counter {
            counter_name: ("c".into(), l()),
            counter_test: Some((CounterTest::Cvar("v".into()), l())),
            counter_delta: (2, l()),
        };
        let a: Agent = ParametricAgent::Present(("A".into(), l()), vec![Site::Port(p), Site::Counter(Box::new(c))], AgentMod::Erase);
        let j = agent_to_json(&files, &a);
        assert_eq!(agent_of_json(&names, &j).unwrap(), a);
        let bare: Agent = ParametricAgent::Present(("A".into(), l()), vec![], AgentMod::NoMod);
        let j = agent_to_json(&files, &bare);
        assert_eq!(j.to_compact_string(), r#"{"name":{"val":"A","loc":{"file":1,"bline":1,"bchr":0,"echr":3}},"mod":"no_mod"}"#);
        assert_eq!(agent_of_json(&names, &j).unwrap(), bare);
        let s: AgentSig = ParametricAgent::Present(
            ("A".into(), l()),
            vec![Site::Counter(Box::new(counter_sig_of_counter(&Counter {
                counter_name: ("c".into(), l()),
                counter_test: Some((CounterTest::Ceq(1), l())),
                counter_delta: (5, l()),
            })))],
            AgentMod::NoMod,
        );
        assert_eq!(agent_sig_of_json(&names, &agent_sig_to_json(&files, &s)).unwrap(), s);
    }

    #[test]
    fn empty_compil_json() {
        let c = empty_compil();
        let j = compil_to_json(&c);
        assert_eq!(
            j.to_compact_string(),
            r#"{"filenames":[""],"signatures":[],"tokens":[],"variables":[],"rules":[],"observables":[],"init":[],"perturbations":[],"configurations":[],"guard_param_values":[],"conflicts":[],"sequential_bonds":[]}"#
        );
        assert_eq!(compil_of_json(&j).unwrap(), c);
        assert_eq!(compil_to_json_string(&c), j.to_compact_string());
    }
}
