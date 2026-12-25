//! Differential test of kappa-mvbdu (Phase 8c, KaSa's mvbdus) against the
//! oracle `oracle_kasa_mvbdu` (dev/oracle/oracle_kasa_mvbdu.ml; its header
//! documents the requests): random operation sequences run through
//! `Mvbdu_wrapper.Mvbdu` ("plain"), `Optimized_Mvbdu` ("opt") and
//! `Ckappa_sig.Views_intbdu` ("int"), comparing the results, everything
//! printed on stdout and the final error log.
//!
//! `KAPPA_MVBDU_SEED` (default 1) and `KAPPA_MVBDU_N` (default 300) pick
//! the sequences (seeds SEED..SEED+N, each run in the three modes);
//! `KAPPA_MVBDU_TRACE` prints each request and the oracle answer;
//! `KAPPA_MVBDU_OUT` (default `$TMPDIR/kappa-mvbdu-oracle`) is the working
//! directory (KaSa writes `output/profiling.html` there).
//!
//! UB-116 (fixed): a handler resumed by `restore` after another copy
//! allocated gets fresh memo tables. The oracle has the fix when it is the
//! patched `oracle_kasa_mvbdu` of `$KNOWN_DIFFS_PATCHED_BIN` whose
//! `KASA_PATCHES` lists UB-116 (docs/rust-rewrite/KNOWN_DIFFS.md, "Patched
//! KaSa oracle"); then every sequence is compared strictly, otherwise a
//! difference on a sequence that resumes a handler after work
//! ([`has_resume`]) is counted as KNOWN(UB-116) (a failure with
//! `KAPPA_MVBDU_RESUME=1`).
//! DV-3: the Rust mvbdu recursions have no depth limit; a sequence where
//! the OCaml oracle answers `Stack_overflow` and Rust computes a result is
//! counted as KNOWN(DV-3), not as a failure.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::logical_formulae::Formula;
use kappa_mvbdu::boolean_mvbdu::Handler;
use kappa_mvbdu::mvbdu_sig::Mvbdu;
use kappa_mvbdu::mvbdu_wrapper::{
    HconsedAssociationList, HconsedRangeList, HconsedRenamingList, HconsedVariablesList,
    ViewsIntbdu, mvbdu, optimized_mvbdu,
};
use kappa_params::exception::catch;
use kappa_params::exception_without_parameter::{self as ewp, Errors};
use kappa_params::remanent_parameters::get_parameters;
use kappa_params::remanent_parameters_sig::{CalledFrom, Parameters};
use ocaml_compat::stdio;
use oracle_client::{Oracle, skip_requested};
use serde_json::{Value, json};

type Range = (Option<i64>, Option<i64>);

// ---------------------------------------------------------------- generator

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn int(&mut self, n: i64) -> i64 {
        self.below(n as u64) as i64
    }
}

const NVARS: i64 = 7;
const NVALS: i64 = 4;

fn gen_pairs(r: &mut Rng) -> Value {
    let n = r.below(5);
    let mut v = Vec::new();
    for _ in 0..n {
        v.push(json!([r.int(NVARS), r.int(NVALS)]));
    }
    Value::Array(v)
}

fn gen_ints(r: &mut Rng) -> Value {
    let n = r.below(5);
    Value::Array((0..n).map(|_| json!(r.int(NVARS))).collect())
}

fn gen_opt(r: &mut Rng) -> Value {
    if r.below(4) == 0 {
        Value::Null
    } else {
        json!(r.int(NVALS))
    }
}

fn gen_ranges(r: &mut Rng) -> Value {
    let n = r.below(4);
    Value::Array(
        (0..n)
            .map(|_| json!([r.int(NVARS), [gen_opt(r), gen_opt(r)]]))
            .collect(),
    )
}

/// a sequence of `len` ops for `mode` ("plain", "opt", "int")
fn gen_ops(r: &mut Rng, int: bool, len: usize) -> Vec<Value> {
    let (mut nm, mut na, mut nv, mut nr, mut nn, mut nh) = (2u64, 0u64, 0u64, 0u64, 0u64, 0u64);
    let mut ops = Vec::new();
    const BIN: [&str; 16] = [
        "and",
        "or",
        "xor",
        "nand",
        "nor",
        "imply",
        "rev_imply",
        "equiv",
        "nimply",
        "nrev_imply",
        "bi_true",
        "bi_false",
        "fst",
        "snd",
        "nfst",
        "nsnd",
    ];
    const UN: [&str; 4] = ["not", "id", "unary_true", "unary_false"];
    while ops.len() < len {
        let cur = nm;
        let m = move |r: &mut Rng| json!(r.below(cur));
        let k = r.below(40);
        // results that add registers: count them
        let op = match k {
            0..=7 => {
                // build an mvbdu from a list
                nm += 1;
                if r.below(3) == 0 {
                    json!(["of_range_list", r.below(3), gen_ranges(r)])
                } else {
                    json!(["of_asso_list", r.below(3), gen_pairs(r)])
                }
            }
            8..=15 => {
                nm += 1;
                json!([BIN[r.below(16) as usize], m(r), m(r)])
            }
            16..=17 => {
                nm += 1;
                json!([UN[r.below(4) as usize], m(r)])
            }
            18 => {
                if r.below(2) == 0 {
                    json!(["equal", m(r), m(r)])
                } else {
                    json!(["subseteq", m(r), m(r)])
                }
            }
            19 => {
                na += 1;
                match r.below(6) {
                    0 => json!(["empty_asso"]),
                    1 if na > 1 => json!(["overwrite", r.below(na - 1), r.below(na - 1)]),
                    _ => json!(["build_asso", r.below(3), gen_pairs(r)]),
                }
            }
            20 => {
                nn += 1;
                if r.below(6) == 0 {
                    json!(["empty_ren"])
                } else {
                    json!(["build_ren", r.below(3), gen_pairs(r)])
                }
            }
            21 => {
                nv += 1;
                match r.below(6) {
                    0 => json!(["empty_vars"]),
                    1 if nv > 1 => json!(["merge", r.below(nv - 1), r.below(nv - 1)]),
                    2 => json!(["vars_of", m(r)]),
                    3 if !int => json!(["vars_of_t", r.int(NVARS + 1), m(r)]),
                    _ => json!(["build_vars", r.below(3), gen_ints(r)]),
                }
            }
            22 if !int => {
                nr += 1;
                if r.below(6) == 0 {
                    json!(["empty_range"])
                } else {
                    json!(["build_range", r.below(3), gen_ranges(r)])
                }
            }
            23 if na > 0 => {
                nm += 1;
                if r.below(2) == 0 {
                    json!(["redefine", m(r), r.below(na)])
                } else {
                    json!(["of_asso", r.below(na)])
                }
            }
            24 if nr > 0 => {
                nm += 1;
                if r.below(2) == 0 {
                    json!(["redefine_range", m(r), r.below(nr)])
                } else {
                    json!(["of_range", r.below(nr)])
                }
            }
            25 if nn > 0 => {
                nm += 1;
                json!(["rename", m(r), r.below(nn)])
            }
            26..=27 if nv > 0 => {
                nm += 1;
                match r.below(3) {
                    0 => json!(["keep", m(r), r.below(nv)]),
                    1 if !int => json!(["keep_t", r.int(NVARS + 1), m(r), r.below(nv)]),
                    _ => json!(["away", m(r), r.below(nv)]),
                }
            }
            28 => match r.below(5) {
                0 if nv > 0 => json!(["nbr", r.below(nv)]),
                1 if nv > 0 => json!(["ext_vars", r.below(nv)]),
                2 if na > 0 => json!(["ext_asso", r.below(na)]),
                3 if nr > 0 => json!(["ext_range", r.below(nr)]),
                _ => json!(["ext_mvbdu", m(r)]),
            },
            29 if !int => json!(["param", r.int(NVARS + 1), m(r)]),
            30 => {
                // decompositions add an unknown number of registers: count
                // them as the run does (not needed: ops only refer to the
                // registers known here)
                match r.below(5) {
                    0 => json!(["cart_abs", m(r)]),
                    1 if !int => json!(["cart_abs_t", r.int(NVARS + 1), m(r)]),
                    2 => json!(["cart_dec", m(r), r.int(4)]),
                    3 if !int => json!(["full_cart_t", r.int(NVARS + 1), m(r)]),
                    _ => json!(["full_cart", m(r)]),
                }
            }
            31 => {
                if r.below(2) == 0 {
                    json!(["width", m(r)])
                } else {
                    json!(["height", m(r)])
                }
            }
            32 => json!(["formula", r.below(2) == 0, m(r)]),
            33 if !int => json!(["last_entry"]),
            34 if !int => {
                nh += 1;
                json!(["save"])
            }
            35 if !int && nh > 0 => json!(["restore", r.below(nh)]),
            36 => {
                nm += 1;
                json!([if r.below(2) == 0 { "true" } else { "false" }])
            }
            _ => continue,
        };
        ops.push(op);
    }
    ops
}

// ---------------------------------------------------------------- rust side

fn ix(v: &Value) -> usize {
    v.as_u64().unwrap() as usize
}
fn int(v: &Value) -> i64 {
    v.as_i64().unwrap()
}
fn pairs(v: &Value) -> Vec<(i64, i64)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| (int(&x[0]), int(&x[1])))
        .collect()
}
fn ints(v: &Value) -> Vec<i64> {
    v.as_array().unwrap().iter().map(int).collect()
}
fn ranges(v: &Value) -> Vec<(i64, Range)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|x| (int(&x[0]), (x[1][0].as_i64(), x[1][1].as_i64())))
        .collect()
}
fn jpairs(l: &[(i64, i64)]) -> Value {
    Value::Array(l.iter().map(|(a, b)| json!([a, b])).collect())
}
fn jranges(l: &[(i64, Range)]) -> Value {
    Value::Array(l.iter().map(|(a, (b, c))| json!([a, [b, c]])).collect())
}
fn formula(f: &Formula<i64>) -> String {
    match f {
        Formula::P(a) => format!("P{a}"),
        Formula::Not(a) => format!("(not {})", formula(a)),
        Formula::Imply(a, b) => format!("({} => {})", formula(a), formula(b)),
        Formula::And(a, b) => format!("({} and {})", formula(a), formula(b)),
        Formula::Or(a, b) => format!("({} or {})", formula(a), formula(b)),
        Formula::False => "F".into(),
        Formula::True => "T".into(),
    }
}

macro_rules! run_mode {
    ($d:tt, $fname:ident, $($m:tt)+) => {
        fn $fname(p: &Parameters, ops: &[Value]) -> (Vec<Value>, Errors) {
            use $($m)+ as M;
            let (mut error, mut handler) = M::reset(p, ewp::empty_exceptions_caught_and_uncaught());
            let mut m: Vec<Mvbdu> = Vec::new();
            let mut a: Vec<HconsedAssociationList> = Vec::new();
            let mut v: Vec<HconsedVariablesList> = Vec::new();
            let mut r: Vec<HconsedRangeList> = Vec::new();
            let mut n: Vec<HconsedRenamingList> = Vec::new();
            let mut hs: Vec<Handler> = Vec::new();
            let mut res: Vec<Value> = Vec::new();
            macro_rules! lift {
                ($d f:expr $d(, $d arg:expr)*) => {{
                    let (e, h, x) = $d f(p, handler, error $d(, $d arg)*);
                    handler = h;
                    error = e;
                    x
                }};
            }
            macro_rules! new_m {
                ($d x:expr) => {{
                    let x = $d x;
                    M::print(p, &x);
                    m.push(x);
                    res.push(json!("m"));
                }};
            }
            macro_rules! new_a {
                ($d x:expr) => {{
                    let x = $d x;
                    M::print_association_list(p, &x);
                    res.push(json!(M::hash_of_association_list(&x)));
                    a.push(x);
                }};
            }
            macro_rules! new_v {
                ($d x:expr) => {{
                    let x = $d x;
                    M::print_variables_list(p, &x);
                    res.push(json!(M::hash_of_variables_list(&x)));
                    v.push(x);
                }};
            }
            macro_rules! new_r {
                ($d x:expr) => {{
                    let x = $d x;
                    let l = lift!(M::extensional_of_range_list, &x);
                    res.push(json!([M::hash_of_range_list(&x), jranges(&l)]));
                    r.push(x);
                }};
            }
            new_m!(lift!(M::mvbdu_false));
            new_m!(lift!(M::mvbdu_true));
            for op in ops {
                let o = op.as_array().unwrap();
                let name = o[0].as_str().unwrap();
                match name {
                    "true" => new_m!(lift!(M::mvbdu_true)),
                    "false" => new_m!(lift!(M::mvbdu_false)),
                    "not" => { let x = m[ix(&o[1])].clone(); new_m!(lift!(M::mvbdu_not, &x)) }
                    "id" => { let x = m[ix(&o[1])].clone(); new_m!(lift!(M::mvbdu_id, &x)) }
                    "unary_true" => { let x = m[ix(&o[1])].clone(); new_m!(lift!(M::mvbdu_unary_true, &x)) }
                    "unary_false" => { let x = m[ix(&o[1])].clone(); new_m!(lift!(M::mvbdu_unary_false, &x)) }
                    "and" | "or" | "xor" | "nand" | "nor" | "imply" | "rev_imply" | "equiv" | "nimply"
                    | "nrev_imply" | "bi_true" | "bi_false" | "fst" | "snd" | "nfst" | "nsnd" => {
                        let (x, y) = (m[ix(&o[1])].clone(), m[ix(&o[2])].clone());
                        let f = match name {
                            "and" => M::mvbdu_and,
                            "or" => M::mvbdu_or,
                            "xor" => M::mvbdu_xor,
                            "nand" => M::mvbdu_nand,
                            "nor" => M::mvbdu_nor,
                            "imply" => M::mvbdu_imply,
                            "rev_imply" => M::mvbdu_rev_imply,
                            "equiv" => M::mvbdu_equiv,
                            "nimply" => M::mvbdu_nimply,
                            "nrev_imply" => M::mvbdu_nrev_imply,
                            "bi_true" => M::mvbdu_bi_true,
                            "bi_false" => M::mvbdu_bi_false,
                            "fst" => M::mvbdu_fst,
                            "snd" => M::mvbdu_snd,
                            "nfst" => M::mvbdu_nfst,
                            _ => M::mvbdu_nsnd,
                        };
                        new_m!(lift!(f, &x, &y))
                    }
                    "equal" => res.push(json!(M::equal(&m[ix(&o[1])], &m[ix(&o[2])]))),
                    "subseteq" => {
                        let (x, y) = (m[ix(&o[1])].clone(), m[ix(&o[2])].clone());
                        let b = lift!(M::mvbdu_subseteq, &x, &y);
                        res.push(json!(b))
                    }
                    "redefine" => { let (x, l) = (m[ix(&o[1])].clone(), a[ix(&o[2])].clone()); new_m!(lift!(M::mvbdu_redefine, &x, &l)) }
                    "redefine_range" => { let (x, l) = (m[ix(&o[1])].clone(), r[ix(&o[2])].clone()); new_m!(lift!(M::mvbdu_redefine_range, &x, &l)) }
                    "rename" => { let (x, l) = (m[ix(&o[1])].clone(), n[ix(&o[2])].clone()); new_m!(lift!(M::mvbdu_rename, &x, &l)) }
                    "keep" => { let (x, l) = (m[ix(&o[1])].clone(), v[ix(&o[2])].clone()); new_m!(lift!(M::mvbdu_project_keep_only, &x, &l)) }
                    "keep_t" => {
                        let (x, l) = (m[ix(&o[2])].clone(), v[ix(&o[3])].clone());
                        new_m!(lift!(M::mvbdu_project_keep_only_with_threshold, int(&o[1]), &x, &l))
                    }
                    "away" => { let (x, l) = (m[ix(&o[1])].clone(), v[ix(&o[2])].clone()); new_m!(lift!(M::mvbdu_project_abstract_away, &x, &l)) }
                    "of_asso" => { let l = a[ix(&o[1])].clone(); new_m!(lift!(M::mvbdu_of_hconsed_asso, &l)) }
                    "of_range" => { let l = r[ix(&o[1])].clone(); new_m!(lift!(M::mvbdu_of_hconsed_range, &l)) }
                    "of_asso_list" => {
                        let f = match int(&o[1]) { 0 => M::mvbdu_of_association_list, 1 => M::mvbdu_of_sorted_association_list, _ => M::mvbdu_of_reverse_sorted_association_list };
                        new_m!(lift!(f, &pairs(&o[2])))
                    }
                    "of_range_list" => {
                        let f = match int(&o[1]) { 0 => M::mvbdu_of_range_list, 1 => M::mvbdu_of_sorted_range_list, _ => M::mvbdu_of_reverse_sorted_range_list };
                        new_m!(lift!(f, &ranges(&o[2])))
                    }
                    "build_asso" => {
                        let f = match int(&o[1]) { 0 => M::build_association_list, 1 => M::build_sorted_association_list, _ => M::build_reverse_sorted_association_list };
                        new_a!(lift!(f, &pairs(&o[2])))
                    }
                    "build_ren" => {
                        let f = match int(&o[1]) { 0 => M::build_renaming_list, 1 => M::build_sorted_renaming_list, _ => M::build_reverse_sorted_renaming_list };
                        let x = lift!(f, &pairs(&o[2]));
                        n.push(x);
                        res.push(json!("n"))
                    }
                    "build_range" => {
                        let f = match int(&o[1]) { 0 => M::build_range_list, 1 => M::build_sorted_range_list, _ => M::build_reverse_sorted_range_list };
                        new_r!(lift!(f, &ranges(&o[2])))
                    }
                    "build_vars" => {
                        let f = match int(&o[1]) { 0 => M::build_variables_list, 1 => M::build_sorted_variables_list, _ => M::build_reverse_sorted_variables_list };
                        new_v!(lift!(f, &ints(&o[2])))
                    }
                    "empty_asso" => new_a!(lift!(M::empty_association_list)),
                    "empty_ren" => { let x = lift!(M::empty_renaming_list); n.push(x); res.push(json!("n")) }
                    "empty_range" => new_r!(lift!(M::empty_range_list)),
                    "empty_vars" => new_v!(lift!(M::empty_variables_list)),
                    "overwrite" => { let (x, y) = (a[ix(&o[1])].clone(), a[ix(&o[2])].clone()); new_a!(lift!(M::overwrite_association_lists, &x, &y)) }
                    "merge" => { let (x, y) = (v[ix(&o[1])].clone(), v[ix(&o[2])].clone()); new_v!(lift!(M::merge_variables_lists, &x, &y)) }
                    "nbr" => { let x = v[ix(&o[1])].clone(); let k = lift!(M::nbr_variables, &x); res.push(json!(k)) }
                    "ext_vars" => { let x = v[ix(&o[1])].clone(); let l = lift!(M::extensional_of_variables_list, &x); res.push(json!(*l)) }
                    "ext_asso" => { let x = a[ix(&o[1])].clone(); let l = lift!(M::extensional_of_association_list, &x); res.push(jpairs(&l)) }
                    "ext_range" => { let x = r[ix(&o[1])].clone(); let l = lift!(M::extensional_of_range_list, &x); res.push(jranges(&l)) }
                    "ext_mvbdu" => {
                        let x = m[ix(&o[1])].clone();
                        let l = lift!(M::extensional_of_mvbdu, &x);
                        res.push(Value::Array(l.iter().map(|y| jpairs(y)).collect()))
                    }
                    "param" => {
                        let x = m[ix(&o[2])].clone();
                        let l = lift!(M::parametric_conditions_of_mvbdu, int(&o[1]), &x);
                        let out: Vec<Value> = l.iter().map(|(l, b)| { M::print(p, b); jpairs(l) }).collect();
                        res.push(Value::Array(out))
                    }
                    "vars_of" => { let x = m[ix(&o[1])].clone(); new_v!(lift!(M::variables_list_of_mvbdu, &x)) }
                    "vars_of_t" => { let x = m[ix(&o[2])].clone(); new_v!(lift!(M::variables_list_of_mvbdu_with_threshold, int(&o[1]), &x)) }
                    "cart_abs" | "full_cart" => {
                        let x = m[ix(&o[1])].clone();
                        let l = if name == "cart_abs" { lift!(M::mvbdu_cartesian_abstraction, &x) } else { lift!(M::mvbdu_full_cartesian_decomposition, &x) };
                        let k = l.len();
                        for y in l { new_m!(y) }
                        res.push(json!(k))
                    }
                    "cart_abs_t" | "full_cart_t" => {
                        let x = m[ix(&o[2])].clone();
                        let t = int(&o[1]);
                        let l = if name == "cart_abs_t" {
                            lift!(M::mvbdu_cartesian_abstraction_with_threshold, t, &x)
                        } else {
                            lift!(M::mvbdu_full_cartesian_decomposition_with_threshold, t, &x)
                        };
                        let k = l.len();
                        for y in l { new_m!(y) }
                        res.push(json!(k))
                    }
                    "cart_dec" => {
                        let x = m[ix(&o[1])].clone();
                        let (b, l) = lift!(M::mvbdu_cartesian_decomposition_depth, &x, int(&o[2]));
                        match b { None => res.push(Value::Null), Some(b) => new_m!(b) }
                        let k = l.len();
                        for y in l { new_m!(y) }
                        res.push(json!(k))
                    }
                    "width" => { let x = m[ix(&o[1])].clone(); let k = lift!(M::mvbdu_width, &x); res.push(json!(k)) }
                    "height" => { let x = m[ix(&o[1])].clone(); let k = lift!(M::mvbdu_height, &x); res.push(json!(k)) }
                    "formula" => {
                        let x = m[ix(&o[2])].clone();
                        let c = o[1].as_bool().unwrap();
                        let (e, h, f) = M::mvbdu_to_formula(c, p, handler, error, &x);
                        handler = h;
                        error = e;
                        res.push(json!(formula(&f)))
                    }
                    "last_entry" => { let k = lift!(M::last_entry); res.push(json!(k)) }
                    "save" => { hs.push(handler.clone()); res.push(Value::Null) }
                    "restore" => { handler = hs[ix(&o[1])].clone(); res.push(Value::Null) }
                    _ => panic!("bad op {op}"),
                }
            }
            drop(handler);
            (res, error)
        }
    };
}

run_mode!($, run_plain, mvbdu);
run_mode!($, run_opt, optimized_mvbdu);

fn run_int(p: &Parameters, ops: &[Value]) -> (Vec<Value>, Errors) {
    type I = ViewsIntbdu;
    let (mut error, h) = mvbdu::reset(p, ewp::empty_exceptions_caught_and_uncaught());
    I::import_handler(h);
    let mut m: Vec<Mvbdu> = Vec::new();
    let mut a: Vec<HconsedAssociationList> = Vec::new();
    let mut v: Vec<HconsedVariablesList> = Vec::new();
    let mut n: Vec<HconsedRenamingList> = Vec::new();
    let mut res: Vec<Value> = Vec::new();
    macro_rules! new_m {
        ($x:expr) => {{
            let x = $x;
            I::print(p, &x);
            m.push(x);
            res.push(json!("m"));
        }};
    }
    macro_rules! new_a {
        ($x:expr) => {{
            let x = $x;
            I::print_association_list(p, &x);
            res.push(json!(I::hash_of_association_list(&x)));
            a.push(x);
        }};
    }
    macro_rules! new_v {
        ($x:expr) => {{
            let x = $x;
            I::print_variables_list(p, &x);
            res.push(json!(I::hash_of_variables_list(&x)));
            v.push(x);
        }};
    }
    new_m!(I::mvbdu_false());
    new_m!(I::mvbdu_true());
    for op in ops {
        let o = op.as_array().unwrap();
        let name = o[0].as_str().unwrap();
        let mm = |k: usize| m[ix(&o[k])].clone();
        match name {
            "true" => new_m!(I::mvbdu_true()),
            "false" => new_m!(I::mvbdu_false()),
            "not" => {
                let x = mm(1);
                new_m!(I::mvbdu_not(&x))
            }
            "id" => {
                let x = mm(1);
                new_m!(I::mvbdu_id(&x))
            }
            "unary_true" => {
                let x = mm(1);
                new_m!(I::mvbdu_unary_true(&x))
            }
            "unary_false" => {
                let x = mm(1);
                new_m!(I::mvbdu_unary_false(&x))
            }
            "and" | "or" | "xor" | "nand" | "nor" | "imply" | "rev_imply" | "equiv" | "nimply"
            | "nrev_imply" | "bi_true" | "bi_false" | "fst" | "snd" | "nfst" | "nsnd" => {
                let (x, y) = (mm(1), mm(2));
                let f: fn(&Mvbdu, &Mvbdu) -> Mvbdu = match name {
                    "and" => I::mvbdu_and,
                    "or" => I::mvbdu_or,
                    "xor" => I::mvbdu_xor,
                    "nand" => I::mvbdu_nand,
                    "nor" => I::mvbdu_nor,
                    "imply" => I::mvbdu_imply,
                    "rev_imply" => I::mvbdu_rev_imply,
                    "equiv" => I::mvbdu_equiv,
                    "nimply" => I::mvbdu_nimply,
                    "nrev_imply" => I::mvbdu_nrev_imply,
                    "bi_true" => I::mvbdu_bi_true,
                    "bi_false" => I::mvbdu_bi_false,
                    "fst" => I::mvbdu_fst,
                    "snd" => I::mvbdu_snd,
                    "nfst" => I::mvbdu_nfst,
                    _ => I::mvbdu_nsnd,
                };
                new_m!(f(&x, &y))
            }
            "equal" => {
                let b = I::equal(&mm(1), &mm(2));
                res.push(json!(b))
            }
            "subseteq" => {
                let b = I::mvbdu_subseteq(&mm(1), &mm(2));
                res.push(json!(b))
            }
            "redefine" => {
                let (x, l) = (mm(1), a[ix(&o[2])].clone());
                new_m!(I::mvbdu_redefine(&x, &l))
            }
            "rename" => {
                let (x, l) = (mm(1), n[ix(&o[2])].clone());
                new_m!(I::mvbdu_rename(&x, &l))
            }
            "keep" => {
                let (x, l) = (mm(1), v[ix(&o[2])].clone());
                new_m!(I::mvbdu_project_keep_only(&x, &l))
            }
            "away" => {
                let (x, l) = (mm(1), v[ix(&o[2])].clone());
                new_m!(I::mvbdu_project_abstract_away(&x, &l))
            }
            "of_asso" => {
                let l = a[ix(&o[1])].clone();
                new_m!(I::mvbdu_of_hconsed_asso(&l))
            }
            "of_asso_list" => {
                let f = match int(&o[1]) {
                    0 => I::mvbdu_of_association_list,
                    1 => I::mvbdu_of_sorted_association_list,
                    _ => I::mvbdu_of_reverse_sorted_association_list,
                };
                new_m!(f(&pairs(&o[2])))
            }
            "of_range_list" => {
                let f = match int(&o[1]) {
                    0 => I::mvbdu_of_range_list,
                    1 => I::mvbdu_of_sorted_range_list,
                    _ => I::mvbdu_of_reverse_sorted_range_list,
                };
                new_m!(f(&ranges(&o[2])))
            }
            "build_asso" => {
                let f = match int(&o[1]) {
                    0 => I::build_association_list,
                    1 => I::build_sorted_association_list,
                    _ => I::build_reverse_sorted_association_list,
                };
                new_a!(f(&pairs(&o[2])))
            }
            "build_ren" => {
                let f = match int(&o[1]) {
                    0 => I::build_renaming_list,
                    1 => I::build_sorted_renaming_list,
                    _ => I::build_reverse_sorted_renaming_list,
                };
                n.push(f(&pairs(&o[2])));
                res.push(json!("n"))
            }
            "build_vars" => {
                let f = match int(&o[1]) {
                    0 => I::build_variables_list,
                    1 => I::build_sorted_variables_list,
                    _ => I::build_reverse_sorted_variables_list,
                };
                new_v!(f(&ints(&o[2])))
            }
            "empty_asso" => new_a!(I::empty_association_list()),
            "empty_ren" => {
                n.push(I::empty_renaming_list());
                res.push(json!("n"))
            }
            "empty_vars" => new_v!(I::empty_variables_list()),
            "overwrite" => {
                let (x, y) = (a[ix(&o[1])].clone(), a[ix(&o[2])].clone());
                new_a!(I::overwrite_association_lists(&x, &y))
            }
            "merge" => {
                let (x, y) = (v[ix(&o[1])].clone(), v[ix(&o[2])].clone());
                new_v!(I::merge_variables_lists(&x, &y))
            }
            "nbr" => {
                let k = I::nbr_variables(&v[ix(&o[1])]);
                res.push(json!(k))
            }
            "ext_vars" => {
                let l = I::extensional_of_variables_list(&v[ix(&o[1])]);
                res.push(json!(*l))
            }
            "ext_asso" => {
                let l = I::extensional_of_association_list(&a[ix(&o[1])]);
                res.push(jpairs(&l))
            }
            "ext_mvbdu" => {
                let l = I::extensional_of_mvbdu(&mm(1));
                res.push(Value::Array(l.iter().map(|y| jpairs(y)).collect()))
            }
            "vars_of" => {
                let x = mm(1);
                new_v!(I::variables_list_of_mvbdu(&x))
            }
            "cart_abs" | "full_cart" => {
                let x = mm(1);
                let l = if name == "cart_abs" {
                    I::mvbdu_cartesian_abstraction(&x)
                } else {
                    I::mvbdu_full_cartesian_decomposition(&x)
                };
                let k = l.len();
                for y in l {
                    new_m!(y)
                }
                res.push(json!(k))
            }
            "cart_dec" => {
                let x = mm(1);
                let (b, l) = I::mvbdu_cartesian_decomposition_depth(&x, int(&o[2]));
                match b {
                    None => res.push(Value::Null),
                    Some(b) => new_m!(b),
                }
                let k = l.len();
                for y in l {
                    new_m!(y)
                }
                res.push(json!(k))
            }
            "width" => {
                let k = I::mvbdu_width(&mm(1));
                res.push(json!(k))
            }
            "height" => {
                let k = I::mvbdu_height(&mm(1));
                res.push(json!(k))
            }
            "formula" => {
                let f = I::mvbdu_to_formula(o[1].as_bool().unwrap(), &mm(2));
                res.push(json!(formula(&f)))
            }
            _ => panic!("bad op {op}"),
        }
    }
    let (e, h) = I::export_handler(error);
    error = e;
    let last = match h {
        None => Value::Null,
        Some(h) => {
            let (e, _, k) = mvbdu::last_entry(p, h, error);
            error = e;
            json!(k)
        }
    };
    // `List.rev (last :: !results)`: last at the end
    let mut out = res;
    out.push(last);
    (out, error)
}

fn flush_std() {
    stdio::with_out(|f| f.print_flush());
    stdio::with_err(|f| f.print_flush());
    stdio::flush_out();
    stdio::flush_err();
}

fn ostr(b: &[u8]) -> String {
    b.iter().map(|&c| char::from(c)).collect()
}

fn rust_answer(p: &Parameters, mode: &str, ops: &[Value]) -> Value {
    flush_std();
    stdio::capture(true);
    let r = catch(|| match mode {
        "opt" => run_opt(p, ops),
        "int" => run_int(p, ops),
        _ => run_plain(p, ops),
    });
    flush_std();
    let (out, _) = stdio::capture(false).unwrap();
    match r {
        Ok((results, error)) => {
            let j: Value = serde_json::from_str(&ewp::to_json(&error).to_compact_string()).unwrap();
            json!({"results": results, "out": ostr(&out), "errors": j})
        }
        Err(e) => json!({"out": ostr(&out), "exn": e.to_printexc()}),
    }
}

fn first_diff(a: &Value, b: &Value, path: &str) -> String {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for (k, v) in x {
                match y.get(k) {
                    None => return format!("{path}/{k}: missing in rust"),
                    Some(w) if v != w => return first_diff(v, w, &format!("{path}/{k}")),
                    _ => (),
                }
            }
            format!("{path}: keys differ")
        }
        (Value::Array(x), Value::Array(y)) => {
            for (i, (v, w)) in x.iter().zip(y).enumerate() {
                if v != w {
                    return first_diff(v, w, &format!("{path}/{i}"));
                }
            }
            format!("{path}: lengths {} vs {}", x.len(), y.len())
        }
        (Value::String(x), Value::String(y)) => {
            let i = x.bytes().zip(y.bytes()).take_while(|(c, d)| c == d).count();
            let lo = x[..i].rfind('\n').map_or(0, |k| k + 1);
            let ctx = |s: &str| s.get(lo..(i + 200).min(s.len())).unwrap_or("").to_string();
            format!(
                "{path}: at byte {i}:\n--- ocaml\n{}\n--- rust\n{}",
                ctx(x),
                ctx(y)
            )
        }
        _ => format!("{path}: {a} vs {b}"),
    }
}

/// on a 1 GiB stack, as KaSa (kasa/src/main.rs): the mvbdu recursions
/// have no depth limit (DV-3)
#[test]
fn mvbdu_vs_oracle_kasa_mvbdu() {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(run_all)
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// the oracle is the patched one with the UB-116 fix
fn oracle_has_ub116() -> bool {
    oracle_client::patched_kasa_dir().is_some_and(|d| {
        std::fs::read_to_string(d.join("KASA_PATCHES")).is_ok_and(|l| l.lines().any(|l| l.trim() == "UB-116"))
    })
}

/// a `restore` after an operation that may allocate, followed by another
/// such operation: the resumed handler meets the memo tables of a newer
/// copy (UB-116: the unpatched oracle shares them)
fn has_resume(ops: &[Value]) -> bool {
    let (mut saved, mut worked, mut armed) = (false, false, false);
    for o in ops {
        match o[0].as_str() {
            Some("save") => saved = true,
            Some("restore") => armed |= saved && worked,
            Some("last_entry") => {}
            _ if armed => return true,
            _ => worked |= saved,
        }
    }
    false
}

/// the sequences of seeds `seeds` in `mode` (the generator of `run_all`)
fn seq_ops(seed: u64, mode: &str) -> Vec<Value> {
    let mut r = Rng(seed.wrapping_mul(0x1000_0000_01B3) ^ 0x5bd1_e995);
    let len = 5 + r.below(60) as usize;
    gen_ops(&mut r, mode == "int", len)
}

/// UB-116: the seed-2325 sequence (save, work, restore, project_keep_only)
/// recursed until `Stack_overflow` with the shared memo tables; with the
/// fix it terminates, and the resumed handler was detected
#[test]
fn ub116_seed2325_terminates() {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(|| {
            work_dir();
            let p = get_parameters(None, CalledFrom::KaSa).unwrap();
            for mode in ["plain", "opt"] {
                let ops = seq_ops(2325, mode);
                let before = kappa_mvbdu::boolean_mvbdu::stale_resume_count();
                let got = rust_answer(&p, mode, &ops);
                assert!(got.get("exn").is_none(), "seed 2325 {mode}: {got}");
                if has_resume(&ops) {
                    assert!(kappa_mvbdu::boolean_mvbdu::stale_resume_count() > before, "seed 2325 {mode}: no resume detected");
                }
            }
        })
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// UB-116: without `restore` no handler is ever resumed, so the memo
/// tables are never replaced
#[test]
fn ub116_no_refresh_without_resume() {
    std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(|| {
            work_dir();
            let p = get_parameters(None, CalledFrom::KaSa).unwrap();
            let before = kappa_mvbdu::boolean_mvbdu::stale_resume_count();
            for seed in 1..=300 {
                for mode in ["plain", "opt", "int"] {
                    let ops: Vec<Value> = seq_ops(seed, mode).into_iter().filter(|o| o[0] != "restore").collect();
                    let _ = rust_answer(&p, mode, &ops);
                }
            }
            assert_eq!(kappa_mvbdu::boolean_mvbdu::stale_resume_count(), before);
        })
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

/// KaSa's parameters (and the oracle) write output/profiling.html in the
/// current directory: every test that builds parameters first moves the
/// process outside the source tree (all of them to the same directory, so
/// the tests running in parallel cannot leave a stray file in the crate)
fn work_dir() {
    let dir = std::env::var("KAPPA_MVBDU_OUT")
        .map_or_else(|_| std::env::temp_dir().join("kappa-mvbdu-oracle"), std::path::PathBuf::from);
    // (the oracle dies at start-up when output/ is missing)
    std::fs::create_dir_all(dir.join("output")).unwrap();
    std::env::set_current_dir(&dir).unwrap();
}

fn run_all() {
    work_dir();
    let mut oracle = match Oracle::spawn_kasa("oracle_kasa_mvbdu") {
        Ok(o) => o,
        Err(e) if skip_requested() => {
            eprintln!("skipping: {e}");
            return;
        }
        Err(e) => panic!("{e}"),
    };
    let seed0: u64 = std::env::var("KAPPA_MVBDU_SEED").map_or(1, |s| s.parse().unwrap());
    let nseq: u64 = std::env::var("KAPPA_MVBDU_N").map_or(300, |s| s.parse().unwrap());
    let p = get_parameters(None, CalledFrom::KaSa).unwrap();
    // the first init of each instance, as the oracle at start-up
    flush_std();
    stdio::capture(true);
    let _ = mvbdu::init(&p, ewp::empty_exceptions_caught_and_uncaught());
    let _ = optimized_mvbdu::init(&p, ewp::empty_exceptions_caught_and_uncaught());
    flush_std();
    let _ = stdio::capture(false);
    let mut n = 0;
    let mut known_ub116 = 0;
    let mut known_dv3 = 0;
    let mut failures = Vec::new();
    // KAPPA_MVBDU_RESUME=1: a difference on a resume sequence is a failure
    // even with the unpatched oracle (probe P13d)
    let ub116 = oracle_has_ub116() || std::env::var("KAPPA_MVBDU_RESUME").is_ok_and(|v| v == "1");
    for seed in seed0..seed0 + nseq {
        for mode in ["plain", "opt", "int"] {
            let ops = seq_ops(seed, mode);
            let req = json!({"cmd": "mvbdu", "mode": mode, "ops": ops});
            let expected = match oracle.call(&req) {
                Ok(v) => v,
                Err(e) => {
                    failures.push(format!("seed {seed} {mode}: oracle failed: {e}"));
                    oracle = Oracle::spawn_kasa("oracle_kasa_mvbdu").unwrap();
                    continue;
                }
            };
            if std::env::var("KAPPA_MVBDU_TRACE").is_ok() {
                eprintln!("REQ {req}\nOCAML {expected}");
            }
            let got = rust_answer(&p, mode, &ops);
            n += 1;
            // UB-116: the unpatched oracle shares the memo tables with the
            // resumed handler (stale results, endless recursion):
            // KNOWN(UB-116). DV-3: Rust has no depth limit; where OCaml's
            // native stack overflows, Rust's answer is the computed result:
            // KNOWN(DV-3)
            let ocaml_overflow = expected.get("exn").is_some_and(|e| e.to_string().contains("Stack_overflow"));
            if expected != got && !ub116 && has_resume(&ops) {
                known_ub116 += 1;
            } else if expected != got && ocaml_overflow && got.get("exn").is_none() {
                known_dv3 += 1;
            } else if expected != got {
                failures.push(format!(
                    "seed {seed} {mode}: {}\nops {}",
                    first_diff(&expected, &got, ""),
                    req
                ));
            }
        }
    }
    eprintln!(
        "mvbdu_vs_oracle_kasa_mvbdu: {n} runs, {} failures, {known_ub116} KNOWN(UB-116) (resume after work, oracle without the fix), {known_dv3} KNOWN(DV-3) (OCaml Stack_overflow)",
        failures.len()
    );
    for f in failures.iter().take(5) {
        eprintln!("FAIL {f}");
    }
    assert!(
        failures.is_empty(),
        "{}",
        failures
            .iter()
            .take(3)
            .cloned()
            .collect::<Vec<_>>()
            .join("\n")
    );
}
