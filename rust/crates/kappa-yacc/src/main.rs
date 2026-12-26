//! `kappa-yacc`: regenerates `kappa-grammar`'s parse tables and token
//! enums from `kappa-grammar/grammar/*.mly`.
//!
//! ```text
//! cargo run -p kappa-yacc            # rewrite the modules that changed
//! cargo run -p kappa-yacc -- --check # exit 1 if a module is out of date
//! cargo run -p kappa-yacc -- --dump FILE.mly  # actions per state, for review
//! cargo run -p kappa-yacc -- --tables FILE.mly # a tables module on stdout
//! ```

use std::process::ExitCode;

fn dump(path: &str) -> Result<(), String> {
    let text = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
    let g = kappa_yacc::generate(&text)?;
    let gr = &g.grammar;
    let a = &g.automaton;
    for (i, acts) in a.parser.iter().enumerate() {
        println!("state {i} (defred {})", a.defred[i]);
        for p in acts {
            let what = if p.action_code == kappa_yacc::lr::SHIFT { "shift" } else { "reduce" };
            println!(
                "  {} {} {}{}",
                gr.symbol_name[p.symbol],
                what,
                p.number,
                match p.suppressed {
                    0 => "",
                    1 => " (conflict)",
                    _ => " (precedence)",
                }
            );
        }
    }
    if let Some(r) = kappa_yacc::conflict_report(&g) {
        eprintln!("{r}");
    }
    Ok(())
}

fn run(args: &[String]) -> Result<bool, String> {
    if args.first().map(String::as_str) == Some("--dump") {
        let path = args.get(1).ok_or("--dump needs a grammar file")?;
        dump(path)?;
        return Ok(true);
    }
    if args.first().map(String::as_str) == Some("--tables") {
        let path = args.get(1).ok_or("--tables needs a grammar file")?;
        let text = std::fs::read(path).map_err(|e| format!("{path}: {e}"))?;
        let g = kappa_yacc::generate(&text)?;
        let rules = kappa_yacc::reader::rule_list(&g.grammar);
        print!("{}", kappa_yacc::emit::tables_rs(path, &g.tables, &rules));
        if let Some(r) = kappa_yacc::conflict_report(&g) {
            eprintln!("{r}");
        }
        return Ok(true);
    }
    let check = args.first().map(String::as_str) == Some("--check");
    let dir = kappa_yacc::kappa_grammar_dir();
    let mut up_to_date = true;
    for t in &kappa_yacc::TARGETS {
        for (rel, contents) in kappa_yacc::render(&dir, t)? {
            let path = dir.join(rel);
            let old = std::fs::read_to_string(&path).unwrap_or_default();
            if old == contents {
                continue;
            }
            up_to_date = false;
            if check {
                eprintln!("{rel} is out of date (run cargo run -p kappa-yacc)");
            } else {
                std::fs::write(&path, contents).map_err(|e| format!("{}: {e}", path.display()))?;
                eprintln!("wrote {rel}");
            }
        }
    }
    Ok(up_to_date || !check)
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(e) => {
            eprintln!("kappa-yacc: {e}");
            ExitCode::from(2)
        }
    }
}
