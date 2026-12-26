//! Regressions of the KaSa fixes of batch b5 that a KaSa command line
//! shows (docs/rust-rewrite/UPSTREAM_BUGS.md): UB-153. The outputs of
//! KaSa built with the registry patches (dev/oracle/known_diffs/UB-n.patch)
//! are identical; the assertions fail on the sources before the fix.

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use std::path::PathBuf;
use std::process::Command;

struct Run {
    stdout: String,
    stderr: String,
    ok: bool,
}

/// KaSa on `model` (written to `<tmp>/<name>/model.ka`) with `flags`
fn kasa(name: &str, model: &str, flags: &[&str]) -> Run {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("ub_b5_{name}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("model.ka"), model).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaSa")).current_dir(&dir).arg("model.ka").args(flags).output().unwrap();
    Run {
        stdout: String::from_utf8_lossy(&out.stdout).into_owned(),
        stderr: String::from_utf8_lossy(&out.stderr).into_owned(),
        ok: out.status.success(),
    }
}

#[test]
fn ub153_stochastic_classes_have_no_phantom_site() {
    // the manual's template model (kasa_cli_compare's `flow-ctmc-dbg`):
    // the stochastic-class dump of A(x,c) lists the sites 0 and 1 only
    // (upstream: `site_type:[|0:x; 0:x; 2:|]`, the phantom entry `2:`
    // whose name lookup logged two errors), C(x1,x2) the sites 0..3
    let abc = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../dev/oracle/kasa_cli_models/abc.ka"),
    )
    .unwrap();
    let r = kasa(
        "ub153",
        &abc,
        &["--reset-all", "--compute-stochastic-flow-of-information", "--debugging-mode"],
    );
    assert!(r.ok, "{}", r.stderr);
    assert!(r.stdout.contains("execution finished without any exception"), "{}", r.stdout);
    assert!(!r.stdout.contains("missing entry"), "{}", r.stdout);
    let dump: Vec<&str> = r.stdout.lines().filter(|l| l.contains("site_type:[|")).collect();
    assert_eq!(dump, ["site_type:[|0:x; 0:x|]", "site_type:[|1:x2; 1:x2; 1:x2; 1:x2|]"], "{}", r.stdout);
}
