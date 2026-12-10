//! Port of `Pp_svg` (core/cli/pp_svg.ml): the SVG plot written at the end
//! of the simulation when the plot file ends in `.svg`.

use kappa_ds::nbr::Nbr;
use ocaml_compat::format::{BoxType, Formatter};
use ocaml_compat::printf::{format_f, format_g};

/// `Pp_svg.store`
#[derive(Debug, Clone)]
pub struct Store {
    pub file: String,
    pub title: String,
    pub descr: String,
    pub legend: Vec<String>,
    /// most recent first, as OCaml's list
    pub points: Vec<Vec<Nbr>>,
}

const COLORS: [&str; 4] = ["peru", "blue", "purple", "green"];
const STYLES: [&str; 3] = ["point", "plus", "cross"];

fn p(f: &mut Formatter, s: &str) {
    // literal format text: `@,` `@ ` `@[` `@]` are written by the callers
    f.print_string(s);
}

fn style(f: &mut Formatter) {
    p(f, "<style type=\"text/css\" >");
    f.print_cut();
    p(f, "<![CDATA[");
    f.print_cut();
    for id in ["#legend text", "#axis_t text", "#axis_va text"] {
        f.open_box_gen(2, BoxType::HvBox);
        p(f, &format!("{id} {{"));
        f.print_cut();
        p(f, if id == "#axis_t text" { "text-anchor:middle;" } else { "text-anchor:end;" });
        f.print_space();
        p(f, if id == "#axis_t text" { "baseline-shift:-1em;" } else { "baseline-shift:-.4em;" });
        f.print_cut();
        p(f, "}");
        f.close_box();
        f.print_cut();
    }
    f.open_box_gen(2, BoxType::HvBox);
    p(f, "#axes {");
    f.print_cut();
    p(f, "color:black;");
    f.print_cut();
    p(f, "stroke:currentColor;");
    f.print_cut();
    p(f, "stroke-size:1px;");
    f.print_cut();
    p(f, "}");
    f.close_box();
    f.print_cut();
    f.open_box_gen(2, BoxType::HvBox);
    p(f, "#axes text {");
    f.print_cut();
    p(f, "stroke:none;");
    f.print_cut();
    p(f, "fill:currentColor;");
    f.print_cut();
    p(f, "}");
    f.close_box();
    f.print_cut();
    p(f, "]]>");
    f.print_cut();
    p(f, "</style>");
    f.print_cut();
    f.print_cut();
}

fn defs(f: &mut Formatter) {
    p(f, "<defs>");
    f.print_cut();
    p(f, "<path id=\"plus\" class=\"point\" stroke=\"currentColor\"");
    p(f, " d=\"M-3.5,0 h7 M0,-3.5 v7\"/>");
    f.print_cut();
    p(f, "<path id=\"cross\" class=\"point\" stroke=\"currentColor\"");
    p(f, " d=\"M-3.5,-3.5 L3.5,3.5 M3.5,-3.5 L-3.5,3.5\"/>");
    f.print_cut();
    p(f, "<circle id=\"point\" class=\"point\" r=\"2.5\"");
    p(f, " stroke=\"none\" fill=\"currentColor\"/>");
    f.print_cut();
    p(f, "</defs>");
    f.print_cut();
    f.print_cut();
}

fn legend(w: i64, f: &mut Formatter, a: &[String]) {
    f.open_box_gen(2, BoxType::HvBox);
    p(f, "<g id=\"legend\">");
    f.print_cut();
    // Pp.array Pp.cut pp_line
    for (i2, s) in a.iter().enumerate() {
        let i2 = i2 as i64;
        if i2 > 0 {
            let i = i2 - 1;
            f.open_hbox();
            p(f, &format!("<text x=\"{}\" y=\"{}\">{s}</text>", w - 15, 10 + i * 15));
            f.close_box();
            f.print_cut();
            p(
                f,
                &format!(
                    "<use xlink:href=\"#{}\" style=\"color:{}\" x=\"{}\" y=\"{}\"/>",
                    STYLES[(i2 % 3) as usize],
                    COLORS[(i2 % 4) as usize],
                    w - 7,
                    10 + i * 15
                ),
            );
        }
        if (i2 as usize) + 1 < a.len() {
            f.print_cut();
        }
    }
    f.close_box();
    f.print_cut();
    p(f, "</g>");
    f.print_cut();
    f.print_cut();
}

fn get_limits(l: &[Vec<Nbr>]) -> (f64, f64, f64) {
    let dummy = (0., -1., 1.);
    match l.first() {
        None => dummy,
        Some(va) if va.len() < 2 => dummy,
        Some(_) => {
            let (mut t_max, mut va_min, mut va_max) = (0., f64::INFINITY, 0.);
            for va in l {
                let t = va.first().and_then(|x| x.to_float()).unwrap_or(0.);
                t_max = ocaml_max(t, t_max);
                for (i, x) in va.iter().enumerate() {
                    if let (Some(x), true) = (x.to_float(), i != 0) {
                        va_min = ocaml_min(va_min, x);
                    }
                }
                for (i, x) in va.iter().enumerate() {
                    if let (Some(x), true) = (x.to_float(), i != 0) {
                        va_max = ocaml_max(va_max, x);
                    }
                }
            }
            if va_min == va_max {
                (t_max, va_min - 1., va_max + 1.)
            } else {
                (t_max, ocaml_min(va_min, 0.), va_max)
            }
        }
    }
}

/// `Stdlib.min` (polymorphic compare: `if a <= b then a else b`)
fn ocaml_min(a: f64, b: f64) -> f64 {
    if a <= b {
        a
    } else {
        b
    }
}

/// `Stdlib.max` (`if a >= b then a else b`)
fn ocaml_max(a: f64, b: f64) -> f64 {
    if a >= b {
        a
    } else {
        b
    }
}

type Frame = ((f64, f64, f64), (i64, i64, i64, i64));

fn draw_in_data(fr: Frame, x: Nbr, y: Nbr) -> Option<(f64, f64)> {
    let ((t_max, va_min, va_max), (zero_w, zero_h, draw_w, draw_h)) = fr;
    let delta_va = va_max - va_min;
    let y2 = y.to_float()?;
    Some((
        zero_w as f64 + (x.to_float().unwrap_or(0.) * draw_w as f64 / t_max),
        zero_h as f64 - ((y2 - va_min) * draw_h as f64 / delta_va),
    ))
}

fn graduation_step(draw_l: i64, min_grad_l: i64, va_min: f64, va_max: f64) -> (f64, i64, f64, f64) {
    let nbr_delta = va_max - va_min;
    let delta_va = if nbr_delta == 0. { 1. } else { nbr_delta };
    let nb_grad = (draw_l as f64 / min_grad_l as f64).ceil();
    let exact_step = delta_va / nb_grad;
    let delta_grad = 10f64.powf(exact_step.log10());
    let va_min2 = delta_grad * (va_min / exact_step).floor();
    let va_max2 = if nbr_delta == 0. { va_min2 + 1. } else { delta_grad * (va_max / exact_step).ceil() };
    (va_min2, ocaml_compat::int63::int_of_float(nb_grad), delta_grad, va_max2)
}

fn axis(size: (i64, i64), border: (i64, i64, i64), f: &mut Formatter, l: &[Vec<Nbr>]) -> Frame {
    let (w, h) = size;
    let (b_op, b_w, b_h) = border;
    let (t_max, va_min, va_max) = get_limits(l);
    let data_w = w - (b_op + b_w);
    let data_h = h - (b_op + b_h);
    let (_, nb_w, grad_w, t_max2) = graduation_step(data_w, b_w, 0., t_max);
    let (va_min2, nb_h, grad_h, va_max2) = graduation_step(data_h, b_w, va_min, va_max);
    let fr: Frame = ((t_max2, va_min2, va_max2), (b_w, h - b_h, data_w, data_h));
    p(f, "<g id=\"axes\">");
    f.print_cut();
    f.open_box_gen(2, BoxType::HvBox);
    p(f, "<g id=\"axis_va\">");
    f.print_cut();
    p(f, "<title>Observable values</title>");
    f.print_cut();
    f.open_box_gen(0, BoxType::Box);
    p(f, &format!("<path d=\"M {b_w},{b_op} L {b_w},{}\"/>", data_h + b_op));
    f.close_box();
    f.print_cut();
    for i in 0..nb_h + 1 {
        let v = grad_h * i as f64;
        if let Some((x, y)) = draw_in_data(fr, Nbr::I(0), Nbr::F(v)) {
            p(f, &format!("<text x=\"{}\" y=\"{}\">{}</text>", format_f(x - 8., 6), format_f(y, 6), format_g(v, 3, false)));
            f.print_cut();
            p(
                f,
                &format!(
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
                    format_f(x - 5., 6),
                    format_f(y, 6),
                    format_f(x + 5., 6),
                    format_f(y, 6)
                ),
            );
            f.print_cut();
        }
    }
    f.close_box();
    p(f, "</g>");
    f.print_cut();
    f.open_box_gen(2, BoxType::HvBox);
    p(f, "<g id=\"axis_t\">");
    f.print_cut();
    p(f, "<title>Time (arbitrary unit)</title>");
    f.print_cut();
    f.open_box_gen(0, BoxType::Box);
    p(f, &format!("<path d=\"M {b_w},{} L {},{}\"/>", h - b_h, w - b_op, h - b_h));
    f.close_box();
    f.print_cut();
    for i in 0..nb_w + 1 {
        let v = grad_w * i as f64;
        if let Some((x, y)) = draw_in_data(fr, Nbr::F(v), Nbr::F(va_min2)) {
            p(f, &format!("<text x=\"{}\" y=\"{}\">{}</text>", format_f(x, 6), format_f(y + 8., 6), format_g(v, 3, false)));
            f.print_cut();
            p(
                f,
                &format!(
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\"/>",
                    format_f(x, 6),
                    format_f(y - 5., 6),
                    format_f(x, 6),
                    format_f(y + 5., 6)
                ),
            );
            f.print_cut();
        }
    }
    f.close_box();
    p(f, "</g>");
    f.print_cut();
    p(f, "</g>");
    f.print_cut();
    f.print_cut();
    fr
}

fn data(fr: Frame, l: &[String], f: &mut Formatter, pts: &[Vec<Nbr>]) {
    p(f, "<g id=\"data\">");
    f.print_cut();
    for (i, s) in l.iter().enumerate() {
        if i > 0 {
            f.open_box_gen(2, BoxType::HvBox);
            p(f, &format!("<g id=\"data_{}\" style=\"color:{}\">", i - 1, COLORS[i % 4]));
            f.print_cut();
            for e in pts {
                let (t, va) = (e.first().copied().unwrap_or(Nbr::I(0)), e.get(i).copied().unwrap_or(Nbr::I(0)));
                if let Some((x, y)) = draw_in_data(fr, t, va) {
                    f.open_box_gen(0, BoxType::Box);
                    p(f, &format!("<use xlink:href=\"#{}\" x=\"{}\" y=\"{}\">", STYLES[i % 3], format_f(x, 6), format_f(y, 6)));
                    f.print_cut();
                    p(f, &format!("<title>{s} t={} v={}</title>", t.pretty(), va.to_ocaml_string()));
                    f.print_cut();
                    p(f, "</use>");
                    f.close_box();
                    f.print_cut();
                }
            }
            f.close_box();
            p(f, "</g>");
            f.print_cut();
        }
    }
    p(f, "</g>");
    f.print_cut();
    f.print_cut();
}

fn draw(size: (i64, i64), border: (i64, i64, i64), f: &mut Formatter, s: &Store) {
    let (w, h) = size;
    f.open_box_gen(0, BoxType::Box);
    p(f, "<svg");
    f.print_space();
    p(f, "xmlns=\"http://www.w3.org/2000/svg\"");
    f.print_space();
    p(f, "xmlns:xlink=\"http://www.w3.org/1999/xlink\"");
    f.print_space();
    p(f, &format!("width=\"{w}\""));
    f.print_space();
    p(f, &format!("height=\"{h}\">"));
    f.close_box();
    f.print_cut();
    p(f, &format!("<title>{}</title>", s.title));
    f.print_cut();
    p(f, &format!("<descr>{}</descr>", s.descr));
    f.print_cut();
    f.print_cut();
    style(f);
    defs(f);
    let fr = axis(size, border, f, &s.points);
    legend(w, f, &s.legend);
    data(fr, &s.legend, f, &s.points);
    p(f, "</svg>");
}

/// `Pp_svg.to_file s`: the file contents (`new_file` + `draw` +
/// `close_file`)
pub fn render(s: &Store) -> Vec<u8> {
    let mut f = Formatter::new();
    f.open_vbox(0);
    p(&mut f, "<?xml version=\"1.0\"?>");
    f.print_cut();
    f.open_box_gen(0, BoxType::Box);
    p(&mut f, "<!DOCTYPE");
    f.print_space();
    p(&mut f, "svg");
    f.print_space();
    p(&mut f, "PUBLIC");
    f.print_space();
    p(&mut f, "\"-//W3C//DTD SVG 1.1//EN\"");
    f.print_space();
    p(&mut f, "\"http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd\">");
    f.close_box();
    f.print_cut();
    f.print_cut();
    draw((800, 600), (10, 70, 25), &mut f, s);
    f.close_box();
    f.print_newline();
    f.take_buffer()
}
