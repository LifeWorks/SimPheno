//! Regressions of the KaSim fixes of batch b1 (docs/rust-rewrite/UPSTREAM_BUGS.md):
//! UB-16 (`$SPECIES_OF` file name pieces), UB-150 (snapshot counter values;
//! the snapshot-level unit tests, with UB-19, are in
//! `kappa-sitegraph/tests/ub19_ub150_snapshot.rs`), UB-20 (tokens in boolean
//! expressions of `inputs.ka`), UB-21 (negative-activity error), UB-22
//! (buffered warnings print the time of the moment they were emitted) and
//! UB-24 (interactive interventions with a bond). The OCaml side (patched
//! oracle) is compared by the gates and the probes of batch b1; these tests
//! check the fixed behaviour of the Rust KaSim alone. Every run is killed
//! after 60 s.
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
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ub16_24").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// `KaSim ARGS` in `dir` with `stdin` (a file name in `dir`, or none)
fn run(dir: &Path, args: &[&str], stdin: Option<&str>) -> Out {
    let (so, se) = (dir.join("stdout"), dir.join("stderr"));
    let input = match stdin {
        Some(f) => Stdio::from(std::fs::File::open(dir.join(f)).unwrap()),
        None => Stdio::null(),
    };
    let mut child = Command::new(env!("CARGO_BIN_EXE_KaSim"))
        .current_dir(dir)
        .args(args)
        .stdin(input)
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
    Out { status, stdout: std::fs::read_to_string(so).unwrap(), stderr: std::fs::read_to_string(se).unwrap() }
}

/// `KaSim -i model.ka -mode batch -syntax 4 ARGS -d out` in `dir`
fn kasim(dir: &Path, model: &str, args: &[&str]) -> Out {
    std::fs::write(dir.join("model.ka"), model).unwrap();
    let mut a = vec!["-i", "model.ka", "-mode", "batch", "-syntax", "4"];
    a.extend_from_slice(args);
    a.extend_from_slice(&["-d", "out"]);
    run(dir, &a, None)
}

fn read(dir: &Path, f: &str) -> String {
    std::fs::read_to_string(dir.join(f)).unwrap_or_else(|e| panic!("{f}: {e}"))
}

#[test]
fn ub16_species_of_file_name_in_order() {
    let d = work("ub16");
    let o = kasim(
        &d,
        "%agent: A(x)\n%agent: B()\n%init: 10 B()\n'mk' B(), . -> B(), A(x[.]) @ 1\n\
         %mod: [E] = 2 do $SPECIES_OF A(x[.]) [true] > \"a_\".\"b_\".\"c.ka\";\n",
        &["-seed", "1", "-u", "event", "-l", "10"],
    );
    assert_eq!(o.status, Some(0), "{}", o.stderr);
    assert!(d.join("out/a_b_c.ka").exists(), "no out/a_b_c.ka: {:?}", std::fs::read_dir(d.join("out")).unwrap().collect::<Vec<_>>());
    assert!(!d.join("out/c.kab_a_").exists());
    assert!(read(&d, "out/inputs.ka").contains("[true] > (\"a_\".\"b_\".\"c.ka\")"), "{}", read(&d, "out/inputs.ka"));
}

#[test]
fn ub150_snapshot_counter_values_and_read_back() {
    let d = work("ub150");
    let sig = "%agent: A(c{=5 / +=10}, x{u p})\n";
    let o = kasim(
        &d,
        &format!("{sig}%init: 3 A(x{{u}})\n%init: 2 A(c{{=7}}, x{{u}})\nA(x{{u}}) -> A(x{{p}}, c{{+=1}}) @ 1\n%mod: [E] = 1 do $SNAPSHOT \"s1.ka\";\n"),
        &["-seed", "1", "-u", "event", "-l", "3"],
    );
    assert_eq!(o.status, Some(0), "{}", o.stderr);
    let s = read(&d, "out/s1.ka");
    // one A was incremented once (from 5 or 7): the values printed are the
    // values, not the chain lengths value - 5 (c{=0}, c{=1}, c{=2})
    let vals: Vec<&str> = s.lines().filter(|l| l.starts_with("%init:")).collect();
    assert!(vals.iter().all(|l| ["c{=5}", "c{=6}", "c{=7}", "c{=8}"].iter().any(|c| l.contains(c))), "{s}");
    assert!(!s.contains("c{=0}") && !s.contains("c{=1}") && !s.contains("c{=2}"), "{s}");
    // the snapshot reads back with the same signature
    std::fs::write(d.join("back.ka"), format!("{sig}{s}")).unwrap();
    let o2 = run(&d, &["-i", "back.ka", "-mode", "batch", "-syntax", "4", "-seed", "1", "-l", "0", "-d", "out2"], None);
    assert_eq!(o2.status, Some(0), "{}", o2.stderr);
}

#[test]
fn ub20_tokens_in_conditions_parse_back() {
    let d = work("ub20");
    let o = kasim(
        &d,
        "%agent: A()\n%token: t\n%init: 10 A()\n%init: 5 t\nA() -> A() | 1 t @ 1\n%mod: |t| > 8 do $PRINT \"big\";\n",
        &["-seed", "1", "-u", "event", "-l", "5"],
    );
    assert_eq!(o.status, Some(0), "{}", o.stderr);
    let inputs = read(&d, "out/inputs.ka");
    assert!(inputs.contains("(|t| > 8)") && !inputs.contains("||t||"), "{inputs}");
    let o2 = run(&d, &["-i", "out/inputs.ka", "-mode", "batch", "-syntax", "4", "-seed", "1", "-l", "3", "-d", "out2"], None);
    assert_eq!(o2.status, Some(0), "inputs.ka does not parse back: {}", o2.stderr);
}

#[test]
fn ub21_negative_activity_names_the_rule() {
    let d = work("ub21");
    let o = kasim(
        &d,
        "%agent: A()\n%var: 'k' 1 - [T]\n%init: 10 A()\n'r0' A() -> A() @ 1\n'r1' A() -> A() @ 'k'\n",
        &["-seed", "1", "-u", "time", "-l", "3"],
    );
    assert_eq!(o.status, Some(2), "{}", o.stderr);
    assert!(o.stderr.contains("Activity of rule r1 has become negative"), "{}", o.stderr);
    assert!(!o.stderr.contains("index out of bounds") && !o.stderr.contains("ctivity of rule r0"), "{}", o.stderr);
}

/// the first stderr line starting with `prefix`
fn warning_field<'a>(err: &'a str, prefix: &str) -> &'a str {
    err.lines().find(|l| l.starts_with(prefix)).unwrap_or_else(|| panic!("no warning {prefix:?} in {err}"))
}

#[test]
fn ub22_warnings_print_the_time_of_emission() {
    let d = work("ub22");
    let o = kasim(
        &d,
        "%agent: A()\n%agent: B()\n%init: 10 A()\nA() -> A() @ 1\n\
         %mod: [E] = 5 do ($DEL 1 B(); $PRINT \"T5 \".[T]);\n\
         %mod: [E] = 7 do $DIN \"d.json\" [true];\n%mod: [E] = 9 do $DIN \"d.json\" [true];\n",
        &["-seed", "1", "-u", "event", "-l", "12"],
    );
    assert_eq!(o.status, Some(0), "{}", o.stderr);
    let t5: f64 = o.stdout.split("T5 ").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
    let w = warning_field(&o.stderr, "Warning: At t=");
    let tw: f64 = w["Warning: At t=".len()..].split(',').next().unwrap().parse().unwrap();
    assert!((tw - t5).abs() < 1e-5, "warning at t={tw}, event 5 at t={t5}: {w}");
    // the second $DIN at event 9 (OCaml printed the event of the flush, 12)
    assert!(o.stderr.contains(", e=9: tracking DIN into \"d.json\" was already on"), "{}", o.stderr);
}

#[test]
fn ub24_interactive_intervention_with_a_known_bond() {
    let d = work("ub24");
    std::fs::write(
        d.join("m.ka"),
        "%agent: A(x)\n%agent: B(y)\n%init: 10 A()\n%init: 10 B()\n\
         'b' A(x[.]), B(y[.]) -> A(x[1]), B(y[1]) @ 0.001\n%obs: 'AB' |A(x[1]), B(y[1])|\n",
    )
    .unwrap();
    std::fs::write(d.join("in.txt"), "$ADD 2 A(x[1]), B(y[1]);\n$PRINT \"AB=\".|A(x[1]), B(y[1])|;\n$ADD 1 A(x[1]), A(x[1]);\n").unwrap();
    let o = run(&d, &["-i", "m.ka", "-mode", "interactive", "-seed", "1", "-l", "0", "-d", "out"], Some("in.txt"));
    let all = format!("{}{}", o.stdout, o.stderr);
    // the known link type A.x-B.y is accepted (2 new complexes, none bound before)
    assert!(all.contains("AB=2"), "{all}");
    // a link type the contact map does not have is still refused, once
    assert_eq!(all.matches("Creating new link type is forbidden").count(), 1, "{all}");
}
