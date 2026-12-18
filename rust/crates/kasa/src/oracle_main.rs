//! `kasa-reachability-oracle`: the Rust counterpart of
//! dev/oracle/oracle_kasa_reachability.exe (KaSa, then the dump of the
//! reachability results stored in the state). Phase 8c test support.

use std::os::unix::ffi::OsStrExt;

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    std::hint::black_box(&kasa::malloc::INIT);
    let argv: Vec<String> =
        std::env::args_os().map(|a| ocaml_compat::ostr::of_bytes(a.as_bytes())).collect();
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || kasa::run_with_oracle_dump(&argv))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
