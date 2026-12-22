# Known differences: accepting the effect of fixed upstream bugs in the oracle gates

Status: mechanism implemented (`dev/oracle/known_diffs.py`); registry:
UB-142 (KaDE, hook on a patched OCaml KaDE; fixed in Rust, 7c8b2aa5a),
UB-148 (KaDE DOTNET groups, same patched-oracle hook; fixed in Rust,
2026-12-22). Both use the combined patched OCaml KaDE described in
"Patched KaDE oracle (several fixed UBs)" below.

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
    `workdir` for kafuzz; kade_compare also passes `rerun(binary)`, which
    runs another KaDE on the case in the same setup and returns its masked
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
| `integration_compare.sh` | yes | lines `KNOWN(UB-n) DIFF/RAWDIFF/STATUS/MISSING ...`; test line `KNOWN    KIND/TEST`; the REFFAIL check is skipped for a known file; final line `, KNOWN: k` |
| `kasa_cli_compare.sh` | yes | line `KNOWN(UB-n,...) NAME: UB-n:artifact ...`; final line `, KNOWN: k` |
| `dev/fuzz/kafuzz.py` (KaSim, kasa, kade) | yes | run verdict `known` (with `known`), `runs:` line gets `, k known (fixed UBs)`; not a divergence |
| `agent_compare.sh` (agent/diff.py, diff_sw.py, malformed.py, astfuzz.py) | no | per-request diffs live in five helper scripts; wire with `seq_items` when a KaSimAgent-visible UB is fixed (UB-25, UB-26) |
| `lockstep_*.sh`, `examples_compare.sh`, `interactive_compare.sh`, the `kasa_*_oracle.sh` stage oracles | no | trajectories and internal dumps: see "Patched oracle" below |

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
   (against core/), and build a *patched oracle* (`_build-ub/` with the
   patches of every fixed trajectory-changing UB applied).
2. Run lockstep, kafuzz and the integration gates against the patched
   oracle: the comparison is again strict (byte-identical), which is the
   strongest check that the Rust fix is the intended one.
3. Keep the unpatched oracle for the other gates; record in the entry
   `"oracle_patch": "UB-<n>.patch"` so that the gates' documentation and the
   CI know which oracle to use. (Not automated yet: building the patched
   oracle is a separate step of the bug-fix phase.)

Per-artifact rules remain the tool for output-only fixes (messages,
printers, JSON fields, KaDE expressions, KaMoHa answers).

### Patched KaDE oracle (several fixed UBs)

The KaDE fixes UB-142 and UB-148 are output-only, but the buggy OCaml
output loses information (`6*'k'/3` printed as `0`, an empty DOTNET group),
so their hooks take the expected artifact from an OCaml KaDE built with the
fix, rerun on the case by kade_compare.py (`ctx["rerun"]`). With more than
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
- Without the binary, or in a gate that passes no `rerun` (only
  kade_compare.py does; not kafuzz's KaDE mode nor integration_compare.sh
  yet), the hooks explain nothing.

Build (in a copy of the sources; the working tree is never patched):
`dev/oracle/known_diffs/build_patched_kade.sh OUT [UB-n ...]` (default: every
fixed entry with an `oracle_patch`) writes `OUT/bin/KaDE`, `OUT/bin/PATCHES`
and `OUT/bin/only/UB-n/KaDE`, from the copy `OUT/src` (dune builds there
incrementally). Current build (UB-142 + UB-148):
`/data/fengs/kappa-hpc/runs/11/patched/bin`; gates export
`KNOWN_DIFFS_PATCHED_BIN=/data/fengs/kappa-hpc/runs/11/patched/bin`.
Rebuild it whenever an entry with an `oracle_patch` is added or the oracle
sources change. The default directory (no env) is
`_build-ub/install/default/bin` under the repository root.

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
