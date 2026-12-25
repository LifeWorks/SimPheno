//! Phase 4a gate: `Edges` (and `Snapshot`/`User_graph` JSON through
//! `species`/`snapshot`) vs the oracle's `sitegraph` command. Random op
//! sequences over corpus signatures, valid and invalid operations: every
//! result (or exception) and the `lockstep_hash` after every op must match.
//! `KAPPA_EDGES_SEQS` sets the number of sequences (default 5000).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

mod common;

use common::*;
use kappa_grammar::driver::Syntax;
use kappa_grammar::pipeline::{compile, Options};
use oracle_client::{skip_requested, Oracle};
use serde_json::json;

fn signatures() -> Vec<kappa_sitegraph::signature::Signatures> {
    let mut out = Vec::new();
    for f in corpus() {
        if std::fs::metadata(&f).map(|m| m.len() > 30_000).unwrap_or(true) {
            continue;
        }
        let st = compile(std::slice::from_ref(&f), &Options::new(Syntax::V4));
        if let Some(m) = st.model {
            if m.signatures().size() > 0 {
                out.push(m.signatures().clone());
            }
        }
        if out.len() >= 40 {
            break;
        }
    }
    out
}

#[test]
fn edges_fuzz_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let sigs = signatures();
    assert!(!sigs.is_empty());
    let n: usize = std::env::var("KAPPA_EDGES_SEQS").ok().and_then(|s| s.parse().ok()).unwrap_or(5000);
    let mut o = Oracle::spawn().unwrap();
    let mut g = SplitMix(0x4a);
    let mut nops = 0;
    let mut stats: std::collections::BTreeMap<String, usize> = Default::default();
    for k in 0..n {
        let s = &sigs[k % sigs.len()];
        let ccs = g.chance(80);
        let mut ctx = Ctx::new(s, None, ccs, &[k as i64]);
        let mut rec = Rec { ctx: &mut ctx, ops: Vec::new(), res: Vec::new(), safe: false };
        let len = 20 + g.below(80);
        // invalid mutations make OCaml's graph outdated for good: only
        // allow them in the last part of some sequences
        let invalid_from = if g.chance(40) { len * 4 / 5 } else { usize::MAX };
        let ub19_before = common::UB19_SKIPPED.load(std::sync::atomic::Ordering::Relaxed);
        while rec.ops.len() < len {
            // a `species` on a cyclic counter chain (UB-19) was kept out of
            // the oracle sequence, but it left Rust's cc cache marked (as
            // OCaml's would be: no `Cache.reset` on the exception): the two graphs
            // now differ (a later `snapshot` skips the marked nodes in Rust
            // only), so the sequence ends here
            if common::UB19_SKIPPED.load(std::sync::atomic::Ordering::Relaxed) != ub19_before {
                break;
            }
            match g.below(100) {
                0..=44 => rec.mutate(&mut g),
                45..=49 if rec.ops.len() >= invalid_from => rec.invalid(&mut g),
                45..=49 => rec.invalid_query(&mut g),
                _ => rec.query(&mut g),
            }
        }
        let req = json!({"cmd": "sitegraph", "sig": sig_text(s), "ccs": ccs, "seed": [k], "ops": rec.ops});
        if std::env::var("KAPPA_EDGES_DUMP").ok().and_then(|s| s.parse::<usize>().ok()) == Some(k) {
            eprintln!("{req}");
        }
        let ans = o.call(&req).unwrap();
        compare(&format!("seq {k}"), &rec.ops, &rec.res, &ans);
        nops += rec.ops.len();
        for (op, r) in rec.ops.iter().zip(rec.res.iter()) {
            const TAGS: [&str; 9] = ["Invalid_argument", "Failure", "Not_found", "Internal_Error", "Malformed_Decl", "Assert_failure", "Undefined", "Clashing", "exn"];
            let tag = r[0][0].as_str().filter(|t| TAGS.contains(t) && !(r[0].as_array().unwrap().len() == 1 && op[0] == "species"));
            let kind = match tag {
                Some(t) => format!("{} {t}", op[0].as_str().unwrap()),
                None => format!("{} ok", op[0].as_str().unwrap()),
            };
            *stats.entry(kind).or_default() += 1;
        }
    }
    let ub19 = common::UB19_SKIPPED.load(std::sync::atomic::Ordering::Relaxed);
    eprintln!("edges fuzz: {n} sequences, {nops} ops over {} signatures; {stats:?}; {ub19} UB-19 ops kept out", sigs.len());
}
