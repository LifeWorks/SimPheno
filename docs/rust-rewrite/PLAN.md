# KappaTools → Rust: Rewrite Plan

Status: plan v1 (2026-12-08); current status below (end of the rewrite, 2026-12-25) · Baseline: OCaml commit `7f8fd869c` (KappaTools 4.1.3)

## Current status (end of the rewrite, 2026-12-25)

The rewrite is complete. Every tool is ported, every planned upstream
bug fix is in, and the final gate is green ((wrap, d6796303b); TESTING.md,
"Last green run"). What comes next are Phases 11–16 (§12).

| Item | State |
|---|---|
| Phases 0–10 | **Done.** These phases cover the oracle, KaSim (Tier A), KaStor, KaSa, KaDE, and the agents `KaSimAgent`, `KaSaAgent`, `KaMoHa` and `KappaSwitchman`. Every tool is byte-identical to OCaml, except for the deviations DV-1 and DV-2 ([DEVIATIONS.md](DEVIATIONS.md)) and the fixed upstream bugs (below). kappy runs on an all-Rust stack. The per-phase gates and results are in §11. The JS/GUI front end was out of scope and is unchanged. |
| Memory redesign | **Done.** S1 `f390e36c0`, S2 `6f93cb5e4`, S3 slice 1 `c10451f8c`, S3 slice 2 `a65845e35`; S5 (an intermediate representation for KaSa) was not needed. **S4, the final measurement** of every tool on an idle node ((wrap, d6796303b); `runs/11/AST_DESIGN.md`, section "S4"; table in [rust/README.md](../../rust/README.md)): Rust is faster than the unpatched OCaml on all 22 cases (0.92× for KaSa parsing `n_phos_sites_10`, 0.06× for KaDE `n_phos_sites_10`; KaSim 0.44–0.61×, KaStor 0.61–0.77×), and uses less peak memory on all but two small cases (KaSa `--compute-symmetries` TGF_21 +2%, KaStor `--strong` on one trace +5%). Examples: KaSa `n_phos_sites_10` 52.6 MB vs 65.0 MB, KaSa `big_1` 370.5 MB vs 410.6 MB, KaDE `n_phos_sites_10` 106 MB vs 301 MB, KaMoHa 112 MB vs 274 MB, KaSim `big` 346 MB vs 759 MB. |
| Upstream bug fixes | **Done.** 140 entries in [UPSTREAM_BUGS.md](UPSTREAM_BUGS.md): 133 fixed in Rust, UB-30, UB-37 and UB-69 need no change, and UB-104, UB-130 and UB-154 stay open on purpose (no sound fix designed; Rust reproduces them as OCaml does; GitHub issues #89, #115, #139 open, every other issue closed). UB-155 (Medium: KaStor can merge stories of different depths into one class) was found by the wrap-up's `ListTable` cross-check and is open, cause not analysed ((wrap, d6796303b); no issue yet). Triage and known-diff mechanism `1d91c7d2a`. Fixes: UB-142 `7c8b2aa5a`; UB-148 `60794f253`; UB-18/UB-8 `6becdf708`; UB-1/UB-9 `493c52bbc`; UB-61/UB-62 `d025d4778`; UB-3..UB-6 `f0a93b017`; UB-7 `3cc11f49f`; UB-141 `c937c145c`, `315ca0d79`; UB-11/UB-12 `0b81b9cb7`; UB-15/UB-14 `4a1d874d8`; UB-23/27/28/29 `80d359c0d`; UB-25/26/31/32 `59f481abf`; UB-120/121/122/124 with the harness `ce5b96d1f`; group 13 (UB-128/126/131/116, DV-3) `75f9a2e51`; groups 14–15 (UB-117/119/135/136/137) `6f202357f`; groups 16 and 18 (UB-143, UB-140, DV-4) `876793a2a`; group 17 (UB-144..147, UB-151/152, DV-5) `fc59d8624`; batches b1 `0b9f0660c`, b2 `21b04e4a2`, b3 `8773dd929`, b4 `18b3c5336`, b5 `6aa0f8d19`, b6 `08ed64bb9` (details below). kafuzz's KaDE mode reruns with the patched KaDE (`fb5296e68`). The DV-3, DV-4 and DV-5 emulations and the last stack-limit emulations (`STACK_LIMIT`, `MAX_CHAIN`) are gone. |
| Gates | The final split gate (build, testsA, testsB, rest1, rest2) runs the whole suite against the combined patched oracle `runs/11/patched-b6/bin` ([TESTING.md](TESTING.md), sections 1–3). Wrap-up additions ((wrap, d6796303b)): `integration_compare.sh` takes the patched OCaml KaDE, so the KaDE fixes are compared strictly there; the UB-61 fix is cross-checked against `ListTable`; KaDE's CLI cases cover Latin-1 and other non-UTF-8 names. |
| Upstream `.ref` files | Some `tests/integration` `.ref` files record outputs of bugs that are now fixed (UB-1, UB-22, UB-75, UB-150, …). They are kept unchanged on purpose and replaced when the goldens are frozen (Phase 11); TESTING.md, "Upstream `.ref` files". |
| Documentation | User guide: [rust/README.md](../../rust/README.md). Gates and the upstream-fix workflow: [TESTING.md](TESTING.md). Bugs: [UPSTREAM_BUGS.md](UPSTREAM_BUGS.md), [KNOWN_DIFFS.md](KNOWN_DIFFS.md). Deviations: [DEVIATIONS.md](DEVIATIONS.md). |
| Merge | Ask the user before merging `rust-rewrite` into `main`. |

The bug-fix batches, in order (UPSTREAM_BUGS.md has every entry):

- Batch b1 (0b9f0660c): UB-16, UB-19, UB-150, UB-20, UB-21, UB-22, UB-24;
  UB-30 not a bug any more (cause UB-18); the snapshot's `STACK_LIMIT`
  emulation is gone.
- Batch b2 (21b04e4a2): UB-33, UB-34, UB-38, UB-39, UB-63, UB-64, UB-65,
  UB-66, UB-68, UB-72, UB-75, UB-77, UB-78, UB-79 (KaStor trace reader,
  CLI and agent; story profiling and compression; the agents'
  `--delimiter` texts). `interactive_compare.sh` takes the patched KaStor.
- Batch b3 (8773dd929): UB-53..UB-60, UB-67, UB-70, UB-71, UB-73, UB-74,
  UB-76 (story compression: strong pre-blackboard, event levels,
  pseudo-inverse cut, solver counters and debug texts). UB-58 raised to
  Medium (weak compression of `nasty` did not finish).
- Batch b4 (18b3c5336): UB-83, UB-100, UB-102, UB-105..UB-110, UB-118,
  UB-123, UB-125, UB-127, UB-129, UB-149 (KaSa). UB-130 not fixed: its
  proposed fix makes the pairs-of-bonds analysis unsound (UB-154, filed).
- Batch b5 (6aa0f8d19): UB-41..UB-52, UB-80, UB-81, UB-82, UB-90,
  UB-101, UB-103, UB-111..UB-115, UB-132, UB-133, UB-134, UB-138, UB-139,
  UB-153 (toolset storages and maps, mvbdu helpers, KaSa latent bugs and
  error logs, the counting engine, the stochastic classes). UB-104 not
  fixed: its proposed fix adds malformed influence-map arcs.
- Batch b6 (08ed64bb9), the last batch: UB-2, UB-10, UB-13, UB-17,
  UB-35, UB-36, UB-40 (`pow64`, the AST, contact map and CC JSON round
  trips, the cleaned circular buffer, two texts); UB-37 nothing to change.
  The `MAX_CHAIN` emulation of UB-11 is removed.
- Wrap-up ((wrap, d6796303b)): S4, the gate additions above, and this documentation
  pass; one new upstream bug, UB-155 (open).

## 0. Guiding principle

> **The OCaml implementation is the oracle. Until a Rust component reproduces
> the oracle exactly (or a deviation is deliberately documented), it is not done.**

A stochastic simulator that is "slightly wrong" looks exactly like one that is
right. The only way to never be stuck asking "why does the simulation look off?"
is to make divergence *mechanically detectable and locatable*: the first event,
the first random draw, the first data-structure operation where Rust and OCaml
disagree. Everything in this plan serves that goal.

To get there, the Rust port reproduces **seeded trajectories bit for bit**:
with the same model and the same `-seed`, Rust KaSim must produce byte-identical
`data.csv` output to OCaml KaSim. This is feasible because all randomness
in the simulator flows through OCaml's `Random.State` (a portable lagged-Fibonacci
generator), and the data structures that consume it are deterministic.

---

## 1. Scope inventory

| Tier | Component | OCaml dirs | ~Lines (ml+mli) | Needed for simulation? |
|---|---|---|---|---|
| **A** | **KaSim** (parser → compiler → stochastic simulator → outputs) | `dataStructures`, `siteGraphs`, `term`, `grammar`, `simulation`, `cli`, `main`, `version` | **~42k** | **yes** |
| B | Trace / KaStor (causal stories) | `cflow`, `agents` | ~20k | no (post-processing) |
| C | KaDE (ODE generation, symmetries) | `odes`, `symmetries` | ~15k | no |
| D | KaSa (static analyser) | `KaSa_rep`, `classical_graphs`, `parameters`, `logging`, `profiling`, `error_handlers` | ~78k | no |
| E | API / web app / Electron / kappy | `api`, `gui`, `kappy`, `tests/playwright` | ~15k + JS/Py | no |

**Recommendation:** do Tier A, then stop and re-evaluate. While Tier A is in
progress and after it ships, B–E stay in OCaml. They talk to KaSim through files
(`.ka`, trace JSON, snapshots), so the two languages can coexist indefinitely.
KaSa alone is larger than all of Tier A. Port it only if there is a concrete need.

Explicitly **out of scope / changed** in Tier A:
- `-make-sim` / `-load-sim` use OCaml `Marshal`. Rust gets its own format
  (versioned `bincode`/JSON). Cross-loading OCaml marshals is dropped.
- `superargTk` (Tk GUI for args), `kasim_mpi` / agent protocols: later, if needed.
- Interactive pause mode (`KaSim.ml:465`): port late (Phase 6).

---

## 2. The determinism contract (what must be bit-exact)

These are the places where a "natural" Rust rewrite would silently diverge.
Each one gets a dedicated module, a dedicated differential test, and a line in
`docs/rust-rewrite/DETERMINISM.md`.

| # | Item | OCaml source | Risk if done naively |
|---|---|---|---|
| D1 | `Random.State` (OCaml **4.14** algorithm: 55-word lagged Fibonacci, MD5-based `full_init`, 30-bit `bits`, rejection loop in `int`, two-draw `float`, `int64`) | stdlib 4.14 | Using `rand` crate → every trajectory differs. Note: OCaml 5 changed to LXM, so we pin 4.14 semantics. |
| D2 | `Random_tree` (rule-activity sum tree, `update_structure`, `inf_list` handling, float subtraction order in `random`) **and its lazy slot masking**: `find`/`add`/`is_infinite` assign a tree slot to an id on first access, so the tree layout depends on the order in which rules are first touched | `dataStructures/random_tree.ml` | A Fenwick tree, a different float summation order, or touching ids in a different order (even a read-only-looking `find`) picks a different rule for the same `r`. *Found in Phase 0: a debug hash that called `find` changed the trajectory.* |
| D3 | `SetMap` AVL sets/maps incl. `random` and iteration order | `dataStructures/setMap.ml` (2.4k lines) | **`random` is shape-dependent**: `find_acc` indexes the tree in *post-order* (left subtree, right subtree, then node), not in sorted order. So the AVL `balance`/`add`/`remove`/`merge`/`join` must be ported exactly, and a `BTreeSet` gives different picks. *Found in Phase 1 reading.* Differential tests must compare `random` results after random add/remove sequences, not just contents. |
| D4 | `IntCollection` (dynamic array + swap-remove + random index) | `dataStructures/intCollection.ml` | `HashSet` / different removal policy → different instance picked. |
| D5 | `ValMap.random` (weighted pick using `int64`) | `dataStructures/valMap.ml` | Same as D3. |
| D6 | `List_util.random` and list orders feeding it | `dataStructures/list_util.ml` | A Rust `Vec` built in reverse order → different pick. OCaml lists are often built by prepending. |
| D7 | `Hashtbl` iteration over `int` keys (`roots.ml`, `generic_rule_interpreter.ml:308`) | stdlib `Hashtbl` + `caml_hash` | Either port OCaml's int hashing and bucket order, or **prove order-independence** (audit task, §6 Phase 4). |
| D8 | ID assignment order: agent ids, connected-component ids in `Pattern.Env`, rule ids, observable ids, token ids | `term/pattern.ml`, `grammar/lKappa_compiler.ml` | IDs index the activity tree, so a different numbering gives a different trajectory. |
| D9 | Float formatting: `%E`, `%g`, `%f`, `string_of_float`, `Nbr` printing | `Format`/`Printf` | Rust `{}`/`{:e}` differ from C printf, and the CSV files no longer diff. Write `ocaml_fmt` crate that delegates to C `snprintf` semantics. |
| D10 | Float arithmetic: no FMA, same operation order, `log` from the same libm | everywhere | Rust does no fast-math by default. Never use `mul_add`. Keep the expression order literally as in OCaml. |
| D11 | Integer semantics: OCaml `int` is **63-bit**; `Nbr` mixes int/float | `dataStructures/nbr.ml` | Overflow behaviour and int→float promotion points must match. Use `i64` and a `Nbr` enum with identical promotion rules. |

**Rule of thumb for porters:** port the *algorithm*, not the *idea*. Where
OCaml prepends to a list and later reverses it, the Rust code either does the
same or carries a comment explaining why the order is provably irrelevant, plus
a test that proves it.

---

## 3. Target architecture

A Cargo workspace inside this repo (`rust/`), so the oracle and the port share
test fixtures and CI:

```
rust/
  Cargo.toml                 (workspace)
  crates/
    ocaml-compat/            D1 Random(4.14), D7 Hashtbl order, D9 printf, D11 int63 helpers
    kappa-ds/                dataStructures: SetMap(AVL), Random_tree, IntCollection,
                             ValMap, DynArray, Nbr, Loc, Operator, ...
    kappa-sitegraph/         siteGraphs: Signature, Agent, Edges, Navigation, Snapshot, User_graph
    kappa-terms/             term: Alg_expr, LKappa, Pattern(+Env/Domain), Pattern_compiler,
                             Primitives, Instantiation, Matching, Model, Configuration
    kappa-grammar/           lexers + parsers (syntax 3 and 4), Ast, LKappa_compiler,
                             Counters_compiler, Eval
    kappa-sim/               simulation: Instances/Roots, Generic_rule_interpreter,
                             State_interpreter, Counter, Expr_interpreter, Trace, Fluxmap, Data
    kappa-cli/               Outputs (csv/tsv/svg), args, Kappa_files, progress report
    kasim/                   the `KaSim` binary (drop-in CLI-compatible)
    kappa-oracle-tests/      differential test harness (talks to the OCaml oracle)
    trace-diff/              tool: first-divergence finder for two event traces
  fuzz/                      cargo-fuzz targets
  benches/                   criterion benches
```

One Rust crate per OCaml dune library keeps the dependency graph identical,
which makes "port module X" a well-defined unit of work.

**Parser choice:** port `kparser4.mly` / `kappaParser.mly` to
**`lalrpop`**. Both are LR grammars, so the conflicts and precedences carry over
nearly 1:1. Lexers (`*.mll`) go to `logos` or a hand-written lexer. Keep
`Loc.t` positions identical, because error messages are part of the test
surface (`tests/integration/compiler`).

**Errors:** OCaml uses exceptions (`ExceptionDefn`). In Rust, use a
`KappaError` enum with `Result` everywhere. **No `panic!`/`unwrap` in library
code.** Enforce this with `clippy::unwrap_used`, `clippy::expect_used`, and
`clippy::panic` set to deny in `kappa-*` crates.

**Mutability:** many OCaml structures are persistent (immutable maps) and are
*shared* across states (e.g. backtracking perturbations re-use old graphs).
When porting, check every place a "previous" value is reused after an
update. Where it is, use persistent structures (`im`/`rpds`, or an `Rc`-based
AVL port) or explicit clones. This is a classic source of silent bugs in
OCaml→Rust ports and gets its own checklist item in every PR.

---

## 4. Test strategy (five layers)

The layers are ordered from cheapest/most-local to most global. A bug must be
caught by the **lowest** layer that can see it. If a high layer catches a bug
that a lower layer should have caught, add the missing low-level test as part
of the fix.

### Layer 1: Unit + property tests (Rust only)
- Every ported module has unit tests ported from scratch for its documented
  behaviour, plus `proptest` properties:
  - `SetMap`: matches a `BTreeSet` reference model on random op sequences;
    AVL balance invariant holds; `random` uniformity (χ² over 10⁵ draws, fixed seed).
  - `Random_tree`: `total` = Σ weights; `random` returns index i with
    probability wᵢ/total (χ² test); infinite-weight path.
  - `Nbr`: algebraic identities and int/float promotion table.
  - `Edges`/site graph: link symmetry (if a.s → b.t then b.t → a.s), no
    dangling links after any random rule application.

### Layer 2: Module-level differential tests against OCaml (the key layer)
Build a small OCaml executable, **`dev/oracle/kappa_oracle.exe`**, linked
against the existing `kappa-library`. It reads JSON commands on stdin and
writes JSON results on stdout:

```jsonc
{"module":"Random","seed":[42],"ops":[["bits"],["int",17],["float",1.0],...]}
{"module":"Random_tree","size":64,"seed":[7],"ops":[["add",3,0.5],["random"],...]}
{"module":"SetMap.IntSet","seed":[1],"ops":[["add",5],["remove",2],["random"],["fold"]]}
{"module":"Printf","ops":[["%E",1e-7],["%g",0.1],["string_of_float",3.0]]}
{"module":"Parser4","file":"examples/abc.ka"}            // → AST as JSON
{"module":"Compile","files":["examples/abc.ka"]}          // → Model.to_yojson
```

The Rust test crate generates random op sequences with `proptest`, runs them
through both implementations, and asserts equality, with shrinking. So when the
Rust `SetMap` disagrees with OCaml, you get a **minimal failing op sequence**,
not a weird simulation curve three layers up.

Gates:
- D1 RNG: 10⁷ draws of each kind across 1000 seeds identical.
- D2–D6: 10⁵ random op sequences each, identical results and identical `random` picks.
- D9 printf: 10⁶ random floats (incl. subnormals, ±0, inf, nan, 1e±300) identical for every format used in the codebase (grep `%[0-9.]*[EefgG]`).

### Layer 3: Pipeline-stage equivalence (golden dumps)
For **every one of the ~400 `.ka` files in the repo** (`examples/`, `tests/`),
compare stage outputs:

| Stage | OCaml dump | Rust dump | Compared |
|---|---|---|---|
| Lex/parse | `Ast` → JSON (oracle) | same schema | structural equality |
| Compile | `Model.to_yojson` (exists: `term/model.mli:128`) | same schema | structural equality (incl. all IDs, D8) |
| CC domain | `KaSim -dump-cc` | same | byte equality |
| Initial state | snapshot at t=0 | same | byte equality |
| Errors | stderr messages + locations for invalid models | same | byte equality |

The JSON-schema comparison tool prints the **path** of the first difference
(`rules[12].connected_components[1].agents[0].ports[2]`), so a compiler bug is
located before any simulation runs.

### Layer 4: Event-level lockstep tracing (simulation debugger)
Add a small, debug-only instrumentation patch to the **OCaml** simulator
(behind an env var, e.g. `KAPPA_LOCKSTEP=path.jsonl`, so it does not change
the oracle's normal outputs). It writes one JSON line per loop iteration:

```jsonc
{"ev":1532, "t":12.30871, "rng_draws":4471, "rd":0.4312, "activity":1532.25,
 "rule":7, "unary":false, "instance":[[0,104],[1,88]],   // cc → root agent ids
 "outcome":"applied|clash|null|correction",
 "perts_fired":[2], "n_agents":412, "graph_hash":"9f3a…",
 "rule_activities_hash":"c01d…"}
```

Rust emits the identical schema. **`trace-diff a.jsonl b.jsonl`** reports the
first diverging event and field, e.g.:

```
first divergence at event 1532:
  rule: ocaml=7 rust=7 ✓
  instance: ocaml=[[0,104],[1,88]] rust=[[0,104],[1,91]] ✗
  rng_draws equal (4471) → selection logic, not RNG; look at Instances/Roots for cc 1
  previous event (1531) applied rule 3 which modified cc 1 → check incremental update of rule 3
```

The `graph_hash` is a canonical hash of the site graph (sorted agents/links),
and `rule_activities_hash` covers per-rule activities. With these two, a
divergence is pinned to either "state was already wrong" (bad incremental
update in the previous event) or "state is equal but the pick differs" (D2–D7).
**This is the layer that answers "why is my simulation wrong."**

Optional `--lockstep-verbose` adds a per-event dump of all per-rule activities
and instance counts, to use only once `trace-diff` has localized an event.

Gate per model: identical traces for 10⁵ events (or end of simulation) × 5 seeds,
for every model in `examples/` and `tests/integration/simulation`.

### Layer 5: End-to-end, invariants, statistics, fuzzing
1. **Existing integration suite.** `tests/integration` already runs
   `"${KAPPABIN}"KaSim ...` scripts with fixed seeds and diffs against `.ref`
   files. The Rust `kasim` binary is installed under the name `KaSim`, and we run
   `make -C tests/integration KAPPABIN=rust/target/release/ all` restricted to
   the Tier-A dirs: `simulation/`, `compiler/`, `boolean_parameters/`,
   `CMSB_paper/` (KaSim parts). **These must pass unchanged.**
2. **Runtime invariant checker** (`--check-invariants`, on in debug CI). After
   every event it:
   - recomputes all rule instance counts **from scratch** by full matching and
     compares them to the incremental counts (the incremental matcher is
     historically the #1 source of simulator bugs);
   - checks that `Random_tree.total` equals Σ recomputed rule activities (rel. tol. 1e-9);
   - checks site-graph link symmetry, agent-id free-list consistency, and
     counter-site values against bound chains;
   - checks that token values are finite and observables re-evaluated from
     scratch match the cached values.

   This gives an independent correctness check that **does not rely on OCaml**
   and still works after intentional deviations.
3. **Statistical validation** (fixed seed sets, so not flaky). Models with known
   answers live in `rust/tests/stat_models/`:
   - birth–death `∅ → A @ k1, A → ∅ @ k2`: stationary mean and var = k1/k2 (Poisson);
   - reversible binding `A + B ↔ AB`: equilibrium vs closed form;
   - unary vs binary rate (`@ k {k_unary}`) correctness on a ring-closure model;
   - Michaelis–Menten, compared with the ODE solution from KaDE (OCaml) in the
     large-copy-number limit;
   - Rust-vs-OCaml distribution comparison over 200 seeds (KS test at α=0.001
     on observables at fixed times). This is the fallback oracle where bit
     exactness is intentionally given up (e.g. after performance changes).
4. **Fuzzing** (`cargo-fuzz`, nightly CI job):
   - parser: arbitrary bytes, so no panics and no infinite loops;
   - grammar-based **random model generator** (small signatures, random rules
     with binding/unbinding/state change/creation/deletion, counters, perturbations).
     Every generated model runs through parse → compile → simulate 1000 events
     in both implementations, with Layer 3 + Layer 4 comparisons. Divergent
     models are auto-minimized and saved to `rust/tests/regressions/`.
5. **Performance:** `criterion` micro-benches (RNG, Random_tree, matching) plus
   `hyperfine` end-to-end on `examples/large/*` against OCaml. Regressions >10%
   fail CI. No performance work is allowed to change Layer 4 traces unless it is
   logged as a deviation.

### Deviations log
`docs/rust-rewrite/DEVIATIONS.md`: every intentional behaviour difference (bug
fixed in Rust, format change, Marshal dropped) with a rationale, the tests
switched from exact (L4) to statistical (L5.3), and a reproduction model. An
unlogged difference is a bug by definition.

---

## 5. Phase 0: build the oracle (before writing any Rust)

This machine currently has **no OCaml toolchain** (cargo is present).

1. Install opam and an OCaml **4.14.2** switch (`ocaml < 5.0` is required by
   `dune-project`; commit `340ff2e2e` notes incompatibility above 4.14.2).
   `opam install . --deps-only`, then `dune build`, then `make check`. **Record
   which tests pass on baseline.** Pre-existing failures go into
   `docs/rust-rewrite/BASELINE.md` so they are not later blamed on the port.
2. Tag the baseline: `git tag ocaml-oracle-4.1.3`.
3. Write `dev/oracle/` (the Layer-2 JSON-command executable). It starts with
   Random, Random_tree, SetMap, IntCollection, ValMap, Printf, then grows per phase.
4. Add the `KAPPA_LOCKSTEP` instrumentation (Layer 4) to OCaml
   `state_interpreter.ml` / `generic_rule_interpreter.ml`. A counting
   wrapper around the `Random.State.t` gives `rng_draws`. Verify the patch does
   not change any integration-test output (`make check` stays the same).
5. Generate and commit golden artifacts into `rust/tests/golden/`: AST, Model
   JSON, `-dump-cc`, t=0 snapshots, and 10⁴-event lockstep traces for all
   example models × 3 seeds. Large traces are stored compressed, or regenerated
   in CI from the pinned oracle.
6. CI (`.github/workflows`): a job that builds the oracle once (cached) and
   runs Layers 1–5 for Rust.

**Exit:** the oracle builds, the baseline is recorded, and the golden artifacts exist.

---

## 6. Porting phases (Tier A), each with a hard exit gate

Porting is **bottom-up, in dependency order**. Nothing in phase N+1 starts
until phase N's gate is green. Every PR ports a closed set of modules with
their tests and a checklist (D1–D11 considered? persistent-structure reuse
checked? no `unwrap`?).

### Phase 1: Foundations (`ocaml-compat`, `kappa-ds`), ~9k OCaml lines
`Random` (D1), printf (D9), `Nbr` (D11), `SetMap` (D3), `Random_tree` (D2),
`IntCollection` (D4), `ValMap` (D5), `List_util` (D6), `DynArray`, `Loc`,
`Operator`, `Mods`, `Fifo`, `Hashed_list`, JSON utils.
Skip anything Tier A never calls (check with `dune` dependency + grep).
**Gate:** Layer 1 + Layer 2 green at the stated volumes.

### Phase 2: Grammar front-end (`kappa-grammar` lexers/parsers, `Ast`), ~4k
Both syntaxes (`-syntax 3`: 83 uses in tests; `-syntax 4`: 558).
**Gate:** AST equality for all ~400 `.ka` files. Parse error messages and locations are
byte-identical on `tests/integration/compiler` error cases. Parser fuzzing
for 1 CPU-hour without panics.

### Phase 3: Site graphs + terms + compiler, ~25k
`Signature`, `Agent`, `Edges`, `Navigation`, `Counters_info`, `Alg_expr`,
`LKappa`, `Pattern` (+ `Env`, connected-component domain, D8),
`Pattern_compiler`, `Primitives`, `Instantiation`, `Matching`,
`LKappa_compiler`, `Counters_compiler`, `Eval`, `Model`, `Configuration`,
`Raw_mixture`, `Kappa_printer`.
This is the **riskiest phase for semantic bugs** (rule refinement,
counters encoding, side effects, polymer/"ambiguous" rules).
**Gate:** `Model.to_yojson` equality and `-dump-cc` byte-equality for all `.ka`
files. `tests/integration/compiler` passes.

### Phase 4: Simulation engine (`kappa-sim`), ~5.5k (dense)
`Instances`/`Roots`, `Generic_rule_interpreter` (apply rule, side effects,
incremental matching, unary/binary rate handling, clash handling),
`State_interpreter` (main loop, perturbations, stopping times, backtracking
perturbations, `Counter`), `Expr_interpreter`, `Snapshot`.
Includes the **D7 audit**: for each `Hashtbl` iteration, either port OCaml int
hashing/bucket order or prove and test order-independence (e.g. the fold at
`generic_rule_interpreter.ml:308` produces a `ValMap` whose `random` result must
not depend on insertion order. Verify this with a Layer-2 test).
**Gate:** Layer 4 lockstep traces identical (10⁵ events × 5 seeds × all example
models). `--check-invariants` clean on all of them.

### Phase 5: Outputs + CLI (`kappa-cli`, `kasim`), ~4k
All KaSim flags (`-u`, `-l`, `-p`, `-seed`, `-o` csv/tsv/svg, `-d`, `-var`,
`-mixture`, `-trace`, `-make-sim`/`-load-sim` (new format), `-dump-cc`,
`--time-independent`, `-rescale`, `-sharing`, `--print-efficiency`, ...),
snapshots, flux maps, DIN, species output, trace file (JSON, which must stay
readable by OCaml KaStor, Tier B).
**Gate:** `tests/integration/{simulation,compiler,boolean_parameters}` pass
with Rust binaries. OCaml KaStor accepts the Rust `-trace` files and produces
identical stories (`tests/integration/cflows`, `trace_analysis`).

### Phase 6: Remaining Tier-A features + hardening
Interactive mode, remaining perturbation effects, `kappy` with Rust `KaSim`
(`tests/kappy`), random-model differential fuzzing as a nightly job,
performance pass (only with Layer 4 still green or a logged deviation).
**Gate:** full Tier-A test surface green. 2 weeks of nightly fuzzing without
new divergences. Performance ≥ OCaml on `examples/large`.

### Then: re-evaluate Tier B (KaStor), C (KaDE), D (KaSa), E (API/GUI)
Each follows the same recipe: oracle dumps, then module differential, then
integration suite (`tests/integration/{cflows,kade,reachability_analysis,...}`).

---

## 7. Debugging playbook (when something is wrong)

1. **Integration diff fails?** Run `trace-diff` on the lockstep traces.
2. **Traces diverge at event N:**
   - `graph_hash` already different at N → the bug is in event N−1's rule
     application or incremental update. Re-run N−1 with
     `--lockstep-verbose` and `--check-invariants`.
   - state equal, `rng_draws` different → a code path draws a different
     number of randoms (clash/null-event handling, unary path).
   - state and draws equal, pick different → D2–D7: reproduce with a Layer-2
     op-sequence test on the specific structure.
3. **No trace divergence but output differs** → output formatting (D9) or
   observable evaluation. Compare `Model` JSON (Layer 3) and the printf oracle.
4. **Every fix adds the lowest-layer test** that would have caught it, plus
   the minimized model in `rust/tests/regressions/`.
5. **Simulation "looks wrong" but matches OCaml exactly** → it is a model issue
   or an upstream OCaml bug. Confirm with the Layer 5.3 analytic models and the
   invariant checker before touching the port.

---

## 8. Risks and mitigations

| Risk | Mitigation |
|---|---|
| Bit-exactness too expensive in some corner (e.g. Hashtbl order) | Port `caml_hash` for ints (small), or prove order-independence. As a last resort, log a deviation and move that model to statistical testing. |
| Persistent-vs-mutable semantics bugs | PR checklist item; persistent maps where OCaml re-uses old versions; invariant checker. |
| OCaml oracle bit-rot (old OCaml 4.14 toolchain) | Pin the opam switch in CI, cache the built oracle, and also keep a Docker image. |
| Scope creep (KaSa is 78k lines) | Tier gates. Tiers B–E stay in OCaml until there is a concrete need. |
| Rust performance temptations break equivalence | Performance work only after Phase 5. Every optimisation must keep Layer 4 green. |
| Parser generator mismatch (menhir vs lalrpop) | AST equality on 400 files + parser fuzzing; error-message tests. |

## 9. Rough effort (one experienced developer, full-time)

| Phase | Estimate |
|---|---|
| 0 Oracle + instrumentation + goldens | 2–3 weeks |
| 1 Foundations | 2–3 weeks |
| 2 Grammar | 2–3 weeks |
| 3 Terms + compiler | 6–8 weeks |
| 4 Simulation engine | 4–6 weeks |
| 5 Outputs + CLI | 2–3 weeks |
| 6 Hardening | 3–4 weeks |
| **Tier A total** | **~5–7 months** |

## 10. Decisions needed before Phase 0
1. Tier: confirm Tier A (KaSim) only first.
2. Exactness: confirm **bit-exact seeded reproduction** as the Tier-A target
   (recommended), vs. statistical equivalence only (cheaper port, much weaker
   debugging).
3. Location: Rust workspace inside this repo under `rust/` (recommended, which
   shares fixtures and CI) vs. a separate repo.
4. Which KaSim features SimPheno actually uses (flags, perturbations, output
   formats). These get prioritised test coverage, and unused features may be deferred.

---

## 11. Progress log

Upstream bugs found along the way (reproduced on purpose, to be fixed after
the rewrite) are tracked in [UPSTREAM_BUGS.md](UPSTREAM_BUGS.md).

Decisions (2026-12-08): Tier A first ✔ · bit-exact seeded reproduction ✔ ·
Rust workspace in `rust/` ✔ · feature priority left to judgement (SimPheno's
actual KaSim usage was not inspected).

### Phase 0: oracle ✔ (2026-12-08)
- opam switch `kappa-oracle` (OCaml 4.14.2), and all deps installed. `make check` passes.
- Lockstep instrumentation added (ORACLE.md §4, LOCKSTEP.md). Verified inert:
  full `make check` passes with tracing on for all 368 KaSim runs, and traced and
  untraced `data.csv` are identical.
- **Bug found while instrumenting:** hashing activities with `Random_tree.find`
  allocated tree slots and changed the trajectory. Fixed with a side-effect-free
  hash. This became determinism item D2.
- `dev/oracle/kappa_oracle.exe` (module oracle), `lockstep_suite.sh`,
  `lockstep_compare.sh`. The `trace-diff` Rust tool has tests.

### Phase 1: foundations ✔ (2026-12-09; small containers ported on demand)
| Module | Rust | Differential vs OCaml |
|---|---|---|
| `Random.State` (D1) | `ocaml-compat::random` | ✔ 600k ops, 300 seeds incl. empty/negative/63-bit/multi-word, full-state fingerprint |
| `SetMap.Set` (D3) | `kappa-ds::set` | ✔ 600k ops incl. shape-dependent `random`. **Finding:** `random` is post-order, so the AVL shape matters |
| `Random_tree` (D2) | `kappa-ds::random_tree` | ✔ 600k ops incl. ∞/tiny/huge weights, lazy slot layout |
| `SetMap.Map` | `kappa-ds::map` | ✔ 200 cases × 2.5k ops on 4 slots, tree shape compared (pre-order key+height) incl. `split`/`update`/`diff`/`map2`/`merge`/`filter_one`. Separate test for the `union` quirk |
| `IntCollection` (D4) | `kappa-ds::int_collection` | ✔ 600k ops: swap-remove positions, `random`, reverse-order `fold` |
| `ValMap` (D5) | `kappa-ds::val_map` | ✔ 600k ops, shape + per-node Int64 acc, incl. weights near 2^62 |
| `List_util.random` (D6) | `kappa-ds::list_util` | ✔ 50k picks incl. empty lists (`Invalid_argument`, RNG untouched) |
| `Nbr` + `Operator` (D11) | `kappa-ds::nbr`, `kappa-ds::operator` | ✔ 80k mixed I/I64/F ops at 63/64-bit edges, NaN/±inf/-0., incl. log/exp/sin/cos/tan/sqrt/pow bit-exact vs glibc; printers; `of_string` edge cases |
| 63-bit `int` (D11) | `ocaml-compat::int63` | ✔ via `Nbr` (wrap, `Division_by_zero`, `int_of_float` = cvttsd2si+tag) |
| printf (D9) | `ocaml-compat::printf` | ✔ ~120k conversions `%e %E %f %g %G` × 11 precisions + `string_of_float`; `yojson_float` (Yojson 2.1 `write_float`) |
| `int_of_string`/`float_of_string` | `ocaml-compat::parse` | ✔ via `Nbr.of_string` incl. `0x/0o/0b/0u`, `_`, 63-bit bounds, OCaml hex-float parser |
| `Hashtbl` int keys (D7) | `ocaml-compat::hashtbl` | ✔ 300k ops: `caml_hash` of tagged ints, bucket layout, resize/reset, `fold` order. Audit: the only order-sensitive Tier-A use is `changed_connectivity` → `ValMap` (generic_rule_interpreter.ml:308); `Random_tree.mask`/`IntCollection.dict` are lookup-only; `Pp.hashtbl`/`Outputs` close are output-only |
| DynArray, rest of `Mods`/`Tools` | port on demand in Phase 2+ | (trivial containers; no random/ordering hazard found) |

Findings from Phase 1 (each one would otherwise have shown up as an
unexplained divergence in Phase 4):
- **`SetMap.Map.join` only rebalances the root**, so trees produced by
  `split`/`update`/`diff`/`map2` can have subtrees off by ≥3 in height. The
  port reproduces the shapes; `check_invariants(strict=false)` covers them.
- **`SetMap.Map.union` bug (upstream):** when the first map is shorter it
  re-inserts the first map's root key in place of the second's. Unused in
  Tier A; ported as-is.
- **`ValMap.create` height is `1 + min(hl, hr)`** (not max), so ValMap
  trees are far from AVL. Ported as-is.
- **`ValMap` weight drift (upstream bug, affects KaSim results):** the double
  rotations in `bal` give the demoted node `acc_l - acc_lrr`, which still
  contains the promoted node's weight. Minimal OCaml repro: inserting
  `8:10 40:10 46:100 22:100 13:1 9:1 30:100 50:10 26:100 37:10 16:1 42:10`
  leaves key 22 with weight 0 and key 40 with 110. Key 22 can then never be
  drawn by `ValMap.random` (used to sample rectangular instances of
  multi-CC rules in `generic_rule_interpreter.ml`). Totals stay correct until
  a key with a drifted weight is removed. Reproduced on purpose (bit-exact
  decision); the fix is a candidate for a later, explicitly non-bit-exact
  option and for an upstream report.
- **`Tools.pow64` upstream bug:** squares the accumulator while scanning
  exponent bits from the low end, so `Nbr.pow (I64 3) (I64 2) = I64 3`
  (I64 values arise from JSON/`-var` input). Reproduced on purpose.
- **OCaml 4.14 `nan` is `0x7FF0000000000001`**, not `0x7FF8...`: use
  `ocaml_compat::NAN` wherever OCaml writes `nan` (payloads are visible in
  traces and `bits_of_float`).
- **`float_of_string` accepts hex floats** (`0x8000000000000000` is the
  float 2^63 once `int_of_string` overflows), via OCaml's own hex parser
  (60-bit mantissa, sticky bit, `ldexp`), ported.
- **D11 in practice:** a test with values compounding past 2^62 diverged
  (OCaml 63-bit vs Rust i64 wrap-around). Simulation code that can overflow
  must use an explicit 63-bit wrapping int type.

### Phase 2: grammar front-end — done (2026-12-09)
Approach: instead of hand-writing parsers, the ocamlyacc **parse tables are
extracted** from the generated `kparser4.ml`/`kappaParser.ml`
(`dev/rust-gen/gen_tables.py`, rule list from `ocamlyacc -v`) and run by a
port of OCaml's table interpreter (`caml_parse_engine` + `Parsing.yyparse`,
`kappa-grammar::engine`). States, conflict resolutions, `error`-token
recovery and the positions behind `symbol_start_pos`/`rhs_*_pos` are thus
identical by construction; only semantic actions are hand-ported, keyed by
rule number. Lexers are ported rule-by-rule with ocamllex semantics (longest
match, earliest rule on ties, `eof` as a pseudo-character).

| Piece | Rust | Differential vs OCaml |
|---|---|---|
| `Lexing` positions | `kappa-grammar::lexbuf` | via lexers |
| `klexer4.mll` | `kappa-grammar::lexer4` | ✔ token kind/payload/start/end of all 516 `.ka` files + 2000 mutation-fuzz cases |
| parse engine + tables (syntax 4) | `engine`, `tables4` (generated) | ✔ 11.6M trace steps (shift/reduce/read/recover, `Parsing.set_trace`) on all 516 files with dummy actions |
| `kappaLexer.mll` (syntax 3) | `kappa-grammar::lexer3` | ✔ all 516 files + 2000 fuzz cases |
| parse engine + tables (syntax 3) | `engine`, `tables3` | ✔ 12.8M trace steps on all 516 files |
| `Loc`, Yojson writer/reader | `kappa-ds::{loc, json, json_read}` | via AST JSON |
| `Ast` types + `compil_to_json`/`of_json`, `Alg_expr`, `LKappa` link/guard, `Counters_info`, `Logical_formulae`, `Primitives` print_expr | `kappa-grammar::ast`, `kappa-terms::*`, `kappa-ds::logical_formulae` | ✔ Rust `of_json`∘`to_json` byte-identical on every OCaml parse (431 v4 + 109 v3) |
| `kparser4.mly` actions + `Klexer4.model` restarts + `Cst` | `parser4`, `driver`, `cst` | ✔ AST JSON or full error list identical on all 516 files |
| `kappaParser.mly` actions (closure-building) | `parser3` | ✔ AST JSON or error identical on all 516 files |
| multi-file `KaSim a.ka b.ka` | `driver::parse_files` | ✔ every KaSim invocation of the integration tests (incl. `compiler/` error cases) |

Findings:
- **KaSim hangs forever (upstream bug)** on `/* "" */` (an empty string inside a
  block comment in syntax 4): an ocamllex rule of `inline_comment` matches the
  empty string. Confirmed (`timeout` on KaSim). The Rust lexer reports
  `LexError::Diverges`; fuzz tests verify every such report against OCaml
  with a timeout.
- **KaSim crashes with an uncaught `Failure "int_of_string"`** on an integer
  literal ≥ 2^62 in syntax 4 (syntax 3 reports "is a incorrect integer").
  Reproduced as `LexError::Failure`.
- The syntax-4 parser keeps sentences in global refs; an escaped exception
  leaves them unflushed for the next parse in the same process (tests
  respawn the oracle after escaped exceptions).
- `site_internal: error` (syntax 4) locates its error with `rhs_pos 3` in a
  1-symbol rule: OCaml reads *above the parser stack top*, i.e. positions an
  earlier parse of the same process left in the global `Parsing.env`. The
  Rust engine keeps one persistent env per `parse_files` call (as a fresh
  KaSim process) and flags such reads; tests compare those against a fresh
  oracle process.
- OCaml's own `compil_of_json (compil_to_json c) = c` is false for 122 files:
  `Absent` agent locations are not serialized, and `StringMap` structural
  equality depends on tree shape (guard params in ascending order). Tests
  compare JSON text, which is complete for everything KaSim later reads.
- Error messages are byte strings (e.g. `Unknown character: \xC3` for the first
  byte of a UTF-8 character); stderr layout of errors goes through `Format`
  (break hints) and is checked in Phase 5.

### Phase 3: site graphs + terms + compiler — done (2026-12-09)
Oracle: `{"cmd":"compile","syntax":4|3,"files":[...],"sharing"?,"var_overwrite"?,"max_time"?,"max_events"?}`
runs KaSim's `Cli_init` compile path and dumps every stage, so mismatches are
localized to one stage:

| Stage (oracle key) | OCaml producer | Rust target |
|---|---|---|
| `ast_compiled` | `LKappa_compiler.compil_of_ast` (+ `Counters_compiler`) | `kappa-grammar::{lkappa_compiler, counters_compiler, compiled}` |
| `model`, `model_extra` (CC `recogn_nav`, single-agent deps) | `Eval.compile` → `Model.to_yojson` | `kappa-terms::{pattern, pattern_compiler, primitives, instantiation, model}`, `kappa-grammar::eval` |
| `init` | `Eval.compile` initial-state rules | same |
| `dump_cc` (`-dump-cc`) | `Pattern.Env.to_yojson` | `kappa-terms::pattern` |
| `model_interactive`, `model_batch` | `Model.overwrite_vars`, `Model.propagate_constant` | `kappa-terms::model` |
| `error` | `Malformed_Decl` / `Internal_Error` / syntax errors (message, location) | `kappa_ds::error` |
| `warnings` | `~warning` callback, rendered with `Format` at margin 10⁶ | same |

Order of work: (a) shared types + JSON (NamedDecls, Signature, Agent,
Counters_info, Contact_map, Raw_mixture, LKappa) gated by JSON round-trip of
the oracle's stages; (b) LKappa_compiler + Counters_compiler gated by
`ast_compiled`; (c) Pattern/Navigation/Pattern_compiler/Instantiation/
Primitives/Eval/Model gated by the remaining stages; (d) mutation fuzz of
`.ka` files through the whole compile path.
Gate: every stage byte-identical on all 516 corpus files (both syntaxes),
the `compiler/` error cases and the fuzz corpus.

| Piece | Rust | Differential vs OCaml |
|---|---|---|
| OCaml 4.14 `Format` engine (boxes, breaks, tabulations, max_boxes, format strings incl. `@<n>`) | `ocaml-compat::format` | ✔ 20k random op sequences / format strings (`format` oracle command) |
| NamedDecls, Signature, Agent, Counters_info, Contact_map, Raw_mixture, LKappa types + JSON | `kappa-ds::{named_decls,error}`, `kappa-sitegraph`, `kappa-terms::{contact_map,raw_mixture,lkappa}`, `kappa-grammar::compiled` | ✔ `ast_compiled` JSON round trip byte-identical (324 v4 / 85 v3); 952 Signature/NamedDecls lookups incl. exceptions |
| `LKappa_compiler`, `Counters_compiler` | `kappa-grammar::{lkappa_compiler,counters_compiler}` | ✔ `ast_compiled` / error / warnings identical: v4 361 ok + 164 errors, v3 85 + 22; 111 KaSim invocations; 47 `-var` overwrites; mutation fuzz (1500 cases by default; 300-case run: all identical) |
| Navigation, Pattern (PreEnv/Env/finalize, 3 sharing modes), Pattern_compiler | `kappa-sitegraph::navigation`, `kappa-terms::{pattern,pattern_compiler,matching,instantiation}`, `kappa-ds::renaming` | ✔ 406 `dump_cc` round trips; 1224 corpus construction cases (ids, events, env JSON, print, recogn_nav); 3000 fuzz cases |
| `Eval.compile`, `Primitives` (elementary rules, modifications, perturbations, JSON, `map_expr_*`), `Alg_expr` deps/`has_progress_dep`/`propagate_constant`, `Model` (`to_yojson`, `overwrite_vars`, `propagate_constant`), `Configuration.parse`; driver `pipeline::compile` | `kappa-grammar::{eval,configuration,pipeline}`, `kappa-terms::{primitives,alg_expr,model}` | ✔ every stage + error + warnings + logs byte-identical (`oracle_compile.rs`): corpus v4 323 ok + 1 Eval error + 192 earlier errors, v3 83 ok + 1 Eval error + 1 oracle-dump overflow + 431 earlier; 111 KaSim invocations (87 ok); options sample (sharing none 107 / max 108, max_time+max_events 108, var_overwrite 27 ok); 19 hand-written Eval/Model error/warning cases × 2; mutation fuzz 3000 cases through every stage (1000 by default) |

Findings:
- Baseline (syntax 4): 323 files compile, 192 fail in the compiler, 1 in
  `Eval`; three generated `counters_*/output/counter_perturbation.ka` files
  make OCaml overflow its stack (UB-11) or hit an internal error (UB-12).
- `Format.pp_close_tbox` only decrements the box depth when it is below
  `max_boxes` (reproduced); `@<n>` applies only to an immediately following
  literal or data string/char.
- UB-15 (`find_implicit_infos` shared port arrays), UB-16 (`$SPECIES_OF`
  name pieces reversed), UB-17 (`Env.of_yojson` recomputes different
  `recogn_nav`) found and reproduced. UB-11's stack overflow is reproduced as
  a deterministic `Exn "Stack overflow"` (negative length or chain > 100k).
- Max-sharing `finalize` takes OCaml > 20 min on the 3 generated files with
  > 2000 rules; the max-sharing construction test skips them.
- Evaluation order is observable through warnings (`[Emax]`/`[Tmax]`
  constant propagation): OCaml evaluates record fields and constructor
  arguments right to left (`Model.propagate_constant` does interventions,
  then rules, then observables; `map_expr_perturbation` repeat, effects,
  precondition; `IF` branches no then yes), but `match (a, b) with` binds
  left to right (`BIN_ALG_OP` operands).
- `Eval.compile_rules` accumulates with `List.append cr acc` and reverses:
  the elementary rules of an ambiguous rule come out in reverse order.
  `tokenify`, `compile_print_expr` and `compile_inits` are `fold_right`s
  (last element compiled first); inits use a fresh `PreEnv`.
- The oracle's own dump of `init` overflows OCaml's stack (non-tail-recursive
  `List.map` in `Instantiation.event_to_json`) on the 50k-agent initial
  mixture of `examples/large/big/big_1.ka` (syntax 3): not KaSim behaviour;
  the test compares the stages dumped before it.
- Perf fixes (no behaviour change): the lexers copied the rest of the input
  for every token (quadratic on 5 MB files); `complete_with_creation`
  prepended to `Vec`s (quadratic on big initial mixtures).
- ~~Known limitation (front-end): invalid UTF-8 in a name was replaced~~
  Resolved in Phase 5b: OCaml strings are held as Rust `String`s with one
  char per byte (`ocaml_compat::ostr`), so names keep their bytes and the
  fuzz runs every mutant.
- `Alg_expr_extra` is not needed by this path (not ported).
- Phase 3 gate met: all stages byte-identical on the corpus, invocations,
  options sample and fuzz.

### Phase 4: simulation engine — done (2026-12-09)
Split:
- **4a, runtime site graph**: `Edges` (+ `lockstep_hash`), the Edges-dependent
  `Navigation` functions, `Matching`, graph-dependent `Pattern` functions,
  `Roots`/`Instances`, `Counter`, `Expr_interpreter`, `Snapshot` types, and the
  D7 `Hashtbl` audit (`DETERMINISM.md`). Gate: op-sequence differential tests
  vs the oracle (Edges ops + hash after each op, embeddings of every CC of
  every compiling corpus model on random graphs, Roots/Counter/expressions).
- **4b, engine**: `Generic_rule_interpreter`, `State_interpreter`, initial
  state, and a minimal runner that writes `KAPPA_LOCKSTEP` traces. Gate:
  traces identical (`trace-diff`) to the OCaml reference traces of every
  Tier-A integration test (`lockstep_suite.sh`), then 10⁵ events × 5 seeds
  on every example model; `--check-invariants` clean.
- KaSim options used by the Tier-A tests (runner scope for 4b): `-seed`,
  `-l`/`-u event|time`, `-p`, `-mode batch`, `-var`, `-syntax`, `--compile`,
  `-o`, `-sharing`, `-i`, `--debug`, `-mixture` (initial state from a
  snapshot file: 2 tests), `-make-sim`/`-load-sim` (`simulation/marshal`).
- Deviation DV-1 (approved by user 2026-12-09, `DEVIATIONS.md`): `-make-sim` blobs are OCaml `Marshal` output. Rust will
  write/read its own blob format (same trajectory after `-load-sim`), so blobs
  are not interchangeable between the OCaml and Rust binaries.
- Reference traces: `lockstep_suite.sh` with KaSim, every 100 events: 57 tests,
  2.13M iterations (largest: `boolean_parameters/parallel_bond` 765k).
- **4a done (2026-12-09).**
  - Ported:
    - `kappa-sitegraph::{edges, user_graph (types + writer), snapshot (types, JSON, pure parts)}` and the Edges part of `navigation`.
    - `kappa-terms::matching` (reconstruct, roots_of, observables_from_*, elements_with_types) and `Transformation::concretize`. `Model::unary_patterns` was added.
    - `kappa-ds::{dyn_array}`, plus the `Set` operations `split`/`union`/`disjoint_union`/`partition`/`filter`.
    - The new crate `kappa-sim::{roots, instances, counter, expr_interpreter}`.
  - D7 audit: see `DETERMINISM.md`. The only order-sensitive table is `changed_connectivity`, which the exact `ocaml_compat::hashtbl` handles.
  - New upstream bugs:
    - UB-18: `Set.disjoint_union` ignores the split bool.
    - UB-19: `counter_value` loops on counter cycles.
  - Oracle commands: `sitegraph` (one interpreter for Edges/Matching/Instances/Expr ops, answering `[result|exn, lockstep_hash]` per op), `counter` and `intset2`.
  - Gate, in `rust/crates/kappa-sim/tests/`:
    - `oracle_edges`: 5000 sequences, 299,882 ops, valid and invalid, on 40 corpus signatures. The hash is compared after every op.
    - `oracle_matching`: 323 compiling corpus models × 3 graphs, 266,597 ops.
    - `oracle_counter_sets`: 2000 counter sequences (70,629 ops) and 3000 Set sequences (160,791 ops).
    - All are identical to OCaml.
  - Quirks reproduced:
    - A failed `Edges` mutation leaves the graph outdated, so every later op raises `Assert_failure` and the hash is `OUTDATED`.
    - Free-id list duplicates.
    - The dirty BFS cache after an exception.
    - `Renaming.apply` returns `x` on the identity when `x` is undefined.
- **4b done (2026-12-09).**
  - Ported, in `kappa-sim`:
    - `rule_interpreter`: `Generic_rule_interpreter` on one mutable `Graph`. KaSim never reuses an old state.
    - `state_interpreter`: `State_interpreter`, with every perturbation and the initial state.
    - `data`: the `Data` outputs, `print_snapshot` and `User_graph.print_cc`.
    - `lockstep`: the trace writer.
    - `invariants`: Rust only.
  - Ported in `kappa-grammar`: `init_of_ast`, the public `compile_inits` and `parse_sources_compil`, used by `-mixture` and `-load-sim`.
  - New crate `kasim` (binary `KaSim`): the Arg-style command line, `Cli_init`, seeding, the main loop, Kappa-format snapshots and `-dump-cc`, and the DV-1 source-package blob.
  - Gates:
    - All 57 Tier-A traces are identical to the OCaml reference (`lockstep_suite.sh`, every 100). The largest is `parallel_bond`, at 765k iterations.
    - Examples (`lockstep_examples.sh`, 10⁵ events × seeds 1–5): 457 pairs on 92 models, 38.8M trace lines, all identical, none diverging.
    - The 10 models where OCaml exceeds 900 s were skipped.
    - The 41 files OCaml rejects in both syntaxes were skipped. They are fragments of multi-file models.
    - `--check-invariants` is clean on all 57 Tier-A models. Two were too long to check every event over the full README run: `rafinements` (30k agents) and `initial_state`. Both were checked on their first 2·10⁴ events.
    - `cargo test -p kasim --test lockstep_tier_a` covers 22 tests at `EVERY=1`, with invariants.
  - Phase 5 stubs: plots, `$PRINT` to files, flux maps (`$DIN`), species files, `.dot`/`.json` snapshots, `inputs.ka`, traces/stories, the progress bar and `--print-efficiency`. Interactive mode is Phase 6.
- Phase 4 gate met (commit 7a6621028). Verified independently: 57/57 Tier-A
  traces identical (Rust suite run: 36 s), clippy clean, tests green.

### Phase 5: outputs + CLI — done (2026-12-10)
Split:
- **5a, outputs, CLI and messages** (`kasim`, `kappa-sim`, new `kappa-cli`
  if useful): plot/data files (`-o` csv/tsv/svg, `-p`, `$PLOT`), `$PRINT`
  to files, snapshots (`.ka`/`.dot`/`.json`), flux maps (`$DIN`, `$FLUX`),
  species files (`$SPECIES_OF`, incl. UB-16), `inputs.ka`, `-trace` JSON
  (must stay readable by OCaml KaStor), progress bar, `--print-efficiency`,
  `--help`, every remaining KaSim flag, exact stdout/stderr texts of
  warnings, errors and exit codes. Gate:
  1. every Tier-A integration test (`simulation`, `compiler`,
     `boolean_parameters`) run with the Rust KaSim (OCaml for the other
     tools) produces an `output/` (incl. `LOG`, `error.log`) byte-identical
     to the one OCaml produces now, after the Makefile's `sed` filter, and
     `make <test>/error` is empty wherever it is with OCaml;
  2. `cflows` and `trace_analysis`: Rust KaSim `-trace` + OCaml KaStor give
     identical outputs to the all-OCaml run;
  3. example models × seeds with plots, snapshots, flux maps and traces on:
     every produced file byte-identical;
  4. message fuzz: the Phase 3 compile-fuzz mutants run through both KaSim
     binaries give identical stdout, stderr and exit status.
- **5b, non-UTF-8 identifiers**: AST names keep their raw bytes as OCaml does,
  so the compile fuzz can stop skipping non-UTF-8 mutants. Gate: the fuzz
  rerun with those mutants included, all byte-identical.

#### 5a: outputs, CLI and messages — done (2026-12-09)
`kasim` now follows `core/main/KaSim.ml` and `core/cli` step by step:
`Arg`-exact option parsing and messages (`args.rs`), `Kappa_files` naming,
`-d` creation and `~N` collision rules (`kappa_files.rs`), `Outputs` (plot
csv/tsv/svg incl. `Pp_svg`, `$PRINT`, snapshots `.ka`/`.dot`/`.json` with
the seeded dot colours, flux maps dot/html/json, species, activities,
`inputs.ka`, buffered warnings), progress bar, `--print-efficiency`, the
`--compile`/`--debug` dumps and debug prints, KaStor launch, exception
handlers and exit codes (`lib.rs`). Persistent `std_formatter`/
`err_formatter` emulation: `ocaml_compat::stdio`. The trace (`-trace`, and
the temporary trace of stories) is written by `kappa_sim::trace` from the
concrete events of `update_edges` (`Instantiation.concretize_event`,
`path_tests`, tracked observables). The model printers (`Kappa_printer`,
`Model`, `LKappa`/`Raw_mixture` print, `Data.print_initial_inputs`,
`Rule_interpreter.print`) are in `kappa_terms::kappa_printer` and
`kappa_sim::model_print`, checked against a new `printers` oracle command
by `kappa-sim/tests/oracle_printers.rs` (corpus in both syntaxes, ¼ with
debug on, plus 1000 compile-fuzz mutants).

Gates (INTEGRATION.md describes the scripts):
1. `dev/oracle/integration_compare.sh`, Tier A: **57/57 tests identical**
   (every `output/` file incl. `LOG`/`error.log`, after the Makefile filter
   *and* raw with only uuids, KaSa's launch date and KaStor's dot
   generation time masked; exit statuses equal; no `.ref` that OCaml
   matches is missed by Rust).
2. Same script on `cflows` (37), `trace_analysis` (8), `kade` (27),
   `kasa_preprocessing` (30): **102/102 identical**; the stories are computed
   by OCaml KaStor from the Rust `-trace` files.
3. `dev/oracle/examples_compare.sh` (all `examples/**/*.ka`, seeds 1–3,
   20000 events, plot every 200 events, `-trace`, plus the models' own
   outputs): **297/297 runs identical** (stdout, stderr, status, every file);
   43 models (129 runs) skipped because OCaml itself fails on them alone
   (41: exit 2/3, mostly parts of multi-file models) or times out (2,
   `*_V20_NTactivationTGF_20`).
4. `kasim/tests/messages_fuzz.rs`: 516 corpus files + 2000 mutants
   (`-l 0`, half the mutants `-syntax 3`): **2511/2516 identical**
   stdout/stderr/exit status, 5 skipped (OCaml > 20 s), 0 differ.
5. `cargo clippy --release --all-targets` clean; `cargo test --release`
   green except `kappa-sim/tests/oracle_edges.rs` with the rebuilt oracle
   (see below); fast subset of gate 1: `kasim/tests/integration_tier_a.rs`
   (13 tests). Lockstep suite: 57/57 identical to the reference.

The test corpora (`tests/common/mod.rs` of kappa-grammar, kappa-terms,
kappa-sim) now skip `.claude/` (agent worktrees hold whole repository
copies, which doubled the corpus and changed the fuzz cases).

Resolved (2026-12-10): `oracle_edges` failed with the oracle rebuilt for
the new `printers` command. On a cyclic counter chain (UB-19), the native
oracle sometimes dies with SIGSEGV instead of raising `Stack_overflow`, and
the whole sequence is lost. The edges fuzz now keeps the `species`/`snapshot`
ops on which Rust raises `Stack overflow` out of the oracle sequences
(`common::UB19_SKIPPED`: 8 ops out of 301k). Rust's answer on them had
already been checked against the 79bb5f82d oracle.

New upstream bugs: UB-20 (tokens printed `||t||` in boolean expressions),
UB-21 (negative-activity error names the wrong rule), UB-22 (buffered
warnings show the counter at flush time).
Not done (Phase 6): interactive mode (`-mode interactive`, exits 2 with a
message), `Outputs.input_modifications`.

#### 5b: non-UTF-8 names — done (2026-12-10)
OCaml strings are bytes. The port now holds every OCaml string in a Rust
`String` with **one char per byte** (ISO 8859-1 decoding,
`ocaml_compat::ostr`): `chars().count()` is `String.length`, `String`
ordering is OCaml's bytewise `compare` (code point order = byte order), and
the program's own ASCII literals and `format!` mix freely with input names,
so no type in AST/compiler/model/outputs had to change. Bytes are converted
only at the boundaries: input with `ostr::of_bytes`/`of_os` (lexemes of
both lexers, argv, `TMPDIR`, the executable path, stdin answers, formatter
buffers turned back into strings, `strerror`), output through the
`ostr::OBytes` trait taken by `Formatter::print_string`/`print_text`/
`printf` (`Arg::s`), `stdio::print_out`/`print_err` and
`KappaError::malformed`/`internal` (a `str` is encoded, a `[u8]` is raw),
`ostr::into_bytes` for the JSON writers (snapshots, flux maps, trace), and
`ostr::path` for every file system path and the KaStor command line.
`Format` measures the encoded bytes, so line breaking counts bytes as OCaml
does (also for valid multi-byte UTF-8, which is now two chars). The JSON
reader stores `\uXXXX` escapes as their UTF-8 bytes (as Yojson). The
`-make-sim` package (DV-1) stores names as their bytes. The `$DIN` HTML
scripts are included as bytes (`include_bytes!`), since they contain
UTF-8 (`×`). The oracle protocol is unchanged: the Rust client reads
answer lines as bytes and decodes them with the same one-char-per-byte rule
(`call`/`call_raw`), so nothing has to be skipped.

Gates:
1. Skips removed: the compile fuzz (`oracle_compile`), `oracle_lkappa_compiler`,
   `oracle_printers`, `oracle_ast_json` and `messages_fuzz` run every mutant;
   the mutator now also inserts non-UTF-8 fragments
   (`BYTE_FRAGMENTS`: lone bytes 0x80/0xFF/0xC3/0xE9, labels, strings and
   comments holding them). Results: compile fuzz 1000/1000 compiling cases
   identical (35,135 mutants tried, 94 of the kept cases not UTF-8);
   lkappa fuzz 1500/1500 (119 not UTF-8); printers fuzz 1000/1000 (93 not
   UTF-8); lexer fuzz 2000+2000, parse fuzz identical; messages fuzz
   **2510/2516 identical, 6 skipped (OCaml > 20 s), 0 differ** (2000
   mutants, 226 not UTF-8). No skip for a non-UTF-8 reason is left.
2. `kasim/tests/non_utf8.rs` (INTEGRATION.md): 37 cases (a model using
   non-UTF-8 and multi-byte labels, variables, observables, `$PRINT`/
   `$PRINTF` texts and files, `$SNAPSHOT` `.ka`/`.dot`/`.json`, `$DIN`
   `.json`/`.html`/dot, `$SPECIES_OF`, `$STOP`, `-o` csv/svg/tsv, `-d`,
   `-trace` + KaStor stories, `-var`, `-mixture`, a non-UTF-8 model file
   name, `--debug`/`--compile`, missing files; 14 compile/lexer errors
   quoting such names × both syntaxes): stdout, stderr, exit status and
   every file (names and contents) identical, uuid/durations masked (and the
   `git describe` version in the usage message, which depends on the
   commit each binary was built at).
3. No regression: `cargo clippy --release --all-targets` clean, `cargo test
   --release` green; `integration_compare.sh` on the 7 kinds **159/159
   OK**; lockstep suite **57/57 OK** against the reference;
   `examples_compare.sh` **297/297 identical**, 129 skipped as in 5a (the
   full run was made under load: 6 runs that OCaml did not finish in time
   or that were killed were rerun alone and are identical).
New upstream bugs: none.

### Phase 6: remaining Tier-A features + hardening — done (2026-12-10 to 2026-12-13; 6a, 6b, 6c)
`kappy` talks to OCaml `KappaSwitchman`, which spawns the `KaSimAgent`
binary (`core/agents/KaSimAgent.ml`, `core/api/kasim_mpi.ml`,
`kappa_facade.ml`): a Rust `KaSimAgent` is what puts kappy on the Rust
simulator. Split:
- **6a, interactive + agent**: `KaSim -mode interactive` (and the pause /
  `$`-command loop of `core/main/KaSim.ml`), and a Rust `KaSimAgent`
  (same JSON protocol). Gate: scripted interactive sessions byte-identical;
  recorded request/response transcripts (incl. the ones `tests/kappy`
  produces) byte-identical between OCaml and Rust `KaSimAgent`;
  `tests/kappy` passes with the Rust agent.
- **6b, random-model differential fuzzing**: a generator of valid random
  Kappa models (agents, sites, states, counters, tokens, rates, `%mod`
  perturbations, observables, snapshots) run through both KaSim binaries
  over several seeds: lockstep traces and all outputs byte-identical. A
  nightly script; a long first run in place of "2 weeks of nightly fuzzing"
  (which stays a post-rewrite activity).
- **6c, performance** (after 6a/6b): profile and speed up the Rust engine
  with every gate still green. Gate: ≥ OCaml speed on `examples/large`
  and the slowest examples.

#### 6a: interactive mode + `KaSimAgent` — done (2026-12-10, finished 2026-12-11)
`KaSim -mode interactive`, the default mode (toplevel after Ctrl-C), the
`$RUN`/intervention/`$QUIT` toplevel, `Outputs.input_modifications` and
`Evaluator` (`get_pause_criteria`, `do_interactive_directives`) are ported
(`kasim::{lwt, evaluator}`, `lib.rs`); the Rust `KaSimAgent` is a second
binary of the `kasim` crate (`kasim::agent`: protocol, runtime, facade,
fakezip). Design, scheduling and what is timing-dependent in OCaml itself:
[AGENT.md](AGENT.md). User decisions of 2026-12-11, done:
- *state after an exception*: OCaml goes on with the graph record of
  before the failing step/intervention/pause criteria; Rust emulates it
  (`rule_interpreter::Journal`, `checkpoint`/`commit`/`rollback`, used by
  the agent and KaSim's toplevel only; AGENT.md "Errors inside a step").
  Cost: none in batch mode (big, sos, minikai, toy_Wnt within ±1% of
  45418a1cb), ~1.7% on a 300 000-event agent run (toy_Wnt, journal on vs
  off);
- *request decoding*: the Yojson/atdgen errors and the AST readers'
  exceptions (evaluation order, `Not_found` handlers, `Printexc` text) are
  OCaml's (AGENT.md "Request decoding");
- `--version` prints the Rust build's version (DV-2).

Gates (2026-12-11, PBS jobs):
1. `dev/oracle/interactive_compare.sh`: **124/124** scripted sessions
   byte-identical (stdout, stderr, status, files), incl. the `neg_*`
   models (a step, an intervention or the initial state fails, then
   interventions, runs, snapshots, EOF) and tokens4 dying on UB-21.
   OCaml's own stdout order between `Lwt_io` prompts and `Format` output
   is racy, so OCaml is rerun (≤ 25 times) until one run matches.
2. `dev/oracle/agent_compare.sh` (153 corpus models): direct **453/453**
   sequences identical (incl. tokens4: `$ADD` after the UB-21 failure);
   through `KappaSwitchman` **39/39**; `tests/kappy` with the Rust agent
   **OK**; malformed requests **540/540** (140 fixed + 400 byte-level
   mutants); AST mutants **4000/4000** (`astfuzz.py`; separate runs:
   3000 random, 4000 + 10 000 two-sibling mutants, and a 10 000 run cut
   by its 1 h walltime: no difference; one mutant, a counter with
   max (-2) < default (1), runs neither agent to an answer in 10 min).
3. No regression: clippy clean; `integration_compare.sh` **159/159**;
   lockstep **57/57**; `cargo test --release` green (48 test binaries,
   incl. `compile_matches_ocaml_with_options`). PBS note: compute nodes
   run with an unlimited stack, where the OCaml oracle recurses without
   end (15+ GB) on ignored dune outputs such as
   `tests/integration/compiler/*/output/counter_perturbation.ka` instead
   of raising `Stack overflow` (UB-19 territory): run the tests (and the
   compares) under `ulimit -s 8192`, as on the login node.

New upstream bugs: UB-24 (an intervention using a bond is refused as a
"new link type"), UB-25 (a plot offset past the end kills `KaSimAgent`),
UB-26 (a bad `%def` value kills `KaSimAgent`).

#### 6b: random-model differential fuzzing — done (2026-12-11)
`dev/fuzz/kafuzz.py` (generator, driver, delta-debugging minimiser,
`recheck`, `merge`) and `dev/fuzz/nightly.sh`; design, coverage, how to
run it on the PBS cluster and the regression cases: [FUZZ.md](FUZZ.md).
Every run compares exit status, stdout, stderr, every output file and the
lockstep trace of every loop iteration. Each KaSim runs in its own
session under `timeout -s KILL`, an address-space cap (16 GB) and an
8 MB stack; the driver kills the process groups on exit or on a signal,
so no KaSim outlives it. An OCaml run that stops making progress is
diagnosed (no descriptor left / allocating / UB-27); Rust must then hang
too.

Long run (2026-12-11, 4 PBS jobs × 46 workers, 3 h budget each, 10 954 s
wall): **109 985 models** (88 174 generated, 21 811 corpus mutants),
**232 327 runs identical**, 245.7 M events (257.3 M loop iterations);
3 097 runs skipped: 1 313 OCaml timeouts (30 s: models growing without
bound), 1 110 + 624 runs where OCaml *and* Rust hang (big initial states
/ single iterations > 10 s, and UB-27), 50 OCaml out of memory; corpus
mutants OCaml rejects are not run. Coverage (models): every `%mod`
effect (`$ADD` 21 851 … `$TRACK` 4 480, raw `$SNAPSHOT` 2 448), alarms
29 726, `repeat` 26 192, counters 31 298, tokens 24 502, unary rates
34 752, bidirectional rules 14 406, syntax 3 17 612, `-trace` 47 297 runs;
full table in FUZZ.md / `summary.txt`. 10 runs diverged; all are fixed
or explained, and the recheck on the final tree gives **10/10 identical** (the Rust out-of-memory runs with the 2x cap retry):
- case614726: a flux warning of a rule updated before another one's
  activity turns negative was lost when the error escaped
  (`state_interpreter::one_rule`; regression 09);
- case617325, case325184: a `$SPECIES_OF`/`$TRACK` added at every event
  copied the whole tracked list (and `store_obs` the whole map) at every
  event: quadratic, Rust timed out (`rule_interpreter`: the lists are
  deques read in place; regressions 10, 12);
- case322474: Rust printed a made-up `Assert_failure(edges.ml:375)`; all
  `assert` sites of edges, navigation, lKappa, renaming, pattern and
  pattern_compiler now give OCaml's text (regression 11; the failure
  itself is UB-30);
- case408453, case415458, case622737 (big_1 mutants): OCaml only slow
  (> 10 s before the first iteration); the driver now reruns OCaml with
  4x the time when Rust ends;
- case409077, case424034, case622300: Rust out of memory under the 16 GB
  cap where OCaml was not (case409077: OCaml 11.45 GB / 18.9 s, Rust
  16.43 GB / 41.2 s; case424034: 11.45 vs 16.43 GB, same speed); the
  outputs are identical with more memory. The driver reran Rust once
  with twice the cap (removed in 6c: Rust now needs 0.27 GB there).
The long-run shards ran without a stack limit (the driver's `--stack=8M`
came later): every case with an OCaml timeout or hang (2 245 cases, 5 017
runs) was rerun on the final tree under an 8 MB stack (`run
--case-list`, job 308518): **0 DIFF**, 1 958 runs identical, the rest
again OCaml timeouts or hangs on both sides (1 135 now diagnosed as
allocating, 454 UB-27, 1 UB-29); one run needed the Rust 2x memory retry.
Earlier runs (f1–f4 and the first long run): all 26 recorded diverging
runs are identical on the final tree (KaStor temp-name masking, the raw
snapshot fix of regression 06, UB-29's retry loop, ...).

Other fixes: `KaSim` holds OCaml's `Lwt_unix` eventfd (descriptor limits
hit at the same event); `open_out_fresh` retries forever as OCaml (it
gave up after 10^6 names). `oracle_edges` failed deterministically
(seq 435): a `species` that overflowed (UB-19) is kept out of the oracle
sequence but left Rust's cc cache marked; such a sequence now ends there.
The OCaml hangs of the f4 run: case1581 is UB-27 (Rust hangs identically,
regression 07); case1527 is a model growing without bound (a creation
rule at 1e6), not a bug; they outlived the killed driver because
`subprocess.run` children were orphaned (fixed as above). Note for batch
jobs: compute nodes have no stack limit, so `cargo test` needs
`ulimit -s 8192` (the OCaml oracles otherwise recurse for hours instead
of raising `Stack_overflow`).

Regression cases: `rust/tests/fuzz_regressions/01`–`12`, run by
`kasim/tests/fuzz_regressions.rs`. New upstream bugs: UB-27 (alarm past
the time limit loops forever), UB-28 (`$ADD` of `inf` never ends),
UB-29 (fresh file name searched forever), UB-30 (`assert false` in
`Edges.remove_internal` on a valid rule).

Gates (final tree, PBS jobs 308516/308517): clippy clean; `cargo test --release` **all 48 test binaries green** (oracle_edges also alone);
`integration_compare.sh` **159/159**; lockstep **57/57**.

#### 6c: performance — done (2026-12-11)
Benchmark: `dev/bench/bench.sh OUTDIR [REPS] [CASES]` (cases in
`dev/bench/cases.txt`: the four `examples/large` models, the slowest other
examples by OCaml time, and the three 6b out-of-memory fuzz cases copied to
`dev/bench/fuzz/`); every case runs with `-seed 1`, the binaries
interleaved and serial on one whole node; median wall time and peak RSS
(`/usr/bin/time`); outputs (`data.csv`, stdout, uuids masked) are checked
equal between the binaries (big's `data.csv` has a CPU-time column, so it
differs from run to run). Final run: PBS job 308570 (n072, 3 reps);
"Rust before" = HEAD ad58c5404.

| model | OCaml s | OCaml MB | Rust before s | before MB | Rust after s | after MB | after/OCaml time, mem |
|---|---|---|---|---|---|---|---|
| big (200k ev) | 6.60 | 759 | 9.93 | 869 | 3.72 | 407 | 0.56, 0.54 |
| ensemble (300k) | 40.31 | 165 | 16.70 | 78 | 11.19 | 65 | 0.28, 0.39 |
| minikai (1M) | 33.32 | 13 | 33.05 | 8 | 21.48 | 7 | 0.64, 0.55 |
| sos (1M) | 6.27 | 73 | 4.56 | 52 | 3.04 | 30 | 0.48, 0.41 |
| toy_Wnt (400k) | 16.13 | 86 | 15.05 | 88 | 9.24 | 11 | 0.57, 0.12 |
| n_phos_sites_10 (100k) | 18.97 | 170 | 19.75 | 281 | 5.98 | 153 | 0.32, 0.90 |
| n_phos_sites_with_counter_10 (200k) | 14.13 | 19 | 12.27 | 14 | 7.99 | 9 | 0.57, 0.48 |
| egfr_net (40k) | 13.37 | 707 | 10.26 | 732 | 5.92 | 464 | 0.44, 0.66 |
| egfr_net_red (40k) | 12.74 | 780 | 9.79 | 928 | 5.76 | 571 | 0.45, 0.73 |
| Repressilator (40k) | 12.44 | 842 | 11.50 | 1039 | 6.79 | 689 | 0.55, 0.82 |
| fceri_fyn_trimer (200k) | 8.85 | 32 | 6.64 | 17 | 4.59 | 14 | 0.52, 0.45 |
| NTactivationTGF_21 (200k) | 12.30 | 54 | 8.27 | 32 | 6.28 | 27 | 0.51, 0.50 |
| fuzz case409077 | 19.14 | 11182 | 42.35 | 16049 | 0.22 | 264 | 0.01, 0.02 |
| fuzz case424034 | 27.68 | 11182 | 28.49 | 16049 | 0.22 | 264 | 0.01, 0.02 |
| fuzz case622300 | 23.49 | 13504 | 51.63 | 19403 | 0.31 | 264 | 0.01, 0.02 |

Rust is now faster than OCaml and uses less peak memory on every case.
Changes (none changes an RNG draw, an event, a float or a byte of output):
- **Rule instances** (`rule_interpreter::Injections`): `all_injections`
  no longer materialises every combination as a full `Matching`; it keeps,
  per connected component, the roots (in `IntCollection` order) with their
  renamings memoised, and the list of valid combinations as indices
  (`u32` per CC), in OCaml's list order. A matching is rebuilt only for the
  instance actually picked/applied (`random` = `Random.int len` then the
  `nth`, as `List_util.random`); the unary filters and `store_obs` read
  them in order. The last level only tests disjointness
  (`set::disjoint_union_is_some`, singleton fast path). Effect: the fuzz
  cases 16-19 GB / 28-52 s -> 0.26 GB / 0.3 s (0.18 GB before the
  allocator change below).
- **Quadratic list building** (OCaml `x :: l` ported as `insert(0, ..)` /
  copy-and-prepend): the parser3/parser4 item/agent lists and
  `Parser3::apply`'s 11 accumulators are built reversed then flipped;
  `lkappa_compiler`'s `extra_vars`/`cleaned_rules` likewise;
  `pattern::finalize` no longer clones `Point`s in `insert_navigation`
  and `saturate` walks slices instead of `remove(0)`+clone. big: parse
  went from ~47% of the run (memcpy) to a few %; n_phos_sites_10
  19.7 s -> 7.6 s.
- **Allocator**: mimalloc (v2) as global allocator of `KaSim`/
  `KaSimAgent` (`kasim::malloc`), configured from an ELF constructor to
  commit on demand and return freed memory at once (its defaults cost
  5-20 MB extra RSS on small models): ~15-30% faster everywhere.
- **Hashing**: FxHash (`kappa_ds::fxhash`) for the `IntCollection` index
  and the `RandomTree` mask tables — lookups only, never iterated, so no
  order can leak.
- `unary_rule_update`: the `changed_connectivity` table is folded once
  per update instead of once per rule (egfr: 14% of the time).
- **Memory layout**: persistent `Set`/`Map`/`ValMap` nodes use a
  non-weak `SRc` (`kappa_ds::src_rc`) and pack height+size into one word
  (16 B less per node); `Edges` tables are compact (`Slot {ag, ty: u32,
  site: u32}` 16 B instead of 32, `u32` states/sorts, boxed slices, the
  free-id deque taken in place instead of cloned); the compiler moves
  the AST instead of cloning it (`compil_of_ast` takes it by value,
  `translate_clte_into_cgte` moves the init mixtures and rules).
  Repressilator 1039 -> 689 MB, egfr_net_red 928 -> 571, big 869 -> 407,
  n_phos_sites_10 281 -> 153.
- **Release profile**: `lto = "fat"`, `codegen-units = 1` (`debug = 1`
  kept): 9-21% faster (job 308562, same sources with and without).
The fuzz driver's "Rust rerun with 2x the memory cap" is removed (FUZZ.md);
OCaml's 4x-time rerun stays. `dev/hpc/qrun.sh` gained `-H HOST` (pin a
node, e.g. to keep benchmarks on one machine or avoid a broken one).

Gates (final tree, i.e. with the case-13 fix below):
- PBS job 308590: `integration_compare.sh` **159/159**; lockstep
  **57/57**; `interactive_compare.sh` **124/124**; `agent_compare.sh`:
  direct **453/453**, switchman **39/39**, `tests/kappy` OK, malformed
  **540/540**, AST mutants **4000/4000**; clippy (`--release
  --all-targets`) **0 warnings**. `cargo test --release`: all 48 test
  binaries green (job 308601; 308590's run had case 13's `cmd.json` with
  a wrong `timeout` field). The same gates were green before the fix
  (job 308568).
- the three fuzz cases: all outputs identical to OCaml (uuid masked;
  job 308563).
- PBS job 308591: `lockstep_examples.sh` (100 000 events, seeds 1–5)
  **460/460 identical**, 0 diverging (250 skipped: OCaml fails or times
  out); `examples_compare.sh` (20 000 events, seeds 1–3) **298
  identical**, 123 skipped, 5 "differ": runs of the two
  `*_V20_NTactivationTGF_20` models, which used to be skipped (OCaml
  timeout) and now finish. Only KaStor's progress text on stdout differs
  (every output file, incl. the stories, is identical): KaStor groups
  the observables per iteration by CPU time (`utilities_expert.ml`, not
  `-time-independent`), so OCaml against OCaml differs the same way
  (job 308584: 6/6 runs differ, stdout only). Not a Rust divergence.
  Coordinator decision (user, 2026-12-13): `examples_compare.sh` now drops
  KaStor's progress bar and `\t- ...` progress lines from stdout before
  comparing; with it the two models are 6/6 identical (job 310058).
- Coordinator rerun (2026-12-13): gates job 308611 all green (cargo test,
  integration 159/159, lockstep 57/57, interactive 124/124, agent
  453/453 + switchman 39/39 + kappy + malformed 540/540 + AST 4000/4000);
  benchmark job 310055 (n062) reproduces the table above within 2%.
- Fuzz, first run on the 6c binary (4 PBS jobs × 48 cores, 3 900 s
  budget each, jobs 308571–308574): **50 670 models** (40 468 generated,
  10 202 corpus mutants), **106 733 runs identical**, 109.9 M events,
  1 379 runs skipped, **1 DIFF**: case900755178, a divergence that
  HEAD ad58c5404 has too (not from 6c): with no descriptor left, the
  `Sys_error` of `Outputs.close` inside KaSim's last exception handler
  escapes it in OCaml (`Fatal error: exception Sys_error(...)`, exit 2,
  rest of the handler skipped); Rust printed it as handled (exit 3).
  Fixed (`kasim::Ctx::close`); regression case 13; the recheck is
  identical (job 308598).
- Fuzz on the final tree (4 PBS jobs × 48 cores, 3 700 s budget each,
  jobs 308597, 308593–308595, cases from 901 000 000): **46 736 models**
  (37 439 generated, 9 297 corpus mutants), **98 516 runs identical,
  0 DIFF**, 107.1 M events, 1 317 runs skipped (OCaml timeouts / hangs /
  out of memory, as in 6b); 5 runs compared after OCaml's 4x-time
  rerun; no Rust memory retry exists any more.

### Phases 7–10: the remaining tools (user decision 2026-12-14: port them, before fixing upstream bugs) — done (2026-12-14 to 2026-12-21)
Same rules as Tier A: byte-exact against the OCaml binaries, upstream bugs
reproduced and logged, every earlier gate stays green, heavy runs via PBS
(`dev/hpc/qrun.sh`), the coordinator commits. Order follows the library
dependencies (`core/*/dune`): KaStor needs only the shared
`kappa_kasa_kastor_toolset` (`core/KaSa_rep/more_datastructures`, ~2.8k);
KaDE needs KaSa's `export`/`type_interface`; the agents need all three.

- **Phase 7, KaStor** (`core/cflow` ~17.8k, `core/agents/KaStor.ml`, the
  shared toolset): new crates (e.g. `kappa-toolset`, `kappa-cflow`) and a
  Rust `KaStor` binary; Rust `KaSim` launches the Rust `KaStor`.
  Gates: oracle dumps + module differential tests for the toolset and
  cflow data structures; `cflows` and `trace_analysis` integration
  identical (Rust KaSim + Rust KaStor, and OCaml KaSim traces + Rust
  KaStor); stories of the example models identical (`examples_compare.sh`
  with traces); a story fuzz run (random models from `kafuzz.py` with
  `$TRACK`, every compression level). KaStor's CPU-time-dependent
  grouping (`utilities_expert.ml`) is ported as is; byte-exact gates use
  `--time-independent` where OCaml's own output varies.
- **Phase 8, KaSa** (`core/KaSa_rep` ~62k, `classical_graphs`,
  `parameters`, `logging`, `profiling`, `error_handlers`): split into
  sub-phases at the start (frontend/preprocessing, influence map and
  flow, reachability with its abstract domains, export/sanity tests).
  Gates: `kasa_preprocessing`, `kasa_filenames`, `influence_map`,
  `reachability_analysis`, `scc`, `cycle_detection`, `CMSB_paper`
  integration identical; KaSa on every example model and on random
  models identical.
- **Phase 9, KaDE** (`core/odes` ~8.2k, `core/symmetries` ~5.3k): gates
  `kade` and `symmetries` integration identical; KaDE on the example
  models and random models, every output backend, identical.
- **Phase 10, agents** (`KaMoHa`, `KaSaAgent`, `KappaSwitchman`, story
  requests): `kappy` on an all-Rust stack; `agent_compare.sh` switchman
  path and `tests/kappy` identical. The JS/GUI front end stays as it is.

#### Phase 7: KaStor — done (2026-12-14 to 2026-12-15)
Ported: `core/cflow` (all of it: blackboards and their generation, the
propagation heuristics and the branch-and-cut solver, pseudo-inverse
removal, `po_cut`, causal grids and enriched grids, the transitive closure,
the story table (`Dag`, canonical forms, bucket and list tables),
`Utilities` / `Utilities_expert` / `Compression_main` with the CPU-time
dependent grouping, the JSON/dot/html story printers, `Kastor_mpi`),
`core/agents/KaStor.ml` with its `Arg.parse`, the KaStor half of
`Agent_args` and the stdin agent mode, `Trace` / `Model.of_yojson`, and the
parts of `kappa_kasa_kastor_toolset` KaStor uses (`Remanent_parameters`,
`Exception(_without_parameter)`, `Loggers` with the HTML/DOT/JSON graph
loggers, `StoryProfiling`, `Int_storage`, `SetMap`, `Quick_key_list`, ...).
New crates: `kappa-logging` (2.4k), `kappa-params` (2.9k), `kappa-trace`
(2.5k), `kappa-toolset` (4.7k), `kappa-cflow` (15.4k), `kastor` (0.6k,
the `KaStor` binary); tests 8.2k. Oracles: `dev/oracle/oracle_{infra,
toolset,trace,blackboard,causal,cflow1,heuristics,kastor}.ml` (module
dumps driven by the Rust tests). The Rust `KaSim` starts the `KaStor` of
its own directory, so `rust/target/release` is an all-Rust pair.
Upstream bugs: UB-31 to UB-79 (reproduced, logged in UPSTREAM_BUGS.md).

Edits outside the new crates: `kappa-sim::lockstep` (the `Sys_error` text
of an unopenable `$KAPPA_LOCKSTEP` was Rust's `io::Error` text; now
`Sys_error("<path>: <strerror>")` as OCaml, for KaSim too; KaStor calls the
same `init`, since the OCaml KaStor links `Lockstep` and writes its
`{"start":[...]}` header); `kappa-ds` `Map/Set::add_owned` and
`SRc::try_unwrap` (in-place persistent adds when the path is unshared,
same result and shape as `add`); `kappa-terms`/`kappa-sitegraph` JSON
readers for traces; `ocaml-compat` (`Format` flush marks, buffered stdio);
`kafuzz.py` story mode; `examples_compare.sh` / `integration_compare.sh`
(KaStor progress masking, `RUST_TOOLS=KaStor` mixed mode).

Faithfulness notes: the CPU-time-dependent grouping of observables per
round (`utilities_expert.ml`) is ported as is, so without
`--time-independent` KaStor's progress output varies between two OCaml
runs too (masked by the comparison scripts). Not reproduced: the
backtrace that OCaml's `--backtrace` appends to a `Fatal error` (OCaml
source locations); `--gluttony` (a GC setting) has no observable effect.
`Int_storage`'s shrinking `expand_and_copy` and `Array.make`'s
`Invalid_argument` for huge sizes are emulated (not reachable from
KaStor).

Performance (all outputs identical): the closures of
`Graph_closure.closure_bottom_up` are shared-tail lists merged with
`List_util.merge_uniq`'s sharing (`o == t1`), as in OCaml; with one vector
per observable they took 3-4x OCaml's memory on long traces
(link_passing_strong3, 3 000 events: 12.5 GB vs 3.6 GB; now 3.6 GB).
`Trace.step` payloads are `Rc`-shared (stories no longer deep-copy their
steps), `Dag` canonical-form keys are `Rc`, and the causal `cut` /
`parse_attribute` / transitive reduction build their maps with
`add_owned`.

Gates (final tree):
- `gates.sh` job 311812 (after the last fix; 311698 on the tree before
  it, also green): release build, clippy 0 warnings, `cargo test
  --release` 75 test binaries / 167 tests passed, 0 failed; integration
  159/159 on 7 kinds (simulation, compiler, boolean_parameters, cflows,
  trace_analysis, kade, kasa_preprocessing) with the Rust KaStor; mixed
  mode (`RUST_TOOLS=KaStor`, OCaml KaSim + Rust KaStor) on cflows and
  trace_analysis 45/45; lockstep 57/57 vs the stored OCaml traces;
  interactive 124/124; agents 453/453, switchman 39/39, `tests/kappy`,
  malformed 540/540, AST mutants 2 000/2 000 × 2.
- `examples_compare.sh` with the Rust KaSim + KaStor (job 311813, 311699
  before the KaSim fix): 303 identical, 0 differ, 123 skipped (OCaml
  fails or times out); the 10 example models with `$TRACK` /
  `displayCompression` × 3 seeds: 30 identical (5 skipped: OCaml exit 2).
- KaStor differential sweep (`rust/crates/kastor/tests/compare_ocaml.rs`,
  `traces_match`): every trace of
  `/data/fengs/kappa-hpc/runs/7/kastor/lists/all.txt` (899 traces from
  the integration models, the cflow/heuristics/causal sweeps, the
  examples and random models, lengths up to 4 000 events) × the
  compression levels and output formats, stdout/stderr/exit/every output
  file compared (timings masked): final run jobs 311702-311713 (192 shards, 900 s
  OCaml timeout): 7 843 runs, 0 failures (an earlier full run on the
  binary before the performance changes, jobs 311345/311346: 7 841 runs,
  0 failures).
  A run that OCaml does not finish within 900 s is recorded in
  `timeouts.txt` ("TIMEOUT (both)" or "TIMEOUT (OCaml only)"; a Rust-only
  timeout is a failure) and the later cases of that trace whose levels
  include the timed-out ones are skipped. The OCaml-only timeouts were
  rerun with 4 h (jobs 311814, 311874): all 19 (both full sweeps)
  identical (OCaml 811-1 634 s, Rust 456-829 s). Excluded (both sides
  time out at 900 s: 63 runs; 248 later cases of those traces skipped): strong/weak compression of `nasty`,
  the canonical form of `link_swapping_strong3` (exponential in
  `Dag.canonicalize`), strong compression of `side-effects5` and the
  4 000-event `link_passing`/`link_swapping` traces. 12 more slow runs
  (all three levels on side-effects5 and the 4 000-event link_passing
  traces, which OCaml did not finish within 1 800 s in the first sweeps)
  were run to completion (OCaml 2 228-2 770 s, Rust 1 059-1 273 s, job
  311686): identical. The 20 000/60 000-event `cflows_json` traces
  (1 GB / 3.8 GB) time out after 5 400 s on both sides (job 311354; not
  compared). The OCaml oracle's `Stack_overflow` on the 3 000-event
  `cflows_json` traces was the oracle's own recursion: the OCaml KaStor
  under `ulimit -s 8192` does not overflow on them (job 311157, identical).
- Story fuzz (FUZZ.md, "Story mode"): run A 4 × 3 700 s (jobs
  311694-311697), 44 448 models, 93 066 runs identical (946 204 story
  files), 3 diverging runs: a KaSim bug (`--compile` + `$DIN` rule names,
  fixed, regression 14) and OCaml's own time-dependent stories without
  `--time-independent` (comparison changed); run B on the final binaries
  4 × 2 400 s (jobs 311808-311811): 12 561 models, 26 179 identical,
  2 diverging runs = one case where OCaml hangs and Rust runs out of
  memory at the 16 GB cap (classified as a skip). 0 open divergences.
- Module oracles: kappa-ds/-params/-toolset/-trace/-cflow/kastor tests
  (job 311670) and the earlier sweeps of the blackboard (311052, 6 104
  runs), causal (311063), cflow1 (310263/311051/311054, 369 traces) and
  heuristics (311088/311093) modules: 0 failures.

Performance (one node, serial, job 311700; outputs identical; "lp3" =
link_passing_strong3, three levels unless noted):

| trace | OCaml s | OCaml MB | Rust s | Rust MB |
|---|---|---|---|---|
| cflows_json 3 000 ev | 247.5 | 2 087 | 219.1 | 1 597 |
| cflows_json 4 000 ev | 450.7 | 4 198 | 379.4 | 2 938 |
| bonds_in_creation 4 000 ev | 3.10 | 263 | 2.23 | 79 |
| abc-cflow 100 000 ev (none, weak) | 212.7 | 8 488 | 169.4 | 6 480 |
| lp3 3 000 ev (dot) | 949.3 | 3 484 | 498.5 | 3 524 |
| lp3 1 000 ev | 35.4 | 413 | 22.9 | 404 |
| side-effects5 1 000 ev (job 311686, 12 in parallel) | 2 717 | 2 390 | 1 124 | 1 794 |
| link_passing_strong2 4 000 ev (job 311686) | 2 246 | 5 290 | 1 114 | 5 093 |
| lp3 4 000 ev (job 311686) | 2 617 | 6 162 | 1 172 | 6 163 |

Rust is faster on every trace (1.1x-2.4x) and uses less memory except on
the long link_passing traces: +1% on lp3 3 000, equal on lp3 4 000, and
+9% to +21% with `--strong` alone on link_passing_strong1 4 000 (1.70 GB
vs 1.40-1.56 GB, job 311814).

#### Phase 8: KaSa — done (2026-12-16 to 2026-12-19; 8a, 8b, 8c, 8d)
Sub-phases, in the dependency order of `core/KaSa_rep/*/dune` (each keeps
every earlier gate green). Every KaSa integration kind runs the default
analyses, and the defaults include the influence map (Direct = Medium,
needs `influence_map` + quarks) and the reachability analysis (needs
`mvbdu`, `numerical_domains`, `reachability`, `backend`): the integration
kinds can only be identical once 8c is in. Until then the Rust `KaSa`
refuses what it does not have (see 8a) and `integration_compare.sh` keeps
the OCaml `KaSa` for the KaSa kinds.

- **8a, frontend** (`frontend/` ckappa_sig, cckappa_sig, prepreprocess,
  list_tokens, handler (without its mvbdu / quark printers), preprocess,
  print_ckappa / print_cckappa / print_handler; `Superarg` and
  `Get_option` (command line, `-h` / `--help` / verbose help, option
  errors, `--version`); the KaSa half of `Remanent_parameters` (symbol
  tables, version, launch date/host); `Remanent_state` as far as the
  frontend fills it; `Export` init / compilation / raw contact map at Low
  accuracy (DOT and GEPHI); `--debugging-mode` dumps; `Exception.print`;
  `output/profiling.html`; the `KaSa` binary). Analyses that are not
  ported yet (influence map, reachability, high-accuracy contact map,
  potential cycles, local traces, symmetries, flow, polymers, ...) make
  the Rust `KaSa` stop with `KaSa (Rust): <analysis> is not ported yet`
  on stderr, exit 3, never a different output.
  Gates: oracle dumps of each stage (refined ckappa compil, handler,
  c_compil, contact map, error list) identical for every
  `tests/integration` model, `examples/**/*.ka` and kafuzz random models;
  the `KaSa` binary identical to OCaml (stdout, stderr, exit code, every
  output file) on the commands of every KaSa integration test with
  `--no-compute-influence-map --no-compute-reachability-analysis`, on the
  example models and on several thousand kafuzz models (contact map,
  `--debugging-mode`, both syntaxes), and on a CLI case list (help,
  option errors, `--version`, `--reset-all`, missing files); clippy 0
  warnings, `cargo test --release`, the Phase 7 gates.
- **8b, influence map and flow** (`frontend/quark_type`,
  `frontend/influence_labels`, `influence_map/` (quarks, Low / Medium
  accuracy, local / bidirectional views, DOT / HTML / DIM output; not
  `filter_influence_high`, which needs the reachability analysis: 8c),
  `flow/` (site dependencies, the ODE flow of information), and, refined
  at the start of 8b from the real dependencies,
  `reachability_analysis/stochastic_classes.ml` (the CTMC flow of
  information: it needs only the frontend and `Site_union_find`, not the
  abstract domains), the `Handler` printers they use, the `Export` glue
  (`get_quark_map`, raw / intermediary influence maps, `get_ode_flow`,
  `get_ctmc_flow`, the `--backdoor-dump-nbr-influences` count) and
  `Remanent_parameters.open_influence_map_file`; `classical_graphs` was
  ported in Phase 7 (`kappa-logging` graph loggers, Matrix included).
  Gates: oracle dumps of quarks and influence maps
  (`oracle_kasa_influence.ml`); binary identical with
  `--no-compute-reachability-analysis` on the integration commands,
  examples and fuzz models (contact map + influence map, every format,
  both flows).
- **8c, reachability** (`mvbdu`, `numerical_domains`, `reachability/`
  with every domain, `backend`, `kasa site_graphs`, `remanent_state` in
  full, High accuracy contact / influence maps, potential cycles and SCC,
  local traces, polymers). Gates: `kasa_preprocessing`, `kasa_filenames`,
  `influence_map`, `reachability_analysis`, `scc`, `cycle_detection`,
  `CMSB_paper` integration identical with the Rust `KaSa`; examples and
  random models identical with the default analyses.
  **8c split** (written at the start of 8c, 2026-12-17), in the order of
  the dune libraries; new crates keep concurrent work apart:
  `kappa-mvbdu` (leaf, used by the frontend's `Ckappa_sig.Views_bdu`),
  `kappa-numerical` (on `kappa-kasa`), `kappa-reachability` (on all of
  them); `site_graphs`, `backend`, `remanent_state` and
  `polymer_detection` go into `kappa-kasa`, the Export glue into `kasa`.
  - **8c1, abstract domains:** `abstract_domains/mvbdu` (list_core /
    list_algebra, mvbdu_core / mvbdu_algebra, memo_sig, boolean_mvbdu,
    mvbdu_wrapper with its `Make` / `Internalize` / `Optimize` instances)
    and `abstract_domains/numerical_domains` (fraction, integer,
    intervalles, intertab, tools_aff, matrices, mat_inter, octo, occu1,
    non_rel, working_list_imperative, counters_domain_type). Gates: module
    oracles `oracle_kasa_mvbdu.ml` and `oracle_kasa_numerical.ml` (random
    operation sequences: results, printouts, memo / handler state)
    identical on several thousand random sequences.
  - **8c2, reachability:** `site_graphs`, `backend/ckappa_site_graph`,
    `remanent_state` in full; `reachability_analysis/`: analyzer_headers,
    communication, usual_domains, common_map, common_static,
    covering_classes_type / main, bdu_static_views, bdu_dynamic_views,
    the domains (agents, rules, side effects, static and dynamic contact
    map, views, sites across bonds, parallel bonds, counters with every
    numerical domain), product, composite_domain, analyzer,
    domain_selection, translation_in_natural_language, agent_trace (local
    traces); the Export glue for the reachability results (constraints
    lists, dead rules / agents, separating transitions, trace-mode
    `output_constraints_list`, the reachability backdoors). Gates: stage
    oracle `oracle_kasa_reachability.ml` (static information of each
    domain and the result of every domain combination: views, double
    bonds, sites across bonds on / off, static / dynamic contact map,
    counters mi / octagons / non-relational / abstract multisets, every
    verbosity) identical on the integration, example and kafuzz models;
    `kasa_compare.py` with the reachability analysis on.
  - **8c3, High accuracy and graphs:** the intermediary (High) contact map
    from the reachability results, `filter_influence_high` and the High
    influence map, `polymer_detection/contact_map_scc`, potential cycles
    and SCC (`get_scc_decomposition`), the SCC backdoors. Gates: the
    whole 8c gate list (KaSa integration kinds identical with the Rust
    KaSa, `kasa_compare.py` with no analysis off, UNPORTED = symmetries
    only), performance.
  Work split over forks (UB ids reserved per fork, renumbered without
  gaps at the end): M (mvbdu, covering classes, bdu views; final ids
  UB-111..116), N (numerical domains, counters domain; UB-117..119), T
  (site_graphs, ckappa_site_graph, translation_in_natural_language,
  agent_trace, sites across bonds; UB-120..124), E (remanent_state,
  engine, the small domains, Export / KaSa glue, test harness, 8c3;
  UB-125..129), V (views domain, parallel bonds; UB-130..134).
- **8d, the rest** (`--compute-symmetries` (needs `core/symmetries`,
  shared with Phase 9), JSON exports / `KaSa_json`, `type_interface`,
  `counting`, `sanity_test` (dune test), `kasa_mpi`, `export` in full).
  Gates: `symmetries` integration KaSa part identical; a KaSa random-model
  fuzz mode in `kafuzz.py` (random option sets) with 0 open divergences.

#### Phase 8a: KaSa frontend — done (2026-12-16)
User decisions 2026-12-16: the parser memory gap on big models (kappa-grammar AST layout from Phase 1, shared with KaSim/KaStor; big_1 586 vs 420 MB, n_phos_sites_10 117 vs 67 MB, time at parity) is deferred to a shared-AST redesign after Phase 8, with every gate rerun; DV-2 covers the version string of every ported tool. Coordinator rerun of gates.sh: job 313457, all green.

- **Ported:** new crates `kappa-kasa` (frontend: ckappa_sig,
  cckappa_sig, prepreprocess, list_tokens, handler without the mvbdu /
  quark parts, preprocess, print_ckappa / print_cckappa / print_handler;
  `remanent_state`, `public_data`) and `kasa` (the `KaSa` binary:
  `superarg`, `get_option`, `export` init / compilation / Low contact map
  in DOT and GEPHI, `fe`, profiling.html); about 11.4k lines of Rust,
  0.5k of it tests. `kappa-params` gained the KaSa half of
  `Remanent_parameters` (symbol tables, version, launch date and host,
  headers, accuracy getters) and the safe-mode `Exception` semantics
  (`--no-unsafe-mode` raises `Uncaught_exception` by unwinding and
  prints OCaml's `Fatal error: exception ...`, exit 2).
- **Refusal rule:** influence map, reachability (also implied by
  `--compute-local-traces` / separating transitions), High contact map,
  cycles, symmetries, flow, polymers, ... print `KaSa (Rust): <what> is
  not ported yet` on stderr and exit 3; `output/profiling.html` exists,
  as in OCaml at that point. `integration_compare.sh` takes `KaSa` in
  `RUST_TOOLS`, but only the kinds in `KASA_KINDS` (default none) use it;
  `lockstep_suite.sh` keeps the OCaml `KaSa` unless `LOCKSTEP_RUST_KASA=1`.
- **Oracles and tests:** `dev/oracle/oracle_kasa_f1.ml`,
  `oracle_kasa_f2.ml`, `oracle_kasa_frontend.ml` (stage dumps),
  `kasa_frontend_oracle.sh`, `kasa_compare.py` (whole binary: stdout,
  stderr, exit code, every output file), `kasa_cli_compare.sh` +
  `kasa_cli_cases.txt` (78 CLI cases).
- **Gates (job 313269, batch, 48 cores; earlier runs 313150, 313245):**
  release build; clippy 0 warnings; `cargo test --release` green;
  integration 159/159 (also with `KaSa` in `RUST_TOOLS`); KaSa CLI 78/78;
  frontend oracle corpus 1512 runs + 12000 fuzz runs, 0 failures;
  `kasa_compare` 6763 cases (integration 125 SAME + 32 UNPORTED,
  examples 568, CLI 38, kafuzz 6000), 0 DIFF; mixed 45/45; lockstep 57/57;
  interactive 124/124; agent_compare all green. `gates.sh` runs the
  frontend oracle and `kasa_compare` from now on.
- **Upstream bugs reproduced:** UB-80..83, UB-90, UB-100..102.
  Deviations: none (DV-2 extended to the KaSa version string).
- **Shared-crate edits for speed:** kappa-grammar parser3/parser4 (boxed
  semantic values, 832 -> 136 bytes; push-built reversed lists), lexer3/
  lexer4 (literal match by first byte), `Ast.print_rule_content`.
- **Performance (job 313456, 3 runs, time / max RSS):**
  | model | OCaml | Rust |
  |---|---|---|
  | big_1 `-syntax 3` | 2.42 s / 420 MB | 2.34 s / 586 MB |
  | big_1 `-syntax 3 --debugging-mode` | 5.50 s / 422 MB | 5.44 s / 586 MB |
  | n_phos_sites_10 | 0.29 s / 67 MB | 0.33 s / 117 MB |
  | obs_pheromone_peak_ensemble2 | 0.09 s / 25 MB | 0.09 s / 27 MB |
  | NTactivationTGF `-syntax 3` | 0.02 s / 12 MB | 0.02 s / 8 MB |
  Open: Rust uses more memory on big models. The extra is the
  kappa-grammar AST from Phase 1 (`Site` 256 bytes, `Loc` 80 bytes);
  the n_phos peak is 83 MB of heap, all of it during parsing.

#### Phase 8b: influence map and flow — done (2026-12-17)
Coordinator rerun of gates.sh: job 313684, all green. The n_phos_sites_10 time gap (0.33 s vs 0.29 s) is the parser's (identical with the influence map off, 8a job 313456): folded into the deferred shared-AST redesign after Phase 8, with the parser memory gap.


- **Ported:** in `kappa-kasa`: `frontend/influence_labels` and
  `frontend/quark_type`; `influence_map/` (`quark`, `print_quarks` (DOT,
  HTML, DIM, GEPHI and the text maps), `influence_map` (Low),
  `algebraic_construction` (Medium; `filter_influence_high` stays for 8c),
  `bidirectional_influence_map`, `local_influence_map`); `flow/`
  (`ode_fragmentation_type`, `ode_fragmentation`, its printer);
  `reachability_analysis/stochastic_classes` (CTMC flow); the `Handler`
  printers they use (`print_rule_*`, `print_var_*`, `print_labels`, the
  influence-node helpers) and the `Public_data` influence-map types; in
  `kasa`, the `Export` glue (`get_quark_map`, raw / intermediary influence
  maps, `output_internal_influence_map`, `get_ode_flow`, `get_ctmc_flow`)
  and `--backdoor-dump-nbr-influences`. About 4.6k new lines in
  `kappa-kasa`. `classical_graphs` was already in `kappa-logging` (Phase 7).
  Export's `compute_pos_of_rules_and_vars` / `convert_influence_map` are
  not run: their error logs are overwritten (export.ml 409-454) and they
  cannot raise, so they are not observable.
- **Refusals lifted:** the influence map at Low / Medium (also
  `indirect` / `direct`), both flows of information, the influence-count
  backdoor. Still refused (8c): the influence map at High / Full
  (`realisable`, `realizable`), the backdoor at High, reachability, High
  contact map, cycles, symmetries, polymers.
- **Oracles and tests:** `dev/oracle/oracle_kasa_influence.ml` (stages
  frontend, quarks, low, medium, bidirectional, local, ode_flow,
  ctmc_flow; variants DOT, trace, HTML, DIM, full definitions),
  `kappa-kasa/tests/oracle_influence.rs`, `kasa_influence_oracle.sh`;
  `kasa_compare.py` now runs with `--no-compute-reachability-analysis`
  and extra option sets (html, dim, Low, Low + debugging, flows,
  flows + debugging, backdoor); 26 new CLI cases (104 in all), including
  Latin-1 rule and variable labels (`kasa_cli_models/latin1.ka`).
- **Gates (job 313644, batch, 48 cores, all green):** release build;
  clippy 0 warnings; `cargo test --release` green; integration 159/159
  (also with `KaSa` listed); KaSa CLI 104/104; frontend oracle 1512 +
  12000 runs, 0 failures; influence oracle corpus 1890 runs + 15000 fuzz
  runs (3000 models x 5 variants), 0 failures; `kasa_compare` (8b flags)
  integration 122 SAME + 35 UNPORTED (all 8c), examples 1562, CLI 59,
  kafuzz 9000, 0 DIFF; `kasa_compare` with the 8a flags integration 125
  SAME + 32 UNPORTED, CLI 59, 0 DIFF; mixed 45/45; lockstep 57/57;
  interactive 124/124; agents all green. Earlier runs: 313485, 313487,
  313523, 313533-313537, 313539-313542 (module oracles, 0 failures over
  ~37k runs), 313558 (CLI + `kasa_compare` 10779 cases, 0 DIFF).
- **Upstream bugs reproduced:** UB-103..110. Deviations: none.
- **Shared-crate edits:** `kappa-params` (`open_influence_map_file`,
  rule / variable / wake-up / inhibition shape and colour getters,
  `get_do_ode_flow_of_information`, `get_do_stochastic_flow_of_information`);
  `kasa/Cargo.toml` depends on `kappa-toolset`.
- **Performance (job 313571, 3 runs, time / max RSS, Rust vs OCaml):**
  | model, mode | OCaml | Rust |
  |---|---|---|
  | big_1 `-syntax 3`, default IM | 2.33 s / 420 MB | 2.29 s / 587 MB |
  | big_1, no IM | 2.33 s / 420 MB | 2.29 s / 587 MB |
  | n_phos_sites_10 | 0.29 s / 66 MB | 0.33 s / 117 MB |
  | obs_pheromone_peak_ensemble2, default | 0.11 s / 27 MB | 0.10 s / 28 MB |
  | NTactivationTGF, default | 0.13 s / 17 MB | 0.10 s / 14 MB |
  | NTactivationTGF, flows | 0.17 s / 18 MB | 0.10 s / 14 MB |
  The influence map's own memory: NTactivationTGF +6.1 MB (OCaml +5.6),
  obs_pheromone +1.0 MB (OCaml +2.5); the big-model gap is the deferred
  parser/AST gap from 8a (identical with the influence map off).

#### Phase 8c: reachability — done (2026-12-18)
Coordinator gate run: gates.sh (8c version; 8b copy gates.sh.8b) job
314772, then job 314789 for the three gates that needed harness updates
(below), and job 314791 for `cargo test` / clippy after the last edits.

- **Ported:** crate `kappa-mvbdu` (list_core / list_algebra, mvbdu_core /
  mvbdu_algebra, memo_sig, boolean_mvbdu, mvbdu_wrapper with `Make` /
  `Internalize` / `Optimize`, ~6.1k lines); crate `kappa-numerical`
  (numerical_domains: fraction, intervalles, matrices, mat_inter, octo,
  occu1, non_rel, counters_domain_type, ~3.5k lines); crate
  `kappa-reachability` (~19.3k lines: analyzer_headers, communication,
  usual_domains, common_map / common_static, covering classes, bdu static
  / dynamic views, every domain (agents, rules, side effects, static and
  dynamic contact map, views, sites across bonds, parallel bonds, counters
  with mi / octagons / non-relational / abstract multisets), product,
  composite_domain, analyzer, domain_selection,
  translation_in_natural_language, agent_trace); in `kappa-kasa`:
  `site_graphs`, `backend/ckappa_site_graph`, `polymer_detection`
  (`contact_map_scc`), `frontend/build_graph`, `remanent_state` in full,
  the `Handler` mvbdu printers, `Ckappa_sig.Views_bdu` / `Views_intbdu`;
  in `kasa`: the Export glue (constraints lists, dead rules / agents,
  separating transitions, High contact map, `filter_influence_high` and
  the High influence map, potential cycles / SCC, local traces, all the
  reachability and SCC backdoors).
- **Refusals lifted:** all but `--compute-symmetries` (8d). The KaSa
  kinds of the integration tests now run the Rust KaSa.
- **Oracles and tests:** `dev/oracle/oracle_kasa_mvbdu.ml`
  (+ `kappa-mvbdu/tests/oracle_mvbdu.rs`, `kasa_mvbdu_oracle.sh`),
  `oracle_kasa_numerical.ml` (+ `kappa-numerical/tests/oracle_numerical.rs`,
  `kasa_numerical_oracle.sh`), `oracle_kasa_reachability.ml` (KaSa + a
  dump of the stored reachability results; Rust twin
  `kasa-reachability-oracle`, `kasa/tests/oracle_reachability.rs`,
  `kasa_reachability_oracle.sh`: 21 option sets), `kasa_compare.py
  --option-sets`. Harness fixes at the gate: `integration_compare.sh`
  copies the test tree once per side (READMEs read
  `../../KIND/TEST/x.ka`: recopying a test directory raced with the tests
  reading it) and masks the KaSa version (DV-2) in the raw comparison;
  the CLI `refuse-*` cases of the analyses now ported became compared
  cases (`c8-*`; `refuse-sym` stays); the tests work outside the source
  tree (no `output/profiling.html` left behind).
- **Gates (all green):** release build; clippy 0 warnings (314789,
  314791); `cargo test --release` green (314772, 314791); integration
  159/159; integration with the Rust KaSa for every KaSa kind
  (`KASA_KINDS` = kasa_preprocessing kasa_filenames influence_map
  reachability_analysis scc cycle_detection CMSB_paper) 255/255 (314789);
  KaSa CLI 104/104 (314789); frontend oracle 1512 + 12000 runs and
  influence oracle 1890 + 15000 runs, 0 failures; `kasa_compare` with
  the 8b flags: integration 151 SAME + 6 UNPORTED (symmetries), examples
  1562, CLI 59, kafuzz 9000, 0 DIFF; `kasa_compare` with no analysis off:
  integration 151 SAME + 6 UNPORTED (symmetries), examples 1562, CLI 59,
  kafuzz 8886 SAME + 114 SKIP (OCaml timeouts), 0 DIFF; reachability
  stage oracle, 21 option sets x (integration, examples, 1000 kafuzz
  models): 0 DIFF in every set, UNPORTED = the 6 symmetries tests;
  mvbdu oracle 12000 runs and numerical oracle 14400 runs, 0 failures;
  `kasa_compare` (8a flags) 0 DIFF; mixed 45/45; lockstep 57/57;
  interactive 124/124; agents all green. Fork runs: E 314459 (21 sets x
  integration + examples, 0 DIFF), 314460 + 314461 (3000 kafuzz x 21 sets
  x def/dbg: 124290 SAME, 0 DIFF, 1710 SKIP = OCaml timeouts); V
  314325-314327, 314345; T 314293; N 314291, 314262, 314328; M 314354.
- **Upstream bugs reproduced:** UB-111..134 (renumbered from the per-fork
  ranges: M 111-116, N 117-119, T 120-124, E 125-129, V 130-134).
  Notable: UB-116 (stale mvbdu memo tables can make the algebra loop:
  Rust raises `Stack_overflow` past a recursion depth of 100 000 where
  OCaml overflows its stack, so the exact overflow point of a deep but
  finite mvbdu is not reproduced), UB-117 (`Matrices.merge` may not
  terminate: the numerical oracle guards it on both sides), UB-128 (the
  backdoors drop the state but keep the memo tables), UB-129 (side
  effects "already seen" by physical equality). Deviations: none beyond
  DV-2.
- **Shared-code edits:** `kappa-params` (every reachability getter),
  `kappa-ds::logical_formulae::print_formula`, `kappa-toolset`
  working_list, `kappa-kasa` public_data / remanent_state / handler /
  ckappa_sig.
- **Performance (jobs 314351, 314445, kevlishvili, 3 runs each, mean time
  / max RSS; "noreach" = `--no-compute-reachability-analysis`, the 8b
  baseline):**
  | model | OCaml default | Rust default | OCaml noreach | Rust noreach |
  |---|---|---|---|---|
  | big_1 `-syntax 3` | 7.60 s / 531 MB | 5.19 s / 639 MB | 1.66 s / 420 MB | 1.61 s / 586 MB |
  | n_phos_sites_10 | 0.20 s / 67 MB | 0.23 s / 117 MB | 0.20 s / 66 MB | 0.23 s / 117 MB |
  | n_phos_sites_9 | 0.10 s / 34 MB | 0.10 s / 54 MB | 0.10 s / 33 MB | 0.10 s / 54 MB |
  | obs_pheromone_peak_ensemble2 | 0.08 s / 28 MB | 0.08 s / 29 MB | 0.08 s / 27 MB | 0.08 s / 28 MB |
  | init_ensemble | 0.13 s / 21 MB | 0.09 s / 15 MB | 0.04 s / 15 MB | 0.03 s / 12 MB |
  | NTactivationTGF_21 `-syntax V3` | 1.06 s / 102 MB | 0.74 s / 95 MB | 0.16 s / 21 MB | 0.13 s / 17 MB |
  | machine `-syntax V3` | 0.62 s / 82 MB | 0.43 s / 79 MB | 0.08 s / 17 MB | 0.07 s / 13 MB |
  | fceri_fyn_trimer `-syntax V3` | 0.85 s / 61 MB | 0.69 s / 45 MB | 0.49 s / 41 MB | 0.41 s / 31 MB |
  | fceri_trimer `-syntax V3` | 0.35 s / 31 MB | 0.31 s / 24 MB | 0.19 s / 22 MB | 0.17 s / 15 MB |
  | egfr_net / fceri_ji / fceri_gamma2 / fceri_lyn_745 / sos | 0.03-0.09 s, 11-15 MB | 0.02-0.07 s, 6-9 MB | | |
  The reachability analysis itself is faster in Rust everywhere (big_1
  +3.6 s vs +5.9 s; TGF_21 +0.61 s vs +0.90 s) and its own memory is no
  worse (big_1 +53 MB vs +111 MB, TGF_21 +78 vs +81 MB, fceri_fyn_trimer
  +14 vs +21 MB; machine +66.0 vs +64.7 MB, but the Rust total is lower).
  The remaining gaps (n_phos_sites_10 time, big_1 / n_phos memory) are
  the parser's, identical with the reachability analysis off: deferred to
  after Phase 8 with the shared-AST redesign.

#### Phase 8d: symmetries, JSON, KaSaAgent, counting, sanity test — done (2026-12-19)
Ported the rest of KaSa: `core/symmetries` in the new crate `kappa-symmetries` (reused by Phase 9), the `--compute-symmetries` glue, `KaSa_json` and the JSON exports (`public_data_json`, `remanent_state_json`, `export_api`), `kasa_mpi` and the `KaSaAgent` binary, `counting_enumerating_species` (arbitrary-precision counts), `type_interface`, and the `sanity_test` (identical to OCaml's). The Rust KaSa refuses nothing any more.

- **New oracles:** `oracle_kasa_symmetries.ml` + `kasa_symmetries_oracle.sh`, `oracle_kasa_json.ml`, `oracle_kasa_ast.ml`, `kasa_agent_compare.sh`; a KaSa mode in `dev/fuzz/kafuzz.py` (random option sets, symmetries included); reachability option set `--counters-accuracy octo` (UB-141: `octagons` selects Mi, so the octagon domain had not been compared end to end before).
- **My verification, gates.sh 8d (job 315644, 4 h on kevlishvili), all green:** build, `cargo test`, clippy 0; integration 159/159, and 264/264 with the Rust KaSa on all eight KaSa kinds (symmetries included); KaSa CLI 117/117; frontend 1512+12000 and influence 1890+15000 oracle runs, 0 failures; kasa_compare with no analysis off: integration 157, examples 2268 (+4 SKIP), CLI 59, kafuzz 11860 (+140 OCaml-timeout SKIP), 0 DIFF, 0 UNPORTED; reachability oracle, 24 option sets × (integration 157, examples 284, about 2000 kafuzz), 0 DIFF (octo set: 157/284/2000 SAME); mvbdu 12000, numerical 14400 and symmetries 16072 runs, 0 failures; JSON oracle 4461 SAME, 0 DIFF; KaSaAgent 4005 SAME, 0 DIFF; kafuzz KaSa 32735 identical, 0 DIFF; earlier gates (mixed 45/45, lockstep 57, interactive, agents, malformed 540, AST 2000×2) unchanged.
- **Coordinator runs:** gates 315436 and 315497 green; 1-hour KaSa fuzz 315479: 50993 models, 101166 runs identical, 0 DIFF, 820 SKIP (OCaml timeout 818, OOM 2).
- **Perf (job 315498, 3 runs, mean time / max RSS, Rust vs OCaml):** symmetries are faster on every model (TGF_21 0.82 vs 1.39 s, fceri_fyn_trimer 1.45 vs 2.42 s, machine 0.50 vs 0.83 s); KaSaAgent is faster on every model (n_phos_sites_10 0.73 vs 2.73 s, fceri_fyn_trimer 6.59 vs 9.31 s). Memory is at or below OCaml except n_phos_sites_9/10 (the parser gap, already deferred) and symmetries-only runs on TGF_21 (25 vs 23 MB) and machine (20 vs 19 MB), within 2 MB.
- **big_1 with symmetries:** OCaml dies with `Stack overflow` (UB-140); Rust emulates it at a calibrated depth (DV-4, user 2026-12-18) with the same output, 229 s vs 550 s.
- **Upstream bugs:** UB-135..UB-141. Every UB entry now has a GitHub issue (LifeWorks/SimPheno #1–#126; mapping in `docs/rust-rewrite/UPSTREAM_ISSUES.tsv`; user request 2026-12-19).

#### Phase 9: KaDE — split (written at the start, 2026-12-19)
Port `core/odes` (KaDE.ml, odes.ml, ode_loggers(_sig), sbml_backend,
lin_comb, network_handler), `core/parameters/ode_args.ml`, the KaDE half
of `core/cli` (`Run_cli_args.options_gui`, `Common_args.options_gui`, the
split `Cli_init` entry points `get_ast_from_cli_args` / `preprocess_ast` /
`get_compilation_from_preprocessed_ast`), the KaDE part of
`symmetries/symmetry_interface.ml` (the `compil` record, `get_compil` with
`saturate_domain_with_symmetric_patterns`, the network printers) and
`KaSa_rep/export/export_to_KaDE`. `core/symmetries` itself is in
`kappa-symmetries` (8d). New crates: `kappa-odes` (the loggers: every
backend, SBML, lin_comb) and `kade` (odes, ode_args, the `KaDE` binary).
Sub-phases (milestones; each keeps every earlier gate green):
- **9a, network and Octave:** compilation, `network_from_compil`
  (species, reactions, truncation, smash), `export_network` with the
  Octave/Matlab loggers; gate: the Octave `kade` integration commands
  identical.
- **9b, every backend:** Mathematica, Maple, SBML (`sbml_backend`), DOTNET,
  every rate convention, `--with-symmetries` Forward/Backward,
  `--show-symmetries`, propagate constants, jacobian, nonnegative,
  time advance; gate: `kade` and `symmetries` integration identical with
  the Rust KaDE (`RUST_TOOLS="KaSim KaStor KaSa KaDE"`).
- **9c, CLI, oracles, fuzz, perf:** help / option errors / exit codes /
  `--version` (DV-2), per-module oracles `dev/oracle/oracle_kade_*.ml`
  (network generation; each logger backend) with scripts, a KaDE whole-
  binary compare (integration, examples, kafuzz models; backend × option
  sets), a `kade` mode in `dev/fuzz/kafuzz.py` (1 h on the cluster),
  performance vs OCaml, gates.sh 9.
Work split over forks (disjoint files; UB ids reserved per fork,
renumbered without gaps at the end): L (`kappa-odes`: ode_loggers_sig,
ode_loggers, sbml_backend, lin_comb; UB-142..149), N (`kade`: odes,
ode_args, symmetry_interface compil, export_to_KaDE glue, Cli_init split,
KaDE main; UB-150..159), O (harness: oracles, compare scripts, kafuzz
kade mode, integration_compare.sh, CLI cases; UB-160..164). Final ids:
UB-142 (L), UB-143 (N, was UB-150).

#### Phase 9: KaDE — done (2026-12-21)
- **Ported:** crate `kappa-odes` (4.8k lines: `ode_loggers_sig`, `ode_loggers`, `sbml_backend`, `lin_comb`, `network_handler`, and `core/term/alg_expr_extra` (simplification, differentiation)); crate `kade` (5.1k: `odes` (network generation, truncation, smash, symmetries Forward/Backward), `export` (`export_network` for every backend), `interface` (the KaDE part of `symmetry_interface`: `compil`, `get_compil` with `saturate_domain_with_symmetric_patterns`), `cli` (the split `Cli_init` entry points), `args`/`superarg` (`Ode_args`, `Run_cli_args`/`Common_args` GUI options), the `KaDE` binary); crate `kade-oracle` (1.2k, Rust twins of the oracles). Every backend (Octave, Matlab, Mathematica, Maple, SBML, DOTNET), rate conventions, `--count`/`--internal-meaning`, `--with-symmetries`, `--show-symmetries`, `--truncate`, smash, constant propagation, Jacobian, nonnegative, time advance, help/errors/exit codes; `--version` per DV-2.
- **Shared-code edits:** `kasim::cli_init::parse_failure` public, `kasim::set_argv0`; `kappa-ds` `Renaming::poly_compare`, `Loc::dummy()` shares its empty file name (one allocation per derivative node otherwise); `kappa-terms::pattern` (`fresh_cc_id`/`saturate` no longer clone every prepoint: KaDE 2x faster); `kappa-logging::loggers` (simple formats built directly; the non-breakable kind prints the cleaned text as one string); `kappa-symmetries::kade_backend` (`decompiled_rule` break, `print_rates` literal `@`, printer errors propagated as in OCaml); test corpora skip `dev/oracle/kade_models`.
- **Harness:** `integration_compare.sh` with `RUST_TOOLS="KaSim KaStor KaSa KaDE"`; `dev/oracle/kade_compare.py` (whole binary: integration commands, every example × 6 backends × 27 option sets, CLI cases, kafuzz models, `--models` regression lists); `dev/oracle/kade/oracle_kade_network.ml` and `oracle_kade_loggers.ml` (+ `kade_loggers_oracle.py`); `kafuzz.py kade` / `kade-recheck` / `kade-minimise`; `kade_dv4_probe.sh` + `dv4_ladder.py`; regression model `dev/oracle/kade_models/fuzz_3111200.ka`.
- **Gates (gates.sh 9, job 316926 on maggard, final build 316924; cargo test / clippy rerun 317007 after excluding `dev/oracle/kade_models` from the test corpora: 103 suites, 0 failed, clippy 0):** build; clippy 0 warnings; `cargo test --release` green; integration 159/159, 264/264 with Rust KaSa, and 264/264 with Rust KaSa + KaDE (`kade` + `symmetries` kinds identical, 27 kade tests); KaSa CLI 117; KaSa frontend 1512+12000 and influence 1890+15000 runs, 0 failures; kasa_compare (8b flags / no analysis off / 8a flags / JSON) 0 DIFF; reachability oracle 24 sets 0 DIFF; mvbdu 12000, numerical 14400, symmetries 16072 runs 0 failures; KaSaAgent 4005 SAME; kafuzz KaSa 28748 identical; mixed 45/45; lockstep 57; interactive 124; agents direct 453 + switchman 39; KaDE loggers oracle 20000 SAME; network oracle integration 67, examples 3025, fuzz 11044 SAME, 0 DIFF; whole-binary KaDE compare integration 67, examples 17064, CLI 112, fuzz 24908 SAME, 0 DIFF (SKIP = OCaml timeouts); DV-4 probe 8/8 SAME; kafuzz KaDE (15 min) 18444 identical, 0 DIFF.
- **1-hour KaDE fuzz:** 316928 (final binary): 20086 models, 58170 runs identical, 0 DIFF, 2088 OCaml-timeout skips. Earlier runs: 316045 (22232 models, 64482 identical, 0 DIFF); 316444 found one divergence, a Rust timeout (case 3111200: Rust 51.8 s vs OCaml 26.8 s in the Jacobian export), fixed (see perf) and kept as a regression model.
- **Performance (job 316927, 3 runs, mean time / max RSS, OCaml vs Rust; every output identical):**
  | model | OCaml | Rust |
  |---|---|---|
  | kin_phos_6 `-syntax 3` | 15.28 s / 43 MB | 6.44 s / 24 MB |
  | kin_phos_6 `-syntax 3 --ode-backend SBML` | 14.70 s / 43 MB | 6.08 s / 24 MB |
  | kin_phos_equal_rate_6 `-syntax 3` | 15.84 s / 43 MB | 6.36 s / 24 MB |
  | kin_phos_5 `-syntax 3 --with-symmetries Backward` | 0.10 s / 12 MB | 0.06 s / 6 MB |
  | fceri_fyn_lig `-syntax 3` | 30.98 s / 71 MB | 14.78 s / 38 MB |
  | fceri_fyn_lig `-syntax 3 --ode-backend DOTNET` | 24.22 s / 71 MB | 11.38 s / 39 MB |
  | fceri_lyn_745 `-syntax 3` | 4.86 s / 29 MB | 2.40 s / 14 MB |
  | fceri_ji `-syntax 3 --with-symmetries Forward` | 0.88 s / 18 MB | 0.48 s / 9 MB |
  | fceri_gamma2 `-syntax 3 --with-symmetries Backward` | 60.52 s / 146 MB | 22.70 s / 82 MB |
  | n_phos_sites_with_counter_10 `-syntax 3` | 4.55 s / 39 MB | 1.93 s / 21 MB |
  | n_phos_sites_10 `-syntax 3` | 28.39 s / 300 MB | 2.31 s / 284 MB |
  | n_phos_sites_10 `-syntax 3 --with-symmetries Backward` | 26.09 s / 2693 MB | 21.17 s / 2298 MB |
  | sos | 3.74 s / 22 MB | 2.06 s / 14 MB |
  | minikai_counters | 3.03 s / 99 MB | 1.83 s / 15 MB |
  | machine `-syntax V3 --truncate 3` | 0.29 s / 18 MB | 0.06 s / 9 MB |
  | NTactivationTGF_21 `-syntax V3 --truncate 2` | 0.75 s / 22 MB | 0.09 s / 14 MB |
  | big_1 `-syntax 3 --truncate 1` (both: Stack overflow, DV-4) | 1039.88 s / 1583 MB | 369.89 s / 1278 MB |
  | fuzz_3111200 (fuzz regression, its options) | 26.83 s / 63 MB | 16.69 s / 63 MB |
  | autos `--with-symmetries Backward`, convention SBML | ≤ 0.01 s / 9-10 MB | ≤ 0.01 s / 3-6 MB |
  Perf fixes during the gate: the Jacobian export kept a deep copy of every derivative in the logger (minikai 172 MB; now dropped, never read back), `VMAP` was a linear list, `simplify` reallocated every node and copies of subtrees were simplified again for each variable (now a borrowed `simplify_ref` in the printers, box reuse, and a fused `simplify_diff_*` with one memo of simplified subtrees per expression and a zero-product shortcut; property test `simplify_ref_matches_simplify` checks results and errors against the plain path on 200 000 random expressions and derivatives).
- **DV-4 extended to KaDE** (user policy 2026-12-20: emulate): OCaml KaDE overflows on big_1 when it turns the initial state into species (316047, 316049); `kade::odes::species_of_initial_state` runs under the smart_map depth limit, calibrated for KaDE at 174 536 (job 316133); near the boundary OCaml's result depends on the node and environment (gpu014 vs n086/n100, jobs 316233, 316442), documented in DEVIATIONS.md; probe `kade_dv4_probe.sh` in the gates. Even-sized ladders are only slow in OCaml (A = 4000: 416 s vs Rust 22 s, identical output; A = 8000: OCaml > 3000 s, Rust 147 s; job 316442): no divergence on any run OCaml finishes.
- **Upstream bugs:** UB-142 (`Alg_expr_extra.simplify` rewrites four shapes wrongly, High; `(2*k)/0` → `Division_by_zero` verified, job 315823), UB-143 (unary applications of binary rules reuse a consumed mixture: `edges.ml` assertion; emulated). Issue drafts: `runs/9/issues/UB-142.md`, `UB-143.md`.
- **Fork runs:** L 315756, 315759, 315768, 315787; N 315767, 315775, 315783, 315785, 315801, 315861, 315862, 315914, 315943, 315952, 316259, 316261; O 315751, 315764, 315766, 315774, 315778, 315799, 315850. Coordinator: builds 316043, 316223, 316330, 316924; gates 316044, 316441 (earlier binaries, green), 316926; post-check 316233; perf 316046 (invalid script), 316234, 316443, 316927; fuzz 316045, 316444, 316928.

#### Phase 10: agents (KaMoHa, KappaSwitchman) — done (2026-12-20 to 2026-12-21)
Ported the two remaining OCaml agents, so that kappy (`KappaStd`) runs on an
all-Rust stack (`KappaSwitchman` + `KaMoHa` + `KaSimAgent` + `KaSaAgent`;
KaStor is not started by the switchman: commented out upstream). The JS/GUI
front end stays as it is.

- **`KaMoHa`** (new crate `kamoha`, ~0.9k): core/agents/KaMoHa.ml,
  core/grammar/kamoha_mpi.ml and kfiles.ml (the file catalog: `Hashtbl` +
  `Mods.DynArray` on `LargeArray`, emulated sparsely with its doubling;
  `Kfiles.parse` with `Klexer4.model` restarting after syntax errors, the
  `Lwt.catch` mapping of exceptions to messages, the evaluation order of
  `fold_righti` (the last slot is parsed before the other `Hashtbl.find`s),
  one `Parsing.env` for the whole process), `Agent_common.serve`, the
  `Common_args`/`Agent_args` command line (anonymous arguments refused).
  `JsonUtil.read_variant`/`read_next_item` on the Yojson lexer of
  `kasim::agent::yojson` (side effects before a failing trailing `]`).
  `ProjectOverwrite` needs `Ast.print_parsing_compil_kappa`: added to
  `kappa-grammar` (`ast.rs`, with `print_ast_agent_sig`, `print_init`,
  `print_perturbation`, `print_modif`, `print_print_expr`, the guards),
  written with `Formatter::printf` on OCaml's own format strings. Output
  goes through the 4096-byte `Lwt_io.stdout` buffer of the Rust
  `KaSaAgent`, flushed when waiting for input and at the `Lwt.pause` of
  `ProjectParse` (what OCaml loses when it dies).
- **`KappaSwitchman`** (new crate `switchman`, ~1.5k): core/agents/
  KappaSwitchman.ml, kappaswitchman_mpi.ml, kappaswitchman_agents_client.ml
  and the clients of core/api (`Kamoha_client`, `Kasa_client`,
  `Kasim_client`, `Api_common`). One `poll` loop: requests on stdin are
  served one at a time (as `Agent_common.serve`), the agents' answers are
  dispatched to mailboxes (ids as in OCaml: KaMoHa and KaSa from 0, KaSim
  from 1), continuations keep running after an answer (the KaSa locator
  chain of `project_parse` when the load fails first; a `ProjectParse`
  whose request fails on a trailing token goes on in the background, as
  its Lwt promise does). Agents are started with `fork`/`execvp` from
  `/proc/self/exe` with every `KappaSwitchman` replaced; their stderr
  pipes are never read; their requests are queued and written without
  blocking; `SIGPIPE` keeps its default action (OCaml's); `at_exit` kills
  them. Exceptions in the readers of the agents' answers or in the
  continuations end the switchman as Lwt does (`Fatal error: exception
  ...`, exit 2). `KaSimAgent` answers are passed on as their JSON text
  (`Mpi_message_j`'s readers are the inverses of the writers of the
  answer); `KaSaAgent` answers are decoded and re-encoded with
  `kappa_kasa::public_data_json` (which is where UB-147 comes from); KaMoHa
  ASTs go through `compil_of_json`/`compil_to_json`. `Exception_without_
  parameter.pp_caught`/`pp_uncaught` (KaSa errors) are ported.
- **Edits to existing crates** (additive): `kasim::agent::yojson`
  (`read_lbr`, `pos`, `slice`), `kasim::agent::proto` (three readers made
  `pub`), `kasim::agent::unescaped` made `pub` and fixed: it accepted
  `\ ` and `\o101` and did not skip `\<newline> spaces`, unlike OCaml 4.14's
  `Scanf.unescaped`, so the Rust `KaSimAgent`/`KaSaAgent` accepted some
  `--delimiter` values OCaml refuses (found by the new CLI compare);
  `kappa-grammar::ast` (the printers above).

Harness (new): `dev/oracle/kamoha_compare.py` (scripted sessions, every
corpus model created/parsed/overwritten/updated/moved/deleted, random
request sequences with mutated models, fixed malformed messages and byte
mutants, KaMoHa input streams recorded behind a switchman; interactive and
batch mode), `dev/oracle/switchman_compare.py` (OCaml stack vs Rust stack,
or mixed: per corpus model every KaSa directive with several accuracies,
nodes, radii and positions, a scripted simulation (start, plot, snapshots,
DIN, file lines, interventions, continue, trace, outputs zip with its
timestamps masked, efficiency, parameter, pause, delete), overwrite and
INIT; scripted errors and dying agents; random sequences; byte mutants;
kappy streams recorded by `agent_compare.sh`; `--kamoha-rec` records
KaMoHa's input), `dev/oracle/agents_cli_compare.py` (help, option errors,
delimiters, missing agents). `agent_compare.sh` gets `RUST_SWITCHMAN=1` /
`RUST_KAMOHA=1` (the Rust switchman / KaMoHa in the Rust bin dir).

Upstream bugs: UB-144 (negative file positions: unsafe array accesses,
segfault), UB-145 (refused `FileCreate`/`FileMove` still change the
catalog), UB-146 (stale `current_id` after an exception), UB-147 (the
switchman swaps `fwd`/`bwd` of a local influence map).

Not reproducible (OCaml's own behaviour is not deterministic), accepted as
DV-5 (user, 2026-12-20): negative positions other than `-1` and the
in-array aliases (UB-144: heap-dependent in OCaml; the Rust KaMoHa
segfaults); a missing agent binary (OCaml notices the failed `exec` when
its event loop handles the `SIGCHLD`, racing with the first request:
refused, answered, `SIGPIPE` or a hang, job 316213; Rust notices it at the
first wait of its event loop); a model whose syntax-error recovery makes
no progress (OCaml collects errors until `Fatal error: out of memory`;
Rust stops at a million errors and never answers; harness `SKIP(oom)`
under a 6 GB address-space limit); huge positions (excluded); the
backtrace of `--backtrace`. (2026-12-25, group 17: this emulation is
removed; UB-144/UB-145 are fixed, the missing agent and huge positions
are UB-152 and UB-151, fixed in Rust, and the `SKIP(oom)` sessions were
UB-3; only `--backtrace` remains a deviation: DEVIATIONS.md, DV-5.)

Gates on the scratch workspace (`runs/10/ws`, same code): KaMoHa compare
2335 sessions identical (job 316214); KaMoHa fuzz 6 × 5051 random/malformed
sessions: 30297 identical, 8 `SKIP(oom)`, 1 batch-mode difference that was
flush timing before a segfault (harness fixed) (316225); KaMoHa on the
input recorded behind the switchman: 1893 identical (316215); switchman
OCaml stack vs Rust stack 1892 identical + 7 timeouts on both sides
(316214); switchman fuzz 4 × 1800: 7182 identical + 18 timeouts on both
sides (316225); command lines 82/82 (316214); `agent_compare.sh` on the
all-Rust stack: direct 453/453, switchman 39/39, `tests/kappy` OK,
malformed 540/540, AST mutants 2000/2000 × 2 (316205). Performance (job
316208): the switchman stack is faster (n_phos_sites_10: 3.8 s vs 5.2 s);
KaMoHa parsing n_phos_sites_10 is 0.98 s / 285 MB vs 0.90 s / 273 MB (the
parser gap deferred in 8d).

Gates (final tree, `runs/10/gates.sh` = Phase 9 gates + Phase 10's):
job 317197 (maggard, 48 cores; build and clippy 0 warnings, then
everything else) all green except the agents CLI step, 80/82. Its two
differences were the DV-5 missing-agent race: on that node OCaml
refused the first request in all 60 runs, while Rust died of `SIGPIPE`,
an outcome OCaml also shows (job 316213). The harness now accepts that
outcome, and the rerun (job 317711) is 82/82. Earlier gates: cargo test
green, integration 159/159 and 264/264 with the Rust KaSa/KaDE, KaSa
CLI 117/117, KaSa frontend/influence/reachability/mvbdu/numerical/
symmetries/JSON oracles 0 failures, KaSaAgent 4005 identical, kafuzz
KaSa 28501 and KaDE 18438 identical, KaDE oracles and compare 0 DIFF,
mixed 45/45, lockstep 57/57, interactive 124/124, agents (OCaml
switchman) 453/453 + 39/39 + `tests/kappy` + malformed 540/540 + AST
2000/2000 × 2. Phase 10: KaMoHa 5335 sessions identical, KaMoHa on
recorded input 2788 identical, switchman OCaml stack vs Rust stack 2783
identical + 16 timeouts on both sides, Rust switchman with OCaml
agents 554 identical + 6 timeouts on both sides, `agent_compare.sh` on
the all-Rust stack 453/453, switchman 39/39, `tests/kappy` OK,
malformed 540/540, AST 2000/2000 × 2; no stray files.

### After Phase 10: memory redesign and upstream fixes (2026-12-21 to 2026-12-25)
- **Memory redesign S1–S3** (parser and AST; KaSa, KaDE and KaMoHa had
  used more memory than OCaml on large models). The commit messages have
  the measurements and gates.
  - S1 `f390e36c0`: no whole-model deep copies (signature inference and
    counter splitting take the AST by value; compiled rules shared through
    `Rc<[..]>`); mimalloc for KaMoHa and KappaSwitchman.
  - S2 `6f93cb5e4`: streaming AST JSON writer; `Loc::is_dummy` without
    allocation.
  - S3 slice 1 `c10451f8c`: compact `Port` and `Site`; boxed parser
    instructions.
  - S3 slice 2 `a65845e35`: `Loc` in 20 bytes (interned file ids, `i32`
    positions); boxed link-type names and unary rates.

  Peak RSS, Rust against OCaml: KaSa `n_phos_sites_10` with
  `--no-compute-reachability-analysis` 52 MB vs 65 MB; KaSa `big_1`
  378 MB vs 420 MB; KaDE `n_phos_sites_10` 108 MB vs 308 MB; KaMoHa
  `n_phos_sites_10` 115 MB vs 280 MB. Every gate was green on each
  commit. S4, the final measurement of every tool on an idle node, was
  made at the end (wrap, d6796303b): see "Current status" and
  `runs/11/AST_DESIGN.md`, section "S4".
- **Upstream bugs:** triage and the known-diff mechanism in `1d91c7d2a`.
  Then these fixes, one commit each:
  - UB-142 `7c8b2aa5a`
  - UB-148 `60794f253`
  - UB-18 with UB-8 `6becdf708`
  - UB-1 with UB-9 `493c52bbc`
  - UB-61 with UB-62 `d025d4778`

  The gates now run against a combined patched OCaml oracle, and their
  jobs are split into parts of under an hour (TESTING.md). The last green
  gate, on the UB-61 tree, was jobs 319326 (build), 319327 (tests: 89
  binaries, 205 passed) and 319328 (comparisons).

  Later fixes (2026-12-22 to 2026-12-25): UB-3/4/5/6 `f0a93b017`, UB-7
  `3cc11f49f`, UB-141 `c937c145c` + `315ca0d79`, UB-11/12 `0b81b9cb7`,
  UB-15/14 `4a1d874d8`, UB-23/27/28/29 `80d359c0d`, UB-25/26/31/32
  `59f481abf`, patched-KaSa harness + UB-120/121/122/124 `ce5b96d1f`.
  Then groups 13–18 (`75f9a2e51`, `6f202357f`, `876793a2a`,
  `fc59d8624`; DV-3, DV-4 and DV-5 no longer emulated), kafuzz's KaDE
  rerun (`fb5296e68`), and batches b1–b6 (`0b9f0660c`, `21b04e4a2`,
  `8773dd929`, `18b3c5336`, `6aa0f8d19`, `08ed64bb9`). UPSTREAM_BUGS.md
  has the status of every entry; "Current status" lists the batches.
- **Wrap-up** (2026-12-25, (wrap, d6796303b)): S4; `integration_compare.sh` takes the
  patched OCaml KaDE; the `ListTable` cross-check of the UB-61 fix
  (`kappa-cflow/tests/ub61_story_table.rs`); KaDE CLI cases with Latin-1
  and non-UTF-8 names, and a KaSim→KaStor Latin-1 probe; documentation
  pass; the final split gate (TESTING.md, "Last green run").

## 12. Dropping OCaml (user decision 2026-12-25)

The user decided to add these phases, and NOT to keep emulating the
non-reproducible OCaml behaviour of DV-3, DV-4 and DV-5 (stack-depth
limits, emulated overflows, the agents' non-reproducible outcomes): the
Rust tools give the correct result, the gates report the OCaml side's
failures as KNOWN through registry rules, and DEVIATIONS.md says where
OCaml differs. Done with groups 13 (DV-3), 17 (DV-5) and 18 (DV-4). Order: finish the upstream fixes
first (done, 2026-12-25: batch b6), then phases 11–16, which are next. **No OCaml file
is deleted without asking the user** (phase 16).

### Phase 11: freeze the oracle (golden files)
Today every gate runs the OCaml binaries (unpatched and patched). Record
their outputs once, so the gates can run without OCaml:
- Golden directories for each gate: integration (`tests/integration`
  READMEs and outputs), kasa/kade/kastor CLI compares, the agent and
  switchman sessions, lockstep traces, the Layer-2 stage oracles (the
  `oracle_*` tests: freeze their request/response pairs), and fixed
  fuzz corpora (kafuzz seeds, astfuzz, malformed) with their OCaml
  outputs. Both flavours: unpatched (for KNOWN rules) and the final
  combined patched oracle.
- A `--golden` mode in every harness (and an env var for the Rust tests)
  that reads the frozen outputs instead of spawning OCaml; the live
  oracle mode stays available while OCaml exists.
- Size budget: store compressed, out of the main tree if large (a
  separate data repo or release asset); record checksums.
- Exit: every gate green in golden mode on a machine with no opam
  switch.

Status: **step 11a done** (11a, 77dc6bcfe): the golden-file mechanism
(`dev/oracle/golden.py`: `KAPPA_GOLDEN=SET` replay, `KAPPA_GOLDEN_RECORD`
record, `KAPPA_GOLDEN_FLAVOUR` patched/unpatched; archives outside the tree
in `/data/fengs/kappa-hpc/golden/<id>/`, manifest with sha256 and
provenance in `dev/oracle/golden/<id>.json`) and a golden mode in every
CLI-level harness (integration, kasa cli, kade, KaStor CLI, interactive,
kasa agent, lockstep, kamoha, agents cli, the agent stack, switchman);
set `b6-v1` (354 MiB) recorded from patched-b6 and the unpatched oracle;
with the OCaml oracle hidden (no opam, no `_build`, no patched bin), every
in-scope harness replays green with the live gate's counts, and the
unpatched replay gives the unpatched live counts (TESTING.md §6).
Step 11b (11b, 679588bcd): a golden mode in the Rust tests (the Layer-2
`oracle_*` tests through `oracle-client`, and the tests that run OCaml
binaries themselves), in the same format and set (`b6-v1`, now with one
`l2_<test binary>` archive per test binary and flavour; Rust reads the
archives itself, no Python needed to replay); `cargo test --workspace`
with `KAPPA_GOLDEN` set and the OCaml oracle hidden gives the live counts
(TESTING.md §6, "Step 11b"). What still needs OCaml or opam on a machine
without the switch is listed there for Phase 12.

### Phase 12: parser without ocamlyacc
The Rust parsers (`kappa-grammar`, the KaSa/KaDE/agent front ends) were
written to reproduce ocamlyacc/ocamllex behaviour, including error
positions and messages. Some code or tables may still be generated from
or checked against the OCaml grammar files. Make them self-contained:
- Inventory anything generated from `core/grammar/*.mly`/`*.mll` or
  produced by an OCaml tool at build time; replace it with hand-written
  or Rust-generated code checked into `rust/`.
- Keep the error messages bit-exact (golden files of phase 11, plus the
  grammar fuzzers).
- Exit: `cargo build` needs no OCaml tool; grammar gates green in golden
  mode.

Status (12, 92d2c0eca): inventory: the only generated Rust code was
`kappa-grammar`'s `tables3.rs`, `tables4.rs`, `tokens3.rs`, `tokens4.rs`
(ocamlyacc tables extracted by `dev/rust-gen/*.py`); the lexers and the
KaSa/KaDE/agent front ends are hand-written. New crate `kappa-yacc`, a
Rust port of ocamlyacc 4.14.2's table construction, regenerates the four
modules byte for byte (but for the header line) from copies of the
grammars in `rust/crates/kappa-grammar/grammar/`; regen test
`kappa-yacc/tests/regen.rs`; on 4002 mutated grammars it makes the same
tables and conflict reports as ocamlyacc (`runs/11/p12/yaccfuzz`). The
Python generators are marked legacy. Every other file read from outside
`rust/` at build or test-compile time (two GUI JavaScript files, two test
models) is copied in with a provenance note. Also: the 11b "KaSa
thread-local leak" was `oracle_influence`'s own configuration state (no
KaSa or agent bug; new thread-state tests), and `cargo test` in golden
mode runs no Python (the helpers ported to `oracle_client::harness`; the
replays of `integration_tier_a` and `oracle_reachability` in Rust).
TESTING.md §7.

### Phase 13: cargo build and release
- One workspace build producing every binary (KaSim, KaSa, KaDE,
  KaStor, KaMoHa, KappaSwitchman, the agents), `cargo install` support,
  version string per DV-2.
- Release profile and CI: Linux x86_64/aarch64, macOS, Windows;
  golden-mode gates in CI; tagged releases with binaries.
- Replace the OCaml `Makefile`/dune targets users rely on with
  equivalents (or document the mapping in `rust/README.md`).

Status (13, a2cbf9958): `cargo build --release` builds the eight tools
of the OCaml install (same names; `--version` texts as OCaml's with the
Rust build's `git describe`, DV-2); a `cargo install --path` recipe per
binary crate (rust/README.md, "Installing"), tested into a scratch root;
builds without git give `unkown` (OCaml's fallback), `KAPPA_VERSION` sets
the version; release profile unchanged (fat LTO, one codegen unit,
`debug = 1`, `panic = "unwind"`, needed by the caught OCaml exceptions),
new `dist` profile (release + `strip = "debuginfo"`, same speed within
1%) for the release archives. Tests: `KAPPA_ORACLE=none` skips every
OCaml comparison with a `SKIP` line (327 pass, 85 of them at the SKIP
check, 242 run; 35 test executables skip completely). Portability:
Linux aarch64, macOS and Windows build and lint clean (`cargo clippy
--target`); `KappaSwitchman` is Unix only (fork/exec/poll), gated with
`cfg(unix)`; Windows limitations in rust/README.md, "Platforms". CI
workflow `.github/workflows/rust.yml` (Linux x86_64/aarch64, macOS,
Windows; build, clippy, tests in `KAPPA_ORACLE=none`) and release
workflow `.github/workflows/rust-release.yml` (tags `v*` only). The
make/dune → cargo mapping is in rust/README.md. Golden-mode gates are
not in CI: the golden set is not published. TESTING.md §8.

### Phase 14: kappy packaging
`kappy` (Python client) drives the agents. Package it against the Rust
binaries:
- Wheels that bundle the Rust agents (maturin or a binary-in-wheel
  layout), per platform; `setup.py`/`MANIFEST.in` updated or replaced by
  `pyproject.toml`.
- `tests/kappy` runs against the bundled Rust agents (it already passes
  with them through the gates).

Status (14, uncommitted): `pyproject.toml` (hatchling backend + build
hook `hatch_build.py`) replaces `setup.py`, `MANIFEST.in` and
`kappy/dummy.c` (also removed: `dev/build_wheel.sh` and `dev/Dockerfile`,
the OCaml manylinux build). Binary-in-wheel layout, not maturin: cargo
builds `KappaSwitchman`, `KaMoHa`, `KaSimAgent`, `KaSaAgent` (`dist`
profile), the hook puts them into `kappy/bin/` when `KAPPY_BIN_DIR` is set
and tags the wheel `py3-none-PLAT`; without it the wheel is pure
(`py3-none-any`, the Python part, which works without binaries;
`KappaStd()` then raises `KappaError`). Reasons: four crates, maturin
`bin` takes one; the release workflow reuses the archive binaries; no
scripts on `PATH`. `dev/kappy/build-wheel.sh` (cargo + pip wheel +
auditwheel; `--glibc 2.17` builds with cargo-zigbuild for
`manylinux2014`) and `dev/kappy/test-wheel.sh` (fresh venv, checks the
bin directory kappy picks, tests/kappy with pytest). kappy looks in:
`kappa_bin_path`; `$KAPPY_DIR/...` if set; the bundled `kappy/bin`; the
source checkout (`KASIM_DIR`: `bin`, `_build/...`, `rust/target/release`);
`PATH`. Version: `KAPPY_VERSION`, else `KAPPA_VERSION` (the release tag
without `v`, the same variable as the binaries' `--version`), else `git
describe` of a `v*` tag, else `4.1.2+g<sha>`. Windows wheels have no
switchman (KappaStd needs Linux or macOS). CI: `kappy.yml` (wheel build
and test on Linux, macOS, Windows when kappy changes) and wheels in
`rust-release.yml` (tags only; attached to the GitHub release, not
PyPI). Linux x86_64 wheel built and tested on PBS with nothing else
visible: `manylinux_2_34` native, `manylinux2014` with zig, tests/kappy
10 passed from both. Also fixed in this batch: the first CI run of
`rust.yml` (clippy of a newer stable: `items_after_test_module` in
`kappa-terms/src/alg_expr.rs`; test module moved to the end, and the
workflows pinned to Rust 1.100.0, the gates' toolchain; the CI commands
pass on PBS, job 374740; cross-target clippy `-D warnings` clean, job
374788). Live gate green with the Phase 13 counts (374732, 374736-374739).
TESTING.md §9; rust/README.md, "kappy".

### Phase 15: GUI in Rust (Tauri 2 + Leptos)
The OCaml/js_of_ocaml web UI (`gui/`, `js/`, the JS workers) was out of
scope for the rewrite. Replace it, without Electron:
- Tauri 2 desktop app with a Leptos (WASM) front end; the simulation
  runs in the Rust core (native in Tauri; optionally the same crates
  compiled to WASM for a browser build).
- Feature parity with the current UI, in steps: editor with syntax
  highlighting and errors, simulation with plots, contact and influence
  maps (KaSa), stories (KaStor), snapshots, the multi-project
  workspace; then the KaMoHa/switchman protocol for remote engines.
- Tests: Playwright (already used by the current UI) against both the
  old and the new UI for the shared scenarios.

### Phase 16: remove OCaml (ask first)
When phases 11–15 are done and the user agrees: remove the OCaml sources,
opam files, dune files and the js_of_ocaml UI; keep the golden files and
the harnesses' golden mode; update README, CHANGES and the docs. Merging
`rust-rewrite` into `main` is also a user decision.
