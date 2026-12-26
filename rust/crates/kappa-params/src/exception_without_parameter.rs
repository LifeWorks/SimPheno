//! Port of core/parameters/exception_without_parameter.ml.
//!
//! The error log [`Errors`] (`exceptions_caught_and_uncaught`) is a
//! persistent record: every addition makes a new record and
//! `Exception.check_point` compares records physically
//! ([`Errors::ptr_eq`]). Its lists are most-recent-first, like OCaml's.
//!
//! JSON readers return `kappa_ds::json_read::JResult` (errors are the
//! `Printexc` text of the OCaml exception after `\u{1}`), and follow
//! OCaml's evaluation order (tuple components right to left).

use crate::plist::PList;
use kappa_ds::json::Json;
use kappa_ds::json_read::{assoc, cant_import, type_error, JResult, EXN};
use kappa_logging::exn::{CaughtException, Exn, UncaughtException, UnixErrorCode};
use std::rc::Rc;

pub use kappa_logging::exn;

/// The `Unix.error` constructors `JsonUtil.to_unix_label` knows
pub const UNIX_ERRORS: [&str; 68] = [
    "E2BIG", "EACCES", "EAGAIN", "EBADF", "EBUSY", "ECHILD", "EDEADLK", "EDOM", "EEXIST", "EFAULT", "EFBIG", "EINTR",
    "EINVAL", "EIO", "EISDIR", "EMFILE", "EMLINK", "ENAMETOOLONG", "ENFILE", "ENODEV", "ENOENT", "ENOEXEC", "ENOLCK",
    "ENOMEM", "ENOSPC", "ENOSYS", "ENOTDIR", "ENOTEMPTY", "ENOTTY", "ENXIO", "EPERM", "EPIPE", "ERANGE", "EROFS",
    "ESPIPE", "ESRCH", "EXDEV", "EWOULDBLOCK", "EINPROGRESS", "EALREADY", "ENOTSOCK", "EDESTADDRREQ", "EMSGSIZE",
    "EPROTOTYPE", "ENOPROTOOPT", "EPROTONOSUPPORT", "ESOCKTNOSUPPORT", "EOPNOTSUPP", "EPFNOSUPPORT", "EAFNOSUPPORT",
    "EADDRINUSE", "EADDRNOTAVAIL", "ENETDOWN", "ENETUNREACH", "ENETRESET", "ECONNABORTED", "ECONNRESET", "ENOBUFS",
    "EISCONN", "ENOTCONN", "ESHUTDOWN", "ETOOMANYREFS", "ETIMEDOUT", "ECONNREFUSED", "EHOSTDOWN", "EHOSTUNREACH",
    "ELOOP", "EOVERFLOW",
];

fn null1(k: &str) -> Json {
    Json::assoc(vec![(k, Json::Null)])
}
fn str1(k: &str, s: &str) -> Json {
    Json::assoc(vec![(k, Json::str(s))])
}

fn of_unix_label(e: &UnixErrorCode) -> Json {
    match e {
        UnixErrorCode::Named(n) => null1(n),
        UnixErrorCode::Unknown(i) => Json::assoc(vec![("EUNKNOWNERR", Json::Int(*i))]),
    }
}

/// `exn_to_json`
pub fn exn_to_json(e: &Exn) -> Json {
    match e {
        Exn::Exit => null1("Exit"),
        Exn::NotFound => null1("Not_found"),
        Exn::ArgBad(x) => str1("Arg.Bad", x),
        Exn::SysBreak => null1("Sys.Break"),
        Exn::StackEmpty => null1("Stack.Empty"),
        Exn::QueueEmpty => null1("Queue.Empty"),
        Exn::StreamError(x) => str1("Stream.Error", x),
        Exn::StreamFailure => null1("Stream.Failure"),
        Exn::ArgHelp(x) => str1("Arg.Help", x),
        Exn::ParseError => null1("Parsing.Parse_error"),
        Exn::ScanFailure(x) => str1("Scan_failure", x),
        Exn::LazyUndefined => null1("Lazy.Undefined"),
        // UnixLabels.Unix_error is Unix.Unix_error: the first case wins
        Exn::UnixError(a, b, c) => Json::assoc(vec![(
            "UnixLabels.Unix_error",
            Json::assoc(vec![("fst", of_unix_label(a)), ("snd", Json::str(b)), ("trd", Json::str(c))]),
        )]),
        Exn::Failure(x) => str1("Failure", x),
        Exn::StackOverflow => null1("Stack_overflow"),
        Exn::Caught(x) => Json::assoc(vec![("Caught", caught_exception_to_json(x))]),
        Exn::Uncaught(x) => Json::assoc(vec![("Uncaught", uncaught_exception_to_json(x))]),
        Exn::InvalidArgument(_)
        | Exn::SysError(_)
        | Exn::OutOfMemory
        | Exn::EndOfFile
        | Exn::DivisionByZero
        | Exn::TypeError(..)
        | Exn::Other(_) => null1("Unknown"),
    }
}

fn opt_str(o: &Option<String>) -> Json {
    match o {
        None => Json::Null,
        Some(s) => Json::str(s),
    }
}

/// `uncaught_exception_to_json`
pub fn uncaught_exception_to_json(u: &UncaughtException) -> Json {
    Json::assoc(vec![
        ("file_name", opt_str(&u.file_name)),
        ("message", opt_str(&u.message)),
        ("exn", exn_to_json(&u.alarm)),
    ])
}

/// `caught_exception_to_json`
pub fn caught_exception_to_json(c: &CaughtException) -> Json {
    Json::assoc(vec![
        ("uncaught_exception", uncaught_exception_to_json(&c.uncaught_exception)),
        ("calling_stack", Json::List(c.calling_stack.iter().map(Json::str).collect())),
    ])
}

/// `JsonUtil.to_string ~error_msg`
fn ju_to_string(j: &Json, msg: &str) -> JResult<String> {
    match j {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error(msg, x)),
    }
}

fn single(j: &Json) -> Option<(&str, &Json)> {
    match j {
        Json::Assoc(l) if l.len() == 1 => Some((l[0].0.as_str(), &l[0].1)),
        _ => None,
    }
}

fn to_unix_label(j: &Json) -> Option<UnixErrorCode> {
    let (k, v) = single(j)?;
    match v {
        Json::Null if UNIX_ERRORS.contains(&k) => Some(UnixErrorCode::Named(k.to_string())),
        Json::Int(i) if k == "EUNKNOWNERR" => Some(UnixErrorCode::Unknown(*i)),
        _ => None,
    }
}

/// `exn_of_json`
pub fn exn_of_json(json: &Json) -> JResult<Exn> {
    let s = |x: &Json| ju_to_string(x, &cant_import("string"));
    if let Some((k, v)) = single(json) {
        let r = match (k, v) {
            ("Exit", Json::Null) => Some(Ok(Exn::Exit)),
            ("Not_found", Json::Null) => Some(Ok(Exn::NotFound)),
            ("Arg.Bad", x) => Some(s(x).map(Exn::ArgBad)),
            ("Sys.Break", Json::Null) => Some(Ok(Exn::SysBreak)),
            ("Stack.Empty", Json::Null) => Some(Ok(Exn::StackEmpty)),
            ("Queue.Empty", Json::Null) => Some(Ok(Exn::QueueEmpty)),
            ("Stream.Error", x) => Some(s(x).map(Exn::StreamError)),
            ("Stream.Failure", Json::Null) => Some(Ok(Exn::StreamFailure)),
            ("Arg.Help", x) => Some(s(x).map(Exn::ArgHelp)),
            ("Parsing.Parse_error", Json::Null) => Some(Ok(Exn::ParseError)),
            ("Scan_failure", x) => Some(s(x).map(Exn::ScanFailure)),
            ("Lazy.Undefined", Json::Null) => Some(Ok(Exn::LazyUndefined)),
            ("UnixLabels.Unix_error" | "Unix.Unix_error", Json::Assoc(l)) if l.len() == 3 => {
                let what = if k == "UnixLabels.Unix_error" { "unix labels error" } else { "unix error" };
                let r = (|| {
                    let a = to_unix_label(assoc(l, "fst")?)?;
                    let b = s(assoc(l, "snd")?).ok()?;
                    let c = s(assoc(l, "trd")?).ok()?;
                    Some(Exn::UnixError(a, b, c))
                })();
                Some(r.ok_or_else(|| type_error(&cant_import(what), json)))
            }
            ("Failure", x) => Some(s(x).map(Exn::Failure)),
            ("Stack_overflow", Json::Null) => Some(Ok(Exn::StackOverflow)),
            ("Caught", x) => Some(caught_exception_of_json(x).map(|c| Exn::Caught(Box::new(c)))),
            ("Uncaught", x) => Some(uncaught_exception_of_json(x).map(|c| Exn::Uncaught(Box::new(c)))),
            ("Unknown", Json::Null) => Some(Ok(Exn::Failure("Unknown".into()))),
            _ => None,
        };
        if let Some(r) = r {
            return r;
        }
    }
    Err(type_error(&cant_import("exception"), json))
}

/// `JsonUtil.to_triple ~lab1 ~lab2 ~lab3` (default error message; third
/// component first, `Not_found` of a missing label caught)
fn to_triple<A, B, C>(
    json: &Json,
    labs: [&str; 3],
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
    f3: impl FnOnce(&Json) -> JResult<C>,
) -> JResult<(A, B, C)> {
    let msg = cant_import("triple");
    match json {
        Json::Assoc(l) if l.len() == 3 => {
            let nf = || type_error(&msg, json);
            let c = f3(assoc(l, labs[2]).ok_or_else(nf)?)?;
            let b = f2(assoc(l, labs[1]).ok_or_else(nf)?)?;
            let a = f1(assoc(l, labs[0]).ok_or_else(nf)?)?;
            Ok((a, b, c))
        }
        x => Err(type_error(&msg, x)),
    }
}

fn to_pair<A, B>(
    json: &Json,
    labs: [&str; 2],
    f1: impl FnOnce(&Json) -> JResult<A>,
    f2: impl FnOnce(&Json) -> JResult<B>,
) -> JResult<(A, B)> {
    let msg = cant_import("pair");
    match json {
        Json::Assoc(l) if l.len() == 2 => {
            let nf = || type_error(&msg, json);
            let b = f2(assoc(l, labs[1]).ok_or_else(nf)?)?;
            let a = f1(assoc(l, labs[0]).ok_or_else(nf)?)?;
            Ok((a, b))
        }
        x => Err(type_error(&msg, x)),
    }
}

/// `uncaught_exception_of_json`
pub fn uncaught_exception_of_json(json: &Json) -> JResult<UncaughtException> {
    let opt = |msg: &'static str| {
        move |j: &Json| -> JResult<Option<String>> {
            match j {
                Json::Null => Ok(None),
                x => ju_to_string(x, msg).map(Some),
            }
        }
    };
    let (file_name, message, alarm) =
        to_triple(json, ["file_name", "message", "exn"], opt("file_name"), opt("message"), exn_of_json)?;
    Ok(UncaughtException { file_name, message, alarm })
}

/// `caught_exception_of_json`
pub fn caught_exception_of_json(json: &Json) -> JResult<CaughtException> {
    let (u, stack) = to_pair(json, ["uncaught_exception", "calling_stack"], uncaught_exception_of_json, |j| {
        kappa_ds::json_read::to_list_msg(j, "calling stack", |x| ju_to_string(x, "stack elt"))
    })?;
    Ok(CaughtException { uncaught_exception: u, calling_stack: stack })
}

/// `build_uncaught_exception ?file_name ?message exn`
pub fn build_uncaught_exception(file_name: Option<String>, message: Option<String>, exn: Exn) -> UncaughtException {
    UncaughtException { file_name, message, alarm: exn }
}

/// `build_caught_exception file_name message exn stack`
pub fn build_caught_exception(
    file_name: Option<String>,
    message: Option<String>,
    exn: Exn,
    stack: Vec<String>,
) -> CaughtException {
    CaughtException { uncaught_exception: build_uncaught_exception(file_name, message, exn), calling_stack: stack }
}

/// `raise_exception file_name _key message exn`: the exception raised
pub fn raise_exception(file_name: Option<String>, message: Option<String>, exn: Exn) -> Exn {
    Exn::Uncaught(Box::new(UncaughtException { file_name, message, alarm: exn }))
}

/// `stringlist_of_exception x stack` (pushes the strings before `stack`)
pub fn stringlist_of_exception(x: &Exn, out: &mut Vec<String>) {
    let mut p = |l: &[&str]| out.extend(l.iter().map(|s| s.to_string()));
    match x {
        Exn::Exit => p(&["Exit"]),
        Exn::NotFound => p(&["Not_found"]),
        Exn::ArgBad(x) => p(&["Arg.Bad(", x, ")"]),
        Exn::SysBreak => p(&["Sys.Break"]),
        Exn::StackEmpty => p(&["Stack.Empty"]),
        Exn::QueueEmpty => p(&["Queue.Empty"]),
        Exn::StreamError(x) => p(&["Stream.Error(", x, ")"]),
        Exn::StreamFailure => p(&["Stream.Failure"]),
        Exn::ArgHelp(x) => p(&["Arg.Help(", x, ")"]),
        Exn::ParseError => p(&["Parsing.Parse_error"]),
        // UB-38 (fixed; dev/oracle/known_diffs/UB-38.patch): the exception's
        // name, and parentheses around the Stream.Error payload
        Exn::ScanFailure(x) => p(&["Scanf.Scan_failure(", x, ")"]),
        Exn::LazyUndefined => p(&["Lazy.Undefined"]),
        Exn::UnixError(..) => p(&["UnixLabels.Unix_error"]),
        Exn::Failure(x) => p(&["Failure(", x, ")"]),
        Exn::StackOverflow => p(&["Stack_overflow"]),
        Exn::Caught(c) => {
            p(&["Caught_exception("]);
            stringlist_of_caught(c, out);
            out.push(")".into());
        }
        Exn::Uncaught(u) => {
            p(&["Uncaught_exception("]);
            stringlist_of_uncaught(u, out);
            out.push(")".into());
        }
        _ => p(&["Unknown"]),
    }
}

/// `stringlist_of_uncaught x stack` (= `stringlist_of_uncaught_light`)
pub fn stringlist_of_uncaught(x: &UncaughtException, out: &mut Vec<String>) {
    out.push(match &x.file_name {
        None => String::new(),
        Some(f) => format!("file_name: {f}; "),
    });
    out.push(match &x.message {
        None => String::new(),
        Some(m) => format!("message: {m}; "),
    });
    out.push("exception:".into());
    stringlist_of_exception(&x.alarm, out);
}

/// `stringlist_of_caught x stack` (= `stringlist_of_caught_light`): the
/// calling stack is listed last element first
pub fn stringlist_of_caught(x: &CaughtException, out: &mut Vec<String>) {
    out.push("calling_stack: ".into());
    for s in x.calling_stack.iter().rev() {
        out.push(s.clone());
        out.push(", ".into());
    }
    out.push("; ".into());
    stringlist_of_uncaught(&x.uncaught_exception, out);
    out.push("; ".into());
}

#[derive(Debug, Default)]
struct ErrorsInner {
    caught_error_list: PList<CaughtException>,
    caught_error_list_to_ui: PList<CaughtException>,
    uncaught_error_list: PList<UncaughtException>,
    uncaught_error_list_to_ui: PList<UncaughtException>,
}

/// `exceptions_caught_and_uncaught` (persistent; compare with [`Errors::ptr_eq`])
#[derive(Debug, Clone)]
pub struct Errors(Rc<ErrorsInner>);

impl Errors {
    /// Physical equality (`==`)
    pub fn ptr_eq(&self, other: &Errors) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// `empty_exceptions_caught_and_uncaught` (a fresh record)
pub fn empty_exceptions_caught_and_uncaught() -> Errors {
    Errors(Rc::new(ErrorsInner::default()))
}

/// `to_json`
pub fn to_json(e: &Errors) -> Json {
    Json::assoc(vec![
        ("caught", Json::List(e.0.caught_error_list.iter().map(caught_exception_to_json).collect())),
        ("caught_to_ui", Json::List(e.0.caught_error_list_to_ui.iter().map(caught_exception_to_json).collect())),
        ("uncaught", Json::List(e.0.uncaught_error_list.iter().map(uncaught_exception_to_json).collect())),
        ("uncaught_to_ui", Json::List(e.0.uncaught_error_list_to_ui.iter().map(uncaught_exception_to_json).collect())),
    ])
}

/// `of_json` (any failure inside, even a missing field, becomes
/// `Type_error ("Not a correct `error handler`...", json)`)
pub fn of_json(json: &Json) -> JResult<Errors> {
    let err = || type_error(&cant_import("error handler"), json);
    match json {
        Json::Assoc(l) if l.len() == 4 => {
            let r = (|| -> JResult<Errors> {
                let nf = || format!("{EXN}Not_found");
                let caught = kappa_ds::json_read::to_list(assoc(l, "caught").ok_or_else(nf)?, caught_exception_of_json)?;
                let caught_ui =
                    kappa_ds::json_read::to_list(assoc(l, "caught_to_ui").ok_or_else(nf)?, caught_exception_of_json)?;
                let uncaught =
                    kappa_ds::json_read::to_list(assoc(l, "uncaught").ok_or_else(nf)?, uncaught_exception_of_json)?;
                let uncaught_ui =
                    kappa_ds::json_read::to_list(assoc(l, "uncaught_to_ui").ok_or_else(nf)?, uncaught_exception_of_json)?;
                Ok(Errors(Rc::new(ErrorsInner {
                    caught_error_list: PList::of_slice(&caught),
                    caught_error_list_to_ui: PList::of_slice(&caught_ui),
                    uncaught_error_list: PList::of_slice(&uncaught),
                    uncaught_error_list_to_ui: PList::of_slice(&uncaught_ui),
                })))
            })();
            r.map_err(|_| err())
        }
        _ => Err(err()),
    }
}

/// `add_uncaught_error ?to_ui uncaught error`
pub fn add_uncaught_error(to_ui: Option<bool>, uncaught: UncaughtException, error: &Errors) -> Errors {
    let e = &error.0;
    let to_ui_list = if to_ui == Some(true) {
        e.uncaught_error_list_to_ui.cons(uncaught.clone())
    } else {
        e.uncaught_error_list_to_ui.clone()
    };
    Errors(Rc::new(ErrorsInner {
        caught_error_list: e.caught_error_list.clone(),
        caught_error_list_to_ui: e.caught_error_list_to_ui.clone(),
        uncaught_error_list: e.uncaught_error_list.cons(uncaught),
        uncaught_error_list_to_ui: to_ui_list,
    }))
}

/// `get_caught_exception_list` (most recent first)
pub fn get_caught_exception_list(e: &Errors) -> &PList<CaughtException> {
    &e.0.caught_error_list
}
/// `get_caught_exception_list_to_ui`
pub fn get_caught_exception_list_to_ui(e: &Errors) -> &PList<CaughtException> {
    &e.0.caught_error_list_to_ui
}
/// `get_uncaught_exception_list` (most recent first)
pub fn get_uncaught_exception_list(e: &Errors) -> &PList<UncaughtException> {
    &e.0.uncaught_error_list
}
/// `get_uncaught_exception_list_to_ui`
pub fn get_uncaught_exception_list_to_ui(e: &Errors) -> &PList<UncaughtException> {
    &e.0.uncaught_error_list_to_ui
}

/// `is_empty_exceptions_caught_and_uncaught`
pub fn is_empty_exceptions_caught_and_uncaught(e: &Errors) -> bool {
    e.0.caught_error_list.is_empty() && e.0.uncaught_error_list.is_empty()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// UB-37 (nothing to fix in Rust): upstream `exn_to_json` has a dead
    /// `Unix.Unix_error` case writing the key `"Unix.Unix.error"`, which
    /// `exn_of_json` would not read; the port has one case, written with the
    /// key `"UnixLabels.Unix_error"`. A Unix error survives the round trip,
    /// and the other key `exn_of_json` accepts, `"Unix.Unix_error"`, reads
    /// to the same exception.
    #[test]
    fn ub37_unix_error_round_trip() {
        for code in [UnixErrorCode::Named("ENOENT".into()), UnixErrorCode::Unknown(42)] {
            let e = Exn::UnixError(code, "open".into(), "f.ka".into());
            let j = exn_to_json(&e);
            let Json::Assoc(l) = &j else { panic!("{j:?}") };
            assert_eq!(l.len(), 1);
            assert_eq!(l[0].0, "UnixLabels.Unix_error");
            assert_eq!(exn_of_json(&j), Ok(e.clone()));
            let other = Json::Assoc(vec![("Unix.Unix_error".to_string(), l[0].1.clone())]);
            assert_eq!(exn_of_json(&other), Ok(e));
        }
        let dead = Json::Assoc(vec![("Unix.Unix.error".to_string(), Json::Null)]);
        assert!(exn_of_json(&dead).is_err());
    }
}
