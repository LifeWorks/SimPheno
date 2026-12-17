//! `KaSa` with the system allocator, for heap profilers (valgrind
//! massif/dhat do not see mimalloc's allocations). Same behaviour as the
//! `KaSa` binary otherwise (no lockstep header).

fn main() {
    let argv: Vec<String> =
        std::env::args_os().map(|a| ocaml_compat::ostr::of_bytes(std::os::unix::ffi::OsStrExt::as_bytes(a.as_os_str()))).collect();
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(move || kasa::run(&argv))
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
