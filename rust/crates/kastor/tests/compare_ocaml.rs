//! Byte comparison of the Rust `KaStor` with the OCaml one
//! (`_build/install/default/bin/KaStor`, or `$KNOWN_DIFFS_PATCHED_BIN/KaStor`
//! when it exists: the patched oracle of the fixed story-table bugs UB-61
//! and UB-62, docs/rust-rewrite/KNOWN_DIFFS.md): stdout, stderr, exit code and
//! every file written (in the output directory and the working
//! directory). Only the timings OCaml itself varies are masked: the
//! `Dot generation time` value of the dot files and the duration column
//! of `profiling.html`.
//!
//! * `traces_match`: every format (dot/html/json) and compression level
//!   (none/weak/strong, all, nothing), with `--time-independent`, `-o`,
//!   `-d`.
//! * `cli_match`: option errors, `-help`, unknown files, bad delimiters...
//! * `malformed_traces_match`: truncated and garbled traces.
//! * `agent_match`: the stdin agent mode (`CONFIG`, `RUN`, bad messages,
//!   another delimiter).
//!
//! Traces: `KAPPA_KASTOR_TRACES=FILE` (one path per line, with
//! `KAPPA_KASTOR_SHARD=i/n`), else a few generated with the OCaml KaSim.
//! `KAPPA_KASTOR_MODES=full` runs every format with every level (default:
//! a subset). `KAPPA_KASTOR_OUT`: work directory. `KAPPA_KASTOR_TIMEOUT`:
//! seconds per run (default 1800). Timeouts are not failures but are
//! reported: `TIMEOUT (both)` when both time out (very slow strong
//! compressions or canonical forms; the later cases of the same trace
//! whose compression levels include the timed-out ones are then skipped,
//! `SKIP (timeout)`), `TIMEOUT (OCaml only)` when only OCaml does (the
//! Rust KaStor is faster); both kinds are also appended to
//! `<KAPPA_KASTOR_OUT>/timeouts.txt` so that they can be rerun with a
//! longer limit. Rust timing out alone is a failure. Missing OCaml
//! binary: failure unless `KAPPA_SKIP_ORACLE=1`.
//!
//! Golden files (dev/oracle/golden.py, harness `kastor_cli`;
//! docs/rust-rewrite/TESTING.md): with `KAPPA_GOLDEN=SET` the OCaml run of
//! each case is read from the golden set (`files/runs/NAME/`: the input it
//! was recorded for, stdout, stderr, exit code, files) and no OCaml binary
//! is needed; the default traces are the frozen ones (`files/traces/`). A
//! case whose input differs from the recorded one fails. With
//! `KAPPA_GOLDEN_RECORD=STAGE` the OCaml runs and the generated traces are
//! also recorded. The work directory and the repository are stored as
//! `@WORK@` and `@REPO@` in the recorded inputs and outputs.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn repo() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// The OCaml `KaStor`: the patched one of `$KNOWN_DIFFS_PATCHED_BIN`
/// (dev/oracle/known_diffs/build_patched.sh) when there is one (the story
/// table has UB-61 and UB-62 fixed), else the repository's.
fn ocaml() -> Option<PathBuf> {
    if golden() == Golden::Replay {
        return Some(PathBuf::from("/nonexistent-ocaml-golden-mode"));
    }
    let patched = std::env::var_os("KNOWN_DIFFS_PATCHED_BIN")
        .map(|p| PathBuf::from(p).join("KaStor"))
        .filter(|p| p.exists() && !std::env::var("KNOWN_DIFFS").is_ok_and(|v| v == "0"));
    let p = patched.unwrap_or_else(|| repo().join("_build/install/default/bin/KaStor"));
    if p.exists() {
        Some(p)
    } else if std::env::var("KAPPA_SKIP_ORACLE").is_ok() {
        eprintln!("skipping: no OCaml KaStor");
        None
    } else {
        panic!("no OCaml KaStor at {}", p.display())
    }
}

fn rust() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_KaStor"))
}

fn work_base() -> PathBuf {
    match std::env::var("KAPPA_KASTOR_OUT") {
        Ok(d) => PathBuf::from(d),
        Err(_) => PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("kastor-compare"),
    }
}

fn work(sub: &str) -> PathBuf {
    let d = work_base().join(sub);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// The result of one run
#[derive(Debug, PartialEq)]
struct Run {
    out: Vec<u8>,
    err: Vec<u8>,
    code: Option<i32>,
    files: BTreeMap<String, Vec<u8>>,
}

/// The golden-file mode (dev/oracle/golden.py)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Golden {
    Live,
    Replay,
    Record,
}

fn golden() -> Golden {
    let set = |v: &str| std::env::var_os(v).is_some_and(|x| !x.is_empty());
    match (set("KAPPA_GOLDEN"), set("KAPPA_GOLDEN_RECORD")) {
        (true, false) => Golden::Replay,
        (false, true) => Golden::Record,
        (false, false) => Golden::Live,
        (true, true) => panic!("KAPPA_GOLDEN and KAPPA_GOLDEN_RECORD are exclusive"),
    }
}

/// `files/` of the harness `kastor_cli` (replay: extracted and checked by
/// golden.py; record: the staging directory)
fn golden_files() -> PathBuf {
    static DIR: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let o = Command::new("python3")
            .args(["-I"])
            .arg(repo().join("dev/oracle/golden.py"))
            .args(["dir", "kastor_cli"])
            .stderr(Stdio::inherit())
            .output()
            .unwrap();
        assert!(o.status.success(), "golden.py dir kastor_cli failed");
        PathBuf::from(String::from_utf8(o.stdout).unwrap().trim()).join("files")
    })
    .clone()
}

fn replace_all(b: &[u8], from: &[u8], to: &[u8]) -> Vec<u8> {
    if from.is_empty() {
        return b.to_vec();
    }
    let mut o = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i..].starts_with(from) {
            o.extend_from_slice(to);
            i += from.len();
        } else {
            o.push(b[i]);
            i += 1;
        }
    }
    o
}

/// (placeholder, path) pairs, the longest path first (the work directory
/// may be under the repository)
fn golden_roots() -> Vec<(&'static [u8], Vec<u8>)> {
    let mut v: Vec<(&'static [u8], Vec<u8>)> = vec![
        (b"@WORK@", work_base().to_string_lossy().into_owned().into_bytes()),
        (b"@REPO@", repo().to_string_lossy().into_owned().into_bytes()),
    ];
    v.sort_by_key(|(_, p)| std::cmp::Reverse(p.len()));
    v
}

fn portable(b: &[u8]) -> Vec<u8> {
    golden_roots().iter().fold(b.to_vec(), |b, (k, p)| replace_all(&b, p, k))
}

fn localize(b: &[u8]) -> Vec<u8> {
    golden_roots().iter().fold(b.to_vec(), |b, (k, p)| replace_all(&b, k, p))
}

/// What determines a case's OCaml run (portable)
fn golden_input(args: &[String], stdin: Option<&[u8]>, envs: &[(&str, &str)]) -> Vec<u8> {
    let mut v = Vec::new();
    for a in args {
        v.extend_from_slice(a.as_bytes());
        v.push(0);
    }
    v.extend_from_slice(b"\0stdin\0");
    match stdin {
        Some(i) => v.extend_from_slice(i),
        None => v.extend_from_slice(b"(none)"),
    }
    v.extend_from_slice(b"\0env\0");
    for (k, x) in envs {
        v.extend_from_slice(format!("{k}={x}\0").as_bytes());
    }
    portable(&v)
}

fn golden_save(name: &str, input: &[u8], r: &Run) {
    let d = golden_files().join("runs").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("files")).unwrap();
    std::fs::write(d.join("input"), input).unwrap();
    std::fs::write(d.join("stdout"), portable(&r.out)).unwrap();
    std::fs::write(d.join("stderr"), portable(&r.err)).unwrap();
    std::fs::write(d.join("code"), format!("{:?}", r.code)).unwrap();
    let mut list = String::new();
    for (i, (f, b)) in r.files.iter().enumerate() {
        std::fs::write(d.join("files").join(i.to_string()), portable(b)).unwrap();
        list.push_str(f);
        list.push('\n');
    }
    std::fs::write(d.join("files.txt"), list).unwrap();
}

/// The recorded OCaml run of a case, or why there is none
fn golden_load(name: &str, input: &[u8]) -> Result<Run, String> {
    let d = golden_files().join("runs").join(name);
    let rec = std::fs::read(d.join("input")).map_err(|_| format!("no golden record of {name}"))?;
    if rec != input {
        return Err(format!("golden record of {name} was made for another input ({})", first_diff(&rec, input)));
    }
    let code = std::fs::read_to_string(d.join("code")).unwrap();
    let code = match code.trim() {
        "None" => None,
        c => Some(c.trim_start_matches("Some(").trim_end_matches(')').parse().unwrap()),
    };
    let mut files = BTreeMap::new();
    for (i, f) in std::fs::read_to_string(d.join("files.txt")).unwrap().lines().enumerate() {
        files.insert(f.to_string(), localize(&std::fs::read(d.join("files").join(i.to_string())).unwrap()));
    }
    Ok(Run {
        out: localize(&std::fs::read(d.join("stdout")).unwrap()),
        err: localize(&std::fs::read(d.join("stderr")).unwrap()),
        code,
        files,
    })
}

fn collect(dir: &Path, rel: &str, files: &mut BTreeMap<String, Vec<u8>>) {
    let mut v: Vec<_> = std::fs::read_dir(dir).unwrap().flatten().collect();
    v.sort_by_key(|e| e.file_name());
    for e in v {
        let name = format!("{rel}{}", e.file_name().to_string_lossy());
        if e.path().is_dir() {
            collect(&e.path(), &format!("{name}/"), files);
        } else {
            files.insert(name.clone(), mask(&name, std::fs::read(e.path()).unwrap()));
        }
    }
}

/// Masks the timings (`Dot generation time: X`, the last cell of each
/// `profiling.html` row)
fn mask(name: &str, b: Vec<u8>) -> Vec<u8> {
    let s = String::from_utf8_lossy(&b).into_owned();
    if name.ends_with("profiling.html") {
        let mut o = String::new();
        for l in s.split_inclusive('\n') {
            if let Some(i) = l.rfind("</TD><tr>") {
                if let Some(j) = l[..i].rfind("<TD>") {
                    o.push_str(&l[..j + 4]);
                    o.push('T');
                    o.push_str(&l[i..]);
                    continue;
                }
            }
            o.push_str(l);
        }
        return o.into_bytes();
    }
    if s.contains("Dot generation time") {
        let mut o = String::new();
        for l in s.split_inclusive('\n') {
            match l.find("Dot generation time: ") {
                Some(i) => {
                    o.push_str(&l[..i]);
                    o.push_str("Dot generation time: T\n");
                }
                None => o.push_str(l),
            }
        }
        return o.into_bytes();
    }
    b
}

/// The time limit of a run (`KAPPA_KASTOR_TIMEOUT` seconds, default 1800)
fn timeout() -> u64 {
    std::env::var("KAPPA_KASTOR_TIMEOUT").ok().and_then(|v| v.parse().ok()).unwrap_or(1800)
}

/// Runs `bin args` in a fresh `dir` (stack limited to 8 MiB as under PBS)
fn run(bin: &Path, dir: &Path, args: &[String], stdin: Option<&[u8]>, envs: &[(&str, &str)]) -> Run {
    std::fs::create_dir_all(dir).unwrap();
    let mut c = Command::new("bash");
    c.arg("-c")
        .arg(format!("ulimit -s 8192; exec timeout {} \"$@\"", timeout()))
        .arg("kastor")
        .arg(bin)
        .args(args)
        .current_dir(dir)
        .envs(envs.iter().copied())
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
    let mut files = BTreeMap::new();
    collect(dir, "", &mut files);
    Run { out: o.stdout, err: o.stderr, code: o.status.code(), files }
}

/// Runs both binaries with the same argv[0] (`Arg` prints it): both are
/// run through the symlink `<work>/bin/KaStor`, switched between the
/// runs; then compares
/// The outcome of [`compare`]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Outcome {
    Same,
    Differ,
    TimeoutBoth,
    TimeoutOcaml,
}

fn note_timeout(what: &str, name: &str, args: &[String]) {
    eprintln!("{what} {name} {args:?}");
    if let Ok(d) = std::env::var("KAPPA_KASTOR_OUT") {
        let mut f = std::fs::OpenOptions::new().create(true).append(true).open(Path::new(&d).join("timeouts.txt")).unwrap();
        writeln!(f, "{what}\t{name}\t{}", args.join(" ")).unwrap();
    }
}

fn compare(name: &str, args: &[&str], stdin: Option<&[u8]>, failures: &mut Vec<String>) -> Outcome {
    compare_env(name, args, stdin, &[], failures)
}

/// [`compare`] with extra environment variables
fn compare_env(name: &str, args: &[&str], stdin: Option<&[u8]>, envs: &[(&str, &str)], failures: &mut Vec<String>) -> Outcome {
    let Some(oc) = ocaml() else { return Outcome::Same };
    let base = work(&format!("runs/{name}"));
    let args: Vec<String> = args.iter().map(|s| s.to_string()).collect();
    let bin = base.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let link = bin.join("KaStor");
    let _ = std::fs::remove_file(&link);
    let o = if golden() == Golden::Replay {
        match golden_load(name, &golden_input(&args, stdin, envs)) {
            Ok(o) => o,
            Err(e) => {
                failures.push(format!("{name} {args:?}: {e}"));
                return Outcome::Differ;
            }
        }
    } else {
        std::os::unix::fs::symlink(&oc, &link).unwrap();
        let o = run(&link, &base.join("cwd"), &args, stdin, envs);
        std::fs::rename(base.join("cwd"), base.join("ocaml")).unwrap();
        std::fs::remove_file(&link).unwrap();
        if golden() == Golden::Record {
            golden_save(name, &golden_input(&args, stdin, envs), &o);
        }
        o
    };
    std::os::unix::fs::symlink(rust(), &link).unwrap();
    let r = run(&link, &base.join("cwd"), &args, stdin, envs);
    std::fs::rename(base.join("cwd"), base.join("rust")).unwrap();
    let mut diffs = Vec::new();
    if o.code == Some(124) {
        // OCaml did not terminate in time (e.g. strong compression of the
        // nasty model); what was written before the kill depends on
        // buffering and is not compared
        let _ = std::fs::remove_dir_all(&base);
        if r.code == Some(124) {
            note_timeout("TIMEOUT (both)", name, &args);
            return Outcome::TimeoutBoth;
        }
        note_timeout("TIMEOUT (OCaml only)", name, &args);
        return Outcome::TimeoutOcaml;
    }
    if r.code == Some(124) {
        failures.push(format!("{name} {args:?}: Rust timed out, OCaml exit code {:?}", o.code));
        return Outcome::Differ;
    }
    if o.out != r.out {
        diffs.push(format!("stdout ({})", first_diff(&o.out, &r.out)));
    }
    if o.err != r.err {
        diffs.push(format!("stderr ({})", first_diff(&o.err, &r.err)));
    }
    if o.code != r.code {
        diffs.push(format!("exit code {:?} vs {:?}", o.code, r.code));
    }
    for (f, b) in &o.files {
        match r.files.get(f) {
            None => diffs.push(format!("{f} missing")),
            Some(c) if c != b => diffs.push(format!("{f} ({})", first_diff(b, c))),
            _ => {}
        }
    }
    for f in r.files.keys() {
        if !o.files.contains_key(f) {
            diffs.push(format!("{f} only in Rust"));
        }
    }
    if diffs.is_empty() {
        let _ = std::fs::remove_dir_all(&base);
        Outcome::Same
    } else {
        failures.push(format!("{name} {args:?}: {}", diffs.join("; ")));
        Outcome::Differ
    }
}

fn first_diff(a: &[u8], b: &[u8]) -> String {
    let i = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    let ctx = |s: &[u8]| String::from_utf8_lossy(&s[i.saturating_sub(40)..(i + 60).min(s.len())]).into_owned();
    format!("at byte {i}: OCaml {:?} / Rust {:?}", ctx(a), ctx(b))
}

fn traces() -> Vec<PathBuf> {
    if let Ok(f) = std::env::var("KAPPA_KASTOR_TRACES") {
        let v: Vec<PathBuf> = std::fs::read_to_string(f).unwrap().lines().filter(|l| !l.is_empty()).map(PathBuf::from).collect();
        return match std::env::var("KAPPA_KASTOR_SHARD") {
            Ok(sh) => {
                let (i, n) = sh.split_once('/').unwrap();
                let (i, n): (usize, usize) = (i.parse().unwrap(), n.parse().unwrap());
                v.into_iter().enumerate().filter(|(j, _)| j % n == i).map(|(_, p)| p).collect()
            }
            Err(_) => v,
        };
    }
    // generated once per test binary: the tests run in parallel threads and
    // `work` empties the directory it hands out
    static GENERATED: std::sync::OnceLock<Vec<PathBuf>> = std::sync::OnceLock::new();
    GENERATED.get_or_init(generate_traces).clone()
}

/// A few traces of tests/integration/cflows models, by the OCaml KaSim
/// (golden replay: the frozen ones, copied to the same places; record:
/// also frozen)
fn generate_traces() -> Vec<PathBuf> {
    let kasim = repo().join("_build/install/default/bin/KaSim");
    let mut v = Vec::new();
    if golden() == Golden::Replay {
        for name in ["abc", "side1", "create", "link_swapping_strong1"] {
            let f = golden_files().join("traces").join(name).join("t.json");
            if f.exists() {
                let d = work(&format!("traces/{name}"));
                std::fs::copy(&f, d.join("t.json")).unwrap();
                v.push(d.join("t.json"));
            }
        }
        return v;
    }
    for (name, m, l) in [
        ("abc", "abc/abc.ka", 400),
        ("side1", "side-effects1/side-effects.ka", 300),
        ("create", "create/create.ka", 300),
        ("link_swapping_strong1", "link_swapping_strong1/link_swapping_strong1.ka", 300),
    ] {
        let d = work(&format!("traces/{name}"));
        let model = repo().join("tests/integration/cflows").join(m);
        let _ = Command::new(&kasim)
            .arg(&model)
            .args(["-mode", "batch", "-seed", "5", "-l", &l.to_string(), "-u", "event", "-trace", "t.json", "-d"])
            .arg(&d)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        if d.join("t.json").exists() {
            if golden() == Golden::Record {
                let g = golden_files().join("traces").join(name);
                std::fs::create_dir_all(&g).unwrap();
                std::fs::copy(d.join("t.json"), g.join("t.json")).unwrap();
            }
            v.push(d.join("t.json"));
        }
    }
    v
}

fn report(what: &str, n: usize, failures: &[String]) {
    eprintln!("{what}: {n} runs, {} failures", failures.len());
    assert!(failures.is_empty(), "{}", failures.iter().take(10).cloned().collect::<Vec<_>>().join("\n"));
}

#[test]
fn traces_match() {
    if ocaml().is_none() {
        return;
    }
    let full = std::env::var("KAPPA_KASTOR_MODES").is_ok_and(|v| v == "full");
    let levels: Vec<Vec<&str>> = vec![vec!["--none"], vec!["--weak"], vec!["--strong"], vec!["--none", "--weak", "--strong"], vec![]];
    let mut failures = Vec::new();
    let mut n = 0;
    for (ti, t) in traces().iter().enumerate() {
        let t = t.to_str().unwrap();
        let mut cases: Vec<Vec<&str>> = Vec::new();
        for fmt in ["dot", "html", "json"] {
            for (li, l) in levels.iter().enumerate() {
                if !full && fmt != "dot" && li != 3 {
                    continue;
                }
                let mut a = l.clone();
                a.extend(["-format", fmt, "--time-independent", "-d", "out"]);
                cases.push(a);
            }
        }
        cases.push(vec!["--weak", "--strong", "--time-independent", "-o", "story", "-d", "o/u/t"]);
        cases.push(vec!["--strong", "--time-independent"]);
        // the compression levels of the cases that timed out (on OCaml's
        // side): later cases asking for all of them are skipped
        let mut slow: Vec<Vec<&str>> = Vec::new();
        for (ci, c) in cases.iter().enumerate() {
            let levels: Vec<&str> = c.iter().copied().filter(|x| ["--none", "--weak", "--strong"].contains(x)).collect();
            let name = format!("t{ti}_{ci}");
            if slow.iter().any(|s| !s.is_empty() && s.iter().all(|x| levels.contains(x))) {
                eprintln!("SKIP (timeout) {name} {c:?} {t}");
                continue;
            }
            let mut a = c.clone();
            a.push(t);
            n += 1;
            if let Outcome::TimeoutBoth | Outcome::TimeoutOcaml = compare(&name, &a, None, &mut failures) {
                slow.push(levels);
            }
        }
    }
    report("traces_match", n, &failures);
}

#[test]
fn cli_match() {
    if ocaml().is_none() {
        return;
    }
    let cases: Vec<Vec<&str>> = vec![
        vec!["-help"],
        vec!["--help"],
        vec!["-help=x"],
        vec!["-zz"],
        vec!["-o"],
        vec!["-d"],
        vec!["-format"],
        vec!["-format", "foo"],
        vec!["-format=yes", "--weak", "nonexist.json"],
        vec!["--none=3"],
        vec!["--time-independent=1"],
        vec!["--version=2"],
        vec!["a.json", "b.json"],
        vec!["a.json", "-zz"],
        vec!["-zz", "a.json"],
        vec!["nonexist.json"],
        vec!["--weak", "-d", "dd", "nonexist.json"],
        vec!["-d=dd2", "--strong", "nonexist.json"],
        vec!["-d", "/proc/x/y"],
        vec!["-d", "/etc/passwd"],
        vec!["-d", "."],
        vec!["--delimiter", "ab"],
        vec!["--delimiter", "\""],
        vec!["--delimiter", "\\"],
        vec!["--delimiter", "\\777"],
        vec!["--delimiter", "\\o101"],
        vec!["--delimiter", "\\x4"],
        vec!["--delimiter", "\\\n  "],
        vec!["--delimiter", ""],
        vec!["--debug", "--gluttony", "--weak", "."],
        vec!["--weak", "/"],
        vec![""],
    ];
    let mut failures = Vec::new();
    for (i, c) in cases.iter().enumerate() {
        compare(&format!("cli{i}"), c, None, &mut failures);
    }
    report("cli_match", cases.len(), &failures);
}

struct Lcg(u64);
impl Lcg {
    fn next(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        ((self.0 >> 33) % (n.max(1) as u64)) as usize
    }
}

#[test]
fn malformed_traces_match() {
    if ocaml().is_none() {
        return;
    }
    let Some(t) = traces().into_iter().next() else { return };
    let data = std::fs::read(&t).unwrap();
    let n_mut = std::env::var("KAPPA_KASTOR_MUTANTS").ok().and_then(|v| v.parse().ok()).unwrap_or(40);
    let dir = work("mutants");
    let mut rng = Lcg(77);
    let mut failures = Vec::new();
    let tokens: [&[u8]; 10] = [b"{", b"}", b"[", b"]", b",", b"\"", b"null", b"1e400", b"-1", b"\"x\""];
    for i in 0..n_mut {
        let mut d = data.clone();
        match i % 4 {
            0 => d.truncate(rng.next(d.len())),
            1 => {
                let p = rng.next(d.len());
                d[p] = b"{}[],:\"0a -"[rng.next(11)];
            }
            2 => {
                let p = rng.next(d.len());
                let tok = tokens[rng.next(tokens.len())];
                d.splice(p..p, tok.iter().copied());
            }
            _ => {
                let p = rng.next(d.len());
                let l = rng.next(30).min(d.len() - p);
                d.drain(p..p + l);
            }
        }
        let f = dir.join(format!("m{i}.json"));
        std::fs::write(&f, &d).unwrap();
        let f = f.to_str().unwrap();
        compare(&format!("mut{i}"), &["--none", "--weak", "--strong", "--time-independent", "-d", "out", f], None, &mut failures);
    }
    report("malformed_traces_match", n_mut, &failures);
}

#[test]
fn agent_match() {
    if ocaml().is_none() {
        return;
    }
    let ts = traces();
    let mut failures = Vec::new();
    let mut n = 0;
    let d = 0x1eu8;
    let msg = |s: &[u8], delim: u8| {
        let mut v = s.to_vec();
        v.push(delim);
        v
    };
    for (ti, t) in ts.iter().take(2).enumerate() {
        let trace = std::fs::read(t).unwrap();
        let mut run_msg = b"[\"RUN\",".to_vec();
        run_msg.extend_from_slice(&trace);
        run_msg.push(b']');
        let scenarios: Vec<(Vec<&str>, Vec<u8>)> = vec![
            (vec!["--time-independent", "--weak"], msg(&run_msg, d)),
            (
                vec!["--time-independent"],
                [msg(br#"["CONFIG",{"none":true,"weak":true,"strong":true}]"#, d), msg(&run_msg, d), msg(br#"["FOO"]"#, d)].concat(),
            ),
            (
                vec!["--time-independent", "--none"],
                [
                    msg(br#"["CONFIG",{"none":1}]"#, d),
                    msg(br#"["CONFIG",[]]"#, d),
                    msg(br#"["CONFIG",{"strong":true}]"#, d),
                    msg(&run_msg, d),
                    msg(b"garbage", d),
                    msg(br#"["RUN",{}]"#, d),
                    msg(&run_msg[..run_msg.len() / 2], d),
                    b"unterminated".to_vec(),
                ]
                .concat(),
            ),
            (vec!["--time-independent", "--strong", "--delimiter", "\\n"], msg(&run_msg.iter().map(|&c| if c == b'\n' { b' ' } else { c }).collect::<Vec<_>>(), b'\n')),
            (vec![], Vec::new()),
        ];
        for (si, (args, input)) in scenarios.iter().enumerate() {
            n += 1;
            compare(&format!("agent{ti}_{si}"), args, Some(input), &mut failures);
        }
    }
    report("agent_match", n, &failures);
}

/// The `KAPPA_LOCKSTEP` header of the instrumented OCaml build: KaStor links
/// `Lockstep`, whose initialiser appends `{"start":[args]}` to the file
/// (and fails on a bad path or `KAPPA_LOCKSTEP_EVERY`) before anything
/// else. Found by the story fuzz (every case diverged on the trace).
#[test]
fn lockstep_header_match() {
    if ocaml().is_none() {
        return;
    }
    let ts = traces();
    let t = ts.first().map(|p| p.to_str().unwrap().to_string()).unwrap_or_default();
    let mut failures = Vec::new();
    type Case<'a> = (Vec<&'a str>, Vec<(&'a str, &'a str)>);
    let cases: Vec<Case> = vec![
        (vec!["--weak", "--time-independent", "-d", "out", &t], vec![("KAPPA_LOCKSTEP", "ls.jsonl")]),
        (vec!["--none", "a b\"\t\u{1}.json"], vec![("KAPPA_LOCKSTEP", "ls.jsonl"), ("KAPPA_LOCKSTEP_EVERY", "7")]),
        (vec!["nonexist.json"], vec![("KAPPA_LOCKSTEP", "no/such/dir/ls.jsonl")]),
        (vec!["nonexist.json"], vec![("KAPPA_LOCKSTEP", "ls.jsonl"), ("KAPPA_LOCKSTEP_EVERY", "0")]),
        (vec!["-zz"], vec![("KAPPA_LOCKSTEP", "")]),
    ];
    for (i, (args, envs)) in cases.iter().enumerate() {
        compare_env(&format!("lockstep{i}"), args, None, envs, &mut failures);
    }
    report("lockstep_header_match", cases.len(), &failures);
}
