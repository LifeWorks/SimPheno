//! Regressions of the KaSim run-time crashes and hangs UB-23, UB-27, UB-28
//! and UB-29 (docs/rust-rewrite/UPSTREAM_BUGS.md, group 9). The OCaml side
//! (patched oracle) is compared in `fuzz_regressions.rs` (cases 01-03, 07,
//! 08, 15-17); these tests check the fixed behaviour of the Rust KaSim alone,
//! so they also run without the OCaml build. Every run is killed after 60 s
//! (the unfixed runs never ended).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

struct Out {
    status: Option<i32>,
    stdout: String,
    stderr: String,
}

fn work(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub23_29").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `KaSim -i model.ka ARGS -d out` in `dir`; panics after 60 s
fn kasim(dir: &Path, model: &str, args: &[&str]) -> Out {
    std::fs::write(dir.join("model.ka"), model).unwrap();
    let (so, se) = (dir.join("stdout"), dir.join("stderr"));
    let mut child = Command::new(env!("CARGO_BIN_EXE_KaSim"))
        .current_dir(dir)
        .args(["-i", "model.ka", "-mode", "batch", "-syntax", "4"])
        .args(args)
        .args(["-d", "out"])
        .stdin(Stdio::null())
        .stdout(std::fs::File::create(&so).unwrap())
        .stderr(std::fs::File::create(&se).unwrap())
        .spawn()
        .unwrap();
    let t0 = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait().unwrap() {
            break st.code();
        }
        if t0.elapsed() > Duration::from_secs(60) {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("KaSim still running after 60 s in {}", dir.display());
        }
        std::thread::sleep(Duration::from_millis(10));
    };
    Out {
        status,
        stdout: std::fs::read_to_string(so).unwrap(),
        stderr: std::fs::read_to_string(se).unwrap(),
    }
}

/// a plot file without its (random) uuid line
fn plot(dir: &Path) -> String {
    std::fs::read_to_string(dir.join("out/data.csv")).unwrap().lines().filter(|l| !l.contains("uuid")).collect::<Vec<_>>().join("\n")
}

#[test]
fn ub23_plotentry_without_observables() {
    let d = work("ub23");
    let o = kasim(&d, "%agent: A()\n%init: 10 A()\nA() -> A() @ 1\n%mod: [E] = 3 do $PLOTENTRY; $PRINT \"after\";\n", &["-seed", "1", "-u", "event", "-l", "10"]);
    assert_eq!(o.status, Some(0), "{}", o.stderr);
    // (printed amid the progress bar)
    assert!(o.stdout.contains("after"), "the effect after $PLOTENTRY did not run:\n{}", o.stdout);
    assert!(!o.stderr.contains("Assertion failed"), "{}", o.stderr);
    assert!(!d.join("out/data.csv").exists(), "a plot file was written");
}

const E49: &str = "%agent: E()\n%init: 49 E()\nE() -> E() @ 0.003\n%obs: 'e' |E()|\n";

#[test]
fn ub27_alarm_past_time_limit_ends_as_without_alarm() {
    // first event at t ~ 7, limit 0.05, alarm 0.1: the run stops at the limit
    let args = ["-seed", "322849564", "-u", "time", "-l", "0.05", "-p", "0.01"];
    let (a, b) = (work("ub27-alarm"), work("ub27-none"));
    let oa = kasim(&a, &format!("{E49}%mod: alarm 0.1 [true] do $PRINT \"alarm_ran\"; repeat [true]\n"), &args);
    let ob = kasim(&b, E49, &args);
    assert_eq!(oa.status, Some(0), "{}", oa.stderr);
    assert_eq!(ob.status, Some(0), "{}", ob.stderr);
    // a (repeated) alarm whose precondition holds also runs while the
    // initial state is built (t = 0); not at 0.1
    assert_eq!(oa.stdout.matches("alarm_ran").count(), 1, "the alarm past the limit ran:\n{}", oa.stdout);
    let pa = plot(&a);
    assert_eq!(pa, plot(&b), "plot lines differ from the run without the alarm");
    assert!(pa.ends_with("\n0.05,49"), "last plot line is not the limit:\n{pa}");
    // an alarm before the limit still runs (t = 0, then 0.04)
    let c = work("ub27-before");
    let oc = kasim(&c, &format!("{E49}%mod: alarm 0.04 [true] do $PRINT \"alarm_ran\"; repeat [true]\n"), &args);
    assert_eq!(oc.status, Some(0), "{}", oc.stderr);
    assert_eq!(oc.stdout.matches("alarm_ran").count(), 2, "{}", oc.stdout);
    assert_eq!(plot(&c), pa);
}

const INFINITE: &str = "Cannot apply an intervention an infinite number of times";

#[test]
fn ub28_infinite_quantity_is_an_error_unless_it_removes_agents() {
    let args = ["-seed", "1", "-u", "event", "-l", "10"];
    for (name, model, loc) in [
        ("add-inf", "%agent: C()\n%init: 1 C()\n%mod: [E] = 0 do $ADD (19 / 0.0) C();\n", "line 3, characters 23-31"),
        ("add-2p53", "%agent: C()\n%init: 1 C()\n%mod: [E] = 0 do $ADD 1e16 C();\n", "line 3, characters 22-26"),
        (
            "apply-inf",
            "%agent: A()\n%agent: B()\n%init: 1 A()\nA() -> A() @ 1\n%mod: alarm 0.5 do $APPLY inf A(), . -> A(), B(); $PRINT \"not reached\";\n",
            "line 5, characters 26-29",
        ),
    ] {
        let d = work(&format!("ub28-{name}"));
        let o = kasim(&d, model, &args);
        assert_eq!(o.status, Some(2), "{name}: {}", o.stderr);
        assert!(o.stderr.contains(&format!("File \"model.ka\", {loc}:")) && o.stderr.contains(INFINITE), "{name}: {}", o.stderr);
        assert!(!o.stdout.contains("not reached"), "{name}: {}", o.stdout);
    }
    // removing more agents than created terminates: allowed; NaN applies
    // nothing (the alarm repeats and no rule applies after it: time limit)
    let d = work("ub28-del");
    let o = kasim(
        &d,
        "%agent: A(x)\n%agent: C()\n%init: 5 C()\n%init: 3 A(x[.])\n%obs: 'c' |C()|\n%obs: 'a' |A()|\nA(x[.]) -> A(x[.]) @ 1\n%mod: alarm 0.5 do $DEL inf C(); $DEL 1e16 A(x[.]); $ADD 2 C(); $ADD (0.0 / 0.0) C(); $PLOTENTRY;\n",
        &["-seed", "1", "-u", "time", "-l", "2"],
    );
    assert_eq!(o.status, Some(0), "{}", o.stderr);
    assert!(!o.stderr.contains(INFINITE), "{}", o.stderr);
    let last = plot(&d).lines().last().unwrap().to_string();
    assert!(last.ends_with(",2,0"), "expected 2 C and 0 A at the end: {last}");
}

/// a directory of `dir` without write permission; `None` when the
/// permission is not enforced (e.g. running as root)
#[cfg(not(unix))]
fn read_only_dir(_dir: &Path) -> Option<PathBuf> {
    eprintln!("no Unix permission bits on this platform: skipped");
    None
}

#[cfg(unix)]
fn read_only_dir(dir: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::create_dir_all(dir).unwrap();
    std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o555)).unwrap();
    if std::fs::write(dir.join("probe"), "").is_ok() {
        let _ = std::fs::remove_file(dir.join("probe"));
        eprintln!("write permission not enforced: skipped");
        return None;
    }
    Some(dir.to_path_buf())
}

fn writable(dir: &Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    #[cfg(not(unix))]
    let _ = dir;
}

#[test]
fn ub29_snapshot_into_read_only_directory_fails() {
    let d = work("ub29-snapshot");
    let Some(ro) = read_only_dir(&d.join("out/ro")) else { return };
    let o = kasim(&d, "%agent: A()\n%init: 1 A()\nA() -> A() @ 1\n%mod: [E] = 2 do $SNAPSHOT \"ro/f.ka\";\n", &["-seed", "1", "-u", "event", "-l", "5"]);
    writable(&ro);
    assert_eq!(o.status, Some(3), "{}", o.stderr);
    assert!(o.stderr.contains("Sys_error(\"out/ro/f.ka: Permission denied\")"), "{}", o.stderr);
}

#[test]
fn ub29_inputs_file_in_read_only_directory_fails() {
    let d = work("ub29-inputs");
    let Some(ro) = read_only_dir(&d.join("out")) else { return };
    let o = kasim(&d, "%agent: A()\n%init: 1 A()\nA() -> A() @ 1\n", &["-seed", "1", "-u", "event", "-l", "5"]);
    writable(&ro);
    assert_eq!(o.status, Some(3), "{}", o.stderr);
    assert!(o.stderr.contains("Sys_error(\"out/inputs.ka: Permission denied\")"), "{}", o.stderr);
}
