//! End-to-end KaDE runs (the built `KaDE` binary on inline models).

#![allow(clippy::panic, clippy::unwrap_used, clippy::expect_used)]
use std::path::PathBuf;
use std::process::Command;

fn tmpdir(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kade-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// UB-148 (fixed in Rust): the DOTNET groups of observables divided by an
/// integer constant were empty (OCaml: `1 half_A `), model of
/// docs/rust-rewrite/UPSTREAM_BUGS.md.
#[test]
fn ub148_dotnet_groups_div_by_int() {
    let d = tmpdir("ub148");
    let model = "%agent: A(x)\n%agent: B(x)\n%init: 10 A()\n%init: 6 B()\n\
'bind' A(x[.]), B(x[.]) -> A(x[1]), B(x[1]) @ 1\n\
%obs: 'half_A' |A()| / 2\n%obs: 'half_A_float' |A()| / 2.0\n\
%obs: 'A_times3_over2' (3 * |A()|) / 2\n%obs: 'AB_over4' (|A()| + |B()|) / 4\n\
%obs: 'A_over1' |A()| / 1\n%obs: 'A' |A()|\n\
%obs: 'exact' (4 * |A()| + 2 * |B()|) / 2\n%obs: 'A_over_m1' |A()| / -1\n";
    std::fs::write(d.join("div.ka"), model).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_KaDE"))
        .current_dir(&d)
        .args(["div.ka", "--ode-backend", "dotnet", "-d", "out"])
        .output()
        .unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let net = std::fs::read_to_string(d.join("out").join("network.net")).unwrap();
    let groups = net.split("begin groups\n").nth(1).unwrap().split("end groups").next().unwrap();
    // species: 1 B(x), 2 A(x), 3 A(x!1).B(x!1)
    assert_eq!(
        groups,
        "1 half_A 0.5*2,0.5*3\n\
         2 half_A_float 0.5*2,0.5*3\n\
         3 A_times3_over2 1.5*2,1.5*3\n\
         4 AB_over4 0.25*1,0.25*2,0.5*3\n\
         5 A_over1 2,3\n\
         6 A 2,3\n\
         7 exact 1,2*2,3*3\n\
         8 A_over_m1 -1*2,-1*3\n",
        "{net}"
    );
    let _ = std::fs::remove_dir_all(&d);
}
