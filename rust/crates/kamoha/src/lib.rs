//! `KaMoHa`, the Kappa model handler agent (Phase 10): the file catalog of
//! a project and its parsing, spoken to by `KappaSwitchman` on
//! stdin/stdout (core/agents/KaMoHa.ml, core/grammar/kamoha_mpi.ml,
//! core/grammar/kfiles.ml, core/agents/agent_common.ml).

pub mod cli;
pub mod kfiles;
pub mod mpi;

/// `KaMoHa`: the exit code
pub fn main() -> i32 {
    cli::default_sigpipe();
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let delimiter = match cli::parse_args("Kappa Model Handler", &argv) {
        Ok(d) => d,
        Err(code) => return code,
    };
    let mut agent = mpi::Agent::new();
    let mut message: Vec<u8> = Vec::new();
    let mut lwt = cli::LwtStdout::default();
    loop {
        // Lwt's auto-flusher writes `Lwt_io.stdout` out while the agent
        // waits for input
        lwt.flush();
        let Some(data) = kasim::agent::read_stdin() else {
            lwt.flush();
            return 0;
        };
        for c in data {
            if c != delimiter {
                message.push(c);
                continue;
            }
            let m = std::mem::take(&mut message);
            match agent.on_message(&m) {
                mpi::Outcome::Post(r, yielded) => {
                    if yielded {
                        lwt.flush();
                    }
                    let mut b = ocaml_compat::ostr::into_bytes(r);
                    b.push(delimiter);
                    lwt.print(&b);
                }
                mpi::Outcome::Segv => cli::segfault(),
                mpi::Outcome::Hang(flushed) => {
                    if flushed {
                        lwt.flush();
                    }
                    cli::hang()
                }
            }
        }
    }
}
