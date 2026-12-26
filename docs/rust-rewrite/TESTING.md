# Testing the Rust tools: the gate suite and the upstream-fix workflow

This page is for people who change the Rust port. It covers four things:

- which checks ("gates") a change must pass;
- how the OCaml oracle, the patched oracle and the known-diff registry fit
  together;
- how to run the gates on the PBS cluster;
- how to fix an upstream bug.

For building and using the tools, see [rust/README.md](../../rust/README.md).
For the test strategy (layers 1–5), see [PLAN.md](PLAN.md) §4. The
individual harnesses are described in [ORACLE.md](ORACLE.md),
[LOCKSTEP.md](LOCKSTEP.md), [INTEGRATION.md](INTEGRATION.md),
[FUZZ.md](FUZZ.md), [AGENT.md](AGENT.md) and
[KNOWN_DIFFS.md](KNOWN_DIFFS.md).

## 1. What the Rust output is compared with

Every gate runs a Rust tool and an OCaml tool on the same input and
compares the masked bytes. Only values that also differ between two OCaml
runs are masked: uuids, dates, CPU times and version strings. The OCaml
side comes from one of three places:

| Oracle | Where | Used for |
|---|---|---|
| **Unpatched OCaml** | `_build/install/default/bin`, built with `dune build @install` in the opam switch `kappa-oracle` (OCaml 4.14.2; [ORACLE.md](ORACLE.md)). The Layer-2 module oracles are `dev/oracle/*.exe` (`dune build dev/oracle/<name>.exe`). | KaDE (with hooks), KaSa when the patched oracle's `KASA_PATCHES` is empty or missing, and everything no fixed bug touches |
| **Patched OCaml** | The OCaml sources plus the `oracle_patch` of every fixed upstream bug, built by `dev/oracle/known_diffs/build_patched.sh OUT` into `OUT/bin`. The gates find it through `KNOWN_DIFFS_PATCHED_BIN=OUT/bin`. | Fixes that change trajectories or stories: the OCaml KaSim, KaStor, KaSimAgent, KaMoHa and KappaSwitchman. Also the hooks of the KaDE fixes, and the patched Layer-2 oracles `kappa_oracle` (ValMap), `oracle_causal` (story table), the other KaStor oracles and `oracle_infra` (story profiling, exception texts, `Graph_json`; batch b2, 21b04e4a2). The current combined patched oracle is runs/11/patched-b6/bin (patches of batch b6 included: UB-2, UB-10, UB-13, UB-17, UB-35, UB-36, UB-40 and the regenerated UB-11.patch), final gate scripts runs/11/wrap/{build,testsA,testsB,rest1,rest2}.sh (copied from runs/11/b6; section 2). Batch b5 added the toolset oracle `oracle_toolset` (run by `oracle_storage.rs`, `oracle_setmap.rs` and `oracle_misc.rs`). KaSa, KaSaAgent and the KaSa stage oracles (`oracle_kasa_*`) only when `OUT/bin/KASA_PATCHES` lists a fix (registry `"patched_kasa": true`; since group 12). |
| **Known-diff registry** | `dev/oracle/known_diffs/UB-<n>.json` (with `.py` hooks and `.patch` files), read by `dev/oracle/known_diffs.py` | Output-only fixes. A difference is reported as `KNOWN(UB-n)` only when a rule of a fixed bug explains it. Any other difference still fails. |

Three switches control this:

- `KNOWN_DIFFS=0` turns the registry off (strict mode).
- With `KNOWN_DIFFS_PATCHED_BIN` unset, the gates compare with the
  unpatched OCaml. That is how the reach of a bug is measured: run
  unpatched OCaml against patched OCaml.
- `dev/oracle/known_diffs/patched_bin.sh OCAMLBIN DIR` builds a bin
  directory with the five simulation tools taken from the patched oracle,
  plus KaSa and KaSaAgent when its `KASA_PATCHES` lists a fix (the
  patched-KaSa path, KNOWN_DIFFS.md "Patched KaSa oracle"). The gates that
  take OCaml binaries as arguments use it (since group 12 also
  `kasa_cli_compare.sh` and `kasa_agent_compare.sh`). The KaSa stage
  oracles follow the same switch: `patched_bin.sh --kasa NAME DEFAULT`
  (kasa_reachability_oracle.sh), `known_diffs.patched_kasa_bin()`
  (kasa_compare.py, kafuzz KaSa mode), oracle-client `kasa_oracle_path`
  (the Rust stage-oracle tests).

The details are in [KNOWN_DIFFS.md](KNOWN_DIFFS.md).

**Current patched oracle** (final, batch b6, 08ed64bb9):
`/data/fengs/kappa-hpc/runs/11/patched-b6/bin`. Its `PATCHES` file lists
the 94 OCaml patches of the fixed bugs (the other fixed entries share a
patch with them, `"patch_of"`, or are Rust only or output-neutral). Its
`KASA_PATCHES` lists 41 of them: the KaSa gates use its KaSa, KaSaAgent
and KaSa stage oracles. `only/UB-n/KaDE` exists for the nine KaDE fixes
that the KaDE hooks attribute (UB-11, UB-15, UB-46, UB-135, UB-136,
UB-137, UB-142, UB-143, UB-148). The registry
(`dev/oracle/known_diffs/UB-*.json`) has 120 entries, all `"fixed"`.

**Current lockstep reference**:
`/data/fengs/kappa-hpc/runs/11/ub1/lockstep-ocaml-patched`. It was made
by the patched KaSim, with UB-18 and UB-1/UB-9. No later fix changed a
Tier-A trajectory, so it is still the reference.

Both paths change whenever a new fix is added (section 5).

## 2. The gate suite

Each change is tested by one gate run, split into five PBS jobs of under
an hour each. The current scripts are
`/data/fengs/kappa-hpc/runs/11/wrap/{build,testsA,testsB,rest1,rest2}.sh`
(the final gate of the rewrite; they are the batch b6 scripts with a
stricter stray check and one informational step). To make the gate for a
new change, copy the five scripts to a new run directory. Then change
`V=` (the output directory), `KNOWN_DIFFS_PATCHED_BIN` (in all four
test and comparison scripts), and the lockstep reference (`rest2.sh`).

### Part A: `build.sh` (about 2 minutes)

| Step | Checks |
|---|---|
| `cargo build --release` | The tree builds. The tests and the other parts use these binaries in `rust/target/release`. |
| `cargo clippy --release --all-targets` | No warnings. The workspace denies `unwrap`, `expect` and `panic` outside tests (`rust/Cargo.toml`, `rust/clippy.toml`). |
| `cargo test --release --no-run --message-format=json` | The tests compile. It writes `testbins.tsv` (executable, package directory, test name) for part B. |

### Part B: `testsA.sh` and `testsB.sh` (about 45 and 40 minutes)

Part B runs every test executable listed in `testbins.tsv`, each from its
package directory, as `cargo test` does. `testsB.sh` runs
`oracle_influence` alone (about 38 minutes); `testsA.sh` runs all the
others, eight at a time, and then runs `fuzz_regressions` 20 times on an
oversubscribed node (three busy loops per core), to show that case 08
(UB-29) does not depend on timing. Both export `KNOWN_DIFFS_PATCHED_BIN`:
the tests that compare with an OCaml behaviour changed by a fix take the
patched binaries or oracles from there (for example
`kasim/tests/fuzz_regressions.rs` case 11 (UB-18),
`kasim/tests/lockstep_tier_a.rs`, `kappa-ds/tests/oracle_collections.rs`
(UB-1/UB-9), `kappa-cflow/tests/oracle_causal.rs` and
`kastor/tests/compare_ocaml.rs` (UB-61/UB-62), the KaSa stage oracles,
`oracle_toolset`, `kappa_oracle` and `oracle_infra`). Without it they
compare with the unpatched OCaml and skip, or map back, the cases a fix
changes.

The scripts report the number of binaries with a non-zero exit and the
total passed and failed. Last run: see "Last green run" below.

The test suite contains:

- unit and property tests;
- the Layer-2 module oracles (each test starts `dev/oracle/*.exe`, or
  its patched copy);
- the KaSa stage oracles on the corpus;
- `lockstep_tier_a` and `integration_tier_a`;
- `fuzz_regressions` (the minimised fuzz divergences in
  `rust/tests/fuzz_regressions/`);
- the regression tests of the fixed upstream bugs (`ub*_*.rs`), each
  checked to fail on the unfixed code.

### Part C: `rest1.sh` and `rest2.sh` (about 25 and 30 minutes)

Part C can run at the same time as part B, once part A is done. Every
step compares OCaml with Rust.

| Step | What it compares |
|---|---|
| `integration_compare.sh $O $B OUT simulation compiler boolean_parameters cflows trace_analysis kade kasa_preprocessing` | The upstream integration tests, with the Rust KaSim and KaStor. Every output file, stdout, stderr and exit status, plus the `.ref` check ([INTEGRATION.md](INTEGRATION.md)). |
| The same with `RUST_TOOLS="KaSim KaStor KaSa KaDE" KASA_KINDS="..."` and the KaSa kinds | The same, with every tool in Rust |
| `kasa_cli_compare.sh $O $B OUT` | KaSa command lines: help, option errors, output files |
| `kade_compare.py --sources integration,cli,fuzz --fuzz 9810000:300` | The whole KaDE binary: integration commands, CLI cases (including Latin-1 and other non-UTF-8 names), 300 kafuzz models in every backend; the KaDE fixes through the hooks (`KNOWN(UB-n)`) |
| informational: `integration_compare.sh $O $O OUT ...` without the patched oracle | The upstream `.ref` files against the **unpatched** OCaml (both sides OCaml): which `.ref` files the unpatched suite itself does not match (section "Upstream `.ref` files") |
| `kasa_agent_compare.sh $O $B OUT 4 9610000:200` | KaSaAgent on the AST of every corpus model and on random request streams |
| `lockstep_suite.sh "$B/" OUT 100`, then `lockstep_compare.sh REF OUT` | Event-by-event traces of the Tier-A integration tests against the **patched** reference ([LOCKSTEP.md](LOCKSTEP.md)) |
| `kamoha_compare.py --random 2000 --mutants 1500 --seed 1111` | KaMoHa sessions: scripted (incl. negative positions, UB-144, and huge positions, KNOWN(UB-151)), random and malformed |
| `agents_cli_compare.py $OP $B OUT` | KaMoHa and KappaSwitchman command lines, including missing agent binaries (UB-152) |
| `RUST_SWITCHMAN=1 RUST_KAMOHA=1 RUST_KASA_AGENT=1 agent_compare.sh $O $B OUT` | KaSimAgent directly (453), kappy scenarios through the all-Rust switchman stack (39), `tests/kappy`, malformed requests (540), AST mutants (2000 × 2) |
| `switchman_compare.py --left $OP --right $B --recorded ".../ag-rust/swrec/*.req" --random 700 --mutants 500` | The OCaml agent stack against the Rust stack |
| `git status --porcelain` stray check | No gate wrote into the source tree: no untracked file, nothing under `output/`, no `profiling.html` |

In this table, `$O` is `_build/install/default/bin`, `$B` is
`rust/target/release`, and `$OP` is the `patched_bin.sh` directory. The
exact arguments are in the scripts. `rest2.sh`'s switchman step copies
read-only OCaml binaries into its output directory: rerun it into a fresh
directory (as `runs/11/b6/sw.sh` does), not over an old one.

`agent_compare.sh`'s direct case `fuzz099` (a session with a bad plot
request, which goes on since UB-25) is close to its 1800 s timeout: the
OCaml agent needs 15–38 min for it depending on the node and the load. A
`TIMEOUT` line for it is a harness timeout, not a difference: rerun the
case alone with a longer timeout (`runs/11/wrap/fuzz099/rerun.sh`).

A gate run passes when part A reports `exit 0` and 0 warnings, part B
reports 0 non-zero binaries and 0 failed tests (and `fuzz_regressions`
20/20), and part C has every `exit 0`, no `DIFF`, and the counts of the
last green run. `REF-OCAML-FAILS` lines are informational: the OCaml
output itself (the patched OCaml, in these runs) does not match a `.ref`
file.

### Last green run

The final gate of the rewrite ((wrap, uncommitted)): tree c21767c1c plus the wrap-up changes,
scripts and outputs in `/data/fengs/kappa-hpc/runs/11/wrap/`
(`KNOWN_DIFFS_PATCHED_BIN` = runs/11/patched-b6/bin), every part under
1 h:

| Part | PBS job (node) | Result |
|---|---|---|
| build | 370572 (n071) | release build exit 0; clippy (all targets) 0 warnings; tests compile, 119 test executables listed |
| testsA | 370605 (n072) | 118 binaries, 0 with a non-zero exit; 316 tests passed, 0 failed; `fuzz_regressions` 20/20 under load |
| testsB | 370606 (n083) | `oracle_influence` passed (2926 s on n083; 2301 s on n100 in batch b6) |
| rest1 | 370607 (n071) | integration 159 OK, with every tool in Rust 264 OK (39 and 46 `REF-OCAML-FAILS`, as in b6); kasa cli 140 OK; kade compare: integration SAME 67, cli SAME 123 + KNOWN 8, fuzz SAME 2368 + KNOWN 93 + SKIP 239, DIFF 0; unpatched OCaml against the `.ref` files 264 OK, 0 `REF-OCAML-FAILS`; no stray file |
| rest2 | 370608 (n062) | kasa agent SAME 2010; lockstep 57 OK; kamoha SAME 3841 + KNOWN(UB-151) 3; agents cli 80/82 + 2 KNOWN(UB-152) (the racy missing-agent cases); agent stack direct 452/453 + 1 harness timeout (`fuzz099`: the OCaml agent alone ran past the 1800 s case timeout; rerun alone, PBS 371391 on the same node: OCaml 37.5 min, Rust about 1 min, transcripts identical, OK; it took 23 min in b6), switchman 39/39, tests/kappy OK, malformed 540/540, AST mutants 2000/2000 × 2; switchman compare SAME 1499; no stray file |


### The full phase gates

The split gate covers the paths that the current changes touch. A change
to a whole tool, or a release, needs the full suite of the last phase:
`/data/fengs/kappa-hpc/runs/10/gates.sh`. That is the Phase 9 gates plus
Phase 10's, about 85 steps; see PLAN.md, Phase 10, "Gates". It adds:

- the KaSa stage oracles: `kasa_{frontend,influence,reachability,mvbdu,numerical,symmetries}_oracle.sh`;
- `kasa_compare.py` with every option set, and the KaSa_json oracle;
- the KaDE network and loggers oracles (`kade_loggers_oracle.py`);
- `kade_dv4_probe.sh`;
- `interactive_compare.sh`;
- `examples_compare.sh` and `lockstep_examples.sh`;
- short `kafuzz.py kasa` and `kafuzz.py kade` runs.

It predates the patched oracle. Before you reuse it, export
`KNOWN_DIFFS_PATCHED_BIN` and point its lockstep compare at the current
patched reference, as `rest.sh` does.

Random-model fuzzing is run separately, in jobs of one hour or more:
`dev/fuzz/kafuzz.py run|kasa|kade --out DIR --budget SECONDS --jobs N --seed0 N`,
or `dev/fuzz/nightly.sh` ([FUZZ.md](FUZZ.md)).

## 3. Running the gates on the PBS cluster

Do not run builds, tests, gates, fuzzing or benchmarks on the login node.
Submit them with `dev/hpc/qrun.sh`:

```
dev/hpc/qrun.sh [-n NCPUS] [-t WALLTIME] [-m MEM] [-N NAME] [-q QUEUE] [-H HOST] [-b] -- CMD [ARGS...]
```

The job runs in the current directory. It has the `kappa-oracle` opam
switch and `~/.cargo/bin` on `PATH`, `JOBS` and `CARGO_BUILD_JOBS` set to
`NCPUS`, `TMPDIR` on the node's local disk, and `ulimit -s 8192`. This
stack limit matters: OCaml's `Stack_overflow` behaviour depends on it
(DV-3, DV-4 in DEVIATIONS.md; the Rust tools no longer emulate it).

The log is written to `/data/fengs/kappa-hpc/logs/NAME.JOBID.log`;
`QRUN_LOGDIR` changes the directory. Every path you pass must be on
shared storage (`/data` or `/home`), not the login node's `/tmp`. Use
`-H HOST` to pin a node, for benchmarks or to avoid a broken node, and
`-b` to block until the job ends.

The final gate was submitted with these resources (pin nodes with `-H`
when some nodes are broken, see below):

```sh
cd /data/fengs/workspace/BioJazz/SimPheno
G=/data/fengs/kappa-hpc/runs/11/wrap          # your copy of the scripts
dev/hpc/qrun.sh -n 16 -m 64gb  -t 00:50:00 -N gate-build -b -- $G/build.sh
dev/hpc/qrun.sh -n 48 -m 128gb -t 00:58:00 -N gate-testsA   -- $G/testsA.sh
dev/hpc/qrun.sh -n 16 -m 64gb  -t 00:58:00 -N gate-testsB   -- $G/testsB.sh
dev/hpc/qrun.sh -n 48 -m 128gb -t 00:58:00 -N gate-rest1    -- $G/rest1.sh
dev/hpc/qrun.sh -n 48 -m 128gb -t 00:58:00 -N gate-rest2    -- $G/rest2.sh
```

Wait for part A to finish before you submit B and C. B and C share the
release binaries and `testbins.tsv` from A, and can run at the same time
(do not start another cargo build while they run).
Read the results at the end of each job log. The individual logs are in
the `V=` directory: `integ.log`, `kade-compare.log`, `t/*.log`, and so on.

Other cluster specifics:

- `agent_compare.sh` needs a Python with kappy's dependencies (`future`,
  `nose`). `rest.sh` uses the venv
  `/data/fengs/kappa-hpc/runs/6a/kappyenv/bin/python` through `PYTHON=`.
- A whole node has 48–64 cores. The Python compares use `--jobs 46` or
  `JOBS=46`, which leaves room for the OCaml and Rust processes they
  start.
- Before you measure performance or memory, make sure the node is idle:
  request all its cores and most of its memory with `-H NODE` (for
  example `-n 64 -m 900gb` on a 64-core node; PBS then places nothing
  else there) and run serially (`dev/bench/bench.sh OUTDIR [REPS]
  [CASES_FILE]` for KaSim, `runs/11/s4/s4.sh` for every tool).
  `place=excl` is not usable on this cluster: such jobs fail at once
  (exit status -2).
- On 2026-12-25 the nodes n039, n076, n077, n082, n091 and n101 failed
  every job at once (exit status -2, no log). Test a node with a
  one-second job before you pin a long one to it.
- Short checks during a fix (a quick build, clippy, and one crate's tests)
  also go through `qrun.sh`. One example is
  `/data/fengs/kappa-hpc/runs/11/wrap/quick2.sh`.

## 4. Regenerating the lockstep reference

`lockstep_suite.sh` only runs the KaSim it is given. The OCaml reference
traces must therefore be made with the KaSim that the Rust KaSim is
supposed to equal. Since UB-18, that is the patched KaSim. Regenerate the
reference whenever a newly fixed bug changes KaSim trajectories. A fix
that only changes the story table does not need it: UB-61 did not.

```sh
P=/data/fengs/kappa-hpc/runs/11/<new>/bin      # new build_patched.sh output
D=/data/fengs/kappa-hpc/runs/11/<fix>
dev/oracle/lockstep_suite.sh "$P/" $D/lockstep-ocaml-patched 100          # trailing slash required
KAPPABIN_FALLBACK=_build/install/default/bin \
  dev/oracle/lockstep_suite.sh "$PWD/rust/target/release/" $D/ls 100
dev/oracle/lockstep_compare.sh $D/lockstep-ocaml-patched $D/ls            # must be all OK
# reach of the bug: the unpatched reference against the patched one
dev/oracle/lockstep_compare.sh /data/fengs/kappa-hpc/lockstep-ocaml $D/lockstep-ocaml-patched
```

The commands are from `/data/fengs/kappa-hpc/runs/11/ub1/cmp_b.sh`.
`/data/fengs/kappa-hpc/lockstep-ocaml` is the original, unpatched
reference. After you regenerate the reference, change the
`lockstep_compare.sh` line of your `rest.sh` to the new reference. Also
record the new path in KNOWN_DIFFS.md ("Patched KaSim oracle").

## 5. Fixing an upstream bug

The order of the fixes is the fix order at the top of
[UPSTREAM_BUGS.md](UPSTREAM_BUGS.md). Each entry there gives the
severity, the affected outputs, the Rust location and a complete fix. Its
GitHub issue is listed in `UPSTREAM_ISSUES.tsv`. The fixes of UB-142,
UB-148, UB-18/UB-8, UB-1/UB-9 and UB-61/UB-62 all followed these steps.
Each was one commit with the fix, its tests, the registry entry, the
patch and the docs.

1. **Reproduce.** If the entry has no repro yet, write a minimal model
   that shows the bug in both OCaml and Rust. For example, the UB-18 repro
   was found before the fix (runs/11/ub-investigate). Check that the
   unpatched OCaml and the Rust output agree on it.
2. **Fix it in Rust** at the location the entry gives.
   - Turn the pinning test, which asserted the buggy behaviour, into a
     test of the correct behaviour, and keep the repro as a regression
     test.
   - Check that the new tests **fail on the unfixed code**. In a copy of
     `rust/` with the old function restored, the tests must fail
     (`runs/11/ub61/negcheck.sh`).
3. **Write the same fix in OCaml** as
   `dev/oracle/known_diffs/UB-<n>.patch`, against `core/`. The patch is
   needed:
   - when the fix changes trajectories, stories or analysis results
     (strict comparison against the patched oracle);
   - when the buggy OCaml output loses information that a rule cannot
     restore (the KaDE hooks rerun the patched KaDE).

   When two bugs are fixed in the same code, one patch holds both. The
   other entry has `"oracle_patch": ""`.
4. **Register it.** Write `dev/oracle/known_diffs/UB-<n>.json` with
   `"status": "fixed"`. It contains the narrowest rules that explain the
   differences: a `normalize`, a `hook`, a `golden`, or, rarely, an
   `accept`. For a fix judged against the patched oracle, use
   `"rules": []` with an `oracle_patch`. Then check the registry:

   ```sh
   python3 -I dev/oracle/known_diffs.py validate
   python3 -I dev/oracle/known_diffs.py selftest
   ```
5. **Rebuild the combined patched oracle into a new directory**, with
   every fixed patch:

   ```sh
   dev/oracle/known_diffs/build_patched.sh /data/fengs/kappa-hpc/runs/11/patched<n>   # default: all entries with an oracle_patch
   ```

   It builds in a copy of the sources (`OUT/src`), so the working tree is
   never patched. To save time, copy an earlier `OUT/src/_build` first,
   as `runs/11/ub61/build_oracle.sh` does. The output is:
   - `OUT/bin/{KaSim,KaStor,KaDE,KaSa,KaSimAgent,KaSaAgent,KaMoHa,KappaSwitchman}`;
   - `OUT/bin/PATCHES`;
   - `OUT/bin/kappa_oracle` and `OUT/bin/oracle_causal`;
   - `OUT/bin/only/UB-n/KaDE`, for the attribution done by the KaDE hooks.

   The build keeps the repository OCaml's version string; set
   `PATCHED_VERSION` to change it. Keep the older directories: the gate
   logs refer to them.
6. **Quick check** (one short PBS job): run the release build, clippy, the
   new tests, and the affected crate's oracle tests, with the new
   `KNOWN_DIFFS_PATCHED_BIN`. Example: `runs/11/ub61/quick.sh`.
7. **Compare and measure the reach.** On the inputs listed in the UB
   entry's "Gate impact", run both comparisons below. Use the bug's own
   probes, the integration tests, `examples_compare.sh` (for example
   5000 events, seeds 1 and 2), and kafuzz (for example
   `--seed0 7180000 --cases 1500`).
   - **Strict:** Rust against the patched OCaml, with
     `KNOWN_DIFFS_PATCHED_BIN` set. The result must be identical, or
     `KNOWN(UB-n)` only.
   - **Reach:** unpatched OCaml against patched OCaml, with
     `KNOWN_DIFFS=0` and no patched bin. This shows how many inputs the
     bug really affects. For example, with UB-18 and UB-1/UB-9 patched,
     75 of 3173 kafuzz runs differed.

   Examples are in `runs/11/ub1/cmp_*.sh` and `runs/11/ub61/cmp_a.sh`.
   For the reach run, kafuzz takes the patched OCaml KaSim and KaStor as
   `RUSTBIN`.
   Regenerate the lockstep reference if KaSim trajectories change
   (section 4).
8. **Run the split gate** (section 2) with the new
   `KNOWN_DIFFS_PATCHED_BIN` exported in `tests.sh` **and** `rest.sh`.
   Every count must match the last green run. The only new results
   allowed are `KNOWN(UB-n)` cases.
9. **Document it.**
   - In UPSTREAM_BUGS.md, mark the entry and its triage row "fixed in
     Rust", with the commit.
   - In KNOWN_DIFFS.md, update the registry status, the current patched
     oracle and the lockstep reference paths.
   - Note any upstream `.ref` file that no longer matches. The three
     UB-1 tests were deliberately left unregenerated: those files belong
     to the unpatched OCaml suite.
10. **Commit** the fix, its tests, `UB-<n>.{json,patch,py}` and the docs
    together. Then close the GitHub issue with a comment that names the
    commit (`UPSTREAM_ISSUES.tsv` maps UB ids to issues). Update the gate
    template paths (`KNOWN_DIFFS_PATCHED_BIN`, the lockstep reference)
    for the next fix.

When a fix also removes the reason for a deviation, remove or reword the
deviation in [DEVIATIONS.md](DEVIATIONS.md). Fixing UB-116 affected DV-3,
UB-140 DV-4, and UB-144 DV-5 (all three reworded on 2026-12-25: no
emulation of OCaml's non-reproducible outcomes is left).

### Harness gaps

These are known, as of the end of the rewrite (2026-12-25):

- **KaDE fixes in `integration_compare.sh`.** The KaDE hooks explain a
  difference by rerunning the case with the patched OCaml KaDE
  (`ctx["rerun"]`). `kade_compare.py` and kafuzz's KaDE mode pass it
  (kafuzz since fb5296e68). `integration_compare.sh` cannot: a KaDE
  command there is one line of a README shell script, and a rerun would
  mean running the whole README again with another KaDE, inside a bash
  comparison loop that calls `known_diffs.py check` once per file.
  Instead, the script now takes the combined patched KaDE on the OCaml
  side (it adds KaDE to `patched_bin.sh`'s `PATCHED_SIM_TOOLS`; (wrap, uncommitted)), so
  the KaDE fixes are compared strictly there, as the KaSim fixes are. A
  KaDE-fix difference in an integration test is then a plain match (no
  `KNOWN(UB-n)` label), and any other difference fails.
  `INTEGRATION_KADE_PATCHED=0` restores the unpatched KaDE. No
  integration test reaches a KaDE fix today: the kade and symmetries
  kinds give 36 OK with either KaDE (runs/11/wrap/quick, job 370454).
- `agent_compare.sh`'s per-request helpers are not wired to the
  registry. No KaSimAgent-visible fix needs a rule: they are compared
  strictly against the patched KaSimAgent.
- `interactive_compare.sh` takes its OCaml directory through
  `patched_bin.sh` (closed in batch b2, 21b04e4a2).
- The UB-61 fix is cross-checked against `ListTable` (closed;
  (wrap, uncommitted)): `kappa-cflow/tests/ub61_story_table.rs`
  `bucket_table_equals_list_table` adds random story sequences (400
  rounds, 2553 stories, 1543 merges of an isomorphic story) to both
  tables and requires the same classes; it fails on the unfixed bucket
  table, as the three UB-61/UB-62 tests do (runs/11/wrap/listtable,
  negcheck). On real traces, KaStor built with each table (`BUCKET_SORT`
  in `kastor/src/compression_main.rs`) was run on 623 corpus traces at
  `--none`, `--weak` and `--strong` (`--time-independent`;
  runs/11/wrap/listtable, PBS 370750): after normalising the story order
  (`norm.py`: class = story ids + depth and size), 1831 runs are the
  same, 29 time out on both sides, and 9 `--none` runs differ. In those
  9 every class has the same members in both tables, but the two tables
  print different members, of different depths: UB-155 (open). The
  check is not part of the gate (it needs a second KaStor build).

### Upstream `.ref` files

The `.ref` files of `tests/integration` record the outputs of the
unpatched OCaml tools. The fixed bugs change some of those outputs, so
the patched OCaml and the Rust tools no longer match them there; the
gates report these as `REF-OCAML-FAILS` (informational) and compare Rust
with the patched OCaml instead. In the final gate (runs/11/wrap, PBS
370607), the patched OCaml, and so the Rust tools, do not match 39 `.ref`
files in 33 tests on the KaSim/KaStor kinds, and 46 files in 40 tests
with every tool in Rust (by kind: cflows 28 files, simulation 7,
symmetries 5, compiler 2, reachability_analysis 2, boolean_parameters 1,
trace_analysis 1; none in kade). They come from the fixed bugs that change
an output the suite records, for example UB-1 (three simulation
trajectories), UB-22 (the time of a warning), UB-75 (the
`- alpha-conversion` lines of the cflows `LOG.ref` files), UB-150
(counter snapshots) and the KaSa fixes (symmetries, reachability). The
unpatched OCaml matches every `.ref` file: `rest1.sh`'s informational
step (both sides the unpatched OCaml) reports 0 `REF-OCAML-FAILS` files,
264 tests OK.

They are deliberately not regenerated: they are the unpatched OCaml
suite's goldens (`make check` with the OCaml tools still passes on
them), and regenerating them now would break it. They are replaced when
the golden files are frozen (PLAN.md, Phase 11), from the final patched
oracle or the Rust tools.
