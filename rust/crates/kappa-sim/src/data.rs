//! What the simulator sends to its outputs (`core/simulation/data.ml`
//! `Data.t`), and the Kappa-syntax snapshot printer
//! (`Data.print_snapshot`, `User_graph.print_cc`).
//!
//! Phase 4b scope: the simulation produces these values exactly where
//! OCaml does (so their evaluation, and its errors, happen at the same
//! points); the runner decides what to write. Only `.ka` snapshots are
//! written so far (a later run can read them with `-mixture`); plots,
//! flux maps, species, prints and traces are Phase 5.

use kappa_ds::loc::Loc;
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

/// `Data.t` (the parts the simulator produces; flux maps and trace steps
/// are not materialised yet: Phase 5).
#[derive(Debug, Clone)]
pub enum Data {
    /// `Warning (pos, msg)` (message rendered on one line)
    Warning(Option<Loc>, String),
    /// `Snapshot (file, s)`
    Snapshot(String, Snapshot),
    /// `Print {file_line_name; file_line_text}`
    Print(Option<String>, String),
    /// `Plot values`
    Plot(Vec<Nbr>),
    /// `Species (file, time, mixture)`
    Species(String, f64, ConnectedComponent),
    /// `DIN (name, _)` (flux content not computed yet)
    Din(String),
    /// `Log s`
    Log(String),
}

/// The output callback (`Outputs.go`).
pub type Outputs<'a> = dyn FnMut(Data) + 'a;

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

/// `Data.print_snapshot` (without uuid)
pub fn print_snapshot(f: &mut Formatter, s: &Snapshot) {
    f.open_vbox(0);
    f.print_string(format!("// Snapshot [Event: {}]", s.event));
    f.print_cut();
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
