//! `KaSimAgent`: the simulation agent of `KappaSwitchman` (see
//! `kasim::agent`).

// see `kasim::malloc` (which also configures it)
#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

fn main() {
    // keep `kasim::malloc` (its constructor) linked in
    std::hint::black_box(&kasim::malloc::INIT);
    std::process::exit(kasim::agent::main());
}
