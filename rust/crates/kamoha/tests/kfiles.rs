//! Pins of the upstream catalog quirks reproduced by `kamoha::kfiles`
//! (UB-144, UB-145) and of `Scanf.unescaped` (the `--delimiter` option).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kamoha::kfiles::Catalog;

fn ids(c: &Catalog) -> Vec<(i64, String)> {
    c.catalog().into_iter().map(|i| (i.position, i.id)).collect()
}

#[test]
fn ub145_refused_create_records_the_file() {
    let mut c = Catalog::create();
    assert!(c.file_create(0, "a", "A".into()).unwrap().is_ok());
    let r = c.file_create(0, "b", "B".into()).unwrap();
    assert_eq!(r, Err("Slot 0 is not available. There is already a".to_string()));
    assert_eq!(c.file_get("b"), Ok(("B".to_string(), 0)));
    assert!(c.file_delete("b").unwrap().is_ok());
    assert!(ids(&c).is_empty());
    assert_eq!(c.file_get("a"), Ok(("A".to_string(), 0)));
}

#[test]
fn ub145_refused_move_loses_the_slot() {
    let mut c = Catalog::create();
    c.file_create(0, "a", "A".into()).unwrap().unwrap();
    c.file_create(1, "b", "B".into()).unwrap().unwrap();
    let r = c.file_move(1, "a").unwrap();
    assert_eq!(r, Err("Slot 1 is not available. There is already b".to_string()));
    assert_eq!(ids(&c), vec![(1, "b".to_string())]);
    assert_eq!(c.file_get("a"), Ok(("A".to_string(), 1)));
}

#[test]
fn ub144_negative_positions() {
    let mut c = Catalog::create();
    // -2^62 aliases slot 0
    c.file_create(-4611686018427387904, "a", "A".into()).unwrap().unwrap();
    assert_eq!(ids(&c), vec![(0, "a".to_string())]);
    assert_eq!(c.file_get("a"), Ok(("A".to_string(), -4611686018427387904)));
    // -2^61 is slot 0 too: taken
    let r = c.file_create(-2305843009213693952, "b", "B".into()).unwrap();
    assert!(r.is_err());
    // -1 reads the array header: a segmentation fault
    assert!(c.file_create(-1, "c", "C".into()).is_err());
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
