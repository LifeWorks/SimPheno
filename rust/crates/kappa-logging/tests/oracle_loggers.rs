//! Differential test of `Loggers` against the OCaml oracle
//! (`dev/oracle/oracle_infra.ml`, command `loggers`): random op sequences
//! on loggers of every encoding over buffer formatters, file channels,
//! circular and infinite buffers; compares a snapshot after every op
//! (buffer lengths, file sizes on disk: flush points) and the final bytes.
//!
//! `INFRA_ORACLE_ROUNDS` (default 20) rounds of `INFRA_ORACLE_OPS` ops
//! (default 500).
//!
//! UB-35 (fixed: `Circular_buffers.clean` empties the buffer): strict
//! against the patched `oracle_infra` of `$KNOWN_DIFFS_PATCHED_BIN` when its
//! `PATCHES` lists UB-35; with the unpatched oracle the differing rounds
//! that `flush_and_clean` a logger are skipped and counted, and the matrix
//! test (which cleans a circular buffer and reads it again) is skipped.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

type Closures = Vec<Box<dyn FnMut(&mut Formatter)>>;
use kappa_ds::json::esc_bytes;
use kappa_logging::channel::{Fmt, OutChannel};
use kappa_logging::loggers::{self as l, Encoding, Logger};
use ocaml_compat::format::{Arg, Formatter};
use oracle_client::Oracle;
use serde_json::{json, Value};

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

const MODES: [&str; 17] = [
    "Matrix",
    "HTML_Graph",
    "Js_Graph",
    "HTML",
    "HTML_Tabular",
    "DOT",
    "TXT",
    "TXT_Tabular",
    "XLS",
    "Octave",
    "Matlab",
    "Maple",
    "Mathematica",
    "SBML",
    "DOTNET",
    "Json",
    "GEPHI",
];

fn mode_of(s: &str) -> Encoding {
    Encoding::ALL[MODES.iter().position(|m| *m == s).unwrap()]
}

fn mode_json(m: &Value) -> Option<Encoding> {
    m.as_str().map(mode_of)
}

const WORDS: [&str; 14] =
    ["a", "bc", "hello", "x y", "<TD>", "\n", "\t", "loooooooooooooooong", "\"q\"", "", "12", " ", "a\nb", "@"];

fn rand_word(r: &mut Rng) -> String {
    let n = 1 + r.int(3);
    (0..n).map(|_| *r.pick(&WORDS)).collect::<Vec<_>>().join("")
}

fn rand_fops(r: &mut Rng, depth: usize) -> Value {
    let n = r.int(6);
    let mut v = Vec::new();
    for _ in 0..n {
        let op = match r.int(10) {
            0..=2 => json!(["str", rand_word(r)]),
            3 => json!(["open", r.int(4), *r.pick(&["h", "v", "hv", "hov", "b"])]),
            4 => json!(["close"]),
            5 => json!(["space"]),
            6 => json!(["cut"]),
            7 => json!(["break", r.int(3), r.int(3)]),
            8 => json!(["force"]),
            _ => {
                if depth == 0 && r.int(4) == 0 {
                    json!(["newline"])
                } else {
                    json!(["flush"])
                }
            }
        };
        v.push(op);
    }
    Value::Array(v)
}

/// A random Format format string and matching arguments
fn rand_format(r: &mut Rng) -> (String, Value) {
    let n = r.int(7);
    let mut s = String::new();
    let mut args = Vec::new();
    for _ in 0..n {
        match r.int(22) {
            0..=3 => {
                let w = rand_word(r).replace('@', "@@").replace('%', "%%");
                // "@[" followed by "<" would be a (here invalid) box
                // description, rejected by OCaml's format type checker
                if s.ends_with("@[") && w.starts_with('<') {
                    s.push(' ');
                }
                s.push_str(&w)
            }
            4 => s.push_str("@ "),
            5 => s.push_str("@,"),
            6 => s.push_str("@;<1 2>"),
            7 => s.push_str(r.pick(&["@[<hov 2>", "@[<v 1>", "@[<h>", "@[", "@[<hv 0>", "@[<b 3>"])),
            8 => s.push_str("@]"),
            9 => s.push_str(if r.int(3) == 0 { "@." } else { "@?" }),
            10 => s.push_str("@\n"),
            11 | 12 => {
                s.push_str(r.pick(&["%s", "%5s", "%-3s"]));
                args.push(json!(["s", rand_word(r)]));
            }
            13 | 14 => {
                s.push_str(r.pick(&["%i", "%d", "%3i", "%-4d"]));
                args.push(json!(["i", r.next() as i32 % 1000]));
            }
            15 => {
                s.push_str("%c");
                args.push(json!(["c", r.pick(&["a", " ", "\n", "z"]).to_string()]));
            }
            16 => {
                s.push_str("%t");
                args.push(json!(["t", rand_fops(r, 0)]));
            }
            17 => {
                s.push_str(r.pick(&["%f", "%.3f", "%g", "%e"]));
                let x = (r.next() % 100000) as f64 / 7.0 - 3000.0;
                args.push(json!(["f", format!("{:016x}", x.to_bits())]));
            }
            18 => {
                s.push_str("%b");
                args.push(json!(["b", r.int(2) == 0]));
            }
            19 => s.push_str("%%"),
            20 => s.push_str("@@"),
            _ => s.push('\n'),
        }
    }
    (s, Value::Array(args))
}

/// Random ops (only valid indices)
fn gen_ops(r: &mut Rng, n: usize) -> Vec<Value> {
    let mut ops = vec![json!(["buf"]), json!(["buf"]), json!(["chan"]), json!(["chan"])];
    let (mut nb, mut nc, mut nl) = (2usize, 2usize, 0usize);
    let mode = |r: &mut Rng| -> Value {
        if r.int(5) == 0 {
            Value::Null
        } else {
            json!(*r.pick(&MODES))
        }
    };
    for _ in 0..n {
        if nl == 0 || r.int(12) == 0 {
            let m = mode(r);
            let op = match r.int(8) {
                0 | 1 => json!(["open_fmt", m, r.int(nb)]),
                2 | 3 => json!(["open_chan", m, r.int(nc)]),
                4 => json!(["open_circ", m, if r.int(3) == 0 { Value::Null } else { json!(r.int(5)) }]),
                5 => json!(["open_inf", m]),
                6 => json!([if r.int(2) == 0 { "dummy_txt" } else { "dummy_html" }]),
                _ => {
                    if nl > 0 {
                        json!(["redirect", r.int(nl), r.int(nb)])
                    } else {
                        json!(["open_fmt", m, r.int(nb)])
                    }
                }
            };
            ops.push(op);
            nl += 1;
            continue;
        }
        let lg = r.int(nl);
        let op = match r.int(30) {
            0..=9 => {
                let (f, a) = rand_format(r);
                json!(["fprintf", lg, f, a])
            }
            10..=13 => json!(["newline", lg]),
            14 | 15 => json!(["cell", lg, rand_word(r)]),
            16 => json!(["open_row", lg]),
            17 => json!(["close_row", lg]),
            18 => json!(["space", lg]),
            19 => json!(["hint", lg]),
            20 => json!(["flush", lg]),
            21 => json!(["close", lg]),
            22 => json!(["flush_buffer", lg, r.int(nb)]),
            23 => json!(["flush_and_clean", lg, r.int(nb)]),
            24 => json!(["to_json", lg]),
            25 => json!(["print_as", lg, rand_fops(r, 0)]),
            26 => json!([
                "binding",
                lg,
                if r.int(2) == 0 { Value::Null } else { json!("@") },
                rand_word(r),
                rand_word(r)
            ]),
            27 => json!(["dump_json", lg, r.int(nl)]),
            28 => match r.int(5) {
                0 => {
                    nb += 1;
                    json!(["buf"])
                }
                1 => {
                    nc += 1;
                    json!(["chan"])
                }
                2 => json!(["flush_chan", r.int(nc)]),
                3 => json!(["fmt_flush", r.int(nb)]),
                _ => json!(["encoding", lg]),
            },
            _ => json!(["space", lg]),
        };
        ops.push(op);
    }
    ops
}

fn run_fops(f: &mut Formatter, ops: &Value) {
    for op in ops.as_array().unwrap() {
        let a = op.as_array().unwrap();
        match a[0].as_str().unwrap() {
            "str" => f.print_string(a[1].as_str().unwrap()),
            "open" => {
                let i = a[1].as_i64().unwrap();
                match a[2].as_str().unwrap() {
                    "h" => f.open_hbox(),
                    "v" => f.open_vbox(i),
                    "hv" => f.open_hvbox(i),
                    "hov" => f.open_hovbox(i),
                    _ => f.open_box(i),
                }
            }
            "close" => f.close_box(),
            "space" => f.print_space(),
            "cut" => f.print_cut(),
            "break" => f.print_break(a[1].as_i64().unwrap(), a[2].as_i64().unwrap()),
            "flush" => f.print_flush(),
            "newline" => f.print_newline(),
            "force" => f.force_newline(),
            o => panic!("fop {o}"),
        }
    }
}

fn file_size(p: &str) -> i64 {
    std::fs::metadata(p).map(|m| m.len() as i64).unwrap_or(-1)
}

fn run_rust(dir: &str, ops: &[Value]) -> Value {
    let mut bufs: Vec<Fmt> = Vec::new();
    let mut chans: Vec<(String, OutChannel)> = Vec::new();
    let mut loggers: Vec<Logger> = Vec::new();
    let mut outs = Vec::new();
    let mut snaps = Vec::new();
    for op in ops {
        let a = op.as_array().unwrap();
        let ix = |k: usize| a[k].as_u64().unwrap() as usize;
        match a[0].as_str().unwrap() {
            "buf" => bufs.push(Fmt::buffer()),
            "chan" => {
                let p = format!("{dir}/r_{}", chans.len());
                let c = OutChannel::open_out(&p).unwrap();
                chans.push((p, c));
            }
            "open_fmt" => loggers.push(l::open_logger_from_formatter(mode_json(&a[1]), &bufs[ix(2)])),
            "open_chan" => loggers.push(l::open_logger_from_channel(mode_json(&a[1]), &chans[ix(2)].1)),
            "open_circ" => loggers.push(l::open_circular_buffer(mode_json(&a[1]), a[2].as_i64())),
            "open_inf" => loggers.push(l::open_infinite_buffer(mode_json(&a[1]))),
            "dummy_txt" => loggers.push(l::dummy_txt_logger()),
            "dummy_html" => loggers.push(l::dummy_html_logger()),
            "fprintf" => {
                let lg = &loggers[ix(1)];
                let fmt = a[2].as_str().unwrap();
                let specs = a[3].as_array().unwrap();
                let strs: Vec<String> = specs
                    .iter()
                    .map(|s| match s[0].as_str().unwrap() {
                        "s" | "c" => s[1].as_str().unwrap().to_string(),
                        _ => String::new(),
                    })
                    .collect();
                let mut closures: Closures = specs
                    .iter()
                    .map(|s| {
                        let ops = s.get(1).cloned().unwrap_or(Value::Null);
                        Box::new(move |f: &mut Formatter| run_fops(f, &ops)) as Box<dyn FnMut(&mut Formatter)>
                    })
                    .collect();
                let mut args: Vec<Arg> = Vec::new();
                for ((s, st), cl) in specs.iter().zip(strs.iter()).zip(closures.iter_mut()) {
                    args.push(match s[0].as_str().unwrap() {
                        "s" => Arg::s(st.as_str()),
                        "i" => Arg::I(s[1].as_i64().unwrap()),
                        "f" => Arg::F(f64::from_bits(u64::from_str_radix(s[1].as_str().unwrap(), 16).unwrap())),
                        "c" => Arg::C(st.as_bytes()[0]),
                        "b" => Arg::B(s[1].as_bool().unwrap()),
                        _ => Arg::A(cl.as_mut()),
                    });
                }
                l::fprintf(lg, fmt, &mut args);
            }
            "newline" => l::print_newline(&loggers[ix(1)]),
            "cell" => l::print_cell(&loggers[ix(1)], a[2].as_str().unwrap()),
            "open_row" => l::open_row(&loggers[ix(1)]),
            "close_row" => l::close_row(&loggers[ix(1)]),
            "space" => l::print_breakable_space(&loggers[ix(1)]),
            "hint" => l::print_breakable_hint(&loggers[ix(1)]),
            "flush" => l::flush_logger(&loggers[ix(1)]),
            "close" => l::close_logger(&loggers[ix(1)]),
            "flush_buffer" => l::flush_buffer(&loggers[ix(1)], &bufs[ix(2)]),
            "flush_and_clean" => l::flush_and_clean(&loggers[ix(1)], &bufs[ix(2)]),
            "to_json" => {
                let j = l::to_json(&loggers[ix(1)]);
                let back = match l::of_json(&j) {
                    Ok(v) => v.join("|"),
                    Err(e) => e,
                };
                let s = format!("{}#{back}", j.to_compact_string());
                outs.push(json!(esc_bytes(&ocaml_compat::ostr::to_bytes(&s))));
            }
            "redirect" => {
                let n = l::redirect(&loggers[ix(1)], &bufs[ix(2)]);
                loggers.push(n);
            }
            "print_as" => {
                let ops = a[2].clone();
                l::print_as_logger(&loggers[ix(1)], &mut |f| run_fops(f, &ops));
            }
            "binding" => l::print_binding_type(
                &loggers[ix(1)],
                a[2].as_str(),
                a[3].as_str().unwrap(),
                a[4].as_str().unwrap(),
            ),
            "dump_json" => {
                let j = l::to_json(&loggers[ix(2)]);
                l::dump_json(&loggers[ix(1)], &j);
            }
            "close_chan" => chans[ix(1)].1.close_out(),
            "flush_chan" => chans[ix(1)].1.flush(),
            "fmt_flush" => bufs[ix(1)].print_flush(),
            "encoding" => {
                let e = l::get_encoding_format(&loggers[ix(1)]);
                let mut m = l::FormatMap::new();
                m.insert(e, 1);
                outs.push(json!(m[&e]));
            }
            o => panic!("op {o}"),
        }
        let mut s: Vec<Value> = bufs.iter().map(|b| json!(b.contents().len())).collect();
        s.extend(chans.iter().map(|(p, _)| json!(file_size(p))));
        snaps.push(Value::Array(s));
    }
    let files: Vec<Value> =
        chans.iter().map(|(p, _)| json!(esc_bytes(&std::fs::read(p).unwrap_or_default()))).collect();
    for (_, c) in &chans {
        c.close_out();
    }
    json!({
        "snaps": snaps,
        "bufs": bufs.iter().map(|b| json!(esc_bytes(&b.contents()))).collect::<Vec<_>>(),
        "files": files,
        "outs": outs,
    })
}

fn env_usize(k: &str, d: usize) -> usize {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

/// The `oracle_infra` executable: the patched one of
/// `$KNOWN_DIFFS_PATCHED_BIN` when its `PATCHES` lists UB-35, else the
/// unpatched one; the flag says which
fn infra_oracle() -> (Oracle, bool) {
    match oracle_client::patched_oracle_path("oracle_infra", "UB-35") {
        Some(p) => (Oracle::spawn_path(p).expect("patched oracle_infra"), true),
        None => (Oracle::spawn_named("oracle_infra").expect("oracle"), false),
    }
}

fn first_diff(o: &Value, r: &Value, ops: &[Value]) -> String {
    let os = o["snaps"].as_array().unwrap();
    let rs = r["snaps"].as_array().unwrap();
    for (i, (a, b)) in os.iter().zip(rs.iter()).enumerate() {
        if a != b {
            return format!("first snapshot difference after op {i}: {}\n ocaml {a}\n rust  {b}", ops[i]);
        }
    }
    String::new()
}

#[test]
fn loggers_vs_oracle() {
    if oracle_client::skip_requested() {
        return;
    }
    let (mut oracle, patched) = infra_oracle();
    let mut skipped = 0;
    let base = std::env::var("INFRA_ORACLE_DIR").unwrap_or_else(|_| concat!(env!("CARGO_TARGET_TMPDIR"), "/infra").into());
    let rounds = env_usize("INFRA_ORACLE_ROUNDS", 20);
    let nops = env_usize("INFRA_ORACLE_OPS", 500);
    let seed0 = env_usize("INFRA_ORACLE_SEED", 1) as u64;
    let mut total = 0;
    let mut bytes = 0;
    for round in 0..rounds {
        let seed = seed0.wrapping_mul(0x9E37_79B9_7F4A_7C15).wrapping_add(round as u64 + 1) | 1;
        let mut r = Rng(seed);
        let ops = gen_ops(&mut r, nops);
        let dir = format!("{base}/loggers_{}_{seed:x}", oracle_client::golden::run_id());
        std::fs::create_dir_all(&dir).unwrap();
        let o = oracle.call(&json!({"cmd": "loggers", "dir": dir, "ops": ops})).unwrap();
        let rr = run_rust(&dir, &ops);
        if o != rr && !patched && ops.iter().any(|op| op[0] == "flush_and_clean") {
            skipped += 1; // UB-35 in the unpatched oracle
        } else if o != rr {
            let d = first_diff(&o, &rr, &ops);
            panic!(
                "round {round} seed {seed:x}: mismatch\n{d}\nocaml {}\nrust  {}",
                serde_json::to_string(&o).unwrap(),
                serde_json::to_string(&rr).unwrap()
            );
        }
        for e in std::fs::read_dir(&dir).unwrap() {
            let _ = std::fs::remove_file(e.unwrap().path());
        }
        let _ = std::fs::remove_dir(&dir);
        total += ops.len();
        for k in ["bufs", "files", "outs"] {
            bytes += o[k].as_array().unwrap().iter().map(|v| v.to_string().len()).sum::<usize>();
        }
    }
    eprintln!(
        "loggers_vs_oracle: {total} ops compared, {bytes} bytes of output ({skipped} rounds skipped: KNOWN(UB-35), unpatched oracle)"
    );
}

/// Every encoding (and the default) on every kind of logger, through a
/// fixed sequence of operations
#[test]
fn loggers_matrix_vs_oracle() {
    if oracle_client::skip_requested() {
        return;
    }
    let (mut oracle, patched) = infra_oracle();
    if !patched {
        eprintln!("loggers_matrix_vs_oracle: skipped (KNOWN(UB-35): the unpatched oracle_infra iterates a cleaned circular buffer)");
        return;
    }
    let base = std::env::var("INFRA_ORACLE_DIR").unwrap_or_else(|_| concat!(env!("CARGO_TARGET_TMPDIR"), "/infra").into());
    let mut modes: Vec<Value> = MODES.iter().map(|m| json!(m)).collect();
    modes.push(Value::Null);
    let mut ops = vec![json!(["buf"]), json!(["buf"]), json!(["chan"])];
    let mut nl = 0;
    for m in &modes {
        for kind in 0..6 {
            ops.push(match kind {
                0 => json!(["open_fmt", m, 0]),
                1 => json!(["open_chan", m, 0]),
                2 => json!(["open_circ", m, 3]),
                3 => json!(["open_inf", m]),
                4 => json!(["open_circ", m, Value::Null]),
                _ => json!(["redirect", nl.max(1) - 1, 0]),
            });
            let lg = nl;
            nl += 1;
            let seq = vec![
                json!(["fprintf", lg, "a@ b%s@.c\nd", [["s", "x\ny"]]]),
                json!(["newline", lg]),
                json!(["cell", lg, "c1\nc"]),
                json!(["open_row", lg]),
                json!(["cell", lg, "c2"]),
                json!(["cell", lg, "c3"]),
                json!(["close_row", lg]),
                json!(["space", lg]),
                json!(["hint", lg]),
                json!(["fprintf", lg, "@[<hov 2>%s@ %i@ %t@]", [["s", "loooooooooooooooooooooooooooong"], ["i", 42], ["t", [["str", "zz"], ["space"], ["str", "yy"]]]]]),
                json!(["newline", lg]),
                json!(["fprintf", lg, "%s", [["s", "x ".repeat(50)]]]),
                json!(["space", lg]),
                json!(["fprintf", lg, "%s", [["s", "y ".repeat(30)]]]),
                json!(["newline", lg]),
                json!(["print_as", lg, [["str", "pa"], ["flush"]]]),
                json!(["binding", lg, Value::Null, "A", "s"]),
                json!(["flush", lg]),
                json!(["to_json", lg]),
                json!(["flush_buffer", lg, 1]),
                json!(["encoding", lg]),
                json!(["close", lg]),
                json!(["newline", lg]),
                json!(["flush_and_clean", lg, 1]),
                json!(["to_json", lg]),
                json!(["dump_json", lg, lg]),
            ];
            ops.extend(seq);
        }
    }
    let dir = format!("{base}/matrix_{}", oracle_client::golden::run_id());
    std::fs::create_dir_all(&dir).unwrap();
    let o = oracle.call(&json!({"cmd": "loggers", "dir": dir, "ops": ops})).unwrap();
    let rr = run_rust(&dir, &ops);
    if o != rr {
        let d = first_diff(&o, &rr, &ops);
        panic!(
            "mismatch\n{d}\nocaml {}\nrust  {}",
            serde_json::to_string(&o).unwrap(),
            serde_json::to_string(&rr).unwrap()
        );
    }
    for e in std::fs::read_dir(&dir).unwrap() {
        let _ = std::fs::remove_file(e.unwrap().path());
    }
    let _ = std::fs::remove_dir(&dir);
}
