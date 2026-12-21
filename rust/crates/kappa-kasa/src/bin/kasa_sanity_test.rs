//! `kasa-sanity-test`: the KaSa sanity test (core/KaSa_rep/sanity_test,
//! the OCaml dune test), see `kappa_kasa::sanity_test`. Writes
//! `output/profiling.html` in the working directory, as OCaml does.

fn main() {
    kappa_logging::channel::init_ocaml_channels();
    let code = std::thread::Builder::new()
        .stack_size(1 << 28)
        .spawn(|| {
            kappa_kasa::sanity_test::main();
            kappa_logging::channel::at_exit();
            0
        })
        .map(|h| h.join().unwrap_or(2))
        .unwrap_or(2);
    std::process::exit(code);
}
