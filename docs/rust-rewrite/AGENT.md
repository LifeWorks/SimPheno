# Interactive KaSim and the simulation agent (Phase 6a)

## Interactive and default modes of `KaSim`

`core/main/KaSim.ml` has three ways to run once the model is compiled:

- `-mode batch`: the simulation runs to its limit, as before;
- `-mode interactive`: the intro line is printed and the toplevel reads
  commands on stdin (`$RUN [pause criteria];`, an intervention effect
  list ended by `;`, `$QUIT;`);
- no `-mode`: the simulation runs (with `Alg_expr.FALSE` as pause
  criteria) and the toplevel is entered only after Ctrl-C (first press in
  the loop: pause; a second press, or one outside the loop, raises
  `Sys.Break`: `***Interrupted by user out of simulation loop***`, exit 1).

The Rust port is in `rust/crates/kasim/src/lib.rs` (`interactive_loop`,
`toplevel`, `read_interactive_command`, `input_modifications`, `finalize`)
and `rust/crates/kasim/src/evaluator.rs` (port of `core/grammar/evaluator.ml`:
`get_pause_criteria`, `do_interactive_directives`). The parser entry points
(`Kparser4.interactive_command`, `standalone_bool_expr`,
`standalone_effect_list` and the `KappaParser` ones for `-syntax 3`) are
in `kappa_grammar::driver`. Upstream behaviours kept on purpose:

- every `$RUN`/intervention is compiled against the model *as compiled
  at start* (`init_result.env`), and `finalize` uses it as well;
- `Syntax_Error`/`Malformed_Decl` of a command are printed (`Pp.error`)
  and the toplevel goes on; other exceptions end the program;
- an intervention that uses a bond was refused (UB-24); fixed in Rust
  (batch b1): only a link type the model does not have is refused.

### stdout: `Lwt_io.stdout` and `Format`

The prompts (`> `, `✔ `) and the intro are written with `Lwt_io` (a
4096-byte buffer written out by Lwt), everything else with `Format`
(written at once). `kasim::lwt` models `Lwt_io.stdout` (and `Lwt_io.stdin`:
4096-byte `read`s; `Tools.read_input`'s 65536-byte Stdlib channel): the
buffer is written out when full, when stdin must be refilled (Lwt's
auto-flusher runs while the program waits) and at exit.

**Timing dependence (OCaml).** The auto-flusher's write is a job of Lwt's
thread pool, racing with the main thread that goes on printing with
`Format` once the stdin read is back. Which comes first is decided by
the scheduler: with the same input, two OCaml runs can order the prompts
and the last progress bar differently (observed: `mods` sessions 2/12
runs, the 6 kB `long` session 4/12 runs). Rust always writes the buffer
out at the refill, before what follows, which is what OCaml does in most
runs. `dev/oracle/interactive_compare.sh` runs OCaml up to 25 times and
accepts a session when one OCaml run is byte-identical to Rust.

### Gate: `dev/oracle/interactive_compare.sh`

```
dev/oracle/interactive_compare.sh _build/install/default/bin rust/target/release OUT
```

The sessions are in `dev/oracle/interactive/sessions.txt` (models and
stdin files next to it): syntax 4 and 3, run/quit/EOF, partial commands,
syntax errors, malformed commands, pause criteria adding patterns,
`[T] =` refusal, interventions of every kind (`$ADD`, `$DEL`, `$APPLY`,
`$SNAPSHOT`, `$PRINT`, `$DIN`, `$TRACK`, `$UPDATE`, `$STOP`, `$SPECIES_OF`),
tokens, counters, multi-line commands, a 6 kB input (several stdin
refills), stories (KaStor), `-trace`, `--debug`, the default mode with and
without input, and the "file exists, overwrite? (y/n)" prompt. stdout,
stderr, exit status and every file written are compared (uuid masked,
`profiling.*` and `compression_status.txt` dropped: they hold timings).

Ctrl-C (`Sys.Break`, pause of the default mode) is implemented
(`kasim::lwt`: SIGINT handler without `SA_RESTART`, `Failure::Break`) but
not part of the gate: when the signal lands is timing.

## `KaSimAgent`

`kappy` talks to OCaml `KappaSwitchman`, which spawns `KaMoHa` (parsing),
`KaSaAgent` (static analyses), `KaStor` (stories) and `KaSimAgent`
(simulation) and finds them next to its own executable
(`Sys.executable_name`, i.e. `/proc/self/exe`: copy `KappaSwitchman`, do
not symlink it). The Rust `KaSimAgent` is a second binary of the `kasim`
crate (`rust/crates/kasim/src/agent_main.rs`, code in
`rust/crates/kasim/src/agent/`):

| OCaml | Rust |
|---|---|
| `core/agents/KaSimAgent.ml`, `agent_common.ml`, `app_args.ml`, `common_args.ml`, `agent_args.ml` | `agent/mod.rs` (`main`, `parse_args`) |
| `core/api/kasim_mpi.ml`, `mpi_message_j.ml`, `api_types_j.ml` (atdgen), `Result_util.write_t` | `agent/proto.rs` |
| `core/api/kasim_runtime.ml`, `environment_memory.ml`, `api_data.ml` | `agent/mod.rs` (`Manager`) |
| `core/api/kappa_facade.ml` | `agent/facade.rs` |
| `core/api/fakezip.ml`, `crc32.ml`, `base64.ml` | `agent/zip.rs` |

Protocol: a request is a JSON message `{"id":N,"data":request}` ended by
the delimiter (`--delimiter`, `Scanf.unescaped`; default `\x1e`); each
gets one response `{"id":N,"data":["Ok",content,200]}` or
`{"id":N,"data":["Error",[messages],400|404|409]}` plus the delimiter, in
request order. EOF on stdin ends the agent (exit 0), even with a
simulation running. A request that cannot be decoded, a plot request
whose offset is past the end (UB-25), a model whose `%def` is wrong
(UB-26) or a `plot_period` that is not a finite number make OCaml's agent
die on an uncaught exception (`Fatal error: exception ...`, exit 2): Rust
does the same.

### Scheduling

OCaml runs the simulation as an Lwt thread that yields (`Lwt.pause`)
every 0.1s of CPU time (`Sys.time`); requests are read and answered
between two slices. Rust keeps the same structure: a `RunTask` per
`run_simulation` thread, resumed in `Lwt.pause` order by the main loop
when no request is waiting (`poll` on stdin), with the same CPU-time
slices; `SimulationPause` lets the thread run its current slice to the
end as OCaml does. `Eval.compile` (OCaml yields inside it) and
`Eval.build_initial_state` run to completion at once: requests that
arrive meanwhile only see their result in OCaml as well.

Everything a request sees *while a simulation runs* (progress, plot
length, whether a pause lands before the pause condition...) depends on
CPU speed in OCaml itself and is not comparable. The differential tests
therefore wait until the simulation is stopped (polling
`SimulationInfo`, polls not compared) after every
`SimulationStart`/`SimulationContinue`.

Other non-deterministic outputs, as in OCaml: a `null` seed (the seed
is drawn after `Random.self_init`; the tests fix it), the DOS time/date
of every entry of `SimulationOutputsZip` (`Unix.time ()`; the tests mask
them).

### Gate: `dev/oracle/agent_compare.sh`

```
PYTHON=<python with future and nose> dev/oracle/agent_compare.sh \
  _build/install/default/bin rust/target/release OUT [NFUZZ]
```

1. *corpus*: every model of `tests/integration/{simulation,compiler,
   cflows,boolean_parameters,trace_analysis,kade}` and `examples/` is
   loaded through kappy + OCaml `KappaSwitchman`/`KaMoHa`; the
   `SimulationLoad` requests (with KaMoHa's ASTs) are recorded;
2. *direct*: per model, a scripted sequence (`gen.py`: every request
   kind before/after a simulation exists, plots with limits, ~30
   interventions incl. snapshots of each format and name collisions,
   `$PRINT` to files and to the log, `$DIN` start/stop in json/html/dot,
   syntax and semantic errors, `[T] =`, unknown agents, continue/stop,
   catalogs and every detail id, trace, outputs zip, start while one
   exists, delete and restart, bad pause conditions, a bad plot range
   last) and NFUZZ random sequences over all models are sent to both
   agents (`diff.py`): responses, stdout rest, stderr and exit codes;
3. *switchman*: kappy scenarios (`sw_scen.py`) are recorded at
   `KappaSwitchman`'s stdin and replayed through a `KappaSwitchman` next
   to each agent (`diff_sw.py`);
4. `tests/kappy` with `KAPPY_DIR` pointing at a bin directory holding the
   Rust `KaSimAgent`;
5. *malformed*: ~140 requests that are not JSON, have the wrong JSON
   types, bad escapes, comments, several lines, unknown variants or
   missing fields, and 400 random byte-level mutants of valid requests,
   are sent to both agents (`malformed.py`);
6. *AST mutants*: 4000 corpus ASTs with structural mutations
   (`astfuzz.py`, see "Request decoding").

### Errors inside a step: the graph record of before the step

`Rule_interpreter.t` (Rust `rule_interpreter::Graph`) is a record whose
fields `matchings_of_rule`, `unary_candidates`,
`nb_rectangular_instances_by_cc`, `outdated_elements`, `edges` and
`events_to_block` are functional, `outdated` is mutable and `imp`
(instances, activity tree, tokens, variables, rng, story machinery,
species) is imperative. When an operation raises, OCaml's callers keep
the record they started from (G0): `Kasim_runtime.run_simulation`
(`set_graph` after the step loop and the pause test), the
perturbations, `get_pause_criteria`, and KaSim's toplevel, which catches
`Syntax_Error`/`Malformed_Decl` around a whole command (a `$RUN` too).
What G0 then holds, and how Rust reproduces it
(`rule_interpreter::Journal`, `checkpoint`/`commit`/`rollback`, called
only at those places):

- the functional maps: the first old value of every key written since
  the checkpoint is logged and put back (an undo log, no copy);
- `outdated_elements` and `outdated`: saved at the checkpoint;
- `edges`: every OCaml `Edges` write sets the old value's `tables` to
  `None`, so G0's edges are dead once anything was written: the next use
  raises `Assert_failure` at `core/siteGraphs/edges.ml` (the line of the
  function used). Rust counts the writes and, on rollback, poisons the
  edges if the count changed; each `Edges` function raises the exact
  OCaml assertion (`File "core/siteGraphs/edges.ml", line L, characters
  12-18: Assertion failed`);
- `outdated <- true` is set on G0 itself only by the tracking functions
  applied before any record-creating operation of the step (in practice
  a `$TRACK`/`$SPECIES_OF` of a `%mod` at the start of a step): the
  journal records that G0 is still the current record (`fresh`) and
  marks it outdated then; the next use raises the
  `generic_rule_interpreter.ml` assertion of the function (exact line
  and characters);
- the imperative part keeps the partial update in both.

If `build_initial_state` fails, the agent keeps its reinit graph, which
shares the random state and the counter with the build: Rust gives the
held graph the counter and random state the build left
(`state_interpreter::build_initial_state_or_back`).

Tested by the `neg_*` models (`dev/oracle/agent/models`,
`dev/oracle/interactive/models`): a step or a `MODIFY` fails (negative
token or rate, a failing initial state, tracking from a `%mod`), then
interventions, snapshots, runs and EOF follow.

### Request decoding

`agent/yojson.rs` ports the rules of the `Yojson` 2.1.0 lexer
(`lib/read.mll`, `Safe` and `Basic`) and of `Atdgen_runtime.Oj_run`
that the generated readers use, with the `lexbuf` positions, line
numbers and `long_error` junk; `agent/proto.rs` follows the generated
readers of `mpi_message_j.ml`/`api_types_j.ml`. A request that cannot
be decoded makes both agents die with the same `Yojson.Json_error`,
`Atdgen_runtime.Oj_run.Error` or `Yojson.Basic.Util.Type_error` text
(`dev/oracle/agent/malformed.py`, step 5 of the gate).

The AST of a `SimulationLoad` is read by `Ast.compil_of_json` and the
`of_json` functions under it (`Loc`, `JsonUtil`, `Alg_expr`, `LKappa`,
`Primitives`, `Nbr`, `Operator`). When an AST is wrong in several places,
which error OCaml reports depends on its evaluation order, so the Rust
readers (`kappa_ds::json_read` and the crates' `of_json`) follow it:

- errors are the OCaml exception as `Printexc` prints it
  (`Yojson.Basic.Util.Type_error("msg", _)`, `` `Null `` printed as its
  hash `870828711`; `Not_found`; `Invalid_argument("index out of
  bounds")` for a file index out of range; `Failure("tl")` for an empty
  `filenames`);
- `Not_found` (`List.assoc`) propagates to the closest `try ... with
  Not_found` (`JsonUtil.to_list`/`to_pair`/`to_triple`/`to_map`, `Loc`,
  `rule_of_json`, `compil_of_json`), which names its own message;
  `with Type_error _` handlers (`Alg_expr`, `print_expr`) let other
  exceptions through;
- components of tuples, constructors and records are read right to left,
  `JsonUtil.to_list` reads the last element first, `Loc.annoted_of_yojson`
  reads the location before the value; `compil_of_json`'s fields are an
  exception: their order (`sequential_bonds`, `conflicts`,
  `guard_param_values`, `tokens`, `configurations`, `perturbations`,
  `init`, `observables`, `rules`, `signatures`, `variables`) was measured
  on OCaml's `KaSimAgent`;
- `Yojson.Basic.Util` readers (`Expected int, got null`) and `JsonUtil`
  readers (`` Not a correct `int`: couldn't import from json. ``, with the
  per-field `error_msg` of `compil_of_json`) keep their own messages.

`dev/oracle/agent/astfuzz.py` (step 6 of the gate) breaks corpus ASTs
(random mutations, and two broken siblings of one node) and compares the
agents.

### Not identical

- `--version` prints the Rust build's version string (as `KaSim`;
  DEVIATIONS.md DV-2).

## `KaSaAgent` (Phase 8d)

The static-analysis agent of `KappaSwitchman` (core/agents/KaSaAgent.ml,
core/KaSa_rep/export/kasa_mpi.ml on `Export_to_json`) is the `KaSaAgent`
binary of the `kasa` crate (`kasa::kasa_mpi`, the public views in
`kasa::export_api`, the JSON in `kappa_kasa::public_data_json` /
`remanent_state_json`). Protocol: `{"id":N,"data":request}` (exactly these
two fields, either order) ended by the delimiter; the answer is
`{"id":N,"code":"SUCCESS","data":...}`, or `"code":"ERROR"` with the
session's error log (kept until the next `INIT`), or, for an undecodable
message, `{"code":"ERROR","data":...}` without id. A request whose
arguments cannot be read (accuracy, radius, origin) or an exception raised
by an analysis kills the agent (`Fatal error: exception ...`, exit 2), as
in OCaml. Output: the answers go through a model of `Lwt_io.stdout` (a
4096-byte buffer written straight to the file descriptor when full and
while the agent waits for input); what the analyses print (`Format`,
`Printf`) goes through the `stdout` channel, whose buffer is separate (the
relative order of the two streams depends on it).

Gate: `dev/oracle/kasa_agent_compare.sh OCAML_BIN RUST_BIN OUT [STREAMS
[FUZZ_SEED0:N]]` (driver `dev/oracle/agent/kasa_agent_diff.py`): the AST of
each integration / example / kafuzz model (`oracle_kasa_ast.exe`) and
seeded random streams (requests before `INIT`, `INIT` of the model, of
other models and of broken ASTs, every request kind with valid and invalid
arguments, invalid requests, malformed messages) sent to both agents; plus
command-line cases. `agent_compare.sh` with `RUST_KASA_AGENT=1` puts the
Rust `KaSaAgent` next to `KappaSwitchman` (kappy scenarios on it).

## `KaMoHa` and `KappaSwitchman` (Phase 10)

With these two, kappy runs on an all-Rust stack: `KappaSwitchman` (crate
`switchman`) starts `KaMoHa` (crate `kamoha`), `KaSimAgent` and
`KaSaAgent` from the directory of its own executable (`/proc/self/exe`
with every `KappaSwitchman` replaced; `fork`/`execvp` as `Lwt_process`).

- `KaMoHa` (core/grammar/kamoha_mpi.ml, kfiles.ml): requests
  `[id,["Directive",args...]]` read as `JsonUtil.read_variant` reads them
  (no space before the first `[`, nothing checked after the last `]`, the
  arguments read while the directive runs, so a bad tail is reported after
  the effect); the file catalog reproduces `Hashtbl` + `Mods.DynArray`
  (sparse; UB-144 and UB-145 fixed 2026-12-25: negative positions and taken
  slots are refused before any change; UB-151: no allocation up to a huge
  position); `ProjectParse` parses every slot from the last one with
  `Klexer4.model` on one `Parsing.env` for the process; `ProjectOverwrite`
  prints the AST with `Ast.print_parsing_compil_kappa`; `current_id` is
  reset for every message (UB-146 fixed 2026-12-25). Output goes through the `Lwt_io.stdout`
  model of `KaSaAgent`, also flushed at the `Lwt.pause` of `ProjectParse`.
- `KappaSwitchman` (core/agents/kappaswitchman_mpi.ml,
  kappaswitchman_agents_client.ml, core/api clients): one request at a
  time from stdin; the agents' answers are read in a `poll` loop and wake
  the waiting request through mailboxes; continuations run as in Lwt (the
  KaSa locators of `project_parse` go on after a failed load; a
  `ProjectParse` refused for a bad trailing token still loads the model).
  `KaSimAgent`'s answers are passed on as written; `KaSaAgent`'s are
  decoded and re-encoded with `Public_data` (UB-147, fixed 2026-12-25:
  `fwd`/`bwd` were swapped);
  KaMoHa's ASTs through `Ast.compil_of_json`/`compil_to_json`. A dead agent
  makes its pending request wait for ever, as in OCaml. A missing agent
  binary is a race in OCaml (the failed `exec` is noticed when the event
  loop handles `SIGCHLD`, UB-152): Rust knows at start-up that the `exec`
  failed and refuses every request (2026-12-25; formerly it picked one of
  OCaml's outcomes).

Gates: `dev/oracle/kamoha_compare.py`, `dev/oracle/switchman_compare.py`
(OCaml stack vs Rust stack: every directive on every corpus model,
scripted errors, dying agents, random sequences, byte mutants, recorded
kappy streams; `--kamoha-rec` records KaMoHa's input for
`kamoha_compare.py --recorded`), `dev/oracle/agents_cli_compare.py`, and
`agent_compare.sh` with `RUST_SWITCHMAN=1 RUST_KAMOHA=1 RUST_KASA_AGENT=1`
(switchman path and `tests/kappy` on the all-Rust bin dir).
