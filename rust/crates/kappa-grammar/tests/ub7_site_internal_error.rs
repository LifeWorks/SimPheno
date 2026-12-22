//! Regression test of the parser fix UB-7 (docs/rust-rewrite/UPSTREAM_BUGS.md):
//! the syntax-4 `site_internal: error` action located "invalid internal
//! state or missing '}'" with `rhs_pos 3` of a 1-symbol production, a read
//! above the parser stack top whose value depended on the parse history.
//! Fixed: the location is the `error` symbol (the offending token). The
//! OCaml side of the fix is dev/oracle/known_diffs/UB-7.patch.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_grammar::driver::{parse_files_with_stale, ParseOutcome, Syntax};

const MSG: &str = "invalid internal state or missing '}'";

/// `(file, (line, chr) from, (line, chr) to)` of the first UB-7 error of
/// parsing `files` (name, contents) in one invocation; asserts no stale read.
fn ub7_error(files: &[(&str, &str)]) -> (String, (i64, i64), (i64, i64)) {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("kappa-ub7-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let paths: Vec<String> = files
        .iter()
        .map(|(n, s)| {
            let p = dir.join(n);
            std::fs::write(&p, s).unwrap();
            p.to_string_lossy().to_string()
        })
        .collect();
    let (r, stale) = parse_files_with_stale(Syntax::V4, &paths);
    assert!(!stale, "stale parser stack read on {files:?}");
    let _ = std::fs::remove_dir_all(&dir);
    match r {
        ParseOutcome::Errors(errs) => {
            let (_, l) = errs.iter().find(|(m, _)| m == MSG.as_bytes()).unwrap_or_else(|| panic!("no UB-7 error in {errs:?}"));
            let file = std::path::Path::new(l.file()).file_name().unwrap().to_string_lossy().to_string();
            (file, (l.from().line, l.from().chr), (l.to().line, l.to().chr))
        }
        other => panic!("expected syntax errors, got {other:?}"),
    }
}

#[test]
fn ub7_error_located_at_offending_token() {
    // at the `)` (missing '}'), in an %init and in a rule
    assert_eq!(ub7_error(&[("b.ka", "%init: 1 A(x{u)\n")]), ("b.ka".into(), (1, 14), (1, 15)));
    assert_eq!(ub7_error(&[("a.ka", "'r' A(x{u) -> A(x{p}) @ 1\n")]), ("a.ka".into(), (1, 9), (1, 10)));
    // at the `)` after two states
    assert_eq!(ub7_error(&[("c.ka", "%init: 1 A(x{u v)\n")]), ("c.ka".into(), (1, 16), (1, 17)));
}

#[test]
fn ub7_error_location_independent_of_history() {
    // a valid model with a long nested rule first, in the same invocation
    let d = "%agent: A(x{u p} l r)\n%agent: B(y{u p} l)\n\
             'r' A(x{u}[.] l[1] r[2]), B(y{p}[.] l[1]), A(x{p}[.] l[2] r[3]), B(y{u}[.] l[3]), \
             A(x{u}[.] l[4] r[.]), B(y{p} l[4]) -> A(x{p}[.] l[1] r[2]), B(y{u}[.] l[1]), \
             A(x{u}[.] l[2] r[3]), B(y{p}[.] l[3]), A(x{p}[.] l[4] r[.]), B(y{u} l[4]) @ ((1 + (2 * (3 + 4))) / 5)\n";
    let alone = ub7_error(&[("b.ka", "%init: 1 A(x{u)\n")]);
    assert_eq!(alone, ("b.ka".into(), (1, 14), (1, 15)));
    assert_eq!(ub7_error(&[("d.ka", d), ("b.ka", "%init: 1 A(x{u)\n")]), alone);
}
