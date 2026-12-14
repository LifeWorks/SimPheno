# Random-model differential fuzzing (Phase 6b)

The corpus gates (INTEGRATION.md, LOCKSTEP.md) run hand-written models.
`dev/fuzz/kafuzz.py` generates **valid random Kappa models**, runs each
through the OCaml and the Rust KaSim with several seeds and option sets,
and compares everything: exit status, stdout, stderr, every file left in
the working directory, and the lockstep trace of every loop iteration.
A divergence is saved with its model and command and minimised by delta
debugging, so each finding comes with a small repro.

## Usage

```sh
eval $(opam env --switch=kappa-oracle)      # only to (re)build the oracle
dev/fuzz/nightly.sh 3600 /tmp/fuzz-tonight   # budget in seconds, output dir

# the pieces
python3 -I dev/fuzz/kafuzz.py gen 42                 # print the model of seed 42
python3 -I dev/fuzz/kafuzz.py run --out DIR --budget 600 --jobs 16 [--seed0 N] [--cases N]
python3 -I dev/fuzz/kafuzz.py run --out DIR --case-list FILE   # rerun given case numbers
python3 -I dev/fuzz/kafuzz.py check model.ka -- -mode batch -seed 1 -l 100 -syntax 4
python3 -I dev/fuzz/kafuzz.py minimise DIR/divergences/caseN
python3 -I dev/fuzz/kafuzz.py stats DIR              # rewrite DIR/summary.txt
python3 -I dev/fuzz/kafuzz.py recheck DIR            # rerun DIR/divergences/* (KAFUZZ_RECOPY=1)
python3 -I dev/fuzz/kafuzz.py merge OUT SHARD...     # merge runs (results, divergences, summary)
```

`run --work W` (or `KAFUZZ_WORK`; `WORK` for `nightly.sh`) puts the
per-case work directories in `W` (default `DIR/work`), e.g. node-local
storage; only the results and the divergences are written to `DIR`.

### Batch jobs (PBS)

On the cluster, the login node only builds; fuzzing runs in jobs, and
everything a job reads or writes (binaries, `DIR`) must be on `/data`
(compute nodes do not see the login node's `/tmp`). The work directories
go to the node-local `$TMPDIR` the job helper sets. Shard the case range
over a few one-node jobs and merge:

```sh
(cd rust && cargo build --release -j 8 --target-dir /data/fengs/kappa-hpc/fuzz-target)
R=/data/fengs/kappa-hpc/runs/6b/nightly-$(date +%Y%m%d)
DAY=$(( ($(date +%s) / 86400 % 100000) * 1000000 ))   # new cases every day
for k in 0 1 2 3; do
  dev/hpc/qrun.sh -n 48 -t 04:00:00 -m 128gb -N fuzz$k -- env BUILD=0 \
    RUSTBIN=/data/fengs/kappa-hpc/fuzz-target/release SEED0=$((DAY + k * 250000)) \
    sh dev/fuzz/nightly.sh 10800 $R/shard$k
done
# when the jobs are done:
python3 -I dev/fuzz/kafuzz.py merge $R/all $R/shard0 $R/shard1 $R/shard2 $R/shard3
```

(`JOBS` is set to the job's core count by the helper; in a job,
`nightly.sh` puts the work directories in the node-local `$TMPDIR`.)
Divergences are minimised inside each job after its budget, so leave
~30 min of walltime over the budget. A shard runs ~25 000 cases an hour
on 46 workers, so 250 000 cases apart is plenty. A broken node (one
where jobs end at once with `Exit_status = -2` and no log) can be
avoided with `host=` in the select statement.

Binaries: `OCAMLBIN` (default `_build/install/default/bin`) and `RUSTBIN`
(default `rust/target/release`, must hold `KaSim` and `trace-diff`).
`run` copies both into `DIR/.bin-ocaml` and `DIR/.bin-rust` first (the Rust
directory holds symlinks to the OCaml tools, so stories are computed by
the OCaml KaStor on both sides), so a rebuild during a long run does not
change the binaries under it; `KAFUZZ_RECOPY=1` forces a new copy.
`nightly.sh` builds the Rust binaries, picks a case range from the date
(`SEED0`), runs with `JOBS` (default: 2/3 of nproc or of the cgroup CPU quota) workers, minimises, and
exits 1 if anything diverged.

Everything is deterministic in the **case number**: the model (generated
or corpus mutant), the number of runs, every option set and every KaSim
`-seed` derive from it (`random.Random("case-N")`, `"runs-N"`).

## Output

`DIR/results.jsonl`: one line per case (origin, syntax, feature counts,
and per run: options, OCaml status/error, events, loop iterations,
outcome counts, verdict). `DIR/summary.txt`: totals, divergences, skips
with reasons, OCaml error messages seen (runs where OCaml itself fails are
compared like the others), feature coverage. `DIR/divergences/caseN/`:
`model.ka`, `runK/{cmd.json,diff.txt,ocaml.*,rust.*}` of each diverging
run, and after minimisation `min.ka`, `min.cmd` (the KaSim command line),
`min.diff`.

## Generator

`Gen` builds an abstract model and renders it in **syntax 4** (80%) or
**syntax 3** (20%); rules are rendered in arrow or edit notation (v4),
arrow only in v3 (with v3's positional agent matching: kept agents first,
then deleted/created; unrepresentable rules are redrawn).

- **Signature**: 1–5 agents (some with names like `x~y`, `R-1`), 0–5 sites,
  internal states, counters `c{=min / +=max}` (v4), optionally a declared
  contact map `x[y.B z.C]`. A random set of allowed bonds drives every
  pattern and rule.
- **Rules**: 0–4 LHS agents (some deleted), created agents, internal state
  tests/modifications (`{u/p}`, `{#/p}`), link tests `.`, `_`, `#`, bond
  types `s.A`, bonds inside or across connected components, unbinding,
  binding, side effects (`x[_/.]`, freeing the partner of a deleted
  agent), counters `{=n}`, `{>=n}`, `{<=n}` (patterns only, see below),
  `{=x}` with `x` in the rate, deltas `+=k`/`-=k` kept within bounds,
  tokens on either side (`| 2 t0`), token-only rules, bidirectional rules
  (`<->` with two rates), unary rates `{k}` and `{k:radius}` on rules with
  two LHS components, labels or none, `%guard_param` guards `#[g1]`.
- **Rates and expressions**: constants (tiny, moderate, `0`, huge `1e6`–`1e12`,
  `inf`), `%var`s, `|pattern|`, `|token|`, `[T]`, `[E]`, `[E-]`, `[Emax]`,
  `[Tmax]`, `+ - * / ^ [mod]`, `[log] [exp] [sin] [cos] [tan] [sqrt] [int]`,
  `[max]`/`[min]`, conditionals `b [?] x [:] y`, boolean `&& || [not]`,
  comparisons. Negative rates happen (and are compared: OCaml's error).
- **Declarations**: `%var` (in definition order), `%obs` (patterns or
  expressions), `%plot`, `%token`, `%init` of mixtures (with bonds), of
  tokens (`%init: 3 t0`, v3 `%init: t0 <- 3`), counts from 0 to 3000 and
  fractional, `%def` (`maxConsecutiveClash`, `dumpIfDeadlocked`,
  `plotPeriod`, `T0`, `progressBarSize`, `outputFileName`); 15% of the
  models are shuffled (declarations out of order).
- **Perturbations**: `alarm`, preconditions, `repeat`, effect lists (both
  `e1; e2;` and `(e1; e2)`) of `$ADD`, `$DEL` (incl. `inf`), `$APPLY`,
  `$SNAPSHOT` (`.ka`/`.dot`/`.json`, computed names `"s_".[E].".ka"`, raw
  `[true]`, unnamed), `$PRINT`/`$PRINTF` (to stdout and files), `$UPDATE`,
  `t <- e`, `$STOP` (with or without file), `$DIN` (relative, absolute,
  probability, on/off), `$TRACK` (label or pattern: stories by KaStor),
  `$PLOTENTRY`, `$SPECIES_OF`.
- **Profiles** (edge cases): `plain`, `polymer` (an `l`/`r` chain with
  unary ring closure, big components), `clash` (few agent types, many
  binary rules on the same agents), `edge` (more `inf`/huge/zero rates,
  empty mixtures), `tokens`.
- **Guards**: every model gets `%mod: [E-] > N do $STOP;` and
  `%mod: [E] > N do $STOP;` (null events do not count towards `-l`), and
  `%mod: alarm 150 do $STOP;` if it has alarms (a deadlocked model with
  alarms loops forever in simulated time), except 5% of the models without
  alarms.

Constraints were calibrated against OCaml so that ~90% of the generated
models compile and simulate: no numeric state names, counters always
bounded and not in v3 (the v3 parser does not accept counters in rules),
`<=` counter tests only in patterns (OCaml: "<= Should have been removed
not implemented"), no `=`/`<>` on `[T]` without alarm, token assignment
only in parenthesised effect lists, `$APPLY`/`$DEL` patterns mostly
without wildcards ("Ambiguous rule in modification"), `$SPECIES_OF` on one
connected component, no `if` in initial quantities. The rejected rest is
still compared (messages and exit status).

**Corpus mutants** (20% of the cases): a `.ka` of
`tests/integration/{simulation,compiler,boolean_parameters}` or
`examples/`, with rate constants and `%init` quantities scaled, zeroed or
made huge, plus 0–3 perturbations (`$SNAPSHOT`, `$PLOTENTRY`, `$STOP`,
`$DIN`, `$ADD`/`$DEL` of a declared agent) in the `(…)` form both syntaxes
accept. Syntax 4 is used unless OCaml rejects the mutant, then 3; mutants
OCaml rejects in both are skipped.

## Runs

Each case runs 1–3 times, each with its own options:
`-mode batch -seed S`, an event limit (0–3000; 65%) or a time limit
(0.05–10), `-p` (60%), `-o data.csv|.tsv|.svg|"my plot.csv"`, `-trace`,
`-sharing None|Compatible|Max`, `-rescale`, `-var`, `-initial`,
`--gluttony`, `--compile`, `-dump-cc`, and `-syntax`. Both sides run as
`DIR/…/bin/KaSim ../model.ka OPTS -d out` (same `argv[0]` through a
switched symlink, as `examples_compare.sh`), stdin `/dev/null`,
`KAPPA_LOCKSTEP` with `KAPPA_LOCKSTEP_EVERY=1`. When OCaml exceeds the
timeout (`KAFUZZ_TIMEOUT`, 30 s) the run is retried with
`KAPPA_LOCKSTEP_EVERY=97` (graph hashing of big graphs dominates), then
skipped if OCaml still times out ("OCaml timeout"); Rust gets 4× the time.
If no loop iteration ended during the last 10 s before the timeout (the
lockstep trace stopped growing), the OCaml run is a **hang**: Rust is run
with a 15 s timeout and must hang too (else the run is a `status`
divergence), and the run is skipped as "OCaml and Rust hang", with the
likely cause, from the hung OCaml process just before it is killed: "no
file descriptor left (UB-29)" (it holds nearly `ulimit -n` descriptors),
"allocating (UB-28 or many multi-cc instances)" (more than 1 GB
resident), else "-u time and an alarm (UB-27)" when the run has both, else
"hang or stall" (also single iterations or initial states that take more
than 10 s in both, e.g. big corpus models). The other OCaml timeouts (trace still growing) are models that
grow without bound (e.g. a creation rule at 1e6 in one of the 5% of the
models without `$STOP` guards). Each KaSim also runs under an
address-space cap (`KAFUZZ_MEM_GB`, 16 GB) and an 8 MB stack limit (as on
a default system: the batch nodes have no stack limit, and OCaml then
recurses for hours where it raises `Stack_overflow` elsewhere); runs where OCaml dies with
"out of memory" are skipped (a 3-agent rule `C(), C(c[#]), C(c[.])` on 385
`C` with `maxConsecutiveClash` 1 grows by ~0.7 GB/s in OCaml and in Rust; the
two runtimes word the failure differently). Until Phase 6c the Rust
engine needed ~1.45x OCaml's memory where a rule has huge instance sets
(case409077: `$APPLY` of `E(),E(),E() -> ...` on 246 `E`, OCaml 11.4 GB,
Rust 16.4 GB) and was rerun with twice the cap when only it ran out; since
6c it stores such instance lists compactly (case409077: 0.26 GB) and the
retry is gone. An OCaml run that stalls while Rust ends is rerun with 4x
the time ("OCaml rerun with 4x the time": big corpus mutants whose
initial state takes > 10 s).

**No KaSim outlives the driver.** Each run is started in its own session
(process group) under coreutils `timeout -s KILL` (the timeout + 15 s: a
hard bound even if the driver is `SIGKILL`ed); on a timeout the whole
group (KaSim and the KaStor it may start) is killed by its PID; on
`SIGTERM`/`SIGINT`/`SIGHUP` (e.g. `qdel`, the walltime) and at exit the
driver kills the groups of every run in flight.

Compared: exit status; stdout and stderr; every file under the working
directory (`out/` and anything written elsewhere), `profiling.*` and
`compression_status.txt` excepted; masks as `examples_compare.sh` (uuid
values, `took Xs`, `time: X`). Traces with `trace-diff`; the `start`
headers that KaStor (stories of `$TRACK`) adds to the trace hold random
temporary file names, which are masked.

## Minimisation

`minimise` keeps the property "the run still diverges with one of the
original kinds" (`trace` when the trace diverged, else the differing
outputs) and: drops blank lines; delta-debugs the lines of the model
(ddmin; signature lines that rules need are kept automatically, since
removing them makes OCaml fail with a different kind); lowers the limit
(`-l 0, 1, 5, 20, 100`); drops options that are not needed.

## Regression tests

`rust/tests/fuzz_regressions/NN_name/{model.ka,cmd.json}`, run by
`cargo test --release -p kasim --test fuzz_regressions` (needs the OCaml
build; compares as the fuzzer does). `cmd.json` holds `args` (the KaSim
options), a `note`, and optionally `timeout` (seconds) for a model on
which OCaml never ends: both KaSims are killed after it, OCaml must not
have ended and Rust must not have either (cases 07, 08), and `nofile`
(both run under `prlimit --nofile=N`).

| case | found by | what |
|---|---|---|
| 01–03 | fuzz | `$PLOTENTRY` without plot (UB-23): the `Assert_failure` text, and the exception escaping at the call site (rest of the effects, the event and its lockstep line not done) |
| 04 | oracle_parse on the grown corpus | non-UTF-8 names in syntax errors |
| 05 | oracle_compile | an observable that deletes an agent: OCaml's `assert false` text |
| 06 | fuzz (long run case101855) | raw `$SNAPSHOT` of many species was quadratic (Rust timed out); raw bucket order |
| 07 | fuzz (f4 case1581) | UB-27: alarm past the time limit, both loop forever |
| 08 | fuzz (case401035) | UB-29: no file descriptor left, `open_out_fresh` retries forever (Rust gave up after 10^6 names); Rust also holds OCaml's Lwt eventfd so the limit is hit at the same event (`nofile`: run under `prlimit --nofile=N`) |
| 09 | fuzz (case614726) | the flux warning "An infinite (or NaN) activity variation has been ignored" of a rule updated before another rule's activity turns negative: Rust collected the warnings and dropped them when the error escaped |
| 10 | fuzz (case617325) | `$SPECIES_OF` added at every event: each addition copied the whole tracked list (quadratic, Rust timed out); the lists (`species`, `story_machinery`) are now deques, read in place; species lines in list order |
| 11 | fuzz (case322474) | an `assert false` of `Edges.remove_internal`: Rust printed a made-up `Assert_failure(edges.ml:375)` instead of OCaml's `File "core/siteGraphs/edges.ml", line 417, characters 14-20: Assertion failed`; every such site of edges, navigation, lKappa, renaming, pattern and pattern_compiler now has OCaml's text (line and column of the `assert`) |
| 12 | fuzz (case325184) | `$TRACK` added at every event with `-trace`: `store_obs` copied the whole tracked-pattern map at every event (quadratic, Rust timed out); same fix as 10 |
| 13 | fuzz (6c run, case900755178) | no descriptor left: the `$PRINT` fails (printed by KaSim's last handler), then the handler's `Outputs.close` fails opening the SVG plot; that exception escapes the handler (OCaml runtime: `Fatal error: exception Sys_error(...)`, exit 2, rest of the handler skipped); Rust printed it as handled, exit 3 |

## Results

See PLAN.md §11, Phase 6, "6b".

Long run of 2026-12-11 (cases 300000–328229, 400000–427155,
500000–527015, 600000–627582; 4 jobs × 46 workers, 10 954 s): 109 985
models, 232 327 runs identical, 245.7 M events, 10 diverging runs (all
fixed or explained: slow OCaml, Rust out of memory at the cap, and the
fixes of regressions 09–12), 3 097 runs skipped (OCaml timeouts, runs
where both hang, OCaml out of memory). Merged summary:
`/data/fengs/kappa-hpc/runs/6b/long/all/summary.txt`. The shards ran
without a stack limit; all 2 245 cases with an OCaml timeout or hang
were rerun under 8 MB (`--case-list`): 0 DIFF.
