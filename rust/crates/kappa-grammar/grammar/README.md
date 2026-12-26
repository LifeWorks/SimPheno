# Grammar sources

`kappaParser.mly` (syntax 3) and `kparser4.mly` (syntax 4) are copies of
`core/grammar/kappaParser.mly` and `core/grammar/kparser4.mly` (Phase 12).
`kappa-yacc` (`rust/crates/kappa-yacc`, a Rust port of ocamlyacc's table
construction) generates `src/tables3.rs`, `src/tables4.rs`,
`src/tokens3.rs` and `src/tokens4.rs` from them:

    cargo run -p kappa-yacc              # rewrite the modules
    cargo run -p kappa-yacc -- --check   # exit 1 if one is out of date

The test `kappa-yacc/tests/regen.rs` checks that the checked-in modules are
what the generator makes, byte for byte. The semantic actions of the
grammar are hand-written in `src/parser3.rs` and `src/parser4.rs` (rule
numbers as in `RULES`); a grammar change needs matching action changes
there.
