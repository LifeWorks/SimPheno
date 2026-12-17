//! `KaSa` (Rust port). See the `kasa` library.

use std::os::unix::ffi::OsStrExt;

// see `kasa::malloc` (which also configures it)
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasa::malloc` (its constructor) linked in
    std::hint::black_box(&kasa::malloc::INIT);
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // the OCaml KaSa links `Lockstep` (dev instrumentation, see
    // docs/rust-rewrite/LOCKSTEP.md), whose initialiser appends the
    // `{"start":[args]}` header to `$KAPPA_LOCKSTEP` at program start
    let bytes: Vec<Vec<u8>> = raw.iter().skip(1).map(|a| a.as_bytes().to_vec()).collect();
    if let Err(e) = kappa_sim::lockstep::init(&bytes) {
        ocaml_compat::stdio::print_err(format!("Fatal error: exception {e}\n"));
        std::process::exit(2);
    }
    let argv: Vec<String> = raw.iter().map(|a| ocaml_compat::ostr::of_bytes(a.as_bytes())).collect();
    // the ported recursions are deep: a large stack
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || kasa::run(&argv))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
