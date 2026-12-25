//! Regression tests of the KaStor fixes of batch b2 (docs/rust-rewrite/
//! UPSTREAM_BUGS.md): UB-33 (trace field order), UB-65 (one
//! `Build_configuration` task per causal-past fold), UB-68 (`Init` steps with
//! a `Bind`), UB-75 (no alpha-conversion after `Neutral` stages), UB-77 and
//! UB-78 (command-line errors and texts), UB-79 (`CONFIG` updates the levels
//! in force). The Rust `KaStor` alone; the comparison with the patched OCaml
//! is `compare_ocaml.rs`.
//!
//! Inputs (tests/data): `bond_trace.json`, the trace of `bond.ka` (10
//! `A(x[1]), B(y[1]{u})` dimers, `$TRACK B(y{p})`; OCaml KaSim `-seed 1 -u
//! event -l 5`); `ub68_init_bind.json`, the same trace whose first `Init`
//! writes the bond as one `Bind` instead of two `Bind_to`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn kastor() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_KaStor"))
}

fn data(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/data").join(name)
}

fn work(sub: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kastor-ub-b2").join(sub);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

struct Out {
    out: String,
    err: String,
    code: Option<i32>,
}

fn run(dir: &Path, args: &[&str], stdin: Option<&[u8]>) -> Out {
    let mut c = Command::new(kastor());
    c.args(args)
        .current_dir(dir)
        .stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut ch = c.spawn().unwrap();
    if let Some(i) = stdin {
        let mut w = ch.stdin.take().unwrap();
        let i = i.to_vec();
        std::thread::spawn(move || {
            let _ = w.write_all(&i);
        });
    }
    let o = ch.wait_with_output().unwrap();
    Out {
        out: String::from_utf8_lossy(&o.stdout).into_owned(),
        err: String::from_utf8_lossy(&o.stderr).into_owned(),
        code: o.status.code(),
    }
}

/// The story files (`cflow_*`) of `dir/out`, without the timing lines
fn stories(dir: &Path) -> Vec<(String, String)> {
    let mut v: Vec<(String, String)> = std::fs::read_dir(dir.join("out"))
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("cflow_"))
        .map(|p| {
            let t = std::fs::read_to_string(&p).unwrap();
            let t: Vec<&str> = t.lines().filter(|l| !l.contains("generation time")).collect();
            (p.file_name().unwrap().to_string_lossy().into_owned(), t.join("\n"))
        })
        .collect();
    v.sort();
    v
}

/// The top-level fields of the test trace, as raw text (the values keep
/// their bytes: `Model.of_yojson` needs the writer's key order inside the
/// model)
fn trace_fields() -> std::collections::BTreeMap<String, String> {
    let text = std::fs::read_to_string(data("bond_trace.json")).unwrap();
    let mut lb = kappa_trace::yojson::Lb::new(text.as_bytes(), None);
    let mut m = std::collections::BTreeMap::new();
    lb.read_space().unwrap();
    lb.read_lcurl().unwrap();
    loop {
        lb.read_space().unwrap();
        let k = String::from_utf8(lb.read_ident().unwrap()).unwrap();
        lb.read_space().unwrap();
        lb.read_colon().unwrap();
        lb.read_space().unwrap();
        let a = lb.position();
        lb.skip_json().unwrap();
        m.insert(k, text[a..lb.position()].to_string());
        lb.read_space().unwrap();
        if lb.read_object_sep().is_err() {
            return m;
        }
    }
}

/// A trace object with the given fields (raw values), in this order
fn trace_with(fields: &[(&str, &str)]) -> String {
    let body: Vec<String> = fields.iter().map(|(k, v)| format!("\"{k}\":{v}")).collect();
    format!("{{{}}}", body.join(","))
}

#[test]
fn ub33_trace_fields_in_any_order() {
    let t = trace_fields();
    let reference = {
        let d = work("ub33/ref");
        let o = run(&d, &["--weak", "-d", "out", data("bond_trace.json").to_str().unwrap()], None);
        assert_eq!(o.code, Some(0), "{}", o.err);
        stories(&d)
    };
    assert!(!reference.is_empty());
    for (name, fields) in [
        ("trace_first", vec![("trace", &t["trace"][..]), ("uuid", &t["uuid"][..]), ("model", &t["model"][..]), ("dict", &t["dict"][..])]),
        ("extra_no_dict", vec![("producer", "\"x\""), ("model", &t["model"][..]), ("trace", &t["trace"][..])]),
        ("uuid_last", vec![("dict", &t["dict"][..]), ("model", &t["model"][..]), ("trace", &t["trace"][..]), ("uuid", &t["uuid"][..])]),
    ] {
        let d = work(&format!("ub33/{name}"));
        std::fs::write(d.join("t.json"), trace_with(&fields)).unwrap();
        let o = run(&d, &["--weak", "-d", "out", "t.json"], None);
        assert_eq!(o.code, Some(0), "{name}: {}", o.err);
        assert_eq!(stories(&d), reference, "{name}");
    }
    for (name, fields, msg) in [
        ("no_model", vec![("dict", &t["dict"][..]), ("trace", &t["trace"][..])], r#"trace lacks the field \"model\""#),
        ("no_trace", vec![("model", &t["model"][..])], r#"trace lacks the field \"trace\""#),
        ("two_models", vec![("model", &t["model"][..]), ("model", &t["model"][..])], r#"trace has the field \"model\" twice"#),
        ("trace_not_list", vec![("trace", "3"), ("model", &t["model"][..])], r#"the field \"trace\" is not an array"#),
    ] {
        let d = work(&format!("ub33/{name}"));
        std::fs::write(d.join("t.json"), trace_with(&fields)).unwrap();
        let o = run(&d, &["--weak", "-d", "out", "t.json"], None);
        assert_eq!(o.code, Some(2), "{name}");
        assert_eq!(o.err, format!("Fatal error: exception Yojson.Json_error(\"{msg}\")\n"), "{name}");
    }
}

#[test]
fn ub65_ub75_profiling_and_alpha_conversion() {
    let d = work("ub65_75");
    let o = run(&d, &["--weak", "-d", "out", data("bond_trace.json").to_str().unwrap()], None);
    assert_eq!(o.code, Some(0), "{}", o.err);
    // UB-75: after the cut and pseudo-inverse stages (Neutral) of an
    // iteration the trace stays unambiguous, so the next iteration starts
    // with the siphons, not with an alpha-conversion (OCaml re-ran it);
    // the siphons may add ambiguities (alpha-conversion before the cut)
    let lines: Vec<&str> = o.out.lines().collect();
    let i = lines.iter().position(|l| l.contains("start iteration 2")).expect("two iterations");
    assert!(lines[i + 1].contains("- detecting siphons"), "{}", o.out);
    assert!(lines[i + 2].contains("- alpha-conversion"), "{}", o.out);
    assert!(lines[i + 3].contains("- cutting concurrent events"), "{}", o.out);
    // UB-65: no Build_configuration task nested in another one
    let prof = std::fs::read_to_string(d.join("out/profiling.html")).unwrap();
    assert!(prof.contains("<TD>Build configuration</TD>"));
    assert!(!prof.contains("<TD>Build configuration</TD><TD>Build configuration</TD>"), "{prof}");
}

#[test]
fn ub68_init_with_a_bind() {
    let d = work("ub68");
    let o = run(&d, &["--none", "--weak", "--strong", "-d", "out", data("ub68_init_bind.json").to_str().unwrap()], None);
    assert_eq!(o.code, Some(0), "{}", o.err);
    assert!(!o.err.contains("Problematic initial event"), "{}", o.err);
    let s = stories(&d);
    for p in ["cflow_none_0.dot", "cflow_Weakly_0.dot", "cflow_Strongly_0.dot"] {
        assert!(s.iter().any(|(n, _)| n == p), "{p} missing: {:?}", s.iter().map(|x| &x.0).collect::<Vec<_>>());
    }
}

#[test]
fn ub77_bad_format_is_a_usage_error() {
    let d = work("ub77");
    let o = run(&d, &["-format", "bad", data("bond_trace.json").to_str().unwrap()], None);
    assert_eq!(o.code, Some(2));
    let exe = kastor();
    let first = o.err.lines().next().unwrap();
    assert_eq!(first, format!("{}: -format: value bad should be dot, html or json.", exe.display()));
    assert!(o.err.contains(" computes stories from 'trace' file generated by KaSim\n"), "{}", o.err);
    assert!(o.out.is_empty());
    assert!(!d.join("out").exists());
    let h = run(&d, &["--help"], None);
    assert_eq!(h.code, Some(0));
    assert!(h.out.contains("\n  -format Output format of the stories: dot (default), html or json (true/yes = dot, false/no = html)\n"));
}

#[test]
fn ub78_cli_texts() {
    let d = work("ub78");
    let b = data("bond_trace.json");
    let o = run(&d, &[b.to_str().unwrap(), "second.json"], None);
    assert_eq!(o.code, Some(2));
    assert_eq!(
        o.err.lines().next().unwrap(),
        format!("{}: only one trace file is accepted, 'second.json' is a second one.", kastor().display())
    );
    assert!(o.err.ends_with("  --help  Display this list of options\n"), "{}", o.err);
    let o = run(&d, &["--delimiter", "ab"], None);
    assert_eq!(o.code, Some(2));
    assert!(o.err.starts_with(&format!("{}: delimiter has multiple characters 'ab'.\n", kastor().display())), "{}", o.err);
    let o = run(&d, &["--delimiter", "\\q"], None);
    assert!(o.err.starts_with(&format!("{}: failed to parse delimiter '\\q'.\n", kastor().display())), "{}", o.err);
    let h = run(&d, &["--help"], None);
    assert!(h.out.contains("\n  --time-independent Disable the use of time in story heuristics (for the test suite)\n"));
}

/// The phases announced by the agent's answers (`["PHASE", _, text]`)
fn phases(out: &str) -> Vec<String> {
    out.split('\u{1e}')
        .filter(|m| !m.is_empty())
        .filter_map(|m| serde_json::from_str::<Value>(m).ok())
        .filter(|v| v[0] == "PHASE")
        .map(|v| v[2].as_str().unwrap().to_string())
        .collect()
}

fn agent_input(configs: &[&str]) -> Vec<u8> {
    let mut v = Vec::new();
    for c in configs {
        v.extend_from_slice(c.as_bytes());
        v.push(0x1e);
    }
    v.extend_from_slice(b"[\"RUN\", ");
    v.extend_from_slice(&std::fs::read(data("bond_trace.json")).unwrap());
    v.extend_from_slice(b"]\x1e");
    v
}

#[test]
fn ub79_config_updates_the_levels_in_force() {
    let d = work("ub79");
    // none, then strong: both (OCaml: strong only)
    let o = run(&d, &[], Some(&agent_input(&[r#"["CONFIG",{"none":true}]"#, r#"["CONFIG",{"strong":true}]"#])));
    assert_eq!(o.code, Some(0), "{}", o.err);
    let p = phases(&o.out);
    assert_eq!(p.iter().filter(|x| *x == "Start one causal compression").count(), 5, "{p:?}");
    assert_eq!(p.iter().filter(|x| *x == "Start one strong compression").count(), 1, "{p:?}");
    assert!(!p.iter().any(|x| x == "Start one weak compression"), "{p:?}");
    // a non-boolean value: an error, the configuration in force is kept
    let o = run(&d, &[], Some(&agent_input(&[r#"["CONFIG",{"weak":true}]"#, r#"["CONFIG",{"none":1,"strong":true}]"#])));
    assert_eq!(o.err, "Yojson.Json_error(\"CONFIG: none must be a boolean, got 1\")\n");
    let p = phases(&o.out);
    assert_eq!(p.iter().filter(|x| *x == "Start one weak compression").count(), 1, "{p:?}");
    assert!(!p.iter().any(|x| x == "Start one strong compression" || x == "Start one causal compression"), "{p:?}");
    // null keeps the value in force; a full CONFIG replaces all three
    let o = run(
        &d,
        &[],
        Some(&agent_input(&[r#"["CONFIG",{"weak":true,"strong":true}]"#, r#"["CONFIG",{"none":true,"weak":false,"strong":null}]"#])),
    );
    let p = phases(&o.out);
    assert_eq!(p.iter().filter(|x| *x == "Start one causal compression").count(), 5, "{p:?}");
    assert_eq!(p.iter().filter(|x| *x == "Start one strong compression").count(), 1, "{p:?}");
    assert!(!p.iter().any(|x| x == "Start one weak compression"), "{p:?}");
}
