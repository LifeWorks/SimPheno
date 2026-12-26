//! Regression tests of the batch-b6 fixes in kappa-logging
//! (docs/rust-rewrite/UPSTREAM_BUGS.md): UB-35 (`Circular_buffers.clean`
//! left `start`/`final` set, so a cleaned buffer iterated over default
//! values) and UB-40 (DOT edges: no separator between `label` and
//! `style`). The OCaml sides are dev/oracle/known_diffs/UB-35.patch and
//! UB-40.patch.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)] // test helpers

use kappa_ds::json::Json;
use kappa_logging::channel::Fmt;
use kappa_logging::circular_buffers::CircularBuffer;
use kappa_logging::graph_loggers as gl;
use kappa_logging::graph_loggers_sig::{self as gs, Linestyle, Options};
use kappa_logging::loggers::{self, Encoding};

#[test]
fn ub35_cleaned_circular_buffer_is_empty() {
    let mut b = CircularBuffer::create(5, String::new());
    b.add("a".to_string());
    b.add("b".to_string());
    b.clean();
    let mut seen = Vec::new();
    b.iter(|x| seen.push(x.clone()));
    assert!(seen.is_empty(), "{seen:?}");
    // usable again after the clean
    b.add("c".to_string());
    let mut seen = Vec::new();
    b.iter(|x| seen.push(x.clone()));
    assert_eq!(seen, ["c"]);
}

#[test]
fn ub35_flush_and_clean_twice_prints_nothing_more() {
    let l = loggers::open_circular_buffer(Some(Encoding::Txt), Some(5));
    loggers::fprintf(&l, "x", &mut []);
    loggers::print_newline(&l);
    loggers::fprintf(&l, "y", &mut []);
    loggers::print_newline(&l);
    let f = Fmt::buffer();
    loggers::flush_and_clean(&l, &f);
    f.print_flush();
    let first = f.contents();
    assert_eq!(first, b"x\ny\n".to_vec(), "{:?}", String::from_utf8_lossy(&first));
    loggers::flush_and_clean(&l, &f);
    f.print_flush();
    assert_eq!(f.contents(), first, "a second flush_and_clean printed {:?}", String::from_utf8_lossy(&f.contents()));
    assert_eq!(loggers::to_json(&l), Json::List(Vec::new()));
}

fn dot_edge(directives: &[Options]) -> String {
    let f = Fmt::buffer();
    let l = loggers::open_logger_from_formatter(Some(Encoding::Dot), &f);
    let g = gs::extend_logger(&l);
    gl::print_edge(&g, directives, "", "a", "b");
    loggers::flush_logger(&l);
    f.print_flush();
    String::from_utf8(f.contents()).unwrap()
}

#[test]
fn ub40_dot_edge_label_and_style_are_separated() {
    let s = dot_edge(&[Options::Label("x".into()), Options::LineStyle(Linestyle::Dotted)]);
    assert!(s.contains("[label=\"x\" style=\"dotted\"]"), "{s:?}");
    let s = dot_edge(&[Options::Label("x".into()), Options::LineStyle(Linestyle::Dashed)]);
    assert!(s.contains("[label=\"x\" style=\"dashed\"]"), "{s:?}");
    // a lone style has no separator before it
    let s = dot_edge(&[Options::LineStyle(Linestyle::Dotted)]);
    assert!(s.contains("[style=\"dotted\"]"), "{s:?}");
}
