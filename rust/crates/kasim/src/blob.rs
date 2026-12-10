//! Simulation packages (`-make-sim` / `-load-sim`), deviation DV-1
//! (docs/rust-rewrite/DEVIATIONS.md).
//!
//! OCaml marshals the compilation result. The Rust package stores what
//! that result is a deterministic function of: the compile options and the
//! *contents* of the model files (and of the `-mixture` file) at
//! `-make-sim` time. `-load-sim` recompiles them (silently), which gives
//! the same model, initial state and hence the same trajectory.
//!
//! Format: the magic line `KaSim-rs simulation package 1\n`, then records
//! `tag (1 byte) | length (u64, little endian) | bytes`.

use kappa_ds::nbr::Nbr;
use kappa_grammar::driver::Syntax;
use kappa_terms::pattern::SharingLevel;

const MAGIC: &[u8] = b"KaSim-rs simulation package 1\n";

/// The inputs of the compilation.
#[derive(Debug, Clone, PartialEq)]
pub struct Package {
    pub syntax: Syntax,
    pub sharing: SharingLevel,
    pub rescale: Option<f64>,
    pub debug_mode: bool,
    /// `-var` overwrites, in OCaml list order
    pub var_overwrite: Vec<(String, Nbr)>,
    /// (name, contents) in compilation order
    pub files: Vec<(String, Vec<u8>)>,
    pub mixture: Option<(String, Vec<u8>)>,
}

fn rec(out: &mut Vec<u8>, tag: u8, b: &[u8]) {
    out.push(tag);
    out.extend_from_slice(&(b.len() as u64).to_le_bytes());
    out.extend_from_slice(b);
}

fn nbr_bytes(n: Nbr) -> Vec<u8> {
    match n {
        Nbr::I(i) => format!("I{i}").into_bytes(),
        Nbr::I64(i) => format!("L{i}").into_bytes(),
        Nbr::F(f) => format!("F{:016x}", f.to_bits()).into_bytes(),
    }
}

fn nbr_of(b: &[u8]) -> Result<Nbr, String> {
    let s = std::str::from_utf8(b).map_err(|e| e.to_string())?;
    let (k, v) = s.split_at(1.min(s.len()));
    match k {
        "I" => v.parse().map(Nbr::I).map_err(|e| e.to_string()),
        "L" => v.parse().map(Nbr::I64).map_err(|e| e.to_string()),
        "F" => u64::from_str_radix(v, 16).map(|x| Nbr::F(f64::from_bits(x))).map_err(|e| e.to_string()),
        _ => Err("bad number".into()),
    }
}

impl Package {
    pub fn encode(&self) -> Vec<u8> {
        let mut out = MAGIC.to_vec();
        rec(&mut out, b'S', if self.syntax == Syntax::V3 { b"3" } else { b"4" });
        rec(
            &mut out,
            b'H',
            match self.sharing {
                SharingLevel::NoSharing => b"none",
                SharingLevel::CompatiblePatterns => b"compatible",
                SharingLevel::MaxSharing => b"max",
            },
        );
        if let Some(r) = self.rescale {
            rec(&mut out, b'R', format!("{:016x}", r.to_bits()).as_bytes());
        }
        if self.debug_mode {
            rec(&mut out, b'D', b"");
        }
        for (n, v) in &self.var_overwrite {
            rec(&mut out, b'V', &ocaml_compat::ostr::to_bytes(n));
            rec(&mut out, b'W', &nbr_bytes(*v));
        }
        for (n, c) in &self.files {
            rec(&mut out, b'F', &ocaml_compat::ostr::to_bytes(n));
            rec(&mut out, b'C', c);
        }
        if let Some((n, c)) = &self.mixture {
            rec(&mut out, b'M', &ocaml_compat::ostr::to_bytes(n));
            rec(&mut out, b'N', c);
        }
        out
    }

    pub fn decode(b: &[u8]) -> Result<Package, String> {
        let mut rest = b.strip_prefix(MAGIC).ok_or("not a KaSim-rs simulation package")?;
        let mut recs: Vec<(u8, &[u8])> = Vec::new();
        while let Some((&tag, r)) = rest.split_first() {
            if r.len() < 8 {
                return Err("truncated package".into());
            }
            let (l, r) = r.split_at(8);
            let mut lb = [0u8; 8];
            lb.copy_from_slice(l);
            let len = usize::try_from(u64::from_le_bytes(lb)).map_err(|e| e.to_string())?;
            if r.len() < len {
                return Err("truncated package".into());
            }
            let (v, r) = r.split_at(len);
            recs.push((tag, v));
            rest = r;
        }
        // names are OCaml strings: stored as their bytes
        let text = |v: &[u8]| -> Result<String, String> { Ok(ocaml_compat::ostr::of_bytes(v)) };
        let mut p = Package {
            syntax: Syntax::V4,
            sharing: SharingLevel::CompatiblePatterns,
            rescale: None,
            debug_mode: false,
            var_overwrite: Vec::new(),
            files: Vec::new(),
            mixture: None,
        };
        let mut it = recs.into_iter();
        while let Some((tag, v)) = it.next() {
            match tag {
                b'S' => p.syntax = if v == b"3" { Syntax::V3 } else { Syntax::V4 },
                b'H' => {
                    p.sharing = match v {
                        b"none" => SharingLevel::NoSharing,
                        b"max" => SharingLevel::MaxSharing,
                        _ => SharingLevel::CompatiblePatterns,
                    }
                }
                b'R' => {
                    p.rescale = Some(f64::from_bits(u64::from_str_radix(&text(v)?, 16).map_err(|e| e.to_string())?))
                }
                b'D' => p.debug_mode = true,
                b'V' => {
                    let Some((b'W', w)) = it.next() else { return Err("bad variable record".into()) };
                    p.var_overwrite.push((text(v)?, nbr_of(w)?));
                }
                b'F' => {
                    let Some((b'C', c)) = it.next() else { return Err("bad file record".into()) };
                    p.files.push((text(v)?, c.to_vec()));
                }
                b'M' => {
                    let Some((b'N', c)) = it.next() else { return Err("bad mixture record".into()) };
                    p.mixture = Some((text(v)?, c.to_vec()));
                }
                _ => return Err(format!("unknown record {tag}")),
            }
        }
        Ok(p)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn round_trip() {
        let p = Package {
            syntax: Syntax::V3,
            sharing: SharingLevel::MaxSharing,
            rescale: Some(0.1),
            debug_mode: true,
            var_overwrite: vec![("a".into(), Nbr::F(0.3)), ("b".into(), Nbr::I(-2)), ("c".into(), Nbr::I64(7))],
            files: vec![("x.ka".into(), b"%agent: A()\n\xff".to_vec())],
            mixture: Some(("m.ka".into(), Vec::new())),
        };
        assert_eq!(Package::decode(&p.encode()).unwrap(), p);
    }
}
