//! Regression tests of the fixed catalog bugs of `kamoha::kfiles` (UB-144:
//! negative positions; UB-145: refused requests change the catalog; UB-151:
//! huge positions) and of `Scanf.unescaped` (the `--delimiter` option).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kamoha::kfiles::Catalog;

fn ids(c: &Catalog) -> Vec<(i64, String)> {
    c.catalog().into_iter().map(|i| (i.position, i.id)).collect()
}

#[test]
fn ub145_refused_create_does_not_record() {
    let mut c = Catalog::create();
    assert!(c.file_create(0, "a", "A".into()).is_ok());
    let r = c.file_create(0, "b", "B".into());
    assert_eq!(r, Err("Slot 0 is not available. There is already a".to_string()));
    assert_eq!(c.file_get("b"), Err("File \"b\" does not exist".to_string()));
    assert_eq!(c.file_delete("b"), Err("No file \"b\"".to_string()));
    assert_eq!(ids(&c), vec![(0, "a".to_string())]);
    assert_eq!(c.file_get("a"), Ok(("A".to_string(), 0)));
    // "b" can still be created at a free slot
    assert!(c.file_create(1, "b", "B".into()).is_ok());
    assert_eq!(ids(&c), vec![(0, "a".to_string()), (1, "b".to_string())]);
}

#[test]
fn ub145_refused_move_keeps_the_slot() {
    let mut c = Catalog::create();
    c.file_create(0, "a", "A".into()).unwrap();
    c.file_create(1, "b", "B".into()).unwrap();
    c.ast = Some(std::rc::Rc::new(kappa_grammar::ast::empty_compil()));
    let r = c.file_move(1, "a");
    assert_eq!(r, Err("Slot 1 is not available. There is already b".to_string()));
    assert_eq!(ids(&c), vec![(0, "a".to_string()), (1, "b".to_string())]);
    assert_eq!(c.file_get("a"), Ok(("A".to_string(), 0)));
    // the parse cache is kept (nothing changed)
    assert!(c.ast.is_some());
}

#[test]
fn ub145_move_to_own_slot() {
    let mut c = Catalog::create();
    c.file_create(2, "a", "A".into()).unwrap();
    c.ast = Some(std::rc::Rc::new(kappa_grammar::ast::empty_compil()));
    assert_eq!(c.file_move(2, "a"), Ok(()));
    assert_eq!(ids(&c), vec![(2, "a".to_string())]);
    assert_eq!(c.file_get("a"), Ok(("A".to_string(), 2)));
    // as in OCaml, a successful move resets the parse cache
    assert!(c.ast.is_none());
    assert_eq!(c.file_move(0, "a"), Ok(()));
    assert_eq!(ids(&c), vec![(0, "a".to_string())]);
}

#[test]
fn ub144_negative_positions() {
    let mut c = Catalog::create();
    for n in [-1, -2, i64::MIN, -(1 << 61), -(1 << 62)] {
        assert_eq!(c.file_create(n, "a", "A".into()), Err(format!("Invalid position {n}")));
        assert_eq!(c.file_get("a"), Err("File \"a\" does not exist".to_string()));
        assert!(ids(&c).is_empty());
    }
    c.file_create(0, "a", "A".into()).unwrap();
    c.ast = Some(std::rc::Rc::new(kappa_grammar::ast::empty_compil()));
    for n in [-1, -(1 << 62)] {
        assert_eq!(c.file_move(n, "a"), Err(format!("Invalid position {n}")));
        assert_eq!(ids(&c), vec![(0, "a".to_string())]);
        assert_eq!(c.file_get("a"), Ok(("A".to_string(), 0)));
        assert!(c.ast.is_some());
    }
    // the error of a missing file comes first
    assert_eq!(c.file_move(-1, "zz"), Err("Missing file \"zz\" in the catalog".to_string()));
    // and the one of an existing name
    assert_eq!(c.file_create(-1, "a", "A".into()), Err("A file called \"a\" is already present in the catalog".to_string()));
}

#[test]
fn ub151_huge_positions() {
    let mut c = Catalog::create();
    let max = (1i64 << 62) - 1; // OCaml's max_int
    c.file_create(max, "a", "A".into()).unwrap();
    c.file_create(1 << 40, "b", "B".into()).unwrap();
    assert_eq!(ids(&c), vec![(1 << 40, "b".to_string()), (max, "a".to_string())]);
    assert_eq!(c.file_move(3, "a"), Ok(()));
    assert_eq!(ids(&c), vec![(3, "a".to_string()), (1 << 40, "b".to_string())]);
}

#[test]
fn ub146_no_stale_id() {
    use kamoha::mpi::{Agent, Outcome};
    let mut a = Agent::new();
    let answer = |a: &mut Agent, m: &[u8]| {
        let Outcome::Post(r, _) = a.on_message(m);
        r
    };
    // the content is missing: an exception after the id was read
    let r = answer(&mut a, br#"[1,["FileCreate",0,"a"]]"#);
    assert!(r.starts_with(r#"[1,["Error""#), "{r}");
    assert!(r.contains("Exception raised: "), "{r}");
    // an unreadable message has no id: the plain format reminder
    let r = answer(&mut a, b"garbage");
    assert!(r.starts_with('"'), "{r}");
    assert!(r.contains("Message format must be [ id, [\\\"Request\\\", ... ] ]"), "{r}");
}

#[test]
fn scanf_unescaped() {
    use kasim::agent::unescaped;
    assert_eq!(unescaped(b"\\030"), Some(vec![30]));
    assert_eq!(unescaped(b"\\x1e"), Some(vec![0x1e]));
    assert_eq!(unescaped(b"\\n"), Some(vec![b'\n']));
    assert_eq!(unescaped(b"\\o101"), None);
    assert_eq!(unescaped(b"\\ "), None);
    assert_eq!(unescaped(b"a\\"), None);
    assert_eq!(unescaped(b"\\256"), None);
    assert_eq!(unescaped(b"\""), None);
    assert_eq!(unescaped(b"\\\n   y"), Some(vec![b'y']));
    assert_eq!(unescaped(b"\\\rz"), Some(vec![b'\r']));
    assert_eq!(unescaped(b"\\\r"), None);
}
