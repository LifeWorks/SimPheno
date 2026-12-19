//! `KaSaAgent` (Rust port of core/agents/KaSaAgent.ml): the static-analysis
//! agent of `KappaSwitchman`. See `kasa::kasa_mpi`.

// see `kasa::malloc` (which also configures it)
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasa::malloc` (its constructor) linked in
    std::hint::black_box(&kasa::malloc::INIT);
    // the ported recursions are deep: a large stack (as `KaSa`)
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(kasa::kasa_mpi::agent_main)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
