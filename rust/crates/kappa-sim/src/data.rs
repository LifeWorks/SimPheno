//! What the simulator sends to its outputs (`core/simulation/data.ml`
//! `Data.t`), and the Kappa-syntax snapshot printer
//! (`Data.print_snapshot`, `User_graph.print_cc`).
//!
//! Phase 4b scope: the simulation produces these values exactly where
//! OCaml does (so their evaluation, and its errors, happen at the same
//! points); the runner decides what to write. Only `.ka` snapshots are
//! written so far (a later run can read them with `-mixture`); plots,
//! flux maps, species, prints and traces are Phase 5.

use kappa_ds::error::{KResult, KappaError};
use kappa_ds::loc::Loc;
use kappa_terms::primitives::DinKind;
use kappa_ds::nbr::Nbr;
use kappa_sitegraph::user_graph::{CcNode, ConnectedComponent, Links, Site};
use ocaml_compat::format::Formatter;
use std::cell::RefCell;
use std::collections::BTreeMap;

/// `Data.snapshot`
#[derive(Debug, Clone)]
pub struct Snapshot {
    pub event: i64,
    pub time: f64,
    pub agents: Vec<(i64, ConnectedComponent)>,
    pub tokens: Vec<(String, Nbr)>,
}

/// `Data.din_data` (a flux map being recorded, `Fluxmap`)
#[derive(Debug, Clone)]
pub struct DinData {
    pub kind: DinKind,
    pub start: f64,
    pub hits: Vec<i64>,
    pub fluxs: Vec<Vec<f64>>,
}

impl DinData {
    /// `Fluxmap.create_flux env counter din_kind`
    pub fn create(nb_syntactic_rules: usize, start: f64, kind: DinKind) -> DinData {
        let size = nb_syntactic_rules + 1;
        DinData { kind, start, hits: vec![0; size], fluxs: vec![vec![0.; size]; size] }
    }

    /// `Fluxmap.incr_flux_flux of_rule on_rule v flux`
    pub fn incr_flux(&mut self, of_rule: usize, on_rule: usize, v: f64) -> KResult<()> {
        let c = self
            .fluxs
            .get_mut(of_rule)
            .and_then(|r| r.get_mut(on_rule))
            .ok_or_else(KappaError::index_out_of_bounds)?;
        *c += v;
        Ok(())
    }

    /// `Fluxmap.incr_flux_hit of_rule flux`
    pub fn incr_hit(&mut self, of_rule: usize) -> KResult<()> {
        let c = self.hits.get_mut(of_rule).ok_or_else(KappaError::index_out_of_bounds)?;
        *c += 1;
        Ok(())
    }

    /// `Fluxmap.stop_flux env counter din_data` without `din_rules`
    /// (computed by the output from the model): divides by the hits in
    /// place for relative/probability maps, as OCaml does.
    pub fn stop(&mut self) {
        match self.kind {
            DinKind::Absolute => {}
            DinKind::Relative | DinKind::Probability => {
                for (i, row) in self.fluxs.iter_mut().enumerate() {
                    let h = self.hits[i];
                    for x in row.iter_mut() {
                        if h != 0 {
                            *x /= h as f64;
                        }
                    }
                }
            }
        }
    }
}

/// `Data.t` (`TraceStep`s are written by the caller of the rule
/// interpreter, see `trace`).
#[derive(Debug, Clone)]
pub enum Data {
    /// `Warning (pos, msg)`, already rendered as `Data.print_warning`
    /// prints it on a fresh `err_formatter` line (see [`render_warning`])
    Warning(Vec<u8>),
    /// A `Warning` whose OCaml printer reads the (mutable) counter: it is
    /// rendered when the warning buffer is flushed, with the counter's
    /// values at that moment (see [`CounterWarning::render`])
    CounterWarning(CounterWarning),
    /// `Snapshot (file, s)`
    Snapshot(String, Snapshot),
    /// `Print {file_line_name; file_line_text}`
    Print(Option<String>, String),
    /// `Plot values`
    Plot(Vec<Nbr>),
    /// `Species (file, time, mixture)`
    Species(String, f64, ConnectedComponent),
    /// `DIN (name, din)`: the stopped data and `din_end` (the rule names
    /// only depend on the model and are added by the output)
    Din(String, DinData, f64),
    /// `DeltaActivities (rule, [(rule', (old, new))])`
    DeltaActivities(usize, Vec<(usize, (f64, f64))>),
    /// `TraceStep step` (JSON text of `Trace.write_step`)
    TraceStep(Vec<u8>),
    /// `Log s`
    Log(String),
}

/// `Data.print_warning ?pos Format.err_formatter msg` on a fresh line.
pub fn render_warning(pos: Option<&Loc>, msg: &mut dyn FnMut(&mut Formatter)) -> Vec<u8> {
    let mut f = Formatter::new();
    let mut pr = |f: &mut Formatter| {
        f.print_string("Warning: ");
        f.open_box(0);
        msg(f);
        f.close_box();
    };
    match pos {
        Some(pos) => {
            f.open_vbox(0);
            f.print_string(pos.to_ocaml_string());
            f.print_space();
            pr(&mut f);
            f.close_box();
        }
        None => {
            f.open_box(0);
            pr(&mut f);
            f.close_box();
        }
    }
    f.print_newline();
    f.take_buffer()
}

/// A warning whose message is a plain string.
pub fn warning(pos: Option<&Loc>, msg: &str) -> Data {
    Data::Warning(render_warning(pos, &mut |f| f.print_string(msg)))
}

/// The warnings of the simulator whose OCaml closures read
/// `Counter.current_time counter`/`Counter.current_event counter` when the
/// buffered warning is printed (`Outputs.flush_warning`), not when it is
/// emitted
#[derive(Debug, Clone)]
pub enum CounterWarning {
    /// `force_rule`: "At t=%f, %a does not apply (anymore)" (the event kind text)
    NotApply(String),
    /// `$DIN` on an already tracked file: "At t=%f, e=%i: tracking DIN into
    /// \"%s\" was already on"
    DinAlreadyOn(String),
    /// "A deadlock was reached after %d events and %Es (Activity = %.5f)"
    Deadlock(f64),
}

impl CounterWarning {
    /// `Data.print_warning` of the message with the counter at `time`, `event`
    pub fn render(&self, time: f64, event: i64) -> Vec<u8> {
        use ocaml_compat::printf::{format_e, format_f};
        let msg = match self {
            CounterWarning::NotApply(what) => format!("At t={}, {} does not apply (anymore)", format_f(time, 6), what),
            CounterWarning::DinAlreadyOn(file) => {
                format!("At t={}, e={}: tracking DIN into \"{}\" was already on", format_f(time, 6), event, file)
            }
            CounterWarning::Deadlock(activity) => format!(
                "A deadlock was reached after {} events and {}s (Activity = {})",
                event,
                format_e(time, 6, true),
                format_f(*activity, 5)
            ),
        };
        render_warning(None, &mut |f| f.print_string(&msg))
    }
}

/// The output callback (`Outputs.go`).
pub type Outputs<'a> = dyn FnMut(Data) + 'a;

thread_local! {
    /// An exception escaping `Outputs.go` (a file that cannot be opened,
    /// `assert false` in `Outputs.plot_now`), set by the output callback.
    static OUTPUT_ERROR: RefCell<Option<KappaError>> = const { RefCell::new(None) };
}

/// Called by the output callback when OCaml's `Outputs.go` raises `e`.
pub fn raise_output_error(e: KappaError) {
    OUTPUT_ERROR.with(|c| {
        let mut c = c.borrow_mut();
        if c.is_none() {
            *c = Some(e);
        }
    });
}

/// Forgets a pending output error (the caller reported it itself).
pub fn clear_output_error() {
    OUTPUT_ERROR.with(|c| *c.borrow_mut() = None);
}

/// `outputs d` for an output that can fail: the exception escapes at the
/// call site, as in OCaml (the rest of the effect list, the event and its
/// lockstep line are not done).
pub fn emit(outputs: &mut Outputs, d: Data) -> KResult<()> {
    outputs(d);
    match OUTPUT_ERROR.with(|c| c.borrow_mut().take()) {
        None => Ok(()),
        Some(e) => Err(e),
    }
}

type LinkKey = ((i64, i64), i64);

struct LinkPack {
    dangling: RefCell<BTreeMap<LinkKey, BTreeMap<LinkKey, i64>>>,
    free_id: RefCell<i64>,
}

fn print_link(pack: &LinkPack, p: LinkKey, f: &mut Formatter, l: &Links) {
    match l {
        Links::Whatever => f.print_string("[#]"),
        Links::Some => f.print_string("[_]"),
        Links::Type(si, ty) => {
            f.print_string("[");
            f.print_string(si);
            f.print_string(".");
            f.print_string(ty);
            f.print_string("]");
        }
        Links::Links(l) if l.is_empty() => f.print_string("[.]"),
        Links::Links(l) => {
            let mut myself = pack.dangling.borrow().get(&p).cloned().unwrap_or_default();
            f.print_string("[");
            for (k, p2) in l.iter().enumerate() {
                if k > 0 {
                    f.print_space();
                }
                let i = if p == *p2 {
                    -1
                } else {
                    let found = pack.dangling.borrow().get(p2).and_then(|m| m.get(&p).copied());
                    match found {
                        None => {
                            let mut fi = pack.free_id.borrow_mut();
                            *fi += 1;
                            myself.insert(*p2, *fi);
                            *fi
                        }
                        Some(va) => va,
                    }
                };
                f.print_string(i.to_string());
            }
            f.print_string("]");
            pack.dangling.borrow_mut().insert(p, myself);
        }
    }
}

fn print_agent(pack: &LinkPack, node: (i64, i64), f: &mut Formatter, ag: &Option<CcNode>) {
    match ag {
        None => f.print_string("."),
        Some(ag) => {
            if let Some(i) = ag.node_id {
                f.print_string(format!("x{i}:"));
            }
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
                    Site::Port(p) => {
                        match &p.port_states {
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
                        }
                        print_link(pack, (node, id as i64), f, &p.port_links);
                    }
                }
            }
            f.close_box();
            f.print_string(")");
        }
    }
}

/// `User_graph.print_cc`
pub fn print_cc(f: &mut Formatter, mix: &ConnectedComponent) {
    let pack = LinkPack { dangling: RefCell::new(BTreeMap::new()), free_id: RefCell::new(0) };
    for (al, line) in mix.iter().enumerate() {
        for (ar, ag) in line.iter().enumerate() {
            print_agent(&pack, (al as i64, ar as i64), f, ag);
            if ar + 1 < line.len() {
                f.print_string(",");
                f.print_space();
            }
        }
        if al + 1 < mix.len() {
            f.print_string("\\");
            f.print_space();
        }
    }
}

/// `Data.print_snapshot ?uuid`
pub fn print_snapshot(f: &mut Formatter, uuid: Option<i64>, s: &Snapshot) {
    f.open_vbox(0);
    f.print_string(format!("// Snapshot [Event: {}]", s.event));
    f.print_cut();
    if let Some(u) = uuid {
        f.print_string(format!("// \"uuid\" : \"{u}\""));
        f.print_cut();
    }
    f.print_string("%def: \"T0\" \"");
    f.print_string(ocaml_compat::printf::yojson_float(s.time));
    f.print_string("\"");
    f.print_cut();
    f.print_cut();
    for (k, (i, mix)) in s.agents.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        f.open_hovbox(2);
        let n: usize = mix.iter().map(|l| l.len()).sum();
        f.print_string(format!("%init: {i} /*{n} agents*/ "));
        print_cc(f, mix);
        f.close_box();
    }
    f.print_cut();
    for (k, (na, el)) in s.tokens.iter().enumerate() {
        if k > 0 {
            f.print_space();
        }
        f.print_string(format!("%init: {} {na}", el.to_ocaml_string()));
    }
    f.close_box();
    f.print_newline();
}
