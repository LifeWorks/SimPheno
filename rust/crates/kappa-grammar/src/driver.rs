//! `Klexer4.compile` / `KappaLexer.compile` without the logging and the
//! `exit 3`: parse a list of files (in order) into one `compil`, or report
//! the syntax errors.

use crate::ast::{compil_to_json_string, empty_compil, ParsingCompil};
use crate::cst::append_to_ast_compil;
use crate::engine::{yyparse_env, Env, ParseFailure};
use crate::lexbuf::{LexBuf, LexError};
use crate::parser4::{Parser4, Raised, MODEL, V};
use kappa_ds::loc::Loc;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Syntax {
    V3,
    V4,
}

/// The outcome of parsing, mirroring what can come out of OCaml.
#[derive(Debug)]
pub enum ParseOutcome {
    /// `Ast.compil_to_json` of the result
    Ok(String),
    /// the `ExceptionDefn.Syntax_Error`s (all of them for syntax 4, where
    /// the parser restarts after each; the first one for syntax 3)
    Errors(Vec<(Vec<u8>, Loc)>),
    /// `ExceptionDefn.Internal_Error`
    InternalError(Vec<u8>, Loc),
    /// another exception escaped OCaml (its text, e.g. `int_of_string`)
    Escaped(String),
    /// OCaml would never terminate
    Diverges,
}

/// Parse `files` in order into one compil.
pub fn parse_files(syntax: Syntax, files: &[String]) -> ParseOutcome {
    parse_files_with_stale(syntax, files).0
}

/// [`parse_files`], also telling whether an action read parser stack
/// entries above the stack top (the result then depends on what earlier
/// parses of the OCaml process left there; here: a fresh process).
pub fn parse_files_with_stale(syntax: Syntax, files: &[String]) -> (ParseOutcome, bool) {
    match parse_files_compil_with_stale(syntax, files) {
        (Ok(compil), stale) => (ParseOutcome::Ok(compil_to_json_string(&compil)), stale),
        (Err(o), stale) => (o, stale),
    }
}

/// [`parse_files`] returning the parsed compil itself (input of
/// `lkappa_compiler::compil_of_ast`); `Err` is any other outcome.
pub fn parse_files_compil(syntax: Syntax, files: &[String]) -> Result<ParsingCompil, ParseOutcome> {
    parse_files_compil_with_stale(syntax, files).0
}

fn parse_files_compil_with_stale(syntax: Syntax, files: &[String]) -> (Result<ParsingCompil, ParseOutcome>, bool) {
    parse_with(syntax, files, |f| std::fs::read(ocaml_compat::ostr::path(f)).map_err(|e| format!("Sys_error {f}: {e}")))
}

/// [`parse_files_compil`] on in-memory sources `(file name, contents)`.
pub fn parse_sources_compil(syntax: Syntax, sources: &[(String, Vec<u8>)]) -> Result<ParsingCompil, ParseOutcome> {
    let names: Vec<String> = sources.iter().map(|(n, _)| n.clone()).collect();
    parse_with(syntax, &names, |f| {
        sources.iter().find(|(n, _)| n == f).map(|(_, s)| s.clone()).ok_or_else(|| format!("Sys_error {f}"))
    })
    .0
}

/// `List.fold_left (Klexer4.compile Format.std_formatter) Ast.empty_compil
/// files` (or `KappaLexer.compile`) with its logging: `log` receives the
/// `Parsing f...` / `done` lines (in order, without newline), `read` opens
/// a file (`Err` is the text of the escaping exception, e.g. `Sys_error`).
pub fn parse_files_logged(
    syntax: Syntax,
    files: &[String],
    mut read: impl FnMut(&str) -> Result<Vec<u8>, String>,
    log: &mut dyn FnMut(&str),
) -> Result<ParsingCompil, ParseOutcome> {
    let mut env4: Env<V> = Env::new();
    let mut env3 = Env::new();
    let mut compil = empty_compil();
    for f in files {
        let src = read(f).map_err(ParseOutcome::Escaped)?;
        let mut lb = LexBuf::new(f, src);
        compil.filenames.insert(0, f.clone());
        log(&format!("Parsing {f}..."));
        let r = match syntax {
            Syntax::V4 => model4(&mut lb, &mut env4, compil),
            Syntax::V3 => crate::parser3::start_rule(&mut lb, &mut env3, compil),
        };
        match r {
            Ok(c) => {
                log("done");
                compil = c
            }
            Err(o) => {
                // syntax 4 collects its errors and says "done" first
                if syntax == Syntax::V4 && matches!(o, ParseOutcome::Errors(_)) {
                    log("done");
                }
                return Err(o);
            }
        }
    }
    Ok(compil)
}

fn parse_with(
    syntax: Syntax,
    files: &[String],
    read: impl Fn(&str) -> Result<Vec<u8>, String>,
) -> (Result<ParsingCompil, ParseOutcome>, bool) {
    let mut env4: Env<V> = Env::new();
    let mut env3 = Env::new();
    let mut compil = empty_compil();
    for f in files {
        let src = match read(f) {
            Ok(s) => s,
            Err(e) => return (Err(ParseOutcome::Escaped(e)), false),
        };
        let mut lb = LexBuf::new(f, src);
        compil.filenames.insert(0, f.clone());
        let r = match syntax {
            Syntax::V4 => model4(&mut lb, &mut env4, compil),
            Syntax::V3 => crate::parser3::start_rule(&mut lb, &mut env3, compil),
        };
        match r {
            Ok(c) => compil = c,
            Err(o) => return (Err(o), env4.stale_read || env3.stale_read),
        }
    }
    (Ok(compil), env4.stale_read || env3.stale_read)
}

/// Map a parse failure that is not a syntax error.
pub(crate) fn other_failure<E: std::fmt::Debug>(f: ParseFailure<E>) -> ParseOutcome {
    match f {
        ParseFailure::ParseError => ParseOutcome::Escaped("Parse_error".into()),
        ParseFailure::Lex(LexError::Failure(m)) => ParseOutcome::Escaped(m),
        ParseFailure::Diverges => ParseOutcome::Diverges,
        other => ParseOutcome::Escaped(format!("BUG {other:?}")),
    }
}

/// `Klexer4.model` (restart after each syntax error, skipping the rest of
/// the line) then `Cst.append_to_ast_compil`.
fn model4(lb: &mut LexBuf, env: &mut Env<V>, compil: ParsingCompil) -> Result<ParsingCompil, ParseOutcome> {
    let mut p = Parser4::default();
    let mut errs = Vec::new();
    // syntax errors raised at the end of the input: a second one means that
    // the recovery can make no progress, so the parse stops with the errors
    // collected (no such input is known: a fresh parse at the end of the
    // input accepts; OCaml's `Klexer4.model` would collect errors for ever)
    let mut errs_at_eof = 0;
    loop {
        match yyparse_env(&mut p, MODEL, lb, None, env) {
            Ok(V::Model(n, instrs)) => {
                if !errs.is_empty() {
                    return Err(ParseOutcome::Errors(errs));
                }
                return Ok(append_to_ast_compil(n, instrs, compil));
            }
            Ok(other) => return Err(ParseOutcome::Escaped(format!("BUG model value {other:?}"))),
            Err(ParseFailure::Action(Raised::Syntax(m, l)) | ParseFailure::Lex(LexError::Syntax(m, l))) => {
                errs.push((m, l));
                if lb.at_eof() {
                    errs_at_eof += 1;
                    if errs_at_eof > 1 {
                        return Err(ParseOutcome::Errors(errs));
                    }
                }
                if let Err(e) = crate::lexer4::recovery(lb) {
                    return Err(other_failure::<Raised>(ParseFailure::Lex(e)));
                }
            }
            Err(ParseFailure::Action(Raised::Internal(m, l))) => return Err(ParseOutcome::InternalError(m, l)),
            Err(f) => return Err(other_failure(f)),
        }
    }
}

thread_local! {
    /// OCaml's global `Parsing.env` as seen by the parses of interactive
    /// commands and standalone expressions (`Kparser4.interactive_command`,
    /// `standalone_bool_expr`, `standalone_effect_list`, and their syntax-3
    /// counterparts), which a process performs one after the other.
    static ENTRY_ENV: std::cell::RefCell<Env<V>> = std::cell::RefCell::new(Env::new());
}

/// Parse `text` (`Lexing.from_string`, file name `""`) from the entry
/// point `entry` (2: `interactive_command`, 3: `standalone_effect_list`,
/// 4: `standalone_bool_expr`) of the given syntax. A syntax error is
/// `ParseOutcome::Errors` with one element.
fn parse_entry(syntax: Syntax, entry: i64, text: &[u8]) -> Result<V, ParseOutcome> {
    let mut lb = LexBuf::new("", text.to_vec());
    ENTRY_ENV.with(|env| {
        let env = &mut *env.borrow_mut();
        let r = match syntax {
            Syntax::V4 => yyparse_env(&mut Parser4::default(), entry, &mut lb, None, env),
            Syntax::V3 => yyparse_env(&mut crate::parser3::Parser3, entry, &mut lb, None, env),
        };
        match r {
            Ok(v) => Ok(v),
            Err(ParseFailure::Action(Raised::Syntax(m, l)) | ParseFailure::Lex(LexError::Syntax(m, l))) => {
                Err(ParseOutcome::Errors(vec![(m, l)]))
            }
            Err(ParseFailure::Action(Raised::Internal(m, l))) => Err(ParseOutcome::InternalError(m, l)),
            Err(f) => Err(other_failure(f)),
        }
    })
}

/// `Kparser4.interactive_command Klexer4.token (Lexing.from_string text)`
/// (or `KappaParser.interactive_command KappaLexer.token` for syntax 3).
pub fn interactive_command(syntax: Syntax, text: &[u8]) -> Result<crate::ast::ParsingCommand, ParseOutcome> {
    match parse_entry(syntax, crate::parser4::INTERACTIVE_COMMAND, text)? {
        V::Cmd(c) => Ok(*c),
        other => Err(ParseOutcome::Escaped(format!("BUG interactive_command value {other:?}"))),
    }
}

/// `Kparser4.standalone_bool_expr Klexer4.token (Lexing.from_string text)`
pub fn standalone_bool_expr(
    text: &[u8],
) -> Result<kappa_ds::loc::Annoted<kappa_terms::alg_expr::BoolExpr<crate::ast::Mixture, String>>, ParseOutcome> {
    match parse_entry(Syntax::V4, crate::parser4::STANDALONE_BOOL_EXPR, text)? {
        V::BoolE(b) => Ok(*b),
        other => Err(ParseOutcome::Escaped(format!("BUG standalone_bool_expr value {other:?}"))),
    }
}

/// `Kparser4.standalone_effect_list Klexer4.token (Lexing.from_string text)`
pub fn standalone_effect_list(text: &[u8]) -> Result<Vec<crate::ast::ParsingModif>, ParseOutcome> {
    match parse_entry(Syntax::V4, crate::parser4::STANDALONE_EFFECT_LIST, text)? {
        V::Effects(l) => Ok(l),
        other => Err(ParseOutcome::Escaped(format!("BUG standalone_effect_list value {other:?}"))),
    }
}
