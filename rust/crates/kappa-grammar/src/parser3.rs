//! Semantic actions of `core/grammar/kappaParser.mly` (syntax 3), run by
//! the table engine on the extracted ocamlyacc tables (`tables3`).
//!
//! In OCaml `start_rule` builds a `compil -> compil` closure; here it
//! returns the [`Item`]s the closure would add, in source order, and
//! [`apply`] runs the closure. `add_pos x` covers the whole rule
//! (`symbol_start_pos`..`symbol_end_pos`).

use crate::ast::{
    ArrowNotation, Command, Counter, CounterTest, EditNotation, InitT, Instruction, Mixture, ModifExpr,
    ParametricAgent, ParsingCompil, ParsingInstruction, AgentMod, RuleContent, RuleDef, Rule, Site,
    VariableDef,
};
use crate::driver::{other_failure, ParseOutcome};
use crate::engine::{yyparse_env, Act, Env, Grammar, ParseFailure, Tables};
use crate::lexbuf::{LexBuf, LexError};
use crate::parser4::{bug, bx, null_rule, port, syntax, Raised, A, R, V};
use crate::tables3;
use crate::tokens3::Token;
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_ds::operator::{BinAlgOp, BinBoolOp, CompareOp, StateAlgOp, UnAlgOp};
use kappa_ds::operator_json::UnBoolOp;
use kappa_terms::alg_expr::{const_, AlgExpr, BoolExpr};
use kappa_terms::counters_info::{CounterSig, Origin};
use kappa_terms::lkappa::Link;
use kappa_terms::primitives::{DinKind, PrintExpr};
use std::sync::OnceLock;

pub static TABLES: Tables = Tables {
    lhs: &tables3::YYLHS,
    len: &tables3::YYLEN,
    defred: &tables3::YYDEFRED,
    dgoto: &tables3::YYDGOTO,
    sindex: &tables3::YYSINDEX,
    rindex: &tables3::YYRINDEX,
    gindex: &tables3::YYGINDEX,
    table: &tables3::YYTABLE,
    check: &tables3::YYCHECK,
    tablesize: tables3::YYTABLESIZE,
    transl_const: &tables3::YYTRANSL_CONST,
    transl_block: &tables3::YYTRANSL_BLOCK,
    rules: &tables3::RULES,
};

pub const START_RULE: i64 = 1;

/// What one line of `start_rule` adds to the compil.
#[derive(Debug, Clone)]
pub enum Item {
    Rule(RuleDef<Rule>),
    Variable(VariableDef<Mixture, String>),
    Instr(ParsingInstruction),
}

/// Apply the `start_rule` closure: the items end up in front of the
/// compil's lists, in source order.
pub fn apply(items: Vec<Item>, compil: ParsingCompil) -> ParsingCompil {
    let mut r = compil;
    // `insert(0, x)` on every list, done as a `push` on the reversed lists
    macro_rules! flip {
        () => {
            r.rules.reverse();
            r.variables.reverse();
            r.signatures.reverse();
            r.tokens.reverse();
            r.volumes.reverse();
            r.init.reverse();
            r.observables.reverse();
            r.perturbations.reverse();
            r.configurations.reverse();
            r.conflicts.reverse();
            r.sequential_bonds.reverse();
        };
    }
    flip!();
    for it in items.into_iter().rev() {
        match it {
            Item::Rule(x) => r.rules.push(x),
            Item::Variable(x) => r.variables.push(x),
            Item::Instr(i) => match i {
                Instruction::Rule(label, guard, rule, _) => r.rules.push((label, guard, rule)),
                Instruction::Sig(ag) => r.signatures.push(ag),
                Instruction::TokenSig(t) => r.tokens.push(t),
                Instruction::VolSig(a, b, c) => r.volumes.push((a, b, c)),
                Instruction::Init(x) => r.init.push(x),
                Instruction::Declare(v) => r.variables.push(v),
                Instruction::Obs(v) => {
                    let ((lbl, pos), _) = &v;
                    r.observables.push((AlgExpr::AlgVar(lbl.clone()), pos.clone()));
                    r.variables.push(v);
                }
                Instruction::Plot(e) => r.observables.push(e),
                Instruction::Pert(p) => r.perturbations.push(p),
                Instruction::Config(c) => r.configurations.push(c),
                Instruction::GuardParam((n, _), b) => {
                    r.guard_param_values.insert(n, b);
                }
                Instruction::Conflict(a, b, c) => r.conflicts.push((a, b, c)),
                Instruction::SequentialBond(a, b, c) => r.sequential_bonds.push((a, b, c)),
            },
        }
    }
    flip!();
    r
}

/// `KappaParser.start_rule KappaLexer.token lexbuf compil`.
pub(crate) fn start_rule(lb: &mut LexBuf, env: &mut Env<V>, compil: ParsingCompil) -> Result<ParsingCompil, ParseOutcome> {
    match yyparse_env(&mut Parser3, START_RULE, lb, None, env) {
        Ok(v @ (V::Items(_) | V::RevItems(_))) => match v.items() {
            Ok(items) => Ok(apply(items, compil)),
            Err(_) => Err(ParseOutcome::Escaped("BUG start_rule value".into())),
        },
        Ok(other) => Err(ParseOutcome::Escaped(format!("BUG start_rule value {other:?}"))),
        Err(ParseFailure::Action(Raised::Syntax(m, l)) | ParseFailure::Lex(LexError::Syntax(m, l))) => {
            Err(ParseOutcome::Errors(vec![(m, l)]))
        }
        Err(ParseFailure::Action(Raised::Internal(m, l))) => Err(ParseOutcome::InternalError(m, l)),
        Err(f) => Err(other_failure(f)),
    }
}

pub struct Parser3;

fn rule_keys() -> &'static [String] {
    static K: OnceLock<Vec<String>> = OnceLock::new();
    K.get_or_init(|| {
        tables3::RULES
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

pub fn rule_key(n: usize) -> Option<&'static str> {
    rule_keys().get(n).map(String::as_str)
}

/// `x :: rest` on a list kept last element first.
fn rcons<T>(x: T, mut rest_rev: Vec<T>) -> Vec<T> {
    rest_rev.push(x);
    rest_rev
}

fn cons<T>(x: T, rest: Vec<T>) -> Vec<T> {
    let mut v = Vec::with_capacity(rest.len() + 1);
    v.push(x);
    v.extend(rest);
    v
}

fn zero() -> A {
    (AlgExpr::Const(Nbr::I(0)), Loc::dummy())
}

impl Parser3 {
    #[allow(clippy::too_many_lines, clippy::cognitive_complexity)]
    fn act(&mut self, key: &str, env: &mut Env<V>) -> R<V> {
        let rhs_pos = |env: &mut Env<V>, i: usize| {
            let (s, e) = (env.rhs_start_pos(i), env.rhs_end_pos(i));
            Loc::of_pos(&s, &e)
        };
        let add_pos = |env: &mut Env<V>| Loc::of_pos(&env.symbol_start_pos(), &env.symbol_end_pos());
        macro_rules! s {
            ($i:expr) => {
                env.take($i).str()?
            };
        }
        macro_rules! un {
            ($op:expr) => {{
                let x = env.take(2).alg()?;
                V::Alg(Box::new((AlgExpr::UnAlgOp($op, bx(x)), add_pos(env))))
            }};
        }
        macro_rules! bin {
            ($op:expr) => {{
                let (x, y) = (env.take(1).alg()?, env.take(3).alg()?);
                V::Alg(Box::new((AlgExpr::BinAlgOp($op, bx(x), bx(y)), add_pos(env))))
            }};
        }
        macro_rules! cmp {
            ($op:expr) => {{
                let (x, y) = (env.take(1).alg()?, env.take(3).alg()?);
                V::BoolE(Box::new((BoolExpr::CompareOp($op, bx(x), bx(y)), add_pos(env))))
            }};
        }
        macro_rules! bbin {
            ($op:expr) => {{
                let (x, y) = (env.take(1).bool_e()?, env.take(3).bool_e()?);
                V::BoolE(Box::new((BoolExpr::BinBoolOp($op, bx(x), bx(y)), add_pos(env))))
            }};
        }
        Ok(match key {
            "newline: NEWLINE start_rule" => env.take(2),
            "newline: EOF" => V::Items(vec![]),
            "start_rule: newline" => env.take(1),
            "start_rule: LABEL rule_expression newline" => {
                let (g, r) = rule_expr(env.take(2))?;
                let l = (s!(1), rhs_pos(env, 1));
                V::RevItems(rcons(Item::Rule((Some(l), g, r)), env.take(3).items_rev()?))
            }
            "start_rule: rule_expression newline" => {
                let (g, r) = rule_expr(env.take(1))?;
                V::RevItems(rcons(Item::Rule((None, g, r)), env.take(2).items_rev()?))
            }
            "start_rule: LABEL EQUAL alg_expr newline" => {
                let l = (s!(1), rhs_pos(env, 1));
                let v = env.take(3).alg()?;
                V::RevItems(rcons(Item::Variable((l, v)), env.take(4).items_rev()?))
            }
            "start_rule: instruction newline" => {
                let i = env.take(1).instr()?;
                V::RevItems(rcons(Item::Instr(i), env.take(2).items_rev()?))
            }
            "start_rule: error" => return syntax("Syntax error", add_pos(env)),

            "instruction: SIGNATURE agent_expression_sig" => V::Instr(Box::new(Instruction::Sig(env.take(2).agent_sig()?))),
            "instruction: TOKEN ID" => {
                let i = s!(2);
                V::Instr(Box::new(Instruction::TokenSig((i, rhs_pos(env, 2)))))
            }
            "instruction: SIGNATURE error" => {
                return syntax(
                    "Malformed agent signature, I was expecting something of the form '%agent: A(x,y~u~v,z)'",
                    add_pos(env),
                )
            }
            "instruction: INIT init_declaration" => match env.take(2) {
                V::Init(bx) => { let (a, i) = *bx; V::Instr(Box::new(Instruction::Init((None, a, i)))) }
                o => return bug("Init", &o),
            },
            "instruction: INIT error" => return syntax("Malformed initial condition", add_pos(env)),
            "instruction: LET variable_declaration" | "instruction: OBS variable_declaration" => {
                let (i, v) = match env.take(2) {
                    V::VarDecl(bx) => { let (i, v) = *bx; (i, v) }
                    o => return bug("VarDecl", &o),
                };
                V::Instr(Box::new(if key.starts_with("instruction: LET") {
                    Instruction::Declare((i, v))
                } else {
                    Instruction::Obs((i, v))
                }))
            }
            "instruction: PLOT alg_expr" => V::Instr(Box::new(Instruction::Plot(env.take(2).alg()?))),
            "instruction: PLOT error" => {
                return syntax("Malformed plot instruction, an algebraic expression is expected", add_pos(env))
            }
            "instruction: PERT perturbation_declaration" => {
                let p = env.take(2).pert()?;
                V::Instr(Box::new(Instruction::Pert((p, add_pos(env)))))
            }
            "instruction: CONFIG STRING value_list" => {
                let n = (s!(2), rhs_pos(env, 2));
                V::Instr(Box::new(Instruction::Config((n, env.take(3).ids()?))))
            }

            "init_declaration: alg_expr non_empty_mixture" => {
                let a = env.take(1).alg()?;
                let m = env.take(2).mix()?;
                V::Init(Box::new((a, InitT::InitMix((m, rhs_pos(env, 2))))))
            }
            "init_declaration: alg_expr OP_PAR non_empty_mixture CL_PAR" => {
                let a = env.take(1).alg()?;
                let m = env.take(3).mix()?;
                V::Init(Box::new((a, InitT::InitMix((m, rhs_pos(env, 3))))))
            }
            "init_declaration: ID LAR alg_expr" => {
                let i = (s!(1), rhs_pos(env, 1));
                V::Init(Box::new((env.take(3).alg()?, InitT::InitTok(vec![i]))))
            }
            "init_declaration: alg_expr ID" => {
                let i = (s!(2), rhs_pos(env, 2));
                V::Init(Box::new((env.take(1).alg()?, InitT::InitTok(vec![i]))))
            }

            "value_list: STRING" => {
                let i = s!(1);
                V::Ids(vec![(i, rhs_pos(env, 1))])
            }
            "value_list: STRING value_list" => {
                let i = (s!(1), rhs_pos(env, 1));
                V::Ids(cons(i, env.take(2).ids()?))
            }

            "perturbation_alarm:" => V::Alarm(None),
            "perturbation_alarm: ALARM nbr" => V::Alarm(Some(env.take(2).nbr()?)),
            "perturbation_post:" => V::Post(Box::new(None)),
            "perturbation_post: REPEAT bool_expr" => V::Post(Box::new(Some(env.take(2).bool_e()?))),
            "perturbation_post: UNTIL bool_expr" => {
                let b = env.take(2).bool_e()?;
                V::Post(Box::new(Some((BoolExpr::UnBoolOp(UnBoolOp::Not, bx(b)), add_pos(env)))))
            }
            "perturbation_declaration: perturbation_alarm bool_expr DO effect_list perturbation_post" => {
                let al = env.take(1).alarm()?;
                let b = env.take(2).bool_e()?;
                V::Pert(Box::new((al, Some(b), env.take(4).effects()?, env.take(5).post()?)))
            }
            "perturbation_declaration: perturbation_alarm DO effect_list perturbation_post" => {
                let al = env.take(1).alarm()?;
                V::Pert(Box::new((al, None, env.take(3).effects()?, env.take(4).post()?)))
            }
            "perturbation_declaration: REPEAT bool_expr DO effect_list UNTIL bool_expr" => {
                let b = env.take(2).bool_e()?;
                let e = env.take(4).effects()?;
                let u = env.take(6).bool_e()?;
                let post = (BoolExpr::UnBoolOp(UnBoolOp::Not, bx(u)), add_pos(env));
                V::Pert(Box::new((None, Some(b), e, Some(post))))
            }
            "perturbation_declaration: perturbation_alarm bool_expr SET effect_list" => {
                let al = env.take(1).alarm()?;
                let b = env.take(2).bool_e()?;
                V::Pert(Box::new((al, Some(b), env.take(4).effects()?, None)))
            }

            "standalone_effect_list: effect_list EOF" | "standalone_bool_expr: bool_expr EOF" => env.take(1),
            "effect_list: OP_PAR effect_list CL_PAR" => env.take(2),
            "effect_list: effect" => V::Effects(vec![env.take(1).effect()?]),
            "effect_list: effect SEMICOLON effect_list" => {
                let e = env.take(1).effect()?;
                V::Effects(cons(e, env.take(3).effects()?))
            }

            "effect: ASSIGN ID alg_expr" | "effect: ASSIGN LABEL alg_expr" => {
                let i = (s!(2), rhs_pos(env, 2));
                V::Effect(Box::new(ModifExpr::Update(i, env.take(3).alg()?)))
            }
            "effect: TRACK LABEL boolean" => {
                let l = (s!(2), rhs_pos(env, 2));
                V::Effect(Box::new(ModifExpr::CflowLabel(env.take(3).boolean()?, l)))
            }
            "effect: TRACK pattern boolean" => {
                let p = env.take(2).agents()?;
                let l = rhs_pos(env, 2);
                V::Effect(Box::new(ModifExpr::CflowMix(env.take(3).boolean()?, (vec![p], l))))
            }
            "effect: FLUX nonempty_print_expr boolean" => {
                let p = env.take(2).print()?;
                V::Effect(Box::new(if env.take(3).boolean()? { ModifExpr::Din(DinKind::Relative, p) } else { ModifExpr::DinOff(p) }))
            }
            "effect: FLUX nonempty_print_expr STRING boolean" => {
                let p = env.take(2).print()?;
                let st = s!(3);
                let b = env.take(4).boolean()?;
                let kind = match (b, st.as_str()) {
                    (true, "absolute") => DinKind::Absolute,
                    (true, "probability") => DinKind::Probability,
                    (true, "relative") => DinKind::Relative,
                    _ => return syntax("Incorrect DIN expression", rhs_pos(env, 3)),
                };
                V::Effect(Box::new(ModifExpr::Din(kind, p)))
            }
            "effect: APPLY small_alg_expr rule_content" => {
                let a = env.take(2).alg()?;
                let rewrite = match env.take(3) {
                    V::Content(r, _) => r,
                    o => return bug("Content", &o),
                };
                V::Effect(Box::new(ModifExpr::Apply(a, (null_rule(rewrite), rhs_pos(env, 3)))))
            }
            "effect: INTRO alg_expr non_empty_mixture" | "effect: DELETE alg_expr non_empty_mixture" => {
                let a = env.take(2).alg()?;
                let m = env.take(3).mix()?;
                let arrow = if key.starts_with("effect: INTRO") {
                    ArrowNotation { lhs: vec![], rm_token: vec![], rhs: m, add_token: vec![] }
                } else {
                    ArrowNotation { lhs: m, rm_token: vec![], rhs: vec![], add_token: vec![] }
                };
                V::Effect(Box::new(ModifExpr::Apply(a, (null_rule(RuleContent::Arrow(arrow)), rhs_pos(env, 3)))))
            }
            "effect: INTRO error" => {
                return syntax(
                    "Malformed perturbation instruction, I was expecting '$ADD alg_expression kappa_expression'",
                    add_pos(env),
                )
            }
            "effect: DELETE error" => {
                return syntax(
                    "Malformed perturbation instruction, I was expecting '$DEL alg_expression kappa_expression'",
                    add_pos(env),
                )
            }
            "effect: ID LAR alg_expr" => {
                let id = s!(1);
                let l1 = rhs_pos(env, 1);
                let v = env.take(3).alg()?;
                let tk = (id.clone(), l1.clone());
                let delta =
                    (AlgExpr::BinAlgOp(BinAlgOp::Minus, bx(v), bx((AlgExpr::TokenId(id), l1.clone()))), l1);
                let r = null_rule(RuleContent::Edit(EditNotation { mix: vec![], delta_token: vec![(delta, tk)] }));
                V::Effect(Box::new(ModifExpr::Apply(const_(Nbr::I(1)), (r, add_pos(env)))))
            }
            "effect: SNAPSHOT print_expr" => V::Effect(Box::new(ModifExpr::Snapshot(false, env.take(2).print()?))),
            "effect: STOP print_expr" => V::Effect(Box::new(ModifExpr::Stop(env.take(2).print()?))),
            "effect: PRINTF print_expr SMALLER print_expr GREATER" => {
                V::Effect(Box::new(ModifExpr::Print(env.take(2).print()?, env.take(4).print()?)))
            }
            "effect: PLOTENTRY" => V::Effect(Box::new(ModifExpr::PlotEntry)),
            "effect: SPECIES_OF nonempty_print_expr non_empty_mixture boolean" => {
                let p = env.take(2).print()?;
                let m = env.take(3).mix()?;
                let l = rhs_pos(env, 3);
                V::Effect(Box::new(ModifExpr::SpeciesOf(env.take(4).boolean()?, p, (m, l))))
            }

            "nonempty_print_expr: STRING" => {
                let st = s!(1);
                V::Print(vec![PrintExpr::StrPexpr((st, add_pos(env)))])
            }
            "nonempty_print_expr: mid_alg_expr" => V::Print(vec![PrintExpr::AlgPexpr(env.take(1).alg()?)]),
            "nonempty_print_expr: STRING DOT nonempty_print_expr" => {
                let st = (s!(1), rhs_pos(env, 1));
                V::Print(cons(PrintExpr::StrPexpr(st), env.take(3).print()?))
            }
            "nonempty_print_expr: mid_alg_expr DOT nonempty_print_expr" => {
                let a = env.take(1).alg()?;
                V::Print(cons(PrintExpr::AlgPexpr(a), env.take(3).print()?))
            }
            "print_expr:" => V::Print(vec![]),
            "print_expr: nonempty_print_expr" => env.take(1),

            "boolean: TRUE" => V::Bool(true),
            "boolean: FALSE" => V::Bool(false),

            "variable_declaration: LABEL non_empty_mixture" => {
                let l = (s!(1), rhs_pos(env, 1));
                let m = env.take(2).mix()?;
                V::VarDecl(Box::new((l, (AlgExpr::KappaInstance(m), rhs_pos(env, 2)))))
            }
            "variable_declaration: LABEL alg_expr" | "variable_declaration: ID alg_expr" => {
                let l = (s!(1), rhs_pos(env, 1));
                V::VarDecl(Box::new((l, env.take(2).alg()?)))
            }
            "variable_declaration: LABEL error" => {
                let l = s!(1);
                return syntax(format!("Illegal definition of variable '{l}'"), add_pos(env));
            }

            "small_bool_expr: OP_PAR bool_expr CL_PAR" => env.take(2),
            "small_bool_expr: TRUE" => V::BoolE(Box::new((BoolExpr::True, add_pos(env)))),
            "small_bool_expr: FALSE" => V::BoolE(Box::new((BoolExpr::False, add_pos(env)))),
            "bool_expr: small_bool_expr" => env.take(1),
            "bool_expr: NOT small_bool_expr" => {
                let b = env.take(2).bool_e()?;
                V::BoolE(Box::new((BoolExpr::UnBoolOp(UnBoolOp::Not, bx(b)), add_pos(env))))
            }
            "bool_expr: bool_expr AND bool_expr" => bbin!(BinBoolOp::And),
            "bool_expr: bool_expr OR bool_expr" => bbin!(BinBoolOp::Or),
            "bool_expr: alg_expr GREATER alg_expr" => cmp!(CompareOp::Greater),
            "bool_expr: alg_expr SMALLER alg_expr" => cmp!(CompareOp::Smaller),
            "bool_expr: alg_expr EQUAL alg_expr" => cmp!(CompareOp::Equal),
            "bool_expr: alg_expr DIFF alg_expr" => cmp!(CompareOp::Diff),

            "token_expr:" => V::Tokens(vec![]),
            "token_expr: PIPE sum_token" => env.take(2),
            "token_expr: PIPE error" => {
                return syntax(
                    "Malformed token expression, I was expecting a_0 t_0 + ... + a_n t_n, where t_i are tokens and a_i any algebraic formula",
                    add_pos(env),
                )
            }
            "sum_token: OP_PAR sum_token CL_PAR" => env.take(2),
            "sum_token: alg_expr ID" => {
                let a = env.take(1).alg()?;
                let i = (s!(2), rhs_pos(env, 2));
                V::Tokens(vec![(a, i)])
            }
            "sum_token: alg_expr ID PLUS sum_token" => {
                let a = env.take(1).alg()?;
                let i = (s!(2), rhs_pos(env, 2));
                V::Tokens(cons((a, i), env.take(4).tokens()?))
            }
            "sum_token: alg_expr TYPE ID" => {
                let a = env.take(1).alg()?;
                let i = (s!(3), rhs_pos(env, 3));
                V::Tokens(vec![(a, i)])
            }
            "sum_token: alg_expr TYPE ID PLUS sum_token" => {
                let a = env.take(1).alg()?;
                let i = (s!(3), rhs_pos(env, 3));
                V::Tokens(cons((a, i), env.take(5).tokens()?))
            }

            "rule_content: pattern token_expr arrow pattern token_expr" => {
                let arrow = ArrowNotation {
                    lhs: vec![env.take(1).agents()?],
                    rm_token: env.take(2).tokens()?,
                    rhs: vec![env.take(4).agents()?],
                    add_token: env.take(5).tokens()?,
                };
                V::Content(RuleContent::Arrow(arrow), env.take(3).boolean()?)
            }
            "rule_content: pattern token_expr arrow token_expr" => {
                let arrow = ArrowNotation {
                    lhs: vec![env.take(1).agents()?],
                    rm_token: env.take(2).tokens()?,
                    rhs: vec![],
                    add_token: env.take(4).tokens()?,
                };
                V::Content(RuleContent::Arrow(arrow), env.take(3).boolean()?)
            }
            "rule_content: token_expr arrow pattern token_expr" => {
                let arrow = ArrowNotation {
                    lhs: vec![],
                    rm_token: env.take(1).tokens()?,
                    rhs: vec![env.take(3).agents()?],
                    add_token: env.take(4).tokens()?,
                };
                V::Content(RuleContent::Arrow(arrow), env.take(2).boolean()?)
            }
            "rule_content: token_expr arrow token_expr" => {
                let arrow = ArrowNotation {
                    lhs: vec![],
                    rm_token: env.take(1).tokens()?,
                    rhs: vec![],
                    add_token: env.take(3).tokens()?,
                };
                V::Content(RuleContent::Arrow(arrow), env.take(2).boolean()?)
            }
            "rule_content: pattern token_expr" => {
                let e = EditNotation { mix: vec![env.take(1).agents()?], delta_token: env.take(2).tokens()? };
                V::Content(RuleContent::Edit(e), false)
            }
            "rule_content: PIPE sum_token" => {
                let e = EditNotation { mix: vec![], delta_token: env.take(2).tokens()? };
                V::Content(RuleContent::Edit(e), false)
            }

            "rule_expression: rule_content birate" => {
                let (k_def, k_un, k_op, k_op_un) = match env.take(2) {
                    V::Birate(bx) => { let (a, b, c, d) = *bx; (a, b, c, d) }
                    o => return bug("Birate", &o),
                };
                let (rewrite, bidirectional) = match env.take(1) {
                    V::Content(r, b) => (r, b),
                    o => return bug("Content", &o),
                };
                V::Rule(Box::new((None, (Rule { rewrite, bidirectional, k_def, k_un: k_un.map(Box::new), k_op, k_op_un: k_op_un.map(Box::new) }, add_pos(env)))))
            }

            "arrow: KAPPA_RAR" => V::Bool(false),
            "arrow: KAPPA_LRAR" => V::Bool(true),

            "nbr: INFINITY" => V::Nbr(Nbr::F(f64::INFINITY)),
            "nbr: FLOAT" => V::Nbr(Nbr::F(env.take(1).float()?)),
            "nbr: INT" => V::Nbr(Nbr::I(env.take(1).int()?)),

            "constant: nbr" => {
                let n = env.take(1).nbr()?;
                V::Alg(Box::new((AlgExpr::Const(n), add_pos(env))))
            }
            "constant: EMAX" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::EmaxVar), add_pos(env)))),
            "constant: TMAX" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::TmaxVar), add_pos(env)))),
            "constant: CPUTIME" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::CpuTime), add_pos(env)))),

            "variable: PIPE ID PIPE" => {
                let i = s!(2);
                V::Alg(Box::new((AlgExpr::TokenId(i), add_pos(env))))
            }
            "variable: PIPE non_empty_mixture PIPE" => {
                let m = env.take(2).mix()?;
                V::Alg(Box::new((AlgExpr::KappaInstance(m), add_pos(env))))
            }
            "variable: ID" | "variable: LABEL" => {
                let i = s!(1);
                V::Alg(Box::new((AlgExpr::AlgVar(i), add_pos(env))))
            }
            "variable: TIME" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::TimeVar), add_pos(env)))),
            "variable: EVENT" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::EventVar), add_pos(env)))),
            "variable: NULL_EVENT" => V::Alg(Box::new((AlgExpr::StateAlgOp(StateAlgOp::NullEventVar), add_pos(env)))),

            "small_alg_expr: OP_PAR alg_expr CL_PAR" => env.take(2),
            "small_alg_expr: constant" | "small_alg_expr: variable" | "mid_alg_expr: small_alg_expr"
            | "alg_expr: mid_alg_expr" => env.take(1),
            "small_alg_expr: MAX small_alg_expr small_alg_expr" => {
                let (x, y) = (env.take(2).alg()?, env.take(3).alg()?);
                V::Alg(Box::new((AlgExpr::BinAlgOp(BinAlgOp::Max, bx(x), bx(y)), add_pos(env))))
            }
            "small_alg_expr: MIN small_alg_expr small_alg_expr" => {
                let (x, y) = (env.take(2).alg()?, env.take(3).alg()?);
                V::Alg(Box::new((AlgExpr::BinAlgOp(BinAlgOp::Min, bx(x), bx(y)), add_pos(env))))
            }
            "small_alg_expr: EXPONENT mid_alg_expr" => un!(UnAlgOp::Exp),
            "small_alg_expr: SINUS mid_alg_expr" => un!(UnAlgOp::Sinus),
            "small_alg_expr: COSINUS mid_alg_expr" => un!(UnAlgOp::Cosinus),
            "small_alg_expr: TAN mid_alg_expr" => un!(UnAlgOp::Tan),
            "small_alg_expr: ABS mid_alg_expr" => un!(UnAlgOp::Int),
            "small_alg_expr: SQRT mid_alg_expr" => un!(UnAlgOp::Sqrt),
            "small_alg_expr: LOG mid_alg_expr" => un!(UnAlgOp::Log),
            "mid_alg_expr: MINUS mid_alg_expr" => un!(UnAlgOp::UMinus),
            "mid_alg_expr: mid_alg_expr MULT mid_alg_expr" => bin!(BinAlgOp::Mult),
            "mid_alg_expr: mid_alg_expr PLUS mid_alg_expr" => bin!(BinAlgOp::Sum),
            "mid_alg_expr: mid_alg_expr DIV mid_alg_expr" => bin!(BinAlgOp::Div),
            "mid_alg_expr: mid_alg_expr MINUS mid_alg_expr" => bin!(BinAlgOp::Minus),
            "mid_alg_expr: mid_alg_expr POW mid_alg_expr" => bin!(BinAlgOp::Pow),
            "mid_alg_expr: mid_alg_expr MODULO mid_alg_expr" => bin!(BinAlgOp::Modulo),
            "alg_expr: bool_expr THEN alg_expr ELSE small_alg_expr" => {
                let i = env.take(1).bool_e()?;
                let th = env.take(3).alg()?;
                let el = env.take(5).alg()?;
                V::Alg(Box::new((AlgExpr::If(bx(i), bx(th), bx(el)), add_pos(env))))
            }

            "birate: AT rate" => {
                let (k2, k1) = rate(env.take(2))?;
                V::Birate(Box::new((k2, k1, None, None)))
            }
            "birate: AT rate COMMA rate" => {
                let (k2, k1) = rate(env.take(2))?;
                let (kb, kb1) = rate(env.take(4))?;
                V::Birate(Box::new((k2, k1, Some(kb), kb1)))
            }
            "birate: error" => return syntax("rule rate expected", add_pos(env)),

            "rate: alg_expr OP_CUR alg_with_radius CL_CUR" | "rate: alg_expr OP_PAR alg_with_radius CL_PAR" => {
                V::Rate(Box::new((env.take(1).alg()?, Some(env.take(3).radius()?))))
            }
            "rate: alg_expr" => V::Rate(Box::new((env.take(1).alg()?, None))),
            "rate: OP_CUR alg_with_radius CL_CUR" => V::Rate(Box::new((zero(), Some(env.take(2).radius()?)))),
            "rate: alg_expr OP_CUR CL_CUR" => V::Rate(Box::new((env.take(1).alg()?, Some((zero(), None))))),
            "rate:" => return syntax("missing rule rate", add_pos(env)),

            "alg_with_radius: alg_expr" => V::Radius(Box::new((env.take(1).alg()?, None))),
            "alg_with_radius: alg_expr TYPE alg_expr" => V::Radius(Box::new((env.take(1).alg()?, Some(env.take(3).alg()?)))),

            "pattern: OP_PAR pattern CL_PAR" => env.take(2),
            "pattern: agent_expression COMMA pattern" => {
                let a = env.take(1).agent()?;
                V::RevAgents(rcons(a, env.take(3).agents_rev()?))
            }
            "pattern: agent_expression" => V::Agents(vec![env.take(1).agent()?]),

            "non_empty_mixture: ID OP_PAR interface_expression CL_PAR" => {
                let n = (s!(1), rhs_pos(env, 1));
                V::Mix(vec![vec![ParametricAgent::Present(n, env.take(3).iface()?, AgentMod::NoMod)]])
            }
            "non_empty_mixture: ID OP_PAR interface_expression CL_PAR COMMA pattern" => {
                let n = (s!(1), rhs_pos(env, 1));
                let a = ParametricAgent::Present(n, env.take(3).iface()?, AgentMod::NoMod);
                let mut l = rcons(a, env.take(6).agents_rev()?);
                l.reverse();
                V::Mix(vec![l])
            }

            "mod_agent:" => V::AgMod(AgentMod::NoMod),
            "mod_agent: PLUS" => V::AgMod(AgentMod::Create),
            "mod_agent: MINUS" => V::AgMod(AgentMod::Erase),

            "agent_expression_sig: ID OP_PAR interface_expression_sig CL_PAR" => {
                let n = (s!(1), rhs_pos(env, 1));
                V::AgentSig(Box::new(ParametricAgent::Present(n, env.take(3).iface_sig()?, AgentMod::NoMod)))
            }
            "agent_expression_sig: ID error" => {
                let n = s!(1);
                return syntax(format!("Malformed agent '{n}'"), add_pos(env));
            }
            "agent_expression: mod_agent ID OP_PAR interface_expression CL_PAR" => {
                let n = (s!(2), rhs_pos(env, 2));
                let i = env.take(4).iface()?;
                V::Agent(Box::new(ParametricAgent::Present(n, i, env.take(1).ag_mod()?)))
            }
            "agent_expression: mod_agent ID error" => {
                let n = s!(2);
                return syntax(format!("Malformed agent '{n}'"), add_pos(env));
            }

            "interface_expression_sig:" => V::IfaceSig(vec![]),
            "interface_expression_sig: port_expression_sig COMMA interface_expression_sig" => {
                let p = env.take(1).site_sig()?;
                let mut l = env.take(3).iface_sig_rev()?;
                l.push(p);
                V::RevIfaceSig(l)
            }
            "interface_expression_sig: port_expression_sig" => V::IfaceSig(vec![env.take(1).site_sig()?]),
            "interface_expression:" => V::Iface(vec![]),
            "interface_expression: port_expression COMMA interface_expression" => {
                let p = env.take(1).site()?;
                let mut l = env.take(3).iface_rev()?;
                l.push(p);
                V::RevIface(l)
            }
            "interface_expression: port_expression" => V::Iface(vec![env.take(1).site()?]),

            "counter_test: TYPE INT" => {
                let i = env.take(2).int()?;
                V::CTestO(Box::new(Some((CounterTest::Ceq(i), rhs_pos(env, 2)))))
            }
            "counter_test: TYPE GREATER INT" => {
                let i = env.take(3).int()?;
                V::CTestO(Box::new(Some((CounterTest::Cgte(i), rhs_pos(env, 3)))))
            }
            "counter_test: TYPE SMALLER INT" => {
                let i = env.take(3).int()?;
                V::CTestO(Box::new(Some((CounterTest::Clte(i), rhs_pos(env, 3)))))
            }
            "counter_test: TYPE ID" => {
                let i = s!(2);
                V::CTestO(Box::new(Some((CounterTest::Cvar(i), rhs_pos(env, 2)))))
            }

            "port_expression: ID internal_state link_state_mod" | "port_expression_sig: ID internal_state link_state_mod" => {
                let n = (s!(1), rhs_pos(env, 1));
                let p = port(n, env.take(2).istates()?, None, vec![], env.take(3).link_mod()?);
                wrap(key, p)
            }
            "port_expression: ID internal_state link_state link_state_mod"
            | "port_expression_sig: ID internal_state link_state link_state_mod" => {
                let n = (s!(1), rhs_pos(env, 1));
                let p = port(n, env.take(2).istates()?, None, env.take(3).links()?, env.take(4).link_mod()?);
                wrap(key, p)
            }
            "port_expression: ID internal_state DIV KAPPA_MRK link_state_mod"
            | "port_expression_sig: ID internal_state DIV KAPPA_MRK link_state_mod" => {
                let n = (s!(1), rhs_pos(env, 1));
                let m = (s!(4), rhs_pos(env, 4));
                let p = port(n, env.take(2).istates()?, Some(m), vec![], env.take(5).link_mod()?);
                wrap(key, p)
            }
            "port_expression: ID internal_state DIV KAPPA_MRK link_state link_state_mod"
            | "port_expression_sig: ID internal_state DIV KAPPA_MRK link_state link_state_mod" => {
                let n = (s!(1), rhs_pos(env, 1));
                let m = (s!(4), rhs_pos(env, 4));
                let p = port(n, env.take(2).istates()?, Some(m), env.take(5).links()?, env.take(6).link_mod()?);
                wrap(key, p)
            }
            "port_expression: ID PLUS EQUAL INT" => {
                let n = (s!(1), rhs_pos(env, 1));
                let d = (env.take(4).int()?, rhs_pos(env, 4));
                counter(n, None, d)
            }
            "port_expression: ID PLUS EQUAL MINUS INT" => {
                let n = (s!(1), rhs_pos(env, 1));
                let d = (env.take(5).int()?.wrapping_neg(), rhs_pos(env, 5));
                counter(n, None, d)
            }
            "port_expression: ID counter_test PLUS EQUAL INT" => {
                let n = (s!(1), rhs_pos(env, 1));
                let d = (env.take(5).int()?, rhs_pos(env, 5));
                counter(n, env.take(2).ctest_o()?, d)
            }
            "port_expression: ID counter_test PLUS EQUAL MINUS INT" => {
                let n = (s!(1), rhs_pos(env, 1));
                let d = (env.take(6).int()?.wrapping_neg(), rhs_pos(env, 6));
                counter(n, env.take(2).ctest_o()?, d)
            }
            "port_expression: ID counter_test" => {
                let n = (s!(1), rhs_pos(env, 1));
                counter(n, env.take(2).ctest_o()?, (0, Loc::dummy()))
            }
            "port_expression_sig: ID PLUS EQUAL INT" => {
                let n = (s!(1), rhs_pos(env, 1));
                let i = env.take(4).int()?;
                let max = Some((Some(i), rhs_pos(env, 4)));
                counter_sig(n, None, max, i)
            }
            "port_expression_sig: ID PLUS EQUAL MINUS INT" => {
                let n = (s!(1), rhs_pos(env, 1));
                let i = env.take(5).int()?.wrapping_neg();
                let max = Some((Some(i), rhs_pos(env, 5)));
                counter_sig(n, None, max, i)
            }
            "port_expression_sig: ID counter_test PLUS EQUAL INT"
            | "port_expression_sig: ID counter_test PLUS EQUAL MINUS INT"
            | "port_expression_sig: ID counter_test" => {
                let min = match env.take(2).ctest_o()? {
                    Some((CounterTest::Ceq(i), _)) => i,
                    _ => return syntax("Issue counters in signature", add_pos(env)),
                };
                let n = (s!(1), rhs_pos(env, 1));
                let min_l = Some((Some(min), rhs_pos(env, 2)));
                let max = if key.ends_with("MINUS INT") {
                    Some((Some(env.take(6).int()?.wrapping_neg()), rhs_pos(env, 6)))
                } else if key.ends_with("INT") {
                    Some((Some(env.take(5).int()?), rhs_pos(env, 5)))
                } else {
                    None
                };
                counter_sig(n, min_l, max, min)
            }

            "internal_state:" => V::IStates(vec![]),
            "internal_state: KAPPA_MRK internal_state" => {
                let m = (Some(s!(1)), rhs_pos(env, 1));
                V::IStates(cons(m, env.take(2).istates()?))
            }
            "internal_state: error" => return syntax("Issue after internal state", add_pos(env)),

            "link_state_mod:" => V::LinkMod(None),
            "link_state_mod: DIV KAPPA_LNK DOT" => V::LinkMod(Some(None)),
            "link_state_mod: DIV KAPPA_LNK INT" => {
                let i = env.take(3).int()?;
                V::LinkMod(Some(Some((i, rhs_pos(env, 3)))))
            }
            "link_state_mod: DIV error" => return syntax("Incorrect link modification", add_pos(env)),

            "a_link_state: KAPPA_LNK DOT" => V::Link(Box::new((Link::LnkFree, rhs_pos(env, 2)))),
            "a_link_state: KAPPA_LNK INT" => {
                let i = env.take(2).int()?;
                V::Link(Box::new((Link::LnkValue(i, ()), rhs_pos(env, 2))))
            }
            "a_link_state: KAPPA_LNK KAPPA_SEMI" => V::Link(Box::new((Link::LnkSome, rhs_pos(env, 2)))),
            "a_link_state: KAPPA_LNK ID DOT ID" => {
                let p = (s!(2), rhs_pos(env, 2));
                let a = (s!(4), rhs_pos(env, 4));
                V::Link(Box::new((Link::LnkType(Box::new(p), Box::new(a)), add_pos(env))))
            }
            "a_link_state: KAPPA_WLD" => V::Link(Box::new((Link::LnkAny, add_pos(env)))),
            "a_link_state: KAPPA_LNK error" => return syntax("Invalid link state", add_pos(env)),
            "link_state: a_link_state link_state" => {
                let l = env.take(1).link()?;
                V::Links(cons(l, env.take(2).links()?))
            }
            "link_state: a_link_state" => V::Links(vec![env.take(1).link()?]),

            "interactive_command: RUN NEWLINE" => V::Cmd(Box::new(Command::Run((BoolExpr::False, Loc::dummy())))),
            "interactive_command: RUN bool_expr NEWLINE" => V::Cmd(Box::new(Command::Run(env.take(2).bool_e()?))),
            "interactive_command: effect_list NEWLINE" => V::Cmd(Box::new(Command::Modify(env.take(1).effects()?))),
            "interactive_command: EOF" => V::Cmd(Box::new(Command::Quit)),
            "interactive_command: error" => return syntax("Unrecognized command", add_pos(env)),

            other => return Err(Raised::Bug(format!("parser3: no action for rule `{other}`"))),
        })
    }
}

fn wrap(key: &str, p: crate::ast::Port) -> V {
    if key.starts_with("port_expression_sig") {
        V::SiteSig(Box::new(Site::Port(p)))
    } else {
        V::Site(Box::new(Site::Port(p)))
    }
}

fn counter(
    counter_name: kappa_ds::loc::Annoted<String>,
    counter_test: Option<kappa_ds::loc::Annoted<CounterTest>>,
    counter_delta: kappa_ds::loc::Annoted<i64>,
) -> V {
    V::Site(Box::new(Site::Counter(Box::new(Counter { counter_name, counter_test, counter_delta }))))
}

fn counter_sig(
    counter_sig_name: kappa_ds::loc::Annoted<String>,
    counter_sig_min: Option<kappa_ds::loc::Annoted<Option<i64>>>,
    counter_sig_max: Option<kappa_ds::loc::Annoted<Option<i64>>>,
    counter_sig_default: i64,
) -> V {
    V::SiteSig(Box::new(Site::Counter(Box::new(CounterSig {
        counter_sig_name,
        counter_sig_min,
        counter_sig_max,
        counter_sig_visible: Origin::FromOriginalAst,
        counter_sig_default,
    }))))
}

fn rule_expr(v: V) -> R<(Option<kappa_terms::lkappa::Guard<String>>, kappa_ds::loc::Annoted<Rule>)> {
    match v {
        V::Rule(bx) => { let (g, r) = *bx; Ok((g, r)) }
        o => bug("Rule", &o),
    }
}

fn rate(v: V) -> R<(A, Option<crate::ast::RateUn>)> {
    match v {
        V::Rate(bx) => { let (a, b) = *bx; Ok((a, b)) }
        o => bug("Rate", &o),
    }
}

impl Grammar for Parser3 {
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
            Token::Id(s) | Token::Label(s) | Token::String(s) | Token::KappaMrk(s) => V::Str(s),
            _ => V::Unit,
        }
    }
    fn lex(&mut self, lb: &mut LexBuf) -> Result<Token, LexError> {
        crate::lexer3::token(lb)
    }
    fn action(&mut self, rule: usize, env: &mut Env<V>) -> Act<V, Raised> {
        let Some(key) = rule_key(rule) else {
            return Act::Raise(Raised::Bug(format!("parser3: rule {rule} out of range")));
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
