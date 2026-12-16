//! Port of core/cflow/story_json.ml: the JSON messages of the story engine
//! (phases, progress bars, stories) as KaStor's server mode sends them.
//!
//! Faithfulness points:
//! - OCaml record fields are evaluated right to left, so `of_json` reads
//!   `story_mode`, then `story`, then `log_info`: that decides which error
//!   is reported first.
//! - A `Not_found` raised while reading a sub-record (a missing key) is
//!   caught by the enclosing `try ... with Not_found` and becomes that
//!   record's `Type_error`, exactly as the OCaml handlers nest.

use kappa_ds::json::Json;
use kappa_ds::json_read::{type_error, JResult};
use kappa_logging::graph_loggers_sig::Graph;
use kappa_trace::SimulationInfo;

/// `current_compression_mode`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CurrentCompressionMode {
    Weak,
    Strong,
    Causal,
}

/// `new_story`
#[derive(Debug, Clone)]
pub struct NewStory {
    pub id: i64,
    pub graph: Graph,
}

/// `story`
#[derive(Debug, Clone)]
pub enum Story {
    New(NewStory),
    SameAs(i64),
}

/// `'a one_compression`
#[derive(Debug, Clone)]
pub struct OneCompression<A> {
    pub log_info: Vec<SimulationInfo<A>>,
    pub story_mode: CurrentCompressionMode,
    pub story: Story,
}

/// Errors of the readers: OCaml's `Not_found` (to be caught by an
/// enclosing handler) or an escaping exception (a `json_read` error string)
enum RErr {
    NotFound,
    Exn(String),
}

type R<T> = Result<T, RErr>;

fn exn<T>(r: JResult<T>) -> R<T> {
    r.map_err(RErr::Exn)
}

fn assoc<'a>(k: &str, l: &'a [(String, Json)]) -> R<&'a Json> {
    l.iter().find(|(k2, _)| k2 == k).map(|(_, v)| v).ok_or(RErr::NotFound)
}

/// `try body with Not_found -> raise (Type_error (msg, x))`
fn catch_not_found<T>(r: R<T>, msg: &str, x: &Json) -> JResult<T> {
    match r {
        Ok(v) => Ok(v),
        Err(RErr::NotFound) => Err(type_error(msg, x)),
        Err(RErr::Exn(e)) => Err(e),
    }
}

/// `string_of_json`
pub fn string_of_json(x: &Json) -> JResult<String> {
    match x {
        Json::String(s) => Ok(s.clone()),
        x => Err(type_error("Not a correct string", x)),
    }
}

/// `int_of_json`
pub fn int_of_json(x: &Json) -> JResult<i64> {
    match x {
        Json::Int(s) => Ok(*s),
        x => Err(type_error("Not a correct int", x)),
    }
}

/// `new_story_to_json`
pub fn new_story_to_json(new_story: &NewStory) -> Json {
    Json::Assoc(vec![
        ("id".to_string(), Json::Int(new_story.id)),
        ("graph".to_string(), graph_to_json(&new_story.graph)),
    ])
}

fn new_story_of_json_r(x: &Json) -> R<NewStory> {
    match x {
        Json::Assoc(l) if l.len() == 2 => {
            let r = (|| {
                // record fields right to left: graph, then id
                let graph = graph_of_json(assoc("graph", l)?)?;
                let id = exn(int_of_json(assoc("id", l)?))?;
                Ok(NewStory { id, graph })
            })();
            exn(catch_not_found(r, "Not a correct new story", x))
        }
        x => Err(RErr::Exn(type_error("Not a correct new story", x))),
    }
}

/// `new_story_of_json`
pub fn new_story_of_json(x: &Json) -> JResult<NewStory> {
    catch_not_found(new_story_of_json_r(x), "Not a correct new story", x)
}

/// `story_to_json`
pub fn story_to_json(story: &Story) -> Json {
    match story {
        Story::New(n) => Json::Assoc(vec![("new".to_string(), new_story_to_json(n))]),
        Story::SameAs(i) => Json::Assoc(vec![("same_as".to_string(), Json::Int(*i))]),
    }
}

fn story_of_json_r(x: &Json) -> R<Story> {
    if let Json::Assoc(l) = x {
        if let [(k, v)] = l.as_slice() {
            if k == "new" {
                return Ok(Story::New(new_story_of_json_r(v)?));
            }
            if let ("same_as", Json::Int(i)) = (k.as_str(), v) {
                return Ok(Story::SameAs(*i));
            }
        }
    }
    Err(RErr::Exn(type_error("Not a correct story", x)))
}

/// `story_of_json`
pub fn story_of_json(x: &Json) -> JResult<Story> {
    match story_of_json_r(x) {
        Ok(s) => Ok(s),
        Err(RErr::Exn(e)) => Err(e),
        // cannot happen: new_story_of_json catches its Not_found
        Err(RErr::NotFound) => Err(type_error("Not a correct new story", x)),
    }
}

/// `story_mode_to_json`
pub fn story_mode_to_json(m: CurrentCompressionMode) -> Json {
    Json::String(
        match m {
            CurrentCompressionMode::Causal => "Causal",
            CurrentCompressionMode::Weak => "Weak",
            CurrentCompressionMode::Strong => "Strong",
        }
        .to_string(),
    )
}

/// `story_mode_of_json`
pub fn story_mode_of_json(x: &Json) -> JResult<CurrentCompressionMode> {
    match x {
        Json::String(s) if s == "Causal" => Ok(CurrentCompressionMode::Causal),
        Json::String(s) if s == "Weak" => Ok(CurrentCompressionMode::Weak),
        Json::String(s) if s == "Strong" => Ok(CurrentCompressionMode::Strong),
        x => Err(type_error("Not a correct story mode", x)),
    }
}

/// `to_json log_info_to_json one_compression`
pub fn to_json<A>(log_info_to_json: &dyn Fn(&A) -> Json, c: &OneCompression<A>) -> Json {
    Json::Assoc(vec![
        ("log_info".to_string(), Json::List(c.log_info.iter().map(|x| x.to_json(log_info_to_json)).collect())),
        ("story_mode".to_string(), story_mode_to_json(c.story_mode)),
        ("story".to_string(), story_to_json(&c.story)),
    ])
}

/// `of_json log_info_of_json x`
pub fn of_json<A>(log_info_of_json: &dyn Fn(&Json) -> JResult<A>, x: &Json) -> JResult<OneCompression<A>> {
    const MSG: &str = "Not a correct story computation";
    match x {
        Json::Assoc(l) if l.len() == 3 => {
            let r = (|| {
                let story_mode = exn(story_mode_of_json(assoc("story_mode", l)?))?;
                let story = story_of_json_r(assoc("story", l)?)?;
                let log_info = match assoc("log_info", l)? {
                    Json::List(v) => {
                        // List.rev_map f (List.rev v): f from the last element
                        let mut out = Vec::with_capacity(v.len());
                        for j in v.iter().rev() {
                            out.push(exn(SimulationInfo::of_json(j, log_info_of_json))?);
                        }
                        out.reverse();
                        out
                    }
                    _ => return Err(RErr::Exn(type_error(MSG, x))),
                };
                Ok(OneCompression { log_info, story_mode, story })
            })();
            catch_not_found(r, MSG, x)
        }
        x => Err(type_error(MSG, x)),
    }
}

/// `phase`
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Start,
    Inprogress,
    Success,
    Faillure,
}

pub const START: &str = "starting computation";
pub const INPROGRESS: &str = "computation in progress";
pub const SUCCESS: &str = "computation completed successfully";
pub const FAILLURE: &str = "computation (partially) failed";

/// `phase_to_json`
pub fn phase_to_json(p: Phase) -> Json {
    Json::String(
        match p {
            Phase::Start => START,
            Phase::Inprogress => INPROGRESS,
            Phase::Success => SUCCESS,
            Phase::Faillure => FAILLURE,
        }
        .to_string(),
    )
}

/// `phase_of_json`
pub fn phase_of_json(x: &Json) -> JResult<Phase> {
    match x {
        Json::String(s) if s == START => Ok(Phase::Start),
        Json::String(s) if s == INPROGRESS => Ok(Phase::Inprogress),
        Json::String(s) if s == SUCCESS => Ok(Phase::Success),
        Json::String(s) if s == FAILLURE => Ok(Phase::Faillure),
        x => Err(type_error("Not a correct phase", x)),
    }
}

/// `progress_bar`
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgressBar {
    pub bool: String,
    pub current: i64,
    pub total: i64,
}

/// `progress_bar_to_json`
pub fn progress_bar_to_json(p: &ProgressBar) -> Json {
    Json::Assoc(vec![(
        "progress_bar".to_string(),
        Json::Assoc(vec![
            ("bool".to_string(), Json::String(p.bool.clone())),
            ("current".to_string(), Json::Int(p.current)),
            ("total".to_string(), Json::Int(p.total)),
        ]),
    )])
}

/// `progress_bar_of_json` (a missing `"progress_bar"` key escapes as
/// `Not_found`, as in OCaml: `Err(None)`)
pub fn progress_bar_of_json(x: &Json) -> Result<ProgressBar, Option<String>> {
    const MSG: &str = "Not a correct progress bar";
    match x {
        Json::Assoc(l) if l.len() == 1 => {
            let inner = match assoc("progress_bar", l) {
                Ok(v) => v,
                Err(_) => return Err(None),
            };
            match inner {
                Json::Assoc(l2) if l2.len() == 3 => {
                    let r = (|| {
                        let total = exn(int_of_json(assoc("total", l2)?))?;
                        let current = exn(int_of_json(assoc("current", l2)?))?;
                        let bool = exn(string_of_json(assoc("bool", l2)?))?;
                        Ok(ProgressBar { bool, current, total })
                    })();
                    catch_not_found(r, MSG, x).map_err(Some)
                }
                y => Err(Some(type_error(MSG, y))),
            }
        }
        x => Err(Some(type_error(MSG, x))),
    }
}

/// `'a message`
#[derive(Debug, Clone)]
pub enum Message<A> {
    Phase(Phase, String),
    Progress(ProgressBar),
    Story(OneCompression<A>),
}

/// `message_to_json` (the profiling payload of stories is written as
/// `null`)
pub fn message_to_json<A>(m: &Message<A>) -> Json {
    match m {
        Message::Phase(p, s) => Json::List(vec![Json::str("PHASE"), phase_to_json(*p), Json::String(s.clone())]),
        Message::Progress(p) => Json::List(vec![Json::str("PROGRESS"), progress_bar_to_json(p)]),
        Message::Story(s) => Json::List(vec![Json::str("STORY"), to_json(&|_: &A| Json::Null, s)]),
    }
}

/// `message_of_json` (`Err(None)` = an escaping `Not_found`)
pub fn message_of_json(x: &Json) -> Result<Message<()>, Option<String>> {
    if let Json::List(l) = x {
        match l.as_slice() {
            [Json::String(t), p, Json::String(m)] if t == "PHASE" => {
                return Ok(Message::Phase(phase_of_json(p).map_err(Some)?, m.clone()))
            }
            [Json::String(t), p] if t == "PROGRESS" => return Ok(Message::Progress(progress_bar_of_json(p)?)),
            [Json::String(t), s] if t == "STORY" => {
                return Ok(Message::Story(of_json(&|_: &Json| Ok(()), s).map_err(Some)?))
            }
            _ => {}
        }
    }
    Err(Some(type_error("Invalid story message", x)))
}

// --- Graph_json (core/classical_graphs/graph_json.ml) ---------------------

fn graph_to_json(g: &Graph) -> Json {
    kappa_logging::graph_json::to_json(g)
}

fn graph_of_json(x: &Json) -> R<Graph> {
    kappa_logging::graph_json::of_json(x).map_err(RErr::Exn)
}
