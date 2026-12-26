//! The checked-in parse tables and token enums of `kappa-grammar` are what
//! `kappa-yacc` generates from `kappa-grammar/grammar/*.mly`, byte for byte
//! (the tables were first made by ocamlyacc; see the crate doc).

#[test]
fn checked_in_modules_are_regenerated_byte_identically() {
    let dir = kappa_yacc::kappa_grammar_dir();
    let mut stale = Vec::new();
    for t in &kappa_yacc::TARGETS {
        for (rel, contents) in kappa_yacc::render(&dir, t).expect("generate") {
            let old = std::fs::read_to_string(dir.join(rel)).expect("read checked-in module");
            if old != contents {
                stale.push(rel);
            }
        }
    }
    assert!(stale.is_empty(), "out of date: {stale:?} (run `cargo run -p kappa-yacc`)");
}

#[test]
fn conflicts_are_the_ones_ocamlyacc_reports() {
    // `ocamlyacc` 4.14.2 on these grammars reports no conflict.
    let dir = kappa_yacc::kappa_grammar_dir();
    for t in &kappa_yacc::TARGETS {
        let text = std::fs::read(dir.join(t.mly)).expect("read grammar");
        let g = kappa_yacc::generate(&text).expect("generate");
        assert_eq!(kappa_yacc::conflict_report(&g), None, "{}", t.mly);
    }
}
