//! `Version.version_string` (copied from crates/kasim/build.rs, used by the KaSa version fields): OCaml's dune rule runs `git describe --always
//! --dirty` (dev/get-git-version.ml, "unkown" on failure) when it builds
//! core/version. Same here; `KAPPA_VERSION` overrides it, e.g. to match an
//! OCaml build made at another commit (dune caches its result), or to name
//! a release build made without git (release archives, packaging).
//!
//! Without git (no `git` program, or a source tree that is not a git
//! checkout) the version is "unkown", as OCaml's, and the build does not
//! fail. The build script reruns when `KAPPA_VERSION` changes and, in a git
//! checkout (or worktree), when its HEAD or index changes.

use std::path::{Path, PathBuf};
use std::process::Command;

fn git(root: &str, args: &[&str]) -> Option<String> {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .and_then(|s| s.lines().next().map(str::to_string))
}

fn main() {
    println!("cargo:rerun-if-env-changed=KAPPA_VERSION");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    // HEAD and index of the git directory (`.git/`, or the worktree's own
    // directory when `.git` is a file); nothing outside a git checkout
    if let Some(dir) = git(root, &["rev-parse", "--git-dir"]) {
        let dir = Path::new(root).join(PathBuf::from(dir));
        let head_ref = git(root, &["rev-parse", "--symbolic-full-name", "HEAD"]).filter(|r| r.starts_with("refs/"));
        for f in ["HEAD", "index"].into_iter().map(str::to_string).chain(head_ref) {
            let p = dir.join(f);
            if p.exists() {
                println!("cargo:rerun-if-changed={}", p.display());
            }
        }
    }
    let v = std::env::var("KAPPA_VERSION")
        .ok()
        .filter(|v| !v.is_empty())
        .or_else(|| git(root, &["describe", "--always", "--dirty"]))
        .unwrap_or_else(|| "unkown".to_string());
    println!("cargo:rustc-env=KAPPA_VERSION_STRING={v}");
}
