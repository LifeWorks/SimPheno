# Upstream KappaTools bugs found during the Rust rewrite

Status: **all open, fix scheduled after the rewrite is complete.**

The rewrite reproduces OCaml KaSim bit for bit (PLAN.md, decision 2), so the
Rust port currently reproduces every bug below *on purpose*, and a
differential or unit test pins each one. Do not fix them piecemeal during
the rewrite: a fix changes results versus the OCaml oracle and breaks the
lockstep/golden comparisons that tell us the port is correct.

## How to fix (after the rewrite)

For each bug, in its own commit:

1. Fix the Rust code at the location given in the entry below.
2. Turn the pinning test into a test of the *correct* behaviour, keeping
   the repro input as a regression test.
3. The differential test against OCaml will now differ on the affected
   inputs. Mark those inputs as an expected deviation (oracle comparison
   skipped or inverted for them) rather than deleting the test.
4. Regenerate any golden outputs that change (for UB-1 and UB-2,
   trajectories can change; rerun the lockstep suite and record what moved).
5. Add a line to the deviations log (PLAN.md §"Deviations log") and set the
   entry's status here to **fixed in Rust** (with the commit).
6. Optionally report or fix upstream in OCaml (KappaTools). Decide this per
   bug; if OCaml is fixed too, the oracle can be rebuilt and the deviation
   removed.

Severity: **High** = silently wrong simulation results. **Medium** = wrong
numbers or a hang on some inputs. **Low** = crash or bad message on invalid
input, a latent bug, or a performance issue.

## Summary

| ID | Severity | Component | Symptom |
|---|---|---|---|
| UB-1 | High | `ValMap` (simulation sampling) | Weights drift after double rotations; a key can end with weight 0 and is never drawn |
| UB-2 | Medium | `Tools.pow64` / `Nbr.pow` | `I64 3 ** I64 2 = 3` (wrong power for 64-bit ints) |
| UB-3 | Medium | syntax-4 lexer | KaSim hangs forever on `/* "" */` |
| UB-4 | Low | syntax-4 lexer | Uncaught `Failure "int_of_string"` on integer literals ≥ 2^62 |
| UB-5 | Low | syntax-3 lexer | Uncaught `Failure "lexing: empty token"` on an unterminated `/*` |
| UB-6 | Low | syntax-4 lexer | Unterminated `/*` silently swallows the rest of the file |
| UB-7 | Low | syntax-4 parser | Error location of "invalid internal state or missing '}'" is read from stale parser memory |
| UB-8 | Low (latent) | `SetMap.Map.union` | Wrong key when the first map is shorter (unused by KaSim) |
| UB-9 | Low (perf) | `ValMap.create` | Height computed with `min`, so trees are badly unbalanced |
| UB-10 | Low | `Ast` JSON | `compil_of_json ∘ compil_to_json` loses `Absent` agent locations |
| UB-11 | Medium | counters, signature inference | Two `%init` of an undeclared agent with counter values 4 and 0: `Stack overflow` |
| UB-12 | Medium | counters, signature inference | Same with values 1 and 0: "Internal Error ... Link 2 is problematic! LKappa is either broken or unused!" |
| UB-13 | Low (latent) | `Contact_map` JSON | `of_yojson (to_yojson c)` reverses both array levels of the contact map |
| UB-14 | Low | `LKappa.rule_of_json` | Reading a rule whose unary rate has a radius fails (`Invalid_argument "index out of bounds"`) |
| UB-15 | Medium | `Pattern_compiler.find_implicit_infos` | `A(x[_]), B(y[s.C])` (an `x[_]` with several possible partners before an `y[s.C]`): "Internal Error ... Link 2 is problematic!" |
| UB-16 | Low | `LKappa_compiler`, `$SPECIES_OF` | The pieces of the `$SPECIES_OF` file name are concatenated in reverse order |
| UB-17 | Low | `Pattern.Env.of_yojson` | A read-back environment has different `recogn_nav` for some CCs than the one that was dumped |
| UB-18 | Medium (latent) | `SetMap.Set.disjoint_union` | Returns `Some` for intersecting sets when the shared element is a split point, so `Matching.reconstruct`/`add_cc` can accept non-injective matchings |
| UB-19 | Low | `Snapshot.counter_value` | A cycle of counter agents makes `species`/snapshot export recurse forever (`Stack overflow`) |
| UB-20 | Low | `Kappa_printer.bool_expr` | Tokens in boolean expressions print as `||t||`, so `inputs.ka` (and `--compile`/`-make-sim` dumps) of a model with a token in a `%mod` condition does not parse back |
| UB-21 | Low | `Generic_rule_interpreter.store_activity` | The "activity of rule ... has become negative" error names the rule whose id is the *activity* id (2·rule or 2·rule+1), i.e. the wrong rule, or fails with `index out of bounds` |
| UB-22 | Low | simulator warnings | Buffered warnings read the mutable counter when printed, not when emitted: "At t=..., X does not apply (anymore)", "tracking DIN ... was already on" and the deadlock warning show the time/event of the end of the simulation |
| UB-23 | Low | `Outputs.plot_now` | `$PLOTENTRY` in a model without observables (no plot file is opened) dies with `Assert_failure` ("File \"core/cli/outputs.ml\", line 156, characters 12-18: Assertion failed", exit 3) |
| UB-24 | Low | `Evaluator.do_interactive_directives` | Interventions (`$ADD`/`$DEL`/...) whose pattern uses a bond are refused as "new link type" (physical-identity check on the signature) |
| UB-25 | Medium | `Kasim_runtime.select_observables` | A `SimulationDetailPlot` request whose offset is past the last line makes `Array.sub` raise and kills the agent |
| UB-26 | Low | `Kappa_facade.parse` | A bad `%def` value raises `Malformed_Decl` outside `Lwt.catch` and kills the agent |
| UB-27 | Medium | `State_interpreter.perturbate_until_first_backtrack` | An alarm past `-u time -l` makes KaSim loop forever (the stopping time is not removed, `dti` stays 0) |
| UB-28 | Low | `Nbr.maybe_iteri` | `$ADD` of an infinite quantity never ends (allocates until killed) |
| UB-29 | Low | `Kappa_files.aux_open_out_fresh` | A fresh output file name is searched forever when `open` fails for another reason than an existing file (e.g. no file descriptor left) |
| UB-30 | Low | `Edges.remove_internal` | A valid rule rewriting an internal state dies on `assert false` (edges.ml line 417); cause not isolated |
| UB-31 | Low | `Pattern.raw_find_ty` (via `Model.of_yojson`) | A garbled environment in a trace makes KaStor die on `assert (i >= 0)` (core/term/pattern.ml line 104) instead of a JSON error |
| UB-32 | Low | `Model.of_yojson` | Bad model JSON escapes as `Failure "tl"` (empty `filenames`), `Malformed_Decl` (duplicate `algs`/`tokens` names) or `Invalid_argument "index out of bounds"` (ids out of range, in the printers) instead of `Type_error` |
| UB-33 | Low | `Trace.fold_trace` | A valid trace whose top-level fields are in another order is rejected ("trace lacks the field ... (at the right place)") |
| UB-34 | Low | `StoryProfiling.close_event` | The "Interrupted" cell of an interrupted task is printed on the main logger, not on the profiler |
| UB-35 | Low (latent) | `Circular_buffers.clean` | After `clean`, iterating the buffer yields default values |
| UB-36 | Low | `StoryProfiling.int_of_json` | Error message says "Not a correct float" for an int field |
| UB-37 | Low (latent) | `Exception_without_parameter.exn_to_json` | The `Unix.Unix_error` branch is unreachable (the `UnixLabels.Unix_error` branch, the same exception, matches first), so it is always encoded as `UnixLabels.Unix_error` |
| UB-38 | Low | `Exception_without_parameter.stringlist_of_exception` | `Scanf.Scan_failure` is printed as `Scanf.Scan.failure(` |
| UB-39 | Low | `Graph_json.linestyle_of_json` | Error message says "Not a correct headkind" for a line style |
| UB-40 | Low | `Graph_loggers.print_edge` (DOT) | An edge with both a label and a line style prints `label="x"style="dotted"` (no separator); dot may reject it |
| UB-41 | Low (latent) | `Int_storage.Int_storage_imperatif.expand_and_copy` | Growing copies only `dimension` slots (slot `dimension` is lost); shrinking leaves the array one slot short and a later access raises `Invalid_argument "index out of bounds"` |
| UB-42 | Low (latent) | `Int_storage.Int_storage_imperatif.fold2`/`fold2_common` | Only indices up to the smaller of the two sizes are visited |
| UB-43 | Low (latent) | `Int_storage.Quick_key_list.free` | Freeing leaves the key in `keys`: later folds log spurious errors and setting it again duplicates the key |
| UB-44 | Low (latent) | `Int_storage.Quick_key_list.fold_with_interruption` | Each step uses the initial `error`: errors logged by earlier steps are dropped |
| UB-45 | Low (latent) | `Int_storage.Quick_key_list` iteration | `for_all`/`fold_with_interruption` visit newest first, `iter`/`fold` oldest first |
| UB-46 | Low (latent) | `SetMap.Map.remove_with_logs` | Removing a missing key raises `Failure "Try to remove an association that is not defined in Map.remove"` (the `failwith` meant as a logged error is evaluated eagerly) |
| UB-47 | Low (latent) | `SetMap.Set.diff_with_logs` | Computes `minus`, not the symmetric difference its name suggests |
| UB-48 | Low (latent) | `SetMap.Map.map2_with_logs` | The `h` branch uses `errors` instead of `error`, dropping the errors of the right subtree |
| UB-49 | Low (latent) | `Map_wrapper.Proj2.proj2`/`proj2_monadic` | Two keys projecting to the same pair log "Attempt to add an association over a former one" (`MC.add` instead of an overwrite/merge) |
| UB-50 | Low (latent) | `Dictionary.unsafe_allocate` | Does not reset `is_stabilized`, so a stabilized dictionary misses new entries in `translate`/`iter` |
| UB-51 | Low (latent) | `Misc_sa.inter_list` | Returns the intersection in reverse order |
| UB-52 | Low (latent) | `Working_list.pop` | With empty in/out lists and a non-empty pool it would loop forever (state not reachable through the API) |
| UB-53 | Low | `Blackboard_generation.add_step_strong` (created agents) | After a step that creates agents while an opening fictitious event exists, `pre_fictitious_list` is reset to `[]`, losing this step's and earlier steps' mutexes (so `finalize` adds no closing events for them) |
| UB-54 | Low | `Blackboard_generation.add_step_strong` (step ids) | After the created-agents block the step id is rebound to `nsid + 1`, so later `Lock_side_effect` labels of the step and the counter `add_step` returns jump |
| UB-55 | Low | `Blackboard_generation.add_step_strong` (substitutions) | Each substitution event restarts from the fictitious list read before the created-agents block: only the last substitution's mutexes survive |
| UB-56 | Low | `Blackboard_generation.add_step_strong` (side effects) | Each ambiguous side-effect `Lock_side_effect` predicate is consed twice onto the fictitious list, so `finalize` adds two closing events to its column |
| UB-57 | Low | `Blackboard_generation.add_step_strong` (creations) | A step creating agents records no creation action when the opening fictitious event is first allocated by a substitution side effect |
| UB-58 | Low | `Blackboard_generation.finalize` | Event levels are computed only when there are fictitious wires: with an empty `pre_fictitious_list` every event keeps level `Highest` whatever the heuristic |
| UB-59 | Low | `Blackboard.import` | `n_unresolved_events_by_level` counts events 1..n_events instead of 0..n_events-1 (event 0 never counted, the dummy slot counted) |
| UB-60 | Low (latent) | `Blackboard.print_blackboard` | Errors logged while printing older stack levels are discarded (`let _ = List.fold_left ...`) |
| UB-61 | Low | `Dag.aux_outer` (story table) | A story is merged with one whose prehash is strictly longer without comparing canonical forms (empty suffix against `Outer_leave(_::_, id')`) |
| UB-62 | Low | `Dag.aux_outer` (`To_inner`) | With `t::q` the existing outer map is dropped and replaced by a single binding, added twice |
| UB-63 | Low | `Causal.depth_and_size_of_event` | Returns the depth of the last event (in key order) instead of the maximum depth; that value is the depth column of `*_Summary.dat` |
| UB-64 | Low | `Dag.graph_of_grid` | The dummy-graph branch returns without the `close_event` of the `Graph_conversion` profiling event |
| UB-65 | Low | `Causal.fold_over_causal_past_of_obs` | Opens the `Build_configuration` profiling event twice (nested) |
| UB-66 | Low (latent) | `Graph_closure` statistics | The statistics print is guarded by `config.max_index > 300` while every config sets `max_index = 300`: dead code |
| UB-67 | Low | `Pseudo_inverse.cut` (shared predicate map) | Only the columns of agents created in the trace are recycled in the handler's shared `steps_by_column`: entries of earlier stories leak into later `cut` calls |
| UB-68 | Low | `Kappa_instantiation.convert_init` | `split_init` fails with `Failure "Problematic initial event"` whenever an `Init` step contains any `Bind`/`Remove` and at least one `Create` (the test runs over the whole remaining action list) |
| UB-69 | Low (maybe intended) | `Po_cut.cut_step` | `keep`/`keep2` test against the predicates seen *before* the step's own creations are removed (closure capture; the later `let seen` shadows it) |
| UB-70 | Low (latent) | `Generic_branch_and_cut_solver.iter` (all-stories mode) | When all stories per observable are requested, every compression writes `FAIL_<n_story>_<n_branch>.sxw` to the output directory (leftover debug `export_blackboard_to_xls`); unreachable while `Compression_main.get_all_stories = false` |
| UB-71 | Low | `Generic_branch_and_cut_solver.compress` | `Priority.n_branch := 1 + (!Priority.n_branch + 1)` increments the branch counter by 2 (`next_choice` adds 1); only the xls dump file names depend on it |
| UB-72 | Low | `Propagation_heuristics` error messages | "Compression mode has to been selected" (exception text says "has not been selected"); `"An empty wire has been selected" ^ string_of_int n` has no separator before the number |
| UB-73 | Low (latent) | `Propagation_heuristics.next_choice` / solver `iter` | The profiling info returned by the unresolved-event search (`next_choice`) and by `next_choice` (in `iter`) is dropped; harmless while nothing updates it there |
| UB-74 | Low (latent) | `Propagation_heuristics` debug traces | Unreachable debug texts are wrong: down-case 5 says "a test but no action" although there is an action; up-case 11 prints `preview_predicate_value` instead of the value used |
| UB-75 | Low | `Utilities.lift_to_care_about_ambiguities` | Every `Neutral` stage marks the trace as ambiguous (`handle_ambiguities effect true`), so the next stage that needs an unambiguous trace runs the alpha-conversion again (extra work, extra "- alpha-conversion" log line per iteration) |
| UB-76 | Low (latent) | `Utilities.transform_trace_gen` / `make_unambiguous` | `trace == trace'` compares a freshly built record physically: always false, the "unchanged" branches are dead |
| UB-77 | Low | `KaStor -format` | A bad value raises `ExceptionDefn.Malformed_Decl` out of `Arg.parse`: `Fatal error: exception Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)` (exit 2) instead of a usage error; the message is never shown; the option's doc says "Print stories in html format" |
| UB-78 | Low | `KaStor` / `Agent_args` texts | "Deals only with 1 file" is printed without a newline; "failed to parse delimeter" / "delimeter has multiple characters"; "Disable the use of time is story heuritics" |
| UB-79 | Low | `Kastor_mpi.on_message` `CONFIG` | A level missing from a `CONFIG` message falls back to the command-line value, not to the current configuration (`{"strong":true}` after `{"none":true}` drops `none`) |
| UB-80 | Low (latent) | `Ckappa_sig.add_agent` | Adding an agent at a `SKIP` position recurses with a negative index until `Stack_overflow`; below it, a `SKIP` keeps its old tail |
| UB-81 | Low (latent) | `Ckappa_sig.has_counter` | After a port, it looks for a *site* of that name in the rest of the interface instead of a counter |
| UB-82 | Low (latent) | `Print_ckappa.print_counter` | A negative counter delta is closed with the `CVAR` closing symbol (both are empty in the V3/V4 tables) |
| UB-83 | Low | `Prepreprocess.translate_compil` | The prefix of an edit-notation rule is its number of mixture lines (`List.length e.mix`), not of agents |
| UB-90 | Low (latent) | `Print_handler.gexf_of_contact_map` | The agent-to-site edges name the agent by its number (`0`, `0:x`), the nodes by its name (`A`, `A:x`) |
| UB-100 | Low (latent) | `Preprocess.translate_view` | The dead (undeclared) states of a view are computed and discarded |
| UB-101 | Low (latent) | `Preprocess.set_released_sites` | An lhs-only site resets the released-site set to its initial value |
| UB-102 | Low | `Print_cckappa.print_removed_counters` | A removed counter's missing upper bound is printed with the minus-infinity symbol |
| UB-103 | Low (latent) | `Quark.clean_bound_modif` | A side-effect label `l` is mapped to agent `1 - l` instead of `-1 - l` |
| UB-104 | Low | `Quark.scan_rule` | The lhs bound-site tests and dead agents/sites/states are computed but not stored in the record (`dead_agent` stays empty) |
| UB-105 | Low | `Quark.scan_var` | Only a variable that is a bare `|mixture|` is scanned, and only positively |
| UB-106 | Low (latent) | `Algebraic_construction.filter_influence` | `get_var` returns the initial error log, dropping errors logged for earlier pairs |
| UB-107 | Low | `Algebraic_construction.check` | The local exception `False` escapes on unknown agents and stops KaSa |
| UB-108 | Low | `Algebraic_construction.check_interface` | For two dead agents the result of `deal_with` is ignored |
| UB-109 | Low | `Local_influence_map.visit` | Backward negative influences are explored with the forward distance |
| UB-110 | Low (latent) | `Ode_fragmentation` / `Stochastic_classes` | The flow traces drop the error log of their prints |

---

## UB-1: `ValMap` weight drift in double rotations (High)

- **OCaml:** `core/dataStructures/valMap.ml`, `bal`, lines 53–59 (left-right
  case) and 75–81 (right-left case).
- **Used by:** `core/simulation/generic_rule_interpreter.ml:344`.
  `ValMap.random` picks the connected component when sampling a rectangular
  instance of a rule with two connected components
  (`nb_rectangular_instances_by_cc`).
- **Symptom:** after some insertions, per-node accumulated weights are wrong.
  Minimal repro: insert, in this order,
  `8:10 40:10 46:100 22:100 13:1 9:1 30:100 50:10 26:100 37:10 16:1 42:10`.
  Key 22 ends with weight 0 and key 40 with 110. Key 22 can then never be
  drawn, and key 40 is drawn too often. The total stays right until a key
  with a drifted weight is removed.
- **Observed in simulation (Phase 4b):** `simulation/mixture_and_intervention`.
  After event 288 the unary activity of rule 0 is 723 × rate, but the exact
  count of rectangular instances is 724. The drifted total is what
  `unary_rule_update` stores. The Rust port reproduces it (identical
  trace); `--check-invariants` accepts this value explicitly.
- **Cause:** in a double rotation the demoted node gets
  `acc_l - acc_lrr` (resp. `acc_r - acc_rll`). That value still contains
  the weight of the promoted node `lrv` (resp. `rlv`), which is counted
  again in the new root.
- **Fix:** the demoted node's accumulator must be
  `accval ll + weight lv + accval lrl` (resp. the mirror). The simplest
  correct form recomputes each node's accumulator from its children and
  its own weight.
- **Impact still to measure:** we have not measured how often real models
  hit this or how much it biases trajectories. Measure it in Phase 4
  (lockstep) by comparing the fixed and unfixed sampling distributions on
  the integration models.
- **Rust:** `rust/crates/kappa-ds/src/val_map.rs` (`bal`, around lines
  118–150). Pinned by `val_map::tests::ocaml_double_rotation_weight_drift_is_reproduced`
  and by the `ValMap` differential test in `kappa-ds/tests/oracle_collections.rs`.

## UB-2: `Tools.pow64` computes the wrong power (Medium)

- **OCaml:** `core/dataStructures/tools.ml:85`, used by `Nbr.pow` for
  `I64` operands (`core/dataStructures/nbr.ml:120`).
- **Symptom:** `Nbr.pow (I64 3) (I64 2) = I64 3` (should be 9). `I64`
  values come from JSON input and `-var` overrides, so algebraic
  expressions with `^` on such values evaluate wrongly.
- **Cause:** the function scans the exponent bits from the low end but
  squares the accumulator, which is square-and-multiply for bits scanned
  from the high end. For n = 2: bit 0 is 0, so accu = 1·1 = 1; bit 1 is 1,
  so accu = x·1·1 = 3.
- **Fix:** standard low-to-high exponentiation: keep `base`, square
  `base` each step, and multiply `accu` by `base` when the bit is set.
  Keep OCaml's `Int64` wrap-around semantics.
- **Rust:** `rust/crates/kappa-ds/src/nbr.rs:135` (`tools_pow64`). Pinned by
  `nbr::tests::pow64_quirk` and the `Nbr` differential test in
  `kappa-ds/tests/oracle_nbr.rs`.

## UB-3: KaSim hangs on `/* "" */` in syntax 4 (Medium)

- **OCaml:** `core/grammar/klexer4.mll:158–173`, rule `inline_comment`.
- **Repro:** a model file containing `/* "" */` (an empty string inside a
  block comment). `KaSim model.ka` never terminates; under `timeout` it
  exits with 124. Checked on the KaSim binary and the oracle.
- **Cause:** the string rules need at least one character
  (`'"' [^'\n' '"']+ '"'`), so `""` does not match them. The first rule
  `([^'\n' '*' '"' '/'] *)` then matches the *empty* string at `"`, and the
  action calls `inline_comment` again at the same position, looping forever.
- **Fix:** change the first rule's `*` to `+`. Also accept empty strings in
  comments (`[^'\n' '"']*`), so `""` is consumed as a string.
- **Rust:** `rust/crates/kappa-grammar/src/lexer4.rs` (around line 370)
  returns `LexError::Diverges` where OCaml would loop. The lexer and parse
  fuzz tests check every `Diverges` against OCaml with a timeout.

## UB-4: integer literal ≥ 2^62 crashes syntax 4 (Low)

- **OCaml:** `core/grammar/klexer4.mll:68`: `INT (int_of_string n)`.
- **Repro:** `%var: x 99999999999999999999` in syntax 4: KaSim dies with
  the uncaught exception `Failure("int_of_string")` and no location.
  Syntax 3 reports `99999999999999999999 is a incorrect integer` with a
  location (`kappaLexer.mll:117`).
- **Fix:** catch `Failure` as the syntax-3 lexer does and raise
  `Syntax_Error` with the lexeme's location. Alternatively, fall back to a
  float, but then decide whether that should be an error.
- **Rust:** `rust/crates/kappa-grammar/src/lexer4.rs:217` maps the
  overflow to `LexError::Failure`, which the driver reports as an
  "escaped" exception, as OCaml does.

## UB-5: unterminated `/*` crashes syntax 3 (Low)

- **OCaml:** `core/grammar/kappaLexer.mll`, rule `inline_comment` has no
  `eof` case.
- **Repro:** a syntax-3 file ending inside `/* never closed`: uncaught
  `Failure("lexing: empty token")` (checked with the oracle).
- **Fix:** add an `eof` case that raises `Syntax_Error "Unterminated
  comment"` at the comment's start.
- **Rust:** `rust/crates/kappa-grammar/src/lexer3.rs` (`inline_comment`)
  returns `LexError::Failure("lexing: empty token")`.

## UB-6: unterminated `/*` swallows the rest of a syntax-4 file (Low)

- **OCaml:** `core/grammar/klexer4.mll:166`: `| eof { String.concat ... }`.
- **Repro:** `%init: 10 A()` followed by `/* never closed` and more
  instructions: KaSim parses successfully, and everything after `/*` is
  silently ignored (checked with the oracle).
- **Fix:** raise `Syntax_Error "Unterminated comment"` (located at the
  `/*`), or at least warn. This changes which files are accepted.
- **Rust:** `rust/crates/kappa-grammar/src/lexer4.rs` (`inline_comment`,
  eof case).

## UB-7: stale error location in `site_internal` recovery (Low)

- **OCaml:** `core/grammar/kparser4.mly:127`:
  `| error { raise (Syntax_Error ("invalid internal state or missing '}'", rhs_pos 3)) }`
  in a rule with only one symbol.
- **Symptom:** `rhs_pos 3` reads two slots *above* the parser stack top in
  the global `Parsing.env`. The reported location is whatever was left there
  by deeper stack use earlier in the same parse, by a previous parse in the
  same process, or `dummy_pos` if nothing was, so the error points at an
  unrelated place. With an API that parses
  several models in one process, the location also depends on history.
- **Fix:** use `rhs_pos 1` (the `error` token) or `symbol_start_pos`.
- **Rust:** `rust/crates/kappa-grammar/src/parser4.rs` (arm
  `"site_internal: error"`). The engine keeps a persistent env per
  `parse_files` call, as a fresh KaSim process does, and sets
  `Env::stale_read`. `tests/oracle_parse.rs` compares those cases
  against a freshly spawned oracle (140 of the 2000 fuzz cases).

## UB-8: `SetMap.Map.union` uses the wrong key (Low, latent)

- **OCaml:** `core/dataStructures/setMap.ml:1586–1606`.
- **Symptom:** when `height map1 < height map2`, the `else` branch rebuilds
  with `value1` (map1's root key) where it should use `value2`. The key of
  map2's root is lost and map1's root key is duplicated or misplaced.
- **Impact:** none known; KaSim (Tier A) does not call `Map.union`. Check
  before porting Tier B–E tools (KaSa etc.), which may use it.
- **Fix:** use `value2` in the `else` branch (and `d1`/`data2` as already
  written).
- **Rust:** `rust/crates/kappa-ds/src/map.rs:311`. Pinned by
  `kappa-ds/tests/oracle_map.rs::union_quirk_matches_ocaml`.

## UB-9: `ValMap.create` height uses `min` (Low, performance)

- **OCaml:** `core/dataStructures/valMap.ml:33–36`:
  `Node (l, key, r, succ (min hl hr), acc)`.
- **Symptom:** heights are underestimated, so `bal` rarely rebalances and
  trees can degenerate. Operations can then cost O(n) instead of O(log n).
  The results are still correct (apart from UB-1).
- **Fix:** `max`. This changes tree shapes and therefore `ValMap.random`
  draws, so it is bit-exactness-breaking like UB-1; fix both together.
- **Rust:** `rust/crates/kappa-ds/src/val_map.rs` (`create`).

## UB-10: AST JSON loses `Absent` agent locations (Low)

- **OCaml:** `core/grammar/ast.ml`, the JSON of `parametric_agent`:
  `Absent loc` is written as `null` and read back as `Absent Loc.dummy`.
- **Symptom:** after a JSON round trip (e.g. through the API or a saved
  compiled model), errors about `.` agents lose their location. 121 corpus
  files contain such agents.
- **Fix:** serialize the location (this changes the JSON format; keep the
  reader accepting `null`).
- **Rust:** `rust/crates/kappa-grammar/src/ast.rs`
  (`parametric_agent_to_json` / `_of_json`).

## UB-11: stack overflow on counters of an undeclared agent (Medium)

- **Found:** Phase 3 baseline. KaSim's own snapshot outputs
  (`tests/integration/compiler/counters_*/output/counter_perturbation.ka`)
  trigger it when given back to KaSim.
- **Repro** (no `%agent` line, so the signature is inferred):
  ```
  %init: 1 A(c{=4})
  %init: 1 A(c{=0})
  ```
  `KaSim -l 1 t.ka -syntax 4` prints `Stack overflow` after "+ Sanity
  checks" and exits with 3. A single `%init` works.
- **Cause:** `Counters_compiler.has_counters` is computed on the *declared*
  signatures only. With an inferred signature it is false, so the
  "implicit signature is incompatible with counters" check never fires.
  `Ast.infer_agent_signatures` then takes the first `CEQ` value it sees (4)
  as the counter's minimum. The second `%init` (`c{=0}`) gives
  `corrected_j = 0 - 4 = -4`, and `add_incr` is called with a negative
  length. It counts down from -3 and never meets its stop condition, so it
  recurses until the stack is exhausted. `link_incr` with a negative count
  fails the same way (for example, a `CEQ` test below the minimum together
  with a positive delta). With values 1 and 0 the length is exactly 0,
  which leaves a dangling link instead (UB-12). Very long but finite
  chains (huge counter values) also overflow OCaml's stack; where that
  happens depends on the stack size.
- **Fix:** run `has_counters` on the inferred signatures too (or on the
  rules/inits), so the inference case reports "implicit signature is
  incompatible with counters". Also reject `CEQ` values outside
  `[min, max]`.
- **Rust (`kappa_grammar::counters_compiler`):** `add_incr` and `link_incr`
  are loops. A negative length, or a chain longer than `MAX_CHAIN`
  (100 000 agents), returns `counters_compiler::stack_overflow()`, which is
  `KappaError::Exn("Stack overflow")`: the same text as OCaml's
  `Printexc.to_string Stack_overflow`. The error is deterministic. For
  finite chains between OCaml's actual stack limit and `MAX_CHAIN` the two
  can disagree; the oracle tests (corpus and fuzz) have not hit that range.

## UB-12: internal error on counters of an undeclared agent (Medium)

- **Repro:**
  ```
  %init: 1 A(c{=1})
  %init: 1 A(c{=0})
  ```
  KaSim exits with 3 and prints `Internal Error (please report): Bug: Link 2
  is problematic! LKappa is either broken or unused! Please report.`
- **Cause:** not yet analysed. Probably the same root cause as UB-11:
  counter values are encoded as chains of linked agents, and the inferred
  signature has no bounds.
- **Fix:** same as UB-11.
- **Rust:** to be decided while porting `Counters_compiler`.

## UB-13: `Contact_map.of_yojson` does not invert `to_yojson` (Low, latent)

- **OCaml:** `core/term/contact_map.ml`, `to_yojson` builds the agent list
  and each site list with `Array.fold_left` + prepend, so both come out
  reversed (and sets in descending order); `of_yojson` reads them in the
  given order.
- **Symptom:** a contact map read back from JSON has agents and sites in
  reverse order. Unused by KaSim itself (only `Model.of_yojson`/the JS
  clients read it).
- **Rust:** `kappa_terms::contact_map::{to_yojson, of_yojson}` reproduce it;
  `of_yojson_fixed` is the true inverse (used by the `ast_compiled` reader).
  Pinned by `contact_map::tests::json_reverses` and `oracle_compiled_json`.
- **Fix:** build the lists with `fold_right` (changes the JSON order) or
  reverse in `of_yojson`.

## UB-14: `LKappa.rule_of_json` drops `~filenames` for the unary-rate radius (Low)

- **OCaml:** `core/term/lKappa.ml`, `rule_of_json`: the second component of
  `unary_rate` is read with `Loc.annoted_of_yojson (lalg_expr_of_json
  filenames)`, without `~filenames`, so a location with a file index does
  `[||].(i)`: `Invalid_argument "index out of bounds"` escapes (only
  `Not_found` is caught).
- **Symptom:** `Model.of_yojson` fails on any model with a rule
  `@ k {k_un : radius}`. 8 rules of the corpus (syntax 4) hit it.
- **Rust:** `kappa_terms::lkappa::rule_of_json` reproduces it;
  `rule_of_json_fixed` passes the file table. Pinned by
  `lkappa::tests::rule_json_roundtrip` and counted in `oracle_compiled_json`.
- **Fix:** add `~filenames`.

## UB-15: shared port arrays in `find_implicit_infos` (Medium)

- **OCaml:** `core/term/pattern_compiler.ml`, `find_implicit_infos`
  (`aux_one`). `LNK_TYPE` (and the `LNK_FREE`/`LNK_ANY` simplifications) are
  rewritten *in place* in the agent's `ra_ports`, while `LNK_SOME` forks one
  branch per contact-map partner with `Array.copy` of the **current** agent
  only. The arrays of the agents after it are shared by all branches, so
  the second branch finds the first branch's `LNK_VALUE` where its
  `LNK_TYPE` was: no implicit partner is recorded for it, and the link is
  left dangling.
- **Symptom:** with a contact map where `A.x` binds `C.s` and `D.z`,
  `'bug' A(x[_]), B(y[s.C]) -> A(x[_]), B(y[.]) @ 1` makes KaSim stop with
  "Internal Error (please report): Bug: Link 2 is problematic! LKappa is
  either broken or unused!"; the same rule written
  `B(y[s.C]), A(x[_]) -> ...` compiles and runs.
- **Rust:** `kappa_terms::pattern_compiler::find_implicit_infos` keeps the
  port arrays in `Rc<RefCell<..>>` during that phase to reproduce it.
  Exercised by the `oracle_pattern` fuzz test (random `LNK_SOME`/`LNK_TYPE`
  rules compared with OCaml).
- **Fix:** copy the arrays of the remaining agents when forking (or rewrite
  into a copy instead of in place).

---

## UB-16: `$SPECIES_OF` file name pieces reversed (Low)

- **OCaml:** `core/grammar/lKappa_compiler.ml`, `translate_clte_into_cgte`,
  line 2552: `SPECIES_OF (b, List.rev_map map_print l, ...)`. The
  neighbouring cases (`DIN`, `DINOFF`, ...) use
  `List.rev_map map_print (List.rev l)`, which keeps the order. This one
  has no inner `List.rev`.
- **Symptom:** `translate_clte_into_cgte` runs on every model. In
  `$SPECIES_OF "a_" [T] ".ka" ...` the print list becomes
  `".ka" [T] "a_"`, so the snapshot goes to a file named like `.ka3.0a_`.
  A single-piece name is unaffected.
- **Fix:** `List.rev_map map_print (List.rev l)` (or `List.map`).
- **Rust:** reproduced in `lkappa_compiler::translate_clte_into_cgte`
  (marked "sic, UB-16").

## UB-17: `Pattern.Env.of_yojson` does not restore `recogn_nav` (Low, latent)

- **OCaml:** `core/term/pattern.ml`, `of_yojson` (the CC reader): the
  `sorts` list is read with `List.iteri` + prepend, so `nodes_by_type` comes
  back in descending node order, and `recogn_nav` is recomputed from it with
  `raw_to_navigation`. The navigation stored in a freshly built CC was made
  from `nodes_by_type` in its original order, so the root and step order can
  differ. (`recogn_nav` is not part of the JSON.)
- **Symptom:** over the corpus (both syntaxes), 650 of 15441 CCs (in 141 of
  406 models) get a different `recogn_nav` after `Env.of_yojson`. The CCs
  and the JSON are the same, but `Model.of_yojson` users (the JS clients)
  explore embeddings in a different order from KaSim on the same model.
- **Rust:** `kappa_terms::pattern::cc_of_yojson` reproduces it. The
  `oracle_pattern` corpus test checks that the Rust read-back matches the
  OCaml read-back (`cc_readback` oracle command) and counts the differences
  from the original.
- **Fix:** store `recogn_nav` (or the per-type node order) in the JSON.
  Whether rebuilding `nodes_by_type` in ascending order would be enough has
  not been checked.

## UB-18: `SetMap.Set.disjoint_union` ignores the `mem` flag of `split` (Medium, latent)

- **OCaml:** `core/dataStructures/setMap.ml`, `disjoint_union`: in the
  recursive case it calls `split v1 s2` and drops the returned `bool`. When
  `v1` is also in `s2`, the two halves are merged with `v1` once and the
  result is `Some _`, although the sets are not disjoint. It returns `None`
  only when the duplicate is found deeper down, so the outcome depends on
  the tree shapes.
- **Symptom:** `Matching.add_cc` (used by `Matching.reconstruct`) checks that
  the images of the CCs of a rule are pairwise disjoint with
  `disjoint_union`. With an unlucky shape, two CCs mapped onto the same
  agent are accepted, which gives a non-injective matching. In the
  `intset2` oracle test, 331 of the random `disjoint_union` calls on
  intersecting sets returned `Some` (in OCaml and in Rust).
- **Rust:** `kappa_ds::set::Set::disjoint_union` reproduces it. This is
  checked by `kappa-sim/tests/oracle_counter_sets.rs` (`intset_ops_match_ocaml`),
  which asserts that the case occurs.
- **Fix:** return `None` when `split` reports the element as present.

## UB-19: `Snapshot.counter_value` loops on cyclic counter chains (Low)

- **OCaml:** `core/siteGraphs/snapshot.ml`, `counter_value` follows links
  depth-first and never marks visited nodes. A cycle of agents through
  counter sites (which the rules of a well-formed model never create, but a
  raw `Edges` graph allows) makes `cc_to_user_cc` (and so `Edges.species`
  and the user snapshot export) raise `Stack_overflow`.
- **Rust:** `kappa_sitegraph::snapshot` iterates with an explicit stack and
  raises `Exn("Stack overflow")` past a depth of 100 000. OCaml's limit
  depends on the system stack, so only cycles are reproduced exactly (a
  non-cyclic chain longer than 100 000 would differ). This is checked by the
  Edges fuzz (`species`/`snapshot` ops).
- **Fix:** keep a visited set.

## UB-20: tokens in boolean expressions are printed with double bars (Low)

- **OCaml:** `core/term/kappa_printer.ml`, `bool_expr` passes
  `fun f i -> Format.fprintf f "|%a|" (Model.print_token ?env) i` as the token
  printer of `Alg_expr.print_bool`, but `Alg_expr.print` already wraps
  `TOKEN_ID` in `|...|`. So `%mod: |t| > 3 do ...` is written as
  `%mod: (||t|| > 3) do ...` by `Kappa_printer.env`/`env_kappa`/
  `decompiled_env`, i.e. in `inputs.ka`. Re-reading that file fails with
  "Incorrect beginning of sentence !!!" (`||` lexes as the boolean or).
- **Rust:** `kappa_terms::kappa_printer::bool_expr` does the same; checked
  by `kappa-sim/tests/oracle_printers.rs`.
- **Fix:** pass `Model.print_token ?env` unwrapped.

## UB-21: negative-activity error names the wrong rule (Low)

- **OCaml:** `core/simulation/generic_rule_interpreter.ml`, `store_activity`
  raises `Malformed_Decl ("At t=%.2f %sctivity of rule %a has become
  negative (%f)", ...)` printing the rule with `Model.print_rule ~env f id`,
  where `id` is the activity slot (`2 * rule_id`, `+ 1` for the unary rate),
  not the rule id (the debug print just above correctly uses `id / 2`). The
  message names another rule, or `Model.print_rule` fails with
  `Invalid_argument "index out of bounds"` for the upper half of the rules.
- **Rust:** `kappa_sim::rule_interpreter::Graph::store_activity` does the
  same (the position, `Model.get_ast_rule_rate_pos`, is evaluated first, as
  OCaml evaluates the tuple right to left).
- **Fix:** print rule `id / 2`.

## UB-22: buffered warnings print the counter of the moment they are flushed (Low)

- **OCaml:** `Data.Warning (pos, printer)` stores a closure; `Outputs`
  buffers it and runs it in `flush_warning` (after the environment dump and
  at `Outputs.close`). The closures of `force_rule` ("At t=%f, %a does not
  apply (anymore)", `generic_rule_interpreter.ml`), of `$DIN` on an already
  tracked file ("At t=%f, e=%i: tracking DIN into ... was already on") and
  of the deadlock warning (`state_interpreter.ml`) read
  `Counter.current_time`/`current_event` of the *mutable* counter, so a
  warning emitted during the run reports the end-of-run time/event (e.g.
  `tests/integration/cflows/abc`: the `$DEL` at event 1999 is reported at
  the time of event 2000). Warnings that copy the value first (`let ct =
  ...` for the infinite activity variation) are not affected.
- **Rust:** these three warnings are `Data::CounterWarning`
  (`kappa_sim::data::CounterWarning`), rendered at flush time from
  `Outputs::counter_now`, which `kasim` updates after each loop iteration
  (also when it fails), after the initial state and at the end of the
  simulation. Checked by `dev/oracle/integration_compare.sh` (`cflows/abc`).
- **Fix:** format the values when the warning is emitted.

## UB-23: `$PLOTENTRY` without observables dies on `assert false` (Low)

- **OCaml:** `core/main/KaSim.ml` opens no plot (`plotPack = None`) when
  the model has no observable (the plot header would hold only `[T]`).
  `Outputs.plot_now` (`core/cli/outputs.ml:156`) is then reached with
  `plotDescr = None` by a `$PLOTENTRY` effect and runs `assert false`;
  KaSim prints `File "core/cli/outputs.ml", line 156, characters 12-18:
  Assertion failed` and exits 3. The exception escapes from `Outputs.go`
  at once: the rest of the effect list, the loop iteration (and its
  lockstep line) are not done. Found by the random-model fuzzer
  (FUZZ.md): `%mod: alarm 5 do ($PLOTENTRY)` alone, or
  `%agent: A()  %init: 10 A()  A() -> A() @ 1  %mod: [E] = 3 do $PLOTENTRY;`.
- **Rust:** `kasim::outputs::Outputs::plot_now` returns the same
  exception text (`FileError::Exn`), and output errors are raised at the
  call site in the simulator (`kappa_sim::data::emit`, set by
  `Outputs::fail`) as OCaml raises them. Pinned by
  `rust/crates/kasim/tests/fuzz_regressions.rs` (cases 01–03).
- **Fix:** ignore `$PLOTENTRY` (or warn) when there is no plot.

## UB-24: interventions that use a bond are refused as "new link type" (Low)

- **OCaml:** `Evaluator.do_interactive_directives`
  (`core/grammar/evaluator.ml`) compiles the effects against a copy of the
  contact map, then refuses them if some entry of the copy is *physically*
  different (`!=`) from the original: `Creating new link type is
  forbidden`. `LKappa_compiler.add_link_contact_map` stores a fresh tuple
  each time it is called, even for a link type the map already has, so
  every intervention whose mixture holds a bond (`$ADD 2 A(x[1]),B(y[1])`
  on a model where rule `A(x[.]),B(y[.]) -> A(x[1]),B(y[1])` exists) is
  refused, at KaSim's toplevel and in `KaSimAgent`
  (`SimulationIntervention`).
- **Rust:** `kappa_grammar::lkappa_compiler::contact_map_link_adds()`
  counts the calls; `kasim::evaluator::do_interactive_directives` refuses
  the effects when the count moved. Pinned by the `m_bond` session
  of `dev/oracle/interactive_compare.sh` and the `$ADD` interventions of
  `dev/oracle/agent_compare.sh`.
- **Fix:** compare the link sets structurally.

## UB-25: a plot request past the last line kills `KaSimAgent` (Medium)

- **OCaml:** `Kasim_runtime.select_observables` (`core/api/kasim_runtime.ml`)
  takes `Array.sub series offset len` with `offset` as sent; an offset
  larger than the number of plot lines (or a negative offset or number of
  points) raises `Invalid_argument "Array.sub"`, which is not caught:
  `Lwt_main.run` raises it, the agent prints `Fatal error: exception
  Invalid_argument("Array.sub")` and exits 2. `KappaSwitchman` does not
  notice and the client (kappy: `simulation_plot(PlotLimit(offset=...))`)
  waits forever.
- **Rust:** `kasim::agent::select` returns `None` on a bad range and the
  agent dies the same way.
- **Fix:** clamp the range or answer an error.

## UB-26: a bad `%def` value kills `KaSimAgent` (Low)

- **OCaml:** `Kappa_facade.parse` calls `Configuration.parse` before its
  `Lwt.catch`, so the `Malformed_Decl` of a wrong `%def` value (e.g.
  `%def: "seed" "abc"`) escapes `SimulationLoad`: `Fatal error: exception
  Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)`, exit 2, instead
  of an error answer.
- **Rust:** `Facade::parse` returns `ParseError::Fatal` and the agent dies
  the same way.
- **Fix:** move the call inside the `Lwt.catch`.

## UB-27: an alarm past the time limit makes KaSim loop forever (Medium)

- **OCaml:** `core/simulation/state_interpreter.ml`,
  `perturbate_until_first_backtrack`. When the first stopping time `ti`
  (an alarm) comes before the next event (`ti < t + dt`) and the
  perturbation does not need a backtrack (its effects are only `$PRINT`,
  `$SNAPSHOT`, `$DIN`, `$TRACK`, `$PLOTENTRY`, `$SPECIES_OF`, ...; not
  `$STOP`/`$UPDATE`/`$APPLY`/`$ADD`/`$DEL`), it calls
  `Counter.one_time_advance counter dti`, which sets the time to `ti` and
  fails when `ti` is past the time limit (`-u time -l`). The failure branch
  returns `(true, graph, state, dt - dti)` *without removing `ti` from
  `state.stopping_times`*, and the function recurses: now `dti = ti - t =
  0`, `one_time_advance 0.` fails again and `dt` stays the same, so the
  recursion never ends (no output, no further lockstep line; tail calls,
  so no stack overflow). Minimal case: `%agent: E()  %init: 49 E()
  E() -> E() @ 0.003  %mod: alarm 0.1 [true] do $PRINT "x";` with `-u time
  -l 0.05` (first event at t ≈ 7, alarm at 0.1, limit 0.05). Found by the
  random-model fuzzer (FUZZ.md): an OCaml KaSim of an interrupted fuzz run
  was still spinning 30 hours later.
- **Rust:** `kappa_sim::state_interpreter::perturbate_until_first_backtrack`
  is the same loop and spins the same way. Pinned by
  `rust/crates/kasim/tests/fuzz_regressions.rs` case 07 (both KaSims must
  still be running after 3 s); the fuzzer records such runs as skips
  ("OCaml and Rust hang") after checking that Rust hangs too.
- **Fix:** in the failure branch, stop (return) instead of recursing.

## UB-28: `$ADD` of an infinite quantity never ends (Low)

- **OCaml:** `core/simulation/state_interpreter.ml` applies `$ADD n`
  (`ITER_RULE`) with `Nbr.maybe_iteri`, which recurses while `n` is
  strictly positive with `pred n`; for `n = F infinity` (e.g.
  `$ADD (19 / 0.0) C()`) `pred n` is still infinite and
  a creation always succeeds, so KaSim adds agents until it runs out of
  memory (`Out of memory`, exit 3, after minutes and many GB). (`$DEL inf`
  terminates: `force_rule` returns `None` once nothing matches.) Found by
  the random-model fuzzer.
- **Rust:** the `IterRule` arm of `kappa_sim::state_interpreter` is the
  same `maybe_iteri` loop (the Rust process grows
  about twice as fast). The fuzzer kills both after its timeout and
  records an "OCaml and Rust hang" skip; it also caps each KaSim's address
  space (`KAFUZZ_MEM_GB`, 16 GB) and skips runs where OCaml reports
  `Out of memory`.
- **Fix:** reject non-finite quantities in `$ADD`.

## UB-29: a fresh output file name is searched forever when `open` fails for another reason (Low)

- **OCaml:** `core/cli/kappa_files.ml`, `aux_open_out_fresh base v ext`
  tries `base~v.ext` with `Open_excl` and, on *any* `Sys_error`, tries
  `v + 1`. It is meant to skip existing files, but when the open fails for
  another reason (no file descriptor left, `EACCES`, `ENOSPC`, ...) it never
  succeeds and KaSim spins forever (until `v` wraps around 2^62). Found by
  the random-model fuzzer: `%mod: [true] do $PRINT "x" > "p_".[E].".txt";
  $SNAPSHOT "f.ka"; repeat [true]` keeps one descriptor open per event
  (`$PRINT` files stay open until the end), and once the process limit is
  reached (after 16 376 events on the batch nodes) the next `$SNAPSHOT`
  hangs.
- **Rust:** `kasim::kappa_files::KappaFiles::open_out_fresh` retries the
  same way (63-bit wrapping counter). It used to give up after 10^6 names
  with a `Sys_error` (exit 3), an undocumented deviation from Phase 5.
  For the limit to be hit at the same event, the Rust `KaSim` also holds
  the descriptor that OCaml's `Lwt_unix` opens at start-up (an eventfd,
  `kasim/src/main.rs`).
  Pinned by `rust/crates/kasim/tests/fuzz_regressions.rs` case 08 (run
  under `prlimit --nofile=32`; both KaSims must still be running after 3 s).
- **Fix:** retry only when the file exists; re-raise the other errors.

## UB-30: a valid rule dies on `assert false` in `Edges.remove_internal` (Low)

- **OCaml:** found by the random-model fuzzer (case322474), minimised to
  ```
  B(r[#], x[.]), ., . -> B(r[#], x[.]), E(s1{s2}[101], y[.]), E(r{=1}, p{=-1}, y[101]) @ 9.83
  %init: 18 B(r[.], x[.])
  %agent: B(r, x)
  %agent: E(s1{s2}, r{=1 / +=4}, p{=-2 / +=0}, y)
  'r2' E(s1{#}[.], r{>=1}), B(r[.], x[.]), E(s1{#}[.], y[#]) -> E(s1{s2}[.], r{+=0}), B(r[.], x[.]), E(s1{s2}[.], y[#]) @ [int] (17)
  ```
  (`-seed 986970900 -u event -l 5 -syntax 4`): the first application of
  `r2` exits 3 with `File "core/siteGraphs/edges.ml", line 417, characters
  14-20: Assertion failed` — `remove_internal` finds no internal state on
  a site the rule rewrites (`s1{#/s2}`). The second created `E` leaves `s1`
  unspecified (`inputs.ka` prints it as `s1{s2}`); without the rewrite of
  `s1` on the second `r2` agent the model runs. Smaller variants (one
  counter, no `B`, a two-state site, ...) do not fail; the exact cause was
  not isolated.
- **Rust:** fails at the same event with the same text. (Rust used to
  print a made-up `Assert_failure(edges.ml:375)` here and at other
  `assert` sites: all of them now give OCaml's `File ..., line L,
  characters C-C+6` text.) Pinned by `fuzz_regressions.rs` case 11.

## UB-31: `Pattern.raw_find_ty` (via `Model.of_yojson`) (Low)

- **Symptom:** A garbled environment in a trace makes KaStor die on `assert (i >= 0)` (core/term/pattern.ml line 104) instead of a JSON error.
- **OCaml:** `Model.of_yojson` -> `Pattern.Env.of_yojson` rebuilds `nodes_by_type` with `raw_find_ty`, which asserts `i >= 0`; a negative agent type in a garbled trace raises `Assert_failure` (KaStor: `Fatal error: exception Assert_failure(...)`, exit 2).
- **Rust:** Rust reproduces the same `Assert_failure` text. Pinned by `rust/crates/kappa-trace/tests/oracle_trace.rs (`malformed_traces`)` (Phase 7 differential test).
- **Fix:** Report a JSON type error.

## UB-32: `Model.of_yojson` (Low)

- **Symptom:** Bad model JSON escapes as `Failure "tl"` (empty `filenames`), `Malformed_Decl` (duplicate `algs`/`tokens` names) or `Invalid_argument "index out of bounds"` (ids out of range, in the printers) instead of `Type_error`.
- **OCaml:** core/term/model.ml line 391ff: only some malformed inputs become `Yojson.Basic.Util.Type_error`, which KaStor prints as `Json error: ...`; the others crash KaStor with `Fatal error: exception ...` (exit 2).
- **Rust:** Same exceptions and texts. Pinned by `rust/crates/kappa-trace/tests/oracle_trace.rs (`models_roundtrip`, `malformed_traces`)` (Phase 7 differential test).
- **Fix:** Map every decoding failure to `Type_error`; validate ids.

## UB-33: `Trace.fold_trace` (Low)

- **Symptom:** A valid trace whose top-level fields are in another order is rejected ("trace lacks the field ... (at the right place)").
- **OCaml:** core/simulation/trace.ml `fold_trace`/`read_trace_headers` read `uuid`, `dict`, `model`, `trace` positionally.
- **Rust:** Same positional checks and messages. Pinned by `rust/crates/kappa-trace/tests/oracle_trace.rs` (Phase 7 differential test).
- **Fix:** Accept any field order.

## UB-34: `StoryProfiling.close_event` (Low)

- **Symptom:** The "Interrupted" cell of an interrupted task is printed on the main logger, not on the profiler.
- **OCaml:** core/profiling/storyProfiling.ml, `close_event`, interrupted-task branch (~lines 400-410) uses `Remanent_parameters.get_logger` where the other cells use `get_profiler`.
- **Rust:** Same logger. Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (Phase 7 differential test).
- **Fix:** Use the profiler.

## UB-35: `Circular_buffers.clean` (Low (latent))

- **Symptom:** After `clean`, iterating the buffer yields default values.
- **OCaml:** core/dataStructures/circular_buffers.ml `clean` resets the slots but not `start`/`final`.
- **Rust:** Same. Pinned by `rust/crates/kappa-logging/tests/oracle_loggers.rs` (Phase 7 differential test).
- **Fix:** Reset `start`/`final`.

## UB-36: `StoryProfiling.int_of_json` (Low)

- **Symptom:** Error message says "Not a correct float" for an int field.
- **OCaml:** core/profiling/storyProfiling.ml `int_of_json`.
- **Rust:** Same text. Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (Phase 7 differential test).
- **Fix:** Fix the message.

## UB-37: `Exception_without_parameter.exn_to_json` (Low (latent))

- **Symptom:** The `Unix.Unix_error` branch is unreachable (the `UnixLabels.Unix_error` branch, the same exception, matches first), so it is always encoded as `UnixLabels.Unix_error`.
- **OCaml:** core/parameters/exception_without_parameter.ml `exn_to_json`.
- **Rust:** Same encoding. Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (Phase 7 differential test).
- **Fix:** Drop the dead branch / pick one key.

## UB-38: `Exception_without_parameter.stringlist_of_exception` (Low)

- **Symptom:** `Scanf.Scan_failure` is printed as `Scanf.Scan.failure(`.
- **OCaml:** core/parameters/exception_without_parameter.ml `stringlist_of_exception` (typo).
- **Rust:** Same text. Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (Phase 7 differential test).
- **Fix:** Fix the typo.

## UB-39: `Graph_json.linestyle_of_json` (Low)

- **Symptom:** Error message says "Not a correct headkind" for a line style.
- **OCaml:** core/classical_graphs/graph_json.ml `linestyle_of_json`.
- **Rust:** Same text. Pinned by `rust/crates/kappa-logging/tests/oracle_graph.rs` (Phase 7 differential test).
- **Fix:** Fix the message.

## UB-40: `Graph_loggers.print_edge` (DOT) (Low)

- **Symptom:** An edge with both a label and a line style prints `label="x"style="dotted"` (no separator); dot may reject it.
- **OCaml:** core/classical_graphs/graph_loggers.ml `print_edge`, DOT branch.
- **Rust:** Same bytes. Pinned by `rust/crates/kappa-logging/tests/oracle_graph.rs` (Phase 7 differential test).
- **Fix:** Print `, ` between attributes.

## UB-41: `Int_storage.Int_storage_imperatif.expand_and_copy` (Low (latent))

- **Symptom:** Growing copies only `dimension` slots (slot `dimension` is lost); shrinking leaves the array one slot short and a later access raises `Invalid_argument "index out of bounds"`.
- **OCaml:** core/KaSa_rep/more_datastructures/int_storage.ml ~lines 114-122.
- **Rust:** Same: the shrunk array keeps `size` but has `size` slots, and every later access to slot `size` (get/set/free/unsafe_get of that key, key_list, iter, fold, for_all, fold_with_interruption, fold2, print, free_all) raises `Invalid_argument "index out of bounds"` (`Err`) after the callbacks of the earlier slots; a negative size raises `Invalid_argument "Array.sub"` at the call. All `Storage` operations return `Result<_, Exn>` for this. Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (Phase 7 differential test, which also covers `Array.make` raising `Invalid_argument "Array.make"` / `Out_of_memory` for huge sizes).
- **Fix:** Copy `min old new + 1` slots.

## UB-42: `Int_storage.Int_storage_imperatif.fold2`/`fold2_common` (Low (latent))

- **Symptom:** Only indices up to the smaller of the two sizes are visited.
- **OCaml:** core/KaSa_rep/more_datastructures/int_storage.ml.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (Phase 7 differential test).
- **Fix:** Visit both ranges.

## UB-43: `Int_storage.Quick_key_list.free` (Low (latent))

- **Symptom:** Freeing leaves the key in `keys`: later folds log spurious errors and setting it again duplicates the key.
- **OCaml:** core/KaSa_rep/more_datastructures/int_storage.ml `Quick_key_list.free`.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (Phase 7 differential test).
- **Fix:** Remove the key.

## UB-44: `Int_storage.Quick_key_list.fold_with_interruption` (Low (latent))

- **Symptom:** Each step uses the initial `error`: errors logged by earlier steps are dropped.
- **OCaml:** core/KaSa_rep/more_datastructures/int_storage.ml ~lines 722-733.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (Phase 7 differential test).
- **Fix:** Thread the error.

## UB-45: `Int_storage.Quick_key_list` iteration (Low (latent))

- **Symptom:** `for_all`/`fold_with_interruption` visit newest first, `iter`/`fold` oldest first.
- **OCaml:** core/KaSa_rep/more_datastructures/int_storage.ml.
- **Rust:** Same orders. Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (Phase 7 differential test).
- **Fix:** Use one order.

## UB-46: `SetMap.Map.remove_with_logs` (Low (latent))

- **Symptom:** Removing a missing key raises `Failure "Try to remove an association that is not defined in Map.remove"` (the `failwith` meant as a logged error is evaluated eagerly).
- **OCaml:** core/dataStructures/setMap.ml ~lines 994-1003 (used by `Map_wrapper.Map.remove`).
- **Rust:** Same exception (`Result`). Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (Phase 7 differential test).
- **Fix:** Log instead of raising.

## UB-47: `SetMap.Set.diff_with_logs` (Low (latent))

- **Symptom:** Computes `minus`, not the symmetric difference its name suggests.
- **OCaml:** core/dataStructures/setMap.ml `diff_with_logs`.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (Phase 7 differential test).
- **Fix:** Decide the intended semantics.

## UB-48: `SetMap.Map.map2_with_logs` (Low (latent))

- **Symptom:** The `h` branch uses `errors` instead of `error`, dropping the errors of the right subtree.
- **OCaml:** core/dataStructures/setMap.ml `map2_with_logs`.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (Phase 7 differential test).
- **Fix:** Thread `error`.

## UB-49: `Map_wrapper.Proj2.proj2`/`proj2_monadic` (Low (latent))

- **Symptom:** Two keys projecting to the same pair log "Attempt to add an association over a former one" (`MC.add` instead of an overwrite/merge).
- **OCaml:** core/KaSa_rep/more_datastructures/map_wrapper.ml.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (Phase 7 differential test).
- **Fix:** Merge instead of add.

## UB-50: `Dictionary.unsafe_allocate` (Low (latent))

- **Symptom:** Does not reset `is_stabilized`, so a stabilized dictionary misses new entries in `translate`/`iter`.
- **OCaml:** core/KaSa_rep/more_datastructures/dictionary.ml.
- **Rust:** Same. Pinned by `rust/crates/kappa-toolset/tests/oracle_misc.rs` (Phase 7 differential test).
- **Fix:** Reset the flag.

## UB-51: `Misc_sa.inter_list` (Low (latent))

- **Symptom:** Returns the intersection in reverse order.
- **OCaml:** core/KaSa_rep/more_datastructures/misc_sa.ml.
- **Rust:** Same order. Pinned by `rust/crates/kappa-toolset/tests/oracle_misc.rs` (Phase 7 differential test).
- **Fix:** Reverse the accumulator.

## UB-52: `Working_list.pop` (Low (latent))

- **Symptom:** With empty in/out lists and a non-empty pool it would loop forever (state not reachable through the API).
- **OCaml:** core/KaSa_rep/more_datastructures/working_list.ml `pop`.
- **Rust:** Same code path. Pinned by `rust/crates/kappa-toolset/tests/oracle_misc.rs` (Phase 7 differential test).
- **Fix:** Return `None`/fail.

## UB-53: `Blackboard_generation.add_step_strong` (created agents) (Low)

- **Symptom:** After a step that creates agents while an opening fictitious event exists, `pre_fictitious_list` is reset to `[]`, losing this step's and earlier steps' mutexes (so `finalize` adds no closing events for them).
- **OCaml:** core/cflow/blackboard_generation.ml lines 2122 and 2316 (`let fictitious_list = [] in` ... `pre_fictitious_list = fictitious_list`) in the created-agents block (2111-2323). The created actions are also recorded at the opening fictitious event, whose `pre_event` is never set (possibly intended).
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-54: `Blackboard_generation.add_step_strong` (step ids) (Low)

- **Symptom:** After the created-agents block the step id is rebound to `nsid + 1`, so later `Lock_side_effect` labels of the step and the counter `add_step` returns jump.
- **OCaml:** core/cflow/blackboard_generation.ml lines 2117-2118, 2284, 2322 (used at 2397, 2918, 3046/3087).
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-55: `Blackboard_generation.add_step_strong` (substitutions) (Low)

- **Symptom:** Each substitution event restarts from the fictitious list read before the created-agents block: only the last substitution's mutexes survive.
- **OCaml:** core/cflow/blackboard_generation.ml line 2076 (read), 2460-2467 (fold start), 2631 (write).
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-56: `Blackboard_generation.add_step_strong` (side effects) (Low)

- **Symptom:** Each ambiguous side-effect `Lock_side_effect` predicate is consed twice onto the fictitious list, so `finalize` adds two closing events to its column.
- **OCaml:** core/cflow/blackboard_generation.ml lines 2406 and 2456.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-57: `Blackboard_generation.add_step_strong` (creations) (Low)

- **Symptom:** A step creating agents records no creation action when the opening fictitious event is first allocated by a substitution side effect.
- **OCaml:** core/cflow/blackboard_generation.ml lines 2870-2873 together with 2111-2113 and 2408.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-58: `Blackboard_generation.finalize` (Low)

- **Symptom:** Event levels are computed only when there are fictitious wires: with an empty `pre_fictitious_list` every event keeps level `Highest` whatever the heuristic.
- **OCaml:** core/cflow/blackboard_generation.ml line 3334 (`| [] -> ...`); the level loop (3373-3381) is in the other branch.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-59: `Blackboard.import` (Low)

- **Symptom:** `n_unresolved_events_by_level` counts events 1..n_events instead of 0..n_events-1 (event 0 never counted, the dummy slot counted).
- **OCaml:** core/cflow/blackboard.ml lines 985-1002.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-60: `Blackboard.print_blackboard` (Low (latent))

- **Symptom:** Errors logged while printing older stack levels are discarded (`let _ = List.fold_left ...`).
- **OCaml:** core/cflow/blackboard.ml lines 774-786.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs (`blackboard_vs_ocaml`, PBS 311052)`.
- **Fix:** to be decided after the rewrite.

## UB-61: `Dag.aux_outer` (story table) (Low)

- **Symptom:** A story is merged with one whose prehash is strictly longer without comparing canonical forms (empty suffix against `Outer_leave(_::_, id')`).
- **OCaml:** core/cflow/dag.ml lines ~976-978.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs (`stories_match`, PBS 311063)`.
- **Fix:** to be decided after the rewrite.

## UB-62: `Dag.aux_outer` (`To_inner`) (Low)

- **Symptom:** With `t::q` the existing outer map is dropped and replaced by a single binding, added twice.
- **OCaml:** core/cflow/dag.ml lines 1023-1032.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs (`stories_match`, PBS 311063)`.
- **Fix:** to be decided after the rewrite.

## UB-63: `Causal.depth_and_size_of_event` (Low)

- **Symptom:** Returns the depth of the last event (in key order) instead of the maximum depth; that value is the depth column of `*_Summary.dat`.
- **OCaml:** core/cflow/causal.ml lines 486-497 (the fold result keeps the last `d`).
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs (`stories_match`, PBS 311063)`.
- **Fix:** to be decided after the rewrite.

## UB-64: `Dag.graph_of_grid` (Low)

- **Symptom:** The dummy-graph branch returns without the `close_event` of the `Graph_conversion` profiling event.
- **OCaml:** core/cflow/dag.ml lines 292-293.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs (`stories_match`, PBS 311063)`.
- **Fix:** to be decided after the rewrite.

## UB-65: `Causal.fold_over_causal_past_of_obs` (Low)

- **Symptom:** Opens the `Build_configuration` profiling event twice (nested).
- **OCaml:** core/cflow/causal.ml `fold_over_causal_past_of_obs`.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs (`stories_match`, PBS 311063)`.
- **Fix:** to be decided after the rewrite.

## UB-66: `Graph_closure` statistics (Low (latent))

- **Symptom:** The statistics print is guarded by `config.max_index > 300` while every config sets `max_index = 300`: dead code.
- **OCaml:** core/cflow/graph_closure.ml.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs (`stories_match`, PBS 311063)`.
- **Fix:** to be decided after the rewrite.

## UB-67: `Pseudo_inverse.cut` (shared predicate map) (Low)

- **Symptom:** Only the columns of agents created in the trace are recycled in the handler's shared `steps_by_column`: entries of earlier stories leak into later `cut` calls.
- **OCaml:** core/cflow/pseudo_inverse.ml ~line 600 (end of `cut`).
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_cflow.rs (PBS 310263/311051/311054)`.
- **Fix:** to be decided after the rewrite.

## UB-68: `Kappa_instantiation.convert_init` (Low)

- **Symptom:** `split_init` fails with `Failure "Problematic initial event"` whenever an `Init` step contains any `Bind`/`Remove` and at least one `Create` (the test runs over the whole remaining action list).
- **OCaml:** core/cflow/kappa_instantiation.ml line 247.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_cflow.rs (PBS 310263/311051/311054)`.
- **Fix:** to be decided after the rewrite.

## UB-69: `Po_cut.cut_step` (Low (maybe intended))

- **Symptom:** `keep`/`keep2` test against the predicates seen *before* the step's own creations are removed (closure capture; the later `let seen` shadows it).
- **OCaml:** core/cflow/po_cut.ml lines 132-151.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_cflow.rs (PBS 310263/311051/311054)`.
- **Fix:** to be decided after the rewrite.

## UB-70: `Generic_branch_and_cut_solver.iter` (all-stories mode) (Low (latent))

- **Symptom:** When all stories per observable are requested, every compression writes `FAIL_<n_story>_<n_branch>.sxw` to the output directory (leftover debug `export_blackboard_to_xls`); unreachable while `Compression_main.get_all_stories = false`.
- **OCaml:** core/cflow/generic_branch_and_cut_solver.ml lines 206-216; switch at core/cflow/compression_main.ml line 39.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs (PBS 311088/311093)`.
- **Fix:** to be decided after the rewrite.

## UB-71: `Generic_branch_and_cut_solver.compress` (Low)

- **Symptom:** `Priority.n_branch := 1 + (!Priority.n_branch + 1)` increments the branch counter by 2 (`next_choice` adds 1); only the xls dump file names depend on it.
- **OCaml:** core/cflow/generic_branch_and_cut_solver.ml line 386; core/cflow/propagation_heuristics.ml line 211.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs (PBS 311088/311093)`.
- **Fix:** to be decided after the rewrite.

## UB-72: `Propagation_heuristics` error messages (Low)

- **Symptom:** "Compression mode has to been selected" (exception text says "has not been selected"); `"An empty wire has been selected" ^ string_of_int n` has no separator before the number.
- **OCaml:** core/cflow/propagation_heuristics.ml lines 228 and 308.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs (PBS 311088/311093)`.
- **Fix:** to be decided after the rewrite.

## UB-73: `Propagation_heuristics.next_choice` / solver `iter` (Low (latent))

- **Symptom:** The profiling info returned by the unresolved-event search (`next_choice`) and by `next_choice` (in `iter`) is dropped; harmless while nothing updates it there.
- **OCaml:** core/cflow/propagation_heuristics.ml line 300; core/cflow/generic_branch_and_cut_solver.ml line 226.
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs (PBS 311088/311093)`.
- **Fix:** to be decided after the rewrite.

## UB-74: `Propagation_heuristics` debug traces (Low (latent))

- **Symptom:** Unreachable debug texts are wrong: down-case 5 says "a test but no action" although there is an action; up-case 11 prints `preview_predicate_value` instead of the value used.
- **OCaml:** core/cflow/propagation_heuristics.ml (down case 5, up case 11).
- **Rust:** reproduced exactly (kappa-cflow). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs (PBS 311088/311093)`.
- **Fix:** to be decided after the rewrite.

## UB-75: `Utilities.lift_to_care_about_ambiguities` (Low)

- **Symptom:** after every stage, the ambiguity flag of the trace is set to `handle_ambiguities effect true`, which is `true` for `Neutral` stages too (intended: keep the flag the trace had). `cut` and `remove_pseudo_inverse_events` therefore mark an unambiguous trace as ambiguous, and the next `fill_siphon` (which requires the absence of ambiguity) reruns `make_unambiguous`: the "\t\t\t\t- alpha-conversion" line printed at the start of every simplification iteration after the first, and the work, are redundant.
- **OCaml:** core/cflow/utilities.ml line 278 (`set_ambiguity_level trace (handle_ambiguities effect true)`).
- **Rust:** reproduced exactly (`kappa_cflow::utilities::lift_to_care_about_ambiguities`). Pinned by every KaStor comparison (`rust/crates/kastor/tests/compare_ocaml.rs`, stdout of `traces_match`).
- **Fix:** `handle_ambiguities effect (may_initial_sites_be_ambiguous trace)`; changes KaStor's stdout (fewer alpha-conversion lines), not the stories.

## UB-76: `Utilities.transform_trace_gen` / `make_unambiguous` (Low (latent))

- **Symptom:** `if trace == trace' then trace else set_ambiguity_level trace' ...` (and `if trace' == trace` in `make_unambiguous`) compare a record built just before (`trace_of_pretrace pretrace'`) physically with the input: never equal, so the first branches are dead. Harmless: both branches give the same value.
- **OCaml:** core/cflow/utilities.ml lines 151 and 243.
- **Rust:** the live branch only (documented in `kappa_cflow::utilities`).
- **Fix:** drop the tests.

## UB-77: `KaStor -format` (Low)

- **Symptom:** `KaStor -format foo` raises `ExceptionDefn.Malformed_Decl ("Value foo should be either ...")` from inside `Arg.parse`, which only catches `Arg.Bad`/`Arg.Help`: the program dies with `Fatal error: exception Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)` (exit 2), the helpful message is lost and no usage is printed. The option's documentation says "Print stories in html format" although it selects dot/html/json.
- **OCaml:** core/agents/KaStor.ml lines 26-38.
- **Rust:** reproduced exactly (`kastor::parse`). Pinned by `cli_match` in `rust/crates/kastor/tests/compare_ocaml.rs`.
- **Fix:** raise `Arg.Bad` with the message; fix the doc string.

## UB-78: `KaStor` / `Agent_args` texts (Low)

- **Symptom:** a second file argument prints "Deals only with 1 file" on stderr without a newline before `exit 2`; `--delimiter` errors say "delimeter"; the `--time-independent` doc reads "Disable the use of time is story heuritics (for test suite)".
- **OCaml:** core/agents/KaStor.ml lines 41 and 75; core/cli/agent_args.ml lines 26 and 31.
- **Rust:** reproduced exactly (`kastor`). Pinned by `cli_match` in `rust/crates/kastor/tests/compare_ocaml.rs`.
- **Fix:** `Format.eprintf "Deals only with 1 file@."`, spelling.

## UB-79: `Kastor_mpi.on_message` `CONFIG` (Low)

- **Symptom:** the levels absent from a `["CONFIG", {...}]` message default to the `~none ~weak ~strong` given when the handler was made (the command line), not to the configuration currently in force: `{"none":true}` then `{"strong":true}` gives strong only, unless `--none` was on the command line. A non-boolean value (`{"none":1}`) raises `Type_error`, printed on stderr, and the configuration is unchanged.
- **OCaml:** core/cflow/kastor_mpi.ml lines 20-44.
- **Rust:** reproduced exactly (`kappa_cflow::kastor_mpi`). Pinned by `agent_match` in `rust/crates/kastor/tests/compare_ocaml.rs`.
- **Fix:** keep the current levels in the reference and default to them (if partial updates are intended).

## UB-80: `Ckappa_sig.add_agent` at a `SKIP` position (Low, latent)

- **Symptom:** `add_agent parameters error k name mixture` when position `k` holds a `SKIP` recurses into the tail with index `k - 1 = -1`, never meets 0 again and, at `EMPTY_MIX`, `aux2 (-n)` counts down forever: `Stack_overflow`. For a `SKIP` before position `k`, the result keeps the old tail (`SKIP mixture'`) and drops the updated one.
- **OCaml:** core/KaSa_rep/frontend/ckappa_sig.ml lines 538-581 (`add_agent`). Latent in 8a (callers: `Build_graph`, 8b/8c).
- **Rust:** reproduced (`kappa_kasa::frontend::ckappa_sig::add_agent`): raises `Exn::StackOverflow` where OCaml would overflow; the dropped tail is reproduced. Pinned by `ub80_add_agent_at_a_skip` in `rust/crates/kappa-kasa/tests/ckappa_sig_ub.rs`.
- **Fix:** `if k = 0 then COMMA (agent, mixture') else SKIP mixture''`.

## UB-81: `Ckappa_sig.has_counter` looks for a site (Low, latent)

- **Symptom:** `has_counter x (PORT_SEP (_, intf))` returns `has_site x intf`: after the first port, a counter named `x` is not found and a site named `x` is reported as a counter. `add_counter` then may skip adding the counter.
- **OCaml:** core/KaSa_rep/frontend/ckappa_sig.ml lines 641-649.
- **Rust:** reproduced (`kappa_kasa::frontend::ckappa_sig::has_counter`). Pinned by `ub81_has_counter_looks_for_a_site_after_a_port` in `rust/crates/kappa-kasa/tests/ckappa_sig_ub.rs`.
- **Fix:** `| PORT_SEP (_, intf) -> has_counter x intf`.

## UB-82: `Print_ckappa.print_counter` closing symbol (Low, latent)

- **Symptom:** a negative counter delta is printed with `close_countercvar` instead of `close_counterdelta`. Both symbols are `""` in every symbol table, so nothing visible changes.
- **OCaml:** core/KaSa_rep/frontend/print_ckappa.ml, `print_counter` (the `Some n` case).
- **Rust:** reproduced (`kappa_kasa::frontend::print_ckappa::print_counter`).
- **Fix:** `Remanent_parameters.get_close_counterdelta`.

## UB-83: `Prepreprocess` prefix of edit-notation rules (Low)

- **Symptom:** for a rule in edit notation, the ckappa rule gets `prefix = List.length e.Ast.mix`, the number of *lines* of the parsed mixture (usually 1), not the number of agents (the arrow notation gets the length of the longest compatible prefix in agents). The tails are 0 so the translated mixtures are not affected; the `prefix` field is.
- **OCaml:** core/KaSa_rep/frontend/prepreprocess.ml lines 948-952 (`translate_rule`).
- **Rust:** reproduced (`kappa_kasa::frontend::prepreprocess`). Pinned by the F1 Prepreprocess dump comparison (dev/oracle/oracle_kasa_f1.ml, `prefix=` field), 0 differences on 7 664 models.
- **Fix:** `List.length (List.flatten e.Ast.mix)` (if the prefix is meant in agents).

## UB-90: `Print_handler.gexf_of_contact_map` edge names (Low, latent)

- **Symptom:** in the gexf contact map of the handler, the edges from an agent to its binding sites use `Ckappa_sig.string_of_agent_name` of the dictionary key (the agent number: `source ="0" target="0:x"`), while the nodes are named after the agent (`<node id="A">`, `<node id="A:x">`): the edges point to nodes that do not exist. The agent/site edges of the dual relation use the names.
- **OCaml:** core/KaSa_rep/frontend/print_handler.ml lines 469-496 (`Dictionary_of_agents.fold` passes `value (a, b) key acc`; the callback names the key `agent_name`). Latent: its only caller, `Export.dump_raw_internal_contact_map`, is commented out; KaSa writes its gexf with `Preprocess.gexf_of_contact_map`.
- **Rust:** reproduced exactly (`kappa_kasa::frontend::print_handler::gexf_of_contact_map`). Pinned by the F2 handler dump comparison (dev/oracle/oracle_kasa_f2.ml).
- **Fix:** use the agent name (the first argument of the fold callback).

## UB-100: `Preprocess.translate_view` drops the dead states (Low, latent)

- **Symptom:** the states of a view that are not in the signature are added to a local `dead_state_sites` map whose result is bound to `_dead_state_sites` and discarded, so the third component of `Dead_agent` is always empty and an agent with only undefined states is a plain `Agent`. Latent in KaSa: the signature is inferred from every occurrence, so a mixture state is always declared.
- **OCaml:** core/KaSa_rep/frontend/preprocess.ml lines 495-504 and 578-587 (`translate_view`).
- **Rust:** reproduced (`kappa_kasa::frontend::preprocess::translate_view`). Pinned by the F5 stage oracle comparison (dev/oracle/oracle_kasa_frontend.ml, `c_compil` stage).
- **Fix:** thread the result of `Site_map_and_set.Map.add` back into `dead_state_sites`.

## UB-101: `Preprocess.set_released_sites` resets the set on lhs-only sites (Low, latent)

- **Symptom:** for a site present in the lhs view but not in the rhs view, the `Map.fold2` callback warns (`Exit`, line 1329) and returns the initial `set` argument, discarding the sites accumulated so far in the fold. Latent: the rhs view of a kept agent always documents the lhs sites.
- **OCaml:** core/KaSa_rep/frontend/preprocess.ml lines 1326-1329.
- **Rust:** reproduced (`kappa_kasa::frontend::preprocess`, `set_released_sites`).
- **Fix:** return the accumulator (the last argument of the callback).

## UB-102: `Print_cckappa.print_removed_counters` prints a missing upper bound as minus infinity (Low)

- **Symptom:** in the `--debugging-mode` dump of the compiled rules ("counters:" actions), the precondition of a removed counter with no upper bound is printed with the minus-infinity symbol instead of plus infinity.
- **OCaml:** core/KaSa_rep/frontend/print_cckappa.ml lines 758-760.
- **Rust:** reproduced (`kappa_kasa::frontend::print_cckappa`, `print_removed_counters`).
- **Fix:** `get_plus_infinity_symbol` for `max = None`.

## UB-103: `Quark.clean_bound_modif` maps a side-effect label to agent `1 - l` (Low, latent)

- **Symptom:** `agent_id_of_label` turns a side-effect label `l < 0` (the label `-1 - i` of agent `i`) into `1 - l` (= `i + 2`) instead of `-1 - l` (= `i`), so the common-prefix filter misclassifies the half-bond-breaking entries of the agents `prefix - 2` and `prefix - 1`. Latent: the filtered sets are only subtracted from the other set, and the "plus" set only holds direct (non-negative) labels, so the misclassified entries can never match.
- **OCaml:** core/KaSa_rep/influence_map/quark.ml lines 577-585 (`clean_bound_modif`).
- **Rust:** reproduced (`kappa_kasa::influence_map::quark::clean_bound_modif`). Pinned by the 8b influence oracle (`quarks` and `low` stages).
- **Fix:** `-1 - l`.

## UB-104: `Quark.scan_rule` drops the lhs bound-site tests and the dead agents/sites/states tested by rules (Low)

- **Symptom:** the lhs fold computes `site_bound_test`, `dead_agents`, `dead_sites` and `dead_states` but binds them to `_site_bound_test`, `_dead_agents`, `_dead_sites`, `_dead_states`, and the returned record keeps the values from before the rule. The imperative storages (`site_test_bound`, `dead_sites`, `dead_states`) still receive the updates, which are made in place on shared arrays; the persistent `dead_agent` string map does not, so `dead_agent` is always empty and the `dead_agent**:` section of the quark dump (`--debugging-mode`) never prints anything.
- **OCaml:** core/KaSa_rep/influence_map/quark.ml lines 909-1100 (`scan_rule`, the lhs fold and the final record).
- **Rust:** reproduced, including the in-place updates (`kappa_kasa::influence_map::quark::scan_rule`; Rc-shared imperative storages). Pinned by the 8b influence oracle (`quarks` stage, trace variant).
- **Fix:** bind the fold results and store them in the record.

## UB-105: `Quark.scan_var` only scans a variable that is a bare Kappa instance, positively (Low)

- **Symptom:** a variable contributes quarks only when its whole expression is `|mixture|` (`KAPPA_INSTANCE` at the root): a mixture under an arithmetic operator (`2 * |A()|`, `|A()| + |B()|`) is ignored. `scan_mixture_in_var` is only called with `true`, so the `agent_var_minus`/`site_var_minus`/`site_bound_var_minus`/`dead_*_minus`-from-variables quarks stay empty and the `agent_var--**:`/`site_vars--**:` sections never print. Possibly intended as a simplification; recorded because the influence map then lacks the edges to such variables.
- **OCaml:** core/KaSa_rep/influence_map/quark.ml lines 828-855 (`scan_var`, marked "to do").
- **Rust:** reproduced (`kappa_kasa::influence_map::quark::scan_var`). Pinned by the 8b influence oracle (`quarks`, `low`).
- **Fix:** fold over the expression's Kappa instances (with the sign of their contribution).

## UB-106: `Algebraic_construction.filter_influence` drops the error log on variables (Low, latent)

- **Symptom:** the local `get_var` closes over the `error` argument of `filter_influence` and returns it (with the "Composite observable" warning when the variable is not a bare Kappa instance), so every influence towards a variable resets the error log to the one `filter_influence` was called with: the errors logged for the previous pairs of the fold are lost.
- **OCaml:** core/KaSa_rep/influence_map/algebraic_construction.ml lines 295-307 (`get_var`) and 377 (its use); same pattern in `filter_influence_high` (line 411).
- **Rust:** reproduced (`kappa_kasa::influence_map::algebraic_construction::filter_influence`). Pinned by the 8b influence oracle (`medium` stage, error log).
- **Fix:** pass the current `error` to `get_var`.

## UB-107: `Algebraic_construction.check` lets `False` escape on unknown agents (Low)

- **Symptom:** `check_interface` raises the local exception `False` for an `Unknown_agent` on either side (and for a dead agent when `allow_dead_agent` is false), outside of the `try ... with False` of `deal_with`: the exception escapes `check`, `filter_influence` and the Medium influence map, and KaSa stops with `Kappa_influence_map.Algebraic_construction.False(_)` instead of discarding the influence.
- **OCaml:** core/KaSa_rep/influence_map/algebraic_construction.ml lines 160-260 (`check_interface`).
- **Rust:** reproduced (the exception is raised as `Exn::Other("Kappa_influence_map.Algebraic_construction.False(_)")`). Pinned by the 8b influence oracle (`medium` stage, rules with unknown agents).
- **Fix:** return `(false, ...)` (or catch `False` in `check`).

## UB-108: `Algebraic_construction.check_interface` ignores the result for two dead agents (Low)

- **Symptom:** when both agents are `Dead_agent`, the boolean returned by `deal_with` is bound to `_bool` and `true` is returned: incompatible interfaces or bonds of two dead agents never cut the influence (the injections of a failed `deal_with`, i.e. the old ones, are kept).
- **OCaml:** core/KaSa_rep/influence_map/algebraic_construction.ml lines 181-208.
- **Rust:** reproduced (`check_interface`). Pinned by the 8b influence oracle (`medium` stage).
- **Fix:** return the boolean of `deal_with`.

## UB-109: `Local_influence_map.visit` explores the backward negative influences with the forward distance (Low)

- **Symptom:** the backward positive influences are explored with `distance_prev` (`bwd + 1`), the backward negative ones with `distance_next` (`fwd + 1`): with `--bwd`/`--fwd` bounds on the local influence map, the predecessors through inhibition arcs are reached according to the forward budget.
- **OCaml:** core/KaSa_rep/influence_map/local_influence_map.ml lines 199-206 (`visit`).
- **Rust:** reproduced (`kappa_kasa::influence_map::local_influence_map`). Pinned by the 8b influence oracle (`local` stage).
- **Fix:** `distance_prev`.

## UB-110: the flow-of-information traces drop their error logs (Low, latent)

- **Symptom:** `Ode_fragmentation.scan_rule_set` binds the result of the per-rule trace print (`Handler.string_of_rule`, with its `try ... with _ -> Exception.warn`) to `_`, and `Stochastic_classes.stochastic_classes` does the same with `print_stochastic_class`: the errors logged while printing (e.g. by a handler printer) are lost.
- **OCaml:** core/KaSa_rep/flow/ode_fragmentation.ml lines 1158-1176; core/KaSa_rep/reachability_analysis/stochastic_classes.ml lines 270-273.
- **Rust:** reproduced (`flow::ode_fragmentation::scan_rule_set`, `reachability_analysis::stochastic_classes::stochastic_classes`). Pinned by the 8b influence oracle (`ode_flow`, `ctmc_flow` stages, trace variant).
- **Fix:** thread the returned error.

### Not bugs (recorded so they are not "fixed" by mistake)

- `SetMap.Map.join` only rebalances the root, so `split`/`update`/`diff`/`map2`
  can leave subtrees with height differences ≥ 3. The results are correct,
  but the shapes are observable through `Set.random`, so they must be kept
  for bit-exactness.
- OCaml's structural `=` on `StringMap` depends on tree shape, which is why
  `compil_of_json ∘ compil_to_json = id` is false for files with several
  `%guard_param` lines in ascending order. The data is preserved.
- OCaml 4.14 `nan` has bit pattern `0x7FF0000000000001`.
