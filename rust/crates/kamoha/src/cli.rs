//! The command line of `KaMoHa` and `KappaSwitchman`:
//! `Arg.parse (Common_args.options @ Agent_args.options)
//! (fun x -> raise (Arg.Bad ("Don't know what to do of " ^ x))) usage_msg`
//! (core/agents/KaMoHa.ml, KappaSwitchman.ml; core/cli/common_args.ml,
//! agent_args.ml).

use kasim::agent::write_all;

const USAGE_OPTIONS: &[(&str, &str)] = &[
    ("--version", "display version number"),
    ("--debug", "Enable debug mode"),
    ("--backtrace", "Backtracing exceptions"),
    ("--gluttony", "Lower gc activity for a faster but memory intensive simulation"),
    ("--delimiter", "Delimiter for message passing"),
];

/// `Arg.usage_string options usage_msg`
fn usage_of(usage_msg: &str) -> String {
    let mut s = format!("{usage_msg}\n");
    for (k, d) in USAGE_OPTIONS {
        s.push_str(&format!("  {k} {d}\n"));
    }
    s.push_str("  -help  Display this list of options\n  --help  Display this list of options\n");
    s
}

use kasim::agent::unescaped;

fn arg_error(usage_msg: &str, prog: &str, msg: &str) -> i32 {
    write_all(2, format!("{prog}: {msg}.\n{}", usage_of(usage_msg)).as_bytes());
    2
}

/// `Arg.parse` of the agent's options: the delimiter, or the exit code
pub fn parse_args(usage_msg: &str, argv: &[std::ffi::OsString]) -> Result<u8, i32> {
    use std::os::unix::ffi::OsStrExt;
    let prog = argv.first().map_or_else(String::new, |s| String::from_utf8_lossy(s.as_bytes()).into_owned());
    let mut delimiter = 0x1eu8;
    let mut i = 1;
    while i < argv.len() {
        let a = argv[i].as_bytes();
        i += 1;
        if a.first() != Some(&b'-') {
            return Err(arg_error(usage_msg, &prog, &format!("Don't know what to do of {}", String::from_utf8_lossy(a))));
        }
        let (key, follow): (&[u8], Option<&[u8]>) = match a.iter().position(|&c| c == b'=') {
            Some(p) => (&a[..p], Some(&a[p + 1..])),
            None => (a, None),
        };
        let key_s = String::from_utf8_lossy(key).into_owned();
        let takes_arg = key == b"--delimiter";
        let help = follow.is_none() && matches!(key, b"-help" | b"--help");
        let known = help || takes_arg || matches!(key, b"--version" | b"--debug" | b"--backtrace" | b"--gluttony");
        if !known {
            return Err(arg_error(usage_msg, &prog, &format!("unknown option '{}'", String::from_utf8_lossy(a))));
        }
        if !takes_arg && follow.is_some() {
            return Err(arg_error(
                usage_msg,
                &prog,
                &format!(
                    "wrong argument '{}'; option '{}' expects no argument",
                    String::from_utf8_lossy(follow.unwrap_or_default()),
                    String::from_utf8_lossy(a)
                ),
            ));
        }
        if help {
            write_all(1, usage_of(usage_msg).as_bytes());
            return Err(0);
        }
        let value: Option<Vec<u8>> = if takes_arg {
            match follow {
                Some(v) => Some(v.to_vec()),
                None => {
                    if i < argv.len() {
                        i += 1;
                        Some(argv[i - 1].as_bytes().to_vec())
                    } else {
                        return Err(arg_error(usage_msg, &prog, &format!("option '{key_s}' needs an argument")));
                    }
                }
            }
        } else {
            None
        };
        match key {
            b"--version" => {
                write_all(1, format!("Kappa Simulator: {}\n", kasim::args::VERSION).as_bytes());
                return Err(0);
            }
            b"--delimiter" => {
                let v = value.unwrap_or_default();
                let vs = String::from_utf8_lossy(&v).into_owned();
                match unescaped(&v) {
                    None => return Err(arg_error(usage_msg, &prog, &format!("failed to parse delimeter '{vs}'"))),
                    Some(d) if d.len() == 1 => delimiter = d[0],
                    Some(d) => {
                        return Err(arg_error(
                            usage_msg,
                            &prog,
                            &format!("delimeter has multiple characters '{}'", String::from_utf8_lossy(&d)),
                        ))
                    }
                }
            }
            _ => {}
        }
    }
    Ok(delimiter)
}

/// `Lwt_io.stdout`: a 4096-byte buffer written to the file descriptor when
/// full and when the agent waits for input (as in the Rust `KaSaAgent`)
#[derive(Default)]
pub struct LwtStdout(Vec<u8>);

impl LwtStdout {
    pub fn print(&mut self, s: &[u8]) {
        self.0.extend_from_slice(s);
        let n = self.0.len() / 4096 * 4096;
        if n > 0 {
            for chunk in self.0[..n].chunks(4096) {
                write_all(1, chunk);
            }
            self.0.drain(..n);
        }
    }

    pub fn flush(&mut self) {
        let b = std::mem::take(&mut self.0);
        write_all(1, &b);
    }
}

/// Die as OCaml does on a segmentation fault (`SIGSEGV`, no output flushed)
pub fn segfault() -> ! {
    // SAFETY: restoring the default action of SIGSEGV (Rust installs a
    // handler for its stack guard) and raising it
    unsafe {
        libc::signal(libc::SIGSEGV, libc::SIG_DFL);
        libc::raise(libc::SIGSEGV);
    }
    std::process::abort()
}

/// Never return, as an OCaml computation that does not terminate
pub fn hang() -> ! {
    loop {
        std::thread::sleep(std::time::Duration::from_secs(3600));
    }
}

/// OCaml leaves `SIGPIPE` at its default action (Rust ignores it)
pub fn default_sigpipe() {
    // SAFETY: setting a signal disposition
    unsafe {
        libc::signal(libc::SIGPIPE, libc::SIG_DFL);
    }
}
