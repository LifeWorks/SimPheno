//! Port of OCaml 4.14 `Format` (stdlib/format.ml): the pretty-printing
//! engine (boxes, break hints, tabulations, margins) and an interpreter for
//! `Format` format strings (`@[<hov 2>`, `@ `, `@,`, `@;<1 2>`, `@.`, `%a`,
//! ...), so that OCaml printers can be ported line by line and produce the
//! same bytes.
//!
//! Semantic tags (`@{<t>`) are accepted; as in a default OCaml formatter
//! (`print_tags = mark_tags = false`) they print nothing.

use crate::ostr::OBytes;
use std::borrow::Cow;
use crate::printf::{format_e, format_f, format_g, string_of_float};
use std::cell::Cell;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;

/// `pp_infinity`
const PP_INFINITY: i64 = 1_000_000_010;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxType {
    HBox,
    VBox,
    HvBox,
    HovBox,
    Box,
    Fits,
}

type Tbox = Rc<RefCell<Vec<i64>>>;

#[derive(Debug, Clone)]
enum Token {
    Text(Vec<u8>),
    Break { fits: (Vec<u8>, i64, Vec<u8>), breaks: (Vec<u8>, i64, Vec<u8>) },
    TBreak(i64, i64),
    Stab,
    Begin(i64, BoxType),
    End,
    TBegin(Tbox),
    TEnd,
    Newline,
    IfNewline,
}

/// A queue element; `size` is shared with the scan stack (OCaml mutates
/// the record in place).
#[derive(Debug, Clone)]
struct QElem {
    size: Rc<Cell<i64>>,
    token: Token,
    length: i64,
}

#[derive(Debug, Clone)]
struct ScanElem {
    left_total: i64,
    elem: QElem,
}

#[derive(Debug, Clone, Copy)]
struct FormatElem {
    box_type: BoxType,
    width: i64,
}

/// `Format.formatter` writing into an in-memory byte buffer.
#[derive(Debug)]
pub struct Formatter {
    scan_stack: Vec<ScanElem>,
    format_stack: Vec<FormatElem>,
    tbox_stack: Vec<Tbox>,
    margin: i64,
    min_space_left: i64,
    max_indent: i64,
    space_left: i64,
    current_indent: i64,
    is_new_line: bool,
    left_total: i64,
    right_total: i64,
    curr_depth: i64,
    max_boxes: i64,
    ellipsis: Vec<u8>,
    queue: VecDeque<QElem>,
    out: Vec<u8>,
    /// Length of `out` at the last `pp_out_flush` (`print_flush`,
    /// `print_newline`, `@?`, `@.`) since the buffer was last taken: where
    /// an OCaml formatter on a channel flushes the channel.
    flush_mark: Option<usize>,
}

fn known(size: i64) -> bool {
    size >= 0
}

impl Default for Formatter {
    fn default() -> Self {
        Formatter::new()
    }
}

impl Formatter {
    /// `pp_make_formatter` (margin 78, min space left 10), writing to a
    /// buffer (`formatter_of_buffer`).
    pub fn new() -> Formatter {
        let sys = QElem { size: Rc::new(Cell::new(-1)), token: Token::Begin(0, BoxType::HovBox), length: 0 };
        let mut queue = VecDeque::new();
        queue.push_back(sys.clone());
        let mut f = Formatter {
            scan_stack: Vec::new(),
            format_stack: Vec::new(),
            tbox_stack: Vec::new(),
            margin: 78,
            min_space_left: 10,
            max_indent: 78 - 10,
            space_left: 78,
            current_indent: 0,
            is_new_line: true,
            left_total: 1,
            right_total: 1,
            curr_depth: 1,
            max_boxes: i64::MAX,
            ellipsis: b".".to_vec(),
            queue,
            out: Vec::new(),
            flush_mark: None,
        };
        f.initialize_scan_stack();
        f.scan_stack.push(ScanElem { left_total: 1, elem: sys });
        f
    }

    /// Bytes output so far (flush first to get everything).
    pub fn buffer(&self) -> &[u8] {
        &self.out
    }

    /// Take the output so far, leaving the buffer empty.
    pub fn take_buffer(&mut self) -> Vec<u8> {
        self.flush_mark = None;
        std::mem::take(&mut self.out)
    }

    /// Take the output so far together with the position (in it) of the
    /// last flush (`pp_out_flush`) since the previous take, if any: a
    /// formatter on an OCaml channel flushes the channel there.
    pub fn take_buffer_and_flush_mark(&mut self) -> (Vec<u8>, Option<usize>) {
        (std::mem::take(&mut self.out), self.flush_mark.take())
    }

    // ---- low level output ----
    fn output_string(&mut self, s: &[u8]) {
        self.out.extend_from_slice(s);
    }
    fn output_newline(&mut self) {
        self.out.push(b'\n');
    }
    fn output_spaces(&mut self, n: i64) {
        for _ in 0..n.max(0) {
            self.out.push(b' ');
        }
    }

    fn enqueue(&mut self, e: QElem) {
        self.right_total += e.length;
        self.queue.push_back(e);
    }

    fn clear_queue(&mut self) {
        self.left_total = 1;
        self.right_total = 1;
        self.queue.clear();
    }

    fn format_pp_text(&mut self, size: i64, text: &[u8]) {
        self.space_left -= size;
        self.output_string(text);
        self.is_new_line = false;
    }

    fn format_string(&mut self, s: &[u8]) {
        if !s.is_empty() {
            self.format_pp_text(s.len() as i64, s);
        }
    }

    fn break_new_line(&mut self, before: &[u8], offset: i64, after: &[u8], width: i64) {
        self.format_string(before);
        self.output_newline();
        self.is_new_line = true;
        let indent = self.margin - width + offset;
        let real_indent = self.max_indent.min(indent);
        self.current_indent = real_indent;
        self.space_left = self.margin - self.current_indent;
        self.output_spaces(self.current_indent);
        self.format_string(after);
    }

    fn break_line(&mut self, width: i64) {
        self.break_new_line(b"", 0, b"", width);
    }

    fn break_same_line(&mut self, before: &[u8], width: i64, after: &[u8]) {
        self.format_string(before);
        self.space_left -= width;
        self.output_spaces(width);
        self.format_string(after);
    }

    fn force_break_line(&mut self) {
        match self.format_stack.last().copied() {
            None => self.output_newline(),
            Some(FormatElem { box_type, width }) => {
                if width > self.space_left {
                    match box_type {
                        BoxType::Fits | BoxType::HBox => {}
                        _ => self.break_line(width),
                    }
                }
            }
        }
    }

    fn skip_token(&mut self) {
        if let Some(e) = self.queue.pop_front() {
            self.left_total -= e.length;
            self.space_left += e.size.get();
        }
    }

    fn format_pp_token(&mut self, size: i64, token: Token) {
        match token {
            Token::Text(s) => self.format_pp_text(size, &s),
            Token::Begin(off, ty) => {
                let insertion_point = self.margin - self.space_left;
                if insertion_point > self.max_indent {
                    self.force_break_line();
                }
                let width = self.space_left - off;
                let box_type = match ty {
                    BoxType::VBox => BoxType::VBox,
                    _ => {
                        if size > self.space_left {
                            ty
                        } else {
                            BoxType::Fits
                        }
                    }
                };
                self.format_stack.push(FormatElem { box_type, width });
            }
            Token::End => {
                self.format_stack.pop();
            }
            Token::TBegin(t) => self.tbox_stack.push(t),
            Token::TEnd => {
                self.tbox_stack.pop();
            }
            Token::Stab => {
                if let Some(t) = self.tbox_stack.last() {
                    let n = self.margin - self.space_left;
                    let mut tabs = t.borrow_mut();
                    let pos = tabs.iter().position(|&x| n < x).unwrap_or(tabs.len());
                    tabs.insert(pos, n);
                }
            }
            Token::TBreak(n, off) => {
                let insertion_point = self.margin - self.space_left;
                if let Some(t) = self.tbox_stack.last().cloned() {
                    let tabs = t.borrow().clone();
                    let tab = match tabs.first() {
                        None => insertion_point,
                        Some(&first) => tabs.iter().copied().find(|&h| h >= insertion_point).unwrap_or(first),
                    };
                    let offset = tab - insertion_point;
                    if offset >= 0 {
                        self.break_same_line(b"", offset + n, b"");
                    } else {
                        let m = self.margin;
                        self.break_new_line(b"", tab + off, b"", m);
                    }
                }
            }
            Token::Newline => match self.format_stack.last().copied() {
                None => self.output_newline(),
                Some(FormatElem { width, .. }) => self.break_line(width),
            },
            Token::IfNewline => {
                if self.current_indent != self.margin - self.space_left {
                    self.skip_token();
                }
            }
            Token::Break { fits, breaks } => {
                let (before, off, _) = &breaks;
                if let Some(FormatElem { box_type, width }) = self.format_stack.last().copied() {
                    let brk = |s: &mut Self| s.break_new_line(&breaks.0, breaks.1, &breaks.2, width);
                    let fit = |s: &mut Self| s.break_same_line(&fits.0, fits.1, &fits.2);
                    match box_type {
                        BoxType::HovBox => {
                            if size + before.len() as i64 > self.space_left {
                                brk(self)
                            } else {
                                fit(self)
                            }
                        }
                        BoxType::Box => {
                            if self.is_new_line {
                                fit(self)
                            } else if size + before.len() as i64 > self.space_left
                                || self.current_indent > self.margin - width + off
                            {
                                brk(self)
                            } else {
                                fit(self)
                            }
                        }
                        BoxType::HvBox | BoxType::VBox => brk(self),
                        BoxType::Fits | BoxType::HBox => fit(self),
                    }
                }
            }
        }
    }

    fn advance_left(&mut self) {
        while let Some(front) = self.queue.front() {
            let size = front.size.get();
            let pending_count = self.right_total - self.left_total;
            if known(size) || pending_count >= self.space_left {
                let Some(e) = self.queue.pop_front() else { return };
                let size = if known(size) { size } else { PP_INFINITY };
                self.format_pp_token(size, e.token);
                self.left_total += e.length;
            } else {
                return;
            }
        }
    }

    fn enqueue_advance(&mut self, e: QElem) {
        self.enqueue(e);
        self.advance_left();
    }

    fn enqueue_string_as(&mut self, size: i64, s: &[u8]) {
        self.enqueue_advance(QElem { size: Rc::new(Cell::new(size)), token: Token::Text(s.to_vec()), length: size });
    }

    fn initialize_scan_stack(&mut self) {
        self.scan_stack.clear();
        let e = QElem { size: Rc::new(Cell::new(-1)), token: Token::Text(Vec::new()), length: 0 };
        self.scan_stack.push(ScanElem { left_total: -1, elem: e });
    }

    fn set_size(&mut self, ty: bool) {
        let Some(top) = self.scan_stack.last() else { return };
        let left_total = top.left_total;
        let size = top.elem.size.get();
        if left_total < self.left_total {
            self.initialize_scan_stack();
            return;
        }
        let is_break = matches!(top.elem.token, Token::Break { .. } | Token::TBreak(..));
        let is_begin = matches!(top.elem.token, Token::Begin(..));
        if (is_break && ty) || (is_begin && !ty) {
            top.elem.size.set(self.right_total + size);
            self.scan_stack.pop();
        }
    }

    fn scan_push(&mut self, b: bool, e: QElem) {
        self.enqueue(e.clone());
        if b {
            self.set_size(true);
        }
        self.scan_stack.push(ScanElem { left_total: self.right_total, elem: e });
    }

    /// `pp_open_box_gen`
    pub fn open_box_gen(&mut self, indent: i64, ty: BoxType) {
        self.curr_depth += 1;
        if self.curr_depth < self.max_boxes {
            let e = QElem { size: Rc::new(Cell::new(-self.right_total)), token: Token::Begin(indent, ty), length: 0 };
            self.scan_push(false, e);
        } else if self.curr_depth == self.max_boxes {
            let el = self.ellipsis.clone();
            self.enqueue_string_as(el.len() as i64, &el);
        }
    }

    pub fn close_box(&mut self) {
        if self.curr_depth > 1 {
            if self.curr_depth < self.max_boxes {
                self.enqueue(QElem { size: Rc::new(Cell::new(0)), token: Token::End, length: 0 });
                self.set_size(true);
                self.set_size(false);
            }
            self.curr_depth -= 1;
        }
    }

    fn rinit(&mut self) {
        self.clear_queue();
        self.initialize_scan_stack();
        self.format_stack.clear();
        self.tbox_stack.clear();
        self.current_indent = 0;
        self.curr_depth = 0;
        self.space_left = self.margin;
        self.open_box_gen(0, BoxType::HovBox);
    }

    fn flush_queue(&mut self, newline: bool) {
        while self.curr_depth > 1 {
            self.close_box();
        }
        self.right_total = PP_INFINITY;
        self.advance_left();
        if newline {
            self.output_newline();
        }
        self.rinit();
    }

    /// `pp_print_as_size`
    pub fn print_as(&mut self, size: i64, s: &[u8]) {
        if self.curr_depth < self.max_boxes {
            self.enqueue_string_as(size, s);
        }
    }

    pub fn print_string(&mut self, s: impl OBytes) {
        let s = s.obytes();
        self.print_as(s.len() as i64, &s);
    }

    pub fn print_int(&mut self, i: i64) {
        self.print_string(i.to_string());
    }

    pub fn print_float(&mut self, f: f64) {
        self.print_string(string_of_float(f));
    }

    pub fn print_bool(&mut self, b: bool) {
        self.print_string(if b { "true" } else { "false" });
    }

    pub fn print_char(&mut self, c: u8) {
        self.print_as(1, &[c]);
    }

    pub fn open_hbox(&mut self) {
        self.open_box_gen(0, BoxType::HBox);
    }
    pub fn open_vbox(&mut self, indent: i64) {
        self.open_box_gen(indent, BoxType::VBox);
    }
    pub fn open_hvbox(&mut self, indent: i64) {
        self.open_box_gen(indent, BoxType::HvBox);
    }
    pub fn open_hovbox(&mut self, indent: i64) {
        self.open_box_gen(indent, BoxType::HovBox);
    }
    pub fn open_box(&mut self, indent: i64) {
        self.open_box_gen(indent, BoxType::Box);
    }

    /// `pp_print_newline`: flush and output a newline.
    pub fn print_newline(&mut self) {
        self.flush_queue(true);
        self.flush_mark = Some(self.out.len());
    }
    /// `pp_print_flush`
    pub fn print_flush(&mut self) {
        self.flush_queue(false);
        self.flush_mark = Some(self.out.len());
    }

    pub fn force_newline(&mut self) {
        if self.curr_depth < self.max_boxes {
            self.enqueue_advance(QElem { size: Rc::new(Cell::new(0)), token: Token::Newline, length: 0 });
        }
    }

    pub fn print_if_newline(&mut self) {
        if self.curr_depth < self.max_boxes {
            self.enqueue_advance(QElem { size: Rc::new(Cell::new(0)), token: Token::IfNewline, length: 0 });
        }
    }

    pub fn print_custom_break(&mut self, fits: (&[u8], i64, &[u8]), breaks: (&[u8], i64, &[u8])) {
        if self.curr_depth < self.max_boxes {
            let length = fits.0.len() as i64 + fits.1 + fits.2.len() as i64;
            let token = Token::Break {
                fits: (fits.0.to_vec(), fits.1, fits.2.to_vec()),
                breaks: (breaks.0.to_vec(), breaks.1, breaks.2.to_vec()),
            };
            let e = QElem { size: Rc::new(Cell::new(-self.right_total)), token, length };
            self.scan_push(true, e);
        }
    }

    pub fn print_break(&mut self, width: i64, offset: i64) {
        self.print_custom_break((b"", width, b""), (b"", offset, b""));
    }
    pub fn print_space(&mut self) {
        self.print_break(1, 0);
    }
    pub fn print_cut(&mut self) {
        self.print_break(0, 0);
    }
    /// `Format.pp_print_text`: spaces become `print_space`, newlines
    /// `force_newline`.
    pub fn print_text(&mut self, s: impl OBytes) {
        let s = s.obytes();
        let s: &[u8] = &s;
        let (mut left, mut right) = (0, 0);
        while right != s.len() {
            match s[right] {
                b'\n' | b' ' => {
                    self.print_string(&s[left..right]);
                    let nl = s[right] == b'\n';
                    right += 1;
                    left = right;
                    if nl {
                        self.force_newline();
                    } else {
                        self.print_space();
                    }
                }
                _ => right += 1,
            }
        }
        if left != s.len() {
            self.print_string(&s[left..right]);
        }
    }

    pub fn open_tbox(&mut self) {
        self.curr_depth += 1;
        if self.curr_depth < self.max_boxes {
            let e = QElem { size: Rc::new(Cell::new(0)), token: Token::TBegin(Rc::new(RefCell::new(Vec::new()))), length: 0 };
            self.enqueue_advance(e);
        }
    }

    pub fn close_tbox(&mut self) {
        if self.curr_depth > 1 {
            // as in OCaml, the depth is only decremented below max_boxes
            if self.curr_depth < self.max_boxes {
                self.enqueue_advance(QElem { size: Rc::new(Cell::new(0)), token: Token::TEnd, length: 0 });
                self.curr_depth -= 1;
            }
        }
    }

    pub fn print_tbreak(&mut self, width: i64, offset: i64) {
        if self.curr_depth < self.max_boxes {
            let e = QElem { size: Rc::new(Cell::new(-self.right_total)), token: Token::TBreak(width, offset), length: width };
            self.scan_push(true, e);
        }
    }

    pub fn set_tab(&mut self) {
        if self.curr_depth < self.max_boxes {
            self.enqueue_advance(QElem { size: Rc::new(Cell::new(0)), token: Token::Stab, length: 0 });
        }
    }

    fn limit(n: i64) -> i64 {
        if n < PP_INFINITY {
            n
        } else {
            PP_INFINITY - 1
        }
    }

    pub fn set_min_space_left(&mut self, n: i64) {
        if n >= 1 {
            let n = Self::limit(n);
            self.min_space_left = n;
            self.max_indent = self.margin - self.min_space_left;
            self.rinit();
        }
    }

    pub fn set_max_indent(&mut self, n: i64) {
        if n > 1 {
            self.set_min_space_left(self.margin - n);
        }
    }

    pub fn max_indent(&self) -> i64 {
        self.max_indent
    }

    pub fn set_margin(&mut self, n: i64) {
        if n >= 1 {
            let n = Self::limit(n);
            self.margin = n;
            let new_max_indent = if self.max_indent <= self.margin {
                self.max_indent
            } else {
                (self.margin - self.min_space_left).max(self.margin / 2).max(1)
            };
            self.set_max_indent(new_max_indent);
        }
    }

    pub fn margin(&self) -> i64 {
        self.margin
    }

    pub fn set_max_boxes(&mut self, n: i64) {
        if n > 1 {
            self.max_boxes = n;
        }
    }

    /// `Format.fprintf ppf fmt args` with OCaml `Format` format strings.
    pub fn printf(&mut self, fmt: &str, args: &mut [Arg<'_>]) -> Result<(), FormatError> {
        let mut out = Vec::new();
        parse_format(&crate::ostr::to_bytes(fmt), args, &mut out)?;
        self.run(out);
        Ok(())
    }

    fn run(&mut self, items: Vec<Item<'_, '_>>) {
        for it in items {
            match it {
                Item::Str(s) => self.print_string(&s),
                Item::Sized(n, s) => self.print_as(n, &s),
                Item::Char(c) => self.print_char(c),
                Item::OpenBox(i, t) => self.open_box_gen(i, t),
                Item::CloseBox => self.close_box(),
                Item::Break(w, o) => self.print_break(w, o),
                Item::Flush => self.print_flush(),
                Item::ForceNewline => self.force_newline(),
                Item::FlushNewline => self.print_newline(),
                Item::Delay(f) => f(self),
            }
        }
    }
}

/// An argument of [`Formatter::printf`]: `%s`, `%d`/`%i`, floats, `%c`,
/// `%b`, and `%a`/`%t` (a printer closure; for `%a` it captures the value).
pub enum Arg<'a> {
    /// `%s`: raw bytes (see [`Arg::s`] for strings)
    S(Cow<'a, [u8]>),
    I(i64),
    F(f64),
    C(u8),
    B(bool),
    A(&'a mut dyn FnMut(&mut Formatter)),
}

impl<'a> Arg<'a> {
    /// `%s` of an OCaml string (`str`, one char per byte) or of raw bytes.
    pub fn s(s: &'a (impl OBytes + ?Sized)) -> Arg<'a> {
        Arg::S(s.obytes())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// the format string does not match its arguments
    BadFormat(String),
    /// `invalid box description %S` (OCaml raises `Failure`)
    InvalidBox(String),
}

enum Item<'a, 'b> {
    Str(Vec<u8>),
    Sized(i64, Vec<u8>),
    Char(u8),
    OpenBox(i64, BoxType),
    CloseBox,
    Break(i64, i64),
    Flush,
    ForceNewline,
    FlushNewline,
    Delay(&'b mut (dyn FnMut(&mut Formatter) + 'a)),
}

/// `CamlinternalFormat.open_box_of_string`
pub fn open_box_of_string(s: &str) -> Result<(i64, BoxType), FormatError> {
    if s.is_empty() {
        return Ok((0, BoxType::Box));
    }
    let b = s.as_bytes();
    let len = b.len();
    let invalid = || FormatError::InvalidBox(s.to_string());
    let spaces = |mut i: usize| {
        while i < len && (b[i] == b' ' || b[i] == b'\t') {
            i += 1;
        }
        i
    };
    let wstart = spaces(0);
    let mut wend = wstart;
    while wend < len && b[wend].is_ascii_lowercase() {
        wend += 1;
    }
    let name = &s[wstart..wend];
    let nstart = spaces(wend);
    let mut nend = nstart;
    while nend < len && (b[nend].is_ascii_digit() || b[nend] == b'-') {
        nend += 1;
    }
    let indent = if nstart == nend {
        0
    } else {
        crate::parse::int_of_string(&s[nstart..nend]).map_err(|_| invalid())?
    };
    if spaces(nend) != len {
        return Err(invalid());
    }
    let ty = match name {
        "" | "b" => BoxType::Box,
        "h" => BoxType::HBox,
        "v" => BoxType::VBox,
        "hv" => BoxType::HvBox,
        "hov" => BoxType::HovBox,
        _ => return Err(invalid()),
    };
    Ok((indent, ty))
}

fn parse_int_at(b: &[u8], mut i: usize) -> Option<(usize, i64)> {
    let start = i;
    if i < b.len() && b[i] == b'-' {
        i += 1;
    }
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let s = std::str::from_utf8(&b[start..i]).ok()?;
    let n = crate::parse::int_of_string(s).ok()?;
    Some((i, n))
}

fn skip_spaces(b: &[u8], mut i: usize) -> usize {
    while i < b.len() && b[i] == b' ' {
        i += 1;
    }
    i
}

/// `@;<w o>` / `@;<w>`: returns (next index, width, offset)
fn parse_good_break(b: &[u8], i: usize) -> Option<(usize, i64, i64)> {
    if b.get(i) != Some(&b'<') {
        return None;
    }
    let i1 = skip_spaces(b, i + 1);
    if !matches!(b.get(i1), Some(b'0'..=b'9' | b'-')) {
        return None;
    }
    let (i2, w) = parse_int_at(b, i1)?;
    let i3 = skip_spaces(b, i2);
    match b.get(i3) {
        Some(b'>') => Some((i3 + 1, w, 0)),
        Some(b'0'..=b'9' | b'-') => {
            let (i4, o) = parse_int_at(b, i3)?;
            let i5 = skip_spaces(b, i4);
            (b.get(i5) == Some(&b'>')).then_some((i5 + 1, w, o))
        }
        _ => None,
    }
}

/// `@<n>`: returns (next index, size)
fn parse_magic_size(b: &[u8], i: usize) -> Option<(usize, i64)> {
    let i1 = skip_spaces(b, i);
    if !matches!(b.get(i1), Some(b'0'..=b'9' | b'-')) {
        return None;
    }
    let (i2, n) = parse_int_at(b, i1)?;
    let i3 = skip_spaces(b, i2);
    (b.get(i3) == Some(&b'>')).then_some((i3 + 1, n))
}

fn pad(body: Vec<u8>, width: Option<usize>, left: bool, zero: bool) -> Vec<u8> {
    let Some(w) = width else { return body };
    if body.len() >= w {
        return body;
    }
    let n = w - body.len();
    if left {
        let mut v = body;
        v.extend(std::iter::repeat_n(b' ', n));
        v
    } else if zero {
        // zeros go after a sign
        let (sign, digits) = match body.first() {
            Some(b'-' | b'+' | b' ') => (body[..1].to_vec(), body[1..].to_vec()),
            _ => (Vec::new(), body),
        };
        let mut v = sign;
        v.extend(std::iter::repeat_n(b'0', n));
        v.extend(digits);
        v
    } else {
        let mut v = vec![b' '; n];
        v.extend(body);
        v
    }
}

fn parse_format<'a, 'b>(
    b: &[u8],
    args: &'b mut [Arg<'a>],
    out: &mut Vec<Item<'a, 'b>>,
) -> Result<(), FormatError> {
    let bad = |m: &str| FormatError::BadFormat(format!("{m} in {:?}", String::from_utf8_lossy(b)));
    let mut args = args.iter_mut();
    let mut lit: Vec<u8> = Vec::new();
    let mut magic: Option<i64> = None;
    let mut i = 0;
    // `@<n>` applies to the item right after it only when that item is a
    // literal / data string or char; any other item drops it.
    macro_rules! push {
        ($it:expr) => {{
            let it = $it;
            match (magic.take(), it) {
                (Some(n), Item::Str(s)) => out.push(Item::Sized(n, s)),
                (Some(n), Item::Char(c)) => out.push(Item::Sized(n, vec![c])),
                (_, it) => out.push(it),
            }
        }};
    }
    macro_rules! flush_lit {
        () => {
            if !lit.is_empty() {
                let s = std::mem::take(&mut lit);
                push!(Item::Str(s));
            }
        };
    }
    macro_rules! push_text {
        ($s:expr) => {{
            flush_lit!();
            push!(Item::Str($s));
        }};
    }
    while i < b.len() {
        let c = b[i];
        if c == b'@' {
            if i + 1 >= b.len() {
                flush_lit!();
                push!(Item::Char(b'@'));
                i += 1;
                continue;
            }
            let d = b[i + 1];
            match d {
                b'[' | b'{' => {
                    flush_lit!();
                    let is_tag = d == b'{';
                    let mut j = i + 2;
                    let mut spec = String::new();
                    if b.get(j) == Some(&b'<') {
                        if let Some(k) = b[j + 1..].iter().position(|&x| x == b'>') {
                            spec = String::from_utf8_lossy(&b[j + 1..j + 1 + k]).into_owned();
                            j = j + 1 + k + 1;
                        }
                    }
                    if is_tag {
                        magic = None;
                    } else {
                        let (ind, ty) = open_box_of_string(&spec)?;
                        push!(Item::OpenBox(ind, ty));
                    }
                    i = j;
                }
                b']' => {
                    flush_lit!();
                    push!(Item::CloseBox);
                    i += 2;
                }
                b'}' => {
                    flush_lit!();
                    magic = None;
                    i += 2;
                }
                b',' => {
                    flush_lit!();
                    push!(Item::Break(0, 0));
                    i += 2;
                }
                b' ' => {
                    flush_lit!();
                    push!(Item::Break(1, 0));
                    i += 2;
                }
                b';' => {
                    flush_lit!();
                    match parse_good_break(b, i + 2) {
                        Some((j, w, o)) => {
                            push!(Item::Break(w, o));
                            i = j;
                        }
                        None => {
                            push!(Item::Break(1, 0));
                            i += 2;
                        }
                    }
                }
                b'?' => {
                    flush_lit!();
                    push!(Item::Flush);
                    i += 2;
                }
                b'\n' => {
                    flush_lit!();
                    push!(Item::ForceNewline);
                    i += 2;
                }
                b'.' => {
                    flush_lit!();
                    push!(Item::FlushNewline);
                    i += 2;
                }
                b'<' => match parse_magic_size(b, i + 2) {
                    Some((j, n)) => {
                        flush_lit!();
                        magic = Some(n);
                        i = j;
                    }
                    None => {
                        flush_lit!();
                        magic = None;
                        out.push(Item::Str(b"@<".to_vec()));
                        i += 2;
                    }
                },
                b'@' => {
                    flush_lit!();
                    magic = None;
                    out.push(Item::Char(b'@'));
                    i += 2;
                }
                b'%' if b.get(i + 2) == Some(&b'%') => {
                    flush_lit!();
                    magic = None;
                    out.push(Item::Char(b'%'));
                    i += 3;
                }
                b'%' => {
                    flush_lit!();
                    push!(Item::Char(b'@'));
                    i += 1;
                }
                other => {
                    // Scan_indic: a formatting literal printing "@c"
                    flush_lit!();
                    magic = None;
                    out.push(Item::Char(b'@'));
                    out.push(Item::Char(other));
                    i += 2;
                }
            }
        } else if c == b'%' {
            if b.get(i + 1) == Some(&b'%') {
                flush_lit!();
                push!(Item::Char(b'%'));
                i += 2;
                continue;
            }
            // %[flags][width][.prec]conv
            let mut j = i + 1;
            let (mut left, mut zero, mut plus, mut space) = (false, false, false, false);
            while let Some(&f) = b.get(j) {
                match f {
                    b'-' => left = true,
                    b'0' => zero = true,
                    b'+' => plus = true,
                    b' ' => space = true,
                    b'#' => {}
                    _ => break,
                }
                j += 1;
            }
            let ws = j;
            while b.get(j).is_some_and(u8::is_ascii_digit) {
                j += 1;
            }
            let width = std::str::from_utf8(&b[ws..j]).ok().and_then(|s| s.parse::<usize>().ok());
            let mut prec = None;
            if b.get(j) == Some(&b'.') {
                j += 1;
                let ps = j;
                while b.get(j).is_some_and(u8::is_ascii_digit) {
                    j += 1;
                }
                prec = Some(std::str::from_utf8(&b[ps..j]).ok().and_then(|s| s.parse::<usize>().ok()).unwrap_or(0));
            }
            // length modifiers (l, n, L) are accepted and ignored
            while matches!(b.get(j), Some(b'l' | b'n' | b'L')) && matches!(b.get(j + 1), Some(b'd' | b'i' | b'u' | b'x' | b'X' | b'o')) {
                j += 1;
            }
            let conv = *b.get(j).ok_or_else(|| bad("truncated conversion"))?;
            i = j + 1;
            let sign = |s: String, neg: bool| -> String {
                if neg {
                    s
                } else if plus {
                    format!("+{s}")
                } else if space {
                    format!(" {s}")
                } else {
                    s
                }
            };
            match conv {
                b'a' | b't' => {
                    flush_lit!();
                    match args.next() {
                        Some(Arg::A(f)) => push!(Item::Delay(&mut **f)),
                        _ => return Err(bad("expected a printer for %a/%t")),
                    }
                }
                b's' => match args.next() {
                    Some(Arg::S(s)) => push_text!(pad(s.to_vec(), width, left, false)),
                    _ => return Err(bad("expected a string for %s")),
                },
                b'c' => match args.next() {
                    Some(Arg::C(ch)) => {
                        if width.is_some() || magic.is_some() {
                            push_text!(pad(vec![*ch], width, left, false))
                        } else {
                            flush_lit!();
                            push!(Item::Char(*ch))
                        }
                    }
                    _ => return Err(bad("expected a char for %c")),
                },
                b'b' | b'B' => match args.next() {
                    Some(Arg::B(v)) => push_text!(pad((if *v { "true" } else { "false" }).into(), width, left, false)),
                    _ => return Err(bad("expected a bool for %b")),
                },
                b'd' | b'i' | b'u' | b'x' | b'X' | b'o' => match args.next() {
                    Some(Arg::I(n)) => {
                        let body = match conv {
                            b'd' | b'i' => sign(n.to_string(), *n < 0),
                            // OCaml ints are 63 bits: unsigned views use 63 bits
                            b'u' => ((*n as u64) & ((1u64 << 63) - 1)).to_string(),
                            b'x' => format!("{:x}", (*n as u64) & ((1u64 << 63) - 1)),
                            b'X' => format!("{:X}", (*n as u64) & ((1u64 << 63) - 1)),
                            _ => format!("{:o}", (*n as u64) & ((1u64 << 63) - 1)),
                        };
                        push_text!(pad(body.into_bytes(), width, left, zero && !left))
                    }
                    _ => return Err(bad("expected an int")),
                },
                b'f' | b'e' | b'E' | b'g' | b'G' | b'F' => match args.next() {
                    Some(Arg::F(x)) => {
                        let p = prec.unwrap_or(6);
                        let body = match conv {
                            b'f' => format_f(*x, p),
                            b'e' => format_e(*x, p, false),
                            b'E' => format_e(*x, p, true),
                            b'g' => format_g(*x, p, false),
                            b'G' => format_g(*x, p, true),
                            _ => string_of_float(*x),
                        };
                        let neg = body.starts_with('-');
                        push_text!(pad(sign(body, neg).into_bytes(), width, left, zero && !left))
                    }
                    _ => return Err(bad("expected a float")),
                },
                other => return Err(bad(&format!("unsupported conversion %{}", other as char))),
            }
        } else {
            lit.push(c);
            i += 1;
        }
    }
    flush_lit!();
    if args.next().is_some() {
        return Err(bad("too many arguments"));
    }
    Ok(())
}

/// `Format.asprintf fmt args`
pub fn asprintf(fmt: &str, args: &mut [Arg<'_>]) -> Result<Vec<u8>, FormatError> {
    let mut f = Formatter::new();
    f.printf(fmt, args)?;
    f.print_flush();
    Ok(f.take_buffer())
}

/// Render a printer with `Format.asprintf "%t"`.
pub fn asprint(pr: impl FnOnce(&mut Formatter)) -> Vec<u8> {
    let mut f = Formatter::new();
    pr(&mut f);
    f.print_flush();
    f.take_buffer()
}
