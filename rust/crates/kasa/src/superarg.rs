//! Port of core/cli/superarg.ml and core/cli/superargTk.notk.ml (KaSa's
//! command line: categories, expert mode, hidden options, `--(no-)`
//! negations, help texts).
//!
//! The option references are fields of `kappa_params::config::Config`
//! (OCaml's `Config` refs), reached through accessor functions.
//! `parse_list` returns `Err` when OCaml raises `Failure "bad option"`
//! (after printing its message on stdout).

use kappa_params::config::{self, Config};
use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::stdio::with_out;
use std::cell::Cell;

/// `level`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    Expert,
    Developper,
    Hidden,
}

type BoolRef = fn(&mut Config) -> &mut bool;
type StrRef = fn(&mut Config) -> &mut String;

/// `spec` (the constructors KaSa's table uses)
#[derive(Clone, Copy)]
pub enum Spec {
    Void,
    Bool(BoolRef),
    String(StrRef),
    Choice(&'static [(&'static str, &'static str)], &'static [&'static str], StrRef),
    Multi(&'static [&'static str], &'static [&'static str]),
    MultiExt(&'static [(&'static str, &'static str)]),
}

/// `category` (the level option is always `None` in KaSa's table)
pub type Category = (&'static str, i64);

/// One entry of `Superarg.t`
#[derive(Clone, Copy)]
pub struct Opt {
    pub key: &'static str,
    pub spec: Spec,
    pub msg: &'static str,
    pub cats: &'static [(Category, i64)],
    pub level: Level,
}

thread_local! {
    static EXPERT_MODE: Cell<bool> = const { Cell::new(false) };
}

fn expert_mode() -> bool {
    EXPERT_MODE.with(|c| c.get())
}

// dev_mode is never set
const DEV_MODE: bool = false;

fn show_level(lvl: Level) -> bool {
    match lvl {
        Level::Normal => true,
        Level::Expert => expert_mode(),
        Level::Developper => DEV_MODE && expert_mode(),
        Level::Hidden => false,
    }
}

fn accept_level_use(lvl: Level) -> bool {
    match lvl {
        Level::Normal | Level::Expert | Level::Hidden => true,
        Level::Developper => DEV_MODE,
    }
}

fn min_level(a: Level, b: Level) -> Level {
    use Level::*;
    match (a, b) {
        (Normal, _) | (_, Normal) => Normal,
        (Expert, _) | (_, Expert) => Expert,
        (Developper, _) | (_, Developper) => Developper,
        (Hidden, Hidden) => Hidden,
    }
}

/// `nokey` (`--XXX` => `--no-XXX`); KaSa's keys all start with `-`
fn nokey(k: &str) -> String {
    let b = k.as_bytes();
    if b.len() > 2 && b[0] == b'-' && b[1] == b'-' {
        format!("--no-{}", &k[2..])
    } else if b.len() > 1 && b[0] == b'-' {
        format!("-no-{}", &k[1..])
    } else {
        // failwith: unreachable with KaSa's table
        format!("{k} option (no) does not begin with -- nor -")
    }
}

/// `altkey` (`--XXX` => `--(no-)XXX`)
fn altkey(k: &str) -> String {
    let b = k.as_bytes();
    if b.len() > 2 && b[0] == b'-' && b[1] == b'-' {
        format!("--(no-){}", &k[2..])
    } else if b.len() > 1 && b[0] == b'-' {
        format!("-(no-){}", &k[1..])
    } else {
        format!("{k} option (alt) does not begin with -- not - ")
    }
}

/// `cut_list`: the space-separated words
fn cut_list(s: &str) -> Vec<&str> {
    s.split(' ').filter(|w| !w.is_empty()).collect()
}

/// `print_msg`: words separated by breaks
fn print_msg(f: &mut Formatter, s: &str) {
    let words = cut_list(s);
    for (i, w) in words.iter().enumerate() {
        if i > 0 {
            f.print_space();
        }
        f.print_string(*w);
    }
}

fn pf(f: &mut Formatter, fmt: &str, args: &mut [Arg<'_>]) {
    // the formats are fixed: they cannot fail
    let _ = f.printf(fmt, args);
}

/// `print_option verbose f option`
fn print_option(verbose: bool, f: &mut Formatter, o: &Opt) {
    let mut c = config::get();
    let key = o.key;
    let key2 = altkey(key);
    match o.spec {
        Spec::Bool(r) => {
            let v = if *r(&mut c) { "enabled" } else { "disabled" };
            pf(f, "  %s    (default: %s)@.", &mut [Arg::s(key2.as_str()), Arg::s(v)])
        }
        Spec::Void => (),
        Spec::String(r) => {
            let v = r(&mut c).clone();
            if v.is_empty() {
                pf(f, "  %s <name>   (default: disabled)@.", &mut [Arg::s(key)])
            } else {
                pf(f, "  %s <name>   (default: %s)@.", &mut [Arg::s(key), Arg::s(v.as_str())])
            }
        }
        Spec::Choice(l, _, r) => {
            let v = r(&mut c).clone();
            let mut pr = |f: &mut Formatter| {
                for (i, (k, _)) in l.iter().enumerate() {
                    if i > 0 {
                        pf(f, " |@ ", &mut []);
                    }
                    f.print_string(*k);
                }
            };
            pf(f, "  %s @[%a@] @  (default: %s)@.", &mut [Arg::s(key), Arg::A(&mut pr), Arg::s(v.as_str())])
        }
        Spec::Multi(_, []) => pf(f, "  %s@.", &mut [Arg::s(key)]),
        Spec::Multi(_, _) | Spec::MultiExt(_) => pf(f, "  %s <value>@.", &mut [Arg::s(key)]),
    }
    if verbose && !o.msg.is_empty() {
        let msg = o.msg;
        let mut pr = |f: &mut Formatter| print_msg(f, msg);
        pf(f, "      @[%a@]@.", &mut [Arg::A(&mut pr)])
    }
}

/// A category of `order`: its options (with their position) and level
type Ordered = (Category, Vec<(Opt, i64)>, Level);

/// `order a`: the categories in `(position, name)` order, each with its
/// options sorted (stably) by position, and its level
fn order(a: &[Opt]) -> Vec<Ordered> {
    let mut ordered: Vec<Ordered> = Vec::new();
    for o in a {
        if accept_level_use(o.level) {
            for &(cat, i) in o.cats {
                match ordered.iter_mut().find(|(c, _, _)| *c == cat) {
                    Some((_, l, lvl)) => {
                        l.insert(0, (*o, i));
                        *lvl = min_level(o.level, *lvl);
                    }
                    None => ordered.push((cat, vec![(*o, i)], min_level(o.level, Level::Hidden))),
                }
            }
        }
    }
    for (_, l, _) in ordered.iter_mut() {
        l.sort_by_key(|(_, i)| *i);
    }
    ordered.sort_by(|((n1, p1), _, _), ((n2, p2), _, _)| p1.cmp(p2).then_with(|| n1.as_bytes().cmp(n2.as_bytes())));
    ordered
}

/// `print_help header verbose f a`
fn print_help(header: bool, verbose: bool, f: &mut Formatter, a: &[Opt]) {
    let mut nb = 0;
    if header {
        pf(f, "@.General options@.", &mut []);
    }
    for line in [
        "  --help            Verbose help@.",
        "   -h               Short help@.",
        "  --version         Show version number@.",
        "  --gui             GUI to select@.",
        "  --(no-)expert     Expert mode (more options)@.",
    ] {
        pf(f, line, &mut []);
        nb += 1;
    }
    if verbose && header {
        pf(f, "@.", &mut []);
    }
    for ((cat, _), l, lvl) in order(a) {
        if show_level(lvl) {
            if header {
                pf(f, "%s@.", &mut [Arg::s(cat)]);
            }
            for (o, _) in &l {
                if show_level(o.level) {
                    nb += 1;
                    print_option(verbose, f, o);
                }
            }
            if header && verbose {
                pf(f, "@.", &mut []);
            }
        }
    }
    pf(f, "(%i options)@.", &mut [Arg::I(nb)]);
}

/// The end of `parse_list`: what to do once the arguments are read
pub enum Outcome {
    /// the file names (in OCaml's order: reversed)
    Files(Vec<String>),
    /// `exit 0` after the version or a help text
    Exit0,
}

/// The `Failure "bad option"` OCaml raises (its message is printed)
#[derive(Debug)]
pub struct BadOption;

/// An argument handler failed (any exception in OCaml's `try`)
struct Wrong;

fn set_bool(r: BoolRef, v: bool) {
    config::update(|c| *r(c) = v);
}

fn set_str(r: StrRef, v: &str) {
    config::update(|c| *r(c) = v.to_string());
}

/// `doit accum l`
fn doit(a: &[Opt], mut accum: Vec<String>, l: &[String], st: &mut Flags) -> Result<Vec<String>, BadOption> {
    let mut l = l;
    loop {
        let Some((opt, rem)) = l.split_first() else {
            return Ok(accum);
        };
        if opt == "-" {
            // List.rev_append rem accum
            let mut out: Vec<String> = rem.iter().rev().cloned().collect();
            out.extend(accum);
            return Ok(out);
        } else if opt == "-help" || opt == "--help" {
            st.long_help = true;
            l = rem;
        } else if opt == "-h" {
            st.short_help = true;
            l = rem;
        } else if opt == "--version" {
            st.show_version = true;
            l = rem;
        } else if opt == "--expert" {
            EXPERT_MODE.with(|c| c.set(true));
            l = rem;
        } else if opt == "--no-expert" {
            EXPERT_MODE.with(|c| c.set(false));
            l = rem;
        } else if opt.len() > 1 && opt.as_bytes()[0] == b'-' {
            let found = a.iter().find(|o| accept_level_use(o.level) && (opt == o.key || *opt == nokey(o.key)));
            let Some(o) = found else {
                with_out(|f| {
                    let mut pr = |f: &mut Formatter| print_help(true, false, f, a);
                    pf(
                        f,
                        "Here is the list of recognized options@.%a@.Unrecognized option: %s@.@.",
                        &mut [Arg::A(&mut pr), Arg::s(opt.as_str())],
                    )
                });
                return Err(BadOption);
            };
            match apply(a, o, opt, rem, &accum, st) {
                Ok(r) => l = r,
                Err(Wrong) => {
                    with_out(|f| {
                        let mut pr = |f: &mut Formatter| print_option(false, f, o);
                        pf(f, "Wrong option or argument for %s@.%a", &mut [Arg::s(opt.as_str()), Arg::A(&mut pr)])
                    });
                    return Err(BadOption);
                }
            }
        } else {
            accum.insert(0, opt.clone());
            l = rem;
        }
    }
}

/// The `match spec, rem with ...` of `parse_list` (inside its `try`)
fn apply<'l>(
    a: &[Opt],
    o: &Opt,
    opt: &str,
    rem: &'l [String],
    accum: &[String],
    st: &mut Flags,
) -> Result<&'l [String], Wrong> {
    let is_key = opt == o.key;
    match o.spec {
        Spec::Bool(r) => {
            set_bool(r, is_key);
            Ok(rem)
        }
        Spec::String(r) => match rem.split_first() {
            Some((v, rem)) if is_key => {
                set_str(r, v);
                Ok(rem)
            }
            _ => {
                set_str(r, "");
                Ok(rem)
            }
        },
        Spec::Choice(l, l2, r) => match rem.split_first() {
            Some((v, rem)) if is_key => {
                if !l.iter().any(|(k, _)| v == k) && !l2.iter().any(|k| v == k) {
                    return Err(Wrong);
                }
                set_str(r, v);
                Ok(rem)
            }
            _ => Err(Wrong),
        },
        Spec::Multi(x, []) => {
            let x: Vec<String> = x.iter().map(|s| s.to_string()).collect();
            doit(a, Vec::new(), &x, st).map_err(|_| Wrong)?;
            Ok(rem)
        }
        Spec::Multi(x, y) => match rem.split_first() {
            Some((v, rem)) => {
                let x: Vec<String> = x.iter().map(|s| s.to_string()).collect();
                doit(a, Vec::new(), &x, st).map_err(|_| Wrong)?;
                let _ = accum;
                for k in y {
                    doit(a, Vec::new(), &[k.to_string(), v.clone()], st).map_err(|_| Wrong)?;
                }
                Ok(rem)
            }
            None => Err(Wrong),
        },
        Spec::MultiExt(l) => match rem.split_first() {
            Some((v, rem)) if is_key => {
                for (k, s) in l {
                    doit(a, Vec::new(), &[k.to_string(), format!("{v}{s}")], st).map_err(|_| Wrong)?;
                }
                Ok(rem)
            }
            _ => {
                for (k, s) in l {
                    doit(a, Vec::new(), &[nokey(k), s.to_string()], st).map_err(|_| Wrong)?;
                }
                Ok(rem)
            }
        },
        Spec::Void => Err(Wrong),
    }
}

#[derive(Default)]
struct Flags {
    long_help: bool,
    short_help: bool,
    show_version: bool,
}

/// `parse_list ~with_tk:false ?title a l`
pub fn parse_list(title: &str, a: &[Opt], l: &[String]) -> Result<Outcome, BadOption> {
    let mut st = Flags::default();
    let filenames = doit(a, Vec::new(), l, &mut st)?;
    if st.show_version {
        with_out(|f| pf(f, "%s @.(with%s Tk interface)@.", &mut [Arg::s(title), Arg::s("out")]));
        Ok(Outcome::Exit0)
    } else if st.long_help {
        with_out(|f| print_help(true, true, f, a));
        Ok(Outcome::Exit0)
    } else if st.short_help {
        with_out(|f| print_help(true, false, f, a));
        Ok(Outcome::Exit0)
    } else {
        Ok(Outcome::Files(filenames))
    }
}

/// `SuperargTk.parse ?title a def` (the no-Tk version) on the arguments
/// after the program name: `Files(rem)` is the new value of `def` when
/// `rem` is not empty (`None`: `def` unchanged)
pub fn parse(title: &str, a: &[Opt], args: &[String]) -> Result<Option<Outcome>, BadOption> {
    let gui = args.is_empty() || args == ["--expert"] || args == ["--no-expert"] || args.iter().any(|s| s == "--gui");
    let r = if gui {
        let l: Vec<String> = if args.iter().any(|s| s == "--expert") {
            vec!["--help".into(), "--expert".into()]
        } else {
            vec!["--help".into()]
        };
        parse_list(title, a, &l)?
    } else {
        parse_list(title, a, args)?
    };
    Ok(match r {
        Outcome::Files(f) if f.is_empty() => None,
        o => Some(o),
    })
}
