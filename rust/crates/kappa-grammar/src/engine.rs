//! Port of OCaml's LALR table interpreter: `caml_parse_engine`
//! (runtime/parsing.c, OCaml 4.14) and `Parsing.yyparse` plus the position
//! functions of stdlib/parsing.ml.
//!
//! With the tables extracted from ocamlyacc's output (`tables4.rs`,
//! `tables3.rs`), shifts, reductions, conflict resolutions and the `error`
//! token recovery are identical to OCaml by construction. Each grammar only
//! supplies its semantic actions (by rule number).

use crate::lexbuf::{LexBuf, LexError};
use kappa_ds::loc::Pos;

/// `Parsing.parse_tables` (the arrays only).
pub struct Tables {
    pub lhs: &'static [i16],
    pub len: &'static [i16],
    pub defred: &'static [i16],
    pub dgoto: &'static [i16],
    pub sindex: &'static [i16],
    pub rindex: &'static [i16],
    pub gindex: &'static [i16],
    pub table: &'static [i16],
    pub check: &'static [i16],
    pub tablesize: i64,
    pub transl_const: &'static [i16],
    pub transl_block: &'static [i16],
    pub rules: &'static [(&'static str, &'static [&'static str])],
}

const ERRCODE: i64 = 256;

/// One step of `Parsing.set_trace true` output, in OCaml's vocabulary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TraceEvent {
    ReadToken { state: i64, token: &'static str },
    Shift { state: i64, to: i64 },
    Reduce { state: i64, rule: i64 },
    Recovering { state: i64 },
    Discarding { state: i64 },
    NoMoreStates,
    DiscardToken,
}

impl TraceEvent {
    /// The line OCaml prints (token payloads omitted).
    pub fn ocaml_line(&self) -> String {
        match self {
            TraceEvent::ReadToken { state, token } => format!("State {state}: read token {token}"),
            TraceEvent::Shift { state, to } => format!("State {state}: shift to state {to}"),
            TraceEvent::Reduce { state, rule } => format!("State {state}: reduce by rule {rule}"),
            TraceEvent::Recovering { state } => format!("Recovering in state {state}"),
            TraceEvent::Discarding { state } => format!("Discarding state {state}"),
            TraceEvent::NoMoreStates => "No more states to discard".into(),
            TraceEvent::DiscardToken => "Discarding last token read".into(),
        }
    }
}

/// Why a parse stopped.
#[derive(Debug, Clone, PartialEq)]
pub enum ParseFailure<E> {
    /// `Parsing.Parse_error` escaped (no state could shift `error`).
    ParseError,
    /// the lexer raised
    Lex(LexError),
    /// a semantic action raised (e.g. `ExceptionDefn.Syntax_Error`)
    Action(E),
    /// OCaml would loop forever (e.g. discarding EOF over and over)
    Diverges,
}

/// What a semantic action returns.
pub enum Act<V, E> {
    Value(V),
    /// `raise (Parsing.YYexit v)` (entry rules)
    Exit(V),
    /// `raise Parsing.Parse_error` from an action: error recovery
    ParseError,
    /// any other exception: aborts the parse
    Raise(E),
}

/// The parser environment visible to semantic actions (`Parsing.env`).
pub struct Env<V> {
    s_stack: Vec<i64>,
    v_stack: Vec<V>,
    symb_start_stack: Vec<Pos>,
    symb_end_stack: Vec<Pos>,
    asp: usize,
    rule_len: usize,
    /// set when an action read a position above the stack top (e.g.
    /// `rhs_pos 3` in a 1-symbol rule): OCaml then returns whatever an
    /// earlier parse of the same process left there
    pub stale_read: bool,
}

impl<V: Default + Clone> Default for Env<V> {
    fn default() -> Self {
        Env::new()
    }
}

impl<V: Default + Clone> Env<V> {
    /// A fresh `Parsing.env` (OCaml allocates its stacks once per process:
    /// to reproduce reads past the stack top, reuse one `Env` across parses
    /// with [`yyparse_env`]).
    pub fn new() -> Env<V> {
        Env {
            s_stack: vec![0],
            v_stack: vec![V::default()],
            symb_start_stack: vec![Pos::dummy()],
            symb_end_stack: vec![Pos::dummy()],
            asp: 0,
            rule_len: 0,
            stale_read: false,
        }
    }
}

impl<V: Default> Env<V> {
    /// Position stack entry `i`; entries never written read as OCaml's
    /// initial `dummy_pos`.
    fn stack_pos(st: &[Pos], i: usize) -> Pos {
        st.get(i).cloned().unwrap_or_else(Pos::dummy)
    }
    /// `$i` (1-based), moved out of the stack: values above the new stack
    /// pointer are dead after a reduction, so taking them is safe.
    pub fn take(&mut self, i: usize) -> V {
        let idx = self.asp + i - self.rule_len;
        std::mem::take(&mut self.v_stack[idx])
    }

    /// `Parsing.symbol_start_pos ()`: start of the first RHS symbol whose
    /// start and end differ (so empty symbols are skipped), else the end of
    /// the rule.
    pub fn symbol_start_pos(&self) -> Pos {
        let mut i = self.rule_len;
        while i > 0 {
            let st = &self.symb_start_stack[self.asp + 1 - i];
            let en = &self.symb_end_stack[self.asp + 1 - i];
            if st != en {
                return st.clone();
            }
            i -= 1;
        }
        self.symb_end_stack[self.asp].clone()
    }

    pub fn symbol_end_pos(&self) -> Pos {
        self.symb_end_stack[self.asp].clone()
    }

    pub fn rhs_start_pos(&mut self, n: usize) -> Pos {
        let i = self.asp + n - self.rule_len;
        self.stale_read |= i > self.asp;
        Self::stack_pos(&self.symb_start_stack, i)
    }

    pub fn rhs_end_pos(&mut self, n: usize) -> Pos {
        let i = self.asp + n - self.rule_len;
        self.stale_read |= i > self.asp;
        Self::stack_pos(&self.symb_end_stack, i)
    }
}

fn short(t: &[i16], i: i64) -> i64 {
    t.get(i as usize).map_or(0, |&x| i64::from(x))
}

/// What the grammar supplies to the engine.
pub trait Grammar {
    type Token;
    type Value: Default + Clone;
    type Error;
    fn tables(&self) -> &'static Tables;
    /// OCaml constructor numbering of a token: `Ok(const index)` / `Err(block tag)`.
    fn token_repr(&self, t: &Self::Token) -> Result<usize, usize>;
    fn token_name(&self, t: &Self::Token) -> &'static str;
    /// The argument of a non-constant token (`Field(arg, 0)`), or the value
    /// stored for constant tokens (`Val_long(0)`).
    fn token_value(&self, t: Self::Token) -> Self::Value;
    fn lex(&mut self, lb: &mut LexBuf) -> Result<Self::Token, LexError>;
    fn action(&mut self, rule: usize, env: &mut Env<Self::Value>) -> Act<Self::Value, Self::Error>;
}

/// `Parsing.yyparse tables start lexer lexbuf`, `start` being the entry
/// number (1 for the first `%start`). `trace`, if given, records what
/// `Parsing.set_trace true` would print.
pub fn yyparse<G: Grammar>(
    g: &mut G,
    start: i64,
    lb: &mut LexBuf,
    trace: Option<&mut Vec<TraceEvent>>,
) -> Result<G::Value, ParseFailure<G::Error>> {
    yyparse_env(g, start, lb, trace, &mut Env::new())
}

/// [`yyparse`] on a given parser environment, kept between parses like
/// OCaml's global `Parsing.env`.
pub fn yyparse_env<G: Grammar>(
    g: &mut G,
    start: i64,
    lb: &mut LexBuf,
    mut trace: Option<&mut Vec<TraceEvent>>,
    env: &mut Env<G::Value>,
) -> Result<G::Value, ParseFailure<G::Error>> {
    let t = g.tables();
    let stackbase: usize = 1; // env.sp + 1 with env.sp = 0
    let mut curr_char: i64 = start;
    let mut lval: G::Value = G::Value::default();
    let mut symb_start = lb.curr_p.clone();
    let mut symb_end = lb.curr_p.clone();
    let mut state: i64 = 0;
    let mut sp: usize = 0;
    let mut errflag = 0;
    let mut n2: i64 = 0;
    let mut eof_discards = 0usize;
    let mut tr = |e: TraceEvent| {
        if let Some(v) = trace.as_deref_mut() {
            v.push(e);
        }
    };

    #[derive(Clone, Copy)]
    enum L {
        Loop,
        TestShift,
        Recover,
        Shift,
        ShiftRecover,
        Reduce(i64),
    }
    let mut at = L::Loop;
    loop {
        match at {
            L::Loop => {
                let n = short(t.defred, state);
                if n != 0 {
                    at = L::Reduce(n);
                } else if curr_char >= 0 {
                    at = L::TestShift;
                } else {
                    // READ_TOKEN / TOKEN_READ
                    let tok = g.lex(lb).map_err(ParseFailure::Lex)?;
                    symb_start = lb.start_p.clone();
                    symb_end = lb.curr_p.clone();
                    tr(TraceEvent::ReadToken { state, token: g.token_name(&tok) });
                    curr_char = match g.token_repr(&tok) {
                        Ok(i) => short(t.transl_const, i as i64),
                        Err(tag) => short(t.transl_block, tag as i64),
                    };
                    lval = g.token_value(tok);
                    at = L::TestShift;
                }
            }
            L::TestShift => {
                let n1 = short(t.sindex, state);
                n2 = n1 + curr_char;
                if n1 != 0 && n2 >= 0 && n2 <= t.tablesize && short(t.check, n2) == curr_char {
                    at = L::Shift;
                    continue;
                }
                let n1 = short(t.rindex, state);
                n2 = n1 + curr_char;
                if n1 != 0 && n2 >= 0 && n2 <= t.tablesize && short(t.check, n2) == curr_char {
                    at = L::Reduce(short(t.table, n2));
                    continue;
                }
                // CALL_ERROR_FUNCTION (Parsing.parse_error does nothing), then ERROR_DETECTED
                at = L::Recover;
            }
            L::Recover => {
                if errflag < 3 {
                    errflag = 3;
                    loop {
                        let state1 = env.s_stack[sp];
                        let n1 = short(t.sindex, state1);
                        n2 = n1 + ERRCODE;
                        if n1 != 0 && n2 >= 0 && n2 <= t.tablesize && short(t.check, n2) == ERRCODE {
                            tr(TraceEvent::Recovering { state: state1 });
                            break;
                        }
                        tr(TraceEvent::Discarding { state: state1 });
                        if sp <= stackbase {
                            tr(TraceEvent::NoMoreStates);
                            return Err(ParseFailure::ParseError);
                        }
                        sp -= 1;
                    }
                    at = L::ShiftRecover;
                } else {
                    if curr_char == 0 {
                        return Err(ParseFailure::ParseError);
                    }
                    tr(TraceEvent::DiscardToken);
                    if lb.at_eof() {
                        eof_discards += 1;
                        if eof_discards > 3 {
                            // the lexer keeps returning EOF: OCaml spins forever
                            return Err(ParseFailure::Diverges);
                        }
                    }
                    curr_char = -1;
                    at = L::Loop;
                }
            }
            L::Shift | L::ShiftRecover => {
                if let L::Shift = at {
                    curr_char = -1;
                    if errflag > 0 {
                        errflag -= 1;
                    }
                }
                let to = short(t.table, n2);
                tr(TraceEvent::Shift { state, to });
                state = to;
                sp += 1;
                // push
                if env.s_stack.len() <= sp {
                    env.s_stack.resize(sp + 1, 0);
                    env.v_stack.resize(sp + 1, G::Value::default());
                    env.symb_start_stack.resize(sp + 1, Pos::dummy());
                    env.symb_end_stack.resize(sp + 1, Pos::dummy());
                }
                env.s_stack[sp] = state;
                env.v_stack[sp] = lval.clone();
                env.symb_start_stack[sp] = symb_start.clone();
                env.symb_end_stack[sp] = symb_end.clone();
                at = L::Loop;
            }
            L::Reduce(n) => {
                tr(TraceEvent::Reduce { state, rule: n });
                let m = short(t.len, n) as usize;
                env.asp = sp;
                env.rule_len = m;
                sp = sp + 1 - m;
                let lhs = short(t.lhs, n);
                let state1 = env.s_stack[sp - 1];
                let n1 = short(t.gindex, lhs);
                let n2b = n1 + state1;
                state = if n1 != 0 && n2b >= 0 && n2b <= t.tablesize && short(t.check, n2b) == state1 {
                    short(t.table, n2b)
                } else {
                    short(t.dgoto, lhs)
                };
                if env.s_stack.len() <= sp {
                    env.s_stack.resize(sp + 1, 0);
                    env.v_stack.resize(sp + 1, G::Value::default());
                    env.symb_start_stack.resize(sp + 1, Pos::dummy());
                    env.symb_end_stack.resize(sp + 1, Pos::dummy());
                }
                match g.action(n as usize, env) {
                    Act::Value(v) => {
                        // SEMANTIC_ACTION_COMPUTED
                        env.s_stack[sp] = state;
                        env.v_stack[sp] = v;
                        let asp = env.asp;
                        env.symb_end_stack[sp] = env.symb_end_stack[asp].clone();
                        if sp > asp {
                            // epsilon production: start = end
                            env.symb_start_stack[sp] = env.symb_end_stack[asp].clone();
                        }
                        at = L::Loop;
                    }
                    Act::Exit(v) => return Ok(v),
                    Act::ParseError => at = L::Recover,
                    Act::Raise(e) => return Err(ParseFailure::Action(e)),
                }
            }
        }
    }
}
