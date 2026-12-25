//! Port of core/cflow/kastor_mpi.ml (module `Kastor_mpi`): KaStor's agent
//! mode. Each message is a JSON variant: `["CONFIG", {"none": b, "weak":
//! b, "strong": b}]` rebuilds the (server mode) parameter, `["RUN",
//! trace]` computes and sends the stories of a trace (HTML format).
//!
//! Faithfulness points:
//! - The parameter is built once when the handler is made (as OCaml's
//!   partial application `on_message ~none ~weak ~strong ~send_message`),
//!   so its exceptions escape to the caller.
//! - Every exception of a message (lexer, trace reader, a bad `CONFIG`,
//!   the story engine, `Sys.Break`) is caught and printed as
//!   `Printexc.to_string e` followed by `@.` on the error formatter; the
//!   other messages keep being served.
//! - Fixed upstream bug UB-79 (dev/oracle/known_diffs/UB-79.patch): a
//!   `CONFIG` updates the levels in force (a key that is absent or `null`
//!   keeps its current value, not the command line's), and a value that is
//!   not a boolean raises `Yojson.Json_error "CONFIG: <key> must be a
//!   boolean, got <value>"` (the configuration is unchanged).

use crate::causal::FormatCflow;
use crate::cflow_handler::{Parameter, SendMessage};
use crate::compression_main::{self as cm};
use kappa_ds::json::Json;
use kappa_ds::json_read::{self, EXN};
use kappa_logging::exn::Exn;
use kappa_params::remanent_parameters_sig::CalledFrom;
use kappa_trace::read::{fold_trace, TraceError};
use kappa_trace::yojson::{self, Lb};
use kappa_trace::Step;
use std::rc::Rc;

/// An exception of a message, as `Printexc.to_string` prints it
struct Printed(String);

impl From<yojson::Exn> for Printed {
    fn from(e: yojson::Exn) -> Printed {
        Printed(e.to_ocaml())
    }
}

impl From<TraceError> for Printed {
    fn from(e: TraceError) -> Printed {
        Printed(e.to_ocaml())
    }
}

impl From<Exn> for Printed {
    fn from(e: Exn) -> Printed {
        Printed(e.to_printexc())
    }
}

/// A `kappa_ds::json_read` error string
fn of_json_read(e: String) -> Printed {
    Printed(e.strip_prefix(EXN).unwrap_or(&e).to_string())
}

/// The value of the `CONFIG` key `key` whose value is `x`: `cur` (the
/// level in force) when it is `null` or absent
fn level(key: &str, x: &Json, cur: bool) -> Result<bool, Printed> {
    match x {
        Json::Bool(b) => Ok(*b),
        Json::Null => Ok(cur),
        x => {
            let m = format!("CONFIG: {key} must be a boolean, got {}", x.to_compact_string());
            Err(yojson::Exn::Json(ocaml_compat::ostr::to_bytes(&m).to_vec()).into())
        }
    }
}

/// The message handler of `on_message`
pub struct OnMessage {
    parameter: Parameter,
    /// the levels in force (the command line's, then the last `CONFIG`'s)
    none: bool,
    weak: bool,
    strong: bool,
    send_message: SendMessage,
}

/// `on_message ~none ~weak ~strong ~send_message`: builds the server-mode
/// parameter (whose exceptions escape) and returns the handler
pub fn on_message(none: bool, weak: bool, strong: bool, send_message: SendMessage) -> Result<OnMessage, Exn> {
    let parameter = cm::build_parameter(CalledFrom::Server, Some(send_message.clone()), none, weak, strong)?;
    Ok(OnMessage { parameter, none, weak, strong, send_message })
}

impl OnMessage {
    /// The handling of one message `text`: an exception is printed on the
    /// error formatter
    pub fn call(&mut self, text: &[u8]) {
        if let Err(Printed(e)) = self.handle(text) {
            ocaml_compat::stdio::with_err(|f| {
                f.print_string(&e);
                f.print_newline();
            });
        }
    }

    fn handle(&mut self, text: &[u8]) -> Result<(), Printed> {
        let mut lb = Lb::new(text, None);
        lb.read_lbr()?;
        let cst = lb.between_spaces(|lb| lb.read_string())?;
        match &cst[..] {
            b"CONFIG" => {
                let conf = lb.next_item(|lb| lb.read_json())?;
                let get = |k: &str, cur: bool| -> Result<bool, Printed> {
                    level(k, json_read::member(k, &conf).map_err(of_json_read)?, cur)
                };
                let none = get("none", self.none)?;
                let weak = get("weak", self.weak)?;
                let strong = get("strong", self.strong)?;
                self.parameter =
                    cm::build_parameter(CalledFrom::Server, Some(self.send_message.clone()), none, weak, strong)?;
                (self.none, self.weak, self.strong) = (none, weak, strong);
            }
            b"RUN" => {
                let (env, steps) = lb.next_item(|lb| {
                    fold_trace::<Vec<Step>, TraceError>(
                        lb,
                        |_env, mut steps, step| {
                            steps.push(step);
                            Ok(steps)
                        },
                        |_| Ok(Vec::new()),
                    )
                })?;
                cm::compress_and_print(&self.parameter, FormatCflow::Html, None, Rc::new(env), cm::init_secret_log_info(), steps)?;
            }
            x => {
                let mut m = b"Invalid KaStor message: ".to_vec();
                m.extend_from_slice(x);
                return Err(yojson::Exn::Json(m).into());
            }
        }
        lb.read_rbr()?;
        Ok(())
    }
}
