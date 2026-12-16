//! OCaml 4.14 `Filename` functions (Unix flavour) and
//! `Tools.chop_suffix_or_extension`, as in the KaSim port
//! (rust/crates/kasim/src/kappa_files.rs, kept separate).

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
    let mut n = b.len() as isize - 1;
    while n >= 0 && sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        return name[..1].to_string();
    }
    while n >= 0 && !sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        return ".".into();
    }
    while n >= 0 && sep(n as usize) {
        n -= 1;
    }
    if n < 0 {
        name[..1].to_string()
    } else {
        name[..(n as usize + 1)].to_string()
    }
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
