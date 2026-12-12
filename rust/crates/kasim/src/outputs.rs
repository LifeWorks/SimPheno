//! Port of `Outputs` (core/cli/outputs.ml): where the simulation's
//! `Data.t` go (plot files, `$PRINT` files, snapshots, flux maps, species,
//! the trace, the delta-activities file, `inputs.ka`), plus the snapshot
//! and flux-map printers of `Data` / `User_graph` they use.

use crate::cli_init::Failure;
use crate::kappa_files::{check_suffix, FileError, KappaFiles};
use crate::pp_svg;
use kappa_ds::nbr::Nbr;
use kappa_sim::data::{print_cc, print_snapshot, CounterWarning, Data, DinData, Snapshot};
use kappa_sitegraph::user_graph::{CcNode, ConnectedComponent, Links, Site};
use kappa_terms::primitives::DinKind;
use ocaml_compat::format::{BoxType, Formatter};
use ocaml_compat::printf::{format_f, format_g, yojson_float};
use std::fs::File;
use std::io::Write;

/// An `out_channel` with its `Format.formatter_of_out_channel`.
pub struct Chan {
    file: File,
    pub fmt: Formatter,
}

impl Chan {
    pub fn new(file: File) -> Chan {
        Chan { file, fmt: Formatter::new() }
    }

    /// Print with the formatter, then pass what it emitted to the file.
    pub fn print(&mut self, pr: impl FnOnce(&mut Formatter)) {
        pr(&mut self.fmt);
        let b = self.fmt.take_buffer();
        let _ = self.file.write_all(&b);
    }

    /// `output_string` straight to the channel
    pub fn write(&mut self, b: &[u8]) {
        let _ = self.file.write_all(b);
    }
}

/// `Model.print_ast_rule ~noCounters ~env`
pub type ActsPrinter<'a> = &'a dyn Fn(&mut Formatter, usize) -> kappa_ds::error::KResult<()>;

/// A buffered warning
enum Pending {
    Text(Vec<u8>),
    Counter(CounterWarning),
}

/// `Outputs.format` of the plot
enum Plot {
    StandBy(String, String, Vec<String>),
    Raw(Chan, bool),
    Svg(pp_svg::Store),
}

/// What `Outputs` needs from the model (computed once by the caller).
#[derive(Debug, Clone, Default)]
pub struct ModelNames {
    /// `Model.print_ast_rule ~noCounters:false ~env` for every syntactic
    /// rule `0 .. nb_syntactic_rules` (the DIN rule names)
    pub din_rules: Vec<String>,
}

/// `Outputs` global state
pub struct Outputs {
    pub files: KappaFiles,
    pub uuid: i64,
    pub names: ModelNames,
    print_desc: Vec<(String, Chan)>,
    species_desc: Vec<(String, Chan)>,
    acts: Option<(Chan, usize)>,
    empty_acts: bool,
    plot: Option<Plot>,
    trace: Option<std::io::BufWriter<File>>,
    trace_not_empty: bool,
    warning_buffer: Vec<Pending>,
    /// `(Counter.current_time, Counter.current_event)` of the simulation
    /// counter, kept up to date by the caller: what the lazily printed
    /// warnings (`Data.CounterWarning`) read when they are flushed
    pub counter_now: (f64, i64),
    inputs: Option<File>,
    /// the first error met while writing (OCaml raises it out of the
    /// simulation loop)
    pub error: Option<FileError>,
}

/// `User_graph.get_color` (colours drawn from the global `Random`, which
/// KaSim seeds with the simulation seed)
pub struct Colors {
    pub random: ocaml_compat::random::State,
    store: Vec<(String, String)>,
}

impl Colors {
    pub fn new(seed: i64) -> Colors {
        Colors { random: ocaml_compat::random::State::make(&[seed]), store: Vec::new() }
    }

    fn get(&mut self, ty: &str) -> String {
        if let Some((_, v)) = self.store.iter().find(|(k, _)| k == ty) {
            return v.clone();
        }
        // Format.sprintf "#%x%x%x" (Random.int 255) (Random.int 255)
        // (Random.int 255): arguments evaluated right to left
        let b = self.random.int(255).unwrap_or(0);
        let g = self.random.int(255).unwrap_or(0);
        let r = self.random.int(255).unwrap_or(0);
        let v = format!("#{r:x}{g:x}{b:x}");
        self.store.push((ty.to_string(), v.clone()));
        v
    }
}

impl Outputs {
    pub fn new(files: KappaFiles, uuid: i64) -> Outputs {
        Outputs {
            files,
            uuid,
            names: ModelNames::default(),
            print_desc: Vec::new(),
            species_desc: Vec::new(),
            acts: None,
            empty_acts: true,
            plot: None,
            trace: None,
            trace_not_empty: false,
            warning_buffer: Vec::new(),
            counter_now: (0., 0),
            inputs: None,
            error: None,
        }
    }

    fn fail(&mut self, e: FileError) {
        // OCaml raises out of `Outputs.go`: the simulation stops at the call
        match &e {
            FileError::Sys(m) => kappa_sim::data::raise_output_error(kappa_ds::error::KappaError::Exn(format!(
                "Sys_error({})",
                crate::cli_init::ocaml_string(m)
            ))),
            FileError::Exn(m) => kappa_sim::data::raise_output_error(kappa_ds::error::KappaError::Exn(m.clone())),
            FileError::Unix(_) => (),
        }
        if self.error.is_none() {
            self.error = Some(e);
        }
    }

    /// `Outputs.initialize activities_file trace_file plotPack env`:
    /// `trace_header` is `Trace.init_trace_file`'s text; for the
    /// activities file, `nb_syntactic_rules` and `Model.print_ast_rule
    /// ~noCounters ~env`.
    pub fn initialize(
        &mut self,
        activities: Option<(&str, usize, ActsPrinter<'_>)>,
        trace: Option<(&str, Vec<u8>)>,
        plot_pack: Option<(String, String, Vec<String>)>,
    ) -> Result<(), Failure> {
        if let Some((s, header)) = trace {
            let f = self.files.open_out(s)?;
            let mut w = std::io::BufWriter::with_capacity(65536, f);
            let _ = w.write_all(&header);
            self.trace = Some(w);
        }
        if let Some((s, nb_r, pr)) = activities {
            let f = self.files.open_out(s)?;
            let mut c = Chan::new(f);
            let mut res = Ok(());
            c.print(|f| {
                f.open_vbox(0);
                f.print_string("{");
                f.print_cut();
                f.print_string("rules:");
                f.open_box(0);
                f.print_string("[");
                for r in 0..nb_r {
                    f.print_string("\"");
                    if res.is_ok() {
                        res = pr(f, r);
                    }
                    f.print_string("\",");
                    f.print_cut();
                }
                f.print_string("\"");
                if res.is_ok() {
                    res = pr(f, nb_r);
                }
                f.print_string("\"]");
                f.close_box();
                f.print_string(",");
                f.print_cut();
                f.print_string("data:[");
                f.print_cut();
            });
            self.acts = Some((c, nb_r));
            res.map_err(Failure::Kappa)?;
        }
        if let Some((a, b, c)) = plot_pack {
            self.plot = Some(Plot::StandBy(a, b, c));
        }
        Ok(())
    }

    fn launch_plot(&mut self, filename: String, title: String, head: Vec<String>) -> Result<Plot, FileError> {
        if check_suffix(&filename, ".svg") {
            return Ok(Plot::Svg(pp_svg::Store {
                file: filename,
                title,
                descr: format!("\"uuid\" : \"{}\"", self.uuid),
                legend: head,
                points: Vec::new(),
            }));
        }
        let f = self.files.open_out(&filename)?;
        let mut c = Chan::new(f);
        let is_tsv = check_suffix(&filename, ".tsv");
        let uuid = self.uuid;
        c.print(|f| {
            if !is_tsv {
                f.print_string(format!("# {title}"));
                f.print_newline();
                f.print_string(format!("# \"uuid\" : \"{uuid}\""));
                f.print_newline();
            }
            // print_plot_legend
            f.open_hbox();
            for (i, x) in head.iter().enumerate() {
                if i > 0 {
                    f.print_string(if is_tsv { "\t" } else { "," });
                }
                f.print_string(format!("\"{x}\""));
            }
            f.close_box();
            f.print_newline();
        });
        Ok(Plot::Raw(c, is_tsv))
    }

    fn plot_now(&mut self, l: Vec<Nbr>) -> Result<(), FileError> {
        if let Some(Plot::StandBy(a, b, c)) = &self.plot {
            let (a, b, c) = (a.clone(), b.clone(), c.clone());
            let p = self.launch_plot(a, b, c)?;
            self.plot = Some(p);
        }
        match &mut self.plot {
            // OCaml: `assert false`, reached by `$PLOTENTRY` when the model
            // has no observable (no plot is opened): UB-23
            None | Some(Plot::StandBy(..)) => Err(FileError::Exn(
                "File \"core/cli/outputs.ml\", line 156, characters 12-18: Assertion failed".into(),
            )),
            Some(Plot::Raw(c, is_tsv)) => {
                let is_tsv = *is_tsv;
                c.print(|f| {
                    f.open_hbox();
                    for (i, x) in l.iter().enumerate() {
                        if i > 0 {
                            f.print_string(if is_tsv { "\t" } else { "," });
                        }
                        f.print_string(x.print_option());
                    }
                    f.close_box();
                    f.print_newline();
                });
                Ok(())
            }
            Some(Plot::Svg(s)) => {
                s.points.insert(0, l);
                Ok(())
            }
        }
    }

    fn close_plot(&mut self) -> Result<(), FileError> {
        match self.plot.take() {
            None | Some(Plot::StandBy(..)) => Ok(()),
            Some(Plot::Raw(..)) => Ok(()),
            Some(Plot::Svg(s)) => {
                let mut f = self.files.open_out(&s.file)?;
                let _ = f.write_all(&pp_svg::render(&s));
                Ok(())
            }
        }
    }

    fn close_trace(&mut self) {
        if let Some(mut d) = self.trace.take() {
            let _ = d.write_all(b"]\n}\n");
            let _ = d.flush();
        }
    }

    fn close_activities(&mut self) {
        if let Some((mut c, _)) = self.acts.take() {
            c.print(|f| {
                f.print_cut();
                f.print_string("]}");
                f.close_box();
                f.print_newline();
            });
        }
    }

    fn output_activities(&mut self, r: usize, flux: &[(usize, (f64, f64))]) {
        let first = self.empty_acts;
        if let Some((c, last)) = &mut self.acts {
            let last = *last;
            c.print(|f| {
                if !first {
                    f.print_string(",");
                    f.print_cut();
                }
                f.open_box(0);
                f.print_string(format!("[{r}"));
                for i in 0..=last {
                    let (k, k2) = flux.iter().find(|(j, _)| *j == i).map_or((0., 0.), |(_, v)| *v);
                    f.print_string(format!(",{}", format_f(k2 - k, 6)));
                }
                f.print_string("]");
                f.close_box();
            });
            self.empty_acts = false;
        }
    }

    /// `Outputs.flush_warning ()`
    pub fn flush_warning(&mut self) {
        let (t, e) = self.counter_now;
        for w in self.warning_buffer.drain(..) {
            match w {
                Pending::Text(w) => ocaml_compat::stdio::print_err(&w),
                Pending::Counter(c) => ocaml_compat::stdio::print_err(c.render(t, e)),
            }
        }
    }

    /// Buffer a rendered warning (`Data.Warning`).
    pub fn warning(&mut self, w: Vec<u8>) {
        self.warning_buffer.push(Pending::Text(w));
    }

    fn close_input(&mut self, event: Option<i64>) {
        if let Some(mut f) = self.inputs.take() {
            if let Some(e) = event {
                let _ = f.write_all(format!("\n%mod: [E] = {e} do $STOP;\n").as_bytes());
            }
        }
    }

    /// `Outputs.close ?event ()`
    pub fn close(&mut self, event: Option<i64>) -> Result<(), FileError> {
        let r = self.close_plot();
        self.close_trace();
        self.close_activities();
        self.flush_warning();
        self.close_input(event);
        self.print_desc.clear();
        self.species_desc.clear();
        r
    }

    /// `Outputs.initial_inputs conf env init ~filename` with the text of
    /// `Data.print_initial_inputs ~uuid` already rendered
    pub fn initial_inputs(&mut self, filename: &str, text: &[u8]) -> Result<(), FileError> {
        let mut f = self.files.open_out_fresh(filename, &[], "", ".ka")?;
        let _ = f.write_all(text);
        self.inputs = Some(f);
        Ok(())
    }

    /// The `inputs.ka` channel (`Outputs.input_modifications`)
    pub fn inputs_mut(&mut self) -> Option<&mut File> {
        self.inputs.as_mut()
    }

    fn get_desc<'a>(files: &KappaFiles, tbl: &'a mut Vec<(String, Chan)>, file: &str) -> Result<&'a mut Chan, FileError> {
        match tbl.iter().position(|(n, _)| n == file) {
            Some(i) => Ok(&mut tbl[i].1),
            None => {
                let f = files.open_out(file)?;
                tbl.push((file.to_string(), Chan::new(f)));
                let n = tbl.len() - 1;
                Ok(&mut tbl[n].1)
            }
        }
    }

    fn snapshot(&mut self, colors: &mut Colors, file: &str, s: &Snapshot) -> Result<(), FileError> {
        let uuid = self.uuid;
        let (ext, body): (&str, Vec<u8>) = if check_suffix(file, ".dot") {
            let mut f = Formatter::new();
            print_dot_snapshot(&mut f, colors, Some(uuid), s);
            (".dot", f.take_buffer())
        } else if check_suffix(file, ".json") {
            (".json", ocaml_compat::ostr::into_bytes(write_snapshot(s)))
        } else {
            let mut f = Formatter::new();
            print_snapshot(&mut f, Some(uuid), s);
            (".ka", f.take_buffer())
        };
        let mut d = self.files.open_out_fresh(file, &[], &s.event.to_string(), ext)?;
        let _ = d.write_all(&body);
        Ok(())
    }

    fn output_flux(&mut self, din_name: &str, d: &DinData, end: f64) -> Result<(), FileError> {
        let name = if din_name.is_empty() { self.files.flux_file.clone() } else { din_name.to_string() };
        if name.is_empty() {
            return Ok(());
        }
        let body = if check_suffix(din_name, ".html") {
            let mut f = Formatter::new();
            print_html_din(&mut f, &self.names.din_rules, d, end);
            f.print_flush();
            f.take_buffer()
        } else if check_suffix(din_name, ".json") {
            ocaml_compat::ostr::into_bytes(write_din(&self.names.din_rules, d, end))
        } else {
            let mut f = Formatter::new();
            print_dot_din(&mut f, Some(self.uuid), &self.names.din_rules, d);
            f.print_flush();
            f.take_buffer()
        };
        let mut f = self.files.open_out(&name)?;
        let _ = f.write_all(&body);
        Ok(())
    }

    /// `Outputs.go`
    pub fn go(&mut self, colors: &mut Colors, d: Data) {
        let r = match d {
            Data::Snapshot(f, s) => self.snapshot(colors, &f, &s),
            Data::Din(n, f, end) => self.output_flux(&n, &f, end),
            Data::DeltaActivities(r, flux) => {
                self.output_activities(r, &flux);
                Ok(())
            }
            Data::Plot(x) => self.plot_now(x),
            Data::Print(None, text) => {
                ocaml_compat::stdio::print_out(format!("{text}\n"));
                Ok(())
            }
            Data::Print(Some(file), text) => match Self::get_desc(&self.files, &mut self.print_desc, &file) {
                Ok(c) => {
                    c.print(|f| {
                        f.print_string(&text);
                        f.print_newline();
                    });
                    Ok(())
                }
                Err(e) => Err(e),
            },
            Data::Log(s) => {
                ocaml_compat::stdio::with_out(|f| {
                    f.print_string(&s);
                    f.print_newline();
                });
                Ok(())
            }
            Data::Warning(w) => {
                self.warning_buffer.push(Pending::Text(w));
                Ok(())
            }
            Data::CounterWarning(c) => {
                self.warning_buffer.push(Pending::Counter(c));
                Ok(())
            }
            Data::TraceStep(step) => {
                if let Some(d) = &mut self.trace {
                    if self.trace_not_empty {
                        let _ = d.write_all(b",");
                    } else {
                        self.trace_not_empty = true;
                    }
                    let _ = d.write_all(&step);
                }
                Ok(())
            }
            Data::Species(file, time, mixture) => match Self::get_desc(&self.files, &mut self.species_desc, &file) {
                Ok(c) => {
                    c.print(|f| {
                        f.print_string(format!("{}: ", format_g(time, 6, false)));
                        f.open_hbox();
                        print_cc(f, &mixture);
                        f.close_box();
                        f.print_newline();
                    });
                    Ok(())
                }
                Err(e) => Err(e),
            },
        };
        if let Err(e) = r {
            self.fail(e);
        }
    }
}

// ---------------------------------------------------------------------
// User_graph.print_dot_cc, Data.print_dot_snapshot, Data.write_snapshot
// ---------------------------------------------------------------------

/// `User_graph.print_agent false None` (no links, no ids)
fn print_agent_nolink(f: &mut Formatter, ag: &CcNode) {
    f.print_string(&ag.node_type);
    f.print_string("(");
    f.open_hbox();
    for (id, si) in ag.node_sites.iter().enumerate() {
        if id > 0 {
            f.print_space();
        }
        f.print_string(&si.site_name);
        match &si.site_type {
            Site::Counter(i) => f.print_string(format!("{{={i}}}")),
            Site::Port(p) => match &p.port_states {
                None => f.print_string("{#}"),
                Some(l) if l.is_empty() => {}
                Some(l) => {
                    f.print_string("{");
                    for (k, s) in l.iter().enumerate() {
                        if k > 0 {
                            f.print_space();
                        }
                        f.print_string(s);
                    }
                    f.print_string("}");
                }
            },
        }
    }
    f.close_box();
    f.print_string(")");
}

/// `User_graph.print_dot_cc nb_cc f mix`
fn print_dot_cc(f: &mut Formatter, colors: &mut Colors, nb_cc: usize, mix: &ConnectedComponent) {
    for (il, line) in mix.iter().enumerate() {
        for (ir, ag) in line.iter().enumerate() {
            if let Some(ag) = ag {
                let color = colors.get(&ag.node_type);
                f.print_string(format!("node{nb_cc}_{il}_{ir} [label = \""));
                f.open_hbox();
                print_agent_nolink(f, ag);
                f.close_box();
                f.print_string(format!("\", color = \"{color}\", style=filled];"));
                f.print_cut();
                f.print_string(format!("node{nb_cc}_{il}_{ir} -> counter{nb_cc} [style=invis];"));
                f.print_cut();
            }
        }
    }
    for (al, line) in mix.iter().enumerate() {
        for (ar, ag) in line.iter().enumerate() {
            let Some(ag) = ag else { continue };
            for (s, si) in ag.node_sites.iter().enumerate() {
                let Site::Port(p) = &si.site_type else { continue };
                let Links::Links(links) = &p.port_links else { continue };
                for ((al2, ar2), s2) in links {
                    let (al2u, ar2u, s2u) = (*al2 as usize, *ar2 as usize, *s2 as usize);
                    if al < al2u || (al == al2u && (ar < ar2u || (ar == ar2u && s < s2u))) {
                        if let Some(Some(ag2)) = mix.get(al2u).and_then(|l| l.get(ar2u)) {
                            let n2 = ag2.node_sites.get(s2u).map_or("", |x| x.site_name.as_str());
                            f.print_string(format!(
                                "node{nb_cc}_{al}_{ar} -> node{nb_cc}_{al2}_{ar2} [taillabel=\"{}\", headlabel=\"{n2}\", dir=none];",
                                si.site_name
                            ));
                            f.print_cut();
                        }
                    }
                }
            }
        }
    }
}

/// `Data.print_dot_snapshot ~uuid f s`
pub fn print_dot_snapshot(f: &mut Formatter, colors: &mut Colors, uuid: Option<i64>, s: &Snapshot) {
    f.open_vbox(0);
    f.print_string(format!("// Snapshot [Event: {}]", s.event));
    f.print_cut();
    if let Some(uuid) = uuid {
        f.print_string(format!("// \"uuid\" : \"{uuid}\""));
        f.print_cut();
    }
    f.print_string("digraph G{");
    f.print_cut();
    for (i, (nb, mix)) in s.agents.iter().enumerate() {
        if i > 0 {
            f.print_cut();
        }
        f.open_box_gen(2, BoxType::VBox);
        f.print_string(format!("subgraph cluster{i}{{"));
        f.print_cut();
        f.print_string(format!("counter{i} [label = \"{nb} instance(s)\", shape=none];"));
        f.print_cut();
        print_dot_cc(f, colors, i, mix);
        f.print_string("}");
        f.close_box();
    }
    f.print_cut();
    for (i, (na, el)) in s.tokens.iter().enumerate() {
        if i > 0 {
            f.print_cut();
        }
        f.print_string(format!("token_{i} [label = \"{na} ({})\" , shape=none]", el.to_ocaml_string()));
    }
    f.print_string("}");
    f.close_box();
    f.print_newline();
}

/// `Data.write_snapshot`
pub fn write_snapshot(s: &Snapshot) -> String {
    let mut ob = String::from("{\"snapshot_event\":");
    ob.push_str(&s.event.to_string());
    ob.push_str(",\"snapshot_time\":");
    ob.push_str(&yojson_float(s.time));
    ob.push_str(",\"snapshot_agents\":[");
    for (k, (i, cc)) in s.agents.iter().enumerate() {
        if k > 0 {
            ob.push(',');
        }
        ob.push('[');
        ob.push_str(&i.to_string());
        ob.push(',');
        kappa_sitegraph::user_graph::write_connected_component(&mut ob, cc);
        ob.push(']');
    }
    ob.push_str("],\"snapshot_tokens\":[");
    for (k, (na, el)) in s.tokens.iter().enumerate() {
        if k > 0 {
            ob.push(',');
        }
        ob.push('[');
        kappa_ds::json::Json::String(na.clone()).write(&mut ob);
        ob.push(',');
        ob.push_str(&el.to_json_string());
        ob.push(']');
    }
    ob.push_str("]}");
    ob
}

// ---------------------------------------------------------------------
// Flux maps (Data.print_dot_din, write_din, print_html_din)
// ---------------------------------------------------------------------

/// `Data.print_dot_din ~uuid desc flux`
pub fn print_dot_din(f: &mut Formatter, uuid: Option<i64>, rules: &[String], d: &DinData) {
    f.open_vbox(0);
    if let Some(uuid) = uuid {
        f.print_string(format!("// \"uuid\" : \"{uuid}\","));
        f.print_cut();
    }
    f.print_string("digraph G{ label=\"Dynamic influence network\" ; labelloc=\"t\" ; ");
    f.print_string("node [shape=box,style=filled,fillcolor=lightskyblue]");
    f.print_cut();
    let name = |i: usize| rules.get(i).map_or("", |s| s.as_str());
    for (s, row) in d.fluxs.iter().enumerate() {
        for (dd, v) in row.iter().enumerate() {
            let v = *v;
            if v != 0. {
                let (color, arrowhead) = if v < 0. { ("red3", "tee") } else { ("green3", "normal") };
                f.open_hbox();
                f.print_string(format!(
                    "\"{}\" -> \"{}\" [weight={},label=\"{}\",color={color},arrowhead={arrowhead}];",
                    name(s),
                    name(dd),
                    ocaml_compat::int63::int_of_float(v).wrapping_abs(),
                    format_f(v, 3)
                ));
                f.close_box();
                f.print_cut();
            }
        }
    }
    f.print_string("}");
    f.close_box();
    f.print_newline();
}

/// `Primitives.write_din_kind`
fn din_kind_json(k: DinKind) -> &'static str {
    match k {
        DinKind::Absolute => "\"ABSOLUTE\"",
        DinKind::Relative => "\"RELATIVE\"",
        DinKind::Probability => "\"PROBABILITY\"",
    }
}

/// `Data.write_din`
pub fn write_din(rules: &[String], d: &DinData, end: f64) -> String {
    let mut ob = String::from("{\"din_kind\":");
    ob.push_str(din_kind_json(d.kind));
    ob.push_str(",\"din_start\":");
    ob.push_str(&yojson_float(d.start));
    ob.push_str(",\"din_end\":");
    ob.push_str(&yojson_float(end));
    ob.push_str(",\"din_rules\":[");
    for (k, r) in rules.iter().enumerate() {
        if k > 0 {
            ob.push(',');
        }
        kappa_ds::json::Json::String(r.clone()).write(&mut ob);
    }
    ob.push_str("],\"din_hits\":[");
    for (k, h) in d.hits.iter().enumerate() {
        if k > 0 {
            ob.push(',');
        }
        ob.push_str(&h.to_string());
    }
    ob.push_str("],\"din_fluxs\":[");
    for (k, row) in d.fluxs.iter().enumerate() {
        if k > 0 {
            ob.push(',');
        }
        ob.push('[');
        for (j, x) in row.iter().enumerate() {
            if j > 0 {
                ob.push(',');
            }
            ob.push_str(&yojson_float(*x));
        }
        ob.push(']');
    }
    ob.push_str("]}");
    ob
}

// raw bytes (OCaml includes the files as strings; they hold UTF-8)
const COMMON_JS: &[u8] = include_bytes!("../../../../gui/js_lib/viz/common.js");
const FLUX_JS: &[u8] = include_bytes!("../../../../gui/js_lib/flux.js");

/// `Pp_html.graph_page` + `Data.print_html_din`
pub fn print_html_din(f: &mut Formatter, rules: &[String], d: &DinData, end: f64) {
    let title = |f: &mut Formatter| f.print_string("Dynamic influence map");
    let deps = ["http://d3js.org/d3.v4.min.js", "https://code.jquery.com/jquery-3.3.1.min.js"];
    f.open_vbox(0);
    f.print_string("<!doctype html>");
    f.print_cut();
    f.print_cut();
    f.print_string("<html>");
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("<head>");
    f.print_cut();
    f.print_string("<meta charset=\"utf-8\">");
    f.print_cut();
    f.print_string("<title>");
    title(f);
    f.print_string("</title>");
    f.print_cut();
    // Pp.list ~trailing:Pp.space Pp.space dependency: a space after each
    for t in deps {
        f.print_string(format!("<script src=\"{t}\" charset=\"utf-8\"></script>"));
        f.print_space();
    }
    // header
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("<style>");
    f.print_cut();
    f.print_string(".chord path {");
    f.print_space();
    f.print_string("fill-opacity: .67;");
    f.print_space();
    f.print_string("stroke: #000;");
    f.print_space();
    f.print_string("stroke-width: .5px;");
    f.print_space();
    f.print_string("}");
    f.close_box();
    f.print_cut();
    f.print_string("</style>");
    f.close_box();
    f.print_cut();
    f.print_string("</head>");
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("<body>");
    f.print_cut();
    f.print_string("<div class=\"container\">");
    f.print_cut();
    f.print_string("<h1>");
    f.open_box(0);
    title(f);
    f.print_cut();
    f.print_string("<small>");
    f.print_string(
        "between t = <span id=\"begin_time\"></span>s and t = <span id=\"end_time\"></span>s (<span id=\"nb_events\"></span> events)",
    );
    f.print_string("</small>");
    f.close_box();
    f.print_string("</h1>");
    f.print_cut();
    // core
    f.print_string("<div id=\"flux_container\"></div>");
    f.print_cut();
    f.open_box_gen(2, BoxType::HvBox);
    f.print_string("<form>");
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("<div class=\"form-group\">");
    f.print_cut();
    f.print_string("<label for=\"correction\">Correction</label>");
    f.print_cut();
    f.print_string("<select id=\"select_correction\" class=\"form-control\" id=\"correction\">");
    f.print_cut();
    f.print_string("<option value=\"none\">None</option>");
    f.print_cut();
    f.print_string("<option value=\"hits\">Rule occurences</option>");
    f.print_cut();
    f.print_string("<option value=\"time\">Time</option>");
    f.close_box();
    f.print_cut();
    f.print_string("</select>");
    f.print_cut();
    f.print_string("</div>");
    f.print_cut();
    f.print_string("<input id=\"toggle_selected_rules\" type=\"button\" value=\"Toggle selected rules\">");
    f.print_cut();
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("<label class=\"checkbox-inline\">");
    f.print_cut();
    f.print_string("<input id=\"checkbox_self_influence\" type=\"checkbox\">");
    f.print_cut();
    f.print_string("Rules self influence");
    f.close_box();
    f.print_cut();
    f.print_string("</label>");
    f.close_box();
    f.print_cut();
    f.print_string("</form>");
    f.print_cut();
    f.print_string("<form id=\"menu\"></form>");
    f.print_cut();
    for js in [COMMON_JS, FLUX_JS] {
        f.open_box_gen(2, BoxType::VBox);
        f.print_string("<script>");
        f.print_cut();
        f.print_string(js);
        f.print_cut();
        f.print_string("</script>");
        f.close_box();
        f.print_cut();
    }
    f.open_box_gen(2, BoxType::VBox);
    f.print_string("<script>");
    f.print_cut();
    f.print_string("\"use strict\"");
    f.print_cut();
    f.open_box(0);
    f.print_string("var flux =");
    f.print_space();
    f.print_string(format!("{};", write_din(rules, d, end)));
    f.close_box();
    f.print_cut();
    f.print_string("var ids = {");
    f.open_box(0);
    f.print_cut();
    for (k, v, last) in [
        ("beginTimeId", "begin_time", false),
        ("endTimeId", "end_time", false),
        ("selectCorrectionId", "select_correction", false),
        ("nbEventsId", "nb_events", false),
        ("rulesCheckboxesId", "menu", false),
        ("toggleRulesId", "toggle_selected_rules", false),
        ("checkboxSelfInfluenceId", "checkbox_self_influence", true),
    ] {
        if last {
            f.print_string(format!("\"{k}\" : \"{v}\"}};"));
            f.close_box();
            f.print_space();
        } else {
            f.print_string(format!("\"{k}\" : \"{v}\","));
            f.print_space();
        }
    }
    f.print_string("window.onload = function(){ ");
    f.open_box(0);
    f.print_cut();
    f.print_string("var flux_map = new fluxMap(ids);");
    f.print_space();
    f.print_string("flux_map.setFlux(flux); }; ");
    f.close_box();
    f.print_cut();
    f.close_box();
    f.print_cut();
    f.print_string("</script>");
    // end of core
    f.print_cut();
    f.print_string("</div>");
    f.close_box();
    f.print_cut();
    f.print_string("</body>");
    f.print_cut();
    f.print_string("</html>");
    f.close_box();
    f.print_newline();
}
