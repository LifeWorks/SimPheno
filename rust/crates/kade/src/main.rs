//! `KaDE` (Rust port). See the `kade` library.

use std::os::unix::ffi::OsStrExt;

// see `kasim::malloc` (which also configures it), as `KaSim` and `KaMoHa`
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasim::malloc` (its constructor) linked in
    std::hint::black_box(&kasim::malloc::INIT);
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // the OCaml KaDE links `Lockstep`, whose initialiser appends the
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
        .spawn(move || kade::run(&argv, None))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
