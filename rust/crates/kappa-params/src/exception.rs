//! Port of core/error_handlers/exception.ml (`Exception`).
//!
//! `Exception.warn parameters error __POS__ ~message exn default` is
//! `warn(&parameters, error, (file!(), line), "message", exn, default)`
//! where `(file, line)` must be the OCaml `__POS__` of the call site:
//! the OCaml source path as dune compiles it (`"core/cflow/foo.ml"`) and
//! the line of the `__POS__` token. The recorded message is
//! `"line <n>[, <loc>][: <message>]"`.
//!
//! Faithfulness points:
//! * In unsafe mode (`Config.unsafe = true`, the default and the only mode
//!   KaStor uses) `warn` records the error (a new [`Errors`] record) and
//!   returns the default. In safe mode OCaml prints the error on the
//!   logger and raises `Uncaught_exception`: [`try_warn`] returns it as
//!   an `Err`; [`warn`] raises it as an OCaml exception would, by
//!   unwinding the Rust stack ([`raise`]), and [`catch`] (at the top of a
//!   program, or where OCaml has a `try ... with`) stops it.
//! * `save_error_list` is called after each warning.
//! * [`check_point`] compares the two error records physically.

use crate::exception_without_parameter::{
    self as ewp, add_uncaught_error, build_uncaught_exception, get_caught_exception_list, get_uncaught_exception_list,
    stringlist_of_caught, stringlist_of_uncaught, Errors,
};
use crate::remanent_parameters::{get_logger, get_prefix, get_unsafe, save_error_list, update_prefix};
use crate::remanent_parameters_sig::Parameters;
use kappa_ds::loc::Loc;
use kappa_logging::exn::Exn;
use kappa_logging::loggers::{fprintf, print_newline};
use ocaml_compat::format::Arg;

/// `exceptions_caught_and_uncaught`
pub type ExceptionsCaughtAndUncaught = Errors;

/// `empty_exceptions_caught_and_uncaught`
pub fn empty_exceptions_caught_and_uncaught() -> Errors {
    ewp::empty_exceptions_caught_and_uncaught()
}

/// `is_empty_exceptions_caught_and_uncaught`
pub fn is_empty_exceptions_caught_and_uncaught(e: &Errors) -> bool {
    ewp::is_empty_exceptions_caught_and_uncaught(e)
}

/// OCaml `__POS__` (file, line); the two character positions are unused
pub type Pos<'a> = (&'a str, i64);

fn print_strings(parameters: &Parameters, l: &[String]) {
    let logger = get_logger(parameters);
    for s in l {
        fprintf(logger, "%s", &mut [Arg::s(s.as_str())]);
    }
}

/// `safe_warn`: prints the error, returns the exception OCaml raises
fn safe_warn(parameters: &Parameters, file_name: Option<String>, message: Option<String>, exn: Exn) -> Exn {
    let uncaught = build_uncaught_exception(file_name, message, exn);
    let mut l = Vec::new();
    stringlist_of_uncaught(&uncaught, &mut l);
    l.push(get_prefix(parameters).to_string());
    print_strings(parameters, &l);
    print_newline(get_logger(parameters));
    Exn::Uncaught(Box::new(uncaught))
}

/// `unsafe_warn` followed by `save_error_list`
fn unsafe_warn<T>(
    parameters: &Parameters,
    error: Errors,
    to_ui: Option<bool>,
    file: Option<String>,
    message: Option<String>,
    exn: Exn,
    default: impl FnOnce() -> T,
) -> (Errors, T) {
    // the pair is evaluated right to left: the default first
    let d = default();
    let uncaught = build_uncaught_exception(file, message, exn);
    let error = add_uncaught_error(to_ui, uncaught, &error);
    save_error_list(parameters, &error);
    (error, d)
}

/// `warn_aux` (Err: safe mode, the exception OCaml raises)
fn warn_aux<T>(
    parameters: &Parameters,
    error: Errors,
    to_ui: Option<bool>,
    file: Option<String>,
    message: Option<String>,
    exn: Exn,
    default: impl FnOnce() -> T,
) -> Result<(Errors, T), Exn> {
    if get_unsafe(parameters) {
        Ok(unsafe_warn(parameters, error, to_ui, file, message, exn, default))
    } else {
        Err(safe_warn(parameters, file, message, exn))
    }
}

fn message_of(line: i64, message: &str, pos: Option<&Loc>) -> String {
    let liaison = if message.is_empty() && pos.is_none() { "" } else { ": " };
    let pos = match pos {
        None => String::new(),
        Some(s) => format!(", {}", s.to_ocaml_string()),
    };
    format!("line {line}{pos}{liaison}{message}")
}

/// `warn_with_exn parameters error ?to_ui (file, line, _, _) ?message ?pos exn default`
/// (`message` "" = absent). `Err`: safe mode (see the module doc).
#[allow(clippy::too_many_arguments)]
pub fn try_warn_with_exn<T>(
    parameters: &Parameters,
    error: Errors,
    to_ui: Option<bool>,
    (file, line): Pos<'_>,
    message: &str,
    pos: Option<&Loc>,
    exn: Exn,
    default: impl FnOnce() -> T,
) -> Result<(Errors, T), Exn> {
    warn_aux(parameters, error, to_ui, Some(file.to_string()), Some(message_of(line, message, pos)), exn, default)
}

/// [`try_warn_with_exn`] in unsafe mode (see the module doc for safe mode)
#[allow(clippy::too_many_arguments)]
pub fn warn_with_exn<T>(
    parameters: &Parameters,
    error: Errors,
    to_ui: Option<bool>,
    (file, line): Pos<'_>,
    message: &str,
    pos: Option<&Loc>,
    exn: Exn,
    default: impl FnOnce() -> T,
) -> (Errors, T) {
    let m = message_of(line, message, pos);
    if !get_unsafe(parameters) {
        // the default argument is evaluated before the call, as in OCaml
        let _ = default();
        raise(safe_warn(parameters, Some(file.to_string()), Some(m), exn));
    }
    unsafe_warn(parameters, error, to_ui, Some(file.to_string()), Some(m), exn, default)
}

/// `warn parameters error __POS__ ~message exn default`
pub fn warn<T>(parameters: &Parameters, error: Errors, pos: Pos<'_>, message: &str, exn: Exn, default: T) -> (Errors, T) {
    warn_with_exn(parameters, error, None, pos, message, None, exn, || default)
}

/// `warn parameters error ?to_ui __POS__ ?message ?pos exn default`
#[allow(clippy::too_many_arguments)]
pub fn warn_gen<T>(
    parameters: &Parameters,
    error: Errors,
    to_ui: Option<bool>,
    pos: Pos<'_>,
    message: &str,
    loc: Option<&Loc>,
    exn: Exn,
    default: T,
) -> (Errors, T) {
    warn_with_exn(parameters, error, to_ui, pos, message, loc, exn, || default)
}

/// [`warn`] returning OCaml's exception in safe mode
pub fn try_warn<T>(
    parameters: &Parameters,
    error: Errors,
    pos: Pos<'_>,
    message: &str,
    exn: Exn,
    default: T,
) -> Result<(Errors, T), Exn> {
    try_warn_with_exn(parameters, error, None, pos, message, None, exn, || default)
}

fn print_list(parameters: &Parameters, l: Vec<String>) {
    print_strings(parameters, &l);
    print_newline(get_logger(parameters));
}

/// `print_for_KaSim parameters handlers` (oldest errors first)
#[allow(non_snake_case)]
pub fn print_for_KaSim(parameters: &Parameters, handlers: &Errors) {
    let parameters = update_prefix(parameters, "error: ");
    let caught: Vec<_> = get_caught_exception_list(handlers).iter().collect();
    for c in caught.into_iter().rev() {
        let mut l = vec![get_prefix(&parameters).to_string()];
        stringlist_of_caught(c, &mut l);
        print_list(&parameters, l);
    }
    let uncaught: Vec<_> = get_uncaught_exception_list(handlers).iter().collect();
    for u in uncaught.into_iter().rev() {
        let mut l = vec![get_prefix(&parameters).to_string()];
        stringlist_of_uncaught(u, &mut l);
        print_list(&parameters, l);
    }
}

/// `print parameters handlers`
pub fn print(parameters: &Parameters, handlers: &Errors) {
    let logger = get_logger(parameters);
    if get_caught_exception_list(handlers).is_empty() && get_uncaught_exception_list(handlers).is_empty() {
        fprintf(logger, "%sexecution finished without any exception", &mut [Arg::s(get_prefix(parameters))]);
        print_newline(logger);
    } else {
        fprintf(logger, "%sSome exceptions have been raised", &mut [Arg::s(get_prefix(parameters))]);
        print_newline(logger);
        print_for_KaSim(parameters, handlers)
    }
}

/// `print_errors_light_for_kasim parameters handlers`
pub fn print_errors_light_for_kasim(parameters: &Parameters, handlers: &Errors) {
    if !(get_caught_exception_list(handlers).is_empty() && get_uncaught_exception_list(handlers).is_empty()) {
        let logger = get_logger(parameters);
        fprintf(
            logger,
            "%sSome exceptions have been raised during the static analysis, please analyse your file with KaSa",
            &mut [Arg::s(get_prefix(parameters))],
        );
        print_newline(logger);
    }
}

/// `wrap parameters error string string_opt exn` (unsafe mode)
pub fn wrap(parameters: &Parameters, error: Errors, string: &str, string_opt: Option<&str>, exn: Exn) -> Errors {
    if !get_unsafe(parameters) {
        raise(safe_warn(parameters, Some(string.to_string()), string_opt.map(str::to_string), exn));
    }
    unsafe_warn(parameters, error, None, Some(string.to_string()), string_opt.map(str::to_string), exn, || ()).0
}

/// `check_point Exception.warn parameter error error' __POS__ ?message exn`:
/// `error` if `error'` is physically `error`, else `error'` plus a warning
pub fn check_point(
    parameters: &Parameters,
    error: Errors,
    error2: Errors,
    pos: Pos<'_>,
    message: &str,
    exn: Exn,
) -> Errors {
    if error.ptr_eq(&error2) {
        error
    } else {
        warn(parameters, error2, pos, message, exn, ()).0
    }
}

/// The payload of an unwinding OCaml exception (see [`raise`])
#[derive(Debug)]
pub struct Raised(pub Exn);

/// `raise exn`: unwinds the stack up to the nearest [`catch`] (the panic
/// hook is not run; a binary built with `panic = "abort"` would abort)
pub fn raise(exn: Exn) -> ! {
    std::panic::resume_unwind(Box::new(Raised(exn)))
}

/// `try f () with exn -> Err exn` for exceptions raised by [`raise`];
/// genuine Rust panics keep unwinding
pub fn catch<T>(f: impl FnOnce() -> T) -> Result<T, Exn> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(v) => Ok(v),
        Err(payload) => match payload.downcast::<Raised>() {
            Ok(r) => Err(r.0),
            Err(other) => std::panic::resume_unwind(other),
        },
    }
}
