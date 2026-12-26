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
        .spawn(run)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}

#[cfg(unix)]
fn run() -> i32 {
    switchman::main()
}

/// The switchman is Unix only (see the `switchman` library)
#[cfg(not(unix))]
fn run() -> i32 {
    eprintln!(
        "KappaSwitchman: not available on this platform: it starts its agents with fork/exec and polls their pipes \
         (Unix only; see rust/README.md, \"Platforms\"). KaSimAgent, KaSaAgent and KaMoHa can be run directly."
    );
    2
}
