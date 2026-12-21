//! Port of the network half of core/odes/odes.ml (`Odes.Make
//! (Symmetry_interface)`): the network record, the saturation of the set
//! of species (`compute_reactions`), the conversion of the algebraic
//! expressions, variables, observables and rules (`convert_*`,
//! `split_rules_and_decl`), and the symmetry reductions. The export of the
//! network to the backends is in [`crate::export`].
//!
//! Faithfulness points:
//! * OCaml lists are kept in OCaml order unless a field says otherwise.
//! * `ode_var` keys are ordered by OCaml's polymorphic `compare` on
//!   `Pattern.cc` ([`cmp_cc`]): the order of the terms of the expressions.
//! * `convert_alg_expr` translates `TOKEN_ID` with a throw-away network
//!   (only the shared `ode_vars_tab` sees a new token).
//! * the `debug` traces (`--debug`) go to `Format.err_formatter`.

use crate::interface::{self as i_, Compil, Init, RuleIdWithMode};
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::BinAlgOp;
use kappa_ds::renaming::Renaming;
use kappa_odes::{BExpr, Expr};
use kappa_params::remanent_parameters_sig::{Parameters, RateConvention};
use kappa_sitegraph::edges::Edges;
use kappa_sitegraph::navigation::{Abstract, Arrow};
use kappa_symmetries::dyn_array::DynArray;
use kappa_symmetries::rule_modes::{Arity, Direction};
use kappa_symmetries::symmetries::{Reduction, SymmetriesT};
use kappa_symmetries::symmetry_interface::Cache;
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::matching::Matching;
use kappa_terms::pattern::{Cc, Id, Link};
use kappa_terms::primitives::{ElementaryRule, PAlgExpr, PBoolExpr};
use ocaml_compat::format::{Arg, Formatter};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;

// ---------------------------------------------------------------------------
// debug traces

/// `debug ~debug_mode fmt args`: the format, then a break hint, on
/// `Format.err_formatter`
fn debug(debug_mode: bool, fmt: &str, args: &mut [Arg<'_>]) {
    if debug_mode {
        ocaml_compat::stdio::with_err(|f| {
            let _ = f.printf(fmt, args);
            f.print_break(0, 0);
        });
    }
}

/// a `%a` printer that records the first error
fn pr_species<'a>(compil: &'a Compil, cc: &'a Cc, err: &'a mut KResult<()>) -> impl FnMut(&mut Formatter) + 'a {
    move |f: &mut Formatter| {
        if let Err(e) = i_::print_chemical_species(f, Some(compil), cc) {
            if err.is_ok() {
                *err = Err(e);
            }
        }
    }
}

// ---------------------------------------------------------------------------
// OCaml's polymorphic compare on Pattern.cc

fn cmp_list(a: &[usize], b: &[usize]) -> Ordering {
    // lists: lexicographic, a prefix first
    a.cmp(b)
}

fn cmp_link(a: &Link, b: &Link) -> Ordering {
    fn rank(l: &Link) -> u8 {
        match l {
            Link::UnSpec => 0,
            Link::Free => 1,
            Link::Link(..) => 2,
        }
    }
    match (a, b) {
        (Link::Link(x, s), Link::Link(x2, s2)) => x.cmp(x2).then_with(|| s.cmp(s2)),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn cmp_sites(a: &[(Link, i64)], b: &[(Link, i64)]) -> Ordering {
    a.len().cmp(&b.len()).then_with(|| {
        for (x, y) in a.iter().zip(b.iter()) {
            let c = cmp_link(&x.0, &y.0).then_with(|| x.1.cmp(&y.1));
            if c != Ordering::Equal {
                return c;
            }
        }
        Ordering::Equal
    })
}

fn cmp_nodes(a: &kappa_ds::map::Map<usize, kappa_terms::pattern::NodeSites>, b: &kappa_ds::map::Map<usize, kappa_terms::pattern::NodeSites>) -> Ordering {
    match (a.view(), b.view()) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Less,
        (Some(_), None) => Ordering::Greater,
        (Some((l1, k1, v1, r1)), Some((l2, k2, v2, r2))) => cmp_nodes(l1, l2)
            .then_with(|| k1.cmp(k2))
            .then_with(|| cmp_sites(v1, v2))
            .then_with(|| cmp_nodes(r1, r2))
            .then_with(|| a.height().cmp(&b.height()))
            .then_with(|| a.size().cmp(&b.size())),
    }
}

fn cmp_abstract(a: &Abstract, b: &Abstract) -> Ordering {
    match (a, b) {
        (Abstract::Existing(x), Abstract::Existing(y)) => x.cmp(y),
        (Abstract::Existing(_), Abstract::Fresh(_)) => Ordering::Less,
        (Abstract::Fresh(_), Abstract::Existing(_)) => Ordering::Greater,
        (Abstract::Fresh(x), Abstract::Fresh(y)) => x.cmp(y),
    }
}

fn cmp_arrow(a: &Arrow<Abstract>, b: &Arrow<Abstract>) -> Ordering {
    fn rank(a: &Arrow<Abstract>) -> u8 {
        match a {
            Arrow::ToNothing => 0,
            Arrow::ToNode(_) => 1,
            Arrow::ToInternal(_) => 2,
        }
    }
    match (a, b) {
        (Arrow::ToNode((x, s)), Arrow::ToNode((y, t))) => cmp_abstract(x, y).then_with(|| s.cmp(t)),
        (Arrow::ToInternal(x), Arrow::ToInternal(y)) => x.cmp(y),
        _ => rank(a).cmp(&rank(b)),
    }
}

/// OCaml's `compare` on `Pattern.cc` (its record fields in order)
pub fn cmp_cc(a: &Cc, b: &Cc) -> Ordering {
    if std::ptr::eq(a, b) {
        return Ordering::Equal;
    }
    a.nodes_by_type
        .len()
        .cmp(&b.nodes_by_type.len())
        .then_with(|| {
            for (x, y) in a.nodes_by_type.iter().zip(b.nodes_by_type.iter()) {
                let c = cmp_list(x, y);
                if c != Ordering::Equal {
                    return c;
                }
            }
            Ordering::Equal
        })
        .then_with(|| cmp_nodes(&a.nodes, &b.nodes))
        .then_with(|| {
            for (x, y) in a.recogn_nav.iter().zip(b.recogn_nav.iter()) {
                let c = cmp_abstract(&x.0 .0, &y.0 .0)
                    .then_with(|| x.0 .1.cmp(&y.0 .1))
                    .then_with(|| cmp_arrow(&x.1, &y.1));
                if c != Ordering::Equal {
                    return c;
                }
            }
            a.recogn_nav.len().cmp(&b.recogn_nav.len())
        })
}

// ---------------------------------------------------------------------------
// types

/// `ode_var`
#[derive(Debug, Clone)]
pub enum OdeVar {
    Noccurrences(Rc<Cc>),
    Nembed(Rc<Cc>),
    Token(i64),
    Dummy,
}

impl OdeVar {
    fn rank(&self) -> u8 {
        match self {
            OdeVar::Dummy => 0,
            OdeVar::Noccurrences(_) => 1,
            OdeVar::Nembed(_) => 2,
            OdeVar::Token(_) => 3,
        }
    }
}

impl Ord for OdeVar {
    fn cmp(&self, other: &Self) -> Ordering {
        match (self, other) {
            (OdeVar::Noccurrences(a), OdeVar::Noccurrences(b)) | (OdeVar::Nembed(a), OdeVar::Nembed(b)) => cmp_cc(a, b),
            (OdeVar::Token(a), OdeVar::Token(b)) => a.cmp(b),
            _ => self.rank().cmp(&other.rank()),
        }
    }
}
impl PartialOrd for OdeVar {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for OdeVar {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other) == Ordering::Equal
    }
}
impl Eq for OdeVar {}

/// `'a decl`
#[derive(Debug, Clone)]
pub enum Decl {
    Var(i64, Option<String>, Expr),
    InitExpr(i64, Expr, Vec<i64>),
    DummyDecl,
}

/// `enriched_rule`
#[derive(Debug)]
pub struct EnrichedRule {
    pub comment: String,
    pub rule_id_with_mode: RuleIdWithMode,
    pub rule: Rc<ElementaryRule>,
    pub lhs: Vec<Id>,
    /// `(connected_component_id * connected_component) list`
    pub lhs_cc: Vec<(i64, Id)>,
    pub divide_rate_by: i64,
}

impl EnrichedRule {
    pub fn rule_id(&self) -> i64 {
        self.rule_id_with_mode.0 as i64
    }
    pub fn arity(&self) -> Arity {
        self.rule_id_with_mode.1
    }
}

/// A reaction: `(reactants, products, tokens, enriched_rule), nocc`
pub type Reaction = ((Vec<i64>, Vec<i64>, Vec<i64>, Rc<EnrichedRule>), i64);

/// `Ode_loggers_sig.variable` of a rule rate (`var_of_rate`)
pub fn var_of_rate((rule_id, arity, direction): RuleIdWithMode) -> kappa_odes::ode_loggers_sig::Variable {
    use kappa_odes::ode_loggers_sig::Variable as V;
    let r = rule_id as i64;
    match (arity, direction) {
        (Arity::Usual, Direction::Direct) => V::Rate(r),
        (Arity::Unary | Arity::UnaryRefinement, Direction::Direct) => V::Rateun(r),
        (Arity::Usual, Direction::Op) => V::Rated(r),
        (Arity::Unary | Arity::UnaryRefinement, Direction::Op) => V::Rateund(r),
    }
}

/// `var_of_rule rule`
pub fn var_of_rule(r: &EnrichedRule) -> kappa_odes::ode_loggers_sig::Variable {
    var_of_rate(r.rule_id_with_mode)
}

/// `var_of_stoch rule n`
pub fn var_of_stoch(r: &EnrichedRule, n: i64) -> kappa_odes::ode_loggers_sig::Variable {
    kappa_odes::ode_loggers_sig::Variable::StochiometricCoef(r.rule_id(), n)
}

/// `Symmetry_interface.ObsMap` (a `DynArray` of lists, head first)
#[derive(Debug, Clone)]
pub struct ObsMap<T: Clone> {
    a: DynArray<Vec<T>>,
}

impl<T: Clone> ObsMap<T> {
    fn empty() -> Self {
        ObsMap { a: DynArray::create(0, Vec::new()) }
    }
    pub fn get(&self, cc: Id) -> Vec<T> {
        self.a.get(cc)
    }
    fn add(&mut self, cc: Id, data: T) {
        let mut old = self.a.get(cc);
        old.insert(0, data);
        self.a.set(cc, old);
    }
    fn reset(&mut self, cc: Id) {
        self.a.set(cc, Vec::new());
    }
}

/// `('a, 'b) network`
pub struct Network {
    pub rules: Vec<Rc<EnrichedRule>>,
    pub cc_to_rules: ObsMap<(Rc<EnrichedRule>, i64)>,
    pub cc_to_embedding_to_current_species: ObsMap<Renaming>,
    pub updated_cc_to_embedding_to_current_species: Vec<Id>,
    pub ode_variables: BTreeSet<OdeVar>,
    /// `reactions`, the OCaml list reversed (the head is the last element)
    pub reactions_rev: Vec<Reaction>,
    pub ode_vars_tab: DynArray<OdeVar>,
    pub id_of_ode_var: BTreeMap<OdeVar, i64>,
    pub fresh_ode_var_id: i64,
    pub species_tab: DynArray<Option<(Rc<Cc>, i64)>>,
    pub dummy_species: Rc<Cc>,
    /// `handler_expr network`, built once (see `export::handler_expr`)
    pub handler_cache: std::cell::OnceCell<kappa_odes::network_handler::T>,
    pub cache: Cache,
    pub varmap: BTreeMap<i64, i64>,
    pub tokenmap: BTreeMap<i64, i64>,
    pub fresh_var_id: i64,
    pub var_declaration: Vec<Decl>,
    pub n_rules: i64,
    pub obs: Vec<(i64, Expr)>,
    pub n_obs: i64,
    pub time_homogeneous_obs: Option<bool>,
    pub time_homogeneous_vars: Option<bool>,
    pub time_homogeneous_rates: Option<bool>,
    pub symmetries: Option<SymmetriesT>,
    pub sym_reduction: Reduction,
    pub max_stoch_coef: i64,
    pub fictitious_species: Option<i64>,
    pub has_empty_lhs: Option<bool>,
    pub has_time_reaction: Option<bool>,
}

const FST_ID: i64 = 1;

fn ix(i: i64) -> usize {
    usize::try_from(i).unwrap_or(usize::MAX)
}

impl Network {
    /// `species_of_species_id network i`
    pub fn species_of_species_id(&self, i: i64) -> (Rc<Cc>, i64) {
        self.species_tab.get(ix(i)).unwrap_or_else(|| (self.dummy_species.clone(), 1))
    }

    /// `get_data network`: rules, reactions, species
    pub fn get_data(&self) -> (i64, i64, i64) {
        let nreactions = self.reactions_rev.len() as i64 - if self.has_time_reaction == Some(true) { 1 } else { 0 };
        let nspecies = self.ode_variables.iter().filter(|v| matches!(v, OdeVar::Nembed(_) | OdeVar::Noccurrences(_))).count() as i64
            - if self.has_empty_lhs == Some(true) { 1 } else { 0 };
        (self.n_rules, nreactions, nspecies)
    }

    pub fn var_may_be_not_time_homogeneous(&self) -> bool {
        self.time_homogeneous_vars != Some(true)
    }
    pub fn obs_may_be_not_time_homogeneous(&self) -> bool {
        self.var_may_be_not_time_homogeneous() || self.time_homogeneous_obs != Some(true)
    }
    pub fn rate_may_be_not_time_homogeneous(&self) -> bool {
        self.var_may_be_not_time_homogeneous() || self.time_homogeneous_rates != Some(true)
    }
    pub fn may_be_not_time_homogeneous(&self) -> bool {
        self.rate_may_be_not_time_homogeneous() || self.time_homogeneous_obs != Some(true)
    }
    pub fn get_last_var_id(&self) -> i64 {
        self.fresh_var_id - 1
    }
    pub fn get_last_ode_var_id(&self) -> i64 {
        self.fresh_ode_var_id - 1
    }

    /// The reactions in OCaml list order
    pub fn reactions(&self) -> impl Iterator<Item = &Reaction> {
        self.reactions_rev.iter().rev()
    }
}

/// `init compil`
pub fn init(compil: &Compil) -> Network {
    let dummy = Rc::new(kappa_terms::pattern::empty_cc(compil.domain().signatures()));
    Network {
        rules: Vec::new(),
        cc_to_rules: ObsMap::empty(),
        cc_to_embedding_to_current_species: ObsMap::empty(),
        updated_cc_to_embedding_to_current_species: Vec::new(),
        reactions_rev: Vec::new(),
        ode_variables: BTreeSet::new(),
        ode_vars_tab: DynArray::create(0, OdeVar::Dummy),
        id_of_ode_var: BTreeMap::new(),
        species_tab: DynArray::create(0, None),
        dummy_species: dummy,
        handler_cache: std::cell::OnceCell::new(),
        cache: i_::empty_cache(compil),
        fresh_ode_var_id: FST_ID,
        fresh_var_id: FST_ID,
        varmap: BTreeMap::new(),
        tokenmap: BTreeMap::new(),
        var_declaration: Vec::new(),
        n_rules: 0,
        obs: Vec::new(),
        n_obs: 1,
        time_homogeneous_vars: None,
        time_homogeneous_obs: None,
        time_homogeneous_rates: None,
        symmetries: None,
        sym_reduction: Reduction::Ground,
        max_stoch_coef: 0,
        fictitious_species: None,
        has_empty_lhs: None,
        has_time_reaction: None,
    }
}

/// `reset compil network`
pub fn reset(compil: &Compil, network: Network) -> Network {
    Network {
        ode_variables: BTreeSet::new(),
        ode_vars_tab: DynArray::create(0, OdeVar::Dummy),
        id_of_ode_var: BTreeMap::new(),
        species_tab: DynArray::create(0, None),
        dummy_species: Rc::new(kappa_terms::pattern::empty_cc(compil.domain().signatures())),
        handler_cache: std::cell::OnceCell::new(),
        cache: i_::empty_cache(compil),
        fresh_ode_var_id: FST_ID,
        fresh_var_id: FST_ID,
        varmap: BTreeMap::new(),
        tokenmap: BTreeMap::new(),
        var_declaration: Vec::new(),
        obs: Vec::new(),
        n_obs: 1,
        time_homogeneous_vars: None,
        time_homogeneous_obs: None,
        time_homogeneous_rates: None,
        ..network
    }
}

// ---------------------------------------------------------------------------
// expressions

fn dummy<T>(e: T) -> Annoted<T> {
    (e, Loc::dummy())
}
pub fn e_int(i: i64) -> Expr {
    dummy(AlgExpr::Const(Nbr::I(i)))
}
fn e_const(n: Nbr) -> Expr {
    dummy(AlgExpr::Const(n))
}
fn e_bin(op: BinAlgOp, a: Expr, b: Expr) -> Expr {
    dummy(AlgExpr::BinAlgOp(op, Box::new(a), Box::new(b)))
}
pub fn e_add(a: Expr, b: Expr) -> Expr {
    e_bin(BinAlgOp::Sum, a, b)
}
pub fn e_mult(a: Expr, b: Expr) -> Expr {
    e_bin(BinAlgOp::Mult, a, b)
}
pub fn e_div(a: Expr, b: Expr) -> Expr {
    e_bin(BinAlgOp::Div, a, b)
}

/// `Ode_loggers.correct`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Correct {
    Div(i64),
    Mul(i64),
    Nil,
}

pub fn from_nembed_correct(compil: &Compil, nauto: i64) -> Correct {
    if compil.do_we_count_in_embeddings() {
        Correct::Nil
    } else {
        Correct::Div(nauto)
    }
}
pub fn from_nocc_correct(compil: &Compil, nauto: i64) -> Correct {
    if compil.do_we_count_in_embeddings() {
        Correct::Mul(nauto)
    } else {
        Correct::Nil
    }
}
pub fn to_nembed_correct(compil: &Compil, nauto: i64) -> Correct {
    if compil.do_we_count_in_embeddings() {
        Correct::Nil
    } else {
        Correct::Mul(nauto)
    }
}
pub fn to_nocc_correct(compil: &Compil, nauto: i64) -> Correct {
    if compil.do_we_count_in_embeddings() {
        Correct::Div(nauto)
    } else {
        Correct::Nil
    }
}

fn lift(c: Correct, expr: Expr) -> Expr {
    match c {
        Correct::Nil => expr,
        Correct::Div(n) => e_div(expr, e_int(n)),
        Correct::Mul(n) => e_mult(e_int(n), expr),
    }
}

pub fn to_nembed(compil: &Compil, expr: Expr, nauto: i64) -> Expr {
    lift(to_nembed_correct(compil, nauto), expr)
}
pub fn to_nocc(compil: &Compil, expr: Expr, nauto: i64) -> Expr {
    lift(to_nocc_correct(compil, nauto), expr)
}
pub fn from_nembed(compil: &Compil, expr: Expr, nauto: i64) -> Expr {
    lift(from_nembed_correct(compil, nauto), expr)
}
pub fn from_nocc(compil: &Compil, expr: Expr, nauto: i64) -> Expr {
    lift(from_nocc_correct(compil, nauto), expr)
}
/// `to_var compil expr auto`
pub fn to_var(compil: &Compil, expr: Expr, nauto: i64) -> Expr {
    if compil.internal_meaning_is_nembeddings() {
        to_nembed(compil, expr, nauto)
    } else {
        to_nocc(compil, expr, nauto)
    }
}

fn species_to_var(compil: &Compil, species: Rc<Cc>) -> OdeVar {
    if compil.internal_meaning_is_nembeddings() {
        OdeVar::Nembed(species)
    } else {
        OdeVar::Noccurrences(species)
    }
}

/// `Alg_expr.is_constant`
pub fn is_constant<M, I>(e: &AlgExpr<M, I>) -> bool {
    match e {
        AlgExpr::Const(_) => true,
        AlgExpr::If(a, b, c) => bool_is_constant(&a.0) && is_constant(&b.0) && is_constant(&c.0),
        AlgExpr::BinAlgOp(_, a, b) => is_constant(&a.0) && is_constant(&b.0),
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffKappaInstance(a, _) | AlgExpr::DiffToken(a, _) => is_constant(&a.0),
        AlgExpr::AlgVar(_) | AlgExpr::StateAlgOp(_) | AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => false,
    }
}
fn bool_is_constant<M, I>(e: &BoolExpr<M, I>) -> bool {
    match e {
        BoolExpr::True | BoolExpr::False => true,
        BoolExpr::CompareOp(_, a, b) => is_constant(&a.0) && is_constant(&b.0),
        BoolExpr::BinBoolOp(_, a, b) => bool_is_constant(&a.0) && bool_is_constant(&b.0),
        BoolExpr::UnBoolOp(_, a) => bool_is_constant(&a.0),
    }
}

/// `Alg_expr.is_time_homogeneous`
pub fn is_time_homogeneous<M, I>(e: &AlgExpr<M, I>) -> bool {
    use kappa_ds::operator::StateAlgOp as S;
    match e {
        AlgExpr::Const(_) => true,
        AlgExpr::If(a, b, c) => bool_is_time_homogeneous(&a.0) && is_time_homogeneous(&b.0) && is_time_homogeneous(&c.0),
        AlgExpr::BinAlgOp(_, a, b) => is_time_homogeneous(&a.0) && is_time_homogeneous(&b.0),
        AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffKappaInstance(a, _) | AlgExpr::DiffToken(a, _) => is_time_homogeneous(&a.0),
        AlgExpr::StateAlgOp(S::TimeVar) => false,
        AlgExpr::StateAlgOp(_) | AlgExpr::AlgVar(_) | AlgExpr::TokenId(_) | AlgExpr::KappaInstance(_) => true,
    }
}
fn bool_is_time_homogeneous<M, I>(e: &BoolExpr<M, I>) -> bool {
    match e {
        BoolExpr::True | BoolExpr::False => true,
        BoolExpr::CompareOp(_, a, b) => is_time_homogeneous(&a.0) && is_time_homogeneous(&b.0),
        BoolExpr::BinBoolOp(_, a, b) => bool_is_time_homogeneous(&a.0) && bool_is_time_homogeneous(&b.0),
        BoolExpr::UnBoolOp(_, a) => bool_is_time_homogeneous(&a.0),
    }
}

// ---------------------------------------------------------------------------
// variables and species

impl Network {
    /// `add_new_var var network`: the network and the id of the variable
    fn add_new_var(&mut self, var: OdeVar) -> i64 {
        let id = self.fresh_ode_var_id;
        self.ode_vars_tab.set(ix(id), var.clone());
        self.ode_variables.insert(var.clone());
        self.id_of_ode_var.insert(var, id);
        self.fresh_ode_var_id += 1;
        id
    }

    /// `add_ficitious_species`
    fn add_ficitious_species(&mut self) {
        self.fictitious_species = Some(self.fresh_ode_var_id);
        self.fresh_ode_var_id += 1;
    }

    /// `add_new_canonic_species ~debug_mode compil canonic species`
    fn add_new_canonic_species(&mut self, debug_mode: bool, compil: &Compil, canonic: Rc<Cc>, species: Rc<Cc>) -> KResult<i64> {
        let nauto = i_::nbr_automorphisms_in_chemical_species(debug_mode, &species)?;
        self.species_tab.set(ix(self.fresh_ode_var_id), Some((species, nauto)));
        let var = species_to_var(compil, canonic);
        Ok(self.add_new_var(var))
    }

    /// `add_new_token token`
    fn add_new_token(&mut self, token: i64) -> i64 {
        let id = self.add_new_var(OdeVar::Token(token));
        self.tokenmap.insert(token, id);
        id
    }

    /// `translate_canonic_species compil canonic species (to_be_visited,
    /// network)`
    fn translate_canonic_species(&mut self, compil: &Compil, canonic: Rc<Cc>, species: Rc<Cc>, to_be_visited: &mut Vec<Rc<Cc>>) -> KResult<i64> {
        let dm = compil.debug_mode;
        let var = species_to_var(compil, canonic.clone());
        let found = self.id_of_ode_var.get(&var).copied();
        let mut err = Ok(());
        match found {
            None => {
                debug(dm, "A NEW SPECIES IS DISCOVERED @.", &mut []);
                debug(dm, "canonic form: %a@.", &mut [Arg::A(&mut pr_species(compil, &canonic, &mut err))]);
                debug(dm, "species: %a@.@.", &mut [Arg::A(&mut pr_species(compil, &species, &mut err))]);
                err?;
                let id = self.add_new_canonic_species(dm, compil, canonic, species.clone())?;
                to_be_visited.push(species);
                Ok(id)
            }
            Some(i) => {
                debug(dm, "ALREADY SEEN SPECIES @.", &mut []);
                debug(dm, "canonic form: %a@.", &mut [Arg::A(&mut pr_species(compil, &canonic, &mut err))]);
                debug(dm, "species: %a@.@.", &mut [Arg::A(&mut pr_species(compil, &species, &mut err))]);
                err?;
                Ok(i)
            }
        }
    }

    /// `representative parameters compil network species`
    fn representative(&mut self, parameters: &Parameters, compil: &Compil, species: Rc<Cc>) -> KResult<Rc<Cc>> {
        match &self.sym_reduction {
            Reduction::Ground => Ok(species),
            sym => {
                let sym = sym.clone();
                i_::get_representative(parameters, compil, &mut self.cache, &sym, species)
            }
        }
    }

    /// `translate_species` / `petrify_species parameters compil species
    /// remanent`
    fn petrify_species(&mut self, parameters: &Parameters, compil: &Compil, species: Rc<Cc>, to_be_visited: &mut Vec<Rc<Cc>>) -> KResult<i64> {
        let species = self.representative(parameters, compil, species)?;
        self.translate_canonic_species(compil, species.clone(), species, to_be_visited)
    }

    /// `translate_token token remanent`
    fn translate_token(&mut self, token: i64) -> i64 {
        match self.id_of_ode_var.get(&OdeVar::Token(token)) {
            Some(i) => *i,
            None => self.add_new_token(token),
        }
    }

    /// `snd (translate_token token ([], network))` with the network thrown
    /// away (but `ode_vars_tab` is shared and mutated)
    fn translate_token_discard(&mut self, token: i64) -> i64 {
        match self.id_of_ode_var.get(&OdeVar::Token(token)) {
            Some(i) => *i,
            None => {
                let id = self.fresh_ode_var_id;
                self.ode_vars_tab.set(ix(id), OdeVar::Token(token));
                id
            }
        }
    }

    /// `petrify_mixture parameters compil mixture (acc, network)`: the ids
    /// of the species of the mixture, in the order of its connected
    /// components (OCaml returns them reversed)
    fn petrify_mixture(&mut self, parameters: &Parameters, compil: &Compil, mixture: &mut Edges, to_be_visited: &mut Vec<Rc<Cc>>) -> KResult<Vec<i64>> {
        let species = i_::connected_components_of_mixture(compil, &mut self.cache, mixture)?;
        let mut out = Vec::with_capacity(species.len());
        for s in species {
            out.push(self.petrify_species(parameters, compil, s, to_be_visited)?);
        }
        Ok(out)
    }

    fn clean_embed_to_current_species(&mut self) {
        for k in std::mem::take(&mut self.updated_cc_to_embedding_to_current_species) {
            self.cc_to_embedding_to_current_species.reset(k);
        }
    }

    fn add_embed_to_current_species(&mut self, cc: Id, embed: Renaming) {
        if self.cc_to_embedding_to_current_species.get(cc).is_empty() {
            self.updated_cc_to_embedding_to_current_species.insert(0, cc);
        }
        self.cc_to_embedding_to_current_species.add(cc, embed);
    }
}

// ---------------------------------------------------------------------------
// counting patterns

fn count_in_connected_component_fwd(target: fn(&Compil, Expr, i64) -> Expr, compil: &Compil, network: &Network, cc: Id) -> KResult<Expr> {
    let mut alg = e_const(Nbr::I(0));
    let mut first = true;
    for (vars, id) in &network.id_of_ode_var {
        let from: fn(&Compil, Expr, i64) -> Expr = match vars {
            OdeVar::Token(_) | OdeVar::Dummy => continue,
            OdeVar::Nembed(_) => from_nembed,
            OdeVar::Noccurrences(_) => from_nocc,
        };
        let (species, nauto) = network.species_of_species_id(*id);
        let n_embs = i_::find_embeddings(compil, cc, &species)?.len() as i64;
        if n_embs == 0 {
            continue;
        }
        let species = dummy(AlgExpr::KappaInstance(*id));
        let term = target(compil, from(compil, e_mult(e_int(n_embs), species), nauto), nauto);
        // `if fst alg = CONST Nbr.zero`: only the initial zero
        alg = if first && matches!(alg.0, AlgExpr::Const(Nbr::I(0))) { term } else { e_add(alg, term) };
        first = false;
    }
    Ok(alg)
}

fn count_in_connected_component_bwd(
    target: fn(&Compil, Expr, i64) -> Expr,
    parameters: &Parameters,
    compil: &Compil,
    network: &mut Network,
    cc: Id,
) -> KResult<Expr> {
    let sym = network.sym_reduction.clone();
    let (w, l) = i_::equiv_class_of_pattern(parameters, compil, &mut network.cache, &sym, cc)?;
    let term = |network: &Network, h: Id, wh: i64| -> KResult<Expr> {
        let expr = count_in_connected_component_fwd(target, compil, network, h)?;
        Ok(e_div(e_mult(e_int(wh), expr), e_int(w)))
    };
    match l.split_first() {
        None => Ok(e_int(0)),
        Some(((h, wh), tail)) => {
            let mut expr = term(network, *h, *wh)?;
            for (h, wh) in tail {
                let t = term(network, *h, *wh)?;
                expr = e_add(t, expr);
            }
            Ok(expr)
        }
    }
}

fn nocc_of_connected_component(parameters: &Parameters, compil: &Compil, network: &mut Network, cc: Id) -> KResult<Expr> {
    match network.sym_reduction {
        Reduction::Ground | Reduction::Forward(_) => count_in_connected_component_fwd(to_nocc, compil, network, cc),
        Reduction::Backward(_) => count_in_connected_component_bwd(to_nocc, parameters, compil, network, cc),
    }
}

/// `convert_alg_expr parameter compil network alg`
pub fn convert_alg_expr(parameters: &Parameters, compil: &Compil, network: &mut Network, alg: &Annoted<PAlgExpr>) -> KResult<Expr> {
    let (e, loc) = alg;
    Ok(match e {
        AlgExpr::BinAlgOp(op, a, b) => {
            let a = convert_alg_expr(parameters, compil, network, a)?;
            let b = convert_alg_expr(parameters, compil, network, b)?;
            (AlgExpr::BinAlgOp(*op, Box::new(a), Box::new(b)), loc.clone())
        }
        AlgExpr::UnAlgOp(op, a) => {
            let a = convert_alg_expr(parameters, compil, network, a)?;
            (AlgExpr::UnAlgOp(*op, Box::new(a)), loc.clone())
        }
        AlgExpr::KappaInstance(cc) => {
            let f = |network: &mut Network, x: &[Id]| -> KResult<Expr> {
                let mut expr = e_const(Nbr::I(1));
                for h in x {
                    let e2 = nocc_of_connected_component(parameters, compil, network, *h)?;
                    expr = e_mult(expr, e2);
                }
                Ok(expr)
            };
            match cc.split_first() {
                None => e_const(Nbr::I(0)),
                Some((head, tail)) => {
                    let mut acc = f(network, head)?;
                    for l in tail {
                        let e = f(network, l)?;
                        acc = e_add(acc, e);
                    }
                    acc
                }
            }
        }
        AlgExpr::TokenId(id) => {
            let id = network.translate_token_discard(*id as i64);
            (AlgExpr::TokenId(id), loc.clone())
        }
        AlgExpr::AlgVar(i) => (AlgExpr::AlgVar(*i as i64), loc.clone()),
        AlgExpr::Const(n) => (AlgExpr::Const(*n), loc.clone()),
        AlgExpr::StateAlgOp(o) => (AlgExpr::StateAlgOp(*o), loc.clone()),
        AlgExpr::If(c, y, n) => {
            let c = convert_bool_expr(parameters, compil, network, c)?;
            let y = convert_alg_expr(parameters, compil, network, y)?;
            let n = convert_alg_expr(parameters, compil, network, n)?;
            (AlgExpr::If(Box::new(c), Box::new(y), Box::new(n)), loc.clone())
        }
        AlgExpr::DiffToken(e, dt) => {
            let e = convert_alg_expr(parameters, compil, network, e)?;
            (AlgExpr::DiffToken(Box::new(e), *dt as i64), loc.clone())
        }
        AlgExpr::DiffKappaInstance(..) => return Err(KappaError::internal("Cannot translate partial derivative", loc)),
    })
}

fn convert_bool_expr(parameters: &Parameters, compil: &Compil, network: &mut Network, b: &Annoted<PBoolExpr>) -> KResult<BExpr> {
    let (e, loc) = b;
    Ok(match e {
        BoolExpr::True => (BoolExpr::True, loc.clone()),
        BoolExpr::False => (BoolExpr::False, loc.clone()),
        BoolExpr::CompareOp(op, a, b) => {
            let a = convert_alg_expr(parameters, compil, network, a)?;
            let b = convert_alg_expr(parameters, compil, network, b)?;
            (BoolExpr::CompareOp(*op, Box::new(a), Box::new(b)), loc.clone())
        }
        BoolExpr::BinBoolOp(op, a, b) => {
            let a = convert_bool_expr(parameters, compil, network, a)?;
            let b = convert_bool_expr(parameters, compil, network, b)?;
            (BoolExpr::BinBoolOp(*op, Box::new(a), Box::new(b)), loc.clone())
        }
        BoolExpr::UnBoolOp(op, a) => {
            let a = convert_bool_expr(parameters, compil, network, a)?;
            (BoolExpr::UnBoolOp(*op, Box::new(a)), loc.clone())
        }
    })
}

// ---------------------------------------------------------------------------
// reactions

/// The key of `Store`: `(rule_id_with_mode, cc_id, cc)`
type StoreKey = (RuleIdWithMode, i64, Id);
/// A `Store` value: `(embedding, species) list`, reversed (head last)
type StoreVal = Vec<(Renaming, Rc<Cc>)>;
type Store = BTreeMap<StoreKey, StoreVal>;

/// A partial embedding: `(cc, embedding, species) list` (OCaml order)
type Prefix = Vec<(Id, Renaming, Rc<Cc>)>;

/// `add_to_prefix_list connected_component key prefix_list store acc`,
/// with `store` given by its lookup function (OCaml order: the head of
/// the result is the last added)
fn add_to_prefix_list(cc: Id, list_embeddings: &[(Renaming, Rc<Cc>)], prefix_list: &[Prefix], acc: Vec<Prefix>) -> Vec<Prefix> {
    // `acc` and the result: OCaml lists, kept reversed here (head last)
    let mut new_list = acc;
    for prefix in prefix_list {
        for (embedding, species) in list_embeddings {
            let mut p = Vec::with_capacity(prefix.len() + 1);
            p.push((cc, embedding.clone(), species.clone()));
            p.extend(prefix.iter().cloned());
            new_list.push(p);
        }
    }
    new_list
}

fn rev_to_list(v: &StoreVal) -> Vec<(Renaming, Rc<Cc>)> {
    v.iter().rev().cloned().collect()
}

/// `enrich_rule cache compil rule rule_id_with_mode`
fn enrich_rule(cache: &mut Cache, compil: &Compil, rule: &Rc<ElementaryRule>, mode: RuleIdWithMode) -> KResult<EnrichedRule> {
    let lhs = rule.connected_components.clone();
    let n = lhs.len() as i64;
    let lhs_cc: Vec<(i64, Id)> = lhs.iter().enumerate().map(|(i, cc)| (n - i as i64, *cc)).collect();
    let divide_rate_by = i_::divide_rule_rate_by(cache, compil, rule)?;
    Ok(EnrichedRule { comment: i_::rate_name(compil, rule, mode)?, rule_id_with_mode: mode, rule: rule.clone(), lhs, lhs_cc, divide_rate_by })
}

#[allow(clippy::too_many_arguments)]
/// `add_reaction ?max_size parameters compil enriched_rule
/// embedding_forest mixture remanent`
fn add_reaction(
    max_size: Option<i64>,
    parameters: &Parameters,
    compil: &Compil,
    enriched_rule: &Rc<EnrichedRule>,
    embedding_forest: &Matching,
    mixture: &mut Edges,
    to_be_visited: &mut Vec<Rc<Cc>>,
    network: &mut Network,
) -> KResult<()> {
    let dm = compil.debug_mode;
    let rule = &enriched_rule.rule;
    debug(dm, "REACTANTS\n", &mut []);
    let reactants = network.petrify_mixture(parameters, compil, mixture, to_be_visited)?;
    debug(dm, "PRODUCT\n", &mut []);
    let mut products = mixture.clone();
    let w = products.writes();
    let r = i_::apply(compil, rule, embedding_forest, &mut products);
    // OCaml's `Edges.t` is semi-persistent: the first imperative operation
    // of `apply` marks `mixture` outdated (`tables <- None`). The unary case
    // reuses the same mixture for every embedding (UB-143): its next
    // `build_snapshot` raises `Assert_failure` (edges.ml, line 664).
    if products.writes() != w {
        mixture.poison();
    }
    r?;
    let ok = i_::valid_mixture(compil, &mut network.cache, max_size, &mut products)?;
    if ok {
        let products = network.petrify_mixture(parameters, compil, &mut products, to_be_visited)?;
        let mut tokens = Vec::with_capacity(rule.delta_tokens.len());
        for (_, b) in &rule.delta_tokens {
            tokens.push(network.translate_token(*b as i64));
        }
        network.reactions_rev.push(((reactants, products, tokens, enriched_rule.clone()), 1));
    }
    Ok(())
}

/// `initial_network ?max_size parameters compil network initial_states
/// rules`: the species to visit (a stack)
fn initial_network(
    max_size: Option<i64>,
    parameters: &Parameters,
    compil: &Compil,
    network: &mut Network,
    initial_states: &[Rc<Cc>],
    rules: &[Rc<EnrichedRule>],
) -> KResult<Vec<Rc<Cc>>> {
    network.has_empty_lhs = Some(false);
    let dm = compil.debug_mode;
    let mut l: Vec<Rc<Cc>> = Vec::new();
    for species in initial_states {
        network.petrify_species(parameters, compil, species.clone(), &mut l)?;
    }
    for enriched_rule in rules {
        if enriched_rule.lhs_cc.is_empty() {
            let (embed, mut mixture) = i_::disjoint_union(compil, &[])?;
            debug(dm, "add new reaction", &mut []);
            network.has_empty_lhs = Some(true);
            add_reaction(max_size, parameters, compil, enriched_rule, &embed, &mut mixture, &mut l, network)?;
        }
    }
    if !compil.allow_empty_lhs && network.has_empty_lhs == Some(true) {
        network.add_ficitious_species();
    }
    Ok(l)
}

/// `compare_reaction`
fn compare_reaction(a: &(Vec<i64>, Vec<i64>, Vec<i64>, Rc<EnrichedRule>), b: &(Vec<i64>, Vec<i64>, Vec<i64>, Rc<EnrichedRule>)) -> Ordering {
    a.3.rule_id().cmp(&b.3.rule_id()).then_with(|| a.0.cmp(&b.0)).then_with(|| a.1.cmp(&b.1)).then_with(|| a.2.cmp(&b.2))
}

/// `Tools.fact` (OCaml ints)
fn fact(i: i64) -> i64 {
    let mut accu = 1i64;
    let mut i = i;
    while i >= 2 {
        accu = ocaml_compat::int63::mul(i, accu);
        i -= 1;
    }
    accu
}

/// `Tools.get_product_image_occ 1 ( * ) fact l`
fn get_product_image_occ(l: &[i64]) -> i64 {
    let mut l = l.to_vec();
    l.sort();
    if l.is_empty() {
        return 1;
    }
    let mut accu = 1i64;
    let mut k = 0;
    while k < l.len() {
        let h = l[k];
        let mut occ = 0;
        while k < l.len() && l[k] == h {
            occ += 1;
            k += 1;
        }
        accu = ocaml_compat::int63::mul(accu, fact(occ));
    }
    accu
}

/// `Tools.get_product_image_occ_2 1 ( * ) (fun i j -> fact (min i j)) l1 l2`
fn get_product_image_occ_2(l1: &[i64], l2: &[i64]) -> i64 {
    let mut a = l1.to_vec();
    a.sort();
    let mut b = l2.to_vec();
    b.sort();
    let head_count = |l: &[i64], k: usize| -> (usize, i64) {
        let h = l[k];
        let mut j = k;
        let mut occ = 0;
        while j < l.len() && l[j] == h {
            occ += 1;
            j += 1;
        }
        (j, occ)
    };
    let (mut i, mut j) = (0usize, 0usize);
    let mut accu = 1i64;
    while i < a.len() && j < b.len() {
        let f = if a[i] == b[j] {
            let (i2, o1) = head_count(&a, i);
            let (j2, o2) = head_count(&b, j);
            i = i2;
            j = j2;
            fact(o1.min(o2))
        } else if a[i] < b[j] {
            let (i2, _) = head_count(&a, i);
            i = i2;
            fact(0)
        } else {
            let (j2, _) = head_count(&b, j);
            j = j2;
            fact(0)
        };
        accu = ocaml_compat::int63::mul(accu, f);
    }
    accu
}

/// `compute_reactions ?max_size ~smash_reactions parameters compil
/// network rules initial_states` (`rules` in OCaml order: the last rule
/// first)
fn compute_reactions(
    max_size: Option<i64>,
    smash_reactions: bool,
    parameters: &Parameters,
    compil: &Compil,
    network: &mut Network,
    rules: &[Rc<ElementaryRule>],
    initial_states: &[Rc<Cc>],
) -> KResult<()> {
    let dm = compil.debug_mode;
    let n_rules = rules.len() as i64;
    let mut max_coef = network.max_stoch_coef;
    // enriched rules, in OCaml order of `List.rev rules_rev`
    let mut enriched: Vec<Rc<EnrichedRule>> = Vec::new();
    for rule in rules.iter().rev() {
        let modes = i_::valid_modes(&mut network.cache, compil, rule)?;
        max_coef = max_coef.max(rule.delta_tokens.len() as i64);
        for mode in modes {
            enriched.push(Rc::new(enrich_rule(&mut network.cache, compil, rule, mode)?));
        }
    }
    // obsmap: folded over rules_rev (the last enriched rule first)
    for ext_rule in enriched.iter().rev() {
        for (cc_id, cc) in &ext_rule.lhs_cc {
            network.cc_to_rules.add(*cc, (ext_rule.clone(), *cc_id));
        }
    }
    network.max_stoch_coef = max_coef;
    let mut to_be_visited = initial_network(max_size, parameters, compil, network, initial_states, &enriched)?;
    network.n_rules = n_rules;
    network.rules = enriched;
    let mut store: Store = BTreeMap::new();
    let mut err = Ok(());
    while let Some(new_species) = to_be_visited.pop() {
        network.clean_embed_to_current_species();
        debug(dm, "@[<v 2>@[test for the new species:@ %a@]", &mut [Arg::A(&mut pr_species(compil, &new_species, &mut err))]);
        err.clone()?;
        let all_ccs = i_::find_all_embeddings(compil, &new_species)?;
        for (cc, embed) in all_ccs {
            let pairs_rule_pos = network.cc_to_rules.get(cc);
            for (enriched_rule, pos) in pairs_rule_pos {
                if dm {
                    let mut e2 = Ok(());
                    let mut pr = |f: &mut Formatter| {
                        if let Err(e) = i_::print_rule(f, compil, &enriched_rule.rule) {
                            e2 = Err(e);
                        }
                    };
                    debug(
                        dm,
                        "@[<v 2>test for rule %i at pos %i (Aut:%i)@[%a@]",
                        &mut [Arg::I(enriched_rule.rule_id()), Arg::I(pos), Arg::I(enriched_rule.divide_rate_by), Arg::A(&mut pr)],
                    );
                    e2?;
                }
                match enriched_rule.arity() {
                    Arity::Usual | Arity::UnaryRefinement => {
                        debug(dm, "regular case", &mut []);
                        let new_key: StoreKey = (enriched_rule.rule_id_with_mode, pos, cc);
                        let new_entry = (embed.clone(), new_species.clone());
                        // store_all_embeddings = store_old + the new entry
                        // in front of its key's list
                        let lookup_old = |store: &Store, key: &StoreKey| -> Vec<(Renaming, Rc<Cc>)> { store.get(key).map(rev_to_list).unwrap_or_default() };
                        let lookup_new = |key: &StoreKey| -> Vec<(Renaming, Rc<Cc>)> {
                            if *key == new_key {
                                vec![new_entry.clone()]
                            } else {
                                Vec::new()
                            }
                        };
                        let lookup_all = |store: &Store, key: &StoreKey| -> Vec<(Renaming, Rc<Cc>)> {
                            let mut l = lookup_old(store, key);
                            if *key == new_key {
                                l.insert(0, new_entry.clone());
                            }
                            l
                        };
                        debug(dm, "new embeddings", &mut []);
                        if dm {
                            dump_store(compil, &new_key, std::slice::from_ref(&new_entry))?;
                        }
                        // the partial embedding lists (OCaml lists: kept
                        // reversed, head last)
                        let mut partial_emb_list: Vec<Prefix> = vec![Vec::new()];
                        let mut partial_with_new: Vec<Prefix> = Vec::new();
                        for (cc_id, cc2) in &enriched_rule.lhs_cc {
                            let label: StoreKey = (enriched_rule.rule_id_with_mode, *cc_id, *cc2);
                            let pel_list: Vec<Prefix> = partial_emb_list.iter().rev().cloned().collect();
                            let pwn_list: Vec<Prefix> = partial_with_new.iter().rev().cloned().collect();
                            let inner = add_to_prefix_list(*cc2, &lookup_all(&store, &label), &pwn_list, Vec::new());
                            let new_pwn = add_to_prefix_list(*cc2, &lookup_new(&label), &pel_list, inner);
                            let new_pel = add_to_prefix_list(*cc2, &lookup_old(&store, &label), &pel_list, Vec::new());
                            partial_emb_list = new_pel;
                            partial_with_new = new_pwn;
                        }
                        // store := store_all_embeddings
                        store.entry(new_key).or_default().push(new_entry.clone());
                        for list in partial_with_new.iter().rev() {
                            debug(dm, "compute one refinement", &mut []);
                            if dm {
                                let mut e3 = Ok(());
                                let mut pr = |f: &mut Formatter| {
                                    for (k, (_, _, s)) in list.iter().enumerate() {
                                        if k > 0 {
                                            f.print_space();
                                        }
                                        if let Err(e) = i_::print_chemical_species(f, Some(compil), s) {
                                            e3 = Err(e);
                                        }
                                    }
                                };
                                debug(dm, "disjoint union @[<v>%a@]", &mut [Arg::A(&mut pr)]);
                                e3?;
                            }
                            let (embed2, mut mixture) = i_::disjoint_union(compil, list)?;
                            debug(dm, "add new reaction", &mut []);
                            add_reaction(max_size, parameters, compil, &enriched_rule, &embed2, &mut mixture, &mut to_be_visited, network)?;
                        }
                        debug(dm, "@]", &mut []);
                    }
                    Arity::Unary => {
                        debug(dm, "unary case", &mut []);
                        network.add_embed_to_current_species(cc, embed.clone());
                        // emb_list_list_opt (built by consing)
                        let mut output: Vec<Vec<Renaming>> = Vec::new();
                        let mut ok = true;
                        for (cc_id, cc2) in &enriched_rule.lhs_cc {
                            let emb_list = if *cc_id == pos { vec![embed.clone()] } else { network.cc_to_embedding_to_current_species.get(*cc2) };
                            if emb_list.is_empty() {
                                ok = false;
                                break;
                            }
                            output.insert(0, emb_list);
                        }
                        if ok {
                            let (lembed, mut mix) = i_::compose_embeddings_unary_binary(compil, &enriched_rule.lhs, &output, &new_species)?;
                            for e in &lembed {
                                debug(dm, "add new reaction (unary)", &mut []);
                                add_reaction(max_size, parameters, compil, &enriched_rule, e, &mut mix, &mut to_be_visited, network)?;
                                debug(dm, "end new reaction (unary)", &mut []);
                            }
                        }
                        debug(dm, "@]", &mut []);
                    }
                }
            }
        }
        debug(dm, "@]", &mut []);
    }
    if smash_reactions {
        // fold_left consing: the reversed list, each part sorted
        let mut normalised: Vec<Reaction> = network
            .reactions()
            .map(|((r, p, t, e), n)| {
                let mut r = r.clone();
                r.sort();
                let mut p = p.clone();
                p.sort();
                let mut t = t.clone();
                t.sort();
                ((r, p, t, e.clone()), *n)
            })
            .collect();
        normalised.reverse();
        normalised.sort_by(|a, b| compare_reaction(&a.0, &b.0));
        // Tools.smash_duplicate_in_ordered_list
        ocaml_compat::stdio::with_out(|f| f.print_string("DUPL \n"));
        let mut accu: Vec<Reaction> = Vec::new();
        let mut it = normalised.into_iter().rev();
        if let Some((h, n)) = it.next() {
            let mut current = h;
            let mut nocc = n;
            for (h, n) in it {
                if compare_reaction(&h, &current) == Ordering::Equal {
                    nocc += n;
                } else {
                    accu.push((current, nocc));
                    current = h;
                    nocc = n;
                }
            }
            accu.push((current, nocc));
        }
        // accu: built by consing while walking backwards: OCaml list =
        // accu reversed; reactions_rev = OCaml list reversed = accu
        network.reactions_rev = accu;
    }
    match compil.reaction_rate_convention {
        None | Some(RateConvention::NoCorrection) => (),
        Some(RateConvention::Biochemist) | Some(RateConvention::Common) => {
            for ((r, p, _, _), nocc) in network.reactions_rev.iter_mut() {
                let correct = get_product_image_occ_2(r, p);
                *nocc = ocaml_compat::int63::mul(*nocc, correct);
            }
        }
        Some(RateConvention::DivideByNbrOfAutosInLhs) => {
            for ((r, _, _, _), nocc) in network.reactions_rev.iter_mut() {
                let correct = get_product_image_occ(r);
                *nocc = ocaml_compat::int63::mul(*nocc, correct);
            }
        }
    }
    debug(dm, "@]@.", &mut []);
    Ok(())
}

/// `dump_store store` on a one-key store
fn dump_store(compil: &Compil, key: &StoreKey, c: &[(Renaming, Rc<Cc>)]) -> KResult<()> {
    let dm = compil.debug_mode;
    let ((a, ar, dir), id, b) = key;
    let mut err = Ok(());
    let mut pr = |f: &mut Formatter| {
        if let Err(e) = i_::print_connected_component(f, Some(compil), *b) {
            err = Err(e);
        }
    };
    debug(
        dm,
        "@[<v 2>* rule:%i %s %s  cc:%i:@[%a@]:",
        &mut [
            Arg::I(*a as i64),
            Arg::s(if *ar == Arity::Usual { "@" } else { "(1)" }),
            Arg::s(if *dir == Direction::Direct { "->" } else { "<-" }),
            Arg::I(*id),
            Arg::A(&mut pr),
        ],
    );
    err?;
    for (_, s) in c {
        let mut e2 = Ok(());
        debug(dm, "%a", &mut [Arg::A(&mut pr_species(compil, s, &mut e2))]);
        e2?;
    }
    debug(dm, "@]", &mut []);
    Ok(())
}

// ---------------------------------------------------------------------------
// tokens, variables, observables

/// `convert_tokens compil network` (the tokens in decreasing order)
fn convert_tokens(compil: &Compil, network: &mut Network) {
    let n = compil.environment.tokens.size() as i64;
    for a in (0..n).rev() {
        network.translate_token(a);
    }
}

/// `convert_initial_state parameters compil intro network`
fn convert_initial_state(parameters: &Parameters, compil: &Compil, intro: &Init, network: &mut Network) -> KResult<(Expr, Vec<i64>)> {
    let (b, c) = intro;
    let expr_init = convert_alg_expr(parameters, compil, network, &(b.clone(), Loc::dummy()))?;
    let ids = if c.delta_tokens.is_empty() {
        let mut m = i_::mixture_of_init(compil, c)?;
        let cc = i_::connected_components_of_mixture(compil, &mut network.cache, &mut m)?;
        let mut acc = Vec::with_capacity(cc.len());
        let mut scratch = Vec::new();
        for x in cc.iter().rev() {
            let v = network.petrify_species(parameters, compil, x.clone(), &mut scratch)?;
            acc.insert(0, v);
        }
        acc
    } else {
        let mut acc = Vec::new();
        for (_, token) in c.delta_tokens.iter().rev() {
            let v = network.translate_token(*token as i64);
            acc.insert(0, v);
        }
        acc
    };
    Ok((expr_init, ids))
}

/// `convert_var_defs parameters compil network`
fn convert_var_defs(parameters: &Parameters, compil: &Compil, network: &mut Network) -> KResult<()> {
    // list: OCaml list, kept reversed (head last)
    let mut list: Vec<Decl> = Vec::new();
    let env = compil.environment.clone();
    for (i, (a, b)) in env.algs.decls().iter().enumerate() {
        let b = convert_alg_expr(parameters, compil, network, b)?;
        list.push(Decl::Var(network.fresh_var_id, Some(a.clone()), b));
        network.varmap.insert(i as i64, network.fresh_var_id);
        network.fresh_var_id += 1;
    }
    let mut init_tab: DynArray<Vec<i64>> = DynArray::create(ix(network.fresh_ode_var_id), Vec::new());
    let init = compil.init.clone();
    for def in init.iter() {
        let (b, c) = convert_initial_state(parameters, compil, def, network)?;
        for id in &c {
            let mut l = init_tab.get(ix(*id));
            l.insert(0, network.fresh_var_id);
            init_tab.set(ix(*id), l);
        }
        list.push(Decl::InitExpr(network.fresh_var_id, b, c));
        network.fresh_var_id += 1;
    }
    let size = list.len();
    let fresh = network.fresh_var_id;
    let mut npred: DynArray<i64> = DynArray::create(ix(fresh), 0);
    let mut lsucc: DynArray<Vec<i64>> = DynArray::create(ix(fresh), Vec::new());
    let mut dec_tab: DynArray<Option<Decl>> = DynArray::create(ix(fresh), None);
    fn add_succ(npred: &mut DynArray<i64>, lsucc: &mut DynArray<Vec<i64>>, i: i64, j: i64) {
        let v = npred.get(ix(j));
        npred.set(ix(j), 1 + v);
        let mut l = lsucc.get(ix(i));
        l.insert(0, j);
        lsucc.set(ix(i), l);
    }
    fn aux_alg(
        id: i64,
        e: &Expr,
        init_tab: &DynArray<Vec<i64>>,
        varmap: &BTreeMap<i64, i64>,
        f: &mut dyn FnMut(i64, i64),
    ) {
        match &e.0 {
            AlgExpr::Const(_) | AlgExpr::StateAlgOp(_) => (),
            AlgExpr::BinAlgOp(_, a, b) => {
                aux_alg(id, a, init_tab, varmap, f);
                aux_alg(id, b, init_tab, varmap, f);
            }
            AlgExpr::UnAlgOp(_, a) | AlgExpr::DiffKappaInstance(a, _) | AlgExpr::DiffToken(a, _) => aux_alg(id, a, init_tab, varmap, f),
            AlgExpr::If(c, y, n) => {
                aux_bool(id, c, init_tab, varmap, f);
                aux_alg(id, y, init_tab, varmap, f);
                aux_alg(id, n, init_tab, varmap, f);
            }
            AlgExpr::TokenId(i2) | AlgExpr::KappaInstance(i2) => {
                for id2 in init_tab.get(ix(*i2)) {
                    f(id, id2);
                }
            }
            AlgExpr::AlgVar(i2) => {
                if let Some(id2) = varmap.get(i2) {
                    f(id, *id2);
                }
            }
        }
    }
    fn aux_bool(id: i64, e: &BExpr, init_tab: &DynArray<Vec<i64>>, varmap: &BTreeMap<i64, i64>, f: &mut dyn FnMut(i64, i64)) {
        match &e.0 {
            BoolExpr::True | BoolExpr::False => (),
            BoolExpr::CompareOp(_, a, b) => {
                aux_alg(id, a, init_tab, varmap, f);
                aux_alg(id, b, init_tab, varmap, f);
            }
            BoolExpr::UnBoolOp(_, a) => aux_bool(id, a, init_tab, varmap, f),
            BoolExpr::BinBoolOp(_, a, b) => {
                aux_bool(id, a, init_tab, varmap, f);
                aux_bool(id, b, init_tab, varmap, f);
            }
        }
    }
    // List.iter over the OCaml list (head first)
    for decl in list.iter().rev() {
        match decl {
            Decl::DummyDecl => (),
            Decl::InitExpr(id, b, _) | Decl::Var(id, _, b) => {
                dec_tab.set(ix(*id), Some(decl.clone()));
                aux_alg(*id, b, &init_tab, &network.varmap, &mut |i, j| add_succ(&mut npred, &mut lsucc, i, j));
            }
        }
    }
    // top_sort
    let mut to_be_visited: Vec<i64> = Vec::new(); // OCaml list, head first
    {
        let mut k = fresh - 1;
        let mut l: Vec<i64> = Vec::new();
        while k >= FST_ID {
            if npred.get(ix(k)) == 0 {
                l.push(k);
            }
            k -= 1;
        }
        // built by consing from the top: ascending
        l.reverse();
        to_be_visited.extend(l);
    }
    let mut visited: Vec<i64> = Vec::new();
    // `to_be_visited` as a stack: head = last element
    to_be_visited.reverse();
    while let Some(h) = to_be_visited.pop() {
        for j in lsucc.get(ix(h)) {
            let old = npred.get(ix(j));
            npred.set(ix(j), old - 1);
            if old == 1 {
                to_be_visited.push(j);
            }
        }
        visited.push(h);
    }
    // `List.rev_map decl l` on the visit order: reversed
    let top_sort: Vec<Decl> = visited.iter().rev().map(|x| dec_tab.get(ix(*x)).unwrap_or(Decl::DummyDecl)).collect();
    if top_sort.len() == size {
        network.var_declaration = top_sort;
        Ok(())
    } else {
        ocaml_compat::stdio::with_out(|f| f.print_string("Circular dependencies\n"));
        Err(kappa_ds::error::ocaml_assert_failure("core/odes/odes.ml", 1251, 6, 18))
    }
}

/// `convert_obs parameters compil network`
fn convert_obs(parameters: &Parameters, compil: &Compil, network: &mut Network) -> KResult<()> {
    let env = compil.environment.clone();
    for obs in &env.observables {
        let e = convert_alg_expr(parameters, compil, network, &(obs.0.clone(), Loc::dummy()))?;
        network.obs.push((network.n_obs, e));
        network.n_obs += 1;
    }
    network.n_obs -= 1;
    Ok(())
}

/// DV-4 (UB-140): the depth of `smart_map (smart_map f) tests` past which
/// OCaml KaDE dies with `Stack_overflow` while it turns the initial state
/// into species (`Instantiation.subst_map_agent_in_event`), both in
/// `network_from_compil` ("-initial states") and, with
/// `--with-symmetries`, in `compute_symmetries_from_model`. Calibrated for
/// KaDE (DNA ladders A = 9973, job 316133: NB = 5 passes this step, NB = 6
/// overflows in it, with and without symmetries; KaSa's limit is 174 534);
/// see DEVIATIONS.md. big_1: depth 875 003.
const DV4_SMART_MAP_DEPTH: usize = 174_536;

/// `species_of_initial_state compil network list`
fn species_of_initial_state(compil: &Compil, network: &mut Network) -> KResult<Vec<Rc<Cc>>> {
    let init = compil.init.clone();
    kappa_terms::instantiation::with_smart_map_depth_limit(DV4_SMART_MAP_DEPTH, || {
        i_::species_of_initial_state(compil, &mut network.cache, &init)
    })
}

fn check_time_homogeneity(ignore_obs: bool, network: &mut Network) {
    let vars = network.var_declaration.iter().all(|d| match d {
        Decl::DummyDecl | Decl::InitExpr(..) => true,
        Decl::Var(_, _, e) => is_time_homogeneous(&e.0),
    });
    let obs = ignore_obs || network.obs.iter().all(|(_, e)| is_time_homogeneous(&e.0));
    let rates = network.rules.iter().all(|r| match i_::rate(&r.rule, r.arity()) {
        None => true,
        Some(rate) => is_time_homogeneous(&rate.0),
    });
    network.time_homogeneous_vars = Some(vars);
    network.time_homogeneous_obs = Some(obs);
    network.time_homogeneous_rates = Some(rates);
}

/// `network_from_compil ?max_size ~smash_reactions ~ignore_obs
/// parameters compil network`
pub fn network_from_compil(
    max_size: Option<i64>,
    smash_reactions: bool,
    ignore_obs: bool,
    parameters: &Parameters,
    compil: &Compil,
    network: &mut Network,
) -> KResult<()> {
    let log = kasim::cli_init::log;
    log("+ generate the network... ");
    let rules: Vec<Rc<ElementaryRule>> = i_::get_rules(compil).into_iter().map(|r| Rc::new(r.clone())).collect();
    log("\t -initial states ");
    let initial_state = species_of_initial_state(compil, network)?;
    log("\t -saturating the set of molecular species ");
    compute_reactions(max_size, smash_reactions, parameters, compil, network, &rules, &initial_state)?;
    log("\t -tokens ");
    convert_tokens(compil, network);
    log("\t -variables ");
    convert_var_defs(parameters, compil, network)?;
    log("\t -observables ");
    convert_obs(parameters, compil, network)?;
    log("\t -check time homogeneity ");
    check_time_homogeneity(ignore_obs, network);
    Ok(())
}

// ---------------------------------------------------------------------------
// sorting rules and declarations (export_network)

/// `coef`
#[derive(Debug, Clone)]
pub enum Coef {
    R(Expr),
    S(i64, Expr),
}

/// `sort_rules_and_decl`
#[derive(Debug, Clone, Default)]
pub struct SortRulesAndDecl {
    pub const_decl_set: BTreeSet<String>,
    pub const_decl: Vec<Decl>,
    pub var_decl: Vec<Decl>,
    pub init: Vec<Decl>,
    pub const_rate: Vec<(Rc<EnrichedRule>, Vec<Coef>)>,
    pub var_rate: Vec<(Rc<EnrichedRule>, Vec<Coef>)>,
}

/// `split_var_declaration network init_sort_rules_and_decl`
fn split_var_declaration(network: &Network) -> SortRulesAndDecl {
    let mut s = SortRulesAndDecl::default();
    for decl in &network.var_declaration {
        match decl {
            Decl::DummyDecl | Decl::Var(_, None, _) | Decl::InitExpr(..) => s.init.push(decl.clone()),
            Decl::Var(_, Some(a), b) => {
                if is_constant(&b.0) {
                    s.const_decl_set.insert(a.clone());
                    s.const_decl.push(decl.clone());
                } else {
                    s.var_decl.push(decl.clone());
                }
            }
        }
    }
    s
}

fn flatten_rate((id, mode, direct): RuleIdWithMode) -> RuleIdWithMode {
    match mode {
        Arity::Unary | Arity::Usual => (id, mode, direct),
        Arity::UnaryRefinement => (id, Arity::Unary, direct),
    }
}

fn flatten_coef((id, _, direct): RuleIdWithMode) -> RuleIdWithMode {
    (id, Arity::Usual, direct)
}

/// `split_rules_and_decl parameters compil network`
pub fn split_rules_and_decl(parameters: &Parameters, compil: &Compil, network: &mut Network) -> KResult<SortRulesAndDecl> {
    let mut sort = split_var_declaration(network);
    let mut rate_set: BTreeSet<RuleIdWithMode> = BTreeSet::new();
    let mut coef_set: BTreeSet<RuleIdWithMode> = BTreeSet::new();
    let rules = network.rules.clone();
    for enriched_rule in &rules {
        if rate_set.contains(&flatten_rate(enriched_rule.rule_id_with_mode)) {
            continue;
        }
        let Some(rate) = i_::rate(&enriched_rule.rule, enriched_rule.arity()) else {
            continue;
        };
        rate_set.insert(flatten_rate(enriched_rule.rule_id_with_mode));
        // const_list / var_list: OCaml lists (head last here)
        let mut const_list: Vec<Coef> = Vec::new();
        let mut var_list: Vec<Coef> = Vec::new();
        let rate = convert_alg_expr(parameters, compil, network, rate)?;
        if is_constant(&rate.0) {
            const_list.push(Coef::R(rate));
        } else {
            var_list.push(Coef::R(rate));
        }
        if !coef_set.contains(&flatten_coef(enriched_rule.rule_id_with_mode)) {
            coef_set.insert(flatten_coef(enriched_rule.rule_id_with_mode));
            for (n, (expr, _)) in (1..).zip(enriched_rule.rule.delta_tokens.iter()) {
                let rate = convert_alg_expr(parameters, compil, network, expr)?;
                if is_constant(&rate.0) {
                    const_list.push(Coef::S(n, rate));
                } else {
                    var_list.push(Coef::S(n, rate));
                }
            }
        }
        if !const_list.is_empty() {
            const_list.reverse();
            sort.const_rate.push((enriched_rule.clone(), const_list));
        }
        if !var_list.is_empty() {
            var_list.reverse();
            sort.var_rate.push((enriched_rule.clone(), var_list));
        }
    }
    Ok(sort)
}

// ---------------------------------------------------------------------------
// symmetries

/// `compute_symmetries_from_model parameters compil network contact_map`
pub fn compute_symmetries_from_model(
    parameters: &Parameters,
    compil: &Compil,
    network: &mut Network,
    contact_map: &kappa_kasa::public_data_json::ContactMap,
) -> KResult<()> {
    let chemical_species = species_of_initial_state(compil, network)?;
    let sym = i_::detect_symmetries(parameters, compil, &mut network.cache, &chemical_species, contact_map)?;
    network.symmetries = Some(sym);
    Ok(())
}

/// `set_to_forward_symmetries_from_model network`
pub fn set_to_forward_symmetries_from_model(network: &mut Network) {
    network.sym_reduction = match network.symmetries.as_ref().and_then(|s| s.rules_and_alg_expr.clone()) {
        None => Reduction::Ground,
        Some(sym) => Reduction::Forward(sym),
    };
}

/// `set_to_backward_symmetries_from_model network`
pub fn set_to_backward_symmetries_from_model(network: &mut Network) {
    network.sym_reduction = match network.symmetries.as_ref().and_then(|s| s.rules_and_initial_states.clone()) {
        None => Reduction::Ground,
        Some(sym) => Reduction::Backward(sym),
    };
}

/// `print_symmetries parameters compil network`
pub fn print_symmetries(parameters: &Parameters, compil: &Compil, network: &Network) -> KResult<()> {
    match &network.symmetries {
        None => Ok(()),
        Some(sym) => i_::print_symmetries(parameters, compil, sym),
    }
}

/// `init_bwd_bisim_info network`
pub fn init_bwd_bisim_info(network: &Network) -> Option<kappa_symmetries::lkappa_group_action::BwdBisimInfo> {
    match &network.sym_reduction {
        Reduction::Backward(red) => Some(i_::init_bwd_bisim_info(red.clone())),
        _ => None,
    }
}
