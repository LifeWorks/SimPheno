//! OCaml's process-wide `Format.std_formatter` / `Format.err_formatter`
//! (and the `stdout`/`stderr` channels under them).
//!
//! Both formatters are long-lived: their state (column, open boxes, queue)
//! carries over between calls exactly as in OCaml, e.g. after `@?` the
//! formatter believes it is back at column 0. Every byte a formatter emits is
//! written to the file descriptor right away; OCaml buffers it in the channel
//! until a flush, which only matters when another writer shares the same
//! descriptor, and KaSim flushes before any such writer runs (child processes
//! inherit the descriptors only after `Outputs.close`).
//!
//! Thread-local: KaSim runs on one (big-stack) thread.
//!
//! [`set_channel_buffering`]`(true)` (KaStor, Phase 7) switches to an exact
//! model of the OCaml channels instead: bytes stay in a 64 KiB channel
//! buffer (`IO_BUFFER_SIZE`, `caml_putblock`: a write that does not fit
//! fills the buffer, which is then written out whole) until the channel
//! is flushed -- by the formatter (`@.`, `@?`, `pp_print_flush`,
//! `pp_print_newline`, at the position of the flush within the output),
//! by [`flush_out`]/[`flush_err`], or at exit ([`at_exit`], which the
//! program must call where OCaml runs `at_exit`/`do_at_exit`).

use crate::format::Formatter;
use crate::ostr::OBytes;
use std::cell::RefCell;
use std::io::Write;

/// Recorded writes: `(is_stderr, bytes)`
pub type Writes = Vec<(bool, Vec<u8>)>;

thread_local! {
    static OUT: RefCell<Formatter> = RefCell::new(Formatter::new());
    static ERR: RefCell<Formatter> = RefCell::new(Formatter::new());
    static CAPTURE: RefCell<Option<(Vec<u8>, Vec<u8>)>> = const { RefCell::new(None) };
    static SEQ: RefCell<Option<Writes>> = const { RefCell::new(None) };
    static BUFFERED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// the `stdout` / `stderr` channel buffers (buffered mode)
    static CHAN: RefCell<(Vec<u8>, Vec<u8>)> = const { RefCell::new((Vec::new(), Vec::new())) };
}

/// OCaml's `IO_BUFFER_SIZE`
const IO_BUFFER_SIZE: usize = 65536;

/// Model OCaml's channel buffering of `stdout`/`stderr` (see the module
/// doc). Off by default (KaSim writes every byte at once).
pub fn set_channel_buffering(on: bool) {
    if !on {
        flush_out();
        flush_err();
    }
    BUFFERED.with(|b| b.set(on));
}

fn buffered() -> bool {
    BUFFERED.with(|b| b.get())
}

/// `caml_putblock` loop on the `stdout`/`stderr` channel buffer
fn put(err: bool, mut b: &[u8]) {
    loop {
        let full = CHAN.with(|c| {
            let mut c = c.borrow_mut();
            let buf = if err { &mut c.1 } else { &mut c.0 };
            let free = IO_BUFFER_SIZE - buf.len();
            if b.len() < free {
                buf.extend_from_slice(b);
                b = &[];
                None
            } else {
                buf.extend_from_slice(&b[..free]);
                b = &b[free..];
                Some(std::mem::take(buf))
            }
        });
        match full {
            Some(chunk) => write_fd(err, &chunk),
            None => return,
        }
    }
}

/// `flush stdout`
pub fn flush_out() {
    let b = CHAN.with(|c| std::mem::take(&mut c.borrow_mut().0));
    write_fd(false, &b);
}

/// `flush stderr`
pub fn flush_err() {
    let b = CHAN.with(|c| std::mem::take(&mut c.borrow_mut().1));
    write_fd(true, &b);
}

/// What OCaml runs at exit for the standard streams: `Format`'s
/// `flush_standard_formatters` (`pp_print_flush` on `std_formatter`, then
/// on `err_formatter`), then `flush_all` (here: `stdout`, `stderr`; file
/// channels are the caller's business).
pub fn at_exit() {
    with_out(|f| f.print_flush());
    with_err(|f| f.print_flush());
    flush_out();
    flush_err();
}

fn emit(err: bool, b: &[u8]) {
    if buffered() {
        put(err, b);
    } else {
        write_fd(err, b);
    }
}

/// Bytes of a formatter, flushing the channel at the formatter's flush
/// mark in buffered mode
fn emit_fmt(err: bool, b: &[u8], mark: Option<usize>) {
    match mark {
        Some(m) if buffered() => {
            put(err, &b[..m]);
            if err {
                flush_err();
            } else {
                flush_out();
            }
            put(err, &b[m..]);
        }
        _ => emit(err, b),
    }
}

fn write_fd(err: bool, b: &[u8]) {
    if b.is_empty() {
        return;
    }
    SEQ.with(|q| {
        if let Some(q) = q.borrow_mut().as_mut() {
            q.push((err, b.to_vec()));
        }
    });
    let captured = CAPTURE.with(|c| {
        if let Some((o, e)) = c.borrow_mut().as_mut() {
            if err { e } else { o }.extend_from_slice(b);
            true
        } else {
            false
        }
    });
    if captured {
        return;
    }
    // nothing sensible to do if the standard streams are gone (OCaml would
    // raise Sys_error at exit): ignore
    if err {
        let mut e = std::io::stderr().lock();
        let _ = e.write_all(b);
        let _ = e.flush();
    } else {
        let mut o = std::io::stdout().lock();
        let _ = o.write_all(b);
        let _ = o.flush();
    }
}

/// Run `f` on `Format.std_formatter`.
pub fn with_out<R>(f: impl FnOnce(&mut Formatter) -> R) -> R {
    let (r, b) = OUT.with(|fm| {
        let mut fm = fm.borrow_mut();
        let r = f(&mut fm);
        (r, fm.take_buffer_and_flush_mark())
    });
    emit_fmt(false, &b.0, b.1);
    r
}

/// Run `f` on `Format.err_formatter`.
pub fn with_err<R>(f: impl FnOnce(&mut Formatter) -> R) -> R {
    let (r, b) = ERR.with(|fm| {
        let mut fm = fm.borrow_mut();
        let r = f(&mut fm);
        (r, fm.take_buffer_and_flush_mark())
    });
    emit_fmt(true, &b.0, b.1);
    r
}

/// `print_string` (to the `stdout` channel; not flushed in buffered mode).
pub fn print_out(b: impl OBytes) {
    emit(false, &b.obytes());
}

/// `prerr_string` (straight to the `stderr` channel).
pub fn print_err(b: impl OBytes) {
    emit(true, &b.obytes());
}

/// Tests: collect what would go to stdout/stderr instead of writing it.
/// Returns what was captured by the previous capture, if any.
pub fn capture(on: bool) -> Option<(Vec<u8>, Vec<u8>)> {
    CAPTURE.with(|c| std::mem::replace(&mut *c.borrow_mut(), if on { Some((Vec::new(), Vec::new())) } else { None }))
}

/// Tests: also record every write to the file descriptors, in order, as
/// `(is_stderr, bytes)` (shows when the channels are flushed). Returns the
/// previous record, if any.
pub fn capture_writes(on: bool) -> Option<Writes> {
    SEQ.with(|q| std::mem::replace(&mut *q.borrow_mut(), if on { Some(Vec::new()) } else { None }))
}

/// Reset both formatters to a fresh state (tests running several KaSim
/// invocations on one thread).
pub fn reset() {
    OUT.with(|f| *f.borrow_mut() = Formatter::new());
    ERR.with(|f| *f.borrow_mut() = Formatter::new());
    CHAN.with(|c| *c.borrow_mut() = (Vec::new(), Vec::new()));
}
