//! A minimal `Outputs` (core/cli/outputs.ml) for Phase 4b: Kappa-syntax
//! snapshots are written (named as `Kappa_files.with_snapshot` does, so a
//! later run can read them with `-mixture`), `$PRINT`s without a file go
//! to stdout, warnings to stderr. Plots, flux maps, species, `.dot`/`.json`
//! snapshots, `inputs.ka` and traces are Phase 5.

use kappa_sim::data::{print_snapshot, Data, Snapshot};
use ocaml_compat::format::Formatter;
use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};

/// `Kappa_files` state
pub struct Files {
    pub output_dir: String,
    /// `overwrite_permission` (set in batch mode)
    pub overwrite: bool,
}

impl Files {
    /// `Kappa_files.path f`
    pub fn path(&self, f: &str) -> PathBuf {
        if is_implicit(f) {
            Path::new(&self.output_dir).join(f)
        } else {
            PathBuf::from(f)
        }
    }

    /// `Kappa_files.open_out_fresh name [] facultative ext` + write
    fn write_fresh(&self, name: &str, facultative: &str, ext: &str, content: &[u8]) -> std::io::Result<()> {
        let name = self.path(name).to_string_lossy().into_owned();
        if let Some(d) = Path::new(&name).parent() {
            if !d.as_os_str().is_empty() {
                std::fs::create_dir_all(d)?;
            }
        }
        let base = chop_suffix_or_extension(&name, ext);
        let open = |p: &str, overwrite: bool| {
            let mut o = OpenOptions::new();
            o.write(true);
            if overwrite {
                o.create(true).truncate(true);
            } else {
                o.create_new(true);
            }
            o.open(p)
        };
        let mut f = match open(&format!("{base}{ext}"), self.overwrite) {
            Ok(f) => f,
            Err(_) => {
                let base2 = if facultative.is_empty() { base.clone() } else { format!("{base}_{facultative}") };
                match open(&format!("{base2}{ext}"), self.overwrite) {
                    Ok(f) => f,
                    Err(_) => {
                        let mut v = 0;
                        loop {
                            match open(&format!("{base2}~{v}{ext}"), false) {
                                Ok(f) => break f,
                                Err(e) if v > 100_000 => return Err(e),
                                Err(_) => v += 1,
                            }
                        }
                    }
                }
            }
        };
        f.write_all(content)
    }

    /// `Outputs.snapshot file s` (Kappa format only so far)
    pub fn snapshot(&self, file: &str, s: &Snapshot) {
        if file.ends_with(".dot") || file.ends_with(".json") {
            return; // Phase 5
        }
        let mut f = Formatter::new();
        print_snapshot(&mut f, s);
        f.print_flush();
        if let Err(e) = self.write_fresh(file, &s.event.to_string(), ".ka", &f.take_buffer()) {
            eprintln!("Error while writing snapshot {file}: {e}");
        }
    }

    /// `Outputs.go`
    pub fn go(&self, d: Data) {
        match d {
            Data::Snapshot(f, s) => self.snapshot(&f, &s),
            Data::Print(None, text) => println!("{text}"),
            Data::Log(s) => println!("{s}"),
            Data::Warning(_, msg) => eprintln!("Warning: {msg}"),
            Data::Print(Some(_), _) | Data::Plot(_) | Data::Species(..) | Data::Din(_) => {}
        }
    }
}

/// `Filename.is_implicit`
pub fn is_implicit(f: &str) -> bool {
    !(f.starts_with('/') || f.starts_with("./") || f.starts_with("../") || f == "." || f == "..")
}

/// `Tools.chop_suffix_or_extension name ext`
fn chop_suffix_or_extension(name: &str, ext: &str) -> String {
    if let Some(b) = name.strip_suffix(ext) {
        return b.to_string();
    }
    // Filename.remove_extension: drop from the last '.' of the base name
    let base_start = name.rfind('/').map_or(0, |i| i + 1);
    match name[base_start..].rfind('.') {
        Some(i) if i > 0 => name[..base_start + i].to_string(),
        _ => name.to_string(),
    }
}
