//! `KappaSwitchman` (Phase 10): the front agent of `kappy`, which starts
//! `KaMoHa`, `KaSimAgent` and `KaSaAgent` next to its own executable and
//! routes each request to them (core/agents/KappaSwitchman.ml,
//! kappaswitchman_mpi.ml, kappaswitchman_agents_client.ml; core/api
//! kamoha_client.ml, kasa_client.ml, kasim_client.ml, api_common.ml).
//!
//! OCaml runs it on Lwt: requests on stdin are served one at a time
//! (`Agent_common.serve` waits for the answer), while the agents' answers
//! are read as they come and wake the waiting requests (mailboxes keyed by
//! the message ids). Here: one `poll` loop over the agents' stdout pipes;
//! the requests to the agents are queued and written without blocking; the
//! agents' stderr pipes are never read (as `Lwt_process.open_process_full`
//! leaves them). The KaSa locator chain of `project_parse` keeps running
//! after the answer when the simulation load fails first, as in OCaml.
//!
//! Answers of `KaSimAgent` are passed on as their text: `Mpi_message_j`'s
//! readers and the writers of `kappaswitchman_mpi.ml` (`Data.write_plot`,
//! `Api_types_j.write_*`, `Result_util.write_message`, `Base64`) are the
//! inverses of the writers that produced them. `KaSaAgent`'s answers are
//! decoded and encoded again with `Public_data` (`kappa_kasa::
//! public_data_json`), `KaMoHa`'s ASTs with `Ast.compil_of_json` /
//! `compil_to_json`.
//!
//! An exception in the readers of the agents' answers, or in a
//! continuation, ends the switchman as Lwt's `async_exception_hook` does:
//! `Fatal error: exception ...`, exit 2 (the agents are killed by the
//! `at_exit` of `on_message`).

// Unix only (Phase 13): the agents are started with `fork`/`execvp`, their
// pipes are polled with `poll`, and the exec failure is reported through a
// close-on-exec pipe; a Windows port would need a different process and
// I/O model (rust/README.md, "Platforms").
#![cfg(unix)]

pub mod kasa_errors;

use kamoha::mpi::{next, read_int, read_parsing_compil, read_string, type_error, Msg};
use kappa_ds::json::Json;
use kappa_ds::loc::Loc;
use kappa_grammar::ast::{compil_to_json_string, ParsingCompil};
use kappa_kasa::public_data::{AccuracyLevel, RefinedInfluenceNode};
use kappa_kasa::public_data_json as pj;
use kasim::agent::proto::{self, Request};
use kasim::agent::write_all;
use kasim::agent::yojson::{Exn, Lb, R};
use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;

// ---------------------------------------------------------------------
// Results
// ---------------------------------------------------------------------

/// The error part of a `Result_util.t`: the text of a message list as an
/// agent wrote it, or messages made here
enum Errs {
    Raw(Vec<u8>),
    Msgs(Vec<Msg>),
}

/// A `Result_util.t` (the status as its code)
type Res<T> = Result<(T, &'static str), (Errs, &'static str)>;

fn ok<T>(x: T) -> Res<T> {
    Ok((x, "200"))
}

fn err_msgs<T>(l: Vec<Msg>) -> Res<T> {
    Err((Errs::Msgs(l), "400"))
}

fn err_str<T>(s: impl Into<String>) -> Res<T> {
    err_msgs(vec![Msg::new(s)])
}

fn status_code(i: i64) -> Option<&'static str> {
    Some(match i {
        200 => "200",
        202 => "202",
        201 => "201",
        400 => "400",
        409 => "409",
        404 => "404",
        408 => "408",
        _ => return None,
    })
}

/// `Result_util.write_t` of a result whose `Ok` value is already written
fn write_t(o: &mut Vec<u8>, r: &Res<Vec<u8>>) {
    match r {
        Ok((x, st)) => {
            o.extend_from_slice(b"[\"Ok\",");
            o.extend_from_slice(x);
            o.push(b',');
            o.extend_from_slice(st.as_bytes());
            o.push(b']');
        }
        Err((e, st)) => {
            o.extend_from_slice(b"[\"Error\",");
            match e {
                Errs::Raw(b) => o.extend_from_slice(b),
                Errs::Msgs(l) => {
                    let mut s = String::from("[");
                    for (i, m) in l.iter().enumerate() {
                        if i > 0 {
                            s.push(',');
                        }
                        kamoha::mpi::write_message(&mut s, m);
                    }
                    s.push(']');
                    o.extend_from_slice(&ocaml_compat::ostr::into_bytes(s));
                }
            }
            o.push(b',');
            o.extend_from_slice(st.as_bytes());
            o.push(b']');
        }
    }
}

fn jbytes(j: &Json) -> Vec<u8> {
    ocaml_compat::ostr::into_bytes(j.to_compact_string())
}

/// `jbytes (Ast.compil_to_json c)`, written without the `Json` tree
fn cbytes(c: &ParsingCompil) -> Vec<u8> {
    ocaml_compat::ostr::into_bytes(compil_to_json_string(c))
}

/// A `JResult` error as the exception OCaml raises
fn jexn(e: String) -> Exn {
    type_error(e)
}

// ---------------------------------------------------------------------
// Values carried by the mailboxes
// ---------------------------------------------------------------------

/// What an agent's answer carries
enum V {
    /// a value written as it came (or nothing, for `unit`)
    Raw(Vec<u8>),
    Ast(Rc<ParsingCompil>),
    Json(Json),
    /// `KaSimAgent`'s `response_content`: its name and argument
    Sim(Vec<u8>, Option<Vec<u8>>),
}

/// The decoders of `Kamoha_client` (`'a handle`)
#[derive(Clone, Copy)]
enum MohaH {
    Nothing,
    Catalog,
    Info,
    Ast,
}

/// Where an answer of `KaSaAgent` goes
#[derive(Clone, Copy)]
enum SaTarget {
    Slot(usize),
    /// `project_parse`'s `init_kasa >>= ...`: then the locator request,
    /// whose result fills the slot
    Init(usize),
    Locator(usize),
}

type Fatal = String;

// ---------------------------------------------------------------------
// The agents
// ---------------------------------------------------------------------

struct Child {
    pid: libc::pid_t,
    stdin: i32,
    stdout: i32,
    _stderr: i32,
    outq: Vec<u8>,
    inbuf: Vec<u8>,
    eof: bool,
    exited: bool,
}

fn set_nonblock(fd: i32) {
    // SAFETY: fcntl on an open descriptor
    unsafe {
        let fl = libc::fcntl(fd, libc::F_GETFL);
        libc::fcntl(fd, libc::F_SETFL, fl | libc::O_NONBLOCK);
    }
}

/// `Char.escaped`
fn char_escaped(c: u8) -> String {
    match c {
        b'\'' => "\\'".into(),
        b'\\' => "\\\\".into(),
        b'\n' => "\\n".into(),
        b'\t' => "\\t".into(),
        b'\r' => "\\r".into(),
        8 => "\\b".into(),
        b' '..=b'~' => (c as char).to_string(),
        _ => format!("\\{c:03}"),
    }
}

/// `pipe2(p, O_CLOEXEC)`; where there is no `pipe2` (macOS), `pipe` then
/// `FD_CLOEXEC` on both ends (the switchman starts its agents from one
/// thread, so no other `fork` can see them in between).
///
/// # Safety
/// A plain system call writing into `p`.
unsafe fn cloexec_pipe(p: &mut [libc::c_int; 2]) {
    #[cfg(any(target_os = "linux", target_os = "android", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd"))]
    libc::pipe2(p.as_mut_ptr(), libc::O_CLOEXEC);
    #[cfg(not(any(target_os = "linux", target_os = "android", target_os = "freebsd", target_os = "netbsd", target_os = "openbsd")))]
    if libc::pipe(p.as_mut_ptr()) == 0 {
        libc::fcntl(p[0], libc::F_SETFD, libc::FD_CLOEXEC);
        libc::fcntl(p[1], libc::F_SETFD, libc::FD_CLOEXEC);
    }
}

impl Child {
    /// `Lwt_process.open_process_full (command, [|command; "--delimiter";
    /// Char.escaped delimiter|])`: `fork`, then `execvp` in the child. A
    /// failed `exec` is known at once: the agent counts as exited before
    /// any request (UB-152, fixed: OCaml noticed it only when its event
    /// loop handled the `SIGCHLD`, racing with the first requests)
    fn spawn(command: &std::ffi::OsStr, delimiter: u8) -> Child {
        use std::os::unix::ffi::OsStrExt;
        let cstr = |b: &[u8]| std::ffi::CString::new(b.to_vec()).unwrap_or_default();
        let prog = cstr(command.as_bytes());
        let d = cstr(b"--delimiter");
        let e = cstr(char_escaped(delimiter).as_bytes());
        let argv = [prog.as_ptr(), d.as_ptr(), e.as_ptr(), std::ptr::null()];
        let mut p_in = [-1; 2];
        let mut p_out = [-1; 2];
        let mut p_err = [-1; 2];
        let mut p_exec = [-1; 2];
        // SAFETY: pipes, fork, and only dup2/execvp/write/_exit in the child
        unsafe {
            cloexec_pipe(&mut p_in);
            cloexec_pipe(&mut p_out);
            cloexec_pipe(&mut p_err);
            cloexec_pipe(&mut p_exec);
            let pid = libc::fork();
            if pid == 0 {
                libc::dup2(p_in[0], 0);
                libc::dup2(p_out[1], 1);
                libc::dup2(p_err[1], 2);
                libc::execvp(prog.as_ptr(), argv.as_ptr());
                libc::write(p_exec[1], b"x".as_ptr().cast(), 1);
                libc::_exit(127);
            }
            libc::close(p_in[0]);
            libc::close(p_out[1]);
            libc::close(p_err[1]);
            libc::close(p_exec[1]);
            // the child writes to the close-on-exec pipe only if its exec
            // failed: then it is reaped at once and counts as exited
            let mut b = [0u8; 1];
            let failed = pid > 0 && libc::read(p_exec[0], b.as_mut_ptr().cast(), 1) == 1;
            libc::close(p_exec[0]);
            if failed {
                let mut st = 0;
                libc::waitpid(pid, &mut st, 0);
            }
            set_nonblock(p_in[1]);
            let mut c = Child {
                pid,
                stdin: p_in[1],
                stdout: p_out[0],
                _stderr: p_err[0],
                outq: Vec::new(),
                inbuf: Vec::new(),
                eof: false,
                exited: pid < 0 || failed,
            };
            // `Lwt_unix.wait4 [] pid` checks once at once (WNOHANG)
            if !failed {
                c.reap();
            }
            c
        }
    }

    /// The SIGCHLD handler of Lwt: notice an exit (an event-loop step)
    fn reap(&mut self) {
        if !self.exited {
            let mut st = 0;
            // SAFETY: waitpid on our own child
            let r = unsafe { libc::waitpid(self.pid, &mut st, libc::WNOHANG) };
            if r == self.pid || r < 0 {
                self.exited = true;
            }
        }
    }

    /// `process#state = Lwt_process.Running` (as last noticed)
    fn running(&mut self) -> bool {
        !self.exited
    }

    /// `post`: queue the message and its delimiter, write what can be
    fn post(&mut self, text: &[u8], delimiter: u8) {
        if self.stdin < 0 {
            return;
        }
        self.outq.extend_from_slice(text);
        self.outq.push(delimiter);
        self.flush_some();
    }

    fn flush_some(&mut self) {
        while !self.outq.is_empty() {
            // SAFETY: writing from a live buffer
            let n = unsafe { libc::write(self.stdin, self.outq.as_ptr().cast(), self.outq.len()) };
            if n < 0 {
                let e = std::io::Error::last_os_error();
                if e.kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                if e.kind() == std::io::ErrorKind::WouldBlock {
                    return;
                }
                // EPIPE without SIGPIPE killing us cannot happen (default
                // action); other errors: drop the data
                self.outq.clear();
                return;
            }
            self.outq.drain(..n as usize);
        }
    }

    /// `process#terminate` (SIGKILL, if not known to have exited)
    fn terminate(&self) {
        if self.pid > 0 && !self.exited {
            // SAFETY: signalling our own child
            unsafe {
                libc::kill(self.pid, libc::SIGKILL);
            }
        }
    }
}

const MOHA: usize = 0;
const SIM: usize = 1;
const SA: usize = 2;

// ---------------------------------------------------------------------
// The switchman
// ---------------------------------------------------------------------

pub struct Switchman {
    delimiter: u8,
    kids: Vec<Child>,
    moha_box: HashMap<i64, (MohaH, usize)>,
    moha_id: i64,
    sa_box: HashMap<i64, SaTarget>,
    sa_id: i64,
    sim_box: BTreeMap<i64, usize>,
    sim_id: i64,
    slots: Vec<Option<Res<V>>>,
    kasa_locator: Vec<(RefinedInfluenceNode, Loc)>,
    current_id: Option<i64>,
    /// `project_parse`s whose request failed after they were started
    /// (`[id,["ProjectParse",...] junk`): they go on in the background
    bg: Vec<(usize, kappa_terms::pattern::SharingLevel, Overwrites)>,
}

/// The handles of `kappaswitchman_mpi.ml` (how an answer is written)
enum H {
    Nothing,
    Raw,
    String,
}

impl Switchman {
    /// `new Kappaswitchman_agents_client.t exec_command message_delimiter`
    pub fn new(exec_command: &[u8], delimiter: u8) -> Switchman {
        use std::os::unix::ffi::OsStrExt;
        let cmd = |by: &[u8]| -> std::ffi::OsString {
            // Re.replace_string (Re.str "KappaSwitchman") ~by: every match
            let pat = b"KappaSwitchman";
            let mut o = Vec::new();
            let mut i = 0;
            while i < exec_command.len() {
                if exec_command[i..].starts_with(pat) {
                    o.extend_from_slice(by);
                    i += pat.len();
                } else {
                    o.push(exec_command[i]);
                    i += 1;
                }
            }
            std::ffi::OsStr::from_bytes(&o).to_owned()
        };
        let kamoha = Child::spawn(&cmd(b"KaMoHa"), delimiter);
        let kasim = Child::spawn(&cmd(b"KaSimAgent"), delimiter);
        let kasa = Child::spawn(&cmd(b"KaSaAgent"), delimiter);
        Switchman {
            delimiter,
            kids: vec![kamoha, kasim, kasa],
            moha_box: HashMap::new(),
            moha_id: 0,
            sa_box: HashMap::new(),
            sa_id: 0,
            sim_box: BTreeMap::new(),
            sim_id: 0,
            slots: Vec::new(),
            kasa_locator: Vec::new(),
            current_id: None,
            bg: Vec::new(),
        }
    }

    pub fn terminate(&self) {
        for k in &self.kids {
            k.terminate();
        }
    }

    /// `is_running` of the manager: the three agents run
    fn is_running(&mut self) -> bool {
        // OCaml evaluates `&&` left to right: kamoha, kasim, kasa
        self.kids[MOHA].running() && self.kids[SIM].running() && self.kids[SA].running()
    }

    fn new_slot(&mut self) -> usize {
        self.slots.push(None);
        self.slots.len() - 1
    }

    fn fill(&mut self, s: usize, r: Res<V>) -> usize {
        self.slots[s] = Some(r);
        s
    }

    // ----- the clients -----

    /// `Kamoha_client.message handle request` (the request without id)
    fn moha(&mut self, h: MohaH, request: &[u8]) -> usize {
        let s = self.new_slot();
        if self.is_running() {
            let mut m = format!("[{},", self.moha_id).into_bytes();
            m.extend_from_slice(request);
            m.push(b']');
            let d = self.delimiter;
            self.kids[MOHA].post(&m, d);
            self.moha_box.insert(self.moha_id, (h, s));
            self.moha_id += 1;
            s
        } else {
            self.fill(s, err_str("kamoha agent has died"))
        }
    }

    /// `Kasa_client.raw_message` (`request`: the data)
    fn kasa_raw(&mut self, target: impl FnOnce(usize) -> SaTarget, request: &[u8]) -> usize {
        let s = self.new_slot();
        if self.kids[SA].running() {
            let mut m = format!("{{id:{},data:", self.sa_id).into_bytes();
            m.extend_from_slice(request);
            m.push(b'}');
            let d = self.delimiter;
            self.kids[SA].post(&m, d);
            self.sa_box.insert(self.sa_id, target(s));
            self.sa_id += 1;
            s
        } else {
            let t = target(s);
            let m = kasa_errors::uncaught_exit("kasa_client", "KaSa agent is dead");
            self.kasa_answer(t, err_str(m));
            s
        }
    }

    fn kasa(&mut self, request: &Json) -> usize {
        self.kasa_raw(SaTarget::Slot, &jbytes(request))
    }

    /// `Kasim_client.message request`: `Err` is an exception of the writer
    fn sim(&mut self, request: &[u8]) -> usize {
        let s = self.new_slot();
        if self.is_running() {
            self.sim_id += 1;
            let mut m = format!("{{\"id\":{},\"data\":", self.sim_id).into_bytes();
            m.extend_from_slice(request);
            m.push(b'}');
            let d = self.delimiter;
            self.kids[SIM].post(&m, d);
            self.sim_box.insert(self.sim_id, s);
            s
        } else {
            self.fill(s, err_str("Kasim has died"))
        }
    }

    // ----- the event loop -----

    /// Wait for a slot (OCaml: the request's promise); `None`: it never
    /// comes (the agents are gone)
    fn wait(&mut self, s: usize) -> Result<Res<V>, Fatal> {
        loop {
            if let Some(r) = self.slots[s].take() {
                return Ok(r);
            }
            if !self.pump(false)? {
                // nothing left to wait for: OCaml waits for ever
                flush_stdout();
                kamoha::cli::hang();
            }
        }
    }

    /// One round of `poll` over the agents (and stdin if `with_stdin`):
    /// writes the queued requests, reads and dispatches the answers.
    /// `false`: there is nothing to wait for any more.
    fn pump(&mut self, with_stdin: bool) -> Result<bool, Fatal> {
        let mut fds = Vec::new();
        let mut who = Vec::new();
        for (k, c) in self.kids.iter().enumerate() {
            if !c.eof && c.stdout >= 0 {
                fds.push(libc::pollfd { fd: c.stdout, events: libc::POLLIN, revents: 0 });
                who.push((k, true));
            }
            if !c.outq.is_empty() {
                fds.push(libc::pollfd { fd: c.stdin, events: libc::POLLOUT, revents: 0 });
                who.push((k, false));
            }
        }
        if with_stdin {
            fds.push(libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 });
            who.push((usize::MAX, true));
        }
        if fds.is_empty() {
            return Ok(false);
        }
        // SAFETY: valid pollfd array
        let n = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, -1) };
        if n < 0 {
            return Ok(true);
        }
        for (i, p) in fds.iter().enumerate() {
            if p.revents == 0 {
                continue;
            }
            let (k, read) = who[i];
            if k == usize::MAX {
                continue;
            }
            if !read {
                self.kids[k].flush_some();
                if p.revents & (libc::POLLERR | libc::POLLHUP) != 0 && p.revents & libc::POLLOUT == 0 {
                    self.kids[k].outq.clear();
                }
                continue;
            }
            let mut buf = vec![0u8; 65536];
            // SAFETY: reading into a live buffer
            let r = unsafe { libc::read(p.fd, buf.as_mut_ptr().cast(), buf.len()) };
            if r <= 0 {
                if r < 0 && std::io::Error::last_os_error().kind() == std::io::ErrorKind::Interrupted {
                    continue;
                }
                self.kids[k].eof = true;
                continue;
            }
            buf.truncate(r as usize);
            for c in buf {
                if c != self.delimiter {
                    self.kids[k].inbuf.push(c);
                    continue;
                }
                let m = std::mem::take(&mut self.kids[k].inbuf);
                match k {
                    MOHA => self.moha_receive(&m)?,
                    SIM => self.sim_receive(&m)?,
                    _ => self.kasa_receive(&m)?,
                }
            }
        }
        self.reap();
        Ok(true)
    }

    /// Notice the agents that exited (Lwt's SIGCHLD handler, run by the
    /// event loop)
    pub fn reap(&mut self) {
        for k in &mut self.kids {
            k.reap();
        }
    }

    /// `Kamoha_client.receive`
    fn moha_receive(&mut self, text: &[u8]) -> Result<(), Fatal> {
        let mut lb = Lb::new(text);
        let r: R<()> = (|| {
            lb.read_lbr()?;
            lb.read_space()?;
            let id = lb.read_int()?;
            lb.read_space()?;
            let Some(&(h, s)) = self.moha_box.get(&id) else {
                return Err(Exn::Raw("Not_found".into()));
            };
            // read_result f = read_next_item (Result_util.read_t f ...)
            let v = next(&mut lb, |lb| {
                read_result(lb, |lb| match h {
                    MohaH::Ast => read_parsing_compil(lb).map(|c| V::Ast(Rc::new(c))),
                    MohaH::Nothing => {
                        lb.skip_json()?;
                        Ok(V::Raw(b"null".to_vec()))
                    }
                    MohaH::Catalog | MohaH::Info => raw_value(lb).map(V::Raw),
                })
            })?;
            self.slots[s] = Some(v);
            self.run_bg();
            self.moha_box.remove(&id);
            lb.read_rbr()
        })();
        r.map_err(|e| e.to_ocaml())
    }

    /// The background `project_parse`s whose AST came
    fn run_bg(&mut self) {
        let mut k = 0;
        while k < self.bg.len() {
            let s = self.bg[k].0;
            if self.slots[s].is_none() {
                k += 1;
                continue;
            }
            let (s, sharing, ov) = self.bg.remove(k);
            if let Some(Ok((V::Ast(c), _))) = self.slots[s].take() {
                self.after_parse(&c, sharing, &ov);
            }
        }
    }

    /// `Kasim_client.new_client#receive` (`Mpi_message_j.message_of_string
    /// read_response`)
    fn sim_receive(&mut self, text: &[u8]) -> Result<(), Fatal> {
        let mut lb = Lb::new(text);
        let mut id = None;
        let mut data = None;
        let r: R<()> = lb.read_record(|lb, k| {
            match k {
                b"id" => {
                    lb.read_space()?;
                    id = Some(lb.read_int()?)
                }
                b"data" => {
                    lb.read_space()?;
                    data = Some(read_result(lb, read_response_content)?)
                }
                _ => return Ok(false),
            }
            Ok(true)
        });
        r.map_err(|e| e.to_ocaml())?;
        let Some(data) = data else { return Err(lb.atd("Missing record field data").to_ocaml()) };
        let Some(id) = id else { return Err(lb.atd("Missing record field id").to_ocaml()) };
        if let Some(s) = self.sim_box.remove(&id) {
            self.slots[s] = Some(data);
        }
        Ok(())
    }

    /// `Kasa_client.receive` (`reply_of_string`)
    fn kasa_receive(&mut self, text: &[u8]) -> Result<(), Fatal> {
        let j = Lb::new(text).basic_from_string().map_err(|e| e.to_ocaml())?;
        let (id, out) = match &j {
            Json::Assoc(l)
                if l.len() == 3
                    && l[0].0 == "id"
                    && matches!(l[0].1, Json::Int(_))
                    && l[1].0 == "code"
                    && matches!(&l[1].1, Json::String(c) if c == "ERROR" || c == "SUCCESS")
                    && l[2].0 == "data" =>
            {
                let Json::Int(id) = l[0].1 else { return Ok(()) };
                if matches!(&l[1].1, Json::String(c) if c == "ERROR") {
                    let e = kappa_params::exception_without_parameter::of_json(&l[2].1).map_err(|e| jexn(e).to_ocaml())?;
                    let msgs = kasa_errors::messages_of_exceptions(&e).into_iter().map(Msg::new).collect();
                    (id, err_msgs(msgs))
                } else {
                    (id, ok(V::Json(l[2].1.clone())))
                }
            }
            // an invalid response: no id, dropped
            _ => return Ok(()),
        };
        let Some(t) = self.sa_box.remove(&id) else { return Err("Not_found".into()) };
        self.kasa_answer(t, out);
        Ok(())
    }

    /// The continuation of a KaSa answer
    fn kasa_answer(&mut self, t: SaTarget, out: Res<V>) {
        match t {
            SaTarget::Slot(s) => {
                self.slots[s] = Some(out);
            }
            // init_static_analyser_raw's check, then the locator request
            SaTarget::Init(s) => {
                let out = match out {
                    Ok((V::Json(Json::Null), st)) => Ok((V::Raw(b"null".to_vec()), st)),
                    Ok((V::Json(x), _)) => err_str(kasa_errors::uncaught_exit(
                        "kasa_client",
                        &format!("Not a KaSa INIT response: {}", x.to_compact_string()),
                    )),
                    o => o,
                };
                match out {
                    Err(e) => {
                        self.kasa_locator = Vec::new();
                        self.slots[s] = Some(Err(e));
                    }
                    Ok(_) => {
                        let req = Json::List(vec![Json::str("INFLUENCE_MAP_NODES_LOCATION")]);
                        self.kasa_raw(|_| SaTarget::Locator(s), &jbytes(&req));
                        // (the slot made by kasa_raw stays unused)
                    }
                }
            }
            SaTarget::Locator(s) => {
                let r = match out {
                    Ok((V::Json(x), _)) => match pj::pos_of_rules_and_vars_of_json(&x) {
                        Ok(infos) => {
                            self.kasa_locator = infos;
                            ok(V::Raw(b"null".to_vec()))
                        }
                        // an exception in a continuation: the request's
                        // promise fails, Lwt_main.run raises
                        Err(e) => Err((Errs::Raw(ocaml_compat::ostr::into_bytes(jexn(e).to_ocaml())), "FATAL")),
                    },
                    Ok(_) => ok(V::Raw(b"null".to_vec())),
                    Err(e) => {
                        self.kasa_locator = Vec::new();
                        Err(e)
                    }
                };
                self.slots[s] = Some(r);
            }
        }
    }

    // ----- the requests -----

    /// `Kappaswitchman_mpi.on_message`: the message to post, or the fatal
    /// exception
    pub fn on_message(&mut self, text: &[u8]) -> Result<Vec<u8>, Fatal> {
        // UB-146 (fixed): the id of an earlier failed request is forgotten
        self.current_id = None;
        let mut lb = Lb::new(text);
        match self.read(&mut lb) {
            Ok(Ok((id, h, r))) => {
                self.current_id = None;
                Ok(answer(id, h, r)?)
            }
            Ok(Err(fatal)) => Err(fatal),
            Err(e) => Ok(match self.current_id {
                Some(id) => {
                    let mut o = format!("[{id},").into_bytes();
                    write_t(&mut o, &err_str(format!("Exception raised: {}", e.to_ocaml())));
                    o.push(b']');
                    o
                }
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
                    jbytes(&Json::String(m))
                }
            }),
        }
    }

    /// The synchronous part (`Err`: an exception caught by `on_message`),
    /// then the answer (`Ok(Err)`: a fatal error while waiting)
    #[allow(clippy::type_complexity)]
    fn read(&mut self, lb: &mut Lb) -> R<Result<(i64, H, Res<V>), Fatal>> {
        lb.read_lbr()?;
        lb.read_space()?;
        let id = lb.read_int()?;
        lb.read_space()?;
        self.current_id = Some(id);
        lb.read_comma()?;
        lb.read_space()?;
        lb.read_lbr()?;
        lb.read_space()?;
        let cst = read_string(lb)?;
        lb.read_space()?;
        let pending = self.directive(lb, &cst)?;
        let tail: R<()> = (|| {
            lb.read_rbr()?;
            lb.read_space()?;
            lb.read_rbr()
        })();
        if let Err(e) = tail {
            if let Pending::ProjectParse(s, sharing, ov) = pending {
                self.bg.push((s, sharing, ov));
                self.run_bg();
            }
            return Err(e);
        }
        Ok(self.finish(pending).map(|(h, r)| (id, h, r)))
    }

    /// Wait for the answer of a directive
    fn finish(&mut self, p: Pending) -> Result<(H, Res<V>), Fatal> {
        Ok(match p {
            Pending::Now(h, r) => (h, r),
            Pending::Slot(h, s) => (h, self.wait(s)?),
            Pending::Sim(expected, h, s) => {
                let r = self.wait(s)?;
                (h, sim_result(&expected, r))
            }
            Pending::Kasa(conv, h, s) => {
                let r = self.wait(s)?;
                let r = match r {
                    Ok((V::Json(x), _)) => match conv(&x) {
                        Ok(v) => ok(v),
                        Err(e) => return Err(jexn(e).to_ocaml()),
                    },
                    o => o,
                };
                (h, r)
            }
            Pending::KasaInit(s) => {
                let r = match self.wait(s)? {
                    Ok((V::Json(Json::Null), _)) => ok(V::Raw(b"null".to_vec())),
                    Ok((V::Json(x), _)) => err_str(kasa_errors::uncaught_exit(
                        "kasa_client",
                        &format!("Not a KaSa INIT response: {}", x.to_compact_string()),
                    )),
                    o => o,
                };
                (H::Nothing, r)
            }
            Pending::ProjectParse(s, sharing, overwrites) => (H::Nothing, self.project_parse(s, sharing, overwrites)?),
        })
    }

    /// `project_parse ~patternSharing overwrites`
    fn project_parse(
        &mut self,
        s: usize,
        sharing: kappa_terms::pattern::SharingLevel,
        overwrites: Vec<(String, kappa_ds::nbr::Nbr)>,
    ) -> Result<Res<V>, Fatal> {
        let out = match self.wait(s)? {
            Ok((V::Ast(c), _)) => c,
            Ok(_) => return Ok(ok(V::Raw(b"null".to_vec()))),
            Err(e) => return Ok(Err(e)),
        };
        let (load, locators) = self.after_parse(&out, sharing, &overwrites);
        let load = sim_result(b"SimulationLoad", self.wait(load)?);
        match load {
            Err(e) => Ok(Err(e)),
            Ok(_) => {
                let r = self.wait(locators)?;
                match r {
                    Err((Errs::Raw(m), "FATAL")) => Err(ocaml_compat::ostr::of_bytes(&m)),
                    r => Ok(r),
                }
            }
        }
    }

    /// `project_parse` once the AST came: the load and the KaSa locators
    /// are started (their slots)
    fn after_parse(
        &mut self,
        out: &ParsingCompil,
        sharing: kappa_terms::pattern::SharingLevel,
        overwrites: &[(String, kappa_ds::nbr::Nbr)],
    ) -> (usize, usize) {
        // secret_simulation_load (posted first)
        let ast = compil_to_json_string(out);
        let mut req = String::from("[\"SimulationLoad\",{\"pattern_sharing\":");
        sharing.to_json().write(&mut req);
        req.push_str(",\"ast\":");
        req.push_str(&ast);
        req.push_str(",\"variable_overwritten\":[");
        for (i, (n, v)) in overwrites.iter().enumerate() {
            if i > 0 {
                req.push(',');
            }
            req.push('[');
            Json::String(n.clone()).write(&mut req);
            req.push(',');
            v.to_yojson().write(&mut req);
            req.push(']');
        }
        req.push_str("]}]");
        let load = self.sim(&ocaml_compat::ostr::into_bytes(req));
        // init_static_analyser, then the locators
        let mut init = b"[ \"INIT\", ".to_vec();
        init.extend_from_slice(&ocaml_compat::ostr::into_bytes(ast));
        init.push(b']');
        let locators = self.new_slot();
        self.kasa_raw(|_| SaTarget::Init(locators), &init);
        (load, locators)
    }

    fn directive(&mut self, lb: &mut Lb, cst: &str) -> R<Pending> {
        use Pending::{Kasa, Now, Sim, Slot};
        let accuracy = |lb: &mut Lb| -> R<Option<AccuracyLevel>> {
            let j = next(lb, |lb| lb.read_json())?;
            to_option(&j, pj::accuracy_of_json)
        };
        Ok(match cst {
            // KaMoHa
            "FileCatalog" => Slot(H::Raw, self.moha(MohaH::Catalog, b"[\"FileCatalog\"]")),
            "FileCreate" => {
                let position = next(lb, read_int)?;
                let id = next(lb, read_string)?;
                let content = next(lb, read_string)?;
                let mut r = format!("[\"FileCreate\",{position},").into_bytes();
                r.extend(jbytes(&Json::String(id)));
                r.push(b',');
                r.extend(jbytes(&Json::String(content)));
                r.push(b']');
                Slot(H::Nothing, self.moha(MohaH::Nothing, &r))
            }
            "FileGet" => {
                let id = next(lb, read_string)?;
                let mut r = b"[\"FileGet\",".to_vec();
                r.extend(jbytes(&Json::String(id)));
                r.push(b']');
                Slot(H::Raw, self.moha(MohaH::Info, &r))
            }
            "FileMove" => {
                let position = next(lb, read_int)?;
                let id = next(lb, read_string)?;
                let mut r = format!("[\"FileMove\",{position},").into_bytes();
                r.extend(jbytes(&Json::String(id)));
                r.push(b']');
                Slot(H::Nothing, self.moha(MohaH::Nothing, &r))
            }
            "FileUpdate" => {
                let id = next(lb, read_string)?;
                let content = next(lb, read_string)?;
                let mut r = b"[\"FileUpdate\",".to_vec();
                r.extend(jbytes(&Json::String(id)));
                r.push(b',');
                r.extend(jbytes(&Json::String(content)));
                r.push(b']');
                Slot(H::Nothing, self.moha(MohaH::Nothing, &r))
            }
            "FileDelete" => {
                let id = next(lb, read_string)?;
                let mut r = b"[\"FileDelete\",".to_vec();
                r.extend(jbytes(&Json::String(id)));
                r.push(b']');
                Slot(H::Nothing, self.moha(MohaH::Nothing, &r))
            }
            "ProjectOverwrite" => {
                let id = next(lb, read_string)?;
                let content = next(lb, read_parsing_compil)?;
                let mut r = b"[\"ProjectOverwrite\",".to_vec();
                r.extend(jbytes(&Json::String(id)));
                r.push(b',');
                r.extend(cbytes(&content));
                r.push(b']');
                Slot(H::Nothing, self.moha(MohaH::Nothing, &r))
            }
            // KaSa
            "INIT" => {
                let compil = next(lb, read_parsing_compil)?;
                let mut r = b"[ \"INIT\", ".to_vec();
                r.extend(cbytes(&compil));
                r.push(b']');
                Pending::KasaInit(self.kasa_raw(SaTarget::Slot, &r))
            }
            "CONTACT_MAP" => {
                let acc = accuracy(lb)?;
                let req = list_with_accuracy("CONTACT_MAP", acc);
                Kasa(Box::new(|x| Ok(V::Raw(jbytes(x)))), H::Raw, self.kasa(&req))
            }
            "LOCAL_INFLUENCE_MAP" => {
                let acc = next(lb, |lb| lb.read_json())?;
                let fwd = next(lb, read_int_option)?;
                let bwd = next(lb, read_int_option)?;
                let total = next(lb, read_int)?;
                let origin = next(lb, |lb| lb.read_json())?;
                let accuracy = to_option(&acc, pj::accuracy_of_json)?;
                let origin = to_option(&origin, pj::short_influence_node_of_json)?;
                let opt_int = |x: Option<i64>| x.map_or(Json::Null, Json::Int);
                let mut l = vec![Json::str("INFLUENCE_MAP")];
                if let Some(a) = accuracy {
                    l.push(pj::accuracy_to_json(a));
                }
                l.push(opt_int(fwd));
                l.push(opt_int(bwd));
                l.push(Json::Int(total));
                l.push(origin.as_ref().map_or(Json::Null, pj::short_influence_node_to_json));
                Kasa(
                    Box::new(|x| {
                        let (a, total, bwd, fwd, origin, map) = pj::local_influence_map_of_json(x)?;
                        Ok(V::Raw(jbytes(&pj::local_influence_map_to_json(a, total, bwd, fwd, &origin, &map))))
                    }),
                    H::Raw,
                    self.kasa(&Json::List(l)),
                )
            }
            "INFLUENCE_MAP" => {
                let acc = accuracy(lb)?;
                let req = list_with_accuracy("INFLUENCE_MAP", acc);
                Kasa(Box::new(|x| Ok(V::Raw(jbytes(&Json::String(x.to_compact_string()))))), H::Raw, self.kasa(&req))
            }
            "INFLUENCE_MAP_ORIGINAL_NODE" => {
                let req = Json::List(vec![Json::str("INFLUENCE_MAP_ORIGINAL_NODE")]);
                Kasa(Box::new(influence_node), H::Raw, self.kasa(&req))
            }
            "INFLUENCE_MAP_NEXT_NODE" | "INFLUENCE_MAP_PREVIOUS_NODE" => {
                let origin = next(lb, |lb| lb.read_json())?;
                let origin = to_option(&origin, pj::short_influence_node_of_json)?;
                let req = Json::List(vec![
                    Json::str(cst),
                    origin.as_ref().map_or(Json::Null, pj::short_influence_node_to_json),
                ]);
                Kasa(Box::new(influence_node), H::Raw, self.kasa(&req))
            }
            "INFLUENCE_MAP_NODE_AT" => {
                let filename = next(lb, read_string)?;
                let pos = next(lb, read_position)?;
                let found = self.kasa_locator.iter().find(|(_, x)| is_included_in(&filename, pos, x));
                let v = found.map_or(b"null".to_vec(), |(n, _)| jbytes(&pj::refined_influence_node_to_json(n)));
                Now(H::Raw, ok(V::Raw(v)))
            }
            "INFLUENCE_MAP_ALL_NODES" => {
                let acc = accuracy(lb)?;
                let req = list_with_accuracy("INFLUENCE_MAP_ALL_NODES", acc);
                Kasa(
                    Box::new(|x| {
                        let (a, l) = pj::nodes_of_influence_map_of_json(x)?;
                        Ok(V::Raw(jbytes(&pj::nodes_of_influence_map_to_json(a, &l))))
                    }),
                    H::Raw,
                    self.kasa(&req),
                )
            }
            "DEAD_RULES" => Kasa(
                Box::new(|x| Ok(V::Raw(jbytes(&pj::dead_rules_to_json(&pj::dead_rules_of_json(x)?))))),
                H::Raw,
                self.kasa(&Json::List(vec![Json::str("DEAD_RULES")])),
            ),
            "CONDITIONALLY_DEAD_RULES" => Kasa(
                Box::new(|x| {
                    Ok(V::Raw(jbytes(&pj::conditionally_dead_rules_to_json(&pj::conditionally_dead_rules_of_json(x)?))))
                }),
                H::Raw,
                self.kasa(&Json::List(vec![Json::str("CONDITIONALLY_DEAD_RULES")])),
            ),
            "DEAD_AGENTS" => Kasa(
                Box::new(|x| Ok(V::Raw(jbytes(&pj::json_of_dead_agents(&pj::json_to_dead_agents(x)?))))),
                H::Raw,
                self.kasa(&Json::List(vec![Json::str("DEAD_AGENTS")])),
            ),
            "CONDITIONALLY_DEAD_AGENTS" => Kasa(
                Box::new(|x| {
                    Ok(V::Raw(jbytes(&pj::conditionally_dead_agents_to_json(&pj::conditionally_dead_agents_of_json(
                        x,
                    )?))))
                }),
                H::Raw,
                self.kasa(&Json::List(vec![Json::str("CONDITIONALLY_DEAD_AGENTS")])),
            ),
            "NON_WEAKLY_REVERSIBLE_TRANSITIONS" => Kasa(
                Box::new(|x| {
                    Ok(V::Raw(jbytes(&pj::separating_transitions_to_json(&pj::separating_transitions_of_json(x)?))))
                }),
                H::Raw,
                self.kasa(&Json::List(vec![Json::str("NON_WEAKLY_REVERSIBLE_TRANSITIONS")])),
            ),
            "CONSTRAINTS" => Kasa(
                Box::new(|x| {
                    let l = pj::lemmas_list_of_json_gen(x, &mut |j| pj::interface_light_of_json(j))?;
                    Ok(V::Raw(jbytes(&pj::lemmas_list_to_json_gen(&l, &mut |i| pj::interface_light_to_json(i)))))
                }),
                H::Raw,
                self.kasa(&Json::List(vec![Json::str("CONSTRAINTS")])),
            ),
            "POLYMERS" => {
                let acc_cm = next(lb, |lb| lb.read_json())?;
                let acc_scc = next(lb, |lb| lb.read_json())?;
                let cm = to_option(&acc_cm, pj::accuracy_of_json)?;
                let scc = to_option(&acc_scc, pj::accuracy_of_json)?;
                let mut l = vec![Json::str("POLYMERS")];
                match (cm, scc) {
                    (None, None) => {}
                    (Some(a), None) => l.push(pj::accuracy_to_json(a)),
                    (Some(a), Some(b)) => {
                        l.push(pj::accuracy_to_json(a));
                        l.push(pj::accuracy_to_json(b));
                    }
                    (None, Some(b)) => {
                        l.push(pj::accuracy_to_json(AccuracyLevel::Low));
                        l.push(pj::accuracy_to_json(b));
                    }
                }
                Kasa(
                    Box::new(|x| {
                        let (a, b, s) = pj::scc_of_json(x)?;
                        Ok(V::Raw(jbytes(&pj::scc_to_json(a, b, &s))))
                    }),
                    H::Raw,
                    self.kasa(&Json::List(l)),
                )
            }
            // KaSim
            "ProjectParse" => {
                let sharing = next(lb, |lb| {
                    let j = lb.basic_from_lexbuf()?;
                    kappa_terms::pattern::SharingLevel::of_json(&j).map_err(type_error)
                })?;
                let overwrites = next(lb, |lb| {
                    lb.read_list(|lb| {
                        // JsonUtil.read_compact_pair read_string Nbr.read_t
                        lb.read_lbr()?;
                        lb.read_space()?;
                        let x = read_string(lb)?;
                        lb.read_space()?;
                        lb.read_comma()?;
                        lb.read_space()?;
                        let j = lb.basic_from_lexbuf()?;
                        let y = kappa_ds::nbr::Nbr::of_yojson(&j).map_err(type_error)?;
                        lb.read_space()?;
                        lb.read_rbr()?;
                        Ok((x, y))
                    })
                })?;
                // secret_project_parse is posted at once
                let s = self.moha(MohaH::Ast, b"[\"ProjectParse\"]");
                Pending::ProjectParse(s, sharing, overwrites)
            }
            "SimulationContinue" => {
                let p = next(lb, read_string)?;
                Sim(b"SimulationContinue".to_vec(), H::Nothing, self.sim(&variant("SimulationContinue", &jstr(&p))))
            }
            "SimulationDelete" => Sim(b"SimulationDelete".to_vec(), H::Nothing, self.sim(b"\"SimulationDelete\"")),
            "SimulationDetailFileLine" => {
                let p = next(lb, read_string)?;
                Sim(b"SimulationDetailFileLine".to_vec(), H::Raw, self.sim(&variant("SimulationDetailFileLine", &jstr(&p))))
            }
            "SimulationDetailDIN" => {
                let p = next(lb, read_string)?;
                Sim(b"SimulationDetailDIN".to_vec(), H::Raw, self.sim(&variant("SimulationDetailDIN", &jstr(&p))))
            }
            "SimulationDetailLogMessage" => {
                Sim(b"SimulationDetailLogMessage".to_vec(), H::String, self.sim(b"\"SimulationDetailLogMessage\""))
            }
            "SimulationDetailPlot" => {
                let Request::DetailPlot(offset, points) = next(lb, proto::read_plot_limit)? else {
                    return Err(Exn::Raw("Assert_failure".into()));
                };
                let p = format!("{{\"offset\":{},\"nb_points\":{}}}", proto::int_nullable(offset), proto::int_nullable(points));
                Sim(b"SimulationDetailPlot".to_vec(), H::Raw, self.sim(&variant("SimulationDetailPlot", p.as_bytes())))
            }
            "SimulationDetailSnapshot" => {
                let p = next(lb, read_string)?;
                Sim(b"SimulationDetailSnapshot".to_vec(), H::Raw, self.sim(&variant("SimulationDetailSnapshot", &jstr(&p))))
            }
            "SimulationInfo" => Sim(b"SimulationInfo".to_vec(), H::Raw, self.sim(b"\"SimulationInfo\"")),
            "SimulationEfficiency" => Sim(b"SimulationEfficiency".to_vec(), H::Raw, self.sim(b"\"SimulationEfficiency\"")),
            "SimulationCatalogFileLine" => {
                Sim(b"SimulationCatalogFileLine".to_vec(), H::Raw, self.sim(b"\"SimulationCatalogFileLine\""))
            }
            "SimulationCatalogDIN" => Sim(b"SimulationCatalogDIN".to_vec(), H::Raw, self.sim(b"\"SimulationCatalogDIN\"")),
            "SimulationCatalogSnapshot" => {
                Sim(b"SimulationCatalogSnapshot".to_vec(), H::Raw, self.sim(b"\"SimulationCatalogSnapshot\""))
            }
            "SimulationParameter" => Sim(b"SimulationParameter".to_vec(), H::Raw, self.sim(b"\"SimulationParameter\"")),
            "SimulationTrace" => Sim(b"SimulationTrace".to_vec(), H::String, self.sim(b"\"SimulationTrace\"")),
            "SimulationOutputsZip" => Sim(b"SimulationOutputsZip".to_vec(), H::String, self.sim(b"\"SimulationOutputsZip\"")),
            "SimulationPause" => Sim(b"SimulationPause".to_vec(), H::Nothing, self.sim(b"\"SimulationPause\"")),
            "SimulationIntervention" => {
                let p = next(lb, read_string)?;
                Sim(b"SimulationIntervention".to_vec(), H::String, self.sim(&variant("SimulationIntervention", &jstr(&p))))
            }
            "SimulationStart" => {
                let p = next(lb, proto::read_simulation_parameter)?;
                // the id is taken before the writer raises on NaN/inf
                let w = proto::simulation_parameter(&p);
                match w {
                    Ok(w) => Sim(b"SimulationStart".to_vec(), H::Raw, self.sim(&variant("SimulationStart", &ocaml_compat::ostr::to_bytes(&w)))),
                    Err(e) => {
                        if self.is_running() {
                            self.sim_id += 1;
                        }
                        return Err(Exn::Json(e.into_bytes()));
                    }
                }
            }
            x => Now(H::Nothing, err_str(format!("Invalid directive: {x}"))),
        })
    }
}

/// The decoding of a KaSa answer (`Err`: the exception raised)
type Conv = Box<dyn FnOnce(&Json) -> Result<V, String>>;

/// `variable_overwritten`
type Overwrites = Vec<(String, kappa_ds::nbr::Nbr)>;

/// A directive under way
enum Pending {
    Now(H, Res<V>),
    Slot(H, usize),
    /// a KaSim request and the response variant it expects
    Sim(Vec<u8>, H, usize),
    /// a KaSa request and the decoding of its `Ok` value
    Kasa(Conv, H, usize),
    /// `init_static_analyser` (its answer must be `null`)
    KasaInit(usize),
    ProjectParse(usize, kappa_terms::pattern::SharingLevel, Vec<(String, kappa_ds::nbr::Nbr)>),
}


fn influence_node(x: &Json) -> Result<V, String> {
    let n = to_option_j(x, pj::refined_influence_node_of_json)?;
    Ok(V::Raw(n.as_ref().map_or(b"null".to_vec(), |n| jbytes(&pj::refined_influence_node_to_json(n)))))
}

/// `JsonUtil.to_option f` (`Yojson.Basic.Util.to_option`)
fn to_option<T>(j: &Json, f: impl FnOnce(&Json) -> Result<T, String>) -> R<Option<T>> {
    to_option_j(j, f).map_err(jexn)
}

fn to_option_j<T>(j: &Json, f: impl FnOnce(&Json) -> Result<T, String>) -> Result<Option<T>, String> {
    match j {
        Json::Null => Ok(None),
        x => f(x).map(Some),
    }
}

fn list_with_accuracy(name: &str, acc: Option<AccuracyLevel>) -> Json {
    let mut l = vec![Json::str(name)];
    if let Some(a) = acc {
        l.push(pj::accuracy_to_json(a));
    }
    Json::List(l)
}

/// `JsonUtil.read_option Yojson.Basic.read_int`
fn read_int_option(lb: &mut Lb) -> R<Option<i64>> {
    if lb.read_null_if_possible() {
        Ok(None)
    } else {
        lb.read_int().map(Some)
    }
}

/// `Loc.read_position`: `(line, chr)`
fn read_position(lb: &mut Lb) -> R<(i64, i64)> {
    let j = lb.basic_from_lexbuf()?;
    match &j {
        Json::Assoc(l) if l.len() == 2 => match (&l[0], &l[1]) {
            ((a, Json::Int(line)), (b, Json::Int(chr))) if a == "line" && b == "chr" => Ok((*line, *chr)),
            ((a, Json::Int(chr)), (b, Json::Int(line))) if a == "chr" && b == "line" => Ok((*line, *chr)),
            _ => Err(Exn::Type("Invalid position".into())),
        },
        _ => Err(Exn::Type("Invalid position".into())),
    }
}

/// `Loc.is_included_in file {line; chr} range`
fn is_included_in(file: &str, (line, chr): (i64, i64), r: &Loc) -> bool {
    let (from, to) = (r.from(), r.to());
    file == r.file()
        && line >= from.line
        && line <= to.line
        && (line != from.line || chr >= from.chr)
        && (line != to.line || chr <= to.chr)
}

fn jstr(s: &str) -> Vec<u8> {
    jbytes(&Json::String(s.to_string()))
}

/// `["Name",arg]`
fn variant(name: &str, arg: &[u8]) -> Vec<u8> {
    let mut o = format!("[\"{name}\",").into_bytes();
    o.extend_from_slice(arg);
    o.push(b']');
    o
}

/// The raw text of the next JSON value
fn raw_value(lb: &mut Lb) -> R<Vec<u8>> {
    let a = lb.pos();
    lb.skip_json()?;
    let b = lb.pos();
    Ok(lb_slice(lb, a, b))
}

fn lb_slice(lb: &Lb, a: usize, b: usize) -> Vec<u8> {
    lb.slice(a, b).to_vec()
}


/// `Result_util.read_t read_ok (read_list read_message)`; the messages are
/// kept as they were written
fn read_result(lb: &mut Lb, read_ok: impl FnOnce(&mut Lb) -> R<V>) -> R<Res<V>> {
    let c = lb.start_any_variant()?;
    if c == b'"' {
        return Err(Exn::Json(b"Not of result type".to_vec()));
    }
    lb.read_space()?;
    let name = lb.map_ident()?;
    lb.read_space()?;
    lb.read_comma()?;
    lb.read_space()?;
    let v = match &name[..] {
        b"Ok" => Ok(read_ok(lb)?),
        b"Error" => Err(Errs::Raw(raw_value(lb)?)),
        x => {
            let mut m = b"Field \"".to_vec();
            m.extend_from_slice(x);
            m.extend_from_slice(b"\" does not belong to the result type");
            return Err(Exn::Json(m));
        }
    };
    lb.read_space()?;
    lb.read_comma()?;
    lb.read_space()?;
    let st = lb.read_int()?;
    let Some(st) = status_code(st) else {
        return Err(Exn::Json(format!("Status {st} is out of the scope of Kappa").into_bytes()));
    };
    lb.read_space()?;
    if c == b'<' {
        lb.read_gt()?;
    } else {
        lb.read_rbr()?;
    }
    lb.read_space()?;
    Ok(match v {
        Ok(v) => Ok((v, st)),
        Err(e) => Err((e, st)),
    })
}

/// `Mpi_message_j.read_response_content` (the argument kept as text)
fn read_response_content(lb: &mut Lb) -> R<V> {
    lb.read_space()?;
    match lb.start_any_variant()? {
        b'"' => {
            let name = lb.finish_string_pub()?;
            Ok(V::Sim(name, None))
        }
        b'[' => {
            lb.read_space()?;
            let name = lb.read_string()?;
            lb.read_space()?;
            lb.read_comma()?;
            lb.read_space()?;
            let arg = raw_value(lb)?;
            lb.read_space()?;
            lb.read_rbr()?;
            Ok(V::Sim(name, Some(arg)))
        }
        _ => {
            let name = lb.map_ident()?;
            lb.read_space()?;
            let arg = if lb.read_gt().is_ok() {
                None
            } else {
                lb.read_until_field_value()?;
                let a = raw_value(lb)?;
                lb.read_space()?;
                lb.read_gt()?;
                Some(a)
            };
            Ok(V::Sim(name, arg))
        }
    }
}

/// The `ok` function of a `Kasim_client` method: the expected variant, or
/// `BadResponse`
fn sim_result(expected: &[u8], r: Res<V>) -> Res<V> {
    match r {
        Ok((V::Sim(name, arg), st)) if name == expected => Ok((V::Raw(arg.unwrap_or_else(|| b"null".to_vec())), st)),
        Ok((V::Sim(name, arg), _)) => {
            // Printexc of `BadResponse response`: a constant variant is
            // an immediate (its hash), one with an argument a block
            let a = match arg {
                None => hash_variant(&name).to_string(),
                Some(_) => "_".to_string(),
            };
            err_str(format!("Kappa_json_api.Kasim_client.BadResponse({a})"))
        }
        o => o,
    }
}

/// `Btype.hash_variant`
fn hash_variant(s: &[u8]) -> i64 {
    let mut accu: i64 = 0;
    for &c in s {
        accu = accu.wrapping_mul(223).wrapping_add(i64::from(c));
    }
    accu &= (1 << 31) - 1;
    if accu > 0x3FFF_FFFF {
        accu - (1 << 31)
    } else {
        accu
    }
}

/// The message answering request `id`
fn answer(id: i64, h: H, r: Res<V>) -> Result<Vec<u8>, Fatal> {
    let r: Res<Vec<u8>> = match r {
        Err((Errs::Raw(m), "FATAL")) => return Err(ocaml_compat::ostr::of_bytes(&m)),
        Err(e) => Err(e),
        Ok((v, st)) => Ok((
            match (h, v) {
                (H::Nothing, _) => b"null".to_vec(),
                (_, V::Raw(b)) => b,
                (_, V::Json(j)) => jbytes(&j),
                (_, V::Ast(c)) => cbytes(&c),
                (_, V::Sim(_, a)) => a.unwrap_or_else(|| b"null".to_vec()),
            },
            st,
        )),
    };
    let mut o = format!("[{id},").into_bytes();
    write_t(&mut o, &r);
    o.push(b']');
    Ok(o)
}

/// The switchman's stdout (`Lwt_io.stdout`)
static STDOUT: std::sync::Mutex<Vec<u8>> = std::sync::Mutex::new(Vec::new());

fn print(b: &[u8]) {
    if let Ok(mut o) = STDOUT.lock() {
        o.extend_from_slice(b);
    }
}

fn flush_stdout() {
    let b = STDOUT.lock().map(|mut o| std::mem::take(&mut *o)).unwrap_or_default();
    write_all(1, &b);
}

/// `KappaSwitchman`: the exit code
pub fn main() -> i32 {
    kamoha::cli::default_sigpipe();
    let argv: Vec<std::ffi::OsString> = std::env::args_os().collect();
    let delimiter = match kamoha::cli::parse_args("Kappa Model Handler", &argv) {
        Ok(d) => d,
        Err(code) => return code,
    };
    // Sys.executable_name: /proc/self/exe on Linux (`current_exe` reads that
    // link), the OS's own call elsewhere (macOS: _NSGetExecutablePath)
    let exe = std::env::current_exe()
        .map(|p| p.as_os_str().as_encoded_bytes().to_vec())
        .unwrap_or_else(|_| argv.first().map(|a| a.as_encoded_bytes().to_vec()).unwrap_or_default());
    let mut sw = Switchman::new(&exe, delimiter);
    let mut message: Vec<u8> = Vec::new();
    let code = 'run: loop {
        flush_stdout();
        // wait for input, reading the agents' late answers meanwhile
        loop {
            let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
            // SAFETY: one valid pollfd
            if unsafe { libc::poll(&mut p, 1, 0) } > 0 {
                break;
            }
            match sw.pump(true) {
                Ok(true) => {}
                Ok(false) => break,
                Err(e) => break 'run fatal(&sw, &e),
            }
        }
        let Some(data) = kasim::agent::read_stdin() else { break 0 };
        for c in data {
            if c != delimiter {
                message.push(c);
                continue;
            }
            let m = std::mem::take(&mut message);
            match sw.on_message(&m) {
                Ok(mut r) => {
                    r.push(delimiter);
                    print(&r);
                    flush_stdout();
                }
                Err(e) => break 'run fatal(&sw, &e),
            }
        }
    };
    flush_stdout();
    // at_exit (fun () -> manager#terminate)
    sw.terminate();
    code
}

/// `Lwt.async_exception_hook` / an exception out of `Lwt_main.run`
fn fatal(_sw: &Switchman, e: &str) -> i32 {
    flush_stdout();
    write_all(2, &ocaml_compat::ostr::into_bytes(format!("Fatal error: exception {e}\n")));
    2
}
