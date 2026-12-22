//! `KaMoHa` (Rust port of core/agents/KaMoHa.ml). See `kamoha::mpi`.

// see `kasim::malloc` (which also configures it), as `KaSimAgent`
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasim::malloc` (its constructor) linked in
    std::hint::black_box(&kasim::malloc::INIT);
    // the parser and the printers recurse: a large stack, as `KaSim`
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(kamoha::main)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
