# Intentional behaviour differences (Rust vs OCaml KaSim)

Every difference between the Rust port and OCaml KaSim must be listed here
with its rationale and how it is tested (PLAN.md §4, "Deviations log"). An
unlisted difference is a bug. Upstream bugs are not deviations: the ones
fixed in Rust are in `UPSTREAM_BUGS.md` (status) and `KNOWN_DIFFS.md` (how
the gates check them), and the three open ones are reproduced as OCaml
has them.

State at the end of the rewrite (2026-12-25): DV-1 and DV-2 are real
format and version differences and stay. DV-3, DV-4 and DV-5 are no
longer emulated: the Rust tools give the result that OCaml gives once
the bug behind each OCaml outcome is fixed (UB-116, UB-140, UB-144/145,
UB-151, UB-152), and the gates report the unpatched OCaml's failures as
`KNOWN` through registry rules. No emulation of an OCaml stack limit is
left anywhere in the port: the last two, the snapshot's `STACK_LIMIT`
(UB-19, batch b1, 0b9f0660c) and the counters compiler's `MAX_CHAIN`
(UB-11, batch b6, 08ed64bb9), are removed too; they were never listed
as deviations because they reproduced OCaml bugs.

| # | Area | Difference | Approved |
|---|---|---|---|
| DV-1 | `-make-sim` / `-load-sim` | Rust writes its own blob format instead of OCaml `Marshal` | user, 2026-12-09 |
| DV-2 | `--version` and version strings (KaSim, KaSimAgent; extended to every ported tool: KaSa, KaStor, KaDE, agents) | prints the Rust build's version string, not the OCaml build's | user, 2026-12-10; extended to all tools 2026-12-16 |
| DV-3 | mvbdu recursion depth (KaSa; UB-116) | Rust no longer emulates OCaml's `Stack_overflow` in the mvbdu algebra: it has no depth limit and computes the result; OCaml overflows its native stack where an mvbdu recursion is deeper than its stack allows, and (unpatched) recursed forever under UB-116 | user, 2026-12-18 (emulate); 2026-12-25 emulation removed, UB-116 fixed (user decision) |
| DV-4 | `List_util.smart_map` stack overflow on huge species (KaSa `--compute-symmetries`, KaDE; UB-140) | Rust no longer emulates OCaml's `Stack_overflow` at a calibrated depth: it computes the result at any size. The unpatched OCaml overflows its native stack on species whose tests map is deep (about 175 000 levels at `ulimit -s 8192`, e.g. big_1 and 10 000-agent DNA ladders); OCaml with UB-140 fixed gives Rust's output | user, 2026-12-18 (emulate); KaDE 2026-12-20; 2026-12-25 emulation removed, UB-140 fixed (user policy) |
| DV-5 | Agents (KaMoHa, KappaSwitchman): OCaml outcomes that were not reproducible | Rust no longer reproduces any of them: negative file positions are refused (UB-144), a missing agent binary is known at start-up and every request is refused (UB-152), huge file positions are answered (UB-151), a syntax-error recovery that cannot progress stops with the errors collected; the only remaining difference is that `--backtrace` adds no OCaml backtrace to a fatal error | user, 2026-12-20 (emulate); 2026-12-25 emulation removed, UB-144/145, UB-151, UB-152 fixed (user policy) |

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

## DV-4: `List_util.smart_map` stack overflow on huge species (KaSa `--compute-symmetries`, KaDE, UB-140): not emulated

**What OCaml does.** `List_util.smart_map`, `smart_filter` and `fold_right_map` (`core/dataStructures/list_util.ml`) recurse once per list element (UB-140). When KaSa (`--compute-symmetries`) or KaDE (always, and earlier with `--with-symmetries`) turns an initial species into a pattern, `Instantiation.subst_map_agent_in_event` maps the tests with `smart_map (smart_map ...)`; on a species with hundreds of thousands of tests, such as the 50 000-agent DNA molecule of `examples/large/big/big_1.ka`, the 8 MB native stack runs out and the tool dies with `Fatal error: exception Stack overflow` (exit 2), after printing its log lines so far. The depth at which this happens depends on the stack limit, the frame sizes, the environment and the stack already in use, so it cannot be reproduced call for call. Calibration (2026-12-18/20, OCaml 4.14.2, `ulimit -s 8192`): KaSa jobs 315378, 315419, 315427, 315428, 315430 (DNA ladders `dev/oracle/dv4_ladder.py A NB`; depth limit 174 534; big_1's depth is 875 003), KaDE job 316133 (174 536); 64 KiB of extra environment moved the boundary (job 315438), and in probe P18 (2026-12-25, run with `OCAMLRUNPARAM=b`) the unpatched OCaml overflowed on every ladder tried, including (9 973, 0), which finished during the calibration. With UB-140 fixed (`UB-140.patch`: the three functions fold over the list of suffixes, same results, sharing and call order; in `runs/11/patched-ub140`) these recursions are gone.

**What Rust does (since 2026-12-25).** The Rust maps were always iterative. The calibrated emulation is **deleted**: `kappa_terms::instantiation` no longer has `SMART_MAP_DEPTH_LIMIT` / `with_smart_map_depth_limit` / `smart_map_depth` or the early `Stack overflow` of `subst_map_agent_in_event`, and `kasa::export_sym::compute_symmetries` and `kade::odes::species_of_initial_state` lost their `DV4_SMART_MAP_DEPTH` wrappers. Rust computes the result at any size. Tests: `rust/crates/kasa/tests/ub140_smart_map.rs` and `rust/crates/kade/tests/ub140.rs` (ladder (9 975, 0), above both former limits, finishes; release builds).

**Where output can differ.**
- Against the unpatched OCaml: on a species above OCaml's stack limit, OCaml dies with `Stack overflow` and Rust gives the result. The registry rule of `UB-140.json` (gates `kasa_compare`, `kafuzz-kasa`, `kade_compare`, `kafuzz-kade`; precondition `when_ocaml_run: exception Stack.overflow` on the OCaml run's stdout+stderr, `unless_rust_run: Stack.overflow`) reports such a case as KNOWN(UB-140), not DIFF; `dev/oracle/kade_dv4_probe.sh` reports it as KNOWN(DV-4). No corpus, example or fuzz model of the gates is near the limit.
- Against OCaml with UB-140 fixed: no difference found. Probe P18 (runs/11/ub140/p18, 2026-12-25, PBS, `ulimit -s 8192`, patched-ub140 OCaml vs the Rust build without the emulation, outputs compared byte for byte after masking the version, date and host lines of KaSa and its `profiling.html`):
  - P18a (KaSa `-syntax 3 --compute-symmetries`): big_1 finishes in both (OCaml 1 043 s / 2.1 GB, Rust 378 s / 1.2 GB) with identical outputs; ladders (9 973, 0), (9 973, 4), (9 973, 30), (9 975, 0) identical (all exit 0), where the unpatched OCaml overflows.
  - P18b (KaDE): big_1 default finishes in both (OCaml 1 780 s / 1.6 GB, Rust 721 s / 0.9 GB), identical ODE files; the ladders (9 973, NB = 0, 3, 5, 6, 30) and (9 975, 0), default and `--with-symmetries Forward`: 12/12 identical, exit 0, where the unpatched OCaml overflows in all 12. The "later" OCaml KaDE overflows that the calibration had seen for NB = 3..5 (DV-4 before 2026-12-25) do not occur with UB-140.patch, so they came from the same three `List_util` functions (UB-140.patch changes nothing else). big_1 with `--with-symmetries Forward` runs out of memory in "saturating the set of molecular species" on both sides (no stack overflow; OCaml at a 40 GB cap after 2 509 s, Rust at 40 GB after 853 s and at 190 GB after 959 s), so it was not compared.
- So the deviation is only against the unpatched OCaml, where OCaml crashes.

**Decision.** 2026-12-18: accepted as an emulation (calibrated depth limit); extended to KaDE 2026-12-20. 2026-12-25 (user policy, relayed by the coordinator): no emulation of OCaml's non-reproducible stack limits; the emulation is removed, UB-140 is fixed in Rust and in the patched oracle, and the gates report the unpatched OCaml's overflows as KNOWN through the registry rule.

## DV-5: agents' non-reproducible OCaml outcomes (KaMoHa, KappaSwitchman): not emulated

**What OCaml does.** In four cases the OCaml agents have no single output to
reproduce: it depends on the heap layout, on timing, or on the machine's
memory.

1. *Negative file positions* (UB-144): `Kfiles` indexes its slot array with
   `Array.unsafe_get`/`unsafe_set`; `-1` segfaults (behind the switchman the
   request is never answered), `-2^61`/`-2^62` alias slot 0, other negative
   positions give heap bytes, silent heap corruption or a segfault.
2. *A missing agent binary* (UB-152): the switchman notices the failed
   `exec` only when Lwt's event loop handles the `SIGCHLD`, racing with the
   first requests: a request is refused (`kamoha agent has died`),
   answered, kills the switchman with `SIGPIPE`, or is never answered (job
   316213: four outcomes in 40 runs).
3. *A syntax-error recovery that makes no progress*: the unpatched
   `KaMoHa` runs out of memory (`Fatal error: out of memory` after about
   20 s at 6 GB). Group 17 found that these were not a loop of
   `Klexer4.model`: the patched oracle (with UB-3, `inline_comment`
   re-entering itself while its accumulator grows) answers all six
   `SKIP(oom)` sessions of the fuzz runs (runs/10/fz) as Rust does (PBS
   348724), and the model examined ends inside an unclosed comment.
   `Klexer4.model`'s own loop (restart after each error) cannot spin: a
   fresh parse at the end of the input accepts.
4. *Huge file positions* (UB-151): `Kfiles` allocates its slot array up to
   the position; OCaml answers, raises `Out_of_memory` or is killed,
   depending on time and memory.
5. *`--backtrace`* adds the OCaml backtrace of a fatal exception to the
   error message (OCaml source file names and line numbers).

**What Rust does (since 2026-12-25).** No emulation of these outcomes is
left (user policy 2026-12-25: the Rust tools give the correct, deterministic
answer; the gates report OCaml's other outcomes as KNOWN through registry
rules):

1. A negative position is refused with `Invalid position <n>` and changes
   nothing (`kamoha/src/kfiles.rs` `Catalog::check_slot`; the old
   `DynArr::slot` aliasing and the emulated `SIGSEGV`, `Fault::Segv`,
   `mpi::Outcome::Segv`, `cli::segfault`, are deleted). UB-144 is fixed in
   the patched oracle too (`UB-144.patch`): strict comparison.
2. The switchman learns that an agent's `exec` failed before any request
   (close-on-exec pipe in `switchman/src/lib.rs` `Child::spawn`) and refuses
   every KaMoHa request (`kamoha agent has died`), exits 0 at the end of its
   input; it no longer dies of `SIGPIPE` when KaMoHa is missing.
   `agents_cli_compare.py` compares with up to 60 OCaml runs; when none gives
   Rust's output, the hook `UB-152.py` checks Rust's refusals: KNOWN(UB-152).
   (The old acceptance of Rust's `SIGPIPE` outcome is removed.)
3. The million-error guard that made the Rust `KaMoHa` hang (and
   `kappa-grammar`'s `model4` report a divergence for KaSim) is replaced by a
   no-progress stop: a second syntax error at the end of the input ends the
   parse with the errors collected (`kamoha/src/kfiles.rs` `parse_one`,
   `kappa-grammar/src/driver.rs` `model4`; no known input reaches it). A
   parser that would discard its end-of-input token for ever (OCaml's
   `Parsing` spins; no input of the grammar is known to get there) gives
   `Parse_error` in `KaMoHa` instead of hanging. `kamoha_compare.py` no longer
   has a `SKIP(oom)` class (its 6 GB address-space limit stays, as a
   safeguard); the switchman harness keeps its 12 GB limit.
4. The Rust catalog is sparse, so a huge position is answered like any
   other; no cap is introduced (decision recorded in UB-151).
   `kamoha_compare.py` sessions `huge0..huge2` (2^40, `max_int`, 2^33): the
   OCaml KaMoHa runs out of memory under the 6 GB limit, KNOWN(UB-151) by the
   rule of `UB-151.json`.
5. `--backtrace` is accepted and ignored: the Rust tools print the same
   fatal-error message without a backtrace. This is the one remaining
   deviation: OCaml's backtrace is made of OCaml source locations, so it has
   no Rust counterpart (no "correct" output to give). No gate case makes an
   agent die with `--backtrace`.

**Inherent nondeterminism.** The OCaml race of item 2 is timing, but it is
not without a correct answer: an agent whose binary is missing is not
running, and the switchman's own code answers "agent has died" in that
case, which Rust now does every time. No DV-5 item is left where Rust had
to pick among equally valid timing-dependent outcomes.

**Where output can differ.**
- Against the patched oracle (`runs/11/patched-ub144`, with UB-144/145,
  UB-146, UB-147): huge positions (KNOWN(UB-151)), a missing agent binary
  when OCaml did not refuse in any of its runs (KNOWN(UB-152)), and
  `--backtrace` on a fatal error (not exercised).
- Against the unpatched OCaml, also negative positions and refused
  `FileCreate`/`FileMove` (UB-144, UB-145), and the UB-3 models of item 3.

**Decision.** 2026-12-20: accepted as "Rust picks one OCaml outcome"
(user). 2026-12-25 (user policy, relayed by the coordinator): the emulation
is removed; UB-144 and UB-145 are fixed in Rust and in the oracle, UB-151
and UB-152 are filed and fixed in Rust (OCaml unchanged), and the gates
report OCaml's other outcomes as KNOWN through registry rules.
