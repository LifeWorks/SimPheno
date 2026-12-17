//! `Version.version_string` (copied from crates/kasim/build.rs, used by the KaSa version fields): OCaml's dune rule runs `git describe --always
//! --dirty` (dev/get-git-version.ml, "unkown" on failure) when it builds
//! core/version. Same here; `KAPPA_VERSION` overrides it, e.g. to match an
//! OCaml build made at another commit (dune caches its result).

use std::process::Command;

fn main() {
    println!("cargo:rerun-if-env-changed=KAPPA_VERSION");
    let root = concat!(env!("CARGO_MANIFEST_DIR"), "/../../..");
    for f in [".git/HEAD", ".git/index"] {
        println!("cargo:rerun-if-changed={root}/{f}");
    }
    let v = std::env::var("KAPPA_VERSION").ok().unwrap_or_else(|| {
        Command::new("git")
            .args(["describe", "--always", "--dirty"])
            .current_dir(root)
            .output()
            .ok()
            .filter(|o| o.status.success())
            .and_then(|o| String::from_utf8(o.stdout).ok())
            .and_then(|s| s.lines().next().map(str::to_string))
            .unwrap_or_else(|| "unkown".to_string())
    });
    println!("cargo:rustc-env=KAPPA_VERSION_STRING={v}");
}
