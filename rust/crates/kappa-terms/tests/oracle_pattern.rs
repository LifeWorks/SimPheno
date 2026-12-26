//! Phase 3c (Pattern, Navigation, Pattern_compiler) vs OCaml.
//!
//! * Round trip: for every corpus `.ka` file in both syntaxes, the `compile`
//!   command's `dump_cc` (`Pattern.Env.to_yojson`) must survive
//!   `Env::of_yojson` + `to_yojson` byte for byte, and the `recogn_nav` of
//!   every CC recomputed by the reader is compared with OCaml's
//!   (`model_extra`).
//! * Construction: the `cc_build` oracle command feeds the variables' and
//!   observables' mixtures and every rule of the file (from `ast_compiled`)
//!   through `Pattern_compiler`, finalizes with each sharing level, and dumps
//!   CC ids, events, transformations, `Env.to_yojson`, `Env.print`, stats and
//!   `recogn_nav`; the Rust port must give the same bytes.
//! * Fuzz: random LKappa rules and mixtures over corpus signatures.
//!
//! The oracle is the patched `kappa_oracle` of `$KNOWN_DIFFS_PATCHED_BIN`
//! when its `PATCHES` lists UB-15 (dev/oracle/known_diffs/UB-15.patch,
//! shared port arrays in `find_implicit_infos`), else the unpatched one;
//! then the fuzz cases where OCaml stops with "Link N is problematic" on a
//! rule of the UB-15 shape ([`ub15_shape`]) and Rust differs are counted as
//! `known_ub15` instead of failing.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

mod common;

use kappa_ds::error::KappaError;
use kappa_ds::json::{esc_bytes, Json};
use kappa_ds::json_read::{member, parse, to_string};
use kappa_ds::loc::Loc;
use kappa_ds::operator::RevDep;
use kappa_sitegraph::counters_info;
use kappa_sitegraph::navigation;
use kappa_sitegraph::signature::Signatures;
use kappa_terms::contact_map::{self, ContactMap};
use kappa_terms::instantiation::{event_to_json, test_to_json};
use kappa_terms::lkappa::{self, Link as L, RuleAgent, RuleInternal, Switching};
use kappa_terms::matching::Place;
use kappa_terms::pattern::{self, rev_dep_of_yojson, rev_dep_to_yojson, Env, PreEnv, SharingLevel};
use kappa_terms::pattern_compiler as pc;
use kappa_terms::raw_mixture;
use oracle_client::{skip_requested, Oracle};
use serde_json::json;
use std::path::PathBuf;
use std::rc::Rc;

fn diff(what: &str, ocaml: &str, rust: &str) -> String {
    let at = rust.bytes().zip(ocaml.bytes()).take_while(|(a, b)| a == b).count();
    let lo = at.saturating_sub(150);
    let ctx = |s: &str| s.get(lo..(at + 150).min(s.len())).unwrap_or("<non-char-boundary>").to_string();
    format!("{what}: differs at byte {at}\n  ocaml: {}\n  rust:  {}", ctx(ocaml), ctx(rust))
}

/// The patched `kappa_oracle` of `$KNOWN_DIFFS_PATCHED_BIN` when its
/// `PATCHES` lists UB-15 (and `KNOWN_DIFFS` is not `0`).
fn patched_oracle() -> Option<PathBuf> {
    let d = PathBuf::from(std::env::var_os("KNOWN_DIFFS_PATCHED_BIN")?);
    let ok = d.join("kappa_oracle").exists()
        && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0")
        && std::fs::read_to_string(d.join("PATCHES")).is_ok_and(|p| p.lines().any(|l| l.trim() == "UB-15"));
    ok.then(|| d.join("kappa_oracle"))
}

fn spawn() -> Option<Oracle> {
    let o = match patched_oracle() {
        Some(p) => Oracle::spawn_path(p),
        None => Oracle::spawn(),
    };
    match o {
        Ok(o) => Some(o),
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            None
        }
        Err(e) => panic!("{e}"),
    }
}

// ---------------------------------------------------------------------------
// The Rust twin of the `cc_build` oracle command
// ---------------------------------------------------------------------------

struct Inputs {
    sigs: String,
    contact_map: String,
    counters_info: String,
    filenames: Vec<String>,
}

#[derive(Clone)]
struct Item {
    mixture: bool,
    rule: String,
    origin: Option<RevDep>,
}

fn exn_json(e: &KappaError) -> Json {
    match e {
        KappaError::MalformedDecl(m, l) => {
            Json::List(vec![Json::str("Malformed_Decl"), Json::str(esc_bytes(m)), Json::str(esc_bytes(&ocaml_compat::ostr::to_bytes(&l.to_ocaml_string())))])
        }
        KappaError::InternalError(m, l) => {
            Json::List(vec![Json::str("Internal_Error"), Json::str(esc_bytes(m)), Json::str(esc_bytes(&ocaml_compat::ostr::to_bytes(&l.to_ocaml_string())))])
        }
        e => Json::List(vec![Json::str("exn"), Json::str(e.to_string())]),
    }
}

fn origin_json(o: &Option<RevDep>) -> Json {
    o.as_ref().map_or(Json::Null, rev_dep_to_yojson)
}

fn ccs_json(ccs: &[(usize, Rc<pattern::Cc>)]) -> Json {
    Json::List(ccs.iter().map(|(id, _)| Json::Int(*id as i64)).collect())
}

fn rust_cc_build(inp: &Inputs, sharing: &str, items: &[Item]) -> Json {
    let names: Vec<Rc<str>> = inp.filenames.iter().map(|s| Rc::from(s.as_str())).collect();
    let sigs = Rc::new(Signatures::of_json(&parse(&inp.sigs).unwrap()).unwrap());
    let cm: ContactMap = contact_map::of_yojson(&parse(&inp.contact_map).unwrap()).unwrap();
    let ci = Rc::new(counters_info::of_yojson(&names, &parse(&inp.counters_info).unwrap()).unwrap());
    let sharing = match sharing {
        "none" => SharingLevel::NoSharing,
        "max" => SharingLevel::MaxSharing,
        _ => SharingLevel::CompatiblePatterns,
    };
    let pj = |p: &Place| p.to_yojson();
    let mut results = Vec::new();
    let run = |results: &mut Vec<Json>| -> Result<Vec<(String, Json)>, KappaError> {
        let mut preenv = PreEnv::empty(sigs.clone(), ci.clone());
        for it in items {
            let (_, rule) = lkappa::rule_of_json(&names, &parse(&it.rule).unwrap()).unwrap();
            if it.mixture {
                let (p2, l) = pc::connected_components_sum_of_ambiguous_mixture(false, &cm, preenv, it.origin, &rule.r_mix)?;
                preenv = p2;
                results.push(Json::List(
                    l.iter()
                        .map(|(ccs, tests)| {
                            Json::List(vec![
                                ccs_json(ccs),
                                Json::List(tests.iter().map(|l| Json::List(l.iter().map(|t| test_to_json(&pj, t)).collect())).collect()),
                            ])
                        })
                        .collect(),
                ));
            } else {
                let (rules, p2, o2) =
                    pc::connected_components_sum_of_ambiguous_rule(false, &cm, preenv, it.origin, &rule.r_mix, &rule.r_created)?;
                preenv = p2;
                let tr = |l: &[kappa_terms::primitives::transformation::Transformation<Place>]| {
                    Json::List(l.iter().map(|t| t.to_yojson()).collect())
                };
                results.push(Json::assoc(vec![
                    (
                        "rules",
                        Json::List(
                            rules
                                .iter()
                                .map(|r| {
                                    Json::List(vec![
                                        origin_json(&r.origin),
                                        ccs_json(&r.ccs),
                                        event_to_json(&pj, &r.event),
                                        tr(&r.removed),
                                        tr(&r.added),
                                        Json::Bool(r.fresh_only),
                                    ])
                                })
                                .collect(),
                        ),
                    ),
                    ("origin", origin_json(&o2)),
                ]));
            }
        }
        let (env, stat) = pattern::finalize(false, sharing, preenv, &cm)?;
        let mut pr_err = None;
        let printed = ocaml_compat_print(&env, &mut pr_err);
        if let Some(e) = pr_err {
            return Err(e);
        }
        Ok(vec![
            ("env".into(), Json::str(env.to_yojson()?.to_compact_string())),
            ("stat".into(), Json::List(vec![Json::Int(stat.stat_nodes as i64), Json::Int(stat.stat_nav_steps as i64)])),
            ("print".into(), Json::str(esc_bytes(&printed))),
            ("recogn_nav".into(), Json::List(env.domain.iter().map(|p| navigation::to_yojson(&p.content.recogn_nav)).collect())),
        ])
    };
    let out = match run(&mut results) {
        Ok(o) => o,
        Err(e) => vec![("error".into(), exn_json(&e))],
    };
    let mut l = vec![("results".to_string(), Json::List(results))];
    l.extend(out);
    Json::Assoc(l)
}

fn ocaml_compat_print(env: &Env, err: &mut Option<KappaError>) -> Vec<u8> {
    ocaml_compat_asprint(|f| {
        if let Err(e) = env.print(f, false) {
            *err = Some(e);
        }
    })
}

fn ocaml_compat_asprint(pr: impl FnOnce(&mut ocaml_compat_format::Formatter)) -> Vec<u8> {
    ocaml_compat_format::asprint(pr)
}

use ocaml_compat::format as ocaml_compat_format;

fn oracle_req(inp: &Inputs, sharing: &str, items: &[Item]) -> serde_json::Value {
    json!({
        "cmd": "cc_build",
        "sigs": inp.sigs,
        "contact_map": inp.contact_map,
        "counters_info": inp.counters_info,
        "filenames": inp.filenames,
        "sharing": sharing,
        "items": items.iter().map(|it| json!({
            "kind": if it.mixture { "mixture" } else { "rule" },
            "rule": it.rule,
            "origin": serde_json::from_str::<serde_json::Value>(&origin_json(&it.origin).to_compact_string()).unwrap(),
        })).collect::<Vec<_>>(),
    })
}

#[derive(Default, Debug)]
struct Stats {
    cases: usize,
    identical: usize,
    errors: usize,
    exn_kind_only: usize,
    /// differing fuzz cases explained by UB-15 (unpatched oracle only)
    known_ub15: usize,
}

/// UB-15 (dev/oracle/known_diffs/UB-15.patch): the unpatched OCaml can only
/// differ on a mixture with an `LNK_SOME` port of two or more contact-map
/// partners followed by an agent with an `LNK_TYPE` port (that agent's
/// array is shared by the branches of the fork).
fn ub15_shape(cm: &ContactMap, m: &[RuleAgent]) -> bool {
    m.iter().enumerate().any(|(i, a)| {
        a.ra_ports.iter().enumerate().any(|(k, ((l, _), _))| {
            matches!(l, L::LnkSome) && cm.get(a.ra_type).and_then(|s| s.get(k)).is_some_and(|s| s.1.len() >= 2)
        }) && m[i + 1..].iter().any(|b| b.ra_ports.iter().any(|((l, _), _)| matches!(l, L::LnkType(..))))
    })
}

/// Compare an oracle `cc_build` answer with the Rust one. `exn` errors
/// (Assert_failure, ...) are compared on their kind only.
fn compare(tag: &str, ocaml_line: &str, rust: &Json, stats: &mut Stats, failures: &mut Vec<String>) {
    stats.cases += 1;
    let o = parse(ocaml_line).unwrap_or_else(|e| panic!("{tag}: {e}: {ocaml_line}"));
    if let Ok(Json::String(s)) = member("error", &o) {
        failures.push(format!("{tag}: oracle failure {s}"));
        return;
    }
    let r = rust.to_compact_string();
    if o.to_compact_string() == r {
        stats.identical += 1;
        if member("error", &o).map(|e| *e != Json::Null).unwrap_or(false) {
            stats.errors += 1;
        }
        return;
    }
    // exn: compare everything but the message
    let strip = |j: &Json| -> Option<String> {
        let Json::Assoc(l) = j else { return None };
        let mut l = l.clone();
        for (k, v) in l.iter_mut() {
            if k == "error" {
                if let Json::List(e) = v {
                    if e.first() == Some(&Json::str("exn")) {
                        *v = Json::str("exn");
                    }
                }
            }
        }
        Some(Json::Assoc(l).to_compact_string())
    };
    if let (Some(a), Some(b)) = (strip(&o), strip(rust)) {
        if a == b {
            stats.identical += 1;
            stats.errors += 1;
            stats.exn_kind_only += 1;
            return;
        }
    }
    failures.push(diff(tag, &o.to_compact_string(), &r));
}

// ---------------------------------------------------------------------------
// Items of a compiled file
// ---------------------------------------------------------------------------

const RULE_TEMPLATE_HEAD: &str = r#"{"guard":null,"mixture":"#;
const RULE_TEMPLATE_TAIL: &str = r#","delta_tokens":[],"rate":{"val":0},"unary_rate":null,"edit_style":false}"#;

fn rule_text(mixture: &Json, created: &Json) -> String {
    format!(
        "{RULE_TEMPLATE_HEAD}{},\"created\":{}{RULE_TEMPLATE_TAIL}",
        mixture.to_compact_string(),
        created.to_compact_string()
    )
}

fn mixtures_in(j: &Json, out: &mut Vec<Json>) {
    match j {
        Json::List(l) => {
            if l.len() == 2 && l[0] == Json::str("MIX") {
                out.push(l[1].clone());
            }
            for x in l {
                mixtures_in(x, out);
            }
        }
        Json::Assoc(l) => {
            for (_, x) in l {
                mixtures_in(x, out);
            }
        }
        _ => {}
    }
}

fn items_of(ac: &Json) -> (Inputs, Vec<Item>) {
    let result = member("result", ac).unwrap();
    let Json::List(fnames) = member("filenames", result).unwrap() else { panic!() };
    let inp = Inputs {
        sigs: member("agents_sig", ac).unwrap().to_compact_string(),
        contact_map: member("contact_map", ac).unwrap().to_compact_string(),
        counters_info: member("counters_info", ac).unwrap().to_compact_string(),
        filenames: fnames.iter().map(|f| to_string(f).unwrap()).collect(),
    };
    let mut items = Vec::new();
    let Json::List(vars) = member("variables", result).unwrap() else { panic!() };
    for (i, v) in vars.iter().enumerate() {
        let mut ms = Vec::new();
        mixtures_in(v, &mut ms);
        for m in ms {
            items.push(Item { mixture: true, rule: rule_text(&m, &Json::List(vec![])), origin: Some(RevDep::Alg(i as i64)) });
        }
    }
    let Json::List(rules) = member("rules", result).unwrap() else { panic!() };
    for (k, r) in rules.iter().enumerate() {
        let Json::List(p) = r else { panic!() };
        let rj = &p[1];
        items.push(Item {
            mixture: false,
            rule: rule_text(member("mixture", rj).unwrap(), member("created", rj).unwrap()),
            origin: Some(RevDep::Rule(k as i64)),
        });
    }
    let mut ms = Vec::new();
    mixtures_in(member("observables", result).unwrap(), &mut ms);
    for m in ms {
        items.push(Item { mixture: true, rule: rule_text(&m, &Json::List(vec![])), origin: None });
    }
    (inp, items)
}

// ---------------------------------------------------------------------------
// Corpus test
// ---------------------------------------------------------------------------

const MAX_SHARING_ITEMS: usize = 2000;

fn run_corpus() {
    let Some(mut oracle) = spawn() else { return };
    let root = common::repo_root();
    let files = common::corpus();
    assert!(files.len() > 100);
    let mut failures = Vec::new();
    let mut st = Stats::default();
    let (mut rt_ok, mut nav_same, mut nav_diff, mut nav_files_diff, mut dumps) = (0, 0, 0, 0, 0);
    let mut max_skipped = 0;
    for syntax in [4, 3] {
        for rel in &files {
            let tag = format!("v{syntax} {rel}");
            let line = match oracle.call_raw(&json!({"cmd": "compile", "syntax": syntax, "files": [root.join(rel)]})) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("{tag}: oracle: {e}");
                    oracle = spawn().unwrap();
                    continue;
                }
            };
            let resp = parse(&line).unwrap();
            if member("error", &resp).unwrap() != &Json::Null {
                oracle = spawn().unwrap();
            }
            // round trip of dump_cc
            if let Ok(Json::String(dump)) = member("dump_cc", &resp) {
                dumps += 1;
                let env = Env::of_yojson(&parse(dump).unwrap()).unwrap_or_else(|e| panic!("{tag}: {e}"));
                let back = env.to_yojson().unwrap().to_compact_string();
                if &back == dump {
                    rt_ok += 1;
                } else {
                    failures.push(diff(&format!("{tag} dump_cc round trip"), dump, &back));
                }
                let Json::List(navs) = member("recogn_nav", member("model_extra", &resp).unwrap()).unwrap() else { panic!() };
                assert_eq!(navs.len(), env.domain.len(), "{tag}");
                // OCaml's own read-back must give the same navigations (and dump)
                let rb = parse(&oracle.call_raw(&json!({"cmd": "cc_readback", "env": dump})).unwrap()).unwrap();
                let rust_navs = Json::List(env.domain.iter().map(|p| navigation::to_yojson(&p.content.recogn_nav)).collect());
                let ocaml_navs = member("recogn_nav", &rb).unwrap();
                if *ocaml_navs != rust_navs {
                    failures.push(diff(&format!("{tag} read-back recogn_nav"), &ocaml_navs.to_compact_string(), &rust_navs.to_compact_string()));
                }
                if member("env", &rb).unwrap() != &Json::str(back.as_str()) {
                    failures.push(format!("{tag}: OCaml read-back re-dump differs"));
                }
                let mut file_diff = false;
                for (p, n) in env.domain.iter().zip(navs) {
                    if navigation::to_yojson(&p.content.recogn_nav) == *n {
                        nav_same += 1;
                    } else {
                        nav_diff += 1;
                        file_diff = true;
                    }
                    // reconstruction_navigation is recogn_nav
                    assert_eq!(pattern::reconstruction_navigation(&p.content), &p.content.recogn_nav);
                }
                if file_diff {
                    nav_files_diff += 1;
                }
            }
            // construction
            let Ok(ac) = member("ast_compiled", &resp) else { continue };
            if *ac == Json::Null {
                continue;
            }
            let (inp, items) = items_of(ac);
            for sharing in ["none", "compat", "max"] {
                // OCaml's Max_sharing finalize is far too slow on the
                // generated 10k-rule benchmarks (n_phos_sites_10: > 20 min).
                if sharing == "max" && items.len() > MAX_SHARING_ITEMS {
                    max_skipped += 1;
                    continue;
                }
                let tag = format!("{tag} cc_build[{sharing}]");
                if std::env::var_os("PATTERN_PROGRESS").is_some() {
                    eprintln!("start {tag} ({} items)", items.len());
                }
                let ol = oracle.call_raw(&oracle_req(&inp, sharing, &items)).unwrap();
                let r = rust_cc_build(&inp, sharing, &items);
                compare(&tag, &ol, &r, &mut st, &mut failures);
            }
        }
    }
    // UB-17 (fixed): with an oracle holding the fix the dump carries the
    // per-type node order where the reader cannot rebuild it, so every
    // read-back CC has OCaml's original recogn_nav; the unpatched oracle's
    // dump has no such field (of_yojson reorders nodes_by_type)
    let ub17 = patched_oracle().is_some_and(|p| {
        std::fs::read_to_string(p.with_file_name("PATCHES")).is_ok_and(|l| l.lines().any(|l| l.trim() == "UB-17"))
    });
    eprintln!(
        "dump_cc: {dumps} envs, {rt_ok} byte-identical round trips; recogn_nav recomputed by Env.of_yojson: \
         {nav_same} CCs equal to OCaml's original, {nav_diff} differ (in {nav_files_diff} files; oracle with UB-17: {ub17}; \
         all equal to OCaml's own read-back); cc_build: {st:?}, {max_skipped} max-sharing runs skipped (> {MAX_SHARING_ITEMS} items)"
    );
    if ub17 {
        assert_eq!(nav_diff, 0, "UB-17: a read-back CC lost its recogn_nav");
    }
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.iter().take(30).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn pattern_corpus_matches_ocaml() {
    std::thread::Builder::new().stack_size(512 << 20).spawn(run_corpus).unwrap().join().unwrap();
}

// ---------------------------------------------------------------------------
// Fuzz
// ---------------------------------------------------------------------------

struct Sig {
    /// per agent type: per site, number of internal states
    sites: Vec<Vec<usize>>,
}

fn rand_switch(g: &mut common::SplitMix, link_ids: &mut i64) -> Switching {
    match g.below(10) {
        0 => Switching::Erased,
        1 => Switching::Freed,
        2 => {
            *link_ids += 1;
            Switching::Linked(*link_ids)
        }
        _ => Switching::Maintained,
    }
}

fn random_rule(g: &mut common::SplitMix, s: &Sig, maintained_only: bool) -> (Vec<RuleAgent>, Vec<raw_mixture::Agent>) {
    let n = 1 + g.below(4);
    let mut ags: Vec<RuleAgent> = Vec::new();
    let mut switches = 100i64;
    for _ in 0..n {
        let ty = g.below(s.sites.len());
        let ar = s.sites[ty].len();
        let erased = !maintained_only && g.below(8) == 0;
        let mut ports = Vec::new();
        let mut ints = Vec::new();
        for site in 0..ar {
            let mut sw = if maintained_only { Switching::Maintained } else { rand_switch(g, &mut switches) };
            if erased {
                sw = Switching::Erased;
            }
            let l = match g.below(6) {
                0 => L::LnkFree,
                1 => L::LnkSome,
                2 => {
                    let t2 = g.below(s.sites.len());
                    let s2 = g.below(s.sites[t2].len().max(1));
                    L::LnkType(s2, t2)
                }
                3 => L::AnyFree,
                _ => L::LnkAny,
            };
            if matches!(l, L::LnkFree) && sw == Switching::Freed {
                sw = Switching::Maintained;
            }
            ports.push(((l, Loc::dummy()), sw));
            let nst = s.sites[ty][site];
            ints.push(if nst == 0 || g.below(3) == 0 {
                if nst > 0 && !maintained_only && g.below(4) == 0 {
                    RuleInternal::IAnyChanged(g.below(nst))
                } else {
                    RuleInternal::IAny
                }
            } else {
                let a = g.below(nst);
                let b = if maintained_only || g.below(2) == 0 { a } else { g.below(nst) };
                if erased {
                    RuleInternal::IValErased(a)
                } else {
                    RuleInternal::IValChanged(a, b)
                }
            });
        }
        let syntax = (g.below(4) != 0).then(|| (ports.clone(), ints.clone()));
        ags.push(RuleAgent { ra_type: ty, ra_erased: erased, ra_ports: ports, ra_ints: ints, ra_syntax: syntax });
    }
    // links between random site pairs
    let mut next = 1i64;
    for _ in 0..g.below(4) {
        let a = g.below(ags.len());
        let b = g.below(ags.len());
        if ags[a].ra_ports.is_empty() || ags[b].ra_ports.is_empty() {
            continue;
        }
        let sa = g.below(ags[a].ra_ports.len());
        let sb = g.below(ags[b].ra_ports.len());
        if (a == b && sa == sb)
            || matches!(ags[a].ra_ports[sa].0 .0, L::LnkValue(..))
            || matches!(ags[b].ra_ports[sb].0 .0, L::LnkValue(..))
        {
            continue;
        }
        let (ta, tb) = (ags[a].ra_type, ags[b].ra_type);
        ags[a].ra_ports[sa].0 .0 = L::LnkValue(next, (sb, tb));
        ags[b].ra_ports[sb].0 .0 = L::LnkValue(next, (sa, ta));
        next += 1;
    }
    // pair the `Linked` switches (an unpaired one is a dangling link); keep
    // an odd one in 1 case out of 8 to still reach that error
    let mut linked: Vec<(usize, usize)> = Vec::new();
    for (a, ag) in ags.iter().enumerate() {
        for (k, p) in ag.ra_ports.iter().enumerate() {
            if matches!(p.1, Switching::Linked(_)) {
                linked.push((a, k));
            }
        }
    }
    if linked.len() % 2 == 1 && g.below(8) != 0 {
        let (a, k) = linked.pop().unwrap();
        ags[a].ra_ports[k].1 = Switching::Maintained;
    }
    for (n, (a, k)) in linked.into_iter().enumerate() {
        ags[a].ra_ports[k].1 = Switching::Linked(50 + (n / 2) as i64);
    }
    let mut created = Vec::new();
    if !maintained_only {
        for _ in 0..g.below(2) {
            let ty = g.below(s.sites.len());
            let ar = s.sites[ty].len();
            created.push(raw_mixture::Agent {
                a_type: ty,
                a_ports: (0..ar).map(|_| raw_mixture::Link::Free).collect(),
                a_ints: (0..ar).map(|k| (s.sites[ty][k] > 0).then(|| g.below(s.sites[ty][k]))).collect(),
            });
        }
    }
    (ags, created)
}

fn run_fuzz() {
    let Some(mut oracle) = spawn() else { return };
    let patched = patched_oracle().is_some();
    eprintln!("fuzz oracle: {}", if patched { "patched (UB-15)" } else { "unpatched (UB-15 cases counted as known_ub15)" });
    let root = common::repo_root();
    // a few corpus models with sites and links, for their signatures and contact maps
    let mut bases: Vec<(Inputs, Sig)> = Vec::new();
    for rel in common::corpus() {
        if bases.len() >= 12 {
            break;
        }
        let Ok(line) = oracle.call_raw(&json!({"cmd": "compile", "syntax": 4, "files": [root.join(&rel)]})) else {
            oracle = spawn().unwrap();
            continue;
        };
        let resp = parse(&line).unwrap();
        let Ok(ac) = member("ast_compiled", &resp) else {
            oracle = spawn().unwrap();
            continue;
        };
        if *ac == Json::Null || member("error", &resp).unwrap() != &Json::Null {
            oracle = spawn().unwrap();
            continue;
        }
        let (inp, _) = items_of(ac);
        let sigs = Signatures::of_json(&parse(&inp.sigs).unwrap()).unwrap();
        if sigs.size() < 2 || sigs.max_arity() < 2 {
            continue;
        }
        let sites = (0..sigs.size())
            .map(|t| (0..sigs.arity(t).unwrap()).map(|s| sigs.internal_states_number(t, s).unwrap()).collect())
            .collect::<Vec<Vec<usize>>>();
        if sites.iter().any(|v| v.is_empty()) {
            continue;
        }
        bases.push((inp, Sig { sites }));
    }
    assert!(bases.len() >= 3, "too few fuzz bases");
    let mut g = common::SplitMix(0x005e_edcc);
    let mut st = Stats::default();
    let mut failures = Vec::new();
    let files = vec![String::new()];
    for case in 0..3000 {
        let (inp, s) = &bases[g.below(bases.len())];
        let mut items = Vec::new();
        let cm: ContactMap = contact_map::of_yojson(&parse(&inp.contact_map).unwrap()).unwrap();
        let mut shape = false;
        for k in 0..1 + g.below(5) {
            let mixture = g.below(4) == 0;
            let (m, c) = random_rule(&mut g, s, mixture);
            shape |= ub15_shape(&cm, &m);
            let rule = rule_text(&lkappa::rule_mixture_to_json(&files, &m), &raw_mixture::to_json(&c));
            let origin = match g.below(3) {
                0 => None,
                1 => Some(RevDep::Alg(k as i64)),
                _ => Some(RevDep::Rule(k as i64)),
            };
            items.push(Item { mixture, rule, origin });
        }
        let sharing = ["none", "compat", "max"][g.below(3)];
        let req = oracle_req(inp, sharing, &items);
        let ol = match oracle.call_raw(&req) {
            Ok(l) => l,
            Err(e) => {
                failures.push(format!("case {case}: oracle {e}"));
                oracle = spawn().unwrap();
                continue;
            }
        };
        let r = rust_cc_build(inp, sharing, &items);
        let mut f = Vec::new();
        compare(&format!("fuzz case {case} [{sharing}]"), &ol, &r, &mut st, &mut f);
        if !f.is_empty() && !patched && shape && ol.contains(" is problematic! ") {
            st.known_ub15 += 1;
        } else {
            failures.extend(f);
        }
        let _ = rev_dep_of_yojson;
    }
    eprintln!("fuzz: {st:?}");
    assert!(failures.is_empty(), "{} failures:\n{}", failures.len(), failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn pattern_fuzz_matches_ocaml() {
    std::thread::Builder::new().stack_size(512 << 20).spawn(run_fuzz).unwrap().join().unwrap();
}
