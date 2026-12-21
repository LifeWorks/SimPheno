//! The KaDE half of core/symmetries/symmetry_interface.ml (the network
//! interface `I` of `Odes.Make`): the `compil` record, `get_compil` (with
//! `saturate_domain_with_symmetric_patterns`), the printers, the
//! embeddings, the rule modes and rates. The caches and the parts KaSa uses
//! are in `kappa_symmetries::symmetry_interface` (Phase 8d).

use crate::cli::{self, Preprocessed};
use crate::args::RunCli;
use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::{Annoted, Loc};
use kappa_ds::renaming::Renaming;
use kappa_logging::loggers::Encoding;
use kappa_odes::Count;
use kappa_params::remanent_parameters_sig::{Parameters, RateConvention};
use kappa_params::symbol_table::{self as stbl, SymbolTable, SYMBOL_TABLE_V3, SYMBOL_TABLE_V4};
use kappa_sitegraph::edges::Edges;
use kappa_symmetries::kade_backend;
use kappa_symmetries::lkappa_auto;
use kappa_symmetries::lkappa_group_action::{self, BwdBisimInfo};
use kappa_symmetries::rule_modes::{Arity, Direction};
use kappa_symmetries::symmetries::{self, Reduction, SymmetriesT};
use kappa_symmetries::symmetry_interface::{self as si, Cache};
use kappa_terms::alg_expr::{AlgExpr, BoolExpr};
use kappa_terms::contact_map::ContactMap;
use kappa_terms::matching::{self, Matching, ObsAcc};
use kappa_terms::model::Model;
use kappa_terms::pattern::{self, Cc, Env, Id, Link, PreEnv, SharingLevel};
use kappa_terms::primitives::transformation::Transformation;
use kappa_terms::primitives::{ElementaryRule, Modification, PAlgExpr, PBoolExpr, PrintExpr};
use kasim::cli_init::Failure;
use ocaml_compat::format::Formatter;
use std::cmp::Ordering;
use std::rc::Rc;

pub type Init = kappa_grammar::eval::Init;
pub type RuleIdWithMode = (usize, Arity, Direction);

/// `Symmetry_interface.compil`
#[derive(Clone)]
pub struct Compil {
    pub debug_mode: bool,
    pub contact_map: Rc<ContactMap>,
    pub environment: Rc<Model>,
    pub init: Rc<Vec<Init>>,
    pub rule_rate_convention: RateConvention,
    pub reaction_rate_convention: Option<RateConvention>,
    pub show_reactions: bool,
    pub count: Count,
    pub internal_meaning: Count,
    pub compute_jacobian: bool,
    pub symbol_table: SymbolTable,
    pub allow_empty_lhs: bool,
}

/// `unbreakable_symbol_table_dotnet`
fn unbreakable_dotnet() -> SymbolTable {
    stbl::not_breakable(&stbl::to_dotnet(&SYMBOL_TABLE_V3))
}

impl Compil {
    pub fn domain(&self) -> &Env {
        self.environment.domain()
    }

    /// `to_dotnet`
    pub fn to_dotnet(&self) -> Compil {
        Compil { symbol_table: unbreakable_dotnet(), ..self.clone() }
    }

    /// `with_dot_and_plus`
    pub fn with_dot_and_plus(&self) -> Compil {
        let d = unbreakable_dotnet();
        Compil { symbol_table: SymbolTable { agent_sep_plus: d.agent_sep_plus, agent_sep_dot: d.agent_sep_dot, ..self.symbol_table.clone() }, ..self.clone() }
    }

    pub fn do_we_count_in_embeddings(&self) -> bool {
        self.count == Count::Embeddings
    }

    pub fn internal_meaning_is_nembeddings(&self) -> bool {
        self.internal_meaning == Count::Embeddings
    }
}

/// The options of `get_compil`
pub struct CompilOpts {
    pub debug_mode: bool,
    pub dotnet: bool,
    pub rule_rate_convention: RateConvention,
    pub reaction_rate_convention: Option<RateConvention>,
    pub show_reactions: bool,
    pub count: Count,
    pub internal_meaning: Count,
    pub compute_jacobian: bool,
}

/// `Model.fold_mixture_in_expr f x env` (algebraic variables,
/// observables, rules, perturbations)
/// a fold function over the mixtures of the expressions
type FoldF<'a, A> = &'a mut dyn FnMut(A, &[Vec<Id>]) -> KResult<A>;

fn fold_mixture_in_expr<A>(env: &Model, x: A, f: FoldF<'_, A>) -> KResult<A> {
    fn alg<A>(f: FoldF<'_, A>, x: A, e: &PAlgExpr) -> KResult<A> {
        match e {
            AlgExpr::KappaInstance(i) => f(x, i),
            AlgExpr::DiffKappaInstance(..) => {
                Err(KappaError::Failure("Alg_expr.fold_on_mixture doesn't know what to do of DIFF_KAPPA_INSTANCE".into()))
            }
            AlgExpr::Const(_) | AlgExpr::AlgVar(_) | AlgExpr::TokenId(_) | AlgExpr::StateAlgOp(_) => Ok(x),
            AlgExpr::DiffToken(a, _) => alg(f, x, &a.0),
            AlgExpr::BinAlgOp(_, a, b) => {
                let x = alg(f, x, &a.0)?;
                alg(f, x, &b.0)
            }
            AlgExpr::UnAlgOp(_, a) => alg(f, x, &a.0),
            AlgExpr::If(c, u, v) => {
                let x = alg(f, x, &u.0)?;
                let x = alg(f, x, &v.0)?;
                bool_(f, x, &c.0)
            }
        }
    }
    fn bool_<A>(f: FoldF<'_, A>, x: A, e: &PBoolExpr) -> KResult<A> {
        match e {
            BoolExpr::True | BoolExpr::False => Ok(x),
            BoolExpr::BinBoolOp(_, a, b) => {
                let x = bool_(f, x, &a.0)?;
                bool_(f, x, &b.0)
            }
            BoolExpr::UnBoolOp(_, a) => bool_(f, x, &a.0),
            BoolExpr::CompareOp(_, a, b) => {
                let x = alg(f, x, &a.0)?;
                alg(f, x, &b.0)
            }
        }
    }
    fn rule<A>(f: FoldF<'_, A>, x: A, r: &ElementaryRule) -> KResult<A> {
        let mut x = alg(f, x, &r.rate.0)?;
        if let Some((e, _)) = &r.unary_rate {
            x = alg(f, x, &e.0)?;
        }
        for (e, _) in &r.delta_tokens {
            x = alg(f, x, &e.0)?;
        }
        Ok(x)
    }
    fn print<A>(f: FoldF<'_, A>, mut x: A, l: &[PrintExpr<PAlgExpr>]) -> KResult<A> {
        for p in l {
            if let PrintExpr::AlgPexpr(e) = p {
                x = alg(f, x, &e.0)?;
            }
        }
        Ok(x)
    }
    let mut x = x;
    for (_, e) in env.algs.decls() {
        x = alg(f, x, &e.0)?;
    }
    for e in &env.observables {
        x = alg(f, x, &e.0)?;
    }
    for r in &env.rules {
        x = rule(f, x, r)?;
    }
    for p in &env.interventions {
        x = bool_(f, x, &p.precondition.0)?;
        for m in &p.effect {
            x = match m {
                Modification::IterRule(e, r) => {
                    let x = alg(f, x, &e.0)?;
                    rule(f, x, r)?
                }
                Modification::Update(_, e) => alg(f, x, &e.0)?,
                Modification::Snapshot(_, p) | Modification::Stop(p) | Modification::Din(_, p) | Modification::DinOff(p) => print(f, x, p)?,
                Modification::Print(fn_, p) => {
                    let x = print(f, x, p)?;
                    print(f, x, fn_)?
                }
                Modification::Species(p, _, _) => print(f, x, p)?,
                Modification::Cflow(..) | Modification::CflowOff(..) | Modification::SpeciesOff(_) | Modification::PlotEntry => x,
            };
        }
        x = bool_(f, x, &p.repeat.0)?;
    }
    Ok(x)
}

/// `saturate_domain_with_symmetric_patterns ~debug_mode bwd_bisim_info env`
fn saturate_domain_with_symmetric_patterns(debug_mode: bool, bsi: &mut BwdBisimInfo, env: Model) -> KResult<Model> {
    let preenv = PreEnv::of_env(env.domain());
    let preenv = fold_mixture_in_expr(&env, preenv, &mut |domain, ccs| {
        lkappa_group_action::saturate_domain_with_symmetric_patterns(debug_mode, false, &env, bsi, ccs, domain)
    })?;
    let (domain, _) = pattern::finalize(debug_mode, SharingLevel::NoSharing, preenv, &env.contact_map)?;
    Ok(Model { domain: Rc::new(domain), ..env })
}

/// `get_compil ~debug_mode ~dotnet ?bwd_bisim ~rule_rate_convention
/// ?reaction_rate_convention ~show_reactions ~count ~internal_meaning
/// ~compute_jacobian cli_args preprocessed_ast`
pub fn get_compil(
    o: &CompilOpts,
    bwd_bisim: Option<&mut BwdBisimInfo>,
    cli_args: &RunCli,
    debug_mode_on: bool,
    pre: &Preprocessed,
) -> Result<Compil, Failure> {
    let c = cli::compile(cli_args, debug_mode_on, pre)?;
    let env = match bwd_bisim {
        None => c.env,
        Some(bsi) => saturate_domain_with_symmetric_patterns(o.debug_mode, bsi, c.env)?,
    };
    let compil = Compil {
        debug_mode: o.debug_mode,
        environment: Rc::new(env),
        contact_map: Rc::new(c.contact_map),
        init: Rc::new(c.init_l),
        rule_rate_convention: o.rule_rate_convention,
        reaction_rate_convention: o.reaction_rate_convention,
        show_reactions: o.show_reactions,
        count: o.count,
        internal_meaning: o.internal_meaning,
        compute_jacobian: o.compute_jacobian,
        allow_empty_lhs: true,
        symbol_table: stbl::not_breakable(if cli_args.syntax_v3 { &SYMBOL_TABLE_V3 } else { &SYMBOL_TABLE_V4 }),
    };
    Ok(if o.dotnet { Compil { allow_empty_lhs: false, ..compil }.to_dotnet() } else { compil })
}

// ---------------------------------------------------------------------------
// printers

fn st_opt(compil: Option<&Compil>) -> SymbolTable {
    match compil {
        None => SYMBOL_TABLE_V4,
        Some(c) => c.symbol_table.clone(),
    }
}

/// `print_chemical_species ?compil f cc` (`@[<h>...@]`)
pub fn print_chemical_species(f: &mut Formatter, compil: Option<&Compil>, cc: &Cc) -> KResult<()> {
    let st = st_opt(compil);
    f.open_hbox();
    kade_backend::pattern_pr::print_cc(f, true, compil.map(|c| c.domain()), None, compil.is_some_and(|c| c.debug_mode), false, &st, cc)?;
    f.close_box();
    Ok(())
}

/// `print_token ?compil fmt k`
pub fn print_token(f: &mut Formatter, compil: Option<&Compil>, k: usize) -> KResult<()> {
    kappa_terms::model::print_token(f, compil.map(|c| &*c.environment), k)
}

/// `print_connected_component ?compil f id`
pub fn print_connected_component(f: &mut Formatter, compil: Option<&Compil>, id: Id) -> KResult<()> {
    let st = st_opt(compil);
    kade_backend::pattern_pr::print(f, compil.map(|c| c.domain()), compil.is_some_and(|c| c.debug_mode), false, &st, id)
}

/// `print_rule ~compil f r`
pub fn print_rule(f: &mut Formatter, compil: &Compil, r: &ElementaryRule) -> KResult<()> {
    kade_backend::kappa_printer_pr::decompiled_rule(f, compil.debug_mode, true, &compil.symbol_table, &compil.environment, r)
}

/// `print_rule_name ?compil f r`
pub fn print_rule_name(f: &mut Formatter, compil: Option<&Compil>, r: &ElementaryRule) -> KResult<()> {
    let st = st_opt(compil);
    kade_backend::print_ast_rule(f, compil.is_some_and(|c| c.debug_mode), compil.map(|c| &*c.environment), &st, r.syntactic_rule)
}

/// `string_of_var_id ?compil ?init_mode logger r` (on the logger's
/// encoding)
pub fn string_of_var_id(compil: Option<&Compil>, init_mode: Option<bool>, enc: Encoding, r: i64) -> String {
    let f = || match enc {
        Encoding::Mathematica | Encoding::Maple => {
            format!("var{}{}", r, if init_mode == Some(true) { "" } else { "(t)" })
        }
        Encoding::Octave | Encoding::Matlab => format!("var({r})"),
        _ => String::new(),
    };
    match compil {
        None => f(),
        Some(c) => {
            let algs = c.environment.algs.decls();
            match usize::try_from(r - 1).ok().and_then(|i| algs.get(i)) {
                Some((name, _)) => name.clone(),
                None => f(),
            }
        }
    }
}

/// `rate_name compil rule rule_id`
pub fn rate_name(compil: &Compil, rule: &ElementaryRule, (_, arity, direction): RuleIdWithMode) -> KResult<String> {
    let mut err = Ok(());
    let mut s = ocaml_compat::format::asprint(|f| err = print_rule_name(f, Some(compil), rule));
    err?;
    if arity != Arity::Usual {
        s.extend_from_slice(b" (unary context)");
    }
    if direction == Direction::Op {
        s.extend_from_slice(b" (op)");
    }
    Ok(ocaml_compat::ostr::of_bytes(&s))
}

// ---------------------------------------------------------------------------
// species and embeddings

/// `nbr_automorphisms_in_chemical_species ~debug_mode x`
pub fn nbr_automorphisms_in_chemical_species(debug_mode: bool, x: &Cc) -> KResult<i64> {
    Ok(pattern::automorphisms(debug_mode, x)?.len() as i64)
}

/// `connected_components_of_mixture compil cache e`
pub fn connected_components_of_mixture(compil: &Compil, cache: &mut Cache, e: &mut Edges) -> KResult<Vec<Rc<Cc>>> {
    let cc_cache = cache.cc_cache.clone();
    let (cc_cache, acc) = kappa_terms::pattern_decompiler::patterns_of_mixture(
        compil.debug_mode,
        &compil.contact_map,
        compil.domain().signatures(),
        cc_cache,
        e,
    )?;
    cache.cc_cache = cc_cache;
    Ok(acc)
}

/// `Primitives.fully_specified_pattern_to_positive_transformations cc`
fn fully_specified_pattern_to_positive_transformations(cc: &Cc) -> Vec<Transformation<(usize, usize)>> {
    let (_, tr) = pattern::fold_by_type(
        cc,
        (kappa_ds::map::Map::<usize, (usize, usize)>::empty(), Vec::new()),
        |pos, agent_type, intf, (emb, mut g)| {
            let a = (pos, agent_type);
            g.push(Transformation::Agent(a));
            let emb = emb.add(pos, a);
            for (site, (l, i)) in intf.iter().enumerate() {
                if *i != -1 {
                    g.push(Transformation::PositiveInternalized(a, site, *i as usize));
                }
                match l {
                    Link::UnSpec | Link::Free => g.push(Transformation::Freed((a, site))),
                    Link::Link(x2, s2) => {
                        if let Some(ag2) = emb.find_option(x2) {
                            g.push(Transformation::Linked((a, site), (*ag2, *s2)));
                        }
                    }
                }
            }
            (emb, g)
        },
    );
    // built in order (OCaml conses, then `List.rev`)
    tr
}

/// OCaml's `compare` on `(int * Renaming.t)`
fn cmp_emb(a: &(Id, Renaming), b: &(Id, Renaming)) -> Ordering {
    a.0.cmp(&b.0).then_with(|| a.1.poly_compare(&b.1))
}

/// `find_all_embeddings compil cc`: `Evaluator.find_all_embeddings
/// ~debug_mode:true` then `Tools.remove_double_elements`
pub fn find_all_embeddings(compil: &Compil, cc: &Cc) -> KResult<Vec<(Id, Renaming)>> {
    let tr = fully_specified_pattern_to_positive_transformations(cc);
    let env = &compil.environment;
    let domain = env.domain();
    let sigs = env.signatures();
    let mut graph = Edges::empty(false);
    for t in &tr {
        match t {
            Transformation::Agent((id, ty)) => {
                graph.add_agent(Some(*id), sigs, *ty)?;
            }
            Transformation::Freed(((id, _), s)) => graph.add_free(*id, *s)?,
            Transformation::Linked((nc, s), (nc2, s2)) => {
                graph.add_link(*nc, *s, *nc2, *s2)?;
            }
            Transformation::PositiveInternalized((id, _), s, i) => graph.add_internal(*id, *s, *i)?,
            Transformation::NegativeWhatEver(_) => {
                return Err(KappaError::internal("NegativeWhatEver in positive update", &Loc::dummy()))
            }
            Transformation::NegativeInternalized(_) => {
                return Err(KappaError::internal("NegativeInternalized in positive update", &Loc::dummy()))
            }
        }
    }
    let dm = true;
    let mut acc = ObsAcc::empty();
    for t in &tr {
        match t {
            Transformation::Agent(nc) => matching::observables_from_agent(domain, &graph, &mut acc, *nc)?,
            Transformation::Freed((nc, s)) => matching::observables_from_free(dm, domain, &graph, &mut acc, *nc, *s)?,
            Transformation::Linked((nc, s), (nc2, s2)) => {
                matching::observables_from_link(dm, domain, &graph, &mut acc, *nc, *s, *nc2, *s2)?
            }
            Transformation::PositiveInternalized(nc, s, i) => {
                matching::observables_from_internal(dm, domain, &graph, &mut acc, *nc, *s, *i)?
            }
            Transformation::NegativeInternalized(_) | Transformation::NegativeWhatEver(_) => (),
        }
    }
    let mut l: Vec<(Id, Renaming)> = Vec::new();
    for (p, (root, _)) in acc.obs_in_list_order() {
        l.push((*p, matching::reconstruct_renaming(dm, domain, &graph, *p, *root)?));
    }
    // Tools.remove_double_elements: sort, keep the first of equal runs,
    // the result reversed
    l.sort_by(cmp_emb);
    let mut out: Vec<(Id, Renaming)> = Vec::with_capacity(l.len());
    for h in l {
        if out.last().is_some_and(|o| cmp_emb(o, &h) == Ordering::Equal) {
            continue;
        }
        out.push(h);
    }
    out.reverse();
    Ok(out)
}

/// `find_embeddings compil cc species`
pub fn find_embeddings(compil: &Compil, cc: Id, species: &Cc) -> KResult<Vec<Renaming>> {
    pattern::embeddings_to_fully_specified(compil.debug_mode, compil.domain(), cc, species)
}

/// `add_fully_specified_to_graph ~debug_mode sigs graph cc`
fn add_fully_specified_to_graph(debug_mode: bool, sigs: &kappa_sitegraph::signature::Signatures, graph: &mut Edges, cc: &Cc) -> KResult<Renaming> {
    let r: KResult<kappa_ds::map::Map<usize, (usize, usize)>> = pattern::fold_by_type(cc, Ok(kappa_ds::map::Map::empty()), |pos, agent_type, intf, emb| {
        let emb = emb?;
        let a = graph.add_agent(None, sigs, agent_type)?;
        let ag = (a, agent_type);
        let emb = emb.add(pos, ag);
        for (site, (l, i)) in intf.iter().enumerate() {
            if *i != -1 {
                graph.add_internal(a, site, *i as usize)?;
            }
            match l {
                Link::UnSpec | Link::Free => graph.add_free(a, site)?,
                Link::Link(x2, s2) => {
                    if let Some(ag2) = emb.find_option(x2) {
                        graph.add_link(ag, site, *ag2, *s2)?;
                    }
                }
            }
        }
        Ok(emb)
    });
    let e = r?;
    let ren = Renaming::empty();
    let mut out = true;
    for (i, (a, _)) in e.bindings() {
        out = out && ren.imperative_add(debug_mode, i, a)?;
    }
    if !out {
        return Err(kappa_ds::error::ocaml_assert_failure("core/symmetries/symmetry_interface.ml", 242, 11, 21));
    }
    Ok(ren)
}

/// `f ~debug_mode ren acc (i, _cc) em`
fn compose_f(debug_mode: bool, ren: &Renaming, acc: Vec<Matching>, i: usize, em: &[Renaming]) -> KResult<Vec<Matching>> {
    let mut out = Vec::new();
    for m in &acc {
        for r in em {
            if let Some(m2) = m.add_cc(i, &Renaming::compose(debug_mode, true, r, ren)?) {
                out.push(m2);
            }
        }
    }
    Ok(out)
}

/// `compose_embeddings_unary_binary compil p emb_list x` (`emb_list` in
/// OCaml list order, as `p` reversed)
pub fn compose_embeddings_unary_binary(compil: &Compil, p: &[Id], emb_list: &[Vec<Renaming>], x: &Cc) -> KResult<(Vec<Matching>, Edges)> {
    let mut mix = Edges::empty(false);
    let ren = add_fully_specified_to_graph(compil.debug_mode, compil.environment.signatures(), &mut mix, x)?;
    // cc_list: (n-1, p.(n-1)) :: ... :: (0, p.(0))
    let n = p.len();
    if n != emb_list.len() {
        return Err(KappaError::InvalidArgument("List.fold_left2".into()));
    }
    let mut matc = vec![Matching::empty()];
    for (k, em) in emb_list.iter().enumerate() {
        matc = compose_f(compil.debug_mode, &ren, matc, n - 1 - k, em)?;
    }
    Ok((matc, mix))
}

/// `disjoint_union compil l` (the matching and the mixture)
pub fn disjoint_union(compil: &Compil, l: &[(Id, Renaming, Rc<Cc>)]) -> KResult<(Matching, Edges)> {
    let sigs = compil.environment.signatures();
    let mut i = l.len();
    let mut em = Matching::empty();
    let mut mix = Edges::empty(false);
    for (_, r, cc) in l {
        i -= 1;
        let r2 = add_fully_specified_to_graph(compil.debug_mode, sigs, &mut mix, cc)?;
        let r3 = Renaming::compose(compil.debug_mode, false, r, &r2)?;
        em = em.add_cc(i, &r3).unwrap_or_else(Matching::empty);
    }
    Ok((em, mix))
}

/// `apply compil rule inj_nodes mix`
pub fn apply(compil: &Compil, rule: &ElementaryRule, inj_nodes: &Matching, mix: &mut Edges) -> KResult<()> {
    si::apply_sigs(compil.debug_mode, &compil.environment, rule, inj_nodes, mix)
}

/// `mixture_of_init compil c`
pub fn mixture_of_init(compil: &Compil, c: &ElementaryRule) -> KResult<Edges> {
    si::mixture_of_init_sigs(compil.debug_mode, &compil.environment, c)
}

/// `valid_mixture compil cache ?max_size mixture`
pub fn valid_mixture(compil: &Compil, cache: &mut Cache, max_size: Option<i64>, mixture: &mut Edges) -> KResult<bool> {
    match max_size {
        None => Ok(true),
        Some(n) => {
            let l = connected_components_of_mixture(compil, cache, mixture)?;
            Ok(l.iter().all(|cc| (pattern::size_of_cc(cc) as i64) <= n))
        }
    }
}

// ---------------------------------------------------------------------------
// rules

fn is_zero(e: &PAlgExpr) -> bool {
    match e {
        AlgExpr::Const(a) => a.is_zero(),
        _ => false,
    }
}

/// `n_cc cache compil rule` (cached per syntactic rule)
fn n_cc(cache: &mut Cache, compil: &Compil, rule: &ElementaryRule) -> KResult<i64> {
    if let Some(n) = cache.n_cc.get(rule.syntactic_rule) {
        return Ok(n);
    }
    let lkappa_rule = ast_rule(compil, rule.syntactic_rule)?;
    let n = lkappa_auto::n_cc(&mut cache.rule_cache, lkappa_rule)?;
    cache.n_cc.set(rule.syntactic_rule, Some(n));
    Ok(n)
}

/// `Model.get_ast_rule env i`
fn ast_rule(compil: &Compil, i: usize) -> KResult<&kappa_terms::lkappa::Rule> {
    let i = i.checked_sub(1).ok_or_else(KappaError::index_out_of_bounds)?;
    Ok(&compil.environment.ast_rules.get(i).ok_or_else(KappaError::index_out_of_bounds)?.2 .0)
}

/// `valid_modes cache compil rule`
pub fn valid_modes(cache: &mut Cache, compil: &Compil, rule: &ElementaryRule) -> KResult<Vec<RuleIdWithMode>> {
    let id = rule.syntactic_rule;
    let arity = n_cc(cache, compil, rule)?;
    let arity2 = rule.connected_components.len() as i64;
    if arity2 > arity {
        return Err(kappa_ds::error::ocaml_assert_failure("core/symmetries/symmetry_interface.ml", 364, 11, 28));
    }
    let mut mode_list: Vec<Arity> = Vec::new();
    if arity == arity2 {
        // add_not_zero Usual rate (add_not_none_not_zero Unary unary_rate [])
        if let Some((e, _)) = &rule.unary_rate {
            if !is_zero(&e.0) {
                mode_list.push(Arity::Unary);
            }
        }
        if !is_zero(&rule.rate.0) {
            mode_list.insert(0, Arity::Usual);
        }
    } else if arity2 == 1 && arity == 2 {
        let lkappa_rule = ast_rule(compil, id)?;
        if let Some((e, _)) = &lkappa_rule.r_un_rate {
            if !is_zero_lkappa(&e.0) {
                mode_list.push(Arity::UnaryRefinement);
            }
        }
    }
    Ok(mode_list.into_iter().map(|x| (id, x, Direction::Direct)).collect())
}

/// `is_zero` on the rate of an LKappa rule
fn is_zero_lkappa<M, I>(e: &AlgExpr<M, I>) -> bool {
    match e {
        AlgExpr::Const(a) => a.is_zero(),
        _ => false,
    }
}

/// `rate _compil rule (_, arity, _)`
pub fn rate(rule: &ElementaryRule, arity: Arity) -> Option<&Annoted<PAlgExpr>> {
    match arity {
        Arity::Usual => Some(&rule.rate),
        Arity::Unary | Arity::UnaryRefinement => rule.unary_rate.as_ref().map(|(e, _)| e),
    }
}

/// `divide_rule_rate_by cache compil rule`
pub fn divide_rule_rate_by(cache: &mut Cache, compil: &Compil, rule: &ElementaryRule) -> KResult<i64> {
    si::divide_rule_rate_by(cache, &compil.environment, compil.rule_rate_convention, rule)
}

/// `get_rules compil` (`Model.fold_rules` consing: the last rule first)
pub fn get_rules(compil: &Compil) -> Vec<&ElementaryRule> {
    compil.environment.rules.iter().rev().collect()
}

/// `get_obs_titles compil`
pub fn get_obs_titles(compil: &Compil) -> KResult<Vec<String>> {
    let env = &compil.environment;
    let mut out = Vec::new();
    for x in &env.observables {
        let mut err = Ok(());
        let s = ocaml_compat::format::asprint(|f| {
            err = kade_backend::kappa_printer_pr::alg_expr(f, compil.debug_mode, Some(env), &compil.symbol_table, &x.0)
        });
        err?;
        let s: Vec<u8> = s.into_iter().map(|c| if c == b'\'' { b'|' } else { c }).collect();
        out.push(ocaml_compat::ostr::of_bytes(&s));
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// symmetries

/// `get_representative parameters compil cache symmetries species`
pub fn get_representative(parameters: &Parameters, compil: &Compil, cache: &mut Cache, sym: &Reduction, species: Rc<Cc>) -> KResult<Rc<Cc>> {
    let cc_cache = cache.cc_cache.clone();
    let (cc_cache, species) = symmetries::representative(
        Some(parameters),
        &compil.environment,
        &mut cache.representative_cache,
        &mut cache.rule_cache,
        cc_cache,
        sym,
        species,
    )?;
    cache.cc_cache = cc_cache;
    Ok(species)
}

/// `equiv_class_of_pattern parameters compil cache symmetries pattern`
pub fn equiv_class_of_pattern(parameters: &Parameters, compil: &Compil, cache: &mut Cache, sym: &Reduction, pattern: Id) -> KResult<(i64, Vec<(Id, i64)>)> {
    let cc_cache = cache.cc_cache.clone();
    let (cc_cache, c) = symmetries::equiv_class(
        Some(parameters),
        &compil.environment,
        &mut cache.seen_pattern,
        &mut cache.representative_cache,
        &mut cache.rule_cache,
        cc_cache,
        sym,
        pattern,
    )?;
    cache.cc_cache = cc_cache;
    Ok(c)
}

/// `species_of_initial_state compil cache list`
pub fn species_of_initial_state(compil: &Compil, cache: &mut Cache, list: &[Init]) -> KResult<Vec<Rc<Cc>>> {
    let cc_cache = cache.cc_cache.clone();
    let (cc_cache, l) = si::species_of_initial_state_env(compil.debug_mode, &compil.environment, &compil.contact_map, cc_cache, list)?;
    cache.cc_cache = cc_cache;
    Ok(l)
}

/// `detect_symmetries parameters compil cache chemical_species
/// contact_map`
pub fn detect_symmetries(
    parameters: &Parameters,
    compil: &Compil,
    cache: &mut Cache,
    chemical_species: &[Rc<Cc>],
    contact_map: &kappa_kasa::public_data_json::ContactMap,
) -> KResult<SymmetriesT> {
    let rules = get_rules(compil);
    symmetries::detect_symmetries(
        parameters,
        &compil.environment,
        &mut cache.rule_cache,
        compil.rule_rate_convention,
        chemical_species,
        &rules,
        contact_map,
    )
}

/// `print_symmetries parameters compil symmetries`
pub fn print_symmetries(parameters: &Parameters, compil: &Compil, sym: &SymmetriesT) -> KResult<()> {
    symmetries::print_symmetries(parameters, &compil.environment, sym)
}

/// `init_bwd_bisim_info red`
pub fn init_bwd_bisim_info(red: symmetries::EquivalenceClasses) -> BwdBisimInfo {
    si::init_bwd_bisim_info(red)
}

/// `empty_cache compil`
pub fn empty_cache(compil: &Compil) -> Cache {
    si::empty_cache(&compil.environment)
}
