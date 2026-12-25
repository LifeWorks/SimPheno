//! Regressions of the KaSimAgent deaths UB-25 (plot request out of range)
//! and UB-26 (bad `%def` value) (docs/rust-rewrite/UPSTREAM_BUGS.md, group
//! 10). The OCaml side (patched oracle) is compared by agent_compare.sh and
//! the probes of runs/11/ub25; these tests check the fixed Rust KaSimAgent
//! alone: the session goes on after the request (unfixed: `Fatal error:
//! exception ...`, exit 2, every later request lost).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_grammar::driver::{parse_sources_compil, Syntax};
use serde_json::Value;
use std::io::{Read, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

const D: u8 = 0x1e;

struct Agent {
    child: Child,
    stdin: ChildStdin,
    stdout: ChildStdout,
    buf: Vec<u8>,
}

impl Agent {
    fn new() -> Agent {
        let mut child = Command::new(env!("CARGO_BIN_EXE_KaSimAgent"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        Agent { child, stdin, stdout, buf: Vec::new() }
    }

    /// the answer to `{"id":id,"data":data}`; panics (with the agent's
    /// stderr) when the agent died
    fn ask(&mut self, id: i64, data: &str) -> Value {
        self.stdin.write_all(format!("{{\"id\":{id},\"data\":{data}}}").as_bytes()).unwrap();
        self.stdin.write_all(&[D]).unwrap();
        self.stdin.flush().unwrap();
        loop {
            if let Some(i) = self.buf.iter().position(|&b| b == D) {
                let r: Vec<u8> = self.buf.drain(..=i).collect();
                let j: Value = serde_json::from_slice(&r[..r.len() - 1]).unwrap();
                assert_eq!(j["id"], id, "{j}");
                return j["data"].clone();
            }
            let mut c = [0u8; 65536];
            let n = self.stdout.read(&mut c).unwrap();
            if n == 0 {
                let mut err = String::new();
                self.child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
                panic!("KaSimAgent died at request {id} {data}: {err}");
            }
            self.buf.extend_from_slice(&c[..n]);
        }
    }

    /// the `Ok` payload of an answer
    fn ok(&mut self, id: i64, data: &str) -> Value {
        let r = self.ask(id, data);
        assert_eq!(r[0], "Ok", "{data}: {r}");
        r[1].clone()
    }

    /// polls SimulationInfo until the simulation is not running
    fn settle(&mut self) {
        for i in 0..100_000 {
            let r = self.ok(100_000 + i, "\"SimulationInfo\"");
            if r[1]["simulation_info_progress"]["simulation_progress_is_running"] != true {
                return;
            }
        }
        panic!("simulation still running");
    }

    fn close(mut self) {
        drop(self.stdin);
        let st = self.child.wait().unwrap();
        let mut err = String::new();
        self.child.stderr.take().unwrap().read_to_string(&mut err).unwrap();
        assert_eq!(st.code(), Some(0), "{err}");
        assert_eq!(err, "");
    }
}

/// a `SimulationLoad` request (as KaMoHa sends it) of `model` (file model.ka)
fn load(model: &str) -> String {
    let c = parse_sources_compil(Syntax::V4, &[("model.ka".into(), model.as_bytes().to_vec())]).ok().unwrap();
    format!(
        "[\"SimulationLoad\",{{\"pattern_sharing\":\"compatible_patterns\",\"ast\":{},\"variable_overwritten\":[]}}]",
        kappa_grammar::ast::compil_to_json_string(&c)
    )
}

const MODEL: &str = "%agent: A(x)\n%init: 10 A()\n'mk' . -> A() @ 1\n%obs: 'a' |A()|\n";

fn plot(o: Option<i64>, n: Option<i64>) -> String {
    let f = |x: Option<i64>| x.map_or("null".to_string(), |v| v.to_string());
    format!("[\"SimulationDetailPlot\",{{\"offset\":{},\"nb_points\":{}}}]", f(o), f(n))
}

/// the times of the plot lines of a `SimulationDetailPlot` answer, oldest first
fn times(r: &Value) -> Vec<f64> {
    assert_eq!(r[0], "SimulationDetailPlot", "{r}");
    let mut t: Vec<f64> = r[1]["series"].as_array().unwrap().iter().map(|l| l[0].as_f64().unwrap()).collect();
    t.reverse();
    t
}

#[test]
fn ub25_plot_out_of_range_is_clamped() {
    let mut a = Agent::new();
    a.ok(1, &load(MODEL));
    a.ok(2, "[\"SimulationStart\",{\"plot_period\":1,\"pause_condition\":\"[T] > 5\",\"seed\":1,\"store_trace\":false}]");
    a.settle();
    let all = times(&a.ok(3, &plot(None, None)));
    let size = all.len() as i64;
    assert!(size >= 5, "{all:?}");
    let big = 4_611_686_018_427_387_903; // OCaml max_int
    let mut id = 10;
    for (o, n, from, to) in [
        // in range: unchanged
        (Some(0), None, 0, size),
        (Some(2), None, 2, size),
        (Some(size), None, size, size),
        (None, Some(2), size - 2, size),
        (None, Some(0), size, size),
        (Some(1), Some(2), 1, 3),
        (Some(1), Some(big), 1, size),
        // out of range (the unfixed agent died): clamped
        (Some(size + 1), None, size, size),
        (Some(100_000), None, size, size),
        (Some(big), None, size, size),
        (Some(-1), None, 0, size),
        (Some(-big), None, 0, size),
        (None, Some(-2), size, size),
        (None, Some(-big), size, size),
        (Some(0), Some(-2), 0, 0),
        (Some(-5), Some(3), 0, 3),
        (Some(size + 3), Some(2), size, size),
        (Some(big), Some(big), size, size),
    ] {
        id += 1;
        let r = a.ok(id, &plot(o, n));
        assert_eq!(times(&r), all[from as usize..to as usize].to_vec(), "offset {o:?} nb_points {n:?}");
    }
    // the session goes on
    a.ok(100, "\"SimulationInfo\"");
    a.ok(101, "[\"SimulationContinue\",\"[T] > 7\"]");
    a.settle();
    assert!(times(&a.ok(102, &plot(Some(100_000), None))).is_empty());
    assert!(times(&a.ok(103, &plot(None, None))).len() as i64 > size);
    a.close();
}

#[test]
fn ub26_bad_def_value_is_an_error_answer() {
    let mut a = Agent::new();
    for (i, (def, text, chars)) in [
        ("%def: \"seed\" \"abc\"", "Value abc should be an integer", (13, 18)),
        ("%def: \"seed\" \"1\" \"2\"", "Wrong number of arguments for parameter seed", (6, 12)),
        ("%def: \"nonsense\" \"1\"", "Unknown parameter nonsense", (6, 16)),
        ("%def: \"dumpIfDeadlocked\" \"maybe\"", "Value maybe should be either \"yes\" or \"no\"", (25, 32)),
    ]
    .into_iter()
    .enumerate()
    {
        let id = 10 * i as i64;
        // the load is answered Ok (unfixed: the agent died here); the
        // error is the parse result, answered by the next request needing it
        a.ok(id + 1, &load(&format!("{def}\n{MODEL}")));
        let r = a.ask(
            id + 2,
            "[\"SimulationStart\",{\"plot_period\":1,\"pause_condition\":\"[T] > 1\",\"seed\":1,\"store_trace\":false}]",
        );
        assert_eq!(r[0], "Error", "{def}: {r}");
        let m = &r[1][0];
        assert_eq!(m["text"], text, "{def}: {r}");
        // located like the CLI's 'File "model.ka", line 1, characters ..'
        let range = &m["range"];
        assert_eq!(range["file"], "model.ka", "{def}: {r}");
        assert_eq!(range["bline"], 1, "{def}: {r}");
        assert_eq!(range["bchr"], chars.0, "{def}: {r}");
        assert_eq!(range["echr"], chars.1, "{def}: {r}");
    }
    // a valid load in the same session works
    a.ok(100, &load(&format!("%def: \"seed\" \"7\"\n{MODEL}")));
    a.ok(101, "[\"SimulationStart\",{\"plot_period\":1,\"pause_condition\":\"[T] > 1\",\"seed\":null,\"store_trace\":false}]");
    a.settle();
    assert!(!times(&a.ok(102, &plot(None, None))).is_empty());
    a.close();
}
