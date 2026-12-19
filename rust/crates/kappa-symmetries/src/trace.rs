//! The trace printers of patterns_extra.ml (`trace_print`,
//! `safe_print_str`), on a port of OCaml's global `Format.str_formatter`.

use kappa_ds::error::KResult;
use kappa_logging::loggers::formatter_of_logger;
use kappa_params::remanent_parameters::{get_logger, get_trace};
use kappa_params::remanent_parameters_sig::Parameters;
use ocaml_compat::format::{Arg, Formatter};
use std::cell::RefCell;

thread_local! {
    /// `Format.str_formatter` (what an exception leaves in it stays there
    /// until the next `flush_str_formatter`)
    static STR_FORMATTER: RefCell<Formatter> = RefCell::new(Formatter::new());
}

/// `print Format.str_formatter`
pub fn with_str_formatter<R>(f: impl FnOnce(&mut Formatter) -> R) -> R {
    STR_FORMATTER.with(|s| f(&mut s.borrow_mut()))
}

/// `Format.flush_str_formatter ()`
pub fn flush_str_formatter() -> Vec<u8> {
    STR_FORMATTER.with(|s| {
        let mut s = s.borrow_mut();
        s.print_flush();
        s.take_buffer()
    })
}

/// `do_trace parameters`
pub fn do_trace(parameters: Option<&Parameters>) -> bool {
    parameters.is_some_and(get_trace)
}

/// `trace_print ?parameters x` (without parameters, OCaml prints on
/// stderr only when `local_trace`, which is false)
pub fn trace_print(parameters: Option<&Parameters>, x: &[u8]) {
    let Some(p) = parameters else { return };
    if get_trace(p) {
        if let Some(fmt) = formatter_of_logger(get_logger(p)) {
            fmt.with(|f| {
                let _ = f.printf("%s\n", &mut [Arg::s(x)]);
            });
        }
    }
}

/// `__POS__` of a call site
pub type Pos = (&'static str, i64, i64, i64);

/// `safe_print_str pos ?parameters print print2`
pub fn safe_print_str(
    pos: Pos,
    parameters: Option<&Parameters>,
    print: &mut dyn FnMut(&mut Formatter) -> KResult<()>,
    print2: &mut dyn FnMut(&mut Formatter) -> KResult<()>,
) -> KResult<()> {
    if !do_trace(parameters) {
        return Ok(());
    }
    match with_str_formatter(|f| print(f)) {
        Ok(()) => {
            let s = flush_str_formatter();
            trace_print(parameters, &s);
        }
        Err(_) => {
            let (i, j, k, l) = pos;
            with_str_formatter(|f| {
                let _ = f.printf(
                    "An error has been encountered (%s,%i,%i,%i)\n Dumping while ignoring the signature\n",
                    &mut [Arg::s(i), Arg::I(j), Arg::I(k), Arg::I(l)],
                );
            });
            let s = flush_str_formatter();
            trace_print(parameters, &s);
            // an exception of print2 escapes
            with_str_formatter(|f| print2(f))?;
            let s = flush_str_formatter();
            trace_print(parameters, &s);
        }
    }
    Ok(())
}

/// `__POS__` in core/symmetries/patterns_extra.ml at `line`, column `col`
pub const fn pos_pe(line: i64, col: i64) -> Pos {
    ("core/symmetries/patterns_extra.ml", line, col, col + 7)
}
