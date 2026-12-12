//! The OCaml exceptions the Kappa front-end raises, as one error value.
//!
//! `ExceptionDefn.{Malformed_Decl, Internal_Error, Syntax_Error}` carry a
//! message and a location. Messages are byte strings, like the
//! `kappa_grammar::parser4::Raised` payloads (OCaml strings are bytes). The
//! stdlib exceptions that escape the ported functions (`Not_found`,
//! `Invalid_argument`, `Failure`) have their own variants so callers can
//! reproduce OCaml's `try ... with` exactly.

use crate::loc::Loc;
use ocaml_compat::ostr::{self, OBytes};
use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KappaError {
    /// `ExceptionDefn.Malformed_Decl (msg, loc)`
    MalformedDecl(Vec<u8>, Loc),
    /// `ExceptionDefn.Internal_Error (msg, loc)`
    InternalError(Vec<u8>, Loc),
    /// `ExceptionDefn.Syntax_Error (msg, loc)`
    SyntaxError(Vec<u8>, Loc),
    /// `Not_found`
    NotFound,
    /// `Invalid_argument msg` (array accesses: `"index out of bounds"`)
    InvalidArgument(String),
    /// `Failure msg`
    Failure(String),
    /// Any other OCaml exception (`Assert_failure`, `Renaming.Undefined`,
    /// ...), as a short description in the spirit of `Printexc.to_string`
    /// (`Assert_failure` positions are approximate: file and line only).
    Exn(String),
}

pub type KResult<T> = Result<T, KappaError>;

impl KappaError {
    /// `Malformed_Decl (msg, loc)`.
    pub fn malformed(msg: impl OBytes, loc: &Loc) -> KappaError {
        KappaError::MalformedDecl(msg.obytes().into_owned(), loc.clone())
    }

    /// `Internal_Error (msg, loc)`.
    pub fn internal(msg: impl OBytes, loc: &Loc) -> KappaError {
        KappaError::InternalError(msg.obytes().into_owned(), loc.clone())
    }

    /// `Invalid_argument "index out of bounds"`, what OCaml array accesses raise.
    pub fn index_out_of_bounds() -> KappaError {
        KappaError::InvalidArgument("index out of bounds".to_string())
    }

    /// The message of the three `ExceptionDefn` variants.
    pub fn message(&self) -> Option<&[u8]> {
        match self {
            KappaError::MalformedDecl(m, _) | KappaError::InternalError(m, _) | KappaError::SyntaxError(m, _) => {
                Some(m)
            }
            _ => None,
        }
    }

    /// The location of the three `ExceptionDefn` variants.
    pub fn loc(&self) -> Option<&Loc> {
        match self {
            KappaError::MalformedDecl(_, l) | KappaError::InternalError(_, l) | KappaError::SyntaxError(_, l) => {
                Some(l)
            }
            _ => None,
        }
    }
}

/// `assert false` (or a failed `assert`) at `file:line`.
/// OCaml's `Assert_failure` as `Printexc.to_string` prints it: `path` from
/// the repository root (`core/...`), the line and the columns of `assert`.
pub fn ocaml_assert_failure(path: &str, line: u32, c0: u32, c1: u32) -> KappaError {
    KappaError::Exn(format!("File \"{path}\", line {line}, characters {c0}-{c1}: Assertion failed"))
}

pub fn assert_failure(file: &str, line: u32) -> KappaError {
    KappaError::Exn(format!("Assert_failure({file}:{line})"))
}

/// `v.get(i)` raising OCaml's `Invalid_argument "index out of bounds"`.
pub fn get<T>(v: &[T], i: usize) -> KResult<&T> {
    v.get(i).ok_or_else(KappaError::index_out_of_bounds)
}

impl fmt::Display for KappaError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let lm = |f: &mut fmt::Formatter<'_>, k: &str, m: &[u8], l: &Loc| {
            write!(f, "{k}({}, {})", ostr::of_bytes(m), l.to_ocaml_string())
        };
        match self {
            KappaError::MalformedDecl(m, l) => lm(f, "Malformed_Decl", m, l),
            KappaError::InternalError(m, l) => lm(f, "Internal_Error", m, l),
            KappaError::SyntaxError(m, l) => lm(f, "Syntax_Error", m, l),
            KappaError::NotFound => write!(f, "Not_found"),
            KappaError::InvalidArgument(s) => write!(f, "Invalid_argument({s:?})"),
            KappaError::Failure(s) => write!(f, "Failure({s:?})"),
            KappaError::Exn(s) => write!(f, "{s}"),
        }
    }
}

impl std::error::Error for KappaError {}
