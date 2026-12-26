//! Phase 12: a process that analyses several models one after the other
//! (`KaSaAgent`: one `INIT` per model; the test harnesses that drive the
//! KaSa library) must give each model the answers it gets alone. KaSa's
//! state lives in thread-locals (configuration, mvbdu handlers, memo
//! tables, file registry); this runs the same agent session for each model
//! in a fresh thread and then all of them in one thread (one agent, and a
//! new agent per model), and compares every answer.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_grammar::driver::{parse_files_logged, Syntax};
use kasa::kasa_mpi::{Agent, Outcome};
use std::path::PathBuf;

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// (model, syntax): the models of the 11b symptom (protein2x5.ka after
/// dimer.ka) and models with bonds, polymers, counters and tokens
const MODELS: &[(&str, &str)] = &[
    ("tests/integration/CMSB_paper/dimer.ka", "3"),
    ("tests/integration/CMSB_paper/protein2x5.ka", "3"),
    ("examples/abc.ka", "4"),
    ("examples/poly.ka", "4"),
    ("examples/abc-by-tok.ka", "4"),
    ("tests/integration/compiler/counters_everywhere/counter_2.ka", "4"),
];

const QUERIES: &[&str] = &[
    r#""CONTACT_MAP""#,
    r#"["CONTACT_MAP", "High"]"#,
    r#""INFLUENCE_MAP""#,
    r#"["INFLUENCE_MAP", "Medium"]"#,
    r#""INFLUENCE_MAP_ALL_NODES""#,
    r#""INFLUENCE_MAP_ORIGINAL_NODE""#,
    r#""DEAD_RULES""#,
    r#""DEAD_AGENTS""#,
    r#""CONSTRAINTS""#,
    r#""POLYMERS""#,
    r#""NON_WEAKLY_REVERSIBLE_TRANSITIONS""#,
];

fn ast_json(file: &str, syntax: &str) -> String {
    let path = repo().join(file);
    let syntax = if syntax == "3" { Syntax::V3 } else { Syntax::V4 };
    let c = parse_files_logged(
        syntax,
        &[path.to_str().unwrap().to_string()],
        |f| std::fs::read(f).map_err(|e| e.to_string()),
        &mut |_| (),
    )
    .unwrap_or_else(|_| panic!("{file} does not parse"));
    kappa_grammar::ast::compil_to_json_string(&c)
}

/// the answers of one session on `model` (INIT, then every query)
fn session(agent: &mut Agent, model: &str, ast: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut ask = |agent: &mut Agent, id: usize, data: &str| {
        let msg = format!(r#"{{"id":{id},"data":{data}}}"#);
        match agent.on_message(msg.as_bytes()) {
            Outcome::Response(j) => out.push(format!("{model} {data}: {}", j.to_compact_string())),
            Outcome::Fatal(e) => out.push(format!("{model} {data}: FATAL {e}")),
        }
    };
    ask(agent, 1, &format!(r#"["INIT", {ast}]"#));
    for (i, q) in QUERIES.iter().enumerate() {
        ask(agent, i + 2, q);
    }
    out
}

/// what `KaSaAgent`'s `agent_main` sets up before its first message
fn agent_thread_init() {
    kasa::export_api::set_api_views(true);
    kappa_logging::channel::init_ocaml_channels();
}

fn in_thread<T: Send>(f: impl FnOnce() -> T + Send) -> T {
    std::thread::scope(|s| {
        std::thread::Builder::new().stack_size(1 << 30).spawn_scoped(s, f).unwrap().join().unwrap()
    })
}

#[test]
fn models_analysed_one_after_the_other_get_their_answers_alone() {
    let asts: Vec<(String, String)> =
        MODELS.iter().map(|(f, s)| (f.to_string(), ast_json(f, s))).collect();
    let fresh: Vec<Vec<String>> = asts
        .iter()
        .map(|(f, a)| {
            in_thread(|| {
                agent_thread_init();
                session(&mut Agent::new(), f, a)
            })
        })
        .collect();
    // one agent, every model (KaSaAgent)
    let one_agent: Vec<Vec<String>> = in_thread(|| {
        agent_thread_init();
        let mut agent = Agent::new();
        asts.iter().map(|(f, a)| session(&mut agent, f, a)).collect()
    });
    // a new agent per model, one thread (state outside the agent)
    let one_thread: Vec<Vec<String>> = in_thread(|| {
        agent_thread_init();
        asts.iter().map(|(f, a)| session(&mut Agent::new(), f, a)).collect()
    });
    // and in reverse order
    let reversed: Vec<Vec<String>> = in_thread(|| {
        agent_thread_init();
        let mut agent = Agent::new();
        let mut v: Vec<Vec<String>> = asts.iter().rev().map(|(f, a)| session(&mut agent, f, a)).collect();
        v.reverse();
        v
    });
    for (i, (f, _)) in asts.iter().enumerate() {
        for (what, got) in [("one agent", &one_agent), ("one thread", &one_thread), ("reversed", &reversed)] {
            for (a, b) in fresh[i].iter().zip(got[i].iter()) {
                assert_eq!(a, b, "{f}: {what} differs from a fresh thread");
            }
            assert_eq!(fresh[i].len(), got[i].len(), "{f}: {what}");
        }
    }
}
