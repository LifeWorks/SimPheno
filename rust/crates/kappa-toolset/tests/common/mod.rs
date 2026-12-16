//! Shared helpers of the toolset oracle tests (see dev/oracle/oracle_toolset.ml).

#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_logging::channel::Fmt;
use kappa_logging::loggers::open_logger_from_formatter;
use kappa_params::exception_without_parameter::{
    empty_exceptions_caught_and_uncaught, to_json, Errors,
};
use kappa_params::remanent_parameters::{get_parameters, set_logger};
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use serde_json::{json, Value};

pub struct SplitMix(pub u64);

impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    /// uniform in [lo, hi]
    pub fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + (self.next() % ((hi - lo + 1) as u64)) as i64
    }
    pub fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

/// Number of random cases: `full * TOOLSET_SCALE` when the variable is
/// set (the full PBS run uses TOOLSET_SCALE=1 or more), 2 otherwise (quick
/// debug runs)
pub fn cases(full: usize) -> usize {
    match std::env::var("TOOLSET_SCALE")
        .ok()
        .and_then(|s| s.parse::<usize>().ok())
    {
        Some(s) => full * s,
        None => 2,
    }
}

pub fn esc_bytes(s: &[u8]) -> String {
    let mut out = String::new();
    for &c in s {
        if c >= 0x80 || c == b'\\' {
            out.push_str(&format!("\\x{c:02X}"));
        } else {
            out.push(c as char);
        }
    }
    out
}

/// A session like the oracle's `run_session`: Server-mode parameters whose
/// logger writes into a buffer, stdout captured.
pub struct Session {
    pub p: Parameters,
    pub buf: Fmt,
    pub error: Errors,
}

impl Session {
    pub fn new() -> Session {
        let p = get_parameters(None, CalledFrom::Server).unwrap();
        let buf = Fmt::buffer();
        let p = set_logger(&p, open_logger_from_formatter(None, &buf));
        ocaml_compat::stdio::capture(true);
        Session {
            p,
            buf,
            error: empty_exceptions_caught_and_uncaught(),
        }
    }

    pub fn error_count(&self) -> usize {
        kappa_params::exception_without_parameter::get_uncaught_exception_list(&self.error).len()
    }

    /// `{"errors", "log", "out"}`
    pub fn finish(self) -> Value {
        self.buf.print_flush();
        let out = ocaml_compat::stdio::capture(false)
            .map(|c| c.0)
            .unwrap_or_default();
        let errors: Value =
            serde_json::from_str(&to_json(&self.error).to_compact_string()).unwrap();
        json!({
            "errors": errors,
            "log": esc_bytes(&self.buf.contents()),
            "out": esc_bytes(&out),
        })
    }
}

fn short(v: &Value) -> String {
    let s = v.to_string();
    if s.len() > 600 {
        format!("{}...", &s[..600])
    } else {
        s
    }
}

/// first differing position of two strings / arrays, for readable failures
fn diff_at(what: &str, e: &Value, g: &Value) {
    if e == g {
        return;
    }
    match (e, g) {
        (Value::Array(a), Value::Array(b)) => {
            for (i, (x, y)) in a.iter().zip(b.iter()).enumerate() {
                if x != y {
                    panic!(
                        "{what}: element {i} (of {} / {}):\n exp {}\n got {}",
                        a.len(),
                        b.len(),
                        short(x),
                        short(y)
                    );
                }
            }
            panic!("{what}: lengths {} / {}", a.len(), b.len());
        }
        (Value::String(a), Value::String(b)) => {
            let i = a
                .bytes()
                .zip(b.bytes())
                .position(|(x, y)| x != y)
                .unwrap_or(a.len().min(b.len()));
            let lo = i.saturating_sub(200);
            panic!(
                "{what}: strings differ at byte {i} (lengths {} / {}):\n exp ...{}\n got ...{}",
                a.len(),
                b.len(),
                &a[lo..(i + 200).min(a.len())],
                &b[lo..(i + 200).min(b.len())]
            );
        }
        (Value::Object(a), Value::Object(b)) => {
            for (k, x) in a {
                diff_at(&format!("{what}.{k}"), x, b.get(k).unwrap_or(&Value::Null));
            }
            panic!("{what}: objects differ");
        }
        _ => panic!("{what}:\n exp {}\n got {}", short(e), short(g)),
    }
}

/// Compare the oracle answer with ours (results op by op, then the rest)
pub fn compare(what: &str, req_ops: &[Value], exp: &Value, results: &[Value], rest: &Value) {
    let exp_res = exp["results"].as_array().unwrap();
    for (i, (e, g)) in exp_res.iter().zip(results.iter()).enumerate() {
        diff_at(&format!("{what}: op {i} {}", short(&req_ops[i])), e, g);
    }
    if exp_res.len() != results.len() {
        panic!(
            "{what}: {} results / {} (exn {:?} / {:?}), next op {}",
            exp_res.len(),
            results.len(),
            exp.get("exn"),
            rest.get("exn"),
            req_ops
                .get(exp_res.len().min(results.len()))
                .map(short)
                .unwrap_or_default()
        );
    }
    diff_at(
        &format!("{what}: exception"),
        exp.get("exn").unwrap_or(&Value::Null),
        rest.get("exn").unwrap_or(&Value::Null),
    );
    diff_at(
        &format!("{what}: error log"),
        &exp["errors"],
        &rest["errors"],
    );
    diff_at(&format!("{what}: logger output"), &exp["log"], &rest["log"]);
    diff_at(&format!("{what}: stdout"), &exp["out"], &rest["out"]);
}
