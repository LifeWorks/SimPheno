//! The `KAPPA_LOCKSTEP` trace writer: port of the writer half of
//! `core/dataStructures/lockstep.ml` (the hashing primitives are in
//! `ocaml_compat::lockstep`). Schema: docs/rust-rewrite/LOCKSTEP.md.
//!
//! As in OCaml, the state is global (one simulation per process): the
//! runner calls [`init`] first thing (OCaml opens the file and writes the
//! header when the module is initialised, i.e. at program start, before
//! the command line is parsed), the main loop calls
//! [`begin_iteration`]/[`end_iteration`], and the rule interpreter records
//! the pick and the outcome.

use ocaml_compat::printf::format_g;
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::sync::{Mutex, MutexGuard};

#[derive(Debug, Clone)]
struct Pending {
    ev0: i64,
    t0: f64,
    activity: f64,
    rd: f64,
    dt: f64,
    pick: Option<(usize, bool, Option<Vec<usize>>)>,
    outcome: &'static str,
}

struct Writer {
    out: Option<File>,
    every: i64,
    iteration: i64,
    p: Pending,
}

static W: Mutex<Writer> = Mutex::new(Writer {
    out: None,
    every: 1,
    iteration: 0,
    p: Pending { ev0: 0, t0: 0., activity: 0., rd: 0., dt: 0., pick: None, outcome: "none" },
});

fn w() -> MutexGuard<'static, Writer> {
    W.lock().unwrap_or_else(|e| e.into_inner())
}

/// OCaml `%S` (String.escaped between double quotes).
pub fn ocaml_quote(s: &[u8]) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for &c in s {
        match c {
            b'"' => o.push_str("\\\""),
            b'\\' => o.push_str("\\\\"),
            b'\n' => o.push_str("\\n"),
            b'\t' => o.push_str("\\t"),
            b'\r' => o.push_str("\\r"),
            8 => o.push_str("\\b"),
            32..=126 => o.push(c as char),
            _ => o.push_str(&format!("\\{c:03}")),
        }
    }
    o.push('"');
    o
}

/// `strerror` of an I/O error (the text of OCaml's `Sys_error`)
fn strerror(e: &std::io::Error) -> Vec<u8> {
    match e.raw_os_error() {
        Some(code) => {
            // SAFETY: strerror returns a pointer to a NUL-terminated string
            // (read at once, single-threaded at program start)
            let p = unsafe { libc::strerror(code) };
            if p.is_null() {
                e.to_string().into_bytes()
            } else {
                // SAFETY: non-null C string from strerror
                unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes().to_vec()
            }
        }
        None => e.to_string().into_bytes(),
    }
}

/// Open the trace named by `KAPPA_LOCKSTEP` (append mode) and write the
/// header line. `args` is argv without the program path.
/// `Err` reproduces OCaml's `Failure` on a bad `KAPPA_LOCKSTEP_EVERY`.
pub fn init(args: &[Vec<u8>]) -> Result<(), String> {
    let path = match std::env::var_os("KAPPA_LOCKSTEP") {
        None => return Ok(()),
        Some(p) if p.is_empty() => return Ok(()),
        Some(p) => p,
    };
    let mut f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .map_err(|e| {
            let mut m = path.as_os_str().as_encoded_bytes().to_vec();
            m.extend_from_slice(b": ");
            m.extend_from_slice(&strerror(&e));
            format!("Sys_error({})", ocaml_quote(&m))
        })?;
    let header = format!(
        "{{\"start\":[{}]}}\n",
        args.iter().map(|a| ocaml_quote(a)).collect::<Vec<_>>().join(",")
    );
    f.write_all(header.as_bytes()).map_err(|e| e.to_string())?;
    let every = match std::env::var("KAPPA_LOCKSTEP_EVERY") {
        Err(_) => 1,
        Ok(s) if s.is_empty() => 1,
        Ok(s) => match ocaml_compat::parse::int_of_string(&s) {
            Ok(n) if n >= 1 => n,
            _ => return Err("Failure(\"KAPPA_LOCKSTEP_EVERY must be a positive integer\")".into()),
        },
    };
    {
        let mut w = w();
        w.out = Some(f);
        w.every = every;
    }
    Ok(())
}

/// `Lockstep.enabled`
pub fn enabled() -> bool {
    w().out.is_some()
}

/// `Lockstep.full_hash_due ()`
pub fn full_hash_due() -> bool {
    {
        let w = w();
        w.out.is_some() && w.iteration % w.every == 0
    }
}

/// `Lockstep.next_iteration ()`
pub fn next_iteration() {
    w().iteration += 1
}

/// `Lockstep.begin_iteration`
pub fn begin_iteration(event: i64, time: f64, activity: f64, rd: f64, dt: f64) {
    {
        let mut w = w();
        if w.out.is_some() {
            w.p = Pending { ev0: event, t0: time, activity, rd, dt, pick: None, outcome: "none" };
        }
    }
}

/// `Lockstep.set_pick` (`roots` in connected-component order)
pub fn set_pick(rule: usize, unary: bool, roots: Option<Vec<usize>>) {
    {
        let mut w = w();
        if w.out.is_some() {
            w.p.pick = Some((rule, unary, roots));
        }
    }
}

/// `Lockstep.set_outcome`
pub fn set_outcome(s: &'static str) {
    {
        let mut w = w();
        if w.out.is_some() {
            w.p.outcome = s;
        }
    }
}

fn jfloat(f: f64) -> String {
    format!("[\"{:016x}\",\"{}\"]", f.to_bits(), format_g(f, 17, false))
}

/// `Lockstep.end_iteration`
pub fn end_iteration(event: i64, time: f64, null_events: i64, rng: &str, graph: &str, activities: &str) {
    {
        let mut w = w();
        let p = w.p.clone();
        let Some(out) = w.out.as_mut() else { return };
        let pick = match &p.pick {
            None => "null".to_string(),
            Some((rule, unary, roots)) => format!(
                "{{\"rule\":{rule},\"unary\":{unary},\"roots\":{}}}",
                match roots {
                    None => "null".to_string(),
                    Some(l) => format!("[{}]", l.iter().map(|x| x.to_string()).collect::<Vec<_>>().join(",")),
                }
            ),
        };
        let line = format!(
            "{{\"ev0\":{},\"t0\":{},\"activity\":{},\"rd\":{},\"dt\":{},\"pick\":{},\"outcome\":\"{}\",\"ev\":{},\"t\":{},\"null_events\":{},\"rng\":\"{}\",\"graph\":\"{}\",\"activities\":\"{}\"}}\n",
            p.ev0,
            jfloat(p.t0),
            jfloat(p.activity),
            jfloat(p.rd),
            jfloat(p.dt),
            pick,
            p.outcome,
            event,
            jfloat(time),
            null_events,
            rng,
            graph,
            activities
        );
        // OCaml flushes after every line; a write error is ignored here
        // (OCaml would raise Sys_error at the flush)
        let _ = out.write_all(line.as_bytes());
    }
}

/// `Lwt_unix`'s module initialiser (`lwt_unix_init_notification`) opens its
/// notification channel, which stays open for the whole run: an eventfd on
/// Linux, a pipe (two descriptors) where there is no eventfd (macOS). The
/// OCaml tools that link `Lwt_unix` (KaSim, KaStor) have that many file
/// descriptors fewer for their outputs, which decides when a run that keeps
/// files open hits the limit (UB-29). Nothing on Windows.
pub fn lwt_notification_fds() {
    // SAFETY: plain syscalls; the descriptors are deliberately never closed.
    #[cfg(target_os = "linux")]
    unsafe {
        let _ = libc::eventfd(0, libc::EFD_CLOEXEC | libc::EFD_NONBLOCK);
    }
    #[cfg(all(unix, not(target_os = "linux")))]
    unsafe {
        let mut fds = [-1 as libc::c_int; 2];
        if libc::pipe(fds.as_mut_ptr()) == 0 {
            for fd in fds {
                libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC);
            }
        }
    }
}
