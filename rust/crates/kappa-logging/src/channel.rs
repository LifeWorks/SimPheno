//! OCaml `out_channel`s and `Format.formatter`s as KaStor/KaSa use them.
//!
//! * [`OutChannel`]: `stdout`, `stderr` (both live in
//!   [`ocaml_compat::stdio`], which must be in channel-buffering mode, see
//!   [`init_ocaml_channels`]) or a file. File channels model OCaml's
//!   64 KiB buffer (`caml_putblock`: a write that does not fit fills the
//!   buffer, which is written out whole) and are flushed by `flush`,
//!   `close_out`, by a formatter flush (`@.`, `@?`, ...) and at exit
//!   ([`at_exit`] = OCaml's `at_exit` handlers: `Format`'s
//!   `flush_standard_formatters`, then `flush_all`, which also covers
//!   channels that are no longer referenced but were never closed).
//! * [`Fmt`]: a `Format.formatter`: `std_formatter`, `err_formatter`
//!   (process-wide, shared by every logger opened on them), a formatter
//!   made by `formatter_of_out_channel` (its own pretty-printing state,
//!   writing into the channel; several formatters may share a channel), or
//!   `formatter_of_buffer`.
//!
//! Writing to a closed channel is silently ignored (OCaml raises
//! `Sys_error "Bad file descriptor"`; no KaStor path does it).
//!
//! Single-threaded (thread-local registry), like the OCaml programs.

use crate::exn::Exn;
use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::ostr::OBytes;
use ocaml_compat::stdio;
use std::cell::RefCell;
use std::fs::File;
use std::io::Write;
use std::rc::Rc;

/// OCaml's `IO_BUFFER_SIZE`
const IO_BUFFER_SIZE: usize = 65536;

#[derive(Debug)]
enum Target {
    Stdout,
    Stderr,
    File(Option<File>),
}

#[derive(Debug)]
struct ChanInner {
    target: Target,
    buf: Vec<u8>,
    name: String,
}

/// An OCaml `out_channel` (shared by reference, like OCaml's).
#[derive(Debug, Clone)]
pub struct OutChannel(Rc<RefCell<ChanInner>>);

impl PartialEq for OutChannel {
    fn eq(&self, other: &Self) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

thread_local! {
    /// open file channels (`caml_all_opened_channels`), for `flush_all`
    static OPEN: RefCell<Vec<OutChannel>> = const { RefCell::new(Vec::new()) };
}

/// Switch [`ocaml_compat::stdio`] to OCaml's buffered `stdout`/`stderr`
/// (call once at the start of a KaStor/KaSa binary).
pub fn init_ocaml_channels() {
    stdio::set_channel_buffering(true);
}

/// `Unix.error_message` / `strerror` of an I/O error
pub fn error_message(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => {
            // SAFETY: strerror returns a pointer to a NUL-terminated string
            // (single-threaded use)
            let p = unsafe { libc::strerror(code) };
            if p.is_null() {
                e.to_string()
            } else {
                // SAFETY: non-null C string from strerror
                ocaml_compat::ostr::of_bytes(unsafe { std::ffi::CStr::from_ptr(p) }.to_bytes())
            }
        }
        None => e.to_string(),
    }
}

/// Flags of `open_out_gen` that matter here
#[derive(Debug, Clone, Copy, Default)]
pub struct OpenFlags {
    pub append: bool,
    pub creat: bool,
    pub trunc: bool,
    pub excl: bool,
}

impl OutChannel {
    /// `stdout`
    pub fn stdout() -> OutChannel {
        OutChannel(Rc::new(RefCell::new(ChanInner { target: Target::Stdout, buf: Vec::new(), name: String::new() })))
    }

    /// `stderr`
    pub fn stderr() -> OutChannel {
        OutChannel(Rc::new(RefCell::new(ChanInner { target: Target::Stderr, buf: Vec::new(), name: String::new() })))
    }

    /// `open_out_gen flags perm name`; the error is OCaml's
    /// `Sys_error "name: strerror"`.
    pub fn open_out_gen(flags: OpenFlags, perm: u32, name: &str) -> Result<OutChannel, Exn> {
        let mut o = std::fs::OpenOptions::new();
        ocaml_compat::sys::open_mode(o.write(true), perm);
        if flags.append {
            o.append(true);
        }
        if flags.creat && flags.excl {
            o.create_new(true);
        } else if flags.creat {
            o.create(true);
        }
        if flags.trunc && !flags.append {
            o.truncate(true);
        }
        match o.open(ocaml_compat::ostr::path(name)) {
            Ok(f) => {
                let c = OutChannel(Rc::new(RefCell::new(ChanInner {
                    target: Target::File(Some(f)),
                    buf: Vec::new(),
                    name: name.to_string(),
                })));
                OPEN.with(|l| l.borrow_mut().push(c.clone()));
                Ok(c)
            }
            Err(e) => Err(Exn::SysError(format!("{name}: {}", error_message(&e)))),
        }
    }

    /// `Stdlib.open_out` (`[Open_wronly; Open_creat; Open_trunc; Open_text]`, 0o666)
    pub fn open_out(name: &str) -> Result<OutChannel, Exn> {
        Self::open_out_gen(OpenFlags { creat: true, trunc: true, ..Default::default() }, 0o666, name)
    }

    /// The file name the channel was opened on ("" for stdout/stderr)
    pub fn name(&self) -> String {
        self.0.borrow().name.clone()
    }

    fn write_out(inner: &mut ChanInner, b: &[u8]) {
        if let Target::File(Some(f)) = &mut inner.target {
            // OCaml would raise Sys_error at the flush; nothing to do here
            let _ = f.write_all(b);
        }
    }

    /// `output_string` / `output_bytes` (not flushed)
    pub fn output(&self, mut b: &[u8]) {
        let mut inner = self.0.borrow_mut();
        match inner.target {
            Target::Stdout => stdio::print_out(b),
            Target::Stderr => stdio::print_err(b),
            Target::File(None) => {}
            Target::File(Some(_)) => loop {
                let free = IO_BUFFER_SIZE - inner.buf.len();
                if b.len() < free {
                    inner.buf.extend_from_slice(b);
                    return;
                }
                inner.buf.extend_from_slice(&b[..free]);
                b = &b[free..];
                let chunk = std::mem::take(&mut inner.buf);
                Self::write_out(&mut inner, &chunk);
            },
        }
    }

    /// `output_string`
    pub fn output_string(&self, s: impl OBytes) {
        self.output(&s.obytes());
    }

    /// `flush`
    pub fn flush(&self) {
        let mut inner = self.0.borrow_mut();
        match inner.target {
            Target::Stdout => stdio::flush_out(),
            Target::Stderr => stdio::flush_err(),
            Target::File(_) => {
                let chunk = std::mem::take(&mut inner.buf);
                Self::write_out(&mut inner, &chunk);
            }
        }
    }

    /// `close_out` (flushes; closing stdout/stderr only flushes here)
    pub fn close_out(&self) {
        self.flush();
        let mut inner = self.0.borrow_mut();
        if let Target::File(f) = &mut inner.target {
            *f = None;
            drop(inner);
            OPEN.with(|l| l.borrow_mut().retain(|c| c != self));
        }
    }

    /// Bytes waiting in the channel buffer (tests)
    pub fn pending(&self) -> Vec<u8> {
        self.0.borrow().buf.clone()
    }
}

/// `Stdlib.flush_all` on the file channels
pub fn flush_all() {
    let l = OPEN.with(|l| l.borrow().clone());
    for c in l.iter().rev() {
        c.flush();
    }
}

/// What OCaml runs at exit (normal end, `exit n`, and before printing
/// `Fatal error: exception ...`): `Format.flush_standard_formatters` then
/// `Stdlib.flush_all`.
pub fn at_exit() {
    stdio::at_exit();
    flush_all();
}

/// `Stdlib.exit code`: [`at_exit`], then end the process.
pub fn exit(code: i32) -> ! {
    at_exit();
    std::process::exit(code)
}

/// A formatter built by `formatter_of_out_channel`
#[derive(Debug)]
pub struct ChanFmt {
    fmt: RefCell<Formatter>,
    chan: OutChannel,
}

/// An OCaml `Format.formatter` (shared by reference).
#[derive(Debug, Clone)]
pub enum Fmt {
    /// `Format.std_formatter`
    Std,
    /// `Format.err_formatter`
    Err,
    /// `Format.formatter_of_out_channel c`
    Chan(Rc<ChanFmt>),
    /// `Format.formatter_of_buffer b` (contents: [`Fmt::contents`])
    Buffer(Rc<RefCell<Formatter>>),
}

impl Fmt {
    /// `Format.formatter_of_out_channel`
    pub fn of_channel(chan: &OutChannel) -> Fmt {
        Fmt::Chan(Rc::new(ChanFmt { fmt: RefCell::new(Formatter::new()), chan: chan.clone() }))
    }

    /// `Format.formatter_of_buffer (Buffer.create _)`
    pub fn buffer() -> Fmt {
        Fmt::Buffer(Rc::new(RefCell::new(Formatter::new())))
    }

    /// Run `f` on the formatter; what it outputs goes to the channel, which
    /// is flushed where the formatter flushed.
    pub fn with<R>(&self, f: impl FnOnce(&mut Formatter) -> R) -> R {
        match self {
            Fmt::Std => stdio::with_out(f),
            Fmt::Err => stdio::with_err(f),
            Fmt::Buffer(b) => f(&mut b.borrow_mut()),
            Fmt::Chan(c) => {
                let (r, (out, mark)) = {
                    let mut fm = c.fmt.borrow_mut();
                    let r = f(&mut fm);
                    (r, fm.take_buffer_and_flush_mark())
                };
                match mark {
                    Some(m) => {
                        c.chan.output(&out[..m]);
                        c.chan.flush();
                        c.chan.output(&out[m..]);
                    }
                    None => c.chan.output(&out),
                }
                r
            }
        }
    }

    /// `Format.fprintf fmt "..." args` (a malformed format string is a bug
    /// of the caller: debug builds assert)
    pub fn printf(&self, fmt: &str, args: &mut [Arg<'_>]) {
        let r = self.with(|f| f.printf(fmt, args));
        debug_assert!(r.is_ok(), "bad format {fmt:?}: {r:?}");
    }

    /// `Format.pp_print_string`
    pub fn print_string(&self, s: impl OBytes) {
        self.with(|f| f.print_string(s));
    }

    /// `Format.pp_print_flush`
    pub fn print_flush(&self) {
        self.with(|f| f.print_flush());
    }

    /// `Format.pp_print_newline`
    pub fn print_newline(&self) {
        self.with(|f| f.print_newline());
    }

    /// Contents of the buffer of a `formatter_of_buffer` (empty otherwise)
    pub fn contents(&self) -> Vec<u8> {
        match self {
            Fmt::Buffer(b) => b.borrow().buffer().to_vec(),
            _ => Vec::new(),
        }
    }

    /// The channel of a `formatter_of_out_channel`
    pub fn channel(&self) -> Option<OutChannel> {
        match self {
            Fmt::Chan(c) => Some(c.chan.clone()),
            _ => None,
        }
    }

    /// Same formatter (physical equality)
    pub fn ptr_eq(&self, other: &Fmt) -> bool {
        match (self, other) {
            (Fmt::Std, Fmt::Std) | (Fmt::Err, Fmt::Err) => true,
            (Fmt::Chan(a), Fmt::Chan(b)) => Rc::ptr_eq(a, b),
            (Fmt::Buffer(a), Fmt::Buffer(b)) => Rc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// `Sys.time ()`: processor time of the process (user + system,
/// `getrusage(RUSAGE_SELF)`, summed in OCaml's order).
pub fn sys_time() -> f64 {
    if let Some(t) = TIME_HOOK.with(|h| h.borrow_mut().as_mut().map(|f| f())) {
        return t;
    }
    #[cfg(unix)]
    {
        // SAFETY: getrusage writes into the zeroed struct we pass
        let mut ru: libc::rusage = unsafe { std::mem::zeroed() };
        // SAFETY: valid pointer to an rusage struct
        unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut ru) };
        let mut acc = 0.;
        acc += ru.ru_utime.tv_sec as f64 + ru.ru_utime.tv_usec as f64 / 1e6 + ru.ru_stime.tv_sec as f64 + ru.ru_stime.tv_usec as f64 / 1e6;
        acc
    }
    #[cfg(not(unix))]
    {
        ocaml_compat::sys::process_time()
    }
}

type TimeHook = Box<dyn FnMut() -> f64>;

thread_local! {
    static TIME_HOOK: RefCell<Option<TimeHook>> = const { RefCell::new(None) };
}

/// Tests only: make [`sys_time`] return values from `f` (None: the real clock).
pub fn set_time_hook(f: Option<TimeHook>) {
    TIME_HOOK.with(|h| *h.borrow_mut() = f);
}
