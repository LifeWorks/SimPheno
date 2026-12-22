//! `KaMoHa` (Rust port of core/agents/KaMoHa.ml). See `kamoha::mpi`.

fn main() {
    // the parser and the printers recurse: a large stack, as `KaSim`
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(kamoha::main)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
