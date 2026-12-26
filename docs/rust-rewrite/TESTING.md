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

The final gate of the rewrite ((wrap, d6796303b)): tree c21767c1c plus the wrap-up changes,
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
  side (it adds KaDE to `patched_bin.sh`'s `PATCHED_SIM_TOOLS`; (wrap, d6796303b)), so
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
  (wrap, d6796303b)): `kappa-cflow/tests/ub61_story_table.rs`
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

## 6. Golden files (Phase 11)

The golden files are the recorded outputs of the OCaml oracle. With them,
a comparison harness reads the OCaml side instead of running it, so the
gates can run on a machine without the opam switch and without any OCaml
binary (PLAN.md §12, Phase 11). Status: step 11a, the CLI-level
harnesses (11a, 77dc6bcfe); step 11b, the Rust tests (the Layer-2
`oracle_*` tests and every other test that runs OCaml) (11b, 679588bcd).

### The switch

One set of environment variables drives every harness and the Rust tests.
`dev/oracle/golden.py` implements it for the harnesses, the Rust module
`oracle_client::golden` (crate `oracle-client`) for the Rust tests.

| Variable | Meaning |
|---|---|
| none of the two below | live mode, the default: the harness runs OCaml as before |
| `KAPPA_GOLDEN=SET` | replay mode: the OCaml outputs come from the golden set `SET` (a directory such as `/data/fengs/kappa-hpc/golden/b6-v1`); the OCaml binary arguments are ignored and may not exist |
| `KAPPA_GOLDEN_RECORD=STAGE` | record mode: the harness runs live and also writes the OCaml outputs to `STAGE/<flavour>/<harness>/` (uncompressed); `golden.py pack` compresses a stage into a set |
| `KAPPA_GOLDEN_FLAVOUR` | `patched` (default) or `unpatched`. In record mode it must agree with `KNOWN_DIFFS_PATCHED_BIN` (set for patched, unset for unpatched) |
| `KAPPA_GOLDEN_CACHE` | where the archives are extracted (default `$TMPDIR/kappa-golden`) |
| `KAPPA_GOLDEN_NOVERIFY=1` | skip the sha256 check of the archives |

The two flavours are the two oracles of section 1. **patched** is what the
gate compares with: the harness run with
`KNOWN_DIFFS_PATCHED_BIN=runs/11/patched-b6/bin`, so each harness records
exactly the OCaml side it uses in the gate (for KaDE: the unpatched KaDE
plus the hook reruns of the patched one). **unpatched** is the same
harness run without the patched oracle: the reach measurements and the
informational `.ref` check use it.

### The layout of a set

```
/data/fengs/kappa-hpc/golden/<id>/                 (outside the repository)
  MANIFEST.json                                    (copy of the checked-in manifest)
  patched/<harness>.tar.xz  unpatched/<harness>.tar.xz
dev/oracle/golden/<id>.json                        (checked in: the manifest)
```

The manifest lists every archive with its sha256, size, number of files
and records, and its provenance: the git commit and the uncommitted files
of the tree that recorded it, the tree of `core/`, the sha256 of the
known-diff registry and its entries, the patched oracle's directory,
`PATCHES` and `KASA_PATCHES`, and the sha256 of every OCaml binary
(unpatched and patched). Replay checks each archive against the
checked-in manifest before extracting it (once per cache directory, under
a file lock), so a stale or foreign set is refused.

An archive (`tar.xz`, members sorted, owners and dates zeroed) holds one
harness directory with two kinds of content:

- `rec/<hh>/<sha256>.json`: content-addressed records, one per OCaml run:
  `{"key": INPUT, "value": OUTPUT, "name": CASE}` (dict order kept as
  recorded: a harness may serialize a recorded value again, e.g. the
  switchman ASTs). `INPUT` is what
  determines the run (the binary's role, argv, stdin, the case's files,
  the request stream), `OUTPUT` is what the harness compares. The file
  name is the sha256 of the canonical JSON of `INPUT` (sorted keys, bytes
  as `{"$b": base64}`, tuples as `{"$t": [...]}`). A replayed run looks
  its input up; an input that changed since the recording has no record
  and fails (`no golden record`, `NOGOLDEN`), it is never skipped.
- `files/`: trees: the OCaml `output/` directories of the integration
  tests, the frozen corpora (generated inputs), the lockstep traces.

`meta.tar.xz` holds the patched oracle's metadata (`PATCHES`,
`KASA_PATCHES`, the list of its binaries). In replay mode
`golden.py stub-patched-bin` turns it into a directory of stub executables
that stands for `KNOWN_DIFFS_PATCHED_BIN`, so that the KaDE hooks find
the `PATCHES` file and the `only/UB-n/KaDE` names they check, while their
reruns are served from records.

The set is not published anywhere. Its layout (one directory, a manifest
with checksums in the repository) is ready to be moved to a separate data
repository or a release asset later: replay only needs `KAPPA_GOLDEN` to
point at a directory with the archives listed in the checked-in manifest.

### The harnesses

| Harness | Archive | What is recorded | Replay |
|---|---|---|---|
| `integration_compare.sh` | `integration` | `files/KIND/TEST/output/` (every file but `*.ref`) and `files/KIND/TEST.status` of the OCaml side | the rust side runs **every** tool from `RUSTBIN` (there is no OCaml tool to mix in: `RUST_TOOLS` and `KASA_KINDS` are ignored); `RUSTBIN` = `golden` restores both sides from the set (the `.ref` check of a recorded flavour) |
| `kasa_cli_compare.sh` | `kasa_cli` | per case stdout, stderr, exit code, the list of files of the case directory and the files the run added or changed | the case directory is rebuilt from the models and the recorded files |
| `kade_compare.py` | `kade` | per case the OCaml run (exit, stdout, stderr, files); the hook reruns: the combined patched KaDE for every case, the `only/UB-n/KaDE` binaries for the cases where the combined one differs from the unpatched run; the KaSa syntax checks of `examples`; the `--fuzz` models (frozen, `files/fuzz-models-SEED0-N/`) | records; the frozen fuzz models; the stub patched bin. Paths of the repository, the scratch and the output directories are stored as `@REPO@`, `@WORK@`, `@OUT@` |
| `kastor/tests/compare_ocaml.rs` (KaStor CLI) | `kastor_cli` | `files/runs/NAME/` (the input it was recorded for, stdout, stderr, exit code, files) and the four default traces made by the OCaml KaSim (`files/traces/`) | a case whose input differs from the recorded one fails; work directory and repository as `@WORK@`, `@REPO@` |
| `interactive_compare.sh` | `interactive` | every distinct OCaml outcome seen for a session (`files/NAME/K/`; the runs stop at the first one identical to Rust's, as live) | OK if one recorded outcome is identical; the Rust KaSim runs next to the Rust KaStor |
| `kasa_agent_compare.sh` (`kasa_agent_diff.py`) | `kasa_agent` | the ASTs of `oracle_kasa_ast.exe` (keyed by model name, syntax and bytes), the OCaml answers (keyed by stream and arguments), the fuzz models (frozen) | nothing OCaml is built or run (no `dune build`) |
| `lockstep_suite.sh` / `lockstep_compare.sh` | `lockstep` | the traces of the OCaml KaSim (`LOCKSTEP_GOLDEN_RECORD=1`) | `lockstep_compare.sh golden DIR`; the suite ignores `KAPPABIN_FALLBACK` (the Rust KaSa too) |
| `kamoha_compare.py` | `kamoha` | the interactive and the batch run of every session (batch always, whatever Rust gives) | records |
| `agents_cli_compare.py` | `agents_cli` | every distinct OCaml outcome of each case (all 60 runs of the racy missing-agent cases, UB-152) | OK if Rust's outcome is recorded, else the registry decides as live |
| `agent_compare.sh` | `agent` (+ `agent_direct`, `agent_sw`, `agent_malformed`, `agent_astfuzz`) | the inputs made with the OCaml stack: `files/corpus/` (the recorded `SimulationLoad` requests), `files/scen/`, `files/swrec/`; the OCaml transcripts of `diff.py`, `diff_sw.py`, `malformed.py`, `astfuzz.py`. Recorded with a pure OCaml stack (`RUST_KASA_AGENT` applies to the Rust stack only) | the frozen inputs; the Rust stack is all Rust (every agent from `RUSTBIN`) |
| `switchman_compare.py` | `switchman` | the left (OCaml) stack's answers per session, the ASTs of `--kamoha` (keyed by the model text) | records; `--recorded` takes the frozen `swrec` that `agent_compare.sh` replays into its output directory |

The known-diff registry works unchanged in replay mode: the rules see the
recorded OCaml bytes. `ctx["ocaml_run"]` is the recorded output; the KaDE
hooks' `ctx["rerun"]` is served from the recorded reruns; UB-152's
racy cases compare with the recorded outcomes of 60 runs. No rule needed a
"golden: KNOWN by rule" decision.

Fuzz-driven inputs. The generated inputs are frozen in two ways: the
corpora made by OCaml or by an external generator (the agent corpus and
`swrec`, the kafuzz models of kade fuzz and kasa agent fuzz, the KaStor
traces) are stored as files and used as such; the inputs of the seeded
pure-Python mutators (`astfuzz.py`, `malformed.py`, the kamoha and
switchman mutants, the kasa agent streams) are regenerated from those
corpora and are stored with every record (`key`), so a replay checks that
it sends exactly the recorded inputs (any change is `no golden record`).
`astfuzz.py` used to put shared mutable values into its mutants, so a
mutant depended on which cases a worker had run before; it now copies
them (11a, 77dc6bcfe). Open-ended fuzzing (`kafuzz.py run|kasa|kade`)
still needs a live oracle: its point is new inputs.

### Recording and replaying

Recording (one PBS job per part, each under an hour):
`/data/fengs/kappa-hpc/runs/11/p11a/rec.sh PART FLAVOUR` (A: integration,
kasa cli, kade; B: kasa agent, lockstep, kamoha, agents cli; C: agent
stack; G: astfuzz on the frozen corpus; D: switchman; F: KaStor CLI and
interactive; the patched direct session `fuzz099`, which takes 38 min with
the OCaml agent and so exceeds `agent_compare.sh`'s 1800 s limit, is
recorded alone by `runs/11/p11a/recE99.sh`), then

```sh
python3 -I dev/oracle/golden.py pack /data/fengs/kappa-hpc/golden/stage/b6-v1 /data/fengs/kappa-hpc/golden/b6-v1 b6-v1
python3 -I dev/oracle/golden.py verify /data/fengs/kappa-hpc/golden/b6-v1
```

`pack` takes an optional list (`HARNESS`, `FLAVOUR/HARNESS`,
`FLAVOUR/*`) to re-pack part of a set; the manifest is merged.

Replaying the gate: `runs/11/p11a/grest1.sh` and `grest2.sh` (the golden
versions of `rest1.sh` and `rest2.sh`) and `gtests.sh` (KaStor CLI,
interactive), run under `runs/11/p11a/hide.sh SET`, which hides the
oracle: it unsets the opam variables and `KNOWN_DIFFS_PATCHED_BIN`,
reduces `PATH` to `/usr/bin:/bin`, and mounts empty tmpfs (a private
mount namespace, `unshare -rm`) over the repository's `_build`, `~/.opam`
and every `runs/11/patched*` directory, so no OCaml binary can run even
by an absolute path:

```sh
G=/data/fengs/kappa-hpc/runs/11/p11a; SET=/data/fengs/kappa-hpc/golden/b6-v1
dev/hpc/qrun.sh -n 48 -m 128gb -t 00:58:00 -N golden-rest1 -- $G/hide.sh $SET $G/grest1.sh
dev/hpc/qrun.sh -n 48 -m 128gb -t 00:58:00 -N golden-rest2 -- $G/hide.sh $SET $G/grest2.sh
```

`KAPPA_GOLDEN_FLAVOUR=unpatched` replays the unpatched recording (its
results equal a live run without `KNOWN_DIFFS_PATCHED_BIN`).

### Set b6-v1 and its results (11a, 77dc6bcfe)

`/data/fengs/kappa-hpc/golden/b6-v1`: 31 archives, 354 MiB compressed
(4.5 GB uncompressed; the lockstep traces are 283 MiB of it, kasa agent 28
MiB, agent direct 19 MiB), recorded on 2026-12-26 from patched-b6
(patched) and the `kappa-oracle` switch build (unpatched), tree
fea2fa6b3 plus the 11a changes. Manifest: `dev/oracle/golden/b6-v1.json`.

Replay under `hide.sh` (PBS jobs 373070, 373787, 373071 patched; 372991,
372992, 373524, 372993 unpatched) against live:

| Harness | patched: live gate = replay | unpatched: live record = replay |
|---|---|---|
| integration (pass 1 / with Rust KaSim+KaStor+KaSa+KaDE) | 159 / 264 OK | – / 224 OK 40 FAIL (live 226 / 38) |
| `.ref` check | REF-OCAML-FAILS 0 | – |
| kasa cli | 140 OK | 113 OK 27 FAIL |
| kade integration / cli / fuzz | SAME 67 / 123 + KNOWN 8 / 2368 + KNOWN 93, SKIP 239 | SAME 67 / 123 DIFF 8 / 2368 DIFF 119, SKIP 213 |
| kasa agent | SAME 2010 SKIP 27 | SAME 1034 DIFF 976 SKIP 27 |
| lockstep | 57 OK | (Rust against unpatched OCaml traces: 53 OK) |
| kamoha | SAME 3841 KNOWN 3 | SAME 2843 DIFF 998 KNOWN 3 |
| agents cli | 80/82 + 2 known (the live run of the final tree: 81/82 + 1; the racy UB-152 cases vary between live runs) | 47/82 + 1 known |
| agent direct / sw / kappy / malformed | replay 453 (live 452: `fuzz099` hits the 1800 s limit with the OCaml agent, its recorded transcript is identical) / 39 / OK / 540 | 253/453 / 33/39 / OK / 540 |
| astfuzz / siblings | 2000 / 2000 | 2000 / 1999 |
| switchman | SAME 1499 | SAME 727 DIFF 772 |
| KaStor CLI (`compare_ocaml.rs`) | 5 passed | 5 failed (same failure counts per test) |
| interactive | 124 OK | 61 OK 63 DIFF |

Documented differences: replay pass 1 of the integration compare runs
the Rust KaSa and KaDE on every kind (live: OCaml KaSa outside
`KASA_KINDS`), so in the unpatched flavour `trace_analysis/por2` and
`boolean_parameters/site_across_bond` show unpatched KaSa differences
(their `LOG`) that the live run with OCaml KaSa on those kinds does not
compare. The unpatched lockstep row has no live counterpart (the live
unpatched recording compares OCaml with the old unpatched reference, 57
OK).

A golden set belongs to one oracle state. Re-record it (a new `<id>`)
whenever the patched oracle changes (a new upstream fix) or a harness
changes its inputs, while OCaml still exists.

### Step 11b: the Rust tests (11b, 679588bcd)

Every Rust test that runs OCaml has a golden mode: the Layer-2 `oracle_*`
tests (through `oracle-client`), and the tests that run OCaml binaries
themselves (`kasim`: `fuzz_regressions`, `lockstep_tier_a`,
`messages_fuzz`, `non_utf8`, `integration_tier_a`; `kasa`:
`oracle_reachability`; `kastor`: `compare_ocaml`). With
`KAPPA_GOLDEN=SET`, `cargo test --workspace` runs without any OCaml
binary, opam switch or `_build`.

**The interception.** `oracle_client::Oracle` is a live process or, in
replay mode, its recorded answers (no process is started; the oracle's
path need not exist). In record mode it tees each request and answer.
The record's key is `{"oracle": ROLE, "req": REQUEST, "files": {PATH:
SHA256}}`: `ROLE` is `patched/NAME` for an executable of the patched
oracle directory, `dev/NAME` otherwise (the dune build, `KAPPA_ORACLE`,
`KAPPA_ORACLE_DIR`), so a test that compares with the unpatched oracle
while the patched one is set (a fix its `PATCHES` lacks) records under
`dev/`; `REQUEST` is the request line; `files` holds the content hash of
every file a string of the request names (a model, a trace), so an input
file that changed has no record. The value is the answer line, or
`{"answer": LINE, "wrote": {PATH: BYTES}}` when the oracle created or
changed files the request names or files under a directory it names as
`dir` (the oracles' output directories; KaSa's `profiling.html`, which
holds timings, is left out), which replay writes back, or `{"closed":
true}` when the oracle died instead of answering (replay then fails the
session's later requests as writes to a dead process do). The
repository, the temporary directory and the harness directory are written
`@REPO@`, `@TMP@`, `@GOLDEN@` in keys and values. The tests that run
OCaml binaries call `oracle_client::golden::call(KEY, LIVE)` (or
`ocaml_file` for a run whose result is one file, e.g. a trace of the
OCaml KaSim) with keys of their own: the role, the arguments, the input
files' bytes or hashes, the limits; their values are the exit status,
stdout, stderr and the files written, with the work directory written
`@WORK@`.

**One harness per test binary**, `l2_<test binary name>` (e.g.
`l2_oracle_kastor`, from the executable name without cargo's hash;
`KAPPA_GOLDEN_HARNESS` overrides it), one archive per flavour
(`<flavour>/l2_<name>.tar.xz`) in the same set and manifest as the 11a
harnesses. The design note proposed one archive per oracle executable;
per test binary keeps each test's records and frozen inputs together and
lets a test be re-recorded alone. `kasa`'s `oracle_reachability` runs
`kasa_compare.py`, which records with golden.py into the same harness
(`KASA_COMPARE_GOLDEN=l2_oracle_reachability`); `integration_tier_a` and
`compare_ocaml` replay the 11a harnesses `integration` and `kastor_cli`.

**Records in shards.** The Rust tests make far more records than the CLI
harnesses (one per oracle request: up to hundreds of thousands per
binary), so record mode appends them, one JSON line each (`{"k": SHA,
"key", "value"}`), to `recs-stage/<pid>.jsonl`, and `golden.py pack`
sorts them into 256 shards `recs/<hh>.jsonl` (one line per key, merged
over processes; the key of every line is recomputed in Python and must
equal the Rust one; two different values for one key stop the pack: a
nondeterministic or stateful answer). Replay (Rust and golden.py's
`Store.get`) reads `rec/<hh>/<sha>.json` files and the shards. A
replayed input without a record panics in the test that asked for it
(`golden l2_...: no record SHA for KEY`): it fails, it is never skipped.

**Generated inputs.** Inputs made by OCaml are recorded as values: the
traces the OCaml KaSim writes for `oracle_cflow`, `oracle_causal`,
`oracle_kastor` and `oracle_trace` (and their absence when KaSim makes
none, as live), the outputs of the OCaml KaSim/KaSa runs. The traces
`oracle_blackboard` and `oracle_heuristics` read from outside the
repository (`runs/7/blackboard/traces`) are frozen in `files/traces/`.
The seeded Rust fuzzers (`SplitMix`, `Rng`) regenerate their cases; every
case is part of its record's key (the request text, the source of a
mutant), so a replay checks that it sends exactly the recorded inputs.
Scratch paths a test sends to the oracle use `golden::run_id()` (the pid
live, `golden` in record and replay), and `KAPPA_KASA_SHARD` keeps a
model set's index in the full list, so a sharded recording serves the
full run. `INFRA_ORACLE_DIR` now defaults to `$CARGO_TARGET_TMPDIR/infra`
(was a path of this cluster).

**The patched oracle in replay.** `oracle_client::golden::patched_bin()`
replaces every read of `KNOWN_DIFFS_PATCHED_BIN` in the tests: live and
record it is that variable; replay (patched flavour) it is a directory of
stub executables made from the recorded metadata (`patched/meta.tar.xz`:
`PATCHES`, `KASA_PATCHES`, the names), so a test chooses the same oracle
and the same skips as when it was recorded.

**Reading the archives in Rust.** Decision: Rust reads the `tar.xz`
archives itself (`oracle_client::golden::extracted`: `lzma-rs` for xz, a
small streaming tar reader for ustar/PAX, its own sha256 for the manifest
check, `File::lock` for the cache), in the same cache layout as
golden.py. It costs one dependency (`lzma-rs`, pure Rust, with `crc` and
`byteorder`), and no Rust test needs Python to replay: `compare_ocaml.rs`
no longer calls `golden.py dir`. Python is still needed by the tests that
run Python harnesses (`integration_tier_a`: `integration_compare.sh`;
`oracle_reachability`: `kasa_compare.py`; `oracle_frontend`,
`oracle_influence`: `kasa_models.py`; `kade`'s and `kasa`'s `ub140`:
`kafuzz` model generator), and by `golden.py pack` when recording.

**The set.** Decision: the Layer-2 archives are added to `b6-v1` (same
oracle state: patched-b6 and the unpatched switch build; the manifest is
updated, the 11a archives are unchanged), not a new set id. The manifest's
top-level `provenance` (empty in 11a) now holds, per flavour, the oracle
state every archive of the flavour agrees on and the commits each was
recorded at (`golden.py` `top_provenance`, written by every `pack`).

Recording (`runs/11/p11b/rec.sh A|B|ONE FLAVOUR`: the test binaries run
live with `KAPPA_GOLDEN_RECORD`; `B` is `oracle_influence` in three
shards at once), then `runs/11/p11b/pack.sh WHAT...`. Replay
(`runs/11/p11b/greplay.sh A|B`) under `runs/11/p11a/hide.sh SET`, with a
fresh `rust/target/tmp` (so no scratch file of a live run can stand in
for a recorded one).

Two pitfalls found while recording, both fixed: the request of
`oracle_influence` depended on the model sets run before it in the same
thread (the node count of `protein2x5.ka` is 22 in a fresh thread, 23
after any other set; the test now counts in a thread of its own, so the
three shards of a recording serve the full run; the Rust frontend leaks
some thread-local state from one model to the next, which no single-model
CLI run can see), and a file an earlier run left with the same content
hid a file the oracle writes (`oracle_trace` `models_roundtrip`, recorded
right after another flavour): a named file now counts as written when its
modification time changed too.

**Results** (2026-12-26, tree c61f876ea plus the 11b changes; PBS jobs:
live gate build 374509, testsA 374525, testsB 374499, rest1 374474, rest2
374475; recording 374397, 374463, 374498 patched, 374511, 374470, 374506
unpatched; replay under `hide.sh` 374523, 374514 patched, 374515, 374520
unpatched; the 11a replay rerun with the 11b code 374500, 374505, 374501:
the same counts as 11a).

| | live | golden replay (OCaml hidden) |
|---|---|---|
| patched: the 118 test binaries but `oracle_influence` | 320 passed, 0 failed | 320 passed, 0 failed; `fuzz_regressions` x20 under load 20/20 |
| patched: `oracle_influence` (one process) | 1 passed (50 min) | 1 passed (12 min) |
| unpatched (`KAPPA_GOLDEN_FLAVOUR=unpatched`): the 118 | 280 passed, 40 failed (19 binaries) | 280 passed, 40 failed, the same per binary and per test |
| unpatched: `oracle_influence` | 3 shards: 1890 runs, 1 set skipped, 1024 failures | full run: 1890 runs, 1 set skipped, 1024 failures |

(320 = the 316 of the 11a gate + the 4 unit tests of
`oracle_client::golden`.) Per test binary that runs OCaml, passed/failed,
live = replay in both flavours:

| binaries | patched | unpatched |
|---|---|---|
| `oracle_ast_json`, `oracle_compiled_json`, `oracle_edges`, `oracle_hashtbl`, `oracle_heuristics`, `oracle_matching`, `oracle_printf`, `oracle_random`, `oracle_random_tree`, `oracle_set`, `oracle_signature`, `oracle_symmetries`, `lockstep_tier_a`, `non_utf8` | 1/0 each | 1/0 each |
| `oracle_counter_sets`, `oracle_engine`, `oracle_format`, `oracle_graph`, `oracle_loggers`, `oracle_map`, `oracle_nbr`, `oracle_stdio` | 2/0 each | 2/0 each |
| `oracle_collections`, `oracle_lkappa_compiler`, `oracle_parse` / `oracle_lexer` / `oracle_params` | 3/0 / 4/0 / 6/0 | the same |
| `fuzz_regressions`, `messages_fuzz`, `oracle_blackboard`, `oracle_frontend`, `oracle_kastor`, `oracle_reachability`, `oracle_setmap`, `integration_tier_a` | 1/0 each | 0/1 each |
| `oracle_causal` / `oracle_cflow` / `oracle_mvbdu` / `oracle_numerical` | 2/0 / 4/0 / 3/0 / 2/0 | 1/1 / 2/2 / 2/1 / 1/1 |
| `oracle_compile` / `oracle_pattern` / `oracle_printers` / `compare_ocaml` | 5/0 / 2/0 / 2/0 / 5/0 | 0/5 / 0/2 / 0/2 / 0/5 |
| `oracle_misc` / `oracle_storage` / `oracle_trace` | 7/0 / 7/0 / 4/0 | 3/4 / 1/6 / 1/3 |

The set: 90 Layer-2 archives (45 per flavour) added to `b6-v1`, 324 MiB
compressed (23.5 GB uncompressed, 133 351 records; the largest:
`l2_oracle_influence` 47 MiB per flavour, `l2_oracle_collections` 29
MiB); `b6-v1` is now 121 archives, 679 MiB. The live `oracle_influence`
takes 50 min of the 58 min a PBS job may use; record it in shards
(`rec.sh B`).

**What still needs OCaml, opam or Python without the switch** (input
for Phase 12; checked on the tree of 11b):

- `cargo build` needs no OCaml tool: the three `build.rs` (`kasim`,
  `kappa-params`, `kastor`) only run `git describe` (version string; no
  git, no failure). `kasim` embeds `gui/js_lib/viz/common.js` and
  `gui/js_lib/flux.js` from the repository (`include_bytes!`, plain
  files, no OCaml).
- The parser tables are generated, checked-in Rust:
  `kappa-grammar/src/tables3.rs`, `tables4.rs` (`dev/rust-gen/gen_tables.py`
  from the ocamlyacc output `kappaParser.ml` / `kparser4.ml` and their
  `ocamlyacc -v` listings) and `tokens3.rs`, `tokens4.rs`
  (`dev/rust-gen/gen_tokens.py` from `core/grammar/*.mly`). Building
  needs nothing; changing the grammar needs `ocamlyacc` (or a Rust LALR
  generator reproducing its tables: Phase 12).
- `cargo test --workspace`: with `KAPPA_GOLDEN=SET` no OCaml, opam or
  `_build`. Without it (live mode) the Layer-2 tests need the dune build
  (`dev/oracle/*.exe`, `_build/install/default/bin/KaSim`) and
  `KNOWN_DIFFS_PATCHED_BIN` (patched-b6). Python 3 (standard library
  only) is still needed in both modes by `integration_tier_a`
  (`dev/oracle/integration_compare.sh`), `oracle_reachability`
  (`kasa_compare.py`), `oracle_frontend` and `oracle_influence`
  (`kasa_models.py`, the model list) and `kade`/`kasa` `ub140`
  (`dev/oracle/dv4_ladder.py`, a model generator), and by every 11a
  harness (`dev/oracle/*.py`, `golden.py`).
- Data read from the repository outside `rust/` (plain files): the
  models under `tests/` and `examples/`, `dev/oracle/` inputs (e.g.
  `kasa_cli_models/`), `core/KaSa_rep/sanity_test/sanity_test.expected`
  (`kappa-kasa` `sanity_test`). The OCaml sources themselves are not read
  (some Rust error messages quote OCaml file names as strings).
- Live-mode inputs outside the repository are frozen only in the golden
  set: the traces of `runs/7/blackboard/traces` (`oracle_blackboard`,
  `oracle_heuristics`).

## 7. Phase 12: no OCaml tool to build, no Python in `cargo test` (12, 92d2c0eca)

**Parser tables without ocamlyacc.** `rust/crates/kappa-yacc` is a Rust
port of ocamlyacc's table construction (OCaml 4.14.2, Berkeley Yacc):
the reader (`reader.c`, `symtab.c`: symbol numbering, entry points
`%entry%`, token values, precedence), the LR(0) states (`lr0.c`,
`closure.c`, `warshall.c`), the LALR(1) lookaheads (`lalr.c`,
DeRemer–Pennello), the actions with precedence/associativity conflict
resolution and the default reductions (`mkpar.c`), and the table part of
`output.c` (default gotos, vector order, row sharing, first-fit packing).
It follows the C code step by step and keeps every order the C code
depends on. Decision: byte identity, not the semantic-equivalence
fallback: the regenerated `tables3.rs`, `tables4.rs`, `tokens3.rs`,
`tokens4.rs` are identical to the ocamlyacc-made ones but for their first
line (the `@generated` header now names `kappa-yacc` and the grammar
file). The grammars are copies in `rust/crates/kappa-grammar/grammar/`
(`kappaParser.mly`, `kparser4.mly`); `cargo run -p kappa-yacc` rewrites
the modules, `-- --check` reports stale ones, `-- --tables FILE.mly`
prints a module for any grammar, `-- --dump FILE.mly` the actions per
state. The test `kappa-yacc/tests/regen.rs` regenerates the four modules
and compares them byte for byte, and checks that the grammars have no
conflict (ocamlyacc 4.14.2 reports none). `dev/rust-gen/gen_tables.py`,
`gen_tokens.py`, `mly_tokens.py` are marked legacy.

Beyond the two grammars, `runs/11/p12/yaccfuzz/fuzz.py` compares
`kappa-yacc --tables` with ocamlyacc (tables extracted by `gen_tables.py`,
conflict report on stderr) on mutants of both grammars: precedence lines
dropped or changed, alternatives dropped, duplicated (reduce/reduce
conflicts) or shuffled, `%prec` added, rule blocks moved, 1–4 mutations
each.

**Other files read from outside `rust/` at build time**, now copies under
`rust/`: the two JavaScript files `kasim` embeds
(`kasim/assets/js_lib/`, from `gui/js_lib/`, provenance and sha256 in
`kasim/assets/README.md`), and the two models two tests include
(`kade/tests/data/ub143_case5020.ka.txt`, `kasa/tests/data/ub128.ka.txt`,
from `dev/oracle/`; not named `.ka`: the tests and harnesses that walk the
repository for `.ka` files would take them in, and their golden records
are keyed on the corpus). The build scripts of `kasim`, `kastor` and
`kappa-params` still run `git describe` in the repository (version
string, DV-2; no git: "unkown", no failure).

**The KaSa "thread-local leak" of 11b** was the test's configuration,
not KaSa state: `oracle_influence`'s `n_nodes` counted the rules and
variables with whatever `Config` the previous `rust_influence` had set,
in particular `syntax_version` (protein2x5.ka is parsed as syntax 3; with
KaSa's syntax-3 link semantics it has 23 rules, with V4's 22: in V4,
`-> A()` creates an agent whose sites are all missing). `n_nodes` now
resets the configuration first (`config::reset()`, the default V4 count:
the requests recorded in the golden set are unchanged), instead of
running in a fresh thread. New tests: `oracle_influence`
`n_nodes_does_not_depend_on_earlier_models` (fresh thread vs after a full
influence run of dimer.ka; and the syntax-3 count, 23), and
`kasa/tests/agent_thread_state.rs`: the `KaSaAgent` session (INIT, the
contact maps, influence maps, nodes, dead rules/agents, constraints,
polymers, non weakly reversible transitions) on six models (dimer,
protein2x5, abc, poly, abc-by-tok, a counter model), each in a fresh
thread, then all in one thread with one agent (as `KaSaAgent`), with a
new agent per model, and in reverse order: every answer is the same.
`KaSaAgent` and `KaMoHa` (which does not run KaSa) set no option between
models, so the configuration cannot leak there; no user-visible output
changed.

**Python in the Rust tests.** Ported to Rust (`oracle_client::harness`):
`kasa_models.py` (the model sets of `oracle_frontend` and
`oracle_influence`), `dv4_ladder.py` (the `ub140` tests of `kade` and
`kasa`), and, for golden replay, the parts of the scripts the two
remaining tests ran: `integration_tier_a` replays the 11a harness
`integration` in Rust (`integration_compare.sh`'s replay mode: README
runs with the Rust tools, statuses, raw / filtered / masked file
comparison, the `.ref` check; no registry rule exists for that gate), and
`oracle_reachability` replays `l2_oracle_reachability` in Rust
(`kasa_reachability_oracle.sh` with `SOURCES=integration` and
`kasa_compare.py`'s integration cases: the symlinked work trees, the same
record keys, argv substitutions and undo (`ocaml_argv_subst`, UB-141),
the mask, and the registry's `accept` rules whose conditions are literal
patterns (the DV-3/DV-4 stack-overflow rules; any other rule would be
reported and not applied: none is). Also `shlex.split` and
`os.path.normpath` as those scripts use them. In live and record mode the
two tests still run the scripts (they need the OCaml oracle anyway).
`oracle_client::harness`'s outputs were compared with the scripts'
(`oracle-client/tests/harness_dump.rs`, ignored by default).

**What still needs Python after Phase 12** (updating the 11b list
above): `cargo build` needs neither OCaml nor Python, and reads nothing
outside `rust/` but `git describe`. `cargo test --workspace` with
`KAPPA_GOLDEN=SET` runs no Python and no OCaml (checked with the Python
executables bind-mounted over by a failing stub, `runs/11/p12/hide12.sh`).
Python stays where the work is driving the OCaml oracle or managing the
set, which ends with OCaml (Phase 16): the live and record modes of
`integration_tier_a` (`integration_compare.sh`) and `oracle_reachability`
(`kasa_reachability_oracle.sh`, `kasa_compare.py`; also its replay of
sources other than the default `integration`, `KASA_REACH_SOURCES`),
`golden.py pack` after recording, every 11a CLI harness (`dev/oracle/*.py`,
`*.sh`; they compare with OCaml, live or recorded), the grammar fuzz
against ocamlyacc (`runs/11/p12/yaccfuzz`), and the legacy
`dev/rust-gen/*.py`.

**A replay race fixed on the way** (12, 92d2c0eca): in one golden
replay `oracle_cflow` `stages_match` failed once with "no record" for a
trace whose hash matched no recording. `golden::ocaml_file` rewrote the
recorded OCaml trace (`std::fs::write`: truncate, then write) each time a
test thread asked for it, while another thread of the same binary could
be hashing that file for its oracle request. It now leaves a file with
the recorded content alone and otherwise writes a temporary file and
renames it.

**Phase 12 gates** (12, 92d2c0eca; scripts in `runs/11/p12`, copies of
`runs/11/p11b`'s plus `hide12.sh`, `gpair.sh`, `gcargo.sh`):
build and clippy (0 warnings); live: `testsA` 123 binaries, 325 passed,
0 failed, `fuzz_regressions` 20/20 under load; `testsB`
(`oracle_influence`, without the fresh-thread workaround) 2 passed;
`rest1`, `rest2` with the counts of 11b (integration 159 and 264, kasa
cli 140, kade compare OK, kasa agent 2010 SAME, lockstep 57, kamoha
3841 + 3 UB-151, agents cli 80/82 + 2 UB-152 (the racy KappaSwitchman
case is classified known on one or two runs), agent stack, switchman
1499). Golden replay, OCaml and Python hidden (`hide12.sh`), patched:
123 + 1 binaries, 325 + 2 passed, 0 failed, the live counts; with
`cargo` itself (`gcargo.sh`): a from-scratch `cargo build --workspace` in
a fresh target directory and `cargo test --workspace`, 327 passed, 0
failed, 2 ignored. Unpatched replay (expected to fail where the Rust
fixes upstream bugs): the same 19 binaries and 40 failed tests as 11b's
Python-assisted replay, the same per-set DIFF counts of
`oracle_reachability` (e.g. set 21: 72 SAME, 85 DIFF) and the same
`integration_tier_a` FAIL and DIFF lines. The 11a harnesses replayed
under `hide.sh` (`g11a-*`) give the 11b counts.

## 8. Phase 13: cargo build, install, CI (13, a2cbf9958)

**One build, every tool.** `cargo build --release` (in `rust/`) builds the
eight binaries of the OCaml `dune build @install` (kappa-binaries +
kappa-agents: KaSim, KaSa, KaDE, KaStor, KaSimAgent, KaSaAgent, KaMoHa,
KappaSwitchman; same names, compared with `_build/install/default/bin`)
and the test-only binaries. `--version` of the eight prints the same
text as the OCaml binary with the build's own `git describe` (DV-2):
`Kappa Simulator: V` (KaSim, KaStor, the agents, KaMoHa, the switchman),
`Kappa Static Analyzer (V)` (KaSa), `KaDE (V)` (KaDE), each with the same
`(without Tk interface)` line where OCaml has it (job 374581). The
`cargo install` recipe of rust/README.md ("Installing", one command per
binary crate, `--bin KaSa --bin KaSaAgent` for `kasa`) installs exactly
the eight into one directory; installed `KaSim` runs a `$TRACK` model with
its stories computed by the installed `KaStor`, and the installed
switchman starts and answers (job 374581). Builds without git: with the
`git` program replaced by a failing stub, and from a copy of `rust/` that
is not a git checkout, the build succeeds and `--version` says `unkown`
(OCaml's fallback, same spelling); `KAPPA_VERSION` sets it (job 374581).
The build scripts (`kasim`, `kastor`, `kappa-params`) only watch the git
HEAD, index and current ref when they exist (`git rev-parse`, so
worktrees work too).

**Release profile.** `lto = "fat"`, `codegen-units = 1`, `debug = 1`
unchanged; `panic` stays `unwind` (the port's OCaml exceptions are caught
unwinding panics). New `dist` profile = release + `strip = "debuginfo"`,
for the release archives: 6× smaller binaries, same speed within 1% (job
374588; `debug = 0` was measured and dropped, job 374583: minikai +4%,
KaSa +9%, from a different code layout). mimalloc kept.

**`KAPPA_ORACLE=none`.** `oracle_client::skip_requested()` is true when
`KAPPA_ORACLE=none` (or the older `KAPPA_SKIP_ORACLE=1`); it then writes
`SKIP (KAPPA_ORACLE=none) <test>: ...` to the process's stderr in one
write, past libtest's capture, and the oracle test returns. Combined with
`KAPPA_GOLDEN` or `KAPPA_GOLDEN_RECORD` it panics (checked: job 374581).
`Oracle::spawn*` refuses to start an oracle in that mode
(`OracleError::Disabled`), so a test that forgets the check fails instead
of silently passing. The default stays live; a missing oracle or golden
record still fails. The tests that used `KAPPA_SKIP_ORACLE` directly
(`kasim`'s five OCaml comparisons, `kastor`'s `compare_ocaml`) and
`kasa`'s `oracle_reachability` (which ran `patched_bin.sh` first) now call
`skip_requested()`.

Run (job 374579, `runs/11/p13/none.sh` under `hide13.sh`: no opam, no
`_build`, no patched oracles, no golden sets, Python replaced by a
failing stub, `KAPPA_ORACLE=none`): `cargo test --release --workspace`
exit 0 in 45 s: 327 passed, 0 failed, 2 ignored, in 124 test
executables + 26 doc-test groups; 85 tests return at the SKIP check, so
**242 tests run**. Per executable (`runs/11/p13/none/per-binary.tsv`):
35 executables skip completely: `kappa-cflow` `oracle_blackboard`,
`oracle_causal`, `oracle_cflow`, `oracle_heuristics`, `oracle_kastor`;
`kappa-ds` `oracle_map`, `oracle_nbr`, `oracle_random_tree`, `oracle_set`;
`kappa-grammar` `oracle_ast_json`, `oracle_compile`,
`oracle_compiled_json`, `oracle_engine`, `oracle_lexer`,
`oracle_lkappa_compiler`, `oracle_parse`; `kappa-kasa` `oracle_frontend`;
`kappa-logging` `oracle_loggers`; `kappa-sim` `oracle_counter_sets`,
`oracle_edges`, `oracle_matching`, `oracle_printers`; `kappa-sitegraph`
`oracle_signature`; `kappa-symmetries` `oracle_symmetries`;
`kappa-toolset` `oracle_setmap`; `kasa` `oracle_reachability`; `kasim`
`fuzz_regressions`, `integration_tier_a`, `lockstep_tier_a`,
`messages_fuzz`, `non_utf8`; `kastor` `compare_ocaml`; `ocaml-compat`
`oracle_hashtbl`, `oracle_printf`, `oracle_random`. 12 skip part of their
tests and run the Rust-only rest (`oracle_collections` 1 of 3,
`oracle_influence` 1/2, `oracle_graph` 1/2, `oracle_stdio` 1/2,
`oracle_mvbdu` 2/3, `oracle_numerical` 1/2, `oracle_params` 3/6,
`oracle_pattern` 1/2, `oracle_misc` 2/7, `oracle_storage` 2/7,
`oracle_trace` 1/4, `oracle_format` 1/2); the others run in full (the
regen test of `kappa-yacc`, the `ub*` regressions, unit tests).

**Portability** (Linux aarch64, macOS, Windows). Found by `cargo clippy
--workspace --all-targets --target T` for the CI targets (std from rustup;
mimalloc's C replaced by a stub compiler, since nothing is linked;
`runs/11/p13/xcheck.sh`); every target is clean (0 errors, 0 warnings,
job 374585: `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu`,
`x86_64-apple-darwin`, `aarch64-apple-darwin`, `x86_64-pc-windows-gnu`,
`x86_64-pc-windows-msvc`). Fixed: OS strings as bytes through
`OsStr::as_encoded_bytes` and `ocaml_compat::ostr::os_string` (were
`std::os::unix::ffi`); the mimalloc constructor in the platform's
constructor section (`.init_array` / `__DATA,__mod_init_func` /
`.CRT$XCU`; the ELF section name broke macOS); the `Lwt_unix` eventfd
(Linux only) generalised to `kappa_sim::lockstep::lwt_notification_fds`
(a pipe elsewhere, as Lwt); `pipe2` (not on macOS) behind
`switchman::cloexec_pipe`; `/proc/self/exe` replaced by `current_exe`
(same on Linux); new `ocaml_compat::sys` (read/write on descriptors,
`SIGINT` handler, `Sys.time`, `gethostname`, `localtime`/`gmtime`,
permission bits, `strerror`) with a Windows implementation;
`KaSimAgent`'s stdin readiness on Windows through a reader thread;
`Filename.temp_dir_name` (`%TEMP%`); errno names from the error kind on
Windows; `oracle-client` without Unix-only metadata calls. Gated: the
`switchman` library is `#[cfg(unix)]` (its `KappaSwitchman` prints that
it is not available on Windows, exit 2), and the seven OCaml-comparison
test files listed in rust/README.md "Platforms" are `#![cfg(unix)]`.
What runs on macOS and Windows is checked by CI only (not on the
cluster): the first CI run after the push is the first execution there.

**CI.** `.github/workflows/rust.yml` (push / pull request on `rust/**`):
build, clippy `-D warnings`, `cargo test --release --workspace` with
`KAPPA_ORACLE=none` on Linux x86_64 and aarch64, macOS arm64, Windows
x86_64; release-profile overrides for the tests (no LTO, 16 codegen
units). `.github/workflows/rust-release.yml`: tags `v*` only; `dist`
binaries per target, archives with `.sha256`, `SHA256SUMS`, GitHub release
by `gh release create --verify-tag`. Both validated with PyYAML and
actionlint 1.7.7 + shellcheck 0.10.0 (0 findings, job 374587).

**Phase 13 gates** (13, a2cbf9958) (scripts in `runs/11/p13`, copies of
`runs/11/p12`'s plus `hide13.sh`, `none.sh`, `xcheck.sh`, `install.sh`,
`timing.sh`, `dist2.sh`, `yamlcheck.sh`): build and clippy (0 warnings,
job 374579); live: `testsA` 123 binaries, 325 passed, 0 failed,
`fuzz_regressions` 20/20 under load (374589); `testsB`
(`oracle_influence`) 2 passed (374590); `rest1` integration 159 and 264,
kasa cli 140, kade compare OK, unpatched `.ref` check 0 (374591); `rest2`
kasa agent 2010 SAME, lockstep 57, kamoha 3841 + 3 UB-151, agents cli
81/82 + 1 UB-152, agent stack (direct 453, switchman 39, kappy,
malformed 540, AST 2000 × 2), switchman 1499 (374592): the counts of
Phase 12. Golden replay, OCaml and Python hidden (`hide12.sh`): `cargo
build --workspace` from scratch + `cargo test --workspace` 327 passed, 0
failed, 2 ignored (374597); the test binaries one by one, part A 123
binaries 325 passed, 0 failed, `fuzz_regressions` 20/20, part B
(`oracle_influence`) 2 passed (374613); the 11a harnesses under `hide.sh`: C1 and C2 with the live
counts (374611, 374612; agents cli 80/82 + 2 UB-152, the racy case),
KaStor CLI 5/5 and interactive 124 (374614). `KAPPA_ORACLE=none` under
`hide13.sh`: 327 passed, 242 run (374579). No stray files from the gates
(two empty `output/profiling.html` files that the Phase 13 timing runs,
not a gate, left in the working directory were removed: `KaDE
n_phos_sites_10.ka -syntax 3 -d DIR` writes `./output/profiling.html`
whatever `-d` says, and the OCaml KaDE does the same, job 374659).

## 9. Phase 14: kappy wheels (14, uncommitted)

**The wheel test.** `dev/kappy/test-wheel.sh WHEEL VENV [DATA]` creates a
virtual environment, installs the wheel and pytest into it, and from a
scratch directory (not the repository root, whose `kappy/` must not be
imported) runs `dev/kappy/check_wheel.py` with the environment's Python
(`-I`): the version is set (`kappy/_version.py`), kappy is imported from
the environment; for a platform wheel with `KappaSwitchman`, every
bundled binary is executable, `BIN_DIR` is the bundled `kappy/bin` (with
`KASIM_DIR` set to the test data, so the source-checkout candidates come
after it), `KappaStd()` starts the bundled switchman, a model parses, and
the switchman's three children (Linux: `/proc/*/stat` and `/proc/*/exe`)
are exactly `KaMoHa`, `KaSimAgent` and `KaSaAgent` from `kappy/bin`; the
same through `kappa_bin_path` and `KAPPY_DIR` with a copy of the bin
directory elsewhere. Then pytest runs `tests/kappy` (`test_std.py`,
`test_snapshots.py`; `-k "not _KappaClientTest"`: the abstract base
class that nose skipped by its name, pytest would collect it, 6
deselected). A wheel without `KappaSwitchman` (pure, or Windows) runs
`test_snapshots.py` only and checks that `KappaStd()` raises
`KappaError`. CI (`kappy.yml`, and the release workflow) runs the same
script.

**PBS run** (scripts in `runs/11/p14`): `wheel.sh` builds both wheels
with `dev/kappy/build-wheel.sh` (job 374727): the platform wheel
`kappy-4.1.2+g09fedd474.dirty-py3-none-manylinux_2_34_x86_64.whl`, 5.4 MB
(13.9 MB unpacked: KaSaAgent 7.3 MB, KaSimAgent 3.5 MB, KaMoHa 1.7 MB,
KappaSwitchman 1.3 MB, the `dist` profile), `Root-Is-Purelib: false`,
bundled binaries byte-identical to `rust/target/x86_64-unknown-linux-gnu/dist`;
`auditwheel show`: consistent with `manylinux_2_34_x86_64` only (the
newest symbol version is `GLIBC_2.34`, from linking against the node's
glibc 2.34; only libc, libm and libgcc_s); the pure wheel
`kappy-...-py3-none-any.whl`, 21 kB. `test.sh` (job 374729) runs
`test-wheel.sh` with nothing else visible: `env -i`,
`PATH=/usr/bin:/bin`, tmpfs over `_build` (the OCaml binaries),
`rust/target` (the Rust binaries), `~/.opam`, `~/.cargo` and
`runs/11/patched*`, and the test data copied to `runs/11/p14/data`
(examples, `tests/kappy`, `file_order`: `KASIM_DIR` without a bin
directory). Platform wheel (Python 3.9, fresh venv): bundled `kappy/bin`
picked, agents from `kappy/bin`, `kappa_bin_path` and `KAPPY_DIR` OK,
tests/kappy 10 passed, 6 deselected; pure wheel: `KappaError` without
binaries, `test_snapshots.py` 3 passed. **manylinux2014**: `zig.sh` (job
374730) builds the four agents with `cargo zigbuild --target
x86_64-unknown-linux-gnu.2.17` (cargo-zigbuild 0.25.1, ziglang 0.17.1,
from PyPI into the build venv) — newest symbol `GLIBC_2.17`, 15 % to 18 %
smaller — and auditwheel tags that wheel
`manylinux2014_x86_64.manylinux_2_17_x86_64` (5.1 MB); the same hidden
test passes with it (job 374733), and so does `build-wheel.sh --glibc
2.17` end to end (job 374794). The zig-built agents behave as the native
ones: `switchman_compare.py` native against zig SAME 1499/1499 (the
recorded kappy sessions of the gate + random + mutants) and
`kamoha_compare.py` SAME 3844/3844 (job 375012). The release workflow
builds the Linux wheels that way. The final wheels (job 374793, the final
`build-wheel.sh`) pass the hidden test with Python 3.9 and 3.11.
Versions (job 374795): `KAPPA_VERSION=v4.1.3` gives `kappy-4.1.3`,
`v4.2.0-rc1` gives `4.2.0rc1`, `KAPPY_VERSION` wins over it, `vbogus` is
an error, no variable and no `v*` tag gives `4.1.2+g<sha>.dirty`; an
sdist built with `v4.1.3` and rebuilt into a wheel outside git keeps
`4.1.3` (its `kappy/_version.py`).

**CI reproduction** (the first `rust.yml` run failed in clippy):
`ci.sh` runs the workflow's commands with the pinned toolchain 1.100.0
under `hide13.sh` (OCaml, Python, golden sets hidden, `KAPPA_ORACLE=none`)
in its own target directory: release build, `cargo clippy --workspace
--all-targets --locked -- -D warnings` (debug profile) 0 errors, `cargo
test --release --workspace` (CI profile overrides) 327 passed, 0 failed,
2 ignored, 90 SKIP lines (job 374740). Cross-target clippy with the same
flags (`xcheck.sh`): aarch64 Linux, x86_64 and arm64 macOS, x86_64
Windows MSVC, 0 errors 0 warnings; the newest stable (1.101.0, installed
into a separate `RUSTUP_HOME`) is clippy-clean on Linux with the moved
test module (job 374788). Workflows: PyYAML, actionlint 1.7.7 and
shellcheck 0.10.0 clean, also on `dev/kappy/*.sh` (job 374792).

**Phase 14 gates** (14, uncommitted) (scripts in `runs/11/p14`, copies of
`runs/11/p13`'s; the whole set, `rust/` changed): build and clippy (0
warnings, 124 test executables, job 374732); live: `testsA` 123
binaries, 325 passed, 0 failed, `fuzz_regressions` 20/20 under load
(374736); `testsB` (`oracle_influence`) 2 passed in 2345 s (374737);
`rest1` integration 159 and 264, kasa cli 140, kade compare OK
(integration SAME 67, cli SAME 123 + KNOWN 8, fuzz SAME 2368 + KNOWN 93,
DIFF 0), unpatched `.ref` check 0 (374738); `rest2` kasa agent SAME 2010,
lockstep 57, kamoha 3841 + 3 UB-151, agents cli 81/82 + 1 UB-152, agent
stack (direct 453, switchman 39, tests/kappy OK with the changed
`kappy/kappa_std.py` through `KAPPY_DIR`, malformed 540, AST 2000 × 2),
switchman 1499 (374739): the counts of Phase 13. No stray files (the
stray check lists only the new untracked Phase 14 files).
