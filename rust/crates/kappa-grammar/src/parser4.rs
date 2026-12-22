//! Semantic actions of `core/grammar/kparser4.mly` (syntax 4), run by the
//! table engine on the extracted ocamlyacc tables (`tables4`).
//!
//! Each action is keyed by its rule written as `"lhs: rhs1 rhs2 ..."`
//! (resolved once to rule numbers), so it can be checked against the
//! grammar text. `$i` is `env.take(i)`; `rhs_pos i`, `add_pos e x`,
//! `start_pos`, `end_pos` are as in the `.mly` header.

use crate::ast::{
    to_created_mixture, to_erased_mixture, AgentMod, ArrowNotation, Counter, CounterTest,
    EditNotation, InitT, Instruction, Internal, Mixture, MixExpr, ModifExpr, ParametricAgent, ParsingCommand, Agent, AgentSig,
    ParsingInitStatement, ParsingInstruction, ParsingModif, PerturbationBody, Port, PortLink, RateUn, Rule,
    RuleContent, Site, TokenDelta, Command, PExpr,
};
use crate::engine::{Act, Env, Grammar, Tables};
use crate::lexbuf::{LexBuf, LexError};
use crate::tables4;
use crate::tokens4::Token;
use kappa_ds::loc::{Annoted, Loc, Pos};
use kappa_ds::logical_formulae::Formula;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, BinBoolOp, CompareOp, StateAlgOp, UnAlgOp};
use kappa_ds::operator_json::UnBoolOp;
use kappa_terms::alg_expr::{const_, AlgExpr, BoolExpr};
use kappa_terms::counters_info::{CounterSig, Origin};
use kappa_terms::lkappa::{Guard, Link};
use kappa_terms::primitives::{DinKind, PrintExpr};
use std::sync::OnceLock;

pub static TABLES: Tables = Tables {
    lhs: &tables4::YYLHS,
    len: &tables4::YYLEN,
    defred: &tables4::YYDEFRED,
    dgoto: &tables4::YYDGOTO,
    sindex: &tables4::YYSINDEX,
    rindex: &tables4::YYRINDEX,
    gindex: &tables4::YYGINDEX,
    table: &tables4::YYTABLE,
    check: &tables4::YYCHECK,
    tablesize: tables4::YYTABLESIZE,
    transl_const: &tables4::YYTRANSL_CONST,
    transl_block: &tables4::YYTRANSL_BLOCK,
    rules: &tables4::RULES,
};

/// Entry points (`%start` order).
pub const MODEL: i64 = 1;
pub const INTERACTIVE_COMMAND: i64 = 2;
pub const STANDALONE_EFFECT_LIST: i64 = 3;
pub const STANDALONE_BOOL_EXPR: i64 = 4;

pub(crate) type A = Annoted<MixExpr>;
pub(crate) type B = Annoted<BoolExpr<Mixture, String>>;
type Ann = Vec<String>;
pub(crate) type LinkMod = Option<Option<Annoted<i64>>>;

/// An exception raised by a semantic action.
#[derive(Debug, Clone, PartialEq)]
pub enum Raised {
    /// `ExceptionDefn.Syntax_Error (msg, loc)`
    Syntax(Vec<u8>, Loc),
    /// `ExceptionDefn.Internal_Error (msg, loc)`
    Internal(Vec<u8>, Loc),
    /// a semantic value of an unexpected shape: a bug of this port
    Bug(String),
}

/// Semantic values of all non-terminals and tokens.
#[derive(Debug, Clone, Default)]
pub enum V {
    #[default]
    Unit,
    Int(i64),
    Float(f64),
    Str(String),
    Ann(Ann),
    Nbr(Nbr),
    Bool(bool),
    Link(Box<Annoted<PortLink>>),
    Links(Vec<Annoted<PortLink>>),
    LinkMod(LinkMod),
    IState(Annoted<Option<String>>),
    IStates(Internal),
    IMod(Option<Annoted<String>>),
    SiteLink(Vec<Annoted<PortLink>>, LinkMod),
    SiteInt(Internal, Option<Annoted<String>>),
    CMod(Annoted<i64>),
    CTest(Box<Annoted<CounterTest>>),
    SiteCounter(Option<Annoted<CounterTest>>, Annoted<i64>),
    SiteCounterSig(Option<Annoted<Option<i64>>>, Option<Annoted<Option<i64>>>),
    Site(Box<Site<Counter>>),
    SiteSig(Box<Site<CounterSig>>),
    Iface(Vec<Site<Counter>>),
    IfaceSig(Vec<Site<CounterSig>>),
    AgMod(AgentMod),
    Agent(Box<Agent>),
    AgentSig(Box<AgentSig>),
    Mix(Mixture),
    Alg(Box<A>),
    BoolE(Box<B>),
    Tokens(Vec<TokenDelta>),
    Side(Mixture, Vec<TokenDelta>),
    Content(RuleContent, bool),
    Guard(Box<Guard<String>>),
    /// `rule_guard_and_content`: guard and a `Content` triple
    GuardContent(Option<Guard<String>>, Box<V>),
    Radius(Box<RateUn>),
    Rate(Box<(A, Option<RateUn>)>),
    Birate(Box<BirateV>),
    Rule(Box<(Option<Guard<String>>, Annoted<Rule>)>),
    VarDecl(Box<(Annoted<String>, A)>),
    Ids(Vec<Annoted<String>>),
    Init(Box<(A, InitT<Mixture, String>)>),
    InitG(Box<ParsingInitStatement>),
    Print(Vec<PExpr<Mixture, String>>),
    Effect(Box<ParsingModif>),
    Effects(Vec<ParsingModif>),
    Alarm(Option<Nbr>),
    Post(Box<Option<B>>),
    Pert(Box<PerturbationBody<Mixture, String, Rule>>),
    #[allow(clippy::vec_box)]
    Model(i64, Vec<Box<ParsingInstruction>>),
    Cmd(Box<ParsingCommand>),
    /// syntax 3: a pattern (agent list)
    Agents(Vec<Agent>),
    /// syntax 3: a pattern built by the right-recursive rule, *last agent
    /// first* (an OCaml `x :: l` is a `push`, not a quadratic prepend)
    RevAgents(Vec<Agent>),
    /// `Iface`, last site first (the right-recursive rules push: an OCaml
    /// `x :: l` prepend would be quadratic on long interfaces)
    RevIface(Vec<Site<Counter>>),
    /// `IfaceSig`, last site first
    RevIfaceSig(Vec<Site<CounterSig>>),
    /// `Mix` with the groups and the agents of each group last first (the
    /// right-recursive `pattern` rules push)
    RevMix(Mixture),
    /// syntax 3: an optional counter test
    CTestO(Box<Option<Annoted<CounterTest>>>),
    /// syntax 3: an instruction
    Instr(Box<ParsingInstruction>),
    /// syntax 3: the `compil -> compil` closures of `start_rule`, as the
    /// items they add, in source order
    Items(Vec<crate::parser3::Item>),
    /// `Items`, last item first (see `RevAgents`)
    RevItems(Vec<crate::parser3::Item>),
    /// the `(value, end position, annotations)` triples of the grammar
    T(Box<V>, Pos, Ann),
}

pub(crate) type R<T> = Result<T, Raised>;

/// the payload of `V::Birate`: forward rate and radius, backward rate and radius
pub type BirateV = (A, Option<RateUn>, Option<A>, Option<RateUn>);

pub(crate) fn bug<T>(what: &str, v: &V) -> R<T> {
    Err(Raised::Bug(format!("parser4: expected {what}, got {v:?}")))
}

macro_rules! ext_box {
    ($($name:ident: $var:ident => $t:ty),* $(,)?) => {
        impl V {
            $(pub(crate) fn $name(self) -> R<$t> {
                match self {
                    V::$var(x) => Ok(*x),
                    other => bug(stringify!($var), &other),
                }
            })*
        }
    };
}

macro_rules! ext {
    ($($name:ident: $var:ident => $t:ty),* $(,)?) => {
        impl V {
            $(pub(crate) fn $name(self) -> R<$t> {
                match self {
                    V::$var(x) => Ok(x),
                    other => bug(stringify!($var), &other),
                }
            })*
        }
    };
}

ext! {
    int: Int => i64,
    float: Float => f64,
    str: Str => String,
    ann: Ann => Ann,
    nbr: Nbr => Nbr,
    boolean: Bool => bool,
    links: Links => Vec<Annoted<PortLink>>,
    link_mod: LinkMod => LinkMod,
    istate: IState => Annoted<Option<String>>,
    istates: IStates => Internal,
    imod: IMod => Option<Annoted<String>>,
    cmod: CMod => Annoted<i64>,
    ag_mod: AgMod => AgentMod,
    tokens: Tokens => Vec<TokenDelta>,
    ids: Ids => Vec<Annoted<String>>,
    print: Print => Vec<PExpr<Mixture, String>>,
    effects: Effects => Vec<ParsingModif>,
    alarm: Alarm => Option<Nbr>,
}

ext_box! {
    link: Link => Annoted<PortLink>,
    ctest: CTest => Annoted<CounterTest>,
    site: Site => Site<Counter>,
    site_sig: SiteSig => Site<CounterSig>,
    agent: Agent => Agent,
    agent_sig: AgentSig => AgentSig,
    alg: Alg => A,
    bool_e: BoolE => B,
    guard: Guard => Guard<String>,
    radius: Radius => RateUn,
    init_g: InitG => ParsingInitStatement,
    effect: Effect => ParsingModif,
    post: Post => Option<B>,
    pert: Pert => PerturbationBody<Mixture, String, Rule>,
    ctest_o: CTestO => Option<Annoted<CounterTest>>,
    instr: Instr => ParsingInstruction,
}

/// The accessors of the lists that syntax 3 builds by prepending: `xs` in
/// list order, `xs_rev` last element first.
macro_rules! rev_list {
    ($($name:ident, $rev:ident: $var:ident / $rvar:ident => $t:ty),* $(,)?) => {
        impl V {
            $(pub(crate) fn $name(self) -> R<Vec<$t>> {
                match self {
                    V::$var(x) => Ok(x),
                    V::$rvar(mut x) => {
                        x.reverse();
                        // the pushes left up to 2x spare capacity
                        x.shrink_to_fit();
                        Ok(x)
                    }
                    other => bug(stringify!($var), &other),
                }
            }
            pub(crate) fn $rev(self) -> R<Vec<$t>> {
                match self {
                    V::$var(mut x) => {
                        x.reverse();
                        Ok(x)
                    }
                    V::$rvar(x) => Ok(x),
                    other => bug(stringify!($var), &other),
                }
            })*
        }
    };
}

rev_list! {
    agents, agents_rev: Agents / RevAgents => Agent,
    items, items_rev: Items / RevItems => crate::parser3::Item,
    iface, iface_rev: Iface / RevIface => Site<Counter>,
    iface_sig, iface_sig_rev: IfaceSig / RevIfaceSig => Site<CounterSig>,
}

impl V {
    /// a pattern (`RevMix`: groups and agents last first, see `RevMix`)
    pub(crate) fn mix(self) -> R<Mixture> {
        match self {
            V::Mix(x) => Ok(x),
            V::RevMix(mut x) => {
                x.reverse();
                for g in &mut x {
                    g.reverse();
                }
                Ok(x)
            }
            other => bug("Mix", &other),
        }
    }
    fn mix_rev(self) -> R<Mixture> {
        match self {
            V::RevMix(x) => Ok(x),
            V::Mix(mut x) => {
                x.reverse();
                for g in &mut x {
                    g.reverse();
                }
                Ok(x)
            }
            other => bug("Mix", &other),
        }
    }
}

impl V {
    /// `(x, pend, annot)`
    pub(crate) fn t(self) -> R<(V, Pos, Ann)> {
        match self {
            V::T(b, p, a) => Ok((*b, p, a)),
            other => bug("triple", &other),
        }
    }
    /// first component of a triple
    pub(crate) fn t1(self) -> R<V> {
        Ok(self.t()?.0)
    }
}

fn t(x: V, p: Pos, a: Ann) -> V {
    V::T(Box::new(x), p, a)
}

pub(crate) fn bx<X>(x: X) -> Box<X> {
    Box::new(x)
}

/// `raise (Syntax_Error (msg, loc))`; a `str` message holds names as one
/// char per byte (`ocaml_compat::ostr`), so it is converted back to bytes
pub(crate) fn syntax<T>(msg: impl ocaml_compat::ostr::OBytes, loc: Loc) -> R<T> {
    Err(Raised::Syntax(msg.obytes().into_owned(), loc))
}

pub(crate) fn null_rule(rewrite: RuleContent) -> Rule {
    Rule { rewrite, bidirectional: false, k_def: const_(Nbr::I(0)), k_un: None, k_op: None, k_op_un: None }
}

pub(crate) fn port(port_name: Annoted<String>, port_int: Internal, port_int_mod: Option<Annoted<String>>, port_link: Vec<Annoted<PortLink>>, port_link_mod: LinkMod) -> Port {
    Port {
        port_name,
        port_int,
        port_int_mod: port_int_mod.map(Box::new),
        port_link,
        port_link_mod: port_link_mod.map(Box::new),
    }
}

/// The syntax-4 grammar with its global state (`nr_working_set_rules`,
/// `internal_memory`), which survives the restarts of `Klexer4.model`.
#[derive(Default)]
pub struct Parser4 {
    nr_working_set_rules: i64,
    /// instructions in reverse order (OCaml's `internal_memory`)
    /// (boxed: an instruction is ~800 bytes, most of them rules)
    #[allow(clippy::vec_box)]
    internal_memory: Vec<Box<ParsingInstruction>>,
}

fn rule_keys() -> &'static [String] {
    static K: OnceLock<Vec<String>> = OnceLock::new();
    K.get_or_init(|| {
        tables4::RULES
            .iter()
            .map(|(l, r)| {
                let mut k = format!("{l}:");
                for s in r.iter() {
                    k.push(' ');
                    k.push_str(s);
                }
                k
            })
            .collect()
    })
}

/// Every rule key the actions handle (used by a completeness test).
pub fn rule_key(n: usize) -> Option<&'static str> {
    rule_keys().get(n).map(String::as_str)
}

impl Parser4 {
    fn add(&mut self, i: ParsingInstruction) {
        self.internal_memory.push(Box::new(i));
    }

    /// `output ()`: `(nr_working_set_rules, List.rev internal_memory)`,
    /// i.e. the instructions in source order; resets the state.
    /// The instructions stay boxed: `Cst.append_to_ast_compil` takes them
    /// boxed (no second, unboxed copy of the whole model).
    #[allow(clippy::vec_box)]
    fn output(&mut self) -> (i64, Vec<Box<ParsingInstruction>>) {
        let n = std::mem::take(&mut self.nr_working_set_rules);
        let m = std::mem::take(&mut self.internal_memory);
        (n, m)
    }

    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    fn act(&mut self, key: &str, env: &mut Env<V>) -> R<V> {
        let rhs_pos = |env: &mut Env<V>, i: usize| {
            let (s, e) = (env.rhs_start_pos(i), env.rhs_end_pos(i));
            Loc::of_pos(&s, &e)
        };
        let add_pos = |env: &mut Env<V>, e: usize| {
            let s = env.symbol_start_pos();
            let en = env.rhs_end_pos(e);
            Loc::of_pos(&s, &en)
        };
        let from = |env: &mut Env<V>, i: usize, pend: &Pos| {
            let s = env.rhs_start_pos(i);
            Loc::of_pos(&s, pend)
        };
        macro_rules! s {
            ($i:expr) => {
                env.take($i).str()?
            };
        }
        macro_rules! a {
            ($i:expr) => {
                env.take($i).ann()?
            };
        }
        macro_rules! un_alg {
            ($op:expr) => {{
                let x = env.take(3).alg()?;
                let l = add_pos(env, 3);
                V::Alg(Box::new((AlgExpr::UnAlgOp($op, bx(x)), l)))
            }};
        }
        macro_rules! bin_up {
            // `x OP annoted y` with y a triple: located from x's start to y's end
            ($ctor:expr) => {{
                let (y, pend, an) = env.take(4).t()?;
                let x = env.take(1).t1()?;
                let l = from(env, 1, &pend);
                t($ctor(x, y, l), pend, an)
            }};
        }
        Ok(match key {
            "annoted:" => V::Ann(vec![]),
            "annoted: NEWLINE annoted" => {
                let mut r = vec!["\n".to_string()];
                r.extend(a!(2));
                V::Ann(r)
            }
            "annoted: SPACE annoted" | "annoted: COMMENT annoted" => {
                let mut r = vec![s!(1)];
                r.extend(a!(2));
                V::Ann(r)
            }

            "nbr: INFINITY" => V::Nbr(Nbr::F(f64::INFINITY)),
            "nbr: FLOAT" => V::Nbr(Nbr::F(env.take(1).float()?)),
            "nbr: INT" => V::Nbr(Nbr::I(env.take(1).int()?)),

            "link_state: DOT" => V::Link(Box::new((Link::LnkFree, add_pos(env, 1)))),
            "link_state: INT" => {
                let i = env.take(1).int()?;
                V::Link(Box::new((Link::LnkValue(i, ()), add_pos(env, 1))))
            }
            "link_state: UNDERSCORE" => V::Link(Box::new((Link::LnkSome, add_pos(env, 1)))),
            "link_state: ID annoted DOT annoted ID" => {
                let (p, ag) = (s!(1), s!(5));
                let (l1, l5) = (rhs_pos(env, 1), rhs_pos(env, 5));
                V::Link(Box::new((Link::LnkType(Box::new((p, l1)), Box::new((ag, l5))), add_pos(env, 5))))
            }
            "link_state: SHARP" => V::Link(Box::new((Link::LnkAny, add_pos(env, 1)))),
            "link_state: ID annoted error" => return syntax("incomplete link state", add_pos(env, 3)),

            "link_states: link_state annoted" => V::Links(vec![env.take(1).link()?]),
            "link_states: link_state annoted link_states" => {
                let mut l = vec![env.take(1).link()?];
                l.extend(env.take(3).links()?);
                V::Links(l)
            }
            "link_states: link_state annoted COMMA annoted link_states" => {
                let mut l = vec![env.take(1).link()?];
                l.extend(env.take(5).links()?);
                V::Links(l)
            }

            "link_modif:" => V::LinkMod(None),
            "link_modif: DIV annoted DOT annoted" => V::LinkMod(Some(None)),
            "link_modif: DIV annoted INT annoted" => {
                let i = env.take(3).int()?;
                V::LinkMod(Some(Some((i, rhs_pos(env, 3)))))
            }
            "link_modif: DIV annoted error" => return syntax("incomplete link modification", add_pos(env, 3)),

            "internal_state: ID" => {
                let i = s!(1);
                V::IState((Some(i), add_pos(env, 1)))
            }
            "internal_state: SHARP" => V::IState((None, add_pos(env, 1))),

            "internal_states: internal_state annoted" => V::IStates(vec![env.take(1).istate()?]),
            "internal_states: internal_state annoted internal_states" => {
                let mut l = vec![env.take(1).istate()?];
                l.extend(env.take(3).istates()?);
                V::IStates(l)
            }
            "internal_states: internal_state annoted COMMA annoted internal_states" => {
                let mut l = vec![env.take(1).istate()?];
                l.extend(env.take(5).istates()?);
                V::IStates(l)
            }

            "internal_modif:" => V::IMod(None),
            "internal_modif: DIV annoted ID annoted" => {
                let i = s!(3);
                V::IMod(Some((i, rhs_pos(env, 3))))
            }
            "internal_modif: DIV annoted error" => return syntax("incomplete link modification", add_pos(env, 3)),

            "site_link: annoted link_states link_modif CL_BRA" => {
                V::SiteLink(env.take(2).links()?, env.take(3).link_mod()?)
            }
            "site_link: annoted error" => return syntax("invalid linking state or missing ']'", rhs_pos(env, 2)),
            "site_internal: internal_states internal_modif CL_CUR" => {
                V::SiteInt(env.take(1).istates()?, env.take(2).imod()?)
            }
            // OCaml reads rhs_pos 3 of this 1-symbol rule, above the stack top (UB-7, fixed: the error symbol)
            "site_internal: error" => return syntax("invalid internal state or missing '}'", rhs_pos(env, 1)),

            "counter_modif: PLUS annoted EQUAL annoted INT" => {
                let i = env.take(5).int()?;
                V::CMod((i, rhs_pos(env, 5)))
            }
            "counter_modif: PLUS annoted EQUAL annoted MINUS annoted INT" => {
                let i = env.take(7).int()?;
                V::CMod((i.wrapping_neg(), rhs_pos(env, 7)))
            }
            "counter_modif: MINUS annoted EQUAL annoted INT" => {
                let i = env.take(5).int()?;
                V::CMod((i.wrapping_neg(), rhs_pos(env, 5)))
            }

            "zint: INT" => V::Int(env.take(1).int()?),
            "zint: MINUS annoted INT" => V::Int(env.take(3).int()?.wrapping_neg()),

            "counter_test: EQUAL annoted zint" => {
                let i = env.take(3).int()?;
                V::CTest(Box::new((CounterTest::Ceq(i), rhs_pos(env, 3))))
            }
            "counter_test: GREATER annoted EQUAL annoted zint" => {
                let i = env.take(5).int()?;
                V::CTest(Box::new((CounterTest::Cgte(i), rhs_pos(env, 5))))
            }
            "counter_test: SMALLER annoted EQUAL annoted zint" => {
                let i = env.take(5).int()?;
                V::CTest(Box::new((CounterTest::Clte(i), rhs_pos(env, 5))))
            }
            "counter_test: EQUAL annoted ID" => {
                let i = s!(3);
                V::CTest(Box::new((CounterTest::Cvar(i), rhs_pos(env, 3))))
            }

            "site_counter: counter_modif annoted CL_CUR annoted" => V::SiteCounter(None, env.take(1).cmod()?),
            "site_counter: counter_test annoted CL_CUR annoted" => {
                V::SiteCounter(Some(env.take(1).ctest()?), (0, Loc::dummy()))
            }
            "site_counter: counter_test annoted DIV annoted counter_modif annoted CL_CUR annoted" => {
                V::SiteCounter(Some(env.take(1).ctest()?), env.take(5).cmod()?)
            }

            "site_counter_sig: EQUAL annoted zint annoted DIV annoted counter_modif annoted CL_CUR annoted" => {
                let z = env.take(3).int()?;
                let (m, ml) = env.take(7).cmod()?;
                V::SiteCounterSig(Some((Some(z), rhs_pos(env, 3))), Some((Some(m), ml)))
            }
            "site_counter_sig: EQUAL annoted zint annoted CL_CUR annoted" => {
                let z = env.take(3).int()?;
                V::SiteCounterSig(Some((Some(z), rhs_pos(env, 3))), None)
            }

            "site_sig: ID annoted OP_BRA site_link annoted OP_CUR annoted site_internal annoted"
            | "site: ID annoted OP_BRA site_link annoted OP_CUR annoted site_internal annoted" => {
                let name = (s!(1), rhs_pos(env, 1));
                let (pl, plm) = site_link(env.take(4))?;
                let (pi, pim) = site_int(env.take(8))?;
                wrap_port(key, port(name, pi, pim, pl, plm))
            }
            "site_sig: ID annoted OP_CUR annoted site_internal annoted OP_BRA site_link annoted"
            | "site: ID annoted OP_CUR annoted site_internal annoted OP_BRA site_link annoted" => {
                let name = (s!(1), rhs_pos(env, 1));
                let (pi, pim) = site_int(env.take(5))?;
                let (pl, plm) = site_link(env.take(8))?;
                wrap_port(key, port(name, pi, pim, pl, plm))
            }
            "site_sig: ID annoted OP_BRA site_link annoted" | "site: ID annoted OP_BRA site_link annoted" => {
                let name = (s!(1), rhs_pos(env, 1));
                let (pl, plm) = site_link(env.take(4))?;
                wrap_port(key, port(name, vec![], None, pl, plm))
            }
            "site_sig: ID annoted OP_CUR annoted site_internal annoted"
            | "site: ID annoted OP_CUR annoted site_internal annoted" => {
                let name = (s!(1), rhs_pos(env, 1));
                let (pi, pim) = site_int(env.take(5))?;
                wrap_port(key, port(name, pi, pim, vec![], None))
            }
            "site_sig: ID annoted OP_CUR annoted site_counter_sig" => {
                let name = (s!(1), rhs_pos(env, 1));
                let (counter_sig_min, counter_sig_max) = match env.take(5) {
                    V::SiteCounterSig(a, b) => (a, b),
                    o => return bug("SiteCounterSig", &o),
                };
                let counter_sig_default = match &counter_sig_min {
                    None | Some((None, _)) => 0,
                    Some((Some(i), _)) => *i,
                };
                V::SiteSig(Box::new(Site::Counter(Box::new(CounterSig {
                    counter_sig_name: name,
                    counter_sig_min,
                    counter_sig_max,
                    counter_sig_visible: Origin::FromOriginalAst,
                    counter_sig_default,
                }))))
            }
            "site_sig: ID annoted" | "site: ID annoted" => {
                let name = (s!(1), rhs_pos(env, 1));
                wrap_port(key, port(name, vec![], None, vec![], None))
            }
            "site: ID annoted OP_CUR annoted site_counter" => {
                let counter_name = (s!(1), rhs_pos(env, 1));
                let (counter_test, counter_delta) = match env.take(5) {
                    V::SiteCounter(a, b) => (a, b),
                    o => return bug("SiteCounter", &o),
                };
                V::Site(Box::new(Site::Counter(Box::new(Counter { counter_name, counter_test, counter_delta }))))
            }

            "interface:" => V::RevIface(vec![]),
            "interface_sig:" => V::RevIfaceSig(vec![]),
            "interface: error" | "interface_sig: error" => return syntax("Malformed site expression", add_pos(env, 1)),
            "interface: site interface" => {
                let x = env.take(1).site()?;
                let mut l = env.take(2).iface_rev()?;
                l.push(x);
                V::RevIface(l)
            }
            "interface: site COMMA annoted interface" => {
                let x = env.take(1).site()?;
                let mut l = env.take(4).iface_rev()?;
                l.push(x);
                V::RevIface(l)
            }
            "interface_sig: site_sig interface_sig" => {
                let x = env.take(1).site_sig()?;
                let mut l = env.take(2).iface_sig_rev()?;
                l.push(x);
                V::RevIfaceSig(l)
            }
            "interface_sig: site_sig COMMA annoted interface_sig" => {
                let x = env.take(1).site_sig()?;
                let mut l = env.take(4).iface_sig_rev()?;
                l.push(x);
                V::RevIfaceSig(l)
            }

            "agent_modif: annoted" => {
                let p = env.rhs_start_pos(1);
                t(V::AgMod(AgentMod::NoMod), p, a!(1))
            }
            "agent_modif: annoted PLUS annoted" => {
                let p = env.rhs_end_pos(2);
                t(V::AgMod(AgentMod::Create), p, a!(3))
            }
            "agent_modif: annoted MINUS annoted" => {
                let p = env.rhs_end_pos(2);
                t(V::AgMod(AgentMod::Erase), p, a!(3))
            }

            "agent: DOT annoted" | "agent_sig: DOT annoted" => {
                let l = rhs_pos(env, 1);
                let p = env.rhs_end_pos(1);
                let ab = if key.starts_with("agent_sig") {
                    V::AgentSig(Box::new(ParametricAgent::Absent(l)))
                } else {
                    V::Agent(Box::new(ParametricAgent::Absent(l)))
                };
                t(ab, p, a!(2))
            }
            "agent: ID annoted OP_PAR annoted interface CL_PAR agent_modif" => {
                let (m, pend, an) = env.take(7).t()?;
                let name = (s!(1), rhs_pos(env, 1));
                t(V::Agent(Box::new(ParametricAgent::Present(name, env.take(5).iface()?, m.ag_mod()?))), pend, an)
            }
            "agent: ID annoted COLON annoted ID annoted OP_PAR annoted interface CL_PAR agent_modif" => {
                let (m, pend, an) = env.take(11).t()?;
                let name = (s!(5), rhs_pos(env, 5));
                t(V::Agent(Box::new(ParametricAgent::Present(name, env.take(9).iface()?, m.ag_mod()?))), pend, an)
            }
            "agent_sig: ID annoted OP_PAR annoted interface_sig CL_PAR agent_modif" => {
                let (m, pend, an) = env.take(7).t()?;
                let name = (s!(1), rhs_pos(env, 1));
                t(V::AgentSig(Box::new(ParametricAgent::Present(name, env.take(5).iface_sig()?, m.ag_mod()?))), pend, an)
            }
            "agent_sig: ID annoted COLON annoted ID annoted OP_PAR annoted interface_sig CL_PAR agent_modif" => {
                let (m, pend, an) = env.take(11).t()?;
                let name = (s!(5), rhs_pos(env, 5));
                t(V::AgentSig(Box::new(ParametricAgent::Present(name, env.take(9).iface_sig()?, m.ag_mod()?))), pend, an)
            }
            "agent: ID annoted error" | "agent_sig: ID annoted error" => {
                let id = s!(1);
                return syntax(format!("Malformed agent '{id}'"), add_pos(env, 3));
            }

            "pattern: agent COMMA annoted pattern" => {
                let x = env.take(1).t1()?.agent()?;
                let (y, pend, p) = env.take(4).t()?;
                let mut y = y.mix_rev()?;
                match y.last_mut() {
                    Some(first) => first.push(x),
                    None => {
                        return Err(Raised::Internal(b"assertion failure in pattern parsing".to_vec(), add_pos(env, 4)))
                    }
                }
                t(V::RevMix(y), pend, p)
            }
            "pattern: agent BACKSLASH annoted pattern" => {
                let x = env.take(1).t1()?.agent()?;
                let (y, pend, p) = env.take(4).t()?;
                let mut l = y.mix_rev()?;
                l.push(vec![x]);
                t(V::RevMix(l), pend, p)
            }
            "pattern: agent" => {
                let (x, pend, p) = env.take(1).t()?;
                t(V::RevMix(vec![vec![x.agent()?]]), pend, p)
            }

            "constant: nbr" => {
                let n = env.take(1).nbr()?;
                V::Alg(Box::new((AlgExpr::Const(n), add_pos(env, 1))))
            }
            "constant: EMAX" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::EmaxVar), add_pos(env, 1)))),
            "constant: TMAX" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::TmaxVar), add_pos(env, 1)))),
            "constant: CPUTIME" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::CpuTime), add_pos(env, 1)))),

            "variable: PIPE annoted ID annoted PIPE" => {
                let i = s!(3);
                V::Alg(Box::new((AlgExpr::TokenId(i), add_pos(env, 5))))
            }
            "variable: PIPE annoted pattern PIPE" => {
                let p = env.take(3).t1()?.mix()?;
                V::Alg(Box::new((AlgExpr::KappaInstance(p), add_pos(env, 4))))
            }
            "variable: ID" | "variable: LABEL" => {
                let i = s!(1);
                V::Alg(Box::new((AlgExpr::AlgVar(i), add_pos(env, 1))))
            }
            "variable: TIME" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::TimeVar), add_pos(env, 1)))),
            "variable: EVENT" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::EventVar), add_pos(env, 1)))),
            "variable: NULL_EVENT" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::NullEventVar), add_pos(env, 1)))),

            "small_alg_expr: OP_PAR annoted alg_expr CL_PAR" => env.take(3).t1()?,
            "small_alg_expr: constant" | "small_alg_expr: variable" => env.take(1),
            "small_alg_expr: MAX annoted small_alg_expr annoted small_alg_expr" => {
                let (x, y) = (env.take(3).alg()?, env.take(5).alg()?);
                V::Alg(Box::new((AlgExpr::BinAlgOp(BinAlgOp::Max, bx(x), bx(y)), add_pos(env, 5))))
            }
            "small_alg_expr: MIN annoted small_alg_expr annoted small_alg_expr" => {
                let (x, y) = (env.take(3).alg()?, env.take(5).alg()?);
                V::Alg(Box::new((AlgExpr::BinAlgOp(BinAlgOp::Min, bx(x), bx(y)), add_pos(env, 5))))
            }
            "small_alg_expr: EXPONENT annoted small_alg_expr" => un_alg!(UnAlgOp::Exp),
            "small_alg_expr: SINUS annoted small_alg_expr" => un_alg!(UnAlgOp::Sinus),
            "small_alg_expr: COSINUS annoted small_alg_expr" => un_alg!(UnAlgOp::Cosinus),
            "small_alg_expr: TAN annoted small_alg_expr" => un_alg!(UnAlgOp::Tan),
            "small_alg_expr: ABS annoted small_alg_expr" => un_alg!(UnAlgOp::Int),
            "small_alg_expr: SQRT annoted small_alg_expr" => un_alg!(UnAlgOp::Sqrt),
            "small_alg_expr: LOG annoted small_alg_expr" => un_alg!(UnAlgOp::Log),
            "small_alg_expr: MINUS annoted small_alg_expr" => un_alg!(UnAlgOp::UMinus),

            "alg_expr_up_to_mod: small_alg_expr annoted" => {
                let p = env.rhs_end_pos(1);
                let x = env.take(1);
                t(x, p, a!(2))
            }
            "alg_expr_up_to_mod: small_alg_expr annoted POW annoted alg_expr_up_to_mod" => {
                let (x, y, z) = env.take(5).t()?;
                let a1 = env.take(1).alg()?;
                let l = add_pos(env, 4);
                t(V::Alg(Box::new((AlgExpr::BinAlgOp(BinAlgOp::Pow, bx(a1), bx(x.alg()?)), l))), y, z)
            }
            "alg_expr_up_to_prod: alg_expr_up_to_mod"
            | "alg_expr_up_to_sum: alg_expr_up_to_prod"
            | "alg_expr_up_to_if: alg_expr_up_to_sum"
            | "alg_expr: alg_expr_up_to_if"
            | "bool_expr_no_or: bool_expr_comp"
            | "bool_expr: bool_expr_no_or"
            | "effect_or_idin: effect"
            | "effect_or_idin: idin"
            | "nonempty_print_expr: print_expr_list"
            | "perturbation_post: perturbation_post_closed" => env.take(1),
            "alg_expr_up_to_prod: alg_expr_up_to_prod MOD annoted alg_expr_up_to_mod" => {
                bin_up!(|x: V, y: V, l| -> V { alg_bin(BinAlgOp::Modulo, x, y, l) })
            }
            "alg_expr_up_to_sum: alg_expr_up_to_sum MULT annoted alg_expr_up_to_prod" => {
                bin_up!(|x: V, y: V, l| -> V { alg_bin(BinAlgOp::Mult, x, y, l) })
            }
            "alg_expr_up_to_sum: alg_expr_up_to_sum DIV annoted alg_expr_up_to_prod" => {
                bin_up!(|x: V, y: V, l| -> V { alg_bin(BinAlgOp::Div, x, y, l) })
            }
            "alg_expr_up_to_if: alg_expr_up_to_if PLUS annoted alg_expr_up_to_sum" => {
                bin_up!(|x: V, y: V, l| -> V { alg_bin(BinAlgOp::Sum, x, y, l) })
            }
            "alg_expr_up_to_if: alg_expr_up_to_if MINUS annoted alg_expr_up_to_sum" => {
                bin_up!(|x: V, y: V, l| -> V { alg_bin(BinAlgOp::Minus, x, y, l) })
            }
            "alg_expr: bool_expr THEN annoted alg_expr ELSE annoted small_alg_expr annoted" => {
                let i = env.take(1).t1()?.bool_e()?;
                let th = env.take(4).t1()?.alg()?;
                let el = env.take(7).alg()?;
                let (s1, e7) = (env.rhs_start_pos(1), env.rhs_end_pos(7));
                let an = a!(8);
                t(V::Alg(Box::new((AlgExpr::If(bx(i), bx(th), bx(el)), Loc::of_pos(&s1, &e7)))), e7, an)
            }

            "boolean: TRUE" => V::Bool(true),
            "boolean: FALSE" => V::Bool(false),

            "small_bool_expr: OP_PAR annoted bool_expr CL_PAR" => env.take(3).t1()?,
            "small_bool_expr: TRUE" => V::BoolE(Box::new((BoolExpr::True, add_pos(env, 1)))),
            "small_bool_expr: FALSE" => V::BoolE(Box::new((BoolExpr::False, add_pos(env, 1)))),
            "small_bool_expr: NOT annoted small_bool_expr" => {
                let b = env.take(3).bool_e()?;
                V::BoolE(Box::new((BoolExpr::UnBoolOp(UnBoolOp::Not, bx(b)), add_pos(env, 3))))
            }

            "bool_expr_comp: small_bool_expr annoted" => {
                let p = env.rhs_end_pos(1);
                let x = env.take(1);
                t(x, p, a!(2))
            }
            "bool_expr_comp: alg_expr_up_to_if GREATER annoted alg_expr" => {
                bin_up!(|x: V, y: V, l| -> V { cmp(CompareOp::Greater, x, y, l) })
            }
            "bool_expr_comp: alg_expr_up_to_if SMALLER annoted alg_expr" => {
                bin_up!(|x: V, y: V, l| -> V { cmp(CompareOp::Smaller, x, y, l) })
            }
            "bool_expr_comp: alg_expr_up_to_if EQUAL annoted alg_expr" => {
                bin_up!(|x: V, y: V, l| -> V { cmp(CompareOp::Equal, x, y, l) })
            }
            "bool_expr_comp: alg_expr_up_to_if DIFF annoted alg_expr" => {
                bin_up!(|x: V, y: V, l| -> V { cmp(CompareOp::Diff, x, y, l) })
            }
            "bool_expr_no_or: bool_expr_comp AND annoted bool_expr_no_or" => {
                bin_up!(|x: V, y: V, l| -> V { bool_bin(BinBoolOp::And, x, y, l) })
            }
            "bool_expr: bool_expr_no_or OR annoted bool_expr" => {
                bin_up!(|x: V, y: V, l| -> V { bool_bin(BinBoolOp::Or, x, y, l) })
            }

            "standalone_bool_expr: annoted bool_expr EOF" => env.take(2).t1()?,
            "standalone_bool_expr: annoted error" => return syntax("Problematic boolean expression", add_pos(env, 2)),

            "arrow: RAR" => V::Bool(false),
            "arrow: LRAR" => V::Bool(true),

            "sum_token: small_alg_expr annoted ID annoted" => {
                let x = env.take(1).alg()?;
                let id = (s!(3), rhs_pos(env, 3));
                let p = env.rhs_end_pos(3);
                t(V::Tokens(vec![(x, id)]), p, a!(4))
            }
            "sum_token: small_alg_expr annoted ID annoted COMMA annoted sum_token" => {
                let (l, pend, an) = env.take(7).t()?;
                let x = env.take(1).alg()?;
                let id = (s!(3), rhs_pos(env, 3));
                let mut v = vec![(x, id)];
                v.extend(l.tokens()?);
                t(V::Tokens(v), pend, an)
            }

            "rule_side: pattern" => {
                let (p, pend, an) = env.take(1).t()?;
                t(V::Side(p.mix()?, vec![]), pend, an)
            }
            "rule_side: pattern PIPE annoted sum_token" => {
                let p = env.take(1).t1()?.mix()?;
                let (tk, pend, an) = env.take(4).t()?;
                t(V::Side(p, tk.tokens()?), pend, an)
            }
            "rule_side: PIPE annoted sum_token" => {
                let (tk, pend, an) = env.take(3).t()?;
                t(V::Side(vec![], tk.tokens()?), pend, an)
            }
            "rule_side: pattern PIPE annoted error" => {
                return syntax(TOKEN_ERR, add_pos(env, 4));
            }
            "rule_side: PIPE annoted error" => return syntax(TOKEN_ERR, add_pos(env, 3)),

            "rule_content: rule_side arrow annoted rule_side" => {
                let (lhs, rm_token) = side(env.take(1).t1()?)?;
                let (r, pend, an) = env.take(4).t()?;
                let (rhs, add_token) = side(r)?;
                let b = env.take(2).boolean()?;
                t(V::Content(RuleContent::Arrow(ArrowNotation { lhs, rm_token, rhs, add_token }), b), pend, an)
            }
            "rule_content: rule_side arrow annoted" => {
                let (lhs, rm_token) = side(env.take(1).t1()?)?;
                let b = env.take(2).boolean()?;
                let p = env.rhs_end_pos(2);
                let an = a!(3);
                t(
                    V::Content(RuleContent::Arrow(ArrowNotation { lhs, rm_token, rhs: vec![], add_token: vec![] }), b),
                    p,
                    an,
                )
            }
            "rule_content: arrow annoted rule_side" => {
                let (r, pend, an) = env.take(3).t()?;
                let (rhs, add_token) = side(r)?;
                let b = env.take(1).boolean()?;
                t(
                    V::Content(RuleContent::Arrow(ArrowNotation { lhs: vec![], rm_token: vec![], rhs, add_token }), b),
                    pend,
                    an,
                )
            }
            "rule_content: rule_side" => {
                let (r, pend, an) = env.take(1).t()?;
                let (mix, delta_token) = side(r)?;
                t(V::Content(RuleContent::Edit(EditNotation { mix, delta_token }), false), pend, an)
            }

            "small_guard_bool_expr: OP_PAR annoted guard_bool_expr CL_PAR annoted" => env.take(3),
            "small_guard_bool_expr: TRUE annoted" => V::Guard(Box::new(Formula::True)),
            "small_guard_bool_expr: FALSE annoted" => V::Guard(Box::new(Formula::False)),
            "small_guard_bool_expr: ID annoted" => {
                let i = s!(1);
                V::Guard(Box::new(Formula::P((i, rhs_pos(env, 1)))))
            }
            "small_guard_bool_expr: NOT annoted small_guard_bool_expr" => {
                V::Guard(Box::new(Formula::Not(bx(env.take(3).guard()?))))
            }
            "guard_bool_expr_no_or: small_guard_bool_expr" | "guard_bool_expr: guard_bool_expr_no_or" => env.take(1),
            "guard_bool_expr_no_or: small_guard_bool_expr AND annoted guard_bool_expr_no_or" => {
                V::Guard(Box::new(Formula::And(bx(env.take(1).guard()?), bx(env.take(4).guard()?))))
            }
            "guard_bool_expr: guard_bool_expr_no_or OR annoted guard_bool_expr" => {
                V::Guard(Box::new(Formula::Or(bx(env.take(1).guard()?), bx(env.take(4).guard()?))))
            }
            "guard: SHARP_OP_BRA annoted guard_bool_expr CL_BRA" => env.take(3),

            "rule_guard_and_content: guard annoted rule_content" => {
                V::GuardContent(Some(env.take(1).guard()?), bx(env.take(3)))
            }
            "rule_guard_and_content: rule_content" => V::GuardContent(None, bx(env.take(1))),

            "alg_with_radius: alg_expr" => V::Radius(Box::new((env.take(1).t1()?.alg()?, None))),
            "alg_with_radius: alg_expr COLON annoted alg_expr" => {
                V::Radius(Box::new((env.take(1).t1()?.alg()?, Some(env.take(4).t1()?.alg()?))))
            }

            "rate: OP_CUR annoted alg_with_radius CL_CUR annoted alg_expr" => {
                let (b, pend, an) = env.take(6).t()?;
                t(V::Rate(Box::new((b.alg()?, Some(env.take(3).radius()?)))), pend, an)
            }
            "rate: alg_expr OP_CUR annoted alg_with_radius CL_CUR annoted" => {
                let x = env.take(1).t1()?.alg()?;
                let r = env.take(4).radius()?;
                let p = env.rhs_end_pos(5);
                t(V::Rate(Box::new((x, Some(r)))), p, a!(6))
            }
            "rate: alg_expr" => {
                let (a1, pend, an) = env.take(1).t()?;
                t(V::Rate(Box::new((a1.alg()?, None))), pend, an)
            }

            "birate: AT annoted rate" => {
                let (r, pend, an) = env.take(3).t()?;
                let (k2, k1) = rate(r)?;
                t(V::Birate(Box::new((k2, k1, None, None))), pend, an)
            }
            "birate: AT annoted rate COMMA annoted rate" => {
                let (k2, k1) = rate(env.take(3).t1()?)?;
                let (r, pend, an) = env.take(6).t()?;
                let (kb, kb1) = rate(r)?;
                t(V::Birate(Box::new((k2, k1, Some(kb), kb1))), pend, an)
            }

            "rule: rule_guard_and_content birate" => {
                let (br, pos_end, _annot) = env.take(2).t()?;
                let (k_def, k_un, k_op, k_op_un) = match br {
                    V::Birate(bx) => { let (a, b, c, d) = *bx; (a, b, c, d) }
                    o => return bug("Birate", &o),
                };
                let (guard, c) = match env.take(1) {
                    V::GuardContent(g, c) => (g, c.t1()?),
                    o => return bug("GuardContent", &o),
                };
                let (rewrite, bidirectional) = match c {
                    V::Content(r, b) => (r, b),
                    o => return bug("Content", &o),
                };
                let l = from(env, 1, &pos_end);
                V::Rule(Box::new((guard, (Rule { rewrite, bidirectional, k_def, k_un: k_un.map(Box::new), k_op, k_op_un: k_op_un.map(Box::new) }, l))))
            }
            "rule: rule_guard_and_content error" => return syntax("rule rate expected", add_pos(env, 2)),

            "variable_declaration: LABEL annoted alg_expr" | "variable_declaration: ID annoted alg_expr" => {
                let (v, pend, an) = env.take(3).t()?;
                let i = (s!(1), rhs_pos(env, 1));
                t(V::VarDecl(Box::new((i, v.alg()?))), pend, an)
            }
            "variable_declaration: LABEL annoted error" | "variable_declaration: ID annoted error" => {
                let i = s!(1);
                return syntax(format!("Illegal definition of variable '{i}'"), add_pos(env, 3));
            }
            "variable_declaration: error" => return syntax("label expected", add_pos(env, 1)),

            "id_list: ID annoted" => {
                let i = s!(1);
                V::Ids(vec![(i, rhs_pos(env, 1))])
            }
            "id_list: ID annoted COMMA annoted id_list" => {
                let i = s!(1);
                let mut l = vec![(i, rhs_pos(env, 1))];
                l.extend(env.take(5).ids()?);
                V::Ids(l)
            }

            "init_declaration: alg_expr pattern" => {
                let v = env.take(1).t1()?.alg()?;
                let (p, pend, _) = env.take(2).t()?;
                let l = from(env, 2, &pend);
                V::Init(Box::new((v, InitT::InitMix((p.mix()?, l)))))
            }
            "init_declaration: alg_expr OP_PAR annoted pattern CL_PAR annoted" => {
                let v = env.take(1).t1()?.alg()?;
                let (p, pend, _) = env.take(4).t()?;
                let l = from(env, 4, &pend);
                V::Init(Box::new((v, InitT::InitMix((p.mix()?, l)))))
            }
            "init_declaration: alg_expr id_list" => {
                let v = env.take(1).t1()?.alg()?;
                V::Init(Box::new((v, InitT::InitTok(env.take(2).ids()?))))
            }
            "init_declaration: ID LAR annoted alg_expr" => {
                let v = env.take(4).t1()?.alg()?;
                let i = s!(1);
                V::Init(Box::new((v, InitT::InitTok(vec![(i, rhs_pos(env, 1))]))))
            }
            "init_declaration: error" => return syntax("Malformed initial condition", add_pos(env, 1)),

            "init_with_guard: guard annoted init_declaration" => {
                let g = env.take(1).guard()?;
                match env.take(3) {
                    V::Init(bx) => { let (a1, i) = *bx; V::InitG(Box::new((Some(g), a1, i))) }
                    o => return bug("Init", &o),
                }
            }
            "init_with_guard: init_declaration" => match env.take(1) {
                V::Init(bx) => { let (a1, i) = *bx; V::InitG(Box::new((None, a1, i))) }
                o => return bug("Init", &o),
            },

            "value_list: STRING annoted" => {
                let i = s!(1);
                V::Ids(vec![(i, rhs_pos(env, 1))])
            }
            "value_list: STRING annoted value_list" => {
                let i = s!(1);
                let mut l = vec![(i, rhs_pos(env, 1))];
                l.extend(env.take(3).ids()?);
                V::Ids(l)
            }

            "nonempty_print_expr: STRING annoted" => {
                let st = s!(1);
                let l = add_pos(env, 1);
                let p = env.rhs_end_pos(1);
                t(V::Print(vec![PrintExpr::StrPexpr((st, l))]), p, a!(2))
            }
            "nonempty_print_expr: alg_expr_up_to_if" => {
                let (a1, pend, p) = env.take(1).t()?;
                t(V::Print(vec![PrintExpr::AlgPexpr(a1.alg()?)]), pend, p)
            }
            "nonempty_print_expr: OP_PAR annoted print_expr_list CL_PAR annoted" => {
                let (v, _, mut an) = env.take(3).t()?;
                let p = env.rhs_end_pos(4);
                an.extend(a!(5));
                t(v, p, an)
            }
            "print_expr_list: STRING annoted DOT annoted nonempty_print_expr" => {
                let (l, pend, p) = env.take(5).t()?;
                let st = (s!(1), rhs_pos(env, 1));
                let mut v = vec![PrintExpr::StrPexpr(st)];
                v.extend(l.print()?);
                t(V::Print(v), pend, p)
            }
            "print_expr_list: alg_expr_up_to_if DOT annoted nonempty_print_expr" => {
                let (l, pend, p) = env.take(4).t()?;
                let x = env.take(1).t1()?.alg()?;
                let mut v = vec![PrintExpr::AlgPexpr(x)];
                v.extend(l.print()?);
                t(V::Print(v), pend, p)
            }
            "print_expr: annoted" => {
                let p = env.rhs_start_pos(1);
                t(V::Print(vec![]), p, a!(1))
            }
            "print_expr: annoted nonempty_print_expr" => env.take(2),

            "effect: ASSIGN annoted ID annoted alg_expr" | "effect: ASSIGN annoted LABEL annoted alg_expr" => {
                let (a1, pend, p) = env.take(5).t()?;
                let i = (s!(3), rhs_pos(env, 3));
                t(V::Effect(Box::new(ModifExpr::Update(i, a1.alg()?))), pend, p)
            }
            "effect: TRACK annoted LABEL annoted boolean annoted" => {
                let b = env.take(5).boolean()?;
                let l = (s!(3), rhs_pos(env, 3));
                let p = env.rhs_end_pos(5);
                t(V::Effect(Box::new(ModifExpr::CflowLabel(b, l))), p, a!(6))
            }
            "effect: TRACK annoted pattern boolean annoted" => {
                let (pat, epat, _) = env.take(3).t()?;
                let l = from(env, 3, &epat);
                let b = env.take(4).boolean()?;
                let p = env.rhs_end_pos(4);
                t(V::Effect(Box::new(ModifExpr::CflowMix(b, (pat.mix()?, l)))), p, a!(5))
            }
            "effect: FLUX annoted nonempty_print_expr boolean annoted" => {
                let p = env.take(3).t1()?.print()?;
                let b = env.take(4).boolean()?;
                let e = if b { ModifExpr::Din(DinKind::Relative, p) } else { ModifExpr::DinOff(p) };
                let pe = env.rhs_end_pos(4);
                t(V::Effect(Box::new(e)), pe, a!(5))
            }
            "effect: FLUX annoted nonempty_print_expr STRING annoted boolean annoted" => {
                let p = env.take(3).t1()?.print()?;
                let st = s!(4);
                let b = env.take(6).boolean()?;
                let kind = match (b, st.as_str()) {
                    (true, "absolute") => DinKind::Absolute,
                    (true, "probability") => DinKind::Probability,
                    (true, "relative") => DinKind::Relative,
                    _ => return syntax("Incorrect DIN expression", rhs_pos(env, 4)),
                };
                let pe = env.rhs_end_pos(6);
                t(V::Effect(Box::new(ModifExpr::Din(kind, p))), pe, a!(7))
            }
            "effect: APPLY annoted alg_expr rule_content" => {
                let (c, pend, an) = env.take(4).t()?;
                let rewrite = match c {
                    V::Content(r, _) => r,
                    o => return bug("Content", &o),
                };
                let v = env.take(3).t1()?.alg()?;
                let l = from(env, 3, &pend);
                t(V::Effect(Box::new(ModifExpr::Apply(v, (null_rule(rewrite), l)))), pend, an)
            }
            "effect: INTRO annoted alg_expr pattern" | "effect: DELETE annoted alg_expr pattern" => {
                let (m, pend, p) = env.take(4).t()?;
                let m = m.mix()?;
                let v = env.take(3).t1()?.alg()?;
                let mix = if key.starts_with("effect: INTRO") { to_created_mixture(&m) } else { to_erased_mixture(&m) };
                let l = from(env, 4, &pend);
                let r = null_rule(RuleContent::Edit(EditNotation { mix, delta_token: vec![] }));
                t(V::Effect(Box::new(ModifExpr::Apply(v, (r, l)))), pend, p)
            }
            "effect: INTRO annoted error" => {
                return syntax(
                    "Malformed intervention instruction, I was expecting '$ADD alg_expression kappa_expression'",
                    add_pos(env, 3),
                )
            }
            "effect: DELETE annoted error" => {
                return syntax(
                    "Malformed intervention instruction, I was expecting '$DEL alg_expression kappa_expression'",
                    add_pos(env, 3),
                )
            }
            "effect: SNAPSHOT print_expr" => {
                let (s1, pend, p) = env.take(2).t()?;
                t(V::Effect(Box::new(ModifExpr::Snapshot(false, s1.print()?))), pend, p)
            }
            "effect: SNAPSHOT print_expr boolean annoted" => {
                let s1 = env.take(2).t1()?.print()?;
                let b = env.take(3).boolean()?;
                let p = env.rhs_end_pos(3);
                t(V::Effect(Box::new(ModifExpr::Snapshot(b, s1))), p, a!(4))
            }
            "effect: STOP print_expr" => {
                let (s1, pend, p) = env.take(2).t()?;
                t(V::Effect(Box::new(ModifExpr::Stop(s1.print()?))), pend, p)
            }
            "effect: PRINTF print_expr GREATER print_expr" => {
                let (f, pend, p) = env.take(4).t()?;
                let c = env.take(2).t1()?.print()?;
                t(V::Effect(Box::new(ModifExpr::Print(f.print()?, c))), pend, p)
            }
            "effect: PRINTF print_expr" => {
                let (c, pend, p) = env.take(2).t()?;
                t(V::Effect(Box::new(ModifExpr::Print(vec![], c.print()?))), pend, p)
            }
            "effect: PLOTENTRY annoted" => {
                let p = env.rhs_end_pos(1);
                t(V::Effect(Box::new(ModifExpr::PlotEntry)), p, a!(2))
            }
            "effect: SPECIES_OF annoted pattern boolean annoted GREATER print_expr" => {
                let (file, pend, p) = env.take(7).t()?;
                let (pat, pendp, _) = env.take(3).t()?;
                let b = env.take(4).boolean()?;
                let l = from(env, 3, &pendp);
                t(V::Effect(Box::new(ModifExpr::SpeciesOf(b, file.print()?, (pat.mix()?, l)))), pend, p)
            }

            "idin: ID annoted LAR annoted alg_expr" => {
                let (v, pend, p) = env.take(5).t()?;
                let id = s!(1);
                let l1 = rhs_pos(env, 1);
                let tk = (id.clone(), l1.clone());
                let delta = (
                    AlgExpr::BinAlgOp(BinAlgOp::Minus, bx(v.alg()?), bx((AlgExpr::TokenId(id), l1.clone()))),
                    l1,
                );
                let r = null_rule(RuleContent::Edit(EditNotation { mix: vec![], delta_token: vec![(delta, tk)] }));
                let l = from(env, 4, &pend);
                t(V::Effect(Box::new(ModifExpr::Apply(const_(Nbr::I(1)), (r, l)))), pend, p)
            }
            "idin: ID annoted LAR error" => {
                return syntax(
                    "Malformed intervention instruction, I was expecting 'ID <- alg_expression'",
                    add_pos(env, 3),
                )
            }
            "idin: ID error" => {
                return syntax(
                    "Malformed intervention instruction, I was expecting 'ID <- alg_expression'",
                    add_pos(env, 2),
                )
            }

            "partial_effect_list: OP_PAR annoted partial_effect_list CL_PAR annoted"
            | "effect_list: OP_PAR annoted partial_effect_list CL_PAR annoted" => env.take(3),
            "partial_effect_list: effect_or_idin SEMICOLON annoted"
            | "partial_effect_list_at_least_one_idin: idin SEMICOLON annoted"
            | "effect_list: effect SEMICOLON annoted" => {
                let e = env.take(1).t1()?.effect()?;
                let p = env.rhs_end_pos(2);
                t(V::Effects(vec![e]), p, a!(3))
            }
            "partial_effect_list: effect_or_idin" | "partial_effect_list_at_least_one_idin: idin" => {
                let (e, p, a1) = env.take(1).t()?;
                t(V::Effects(vec![e.effect()?]), p, a1)
            }
            "partial_effect_list: effect_or_idin SEMICOLON annoted partial_effect_list"
            | "partial_effect_list_at_least_one_idin: idin SEMICOLON annoted partial_effect_list"
            | "effect_list: effect SEMICOLON annoted effect_list" => {
                let e = env.take(1).t1()?.effect()?;
                let (l, pend, a1) = env.take(4).t()?;
                let mut v = vec![e];
                v.extend(l.effects()?);
                t(V::Effects(v), pend, a1)
            }
            "effect_list: OP_PAR annoted partial_effect_list CL_PAR annoted SEMICOLON annoted" => {
                let e = env.take(3).t1()?;
                let p = env.rhs_end_pos(6);
                t(e, p, a!(7))
            }

            "standalone_effect_list: annoted partial_effect_list EOF" => env.take(2).t1()?,
            "standalone_effect_list: error" => return syntax("Problematic effect list", add_pos(env, 1)),

            "perturbation_alarm: annoted" => V::Alarm(None),
            "perturbation_alarm: annoted ALARM annoted nbr annoted" => V::Alarm(Some(env.take(4).nbr()?)),
            "perturbation_alarm: annoted ALARM error" => {
                return syntax("alarm takes a number as argument", add_pos(env, 3))
            }

            "perturbation_post_closed: REPEAT annoted bool_expr" => {
                let (b, pend, p) = env.take(3).t()?;
                t(V::Post(Box::new(Some(b.bool_e()?))), pend, p)
            }
            "perturbation_post:" => {
                let p = env.symbol_start_pos();
                t(V::Post(Box::new(None)), p, vec![])
            }

            "perturbation_declaration: perturbation_alarm bool_expr DO annoted effect_list perturbation_post"
            | "perturbation_declaration: perturbation_alarm bool_expr DO annoted partial_effect_list_at_least_one_idin perturbation_post_closed" => {
                let pre = env.take(2).t1()?.bool_e()?;
                let e = env.take(5).t1()?.effects()?;
                let post = env.take(6).t1()?.post()?;
                V::Pert(Box::new((env.take(1).alarm()?, Some(pre), e, post)))
            }
            "perturbation_declaration: perturbation_alarm DO annoted effect_list perturbation_post"
            | "perturbation_declaration: perturbation_alarm DO annoted partial_effect_list_at_least_one_idin perturbation_post_closed" => {
                let e = env.take(4).t1()?.effects()?;
                let post = env.take(5).t1()?.post()?;
                V::Pert(Box::new((env.take(1).alarm()?, None, e, post)))
            }

            "working_set_rule: LABEL annoted rule" => {
                let l = (s!(1), rhs_pos(env, 1));
                let (g, r) = rule(env.take(3))?;
                self.add(Instruction::Rule(Some(l), g, r, true));
                self.nr_working_set_rules += 1;
                V::Unit
            }
            "working_set_rule: rule" => {
                let (g, r) = rule(env.take(1))?;
                self.add(Instruction::Rule(None, g, r, true));
                self.nr_working_set_rules += 1;
                V::Unit
            }
            "working_set: working_set_rule working_set" | "working_set:" => V::Unit,

            "sentence: LABEL annoted rule" => {
                let (g, r) = rule(env.take(3))?;
                let l = (s!(1), rhs_pos(env, 1));
                self.add(Instruction::Rule(Some(l), g, r, false));
                V::Unit
            }
            "sentence: LABEL annoted EQUAL annoted alg_expr" => {
                let v = env.take(5).t1()?.alg()?;
                let l = (s!(1), rhs_pos(env, 1));
                self.add(Instruction::Declare((l, v)));
                V::Unit
            }
            "sentence: rule" => {
                let (g, r) = rule(env.take(1))?;
                self.add(Instruction::Rule(None, g, r, false));
                V::Unit
            }
            "sentence: WORKING_SET annoted OP_BRA annoted working_set CL_BRA annoted" => V::Unit,
            "sentence: SIGNATURE annoted agent_sig" => {
                let a1 = env.take(3).t1()?.agent_sig()?;
                self.add(Instruction::Sig(a1));
                V::Unit
            }
            "sentence: SIGNATURE annoted error" => return syntax("Malformed agent signature", add_pos(env, 3)),
            "sentence: TOKEN annoted ID annoted" => {
                let i = (s!(3), rhs_pos(env, 3));
                self.add(Instruction::TokenSig(i));
                V::Unit
            }
            "sentence: PLOT annoted alg_expr" => {
                let v = env.take(3).t1()?.alg()?;
                self.add(Instruction::Plot(v));
                V::Unit
            }
            "sentence: PLOT annoted error" => {
                return syntax("Malformed plot instruction, an algebraic expression is expected", add_pos(env, 3))
            }
            "sentence: LET annoted variable_declaration" | "sentence: OBS annoted variable_declaration" => {
                let (i, v) = match env.take(3).t1()? {
                    V::VarDecl(bx) => { let (i, v) = *bx; (i, v) }
                    o => return bug("VarDecl", &o),
                };
                self.add(if key.starts_with("sentence: LET") {
                    Instruction::Declare((i, v))
                } else {
                    Instruction::Obs((i, v))
                });
                V::Unit
            }
            "sentence: INIT annoted init_with_guard" => {
                let i = env.take(3).init_g()?;
                self.add(Instruction::Init(i));
                V::Unit
            }
            "sentence: PERT perturbation_declaration" => {
                let p = env.take(2).pert()?;
                let l = rhs_pos(env, 2);
                self.add(Instruction::Pert((p, l)));
                V::Unit
            }
            "sentence: CONFIG annoted STRING annoted value_list" => {
                let n = (s!(3), rhs_pos(env, 3));
                let v = env.take(5).ids()?;
                self.add(Instruction::Config((n, v)));
                V::Unit
            }
            "sentence: GUARD_PARAM annoted ID annoted boolean annoted" => {
                let n = (s!(3), rhs_pos(env, 3));
                let b = env.take(5).boolean()?;
                self.add(Instruction::GuardParam(n, b));
                V::Unit
            }
            "sentence: CONFLICT annoted ID annoted ID annoted ID annoted"
            | "sentence: SEQUENTIAL_BOND annoted ID annoted ID annoted ID annoted" => {
                let a1 = (s!(3), rhs_pos(env, 3));
                let a2 = (s!(5), rhs_pos(env, 5));
                let a3 = (s!(7), rhs_pos(env, 7));
                self.add(if key.starts_with("sentence: CONFLICT") {
                    Instruction::Conflict(a1, a2, a3)
                } else {
                    Instruction::SequentialBond(a1, a2, a3)
                });
                V::Unit
            }

            "model_body: sentence model_body" => env.take(2),
            "model_body: EOF" => {
                let (n, l) = self.output();
                V::Model(n, l)
            }
            "model: annoted model_body" => env.take(2),
            "model: error" => return syntax("Incorrect beginning of sentence !!!", add_pos(env, 1)),

            "interactive_command: annoted RUN annoted SEMICOLON" => {
                V::Cmd(Box::new(Command::Run((BoolExpr::False, Loc::dummy()))))
            }
            "interactive_command: annoted RUN annoted bool_expr SEMICOLON" => {
                V::Cmd(Box::new(Command::Run(env.take(4).t1()?.bool_e()?)))
            }
            "interactive_command: annoted effect SEMICOLON" => {
                V::Cmd(Box::new(Command::Modify(vec![env.take(2).t1()?.effect()?])))
            }
            "interactive_command: annoted EOF" => V::Cmd(Box::new(Command::Quit)),
            "interactive_command: error" => return syntax("Unrecognized command", add_pos(env, 1)),

            other => return Err(Raised::Bug(format!("parser4: no action for rule `{other}`"))),
        })
    }
}

const TOKEN_ERR: &str = "Malformed token expression, I was expecting a_0 t_0, ... , a_n t_n where t_i are tokens and a_i any algebraic formula";

fn wrap_port(key: &str, p: Port) -> V {
    if key.starts_with("site_sig") {
        V::SiteSig(Box::new(Site::Port(p)))
    } else {
        V::Site(Box::new(Site::Port(p)))
    }
}

fn site_link(v: V) -> R<(Vec<Annoted<PortLink>>, LinkMod)> {
    match v {
        V::SiteLink(a, b) => Ok((a, b)),
        o => bug("SiteLink", &o),
    }
}

fn site_int(v: V) -> R<(Internal, Option<Annoted<String>>)> {
    match v {
        V::SiteInt(a, b) => Ok((a, b)),
        o => bug("SiteInt", &o),
    }
}

fn side(v: V) -> R<(Mixture, Vec<TokenDelta>)> {
    match v {
        V::Side(a, b) => Ok((a, b)),
        o => bug("Side", &o),
    }
}

fn rate(v: V) -> R<(A, Option<RateUn>)> {
    match v {
        V::Rate(bx) => { let (a, b) = *bx; Ok((a, b)) }
        o => bug("Rate", &o),
    }
}

fn rule(v: V) -> R<(Option<Guard<String>>, Annoted<Rule>)> {
    match v {
        V::Rule(bx) => { let (g, r) = *bx; Ok((g, r)) }
        o => bug("Rule", &o),
    }
}

fn alg_bin(op: BinAlgOp, x: V, y: V, l: Loc) -> V {
    match (x, y) {
        (V::Alg(x), V::Alg(y)) => V::Alg(Box::new((AlgExpr::BinAlgOp(op, x, y), l))),
        (x, y) => V::Unit.or_bug(&x, &y),
    }
}

fn cmp(op: CompareOp, x: V, y: V, l: Loc) -> V {
    match (x, y) {
        (V::Alg(x), V::Alg(y)) => V::BoolE(Box::new((BoolExpr::CompareOp(op, x, y), l))),
        (x, y) => V::Unit.or_bug(&x, &y),
    }
}

fn bool_bin(op: BinBoolOp, x: V, y: V, l: Loc) -> V {
    match (x, y) {
        (V::BoolE(x), V::BoolE(y)) => V::BoolE(Box::new((BoolExpr::BinBoolOp(op, x, y), l))),
        (x, y) => V::Unit.or_bug(&x, &y),
    }
}

impl V {
    /// A value standing for an ill-typed combination (reported as a bug
    /// by the next extraction).
    fn or_bug(self, x: &V, y: &V) -> V {
        V::Str(format!("<bug: ill-typed operands {x:?} / {y:?}>"))
    }
}

impl Grammar for Parser4 {
    type Token = Token;
    type Value = V;
    type Error = Raised;
    fn tables(&self) -> &'static Tables {
        &TABLES
    }
    fn token_repr(&self, t: &Token) -> Result<usize, usize> {
        t.ocaml_repr()
    }
    fn token_name(&self, t: &Token) -> &'static str {
        t.name()
    }
    fn token_value(&self, t: Token) -> V {
        match t {
            Token::Int(i) => V::Int(i),
            Token::Float(f) => V::Float(f),
            Token::Id(s) | Token::Label(s) | Token::String(s) | Token::Space(s) | Token::Comment(s) => V::Str(s),
            _ => V::Unit,
        }
    }
    fn lex(&mut self, lb: &mut LexBuf) -> Result<Token, LexError> {
        crate::lexer4::token(lb)
    }
    fn action(&mut self, rule: usize, env: &mut Env<V>) -> Act<V, Raised> {
        let Some(key) = rule_key(rule) else {
            return Act::Raise(Raised::Bug(format!("parser4: rule {rule} out of range")));
        };
        if key.starts_with("%entry%:") {
            return Act::Exit(env.take(2));
        }
        match self.act(key, env) {
            Ok(v) => Act::Value(v),
            Err(e) => Act::Raise(e),
        }
    }
}
