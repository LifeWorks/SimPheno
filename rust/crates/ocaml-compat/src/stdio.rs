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

use crate::format::Formatter;
use crate::ostr::OBytes;
use std::cell::RefCell;
use std::io::Write;

thread_local! {
    static OUT: RefCell<Formatter> = RefCell::new(Formatter::new());
    static ERR: RefCell<Formatter> = RefCell::new(Formatter::new());
    static CAPTURE: RefCell<Option<(Vec<u8>, Vec<u8>)>> = const { RefCell::new(None) };
}

fn emit(err: bool, b: &[u8]) {
    if b.is_empty() {
        return;
    }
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
        (r, fm.take_buffer())
    });
    emit(false, &b);
    r
}

/// Run `f` on `Format.err_formatter`.
pub fn with_err<R>(f: impl FnOnce(&mut Formatter) -> R) -> R {
    let (r, b) = ERR.with(|fm| {
        let mut fm = fm.borrow_mut();
        let r = f(&mut fm);
        (r, fm.take_buffer())
    });
    emit(true, &b);
    r
}

/// `print_string` (straight to the `stdout` channel).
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

/// Reset both formatters to a fresh state (tests running several KaSim
/// invocations on one thread).
pub fn reset() {
    OUT.with(|f| *f.borrow_mut() = Formatter::new());
    ERR.with(|f| *f.borrow_mut() = Formatter::new());
}
