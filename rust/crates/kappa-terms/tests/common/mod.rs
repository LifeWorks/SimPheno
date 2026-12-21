//! Shared helpers (copied from kappa-grammar/tests/common).
#![allow(dead_code, clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::path::{Path, PathBuf};

pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..").canonicalize().unwrap()
}

/// Every `.ka` file of the repository (sorted, repo-relative), skipping
/// build outputs.
pub fn corpus() -> Vec<String> {
    fn walk(dir: &Path, root: &Path, out: &mut Vec<String>) {
        let Ok(rd) = std::fs::read_dir(dir) else { return };
        for e in rd.flatten() {
            let p = e.path();
            let name = e.file_name().to_string_lossy().to_string();
            if p.is_dir() {
                if !matches!(name.as_str(), "_build" | "node_modules" | "target" | ".git" | ".claude"
                        // the fuzzer's regression models (own test,
                        // kasim/tests/fuzz_regressions.rs): adding one must
                        // not shift the corpus-derived cases of these tests
                        | "fuzz_regressions"
                        // KaDE regression models (dev/oracle/kade_models)
                        | "kade_models") {
                    walk(&p, root, out);
                }
            } else if name.ends_with(".ka") {
                out.push(p.strip_prefix(root).unwrap().to_string_lossy().to_string());
            }
        }
    }
    let root = repo_root();
    let mut v = Vec::new();
    walk(&root, &root, &mut v);
    v.sort();
    v
}

/// Deterministic generator for fuzz tests.
pub struct SplitMix(pub u64);
impl SplitMix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

