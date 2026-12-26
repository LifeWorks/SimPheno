//! Differential test of the OCaml `stdout`/`stderr` channel model
//! (`ocaml_compat::stdio` in buffered mode, `kappa_logging::channel`):
//! random scripts of writes on `std_formatter`, `err_formatter`, the raw
//! channels and loggers, run by `oracle_infra.exe stdio SCRIPT` and by this
//! test binary re-invoked as a child, both with stdout and stderr on the
//! same file: the interleaving shows where each channel is flushed
//! (formatter flushes, 64 KiB buffer, exit).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_logging::channel::{self, Fmt, OutChannel};
use kappa_logging::loggers;
use ocaml_compat::format::Arg;
use ocaml_compat::stdio;
use serde_json::{json, Value};
use std::process::{Command, Stdio};

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn int(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
    fn pick<'a, T>(&mut self, v: &'a [T]) -> &'a T {
        &v[self.int(v.len())]
    }
}

const FMTS: [&str; 10] = ["a%s", "b@.", "c@?", "@[<v 2>d@ e@]", "%s@ %s", "f\n", "g@\n", "%s@.", "h", "@[<hov 1>%s@ %s@ %s@]"];

fn gen_script(r: &mut Rng, n: usize) -> Vec<Value> {
    let mut ops = Vec::new();
    for _ in 0..n {
        let op = match r.int(14) {
            0..=3 => {
                let f = *r.pick(&FMTS);
                let k = f.matches("%s").count();
                let args: Vec<Value> = (0..k).map(|_| json!(["s", "w".repeat(r.int(30))])).collect();
                json!([if r.int(2) == 0 { "out" } else { "err" }, f, args])
            }
            4 => json!(["print_string", "p".repeat(r.int(10))]),
            5 => json!(["prerr_string", "q".repeat(r.int(10))]),
            6 => json!(["big", r.int(70000)]),
            7 => json!(["bigerr", r.int(70000)]),
            8 => json!(["flush_out"]),
            9 => json!(["flush_err"]),
            10 | 11 => json!(["logger", r.int(2) == 0, "L".repeat(r.int(5))]),
            _ => json!(["chan_fmt", "C".repeat(r.int(5))]),
        };
        ops.push(op);
    }
    if r.int(2) == 0 {
        ops.push(json!(["exit", r.int(3)]));
    }
    ops
}

fn run_script(path: &str) -> ! {
    channel::init_ocaml_channels();
    let ops: Vec<Value> = serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap();
    let mut code = 0;
    for op in &ops {
        let a = op.as_array().unwrap();
        match a[0].as_str().unwrap() {
            "out" | "err" => {
                let strs: Vec<String> =
                    a[2].as_array().unwrap().iter().map(|s| s[1].as_str().unwrap().to_string()).collect();
                let mut args: Vec<Arg> = strs.iter().map(|s| Arg::s(s.as_str())).collect();
                let f = if a[0] == "out" { Fmt::Std } else { Fmt::Err };
                f.printf(a[1].as_str().unwrap(), &mut args);
            }
            "print_string" => stdio::print_out(a[1].as_str().unwrap()),
            "prerr_string" => stdio::print_err(a[1].as_str().unwrap()),
            "big" => stdio::print_out("x".repeat(a[1].as_u64().unwrap() as usize)),
            "bigerr" => stdio::print_err("y".repeat(a[1].as_u64().unwrap() as usize)),
            "flush_out" => stdio::flush_out(),
            "flush_err" => stdio::flush_err(),
            "logger" => {
                let f = if a[1].as_bool().unwrap() { Fmt::Err } else { Fmt::Std };
                let l = loggers::open_logger_from_formatter(None, &f);
                loggers::print_string(&l, a[2].as_str().unwrap());
                loggers::print_newline(&l);
            }
            "chan_fmt" => {
                let f = Fmt::of_channel(&OutChannel::stdout());
                f.printf("%s@?", &mut [Arg::s(a[1].as_str().unwrap())]);
            }
            "exit" => code = a[1].as_i64().unwrap() as i32,
            o => panic!("{o}"),
        }
    }
    channel::exit(code)
}

/// The child: runs the script named by `INFRA_STDIO_SCRIPT` and exits
#[test]
fn stdio_child() {
    if let Ok(p) = std::env::var("INFRA_STDIO_SCRIPT") {
        run_script(&p);
    }
}

fn run_with_shared_output(mut cmd: Command, out: &str) -> (i32, Vec<u8>) {
    let f = std::fs::File::create(out).unwrap();
    let f2 = f.try_clone().unwrap();
    let st = cmd.stdout(Stdio::from(f)).stderr(Stdio::from(f2)).stdin(Stdio::null()).status().unwrap();
    (st.code().unwrap_or(-1), std::fs::read(out).unwrap())
}

#[test]
fn stdio_vs_oracle() {
    if oracle_client::skip_requested() || std::env::var("INFRA_STDIO_SCRIPT").is_ok() {
        return;
    }
    let exe = oracle_client::named_oracle_path("oracle_infra");
    assert!(oracle_client::golden::replaying() || exe.exists(), "oracle missing: {}", exe.display());
    let base = std::env::var("INFRA_ORACLE_DIR").unwrap_or_else(|_| concat!(env!("CARGO_TARGET_TMPDIR"), "/infra").into());
    let dir = format!("{base}/stdio_{}", oracle_client::golden::run_id());
    std::fs::create_dir_all(&dir).unwrap();
    let rounds = std::env::var("INFRA_STDIO_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(10usize);
    let me = std::env::current_exe().unwrap();
    for round in 0..rounds {
        let mut r = Rng(0x57D1_0000 + round as u64 * 31337);
        let script = gen_script(&mut r, 40);
        let sp = format!("{dir}/script.json");
        std::fs::write(&sp, serde_json::to_vec(&script).unwrap()).unwrap();
        // golden mode: the OCaml run (exit code, output) recorded / replayed by script
        let key = serde_json::json!({"run": "dev/oracle_infra stdio", "script": oracle_client::golden::b(&std::fs::read(&sp).unwrap())});
        let ov = oracle_client::golden::call(&key, || {
            let mut c = Command::new(&exe);
            c.arg("stdio").arg(&sp);
            let (oc, ob) = run_with_shared_output(c, &format!("{dir}/o.out"));
            serde_json::json!([oc, oracle_client::golden::b(&ob)])
        });
        let (oc, ob) = (ov[0].as_i64().unwrap() as i32, oracle_client::golden::unb(&ov[1]));
        let mut c = Command::new(&me);
        c.args(["--exact", "stdio_child", "--nocapture", "--test-threads=1", "-q"]).env("INFRA_STDIO_SCRIPT", &sp);
        let (rc, rb) = run_with_shared_output(c, &format!("{dir}/r.out"));
        // drop libtest's banner
        let hdr = b"\nrunning 1 test\n";
        let rb = match rb.windows(hdr.len()).position(|w| w == hdr) {
            Some(i) => rb[i + hdr.len()..].to_vec(),
            None => rb,
        };
        assert_eq!(oc, rc, "round {round}: exit code");
        if ob != rb {
            let i = ob.iter().zip(rb.iter()).take_while(|(a, b)| a == b).count();
            panic!(
                "round {round}: output differs at byte {i} (lengths {} {})\nocaml ...{:?}\nrust  ...{:?}\nscript {}",
                ob.len(),
                rb.len(),
                String::from_utf8_lossy(&ob[i.saturating_sub(80)..(i + 80).min(ob.len())]),
                String::from_utf8_lossy(&rb[i.saturating_sub(80)..(i + 80).min(rb.len())]),
                serde_json::to_string(&script).unwrap()
            );
        }
    }
    for e in std::fs::read_dir(&dir).unwrap() {
        let _ = std::fs::remove_file(e.unwrap().path());
    }
    let _ = std::fs::remove_dir(&dir);
}
