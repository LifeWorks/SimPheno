//! Regressions of UB-31 and UB-32 (docs/rust-rewrite/UPSTREAM_BUGS.md):
//! garbled environments of a trace (`Model.of_yojson`) made the readers
//! raise `Assert_failure` (an untyped node, `Pattern.raw_find_ty`),
//! `Invalid_argument "index out of bounds"` (an out-of-range agent type or
//! file index), `Failure "tl"` (empty `filenames`) or `Malformed_Decl`
//! (duplicate names) instead of a `Type_error` (KaStor: `Json error: ...`).
//! The OCaml side of the fix is dev/oracle/known_diffs/UB-32.patch; these
//! tests check the Rust reader alone, on mutants of the UB-14 fixture
//! (tests/data/ub14_radius_trace.json, a valid trace written by OCaml KaSim).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_trace::read::{fold_trace_file, TraceError};

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/ub14_radius_trace.json");

/// the error of reading the fixture with `edits` (text, replacement; every
/// text must occur)
fn read_mutant(name: &str, edits: &[(&str, &str)]) -> Result<usize, TraceError> {
    let mut t = std::fs::read_to_string(FIXTURE).unwrap();
    for (a, b) in edits {
        assert!(t.contains(a), "{name}: {a} not in the fixture");
        t = t.replacen(a, b, 1);
    }
    let d = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub31_ub32");
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join(format!("{name}.json"));
    std::fs::write(&f, t).unwrap();
    fold_trace_file::<usize, TraceError>(&f.to_string_lossy(), |_, n, _| Ok(n + 1), |_| Ok(0)).map(|(_, n)| n)
}

fn type_error(name: &str, edits: &[(&str, &str)]) -> (String, String) {
    match read_mutant(name, edits) {
        Err(TraceError::TypeError(m, x)) => (m, x.to_compact_string()),
        Err(e) => panic!("{name}: {} (expected a Type_error)", e.to_ocaml()),
        Ok(n) => panic!("{name}: read ({n} steps)"),
    }
}

#[test]
fn fixture_is_valid() {
    assert!(read_mutant("valid", &[]).unwrap() > 0);
}

#[test]
fn ub31_inconsistent_pattern_is_a_type_error() {
    let cc = "\"sorts\":[null,0,0]";
    for (name, edits) in [
        // node 2 has links but no type (was Assert_failure in raw_find_ty)
        ("untyped_node", vec![(cc, "\"sorts\":[null,0,null]")]),
        // links to a node that does not exist, to a site past the arity,
        // to a negative node / site
        ("unknown_node", vec![("{\"node\":2,\"site\":0}", "{\"node\":5,\"site\":0}")]),
        ("bad_site", vec![("{\"node\":2,\"site\":0}", "{\"node\":2,\"site\":3}")]),
        ("negative_node", vec![("{\"node\":2,\"site\":0}", "{\"node\":-1,\"site\":0}")]),
        ("negative_site", vec![("{\"node\":2,\"site\":0}", "{\"node\":2,\"site\":-1}")]),
    ] {
        let (m, x) = type_error(name, &edits);
        assert_eq!(m, "Invalid pattern", "{name}");
        assert!(x.starts_with("{\"sorts\":"), "{name}: the value is the pattern: {x}");
    }
    // an out-of-range agent type (was Invalid_argument "index out of bounds")
    for (name, ty) in [("type_too_big", "7"), ("type_negative", "-1")] {
        let (m, x) = type_error(name, &[(cc, &format!("\"sorts\":[null,0,{ty}]"))]);
        assert_eq!((m.as_str(), x.as_str()), ("Wrong node type", ty), "{name}");
    }
}

#[test]
fn ub32_env_errors_are_type_errors() {
    let env = "Not a correct environment";
    // an out-of-range file index (was Invalid_argument "index out of bounds")
    let (m, x) = type_error("file_index", &[("\"file\":1", "\"file\":9")]);
    assert_eq!(m, format!("{env}: index out of bounds"));
    assert!(x.starts_with("{\"filenames\":"), "the value is the environment");
    // ... also when the file table is empty
    let (m, _) = type_error("filenames_empty_with_index", &[("\"filenames\":[\"\",\"m.ka\"]", "\"filenames\":[]")]);
    assert_eq!(m, format!("{env}: index out of bounds"));
    // an empty file table, no file index (was Failure "tl")
    let mut edits = vec![("\"filenames\":[\"\",\"m.ka\"]", "\"filenames\":[]")];
    edits.extend(std::iter::repeat_n(("\"file\":1", "\"file\":\"m.ka\""), 6));
    let (m, _) = type_error("filenames_empty", &edits);
    assert_eq!(m, "Empty filenames");
    // duplicate alg names (was Malformed_Decl)
    let alg = "{\"name\":\"AA\",\"decl\":[\"MIX\",[[1]]]}";
    let (m, x) = type_error("duplicate_alg", &[(alg, &format!("{alg},{alg}"))]);
    assert_eq!(m, format!("{env}: Label 'AA' already defined"));
    assert!(x.starts_with("{\"filenames\":"), "the value is the environment");
}
