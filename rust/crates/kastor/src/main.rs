//! `KaStor` (Rust port). See the `kastor` library.

use std::os::unix::ffi::OsStrExt;

// see `kastor::malloc` (which also configures it)
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kastor::malloc` (its constructor) linked in
    std::hint::black_box(&kastor::malloc::INIT);
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    // `Lwt_unix`'s module initialiser opens an eventfd that stays open
    // (as in `KaSim`, see kasim's main): one file descriptor fewer
    // SAFETY: plain syscall; the descriptor is deliberately never closed.
    let _ = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
    // the OCaml KaStor links `Lockstep` (dev instrumentation, see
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
        .spawn(move || kastor::run(&argv))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
