//! Port of core/grammar/kfiles.ml: `KaMoHa`'s file catalog.
//!
//! The catalog is a `Hashtbl` from file ids to `{rank; content}` and a
//! `Mods.DynArray` (on `LargeArray`) of slots. Upstream quirks are kept:
//! `put` replaces the element before checking that the slot is free (a
//! refused `FileCreate`/`FileMove` still records the file, UB-145), and
//! `LargeArray.get`/`set` use `Array.unsafe_get`/`unsafe_set`, so a negative
//! position reads (writes) the word at `8 * i` bytes from the array: slot
//! `i mod 2^61` when that is inside the array, a segmentation fault
//! otherwise (UB-144; [`Fault::Segv`]).

use kappa_grammar::ast::{ParsingCompil, ParsingInstruction};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

/// A memory fault of OCaml's unsafe array access
#[derive(Debug)]
pub enum Fault {
    Segv,
}

/// `Mods.DynArray` of `string option` (`create 1 None`), stored sparsely
pub struct DynArr {
    size: i64,
    data: BTreeMap<i64, String>,
}

impl DynArr {
    fn create() -> DynArr {
        DynArr { size: 1, data: BTreeMap::new() }
    }

    /// The slot that `unsafe_get a i` reads for `0 <= i < size` and for a
    /// negative `i` (the address `a + 8 i` wraps around)
    fn slot(&self, i: i64) -> Result<i64, Fault> {
        if i >= 0 {
            return Ok(i);
        }
        let k = i.rem_euclid(1 << 61);
        if k < self.size {
            Ok(k)
        } else {
            Err(Fault::Segv)
        }
    }

    pub fn get(&self, i: i64) -> Result<Option<&String>, Fault> {
        if self.size > i {
            let k = self.slot(i)?;
            Ok(self.data.get(&k))
        } else {
            Ok(None)
        }
    }

    pub fn set(&mut self, i: i64, v: Option<String>) -> Result<(), Fault> {
        while self.size <= i {
            // `expand`: max (n + 1) (n * 2)
            let n = self.size;
            self.size = (n.saturating_add(1)).max(n.saturating_mul(2));
        }
        let k = self.slot(i)?;
        match v {
            Some(v) => {
                self.data.insert(k, v);
            }
            None => {
                self.data.remove(&k);
            }
        }
        Ok(())
    }

    /// The `Some` slots in decreasing order (`fold_righti` visits them so)
    pub fn rev_slots(&self) -> impl Iterator<Item = (i64, &String)> {
        self.data.iter().rev().map(|(k, v)| (*k, v))
    }
}

struct Item {
    rank: i64,
    content: String,
}

/// `Kfiles.catalog_item`
pub struct CatalogItem {
    pub position: i64,
    pub id: String,
}

/// `Kfiles.catalog`
pub struct Catalog {
    elements: HashMap<String, Item>,
    pub index: DynArr,
    pub ast: Option<Rc<ParsingCompil>>,
    /// set when `parse` parsed a file, then `Lwt.pause`d: Lwt's
    /// auto-flusher then writes out the earlier answers
    pub yielded: bool,
}

impl Default for Catalog {
    fn default() -> Self {
        Catalog::create()
    }
}

pub type Answer<T> = Result<Result<T, String>, Fault>;

impl Catalog {
    pub fn create() -> Catalog {
        Catalog { elements: HashMap::new(), index: DynArr::create(), ast: None, yielded: false }
    }

    fn put(&mut self, rank: i64, id: &str, content: String) -> Answer<()> {
        self.elements.insert(id.to_string(), Item { rank, content });
        match self.index.get(rank)? {
            None => {
                self.index.set(rank, Some(id.to_string()))?;
                self.ast = None;
                Ok(Ok(()))
            }
            Some(aie) => Ok(Err(format!("Slot {rank} is not available. There is already {aie}"))),
        }
    }

    pub fn file_create(&mut self, position: i64, id: &str, content: String) -> Answer<()> {
        if self.elements.contains_key(id) {
            Ok(Err(format!("A file called \"{id}\" is already present in the catalog")))
        } else {
            self.put(position, id, content)
        }
    }

    pub fn file_move(&mut self, position: i64, id: &str) -> Answer<()> {
        match self.elements.get(id) {
            None => Ok(Err(format!("Missing file \"{id}\" in the catalog"))),
            Some(Item { rank, content }) => {
                let (rank, content) = (*rank, content.clone());
                self.index.set(rank, None)?;
                self.put(position, id, content)
            }
        }
    }

    pub fn file_patch(&mut self, id: &str, content: String) -> Answer<()> {
        match self.elements.get_mut(id) {
            None => Ok(Err(format!("Unknown file \"{id}\""))),
            Some(item) => {
                item.content = content;
                self.ast = None;
                Ok(Ok(()))
            }
        }
    }

    pub fn file_delete(&mut self, id: &str) -> Answer<()> {
        match self.elements.get(id) {
            None => Ok(Err(format!("No file \"{id}\""))),
            Some(item) => {
                let rank = item.rank;
                self.index.set(rank, None)?;
                self.elements.remove(id);
                self.ast = None;
                Ok(Ok(()))
            }
        }
    }

    pub fn file_get(&self, id: &str) -> Result<(String, i64), String> {
        match self.elements.get(id) {
            None => Err(format!("File \"{id}\" does not exist")),
            Some(Item { rank, content }) => Ok((content.clone(), *rank)),
        }
    }

    pub fn catalog(&self) -> Vec<CatalogItem> {
        let mut l: Vec<CatalogItem> =
            self.index.rev_slots().map(|(position, id)| CatalogItem { position, id: id.clone() }).collect();
        l.reverse();
        l
    }

    /// The content of file `id` (`Hashtbl.find`: `None` is `Not_found`)
    pub fn content(&self, id: &str) -> Option<&String> {
        self.elements.get(id).map(|i| &i.content)
    }

    /// `Kfiles.overwrite filename ast` (`content`: the printed AST)
    pub fn overwrite(&mut self, filename: &str, content: String, ast: Rc<ParsingCompil>) -> Result<(), Fault> {
        self.elements.clear();
        self.elements.insert(filename.to_string(), Item { rank: 0, content });
        self.index.data.clear();
        self.index.set(0, Some(filename.to_string()))?;
        self.ast = Some(ast);
        Ok(())
    }
}

/// `Kfiles.write_catalog_item`
pub fn write_catalog_item(o: &mut String, it: &CatalogItem) {
    use kappa_ds::json::Json;
    o.push_str("{\"id\":");
    Json::String(it.id.clone()).write(o);
    o.push_str(",\"position\":");
    o.push_str(&it.position.to_string());
    o.push('}');
}

/// The outcome of [`Catalog::parse`]
pub enum Parsed {
    Ok(Rc<ParsingCompil>),
    /// the error messages `(text, range)` (`None`: a dummy location)
    Errors(Vec<(String, Option<kappa_ds::loc::Loc>)>),
    /// an exception escaped synchronously (`Printexc.to_string`)
    Exn(String),
    /// OCaml loops forever (`true`: after a `Lwt.pause`, which let the
    /// output buffer be flushed)
    Hang(bool),
}

/// The OCaml parser's global `Parsing.env`, kept for the whole process
pub type ParserEnv = kappa_grammar::engine::Env<kappa_grammar::parser4::V>;

/// One file of `Kfiles.parse`: `Klexer4.model` (restarting after each
/// syntax error), under `Lwt.catch`: `Ok` is the parsed model and the
/// syntax errors (the caller appends it with `Cst.append_to_ast_compil`,
/// which cannot raise, giving `(compile', err' @ err)`), `Err` the message
/// of the exception caught (`(compile, msg :: err)`), or `Hang`.
enum One {
    #[allow(clippy::vec_box)]
    Ok(i64, Vec<Box<ParsingInstruction>>, Vec<(Vec<u8>, kappa_ds::loc::Loc)>),
    Caught(Vec<u8>, kappa_ds::loc::Loc),
    Hang,
}

fn parse_one(env: &mut ParserEnv, id: &str, content: &str) -> One {
    use kappa_grammar::engine::{yyparse_env, ParseFailure};
    use kappa_grammar::lexbuf::{LexBuf, LexError};
    use kappa_grammar::parser4::{Parser4, Raised, MODEL, V};
    let mut lb = LexBuf::new(id, ocaml_compat::ostr::to_bytes(content).into_owned());
    let mut p = Parser4::default();
    let mut errs = Vec::new();
    let failure = |m: &str| -> One {
        One::Caught(
            ocaml_compat::ostr::to_bytes(&format!("Failure({})", kasim::cli_init::ocaml_string(m))).into_owned(),
            kappa_ds::loc::Loc::dummy(),
        )
    };
    loop {
        match yyparse_env(&mut p, MODEL, &mut lb, None, env) {
            Ok(V::Model(n, instrs)) => return One::Ok(n, instrs, errs),
            Ok(_) => return failure("BUG model value"),
            Err(ParseFailure::Action(Raised::Syntax(m, l)) | ParseFailure::Lex(LexError::Syntax(m, l))) => {
                errs.push((m, l));
                if errs.len() > 1_000_000 {
                    return One::Hang;
                }
                match kappa_grammar::lexer4::recovery(&mut lb) {
                    Ok(()) => {}
                    Err(LexError::Failure(m)) => return failure(&m),
                    Err(_) => return One::Hang,
                }
            }
            Err(ParseFailure::Action(Raised::Internal(m, l))) => return One::Caught(m, l),
            Err(ParseFailure::Action(Raised::Bug(m))) => return failure(&m),
            Err(ParseFailure::ParseError) => {
                return One::Caught(b"Stdlib.Parsing.Parse_error".to_vec(), kappa_ds::loc::Loc::dummy())
            }
            Err(ParseFailure::Lex(LexError::Failure(m))) => return failure(&m),
            Err(ParseFailure::Lex(LexError::Diverges(_)) | ParseFailure::Diverges) => return One::Hang,
        }
    }
}

impl Catalog {
    /// `Kfiles.parse yield catalog`
    pub fn parse(&mut self, env: &mut ParserEnv) -> Parsed {
        if let Some(c) = &self.ast {
            return Parsed::Ok(c.clone());
        }
        // `fold_righti` builds the chain from the last slot down: the file
        // of the last slot is found and parsed at once, the `Hashtbl.find`
        // of every other slot happens before any of them is parsed
        let slots: Vec<String> = self.index.rev_slots().map(|(_, x)| x.clone()).collect();
        let mut compile = kappa_grammar::ast::empty_compil();
        let mut err: Vec<(Vec<u8>, kappa_ds::loc::Loc)> = Vec::new();
        let step = |env: &mut ParserEnv,
                    x: &str,
                    content: &str,
                    compile: ParsingCompil,
                    err: &mut Vec<(Vec<u8>, kappa_ds::loc::Loc)>|
         -> Option<ParsingCompil> {
            let mut compile = compile;
            compile.filenames.insert(0, x.to_string());
            // `compile` is only touched once the parse succeeded: a caught
            // exception returns it as it is (OCaml keeps the same value)
            match parse_one(env, x, content) {
                One::Ok(n, instrs, mut e) => {
                    e.append(err);
                    *err = e;
                    Some(kappa_grammar::cst::append_to_ast_compil(n, instrs, compile))
                }
                One::Caught(m, l) => {
                    err.insert(0, (m, l));
                    Some(compile)
                }
                One::Hang => None,
            }
        };
        let mut rest = slots.iter();
        if let Some(x) = rest.next() {
            let Some(content) = self.elements.get(x).map(|i| i.content.as_str()) else {
                return Parsed::Exn("Not_found".into());
            };
            match step(env, x, content, compile, &mut err) {
                Some(c) => compile = c,
                None => return Parsed::Hang(false),
            }
            self.yielded = true;
            let mut contents = Vec::new();
            for x in rest {
                match self.elements.get(x) {
                    Some(i) => contents.push((x, i.content.as_str())),
                    None => return Parsed::Exn("Not_found".into()),
                }
            }
            for (x, content) in contents {
                match step(env, x, content, compile, &mut err) {
                    Some(c) => compile = c,
                    None => return Parsed::Hang(true),
                }
            }
        }
        if err.is_empty() {
            let c = Rc::new(compile);
            self.ast = Some(c.clone());
            Parsed::Ok(c)
        } else {
            Parsed::Errors(
                err.into_iter()
                    .map(|(m, l)| {
                        let r = if l.is_dummy() { None } else { Some(l) };
                        (ocaml_compat::ostr::of_bytes(&m), r)
                    })
                    .collect(),
            )
        }
    }
}
