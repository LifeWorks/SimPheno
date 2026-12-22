//! UB-18 regression (docs/rust-rewrite/UPSTREAM_BUGS.md): a rule whose two
//! CCs (two agents each, both rooted at `K`) can only be matched on the same
//! `K` must never fire: every pick is a clash, i.e. a null event. OCaml's
//! `disjoint_union` missed the overlap at the split root, so OCaml applied
//! the rule on the non-injective matching (models `u1s`, `u2s`, `u3s` of the
//! reproduction, runs/11/ub-investigate/m18). Controls: with two complexes
//! an injective match exists and the rule fires; single-agent CCs on one
//! agent were always detected (`c1s`).
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::PathBuf;
use std::process::Command;

const HEAD: &str = "%agent: K(a, b)
%agent: S(k)
%agent: T(k)
%obs: 'Sfree' |S(k[.])|
%obs: 'Tfree' |T(k[.])|
%obs: 'Kfree' |K(a[.], b[.])|
%obs: 'events' [E]
%obs: 'null_events' [E-]
";

/// Runs KaSim on `model` (`-l 5 -p 0.5 -seed seed`); returns stdout and the
/// last line of data.csv as numbers, and whether the snapshot of the first
/// productive event was written.
fn run(name: &str, model: &str, seed: u32) -> (String, Vec<f64>, bool) {
    let dir: PathBuf = std::env::temp_dir().join(format!("kasim-ub18-{}-{name}-{seed}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("m.ka"), model).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaSim"))
        .current_dir(&dir)
        .args(["-i", "m.ka", "-l", "5", "-p", "0.5", "-seed", &seed.to_string(), "-d", "out", "-o", "data.csv"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{name}: {}", String::from_utf8_lossy(&out.stderr));
    let data = std::fs::read_to_string(dir.join("out/data.csv")).unwrap();
    let last: Vec<f64> = data.lines().last().unwrap().split(',').map(|x| x.trim().parse().unwrap()).collect();
    let snap = dir.join("out/after_first_event.ka").exists();
    let _ = std::fs::remove_dir_all(&dir);
    (String::from_utf8_lossy(&out.stdout).into_owned(), last, snap)
}

fn model(init: u32, rhs: &str) -> String {
    format!(
        "{HEAD}%init: {init} K(a[1], b[2]), S(k[1]), T(k[2])
'r' K(a[1]), S(k[1]), K(b[2]), T(k[2]) -> {rhs} @ 1
%mod: [E] > 0 do $SNAPSHOT \"after_first_event.ka\";
"
    )
}

#[test]
fn ub18_overlapping_roots_make_only_null_events() {
    for (name, rhs) in [
        ("u1s", "K(a[.]), S(k[.]), K(b[2]), T(k[2])"),
        ("u2s", "K(a[.]), S(k[.]), K(b[.]), T(k[.])"),
        ("u3s", "., S(k[.]), K(b[2]), T(k[2])"),
    ] {
        for seed in 1..=3 {
            let (stdout, last, snap) = run(name, &model(1, rhs), seed);
            // [T, Sfree, Tfree, Kfree, events, null_events]: no productive event
            assert_eq!(&last[1..5], &[0.0, 0.0, 0.0, 0.0], "{name} seed {seed}: state changed: {last:?}\n{stdout}");
            assert!(!snap, "{name} seed {seed}: a productive event happened");
            assert!(!stdout.contains("deadlock was reached after 1 events"), "{name} seed {seed}:\n{stdout}");
            assert!(stdout.contains("Clashing instance: 100.00%"), "{name} seed {seed}:\n{stdout}");
        }
    }
}

#[test]
fn ub18_control_injective_match_fires() {
    let (_, last, snap) = run("c2s", &model(2, "K(a[.]), S(k[.]), K(b[2]), T(k[2])"), 1);
    assert!(snap, "the rule never fired: {last:?}");
    assert!(last[1] > 0.0 && last[4] > 0.0, "{last:?}");
}
