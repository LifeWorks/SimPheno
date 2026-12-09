# Lockstep event traces

Both simulators (OCaml oracle and Rust port) can emit a per-iteration trace
of the main loop (`State_interpreter.a_loop`). Two traces of the same model and
seed must be **identical line by line**. `trace-diff` finds the first
difference and says which part of the simulator to look at.

Enable it with:

```sh
KAPPA_LOCKSTEP=trace.jsonl KaSim -seed 42 -l 1000 model.ka -d out
```

When the variable is unset or empty, nothing is computed and outputs are unchanged.

`graph` and `activities` cost time proportional to the model size. Set
`KAPPA_LOCKSTEP_EVERY=N` to compute them only on iterations 0, N, 2N, ...
(other lines carry `"-"`). The `rng` fingerprint is always present. Narrow
down with a sparse N first, then re-run with N=1 around the divergence.

The file is opened in **append** mode. Each run first writes a header line
`{"start":[...args...]}` (argv without the program path; OCaml `%S` quoting,
which matches JSON for plain ASCII arguments). One file can therefore hold all
KaSim runs of a test script. Delete the file before a fresh run.

## Line schema

One JSON object per loop iteration:

| field | meaning |
|---|---|
| `ev0`, `t0` | event counter and time **before** the iteration |
| `activity` | total activity `Random_tree.total` used for dt |
| `rd` | the uniform draw used for dt (`Random.State.float rs 1.0`) |
| `dt` | `abs_float (log rd /. activity)` |
| `pick` | `null` if no rule was picked (deadlock, perturbation-only iteration), else `{rule, unary, roots}`: rule id, whether the unary (odd) slot of the activity tree was chosen, root agent ids in connected-component order (`null` = no instance found) |
| `outcome` | `success`, `clash`, `corrected`, `blocked`, `correction` (mixture changed by a perturbation and the instance became invalid), `stop`, or `none` |
| `ev`, `t` | event counter and time **after** the iteration |
| `null_events` | `Counter.nb_null_event` after the iteration |
| `rng` | fingerprint of the full RNG state after the iteration |
| `graph` | fingerprint of the site graph + tokens after the iteration |
| `activities` | fingerprint of every slot of the rule-activity tree after the iteration |

Floats are written as `["<16 hex digits of IEEE bits>", "<%.17g>"]`. Compare
the hex. The decimal is only for humans.

## Hash definitions (must be reproduced exactly)

All hashes are **FNV-1a 64-bit** (offset `0xcbf29ce484222325`, prime
`0x100000001b3`) over a byte stream built with three primitives:

- `feed_string s`: the bytes of `s`
- `feed_int i`: decimal representation of `i` (with leading `-` if negative), then `;`
- `feed_float f`: 16 lowercase hex digits of the IEEE-754 bits of `f`, then `;`

Output is 16 lowercase hex digits.

**rng**: `feed_int idx`, then `feed_int` of each of the 55 state words in order.

**graph**: `feed_string (edges_hash)`, then `feed_string "tokens:"`, then for
each token in id order: `F` + `feed_float v`, or `I` + `feed_int v`, or `L` +
`<decimal int64>;` (as `Nbr.F`/`I`/`I64`).

**edges_hash** (`Edges.lockstep_hash`): `feed_string "free:"`, `feed_int top_id`,
`feed_int` of each id of the free-id list **in list order**. Then, for each agent
id `ag` in increasing order whose sort is defined: `feed_string "A"`,
`feed_int ag`, `feed_int sort`, then for each site `s` in order: internal state
(`feed_int i`, or `feed_string "_;"`) followed by link (`feed_string ".;"` if
free, else `feed_int ag'` `feed_int s'`). If the tables are outdated:
`feed_string "OUTDATED"`.

**activities** (`Random_tree.lockstep_hash`): for `i = 0 .. 2*nb_rules-1`:
`feed_int slot` (the tree slot lazily assigned to id `i`, or `-1` if not yet
assigned) then `feed_float weight` (`0.` if not assigned). This captures the
tree *layout* as well as the weights. The layout determines which rule a given
uniform draw selects.

> Instrumentation must never call `Random_tree.find`/`is_infinite`/`add`: they
> allocate slots on first access and change the simulation. (The first version
> of this hook did exactly that; the trajectory changed.)

## Reading a divergence

| first differing field | likely culprit |
|---|---|
| `rng` only, before anything else | a different **number of draws**: clash/null-event paths, unary instance path, `List_util.random` vs `IntCollection` |
| `activity` / `rd` / `dt` | the previous iteration's `activities` or `rng` should already differ. If not, float formatting or `log` |
| `pick.rule` | `Random_tree.random` (D2) given identical activities |
| `pick.roots` | instance selection: `Instances`/`Roots`, `IntCollection` (D4), `ValMap` (D5), unary candidates |
| `outcome` | `apply_given_instance` clash detection, blocked/corrected logic |
| `graph` | rule application (actions, side effects, agent creation and free ids) |
| `activities` | incremental update of instances after rule application (`update_outdated_activities`, rate evaluation) |
| `ev`/`t`/`null_events` | `Counter` |
