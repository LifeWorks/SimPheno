//! OCaml strings (byte strings) held in Rust `String`s.
//!
//! OCaml strings are sequences of bytes; a Kappa model may contain names,
//! labels, file names or `$PRINT` texts that are not valid UTF-8, and OCaml
//! KaSim keeps and prints those bytes unchanged. The port represents an OCaml
//! string as a Rust `String` with **one `char` per byte**: byte `b` is the
//! char `U+00bb` (ISO 8859-1 decoding). So
//!
//! - `s.chars().count()` is OCaml's `String.length s`;
//! - `String` ordering (`Ord`, `BTreeMap` keys) is OCaml's `compare` on
//!   strings: UTF-8 preserves code point order, and code point order is the
//!   byte order of the original string;
//! - ASCII (all of the program's own literals) is unchanged, so `format!`
//!   and string literals mix freely with names coming from the input.
//!
//! The conversions happen only where bytes enter or leave the program:
//! [`of_bytes`] for input (lexemes, the command line, files read as text,
//! formatter buffers turned back into strings) and [`OBytes`]/[`to_bytes`]
//! for output (`Format` arguments, standard streams, files, error messages,
//! paths). `Vec<u8>`/`[u8]` always hold raw bytes.

use std::borrow::Cow;
use std::ffi::{OsStr, OsString};
use std::path::PathBuf;

/// The OCaml string with bytes `b`.
pub fn of_bytes(b: &[u8]) -> String {
    b.iter().map(|&c| c as char).collect()
}

/// The bytes of the OCaml string `s`. Chars above U+00FF (never produced by
/// [`of_bytes`]) are written as UTF-8.
pub fn to_bytes(s: &str) -> Cow<'_, [u8]> {
    if s.is_ascii() {
        return Cow::Borrowed(s.as_bytes());
    }
    let mut out = Vec::with_capacity(s.len());
    for c in s.chars() {
        let u = c as u32;
        if u < 0x100 {
            out.push(u as u8);
        } else {
            let mut buf = [0u8; 4];
            out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes());
        }
    }
    Cow::Owned(out)
}

/// [`to_bytes`], owned.
pub fn into_bytes(s: String) -> Vec<u8> {
    match to_bytes(&s) {
        Cow::Borrowed(_) => s.into_bytes(),
        Cow::Owned(v) => v,
    }
}

/// The OCaml string of an OS string (command line, environment, paths).
/// On Unix these are the OS bytes; on Windows the WTF-8 bytes of the
/// UTF-16 string (UTF-8 for any valid Unicode text).
pub fn of_os(s: &OsStr) -> String {
    of_bytes(s.as_encoded_bytes())
}

/// The OS string with bytes `b` (the inverse of [`OsStr::as_encoded_bytes`]):
/// the bytes themselves on Unix; on Windows, where an OS string is UTF-16,
/// `b` decoded as UTF-8 (invalid sequences become U+FFFD).
pub fn os_string(b: Vec<u8>) -> OsString {
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStringExt;
        OsString::from_vec(b)
    }
    #[cfg(not(unix))]
    {
        OsString::from(String::from_utf8_lossy(&b).into_owned())
    }
}

/// The file system path named by the OCaml string `s`.
pub fn path(s: &str) -> PathBuf {
    PathBuf::from(os_string(to_bytes(s).into_owned()))
}

/// Something written out as OCaml bytes: a `str`/`String` is an OCaml string
/// (one char per byte, see the module doc), a `[u8]`/`Vec<u8>` raw bytes.
pub trait OBytes {
    fn obytes(&self) -> Cow<'_, [u8]>;
}

impl OBytes for str {
    fn obytes(&self) -> Cow<'_, [u8]> {
        to_bytes(self)
    }
}

impl OBytes for String {
    fn obytes(&self) -> Cow<'_, [u8]> {
        to_bytes(self)
    }
}

impl OBytes for Cow<'_, str> {
    fn obytes(&self) -> Cow<'_, [u8]> {
        to_bytes(self)
    }
}

impl OBytes for std::rc::Rc<str> {
    fn obytes(&self) -> Cow<'_, [u8]> {
        to_bytes(self)
    }
}

impl OBytes for [u8] {
    fn obytes(&self) -> Cow<'_, [u8]> {
        Cow::Borrowed(self)
    }
}

impl OBytes for Vec<u8> {
    fn obytes(&self) -> Cow<'_, [u8]> {
        Cow::Borrowed(self)
    }
}

impl<const N: usize> OBytes for [u8; N] {
    fn obytes(&self) -> Cow<'_, [u8]> {
        Cow::Borrowed(self)
    }
}

impl<T: OBytes + ?Sized> OBytes for &T {
    fn obytes(&self) -> Cow<'_, [u8]> {
        (**self).obytes()
    }
}

impl<T: OBytes + ?Sized> OBytes for &mut T {
    fn obytes(&self) -> Cow<'_, [u8]> {
        (**self).obytes()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_order() {
        let all: Vec<u8> = (0..=255).collect();
        let s = of_bytes(&all);
        assert_eq!(s.chars().count(), 256);
        assert_eq!(&*to_bytes(&s), &all[..]);
        let mut v: Vec<Vec<u8>> = vec![b"a\xff".to_vec(), b"a\xc3\xa9".to_vec(), b"a\x80".to_vec(), b"ab".to_vec(), b"a".to_vec()];
        let mut strs: Vec<String> = v.iter().map(|b| of_bytes(b)).collect();
        v.sort();
        strs.sort();
        let back: Vec<Vec<u8>> = strs.iter().map(|s| to_bytes(s).into_owned()).collect();
        assert_eq!(back, v);
        // a Rust literal is a UTF-8 string, not an OCaml one: U+00E9 is byte 0xE9
        assert_eq!(&*"\u{e9}".obytes(), &[0xe9u8][..]);
    }
}
