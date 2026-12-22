//! Port of core/grammar/kamoha_mpi.ml: `KaMoHa`'s message protocol.
//!
//! A request is `[id, ["Directive", args...]]`, read as
//! `JsonUtil.read_variant` reads it (no space skipped before the first `[`,
//! nothing checked after the last `]`); the arguments are read *while* the
//! directive runs, so a malformed tail (`["FileCreate",0,"a","x",1]`) is
//! reported after the file was created. Once the id is read it stays the
//! `current_id` until a directive is answered: an exception raised later,
//! even in the next request, is answered with that id (UB-146).

use crate::kfiles::{write_catalog_item, Catalog, Fault, ParserEnv, Parsed};
use kappa_ds::json::Json;
use kappa_ds::loc::Loc;
use kasim::agent::yojson::{Exn, Lb, R};
use std::rc::Rc;

/// `Result_util.message` (severity `error`)
pub struct Msg {
    pub text: String,
    pub range: Option<Loc>,
}

impl Msg {
    pub fn new(text: impl Into<String>) -> Msg {
        Msg { text: text.into(), range: None }
    }
}

/// `Result_util.write_message`
pub fn write_message(o: &mut String, m: &Msg) {
    o.push_str("{\"severity\":\"error\",\"text\":");
    Json::String(m.text.clone()).write(o);
    if let Some(r) = &m.range {
        o.push_str(",\"range\":");
        r.to_compact_yojson(&[]).write(o);
    }
    o.push('}');
}

/// `reply post write_v id v` with `v` a `Result_util.ok` (status 200, the
/// value already written) or `Result_util.error` (status 400)
pub fn reply(id: i64, v: &Result<String, Vec<Msg>>) -> String {
    let mut o = format!("[{id},");
    match v {
        Ok(x) => {
            o.push_str("[\"Ok\",");
            o.push_str(x);
            o.push_str(",200]");
        }
        Err(l) => {
            o.push_str("[\"Error\",[");
            for (i, m) in l.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                write_message(&mut o, m);
            }
            o.push_str("],400]");
        }
    }
    o.push(']');
    o
}

/// The JSON readers' errors are OCaml exceptions as `Printexc` prints them
pub fn type_error(e: String) -> Exn {
    match e.strip_prefix(kappa_ds::json_read::EXN) {
        Some(m) => Exn::Raw(m.to_string()),
        None => Exn::Type(e),
    }
}

/// `JsonUtil.read_next_item f`
pub fn next<T>(lb: &mut Lb, f: impl FnOnce(&mut Lb) -> R<T>) -> R<T> {
    lb.read_comma()?;
    lb.read_space()?;
    let x = f(lb)?;
    lb.read_space()?;
    Ok(x)
}

pub fn read_int(lb: &mut Lb) -> R<i64> {
    lb.read_int()
}

pub fn read_string(lb: &mut Lb) -> R<String> {
    lb.read_string().map(|b| ocaml_compat::ostr::of_bytes(&b))
}

/// `Ast.read_parsing_compil` (`compil_of_json (Yojson.Basic.read_json)`)
pub fn read_parsing_compil(lb: &mut Lb) -> R<kappa_grammar::ast::ParsingCompil> {
    let j = lb.read_json()?;
    kappa_grammar::ast::compil_of_json(&j).map_err(type_error)
}

/// What becomes of a request
pub enum Outcome {
    /// a message to post (`true`: the output buffer was flushed first, at
    /// a `Lwt.pause` of `ProjectParse`)
    Post(String, bool),
    /// OCaml dies on a segmentation fault
    Segv,
    /// OCaml never answers (nor reads input again); `true`: the output
    /// buffer was flushed first
    Hang(bool),
}

/// An exception of the synchronous part, or a fault
enum Stop {
    Exn(Exn),
    Fault(Fault),
    Hang(bool),
}

impl From<Exn> for Stop {
    fn from(e: Exn) -> Stop {
        Stop::Exn(e)
    }
}

impl From<Fault> for Stop {
    fn from(f: Fault) -> Stop {
        Stop::Fault(f)
    }
}

fn lift<T>(r: Result<T, String>) -> Result<T, Vec<Msg>> {
    r.map_err(|t| vec![Msg::new(t)])
}

pub struct Agent {
    catalog: Catalog,
    env: ParserEnv,
    current_id: Option<i64>,
}

impl Default for Agent {
    fn default() -> Self {
        Agent::new()
    }
}

impl Agent {
    pub fn new() -> Agent {
        Agent { catalog: Catalog::create(), env: ParserEnv::new(), current_id: None }
    }

    /// `Kamoha_mpi.on_message`
    pub fn on_message(&mut self, text: &[u8]) -> Outcome {
        let mut lb = Lb::new(text);
        self.catalog.yielded = false;
        let r = self.read(&mut lb);
        let y = self.catalog.yielded;
        match r {
            Ok((id, v)) => {
                self.current_id = None;
                Outcome::Post(reply(id, &v), y)
            }
            Err(Stop::Fault(Fault::Segv)) => Outcome::Segv,
            Err(Stop::Hang(f)) => Outcome::Hang(f),
            Err(Stop::Exn(e)) => Outcome::Post(
                match self.current_id {
                Some(id) => reply(id, &Err(vec![Msg::new(format!("Exception raised: {}", e.to_ocaml()))])),
                None => {
                    let m = match &e {
                        Exn::Json(x) => {
                            let mut m = ocaml_compat::ostr::of_bytes(x);
                            m.push_str("\nMessage format must be [ id, [\"Request\", ... ] ]");
                            m
                        }
                        e => format!(
                            "unexpected exception: {}\nMessage format must be [ id, [\"Request\", ... ] ]",
                            e.to_ocaml()
                        ),
                    };
                    Json::String(m).to_compact_string()
                }
            },
                y,
            ),
        }
    }

    fn read(&mut self, lb: &mut Lb) -> Result<(i64, Result<String, Vec<Msg>>), Stop> {
        // read_variant read_int (fun st b msg_id -> ...)
        lb.read_lbr()?;
        lb.read_space()?;
        let id = lb.read_int()?;
        lb.read_space()?;
        self.current_id = Some(id);
        // read_next_item (read_variant read_string (...))
        lb.read_comma()?;
        lb.read_space()?;
        lb.read_lbr()?;
        lb.read_space()?;
        let cst = read_string(lb)?;
        lb.read_space()?;
        let out = self.directive(lb, &cst)?;
        lb.read_rbr()?;
        lb.read_space()?;
        lb.read_rbr()?;
        Ok((id, out))
    }

    fn directive(&mut self, lb: &mut Lb, cst: &str) -> Result<Result<String, Vec<Msg>>, Stop> {
        let null = |r: Result<(), String>| lift(r).map(|()| "null".to_string());
        Ok(match cst {
            "FileCatalog" => {
                let mut o = String::from("[");
                for (i, it) in self.catalog.catalog().iter().enumerate() {
                    if i > 0 {
                        o.push(',');
                    }
                    write_catalog_item(&mut o, it);
                }
                o.push(']');
                Ok(o)
            }
            "FileCreate" => {
                let position = next(lb, read_int)?;
                let id = next(lb, read_string)?;
                let content = next(lb, read_string)?;
                null(self.catalog.file_create(position, &id, content)?)
            }
            "FileGet" => {
                let id = next(lb, read_string)?;
                lift(self.catalog.file_get(&id)).map(|(content, rank)| {
                    let mut o = String::from("[");
                    Json::String(content).write(&mut o);
                    o.push(',');
                    o.push_str(&rank.to_string());
                    o.push(']');
                    o
                })
            }
            "FileMove" => {
                let position = next(lb, read_int)?;
                let id = next(lb, read_string)?;
                null(self.catalog.file_move(position, &id)?)
            }
            "FileUpdate" => {
                let id = next(lb, read_string)?;
                let content = next(lb, read_string)?;
                null(self.catalog.file_patch(&id, content)?)
            }
            "FileDelete" => {
                let id = next(lb, read_string)?;
                null(self.catalog.file_delete(&id)?)
            }
            "ProjectParse" => match self.catalog.parse(&mut self.env) {
                Parsed::Ok(c) => Ok(kappa_grammar::ast::compil_to_json(&c).to_compact_string()),
                Parsed::Errors(l) => Err(l.into_iter().map(|(text, range)| Msg { text, range }).collect()),
                Parsed::Exn(e) => return Err(Stop::Exn(Exn::Raw(e))),
                Parsed::Hang(f) => return Err(Stop::Hang(f)),
            },
            "ProjectOverwrite" => {
                let id = next(lb, read_string)?;
                let content = next(lb, read_parsing_compil)?;
                let text = ocaml_compat::format::asprint(|f| {
                    kappa_grammar::ast::print_parsing_compil_kappa(f, &content);
                });
                self.catalog.overwrite(&id, ocaml_compat::ostr::of_bytes(&text), Rc::new(content))?;
                Ok("null".to_string())
            }
            x => Err(vec![Msg::new(format!("Invalid directive: {x}"))]),
        })
    }
}
