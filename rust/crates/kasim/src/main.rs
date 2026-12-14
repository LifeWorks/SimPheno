//! `KaSim` (Rust port). See the `kasim` library.

use std::os::unix::ffi::OsStrExt;

// see `kasim::malloc` (which also configures it)
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasim::malloc` (its constructor) linked in
    std::hint::black_box(&kasim::malloc::INIT);
    let raw: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let bytes: Vec<Vec<u8>> = raw.iter().skip(1).map(|a| a.as_bytes().to_vec()).collect();
    // `Lwt_unix`'s module initialiser opens an eventfd (its notification
    // channel, `lwt_unix_init_notification`) that stays open for the whole
    // run: OCaml KaSim has one file descriptor fewer for its outputs, which
    // decides when a run that keeps files open hits the limit (UB-29).
    // SAFETY: plain syscall; the descriptor is deliberately never closed.
    let _ = unsafe { libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK) };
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
