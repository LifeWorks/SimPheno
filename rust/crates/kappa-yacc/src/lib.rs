//! `kappa-yacc`: a Rust port of the table construction of ocamlyacc
//! (OCaml 4.14.2, itself Berkeley Yacc), so `kappa-grammar`'s parse
//! tables can be regenerated from the grammar files without OCaml.
//!
//! The port follows the C sources step by step (reader, LR(0) states,
//! DeRemer–Pennello lookaheads, conflict resolution, default reductions,
//! table packing) and keeps every order the C code depends on, so the
//! tables are byte-identical to ocamlyacc's, not just equivalent. The test
//! `tests/regen.rs` regenerates the checked-in `kappa-grammar` modules
//! from `kappa-grammar/grammar/*.mly` and compares them.

pub mod emit;
pub mod lr;
pub mod pack;
pub mod reader;

use std::path::{Path, PathBuf};

/// Everything ocamlyacc computes for one grammar.
pub struct Generated {
    pub grammar: reader::Grammar,
    pub automaton: lr::Automaton,
    pub tables: pack::Tables,
}

/// Reads and builds a grammar (`reader(); lr0(); lalr(); make_parser();`
/// and the tables of `output()`).
pub fn generate(text: &[u8]) -> Result<Generated, String> {
    let grammar = reader::read(text).map_err(|e| e.to_string())?;
    let automaton = lr::build(&grammar);
    let tables = pack::tables(&grammar, &automaton).map_err(|e| e.0)?;
    Ok(Generated { grammar, automaton, tables })
}

/// ocamlyacc's conflict report (`total_conflicts`), `None` if none.
pub fn conflict_report(g: &Generated) -> Option<String> {
    let (sr, rr) = (g.automaton.sr_total, g.automaton.rr_total);
    if sr + rr == 0 {
        return None;
    }
    let mut s = String::new();
    match sr {
        0 => {}
        1 => s.push_str("1 shift/reduce conflict"),
        n => s.push_str(&format!("{n} shift/reduce conflicts")),
    }
    if sr > 0 && rr > 0 {
        s.push_str(", ");
    }
    match rr {
        0 => {}
        1 => s.push_str("1 reduce/reduce conflict"),
        n => s.push_str(&format!("{n} reduce/reduce conflicts")),
    }
    s.push('.');
    Some(s)
}

/// One grammar of `kappa-grammar` and the modules generated from it.
pub struct Target {
    /// Grammar file, relative to the `kappa-grammar` crate.
    pub mly: &'static str,
    pub tables: &'static str,
    pub tokens: &'static str,
    pub token_enum: &'static str,
}

pub const TARGETS: [Target; 2] = [
    Target {
        mly: "grammar/kappaParser.mly",
        tables: "src/tables3.rs",
        tokens: "src/tokens3.rs",
        token_enum: "Token",
    },
    Target {
        mly: "grammar/kparser4.mly",
        tables: "src/tables4.rs",
        tokens: "src/tokens4.rs",
        token_enum: "Token",
    },
];

/// The `kappa-grammar` crate directory (next to this crate).
pub fn kappa_grammar_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../kappa-grammar")
}

/// The generated modules of a target: `(path, contents)` for the tables
/// and the tokens, paths relative to the `kappa-grammar` crate.
pub fn render(dir: &Path, t: &Target) -> Result<Vec<(&'static str, String)>, String> {
    let path = dir.join(t.mly);
    let text = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
    let g = generate(&text).map_err(|e| format!("{}: {e}", t.mly))?;
    let rules = reader::rule_list(&g.grammar);
    let tables = emit::tables_rs(t.mly, &g.tables, &rules);
    let tokens = emit::tokens_rs(t.mly, &String::from_utf8_lossy(&text), t.token_enum)?;
    Ok(vec![(t.tables, tables), (t.tokens, tokens)])
}
