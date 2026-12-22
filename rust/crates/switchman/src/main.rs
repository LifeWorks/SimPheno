//! `KappaSwitchman` (Rust port of core/agents/KappaSwitchman.ml). See the
//! `switchman` library.

fn main() {
    let code = std::thread::Builder::new()
        .stack_size(1 << 30)
        .spawn(switchman::main)
        .map(|h| h.join().unwrap_or(3))
        .unwrap_or(3);
    std::process::exit(code);
}
