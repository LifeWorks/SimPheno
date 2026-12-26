//! Non-UTF-8 gate (PLAN.md §11, Phase 5b): OCaml strings are bytes, so
//! labels, variable names, `$PRINT` texts, file names (in the model and on
//! the command line) and the messages that quote them may hold any byte.
//! Hand-written models and command lines with bytes 0x80–0xFF, invalid
//! sequences and valid multi-byte UTF-8 are run through the OCaml and the
//! Rust KaSim; stdout, stderr, the exit status and every file left in the
//! working directory (names and contents) must be identical, with only the
//! uuid values and durations (`took Xs`) masked.
//!
//! Both run as `<dir>/bin/KaSim` (argv[0] is printed), `bin` a symlink
//! switched between the OCaml binaries and a copy of ours next to symlinks
//! to the OCaml tools, as in `messages_fuzz.rs`. Needs the OCaml build
//! (`_build/install/default/bin`); skipped with a message otherwise, or when
//! `KAPPA_ORACLE=none` is set. The patched OCaml of `$KNOWN_DIFFS_PATCHED_BIN`
//! is used when it holds UB-78 (the `--time-independent` help text of the
//! usage message); with the unpatched one, Rust's fixed text is mapped back
//! before the comparison.
// Unix only (Phase 13): compares with the OCaml tools, whose harness
// (bash scripts, symlinked work trees) and golden records are Unix-only.
#![cfg(unix)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[path = "../../kappa-grammar/tests/common/mod.rs"]
mod common;

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn ocaml_bin() -> Option<PathBuf> {
    if oracle_client::skip_requested() {
        return None;
    }
    if let Some(d) = oracle_client::golden::patched_bin() {
        if common::patches_have(&d, "UB-78") && d.join("KaSim").exists() {
            return Some(d);
        }
    }
    if oracle_client::golden::replaying() {
        // golden replay, unpatched flavour: the OCaml runs are recorded
        return Some(PathBuf::from("/nonexistent-ocaml-golden-replay"));
    }
    let b = common::repo_root().join("_build/install/default/bin");
    if b.join("KaSim").exists() {
        Some(b)
    } else {
        eprintln!("no OCaml build at {}: skipped", b.display());
        None
    }
}

/// masks `took X.XXXs`, the values of `"uuid" : "N"` / `"uuid":N` and the
/// version in the usage message (`KaSim <git describe>:`, which depends on
/// the commit each binary was built at)
fn mask(b: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(b"\nKaSim ") {
            if let Some(k) = b[i..].windows(9).position(|w| w == b":\nUsage i") {
                out.extend_from_slice(b"\nKaSim V");
                i += k;
                continue;
            }
            out.push(b[i]);
            i += 1;
        } else if b[i..].starts_with(b"took ") {
            out.extend_from_slice(b"took ");
            i += 5;
            let j = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            if i > j && i < b.len() && b[i] == b's' {
                out.push(b'T');
            } else {
                out.extend_from_slice(&b[j..i]);
            }
        } else if b[i..].starts_with(b"\"uuid\"") {
            out.extend_from_slice(b"\"uuid\"");
            i += 6;
            while i < b.len() && matches!(b[i], b' ' | b':' | b'"') {
                out.push(b[i]);
                i += 1;
            }
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'-') {
                i += 1;
            }
            out.push(b'U');
        } else {
            out.push(b[i]);
            i += 1;
        }
    }
    out
}

/// every file under `d` (except `bin`), relative raw path -> masked contents
fn files(d: &Path, rel: &[u8], acc: &mut BTreeMap<Vec<u8>, Vec<u8>>) {
    for e in std::fs::read_dir(d).unwrap().flatten() {
        let name = e.file_name();
        if rel.is_empty() && name == "bin" {
            continue;
        }
        let mut r = rel.to_vec();
        if !r.is_empty() {
            r.push(b'/');
        }
        r.extend_from_slice(name.as_bytes());
        let p = e.path();
        if p.is_dir() {
            acc.insert([r.as_slice(), b"/"].concat(), Vec::new());
            files(&p, &r, acc);
        } else {
            acc.insert(r, mask(&std::fs::read(&p).unwrap()));
        }
    }
}

struct Case {
    what: &'static str,
    /// input files: name (raw bytes) and contents
    model: Vec<(&'static [u8], Vec<u8>)>,
    args: Vec<&'static [u8]>,
}

type Outcome = (Option<i32>, Vec<u8>, Vec<u8>, BTreeMap<Vec<u8>, Vec<u8>>);

/// The OCaml run of `c`, recorded / replayed in golden mode
/// (oracle_client::golden; key: the model files and arguments)
fn run_ocaml(dir: &Path, bin: &Path, c: &Case) -> Outcome {
    use oracle_client::golden;
    use serde_json::{json, Value};
    let role = if bin.join("PATCHES").exists() { "patched/KaSim" } else { "KaSim" };
    let model: Vec<Value> = c.model.iter().map(|(n, s)| json!([golden::b(n), golden::b(s)])).collect();
    let args: Vec<Value> = c.args.iter().map(|a| golden::b(a)).collect();
    let key = json!({"run": role, "model": model, "args": args});
    let v = golden::call(&key, || {
        let (st, o, e, fs) = run(dir, bin, c);
        let fs: Vec<Value> = fs.iter().map(|(n, b)| json!([golden::b(n), golden::work_out(b, dir)])).collect();
        json!([st, golden::work_out(&o, dir), golden::work_out(&e, dir), fs])
    });
    let fs = v[3].as_array().unwrap().iter().map(|p| (golden::unb(&p[0]), golden::work_in(&p[1], dir))).collect();
    (v[0].as_i64().map(|x| x as i32), golden::work_in(&v[1], dir), golden::work_in(&v[2], dir), fs)
}

fn run(dir: &Path, bin: &Path, c: &Case) -> Outcome {
    let _ = std::fs::remove_dir_all(dir);
    std::fs::create_dir_all(dir).unwrap();
    std::os::unix::fs::symlink(bin, dir.join("bin")).unwrap();
    for (name, src) in &c.model {
        std::fs::write(dir.join(OsString::from_vec(name.to_vec())), src).unwrap();
    }
    let args: Vec<OsString> = c.args.iter().map(|a| OsString::from_vec(a.to_vec())).collect();
    let o = Command::new(dir.join("bin/KaSim"))
        .args(&args)
        .current_dir(dir)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let mut fs = BTreeMap::new();
    files(dir, b"", &mut fs);
    (o.status.code(), mask(&o.stdout), mask(&o.stderr), fs)
}

/// The model exercising names everywhere: labels of rules, variables,
/// observables, tokens, `$PRINT`/`$PRINTF` texts and files, snapshots
/// (`.ka`, `.dot`, `.json`), flux maps (`.json`, `.html`, `.dot`), species
/// and `$STOP` files, plus a long `$PRINT` of 2-byte UTF-8 characters
/// (Format counts bytes when breaking lines).
fn big_model() -> Vec<u8> {
    let mut m: Vec<u8> = Vec::new();
    m.extend_from_slice(b"%agent: A(s{u p}, x)\n%agent: B(x)\n");
    m.extend_from_slice(b"%token: tk\n");
    m.extend_from_slice(b"%var: 'v\xfe\xc3\xa9' |A()|\n");
    m.extend_from_slice(b"%var: 'w\xe9' 2\n");
    m.extend_from_slice(b"%var: 'long\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9' 'w\xe9' + 'v\xfe\xc3\xa9' + |B()| + 'w\xe9' * 'w\xe9' + 'v\xfe\xc3\xa9' * 'v\xfe\xc3\xa9'\n");
    m.extend_from_slice(b"%plot: |B()|\n%plot: |tk|\n");
    m.extend_from_slice(b"%obs: 'o\xc3\xa9\x80' |A(x[1]),B(x[1])|\n");
    m.extend_from_slice(b"%init: 10 A(), B()\n%init: 3 tk\n");
    m.extend_from_slice(b"'r\xc3' A(x[.]),B(x[.]) -> A(x[1]),B(x[1]) @ 0.01\n");
    m.extend_from_slice(b"'q\xe9\xff\xff\xff\xff' A(s{u}) -> A(s{p}) | 1 tk @ 1\n");
    m.extend_from_slice(b"'\x80\x81 back' A(s{p}) -> A(s{u}) @ 'w\xe9'\n");
    m.extend_from_slice(b"%mod: [E] = 1 do $DIN \"fl\xe9.json\" [true];\n");
    m.extend_from_slice(b"%mod: [E] = 1 do $DIN \"fl\xe9.html\" [true];\n");
    m.extend_from_slice(b"%mod: [E] = 1 do $DIN \"fl\xff\" [true];\n");
    m.extend_from_slice(b"%mod: [E] = 2 do $PRINT \"\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\xc3\xa9\" . 'w\xe9' . \" \xff\xfe\xfd\xfc\xfb\xfa\xf9\xf8\xf7\xf6\xf5\xf4\xf3\xf2\xf1\xf0\xef\xee\xed\xec\xeb\xea\xe9\xe8\xe7\xe6\xe5\xe4\xe3\xe2\xe1\xe0\xdf\xde\xdd\xdc\xdb\xda\xd9\xd8\xd7\xd6\";\n");
    m.extend_from_slice(b"%mod: [E] = 3 do $PRINT \"hello \xe9\xff\" ; $SNAPSHOT \"snap\xe9.ka\";\n");
    m.extend_from_slice(b"%mod: [E] = 4 do $PRINTF (\"v=\". 'v\xfe\xc3\xa9' . \" \xe9\") > \"f\xe9.txt\" ;\n");
    m.extend_from_slice(b"%mod: [E] = 4 do $PRINTF \"to \xc3\xa9\" > \"f\xe9.txt\" ;\n");
    m.extend_from_slice(b"%mod: [E] = 5 do $SNAPSHOT \"s\xe9.json\"; $SNAPSHOT \"s\xe9.dot\"; $SNAPSHOT \"s\xff\";\n");
    m.extend_from_slice(b"%mod: [E] = 5 do $SPECIES_OF A(x[1]),B(x[1]) [true] > \"sp\xe9.ka\" ;\n");
    m.extend_from_slice(b"%mod: [E] = 6 do $TRACK 'o\xc3\xa9\x80' [true];\n");
    m.extend_from_slice(b"%mod: [E] = 7 do $DIN \"fl\xe9.json\" [false]; $DIN \"fl\xe9.html\" [false]; $DIN \"fl\xff\" [false];\n");
    m.extend_from_slice(b"%mod: [E] = 8 do $UPDATE 'w\xe9' 3; $ADD 2 B(); $DEL 1 B();\n");
    m.extend_from_slice(b"%mod: [E] = 9 do $APPLY 1 A(s{u}) -> A(s{p}) ;\n");
    m.extend_from_slice(b"%mod: [E] = 12 do $STOP \"stop\xe9\xff.ka\";\n");
    m
}

fn cases() -> Vec<Case> {
    let big = || vec![(b"m\xc3\xa9\xff.ka".as_slice(), big_model())];
    let mut v = vec![
        Case {
            what: "simulation, csv, -trace (stories), non-UTF-8 -d and -o",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-seed", b"1", b"-l", b"20", b"-u", b"event", b"-d", b"o\xe9ut", b"-o", b"d\xe9.csv", b"-trace", b"tr\xe9.json", b"-mode", b"batch"],
        },
        Case {
            what: "svg plot, --debug",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-seed", b"2", b"-l", b"20", b"-u", b"event", b"-d", b"o\xe9ut/\xff", b"-o", b"d\xe9.svg", b"--debug"],
        },
        Case {
            what: "tsv plot, --compile, -var on a non-UTF-8 name, -p",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-seed", b"3", b"-l", b"20", b"-u", b"event", b"-p", b"2", b"-o", b"d\xe9.tsv", b"--compile", b"-var", b"w\xe9", b"5"],
        },
        Case {
            what: "-var on an unknown non-UTF-8 name, $FLUX default file name",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-seed", b"4", b"-l", b"20", b"-u", b"event", b"-var", b"x\xe9\xff", b"5", b"-mode", b"batch"],
        },
        Case {
            what: "-mixture with a non-UTF-8 name",
            model: vec![
                (b"m\xc3\xa9\xff.ka".as_slice(), big_model()),
                (b"mix\xe9.ka".as_slice(), b"%init: 4 A(s{p}), B()\n%init: 2 A(x[1]), B(x[1])\n".to_vec()),
            ],
            args: vec![b"m\xc3\xa9\xff.ka", b"-seed", b"5", b"-l", b"5", b"-u", b"event", b"-mixture", b"mix\xe9.ka", b"-mode", b"batch"],
        },
        Case {
            what: "missing model file",
            model: Vec::new(),
            args: vec![b"nofile\xe9\xff.ka", b"-l", b"1"],
        },
        Case {
            what: "missing -mixture file",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-l", b"1", b"-mixture", b"nomix\xe9"],
        },
        Case {
            what: "-d on a non-directory",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-l", b"1", b"-d", b"m\xc3\xa9\xff.ka"],
        },
        Case {
            what: "bad -l value",
            model: big(),
            args: vec![b"m\xc3\xa9\xff.ka", b"-l", b"1\xe9"],
        },
    ];
    // compile errors that quote names, and lexer errors on non-ASCII bytes
    let errs: [(&str, &[u8]); 14] = [
        ("duplicate rule label", b"%agent: A(x)\n'r\xe9\xff' A(x[.]) -> A(x[.]) @ 1\n'r\xe9\xff' A(x[.]) -> A(x[.]) @ 1\n"),
        ("undeclared variable", b"%agent: A(x)\n%var: 'v' 'u\xe9\x80'\n"),
        ("non-ASCII byte in an agent name", b"%agent: A(x)\n%obs: 'o' |B\xe9()|\n"),
        ("UTF-8 in an agent name", b"%agent: A\xc3\xa9(x)\n"),
        ("unknown rate variable", b"%agent: A(x)\n%init: 1 A()\n'a\xc3\xa9' A(x[.]) -> A(x[.]) @ 'nope\xe9'\n"),
        ("non-ASCII byte in a state", b"%agent: A(x{u\xe9})\n"),
        ("non-UTF-8 comment", b"/* comment \xff\xfe */ %agent: A(x) // \xe9\xe9\n%init: 1 A()\n%mod: [E] = 1 do $SNAPSHOT \"a\xe9\" ; $STOP \"b\xff.ka\";\n"),
        ("duplicate variable", b"%agent: A(x)\n%var: 'v\xe9' 1\n%var: 'v\xe9' 2\n"),
        ("undeclared token", b"%agent: A(x)\n%init: 1 'tk\xc3\xa9'\n"),
        ("duplicate token", b"%agent: A(x)\n%token: 't\xe9'\n%token: 't\xe9'\n"),
        ("$UPDATE of an unknown variable", b"%agent: A(x)\n%init: 1 A()\n%mod: [true] do $UPDATE 'z\xff' 2;\n"),
        ("$TRACK of an unknown label", b"%agent: A(x)\n%init: 1 A()\n%mod: [true] do $TRACK 'z\xff\xc3\xa9' [true];\n"),
        ("unterminated label", b"%agent: A(x)\n%var: 'v\xe9 1\n"),
        ("unterminated string", b"%agent: A(x)\n%init: 1 A()\n%mod: [true] do $PRINT \"z\xff\n"),
    ];
    for (what, src) in errs {
        v.push(Case { what, model: vec![(b"e\xe9.ka", src.to_vec())], args: vec![b"e\xe9.ka", b"-seed", b"1", b"-l", b"5", b"-u", b"event"] });
        v.push(Case {
            what,
            model: vec![(b"e\xe9.ka", src.to_vec())],
            args: vec![b"e\xe9.ka", b"-seed", b"1", b"-l", b"5", b"-u", b"event", b"-syntax", b"3"],
        });
    }
    v
}

const UB78_NEW: &[u8] = b"Disable the use of time in story heuristics (for the test suite)";
const UB78_OLD: &[u8] = b"Disable the use of time is story heuritics (for test suite)";

fn replace_bytes(s: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(s.len());
    let mut i = 0;
    while i < s.len() {
        if s[i..].starts_with(from) {
            out.extend_from_slice(to);
            i += from.len();
        } else {
            out.push(s[i]);
            i += 1;
        }
    }
    out
}

#[test]
fn non_utf8_names_match_ocaml() {
    let Some(ocaml) = ocaml_bin() else { return };
    let patched = common::patches_have(&ocaml, "UB-78");
    let base = std::env::temp_dir().join(format!("kasim-nonutf8-{}", oracle_client::golden::run_id()));
    let _ = std::fs::remove_dir_all(&base);
    let rust_bin = base.join("rust-bin");
    std::fs::create_dir_all(&rust_bin).unwrap();
    // the other tools: OCaml's (golden replay: ours)
    let tools = if oracle_client::golden::replaying() {
        PathBuf::from(env!("CARGO_BIN_EXE_KaSim")).parent().unwrap().to_path_buf()
    } else {
        ocaml.clone()
    };
    for e in std::fs::read_dir(&tools).unwrap().flatten() {
        if e.file_name() != "KaSim" && e.path().is_file() {
            std::os::unix::fs::symlink(e.path(), rust_bin.join(e.file_name())).unwrap();
        }
    }
    std::fs::copy(env!("CARGO_BIN_EXE_KaSim"), rust_bin.join("KaSim")).unwrap();
    let dir = base.join("w");
    let mut fails = Vec::new();
    let cs = cases();
    for c in &cs {
        let o = run_ocaml(&dir, &ocaml, c);
        let mut r = run(&dir, &rust_bin, c);
        if !patched {
            // UB-78 (fixed): the unpatched OCaml prints the old help text
            for out in [&mut r.1, &mut r.2] {
                *out = replace_bytes(out, UB78_NEW, UB78_OLD);
            }
        }
        if std::env::var_os("NONUTF8_VERBOSE").is_some() {
            eprintln!("{}: status {:?}, {} files, stderr {}", c.what, o.0, o.3.len(), String::from_utf8_lossy(&o.2).lines().last().unwrap_or(""));
        }
        let mut what = Vec::new();
        if o.0 != r.0 {
            what.push(format!("status ocaml={:?} rust={:?}", o.0, r.0));
        }
        if o.1 != r.1 {
            what.push(format!(
                "stdout\n--- ocaml\n{}\n--- rust\n{}",
                String::from_utf8_lossy(&o.1),
                String::from_utf8_lossy(&r.1)
            ));
        }
        if o.2 != r.2 {
            what.push(format!(
                "stderr\n--- ocaml\n{}\n--- rust\n{}",
                String::from_utf8_lossy(&o.2),
                String::from_utf8_lossy(&r.2)
            ));
        }
        for k in o.3.keys().chain(r.3.keys()) {
            if o.3.get(k) != r.3.get(k) {
                what.push(format!("file {}", String::from_utf8_lossy(k)));
            }
        }
        if !what.is_empty() {
            fails.push(format!("{} ({:?}): {}", c.what, c.args.iter().map(|a| String::from_utf8_lossy(a)).collect::<Vec<_>>(), what.join("\n")));
        }
    }
    eprintln!("non-UTF-8: {} cases, {} differ", cs.len(), fails.len());
    for f in &fails {
        eprintln!("{f}\n");
    }
    assert!(fails.is_empty(), "{} cases differ", fails.len());
    let _ = std::fs::remove_dir_all(&base);
}
