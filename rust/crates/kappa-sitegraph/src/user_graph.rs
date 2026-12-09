//! Port of the types and the JSON writer of `User_graph`
//! (core/siteGraphs/user_graph.ml), the user-facing form of snapshots and
//! species. Printers (`print_cc`, `print_dot_cc`) and the reader come with
//! the outputs (Phase 5).

use kappa_ds::json::Json;

/// `User_graph.links`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Links {
    Links(Vec<((i64, i64), i64)>),
    Whatever,
    Some,
    Type(String, String),
}

/// `User_graph.cc_port`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcPort {
    pub port_links: Links,
    /// `None` means WHATEVER
    pub port_states: Option<Vec<String>>,
}

/// `User_graph.site`
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Site {
    Port(CcPort),
    Counter(i64),
}

/// `User_graph.cc_site`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcSite {
    pub site_name: String,
    pub site_type: Site,
}

/// `User_graph.cc_node`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CcNode {
    pub node_type: String,
    pub node_id: Option<i64>,
    pub node_sites: Vec<CcSite>,
}

/// `User_graph.connected_component`
pub type ConnectedComponent = Vec<Vec<Option<CcNode>>>;

fn write_string(ob: &mut String, s: &str) {
    Json::String(s.to_string()).write(ob);
}

fn write_cc_port(ob: &mut String, p: &CcPort) {
    ob.push('{');
    write_string(ob, "port_links");
    ob.push(':');
    match &p.port_links {
        Links::Whatever => ob.push_str("null"),
        Links::Some => ob.push_str("true"),
        Links::Type(si, ty) => {
            // written raw, without escaping (as OCaml does)
            ob.push_str("{\"site_name\":\"");
            ob.push_str(si);
            ob.push_str("\",\"agent_type\":\"");
            ob.push_str(ty);
            ob.push_str("\"}");
        }
        Links::Links(l) => {
            ob.push('[');
            for (k, ((a, b), c)) in l.iter().enumerate() {
                if k > 0 {
                    ob.push(',');
                }
                ob.push_str(&format!("[[{a},{b}],{c}]"));
            }
            ob.push(']');
        }
    }
    ob.push(',');
    write_string(ob, "port_states");
    ob.push(':');
    match &p.port_states {
        None => ob.push_str("null"),
        Some(l) => {
            ob.push('[');
            for (k, s) in l.iter().enumerate() {
                if k > 0 {
                    ob.push(',');
                }
                write_string(ob, s);
            }
            ob.push(']');
        }
    }
    ob.push('}');
}

fn write_cc_site(ob: &mut String, f: &CcSite) {
    ob.push('{');
    write_string(ob, "site_name");
    ob.push(':');
    write_string(ob, &f.site_name);
    ob.push(',');
    write_string(ob, "site_type");
    ob.push(':');
    ob.push('[');
    match &f.site_type {
        Site::Counter(i) => {
            write_string(ob, "counter");
            ob.push(',');
            ob.push_str(&i.to_string());
        }
        Site::Port(p) => {
            write_string(ob, "port");
            ob.push(',');
            write_cc_port(ob, p);
        }
    }
    ob.push(']');
    ob.push('}');
}

fn write_cc_node(ob: &mut String, x: &Option<CcNode>) {
    match x {
        None => ob.push_str("null"),
        Some(f) => {
            ob.push('{');
            write_string(ob, "node_type");
            ob.push(':');
            write_string(ob, &f.node_type);
            ob.push(',');
            if let Some(id) = f.node_id {
                write_string(ob, "node_id");
                ob.push(':');
                ob.push_str(&id.to_string());
                ob.push(',');
            }
            write_string(ob, "node_sites");
            ob.push(':');
            ob.push('[');
            for (k, s) in f.node_sites.iter().enumerate() {
                if k > 0 {
                    ob.push(',');
                }
                write_cc_site(ob, s);
            }
            ob.push(']');
            ob.push('}');
        }
    }
}

/// `write_connected_component`
pub fn write_connected_component(ob: &mut String, cc: &ConnectedComponent) {
    ob.push('[');
    for (k, line) in cc.iter().enumerate() {
        if k > 0 {
            ob.push(',');
        }
        ob.push('[');
        for (k2, n) in line.iter().enumerate() {
            if k2 > 0 {
                ob.push(',');
            }
            write_cc_node(ob, n);
        }
        ob.push(']');
    }
    ob.push(']');
}

/// `string_of_connected_component`
pub fn string_of_connected_component(cc: &ConnectedComponent) -> String {
    let mut s = String::new();
    write_connected_component(&mut s, cc);
    s
}
