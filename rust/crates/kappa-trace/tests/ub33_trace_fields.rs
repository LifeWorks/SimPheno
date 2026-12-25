//! UB-33 (docs/rust-rewrite/UPSTREAM_BUGS.md): `fold_trace` and
//! `get_headers_from_file` read the fields of a trace in any order. Input:
//! the KaStor test trace `kastor/tests/data/bond_trace.json`.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use kappa_trace::read::{fold_trace, fold_trace_file, get_headers_from_file, TraceError};
use kappa_trace::string_of_step;
use kappa_trace::yojson::Lb;
use std::path::PathBuf;

fn bond() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../kastor/tests/data/bond_trace.json")
}

/// The top-level fields of a trace file, as raw text (the values keep their
/// bytes: `Model.of_yojson` needs the writer's key order inside the model)
fn raw_fields(text: &str) -> Vec<(String, String)> {
    let mut lb = Lb::new(text.as_bytes(), None);
    let mut v = Vec::new();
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
        v.push((k, text[a..lb.position()].to_string()));
        lb.read_space().unwrap();
        if lb.read_object_sep().is_err() {
            return v;
        }
    }
}

fn with_fields(t: &[(String, String)], keys: &[&str]) -> String {
    let get = |k: &str| &t.iter().find(|(n, _)| n == k).unwrap().1;
    let body: Vec<String> = keys.iter().map(|k| format!("\"{k}\":{}", get(k))).collect();
    format!("{{{}}}", body.join(" , "))
}

fn steps_of(text: &str) -> Result<Vec<String>, TraceError> {
    let mut lb = Lb::new(text.as_bytes(), None);
    let (_, steps) = fold_trace::<Vec<String>, TraceError>(
        &mut lb,
        |_, mut v, s| {
            v.push(string_of_step(&s));
            Ok(v)
        },
        |_| Ok(Vec::new()),
    )?;
    Ok(steps)
}

#[test]
fn ub33_fold_trace_any_order() {
    let path = bond();
    let (_, reference) = fold_trace_file::<Vec<String>, TraceError>(
        path.to_str().unwrap(),
        |_, mut v, s| {
            v.push(string_of_step(&s));
            Ok(v)
        },
        |_| Ok(Vec::new()),
    )
    .unwrap();
    assert!(reference.len() > 10);
    let t = raw_fields(&std::fs::read_to_string(&path).unwrap());
    for keys in [
        vec!["uuid", "dict", "model", "trace"],
        vec!["dict", "model", "trace", "uuid"],
        vec!["trace", "model"],
        vec!["trace", "uuid", "dict", "model"],
        vec!["model", "trace"],
    ] {
        assert_eq!(steps_of(&with_fields(&t, &keys)).unwrap(), reference, "{keys:?}");
    }
    let e = steps_of(&with_fields(&t, &["uuid", "trace"])).unwrap_err();
    assert_eq!(e, TraceError::JsonError("trace lacks the field \"model\"".into()));
    let e = steps_of(&with_fields(&t, &["model", "dict"])).unwrap_err();
    assert_eq!(e, TraceError::JsonError("trace lacks the field \"trace\"".into()));
    let e = steps_of(&with_fields(&t, &["trace", "trace", "model"])).unwrap_err();
    assert_eq!(e, TraceError::JsonError("trace has the field \"trace\" twice".into()));
    // an unknown field of any JSON type is skipped
    let text = format!("{{\"x\":[1,{{\"a\":null}}],{}", &with_fields(&t, &["model", "trace"])[1..]);
    assert_eq!(steps_of(&text).unwrap(), reference);
}

#[test]
fn ub33_headers_any_order() {
    let t = raw_fields(&std::fs::read_to_string(bond()).unwrap());
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub33-headers");
    std::fs::create_dir_all(&dir).unwrap();
    let uuid: i64 = t.iter().find(|(k, _)| k == "uuid").unwrap().1.trim_matches('"').parse().unwrap();
    for (name, keys, expect) in [
        ("kasim", vec!["uuid", "dict", "model", "trace"], Some(uuid)),
        ("sorted", vec!["dict", "model", "trace", "uuid"], Some(uuid)),
        ("no_uuid", vec!["trace", "model"], None),
    ] {
        let f = dir.join(format!("{name}.json"));
        std::fs::write(&f, with_fields(&t, &keys)).unwrap();
        let (u, _) = get_headers_from_file(f.to_str().unwrap()).unwrap();
        assert_eq!(u, expect, "{name}");
    }
    let f = dir.join("no_model.json");
    std::fs::write(&f, with_fields(&t, &["uuid", "trace"])).unwrap();
    assert_eq!(
        get_headers_from_file(f.to_str().unwrap()).unwrap_err(),
        TraceError::JsonError("trace lacks the field \"model\"".into())
    );
}
