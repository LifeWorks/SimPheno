//! The KaStor-facing part of core/cli/kappa_files.ml (`Kappa_files`), with
//! OCaml's global state (thread-local here): the output directory
//! (`-d`), the story file name skeleton (`-o`, default `cflow.dot`), the
//! profiling file names (`profiling.html`, `compression_status.txt`) and
//! `overwrite_permission`.
//!
//! Faithfulness points:
//! * `mk_dir_r` runs under `Unix.handle_unix_error`: a failing `mkdir`
//!   prints `argv0: "mkdir" failed on "dir": strerror` and exits 2.
//! * `set_dir` prints `'d' is not a directory` on `err_formatter` (`@.`)
//!   and exits 1 when `d` exists and is not a directory.
//! * `open_out_fresh` tries `base^ext`, then `base_facultative^ext`, then
//!   `base~0^ext`, `base~1^ext`, ..., trying the next name only when the
//!   open fails on an existing file; any other `Sys_error` is raised
//!   (OCaml retried on any `Sys_error` and never ended: UB-29).
//! * `with_cflow_file`: if the printer fails, the channel is left open
//!   (flushed at exit) and the formatter's pending output is lost, as when
//!   the OCaml exception escapes.

use crate::filename::{check_suffix, chop_suffix_or_extension, concat, dirname, is_implicit};
use kappa_logging::channel::{self, error_message, Fmt, OpenFlags, OutChannel};
use kappa_logging::exn::Exn;
use std::cell::RefCell;
use std::os::unix::fs::DirBuilderExt;

#[derive(Debug, Clone)]
struct State {
    output_dir_name: String,
    marshalized_out_file: String,
    cflow_file_name: String,
    branch_and_cut_engine_profiling_name: String,
    tasks_profiling_name: String,
    flux_file_name: String,
    overwrite_permission: bool,
}

impl Default for State {
    fn default() -> Self {
        State {
            output_dir_name: String::new(),
            marshalized_out_file: String::new(),
            cflow_file_name: "cflow.dot".into(),
            branch_and_cut_engine_profiling_name: "compression_status.txt".into(),
            tasks_profiling_name: "profiling.html".into(),
            flux_file_name: String::new(),
            overwrite_permission: false,
        }
    }
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
}

/// Tests: back to the initial state
pub fn reset() {
    STATE.with(|s| *s.borrow_mut() = State::default());
}

fn argv0() -> String {
    std::env::args_os().next().map(|a| ocaml_compat::ostr::of_os(&a)).unwrap_or_default()
}

/// `Unix.handle_unix_error` printing for a failed `fun_name arg`, then `exit 2`
fn unix_error_exit(fun_name: &str, arg: &str, e: &std::io::Error) -> ! {
    let mut s = format!("{}: \"{fun_name}\" failed", argv0());
    if !arg.is_empty() {
        s.push_str(&format!(" on \"{arg}\""));
    }
    s.push_str(": ");
    s.push_str(&error_message(e));
    s.push('\n');
    ocaml_compat::stdio::print_err(s);
    ocaml_compat::stdio::flush_err();
    channel::exit(2)
}

/// `mk_dir_r d` (exits 2 on a `mkdir` error, see the module doc)
pub fn mk_dir_r(d: &str) {
    fn aux(d: &str) -> Result<(), (String, std::io::Error)> {
        if !ocaml_compat::ostr::path(d).exists() {
            aux(&dirname(d))?;
            std::fs::DirBuilder::new().mode(0o775).create(ocaml_compat::ostr::path(d)).map_err(|e| (d.to_string(), e))?;
        }
        Ok(())
    }
    if let Err((d, e)) = aux(d) {
        unix_error_exit("mkdir", &d, &e)
    }
}

/// `path f`
pub fn path(f: &str) -> String {
    if is_implicit(f) {
        STATE.with(|s| concat(&s.borrow().output_dir_name, f))
    } else {
        f.to_string()
    }
}

/// `Kappa_files.open_out f` (directory of the file created first)
pub fn open_out(f: &str) -> Result<OutChannel, Exn> {
    let x = path(f);
    mk_dir_r(&dirname(&x));
    OutChannel::open_out(&x)
}

/// `open_out_gen flags 0o666 name`, `Ok(None)` when it fails on an
/// existing file (the caller tries the next name); any other error is
/// raised (OCaml retried forever on any `Sys_error`: UB-29)
fn open_fresh_gen(flags: OpenFlags, name: &str) -> Result<Option<OutChannel>, Exn> {
    match OutChannel::open_out_gen(flags, 0o666, name) {
        Ok(c) => Ok(Some(c)),
        Err(_) if ocaml_compat::ostr::path(name).exists() => Ok(None),
        Err(e) => Err(e),
    }
}

fn aux_open_out_fresh(base: &str, ext: &str) -> Result<OutChannel, Exn> {
    let flags = OpenFlags { creat: true, excl: true, ..Default::default() };
    let mut v: i64 = 0;
    loop {
        if let Some(c) = open_fresh_gen(flags, &format!("{base}~{v}{ext}"))? {
            return Ok(c);
        }
        v = ocaml_compat::int63::add(v, 1);
    }
}

/// `open_out_fresh name concat_list facultative ext`
pub fn open_out_fresh(name: &str, concat_list: &[String], facultative: &str, ext: &str) -> Result<OutChannel, Exn> {
    let name = path(name);
    mk_dir_r(&dirname(&name));
    let mut base = chop_suffix_or_extension(&name, ext);
    for c in concat_list {
        base.push('_');
        base.push_str(c);
    }
    let over = STATE.with(|s| s.borrow().overwrite_permission);
    let flags = OpenFlags { creat: true, trunc: over, excl: !over, ..Default::default() };
    if let Some(c) = open_fresh_gen(flags, &format!("{base}{ext}"))? {
        return Ok(c);
    }
    let base2 = if facultative.is_empty() { base } else { format!("{base}_{facultative}") };
    if let Some(c) = open_fresh_gen(flags, &format!("{base2}{ext}"))? {
        return Ok(c);
    }
    aux_open_out_fresh(&base2, ext)
}

/// `set_dir s` (the `-d` option): exits 1 if `s` is not a directory,
/// creates it if it does not exist
pub fn set_dir(s: &str) {
    match std::fs::metadata(ocaml_compat::ostr::path(s)) {
        Ok(m) => {
            if !m.is_dir() {
                Fmt::Err.printf("'%s' is not a directory@.", &mut [ocaml_compat::format::Arg::s(s)]);
                channel::exit(1)
            }
        }
        Err(_) => mk_dir_r(s),
    }
    STATE.with(|st| st.borrow_mut().output_dir_name = s.to_string());
}

/// `get_dir ()`
pub fn get_dir() -> String {
    STATE.with(|s| s.borrow().output_dir_name.clone())
}

/// `set_cflow s` (the `-o` option)
pub fn set_cflow(s: &str) {
    STATE.with(|st| st.borrow_mut().cflow_file_name = s.to_string());
}

/// `!cflowFileName`
pub fn get_cflow() -> String {
    STATE.with(|s| s.borrow().cflow_file_name.clone())
}

/// `overwrite_permission := b`
pub fn set_overwrite_permission(b: bool) {
    STATE.with(|st| st.borrow_mut().overwrite_permission = b);
}

/// `set_marshalized f`
pub fn set_marshalized(f: &str) {
    STATE.with(|st| st.borrow_mut().marshalized_out_file = f.to_string());
}

/// `set name ext_opt` on `fluxFileName`
pub fn set_flux_file_name(name: &str) {
    STATE.with(|st| st.borrow_mut().flux_file_name = name.to_string());
}

/// `wrap_formatter f desc`: a new formatter on the channel, flushed after `f`
pub fn wrap_formatter<E>(f: impl FnOnce(&Fmt) -> Result<(), E>, desc: &OutChannel) -> Result<(), E> {
    let fr = Fmt::of_channel(desc);
    f(&fr)?;
    fr.print_flush();
    Ok(())
}

/// `with_cflow_file l e f`: open a fresh story file (`!cflowFileName`
/// with `_l1_l2...` appended, extension `e`), print with `f` on a new
/// formatter, flush, close. On an error of `f` the channel stays open;
/// the `Sys_error` of the open is raised (UB-29).
pub fn with_cflow_file<E: From<Exn>>(l: &[String], e: &str, f: impl FnOnce(&Fmt) -> Result<(), E>) -> Result<(), E> {
    let name = get_cflow();
    let desc = open_out_fresh(&name, l, "", e)?;
    wrap_formatter(f, &desc)?;
    desc.close_out();
    Ok(())
}

/// `open_tasks_profiling ()` (`profiling.html` in the output directory)
pub fn open_tasks_profiling() -> Result<OutChannel, Exn> {
    let n = STATE.with(|s| s.borrow().tasks_profiling_name.clone());
    open_out(&n)
}

/// `open_branch_and_cut_engine_profiling ()` (`compression_status.txt`)
pub fn open_branch_and_cut_engine_profiling() -> Result<OutChannel, Exn> {
    let n = STATE.with(|s| s.borrow().branch_and_cut_engine_profiling_name.clone());
    open_out(&n)
}

/// `set name (Some ext)` semantics on a file name (`Kappa_files.set`)
pub fn with_extension(name: &str, ext: Option<&str>) -> String {
    if name.is_empty() {
        return String::new();
    }
    match ext {
        None => name.to_string(),
        Some(ext) => {
            if check_suffix(name, ext) {
                name.to_string()
            } else {
                format!("{name}.{ext}")
            }
        }
    }
}
