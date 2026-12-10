//! `KaSim` (Rust port). See the `kasim` library.

use std::os::unix::ffi::OsStrExt;

fn main() {
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let bytes: Vec<Vec<u8>> = raw.iter().skip(1).map(|a| a.as_bytes().to_vec()).collect();
    // OCaml opens the lockstep trace when its module is initialised
    if let Err(e) = kappa_sim::lockstep::init(&bytes) {
        ocaml_compat::stdio::print_err(format!("Fatal error: exception {e}\n"));
        std::process::exit(2);
    }
    let argv: Vec<String> = raw.iter().map(|a| ocaml_compat::ostr::of_os(a)).collect();
    // OCaml recursion is deep (big initial mixtures, counters): large stack
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || kasim::run(&argv))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
