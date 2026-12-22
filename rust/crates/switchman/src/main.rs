//! `KappaSwitchman` (Rust port of core/agents/KappaSwitchman.ml). See the
//! `switchman` library.

// see `kasim::malloc` (which also configures it), as `KaSimAgent`
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasim::malloc` (its constructor) linked in
    std::hint::black_box(&kasim::malloc::INIT);
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(switchman::main)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
