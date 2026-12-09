//! `Format` engine vs OCaml 4.14 `Format`: random sequences of box /
//! break / tabulation operations and random `Format` format strings.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use ocaml_compat::format::{Arg, Formatter};
use oracle_client::{skip_requested, Oracle};
use serde_json::{json, Value};

struct SplitMix(u64);
impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn int(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.below((hi - lo + 1) as u64) as i64)
    }
}

const WORDS: &[&str] = &["a", "foo", "bar", "Kappa", "x(s{u}[1])", "", "  ", "longer_identifier_here", "%", "0123456789"];

fn word(g: &mut SplitMix) -> String {
    let w = WORDS[g.below(WORDS.len() as u64) as usize];
    if g.below(4) == 0 {
        w.repeat(g.int(1, 6) as usize)
    } else {
        w.to_string()
    }
}

/// A random well-formed `Format` format string with exactly `holes`
/// occurrences of `hole` (e.g. "%s").
fn fmt_string(g: &mut SplitMix, hole: &str, holes: usize) -> String {
    let mut s = String::new();
    let mut placed = 0;
    let n = g.int(1, 12);
    for _ in 0..n {
        match g.below(16) {
            0 => s.push_str(&format!("@[<{}{}>", ["", "h", "v", "hv", "hov", "b"][g.below(6) as usize], if g.below(2) == 0 { format!(" {}", g.int(0, 4)) } else { String::new() })),
            1 => s.push_str("@["),
            2 | 3 => s.push_str("@]"),
            4 | 5 => s.push_str("@ "),
            6 => s.push_str("@,"),
            7 => s.push_str(&format!("@;<{} {}>", g.int(0, 3), g.int(-2, 4))),
            8 => s.push_str("@;"),
            9 => s.push_str("@\n"),
            10 => s.push_str(["@@", "@%%", "%%", "@{<t>", "@}", "@<3>", "@x"][g.below(7) as usize]),
            11 if placed < holes => {
                s.push_str(hole);
                placed += 1;
            }
            12 => s.push_str(&format!("@<{}>abc", g.int(0, 5))),
            _ => s.push_str(&word(g).replace('%', "%%").replace('@', "@@")),
        }
    }
    while placed < holes {
        s.push_str(hole);
        placed += 1;
    }
    s
}

fn random_ops(g: &mut SplitMix) -> Vec<Value> {
    let mut ops = vec![];
    if g.below(3) > 0 {
        let m = match g.below(6) {
            0 => 1_000_000,
            1 => 2_000_000_000,
            _ => g.int(1, 60),
        };
        ops.push(json!(["margin", m]));
    }
    if g.below(4) == 0 {
        ops.push(json!(["max_indent", g.int(0, 40)]));
    }
    if g.below(10) == 0 {
        ops.push(json!(["max_boxes", g.int(0, 5)]));
    }
    let n = g.int(1, 60);
    for _ in 0..n {
        let op = match g.below(22) {
            0..=3 => {
                let k = ["h", "v", "hv", "hov", "b"][g.below(5) as usize];
                json!(["open", k, g.int(-1, 6)])
            }
            4..=6 => json!(["close"]),
            7..=10 => json!(["str", word(g)]),
            11 => json!(["str_as", g.int(0, 8), word(g)]),
            12..=14 => json!(["break", g.int(0, 3), g.int(-2, 5)]),
            15 => {
                let k = ["fnl", "ifnl", "flush", "newline"][g.below(4) as usize];
                json!([k])
            }
            16 => {
                let k = ["topen", "tclose", "stab"][g.below(3) as usize];
                json!([k])
            }
            17 => json!(["tbreak", g.int(0, 3), g.int(-1, 4)]),
            18 => json!(["fmt", fmt_string(g, "", 0)]),
            19 => json!(["fmt_s", fmt_string(g, "%s", 1), word(g)]),
            20 => {
                let h = ["%d", "%5d", "%-4d", "%03d"][g.below(4) as usize];
                json!(["fmt_d", fmt_string(g, h, 1), g.int(-500, 500)])
            }
            _ => json!(["fmt_a", fmt_string(g, "%a", 1), word(g)]),
        };
        ops.push(op);
    }
    ops
}

fn replay(ops: &[Value]) -> String {
    let mut f = Formatter::new();
    for op in ops {
        let a = op.as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap().to_string();
        let n = |i: usize| a[i].as_i64().unwrap();
        match a[0].as_str().unwrap() {
            "margin" => f.set_margin(n(1)),
            "max_indent" => f.set_max_indent(n(1)),
            "max_boxes" => f.set_max_boxes(n(1)),
            "open" => match s(1).as_str() {
                "h" => f.open_hbox(),
                "v" => f.open_vbox(n(2)),
                "hv" => f.open_hvbox(n(2)),
                "hov" => f.open_hovbox(n(2)),
                _ => f.open_box(n(2)),
            },
            "close" => f.close_box(),
            "str" => f.print_string(s(1)),
            "str_as" => f.print_as(n(1), s(2).as_bytes()),
            "break" => f.print_break(n(1), n(2)),
            "fnl" => f.force_newline(),
            "ifnl" => f.print_if_newline(),
            "flush" => f.print_flush(),
            "newline" => f.print_newline(),
            "topen" => f.open_tbox(),
            "tclose" => f.close_tbox(),
            "tbreak" => f.print_tbreak(n(1), n(2)),
            "stab" => f.set_tab(),
            "fmt" => f.printf(&s(1), &mut []).unwrap(),
            "fmt_s" => f.printf(&s(1), &mut [Arg::s(&s(2))]).unwrap(),
            "fmt_d" => f.printf(&s(1), &mut [Arg::I(n(2))]).unwrap(),
            "fmt_a" => {
                let w = s(2);
                let mut pr = |f: &mut Formatter| f.print_string(&w);
                f.printf(&s(1), &mut [Arg::A(&mut pr)]).unwrap()
            }
            o => panic!("unknown op {o}"),
        }
    }
    f.print_flush();
    String::from_utf8(f.take_buffer()).unwrap()
}

#[test]
fn format_matches_ocaml() {
    if skip_requested() {
        return;
    }
    let mut o = Oracle::spawn().unwrap_or_else(|e| panic!("{e}"));
    let mut g = SplitMix(0xF0_4A7);
    let mut checked = 0;
    for case in 0..20_000 {
        let ops = random_ops(&mut g);
        let req = json!({"cmd":"format","ops":ops});
        let exp = o.call(&req).unwrap_or_else(|e| panic!("{e}"));
        if exp.get("error").is_some() {
            panic!("oracle rejected case {case}: {exp} for {req}");
        }
        let got = replay(&ops);
        assert_eq!(json!(got), exp["out"], "case {case}: {req}");
        checked += 1;
    }
    assert_eq!(checked, 20_000);
}

#[test]
fn format_basics() {
    let mut f = Formatter::new();
    f.set_margin(20);
    f.printf("@[<hov 2>hello@ %s@ world@ foo@ bar@ baz@]", &mut [Arg::s("xx")]).unwrap();
    f.print_flush();
    assert_eq!(f.take_buffer(), b"hello xx world foo\n  bar baz");
}
