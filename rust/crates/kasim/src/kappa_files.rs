//! Port of `Kappa_files` (core/cli/kappa_files.ml) and the `Filename`
//! functions it relies on (OCaml 4.14 semantics, Unix flavour).

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};

/// `Filename.is_implicit`
pub fn is_implicit(f: &str) -> bool {
    !(f.starts_with('/') || f.starts_with("./") || f.starts_with("../") || f == "." || f == "..")
}

/// `Filename.concat`
pub fn concat(dir: &str, f: &str) -> String {
    if dir.is_empty() || dir.ends_with('/') {
        format!("{dir}{f}")
    } else {
        format!("{dir}/{f}")
    }
}

/// `Filename.dirname` (`generic_dirname`)
pub fn dirname(name: &str) -> String {
    let b = name.as_bytes();
    if b.is_empty() {
        return ".".into();
    }
    let sep = |i: usize| b[i] == b'/';
    // trailing_sep
    let mut n = b.len() as isize - 1;
    while n >= 0 && sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        return name[..1].to_string();
    }
    // base
    while n >= 0 && !sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        return ".".into();
    }
    // intermediate_sep
    while n >= 0 && sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        name[..1].to_string()
    } else {
        name[..(n as usize + 1)].to_string()
    }
}

/// `Filename.basename` (`generic_basename`)
pub fn basename(name: &str) -> String {
    let b = name.as_bytes();
    if b.is_empty() {
        return ".".into();
    }
    let sep = |i: usize| b[i] == b'/';
    let mut n = b.len() as isize - 1;
    while n >= 0 && sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        return name[..1].to_string();
    }
    let p = n + 1;
    while n >= 0 && !sep(n as usize) {
        n -= 1;
    }
    name[(n + 1) as usize..p as usize].to_string()
}

/// `Filename.check_suffix`
pub fn check_suffix(name: &str, suff: &str) -> bool {
    name.ends_with(suff)
}

/// `Filename.extension_len`
fn extension_len(name: &str) -> usize {
    let b = name.as_bytes();
    let mut i = b.len() as isize - 1;
    while i >= 0 && b[i as usize] != b'/' {
        if b[i as usize] == b'.' {
            let i0 = i as usize;
            let mut j = i - 1;
            loop {
                if j < 0 || b[j as usize] == b'/' {
                    return 0;
                }
                if b[j as usize] == b'.' {
                    j -= 1;
                } else {
                    return b.len() - i0;
                }
            }
        }
        i -= 1;
    }
    0
}

/// `Filename.remove_extension`
pub fn remove_extension(name: &str) -> String {
    name[..name.len() - extension_len(name)].to_string()
}

/// `Tools.chop_suffix_or_extension`
pub fn chop_suffix_or_extension(name: &str, ext: &str) -> String {
    match name.strip_suffix(ext) {
        Some(b) => b.to_string(),
        None => remove_extension(name),
    }
}

/// `Unix.error_message` of an I/O error (`strerror`)
pub fn error_message(e: &io::Error) -> String {
    match e.raw_os_error() {
        Some(code) => {
            // SAFETY: strerror returns a pointer to a static NUL-terminated
            // string (thread-unsafe only against concurrent strerror calls;
            // KaSim is single-threaded)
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

/// `Sys_error` text of a failed `open_*` on `path` (as `caml_sys_error`)
pub fn sys_error(path: &str, e: &io::Error) -> String {
    format!("{path}: {}", error_message(e))
}

/// The ways an OCaml program dies here: an exception escaping to KaSim's
/// toplevel handler, or `Unix.handle_unix_error` exiting.
#[derive(Debug)]
pub enum FileError {
    /// `Sys_error msg`
    Sys(String),
    /// `Unix.handle_unix_error`: message already formatted, exit 2
    Unix(String),
    /// any other exception, as `Printexc.to_string` prints it
    Exn(String),
}

/// `Unix.handle_unix_error` message for `mkdir` on `arg`
fn unix_error(fun_name: &str, arg: &str, e: &io::Error) -> FileError {
    let argv0 = crate::argv0();
    FileError::Unix(format!("{argv0}: \"{fun_name}\" failed on \"{arg}\": {}\n", error_message(e)))
}

/// `Kappa_files.mk_dir_r` (with `Unix.handle_unix_error`)
pub fn mk_dir_r(d: &str) -> Result<(), FileError> {
    if ocaml_compat::ostr::path(d).exists() {
        return Ok(());
    }
    mk_dir_r(&dirname(d))?;
    std::fs::DirBuilder::new().mode(0o775).create(ocaml_compat::ostr::path(d)).map_err(|e| unix_error("mkdir", d, &e))
}

/// `Kappa_files` global state
#[derive(Debug, Clone, Default)]
pub struct KappaFiles {
    /// `outputDirName`
    pub dir: String,
    /// `marshalizedOutFile`
    pub marshalized: String,
    /// `fluxFileName`
    pub flux_file: String,
    /// `overwrite_permission`
    pub overwrite: bool,
}


fn open_gen(p: &str, truncate: bool) -> io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true).create(true).mode(0o666);
    if truncate {
        o.truncate(true);
    } else {
        o.create_new(true);
    }
    o.open(ocaml_compat::ostr::path(p))
}

impl KappaFiles {
    /// `Kappa_files.path`
    pub fn path(&self, f: &str) -> String {
        if is_implicit(f) {
            concat(&self.dir, f)
        } else {
            f.to_string()
        }
    }

    /// `Kappa_files.open_out`
    pub fn open_out(&self, f: &str) -> Result<File, FileError> {
        let x = self.path(f);
        mk_dir_r(&dirname(&x))?;
        open_gen(&x, true).map_err(|e| FileError::Sys(sys_error(&x, &e)))
    }

    /// `Kappa_files.open_out_fresh name concat_list facultative ext`
    pub fn open_out_fresh(&self, name: &str, concat_list: &[String], facultative: &str, ext: &str) -> Result<File, FileError> {
        let name = self.path(name);
        mk_dir_r(&dirname(&name))?;
        let tmp_name = chop_suffix_or_extension(&name, ext);
        let mut base = tmp_name;
        for c in concat_list {
            base.push('_');
            base.push_str(c);
        }
        // a failed open falls back on the next name only when the file
        // exists; any other error (no file descriptor left, no write
        // permission, ...) is raised (OCaml retried forever: UB-29)
        let try_open = |name: &str, truncate: bool| -> Result<Option<File>, FileError> {
            match open_gen(name, truncate) {
                Ok(f) => Ok(Some(f)),
                Err(_) if ocaml_compat::ostr::path(name).exists() => Ok(None),
                Err(e) => Err(FileError::Sys(sys_error(name, &e))),
            }
        };
        if let Some(f) = try_open(&format!("{base}{ext}"), self.overwrite)? {
            return Ok(f);
        }
        let base2 = if facultative.is_empty() { base } else { format!("{base}_{facultative}") };
        if let Some(f) = try_open(&format!("{base2}{ext}"), self.overwrite)? {
            return Ok(f);
        }
        // `aux_open_out_fresh`; `v` is an OCaml int (63 bits, wraps)
        let mut v: i64 = 0;
        loop {
            if let Some(f) = try_open(&format!("{base2}~{v}{ext}"), false)? {
                return Ok(f);
            }
            v = ocaml_compat::int63::add(v, 1);
        }
    }

    /// `Kappa_files.set name (Some "dot")` on the flux file name, then on
    /// the marshalized one (`setOutputName`)
    pub fn set_output_name(&mut self) {
        if !self.flux_file.is_empty() && !check_suffix(&self.flux_file, "dot") {
            self.flux_file = format!("{}.dot", self.flux_file);
        }
    }
}
