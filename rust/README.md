# KappaTools in Rust

This directory is a Rust port of the KappaTools command-line tools. The
OCaml sources it was ported from are in `core/`, at KappaTools 4.1.3,
commit `7f8fd869c`. The port has two goals:

- **Same output as OCaml.** For the same model, options and `-seed`, every
  Rust tool writes the same bytes as the OCaml tool: plots, snapshots,
  stories, KaSa and KaDE outputs, messages and exit codes. This holds down
  to the random draws of a simulation. The only exceptions are the
  documented deviations and the upstream bugs fixed on purpose (see
  "Differences from the OCaml tools" below).
- **Faster and smaller.** In the final measurement every Rust tool is
  faster than the OCaml one on every benchmark case, and uses less memory
  on all but two small cases, where it uses 2% and 5% more (see
  "Performance and memory").

Status (2026-12-25, (wrap, uncommitted)): the port is complete. Every tool is ported, 133
of the 140 recorded upstream bugs are fixed (3 needed no change, 4 are
open), and the full
gate suite is green against the patched OCaml oracle. Next is replacing
OCaml in the repository (PLAN.md §12, phases 11–16).

The plan, the test strategy and the full progress log are in
[`docs/rust-rewrite/PLAN.md`](../docs/rust-rewrite/PLAN.md).

## Building from source

Requirements:

- **Rust:** a stable Rust toolchain with `cargo`. The workspace uses
  edition 2021. The repository has no `rust-toolchain` file and declares
  no minimum Rust version. It is built and tested with stable
  `rustc 1.100.0`.
- **C compiler:** the `mimalloc` crate compiles C code.
- **Network:** `cargo` fetches the crates.io dependencies (`libc`,
  `mimalloc`, `serde_json`, and `proptest` for the tests) on the first
  build. `Cargo.lock` is committed.
- **Linux:** only Linux x86_64 has been tested. The agents use `fork`,
  `execvp`, `poll` and `/proc/self/exe`.

Build from the `rust/` directory:

```sh
cd rust
cargo build --release
```

From the repository root, use
`cargo build --release --manifest-path rust/Cargo.toml` instead. The
binaries are written to `rust/target/release/`. Use the release build:
the debug build is much slower.

The release profile (`rust/Cargo.toml`) uses `lto = "fat"` and
`codegen-units = 1`, which make simulations 9–21% faster. It also keeps
`debug = 1`, so that profiles and backtraces have line numbers. A full
release build takes a few minutes.

`--version` prints a version string computed at build time with
`git describe --always --dirty`, as dune does for OCaml. To set it
yourself, set `KAPPA_VERSION` when you build (see DV-2 below):

```sh
KAPPA_VERSION=v4.1.3 cargo build --release
```

## The binaries

Every tool has the same name, command line and output as its OCaml
original:

| Binary | Crate | OCaml original | What it does |
|---|---|---|---|
| `KaSim` | `kasim` | `core/main/KaSim.ml` | The stochastic simulator: batch, interactive (`-mode interactive`) and the default mode with Ctrl-C pause. Writes plots, snapshots, flux maps, `$PRINT` files and traces. Starts `KaStor` for `$TRACK` stories. |
| `KaStor` | `kastor` | `core/agents/KaStor.ml` | Computes causal stories from a KaSim trace, with weak, strong and no compression. |
| `KaSa` | `kasa` | `core/KaSa_rep/main/KaSa.ml` | The static analyser: contact map, influence map, reachability analysis, flow of information, symmetries, and dead rules and agents. |
| `KaDE` | `kade` | `core/odes/KaDE.ml` | Generates ODEs, with the Octave, Matlab, Mathematica, Maple, SBML and DOTNET backends, symmetry reduction and truncation. |
| `KaSimAgent` | `kasim` | `core/agents/KaSimAgent.ml` | The simulation agent of `KappaSwitchman`: JSON messages on stdin and stdout. |
| `KaSaAgent` | `kasa` | `core/agents/KaSaAgent.ml` | The static-analysis agent of `KappaSwitchman`. |
| `KaMoHa` | `kamoha` | `core/agents/KaMoHa.ml` | The model-handler agent: file catalog, parsing, AST output. |
| `KappaSwitchman` | `switchman` | `core/agents/KappaSwitchman.ml` | The front agent of kappy. Starts the other agents and routes requests to them. |

The build also writes some binaries that only the tests use:

| Binary | Use |
|---|---|
| `trace-diff` | `trace-diff LEFT.jsonl RIGHT.jsonl`: finds and explains the first divergence between two lockstep traces ([LOCKSTEP.md](../docs/rust-rewrite/LOCKSTEP.md)). |
| `kasa-reachability-oracle`, `kasa-json-oracle` | Rust counterparts of the OCaml stage oracles `oracle_kasa_reachability.exe` and `oracle_kasa_json.exe`. |
| `kade-network-oracle`, `kade-loggers-oracle` | Rust counterparts of `dev/oracle/kade/oracle_kade_{network,loggers}.ml`. |
| `kasa-sanity-test` | The KaSa sanity test (`core/KaSa_rep/sanity_test`). |

The other crates are libraries. Each one ports one OCaml directory, and
its `Cargo.toml` names that directory in its `description`. For example,
`kappa-ds` ports `core/dataStructures`, `kappa-cflow` ports `core/cflow`,
`kappa-kasa` ports `core/KaSa_rep`, and `ocaml-compat` ports the OCaml
4.14 `Random`, `printf` and hashing behaviour.

A tool that starts another tool looks for it in the directory of its own
executable, as OCaml does. `KaSim` looks for `KaStor`, and
`KappaSwitchman` looks for `KaMoHa`, `KaSimAgent` and `KaSaAgent`. Keep
the binaries together, as `rust/target/release/` does.

Not ported: the JavaScript web app and Electron GUI (`gui/`), the
js_of_ocaml builds, and the Tk argument GUI (`superargTk`).

## Differences from the OCaml tools

Any difference that is not listed here is a bug.

### Documented deviations

The deviations are listed in
[`docs/rust-rewrite/DEVIATIONS.md`](../docs/rust-rewrite/DEVIATIONS.md).
The ones a user may notice:

- **DV-2, version string.** `--version`, KaSim's usage header and the
  `Kappa Static Analyzer (V)` header lines of KaSa print the version of the
  Rust build, computed when cargo builds it (see "Building from source").
  It matches the OCaml string only if both were built from the same commit,
  or if you set `KAPPA_VERSION`. This applies to every tool.
- **DV-1, `-make-sim` and `-load-sim`.** The Rust KaSim writes its own
  simulation package format, not OCaml's `Marshal`. Rust cannot load an
  OCaml blob, and OCaml cannot load a Rust one.
- **DV-3 and DV-4, stack overflows.** On some pathological inputs, OCaml
  KaSa or KaDE dies with `Stack overflow`. One example is the
  50 000-agent species of `examples/large/big/big_1.ka` with
  `--compute-symmetries` (UB-140). Rust does not copy these crashes: it
  computes the result, which is what OCaml gives once the bug behind the
  overflow is fixed (UB-116, UB-140). The comparison gates report such
  OCaml-only overflows as known differences.
- **DV-5, agent behaviour that is not deterministic in OCaml.** Rust no
  longer copies any of these outcomes: KaMoHa refuses negative file
  positions (UB-144) and answers huge ones (UB-151), and the switchman
  refuses every request when an agent binary is missing (UB-152), where
  OCaml segfaults, runs out of memory, or races. The only difference left
  is that `--backtrace` adds no OCaml backtrace to a fatal error.

### Upstream bugs fixed in Rust

The port first reproduced every OCaml bug on purpose, so that the
differential tests could prove it exact. The bugs are listed in
[`docs/rust-rewrite/UPSTREAM_BUGS.md`](../docs/rust-rewrite/UPSTREAM_BUGS.md)
(140 entries). After the port they were fixed in Rust: 133 are fixed, 4
are open (next section), and 3 needed no change (UB-30, whose
cause was UB-18; UB-37, already equivalent in Rust; UB-69, not a bug).
Each fix changes the output, compared with the OCaml tools, on the inputs
that reach the bug. Many fixes have no visible effect (latent bugs, debug
outputs, error logs); the table lists the fixed bugs by effect:

| Bug | Tool | Effect of the fix |
|---|---|---|
| UB-1, UB-9 | KaSim and agents | `ValMap` double rotations lost weights, so rule instances of unary-rate rules were drawn with the wrong probabilities. Trajectories of models with unary-rate rules change. |
| UB-18 (and the latent UB-8) | KaSim and agents | Two connected components picked on overlapping roots were applied as an event, instead of a null (clashing) event. Trajectories of rules with two or more multi-agent connected components that can overlap change. |
| UB-61, UB-62 | KaStor and KaSim stories | The story table merged stories that are not isomorphic, and dropped stories. Story files, `*_Summary.dat` and occurrence counts change. |
| UB-11, UB-12 | KaSim, KaDE and agents (compiler) | Counter values, tests or maxima below the counter minimum crashed (`Stack overflow`, or an internal error). Models without `%agent` lines now take the smallest counter value as the minimum, so KaSim's own snapshots of counter models compile and run; the other cases are located errors. Long counter chains (a value 10^5 or more above the minimum) are built at any length; the port no longer reports `Stack overflow` past 100 000 chain elements (b6, 08ed64bb9). |
| UB-14 | KaStor (and KaSim stories) | The trace of a model with a unary-rate radius (`@ k {k_un : r}`) could not be read (`Invalid_argument "index out of bounds"`), so KaStor crashed instead of printing stories. It now reads it. |
| UB-15 | KaSim, KaDE and agents (compiler) | A rule or pattern such as `A(x[_]), B(y[s.C])`, where `A.x` can bind several agent types, stopped with an internal error ("Link N is problematic"); the same rule with the agents swapped compiled. It now compiles. |
| UB-23 | KaSim | `$PLOTENTRY` in a model without observables died on `assert false` (exit 3) and the rest of the intervention was lost. It now does nothing. |
| UB-27 | KaSim and agents | With `-u time -l L`, an alarm past `L` reached before the next event made the run loop forever. The run now stops at the limit, with the same output as without the alarm. |
| UB-28 | KaSim and agents | `$ADD`, `$DEL` or `$APPLY` of an infinite quantity (or a float of at least 2^53) never ended when every application leaves a match (`$ADD inf A()` ran out of memory). It is now the error "Cannot apply an intervention an infinite number of times", unless the rule removes more agents than it creates (`$DEL inf` still works). |
| UB-29 | KaSim and KaStor | A snapshot, `inputs.ka` or story file that could not be opened for another reason than an existing file (no file descriptor left, no write permission) made the search for a fresh name loop forever. It is now a `Sys_error`. |
| UB-25 | KaSimAgent | A plot request with an offset past the last plot line, or a negative offset or number of points, killed the agent (`Invalid_argument "Array.sub"`) and the session was lost. The range is now clamped (empty series past the end). |
| UB-26 | KaSimAgent | A bad `%def` value (e.g. `%def: "seed" "abc"`) killed the agent on `SimulationLoad`. It is now an error answer with the value's location, like any model error. |
| UB-31 | KaStor and trace readers | A garbled trace environment with an untyped pattern node (or a link to a missing node or site) failed an assertion. It is now the JSON error "Invalid pattern". |
| UB-32 | KaStor and trace readers | A garbled trace environment with an empty file table, duplicate names or an out-of-range index raised `Failure`, `Malformed_Decl` or `Invalid_argument`. These are now JSON errors ("Empty filenames", "Not a correct environment: ...", "Wrong node type"). |
| UB-120, UB-121 (with UB-122, UB-124) | KaSa | With `--no-views-domain`, the site-across-bonds domain recorded the states of the bond site instead of the tracked site when a rule modified one site of a pair (UB-120), and never re-examined a rule that tests a pair it does not keep, such as a rule that breaks the bond (UB-121). Both made KaSa report reachable rules as "will never be applied". The relations and dead rules of such runs change; with the views domain on, only the working-list traces at High/Full verbosity move. UB-122 and UB-124 have no visible effect. |
| UB-142 | KaDE | `Alg_expr_extra.simplify` rewrote four expression shapes wrongly, for example `6*'k'/3` printed as `0`. ODE files of every backend change on such expressions. |
| UB-148 | KaDE | DOTNET observable groups lost a division by an integer constant. |
| UB-144, UB-145 | KaMoHa and KappaSwitchman | A negative file position read or wrote outside the slot array (segfault, garbage); a refused `FileCreate` or `FileMove` still changed the catalog. Both are now refused with no change (`Invalid position <n>` for a negative position). |
| UB-146 | KaMoHa and KappaSwitchman | An unreadable message after a failed request was answered with that request's id. |
| UB-147 | KappaSwitchman | `LOCAL_INFLUENCE_MAP` replies swapped `fwd` and `bwd`. |
| UB-151 | KaMoHa | A huge file position made OCaml allocate its whole slot array (out of memory); Rust answers. OCaml not patched. |
| UB-152 | KappaSwitchman | With an agent binary missing, OCaml's answers depended on timing (answered, refused, `SIGPIPE`, hang); Rust refuses every request. OCaml not patched. |
| UB-16 | KaSim and agents | A `$SPECIES_OF` file name made of several pieces was written with the pieces reversed (`"sp_".[E].".ka"` gave `.ka10sp_`). The pieces are now in order. |
| UB-150 (with UB-19) | KaSim and agents | Snapshots (`$SNAPSHOT`, `deadlock.ka`, the agents' snapshots) and `$SPECIES_OF` species printed a counter's value minus its declared minimum, so the snapshot of a counter declared `c{=5 / +=10}` could not be read back. They now print the value. A cycle of counter agents (UB-19, which only a raw site graph can have) is an error instead of an endless recursion. |
| UB-20 | KaSim and agents | A token in a `%mod` condition was printed `\|\|t\|\|` in `inputs.ka`, which does not parse back. It is now `\|t\|`. |
| UB-21 | KaSim and agents | The "activity has become negative" error named the wrong rule, or died with `index out of bounds`, and read "ctivity". It now names the rule ("Activity of rule r1 has become negative"). |
| UB-22 | KaSim | Three warnings printed at the end of the run (`... does not apply (anymore)`, a `$DIN` already on, the deadlock warning) showed the time and event of the end of the run. They now show those of the moment they happened. |
| UB-24 | KaSim interactive mode and agents | An intervention whose mixture holds a bond (`$ADD 2 A(x[1]), B(y[1])`) was refused as "Creating new link type is forbidden" even when the model has that link. It is now applied; a link the model does not have is still refused. |
| UB-33 | KaStor (and the KaStor agent) | A trace whose top-level fields were in another order than KaSim writes them (key-sorted by a pretty-printer, extra fields, `trace` before `model`) was refused (`trace lacks the field "dict" (at the right place)`). The fields are now read in any order. Fixed in 21b04e4a2. |
| UB-34, UB-64, UB-65 | KaStor and KaSim stories | `profiling.html` showed a nested "Build configuration" task for every story, a task left open on an empty causal grid, and an interrupted task's cell on stdout. The table now has one row pair per task. Fixed in 21b04e4a2. |
| UB-63 | KaStor and KaSim stories | The depth of a story in `*_Summary.dat` was the depth of its last event, not the largest one. Fixed in 21b04e4a2 (no corpus story was affected). |
| UB-68 | KaStor | A trace (not written by KaSim) whose initial step creates agents and binds them failed with "Problematic initial event". It is now read. Fixed in 21b04e4a2. |
| UB-75 | KaStor and KaSim stories | Story compression printed (and ran) an `alpha-conversion` step after stages that cannot make a trace ambiguous. Fewer `- alpha-conversion` lines on stdout; stories unchanged. Fixed in 21b04e4a2. |
| UB-77, UB-78 | KaStor; the agents' `--delimiter` | A bad `-format` value crashed (`Malformed_Decl`); a second trace file gave "Deals only with 1 file" without a newline. Both are now usage errors (`-format: value X should be dot, html or json`, `only one trace file is accepted, 'F' is a second one`). "delimeter" is spelled "delimiter" in every agent. Fixed in 21b04e4a2. |
| UB-79 | KaStor agent mode | A `CONFIG` message that gave only some levels reset the others to the command line. They now keep their current values; a non-boolean value is the error `CONFIG: <key> must be a boolean`. Fixed in 21b04e4a2. |
| UB-38, UB-39, UB-72 | KaSa, KaStor (error texts) | Garbled error texts (`Scanf.Scan.failure(`, "Not a correct headkind" for a line style, "Compression mode has not been selected"). Fixed in 21b04e4a2. |
| UB-58 | KaStor and KaSim stories (`--weak`, `--strong`) | When a trace needed no fictitious wire (always with `--weak`), the solver ignored the compression's event priorities. Weak compression of the `nasty` model did not finish; it now takes seconds. No other story changed on the corpus. Fixed (b3, 8773dd929). |
| UB-53, UB-54, UB-55, UB-56, UB-57 | KaStor and KaSim stories (`--strong`) | The strong pre-blackboard lost closing cases of side-effect mutexes, closed others twice, and reused step labels after the created agents. Stories unchanged on the corpus. Fixed (b3, 8773dd929). |
| UB-59, UB-67, UB-70, UB-71 | Story compression internals | Off-by-one event counters, a shared predicate map not cleaned after traces using agents they did not create, an all-stories debug dump and branch counter. No story change on the corpus. Fixed (b3, 8773dd929). |
| UB-105, UB-106 | KaSa influence map (all accuracies), `--debugging-mode` quark dump, agent `INFLUENCE_MAP` | A variable that is not a bare Kappa instance (`2 * \|A()\|`, `\|A()\| + \|B()\|`, `[if]`, ...) got no influence arcs. Its instances are now scanned with a sign (`-` and `UMINUS` flip it; other operators give both) and checked by the Medium/High maps. Fixed (b4, 18b3c5336). |
| UB-83 | KaSa influence map of edit-notation rules | An edit rule's common prefix was its number of lines, so a site it sets could add a spurious inhibition arc that its arrow form does not have. Fixed (b4, 18b3c5336). |
| UB-100 | KaSa reachability (dead rules) | A rule testing a state never declared (implicit signature) was not found dead with the High contact map and raised an internal error. Fixed (b4, 18b3c5336). |
| UB-107, UB-108 | KaSa Medium influence map (default) | An unknown agent in a variable stopped KaSa (`Algebraic_construction.False`); two dead agents of the same type kept an influence that their interfaces exclude. Fixed (b4, 18b3c5336). |
| UB-109 | KaSaAgent / KappaSwitchman local influence map | Predecessors through inhibition arcs were explored with the forward radius. Fixed (b4, 18b3c5336). |
| UB-102, UB-118, UB-123 | KaSa `--debugging-mode` and verbose outputs | A removed counter's upper bound printed `-oo` (now `+oo`); octagon matrices printed HTML tags (`<HR>`, `<BR>`) on stdout (now one `Counter: matrix` line each, on the log); `DISTRIB` debugging blocks with `--add-singular-*` are gone. Fixed (b4, 18b3c5336). |
| UB-110, UB-125 | KaSa error log | The errors logged while printing the flow-of-information traces (`--debugging-mode`) and by the reachability analysis run for the High/Full influence map were dropped. They are now reported. Fixed (b4, 18b3c5336). |
| UB-129, UB-149 | KaSa reachability (pairs of bonds), debug trace | A side effect already seen was traced as new; pairs of bonds that use one site twice were tracked, and printing them logged "Attempt to add an association over a former one in a map" (and printed a malformed property). Fixed (b4, 18b3c5336). |
| UB-127 | KaSaAgent / KappaSwitchman `POLYMERS` | The SCC decomposition had an extra empty component (latent: no caller). Fixed (b4, 18b3c5336). |
| UB-153 | KaSa `--compute-stochastic-flow-of-information --debugging-mode` | The stochastic-class dump listed a phantom site for every agent and, since UB-110, reported two errors per agent. Fixed (b5, 6aa0f8d19). |
| UB-139 | KaSa sanity test (counting engine) | `n (n + 1) / 2` computed `n (n + 1)`: the first counting test now finds 31 species (was 41). Fixed (b5, 6aa0f8d19). |
| UB-46 | KaSa, KaSaAgent | A rule with a site twice in an agent (an invalid model) made the preprocessing remove a missing map key, and KaSa stopped with `Fatal error: exception Failure("Try to remove an association ...")`; the error is now logged and the analysis goes on. Fixed (b5, 6aa0f8d19). |
| UB-17 | KaStor and API clients reading a model from a trace; KaSim/KaStor environment JSON | A connected component read back from JSON could explore its embeddings in another order than KaSim. The CC JSON now carries `"nodes_by_type"` where the order cannot be rebuilt (125 corpus models; e.g. `cflow_Weakly_env.json` of `cflows/cflows_json`). Fixed (b6, 08ed64bb9). |
| UB-10 | KaSaAgent, `get_raw_ast` clients | The AST JSON lost the location of `.` (absent) agents, so errors about them had no position. It is now written as `{"absent": LOC}`; `null` still reads. Fixed (b6, 08ed64bb9). |
| UB-2, UB-13, UB-35, UB-36, UB-40 | none observable (latent) | `^` on 64-bit integers from JSON computed the bit-reversed power; the contact map read from model JSON had its agents and sites reversed; a cleaned circular-buffer logger printed stale empty lines; an int field's decoding error said "float"; DOT edges with a label and a style had no space between them. Fixed (b6, 08ed64bb9). |
| UB-41..UB-45, UB-47..UB-52, UB-80..UB-82, UB-90, UB-101, UB-103, UB-111..UB-115, UB-132..UB-134, UB-138 | none observable (latent; library helpers, error logs) | Storage, map and set helpers (key lost on growth, asymmetric `diff`, dropped logs), mvbdu `width`/`height`, KaSa error logs and printers. Fixed (b5, 6aa0f8d19); see docs/rust-rewrite/UPSTREAM_BUGS.md. |
| UB-3, UB-4, UB-5, UB-6 | every reader of syntax 4 (UB-5: syntax 3) | `/* "" */` in a syntax-4 model made the readers loop forever (UB-3); an unterminated `/*` swallowed the rest of a syntax-4 file (UB-6) and crashed syntax 3 (UB-5); an integer of 2^62 or more crashed syntax 4 (UB-4). These are now located errors ("Unterminated comment", "<n> is an incorrect integer"). Fixed in f0a93b017. |
| UB-7 | every reader of syntax 4 | A syntax error in a site's internal state was reported at a stale location. Fixed in 3cc11f49f. |
| UB-141 | KaSa reachability (counters) | `--counters-accuracy octagons` silently selected the Mi domain. It now selects the octagons. Fixed in c937c145c and 315ca0d79. |
| UB-116, UB-126, UB-128, UB-131 | KaSa reachability, backdoor dumps, `--debugging-mode` | Copies of the mvbdu handler that were resumed after the handler had moved on read stale memo tables, so reachability results (non-relational properties, pairs of bonds) could be wrong, and the backdoor dumps dropped the analysis state. Fixed in 75f9a2e51 (DV-3 emulation removed). |
| UB-117, UB-119 | KaSa reachability (counters, numerical domains) | Merging two matrices did not terminate when the first ran out before a pivot-less row of the second (latent in KaSa); the first phase of `solve_inf` counted negative coefficients as positive and read a row bound on the wrong matrix, so counter bounds were less precise. Fixed in 6f202357f. |
| UB-135, UB-136, UB-137 | KaSa `--compute-symmetries`, KaDE `--with-symmetries` and printers | Subtracting rates kept the wrong sign for terms only in the second operand, so sites could be reported symmetric and KaDE could lump species that are not equivalent (UB-135); symmetry orbits were checked again from each of their rules (UB-136, cost and trace); KaDE printed the agent of a binding type from the site id, a wrong name or an "index out of bounds" crash (UB-137). Fixed in 6f202357f. |
| UB-143 | KaDE | The unary applications of a binary rule reused a mixture that the first application had consumed: KaDE stopped with an assertion failure (no ODE file) on some valid models. Fixed in 876793a2a. |
| UB-140 | KaSa `--compute-symmetries`, KaDE | `List_util.smart_map` overflowed the stack on huge species (for example `big_1`). Rust computes the result at any size (DV-4 emulation removed). Fixed in 876793a2a. |
| UB-66, UB-60, UB-73, UB-74, UB-76 | story compression internals | Dead statistics code and debug-only printers; no output change (Rust only). Fixed in 21b04e4a2 and 8773dd929. |

Because of these fixes, some upstream integration tests no longer match
their `.ref` files when you run them with the Rust tools: for example the
trajectories of `tests/integration/simulation/{distance_unary_a_bn_c,mixture_and_intervention,overlapping_unaries}`
(UB-1), the time of a warning in `cflows/abc/output/error.log.ref`
(UB-22), the counter values of two `counter_perturbation.ka.ref`
snapshots (UB-150), and the `- alpha-conversion` lines of the
`cflows/*/output/LOG.ref` files (UB-75). Those `.ref` files hold the
outputs of the unfixed OCaml tools and are left unchanged on purpose
until the golden files are frozen (PLAN.md, Phase 11); TESTING.md,
"Upstream `.ref` files", has the full count.

### Open upstream bugs

Four bugs are open: no sound fix has been designed. The Rust tools
reproduce them, as OCaml does; tests pin the first three.

| Bug | Severity | Tool | Problem |
|---|---|---|---|
| UB-104 | Low | KaSa influence map | `Quark.scan_rule` drops the left-hand side's dead-agent tests, so some `site_test_bound` entries are lost. The proposed fix adds malformed influence-map arcs on six corpus models; it was withdrawn (b5). GitHub #89. |
| UB-130 | Low | KaSa reachability, pairs of bonds | `Parallel_bonds.apply_gen` reads both other-site pre-states from one agent. The proposed fix makes the analysis unsound (UB-154); withdrawn (b4). GitHub #115. |
| UB-154 | Medium (latent) | KaSa reachability, pairs of bonds | `apply_gen` can derive "always parallel" for a pair whose second bond a rule creates without knowing the first partner. Masked by UB-130 today. GitHub #139. |
| UB-155 | Medium | KaStor story compression | Two stories of different depths can be merged into one class (seen at `--none`), so a `cflow_*` file counts causal flows that are not isomorphic. Found at the end of the rewrite by the `ListTable` cross-check; cause not analysed (suspected: `Dag.canonicalize`). (wrap, uncommitted) |

[`docs/rust-rewrite/KNOWN_DIFFS.md`](../docs/rust-rewrite/KNOWN_DIFFS.md)
explains how the test gates still check the fixed tools strictly. The
current state of every bug is in UPSTREAM_BUGS.md.

## Using the Rust tools with kappy and the agents

The Python client `kappy` (`KappaStd`, in `kappy/kappa_std.py`) starts
`KappaSwitchman` from a bin directory. The switchman starts `KaMoHa`,
`KaSimAgent` and `KaSaAgent` from the directory of its own executable
(`/proc/self/exe`). `rust/target/release/` contains all four, so you can
pass it directly:

```python
from kappy import KappaStd
client = KappaStd(kappa_bin_path="/path/to/repo/rust/target/release")
```

You can also set the `KAPPY_DIR` environment variable to a directory with
a `bin/` subdirectory that holds the binaries (`kappy/kappa_common.py`).
If you build a bin directory by hand, **copy** `KappaSwitchman` into it;
do not symlink it. The agents are found next to the resolved executable.
Symlinks for the agents themselves are fine.

Mixed stacks also work, because every agent speaks the OCaml protocol
byte for byte. For example, you can run the OCaml switchman with the Rust
`KaSimAgent`. As upstream, the switchman never starts `KaStor` (that code
is commented out).

The protocols, the scheduling of a running simulation, and the details
of every agent are described in
[`docs/rust-rewrite/AGENT.md`](../docs/rust-rewrite/AGENT.md). That file
also covers the interactive mode of `KaSim`.

## Performance and memory

Every speed-up keeps the output byte-identical: the random draws, the
events and every float are unchanged.

- **KaSim** (Phase 6c; PLAN.md §11, "6c: performance"). The benchmark
  covers the `examples/large` models, the slowest other examples, and
  three fuzz cases (`dev/bench/bench.sh`, cases in `dev/bench/cases.txt`).
  Rust takes 0.28–0.64 of OCaml's wall time, about half on most models.
  Its peak memory is 0.12–0.90 of OCaml's. For example, `big` takes
  3.7 s and 407 MB, against 6.6 s and 759 MB for OCaml. On the three
  fuzz cases where OCaml needed 11–13 GB, Rust needs 0.26 GB. The main
  changes:
  - rule instances are kept as indices and built only when a rule is
    applied;
  - the parsers no longer build lists in quadratic time;
  - the persistent maps and site-graph tables are more compact;
  - the global allocator is mimalloc, set up to return freed memory at
    once;
  - FxHash is used for lookup-only tables;
  - the release build uses fat LTO.

  All tool binaries now use mimalloc.
- **KaStor, KaSa, KaDE and the agents** were benchmarked when they were
  ported (PLAN.md, Phases 7–10).
  - KaStor is 1.1–2.4 times faster than OCaml on every trace.
  - KaDE takes 0.08–0.81 of OCaml's time.
  - The switchman stack is faster than OCaml's.
- **Memory redesign** (after Phase 10; commits `f390e36c0`, `6f93cb5e4`,
  `c10451f8c` and `a65845e35`). The parser and AST originally made KaSa,
  KaDE and KaMoHa use more memory than OCaml on large models. The
  redesign removes whole-model deep copies, streams the AST JSON output,
  and shrinks `Port`, `Site`, `Loc` and `Rule`.
- **Final measurement** (S4, 2026-12-25, (wrap, uncommitted)). Every tool, Rust at
  c21767c1c against the unpatched OCaml tools, on one idle node taken
  whole (n085, 64 cores), serially, sides interleaved, 3–5 runs per side;
  median wall time and median peak RSS. Script, raw data and notes:
  `/data/fengs/kappa-hpc/runs/11/s4/` and `runs/11/AST_DESIGN.md`, section
  "S4".

  | Case | OCaml s | Rust s | OCaml MB | Rust MB |
  |---|---|---|---|---|
  | KaSa `n_phos_sites_9`, no reachability | 0.12 | 0.10 | 32.6 | 25.4 |
  | KaSa `n_phos_sites_10`, no reachability | 0.26 | 0.24 | 65.0 | 52.6 |
  | KaSa `big_1 -syntax 3`, no reachability | 2.30 | 2.05 | 410.6 | 370.5 |
  | KaSa reachability, TGF_21 | 1.33 | 0.80 | 100.0 | 85.0 |
  | KaSa `--compute-symmetries`, TGF_21 | 0.43 | 0.09 | 23.0 | **23.5** |
  | KaSa `--compute-symmetries`, machine | 0.28 | 0.11 | 19.5 | 18.5 |
  | KaDE `n_phos_sites_10` | 33.03 | 2.10 | 301.4 | 105.9 |
  | KaDE `n_phos_sites_10 --with-symmetries Backward` | 30.48 | 19.48 | 2561.9 | 2022.2 |
  | KaSim `big`, 200k events | 6.61 | 3.18 | 758.6 | 345.5 |
  | KaSim `minikai`, 1M events | 33.52 | 20.52 | 12.7 | 6.5 |
  | KaSim `toy_Wnt`, 400k events | 15.98 | 9.00 | 102.1 | 9.9 |
  | KaSim `egfr_net`, 40k events | 13.50 | 5.90 | 707.0 | 463.5 |
  | KaSim `tgf_21`, 200k events | 12.62 | 6.32 | 53.5 | 26.3 |
  | KaStor `--none`, link_passing_strong3 trace | 2.12 | 1.63 | 74.6 | 50.4 |
  | KaStor `--none`, link_passing_strong1 trace | 0.81 | 0.62 | 37.5 | 24.2 |
  | KaStor `--weak`, link_passing_strong3 trace | 2.33 | 1.42 | 62.8 | 52.6 |
  | KaStor `--weak`, link_passing_strong1 trace | 0.78 | 0.54 | 31.0 | 23.1 |
  | KaStor `--strong`, link_passing_strong3 trace | 2.44 | 1.49 | 65.5 | 52.7 |
  | KaStor `--strong`, link_passing_strong1 trace | 2.23 | 1.48 | 31.0 | **32.6** |
  | KaMoHa `ProjectParse`, `n_phos_sites_10` | 0.78 | 0.38 | 273.9 | 112.4 |
  | KaSaAgent INIT + contact map + dead rules, `n_phos_sites_10` | 27.83 | 18.68 | 2692.1 | 1924.6 |
  | KaSimAgent session, `toy_Wnt` to 200k events (OCaml: patched) | 6.57 | 4.01 | 62.8 | ≤ 9.7 |

  Rust is faster on every case: from about equal (KaSa parsing
  `n_phos_sites_10`, 0.92×) to 16 times faster (KaDE `n_phos_sites_10`);
  KaSim is 1.6–2.3 times faster, KaStor 1.3–1.6 times. Rust uses less
  memory on every case except two small ones, where it uses slightly more
  (in bold): KaSa `--compute-symmetries` on TGF_21 (+2%, about the size
  difference of the binaries) and KaStor `--strong` on the
  link_passing_strong1 trace (+5%). The KaSimAgent row uses the patched
  OCaml agent, because the recorded load request has the fixed AST JSON of
  UB-10, which the unpatched agent rejects; its Rust peak is bounded by
  the Python driver that was measured with it.

## Differential testing against OCaml

Correctness is checked by running the Rust and OCaml tools on the same
inputs and comparing their outputs byte for byte. This needs a build of
the OCaml tools, called the *oracle*.

### Building the OCaml oracle

Use OCaml 4.14: OCaml 5 changed `Random`. The setup is described in
[`docs/rust-rewrite/ORACLE.md`](../docs/rust-rewrite/ORACLE.md):

```sh
opam switch create kappa-oracle ocaml-base-compiler.4.14.2
eval $(opam env --switch=kappa-oracle)
opam install . --deps-only -y
dune build @install dev/oracle/kappa_oracle.exe   # OCaml tools in _build/install/default/bin
```

Some tests also need other OCaml executables from `dev/oracle`, such as
the KaSa and KaDE stage oracles. Their executable names are in
`dev/oracle/dune` and `dev/oracle/kade/dune`. The script or test that
needs one names it, for example
`dune build dev/oracle/oracle_kasa_frontend.exe`.

### Cargo tests

```sh
cd rust
cargo test --release
cargo clippy --release --all-targets   # the gates require 0 warnings
```

Many tests compare with the oracle: the Layer-2 module oracles,
`_build/install/default/bin`, and the lockstep traces. These tests
**fail** when the oracle is missing, so that they are never skipped
silently. Set `KAPPA_SKIP_ORACLE=1` to skip them, or `KAPPA_ORACLE` to
point at `kappa_oracle.exe`. Some tests compare with OCaml binaries
patched for the fixed upstream bugs. They take them from
`KNOWN_DIFFS_PATCHED_BIN` (see KNOWN_DIFFS.md; the final gates use
`/data/fengs/kappa-hpc/runs/11/patched-b6/bin`, which has every patch,
see TESTING.md).

### Comparison scripts

Each script runs the OCaml and the Rust tools and compares everything
they write. Its usage is in its header.

| Script | Compares |
|---|---|
| `dev/oracle/integration_compare.sh OCAMLBIN RUSTBIN OUTDIR [KIND ...]` | the upstream integration tests (`tests/integration`). By default only KaSim is Rust; `RUST_TOOLS="KaSim KaStor KaSa KaDE"` makes the other tools Rust too |
| `dev/oracle/lockstep_suite.sh KAPPABIN/ OUTDIR [EVERY]` + `lockstep_compare.sh REF CAND` | event-by-event simulation traces of the integration tests ([LOCKSTEP.md](../docs/rust-rewrite/LOCKSTEP.md)) |
| `dev/oracle/lockstep_examples.sh`, `examples_compare.sh` | every `examples/**/*.ka`, with several seeds |
| `dev/oracle/interactive_compare.sh` | interactive KaSim sessions |
| `dev/oracle/kasa_cli_compare.sh`, `dev/oracle/kasa_compare.py` | the KaSa binary: command lines, integration tests, examples, fuzz models |
| `dev/oracle/kade_compare.py` | the KaDE binary: every backend and option set |
| `dev/oracle/kasa_agent_compare.sh`, `agent_compare.sh`, `kamoha_compare.py`, `switchman_compare.py`, `agents_cli_compare.py` | the agents, and kappy on a Rust or a mixed stack |
| `dev/oracle/kasa_*_oracle.sh` | KaSa internal stages (frontend, influence, reachability, mvbdu, numerical domains, symmetries) |
| `dev/fuzz/kafuzz.py` | random Kappa models, for KaSim (`run`), KaSa (`kasa`) and KaDE (`kade`) ([FUZZ.md](../docs/rust-rewrite/FUZZ.md)) |

A typical first check, after building both sides:

```sh
dev/oracle/integration_compare.sh _build/install/default/bin rust/target/release /tmp/integ
```

The complete gate suite, how fixed upstream bugs are handled in it (the
known-diff registry and the patched oracle), and how to add a fix are
described in
[`docs/rust-rewrite/TESTING.md`](../docs/rust-rewrite/TESTING.md).
The full gates are heavy: they need hours of CPU time on many cores. On a
shared machine or cluster, run them as batch jobs.
