//! `KaSim` (Rust port). See the `kasim` library.

use std::os::unix::ffi::OsStrExt;

fn main() {
    let raw: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    let bytes: Vec<Vec<u8>> = raw.iter().map(|a| a.as_bytes().to_vec()).collect();
    // OCaml opens the lockstep trace when its module is initialised
    if let Err(e) = kappa_sim::lockstep::init(&bytes) {
        eprintln!("Fatal error: exception {e}");
        std::process::exit(2);
    }
    let argv: Vec<String> = raw.iter().map(|a| a.to_string_lossy().into_owned()).collect();
    // OCaml recursion is deep (big initial mixtures, counters): large stack
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || kasim::run(&argv))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
