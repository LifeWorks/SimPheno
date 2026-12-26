# Known differences: accepting the effect of fixed upstream bugs in the oracle gates

Status (end of the rewrite, 2026-12-25): the registry holds 120 entries,
all `"fixed"`: one per fixed upstream bug that changes some output (the
fixed bugs without an observable effect and the Rust-only ones have no
entry; UPSTREAM_BUGS.md has all 139). 94 entries carry their own OCaml
patch (the `PATCHES` of the final combined patched oracle
runs/11/patched-b6/bin); 24 others name the patch that covers them
(`"patched_oracle": {"patch_of": ...}`), and the last two are explained
by rules alone (UB-151, UB-152: OCaml not patched). 53 entries are
`"patched_kasa": true`; the 41 of them with a patch of their own make
the oracle's `KASA_PATCHES`. The gates compare the Rust tools
strictly against that patched oracle; the rules (KaDE hooks, accept rules
for OCaml-only stack overflows, the agents' rules UB-151/UB-152) explain
what a patch cannot. The open bugs UB-104, UB-130, UB-154 and UB-155 have
no entry (Rust reproduces them). The history, fix by fix:

Mechanism implemented (`dev/oracle/known_diffs.py`); registry:
UB-142 (KaDE, hook on a patched OCaml KaDE; fixed in Rust, 7c8b2aa5a),
UB-148 (KaDE DOTNET groups, same patched-oracle hook; fixed in Rust,
60794f253). Both use the combined patched OCaml KaDE described in
"Patched KaDE oracle (several fixed UBs)" below. UB-18 with UB-8
(6becdf708) and UB-1 with UB-9 (fixed in Rust 2026-12-22;
ValMap) are trajectory-changing: strict comparison against the patched
OCaml KaSim ("Patched KaSim oracle" below). UB-61 with UB-62 (Dag story
table; fixed in Rust 2026-12-22) change the stories KaStor finds: strict
comparison against the patched OCaml KaStor ("Patched KaStor oracle"
below). UB-3 with UB-4, UB-5, UB-6 (syntax-4/3 lexers; fixed in Rust
2026-12-22): strict comparison against the patched lexers
("Patched lexers" below). Batch b1 (UB-16, UB-19, UB-150, UB-20, UB-21,
UB-22, UB-24; fixed in Rust 2026-12-25, 0b9f0660c): strict comparison
against the patched OCaml ("Patched KaSim fixes of batch b1" below).
Batch b2 (UB-33, UB-34, UB-38, UB-39, UB-63, UB-64, UB-65, UB-68, UB-72,
UB-75, UB-77, UB-78, UB-79; KaStor, story compression, the agents' CLI
texts; fixed in Rust 2026-12-25, 21b04e4a2): strict comparison against
the patched OCaml ("Patched KaStor fixes of batch b2" below).
Batch b3 (UB-53, UB-54, UB-55, UB-56, UB-57, UB-58, UB-59, UB-67, UB-70,
UB-71; story compression: strong pre-blackboard, event levels, the
pseudo-inverse cut, the solver's counters (b3, 8773dd929)): strict
comparison against the patched OCaml ("Patched KaStor fixes of batch b3"
below).
Batch b4 (UB-83, UB-100, UB-102, UB-105, UB-106, UB-107, UB-108, UB-109,
UB-110, UB-118, UB-123, UB-125, UB-127, UB-129, UB-149; KaSa (b4,
18b3c5336)): strict comparison against the patched OCaml KaSa ("Patched
KaSa fixes of batch b4" below).
Batch b5 (UB-41..UB-50, UB-51, UB-82, UB-101, UB-103, UB-111..UB-113,
UB-115, UB-133, UB-134, UB-139, UB-153; toolset storages, KaSa latent
bugs, mvbdu helpers, the counting engine (b5, 6aa0f8d19)): strict
comparison against the patched OCaml ("Patched fixes of batch b5" below).
Batch b6 (UB-2, UB-10, UB-13, UB-17, UB-35, UB-36, UB-40; the long
counter chains of UB-11 (b6, 08ed64bb9)): strict comparison against the
patched OCaml ("Patched fixes of batch b6" below).
Current combined patched oracle: runs/11/patched-b6/bin (b6, 08ed64bb9).
Before: runs/11/patched-b5/bin (b5, 6aa0f8d19).

## Problem

Every gate compares the Rust tools with the OCaml oracle and fails on any
difference. Once an upstream bug (UPSTREAM_BUGS.md, UB-n) is fixed in Rust,
the Rust output differs from OCaml's on purpose on the inputs that reach the
bug. We want to keep running the gates on those inputs, and:

1. accept a difference only when it is *attributed to a fixed UB*, and only
   when the Rust output is *the expected corrected output*, not just
   "different";
2. report such cases separately, as `KNOWN(UB-n)`, never as SAME;
3. keep failing on every unexplained difference, including an unexplained
   difference in a case that also has a known one;
4. change nothing at all while the registry is empty.

## Registry

`dev/oracle/known_diffs/UB-<n>.json`, one file per fixed bug (the directory
can be overridden with `KNOWN_DIFFS_DIR`; `KNOWN_DIFFS=0` disables the
mechanism, i.e. strict oracle mode). Files not named `UB-<n>.json` are
ignored (see `TEMPLATE.json.example`). Supporting files (golden outputs,
hooks) live next to the entry, in `known_diffs/UB-<n>/` or as
`known_diffs/UB-<n>.py`.

```json
{
  "ub": "UB-142",
  "status": "fixed",
  "commit": "<sha of the fix>",
  "summary": "Alg_expr_extra.simplify: four wrong rewrites",
  "rules": [
    {
      "gates": ["kade_compare", "kafuzz-kade", "integration_compare"],
      "cases": ["examples-*", "integ-kade-*"],
      "artifacts": ["file *.m", "file *.nb", "output/*"],
      "when_ocaml": ["var\\(\\d+\\)=0"],
      "expect": {"hook": "UB-142.py"}
    }
  ]
}
```

- `status`: only `"fixed"` entries are loaded, so an entry can be prepared
  (and reviewed) before the fix lands.
- A **rule** applies to a difference when its `gates`, `cases` and
  `artifacts` globs (`fnmatch`, default `*`) all match, and its optional
  `when_ocaml` / `when_rust` regexes (multiline, on the artifact's bytes)
  all match. The first rule that *explains* the difference wins.
- Whole-run preconditions (added 2026-12-25 for DV-3 / UB-116): `when_ocaml_run`
  regexes must all match the OCaml run's stdout + stderr, and no
  `unless_rust_run` regex may match the Rust run's stdout + stderr. The
  bytes come from the gate (`ctx["ocaml_run"]`, `ctx["rust_run"]`); only
  `kasa_compare.py`, kafuzz kasa, `kade_compare.py` and kafuzz kade (the
  last two since UB-140, 2026-12-25) pass them, so elsewhere a rule with
  `when_ocaml_run` explains nothing. For a crash signature that changes
  every artifact of a case (UB-116: the OCaml KaSa's `Stack_overflow` in a
  deep mvbdu recursion, which Rust computes). An `accept` rule may use
  `when_ocaml_run` instead of explicit `cases`.
- `expect` says what the Rust artifact must be. Four kinds:
  - `normalize`: a list of `{"re", "sub", "side": "ocaml"|"rust"|"both",
    "count"}` regex substitutions (Python `re`, on bytes). Explained iff
    the OCaml bytes, rewritten, equal the Rust bytes (rewritten by the
    `rust`/`both` substitutions). This is the "patch applied to the OCaml
    output" form: e.g. UB-147 swaps two numbers, UB-38 fixes a typo in a
    message.
  - `golden`: a file name pattern (`{case}`, `{artifact}`, `{gate}` are
    substituted, unsafe characters replaced by `_`) relative to the
    registry directory. Explained iff the Rust bytes equal the golden file
    (or the gate's mask of it). For fixed inputs whose correct output is
    not a simple rewrite of OCaml's (UB-23: a run that OCaml aborts).
    Goldens are produced by the fixed Rust build and **reviewed by hand**
    before they are committed.
  - `hook`: a Python file defining `expected(ocaml_bytes, ctx) -> bytes |
    "@missing" | None`; explained iff the result equals the Rust bytes
    (`"@missing"`: the Rust side must not have the artifact; `None`: the
    hook cannot tell, not explained). `ctx` has `gate`, `case`,
    `artifact`, and what the gate passes (`mask`, `args`/`opts`,
    `workdir` for kafuzz; kade_compare and kafuzz's KaDE mode also pass
    `rerun(binary)`, which runs another KaDE on the case in the same setup and returns its masked
    artifacts by name, so that a hook can take the expected output from an
    OCaml oracle patched with the same fix, as UB-142.py and UB-148.py do,
    see "Patched KaDE oracle" below). For content-dependent fixes that must also work
    on random inputs (kafuzz), e.g. UB-142 recomputing the simplified
    expressions.
  - `accept`: a reason string; explains the difference without looking at
    the Rust bytes. Refused by the loader unless the rule names explicit
    `cases` or has a `when_ocaml` precondition (for example the OCaml crash
    signature `outputs.ml", line 156` for UB-23 in kafuzz). Use sparingly.
- A malformed entry is reported on stderr and skipped (it explains nothing,
  so the gates can only get stricter); `known_diffs.py validate` loads the
  registry strictly and is meant to run before each gate campaign.

Artifact names used by the gates: `stdout`, `stderr`, `exit` (the exit
status as text), `timeout` / `oom` (no bytes), `file <relative path>` (the
whole-binary compares and kafuzz), `output/<file>` (integration_compare),
the file path (kasa_cli_compare), `answers`, `rest`, `stderr`, `exit`,
`batch-stdout`, `batch-stderr`, `batch-exit` (the session gates; the answers
are joined with newlines), `trace` (kafuzz lockstep traces), `unported`.
Case ids are each gate's own (`examples-00012-dbg`, `cli-003`,
`compiler/counters`, the kasa_cli case NAME, the session name, the
agents-cli `BINARY ARGS...`, the kafuzz work directory name). The gates
compare masked bytes (version strings, dates, CPU times): rules see the
masked bytes.

## Gate behaviour

| gate | wired | known verdict / report |
|---|---|---|
| `kasa_compare.py` | yes | verdict `KNOWN` (results.jsonl: `known` = [[artifact, UB]]); per-source line gets `KNOWN n`; `known diff UB-n: k case(s): ...` lines |
| `kade_compare.py` | yes | same as kasa_compare (`diff_items` added; `diff_kinds` unchanged for kafuzz); hooks get `rerun(binary)` (patched-oracle hooks such as UB-142) |
| `kamoha_compare.py` | yes | session result `KNOWN(UB-n,...)` (interactive and batch both checked) |
| `switchman_compare.py` | yes | session result `KNOWN(UB-n,...)` (`--left` is the OCaml side) |
| `agents_cli_compare.py` | yes | line `KNOWN(UB-n) BINARY ARGS`; final line `, k known diffs` |
| `integration_compare.sh` | yes | lines `KNOWN(UB-n) DIFF/RAWDIFF/STATUS/MISSING ...`; test line `KNOWN    KIND/TEST`; the REFFAIL check is skipped for a known file; final line `, KNOWN: k`. No KaDE hook rerun here: the OCaml KaDE is the combined patched one, so the KaDE fixes are compared strictly (`INTEGRATION_KADE_PATCHED=0`: unpatched; TESTING.md, "Harness gaps"; (wrap, uncommitted)) |
| `kasa_cli_compare.sh` | yes | line `KNOWN(UB-n,...) NAME: UB-n:artifact ...`; final line `, KNOWN: k` |
| `dev/fuzz/kafuzz.py` (KaSim, kasa, kade) | yes | run verdict `known` (with `known`), `runs:` line gets `, k known (fixed UBs)`; not a divergence; KaDE mode hooks get `rerun(binary)` (the run's options on ../model.ka in a fresh `RUNDIR/rerunN`, kade_compare's masks) |
| `agent_compare.sh` (agent/diff.py, diff_sw.py, malformed.py, astfuzz.py) | no | per-request diffs live in five helper scripts; wire with `seq_items` when a KaSimAgent-visible UB needs rules (UB-25 and UB-26 need none: strict against the patched KaSimAgent, "Patched KaSimAgent fixes") |
| `lockstep_*.sh`, `examples_compare.sh`, `interactive_compare.sh`, the `kasa_*_oracle.sh` stage oracles | no | trajectories and internal dumps: see "Patched oracle" below (`lockstep_examples.sh`, `examples_compare.sh`, `integration_compare.sh`, `agent_compare.sh` and kafuzz's KaSim mode take the OCaml simulation tools from the patched oracle: "Patched KaSim oracle") |

A case is `KNOWN` only when *every* difference of the case is explained;
otherwise it is a DIFF/FAIL as before (the known part is recorded in
`known` in the JSON results). Known cases do not make a gate fail. After the
per-case lines, the Python gates list the registry entries for this gate
that explained nothing in the run (information only: the run may not have
included their inputs; a stale entry shows up there).

With an empty registry (or `KNOWN_DIFFS=0`), `Registry.explain_all` returns
every difference as unexplained, the shell helper is never called (`known`
returns 1 at once), and no extra summary line is printed: verdicts, files
and summaries are byte-identical to the previous scripts (checked by PBS job
`ub-smoke`, below).

## Patched oracle (for trajectory-changing fixes)

Some fixes change *what is simulated or computed*: UB-1 and UB-9 (ValMap
sampling weights and tree shapes), UB-18 (matching injectivity), UB-27/UB-28
(runs that OCaml never ends), and the KaSa fixes that change the fixpoint
(e.g. UB-120, UB-130). After such a fix every later random draw, story or
analysis result may differ, and no per-artifact rule can describe the
correct output. For those:

1. Write the same fix as an OCaml patch, `dev/oracle/known_diffs/UB-<n>.patch`
   (against core/), and build a *patched oracle* (`build_patched.sh`: the
   patches of every fixed UB with an `oracle_patch` applied).
2. Run lockstep, kafuzz and the integration gates against the patched
   oracle: the comparison is again strict (byte-identical), which is the
   strongest check that the Rust fix is the intended one.
3. Keep the unpatched oracle for the other gates; record in the entry
   `"oracle_patch": "UB-<n>.patch"` so that the gates' documentation and the
   CI know which oracle to use. (Building the patched oracle is a separate
   step: `build_patched.sh`, below; the gates pick it up through
   `KNOWN_DIFFS_PATCHED_BIN`.)

Per-artifact rules remain the tool for output-only fixes (messages,
printers, JSON fields, KaDE expressions, KaMoHa answers).

### Patched KaDE oracle (several fixed UBs)

The KaDE fixes UB-142 and UB-148 are output-only, but the buggy OCaml
output loses information (`6*'k'/3` printed as `0`, an empty DOTNET group),
so their hooks take the expected artifact from an OCaml KaDE built with the
fix, rerun on the case by kade_compare.py or kafuzz's KaDE mode
(`ctx["rerun"]`). With more than
one such fix a single patched binary must contain **all** of them, or a case
reaching two of the bugs could not be explained. Rule (shared by the hooks,
`dev/oracle/known_diffs/patched_kade.py`):

- **Expected artifact** = the artifact of the *combined* patched oracle
  `$KNOWN_DIFFS_PATCHED_BIN/KaDE` (OCaml sources + the `oracle_patch` of
  every fixed KaDE entry), byte for byte after the gate's mask.
- **Attribution**: the hook of UB-n claims the artifact only if UB-n's patch
  *alone* changes it, i.e. `$KNOWN_DIFFS_PATCHED_BIN/only/UB-n/KaDE`
  (sources + `UB-n.patch` only) writes something else than the unpatched
  OCaml. An artifact changed by two fixes is attributed to the first in
  registry order (UB numbers); the case label lists the UBs of all its
  artifacts (`KNOWN(UB-142,UB-148)`).
- `$KNOWN_DIFFS_PATCHED_BIN/PATCHES` lists the UBs of the combined binary.
  A hook whose UB is not listed explains nothing; when only that UB is
  listed, the combined binary is its own (no `only/` needed); when several
  are listed and `only/UB-n/KaDE` is missing, the hook explains nothing
  (strict). A directory without `PATCHES` (an old single-fix build such as
  /data/fengs/kappa-hpc/runs/11/ub142/bin) is taken as the binary of
  whichever hook asks: use it only for that one UB.
- Without the binary, or in a gate that passes no `rerun` (kade_compare.py
  and kafuzz's KaDE mode do; integration_compare.sh does not: its KaDE
  commands run inside each test's README with other tools, so a rerun would
  have to replay the whole README with KaDE switched; its UB-142/UB-148
  differences stay strict there), the hooks explain nothing.

Build (in a copy of the sources; the working tree is never patched):
`dev/oracle/known_diffs/build_patched.sh OUT [UB-n ...]` (default: every
fixed entry with an `oracle_patch`; formerly `build_patched_kade.sh`) writes
all eight OCaml tools (`OUT/bin/{KaSim,KaStor,KaDE,KaSa,KaSimAgent,KaSaAgent,KaMoHa,KappaSwitchman}`,
combined patches), the patched Layer-2 oracles `OUT/bin/kappa_oracle`
(dev/oracle/kappa_oracle.ml; used by `kappa-ds/tests/oracle_collections.rs`
for `ValMap`, UB-1/UB-9) and `OUT/bin/oracle_causal`
(dev/oracle/oracle_causal.ml; used by `kappa-cflow/tests/oracle_causal.rs`
for the story table, UB-61/UB-62), `OUT/bin/PATCHES`, and `OUT/bin/only/UB-n/KaDE` for the
UBs with a kade_compare hook, from the copy `OUT/src` (dune builds there
incrementally; the copy prints the version string of the repository's OCaml
KaSim, `PATCHED_VERSION` overrides it). Current build (UB-142 + UB-148 +
UB-18 + UB-1 (with UB-9) + UB-61 (with UB-62) + UB-3 (with UB-4, UB-5,
UB-6) + UB-7 + UB-11 (with UB-12) + UB-15 + UB-14 + UB-23 + UB-27 + UB-28 +
UB-29 + UB-25 + UB-26 + UB-32 (with UB-31), 2026-12-24):
`/data/fengs/kappa-hpc/runs/11/patched-ub31/bin`. **Superseded:** the final
build, with all 94 patches, is `/data/fengs/kappa-hpc/runs/11/patched-b6/bin`
and the gates export `KNOWN_DIFFS_PATCHED_BIN` with it (TESTING.md, section 1).
(older builds: `runs/11/patched-ub25/bin` has everything but the
environment reader fix UB-32/UB-31, `runs/11/patched-ub29/bin` has everything but the KaSimAgent
fixes UB-25 and UB-26, `runs/11/patched-ub14/bin` has everything but the KaSim
run-time fixes UB-23, UB-27, UB-28 and UB-29, `runs/11/patched-ub15/bin` has everything but the trace
reader fix UB-14 (its trace oracles are built without it),
`runs/11/patched-ub11/bin` has everything but UB-14 and the pattern
compiler fix UB-15, `runs/11/patched-ub7/bin` has everything but UB-15 and the counters
fix UB-11, `runs/11/patched-lex/bin` has everything but UB-11 and the parser fix
UB-7, `runs/11/patched61/bin` has everything but the lexer and parser fixes,
`runs/11/patched1/bin` has everything but UB-61/UB-62 and the lexer fix
and no `oracle_causal`, `runs/11/patched18/bin` has UB-142 + UB-148 + UB-18, and
`runs/11/patched/bin` has KaDE only; with them the cases of the later fixes
are DIFF). An entry whose OCaml change is part of another entry's patch
(UB-9 in UB-1.patch, UB-62 in UB-61.patch, UB-4/UB-5/UB-6 in UB-3.patch,
UB-12 in UB-11.patch)
has `"oracle_patch": ""`, so
that the patch is applied once.
Rebuild it whenever an entry with an `oracle_patch` is added or the oracle
sources change. The default directory of the KaDE hooks (no env) is
`_build-ub/install/default/bin` under the repository root.

### Patched KaSim oracle (UB-18, UB-1/UB-9)

UB-18 (with the latent UB-8, same file) changes what KaSim simulates: a
clash between two CCs picked on overlapping roots is now a null event, so
every later random draw of the run can differ. There is no per-artifact rule
(`UB-18.json` has `"rules": []`, `"oracle_patch": "UB-18.patch"` and a
`"patched_oracle"` note): the KaSim comparisons are **strict against the
patched OCaml KaSim**, the OCaml sources + UB-18.patch (+ the other
`oracle_patch`es, which do not touch KaSim). From now on every gate that
compares the Rust KaSim (or anything that simulates: KaSimAgent,
KappaSwitchman, KaMoHa) with OCaml must run with
`KNOWN_DIFFS_PATCHED_BIN` set to a build of `build_patched.sh` that has a
`KaSim` (UB-18 and UB-1 in its `PATCHES`). UB-1 with UB-9 (`ValMap`:
weights of the double rotations, `create`'s height) changes the draws of
every model with a unary-rate rule the same way (`UB-1.json`, `UB-9.json`:
`"rules": []`, patch `UB-1.patch` for both):

- `dev/oracle/known_diffs/patched_bin.sh OCAMLBIN DIR` makes `DIR` = symlinks
  to `OCAMLBIN/*` with KaSim, KaStor, KaSimAgent, KaMoHa and KappaSwitchman
  (`PATCHED_SIM_TOOLS`) taken from `$KNOWN_DIFFS_PATCHED_BIN`, and prints it
  (prints `OCAMLBIN` when the env is unset, has no KaSim, or
  `KNOWN_DIFFS=0`). KaSa and KaDE stay unpatched: their fixes are explained
  by rules and hooks. KaStor is patched too because the OCaml KaSim runs the
  KaStor next to its (resolved) executable.
- Wired: `integration_compare.sh` (both sides: the mixed run and the
  all-Rust run with `RUST_TOOLS`), `examples_compare.sh`,
  `lockstep_examples.sh`, `agent_compare.sh` (OCaml KaSimAgent and the
  OCaml switchman/KaMoHa/KaStor of its bin dirs) through `patched_bin.sh`;
  `dev/fuzz/kafuzz.py` (KaSim mode: OCaml KaSim and KaStor copied from
  there; the private `.bin-ocaml` copy is redone when the patched dir
  changes). For `switchman_compare.py`, `agents_cli_compare.py` and
  `kamoha_compare.py`, which take the OCaml binaries as arguments, the gate
  script passes `$(patched_bin.sh $O DIR)` (or `DIR/KaMoHa`).
- `lockstep_suite.sh` only runs the given KaSim: the OCaml **reference**
  traces must be made with the patched KaSim,
  `lockstep_suite.sh "$KNOWN_DIFFS_PATCHED_BIN/" REF 100`, and the Rust
  traces compared to that REF (the old reference
  /data/fengs/kappa-hpc/lockstep-ocaml is unpatched; patched reference
  (UB-18 + UB-1/UB-9): /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched;
  the earlier runs/11/ub18/lockstep-ocaml-patched has UB-18 only).
- Cargo test `kasim/tests/fuzz_regressions.rs`: takes the OCaml KaSim and
  KaStor from `$KNOWN_DIFFS_PATCHED_BIN` when it holds a KaSim; a case whose
  `cmd.json` has `"patched_oracle": "UB-n"` (case 11, the UB-30 repro, is a
  UB-18 case) runs only when `PATCHES` lists UB-n, and is skipped otherwise.
  The gate's test part must therefore export `KNOWN_DIFFS_PATCHED_BIN` too.
- Cargo tests `kasim/tests/lockstep_tier_a.rs` (through `patched_bin.sh`,
  since UB-1) and `integration_tier_a.rs` (through `integration_compare.sh`)
  use the patched oracle too; `kappa-ds/tests/oracle_collections.rs`
  compares `ValMap` with `$KNOWN_DIFFS_PATCHED_BIN/kappa_oracle` (without
  it, with a reference map only). Not wired (they read
  `_build/install/default/bin` directly): `kasim/tests/{messages_fuzz,non_utf8}.rs`;
  their inputs do not reach UB-18 or UB-1.
- Strict mode (`KNOWN_DIFFS=0`) compares with the unpatched OCaml KaSim:
  that is how the reach of the bug is measured (unpatched vs patched OCaml).

### Patched KaStor oracle (UB-61/UB-62)

UB-61 with UB-62 (`Dag.BucketTable.add_story`: a story merged into a leaf
without comparison; a `To_inner` node dropping its outer map) change which
stories KaStor finds and prints (story files, `*_Summary.dat` lines and
occurrence counts, numbering) and add canonical-form events to
`profiling.html`. As for UB-18 and UB-1 there is no per-artifact rule
(`UB-61.json`: `"oracle_patch": "UB-61.patch"`, `"rules": []`; `UB-62.json`:
`"oracle_patch": ""`, part of UB-61.patch): KaStor is compared **strictly
against the patched OCaml KaStor** of `$KNOWN_DIFFS_PATCHED_BIN` (UB-61 in
its `PATCHES`).

- Already wired through `patched_bin.sh` (KaStor is one of its
  `PATCHED_SIM_TOOLS`): `integration_compare.sh` (cflows, trace_analysis),
  `examples_compare.sh`, `agent_compare.sh`, `kafuzz.py` (KaSim mode copies
  the patched KaStor), `fuzz_regressions.rs`.
- Cargo test `kastor/tests/compare_ocaml.rs` takes the OCaml KaStor from
  `$KNOWN_DIFFS_PATCHED_BIN/KaStor` when it exists (else
  `_build/install/default/bin/KaStor`); its default traces reach the bug
  (with the unpatched KaStor `traces_match` fails 8 of 36 runs on the
  `create` trace: extra canonical-form rows in `profiling.html`).
- Cargo test `kappa-cflow/tests/oracle_causal.rs` uses the patched Layer-2
  oracle `$KNOWN_DIFFS_PATCHED_BIN/oracle_causal` (built by
  `build_patched.sh`) when it exists: `stories_match` compares the bucket
  table (`count_stories`, `hash_list`, `fold_table`, printed stories).
- The gate's test part must therefore export `KNOWN_DIFFS_PATCHED_BIN`
  (it already does since UB-18). Not wired: `dev/oracle/interactive_compare.sh`
  (reads `_build/install/default/bin/KaStor` directly).
- KaSim's lockstep traces do not depend on the story table: the lockstep
  reference stays /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched.

### Patched lexers (UB-3/UB-4/UB-5/UB-6)

UB-3 (a comment on which the syntax-4 lexer looped forever), UB-6
(unterminated `/*` silently accepted in syntax 4), UB-5 (unterminated `/*`:
uncaught `Failure` in syntax 3) and UB-4 (out-of-range integer: uncaught
`Failure` in syntax 4) change the lexers' answer on invalid or hanging
inputs only (no corpus file is affected). One patch, `UB-3.patch`
(klexer4.mll, kappaLexer.mll); `UB-3.json` has `"oracle_patch":
"UB-3.patch"`, `UB-4.json`, `UB-5.json`, `UB-6.json` have `"oracle_patch":
""` (`patch_of` UB-3); no per-artifact rules: every reader is compared
**strictly against the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN` (UB-3
in its `PATCHES`).

- `kappa-grammar/tests/common/mod.rs` `oracle_bin()`: the patched
  `kappa_oracle` when `PATCHES` lists UB-3, else the repository's one; used
  by `oracle_lexer`, `oracle_parse`, `oracle_compile`,
  `oracle_compiled_json`, `oracle_lkappa_compiler` and
  `kappa-sim/tests/oracle_printers.rs`. `kasim/tests/messages_fuzz.rs`
  takes the OCaml KaSim (and its tools) from `$KNOWN_DIFFS_PATCHED_BIN` on
  the same condition.
- Without the patched oracle these tests skip the fuzz cases
  `lexer_fix_affected` flags (the input contains `/*` or a run of 19 or
  more digits; the unpatched OCaml may hang on them), and say how many.
- The comparison scripts that take the patched simulation tools
  (`patched_bin.sh`: KaSim, KaStor, KaSimAgent, KaMoHa, KappaSwitchman) see
  the fix through them; KaSa, KaDE and KaSaAgent stay unpatched there
  (`kasa_cli_compare.sh`, `kade_compare.py`, `kasa_agent_compare.sh`), which
  is fine as long as their inputs do not reach the lexer fix (true for the
  gate inputs of 2026-12-22, see UPSTREAM_BUGS.md UB-3).
- KaSim trajectories are unchanged: the lockstep reference stays
  /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched.

### Patched parser (UB-7)

**Status: Fixed in Rust (2026-12-22).** UB-7 (the syntax-4 `site_internal:
error` action located "invalid internal state or missing '}'" with
`rhs_pos 3` of a 1-symbol production, a stale slot above the parser stack
top) changes only the location of that error, on invalid input (no corpus
file reaches it). Patch `UB-7.patch` (kparser4.mly, semantic action only:
the ocamlyacc tables, and so `tables4.rs`, are unchanged); `UB-7.json` has
`"oracle_patch": "UB-7.patch"` and no rules: compared **strictly against
the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN` (UB-7 in its `PATCHES`).

- `kappa-grammar/tests/oracle_parse.rs` asserts that Rust never reads
  above the stack top (`stale`); when the oracle of `common::oracle_bin()`
  does not hold UB-7 (`common::oracle_has("UB-7")`), it skips the cases
  whose Rust result has the UB-7 message (`common::UB7_MESSAGE`), tagged
  "skipped (no patched oracle with UB-7)".
- `kasim/tests/messages_fuzz.rs`: when its OCaml KaSim does not hold UB-7,
  a differing case whose Rust output has the UB-7 message is counted as
  skipped.
- `oracle_compile`, `oracle_compiled_json`, `oracle_lkappa_compiler` and
  `oracle_printers` have no UB-7 skip: they need the patched oracle with
  UB-7 if their fuzz inputs reach this error.

### Patched counters compiler (UB-11/UB-12)

**Status: Fixed in Rust (2026-12-24).** UB-11 with UB-12: a
counter value, test or maximum below the counter minimum made a chain of
counter agents of negative length (OCaml `Stack overflow`) or of length 0
(`Internal Error ... Link N is problematic`). The inferred minimum of an
implicit counter signature is now the smallest `=` value (KaSim's own
snapshots of counter models compile and run); the other cases are located
`Malformed_Decl` errors. Patch `UB-11.patch` (ast.ml, counters_compiler.ml);
`UB-11.json` has `"oracle_patch": "UB-11.patch"`, `UB-12.json` is its
`patch_of`: compared **strictly against the patched OCaml** of
`$KNOWN_DIFFS_PATCHED_BIN` (UB-11 in its `PATCHES`).

- `kappa-grammar/tests/oracle_compile.rs` and `oracle_lkappa_compiler.rs`:
  when the oracle does not hold UB-11 (`common::oracle_has("UB-11")`), they
  skip the differing cases where OCaml shows the crash
  (`common::ub11_ocaml_crash`), Rust gives a UB-11 error
  (`common::ub11_rust_error`) or the model is an implicit counter model
  (`common::ub11_implicit_counters`), tagged "UB-11 affected, skipped".
- `kasim/tests/messages_fuzz.rs`: when its OCaml KaSim does not hold UB-11,
  a differing run with the OCaml crash or a Rust UB-11 error is skipped.
- `kappa-sim/tests/oracle_matching.rs` (compiled corpus models sent to the
  oracle's `sitegraph` command): the patched `kappa_oracle` of
  `$KNOWN_DIFFS_PATCHED_BIN` when its `PATCHES` lists UB-11, otherwise the
  unpatched one and the implicit counter models are skipped (the three
  snapshot files, on which the unpatched OCaml overflows).
- KaDE gates run the **unpatched** KaDE (`patched_bin.sh` keeps it), so
  `UB-11.json` has one rule: hook `UB-11.py` for kade_compare and kafuzz's
  KaDE mode, i.e. the expected artifact is the patched KaDE's
  (`patched_kade.py`; `build_patched.sh` builds `only/UB-11/KaDE` for the
  attribution). No KaDE gate input reaches the fix today (the hook explained
  nothing in the gate of 2026-12-24; kafuzz writes only in-range counters);
  integration_compare.sh has no UB-11 rule (no integration input feeds a
  snapshot back).
- KaSim trajectories are unchanged (integration patched-ub7 vs patched-ub11
  0/159, kafuzz 0/3144 runs): the lockstep reference stays
  /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched.

### Patched pattern compiler (UB-15)

**Status: Fixed in Rust (2026-12-24).** `find_implicit_infos`
no longer writes into port arrays shared by the branches of an `LNK_SOME`
fork, so `A(x[_]), B(y[s.C])` (rule or pattern, `A.x` with two or more
contact-map partners) compiles instead of stopping with `Internal Error
... Bug: Link N is problematic!`. Patch `UB-15.patch` (one line in
pattern_compiler.ml, so that the OCaml assert locations Rust reproduces do
not move); `UB-15.json` has `"oracle_patch": "UB-15.patch"`: compared
**strictly against the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN` (UB-15
in its `PATCHES`).

- `kappa-terms/tests/oracle_pattern.rs`: the patched `kappa_oracle` when its
  `PATCHES` lists UB-15, else the unpatched one, and the differing fuzz cases
  with an `LNK_SOME` port of two or more partners followed by an agent with
  an `LNK_TYPE` port, where OCaml answers the internal error, are counted
  as `known_ub15` (74 of 3000 on 2026-12-24; corpus 0).
- `kappa-grammar/tests/oracle_compile.rs` and `kasim/tests/messages_fuzz.rs`:
  without an oracle holding UB-15, a differing case where OCaml shows the
  dangling-link internal error is skipped ("UB-15 affected, skipped"; none
  on 2026-12-24). `oracle_compiled_json.rs` needs nothing: the compiled
  corpus models are unchanged.
- KaDE gates run the unpatched KaDE: `UB-15.json` has one rule, hook
  `UB-15.py` for kade_compare and kafuzz's KaDE mode (`patched_kade.py`;
  `build_patched.sh` builds `only/UB-15/KaDE`). When the patched OCaml KaDE
  of a hook times out too, kade_compare reports the Rust timeout as SKIP
  ("patched OCaml timeout"): the unpatched OCaml stops at once on fuzz
  model case9810144, the fixed compiler accepts it and the ODE generation
  takes longer than the gate's 120 s on both sides.
- KaSim trajectories are unchanged where OCaml did not stop (integration
  patched-ub11 vs patched-ub15 0/159; kafuzz 6 of 1500 models differ, all
  internal error vs a run): the lockstep reference stays
  /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched.

### Patched trace reader (UB-14)

**Status: Fixed in Rust (2026-12-24).** `LKappa.rule_of_json`
reads the location of a unary-rate radius with the file names, so the
trace of a model with a rule `@ k {k_un : r}` is readable: KaStor (alone,
or run by KaSim for `$TRACK`) prints stories where it crashed with
`Invalid_argument "index out of bounds"`. Patch `UB-14.patch` (one line in
lKappa.ml); `UB-14.json` has `"oracle_patch": "UB-14.patch"`, `"rules": []`:
compared **strictly against the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN`
(UB-14 in its `PATCHES`).

- KaStor, KaSim and KaSimAgent come from the patched directory through
  `patched_bin.sh` and kafuzz (as for UB-61): integration, examples, agent
  gates, kafuzz story mode (`KAFUZZ_STORIES=1`) and
  `kastor/tests/compare_ocaml.rs` need nothing new.
- The Layer-2 oracles that read traces are now built by `build_patched.sh`
  too: `oracle_trace`, `oracle_kastor`, `oracle_blackboard`,
  `oracle_heuristics`, `oracle_cflow1` (with `kappa_oracle` and
  `oracle_causal`). `oracle-client` has `patched_oracle_path(name, ub)` /
  `patched_or_named(name, ub)` (the patched oracle when `PATCHES` lists the
  fix and `KNOWN_DIFFS` is not 0) and `has_unary_radius(bytes)` (a model or
  trace with a non-null radius). `kappa-trace/tests/oracle_trace.rs` and
  `kappa-cflow/tests/{oracle_kastor,oracle_heuristics,oracle_blackboard,oracle_cflow}.rs`
  take the patched oracle when it holds UB-14; `oracle_causal.rs` keeps its
  own choice (the patched one whenever it exists). Without an oracle
  holding UB-14 they skip the radius models/traces and count them ("UB-14
  skipped"), instead of the former "both fail alike" branches, which now
  only serve other unreadable traces.
- Only these inputs have a radius: the four `tests/integration/simulation/distance*_unary_*`
  models (8 rules in syntax 4), the 13 traces of the 899-trace KaStor corpus
  (runs/7/kastor/lists/all.txt) made from `distance_unary_abbcd`, and kafuzz
  models with `rule:unary_radius`. The default traces of the cargo tests
  have none: `oracle_trace` reaches them in its full sweep
  (`KAPPA_TRACE_SWEEP=full`).
- Not wired: `dev/oracle/interactive_compare.sh` (reads
  `_build/install/default/bin/KaStor` directly, as for UB-61).
- KaSim trajectories are unchanged (KaSim only writes the radius): the
  lockstep reference stays /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched.

### Patched KaSim run-time fixes (UB-23, UB-27, UB-28, UB-29)

**Status: Fixed in Rust (2026-12-24).** Four KaSim run-time
crashes and hangs, one patch each (`UB-23.patch`: core/cli/outputs.ml;
`UB-27.patch`, `UB-28.patch`: core/simulation/state_interpreter.ml;
`UB-29.patch`: core/cli/kappa_files.ml). All four are line-neutral, so the
`Assertion failed` locations that Rust reproduces (e.g. state_interpreter.ml
line 529) do not move. Each entry has `"oracle_patch"` and `"rules": []`:
compared **strictly against the patched OCaml** of
`$KNOWN_DIFFS_PATCHED_BIN` (the four ids in its `PATCHES`). What changes:
`$PLOTENTRY` without observables does nothing (was `assert false`); an
alarm past the `-u time` limit stops the run (was an endless loop); an
intervention applied an infinite number of times (float >= 2^53) is the
located error "Cannot apply an intervention an infinite number of times"
unless its rule removes more agents than it creates (was an endless loop
or `Out of memory`); a fresh output file name is searched only while the
names exist (any other `Sys_error` is raised; was an endless loop).

- KaSim, KaStor and the agents come from the patched directory through
  `patched_bin.sh` and kafuzz, as for UB-18: nothing new to wire.
- `kasim/tests/fuzz_regressions.rs`: cases 01-03 and 14 need UB-23, 07
  UB-27, 08 UB-29, 15-16 UB-28 (`"patched_oracle"` in `cmd.json`; skipped
  without it); 17 (`$DEL inf`, unchanged) runs with any oracle. Cases 07
  and 08 have no `"timeout"` any more: case 08 (no descriptor left) now
  ends with the same `Sys_error` at the same event on both sides, so it
  no longer depends on the node load (the former flake).
- `kasim/tests/messages_fuzz.rs` skips a mismatch where an oracle without
  UB-23 dies on `outputs.ml", line 156`.
- kafuzz KaSim mode: with the patched oracle the runs that it used to skip
  as "OCaml and Rust hang: -u time and an alarm (UB-27)", "no file
  descriptor left (UB-29)" and (the `$ADD inf` part of) "allocating (UB-28
  ...)" end and are compared; the skip classes stay for the unpatched
  oracle.
- Lockstep reference unchanged (no corpus model reaches these paths;
  checked: the patched-ub29 OCaml traces equal
  /data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched).

### Patched KaSimAgent fixes (UB-25, UB-26)

**Status: Fixed in Rust (2026-12-24).** Two KaSimAgent deaths,
one patch each (`UB-25.patch`: core/api/kasim_runtime.ml, the plot range is
clamped; `UB-26.patch`: core/api/kappa_facade.ml, `Configuration.parse`
inside the `Lwt.catch`), both line-neutral. Each entry has `"oracle_patch"`
and `"rules": []`: both change what happens *after* the request (the agent
used to die and every later request of the session was lost), which no
per-answer rule can describe, so KaSimAgent is compared **strictly against
the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN` (the two ids in its
`PATCHES`).

- Nothing new to wire: `agent_compare.sh` takes the OCaml KaSimAgent (and
  switchman, KaMoHa) from the patched directory through `patched_bin.sh`;
  the gates pass that directory to `agents_cli_compare.py` and
  `switchman_compare.py --left`, so the OCaml switchman spawns the patched
  KaSimAgent.
- `agent/gen.py` already sends `plot(100000, None)` and random offsets -1 /
  points -2: with the patched oracle those sessions go on, so the gates
  compare more answers per session (counts in UPSTREAM_BUGS.md, UB-26
  status). Without a patched oracle holding UB-25/UB-26 these sessions
  differ (unpatched: the session ends at the bad request).
- `kasim/tests/ub25_26_agent.rs`: Rust-only regression tests (no oracle).

### Patched environment reader (UB-31, UB-32)

**Status: Fixed in Rust (2026-12-24).** `Model.of_yojson` and
`Pattern.of_yojson` turn the exceptions of a garbled trace environment into
`Type_error`s (KaStor: `Json error: ...`): one line-neutral patch,
`UB-32.patch` (core/term/model.ml, core/term/pattern.ml); `UB-31.json` has
`"oracle_patch": ""` and `patch_of` UB-32. Compared **strictly against the
patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN` (UB-32 in its `PATCHES`),
`"rules": []`.

- KaStor and KaSim come from the patched directory through
  `patched_bin.sh`; the Layer-2 trace oracles (`oracle_trace`, ...) are
  built by `build_patched.sh` as for UB-14: nothing new to wire.
- `kappa-trace/tests/oracle_trace.rs` `malformed_traces`: without UB-32 in
  the oracle, a mutant on which OCaml raises `Assert_failure`,
  `Invalid_argument`, `Failure` or `Malformed_Decl` and Rust a `Type_error`
  is skipped and counted ("UB-31/32 skipped").
- Valid traces and models are unchanged (`models_roundtrip`,
  `traces_match`, KaStor corpus, integration: see the UB-32 entry).
- The shared `Loc.of_compact_yojson` is not changed (decision in the UB-32
  entry), so the AST JSON readers (KaSimAgent, KaSaAgent, `kappa_oracle`)
  do not move.

### Patched KaSa oracle (the KaSa gates; UB-120, UB-121, UB-122, UB-124, UB-116, UB-126, UB-128, UB-131)

**Harness: added 2026-12-24.** Until group 12 every KaSa gate
compared the Rust KaSa with the **unpatched** OCaml KaSa (KaSa fixes were
output-only rules or the UB-141 argv substitution). A KaSa fix that changes
the analysis itself (the fixpoint, dead rules, relations) needs the patched
KaSa as the reference, like KaSim. The switch is per fix, in the registry:

- `"patched_kasa": true` in `UB-<n>.json` means "the KaSa gates must run
  the patched KaSa". `build_patched.sh` writes the UBs of the build with
  that flag to `OUT/bin/KASA_PATCHES` (always created, possibly empty) and
  also builds the KaSa stage oracles into `OUT/bin` (`oracle_kasa_frontend`,
  `oracle_kasa_influence`, `oracle_kasa_numerical`, `oracle_kasa_mvbdu`,
  `oracle_kasa_reachability`, `oracle_kasa_symmetries`, no `.exe` suffix).
- The patched-KaSa path is **active** when `$KNOWN_DIFFS_PATCHED_BIN/KASA_PATCHES`
  lists a UB and `KNOWN_DIFFS` is not 0. A patched oracle without that file
  (every build before group 12, e.g. `patched-ub31`) or with an empty one
  leaves every KaSa gate on the unpatched KaSa, exactly as before. The flag
  is deliberately not derived from `"oracle_patch"` or
  `"patched_oracle.tools"`: UB-3, UB-7 and UB-11 list KaSa among their
  tools and are in every current `PATCHES`, and switching KaSa for them
  would be a decision, not a side effect.
- Consumers, all through one predicate:
  - `patched_bin.sh OCAMLBIN DIR`: when active, KaSa and KaSaAgent
    (`PATCHED_KASA_TOOLS`) are taken from the patched directory too, so
    `integration_compare.sh` (both passes, incl. the `.bin-rust-nokasa`
    one) gets the patched KaSa; `kasa_cli_compare.sh` and
    `kasa_agent_compare.sh` now run their OCAMLBIN through it.
    `patched_bin.sh --kasa NAME DEFAULT` prints the patched stage oracle
    `NAME` when active, else `DEFAULT`.
  - `kasa_reachability_oracle.sh`: `OCAML_BIN` defaults to
    `patched_bin.sh --kasa oracle_kasa_reachability ...`;
    `kasa/tests/oracle_reachability.rs` asks the same.
  - `kasa_compare.py`: `--ocaml` defaults to the patched KaSa when active
    (`known_diffs.patched_kasa_bin()`).
  - `kafuzz.py kasa`: the OCaml KaSa copy comes from the patched directory
    when active (the copy's source is recorded in `.bin-kasa-ocaml.src`, so
    a run directory made with another KaSa is refreshed).
  - The Rust KaSa stage-oracle tests (kappa-kasa `oracle_frontend`,
    `oracle_influence`; kappa-numerical, kappa-mvbdu, kappa-symmetries):
    `Oracle::spawn_kasa(NAME)` = oracle-client `kasa_oracle_path(NAME)`.
- KaDE stays unpatched (its KaSa part is the contact map at High accuracy
  with the views domain on, which group 12 does not change: kade_compare
  stays at DIFF 0 against the unpatched KaDE). The kafuzz KaDE mode's
  helper KaSa (`--compute-contact-map` only) stays unpatched too.
- Side effect, wanted: the patched KaSa also holds the earlier compiler and
  lexer fixes (UB-3, UB-7, UB-11, UB-15) that the Rust KaSa already has.
  `--compute-symmetries` compiles with the KaSim pattern compiler, so UB-15
  reaches KaSa: kafuzz KaSa case 9930002 (HEAD binaries) was a DIFF against
  the unpatched KaSa (`Internal_Error`) and is identical against
  `patched-ub120` (UB-15 entry, note).
- The UB-141 argv substitution is kept: the patched KaSa does not hold
  UB-141 (it is not in `PATCHES`), and the substitution would be harmless if
  it did (the fixed `octagons` is the unpatched `octo`).
- OCaml patches of KaSa must stay **line-neutral** (no line added or removed
  before a `__POS__`): the Rust port hard-codes the unpatched `__POS__`
  numbers, which the patched KaSa must print too. This also holds for the
  earlier patches the patched KaSa now contains: `UB-18.patch` added 20
  lines before setMap.ml's only `__POS__` (l.1360, `Map.add`'s "Attempt to
  add an association over a former one in a map", which KaSa prints in its
  error summary, e.g. kafuzz models 9720019/9720029 with
  `--no-views-domain`), so the first strict run against `patched-ub120`
  showed `line: 1380` vs `line: 1360` on 4 cases; its four `disjoint_union`
  / `union_gen` hunks were rewritten line-neutral (same code, joined lines;
  the `Map.union` hunks after l.1360 still remove lines, harmless). Every
  other patch of the combined set is line-neutral or has no `__POS__` /
  `__LOC__` after its first line-changing hunk (checked 2026-12-24).

Group 12 (**Fixed in Rust (2026-12-24)**): `UB-120.patch`,
`UB-121.patch`, `UB-122.patch`, `UB-124.patch` (site_across_bonds_domain.ml,
site_across_bonds_domain_static.ml, agent_trace.ml; all line-neutral), each
entry with `"patched_kasa": true` and `"rules": []`: the KaSa gates compare
**strictly against the patched KaSa** of `$KNOWN_DIFFS_PATCHED_BIN`
(`runs/11/patched-ub120/bin`, KASA_PATCHES = UB-120 UB-121 UB-122 UB-124).
UB-120 and UB-121 change the analysis with `--no-views-domain` (wrong
"will never be applied" before), covered by the new
`kasa_reachability_oracle.sh` sets 24/25; UB-121 also moves the
working-list traces of the High/Full verbosity sets; UB-122 and UB-124 have
no output effect. `kasa/tests/ub120_121_site_across.rs`: Rust-only
regressions (no oracle).

Checks (2026-12-24/25, runs/11/ub120): with no KaSa patch in the patched
oracle (`patched-ub31`, HEAD binaries; partA/) the KaSa gates are unchanged:
integration with Rust KaSa 264 OK, kasa cli 117 OK, kasa agent SAME 2010,
`kasa_reachability_oracle.sh` 0/3 integration 0 DIFF, `kasa_compare.py`
cli 59 SAME with the unpatched default `--ocaml`, kafuzz KaSa run on the
unpatched KaSa (its one DIFF is the UB-15 case above). With
`patched-ub120` (active path): every `kasa_reachability_oracle.sh` set
0-25 on integration + examples, and sets 24/25 also on 300 kafuzz models,
0 DIFF; `kasa_compare.py` default sources 2484 SAME / 0 DIFF; kafuzz KaSa
37911 runs identical, 0 DIFF (295 OCaml timeouts; 861 runs with
`--no-views-domain`); gate runs/11/ub120 all green.

Group 13A (**Fixed in Rust (2026-12-25)**): `UB-128.patch` is the group's
one OCaml patch (KaSa.ml and `dev/oracle/oracle_kasa_reachability.ml`:
the backdoor section threads the state, no `__POS__` in these files;
agents_domain.ml (UB-126 and `add_event_list`) and parallel_bonds.ml
(UB-131), line-neutral). `UB-128.json` has `"patched_kasa": true`;
`UB-126.json` and `UB-131.json` have `"oracle_patch": ""`, `patch_of`
UB-128 and `"patched_kasa": true`; all `"rules": []`, strict against
`runs/11/patched-ub128/bin` (KASA_PATCHES = UB-120 UB-121 UB-122 UB-124
UB-128). UB-131 changes reachability results (kafuzz 9720148, 9720290,
UPSTREAM_BUGS.md UB-131); UB-128 removes the second SCC computation of the
backdoor section from `--debugging-mode`-like traces; UB-126 moves mvbdu ids
only. New kasa_cli cases `c13-bd-all-high`, `c13-bd-all-high-dbg`,
`c13-ub128` (pinned on the unpatched oracle with the HEAD Rust: 3 OK).
Checks (runs/11/ub128, 13A Rust vs patched-ub128): `kasa_reachability_oracle.sh`
sets 0-25 on integration + examples 0 DIFF; `kasa_compare.py` default
sources 2484 SAME / 0 DIFF (4 SKIP); kafuzz KaSa seed 9940000 21204 runs
identical, 0 DIFF (178 skipped); gate all green: release build and clippy
0 warnings, 99 test binaries 0 failures, fuzz_regressions 20/20 under
load, integration 159 and with Rust KaSa 264 OK, kasa cli 120 OK, kade
compare OK (2610 SAME, 48 KNOWN), kasa agent SAME 2010, lockstep 57 OK,
kamoha 3835 SAME, agents cli 82/82, agent stack OK, switchman 1499 SAME.

Group 13B (**Fixed in Rust (2026-12-25)**): `UB-116.patch`
(boolean_mvbdu.ml/.mli, line-neutral), `UB-116.json` `"patched_kasa": true`,
strict against `runs/11/patched-ub116/bin` (KASA_PATCHES = ... UB-128
UB-116; it also builds `oracle_kasa_mvbdu`, which `oracle_mvbdu.rs` takes
from there). DV-3 no longer emulated (DEVIATIONS.md): `UB-116.json` has one
rule, `accept` on gates `kasa_compare` / `kafuzz-kasa` with
`when_ocaml_run: Stack_overflow` and `unless_rust_run: Stack_overflow` (the
OCaml KaSa overflowed in a deep mvbdu recursion and the Rust KaSa, which has
no depth limit, did not): KNOWN(UB-116), not DIFF. `oracle_mvbdu.rs`: strict
against the patched oracle; against an oracle without the fix a difference on
a sequence that resumes a handler after work is KNOWN(UB-116) (44 of 900 on
the unpatched oracle), and an OCaml-only `Stack_overflow` is KNOWN(DV-3).
Checks (runs/11/ub116, 13B Rust vs patched-ub116): `kasa_reachability_oracle.sh`
sets 0-25 on integration + examples 0 DIFF; `kasa_compare.py` default
sources 2484 SAME / 0 DIFF; kafuzz KaSa seed 9940000 21200 runs identical,
0 DIFF (no OCaml `Stack_overflow`, so the DV-3 rule explained nothing);
`oracle_mvbdu.rs` 900 sequences 0 failures; OCaml reach of 13B alone
(patched-ub128 vs patched-ub116 KaSa, default, Full verbosity, local
traces, backdoor sets; 157 integration + 284 example + 300 kafuzz models,
def/dbg): 0 differences, as expected once the callers are fixed; gate all
green: release build and clippy 0 warnings, 99 test binaries 0 failures,
integration 159 / 264 OK, kasa cli 120 OK, kade compare OK, kasa agent SAME
2010, lockstep 57 OK, kamoha 3835 SAME, agents cli 82/82, agent stack OK,
switchman 1499 SAME, fuzz_regressions 20/20 under load. Rust KaSa cost of the fresh-table check: 76
example/integration models, 34.05 s vs 33.70 s for 13A (+1 %, two rounds).

Group 14 (**Fixed in Rust (2026-12-25)**): `UB-117.patch`
(matrices.ml l.690, no `__POS__`; `dev/oracle/oracle_kasa_numerical.ml` no
longer answers "loop" for the merges that looped) and `UB-119.patch`
(mat_inter.ml l.210/l.219, line-neutral), both `"patched_kasa": true` and
`"rules": []`: strict against `runs/11/patched-ub117/bin` (KASA_PATCHES =
... UB-116 UB-117 UB-119; it builds `oracle_kasa_numerical`, which
`oracle_numerical.rs` takes from there through `Oracle::spawn_kasa`).
`oracle_numerical.rs` against an oracle without the fixes: a merge that
loops answers "loop" on both sides (UB-117), a `mi` sequence that first
differs at or after a `solve_inf`/`solve_all`/`guard` is KNOWN(UB-119); its
new test `ub119_sequences_vs_oracle_kasa_numerical` (4 sequences whose
bounds the fix tightens) asserts equality with a patched oracle and a
difference with an unpatched one. Output reach: none. OCaml patched-ub116 vs
patched-ub117 KaSa (6 option sets on 157 integration + 284 example + 300
kafuzz models, and 3000 more kafuzz models by default): 0 differences, so
UB-119 tightens no corpus or fuzz model's counter ranges (only the random
register sequences of probe P119a); P119b (KaSim simulations vs the KaSa
counter ranges, 145 models with counters): 0 violations (UPSTREAM_BUGS.md
UB-119, and UB-150 found on the way).
Checks (runs/11/ub117, group 14 Rust vs patched-ub117):
`kasa_reachability_oracle.sh` sets 0-25 on integration + examples 0 DIFF;
`kasa_compare.py` default sources 2484 SAME / 0 DIFF (4 SKIP); kafuzz KaSa
seed 9940000 21210 runs identical, 0 DIFF (178 OCaml timeouts skipped); `oracle_numerical.rs` `mi` 2 x 3000
sequences 0 failures (248 merges that loop in the unpatched OCaml, compared);
gate all green (runs/11/ub117 build.sh / tests.sh / rest.sh, split in
parts under 1 h): release build and clippy 0 warnings, 100 test binaries 0
failures, fuzz_regressions 20/20 under load, integration 159 and with Rust
KaSa 264 OK, kasa cli 120 OK, kade compare OK (2879 cases; KNOWN UB-15 1,
UB-142 47), kasa agent SAME 2010, lockstep 57 OK, kamoha 3835 SAME, agents
cli 82/82, agent stack OK, switchman 1499 SAME (4 of them after a timeout).

Group 15 (**Fixed in Rust (2026-12-25)**): `UB-135.patch`
(affine_combinations.ml l.72, line-neutral), `UB-136.patch`
(lKappa_group_action.ml l.611 line-neutral, its .mli comments, and a
per-call copy in symmetries.ml `check_invariance_gen`, +1 line where no
`__POS__` follows) and `UB-137.patch` (kade_backend.ml l.17, line-neutral).
UB-135 and UB-136 are `"patched_kasa": true` (KASA_PATCHES of
`runs/11/patched-ub135/bin` = ... UB-117 UB-119 UB-135 UB-136; it builds
`oracle_kasa_symmetries`); all three carry a KaDE hook rule (`UB-135.py`,
`UB-136.py`, `UB-137.py` via `patched_kade.py`, kade_compare and kafuzz's
KaDE mode; UB-137 is KaDE only). `oracle_symmetries.rs` against an oracle
without the fixes: a differing run on a model with a subtraction in a rule
rate is KNOWN(UB-135), a trace run whose results equal the oracle's is
KNOWN(UB-136). UB-137: the unpatched OCaml KaDE dies with
`Invalid_argument "index out of bounds"` on `kasa_cli_models/ub137.ka`
(probe P137); per the 2026-12-25 policy the Rust KaDE is not made to crash,
and the hook explains the OCaml exit 2 with the patched KaDE's artifacts.
Output reach: UB-135 changes no corpus or kafuzz model (P135: OCaml
patched-ub117 vs patched-ub135 KaSa `--compute-symmetries`, 3 option sets,
157 integration + 141 example + 802 kafuzz/symmetry models: no symmetry line
differs; only the constructed `ub135.ka`, whose wrong `{x,y}` symmetry
disappears); UB-136 changes only `--debugging-mode` traces with symmetries
(non-trace runs identical to the unpatched oracle). Checks
(runs/11/ub135, group 15 Rust vs patched-ub135):
`kasa_symmetries_oracle.sh` (500 random symmetric + 200 kafuzz models + the
corpus symmetries models + `ub135.ka`/`ub135sym.ka`, 5688 runs) 0 failures;
against the unpatched oracle 16 KNOWN(UB-135) (the two models), 411
KNOWN(UB-136), and 8 failures, all on kafuzz model case9500143, where the
unpatched OCaml raises `Internal_Error` compiling the rules (an older bug
the patched set fixes, not group 15); `kasa_reachability_oracle.sh` sets 0-25
on integration + examples 0 DIFF (set 22, `--compute-symmetries`: 157 + 282 SAME, 2 SKIP); `kasa_compare.py` default sources 2484 SAME / 0 DIFF (4 SKIP); kafuzz KaSa seed 9940000 21200 runs identical, 0 DIFF (178 OCaml timeouts skipped); KaSa CLI cases against the unpatched OCaml (no patched oracle): the expected 7 differ (`c15-ub135`, `c15-ub135-dbg`, the symmetry trace cases `c15-ub135sym-dbg`, `c8d-sym*-dbg`, and the group 13 `c13-bd-all-high-dbg`), `c15-ub135sym` is identical; gate all green (runs/11/ub135 build.sh / tests.sh / rest.sh, parts under
1 h): release build and clippy 0 warnings, 101 test binaries 0 failures
(244 tests), fuzz_regressions 20/20 under load, integration 159 and with Rust
KaSa/KaDE 264 OK, kasa cli 124 OK (the 4 new `c15-*` cases included), kade
compare OK (2884 cases; KNOWN UB-15 1, UB-142 47, UB-135 2 = the
`--with-symmetries` cases of `ub135.ka`, UB-137 37 = 3 cli cases and 34
cases of 6 kafuzz models out of 300 whose unnamed rules print a binding type
with the wrong agent; UB-136 explained nothing: no KaDE trace case with
symmetries), kasa agent SAME 2010, lockstep 57 OK, kamoha 3835 SAME, agents
cli 82/82, agent stack OK, switchman 1499 SAME (4 after a timeout).

Group 16 (**Fixed in Rust (2026-12-25)**): `UB-143.patch`
(symmetry_interface.ml l.486, line-neutral: `Symmetry_interface.apply`
applies the rule to `Edges.copy mix`). KaDE only: `UB-143.json` has one
hook rule (`UB-143.py` via `patched_kade.py`, kade_compare and kafuzz's
KaDE mode); combined patched oracle `runs/11/patched-ub143/bin` (PATCHES
... UB-137 UB-143, `only/UB-143/KaDE`; KASA_PATCHES unchanged). The
unpatched OCaml KaDE dies with the edges.ml line 664 assertion (exit 2, no
ODE file) where a unary-rate rule embeds twice into one species; per the
2026-12-25 policy the Rust KaDE writes the ODE file and the hook explains
the OCaml crash with the patched KaDE's artifacts. Harness: when the
hook's patched OCaml run times out, a case with unexplained differences is
skipped as "patched OCaml timeout" in kade_compare.py and, new, in kafuzz's
KaDE mode (with the fix some crashing runs build big networks: of the 34
round-2 runs, 9 time out at 60 s in the patched OCaml; on a loaded node the
Rust KaDE finished 2 of them, case5310 runs 0 and 2, before the patched
OCaml did). Checks (runs/11/ub143): kafuzz `kade-recheck` of the 34
round-2 divergences (runs/9/O/round2/kfz): vs the unpatched OCaml with the
hook 25 KNOWN(UB-143), 9 SKIP (patched OCaml timeout; on the first run, before the skip rule covered a finished Rust run, case5310 runs 0 and 2 were DIFF); strict (KNOWN_DIFFS=0) 34 DIFF; vs the patched OCaml 25
identical, 9 SKIP (OCaml timeout); `kade_compare.py --sources cli` vs the
unpatched OCaml: SAME 112, KNOWN 8 (UB-135 2, UB-137 3, UB-143 3: the new
`ub143.ka` / `ub143b.ka` cases); `cargo test -p kade` 5 passed, clippy 0.
Reach (unpatched OCaml vs `only/UB-143/KaDE`, kafuzz KaDE seeds
5000.. = round 2, 1093 models, strict): 34 runs differ, exactly the round-2
divergences (17 models, all the assertion), 3139 identical, 106 OCaml
timeouts. Gate all green (runs/11/ub143 build.sh / tests.sh / rest.sh,
parts under 1 h): release build and clippy 0 warnings, 102 test binaries 0
failures (246 tests), fuzz_regressions 20/20 under load, integration 159
and with Rust KaSim/KaStor/KaSa/KaDE 264 OK, kasa cli 124 OK, kade compare
OK (2887 cases: integration SAME 67, cli SAME 112 KNOWN 8, fuzz SAME 2369
KNOWN 92 SKIP 239; KNOWN UB-15 1, UB-135 2, UB-137 37, UB-142 47, UB-143 13
= 3 cli cases and 10 cases of one kafuzz model out of 300, fuzz-00167),
kasa agent SAME 2010, lockstep 57 OK, kamoha 3835 SAME, agents cli 82/82,
agent stack OK, switchman 1499 SAME (4 after a timeout). The gate's
kade_compare ran before the skip rule was widened (that change only turns
DIFF into SKIP; it found no DIFF). Stray: the tests part left an empty
`rust/crates/kappa-mvbdu/output/profiling.html` (a test of that binary
running in the package directory; seen once, removed).

Group 18 (**Fixed in Rust (2026-12-25)**): `UB-140.patch`
(`list_util.ml`: tail-recursive `smart_map`, `smart_filter`,
`fold_right_map`; not line-neutral, no `__POS__` in the file). Every tool
links it, so every binary of `runs/11/patched-ub140/bin` holds it
(patched-ub143 set + UB-140; `"patched_kasa": true`, KASA_PATCHES ... UB-136
UB-140); the gates comparing Rust with these patched binaries (KaSim,
KaStor, the agents, KaSa and its stage oracles, the KaDE hooks' reruns)
staying identical checks that the patch changes no result. The DV-4
emulation is removed from Rust (DEVIATIONS.md, DV-4). Registry: one
`accept` rule for the OCaml-only stack overflow (gates kasa_compare,
kafuzz-kasa, kade_compare, kafuzz-kade; `when_ocaml_run: exception
Stack.overflow`, `unless_rust_run: Stack.overflow`) -> KNOWN(UB-140);
kade_compare.py and kafuzz's KaDE mode now give the hooks `ocaml_run` and
`rust_run` (stdout + stderr of each side), as the KaSa gates do.
`dev/oracle/kade_dv4_probe.sh` reports an OCaml-only `Stack overflow` as
KNOWN(DV-4) and anything else that differs as DIFF. Checks (runs/11/ub140):
OCaml-side check of the three functions (ocheck: old vs new
`list_util`, order, sharing, 10^6 elements) 0 failures; probe P18 (KaSa and
KaDE on big_1 and DNA ladders: patched OCaml = Rust everywhere it finishes,
DEVIATIONS.md DV-4); `kade_dv4_probe.sh` vs the patched OCaml 8/8 SAME, vs
the unpatched OCaml 2 SAME + 6 KNOWN(DV-4); `kasa_reachability_oracle.sh`
sets 0-25 on integration + examples 0 DIFF (set 22: 2 SKIP as before);
`kasa_compare.py` default sources 2484 SAME / 0 DIFF (4 SKIP); kafuzz KaSa
seed 9940000 21200 runs identical, 0 DIFF (178 OCaml timeouts). Gate all
green (runs/11/ub140 build.sh / tests.sh / rest.sh, parts under 1 h, every
OCaml tool from patched-ub140): release build and clippy 0 warnings, 104
test binaries 0 failures (248 tests, incl. `ub140_smart_map` 9 s and
`kade` `ub140` 17 s), fuzz_regressions 20/20 under load, integration 159
and with Rust KaSim/KaStor/KaSa/KaDE 264 OK, kasa cli 124 OK, kade compare
OK (2887 cases, the same verdicts as group 16; UB-140 explained nothing),
kasa agent SAME 2010, lockstep 57 OK, kamoha 3835 SAME, agents cli 82/82,
agent stack OK, switchman 1499 SAME (4 after a timeout), no stray files.

### Patched agents (UB-144/UB-145, UB-146, UB-147) and the agents' rules (UB-151, UB-152)

Group 17 (**Fixed in Rust (2026-12-25)**): `UB-144.patch`
(kfiles.ml: `check_slot`, position and slot checked before any side effect;
also UB-145, whose entry is `patch_of: UB-144`), `UB-146.patch`
(kamoha_mpi.ml and kappaswitchman_mpi.ml: `current_id := None` per message,
line-neutral) and `UB-147.patch` (public_data.ml: `of_json` in the `to_json`
order, line-neutral), with `"rules": []`: KaMoHa and KappaSwitchman are in
`PATCHED_SIM_TOOLS`, so kamoha_compare, switchman_compare and
agents_cli_compare compare strictly against `runs/11/patched-ub144/bin`
(patched-ub140 set + the three patches). The rest of DV-5 is removed
(DEVIATIONS.md, DV-5); two OCaml behaviours stay unpatched and get rules:

- `UB-151.json` (huge file positions; the OCaml slot array is dense): gate
  `kamoha_compare`, cases `scripted-huge*`, `when_ocaml_run:
  Out_of_memory` -> accept. kamoha_compare.py now passes `ocaml_run` (the
  OCaml answers, rest and stderr; batch: stdout and stderr) to the
  registry. Its `SKIP(oom)` class is gone (it hid the former DV-5 item 3,
  which was UB-3: the patched oracle answers those sessions).
- `UB-152.json` (a missing agent binary; the OCaml switchman races with the
  `SIGCHLD`): gate `agents_cli_compare`, cases `dir:*`, hook `UB-152.py`:
  the expected Rust artifacts are a `kamoha agent has died` refusal for
  every request of the case's input (`ctx["input"]`, now passed by the
  gate), an empty stderr and exit 0. Used only when none of the up to 60
  OCaml runs equals Rust's output. The old acceptance of Rust's `SIGPIPE`
  death ("DV-5") is removed.

Reach (OCaml vs OCaml, strict, seed 1111, runs/11/ub144/reach): UB-146 alone
(patched-ub140 vs ub140 + UB-146) KaMoHa 5 / 3844 sessions, switchman 1 /
1460; UB-144 + UB-145 (+ UB-147 in the switchman) KaMoHa 472 / 3844 (461 of
2000 random sessions: 200 with a negative position, 261 through taken slots
only), switchman 111 / 1460 (22 with `fwd`/`bwd` differences, UB-147).
Gate (runs/11/ub144 build.sh / tests.sh / rest1.sh / rest2.sh, PBS 348817, 348835, 348836, 348837, every part under 1 h, `KNOWN_DIFFS_PATCHED_BIN` = runs/11/patched-ub144/bin): release build and clippy 0 warnings; 105 test binaries 0 failures (252 tests); fuzz_regressions 20/20 under load; integration 159 OK and 264 OK with the Rust KaSim/KaStor/KaSa/KaDE; kasa cli 124 OK; kade compare integration SAME 67, cli SAME 112 KNOWN 8, fuzz SAME 2369 SKIP 239 KNOWN 92 (UB-15 1, UB-135 2, UB-137 37, UB-142 47, UB-143 13), DIFF 0; kasa agent SAME 2010; lockstep 57 OK; kamoha 3841 SAME + 3 KNOWN(UB-151) (huge0-2) of 3844; agents cli 81/82 identical + 1 KNOWN(UB-152) (`dir:KaMoHa,KaSimAgent`: OCaml answered the first request in its runs); agent stack (all-Rust) direct 453/453, switchman 39/39, tests/kappy OK, malformed 540/540, AST mutants 2000/2000 x 2; switchman 1496 SAME + 3 SAME(timeout) of 1499; no stray files (`kappa-mvbdu` tests now work in a temporary directory).

### Patched KaSim fixes of batch b1 (UB-16, UB-19, UB-150, UB-20, UB-21, UB-22, UB-24)

**Status: Fixed in Rust (2026-12-25).** One patch per bug,
each entry with `"oracle_patch"` and `"rules": []`, i.e. compared **strictly
against the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN`:

- `UB-16.patch` (lKappa_compiler.ml, one line): `$SPECIES_OF` file name
  pieces in order.
- `UB-19.patch` (snapshot.ml): `counter_value` iterative with a visited set
  (`Internal_Error "Cyclic chain of counter agents"`); `UB-150.patch`
  (snapshot.ml, applied after UB-19.patch): snapshot/species counters are
  the chain length plus the declared minimum.
- `UB-20.patch` (kappa_printer.ml, one line): tokens of boolean
  expressions printed `|t|`, not `||t||`.
- `UB-21.patch` (generic_rule_interpreter.ml): the negative-activity error
  names rule `id / 2`, "Activity"/"Unary activity".
- `UB-22.patch` (generic_rule_interpreter.ml, state_interpreter.ml): three
  warnings take the time/event when they are emitted, not when the CLI
  flushes its warning buffer.
- `UB-24.patch` (evaluator.ml, one line): interactive interventions compare
  the contact map's link sets, not its entries physically.

All but UB-19/UB-150 are line-neutral (snapshot.ml has no `assert` or
`__POS__`), so the `Assertion failed` locations that Rust reproduces do not
move. KaSim, KaStor and the agents come from the patched directory through
`patched_bin.sh` and kafuzz (nothing new to wire); the Layer-2 tests that
read `$KNOWN_DIFFS_PATCHED_BIN/kappa_oracle` (kappa-grammar `oracle_compile`,
`oracle_lkappa_compiler`, `oracle_compiled_json`; kappa-sim `oracle_printers`)
compare with the patched printers and compiler. `kappa-sim/tests/oracle_edges.rs`
keeps the unpatched `kappa_oracle` and leaves the species/snapshot ops on a
cyclic counter chain (UB-19) out of its oracle sequences. `fuzz_regressions`
case 09 needs UB-21 (`"patched_oracle": "UB-21"`). Lockstep reference
unchanged (no trajectory changes). Current combined patched oracle:
/data/fengs/kappa-hpc/runs/11/patched-b1/bin (patched-ub144 set + the seven
patches); gate template runs/11/b1/{build,tests,rest1,rest2}.sh.

Reach (patched-ub144 vs patched-b1 OCaml, strict): integration 3 of 159
tests (`cflows/abc` error.log: UB-22; `compiler/counters_everywhere`,
`compiler/counters_signature_with_contact_map` counter_perturbation.ka:
UB-150), examples 0 of 202 runs, interactive sessions 63 of 124 (62 UB-21,
`m_bond` UB-24), kafuzz (KaSim mode, 1500 models from seed 7210000, 3172 runs): 480 runs differ, every one explained by the batch (runs/11/b1/classify.py: UB-20 153 runs / 68 models, UB-16 157 / 101 (with `trace.json`, which holds the compiled intervention), UB-22 109 / 56, UB-150 98 / 50, UB-21 71 / 33; none unexplained). Of these, the kafuzz reach of each bug is quoted in its UPSTREAM_BUGS.md entry. Split gate runs/11/b1 ({build,tests,rest1,rest2}.sh, PBS 349268, 349276, 349273, 349274, every part under 1 h, `KNOWN_DIFFS_PATCHED_BIN` = runs/11/patched-b1/bin): release build and clippy 0 warnings; 107 test binaries 0 failures (261 tests); fuzz_regressions 20/20 under load; integration 159 OK and 264 OK with the Rust KaSim/KaStor/KaSa/KaDE; kasa cli 124 OK; kade compare fuzz SAME 2369 SKIP 239 KNOWN 92, DIFF 0; kasa agent SAME 2010; lockstep 57 OK; kamoha 3841 SAME + 3 KNOWN(UB-151); agents cli 80/82 identical + 2 KNOWN(UB-152) (timing-dependent OCaml side, as before); agent stack (all-Rust) direct 453/453, switchman 39/39, tests/kappy OK, malformed 540/540, AST mutants 2000/2000 x 2; switchman 1496 SAME + 3 SAME(timeout); no stray files.

### Patched KaStor fixes of batch b2 (UB-33, UB-34, UB-38, UB-39, UB-63, UB-64, UB-65, UB-68, UB-72, UB-75, UB-77, UB-78, UB-79)

**Status: Fixed in Rust (2026-12-25, 21b04e4a2).** One patch per bug,
each entry with `"oracle_patch"` and `"rules": []`, compared **strictly
against the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN`:

- `UB-33.patch` (trace.ml): `fold_trace` and `get_headers_from_file` read
  the top-level fields in any order (a `trace` before `model` is buffered);
  a field given twice, a missing `model`/`trace` and a non-array `trace`
  are errors with their own texts.
- `UB-34.patch` (storyProfiling.ml): the "Interrupted" cell on the
  profiler.
- `UB-38.patch` (exception_without_parameter.ml): `Scanf.Scan_failure(`,
  `Stream.Error(` ... `)`.
- `UB-39.patch` (graph_json.ml): "Not a correct linestyle".
- `UB-63.patch` (causal.ml): story depth is the largest event depth.
- `UB-64.patch` (dag.ml): `Graph_conversion` closed on an empty grid.
- `UB-65.patch` (causal.ml): one `Build_configuration` task per call
  (removes 7 lines after the file's only `assert`).
- `UB-68.patch` (kappa_instantiation.ml): `Init` steps with `Bind`/`Remove`
  are split by the created agents they mention.
- `UB-72.patch` (propagation_heuristics.ml): readable error messages.
- `UB-75.patch` (utilities.ml): `Neutral` stages keep the trace's
  ambiguity flag (fewer `alpha-conversion` steps on stdout).
- `UB-77.patch` (KaStor.ml): a bad `-format` value is an `Arg.Bad` usage
  error.
- `UB-78.patch` (KaStor.ml after UB-77.patch, agent_args.ml,
  kasim_args.ml): a second trace file is an `Arg.Bad` usage error,
  "delimiter", the `--time-independent` help text.
- `UB-79.patch` (kastor_mpi.ml): `CONFIG` keeps the levels in force for
  missing keys; a non-boolean is a `Json_error`.

UB-38 and UB-78 say `"patched_kasa": true` (KaSa and KaSaAgent print the
changed texts). UB-66 (Rust only: the dead statistics block is deleted) has
no entry: it changes no output. All patches but UB-33, UB-65 and UB-79 are
line-neutral; trace.ml and kastor_mpi.ml have no `assert` or `__POS__`.
KaStor, KaSim and the agents come from the patched directory through
`patched_bin.sh` and kafuzz; `dev/oracle/interactive_compare.sh` now passes
its OCaml directory through `patched_bin.sh` too (the Rust KaSim runs next to
OCaml's KaStor there). The KaStor Layer-2 tests (`oracle_trace`,
`oracle_kastor`, `oracle_cflow`, `oracle_heuristics`, `oracle_blackboard`,
`oracle_causal`, kastor `compare_ocaml`) already use the patched oracles of
`$KNOWN_DIFFS_PATCHED_BIN` (they need it, as for UB-61/UB-62). `build_patched.sh`
now also builds `oracle_infra`, which `kappa-params/tests/oracle_params.rs`
(UB-34, UB-38) and `kappa-logging/tests/oracle_graph.rs` (UB-39) use when
`PATCHES` lists the UB; with the unpatched one they skip (counted) the
affected values/rounds or map the text back. Current combined patched
oracle: /data/fengs/kappa-hpc/runs/11/patched-b2/bin (patched-b1 set + the
13 patches); gate scripts runs/11/b2/{build,tests,rest1,rest2}.sh.

Reach (patched-b1 vs patched-b2 OCaml, strict): integration 26 of 159 tests
(`cflows/*` `LOG`: one or two `- alpha-conversion` lines less, UB-75; no
story, `*_Summary.dat` or other file changes, so UB-63 has no reach on the
corpus), examples 0 of 202 runs, interactive sessions 0 of 124, kafuzz
KaSim mode 0 of 3228 runs (1500 models from seed 7220000; KaStor's progress
output is masked, stories unchanged), `agents_cli_compare.py` 31 of 82
(every `--delimiter` error case, UB-78). Probes runs/11/b2/probes (22
cases): all the bug cases change as intended; Rust = patched-b2 on all 22.
`kasim/tests/non_utf8.rs` (KaSim usage message) now takes the patched KaSim
when `PATCHES` lists UB-78 (else it maps the text back). Checks and gate
numbers: UPSTREAM_BUGS.md, after UB-79.

### Patched KaStor fixes of batch b3 (UB-53, UB-54, UB-55, UB-56, UB-57, UB-58, UB-59, UB-67, UB-70, UB-71)

**Status: Fixed in Rust (b3, 8773dd929).** One patch per bug or per
coupled group, each entry with `"rules": []`, compared **strictly against
the patched OCaml** of `$KNOWN_DIFFS_PATCHED_BIN`; all patches line-neutral
and applied in this order:

- `UB-54.patch` (blackboard_generation.ml, UB-54 + UB-57): the created
  agents' block of `add_step_strong` returns only the blackboard, so the
  step counter goes on from the caller's `step_id`; `creations_recorded`
  decides the rigid block's actions. `UB-57.json`: `patch_of` UB-54.
- `UB-53.patch` (blackboard_generation.ml, UB-53 + UB-55 + UB-56): the
  created agents keep `pre_fictitious_list`; one list is threaded through
  the substitution events; each mutex is consed once. `UB-55.json`,
  `UB-56.json`: `patch_of` UB-53.
- `UB-58.patch` (blackboard_generation.ml): `finalize` computes the event
  levels also when there is no fictitious wire.
- `UB-59.patch` (blackboard.ml): the unresolved-event counters count the
  events `0 .. n - 1`.
- `UB-67.patch` (pseudo_inverse.ml): `cut` recycles the column of every
  agent its events mention.
- `UB-71.patch` (generic_branch_and_cut_solver.ml, UB-71 + UB-70):
  `n_branch + 1`; no `FAIL_*.sxw` dump. `UB-70.json`: `patch_of` UB-71.

UB-60, UB-73, UB-74 and UB-76 (Rust only, output-neutral) have no entry.
The step patches were built one by one (runs/11/patched-b3a = patched-b2 +
UB-54, patched-b3b = + UB-53, patched-b3c = + UB-58, patched-b3 = + UB-59,
UB-67, UB-71) to attribute every difference. Current combined patched
oracle: /data/fengs/kappa-hpc/runs/11/patched-b3/bin (patched-b2 set + the
6 patches); gate scripts runs/11/b3/{build,tests,rest1,rest2}.sh.

Reach (each step oracle against the previous one, strict): KaStor CLI on
720 traces (runs/11/ub61/cmp/causal161.txt, 120 traces, and
runs/11/b3/small600.txt, 600; `--none`, `--weak`, `--strong`, 60 s and
6 GB per run): 0 story differences for every step (b2 -> b3a -> b3b -> b3c
-> b3) and for Rust against patched-b3, at every level, where both runs
finish; the only effect is that weak compression of the `nasty` traces
(12 runs) finishes from patched-b3c on (UB-58; two of them still had no
story after 25 min without it). Integration (KaSim + KaStor, patched-b2 vs
patched-b3): 0 of 159 tests. kafuzz story mode (1500 models from seed
7220000, 3268 runs): 3185 identical, 82 skipped, 1 difference (case
7220906, `story_Weakly_Summary.dat`: occurrences split differently between
two stories); the same case differs between Rust and patched-b3 and between
two runs of the same OCaml binary, and is identical in 6 of 6 runs (3 OCaml
patched-b3, 3 Rust) run alone: time-dependent story grouping (kafuzz ran it
without `--time-independent`), not b3. Layer-2 against the old oracle
(patched-b2; l2list.txt, 36 traces): `oracle_blackboard` 409 of 665 runs
fail (`import.print` 185, `ops` 113, `pre.levels` 92 (UB-58), `pre.print`
19), `heuristics_vs_ocaml` 105 of 230 (`n_branch` 101 (UB-71), counters 4),
`kfun_match` 4 of 540 (UB-67: columns left in the shared map); against
patched-b3 all 0. Strict Rust vs patched-b3: the same corpus, kafuzz story
mode 3185 identical, 1 time-dependent difference (above), Layer-2 0
failures.
Split gate runs/11/b3: green (numbers in UPSTREAM_BUGS.md, "Batch b3
checks").

### Patched KaSa fixes of batch b4 (UB-83, UB-100, UB-102, UB-105, UB-106, UB-107, UB-108, UB-109, UB-110, UB-118, UB-123, UB-125, UB-127, UB-129, UB-149)

**Status: Fixed in Rust (b4, 18b3c5336).** One patch per bug, each entry
with `"patched_kasa": true` and `"rules": []`: the KaSa side of every gate
(kasa_compare, kasa_cli_compare, kasa_agent_compare, integration, the
reachability oracle, kafuzz kasa, the `oracle_kasa_*` stage tests) runs
the patched OCaml KaSa of `$KNOWN_DIFFS_PATCHED_BIN` (its `KASA_PATCHES`
lists them) and compares **strictly**. Applied in this order, all
line-neutral except `UB-118.patch` (octo.ml has no `__POS__`):

- `UB-83.patch` (prepreprocess.ml): the prefix of an edit rule is the
  longest common prefix of its flattened sides.
- `UB-100.patch` (preprocess.ml): `translate_view` tests the dead states
  too.
- `UB-102.patch` (print_cckappa.ml): `+oo` for a removed counter's bound.
- `UB-105.patch` (quark.ml, algebraic_construction.ml; UB-105 + UB-106):
  `mixtures_of_alg_expr` (polarity walk), `scan_var` over the positive and
  negative instances; the Medium and High maps check each instance of a
  composite variable (agent type guard; negative instances against the
  other side of the rule); `get_var error v`. `UB-106.json`: `patch_of`
  UB-105.
- `UB-107.patch`, `UB-108.patch` (algebraic_construction.ml): no `False`
  escapes `check_interface`; the dead/dead case returns `deal_with`.
- `UB-109.patch` (local_influence_map.ml): `distance_prev` for `neg_bwd`.
- `UB-110.patch` (ode_fragmentation.ml, stochastic_classes.ml): the
  printers' error logs are kept.
- `UB-118.patch` (octo.ml): the matrices on the logger.
- `UB-123.patch` (agent_trace.ml): no `DISTRIB` dump.
- `UB-125.patch`, `UB-127.patch` (export.ml): the High map's analysis log;
  the SCC decomposition without the extra empty component.
- `UB-129.patch` (side_effects_domain.ml), `UB-149.patch`
  (parallel_bonds.ml): the side-effect trace; no pair of bonds on one site.

UB-130 is not in the set: its proposed fix makes the pairs-of-bonds
analysis unsound (UB-154); the withdrawn patch is in runs/11/b4/withdrawn.
The step oracles runs/11/patched-b4a (= patched-b3 + UB-83, UB-100,
UB-102), patched-b4b (+ UB-105, UB-107, UB-108, UB-109, UB-110) and
patched-b4c (+ UB-118, UB-123, UB-125, UB-127), then patched-b4 (+ UB-129,
UB-149) attribute each difference; gate scripts
runs/11/b4/{build,testsA,testsB,rest1,rest2}.sh (the tests part split in
two: `oracle_influence` alone takes about 38 min). Reach and gate numbers:
UPSTREAM_BUGS.md, "Batch b4 checks".

### Patched fixes of batch b5 (UB-41..UB-51, UB-82, UB-101, UB-103, UB-111..UB-113, UB-115, UB-133, UB-134, UB-139, UB-153)

**Status: Fixed in Rust (b5, 6aa0f8d19).** Every entry has `"rules": []`
and compares **strictly** against `$KNOWN_DIFFS_PATCHED_BIN`; all patches
are line-neutral. With `"patched_kasa": true` (KaSa, KaSaAgent and the
`oracle_kasa_*` stage tests use the patched KaSa):

- `UB-41.patch` (int_storage.ml; `UB-42..45.json` are `patch_of` UB-41):
  `expand_and_copy` keeps every key and logs a negative size, `fold2` over
  the larger storage, `Quick_key_list.free` updates the key list, the
  key-list folds thread their log and walk in insertion order.
- `UB-46.patch` (setMap.ml, map_wrapper.ml, dynamic_contact_map_domain.ml;
  `UB-47..49.json` are `patch_of` UB-46): `Map.remove` of a missing key is
  logged, `Set.diff` is symmetric (the dynamic contact map, which wants the
  new bonds, calls `Set.minus`), `map2` keeps the right subtree's log,
  `Proj2` overwrites. KaDE `--with-symmetries` reaches the KaSa
  preprocessing, where the unfixed OCaml KaDE died on the `Failure`
  (exit 2): `UB-46.json` has a KaDE rule with the hook `UB-46.py` (as the
  other KaDE fixes: the Rust artifact must equal the combined patched
  KaDE's, `only/UB-46/KaDE` attributes it).
- `UB-50.patch` (dictionary.ml): `unsafe_allocate` unstabilizes.
- `UB-51.patch` (misc_sa.ml): `inter_list` in increasing order.
- `UB-82.patch` (print_ckappa.ml), `UB-101.patch` (preprocess.ml),
  `UB-103.patch` (quark.ml), `UB-115.patch` (covering_classes_main.ml),
  `UB-133.patch`, `UB-134.patch` (views_domain.ml): output-neutral on the
  corpus.
- `UB-111.patch` (mvbdu_algebra.ml, mvbdu_wrapper.ml; `UB-112.json`,
  `UB-113.json` are `patch_of` UB-111): `width`, `height`, the reverse
  renaming list (compared by the `oracle_mvbdu` fuzz).
- `UB-153.patch` (stochastic_classes.ml): no phantom site in the
  stochastic classes; the `dbgflow` cases lose the dump's errors.

`UB-139.patch` (int_inf.ml, counting_test.ml, sanity_test.expected) has
`"patched_kasa": false`: no KaSa command reaches the counting engine; the
Rust sanity test compares with the repository's `.expected` with its two
count lines replaced by the corrected 31.

The patched oracle also builds `oracle_toolset` now (ORACLES of
`build_patched.sh`): the Layer-2 tests `oracle_storage.rs`,
`oracle_setmap.rs` and `oracle_misc.rs` run it through
`oracle_client::patched_or_named` (UB-41, UB-46, UB-50); without a patched
oracle they fail, as the KaSa stage tests of batch b4. UB-104 is not in
the set: its proposed fix adds malformed influence-map arcs on 6 corpus
models (UPSTREAM_BUGS.md, UB-104); the withdrawn patch is in
runs/11/b5/withdrawn. Rust-only fixes (no OCaml output to compare or not
reachable by a gate): UB-52, UB-80, UB-81, UB-90, UB-114, UB-132, UB-138.
The step oracles runs/11/patched-b5a (= patched-b4 + UB-41, UB-46,
UB-50), patched-b5b (+ UB-51) and patched-b5c (+ UB-82, UB-101, UB-103,
UB-111, UB-115, UB-133, UB-134, UB-153), then patched-b5 (+ UB-139)
attribute each difference; gate scripts
runs/11/b5/{build,testsA,testsB,rest1,rest2}.sh. Reach and gate numbers:
UPSTREAM_BUGS.md, "Batch b5 checks".

### Patched fixes of batch b6 (UB-2, UB-10, UB-13, UB-17, UB-35, UB-36, UB-40; UB-11 long chains)

**Status: Fixed in Rust (b6, 08ed64bb9).** Every new entry has
`"rules": []` and compares **strictly** against `$KNOWN_DIFFS_PATCHED_BIN`;
the new patches are line-neutral:

- `UB-2.patch` (tools.ml): `pow64` by right-to-left square-and-multiply
  (`kappa_oracle`: `oracle_nbr.rs`).
- `UB-10.patch` (ast.ml; `"patched_kasa": true`): an `Absent` agent with a
  location is written `{"absent": LOC}`; `null` still reads
  (`oracle_ast_json.rs`, `oracle_parse.rs`, KaSaAgent).
- `UB-13.patch` (contact_map.ml): `of_yojson` inverts `to_yojson`. The
  `cc_build` command of `dev/oracle/kappa_oracle.ml` no longer assumes the
  reversing reader (it keeps the reader's result when it writes the input
  back), so the same oracle source serves the patched and unpatched builds.
- `UB-17.patch` (pattern.ml): the CC JSON carries `"nodes_by_type"` where
  the reader cannot rebuild the order (`oracle_pattern.rs` asserts every
  read-back navigation; KaSim/KaStor environment JSON of 125 corpus models
  gains the field, e.g. `cflows/cflows_json`'s `cflow_Weakly_env.json`).
- `UB-35.patch` (circular_buffers.ml), `UB-36.patch` (storyProfiling.ml):
  `oracle_infra` (`oracle_loggers.rs`, `oracle_params.rs`).
- `UB-40.patch` (graph_loggers.ml; `"patched_kasa": true`): a space between
  a DOT edge's label and style (`oracle_graph.rs`).

`UB-11.patch` is regenerated (not line-neutral; no `__POS__` or assert
after the changes): it also makes the counter-chain builders tail recursive
and appends the chains with `List.rev_append`, so the patched OCaml builds
the long chains the Rust port builds since its `MAX_CHAIN` emulation was
removed (UPSTREAM_BUGS.md, UB-11). No gate reaches such a chain, so no rule
accepts an OCaml-only `Stack overflow`. UB-37 has no entry (nothing to
change). Without a patched oracle the affected tests skip or map back and
count the cases (see the entries). Gate scripts
runs/11/b6/{build,testsA,testsB,rest1,rest2}.sh. Reach and gate numbers:
UPSTREAM_BUGS.md, "Batch b6 checks".

## Option alias substitution (UB-141)

Some fixes make an option behave exactly like another option does in the
unpatched OCaml tool. Then the gate needs no patched oracle: a registry entry
lists `"ocaml_argv_subst": [[FLAG, FROM, TO], ...]`, and
`known_diffs.ocaml_argv(args)` rewrites `FLAG FROM` to `FLAG TO` on the OCaml
side's argv only (kasa_compare.py, kafuzz KaSa mode); since the tools echo
their command line into their outputs, the compare then maps the exact
substituted argv string, and the option summary's `(default: VALUE)`, back to
the original in the OCaml outputs (`known_diffs.ocaml_undo`). UB-141: the fixed
`--counters-accuracy octagons`/`Octagons` is the unpatched `octo`.
`KNOWN_DIFFS=0` disables the rewrite (strict).

## Workflow for one fix

1. Fix the bug in Rust (UPSTREAM_BUGS.md "How to fix"); update the pinning
   test.
2. Run the affected gates on the inputs listed in the UB entry ("Gate
   impact"). Every new difference is a DIFF.
3. Inspect the differences; write `known_diffs/UB-<n>.json` with the
   narrowest rules that explain them (gate, case and artifact globs; a
   `normalize` or `hook` that computes the corrected output from OCaml's;
   goldens only when needed). Run `known_diffs.py validate`.
4. Rerun the gates: the cases must now be `KNOWN(UB-n)` and nothing else
   may differ. Commit the fix, the entry and its goldens together, and log
   the deviation (DEVIATIONS.md / PLAN.md); close the GitHub issue.
5. If OCaml is fixed upstream and the oracle rebuilt, delete the entry; the
   gates then report "explained nothing" until it is removed.

## Implementation

- `dev/oracle/known_diffs.py`: `load()`, `Registry.explain()`,
  `Registry.explain_all()`, `seq_items()` (session gates),
  `summary_lines()`, `label()`; CLI `check GATE CASE ARTIFACT OFILE RFILE`
  (prints the UB, exit 0 iff explained; `@missing` for an absent file),
  `active`, `list`, `validate`, `selftest`.
- Shell gates call `known_diffs.py active` once at start-up and `check`
  only on a difference, and only when the registry is active.

## Smoke test (PBS job 318492, 2026-12-22)

Same binaries (a snapshot of rust/target/release and the OCaml install),
HEAD versus new scripts, empty registry: identical stdout/summary for
kasa_cli_compare.sh (40 cases, OK 40), integration_compare.sh
(compiler/counters, counters_2_levels, counters_perturbation: OK 3),
kasa_compare.py and kade_compare.py `--sources cli` (SAME 59 / SAME 112;
results.jsonl differ only in the random temporary directory names in the
case arguments, as between two runs of the old script), agents_cli_compare.py
(82/82), kamoha_compare.py `--sources scripted` (SAME 14),
switchman_compare.py `--sources scripted` (SAME 4, SAME(timeout) 2);
kafuzz.py imports with an empty registry. `known_diffs.py selftest`: OK.

Positive tests (temporary registry via KNOWN_DIFFS_DIR, a "Rust" KaSa that
prints an extra line after `--version`, a "Rust" KaSim that appends a line to
its stdout): kasa_cli_compare reports `KNOWN(UB-999) version`, still fails
`version-help` (same change, not attributed), exit 1; `KNOWN_DIFFS=0`
restores strict mode; kasa_compare reports `KNOWN 1` (cli-003) and fails
cli-036 (unattributed); integration_compare reports `KNOWN    compiler/counters`
with `KNOWN(UB-998) DIFF .../LOG` and still `DIFF`/`REFFAIL` for
counters_2_levels.
