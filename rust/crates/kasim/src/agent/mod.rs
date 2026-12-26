//! The `KaSimAgent` binary: the simulation agent spoken to on stdin/stdout
//! by `KappaSwitchman` (core/agents/KaSimAgent.ml, agent_common.ml,
//! app_args.ml; core/api/kasim_mpi.ml, kasim_runtime.ml,
//! environment_memory.ml, kappa_facade.ml, api_data.ml).
//!
//! Requests are JSON messages ended by a delimiter (`--delimiter`, default
//! `\x1e`); each gets one response, in order. See docs/rust-rewrite/AGENT.md.

pub mod facade;
pub mod proto;
pub mod yojson;
pub mod zip;

use crate::outputs::{print_dot_din, print_dot_snapshot, print_html_din, write_din, write_snapshot, Colors};
use facade::{Facade, RunTask};
use ocaml_compat::format::Formatter;
use ocaml_compat::printf::{format_e, yojson_float};
use proto::{err, jstr, jstr_list, variant, ApiResult, Message, Request, SimParam, Status};
use std::cell::RefCell;
use std::collections::VecDeque;
use std::io::Write;
use std::rc::Rc;

type Shared = Rc<RefCell<Facade>>;

/// `Kasim_runtime.manager` with its `Environment_memory.project`
pub struct Manager {
    /// `project#get_parse_state ()`
    parse_state: Option<Result<Shared, Vec<Message>>>,
    simulation: Option<(SimParam, Shared)>,
    /// the paused `run_simulation` threads, in `Lwt.pause` order
    tasks: VecDeque<(Shared, RunTask)>,
    /// the global `Random` state (`User_graph.get_color` colours,
    /// `Random.self_init`) and the colour store
    colors: Colors,
}

/// What a request does to the agent
pub enum Outcome {
    Response(String),
    /// an exception escapes `Lwt_main.run`
    Fatal(String),
}

impl Default for Manager {
    fn default() -> Self {
        Self::new()
    }
}

impl Manager {
    pub fn new() -> Manager {
        let mut colors = Colors::new(0);
        colors.random = ocaml_compat::random::State::ocaml_default();
        Manager { parse_state: None, simulation: None, tasks: VecDeque::new(), colors }
    }

    /// Whether a simulation thread waits to be resumed
    pub fn has_tasks(&self) -> bool {
        !self.tasks.is_empty()
    }

    /// `Lwt.wakeup_paused ()`: resume every paused thread once
    pub fn run_tasks(&mut self) {
        let n = self.tasks.len();
        for _ in 0..n {
            if let Some((f, mut t)) = self.tasks.pop_front() {
                let again = f.borrow_mut().resume(&mut t);
                if again {
                    self.tasks.push_back((f, t));
                }
            }
        }
    }

    fn add_task(&mut self, f: &Shared, t: Option<RunTask>) {
        if let Some(t) = t {
            self.tasks.push_back((f.clone(), t));
        }
    }

    fn bind(&self) -> Result<Shared, (Vec<Message>, Status)> {
        match &self.simulation {
            Some((_, f)) => Ok(f.clone()),
            None => Err((vec![Message::new("No simulation available")], Status::NotFound)),
        }
    }

    /// `detail_projection`
    fn detail(&self, projection: impl FnOnce(&Facade) -> ApiResult) -> ApiResult {
        let f = self.bind()?;
        let f = f.borrow();
        f.outputs().map_err(|l| (l, Status::BadRequest))?;
        projection(&f)
    }

    /// `Kasim_mpi.on_message`: the response to one message
    pub fn on_message(&mut self, text: &[u8]) -> Outcome {
        let (id, req) = match proto::decode(text) {
            Ok(x) => x,
            Err(e) => return Outcome::Fatal(e),
        };
        let r = match self.handle(req) {
            Ok(r) => r,
            Err(fatal) => return Outcome::Fatal(fatal),
        };
        Outcome::Response(proto::message(id, &r, Status::Ok))
    }

    fn handle(&mut self, req: Request) -> Result<ApiResult, String> {
        let unit = |name: &str, r: Result<(), (Vec<Message>, Status)>| r.map(|()| proto::unit_variant(name));
        Ok(match req {
            Request::Load(sharing, ast, ov) => {
                self.parse_state = Some(Facade::parse(sharing, *ast, &ov).map(|f| Rc::new(RefCell::new(f))));
                Ok(proto::unit_variant("SimulationLoad"))
            }
            Request::Delete => {
                if let Ok(f) = self.bind() {
                    let _ = f.borrow_mut().stop();
                }
                self.simulation = None;
                Ok(proto::unit_variant("SimulationDelete"))
            }
            Request::Start(p) => self.start(p),
            Request::Parameter => match &self.simulation {
                Some((p, _)) => match proto::simulation_parameter(p) {
                    Ok(s) => Ok(variant("SimulationParameter", &s)),
                    Err(e) => return Err(format!("Yojson.Json_error({})", crate::cli_init::ocaml_string(&e))),
                },
                None => err(Status::NotFound, "No simulation available"),
            },
            Request::Trace => {
                let f = self.bind();
                match f {
                    Err(e) => Err(e),
                    Ok(f) => match f.borrow().raw_trace() {
                        Ok(s) => Ok(variant("SimulationTrace", &jstr(&s))),
                        Err(e) => return Err(facade::fatal_text(&e)),
                    },
                }
            }
            Request::Pause => unit(
                "SimulationPause",
                self.bind().map(|f| f.borrow_mut().pause()),
            ),
            Request::Intervention(s) => match self.bind() {
                Err(e) => Err(e),
                Ok(f) => {
                    let r = f.borrow_mut().perturbation(&s);
                    r.map(|s| variant("SimulationIntervention", &jstr(&s))).map_err(|l| (l, Status::BadRequest))
                }
            },
            Request::Continue(s) => match self.bind() {
                Err(e) => Err(e),
                Ok(f) => {
                    let (r, t) = f.borrow_mut().continue_(&s);
                    self.add_task(&f, t);
                    unit("SimulationContinue", r.map_err(|l| (l, Status::BadRequest)))
                }
            },
            Request::Info => match self.bind() {
                Err(e) => Err(e),
                Ok(f) => {
                    let f = f.borrow();
                    match f.progress().and_then(|p| f.outputs().map(|()| p)) {
                        Err(l) => Err((l, Status::BadRequest)),
                        Ok(p) => {
                            let s = &f.sink;
                            Ok(variant(
                                "SimulationInfo",
                                &format!(
                                    "{{\"simulation_info_progress\":{p},\"simulation_info_output\":{{\"simulation_output_plot\":{},\"simulation_output_dins\":{},\"simulation_output_file_lines\":{},\"simulation_output_snapshots\":{},\"simulation_output_inputs\":null,\"simulation_output_log_messages\":{}}}}}",
                                    s.series.len(),
                                    s.dins.len(),
                                    s.files.len(),
                                    s.snapshots.len(),
                                    s.log.bytes.len()
                                ),
                            ))
                        }
                    }
                }
            },
            Request::Efficiency => self.bind().map(|f| variant("SimulationEfficiency", &f.borrow().efficiency())),
            Request::CatalogFileLine => {
                self.detail(|f| Ok(variant("SimulationCatalogFileLine", &jstr_list(f.sink.files.keys()))))
            }
            Request::DetailFileLine(id) => self.detail(|f| match f.sink.files.get(&id) {
                Some(l) => Ok(variant("SimulationDetailFileLine", &jstr_list(l.iter()))),
                None => err(Status::NotFound, format!("id {id} not found")),
            }),
            Request::CatalogDin => self.detail(|f| {
                Ok(variant("SimulationCatalogDIN", &jstr_list(f.sink.dins.iter().rev().map(|(n, _)| n))))
            }),
            Request::DetailDin(id) => self.detail(|f| match f.sink.dins.iter().rev().find(|(n, _)| *n == id) {
                Some((_, d)) => Ok(variant("SimulationDetailDIN", &write_din(&d.rules, &d.data, d.end))),
                None => err(Status::NotFound, format!("id {id} not found")),
            }),
            Request::DetailLogMessage => self.detail(|f| {
                Ok(variant("SimulationDetailLogMessage", &jstr(&ocaml_compat::ostr::of_bytes(&f.sink.log.bytes))))
            }),
            Request::DetailPlot(offset, points) => self.detail(|f| {
                Ok(variant("SimulationDetailPlot", &write_plot(&f.sink.legend, &select(&f.sink.series, offset, points))))
            }),
            Request::CatalogSnapshot => self.detail(|f| {
                Ok(variant("SimulationCatalogSnapshot", &jstr_list(f.sink.snapshots.keys().rev())))
            }),
            Request::DetailSnapshot(id) => self.detail(|f| match f.sink.snapshots.get(&id) {
                Some(s) => Ok(variant("SimulationDetailSnapshot", &write_snapshot(s))),
                None => err(Status::NotFound, format!("id {id} not found")),
            }),
            Request::OutputsZip => {
                let f = match self.bind() {
                    Ok(f) => f,
                    Err(e) => return Ok(Err(e)),
                };
                let f = f.borrow();
                if let Err(l) = f.outputs() {
                    return Ok(Err((l, Status::BadRequest)));
                }
                match outputs_zip(&f, &mut self.colors) {
                    Ok(z) => Ok(variant("SimulationOutputsZip", &jstr(&zip::base64(&z)))),
                    Err(e) => err(Status::BadRequest, e),
                }
            }
        })
    }

    /// `simulation_start`
    fn start(&mut self, p: SimParam) -> ApiResult {
        if self.simulation.is_some() {
            return err(Status::Conflict, "A simulation already exists");
        }
        let f = match &self.parse_state {
            None => return err(Status::BadRequest, "Cannot start simulation: Parse not done"),
            Some(Err(l)) => return Err((l.clone(), Status::BadRequest)),
            Some(Ok(f)) => f.clone(),
        };
        let (r, t) = f.borrow_mut().start(&p, &mut self.colors);
        self.add_task(&f, t);
        match r {
            Ok(seed) => {
                self.simulation = Some((SimParam { seed: Some(seed), ..p }, f));
                Ok(variant("SimulationStart", &format!("{{\"simulation_artifact_simulation_seed\":{seed}}}")))
            }
            Err(l) => Err((l, Status::BadRequest)),
        }
    }
}

/// `select_observables plot_limit plot`: the series, oldest first. Offset
/// and number of points are clamped to the series (UB-25: upstream's
/// `Array.sub` raises on an out-of-range request and kills the agent);
/// every in-range request selects what upstream selects
fn select(series: &[Vec<Option<f64>>], offset: Option<i64>, points: Option<i64>) -> Vec<Vec<Option<f64>>> {
    let size = series.len() as i64;
    let (start, len) = match (offset, points) {
        (None, None) => (0, size),
        (Some(o), None) => {
            let o = o.clamp(0, size);
            (o, size - o)
        }
        (None, Some(nb)) => {
            let nb = nb.clamp(0, size);
            (size - nb, nb)
        }
        (Some(o), Some(nb)) => {
            let o = o.clamp(0, size);
            (o, nb.clamp(0, size - o))
        }
    };
    series[start as usize..(start + len) as usize].to_vec()
}

/// `Data.write_plot` (series newest first)
fn write_plot(legend: &[String], series: &[Vec<Option<f64>>]) -> String {
    let mut o = String::from("{\"legend\":");
    o.push_str(&jstr_list(legend.iter()));
    o.push_str(",\"series\":[");
    for (i, l) in series.iter().rev().enumerate() {
        if i > 0 {
            o.push(',');
        }
        o.push('[');
        for (j, v) in l.iter().enumerate() {
            if j > 0 {
                o.push(',');
            }
            match v {
                Some(x) => o.push_str(&yojson_float(*x)),
                None => o.push_str("null"),
            }
        }
        o.push(']');
    }
    o.push_str("]}");
    o
}

/// `Data.export_plot ~is_tsv:false plot`
fn export_plot(legend: &[String], series: &[Vec<Option<f64>>]) -> Vec<u8> {
    let mut f = Formatter::new();
    f.open_hbox();
    for (i, x) in legend.iter().enumerate() {
        if i > 0 {
            f.print_string(",");
        }
        f.print_string(format!("\"{x}\""));
    }
    f.close_box();
    f.print_newline();
    for l in series {
        f.open_hbox();
        for (i, v) in l.iter().enumerate() {
            if i > 0 {
                f.print_string(",");
            }
            if let Some(x) = v {
                // Pp.option ~with_space:true
                f.print_space();
                f.print_string(format_e(*x, 6, false));
            }
        }
        f.close_box();
        f.print_newline();
    }
    f.take_buffer()
}

/// `simulation_outputs_zip`'s projection
fn outputs_zip(f: &Facade, colors: &mut Colors) -> Result<Vec<u8>, String> {
    let dir = "simulation_outputs";
    let mut z = zip::ZipOut::default();
    let name = |n: &str| ocaml_compat::ostr::to_bytes(&format!("{dir}/{n}")).into_owned();
    z.add_entry(&f.inputs, &name("inputs.ka"))?;
    z.add_entry(&f.sink.log.bytes, &name("log.txt"))?;
    z.add_entry(&export_plot(&f.sink.legend, &f.sink.series), &name("data.csv"))?;
    for (n, lines) in &f.sink.files {
        let text = lines.join("\n");
        z.add_entry(&ocaml_compat::ostr::to_bytes(&text), &name(n))?;
    }
    for (n, d) in f.sink.dins.iter().rev() {
        let body = if crate::kappa_files::check_suffix(n, ".html") {
            let mut fm = Formatter::new();
            print_html_din(&mut fm, &d.rules, &d.data, d.end);
            fm.print_newline();
            fm.take_buffer()
        } else if crate::kappa_files::check_suffix(n, ".json") {
            ocaml_compat::ostr::into_bytes(write_din(&d.rules, &d.data, d.end))
        } else {
            let mut fm = Formatter::new();
            print_dot_din(&mut fm, None, &d.rules, &d.data);
            fm.print_newline();
            fm.take_buffer()
        };
        z.add_entry(&body, &name(n))?;
    }
    for (n, s) in &f.sink.snapshots {
        if crate::kappa_files::check_suffix(n, ".dot") {
            let mut fm = Formatter::new();
            print_dot_snapshot(&mut fm, colors, None, s);
            fm.print_newline();
            z.add_entry(&fm.take_buffer(), &name(n))?;
        } else if crate::kappa_files::check_suffix(n, ".json") {
            z.add_entry(&ocaml_compat::ostr::to_bytes(&write_snapshot(s)), &name(n))?;
        } else {
            let n2 = crate::kappa_files::chop_suffix_or_extension(n, ".ka");
            let mut fm = Formatter::new();
            kappa_sim::data::print_snapshot(&mut fm, None, s);
            fm.print_newline();
            z.add_entry(&fm.take_buffer(), &name(&n2))?;
        }
    }
    z.close_out()
}

// ---------------------------------------------------------------------
// The program
// ---------------------------------------------------------------------

const USAGE_OPTIONS: &[(&str, &str)] = &[
    ("--development", "enable experimental api - not intended for public use or comment"),
    ("--log", "path to log file path '-' logs to stdout"),
    ("--level", "levels : debug,info,warning,error,app"),
    ("--version", "display version number"),
    ("--debug", "Enable debug mode"),
    ("--backtrace", "Backtracing exceptions"),
    ("--gluttony", "Lower gc activity for a faster but memory intensive simulation"),
    ("--delimiter", "Delimiter for message passing"),
];

/// The command line of an agent (`Arg.parse options _ usage_msg`)
pub struct AgentCli {
    /// `usage_msg`
    pub usage_msg: &'static str,
    /// with `App_args.options` (`--development`, `--log`, `--level`)
    pub app_args: bool,
}

/// `KaSimAgent`'s command line
pub const KASIM_AGENT: AgentCli = AgentCli { usage_msg: "kappa stdio simulator", app_args: true };

fn usage_of(cli: &AgentCli) -> String {
    let mut s = format!("{}\n", cli.usage_msg);
    for (k, d) in USAGE_OPTIONS {
        if !cli.app_args && matches!(*k, "--development" | "--log" | "--level") {
            continue;
        }
        s.push_str(&format!("  {k} {d}\n"));
    }
    s.push_str("  -help  Display this list of options\n  --help  Display this list of options\n");
    s
}

/// `Scanf.unescaped` (OCaml 4.14: `sscanf ("\"" ^ s ^ "\"") "%S%!"`);
/// `None` is `Scan_failure`
pub fn unescaped(s: &[u8]) -> Option<Vec<u8>> {
    let mut o = Vec::new();
    let mut i = 0;
    while i < s.len() {
        let c = s[i];
        if c == b'"' {
            // the string ends here: `%!` fails on the rest
            return None;
        }
        if c != b'\\' {
            o.push(c);
            i += 1;
            continue;
        }
        // a backslash at the end escapes the closing quote: no end
        let n = *s.get(i + 1)?;
        i += 2;
        match n {
            b'\r' => {
                if s.get(i) == Some(&b'\n') {
                    i += 1;
                    while s.get(i) == Some(&b' ') {
                        i += 1;
                    }
                } else {
                    // `store_char` stores '\r' and skips the current char
                    // (the closing quote at the end: no end of string)
                    s.get(i)?;
                    o.push(b'\r');
                    i += 1;
                }
            }
            b'\n' => {
                while s.get(i) == Some(&b' ') {
                    i += 1;
                }
            }
            b'\\' | b'"' | b'\'' => o.push(n),
            b'n' => o.push(b'\n'),
            b't' => o.push(b'\t'),
            b'b' => o.push(8),
            b'r' => o.push(b'\r'),
            b'0'..=b'9' => {
                let d = s.get(i - 1..i + 2)?;
                if !d.iter().all(u8::is_ascii_digit) {
                    return None;
                }
                let v = d.iter().fold(0u32, |a, c| a * 10 + u32::from(c - b'0'));
                o.push(u8::try_from(v).ok()?);
                i += 2;
            }
            b'x' => {
                let d = s.get(i..i + 2)?;
                if !d.iter().all(u8::is_ascii_hexdigit) {
                    return None;
                }
                o.push(u8::from_str_radix(std::str::from_utf8(d).ok()?, 16).ok()?);
                i += 2;
            }
            _ => return None,
        }
    }
    Some(o)
}

pub fn write_all(fd: i32, b: &[u8]) {
    let mut off = 0;
    while off < b.len() {
        let n = ocaml_compat::sys::write_fd(fd, &b[off..]);
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return;
        }
        off += n as usize;
    }
}

fn arg_error(cli: &AgentCli, prog: &str, msg: &str) -> i32 {
    write_all(2, format!("{prog}: {msg}.\n{}", usage_of(cli)).as_bytes());
    2
}

/// `Arg.parse` of the agent's options: the delimiter, or the exit code
fn parse_args(argv: &[std::ffi::OsString]) -> Result<u8, i32> {
    parse_agent_args(&KASIM_AGENT, argv)
}

/// `Arg.parse` of an agent's options: the delimiter, or the exit code
pub fn parse_agent_args(cli: &AgentCli, argv: &[std::ffi::OsString]) -> Result<u8, i32> {
    let prog = argv.first().map_or_else(String::new, |s| String::from_utf8_lossy(s.as_encoded_bytes()).into_owned());
    let mut delimiter = 0x1eu8;
    let mut i = 1;
    while i < argv.len() {
        let a = argv[i].as_encoded_bytes();
        i += 1;
        if a.first() != Some(&b'-') {
            continue;
        }
        let (key, follow): (&[u8], Option<&[u8]>) = match a.iter().position(|&c| c == b'=') {
            Some(p) => (&a[..p], Some(&a[p + 1..])),
            None => (a, None),
        };
        let key_s = String::from_utf8_lossy(key).into_owned();
        let app = cli.app_args;
        let takes_arg = (app && matches!(key, b"--log" | b"--level")) || key == b"--delimiter";
        let help = follow.is_none() && matches!(key, b"-help" | b"--help");
        let known = help
            || takes_arg
            || (app && key == b"--development")
            || matches!(key, b"--version" | b"--debug" | b"--backtrace" | b"--gluttony");
        if !known || (!takes_arg && follow.is_some()) {
            if !known {
                return Err(arg_error(cli, &prog, &format!("unknown option '{}'", String::from_utf8_lossy(a))));
            }
            return Err(arg_error(
                cli,
                &prog,
                &format!(
                    "wrong argument '{}'; option '{}' expects no argument",
                    String::from_utf8_lossy(follow.unwrap_or_default()),
                    String::from_utf8_lossy(a)
                ),
            ));
        }
        if help {
            write_all(1, usage_of(cli).as_bytes());
            return Err(0);
        }
        let value: Option<Vec<u8>> = if takes_arg {
            match follow {
                Some(v) => Some(v.to_vec()),
                None => {
                    if i < argv.len() {
                        i += 1;
                        Some(argv[i - 1].as_encoded_bytes().to_vec())
                    } else {
                        return Err(arg_error(cli, &prog, &format!("option '{key_s}' needs an argument")));
                    }
                }
            }
        } else {
            None
        };
        match key {
            b"--version" => {
                write_all(1, format!("Kappa Simulator: {}\n", crate::args::VERSION).as_bytes());
                return Err(0);
            }
            b"--log" => {
                let v = value.unwrap_or_default();
                if v != b"-" {
                    let p = ocaml_compat::ostr::os_string(v.clone());
                    let mut o = std::fs::OpenOptions::new();
                    o.append(true).create(true);
                    ocaml_compat::sys::open_mode(&mut o, 0o640);
                    if let Err(e) = o.open(p) {
                        write_all(
                            2,
                            format!(
                                "Fatal error: exception Unix.Unix_error(Unix.{}, \"open\", {})\n",
                                unix_err_name(&e),
                                crate::cli_init::ocaml_string(&String::from_utf8_lossy(&v))
                            )
                            .as_bytes(),
                        );
                        return Err(2);
                    }
                }
            }
            b"--level" => {
                let v = value.unwrap_or_default();
                if !matches!(&v[..], b"debug" | b"info" | b"warning" | b"error" | b"app") {
                    return Err(arg_error(cli, &prog, &format!("\"{}\" is not a valid level", String::from_utf8_lossy(&v))));
                }
            }
            b"--delimiter" => {
                let v = value.unwrap_or_default();
                let vs = String::from_utf8_lossy(&v).into_owned();
                match unescaped(&v) {
                    None => return Err(arg_error(cli, &prog, &format!("failed to parse delimiter '{vs}'"))),
                    Some(d) if d.len() == 1 => delimiter = d[0],
                    Some(d) => {
                        return Err(arg_error(
                            cli,
                            &prog,
                            &format!("delimiter has multiple characters '{}'", String::from_utf8_lossy(&d)),
                        ))
                    }
                }
            }
            _ => {}
        }
    }
    Ok(delimiter)
}

#[cfg(not(unix))]
fn unix_err_name(e: &std::io::Error) -> &'static str {
    // Windows error codes are not errno values: the kind of the error
    match e.kind() {
        std::io::ErrorKind::NotFound => "ENOENT",
        std::io::ErrorKind::PermissionDenied => "EACCES",
        std::io::ErrorKind::IsADirectory => "EISDIR",
        std::io::ErrorKind::NotADirectory => "ENOTDIR",
        _ => "EUNKNOWNERR",
    }
}

#[cfg(unix)]
fn unix_err_name(e: &std::io::Error) -> &'static str {
    match e.raw_os_error() {
        Some(libc::ENOENT) => "ENOENT",
        Some(libc::EACCES) => "EACCES",
        Some(libc::EISDIR) => "EISDIR",
        Some(libc::ENOTDIR) => "ENOTDIR",
        _ => "EUNKNOWNERR",
    }
}

/// Whether stdin has data (or EOF) right now
#[cfg(unix)]
fn stdin_ready() -> bool {
    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: one valid pollfd
    let n = unsafe { libc::poll(&mut p, 1, 0) };
    n > 0
}

/// Whether stdin has data (or EOF) right now (Windows: the reader thread
/// of [`win_stdin`] has a chunk waiting)
#[cfg(not(unix))]
fn stdin_ready() -> bool {
    win_stdin::ready()
}

/// `read(0, buf, 4096)` (`Lwt_io.stdin` refills): `None` at EOF
#[cfg(not(unix))]
pub fn read_stdin() -> Option<Vec<u8>> {
    win_stdin::read()
}

/// Windows has no `poll` on a pipe or console: a thread reads the standard
/// input in chunks of up to 4096 bytes (as `read_stdin` on Unix) and hands
/// them over through a channel, so that [`stdin_ready`] can look without
/// blocking.
#[cfg(not(unix))]
mod win_stdin {
    use std::io::Read;
    use std::sync::mpsc::{channel, Receiver, TryRecvError};
    use std::sync::{Mutex, OnceLock};

    struct St {
        rx: Receiver<Option<Vec<u8>>>,
        /// a chunk (or EOF) taken by `ready` and not read yet
        pending: Option<Option<Vec<u8>>>,
    }

    fn st() -> &'static Mutex<St> {
        static ST: OnceLock<Mutex<St>> = OnceLock::new();
        ST.get_or_init(|| {
            let (tx, rx) = channel();
            std::thread::spawn(move || {
                let mut stdin = std::io::stdin();
                loop {
                    let mut buf = vec![0u8; 4096];
                    match stdin.read(&mut buf) {
                        Ok(0) | Err(_) => {
                            let _ = tx.send(None);
                            return;
                        }
                        Ok(n) => {
                            buf.truncate(n);
                            if tx.send(Some(buf)).is_err() {
                                return;
                            }
                        }
                    }
                }
            });
            Mutex::new(St { rx, pending: None })
        })
    }

    pub fn ready() -> bool {
        let mut st = st().lock().unwrap_or_else(|e| e.into_inner());
        if st.pending.is_some() {
            return true;
        }
        match st.rx.try_recv() {
            Ok(x) => {
                st.pending = Some(x);
                true
            }
            Err(TryRecvError::Empty) => false,
            Err(TryRecvError::Disconnected) => true,
        }
    }

    pub fn read() -> Option<Vec<u8>> {
        let mut st = st().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(x) = st.pending.take() {
            return x;
        }
        st.rx.recv().ok().flatten()
    }
}

/// `read(0, buf, 4096)` (`Lwt_io.stdin` refills): `None` at EOF
#[cfg(unix)]
pub fn read_stdin() -> Option<Vec<u8>> {
    let mut buf = vec![0u8; 4096];
    loop {
        let n = ocaml_compat::sys::read_fd(0, &mut buf);
        if n < 0 {
            if std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                continue;
            }
            return None;
        }
        if n == 0 {
            return None;
        }
        buf.truncate(n as usize);
        return Some(buf);
    }
}

/// `KaSimAgent` (`Lwt_main.run (Agent_common.serve ...)`): the exit code
pub fn main() -> i32 {
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let delimiter = match parse_args(&argv) {
        Ok(d) => d,
        Err(code) => return code,
    };
    let mut manager = Manager::new();
    let mut message: Vec<u8> = Vec::new();
    loop {
        if manager.has_tasks() && !stdin_ready() {
            manager.run_tasks();
            continue;
        }
        let Some(data) = read_stdin() else { return 0 };
        for c in data {
            if c != delimiter {
                message.push(c);
                continue;
            }
            let m = std::mem::take(&mut message);
            match manager.on_message(&m) {
                Outcome::Response(mut r) => {
                    let mut b = ocaml_compat::ostr::into_bytes(std::mem::take(&mut r));
                    b.push(delimiter);
                    write_all(1, &b);
                }
                Outcome::Fatal(e) => {
                    let _ = std::io::stdout().flush();
                    write_all(2, format!("Fatal error: exception {e}\n").as_bytes());
                    return 2;
                }
            }
        }
    }
}
