//! The KaSa sanity test (core/KaSa_rep/sanity_test): the output of
//! `kasa-sanity-test` must be core/KaSa_rep/sanity_test/sanity_test.expected
//! byte for byte (run in a temporary directory: it writes
//! output/profiling.html there, as the OCaml test does), with the count
//! of the first counting test corrected by UB-139 (31 species, as in the
//! .expected of the patched OCaml: dev/oracle/known_diffs/UB-139.patch).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

#[test]
fn sanity_test_expected() {
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let expected = std::fs::read_to_string(root.join("core/KaSa_rep/sanity_test/sanity_test.expected")).unwrap();
    // UB-139 (known diff: upstream square n = n(n+1), the count 41)
    assert_eq!(expected.matches(" There are 41 chemical species.").count(), 2);
    let expected = expected.replace(" There are 41 chemical species.", " There are 31 chemical species.").into_bytes();
    let dir = std::env::temp_dir().join(format!("kasa-sanity-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("output")).unwrap();
    let out = std::process::Command::new(env!("CARGO_BIN_EXE_kasa-sanity-test")).current_dir(&dir).output().unwrap();
    let _ = std::fs::remove_file(dir.join("output/profiling.html"));
    let _ = std::fs::remove_dir(dir.join("output"));
    let _ = std::fs::remove_dir(&dir);
    assert!(out.status.success(), "exit {:?}, stderr {}", out.status, String::from_utf8_lossy(&out.stderr));
    if out.stdout != expected {
        let got = String::from_utf8_lossy(&out.stdout);
        let exp = String::from_utf8_lossy(&expected);
        let first = got.lines().zip(exp.lines()).position(|(a, b)| a != b);
        panic!("sanity test output differs (first differing line {first:?}):\n--- got ---\n{got}");
    }
}
