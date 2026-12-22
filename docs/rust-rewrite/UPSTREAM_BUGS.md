# Upstream KappaTools bugs found during the Rust rewrite

Status: **all open, fix scheduled after the rewrite is complete.**

The rewrite reproduces OCaml KaSim bit for bit (PLAN.md, decision 2), so the
Rust port currently reproduces every bug below *on purpose*, and a
differential or unit test pins each one. Do not fix them piecemeal during
the rewrite: a fix changes results versus the OCaml oracle and breaks the
lockstep/golden comparisons that tell us the port is correct.

## GitHub issues

Every entry below has a GitHub issue in LifeWorks/SimPheno (label `upstream-bug` plus a severity label), created 2026-12-19 with the cause and a detailed fix plan; the mapping from UB id to issue is in `UPSTREAM_ISSUES.tsv`. Several issues correct their entry here (drifted line numbers, incomplete fixes, severity); read the issue before fixing a bug. Close the issue in the commit that fixes it.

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
| UB-111 | Low (latent) | `Mvbdu_algebra.width` | Counts the true branch twice |
| UB-112 | Low (latent) | `Mvbdu_algebra.height` | Stops at the first node below the head |
| UB-113 | Low (latent) | `Mvbdu_algebra.build_reverse_sorted_renaming_list` | Sorts in increasing order |
| UB-114 | Low | `Bdu_static_views.collect_proj_bdu_test_restriction_pattern` | Keeps the last agent only |
| UB-115 | Low (latent) | `Covering_classes_main` | Covering-class computations drop part of their error logs |
| UB-116 | Medium (latent) | `Memo_sig` / `Mvbdu_algebra` | Imperative memo tables outlive the handler they belong to; resuming from a stale handler can make the algebra loop (`Stack_overflow`) |
| UB-117 | Medium (latent in KaSa) | `Matrices.Matrice.merge` | Does not terminate when the first matrix runs out before a pivot-less row of the second |
| UB-118 | Cosmetic | `Octo.affiche_mat` | Prints on stdout, not on the logger |
| UB-119 | Low | `Mat_int.solve_inf` | First phase: negative coefficients also counted as positive, row bound read on the wrong matrix |
| UB-120 | Low | `Site_across_bonds_domain.get_state_of_site_in_pre_post_condition_2` | When the state of the site across the bond is unknown (`Any`), the states of the bond site are listed instead |
| UB-121 | Low (latent) | `Site_across_bonds_domain_static.collect_potential_tuple_pair_rule_rhs` | Each rule is mapped to the tuples of all the rules scanned so far, not to its own |
| UB-122 | Cosmetic | `Site_across_bonds_domain.scan_rules` | `store_rule_partition_created_bonds_map_2` is computed with `collect_rule_partition_created_bonds_map_1` (same result) |
| UB-123 | Low | `Agent_trace.distrib_list` | A debugging redefinition prints `DISTRIB` and site lists on stdout |
| UB-124 | Cosmetic | `Agent_trace.agent_trace` / `Site_across_bonds_domain_static.collect_rule_partition_aux` | Swapped `pre`/`low` scratch arrays of `Graphs.add_bridges`; `check_point error error`; context message always names `site_type'_x` |
| UB-125 | Low | `Export.compute_high_res_internal_influence_map` | Drops the errors of the reachability analysis it triggers |
| UB-126 | Low (latent) | `Agents_domain.print` | Discards the mvbdu handler updated by `print_dead_agent` |
| UB-127 | Low (latent for KaSa) | `Export.translate_scc_decomposition` | Adds an empty component and reverses the component order |
| UB-128 | Low | `KaSa` backdoors | Drop the state of the SCC / constraints / influence-map calls while the mvbdu memo tables keep what those calls added |
| UB-129 | Low | `Side_effects_domain.apply_one_side_effect` | Tests "already seen" by physical equality, which only holds when the target is the root of the set |
| UB-130 | Low | `Parallel_bonds.apply_gen` | `Snd` case reads both other-site pre-states from `x'` |
| UB-131 | Low (latent) | `Parallel_bonds.apply_rule` | The handler updates made by `apply_gen` are dropped (stale handler written back) |
| UB-132 | Cosmetic | `Parallel_bonds.can_we_prove_this_is_not_the_first_application` | Returns true on the first application (name/comments inverted; behaviour correct) |
| UB-133 | Low (latent) | `Views_domain.smash_map` | Errors checked against a stale error log: logged errors dropped, one warning per mvbdu |
| UB-134 | Low (latent) | `Views_domain` precondition refinements | `aux` closes over the refinement's error: errors logged before a `Located` recursion are dropped |
| UB-135 | Low | `Affine_combinations.minus` (symmetries) | A term only in the second operand keeps its coefficient: `a - b` adds `b`'s atoms instead of subtracting them |
| UB-136 | Low (efficiency, trace) | `LKappa_group_action.check_orbit` (symmetries) | The rules of a checked orbit are set back to `to_be_checked = true` (instead of false): each rule of an orbit checks it again |
| UB-137 | Cosmetic | `Kade_backend.Utils.print_binding_type_symbol` (symmetries) | A binding type `s.A` is printed with the agent printer applied to the site id (`pr_type p`, not `pr_type a`) |
| UB-138 | Low (latent) | `Remanent_state.to_json` | `add_scc_map` gets the title and the label swapped: a non-empty scc map makes `to_json` raise `Type_error` |
| UB-139 | Low | `Int_inf.bi_n_n_plus_1_divided_by_2` | `big_two` is `Big_int.unit_big_int` (1): computes n(n+1), not n(n+1)/2 |
| UB-140 | Low (crash on huge species) | `List_util.smart_map` in `Instantiation.subst_map_agent_in_event` (via `Pattern_compiler.connected_components_of_mixture`) | Non-tail recursion over the tests of a species: `KaSa --compute-symmetries` on big_1 dies with `Stack_overflow` (8 MB stack); emulated by DV-4 |
| UB-141 | Medium | KaSa `--counters-accuracy` | The documented spelling `octagons` (and `Octagons`) silently selects the `Mi` counters domain, not octagons |
| UB-142 | High (silently wrong ODEs) | `Alg_expr_extra.simplify` (KaDE) | Four wrong rewrites: `(a*x)/c` with `c` dividing `a` becomes `(c/a)*x`, `x/(b/c)` becomes `x/(b*c)`, `x [mod] 1` becomes `x`, `[sin] 1` and `[tan] 1` become `0` |
| UB-143 | Medium (crash) | `Odes.compute_reactions`, unary application of binary rules (KaDE) | When a unary rule application has several embeddings, the same `Edges` mixture is reused after `apply` consumed it: KaDE dies with `Assertion failed` (edges.ml line 664) |
| UB-144 | Medium (crash) | `Kfiles` / `DynamicArray` / `LargeArray`, negative file positions (KaMoHa) | A negative `FileCreate`/`FileMove` position indexes the slot array with `Array.unsafe_get`/`unsafe_set`: `-1` segfaults KaMoHa (the switchman then never answers), other values alias slot `i mod 2^61` or read/write the heap |
| UB-145 | Low | `Kfiles.put` / `file_move` (KaMoHa) | A refused `FileCreate` (slot taken) still records the file; a refused `FileMove` loses the file's slot and keeps the stale parse cache |
| UB-146 | Low | `Kamoha_mpi.on_message`, `Kappaswitchman_mpi.on_message` | `current_id` is not reset after an exception: an unreadable message is answered with the id of the previous failed request |
| UB-147 | Low | `Public_data.local_influence_map_of_json` / `_to_json` (KappaSwitchman) | The switchman's `LOCAL_INFLUENCE_MAP` answer swaps the `fwd` and `bwd` radii (the two functions disagree on the tuple order) |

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

## UB-111: `Mvbdu_algebra.width` counts the true branch twice (Low, latent)

- **Symptom:** `width` computes `b_false` from `mvbdu.branch_true` instead of `mvbdu.branch_false`, so the width of a node is twice the width of its true branch (and the false branch is never visited). Only the sanity tests and `Mvbdu_wrapper.mvbdu_width` (unused by the analyses) call it.
- **OCaml:** core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml lines 785-791.
- **Rust:** reproduced (`kappa_mvbdu::mvbdu_algebra::width`).
- **Fix:** use `mvbdu.branch_false` for `b_false`.

## UB-112: `Mvbdu_algebra.height` stops at the first node below the head (Low, latent)

- **Symptom:** the accumulator of `aux` starts as `None`; at the first node whose variable differs from the head variable, `acc = None` logs a warning (line 844) and `aux` returns `max 0 (1 + h)` without visiting the rest of the to-do list. Every non-trivial mvbdu therefore logs an error and gets the height of one sub-mvbdu only. Not used by the analyses.
- **OCaml:** core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml lines 813-850.
- **Rust:** reproduced (`kappa_mvbdu::mvbdu_algebra::height`).
- **Fix:** start from `Some 0` and continue with `aux handler error q (Some (max acc (1 + h)))`.

## UB-113: `build_reverse_sorted_renaming_list` sorts in increasing order (Low, latent)

- **Symptom:** `Mvbdu_wrapper.Make` defines `build_reverse_sorted_renaming_list = build_sorted_renaming_list`, so a reverse-sorted input is treated as sorted (the list is reversed). No caller in KaSa.
- **OCaml:** core/KaSa_rep/abstract_domains/mvbdu/mvbdu_wrapper.ml line 824.
- **Rust:** reproduced (`kappa_mvbdu::mvbdu_wrapper::make::build_reverse_sorted_renaming_list`).
- **Fix:** `= build_reverse_sorted_association_list`.

## UB-114: `Bdu_static_views.collect_proj_bdu_test_restriction_pattern` keeps the last agent only (Low)

- **Symptom:** the fold over the agents of the pattern returns `get_pair_list` of the current agent instead of adding it to `store_result`, so only the restrictions of the last (proper) agent of the last rule are kept in `store_proj_bdu_test_restriction_pattern`.
- **OCaml:** core/KaSa_rep/reachability_analysis/bdu_static_views.ml lines 830-866.
- **Rust:** reproduced (`kappa_reachability::bdu_static_views::collect_proj_bdu_test_restriction_pattern`).
- **Fix:** append (or key by agent id) instead of replacing.

## UB-115: covering-class computations drop part of their error logs (Low, latent)

- **Symptom:** in `Covering_classes_main.clean_classes`, the recursive `aux` closes over the error log of the first lookup, so the errors of the previous iterations (and the final `[] -> error, remanent` case) are dropped; in `site_covering_classes`, the inner `List.fold_left` restarts every `add_dependency_pair_sites_cv` from the error of the dictionary fold (`_error` is ignored); in `scan_rule_set_remanent` the errors of the `--dump-site-dependencies` printing are discarded (`let _ = ...`).
- **OCaml:** core/KaSa_rep/reachability_analysis/covering_classes_main.ml lines 395-435, 533-603, 627-650.
- **Rust:** reproduced (`kappa_reachability::covering_classes_main`).
- **Fix:** thread the error logs.

## UB-116: mvbdu memo tables outlive the handler they belong to; a stale handler can make the algebra loop (Medium, latent)

- **Symptom:** the memo tables of `Memo_sig.handler` are imperative (`Int_storage.*_Imperatif`) and keyed by mvbdu / list ids, while the hash-consing dictionaries are persistent. When a computation continues from an older handler (as `Parallel_bonds.apply_rule` does, UB-131), the dictionaries reuse ids that the shared memo tables already map to mvbdus of the newer dictionaries. A memoised `clean_head` can then return an mvbdu that does not shrink, and `project_keep_only` (cmp > 0 branch) recurses forever: OCaml raises `Stack_overflow`. Found by the kappa-mvbdu oracle (seed 2325, a `save`/`restore` of handlers followed by `project_keep_only`).
- **OCaml:** core/KaSa_rep/abstract_domains/mvbdu/boolean_mvbdu.ml (memo tables in `init_data`), mvbdu_algebra.ml lines 719-731 (`project_keep_only`), and every recursion fed by a memoised result.
- **Rust:** reproduced; the recursive functions of `kappa_mvbdu::mvbdu_algebra` count their nesting and raise `Stack_overflow` past `MAX_DEPTH` (100 000; KaSa runs on a 1 GiB stack) instead of overflowing the Rust stack. The overflow depth is an approved approximation: see DV-3 in DEVIATIONS.md.
- **Fix:** keep the memo tables in the persistent part of the handler (or key them by dictionary generation), or never resume from an old handler.

## UB-117: `Matrices.Matrice.merge` does not terminate when the first matrix runs out before a pivot-less row of the second (Medium, latent in KaSa)

- **Symptom:** `aux k1 k2` copies the row of `m` while `avant k1 k2` holds; once `k1 > n_ligne m`, `pivot m k1` fails (taken as `Affine_cst`), and if row `k2 <= n_ligne m2` of `m2` has no pivot (a constant-only or empty row, `pivot` fails too), `avant` stays `true` forever: `aux (k1+1) k2` keeps appending empty rows to `new_m` until memory runs out. Reached through `Mat_int.merge` (`Counters_domain.set`). Random `Mat_int` operation sequences hit it about once in 60 sequences (oracle job 313761: the OCaml oracle was killed after 2h+); KaSa's counter analysis was not seen to reach it (the merged matrices come from `prod_of_assignement`).
- **OCaml:** core/KaSa_rep/abstract_domains/numerical_domains/matrices.ml lines 677-701 (`avant`, `aux`).
- **Rust:** reproduced (`kappa_numerical::matrices::MatInner::merge` loops the same way). The differential test (`kappa-numerical/tests/oracle_numerical.rs`, `dev/oracle/oracle_kasa_numerical.ml`) predicts the loop with the same pivot walk (`merge_loops`) and answers "loop" on both sides instead of calling `merge`.
- **Fix:** stop when `k1 > n1` and copy the remaining rows of `m2` (test `k1 > n1` before `avant`).

## UB-118: `Octo.affiche_mat` prints on stdout, not on the logger (Cosmetic)

- **Symptom:** the octagon dump of `--verbosity-level-for-reachability-analysis Full` (counter accuracy `octagons`) goes to the process's stdout through `print_string` (with HTML `<HR>`/`<BR>` markers), whatever the logger, while the other numerical domains print on the logger.
- **OCaml:** core/KaSa_rep/abstract_domains/numerical_domains/octo.ml (`affiche`, used by `affiche_mat` line 202).
- **Rust:** reproduced (`kappa_numerical::octo`, writes to the Stdlib stdout channel).
- **Fix:** print through `Remanent_parameters.get_logger`.

## UB-119: `Mat_int.solve_inf` first phase: negative coefficients also counted as positive, and the row bound read on the wrong matrix (Low)

- **Symptom:** in `aux_174`/`aux2`, a row whose coefficient of `j` is negative is consed onto both `lneg` and `lpos`, and the loop bound is `M.n_ligne m` while the rows read are those of `posm`. The pivot choice `posref` can therefore be a negative row. The results stay sound over-approximations, but they are less precise.
- **OCaml:** core/KaSa_rep/abstract_domains/numerical_domains/mat_inter.ml lines 209-221.
- **Rust:** reproduced (`kappa_numerical::mat_inter::solve_inf_inner`).
- **Fix:** `aux2 (i + 1) (i :: lneg) lpos` and bound on `M.n_ligne posm`.

## UB-120: `Site_across_bonds_domain.get_state_of_site_in_pre_post_condition_2` lists the states of the wrong site when the precondition knows nothing (Low)

- **Symptom:** when a rule modifies a site of a tuple (A,x,y,B,z,t), the potential states of the site across the bond (`site_type'_y`, reached by the path A.x -> B.z) are fetched from the precondition; if the answer is `Any`, the fallback is `Handler.state_list ... agent_type_y site_type_y`, i.e. the states of the bond site z instead of those of t. The relation recorded for the tuple then ranges over the wrong state indices (and a warning is logged when the views analysis is on).
- **OCaml:** core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml lines 1156-1201 (line 1197).
- **Rust:** reproduced (`kappa_reachability::site_across_bonds_domain::get_state_of_site_in_postcondition_gen`, `state_list_of_path` called with `site_in`).
- **Fix:** list the states of `site_type'_y`.

## UB-121: `Site_across_bonds_domain_static.collect_potential_tuple_pair_rule_rhs` maps each rule to the cumulative tuple set (Low, latent)

- **Symptom:** `scan_rule` calls `collect_potential_tuple_pair_rule_rhs rule_id store_potential_tuple_pair` with the set of tuples collected for all the rules scanned so far, so rule r is associated with the tuples of rules 0..r. The map only feeds the wake-up relation (`store_rule_partition_*`), which is over-approximated: rules are woken up by sites they do not touch. Results are unaffected; only the cost of the fixpoint.
- **OCaml:** core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml lines 437-452 (`scan_rule`); site_across_bonds_domain_static.ml lines 241-244.
- **Rust:** reproduced (`site_across_bonds_domain::scan_rule`, `site_across_bonds_domain_static::collect_potential_tuple_pair_rule_rhs`).
- **Fix:** pass the tuples of the rule itself.

## UB-122: `Site_across_bonds_domain.scan_rules` computes `store_rule_partition_created_bonds_map_2` with the `_1` function (Cosmetic)

- **Symptom:** copy-paste: line 595 calls `collect_rule_partition_created_bonds_map_1` for the `_2` map. Both functions re-union every partition class of a rule, so the two maps are equal anyway; no observable effect.
- **OCaml:** core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml lines 590-598.
- **Rust:** same call (`site_across_bonds_domain::scan_rules`).
- **Fix:** call `collect_rule_partition_created_bonds_map_2`.

## UB-123: `Agent_trace.distrib_list` debugging output on stdout (Low)

- **Symptom:** `distrib_list` is redefined (line 625) by a wrapper that prints `DISTRIB`, the two input site lists and the three output lists (`%i;` per site, one line each, then an empty line) on `stdout`. It is used by `add_singular` when `--add-singular-macrostates` or `--compute-separating-transitions` is set, so these runs print debugging lines on stdout.
- **OCaml:** core/KaSa_rep/reachability_analysis/agent_trace.ml lines 610-641.
- **Rust:** reproduced (`kappa_reachability::agent_trace::distrib_list`, OCaml `stdout` channel).
- **Fix:** remove the debugging redefinition.

## UB-124: minor slips in `Agent_trace` and the site-across-bonds domain (Cosmetic)

- **Symptom:** (a) `agent_trace` binds the result of `Graphs.add_bridges` (`error, low, pre, ...`) as `error, pre, low, ...`, swapping the two scratch arrays passed to the next call; harmless since `compute_scc` frees them at the end. (b) `Site_across_bonds_domain_static.collect_rule_partition_aux` does `check_point ... error error` (line 354), a no-op. (c) In `Site_across_bonds_domain.apply_rule_modified_explicity_gen` the error-context message names `site_type'_x` for both `Fst` and `Snd`.
- **OCaml:** agent_trace.ml lines 1534-1537 vs. more_datastructures/graphs.ml line 324; site_across_bonds_domain_static.ml line 354; site_across_bonds_domain.ml lines 1345-1349.
- **Rust:** reproduced.
- **Fix:** bind in the returned order; check `error'`; use `site_type'_y` for `Snd`.

## UB-125: `Export.compute_high_res_internal_influence_map` drops the errors of the reachability analysis it triggers (Low)

- **Symptom:** the function reads `error = Remanent_state.get_errors state` *before* calling `get_reachability_analysis state`, then threads that stale `error` through `filter_influence_high` and stores it back with `set_errors`. When the High influence map is the first thing that needs the reachability analysis (e.g. `--influence-map-accuracy-level High` without a previous reachability output), every error/warning the analysis recorded is lost from the final error log.
- **OCaml:** core/KaSa_rep/export/export.ml lines 975-990.
- **Rust:** same order (`kasa::export::compute_high_res_internal_influence_map` reads the errors before `get_reachability_analysis`).
- **Fix:** read the errors after `get_reachability_analysis`.

## UB-126: `Agents_domain.print` discards the mvbdu handler updated by `print_dead_agent` (Low, latent)

- **Symptom:** `print_dead_agent` runs `is_true_mvbdu` (and, for the conditionally dead agents, mvbdu operations) on the domain's dynamic information, which updates the mvbdu handler (hash-consing / memo tables), but returns only `error`; `print` then returns the original `dynamic`. The handler state after printing is therefore the one before printing, so the next domains rebuild the same mvbdus with fresh ids. Only observable through mvbdu ids/memoisation (debug traces), not through the results.
- **OCaml:** core/KaSa_rep/reachability_analysis/agents_domain.ml lines 703-815 (`print` at 812-815).
- **Rust:** `agents_domain::print` saves the handler before `print_dead_agent` and restores it after.
- **Fix:** return the updated dynamic from `print_dead_agent`.

## UB-127: `Export.translate_scc_decomposition` adds an empty component and reverses the component order (Low, latent for KaSa)

- **Symptom:** the outer `List.fold_left` starts from `[ [] ]` instead of `[]` and conses each translated component, so the result has one extra empty component (at the end) and the components in reverse order (the pairs inside a component are reversed too). The number of SCCs computed from it is one too many. KaSa's own outputs use `get_internal_scc_decomposition` (Export_to_KaSa binds `get_scc_decomposition` to it), so only the JSON / `kasa_mpi` front-ends see this.
- **OCaml:** core/KaSa_rep/export/export.ml lines 1442-1477.
- **Rust:** not ported (only the JSON front-ends use it); port it with the same `[[]]` seed when those are.
- **Fix:** start the fold from `[]` and reverse the lists.

## UB-128: KaSa's backdoors drop the state of the SCC / constraints / influence-map calls while the mvbdu memo tables keep what those calls added (Low)

- **Symptom:** in `KaSa.main`, the backdoor dumps call `Export_to_KaSa.get_constraints_list`, `get_influence_map` and `get_scc_decomposition` as `let _, x = f state`, so the new state is thrown away. That includes the reachability result whose mvbdu handler `f` updated. The handler's dictionaries are functional and revert, but its memo tables are imperative arrays (`Boolean_mvbdu.Hash_1/2/3`) that keep the entries `f` added. The next call (for example `--backdoor-dump-average-scc` after `--backdoor-dump-nbr-scc`) recomputes with the old dictionaries and the new memo tables, so mvbdu ids collide and memo lookups can return results for other mvbdus. With `--polymer-detection-accuracy-level` above Low, the second SCC filtering can keep or drop different contact-map edges than the first. Seen on kafuzz case 9401291: nbr-scc gives 2, then average-scc gives N/A. On kafuzz case 9402256, the edge lists differ in the trace.
- **OCaml:** core/KaSa_rep/main/KaSa.ml lines 341, 353, 370, 417, 447, with the memo tables in core/KaSa_rep/abstract_domains/mvbdu/boolean_mvbdu.ml lines 77-89.
- **Rust:** `kasa::export::with_dropped_state` puts the analyzer's global dynamic information (mvbdu handler, log info) back after each such call. The handler clone shares the memo tables, so the Rust behaviour matches OCaml.
- **Fix:** thread the state through the backdoor calls.

## UB-129: `Side_effects_domain.apply_one_side_effect` tests "already seen" by physical equality, which only holds when the target is the root of the set (Low)

- **Symptom:** the function adds the target to `seen` with `add_when_not_in` and treats the side effect as already seen only if the result is physically equal (`==`) to the old set. `SetMap.Set.add_while_testing_freshness` returns the same set only when the element is at the root; otherwise it rebuilds the path with `balance`. So for a target already in `seen` but not at the root, the source is still removed from `not_seen_yet`. The intended behaviour would keep it. Later applications of the rule then skip those side effects. That changes when the views domain computes some mvbdus (hence the mvbdu ids in `--debugging-mode` traces) but not the results. Seen on kafuzz case 9402886.
- **OCaml:** core/KaSa_rep/reachability_analysis/side_effects_domain.ml lines 175-180, with core/dataStructures/setMap.ml lines 505-528.
- **Rust:** `side_effects_domain::apply_one_side_effect` tests `seen.ptr_eq(&old_seen)`. The ported sets rebuild the same paths, so the result is the same as in OCaml.
- **Fix:** test membership (`Set.mem`) instead of physical equality.

## UB-130: `Parallel_bonds.apply_gen` reads both pre-states of the other site from the same tuple in the `Snd` case (Low)

- **Symptom:** when a rule creates the second bond of a potential pair of parallel bonds (`pos = Snd`), the states of the other sites are read as `pre_state1` of `x'` and `pre_state1'` of `x'` again (the `Fst` case correctly reads `x'` and `y'`). The check "are the other two sites bound to each other" therefore compares the first agent's state with itself, and the parallel/non-parallel value recorded for the pair can be wrong.
- **OCaml:** core/KaSa_rep/reachability_analysis/parallel_bonds.ml lines 990-995 (`apply_gen`, `| Snd -> let _, _, _, _, pre_state1, _ = x' in let _, _, _, _, pre_state1', _ = x' in`).
- **Rust:** reproduced (`kappa_reachability::parallel_bonds::apply_gen`).
- **Fix:** read `pre_state1'` from `y'`.

## UB-131: `Parallel_bonds.apply_rule` drops the mvbdu-handler updates of `apply_gen` (Low, latent)

- **Symptom:** `apply_rule` reads `bdu_handler = get_mvbdu_handler dynamic` before calling `apply_gen Fst` / `apply_gen Snd`, which update the handler stored in `dynamic` (`can_only_be_parallel_bond`: `add_first_variable_to_mvbdu`, `mvbdu_is_false_for_guards`); at the end it threads the old handler through `add_value_and_event` and writes it back with `set_mvbdu_handler bdu_handler dynamic`. The dictionary entries and memo results created by `apply_gen` are lost, so the same mvbdus are rebuilt later (with fresh ids). Results are not affected as far as we know; only the handler state (ids, sharing) and the cost.
- **OCaml:** core/KaSa_rep/reachability_analysis/parallel_bonds.ml lines 1185 (read), 1213-1225 (`apply_gen`), 1326-1399 (write back); `can_only_be_parallel_bond` lines 809-819.
- **Rust:** reproduced (`kappa_reachability::parallel_bonds`, `impl Domain for ParallelBondsDomain::apply_rule`: the handler is cloned before `apply_gen` and written back at the end).
- **Fix:** re-read the handler from `dynamic` after the two `apply_gen` calls.

## UB-132: `Parallel_bonds.can_we_prove_this_is_not_the_first_application` returns the opposite of its name (Cosmetic, behaviour correct)

- **Symptom:** the function returns `true` iff `is_the_rule_applied_for_the_first_time precondition = Sure_value true`, i.e. when the rule is surely applied for the FIRST time (the comments at its use in `apply_rule` are inverted the same way). The resulting behaviour is the sensible one: the non-parallel double bonds created by the rule's right-hand side are recorded on the first application only (`Maybe` records nothing; the rules domain always gives a `Sure_value`). The identical helper in `counters_domain.ml` (line 588) is bound to `first_application`. Do NOT "fix" the boolean: only the name and comments are wrong.
- **OCaml:** core/KaSa_rep/reachability_analysis/parallel_bonds.ml lines 1169-1176, used at 1275-1283.
- **Rust:** same boolean (`parallel_bonds::can_we_prove_this_is_not_the_first_application`).
- **Fix:** rename to `is_surely_the_first_application` and correct the comments.

## UB-133: `Views_domain.smash_map` checks its errors against a stale error log (Low, latent)

- **Symptom:** `smash_map` binds `error'` to the error log returned by `Views_bdu.mvbdu_true` before the fold, and checks every renamed mvbdu with `Exception.check_point Exception.warn parameters error error' __POS__ Exit`. Once anything has been logged during the fold (e.g. a missing site correspondence), `error` is no longer physically `error'`, so each later check returns `warn error'`: the errors logged in the fold are dropped and replaced by one warning per mvbdu. Only observable when an error is logged while smashing (stabilize, local traces, non-relational properties without guards).
- **OCaml:** core/KaSa_rep/reachability_analysis/views_domain.ml lines 2959-2984 (`smash_map`).
- **Rust:** reproduced (`kappa_reachability::views_domain::smash_map`).
- **Fix:** check against the error log before the call (`let error' = error` at the start of each iteration), or drop the check.

## UB-134: the views-domain precondition refinements drop the errors logged before a recursive navigation (Low, latent)

- **Symptom:** in `compute_precondition_enable` and `maybe_reachable_aux`, the recursive `aux dynamic path` closes over the error log of the refinement (`error` after `scan_bot_warn`), not over the error of the navigation. When the navigation reaches a `Located` agent (`precondition_inside_pattern` / `precondition_step_pattern`), the result of `aux dynamic next_path` replaces the error log: the errors logged by `compute_pattern_navigation` / `follow_path_inside_cc` before the recursive call are lost (and, for rules, `check_point` at line 1804 then adds a warning).
- **OCaml:** core/KaSa_rep/reachability_analysis/views_domain.ml lines 1593-1601, 1862-1900 (`compute_precondition_enable`), 2117-2126, 2541-2570 (`maybe_reachable_aux`).
- **Rust:** reproduced (`views_domain::enable_aux` / `reach_aux` keep the captured error).
- **Fix:** pass the current error to `aux`.

## UB-135: `Affine_combinations.minus` adds the terms of its second operand that the first one lacks (Low)

- **Symptom:** `apply_2 op aff1 aff2` merges the linear parts with `monadic_fold2`; a key present only in `aff2` is added with `aff2`'s coefficient as is, `op` is not applied (`fun _ err k a map -> err, add k a map`). For `sum` that is right; for `minus` the term gets the wrong sign: `linearise ('k' - |A()|)` is `k + |A()|`. Used by the symmetries to compare the rates of the rules of an orbit (`check_orbit`): two rates `x - y` and `x + y` are taken as equal.
- **OCaml:** core/symmetries/affine_combinations.ml lines 60-75 (`apply_2`), 78 (`minus`).
- **Rust:** reproduced (`kappa_symmetries::affine_combinations::apply_2`).
- **Fix:** add `op zero a` for the keys only in `aff2`.

## UB-136: the symmetry orbits are checked again from each of their rules (Low, efficiency and trace)

- **Symptom:** after visiting the orbit of a rule, `check_orbit` resets the counters of the rules met and sets `to_be_checked.(i) <- true`; its interface says that `false` marks a rule already in a visited orbit, so the orbit is visited again from each of its rules (and from each copy: `cannonic_form_from_syntactic_rules` pairs every rule with every initial species). The results are the same, the `--debugging-mode` trace ("Check an orbit ...") repeats the orbit and the work grows accordingly.
- **OCaml:** core/symmetries/lKappa_group_action.ml lines 760-766 (and the comments of lKappa_group_action.mli).
- **Rust:** reproduced (`kappa_symmetries::lkappa_group_action::check_orbit`).
- **Fix:** `to_be_checked.(i) <- false`.

## UB-137: KaDE's printers print the agent of a binding type from the site id (Cosmetic)

- **Symptom:** `print_binding_type_symbol symbol_table pr_port pr_type p f a` prints `pr_port a p`, the separator, then `pr_type p`: the agent type printed is the one whose id is the site number. Reached by the KaDE backends (`Kade_backend.LKappa`, `Ast.print_link`) on `LNK_TYPE` links.
- **OCaml:** core/symmetries/kade_backend.ml lines 14-19.
- **Rust:** reproduced (`kappa_symmetries::kade_backend::utils::print_binding_type_symbol`).
- **Fix:** `pr_type a`.

## UB-138: `Remanent_state.to_json` raises when the state holds an scc decomposition (Low, latent)

- **Symptom:** `to_json` calls `add_scc_map get_scc_decomposition scc_contact_map scc_contact_maps Public_data.scc_to_json` but `add_scc_map` takes `get title label to_json`: the label is "scc contact maps", which never matches the "contact map scc" field written by `scc_to_json`, so the first scc entry raises `Type_error ("Not a correct `scc contact map`: ...", _)`. No OCaml main calls `to_json` on a state with polymers (`KaSa_json` does not compute them, the agent never calls `to_json`).
- **OCaml:** core/KaSa_rep/remanent_state/remanent_state.ml lines 384-397.
- **Rust:** reproduced (`kappa_kasa::remanent_state_json::to_json` returns the error).
- **Fix:** swap the two labels in `add_scc_map_to_json`.

## UB-139: `Int_inf.bi_n_n_plus_1_divided_by_2` does not divide by two (Low)

- **Symptom:** `big_two` is `Big_int.unit_big_int`, i.e. 1: every n is "even" and the result is n(n+1). The counting engine uses it for the number of symmetric species (`square`); the sanity test's expected counts (41, +oo) were recorded with it.
- **OCaml:** core/KaSa_rep/counting_enumerating_species/int_inf.ml (`big_two`, `bi_n_n_plus_1_divided_by_2`).
- **Rust:** reproduced (`counting_enumerating_species::int_inf`).
- **Fix:** `big_two = Big_int.big_int_of_int 2`.

## UB-140: `List_util.smart_map` overflows the stack on the tests of a huge species (Low, crash)

- **Symptom:** `KaSa examples/large/big/big_1.ka -syntax 3 --compute-symmetries` (one %init of a single 50 000-agent DNA species) dies after ~490-550 s / 2.1 GB with `Fatal error: exception Stack overflow`, exit 2 (OCaml 4.14.2, `ulimit -s 8192`, the hard limit on the cluster nodes; jobs 315322, 315340, 315357). `Symmetry_interface.species_of_initial_state_env` turns each initial species into a pattern; `Pattern_compiler.connected_components_of_mixture` then renames the pattern's event with `Instantiation.subst_map_agent_in_event`, whose `List_util.smart_map (List_util.smart_map (subst_map_agent_in_test f)) e.tests` is not tail recursive: one stack frame per test of the species (hundreds of thousands here).
- **Backtrace** (OCAMLRUNPARAM=b, job 315340): `List_util.smart_map` (list_util.ml:52, repeated) <- `List_util.smart_map` (list_util.ml:53) <- `Instantiation.subst_map_agent_in_event` (instantiation.ml:459) <- `Pattern_compiler.connected_components_of_mixture.aux` (pattern_compiler.ml:684) <- `List_util.fold_right_map` (list_util.ml:143) <- `Pattern_compiler.connected_components_sum_of_ambiguous_mixture` (pattern_compiler.ml:734) <- `Pattern_decompiler.patterns_of_mixture` (pattern_decompiler.ml:69, 66) <- `Symmetry_interface.connected_components_of_mixture_sigs` (symmetry_interface.ml:183) <- `Symmetry_interface.species_of_initial_state_env` (symmetry_interface.ml:620, 616) <- `Export.compute_symmetries` (export.ml:2024) <- `Export.output_symmetries` (export.ml:2049) <- `KaSa.main` (KaSa.ml:149).
- **OCaml:** core/dataStructures/list_util.ml `smart_map`; core/term/instantiation.ml `subst_map_agent_in_event` (also `subst_map2_agent_in_event`, and the other `smart_map` users such as core/cflow/kappa_instantiation.ml and pattern_compiler.ml 674-683, which have the same depth limit on long lists).
- **Rust:** the Rust maps are iterative; DV-4 reproduces the crash in this call context with a calibrated depth limit (`kappa_terms::instantiation::with_smart_map_depth_limit`, set by `kasa::export_sym::compute_symmetries`).
- **Fix (after the rewrite):** make `smart_map` tail recursive (e.g. a reversed accumulator that keeps the physical-equality sharing check, or `List.map` from OCaml >= 5.1, which is tail-recursive modulo cons) or traverse the tests iteratively; then drop DV-4.

### Not bugs (recorded so they are not "fixed" by mistake)

- `SetMap.Map.join` only rebalances the root, so `split`/`update`/`diff`/`map2`
  can leave subtrees with height differences ≥ 3. The results are correct,
  but the shapes are observable through `Set.random`, so they must be kept
  for bit-exactness.
- OCaml's structural `=` on `StringMap` depends on tree shape, which is why
  `compil_of_json ∘ compil_to_json = id` is false for files with several
  `%guard_param` lines in ascending order. The data is preserved.
- OCaml 4.14 `nan` has bit pattern `0x7FF0000000000001`.

## UB-141: `--counters-accuracy octagons` silently selects the Mi domain (Medium)

- **OCaml:** `core/parameters/get_option.ml` lines 162–197 (the `--counters-accuracy` Superarg `Choice`: keys `non-relational`, `octagons`, `mi`, plus aliases including `Octagons`); `core/parameters/remanent_parameters.ml` lines 297–305 (string to `counter_domain`).
- **Symptom:** `KaSa --counters-accuracy octagons`, the spelling the help shows, runs the `Mi` domain, so its output equals `--counters-accuracy mi`. Only `oct`, `octo` and `octagon` (any case) select octagons. No warning.
- **Cause:** Superarg accepts `octagons` and stores the raw string. The mapping matches `"octagon" | "oct" | "octo"` after `Tools.lowercase`, and its catch-all `_ -> Mi` takes `"octagons"`.
- **Fix:** add `"octagons"` to the octagon case and replace the catch-all with explicit cases for every accepted key, so that a new alias cannot fall through silently. Add a test that maps every key and alias.
- **Rust:** reproduced in `rust/crates/kappa-params/src/remanent_parameters.rs` (the `counter_domain` match, around line 278).
- **Testing note:** the reachability oracle set `--counters-accuracy octagons` therefore compared `Mi`. An option set `--counters-accuracy octo` was added to `dev/oracle/kasa_reachability_oracle.sh` (2026-12-19) so that the octagon counters domain is compared end to end; kafuzz already draws `oct`/`octo`/`octagon` at random.

## UB-142: `Alg_expr_extra.simplify` rewrites four expression shapes wrongly (High, silently wrong ODEs)

- **OCaml:** `core/term/alg_expr_extra.ml`, `simplify` (lines 20–277): the `DIV` cases at lines 125–157, the `MODULO` case at lines 194–196, the `SINUS | TAN` case at lines 230–232.
- **Symptom:** KaDE prints every algebraic expression (variables, rates, initial values, observables) through `Ode_loggers.print_alg_expr_few_parenthesis`, which calls `simplify` first. With `%var: 'k' 2`, OCaml KaDE (Octave backend) prints `'a' 6*'k'/3` as `var(2)=0` (should be 4), `'b' 'k'/(1/3)` as `var(3)=var(1)/3` (should be 6), `'c' 'k' [mod] 1` as `var(4)=var(1)` (should be 0), `'d' [sin] 1` and `'e' [tan] 1` as `0` (should be 0.841… and 1.557…). Every backend is affected (Mathematica: `var1[0]/3`, ...). The same wrong expressions are used for the Jacobian. A rate written `(2*k)/0` makes KaDE raise `Division_by_zero` (the guard computes `Nbr.rem 2 0` on integers).
- **Cause:** (1) `(a*b)/c` with `c | a` is rewritten to `(c/a)*b` (the comment says `c/a`; the correct result is `(a/c)*b`); with integers, `c/a` is 0 whenever `a > c`, so the term vanishes. The guard does not check `c <> 0`. (2) `a/(b/c)` is rewritten to `a/(b*c)` (the comment says `a/b/c`, but the pattern matches `a/(b/c)`, whose value is `a*c/b`). (3) `x mod 1` is rewritten to `x` (it is 0 on integers; probably copied from the `POW` case). (4) `sin 1` and `tan 1` are rewritten to 0 (the test should be on 0, as for `cos`/`exp`, which use `is_zero`).
- **Fix:** (1) use `Nbr.internal_div a c` and guard `not (Nbr.is_zero c)`; (2) rewrite `a/(b/c)` to `(a*c)/b`, or drop the case; (3) drop the `MODULO` case or return `CONST 0` only for integer `x`; (4) test `Nbr.is_zero a` for `SINUS`/`TAN`. Add unit tests of `simplify` on each shape, and an ODE regression test comparing the printed rates with their values.
- **Rust:** reproduced in `rust/crates/kappa-odes/src/alg_expr_extra.rs` (`simplify_div`, the `Modulo` and `Sinus | Tan` arms of `simplify_gen`); pinned by `rust/crates/kappa-odes/tests/loggers.rs` (`ub142_simplify_bugs`, `octave_associate`). Repro model: `/data/fengs/kappa-hpc/runs/9/L/ub1/m.ka` (job 315756).

## UB-143: KaDE reuses a consumed mixture for the unary applications of a binary rule (Medium, crash)

- **OCaml:** `core/odes/odes.ml`, `compute_reactions`, the `Rule_modes.Unary` case (lines 966-993): `I.compose_embeddings_unary_binary` returns one mixture `mix` and a list of embeddings, and `add_reaction` (lines 672-713) is called on the same `mix` for each embedding; `add_reaction` calls `I.apply compil rule embedding_forest mixture` (line 681, `Symmetry_interface.apply_sigs` -> `Rule_interpreter` / `Edges` imperative operations).
- **Symptom:** on a model with a rule that has a unary rate (`@ k {k1}`) and whose two patterns can be found several ways in one species, `KaDE` stops during "saturating the set of molecular species" with `Fatal error: exception File "core/siteGraphs/edges.ml", line 664, characters 12-18: Assertion failed` (exit 2) and writes no ODE file. Found by the kafuzz KaDE mode (e.g. `/data/fengs/kappa-hpc/runs/9/O/round2/kfz/divergences/case5020/run0`: a `'poly' A(r[./1]), A(l[./1]) @ 0.455 {0.308}` rule on chains of `A`).
- **Cause:** `Edges.t` is semi-persistent: every imperative operation (`add_*`, `remove_*`) sets the `tables` of the value it was applied to to `None` and returns a new value sharing the mutated tables. The first `add_reaction` applies the rule to `mix`, which makes `mix` outdated; the second one starts with `petrify_mixture` on that `mix`, and `Edges.build_snapshot` meets `tables = None` (`assert false`). Even without the assertion, the second application would have read a graph already modified by the first one.
- **Fix:** give each embedding its own mixture: call `Edges.copy mix` (or recompute the mixture) before each `add_reaction` of the unary case, or let `compose_embeddings_unary_binary` return one mixture per embedding. Add a regression model with a unary-rate rule whose patterns embed twice in a species.
- **Rust:** reproduced in `rust/crates/kade/src/odes.rs` (`add_reaction`: when `apply` performed an imperative operation on the copy of the mixture, the caller's mixture is poisoned with `Edges::poison`, so the next `build_snapshot` raises the same `Assert_failure`). Pinned by the kafuzz cases above (`kafuzz.py kade-recheck`).

## UB-144: KaMoHa reads and writes outside its slot array for a negative file position (Medium, crash)

- **OCaml:** `core/grammar/kfiles.ml`, `put` (lines 53–63), `file_move`, `file_delete`: the user's position is passed to `Mods.DynArray.get`/`set`; `core/dataStructures/dynamicArray.ml` checks only `length a > i` (true for every negative `i`); `core/dataStructures/largeArray.ml` uses `Array.unsafe_get`/`Array.unsafe_set`.
- **Symptom:** `[1,["FileCreate",-1,"a",""]]` kills `KaMoHa` with SIGSEGV (it reads the array header as a `string option`); through `KappaSwitchman` the request is never answered and kappy hangs. Other negative positions read the word `8*i` bytes away from the array: a position `i` with `i mod 2^61` inside the array (e.g. `-2^62`, `-2^61`) aliases that slot (the catalog lists the file there, `FileGet` reports the negative rank); otherwise the answer contains heap bytes (`There is already P\x17...`), the heap is silently corrupted (`Ok`), or the process segfaults, depending on the heap layout.
- **Cause:** no bounds check for negative indices in `DynArray.get`/`set`, unsafe accessors in `LargeArray`.
- **Fix:** reject `position < 0` in `Kfiles.file_create`/`file_move` with an error result; make `DynArray.get`/`set` raise `Invalid_argument` for negative indices.
- **Rust:** `rust/crates/kamoha/src/kfiles.rs` (`DynArr::slot`) reproduces the deterministic cases: the alias `i mod 2^61` when it is inside the array, a segmentation fault otherwise (OCaml's behaviour for `-1`). The other out-of-array accesses are memory-unsafe in OCaml and not reproducible (DV-5); `dev/oracle/kamoha_compare.py` uses only the positions `-1`, `-2^61` and `-2^62`. Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-144.md.

## UB-145: KaMoHa records a file even when its slot is taken; a refused FileMove loses the file's slot (Low)

- **OCaml:** `core/grammar/kfiles.ml`, `put` (lines 53–63): `Hashtbl.replace catalog.elements id {rank; content}` before checking the slot; `file_move` (lines 73–79) clears the old slot before calling `put`.
- **Symptom:** `FileCreate` of `b` at the slot of `a` answers `Slot 0 is not available. There is already a`, but `b` is recorded (`FileGet "b"` works, a new `FileCreate "b"` says it exists) and `FileDelete "b"` clears slot 0, so `a` silently leaves the catalog and the project. `FileMove` to a taken slot answers the same error, but the file has left its slot (gone from `FileCatalog` and `ProjectParse`) and `FileGet` reports the refused position; the parse cache is not reset, so `ProjectParse` keeps answering the old AST until the next change.
- **Cause:** side effects before the check.
- **Fix:** check the slot first and leave `catalog.elements` untouched on refusal; in `file_move`, check the target slot before releasing the old one.
- **Rust:** reproduced in `rust/crates/kamoha/src/kfiles.rs` (`Catalog::put`, `file_move`); pinned by the `dupslot` and `move` sessions of `dev/oracle/kamoha_compare.py`. Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-145.md.

## UB-146: KaMoHa and KappaSwitchman answer a malformed message with the id of an earlier failed request (Low)

- **OCaml:** `core/grammar/kamoha_mpi.ml` and `core/agents/kappaswitchman_mpi.ml`, `on_message`: `current_id := Some msg_id` once the id is read, reset to `None` only in the success continuation; the `with e ->` handler uses `!current_id`.
- **Symptom:** after `[1,["FileCreate",0,"a"]]` (answered `[1,["Error",[... "Exception raised: ..."]]]`), the message `garbage` is answered `[1,["Error",[{"text":"Exception raised: Yojson.Json_error(\"Line 1, bytes 0-7:\\nExpected '[' but found 'garbage'\")"}],400]]` instead of the string `"...\nMessage format must be [ id, [\"Request\", ... ] ]"`.
- **Cause:** the exception handler never resets `current_id`.
- **Fix:** reset `current_id := None` at the start of `on_message`.
- **Rust:** reproduced in `rust/crates/kamoha/src/mpi.rs` and `rust/crates/switchman/src/lib.rs` (`on_message`); pinned by the `stale_id` session of `kamoha_compare.py` and `bad-args` of `switchman_compare.py`. Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-146.md.

## UB-147: KappaSwitchman swaps the fwd and bwd radii of a local influence map (Low)

- **OCaml:** `core/KaSa_rep/type_interface/public_data.ml`: `local_influence_map_to_json` (line 659) destructures `(accuracy, total, bwd, fwd, origin, map)`, `local_influence_map_of_json` (line 718) returns `(accuracy, total, fwd, bwd, origin, map)`. KaSa (`export_to_json.ml` line 143) uses the `to_json` order and writes the radii right; `kasa_client.ml` (`get_local_influence_map`) decodes with `of_json` and `kappaswitchman_mpi.ml` (line 428) encodes with `to_json`.
- **Symptom:** `[3,["LOCAL_INFLUENCE_MAP","low",1,2,1,{"rule":0}]]` through `KappaSwitchman` answers `"fwd":2,"bwd":1` (KaSaAgent alone: `"fwd":1,"bwd":2`).
- **Cause:** the two functions disagree on the order of the two `int option` components.
- **Fix:** make `local_influence_map_of_json` return the `to_json` order (or use a record), and test the round trip with `fwd <> bwd`.
- **Rust:** reproduced in `rust/crates/switchman/src/lib.rs` (the `LOCAL_INFLUENCE_MAP` arm of `Switchman::directive` passes the `of_json` tuple positionally to `local_influence_map_to_json`); covered by the corpus sessions of `dev/oracle/switchman_compare.py` (`fwd` 1, `bwd` 2). Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-147.md.
