//! Port of core/cli/superarg.ml and core/cli/superargTk.notk.ml as KaDE
//! uses them (every `spec` constructor of KaDE's option table, categories
//! with their level option, expert mode, hidden options, `--(no-)`
//! negations, help texts).
//!
//! OCaml's option references are shared cells ([`Cell`]/[`RefCell`] in an
//! [`Rc`]). `parse_list` returns `Err` when OCaml raises
//! `Failure "bad option"` (after printing its message on stdout).

use ocaml_compat::format::{Arg, Formatter};
use ocaml_compat::stdio::with_out;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `level`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Normal,
    Expert,
    Developper,
    Hidden,
}

pub type BoolRef = Rc<Cell<bool>>;
pub type IntOptRef = Rc<Cell<Option<i64>>>;
pub type FloatRef = Rc<Cell<f64>>;
pub type FloatOptRef = Rc<Cell<Option<f64>>>;
pub type StrRef = Rc<RefCell<String>>;
pub type StrOptRef = Rc<RefCell<Option<String>>>;
/// a `string list ref` (head first)
pub type StrListRef = Rc<RefCell<Vec<String>>>;

/// `spec` (the constructors KaDE's table uses)
#[derive(Clone)]
pub enum Spec {
    Void,
    Bool(BoolRef),
    IntOpt(IntOptRef),
    String(StrRef),
    StringOpt(StrOptRef),
    StringList(StrListRef),
    Float(FloatRef),
    FloatOpt(FloatOptRef),
    Choice(Vec<(&'static str, &'static str)>, Vec<&'static str>, StrRef),
    MultiExt(Vec<(&'static str, &'static str)>),
}

/// `category = string * position * level option`
pub type Category = (&'static str, i64, Option<Level>);

/// One entry of `Superarg.t`
#[derive(Clone)]
pub struct Opt {
    pub key: &'static str,
    pub spec: Spec,
    pub msg: &'static str,
    pub cats: Vec<(Category, i64)>,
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

fn show_level_opt(lvl: Option<Level>) -> bool {
    match lvl {
        None => true,
        Some(l) => show_level(l),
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

/// `nokey` (`--XXX` => `--no-XXX`); KaDE's keys all start with `-`
pub fn nokey(k: &str) -> String {
    let b = k.as_bytes();
    if b.len() > 2 && b[0] == b'-' && b[1] == b'-' {
        format!("--no-{}", &k[2..])
    } else if b.len() > 1 && b[0] == b'-' {
        format!("-no-{}", &k[1..])
    } else {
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
    for (i, w) in cut_list(s).iter().enumerate() {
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

/// OCaml `Printf "%f"`
fn pr_float(x: f64) -> String {
    ocaml_compat::printf::format_f(x, 6)
}

/// `print_option verbose f option`
fn print_option(verbose: bool, f: &mut Formatter, o: &Opt) {
    let key = o.key;
    let key2 = altkey(key);
    match &o.spec {
        Spec::Bool(r) => {
            let v = if r.get() { "enabled" } else { "disabled" };
            pf(f, "  %s    (default: %s)@.", &mut [Arg::s(key2.as_str()), Arg::s(v)])
        }
        Spec::Void => (),
        Spec::IntOpt(r) => match r.get() {
            None => pf(f, "  %s <int>   (default: disabled)@.", &mut [Arg::s(key2.as_str())]),
            Some(i) => pf(f, "  %s <int>   (default: %i)@.", &mut [Arg::s(key2.as_str()), Arg::I(i)]),
        },
        Spec::String(r) => {
            let v = r.borrow().clone();
            if v.is_empty() {
                pf(f, "  %s <name>   (default: disabled)@.", &mut [Arg::s(key)])
            } else {
                pf(f, "  %s <name>   (default: %s)@.", &mut [Arg::s(key), Arg::s(v.as_str())])
            }
        }
        Spec::StringOpt(r) => match r.borrow().clone() {
            None => pf(f, "  %s <name>   (default: disabled)@.", &mut [Arg::s(key2.as_str())]),
            Some(s) if s.is_empty() => pf(f, "  %s <name>   (default: disabled)@.", &mut [Arg::s(key2.as_str())]),
            Some(s) => pf(f, "  %s <name>   (default %s)@.", &mut [Arg::s(key2.as_str()), Arg::s(s.as_str())]),
        },
        Spec::StringList(r) => {
            let l = r.borrow().clone();
            if l.is_empty() {
                pf(f, "  %s <names> ...   (default: disabled)@.", &mut [Arg::s(key2.as_str())])
            } else {
                let mut pr = |f: &mut Formatter| {
                    for (i, s) in l.iter().enumerate() {
                        if i > 0 {
                            f.print_space();
                        }
                        f.print_string(s.as_str());
                    }
                };
                pf(f, "  %s <names> ...   (default %a)@.", &mut [Arg::s(key2.as_str()), Arg::A(&mut pr)])
            }
        }
        Spec::Float(r) => {
            let v = pr_float(r.get());
            pf(f, "  %s <float>   (default %s)@.", &mut [Arg::s(key), Arg::s(v.as_str())])
        }
        Spec::FloatOpt(r) => match r.get() {
            None => pf(f, "  %s <float>   (default: disabled)@.", &mut [Arg::s(key2.as_str())]),
            Some(v) => {
                let v = pr_float(v);
                pf(f, "  %s <float>   (default: %s)@.", &mut [Arg::s(key2.as_str()), Arg::s(v.as_str())])
            }
        },
        Spec::Choice(l, _, r) => {
            let v = r.borrow().clone();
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
        Spec::MultiExt(_) => pf(f, "  %s <value>@.", &mut [Arg::s(key)]),
    }
    if verbose && !o.msg.is_empty() {
        let msg = o.msg;
        let mut pr = |f: &mut Formatter| print_msg(f, msg);
        pf(f, "      @[%a@]@.", &mut [Arg::A(&mut pr)])
    }
}

/// A category of `order`: its options (with their position) and level
type Ordered = (Category, Vec<(Opt, i64)>, Level);

/// `order a`: the categories in `(position, name)` order (`StringInt`'s
/// compare ignores the level option), each with its options sorted
/// (stably, last added first) by position, and its level
fn order(a: &[Opt]) -> Vec<Ordered> {
    let mut ordered: Vec<Ordered> = Vec::new();
    for o in a {
        if accept_level_use(o.level) {
            for &(cat, i) in &o.cats {
                match ordered.iter_mut().find(|(c, _, _)| c.0 == cat.0 && c.1 == cat.1) {
                    Some((_, l, lvl)) => {
                        l.insert(0, (o.clone(), i));
                        *lvl = min_level(o.level, *lvl);
                    }
                    None => ordered.push((cat, vec![(o.clone(), i)], min_level(o.level, Level::Hidden))),
                }
            }
        }
    }
    for (_, l, _) in ordered.iter_mut() {
        l.sort_by_key(|(_, i)| *i);
    }
    ordered.sort_by(|((n1, p1, _), _, _), ((n2, p2, _), _, _)| p1.cmp(p2).then_with(|| n1.as_bytes().cmp(n2.as_bytes())));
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
    for ((cat, _, lvl_opt), l, lvl) in order(a) {
        if show_level_opt(lvl_opt) && show_level(lvl) {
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

/// The `Failure` OCaml raises: "bad option" (its message is printed) or
/// "Duplicate option ..." from `check`
#[derive(Debug)]
pub struct BadOption(pub String);

/// An argument handler failed (any exception in OCaml's `try`)
struct Wrong;

#[derive(Default)]
struct Flags {
    long_help: bool,
    short_help: bool,
    show_version: bool,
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
                return Err(BadOption("bad option".into()));
            };
            match apply(a, o, opt, rem, st) {
                Ok(r) => l = r,
                Err(Wrong) => {
                    with_out(|f| {
                        let mut pr = |f: &mut Formatter| print_option(false, f, o);
                        pf(f, "Wrong option or argument for %s@.%a", &mut [Arg::s(opt.as_str()), Arg::A(&mut pr)])
                    });
                    return Err(BadOption("bad option".into()));
                }
            }
        } else {
            accum.insert(0, opt.clone());
            l = rem;
        }
    }
}

/// The `match spec, rem with ...` of `parse_list` (inside its `try`)
fn apply<'l>(a: &[Opt], o: &Opt, opt: &str, rem: &'l [String], st: &mut Flags) -> Result<&'l [String], Wrong> {
    let is_key = opt == o.key;
    let first = rem.split_first();
    match &o.spec {
        Spec::Bool(r) => {
            r.set(is_key);
            Ok(rem)
        }
        Spec::IntOpt(r) => match first {
            Some((v, rem)) if is_key && v.is_empty() => {
                r.set(None);
                Ok(rem)
            }
            Some((v, rem)) if is_key => {
                let i = ocaml_compat::parse::int_of_string(v).map_err(|_| Wrong)?;
                r.set(Some(i));
                Ok(rem)
            }
            _ => {
                r.set(None);
                Ok(rem)
            }
        },
        Spec::String(r) => match first {
            Some((v, rem)) if is_key => {
                *r.borrow_mut() = v.clone();
                Ok(rem)
            }
            _ => {
                *r.borrow_mut() = String::new();
                Ok(rem)
            }
        },
        Spec::StringOpt(r) => match first {
            Some((v, rem)) if is_key && v.is_empty() => {
                *r.borrow_mut() = None;
                Ok(rem)
            }
            Some((v, rem)) if is_key => {
                *r.borrow_mut() = Some(v.clone());
                Ok(rem)
            }
            _ => {
                *r.borrow_mut() = None;
                Ok(rem)
            }
        },
        Spec::StringList(r) => match first {
            Some((v, rem)) if is_key && v.is_empty() => Ok(rem),
            Some((v, rem)) if is_key => {
                r.borrow_mut().insert(0, v.clone());
                Ok(rem)
            }
            _ => {
                r.borrow_mut().clear();
                Ok(rem)
            }
        },
        Spec::Float(r) => match first {
            Some((v, rem)) if is_key && v.is_empty() => {
                r.set(0.);
                Ok(rem)
            }
            Some((v, rem)) if is_key => {
                let x = ocaml_compat::parse::float_of_string(v).map_err(|_| Wrong)?;
                r.set(x);
                Ok(rem)
            }
            _ => Err(Wrong),
        },
        Spec::FloatOpt(r) => match first {
            Some((v, rem)) if is_key && v.is_empty() => {
                r.set(None);
                Ok(rem)
            }
            Some((v, rem)) if is_key => {
                let x = ocaml_compat::parse::float_of_string(v).map_err(|_| Wrong)?;
                r.set(Some(x));
                Ok(rem)
            }
            _ => {
                r.set(None);
                Ok(rem)
            }
        },
        Spec::Choice(l, l2, r) => match first {
            Some((v, rem)) if is_key => {
                if !l.iter().any(|(k, _)| v == k) && !l2.iter().any(|k| v == k) {
                    return Err(Wrong);
                }
                *r.borrow_mut() = v.clone();
                Ok(rem)
            }
            _ => Err(Wrong),
        },
        Spec::MultiExt(l) => match first {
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

/// `check a`: duplicate keys (`Failure "Duplicate option k"`)
pub fn check(a: &[Opt]) -> Result<(), BadOption> {
    let mut opts: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    for o in a {
        if !matches!(o.spec, Spec::Void) && (opts.contains(o.key) || opts.contains(&nokey(o.key))) {
            return Err(BadOption(format!("Duplicate option {}", o.key)));
        }
        opts.insert(o.key.to_string());
        opts.insert(nokey(o.key));
    }
    Ok(())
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
    check(a)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys() {
        assert_eq!(nokey("--debug"), "--no-debug");
        assert_eq!(nokey("-l"), "-no-l");
        assert_eq!(altkey("--debug"), "--(no-)debug");
    }

    #[test]
    fn parse_options() {
        let b: BoolRef = Rc::new(Cell::new(true));
        let c: StrRef = Rc::new(RefCell::new("x".into()));
        let i: IntOptRef = Rc::new(Cell::new(None));
        let a = vec![
            Opt { key: "--flag", spec: Spec::Bool(b.clone()), msg: "", cats: vec![], level: Level::Normal },
            Opt { key: "--pick", spec: Spec::Choice(vec![("a", "")], vec!["A"], c.clone()), msg: "", cats: vec![], level: Level::Normal },
            Opt { key: "--n", spec: Spec::IntOpt(i.clone()), msg: "", cats: vec![], level: Level::Hidden },
        ];
        let args: Vec<String> = ["f1", "--no-flag", "--pick", "A", "--n", "3", "f2"].iter().map(|s| s.to_string()).collect();
        match parse("T", &a, &args) {
            Ok(Some(Outcome::Files(f))) => assert_eq!(f, vec!["f2".to_string(), "f1".to_string()]),
            _ => panic!("parse"),
        }
        assert!(!b.get());
        assert_eq!(*c.borrow(), "A");
        assert_eq!(i.get(), Some(3));
    }
}
