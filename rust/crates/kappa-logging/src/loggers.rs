//! Port of core/logging/loggers.ml (`Loggers`).
//!
//! A [`Logger`] is OCaml's `Loggers.t` record, shared by reference (the
//! `current_line` field is mutable). Faithfulness points:
//! * `fprintf` on a non-"breakable" encoding (everything but HTML,
//!   HTML_Tabular, HTML_Graph, Js_Graph, TXT) formats into a fresh buffer
//!   formatter, flushes it and prints the result byte by byte without its
//!   `'\n'`s: `@.` or `@?` in the format then neither flushes the
//!   underlying formatter nor produces a newline.
//! * `fprintf` on `DEVNUL` loggers (`dummy_*_logger`, parameters
//!   without output) is `Format.ifprintf`: `%t`/`%a` printers are not
//!   called.
//! * Buffer loggers (`open_circular_buffer`, `open_infinite_buffer`)
//!   accumulate tokens; `print_newline` renders the line with
//!   `Format.asprintf` (margin 78: breakable spaces/hints may become line
//!   breaks) and stores it; `print_newline` always stores
//!   `end_of_line_symbol ^ "\n"` uncleaned.
//! * The circular buffer keeps `size - 1` lines (`size` = max 2), and
//!   `flush_and_clean` keeps start/final (see [`crate::circular_buffers`]).
//!
//! `Loggers.fprintf logger "fmt" a b` is
//! `fprintf(&logger, "fmt", &mut [Arg::s(a), Arg::I(b)])` or, shorter,
//! [`lfprintf!`](crate::lfprintf)`(&logger, "fmt", a, b)`.

use crate::channel::{Fmt, OutChannel};
use crate::circular_buffers::CircularBuffer;
use kappa_ds::json::Json;
use ocaml_compat::format::{asprint, Arg, Formatter};
use ocaml_compat::ostr::{self, OBytes};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

/// `Loggers.encoding` (the derived order is OCaml's `compare`)
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Encoding {
    Matrix,
    HtmlGraph,
    JsGraph,
    Html,
    HtmlTabular,
    Dot,
    Txt,
    TxtTabular,
    Xls,
    Octave,
    Matlab,
    Maple,
    Mathematica,
    Sbml,
    Dotnet,
    Json,
    Gephi,
}

impl Encoding {
    pub const ALL: [Encoding; 17] = [
        Encoding::Matrix,
        Encoding::HtmlGraph,
        Encoding::JsGraph,
        Encoding::Html,
        Encoding::HtmlTabular,
        Encoding::Dot,
        Encoding::Txt,
        Encoding::TxtTabular,
        Encoding::Xls,
        Encoding::Octave,
        Encoding::Matlab,
        Encoding::Maple,
        Encoding::Mathematica,
        Encoding::Sbml,
        Encoding::Dotnet,
        Encoding::Json,
        Encoding::Gephi,
    ];
}

/// `Loggers.FormatMap` (`Map.Make` on encodings; only add/find/empty)
pub type FormatMap<T> = BTreeMap<Encoding, T>;

#[derive(Debug, Clone)]
enum Token {
    String(Vec<u8>),
    BreakableSpace,
    BreakableHint,
}

#[derive(Debug, Clone)]
enum Kind {
    Devnul,
    Formatter(Fmt),
    Circular(Rc<RefCell<CircularBuffer<Vec<u8>>>>),
    Infinite(Rc<RefCell<Vec<Vec<u8>>>>),
}

#[derive(Debug)]
struct Inner {
    encoding: Encoding,
    logger: Kind,
    channel_opt: Option<OutChannel>,
    current_line: RefCell<Vec<Token>>,
}

/// `Loggers.t`
#[derive(Debug, Clone)]
pub struct Logger(Rc<Inner>);

impl Logger {
    fn make(encoding: Encoding, logger: Kind, channel_opt: Option<OutChannel>) -> Logger {
        Logger(Rc::new(Inner { encoding, logger, channel_opt, current_line: RefCell::new(Vec::new()) }))
    }

    /// Physical equality
    pub fn ptr_eq(&self, other: &Logger) -> bool {
        Rc::ptr_eq(&self.0, &other.0)
    }
}

/// `Loggers.breakable`
pub fn breakable(x: Encoding) -> bool {
    matches!(x, Encoding::HtmlTabular | Encoding::Html | Encoding::HtmlGraph | Encoding::JsGraph | Encoding::Txt)
}

/// `get_encoding_format`
pub fn get_encoding_format(t: &Logger) -> Encoding {
    t.0.encoding
}

/// `dummy_html_logger` (a fresh value: a DEVNUL logger never changes)
pub fn dummy_html_logger() -> Logger {
    Logger::make(Encoding::Html, Kind::Devnul, None)
}

/// `dummy_txt_logger`
pub fn dummy_txt_logger() -> Logger {
    Logger::make(Encoding::Txt, Kind::Devnul, None)
}

/// `clean_string`: drop the newlines
fn clean_string(s: &[u8]) -> Vec<u8> {
    s.iter().copied().filter(|&c| c != b'\n').collect()
}

/// The fast path of [`format_to_bytes`]: a format without any `@`
/// (no box, break or flush directive) whose conversions are only `%s`,
/// `%i`, `%d`, `%c` and `%%` prints its text as is in a fresh formatter
/// (text tokens never break lines), so it is built directly. `None`: use
/// the formatter.
fn format_simple(fmt: &str, args: &[Arg<'_>]) -> Option<Vec<u8>> {
    let fb = fmt.as_bytes();
    if fb.contains(&b'@') {
        return None;
    }
    let mut out = Vec::with_capacity(fb.len() + 16);
    let mut args = args.iter();
    let mut i = 0;
    while i < fb.len() {
        let c = fb[i];
        if c != b'%' {
            out.push(c);
            i += 1;
            continue;
        }
        match (fb.get(i + 1), args.clone().next()) {
            (Some(b'%'), _) => out.push(b'%'),
            (Some(b's'), Some(Arg::S(s))) => out.extend_from_slice(s),
            (Some(b'i' | b'd'), Some(Arg::I(n))) => out.extend_from_slice(n.to_string().as_bytes()),
            (Some(b'c'), Some(Arg::C(ch))) => out.push(*ch),
            _ => return None,
        }
        if fb[i + 1] != b'%' {
            args.next();
        }
        i += 2;
    }
    if args.next().is_some() {
        return None;
    }
    Some(out)
}

/// Format into a fresh `formatter_of_buffer`, flushed
fn format_to_bytes(fmt: &str, args: &mut [Arg<'_>]) -> Vec<u8> {
    if let Some(b) = format_simple(fmt, args) {
        return b;
    }
    let mut f = Formatter::new();
    let r = f.printf(fmt, args);
    debug_assert!(r.is_ok(), "bad format {fmt:?}: {r:?}");
    f.print_flush();
    f.take_buffer()
}

fn fprintf_gen(logger: &Logger, fprintnewline: bool, fmt: &str, args: &mut [Arg<'_>]) {
    let b = fprintnewline || breakable(logger.0.encoding);
    match &logger.0.logger {
        Kind::Devnul => {}
        Kind::Formatter(f) if b => f.printf(fmt, args),
        Kind::Formatter(f) => {
            // OCaml's `clean` prints the characters one by one (`"%c"`),
            // newlines dropped; `Format`'s output does not depend on how
            // its text is cut into tokens, so the cleaned text goes as one
            let s = clean_string(&format_to_bytes(fmt, args));
            if !s.is_empty() {
                f.with(|ff| ff.print_string(s.as_slice()))
            }
        }
        Kind::Circular(_) | Kind::Infinite(_) => {
            let s = format_to_bytes(fmt, args);
            let s = if b { s } else { clean_string(&s) };
            logger.0.current_line.borrow_mut().push(Token::String(s));
        }
    }
}

/// `Loggers.fprintf logger fmt args`
pub fn fprintf(logger: &Logger, fmt: &str, args: &mut [Arg<'_>]) {
    fprintf_gen(logger, false, fmt, args)
}

/// `Loggers.fprintf logger "%s" s`
pub fn print_string(logger: &Logger, s: impl OBytes) {
    fprintf(logger, "%s", &mut [Arg::S(s.obytes())])
}

/// Conversion of a value into a [`Format` argument](Arg), for
/// [`lfprintf!`](crate::lfprintf).
pub trait IntoArg<'a> {
    fn into_arg(self) -> Arg<'a>;
}

impl<'a> IntoArg<'a> for Arg<'a> {
    fn into_arg(self) -> Arg<'a> {
        self
    }
}
impl<'a> IntoArg<'a> for &'a str {
    fn into_arg(self) -> Arg<'a> {
        Arg::s(self)
    }
}
impl<'a> IntoArg<'a> for &'a String {
    fn into_arg(self) -> Arg<'a> {
        Arg::s(self.as_str())
    }
}
impl<'a> IntoArg<'a> for String {
    fn into_arg(self) -> Arg<'a> {
        Arg::S(std::borrow::Cow::Owned(ostr::into_bytes(self)))
    }
}
impl<'a> IntoArg<'a> for &'a [u8] {
    fn into_arg(self) -> Arg<'a> {
        Arg::S(std::borrow::Cow::Borrowed(self))
    }
}
macro_rules! int_arg {
    ($($t:ty),*) => {$(
        impl<'a> IntoArg<'a> for $t {
            fn into_arg(self) -> Arg<'a> {
                Arg::I(self as i64)
            }
        }
    )*};
}
int_arg!(i64, i32, isize, usize, u32, u64);
impl<'a> IntoArg<'a> for f64 {
    fn into_arg(self) -> Arg<'a> {
        Arg::F(self)
    }
}
impl<'a> IntoArg<'a> for bool {
    fn into_arg(self) -> Arg<'a> {
        Arg::B(self)
    }
}
impl<'a> IntoArg<'a> for char {
    fn into_arg(self) -> Arg<'a> {
        Arg::C(self as u32 as u8)
    }
}

/// `Loggers.fprintf logger "fmt" a b ...`: `lfprintf!(&logger, "%s: %i@.", name, n)`.
/// Arguments: `&str`, `&String`, `String`, `&[u8]` (`%s`), integers
/// (`%i`/`%d`), `f64`, `bool`, `char` (`%c`), or an explicit
/// [`Arg`](ocaml_compat::format::Arg) (`Arg::A(&mut |f| ...)` for `%t`/`%a`).
#[macro_export]
macro_rules! lfprintf {
    ($logger:expr, $fmt:expr $(, $arg:expr)* $(,)?) => {
        $crate::loggers::fprintf($logger, $fmt, &mut [$($crate::loggers::IntoArg::into_arg($arg)),*])
    };
}

/// `print_breakable_space`
pub fn print_breakable_space(logger: &Logger) {
    if breakable(logger.0.encoding) {
        match &logger.0.logger {
            Kind::Devnul | Kind::Formatter(_) => fprintf_gen(logger, false, "@ ", &mut []),
            Kind::Circular(_) | Kind::Infinite(_) => logger.0.current_line.borrow_mut().push(Token::BreakableSpace),
        }
    } else {
        fprintf_gen(logger, false, " ", &mut [])
    }
}

/// `print_breakable_hint`
pub fn print_breakable_hint(logger: &Logger) {
    if breakable(logger.0.encoding) {
        match &logger.0.logger {
            Kind::Devnul | Kind::Formatter(_) => fprintf_gen(logger, false, "@,", &mut []),
            Kind::Circular(_) | Kind::Infinite(_) => logger.0.current_line.borrow_mut().push(Token::BreakableHint),
        }
    } else {
        fprintf_gen(logger, false, "", &mut [])
    }
}

fn end_of_line_symbol(logger: &Logger) -> &'static str {
    match logger.0.encoding {
        Encoding::Html | Encoding::HtmlGraph | Encoding::JsGraph => "<Br>",
        _ => "",
    }
}

fn render_line(tokens: &[Token]) -> Vec<u8> {
    asprint(|f| {
        for t in tokens {
            match t {
                Token::String(s) => f.print_string(&s[..]),
                Token::BreakableSpace => f.print_space(),
                Token::BreakableHint => f.print_cut(),
            }
        }
    })
}

/// `print_newline`
pub fn print_newline(logger: &Logger) {
    let eol = end_of_line_symbol(logger);
    fprintf_gen(logger, true, "%s%t", &mut [Arg::s(eol), Arg::A(&mut |f: &mut Formatter| f.print_newline())]);
    match &logger.0.logger {
        Kind::Devnul | Kind::Formatter(_) => {}
        Kind::Circular(bf) => {
            let line = std::mem::take(&mut *logger.0.current_line.borrow_mut());
            bf.borrow_mut().add(render_line(&line));
        }
        Kind::Infinite(bf) => {
            let line = std::mem::take(&mut *logger.0.current_line.borrow_mut());
            bf.borrow_mut().push(render_line(&line));
        }
    }
}

/// `print_cell`
pub fn print_cell(logger: &Logger, s: impl OBytes) {
    let (o, c) = match logger.0.encoding {
        Encoding::HtmlTabular => ("<TD>", "</TD>"),
        Encoding::TxtTabular => ("", "\t"),
        _ => ("", ""),
    };
    fprintf(logger, "%s%s%s", &mut [Arg::s(o), Arg::S(s.obytes()), Arg::s(c)])
}

/// `flush_logger`
pub fn flush_logger(logger: &Logger) {
    if let Kind::Formatter(f) = &logger.0.logger {
        f.print_flush()
    }
}

/// `close_logger`
pub fn close_logger(logger: &Logger) {
    match logger.0.encoding {
        Encoding::Html => fprintf(logger, "</div>\n</body>\n", &mut []),
        Encoding::HtmlTabular => fprintf(logger, "</TABLE>\n</div>\n</body>", &mut []),
        Encoding::Matrix => fprintf(logger, "}\n", &mut []),
        _ => {}
    }
    flush_logger(logger)
}

fn print_preamble(logger: &Logger) {
    match logger.0.encoding {
        Encoding::Html => fprintf(logger, "<body>\n<div>\n", &mut []),
        Encoding::HtmlTabular => fprintf(logger, "<body>\n<div>\n<TABLE>\n", &mut []),
        Encoding::Matrix => {
            fprintf(logger, "{", &mut []);
            print_newline(logger);
            fprintf(logger, "\"bioBeginTime\" : 0.000000e+00,", &mut []);
            print_newline(logger);
            fprintf(logger, "\"bioEndTime\" : 0.000000e+00,", &mut []);
            print_newline(logger);
        }
        _ => {}
    }
}

/// `open_logger_from_channel ?mode channel` (a new formatter on the channel)
pub fn open_logger_from_channel(mode: Option<Encoding>, channel: &OutChannel) -> Logger {
    let l = Logger::make(mode.unwrap_or(Encoding::Txt), Kind::Formatter(Fmt::of_channel(channel)), Some(channel.clone()));
    print_preamble(&l);
    l
}

/// `open_logger_from_formatter ?mode formatter`
pub fn open_logger_from_formatter(mode: Option<Encoding>, formatter: &Fmt) -> Logger {
    let l = Logger::make(mode.unwrap_or(Encoding::Txt), Kind::Formatter(formatter.clone()), None);
    print_preamble(&l);
    l
}

/// `open_circular_buffer ?mode ?size ()` (no preamble, as in OCaml)
pub fn open_circular_buffer(mode: Option<Encoding>, size: Option<i64>) -> Logger {
    Logger::make(
        mode.unwrap_or(Encoding::Txt),
        Kind::Circular(Rc::new(RefCell::new(CircularBuffer::create(size.unwrap_or(10), Vec::new())))),
        None,
    )
}

/// `open_infinite_buffer ?mode ()`
pub fn open_infinite_buffer(mode: Option<Encoding>) -> Logger {
    let l = Logger::make(mode.unwrap_or(Encoding::Txt), Kind::Infinite(Rc::new(RefCell::new(Vec::new()))), None);
    print_preamble(&l);
    l
}

/// `open_row`
pub fn open_row(logger: &Logger) {
    match logger.0.encoding {
        Encoding::HtmlTabular => fprintf(logger, "<tr>", &mut []),
        Encoding::Matrix => fprintf(logger, "[", &mut []),
        _ => {}
    }
}

/// `close_row`
pub fn close_row(logger: &Logger) {
    match logger.0.encoding {
        Encoding::HtmlTabular => fprintf(logger, "<tr>@.", &mut []),
        Encoding::Matrix => fprintf(logger, "]\n", &mut []),
        _ => fprintf(logger, "@.", &mut []),
    }
}

/// `formatter_of_logger`
pub fn formatter_of_logger(logger: &Logger) -> Option<Fmt> {
    match &logger.0.logger {
        Kind::Formatter(f) => Some(f.clone()),
        _ => None,
    }
}

/// `channel_of_logger`
pub fn channel_of_logger(logger: &Logger) -> Option<OutChannel> {
    logger.0.channel_opt.clone()
}

/// `redirect logger fmt` (a new record; `current_line` copied)
pub fn redirect(logger: &Logger, fmt: &Fmt) -> Logger {
    Logger(Rc::new(Inner {
        encoding: logger.0.encoding,
        logger: Kind::Formatter(fmt.clone()),
        channel_opt: logger.0.channel_opt.clone(),
        current_line: RefCell::new(logger.0.current_line.borrow().clone()),
    }))
}

/// `print_as_logger logger f` (= `fprintf logger "%t" f`)
pub fn print_as_logger(logger: &Logger, f: &mut dyn FnMut(&mut Formatter)) {
    fprintf(logger, "%t", &mut [Arg::A(f)])
}

/// `flush_buffer logger fmt`
pub fn flush_buffer(logger: &Logger, fmt: &Fmt) {
    match &logger.0.logger {
        Kind::Devnul | Kind::Formatter(_) => {}
        Kind::Circular(a) => fmt.with(|f| a.borrow().iter(|s| f.print_string(&s[..]))),
        Kind::Infinite(b) => fmt.with(|f| {
            for s in b.borrow().iter() {
                f.print_string(&s[..])
            }
        }),
    }
}

/// `flush_and_clean logger fmt`
pub fn flush_and_clean(logger: &Logger, fmt: &Fmt) {
    flush_buffer(logger, fmt);
    match &logger.0.logger {
        Kind::Devnul | Kind::Formatter(_) => {}
        Kind::Circular(a) => a.borrow_mut().clean(),
        Kind::Infinite(b) => b.borrow_mut().clear(),
    }
}

/// `print_binding_type t ?binding_type_symbol ~agent_name ~site_name ()`
pub fn print_binding_type(t: &Logger, binding_type_symbol: Option<&str>, agent_name: &str, site_name: &str) {
    let s = format!("{site_name}{}{agent_name}", binding_type_symbol.unwrap_or("."));
    fprintf(t, "%s", &mut [Arg::s(&s)])
}

/// `dump_json logger json` (`Yojson.Basic.to_channel` on the logger's
/// channel, if any; not flushed)
pub fn dump_json(logger: &Logger, json: &Json) {
    if let Some(c) = &logger.0.channel_opt {
        c.output(&ostr::to_bytes(&json.to_compact_string()));
    }
}

fn gen_lines(lines: Vec<Vec<u8>>) -> Json {
    Json::List(lines.into_iter().map(|l| Json::assoc(vec![("line", Json::String(ostr::of_bytes(&l)))])).collect())
}

/// `to_json logger`: the buffered lines as `[{"line": ..}, ..]`
pub fn to_json(logger: &Logger) -> Json {
    match &logger.0.logger {
        Kind::Devnul | Kind::Formatter(_) => Json::List(Vec::new()),
        Kind::Circular(a) => {
            let mut v = Vec::new();
            a.borrow().iter(|s| v.push(s.clone()));
            gen_lines(v)
        }
        Kind::Infinite(b) => gen_lines(b.borrow().clone()),
    }
}

/// `of_json`: the lines of [`to_json`]'s output. Errors as in
/// `kappa_ds::json_read` (`Type_error`, `Printexc` text after `\u{1}`).
pub fn of_json(json: &Json) -> Result<Vec<String>, String> {
    use kappa_ds::json_read::{cant_import, to_list_msg, type_error};
    to_list_msg(json, "line list", |j| match j {
        Json::Assoc(l) if l.len() == 1 && l[0].0 == "line" => match &l[0].1 {
            Json::String(s) => Ok(s.clone()),
            _ => Err(type_error(&cant_import("line"), j)),
        },
        _ => Err(type_error(&cant_import("line"), j)),
    })
}
