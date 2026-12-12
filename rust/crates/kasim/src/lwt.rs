//! The two channels KaSim's toplevel uses besides `Format`'s: Lwt's
//! buffered `Lwt_io.stdout`/`Lwt_io.stdin`, and OCaml's `Stdlib.stdin`
//! (read by `Tools.read_input`), plus `SIGINT` (`Sys.catch_break` and the
//! handler of `interactive_loop`).
//!
//! What `Lwt_io` does (Lwt 5.7), as far as the bytes KaSim writes are
//! concerned:
//! * `Lwt_io.print`/`printf`/`printl` append to a 4096-byte buffer. A full
//!   buffer is written out at once.
//! * The buffer is otherwise written by the "auto-flusher", which runs when
//!   `Lwt_main.run` gets control back, i.e. when the program waits: in
//!   KaSim, only when `Lwt_io.stdin` must be refilled (`read(0, 4096)` is a
//!   job of the thread pool), or when KaStor runs.
//! * At exit (`Lwt_main.at_exit flush_all`).
//!
//! The auto-flusher's write is itself a job of the thread pool, racing
//! with what the main thread prints through `Format` (a plain `write`)
//! once the stdin read is back: OCaml's stdout order is timing-dependent
//! (e.g. whether the prompts land before or after the final progress bar
//! varies between two OCaml runs of the same session). We write the
//! buffer out at each refill, before anything printed afterwards, which
//! is what OCaml does in most runs we observed (docs/rust-rewrite/AGENT.md).
//!
//! `Tools.read_input` reads through `Stream.of_channel stdin`: the
//! `Stdlib.stdin` channel reads `read(0, 65536)` and hands out up to 4096
//! bytes to each stream, which is dropped after one line. So what follows
//! the answer in that chunk is lost, and `Lwt_io.stdin` sees only what
//! comes after the 65536 bytes (a file under 64 KiB: nothing).


/// `Sys.Break` must be raised (the user pressed Ctrl-C)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Break;

use ocaml_compat::stdio::print_out;
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, Ordering};

const LWT_BUFFER: usize = 4096;

#[derive(Default)]
struct State {
    out: Vec<u8>,
    inbuf: Vec<u8>,
    inpos: usize,
    stdlib_chan: Vec<u8>,
}

thread_local! {
    static ST: RefCell<State> = RefCell::new(State::default());
}

/// `SIGINT` seen since the last check (`Sys.Break` to raise)
static BREAK: AtomicBool = AtomicBool::new(false);
/// `interactive_loop`'s handler is installed
static IN_LOOP: AtomicBool = AtomicBool::new(false);
/// `interactive_loop`'s `user_interrupted`
static USER_INTERRUPTED: AtomicBool = AtomicBool::new(false);

extern "C" fn on_sigint(_: libc::c_int) {
    if IN_LOOP.load(Ordering::SeqCst) && !USER_INTERRUPTED.load(Ordering::SeqCst) {
        USER_INTERRUPTED.store(true, Ordering::SeqCst);
    } else {
        BREAK.store(true, Ordering::SeqCst);
    }
}

/// `Sys.catch_break true`: from now on `SIGINT` becomes `Sys.Break`
/// (checked by [`take_break`] between simulation events and while waiting
/// for input).
pub fn catch_break() {
    // SAFETY: installs an async-signal-safe handler (atomic stores only);
    // no SA_RESTART, so that a blocked read returns EINTR.
    unsafe {
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = on_sigint as extern "C" fn(libc::c_int) as libc::sighandler_t;
        libc::sigemptyset(&mut sa.sa_mask);
        sa.sa_flags = 0;
        libc::sigaction(libc::SIGINT, &sa, std::ptr::null_mut());
    }
}

/// Whether `Sys.Break` must be raised now.
pub fn take_break() -> bool {
    BREAK.swap(false, Ordering::SeqCst)
}

/// `interactive_loop` installs (`true`) or restores (`false`) its handler.
pub fn set_loop_handler(on: bool) {
    USER_INTERRUPTED.store(false, Ordering::SeqCst);
    IN_LOOP.store(on, Ordering::SeqCst);
}

/// `!user_interrupted`
pub fn user_interrupted() -> bool {
    USER_INTERRUPTED.load(Ordering::SeqCst)
}

/// `Lwt_io.print s` on `Lwt_io.stdout`
pub fn print(s: &[u8]) {
    let full = ST.with(|st| {
        let mut st = st.borrow_mut();
        st.out.extend_from_slice(s);
        let mut full = Vec::new();
        while st.out.len() >= LWT_BUFFER {
            let rest = st.out.split_off(LWT_BUFFER);
            full.extend(std::mem::replace(&mut st.out, rest));
        }
        full
    });
    print_out(full.as_slice());
}

/// The auto-flusher (or `flush_all` at exit) writes `Lwt_io.stdout` out.
pub fn flush() {
    let b = ST.with(|st| std::mem::take(&mut st.borrow_mut().out));
    print_out(b.as_slice());
}

/// One `read(0, buf)`; `Err` when `Sys.Break` must be raised.
fn read_fd0(buf: &mut [u8]) -> Result<usize, Break> {
    loop {
        // SAFETY: plain read(2) into a valid buffer of the given length.
        let n = unsafe { libc::read(0, buf.as_mut_ptr().cast(), buf.len()) };
        if n >= 0 {
            return Ok(n as usize);
        }
        if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
            if take_break() {
                return Err(Break);
            }
            continue;
        }
        // as Lwt: a read error ends the input
        return Ok(0);
    }
}

/// `Lwt_io.read_char_opt Lwt_io.stdin`; `Err`: `Sys.Break`.
pub fn read_char() -> Result<Option<u8>, Break> {
    let c = ST.with(|st| {
        let mut st = st.borrow_mut();
        let p = st.inpos;
        let c = st.inbuf.get(p).copied();
        if c.is_some() {
            st.inpos += 1;
        }
        c
    });
    if c.is_some() {
        return Ok(c);
    }
    // refill: the program waits, the auto-flusher runs
    flush();
    let mut buf = vec![0u8; LWT_BUFFER];
    let n = read_fd0(&mut buf)?;
    buf.truncate(n);
    ST.with(|st| {
        let mut st = st.borrow_mut();
        st.inbuf = buf;
        st.inpos = 0;
        let c = st.inbuf.first().copied();
        if c.is_some() {
            st.inpos = 1;
        }
        Ok(c)
    })
}

/// `Tools.read_input ()`: a line through a fresh `Stream.of_channel
/// stdin`; `None`: the stream failed (`Invalid_argument`). `Err`:
/// `Sys.Break`.
pub fn read_input() -> Result<Option<Vec<u8>>, Break> {
    let mut stream: Vec<u8> = Vec::new();
    let mut spos = 0;
    let mut acc = Vec::new();
    loop {
        if spos >= stream.len() {
            // input ic buff 0 4096
            let empty = ST.with(|st| st.borrow().stdlib_chan.is_empty());
            if empty {
                let mut buf = vec![0u8; 65536];
                let n = read_fd0(&mut buf)?;
                buf.truncate(n);
                ST.with(|st| st.borrow_mut().stdlib_chan = buf);
            }
            stream = ST.with(|st| {
                let mut st = st.borrow_mut();
                let k = st.stdlib_chan.len().min(4096);
                let rest = st.stdlib_chan.split_off(k);
                std::mem::replace(&mut st.stdlib_chan, rest)
            });
            spos = 0;
            if stream.is_empty() {
                return Ok(None);
            }
        }
        let c = stream[spos];
        spos += 1;
        if c == b'\n' {
            return Ok(Some(acc));
        }
        acc.push(c);
    }
}
