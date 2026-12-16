//! `Exn`: the OCaml exceptions that the KaSa/KaStor code raises, catches,
//! or records with `Exception.warn` (re-exported as `kappa_params::exn`).
//!
//! [`Exn::to_printexc`] is `Printexc.to_string` (OCaml 4.14, no printers
//! registered except `Unix`'s): constant constructors print their path
//! (`Stdlib.Exit`, `Not_found`, `Stdlib.Sys.Break`), constructors with
//! arguments print `Name(arg, ...)` with strings as `%S`, integers as
//! `%d` and any other value as `_` (`Yojson.Basic.Util.Type_error("m", _)`,
//! an immediate `` `Null `` as its hash `870828711`).
//!
//! The `Caught_exception`/`Uncaught_exception` payload records of
//! `Exception_without_parameter` are defined here so that they can be
//! carried by [`Exn`].

use kappa_ds::json::Json;
use kappa_ds::json_read::ocaml_quoted;

/// `Unix.error` (enough to print and serialise it): the constructor name
/// (`"EACCES"`, ...) or `EUNKNOWNERR n`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnixErrorCode {
    Named(String),
    Unknown(i64),
}

/// `Exception_without_parameter.uncaught_exception`
#[derive(Debug, Clone, PartialEq)]
pub struct UncaughtException {
    pub file_name: Option<String>,
    pub message: Option<String>,
    pub alarm: Exn,
}

/// `Exception_without_parameter.caught_exception`
#[derive(Debug, Clone, PartialEq)]
pub struct CaughtException {
    pub uncaught_exception: UncaughtException,
    pub calling_stack: Vec<String>,
}

/// An OCaml exception value.
#[derive(Debug, Clone, PartialEq)]
pub enum Exn {
    /// `Exit`
    Exit,
    /// `Not_found`
    NotFound,
    /// `Failure s`
    Failure(String),
    /// `Invalid_argument s` (also array index out of bounds:
    /// `Invalid_argument "index out of bounds"`)
    InvalidArgument(String),
    /// `Sys.Break`
    SysBreak,
    /// `Sys_error s`
    SysError(String),
    /// `Stack_overflow`
    StackOverflow,
    /// `Out_of_memory`
    OutOfMemory,
    /// `End_of_file`
    EndOfFile,
    /// `Division_by_zero`
    DivisionByZero,
    /// `Arg.Bad s`
    ArgBad(String),
    /// `Arg.Help s`
    ArgHelp(String),
    /// `Stack.Empty`
    StackEmpty,
    /// `Queue.Empty`
    QueueEmpty,
    /// `Stream.Error s`
    StreamError(String),
    /// `Stream.Failure`
    StreamFailure,
    /// `Parsing.Parse_error`
    ParseError,
    /// `Scanf.Scan_failure s`
    ScanFailure(String),
    /// `Lazy.Undefined`
    LazyUndefined,
    /// `Unix.Unix_error (err, fun_name, arg)` (= `UnixLabels.Unix_error`)
    UnixError(UnixErrorCode, String, String),
    /// `Yojson.Basic.Util.Type_error (msg, json)`
    TypeError(String, Json),
    /// `Exception_without_parameter.Caught_exception x`
    Caught(Box<CaughtException>),
    /// `Exception_without_parameter.Uncaught_exception x`
    Uncaught(Box<UncaughtException>),
    /// Any other exception, given by its `Printexc.to_string` text (its
    /// JSON is `{"Unknown":null}`)
    Other(String),
}

/// `Printexc.to_string` of the generic form `Name(a, b)`
fn ctor(name: &str, args: &[String]) -> String {
    if args.is_empty() {
        name.to_string()
    } else {
        format!("{name}({})", args.join(", "))
    }
}

impl Exn {
    /// `Printexc.to_string`
    pub fn to_printexc(&self) -> String {
        let q = |s: &str| ocaml_quoted(s);
        match self {
            Exn::Exit => "Stdlib.Exit".into(),
            Exn::NotFound => "Not_found".into(),
            Exn::Failure(s) => ctor("Failure", &[q(s)]),
            Exn::InvalidArgument(s) => ctor("Invalid_argument", &[q(s)]),
            Exn::SysBreak => "Stdlib.Sys.Break".into(),
            Exn::SysError(s) => ctor("Sys_error", &[q(s)]),
            Exn::StackOverflow => "Stack overflow".into(),
            Exn::OutOfMemory => "Out of memory".into(),
            Exn::EndOfFile => "End_of_file".into(),
            Exn::DivisionByZero => "Division_by_zero".into(),
            Exn::ArgBad(s) => ctor("Stdlib.Arg.Bad", &[q(s)]),
            Exn::ArgHelp(s) => ctor("Stdlib.Arg.Help", &[q(s)]),
            Exn::StackEmpty => "Stdlib.Stack.Empty".into(),
            Exn::QueueEmpty => "Stdlib.Queue.Empty".into(),
            Exn::StreamError(s) => ctor("Stdlib.Stream.Error", &[q(s)]),
            Exn::StreamFailure => "Stdlib.Stream.Failure".into(),
            Exn::ParseError => "Stdlib.Parsing.Parse_error".into(),
            Exn::ScanFailure(s) => ctor("Stdlib.Scanf.Scan_failure", &[q(s)]),
            Exn::LazyUndefined => "CamlinternalLazy.Undefined".into(),
            Exn::UnixError(e, f, a) => {
                let e = match e {
                    UnixErrorCode::Named(n) => n.clone(),
                    UnixErrorCode::Unknown(n) => format!("EUNKNOWNERR {n}"),
                };
                format!("Unix.Unix_error(Unix.{e}, {}, {})", q(f), q(a))
            }
            Exn::TypeError(s, j) => {
                let arg = if matches!(j, Json::Null) { "870828711" } else { "_" };
                ctor("Yojson.Basic.Util.Type_error", &[q(s), arg.into()])
            }
            Exn::Caught(_) => "Kappa_parameters.Exception_without_parameter.Caught_exception(_)".into(),
            Exn::Uncaught(_) => "Kappa_parameters.Exception_without_parameter.Uncaught_exception(_)".into(),
            Exn::Other(s) => s.clone(),
        }
    }

    /// An error of the `kappa_ds::json_read` readers (`"\u{1}" ^
    /// Printexc.to_string exn`) as an [`Exn`] (the common cases are
    /// recognised; others become [`Exn::Other`]; the JSON payload of a
    /// `Type_error` is lost: `Null` if the text says `870828711`, else an
    /// empty list standing for "some block").
    pub fn of_json_read_error(e: &str) -> Exn {
        let s = e.strip_prefix(kappa_ds::json_read::EXN).unwrap_or(e);
        if s == "Not_found" {
            return Exn::NotFound;
        }
        if let Some(r) = s.strip_prefix("Yojson.Basic.Util.Type_error(").and_then(|r| r.strip_suffix(')')) {
            if let Some((m, arg)) = split_quoted(r) {
                let j = if arg == ", 870828711" { Json::Null } else { Json::List(Vec::new()) };
                return Exn::TypeError(m, j);
            }
        }
        for (p, k) in [("Failure(", 0), ("Invalid_argument(", 1), ("Sys_error(", 2)] {
            if let Some(r) = s.strip_prefix(p).and_then(|r| r.strip_suffix(')')) {
                if let Some((m, rest)) = split_quoted(r) {
                    if rest.is_empty() {
                        return match k {
                            0 => Exn::Failure(m),
                            1 => Exn::InvalidArgument(m),
                            _ => Exn::SysError(m),
                        };
                    }
                }
            }
        }
        Exn::Other(s.to_string())
    }
}

/// Parse a leading OCaml `%S` literal: (unescaped string, rest)
fn split_quoted(s: &str) -> Option<(String, &str)> {
    let b = s.as_bytes();
    if b.first() != Some(&b'"') {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 1;
    while i < b.len() {
        match b[i] {
            b'"' => return Some((ocaml_compat::ostr::of_bytes(&out), &s[i + 1..])),
            b'\\' => {
                let c = *b.get(i + 1)?;
                match c {
                    b'n' => out.push(b'\n'),
                    b't' => out.push(b'\t'),
                    b'r' => out.push(b'\r'),
                    b'b' => out.push(8),
                    b'0'..=b'9' => {
                        let d = s.get(i + 1..i + 4)?;
                        out.push(d.parse::<u8>().ok()?);
                        i += 2;
                    }
                    c => out.push(c),
                }
                i += 2;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    None
}

impl std::fmt::Display for Exn {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.to_printexc())
    }
}

/// `Printexc.to_string` of an exception
pub fn to_string(e: &Exn) -> String {
    e.to_printexc()
}
