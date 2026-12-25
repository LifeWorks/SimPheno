# Intentional behaviour differences (Rust vs OCaml KaSim)

Every difference between the Rust port and OCaml KaSim must be listed here
with its rationale and how it is tested (PLAN.md §4, "Deviations log"). An
unlisted difference is a bug. Upstream bugs reproduced on purpose are not
deviations; they are in `UPSTREAM_BUGS.md`.

| # | Area | Difference | Approved |
|---|---|---|---|
| DV-1 | `-make-sim` / `-load-sim` | Rust writes its own blob format instead of OCaml `Marshal` | user, 2026-12-09 |
| DV-2 | `--version` and version strings (KaSim, KaSimAgent; extended to every ported tool: KaSa, KaStor, KaDE, agents) | prints the Rust build's version string, not the OCaml build's | user, 2026-12-10; extended to all tools 2026-12-16 |
| DV-3 | mvbdu recursion depth (KaSa; UB-116) | Rust no longer emulates OCaml's `Stack_overflow` in the mvbdu algebra: it has no depth limit and computes the result; OCaml overflows its native stack where an mvbdu recursion is deeper than its stack allows, and (unpatched) recursed forever under UB-116 | user, 2026-12-18 (emulate); 2026-12-25 emulation removed, UB-116 fixed (user decision) |
| DV-4 | `List_util.smart_map` stack overflow on huge species (KaSa `--compute-symmetries`, KaDE; UB-140) | Rust raises `Stack_overflow` when the depth of the tests map passes OCaml's measured limit at `ulimit -s 8192` (KaSa 174 534, KaDE 174 536), not at the real stack limit | user, 2026-12-18; KaDE 2026-12-20 |
| DV-5 | Agents whose OCaml behaviour is not deterministic (KaMoHa, KappaSwitchman; UB-144) | Rust picks one OCaml outcome: negative positions outside the slot array segfault; a missing agent binary is noticed at the first event-loop wait; a non-progressing syntax-error recovery stops at a million errors and never answers; huge positions and `--backtrace` output not reproduced | user, 2026-12-20 |

## DV-1: simulation blobs (`-make-sim` / `-load-sim`)

- **OCaml:** `KaSim -make-sim FILE` writes the compiled model with
  `Marshal.to_channel` (`core/main/KaSim.ml`); `-load-sim FILE` reads it back
  with `Marshal.from_channel` (`core/cli/cli_init.ml`).
- **Rust:** writes and reads its own format (`rust/crates/kasim/src/blob.rs`):
  a *source package* rather than the compiled model. It holds what the
  compilation is a deterministic function of: syntax version, sharing level,
  `-rescale`, `--debug`, the `-var` overwrites, the name and *contents* of
  every model file and of the `-mixture` file at `-make-sim` time. Magic line
  `KaSim-rs simulation package 1`, then `tag | u64 LE length | bytes`
  records. `-load-sim` recompiles the package silently (its warnings were
  printed when it was made), then applies, as OCaml does, the load-time
  `-var` (as the `alg_overwrite` of `Model.propagate_constant` or
  `Model.overwrite_vars`) and the
  load-time `-mixture` (`init_of_ast` + `compile_inits` on the loaded
  contact map). The model files may change or disappear after `-make-sim`.
- **Consequence:** blobs are not interchangeable: Rust cannot load a blob
  written by OCaml KaSim and vice versa. Nothing else changes.
- **Rationale:** reproducing OCaml's `Marshal` byte format (sharing, closures,
  custom blocks) is costly and only serves cross-loading, which is not needed.
- **Tests:** `simulation/marshal` (make-sim, then two load-sim runs with other
  seeds and `-var`): each Rust run must give the same lockstep trace and
  outputs as the corresponding OCaml run.

## DV-2: version string (`--version` of KaSim and KaSimAgent)

- **OCaml:** `KaSim --version` and `KaSimAgent --version` print
  `Kappa Simulator: V`, where `V` is `Version.version_string`, set when dune
  builds `core/version` by `git describe --always --dirty`
  (`dev/get-git-version.ml`; `unkown` if that fails). The same `V` is
  in KaSim's usage header (`KaSim V:`).
- **Rust:** prints the same text, but `V` is computed when cargo builds the
  `kasim` crate (`rust/crates/kasim/build.rs`, the same `git describe` and the
  same fallback). The `KAPPA_VERSION` environment variable at build time
  overrides it.
- **Consequence:** the two binaries print the same version only when they
  were built from the same tree state (dune caches its result, so an OCaml
  build can be older than the tree), or when the Rust build sets
  `KAPPA_VERSION` to the OCaml string. Nothing else depends on `V`.
- **KaSa (Phase 8):** the same holds for `Version.version_kasa_full_name`
  (`Kappa Static Analyzer (V)`: `KaSa --version`, its header line, the
  headers of its output files), computed by `rust/crates/kappa-params/build.rs`;
  `dev/oracle/kasa_cli_compare.sh` masks `V`, the integration Makefile filter
  drops those lines.
- **Rationale:** the version should identify the build that runs.
- **Tests:** none compare `V`: the differential tests do not run
  `--version`, and `rust/crates/kasim/tests/non_utf8.rs` masks `V` in the
  usage header.

## DV-3: mvbdu recursion depth (KaSa, UB-116): not emulated

**What OCaml does.** The mvbdu algebra (`core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml`: `project_keep_only`, `project_abstract_away`, the binary operations, renaming, ...) recurses on the system stack. Unpatched, UB-116 (memo tables shared by handler copies, so a resumed handler can get memoised mvbdus of another copy's dictionary) can make a recursion never stop: KaSa then reports `Stack_overflow` when the native stack is exhausted (8 MB at `ulimit -s 8192`). With UB-116 fixed (`UB-116.patch`, in `runs/11/patched-ub116`) every recursion terminates, and its depth is bounded by the length of the operands' paths (about the number of states of one agent's sites, plus list lengths); OCaml can still overflow on a finite recursion deeper than its stack allows.

**What Rust does (since 2026-12-25).** UB-116 is fixed in Rust (`kappa-mvbdu` `Handler::refresh`: a handler whose dictionaries are smaller than the memo tables' high-water mark gets fresh tables). The depth guard (`enter()` / `MAX_DEPTH = 100_000` in `rust/crates/kappa-mvbdu/src/mvbdu_algebra.rs`, 12 call sites) that raised OCaml's `Stack_overflow` on purpose is **deleted**: Rust computes the result at any depth, on the 1 GiB main stack of the KaSa binaries (`kasa/src/main.rs`, `agent_main.rs`, `oracle_main.rs`, `json_oracle_main.rs`). No OCaml failure mode of the mvbdu algebra is copied any more.

**Where output can differ.**
- Against the unpatched OCaml: on inputs where UB-116 changes the result or makes the recursion endless (`Stack_overflow`), Rust gives the result of the fixed algebra. The KaSa gates compare against the patched KaSa (`"patched_kasa": true` in `UB-116.json`), where these differences do not occur; the mvbdu oracle test (`kappa-mvbdu/tests/oracle_mvbdu.rs`) reports a difference on a sequence that resumes a handler after work as KNOWN(UB-116) when its oracle lacks the fix (strict with the patched `oracle_kasa_mvbdu`; seed 2325 is the endless-recursion case).
- Against either OCaml: an mvbdu recursion deeper than OCaml's native stack and finite: OCaml reports `Stack_overflow`, Rust finishes. The registry rule of `UB-116.json` reports such a KaSa difference as KNOWN(UB-116) in `kasa_compare.py` and kafuzz kasa (precondition `when_ocaml_run: Stack_overflow` on the OCaml run's stdout+stderr, `unless_rust_run: Stack_overflow`; KNOWN_DIFFS.md); `oracle_mvbdu.rs` counts such a sequence as KNOWN(DV-3).
- How deep is deep (probe P13e, `runs/11/ub116/p13e.sh`, one agent `A(s{s0..s(N-1)})` whose reachable states are the even ones, so the views mvbdu path is about N/2 long; `ulimit -s 8192`): no such case could be built. The reachability analysis runs out of memory long before the mvbdu depth matters, in OCaml (unpatched and patched) and Rust alike, with identical output: N = 500 finishes in 20 s with 28 GB (OCaml) / 31 s with 21 GB (Rust); N = 1000 and 2000 exhaust a 60 GB cap in "Reachability analysis" (`Out of memory` on both sides); the first design (rules moving even states, N = 20 000 to 200 000) was killed for memory at every N (OCaml at N = 100 000 near 100 GB), on both sides. The mvbdu depth at N = 500 is about 250, far from an 8 MB stack. So the difference is reachable only through UB-116 on the unpatched OCaml, or in principle with an agent of about 10^5 site states that no measured model reaches.

**Decision.** 2026-12-18: accepted as an emulation (fixed depth limit). 2026-12-25 (user decision, relayed by the coordinator): the emulation of OCaml's non-reproducible stack limit is removed and Rust gives the correct answer; the gates report the remaining OCaml-only overflows as KNOWN through the registry rule, not as DIFF.

## DV-4: `List_util.smart_map` stack overflow on huge species (KaSa `--compute-symmetries`, UB-140)

**What OCaml does.** With `--compute-symmetries`, KaSa turns each initial species into a pattern (`Symmetry_interface.species_of_initial_state_env` -> `Pattern_decompiler.patterns_of_mixture` -> `Pattern_compiler.connected_components_of_mixture`), and renames its event with `Instantiation.subst_map_agent_in_event`. That uses `List_util.smart_map (List_util.smart_map ...)` over the tests, which is not tail recursive (UB-140). On a species with hundreds of thousands of tests, such as the 50 000-agent DNA molecule of `examples/large/big/big_1.ka`, the 8 MB native stack runs out and KaSa dies with `Fatal error: exception Stack overflow` (exit 2). Everything printed before that, such as the parser and compiler log lines, stays printed. The depth at which this happens depends on the stack limit, the frame sizes and the stack already in use, so it cannot be reproduced call for call.

**What Rust does.** The Rust maps are iterative. In this one call context only (`kasa::export_sym::compute_symmetries` wraps `species_of_initial_state_env` in `kappa_terms::instantiation::with_smart_map_depth_limit`), `subst_map_agent_in_event` computes the depth the OCaml recursion would reach: the maximum over the tests lists of (position from the head + 1 + list length). When that depth exceeds `DV4_SMART_MAP_DEPTH = 174 534`, Rust raises the same `Stack_overflow` at the same point. The other fields of the event are mapped first, as OCaml evaluates them first. KaSim, KaStor and every other caller of `subst_map_agent_in_event` are unchanged and have no limit.

**Calibration** (OCaml 4.14.2 KaSa, `ulimit -s 8192`, the hard limit on the cluster nodes, under PBS). The test models were big_1-shaped single-species DNA ladders (`runs/8/d-C/dv4/gen.py A NB`: A DNA agents, plus NB `B(x)` agents bound to `pol` sites, each adding one test). Jobs:
- 315378 and 315419: coarse grid, A from 100 to 50 000. Every size up to 9 950 finished; 9 975 and 10 000 overflowed.
- 315427: odd A from 9 941 to 9 985, three repetitions each. Up to 9 973 finished, 9 975 and above overflowed, with no run-to-run jitter.
- 315428: A = 9 973 with NB from 0 to 30, three repetitions each. NB ≤ 3 finished, NB ≥ 4 overflowed, in every repetition.
- 315430: an instrumented Rust build measured the depths: 174 534 at (9 973, 3) and 174 535 at (9 973, 4), so the limit is 174 534 (about 48 bytes of stack per level). big_1's depth is 875 003, which Rust reaches after 226 s; OCaml takes about 490 s to reach the same point.

**Where output can differ.** For a species whose depth lies within a few hundred levels of 174 534, OCaml's result depends on its environment. A larger environment or argument list leaves less stack and moves OCaml's boundary down, while Rust's limit is fixed; in job 315438, 64 KiB of extra environment made OCaml overflow already at (9 973, 1). Other OCaml stack limits (`ulimit -s` other than 8 MB) move the boundary, and so do other OCaml call contexts that hit the same `smart_map`, such as KaDE (calibrated separately in Phase 9, below). Every model far from the boundary gives the same result on both sides: big_1 overflows on both, and all integration, example and fuzz models finish on both. Jobs 315438 and 315480 compared OCaml and Rust KaSa byte for byte on big_1 and on the ladders (2 001, 0), (9 973, 3), (9 973, 4) and (9 975, 0), with the default analyses and with the symmetry option sets: all cases were identical, including the boundary pair, where (9 973, 3) finishes and (9 973, 4) overflows on both sides. OCaml KaSim and Rust KaSim compile big_1 and (9 975, 0) without overflowing (job 315438): KaSim never builds a pattern from a whole initial species, so it does not reach this path.

**KaDE (Phase 9).** OCaml KaDE reaches the same recursion whenever it turns the initial state into species (`Odes.species_of_initial_state`): in `network_from_compil` (after the `-initial states` log line) and, with `--with-symmetries`, earlier in `compute_symmetries_from_model`. On big_1 (`-syntax 3`, with or without `--truncate` / `--with-symmetries Forward`) OCaml KaDE dies there with `Fatal error: exception Stack overflow`, exit 2, after about 1 200 s (jobs 316047, 316049, perf 316046); the Rust KaDE used to finish (316048). `kade::odes::species_of_initial_state` now runs under `with_smart_map_depth_limit(174 536)`. Calibration (job 316133, OCaml KaDE on the ladders A = 9973, NB = 0..30, and A = 9975, with and without `--with-symmetries Forward`): NB ≤ 5 (depth ≤ 174 536) pass this step and NB ≥ 6 overflow in it, in both modes; A = 9975 overflows in it. OCaml KaDE has further stack limits at later stages for species near the boundary: NB = 3..5 (default) and NB = 2..5 (Forward) pass the initial-states step and overflow later (a different recursion, in the network generation or export); Rust does not emulate those and finishes. Regression probe: `dev/oracle/kade_dv4_probe.sh` (ladders on both sides of the limit, both modes, OCaml vs Rust).

**Decision.** User, 2026-12-18: emulate with a calibrated limit. Revisit when UB-140 is fixed after the rewrite; the fix removes the overflow and this deviation.

## DV-5: agents whose OCaml behaviour is not deterministic (KaMoHa, KappaSwitchman)

In these cases what OCaml does depends on the heap layout, on timing, or
on the machine's memory, so no single output exists to reproduce. The
Rust port picks one outcome that OCaml also shows, and the harnesses
classify the cases explicitly (user decision 2026-12-20).

1. **Negative file positions (UB-144).** OCaml indexes the slot array
   with `Array.unsafe_get`/`unsafe_set`. Rust reproduces the
   deterministic cases: slot `i mod 2^61` when it is inside the array
   (e.g. `-2^62`, `-2^61`), and a segmentation fault for `-1` (OCaml reads
   the array header). Every other negative position reads or writes
   outside the array in OCaml (heap bytes in the answer, silent heap
   corruption, or SIGSEGV); Rust segfaults
   (`rust/crates/kamoha/src/kfiles.rs`, `DynArr::slot`).
   `dev/oracle/kamoha_compare.py` uses only `-1`, `-2^61` and `-2^62`.
2. **Missing agent binary (`KappaSwitchman`).** OCaml forks, the exec
   fails, and the exit is noticed when Lwt's event loop handles the
   `SIGCHLD`, racing with the first request. Across 40 runs per
   directory (job 316213), OCaml showed four outcomes: the request
   refused (`kamoha agent has died`), the request answered, death by
   `SIGPIPE`, or a hang. Rust notices the failed exec at the first wait
   of its event loop, which is one of these outcomes. `dev/oracle/
   agents_cli_compare.py` runs OCaml up to 60 times and accepts any
   outcome it shows, plus Rust's `SIGPIPE` outcome when KaMoHa is the
   missing agent. That outcome is one of OCaml's own (job 316213), but a
   loaded node may not show it in 60 runs (job 317197 saw only refusals).
3. **Syntax-error recovery that makes no progress (KaMoHa).** On some
   models (e.g. one ending inside an agent after an unterminated quoted
   label), `Klexer4.model` collects errors for ever. OCaml dies with
   `Fatal error: out of memory` (rc -6) after about 20 s at 6 GB, or is
   killed by the OOM killer without a limit. The Rust `KaMoHa` stops at a
   million errors and never answers (as `kappa-grammar`'s `model4` does
   for KaSim). Through the switchman, the request is never answered in
   either case. `kamoha_compare.py` runs both agents under a 6 GB
   address-space limit and classifies these sessions as `SKIP(oom)`;
   `switchman_compare.py` limits each process of a stack to 12 GB.
4. **Not reproduced.** Huge positions are excluded from the harness:
   OCaml allocates the whole slot array, and depending on time and
   memory it answers, raises `Out_of_memory`, or is killed. The
   backtrace that `--backtrace` adds to a fatal error is not reproduced
   either (it holds OCaml source locations).
