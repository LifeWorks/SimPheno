//! The messages of the simulation agent: `Mpi_message_j.read_request`
//! (atdgen `-j -j-std` code of core/api/mpi_message.atd and
//! core/api/api_types.atd) and `Mpi_message_j.write_response`, with
//! `Result_util.write_t`.
//!
//! Requests are read as the atdgen readers read them, with the `Yojson`
//! lexer rules ([`super::yojson`]); a missing record field is reported
//! the way atdgen does: the *last* missing field (OCaml evaluates record
//! fields right to left), with its OCaml name. A request that cannot be
//! decoded makes OCaml's agent die on an uncaught exception
//! ([`DecodeError`], with OCaml's text).

use super::yojson::{Exn, Lb, R};
use kappa_ds::json::Json;
use kappa_ds::loc::Loc;
use kappa_ds::nbr::Nbr;
use kappa_grammar::ast::{compil_of_json, ParsingCompil};
use kappa_terms::pattern::SharingLevel;
use ocaml_compat::printf::yojson_float;

/// `Api_types_t.simulation_parameter`
#[derive(Debug, Clone)]
pub struct SimParam {
    pub plot_period: f64,
    pub pause_condition: String,
    pub seed: Option<i64>,
    pub store_trace: bool,
}

/// `Mpi_message_j.request`
#[derive(Debug)]
pub enum Request {
    Load(SharingLevel, Box<ParsingCompil>, Vec<(String, Nbr)>),
    Continue(String),
    Delete,
    DetailFileLine(String),
    DetailDin(String),
    DetailLogMessage,
    DetailPlot(Option<i64>, Option<i64>),
    DetailSnapshot(String),
    Info,
    Efficiency,
    CatalogFileLine,
    CatalogDin,
    CatalogSnapshot,
    Trace,
    OutputsZip,
    Parameter,
    Pause,
    Intervention(String),
    Start(SimParam),
}

/// The uncaught exception that kills OCaml's agent (`Printexc.to_string`)
pub type DecodeError = String;


fn ostr(b: &[u8]) -> String {
    ocaml_compat::ostr::of_bytes(b)
}

/// The value of a record field once read (atdgen's `field_x := Some ...`)
fn missing<T>(lb: &Lb, x: Option<T>, name: &str) -> R<T> {
    x.ok_or_else(|| lb.atd(&format!("Missing record field {name}")))
}

/// `Oj_run.read_string`
fn read_string(lb: &mut Lb) -> R<String> {
    lb.read_space()?;
    lb.read_string().map(|b| ostr(&b))
}

/// `Oj_run.read_int`
fn read_int(lb: &mut Lb) -> R<i64> {
    lb.read_space()?;
    lb.read_int()
}

/// `read__int_nullable`
fn read_int_nullable(lb: &mut Lb) -> R<Option<i64>> {
    lb.read_space()?;
    if lb.read_null_if_possible() {
        Ok(None)
    } else {
        read_int(lb).map(Some)
    }
}

/// `Mpi_message_j.message_of_string Mpi_message_j.read_request text`:
/// the id and the request
pub fn decode(text: &[u8]) -> Result<(i64, Request), DecodeError> {
    let mut lb = Lb::new(text);
    read_message(&mut lb).map_err(|e| e.to_ocaml())
}

fn read_message(lb: &mut Lb) -> R<(i64, Request)> {
    let mut id = None;
    let mut data = None;
    lb.read_record(|lb, k| {
        match k {
            b"id" => id = Some(read_int(lb)?),
            b"data" => data = Some(read_request(lb)?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    // OCaml evaluates the fields of a record from the last one
    let data = missing(lb, data, "data")?;
    let id = missing(lb, id, "id")?;
    Ok((id, data))
}

/// The requests without argument
fn unit_request(name: &[u8]) -> Option<Request> {
    Some(match name {
        b"SimulationDelete" => Request::Delete,
        b"SimulationDetailLogMessage" => Request::DetailLogMessage,
        b"SimulationInfo" => Request::Info,
        b"SimulationEfficiency" => Request::Efficiency,
        b"SimulationCatalogFileLine" => Request::CatalogFileLine,
        b"SimulationCatalogDIN" => Request::CatalogDin,
        b"SimulationCatalogSnapshot" => Request::CatalogSnapshot,
        b"SimulationTrace" => Request::Trace,
        b"SimulationOutputsZip" => Request::OutputsZip,
        b"SimulationParameter" => Request::Parameter,
        b"SimulationPause" => Request::Pause,
        _ => return None,
    })
}

/// The argument of a request with one
fn request_arg(lb: &mut Lb, name: &[u8]) -> Option<R<Request>> {
    Some(match name {
        b"SimulationLoad" => read_project_parse(lb),
        b"SimulationContinue" => read_string(lb).map(Request::Continue),
        b"SimulationDetailFileLine" => read_string(lb).map(Request::DetailFileLine),
        b"SimulationDetailDIN" => read_string(lb).map(Request::DetailDin),
        b"SimulationDetailPlot" => read_plot_limit(lb),
        b"SimulationDetailSnapshot" => read_string(lb).map(Request::DetailSnapshot),
        b"SimulationIntervention" => read_string(lb).map(Request::Intervention),
        b"SimulationStart" => read_simulation_parameter(lb).map(Request::Start),
        _ => return None,
    })
}

/// `Mpi_message_j.read_request`
fn read_request(lb: &mut Lb) -> R<Request> {
    lb.read_space()?;
    match lb.start_any_variant()? {
        b'<' => {
            let name = lb.map_ident()?;
            if let Some(r) = unit_request(&name) {
                lb.read_space()?;
                lb.read_gt()?;
                return Ok(r);
            }
            if request_arg_known(&name) {
                lb.read_until_field_value()?;
                let r = request_arg(lb, &name).unwrap_or_else(|| Err(lb.invalid_variant_tag(&name)))?;
                lb.read_space()?;
                lb.read_gt()?;
                return Ok(r);
            }
            Err(lb.invalid_variant_tag(&name))
        }
        b'"' => {
            let name = lb.finish_string_pub()?;
            unit_request(&name).ok_or_else(|| lb.invalid_variant_tag(&name))
        }
        _ => {
            lb.read_space()?;
            let name = lb.read_string()?;
            if !request_arg_known(&name) {
                return Err(lb.invalid_variant_tag(&name));
            }
            lb.read_space()?;
            lb.read_comma()?;
            lb.read_space()?;
            let r = request_arg(lb, &name).unwrap_or_else(|| Err(lb.invalid_variant_tag(&name)))?;
            lb.read_space()?;
            lb.read_rbr()?;
            Ok(r)
        }
    }
}

fn request_arg_known(name: &[u8]) -> bool {
    matches!(
        name,
        b"SimulationLoad"
            | b"SimulationContinue"
            | b"SimulationDetailFileLine"
            | b"SimulationDetailDIN"
            | b"SimulationDetailPlot"
            | b"SimulationDetailSnapshot"
            | b"SimulationIntervention"
            | b"SimulationStart"
    )
}

/// `Api_types_j.read_plot_limit`
pub fn read_plot_limit(lb: &mut Lb) -> R<Request> {
    let mut offset = None;
    let mut points = None;
    lb.read_record(|lb, k| {
        match k {
            b"offset" => offset = Some(read_int_nullable(lb)?),
            b"nb_points" => points = Some(read_int_nullable(lb)?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let points = missing(lb, points, "plot_limit_points")?;
    let offset = missing(lb, offset, "plot_limit_offset")?;
    Ok(Request::DetailPlot(offset, points))
}

/// `Api_types_j.read_simulation_parameter`
pub fn read_simulation_parameter(lb: &mut Lb) -> R<SimParam> {
    let mut period = None;
    let mut pause = None;
    let mut seed = None;
    let mut trace = None;
    lb.read_record(|lb, k| {
        match k {
            b"plot_period" => {
                lb.read_space()?;
                period = Some(lb.read_number()?);
            }
            b"pause_condition" => pause = Some(read_string(lb)?),
            b"seed" => seed = Some(read_int_nullable(lb)?),
            b"store_trace" => {
                lb.read_space()?;
                trace = Some(lb.read_bool()?);
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let store_trace = missing(lb, trace, "simulation_store_trace")?;
    let seed = missing(lb, seed, "simulation_seed")?;
    let pause_condition = missing(lb, pause, "simulation_pause_condition")?;
    let plot_period = missing(lb, period, "simulation_plot_period")?;
    Ok(SimParam { plot_period, pause_condition, seed, store_trace })
}

/// `Api_types_j.read_project_parse`
pub fn read_project_parse(lb: &mut Lb) -> R<Request> {
    let mut sharing = None;
    let mut ast = None;
    let mut ov = None;
    lb.read_record(|lb, k| {
        match k {
            b"pattern_sharing" => {
                // Pattern.read_sharing_level
                let j = lb.basic_from_lexbuf()?;
                sharing = Some(SharingLevel::of_json(&j).map_err(type_error)?);
            }
            b"ast" => {
                // Ast.read_parsing_compil
                let j = lb.read_json()?;
                ast = Some(compil_of_json(&j).map_err(type_error)?);
            }
            b"variable_overwritten" => {
                lb.read_space()?;
                ov = Some(lb.read_list(|lb| {
                    lb.read_pair(read_string, |lb| {
                        // Nbr.read_t
                        let j = lb.basic_from_lexbuf()?;
                        Nbr::of_yojson(&j).map_err(type_error)
                    })
                })?);
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let ov = missing(lb, ov, "variable_overwritten")?;
    let ast = missing(lb, ast, "ast")?;
    let sharing = missing(lb, sharing, "pattern_sharing")?;
    Ok(Request::Load(sharing, Box::new(ast), ov))
}

/// The JSON readers' errors are OCaml exceptions as `Printexc` prints them
/// (`kappa_ds::json_read`)
fn type_error(e: String) -> Exn {
    match e.strip_prefix(kappa_ds::json_read::EXN) {
        Some(m) => Exn::Raw(m.to_string()),
        None => Exn::Type(e),
    }
}

// ---------------------------------------------------------------------
// Responses
// ---------------------------------------------------------------------

/// `Result_util.status`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Ok,
    BadRequest,
    Conflict,
    NotFound,
}

impl Status {
    fn code(self) -> &'static str {
        match self {
            Status::Ok => "200",
            Status::BadRequest => "400",
            Status::Conflict => "409",
            Status::NotFound => "404",
        }
    }
}

/// `Result_util.message` (severity is always `Error` here)
#[derive(Debug, Clone)]
pub struct Message {
    pub text: String,
    pub range: Option<Loc>,
}

impl Message {
    pub fn new(text: impl Into<String>) -> Message {
        Message { text: text.into(), range: None }
    }

    /// `Result_util.write_message`
    fn write(&self, o: &mut String) {
        o.push_str("{\"severity\":\"error\",\"text\":");
        Json::String(self.text.clone()).write(o);
        if let Some(r) = &self.range {
            o.push_str(",\"range\":");
            r.to_compact_yojson(&[]).write(o);
        }
        o.push('}');
    }
}

/// An `'a Api.result` (the `Ok` content already written as JSON)
pub type ApiResult = Result<String, (Vec<Message>, Status)>;

/// `Api_common.err_result_of_string ?result_code msg`
pub fn err(status: Status, text: impl Into<String>) -> ApiResult {
    Err((vec![Message::new(text)], status))
}

/// The JSON of a string (`Yojson.Safe.write_string`)
pub fn jstr(s: &str) -> String {
    let mut o = String::new();
    Json::String(s.to_string()).write(&mut o);
    o
}

/// The JSON of a `string list`
pub fn jstr_list<'a>(l: impl IntoIterator<Item = &'a String>) -> String {
    let mut o = String::from("[");
    for (i, s) in l.into_iter().enumerate() {
        if i > 0 {
            o.push(',');
        }
        Json::String(s.clone()).write(&mut o);
    }
    o.push(']');
    o
}

/// `Yojson.Safe.write_std_float` (`Err`: the exception raised on NaN and
/// infinities)
pub fn std_float(x: f64) -> Result<String, String> {
    if x.is_nan() {
        Err("NaN value not allowed in standard JSON".into())
    } else if x.is_infinite() {
        Err(if x > 0. { "Infinity value not allowed in standard JSON" } else { "-Infinity value not allowed in standard JSON" }.into())
    } else {
        Ok(yojson_float(x))
    }
}

/// `write__int_nullable`
pub fn int_nullable(x: Option<i64>) -> String {
    x.map_or_else(|| "null".to_string(), |i| i.to_string())
}

/// `write_simulation_parameter`
pub fn simulation_parameter(p: &SimParam) -> Result<String, String> {
    Ok(format!(
        "{{\"plot_period\":{},\"pause_condition\":{},\"seed\":{},\"store_trace\":{}}}",
        std_float(p.plot_period)?,
        jstr(&p.pause_condition),
        int_nullable(p.seed),
        p.store_trace
    ))
}

/// `Mpi_message_j.string_of_message write_response {id; data}` where
/// `content` is the response content variant (`"Name"` or `["Name",x]`)
pub fn message(id: i64, r: &Result<String, (Vec<Message>, Status)>, status_ok: Status) -> String {
    let mut o = format!("{{\"id\":{id},\"data\":");
    match r {
        Ok(c) => {
            o.push_str("[\"Ok\",");
            o.push_str(c);
            o.push(',');
            o.push_str(status_ok.code());
            o.push(']');
        }
        Err((l, status)) => {
            o.push_str("[\"Error\",[");
            for (i, m) in l.iter().enumerate() {
                if i > 0 {
                    o.push(',');
                }
                m.write(&mut o);
            }
            o.push_str("],");
            o.push_str(status.code());
            o.push(']');
        }
    }
    o.push('}');
    o
}

/// A response content variant with an argument
pub fn variant(name: &str, arg: &str) -> String {
    format!("[\"{name}\",{arg}]")
}

/// A response content variant without argument
pub fn unit_variant(name: &str) -> String {
    format!("\"{name}\"")
}
