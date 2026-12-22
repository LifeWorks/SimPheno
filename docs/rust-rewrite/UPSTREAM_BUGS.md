# Upstream KappaTools bugs found during the Rust rewrite

Status: **all open; triaged 2026-12-22 (severity, affected outputs, Rust location, complete fix, fix order). Fix phase next.**

The rewrite reproduces OCaml KaSim bit for bit (PLAN.md, decision 2), so the
Rust port currently reproduces every bug below *on purpose*, and a
differential or unit test pins each one. Do not fix them piecemeal during
the rewrite: a fix changes results versus the OCaml oracle and breaks the
lockstep/golden comparisons that tell us the port is correct.

## GitHub issues

Every entry below has a GitHub issue in LifeWorks/SimPheno (label `upstream-bug` plus a severity label), created 2026-12-19 with the cause and a detailed fix plan; the mapping from UB id to issue is in `UPSTREAM_ISSUES.tsv`. The triage of 2026-12-22 merged the issues' corrections into the entries below (current line numbers, complete fixes, severities); where an entry and its issue disagree, the entry is newer (the issues listed as needing a text update have not been edited yet). Read both before fixing a bug. Close the issue in the commit that fixes it.

## How to fix (after the rewrite)

For each bug, in its own commit:

1. Fix the Rust code at the location given in the entry below.
2. Turn the pinning test into a test of the *correct* behaviour, keeping
   the repro input as a regression test.
3. The differential test against OCaml will now differ on the affected
   inputs. Register the difference in `dev/oracle/known_diffs/UB-<n>.json`
   (KNOWN_DIFFS.md): the gates then report those cases as `KNOWN(UB-n)`
   and still fail on any other difference. Trajectory-changing fixes
   (UB-1, UB-9, UB-18, ...) use a patched OCaml oracle instead.
4. Regenerate any golden outputs that change (for UB-1 and UB-2,
   trajectories can change; rerun the lockstep suite and record what moved).
5. Add a line to the deviations log (PLAN.md §"Deviations log") and set the
   entry's status here to **fixed in Rust** (with the commit).
6. Optionally report or fix upstream in OCaml (KappaTools). Decide this per
   bug; if OCaml is fixed too, the oracle can be rebuilt and the deviation
   removed.

Severity: **High** = silently wrong simulation or analysis results.
**Medium** = wrong numbers, or a hang or crash on some valid inputs.
**Low** = crash or bad message on invalid input, a latent bug, or a
performance issue. **Cosmetic** = no observable effect beyond naming or
text. "(latent)" = not reachable through the tools' normal use today.
Fix size: **S** = a few lines in one function; **M** = several functions
or files, or many known-diff/golden updates; **L** = design change or a
behaviour decision.

## Triage table

Counts: High 4, Medium 20, Low 102, Cosmetic 6, None 1. Columns: severity; tools and outputs affected; Rust location (crate/file and function; details and pinning test in the entry); fix size; related entries (fix together or in order).

| ID | Severity | Affects | Rust location | Size | Depends on / group |
|---|---|---|---|---|---|
| UB-1 | High | KaSim/agents trajectories (unary-rate rules) | `kappa-ds/val_map.rs ValMap::bal` | M | UB-9; ValMap |
| UB-2 | Low (latent) | none observable (I64 only from hand-crafted JSON) | `kappa-ds/nbr.rs tools_pow64` | S |  |
| UB-3 | Medium | all syntax-4 readers (KaSim/KaSa/KaDE/agents): hang | `kappa-grammar/lexer4.rs inline_comment` | S | UB-6,UB-5; comment lexing |
| UB-4 | Low | all syntax-4 readers: error message | `kappa-grammar/lexer4.rs token (integer)` | S | comment lexing |
| UB-5 | Low | syntax-3 readers: error message | `kappa-grammar/lexer3.rs inline_comment` | S | UB-3,UB-6; comment lexing |
| UB-6 | Low | all syntax-4 readers: model silently truncated | `kappa-grammar/lexer4.rs inline_comment (Eof)` | S | UB-3; comment lexing |
| UB-7 | Low | syntax-4 readers: error location | `kappa-grammar/parser4.rs site_internal:error` | S |  |
| UB-8 | Low (latent) | none (latent; KaSa Map_wrapper exposes it, no caller) | `kappa-ds/map.rs Map::union` | S | UB-18; SetMap; fixed in Rust |
| UB-9 | Low (perf) | KaSim perf (unary-rate rules); draws change on fix | `kappa-ds/val_map.rs ValMap::create` | S | UB-1; ValMap |
| UB-10 | Low | KaSaAgent / get_raw_ast error locations | `kappa-grammar/ast.rs parametric_agent_to_json/_of_json` | M | JSON round-trip |
| UB-11 | Medium | compile (KaSim/KaDE/agents): Stack overflow | `kappa-grammar/counters_compiler.rs add_incr/link_incr + lkappa_compiler.rs compil_of_ast` | M | UB-12; counters |
| UB-12 | Medium | compile (KaSim/KaDE/agents): internal error | `kappa-grammar/counters_compiler.rs compile_counter_in_raw_agent` | M | UB-11; counters |
| UB-13 | Low (latent) | none (Model.of_yojson contact map unused) | `kappa-terms/contact_map.rs of_yojson` | S | JSON round-trip |
| UB-14 | Medium | KaStor/KaStor agent crash on traces with radius rates; API clients | `kappa-terms/lkappa.rs rule_of_json` | S | UB-32; JSON round-trip |
| UB-15 | Medium | compile (KaSim/KaDE/agents): internal error | `kappa-terms/pattern_compiler.rs find_implicit_infos` | M |  |
| UB-16 | Low | KaSim $SPECIES_OF output file names | `kappa-grammar/lkappa_compiler.rs translate_clte_into_cgte` | S |  |
| UB-17 | Low (latent) | Model.of_yojson consumers (KaStor/API) embedding order | `kappa-terms/pattern.rs cc_of_yojson` | M | JSON round-trip |
| UB-18 | High | KaSim/agents trajectories (rules with >=2 multi-agent CCs that can overlap), $ADD/$DEL/$APPLY, $TRACK tests | `kappa-ds/set.rs Set::disjoint_union` | M | UB-8; SetMap; fixed in Rust |
| UB-19 | Low (latent) | none from valid models (snapshot/species on raw graphs) | `kappa-sitegraph/snapshot.rs counter_value` | S |  |
| UB-20 | Low | KaSim inputs.ka / compile dumps | `kappa-terms/kappa_printer.rs bool_expr` | S |  |
| UB-21 | Low | KaSim/agents negative-activity error text | `kappa-sim/rule_interpreter.rs Graph::store_activity` | S |  |
| UB-22 | Low | KaSim CLI stderr warnings | `kappa-sim/data.rs CounterWarning + kasim/outputs.rs counter_now` | M |  |
| UB-23 | Medium | KaSim CLI crash (exit 3), later effects lost | `kasim/outputs.rs Outputs::plot_now + kappa-sim state_interpreter PlotEntry` | S |  |
| UB-24 | Low | KaSim interactive / KaSimAgent SimulationIntervention | `kasim/evaluator.rs do_interactive_directives` | S |  |
| UB-25 | Medium | KaSimAgent dies; switchman/kappy client hangs | `kasim/agent/mod.rs select` | S | UB-26; agent robustness |
| UB-26 | Low | KaSimAgent dies on bad %def | `kasim/agent/facade.rs Facade::parse` | S | UB-25; agent robustness |
| UB-27 | Medium | KaSim/agents hang (time limit + alarm) | `kappa-sim/state_interpreter.rs perturbate_until_first_backtrack` | S | fuzzer hangs |
| UB-28 | Low | KaSim/agents OOM on $ADD inf | `kappa-sim/state_interpreter.rs IterRule arm` | S | fuzzer hangs |
| UB-29 | Low | KaSim (snapshot/inputs/cflow files) hang on open errors | `kasim/kappa_files.rs open_out_fresh + kappa-params/kappa_files.rs` | S | fuzzer hangs |
| UB-30 | Medium | KaSim/agents crash on valid model (created agents with counters) | `kappa-sitegraph/edges.rs Edges::remove_internal` (cause: UB-18) | L | UB-18; repro fixed with UB-18 in Rust |
| UB-31 | Low | KaStor (trace env decode); API model load | `kappa-terms/pattern.rs raw_find_ty+cc_of_yojson` | S | UB-32,UB-14; Model.of_yojson validation |
| UB-32 | Low | KaStor (trace env decode); API model load | `kappa-terms/model.rs Model::of_yojson` | M | UB-31,UB-14; Model.of_yojson validation |
| UB-33 | Low | KaStor (trace reader, CLI and agent RUN) | `kappa-trace/read.rs fold_trace` | M |  |
| UB-34 | Low | KaStor/KaSim stories: profiling.html + stdout | `kappa-params/story_profiling.rs close_event` | S | UB-64,UB-65; story profiling |
| UB-35 | Low (latent) | none (latent) | `kappa-logging/circular_buffers.rs CircularBuffer::clean` | S |  |
| UB-36 | Low (latent) | none (API log_info decode only) | `kappa-params/story_profiling.rs int_of_json` | S | error-text typos (UB-36,38,39) |
| UB-37 | Cosmetic (latent) | none | `kappa-params/exception_without_parameter.rs exn_to_json (already fixed-equivalent)` | S | UB-38; exception_without_parameter |
| UB-38 | Low | KaSa/KaStor/KaSim error text (rare) | `kappa-params/exception_without_parameter.rs stringlist_of_exception` | S | UB-37; exception_without_parameter |
| UB-39 | Low | KaStor client STORY decode (invalid input) | `kappa-logging/graph_json.rs linestyle_of_json` | S | error-text typos (UB-36,38,39) |
| UB-40 | Cosmetic (latent) | none (DOT output; no current caller) | `kappa-logging/graph_loggers.rs print_edge` | S |  |
| UB-41 | Low (latent) | none (latent; KaSa/KaStor storages) | `kappa-toolset/int_storage.rs IntStorageImperatif::expand_and_copy` | S | UB-42,UB-43,UB-44,UB-45; Int_storage |
| UB-42 | Low (latent) | none known (KaSa storages) | `kappa-toolset/int_storage.rs IntStorageImperatif::fold2` | S | UB-41,UB-43,UB-44,UB-45; Int_storage |
| UB-43 | Low (latent) | none known (KaSa error log) | `kappa-toolset/int_storage.rs QuickKeyList::free` | S | UB-44,UB-45; Int_storage |
| UB-44 | Low (latent) | none known (KaSa error log) | `kappa-toolset/int_storage.rs QuickKeyList::fold_with_interruption` | S | UB-45,UB-43; Int_storage |
| UB-45 | Low (latent) | none known (KaSa log order) | `kappa-toolset/int_storage.rs QuickKeyList::for_all+fold_with_interruption` | S | UB-44,UB-43; Int_storage |
| UB-46 | Low (latent) | none known (KaSa) | `kappa-toolset/map_wrapper.rs map::remove` | S | UB-47,UB-48,UB-49; SetMap/Map_wrapper |
| UB-47 | Low (latent) | none (KaSa contact map, invariant holds) | `kappa-toolset/map_wrapper.rs set::diff` | S | UB-46,UB-48,UB-49; SetMap/Map_wrapper |
| UB-48 | Low (latent) | none (KaSa error log) | `kappa-toolset/map_wrapper.rs map2_with_logs` | S | UB-46,UB-47,UB-49; SetMap/Map_wrapper |
| UB-49 | Low (latent) | none (unused functor) | `kappa-toolset/map_wrapper.rs proj2::proj2+proj2_monadic` | S | UB-46,UB-47,UB-48; SetMap/Map_wrapper |
| UB-50 | Low (latent) | none | `kappa-toolset/dictionary.rs Dictionary::unsafe_allocate` | S |  |
| UB-51 | Low (unverified; possibly Medium) | KaSa reachability (rule preconditions) — unmeasured | `kappa-toolset/misc_sa.rs inter_list` | S/M |  |
| UB-52 | Low (latent) | none (unreachable) | `kappa-toolset/working_list.rs pop` | S |  |
| UB-53 | Low | KaStor --strong stories | `kappa-cflow/blackboard_generation.rs add_step_strong (created-agents block)` | M | UB-55,UB-56,UB-54,UB-57,UB-58; add_step_strong (UB-53..58), step 2 |
| UB-54 | Low | KaStor --strong (labels; stories only on collision) | `kappa-cflow/blackboard_generation.rs add_step_strong (created-agents block)` | S | UB-57,UB-53; add_step_strong (UB-53..58), step 1 |
| UB-55 | Low | KaStor --strong stories | `kappa-cflow/blackboard_generation.rs add_step_strong (substitution loop)` | M | UB-53,UB-56,UB-58; add_step_strong (UB-53..58), step 2 |
| UB-56 | Low | KaStor --strong (blackboard size; stories unchanged expected) | `kappa-cflow/blackboard_generation.rs handle_side_effects (double_cons)` | S | UB-55,UB-53; add_step_strong (UB-53..58), step 2 |
| UB-57 | Low (latent) | none (latent; KaStor --strong) | `kappa-cflow/blackboard_generation.rs add_step_strong (created-agents + rigid block)` | S | UB-54,UB-53; add_step_strong (UB-53..58), step 1 |
| UB-58 | Low (reconsider Medium after measurement) | KaStor --weak/--strong stories, order, stats | `kappa-cflow/blackboard_generation.rs finalize` | M | UB-53,UB-55,UB-56,UB-59; add_step_strong (UB-53..58), step 3 |
| UB-59 | Low (latent) | none in stories (debug counters) | `kappa-cflow/blackboard.rs import_preblackboard` | S | UB-58; cflow blackboard |
| UB-60 | Low (latent) | none (debug printer) | `kappa-cflow/blackboard.rs print_blackboard` | S | cflow blackboard |
| UB-61 | High | KaStor/KaSim stories (story files, *_Summary.dat, Same_as) | `kappa-cflow/dag.rs BucketTable::aux_outer` | M | UB-62; Dag BucketTable story table |
| UB-62 | Medium | KaStor/KaSim stories (duplicate stories, occurrence counts) | `kappa-cflow/dag.rs BucketTable::aux_outer` | M | UB-61; Dag BucketTable story table |
| UB-63 | Low | KaStor/KaSim *_Summary.dat depth column (probably latent) | `kappa-cflow/causal.rs depth_and_size_of_event` | S | cflow causal |
| UB-64 | Low (latent) | story profiling output only | `kappa-cflow/dag.rs graph_of_grid` | S | UB-65,UB-34; story profiling bookkeeping |
| UB-65 | Low | story profiling output (profiling.html) | `kappa-cflow/causal.rs fold_over_causal_past_of_obs` | S | UB-64,UB-34; story profiling bookkeeping |
| UB-66 | Low (latent) | none (after fix: KaStor/KaSim stdout stats line for >300-node grids) | `kappa-cflow/graph_closure.rs closure_bottom_up_with_fold+ticker` | S | cflow graph closure |
| UB-67 | Low | KaStor/KaSim weak/strong stories on traces using uncreated agents | `kappa-cflow/pseudo_inverse.rs cut` | M | cflow pseudo-inverse |
| UB-68 | Low | KaStor/KaSim on non-KaSim traces (crash) | `kappa-cflow/kappa_instantiation.rs convert_init` | S | cflow trace init split |
| UB-69 | None (not a bug) | none | `kappa-cflow/po_cut.rs cut_step` | S | cflow po_cut |
| UB-70 | Low (latent) | none (all-stories mode compiled out) | `kappa-cflow/generic_branch_and_cut_solver.rs iter` | S | UB-71; cflow solver |
| UB-71 | Low (latent) | none (debug .sxw dump names only) | `kappa-cflow/generic_branch_and_cut_solver.rs compress` | S | UB-70; cflow solver |
| UB-72 | Low | KaStor/KaSim story error log (error situations only) | `kappa-cflow/propagation_heuristics.rs next_choice` | S | UB-73,UB-74; propagation_heuristics |
| UB-73 | Low (latent) | none | `kappa-cflow/propagation_heuristics.rs next_choice; generic_branch_and_cut_solver.rs iter` | S | UB-72,UB-74; propagation_heuristics |
| UB-74 | Low (latent) | none (debug traces compiled out) | `kappa-cflow/propagation_heuristics.rs propagate_down/up debug_block!` | S | UB-72,UB-73; propagation_heuristics |
| UB-75 | Low | KaStor/KaSim stdout (extra alpha-conversion lines), profiling | `kappa-cflow/utilities.rs lift_to_care_about_ambiguities` | M | UB-76; utilities ambiguity |
| UB-76 | Low (latent) | none | `kappa-cflow/utilities.rs transform_trace_gen, make_unambiguous` | S | UB-75; utilities ambiguity |
| UB-77 | Low | KaStor CLI (-format bad value, --help) | `kastor/lib.rs parse` | S | UB-78; KaStor CLI texts |
| UB-78 | Low | KaStor CLI; --delimiter errors of all agents | `kastor/lib.rs parse; kamoha/cli.rs; kasim/agent/mod.rs` | S | UB-77; KaStor CLI texts |
| UB-79 | Low | KaStor agent mode (CONFIG/RUN replies, stderr) | `kappa-cflow/kastor_mpi.rs OnMessage::handle` | M | KaStor agent protocol |
| UB-80 | Low (latent) | none (Build_graph with cckappa_only=false unused) | `kappa-kasa/frontend/ckappa_sig.rs add_agent` | S | UB-81; Ckappa_sig mixture helpers |
| UB-81 | Low (latent) | none (add_counter unused) | `kappa-kasa/frontend/ckappa_sig.rs has_counter` | S | UB-80; Ckappa_sig mixture helpers |
| UB-82 | Low (latent) | none (both symbols empty) | `kappa-kasa/frontend/print_ckappa.rs print_counter` | S | KaSa printers |
| UB-83 | Low | KaSa influence map of edit-notation models; --debugging-mode prefix= | `kappa-kasa/frontend/prepreprocess.rs translate_rule (Edit arm)` | M | UB-103; KaSa rule prefix |
| UB-90 | Low (latent) | none (caller commented out) | `kappa-kasa/frontend/print_handler.rs gexf_of_contact_map` | S | KaSa printers |
| UB-100 | Low (latent in default runs) | KaSa reachability (dead rules) / influence map for implicit-signature models with unscanned states; F5 c_compil | `kappa-kasa/frontend/preprocess.rs translate_view` | S | UB-104,UB-107,UB-108,UB-101; KaSa dead agents/states |
| UB-101 | Low (latent) | none | `kappa-kasa/frontend/preprocess.rs set_released_sites` | S | UB-100; KaSa preprocess |
| UB-102 | Low | KaSa --debugging-mode compiled-rule dump | `kappa-kasa/frontend/print_cckappa.rs print_removed_counters` | S | KaSa printers |
| UB-103 | Low (latent) | none | `kappa-kasa/influence_map/quark.rs clean_bound_modif` | S | UB-83; KaSa rule prefix |
| UB-104 | Low (latent) | none in KaSa runs (dead_agent quarks, dead_agent** dump) | `kappa-kasa/influence_map/quark.rs scan_rule` | S | UB-100,UB-105,UB-107; KaSa dead agents/states |
| UB-105 | Low | KaSa influence map (all accuracies), --debugging-mode quark dump, agent INFLUENCE_MAP | `kappa-kasa/influence_map/quark.rs scan_var` | M | UB-106,UB-104; influence-map |
| UB-106 | Low (latent) | KaSa error log (Medium/High influence map) | `kappa-kasa/influence_map/algebraic_construction.rs filter_influence,filter_influence_high` | S | UB-105,UB-107,UB-108; error-log-drop (UB-110,115,125,133,134) |
| UB-107 | Low | KaSa Medium influence map (default): crash; agent INFLUENCE_MAP | `kappa-kasa/influence_map/algebraic_construction.rs check,check_interface` | S | UB-108; algebraic_construction |
| UB-108 | Low | KaSa Medium influence map outputs, bidirectional/local maps | `kappa-kasa/influence_map/algebraic_construction.rs check_interface` | S | UB-107,UB-104; algebraic_construction |
| UB-109 | Low | KaSaAgent/KappaSwitchman local influence map API only | `kappa-kasa/influence_map/local_influence_map.rs visit` | S | influence-map |
| UB-110 | Low (latent) | KaSa error log with ODE/stochastic flow + --debugging-mode | `kappa-kasa/flow/ode_fragmentation.rs scan_rule_set; reachability_analysis/stochastic_classes.rs stochastic_classes` | S | error-log-drop |
| UB-111 | Low (latent) | none (library mvbdu_width) | `kappa-mvbdu/mvbdu_algebra.rs width` | S | UB-112,UB-113; unused-mvbdu-helpers |
| UB-112 | Low (latent) | none (library mvbdu_height) | `kappa-mvbdu/mvbdu_algebra.rs height` | S | UB-111,UB-113; unused-mvbdu-helpers |
| UB-113 | Low (latent) | none (library) | `kappa-mvbdu/mvbdu_wrapper.rs make::build_reverse_sorted_renaming_list` | S | UB-111,UB-112; unused-mvbdu-helpers |
| UB-114 | Low (latent) | none (field never read) | `kappa-reachability/bdu_static_views.rs collect_proj_bdu_test_restriction_pattern` | S |  |
| UB-115 | Low (latent) | KaSa error log on internal errors only | `kappa-reachability/covering_classes_main.rs clean_classes,site_covering_classes,scan_rule_set_remanent` | S | error-log-drop |
| UB-116 | Medium (latent) | KaSa reachability via stale handlers (UB-126/128/131); mvbdu library | `kappa-mvbdu/boolean_mvbdu.rs Handler/MemoTables; mvbdu_algebra.rs project_keep_only` | L | UB-126,UB-128,UB-131; stale-handler (UB-116,126,128,131) |
| UB-117 | Medium (latent) | potential KaSa hang (mi counters); none observed | `kappa-numerical/matrices.rs MatInner::merge` | S | UB-119; numerical |
| UB-118 | Cosmetic | KaSa stdout with --counters-accuracy oct/octo + reachability verbosity High/Full | `kappa-numerical/octo.rs affiche_mat` | S |  |
| UB-119 | Low | KaSa reachability counter bounds (mi), less precise | `kappa-numerical/mat_inter.rs solve_inf_inner` | S | UB-117; numerical |
| UB-120 | Medium | KaSa reachability output (site-across-bonds relations) with --no-views-domain | `kappa-reachability/site_across_bonds_domain.rs get_state_of_site_in_postcondition_gen` | S | UB-124; site-across-bonds |
| UB-121 | Low | KaSa reachability cost; iteration traces at high verbosity | `kappa-reachability/site_across_bonds_domain.rs scan_rule` | S | UB-122,UB-124; site-across-bonds partition maps |
| UB-122 | Cosmetic | none | `kappa-reachability/site_across_bonds_domain.rs scan_rules` | S | UB-121,UB-124; site-across-bonds partition maps |
| UB-123 | Low | KaSa stdout with --compute-local-traces/--compute-separating-transitions + --add-singular-* | `kappa-reachability/agent_trace.rs distrib_list` | S | UB-124; agent_trace |
| UB-124 | Cosmetic | (c) KaSa error-log text only | `kappa-reachability/agent_trace.rs agent_trace; site_across_bonds_domain_static.rs collect_rule_partition_aux; site_across_bonds_domain.rs apply_rule_modified_explicity_gen` | S | UB-120,UB-121,UB-122,UB-123; site-across-bonds / agent_trace |
| UB-125 | Low | KaSa error log with High/Full influence map; agent replies | `kasa/export.rs compute_high_res_internal_influence_map` | S | error-log-drop |
| UB-126 | Low (latent) | mvbdu ids in --debugging-mode traces; stale-handler hazard | `kappa-reachability/agents_domain.rs print` | S | UB-116; stale-handler |
| UB-127 | Low (latent) | KaSaAgent/KappaSwitchman POLYMERS replies, Export_to_json | `kasa/export_api.rs translate_scc_decomposition` | S | UB-138 |
| UB-128 | Medium | KaSa backdoor dumps (nbr-scc/average-scc/constraints/influences), --debugging-mode trace | `kasa/export.rs with_dropped_state; kasa/lib.rs backdoor section` | S | UB-116; stale-handler |
| UB-129 | Low | KaSa (debug trace only) | `kappa-reachability/side_effects_domain.rs apply_one_side_effect` | S | mvbdu-trace |
| UB-130 | Low | KaSa reachability (pairs of bonds) | `kappa-reachability/parallel_bonds.rs apply_gen` | S | parallel_bonds(130-132) |
| UB-131 | Low (latent) | KaSa reachability (debug trace, cost) | `kappa-reachability/parallel_bonds.rs ParallelBondsDomain::apply_rule` | S | parallel_bonds(130-132); stale-mvbdu-handler(116/126/128/131, DV-3) |
| UB-132 | Cosmetic | none | `kappa-reachability/parallel_bonds.rs can_we_prove_this_is_not_the_first_application` | S | parallel_bonds(130-132) |
| UB-133 | Low (latent) | KaSa error report | `kappa-reachability/views_domain.rs smash_map` | S | views-errors(115/133/134) |
| UB-134 | Low (latent) | KaSa error report | `kappa-reachability/views_domain.rs enable_aux/reach_aux` | M | views-errors(115/133/134) |
| UB-135 | Medium | KaSa --compute-symmetries; KaDE --with-symmetries | `kappa-symmetries/affine_combinations.rs apply_2` | S | symmetries(135/136) |
| UB-136 | Low | KaSa/KaDE symmetries trace, cost | `kappa-symmetries/lkappa_group_action.rs check_orbit + symmetries.rs refine_with_rules::check` | S | symmetries(135/136) |
| UB-137 | Low | KaDE printed rule names | `kappa-symmetries/kade_backend.rs utils::print_binding_type_symbol` | S |  |
| UB-138 | Low (latent) | none (latent; KaSa JSON state) | `kappa-kasa/remanent_state_json.rs to_json/of_json` | M | UB-127; scc-json(127/138) |
| UB-139 | Low | KaSa sanity test only | `kappa-kasa/counting_enumerating_species/int_inf.rs bi_n_n_plus_1_divided_by_2` | S |  |
| UB-140 | Medium | KaSa --compute-symmetries; KaDE | `kappa-terms/instantiation.rs with_smart_map_depth_limit (DV-4; kasa/export_sym.rs, kade/odes.rs)` | M | DV-4 |
| UB-141 | Medium | KaSa reachability (counters) | `kappa-params/remanent_parameters.rs counter_domain match` | S |  |
| UB-142 | High | KaDE ODE files (all backends) | `kappa-odes/alg_expr_extra.rs simplify_div/simplify_gen` | S | fixed in Rust (7c8b2aa5a) |
| UB-143 | Medium | KaDE (crash) | `kade/odes.rs add_reaction (poison)` | S |  |
| UB-144 | Medium | KaMoHa, KappaSwitchman | `kamoha/kfiles.rs DynArr::slot, Catalog::put/file_move` | S | UB-145; kfiles(144/145); DV-5 |
| UB-145 | Low | KaMoHa, KappaSwitchman | `kamoha/kfiles.rs Catalog::put/file_move` | S | UB-144; kfiles(144/145) |
| UB-146 | Low | KaMoHa, KappaSwitchman | `kamoha/mpi.rs Agent::on_message; switchman/lib.rs Switchman::on_message` | S | agents-mpi |
| UB-147 | Low | KappaSwitchman | `kappa-kasa/public_data_json.rs local_influence_map_of_json (switchman/lib.rs directive)` | S |  |
| UB-148 | Medium | KaDE DOTNET observable groups | `kappa-odes/lin_comb.rs of_expr (Div arm)` | S | UB-142; KaDE expressions; fixed in Rust |

## Proposed fix order

High first, then Medium, then Low; bugs that touch the same code are fixed
together (one commit per group, or in the order given inside a group). Before
the first fix: the known-diff mechanism of the gates is in place
(`dev/oracle/known_diffs.py`, KNOWN_DIFFS.md); "patched oracle" below means
a fix that changes trajectories, stories or fixpoints, so the comparison is
made against an OCaml oracle with the same fix applied rather than with
per-artifact rules.

**High**

1. UB-142 (KaDE `Alg_expr_extra.simplify`): output-only, S; a known-diff
   hook recomputes the corrected expressions. Good first use of the
   mechanism.
2. UB-18, with UB-8 (`SetMap`): reproduced with the model of the entry
   (2026-12-22); fixed in Rust (2026-12-22, patched KaSim oracle; reach
   measured as unpatched vs patched OCaml: 0 integration/lockstep/examples
   cases, 2 of 1500 kafuzz models; see the entry).
3. UB-1 with UB-9 (`ValMap`): one commit, trajectory-changing (patched
   oracle); measure the bias on the integration models.
4. UB-61, then UB-62 (`Dag` story table): stories and `*_Summary.dat`;
   check that BucketTable agrees with ListTable in `stories_match`.

**Medium** (grouped by code)

5. Syntax-4/3 lexers: UB-3 with UB-6, UB-5, UB-4 (and UB-7 in the parser).
6. Counters compiler: UB-11 with UB-12. (UB-30: its repro is a UB-18
   case, fixed with UB-18; see the entry.)
7. `Pattern_compiler.find_implicit_infos`: UB-15.
8. Model/trace JSON: UB-14, then UB-31 and UB-32 (Low, same readers),
   UB-10, UB-13, UB-17.
9. KaSim run-time crashes and hangs: UB-23, UB-27, then UB-28, UB-29 (Low);
   the kafuzz "OCaml and Rust hang" skips become patched-oracle comparisons.
10. KaSimAgent: UB-25 with UB-26.
11. KaSa options: UB-141.
12. KaSa site-across-bonds domain: UB-120, with UB-121, UB-122, UB-124 (same
    file; Low/Cosmetic).
13. KaSa stale mvbdu handlers: UB-128, UB-126, UB-131, then UB-116 (L: memo
    tables vs handler generations; rewrite or close DV-3).
14. Numerical domains: UB-117 with UB-119.
15. Symmetries: UB-135, then UB-136 (the per-call copy of `to_be_checked`
    is part of the fix) and UB-137 (KaDE printer).
16. KaDE: UB-143.
17. KaMoHa/KappaSwitchman: UB-144 with UB-145 (drop the negative-position
    part of DV-5), then UB-146 and UB-147 (Low, same agents).
18. UB-140 (`List_util.smart_map`): drop DV-4 in KaSa and KaDE.

**Low and Cosmetic** (grouped by code; any order between groups)

19. Story compression, in this order: UB-54 + UB-57; UB-53 + UB-55 + UB-56
    (they mask each other); UB-58 (measure moved stories; may become
    Medium); UB-59; UB-60. Then UB-63, UB-67, UB-68, UB-75 + UB-76,
    UB-70 + UB-71, UB-72 + UB-73 + UB-74, UB-34 + UB-64 + UB-65 (profiling),
    UB-66, UB-33, UB-77 + UB-78, UB-79 (needs a protocol decision).
20. KaSa front end: UB-100 + UB-101 (same file), UB-104, UB-80 + UB-81,
    UB-83 + UB-103, UB-82, UB-90, UB-102.
21. KaSa influence map: UB-105 + UB-106 + UB-107 + UB-108, UB-109, UB-110,
    UB-125.
22. KaSa reachability, remaining: UB-130 + UB-132 (Parallel_bonds), UB-129,
    UB-133 + UB-134 + UB-115 (error logs), UB-114, UB-123, UB-118, UB-127 +
    UB-138 (SCC JSON), UB-139.
23. mvbdu helpers: UB-111 + UB-112 + UB-113.
24. KaSim / grammar texts and printers: UB-16, UB-20, UB-21, UB-22, UB-24,
    UB-2.
25. Library code (latent): UB-41..UB-45 (`Int_storage`), UB-46..UB-49 and
    UB-8 if not done (`SetMap`/`Map_wrapper`), UB-35, UB-50, UB-51 (measure
    first: may be Medium), UB-52, UB-19.
26. Parameters/logging texts: UB-36 + UB-38 + UB-39, UB-37, UB-40.

UB-69 is not a bug: only the clarification described in its entry (no
known diff).

---

## UB-1: `ValMap` weight drift in double rotations (High)

- **Severity:** High — silently biased sampling and unary activities in simulation (unchanged).
- **Affects:** KaSim trajectories/plot (and KaSimAgent/KaMoHa simulations) of every model with a unary-rate rule (`@ k {k_un}`): `ValMap.total` gives the unary activity, `ValMap.random` picks the connected component.
- **OCaml:** `core/dataStructures/valMap.ml` (`bal`): left-right double rotation lines 50–60 (wrong accumulator line 56: `Int64.sub acc_l acc_lrr`), right-left double rotation lines 72–82 (wrong accumulator line 81: `Int64.sub acc_r acc_rll`). Used by `core/simulation/generic_rule_interpreter.ml`: `compute_unary_number` (lines 292–328, `ValMap.add`/`remove`/`total`, called from `unary_rule_update`, line 940) and `pick_a_unary_rule_instance` (lines 330–364, `ValMap.random` at line 344).
- **Symptom:** after some insertions, per-node accumulated weights are wrong. Minimal repro: insert, in this order, `8:10 40:10 46:100 22:100 13:1 9:1 30:100 50:10 26:100 37:10 16:1 42:10`. Key 22 ends with weight 0 and key 40 with 110 (total still 453). Key 22 can then never be drawn and key 40 is drawn 11× too often. The total becomes wrong once a key with a drifted weight is removed or updated.
- **Observed in simulation (Phase 4b):** `simulation/mixture_and_intervention`: after event 288 the unary activity of rule 0 is 723 × rate, but the exact count of rectangular instances is 724. Rust reproduces it (identical trace); `--check-invariants` accepts this value explicitly (`rust/crates/kappa-sim/src/invariants.rs`, lines ~22, ~243, ~272).
- **Cause:** each node stores `acc` = subtree weight sum, a node's own weight is `acc - accval l - accval r`. In a double rotation the demoted node gets `acc_l - acc_lrr` (resp. `acc_r - acc_rll`), which still contains the weight of the promoted node `lrv` (resp. `rlv`); the promoted node is left with weight 0.
- **Rust:** `rust/crates/kappa-ds/src/val_map.rs` (`ValMap::bal`, ~lines 105–160). Pinned by `val_map::tests::ocaml_double_rotation_weight_drift_is_reproduced` (~line 318) and the `ValMap` differential test `rust/crates/kappa-ds/tests/oracle_collections.rs`.
- **Fix:** never derive an accumulator by subtraction. Take each node's own weight (`weight l`, `weight lr` / `weight r`, `weight rl`) before rotating and rebuild with `node l k w r = create l k (accval l + w + accval r) r` (full code in issue #1). Rust: same rewrite in `ValMap::bal`; turn the pinning test into "22→100, 40→10", add a property test of `acc = accval l + weight + accval r`, `weight >= 0`; remove the UB-1 exception in `kappa-sim/src/invariants.rs`. Gate impact: `oracle_collections` (ValMap shapes/draws), `lockstep_tier_a`/`integration_compare.sh` on every model with unary rates (e.g. `simulation/mixture_and_intervention`) show known diffs; goldens to regenerate. Measure the bias (fixed vs unfixed draw distributions) before switching.
- **Fix size:** M. **Depends on / group:** UB-9 (same structure; fix and regenerate goldens once).

## UB-2: `Tools.pow64` computes the wrong power (Low, latent)

- **Severity:** Low (latent) — changed from Medium: `I64` values are only produced by `Nbr.of_yojson` on a JSON *string* holding an integer, and the tools only write such strings for values that are already `I64` (`Nbr.to_yojson`). Text models, `-var` (`Nbr.of_string` gives `I`/`F`) and `-load-sim` (Marshal) never create `I64`, so no current input path reaches `pow64` except hand-crafted JSON.
- **Affects:** none observable with tool-generated inputs; a client sending AST/model JSON with string integers would get wrong `^` results (KaSim/agents algebraic expressions).
- **OCaml:** `core/dataStructures/tools.ml` lines 85–95 (`pow64`); called from `core/dataStructures/nbr.ml` `pos_pow` (lines 119–120, `~op_i64:Tools.pow64`), `pow` (line 122), `Operator.POW` (line 214). `I64` source: `Nbr.of_yojson` lines 180–188.
- **Symptom:** `Nbr.pow (I64 3L) (I64 2L) = I64 3L` (should be 9): result is `x^(bit-reverse of n)`; bit-palindromic exponents (1, 3, 5, 7, 9, 15, ...) are right by accident.
- **Cause:** bits scanned low to high, but the accumulator is squared (left-to-right square-and-multiply rule). `Tools.pow` (int, lines 14–26) is correct.
- **Rust:** `rust/crates/kappa-ds/src/nbr.rs` (`tools_pow64`, ~line 135). Pinned by `nbr::tests::pow64_quirk` (~line 428) and `rust/crates/kappa-ds/tests/oracle_nbr.rs` (`pow` operator).
- **Fix:** `let rec aux base k accu = if k = 0L then accu else aux (Int64.mul base base) (div2 k) (if Int64.logand k 1L = 0L then accu else Int64.mul base accu) in aux x n 1L` (keep `Int64` wrap-around). Rust: same loop in `tools_pow64`; turn `pow64_quirk` into a test of exponents 0..64. Gate impact: `oracle_nbr.rs` `pow` cases on `I64` with non-palindromic exponents become known diffs; no lockstep/integration diff expected.
- **Fix size:** S. **Depends on / group:** none.

## UB-3: KaSim hangs on `/* "" */` in syntax 4 (Medium)

- **Severity:** Medium — infinite loop (no output, no stack overflow) on a comment content that is otherwise harmless (unchanged).
- **Affects:** every syntax-4 reader: KaSim (default syntax), KaSa, KaDE, KaSimAgent/KaSaAgent/KaMoHa parse requests.
- **OCaml:** `core/grammar/klexer4.mll` lines 158–177 (rule `inline_comment`; the empty-matching first case is line 159, string rules lines 168–174); entered from `token` on `/*` (line 36).
- **Repro:** a model containing `/* "" */`: `KaSim model.ka` never terminates (exit 124 under `timeout`; checked on KaSim and the oracle). By the same rules (derived, not run one by one) also: a `"` followed by `"`, newline or EOF inside a comment; `*""`/`/""`; a file ending in an unclosed comment whose last char is `*` or `/`.
- **Cause:** the string rules need ≥1 char (`'"' [^'\n' '"']+ '"'`), so `""` matches none of them; the first rule `([^'\n' '*' '"' '/'] *)` matches the *empty* string and its action re-enters `inline_comment` at the same position (tail call, loops forever).
- **Rust:** `rust/crates/kappa-grammar/src/lexer4.rs` (`inline_comment`, ~line 333; returns `LexError::Diverges` at ~line 389 where OCaml loops). Pinned by `rust/crates/kappa-grammar/tests/oracle_lexer.rs` and `oracle_parse.rs` (every `Diverges` checked against OCaml with a timeout).
- **Fix:** OCaml: first rule `+` instead of `*`; both string rules `[^'\n' '"']*` (accept `""`); add a final catch-all `| _ as c { inline_comment (String.make 1 c :: acc) lexbuf }` (full rule set in issue #3). Rust: same rule changes in `lexer4::inline_comment`, drop `LexError::Diverges`. Gate impact: fuzz cases where OCaml times out in `oracle_lexer`/`oracle_parse` become known diffs (Rust terminates); no corpus golden changes.
- **Fix size:** S. **Depends on / group:** UB-6 (same rule; fix together), UB-5 (syntax-3 counterpart).

## UB-4: integer literal ≥ 2^62 crashes syntax 4 (Low)

- **Severity:** Low — uncaught exception without location on an out-of-range literal (unchanged).
- **Affects:** all syntax-4 readers (KaSim, KaSa, KaDE, agents): error text/exit path only.
- **OCaml:** `core/grammar/klexer4.mll` line 68 (`token`): `| integer as n { INT (int_of_string n) }`. Syntax 3 handles it in `core/grammar/kappaLexer.mll` lines 115–119 (`"... is a incorrect integer"` with a location).
- **Repro:** `%var: x 99999999999999999999` with `-syntax 4`: uncaught `Failure("int_of_string")`, no location.
- **Rust:** `rust/crates/kappa-grammar/src/lexer4.rs` (`token`, integer case ~line 236) maps the overflow to `LexError::Failure`, reported as an escaped exception like OCaml. Covered by `rust/crates/kappa-grammar/tests/oracle_lexer.rs` / `oracle_parse.rs`.
- **Fix:** `| integer as n { try INT (int_of_string n) with Failure _ -> raise (ExceptionDefn.Syntax_Error (n ^ " is an incorrect integer", Loc.of_pos (Lexing.lexeme_start_p lexbuf) (Lexing.lexeme_end_p lexbuf))) }` (optionally fix "a incorrect" in syntax 3 too, changing its message). Rust: same located `Syntax_Error` in the integer case of `lexer4::token`. Gate impact: fuzz inputs with huge literals in `oracle_lexer`/`oracle_parse` become known diffs; no golden changes (unless the syntax-3 typo is fixed and an expected-error golden contains it).
- **Fix size:** S. **Depends on / group:** lexer group (UB-3, UB-5, UB-6).

## UB-5: unterminated `/*` crashes syntax 3 (Low)

- **Severity:** Low — uncaught `Failure` instead of a located syntax error, invalid input only (unchanged).
- **Affects:** syntax-3 readers (`KaSim -syntax 3`, KaSa/KaDE with syntax 3): error message/exit path.
- **OCaml:** `core/grammar/kappaLexer.mll` lines 187–194 (rule `inline_comment`, no `eof` case); entered from `token` on `/*` (line 114). Only `Syntax_Error` is caught by `KappaLexer.compile` (line 196 on).
- **Repro:** a syntax-3 file ending inside `/* never closed`: uncaught `Failure("lexing: empty token")` (checked with the oracle).
- **Rust:** `rust/crates/kappa-grammar/src/lexer3.rs` (`inline_comment`, ~line 379; returns `LexError::Failure("lexing: empty token")` at ~lines 384/401). Covered by `rust/crates/kappa-grammar/tests/oracle_lexer.rs` / `oracle_parse.rs`.
- **Fix:** thread the comment start position (`inline_comment start`, from `token`: `inline_comment (Lexing.lexeme_start_p lexbuf) lexbuf`) and add `| eof { raise (ExceptionDefn.Syntax_Error ("Unterminated comment", Loc.of_pos start (Lexing.lexeme_end_p lexbuf))) }`; nested `/*` passes its own start. Check `read_label` (used for `"` inside the comment) for the same EOF problem. Rust: same in `lexer3::inline_comment`. Gate impact: unterminated-comment fuzz cases become known diffs; no golden change.
- **Fix size:** S. **Depends on / group:** lexer group (UB-3, UB-6).

## UB-6: unterminated `/*` swallows the rest of a syntax-4 file (Low)

- **Severity:** Low — invalid input silently accepted (everything after `/*` ignored, model still runs) (unchanged; borderline Medium since the run silently uses a truncated model).
- **Affects:** all syntax-4 readers (KaSim, KaSa, KaDE, agents): the model that is simulated/analysed.
- **OCaml:** `core/grammar/klexer4.mll` line 166 (`inline_comment`): `| eof { String.concat "" (List.rev acc) }`; entered from `token` line 36 and the nested case lines 175–176.
- **Repro:** `%init: 10 A()` followed by `/* never closed` and more instructions: parses successfully, everything after `/*` is ignored (checked with the oracle).
- **Rust:** `rust/crates/kappa-grammar/src/lexer4.rs` (`inline_comment`, `C::Eof` handled like `*/` at ~line 404). Covered by `oracle_lexer.rs` / `oracle_parse.rs`.
- **Fix:** pass the start position from `token` (`COMMENT (inline_comment (Lexing.lexeme_start_p lexbuf) [] lexbuf)`) and raise `Syntax_Error ("Unterminated comment", Loc.of_pos start (Lexing.lexeme_end_p lexbuf))` on `eof`; in the nested case bind the inner result with `let` before recursing (the current code relies on right-to-left evaluation). Softer alternative: warn located at `/*`. Rust: same in `lexer4::inline_comment`. Gate impact: fuzz inputs with an unclosed comment in `oracle_lexer`/`oracle_parse` become known diffs; check the corpus for files ending inside a comment (none expected).
- **Fix size:** S. **Depends on / group:** UB-3 (same rule, fix together), UB-5.

## UB-7: stale error location in `site_internal` recovery (Low)

- **Severity:** Low — wrong location on a syntax error (invalid input); in long-lived processes it depends on history (unchanged).
- **Affects:** syntax-4 readers (KaSim, KaSa, KaDE, agents): location printed with "invalid internal state or missing '}'".
- **OCaml:** `core/grammar/kparser4.mly` lines 123–127 (`site_internal`), line 127: `| error { raise (Syntax_Error ("invalid internal state or missing '}'", rhs_pos 3)) }` in a one-symbol production (`rhs_pos` defined lines 13–14). Reached from the agent/site rules with `OP_CUR annoted site_internal` (lines 162 on).
- **Symptom:** `rhs_pos 3` reads two slots above the stack top of the global `Parsing.env`: whatever deeper reductions earlier in this parse, a previous parse in the same process, or `dummy_pos` left there. E.g. `%agent: A(x{1})` (derived from the grammar).
- **Rust:** `rust/crates/kappa-grammar/src/parser4.rs` (arm `"site_internal: error"`, ~line 509, `rhs_pos(env, 3)`); the engine keeps a persistent env per `parse_files` call and sets `Env::stale_read` (`rust/crates/kappa-grammar/src/engine.rs`, ~lines 92–155). `rust/crates/kappa-grammar/tests/oracle_parse.rs` compares those cases against a freshly spawned oracle (140 of the 2000 fuzz cases).
- **Fix:** `rhs_pos 1` (the `error` token) or `Loc.of_pos (Parsing.symbol_start_pos ()) (Parsing.symbol_end_pos ())`; audit every `rhs_pos`/`start_pos`/`end_pos` index against production length in `kparser4.mly` and `kappaParser.mly`. Rust: `rhs_pos(env, 1)` in that arm, then drop `stale_read` if nothing else sets it. Gate impact: the stale-read fuzz cases in `oracle_parse.rs` become known (location-only) diffs; no golden change unless an expected-error file has this message.
- **Fix size:** S. **Depends on / group:** none.

## UB-8: `SetMap.Map.union` uses the wrong key (Low, latent)

- **Status:** **Fixed in Rust (2026-12-22, with UB-18)**; OCaml unchanged. `Map::union` (kappa-ds/map.rs) rebuilds the `else` branch around `map2`'s root key and data (map2 wins on shared keys in both branches); the `kappa-toolset` wrapper inherits it. The same fix is in `dev/oracle/known_diffs/UB-18.patch` (`Map.union` and `Map.union_with_logs`), so the patched oracle has it too; no tool output changes (no caller). Tests: `kappa-ds/tests/oracle_map.rs` compares `union` with the unpatched OCaml only where the fixed branch is never reached (`reaches_ub8_branch`) and checks the fixed semantics elsewhere (`union_fixed_ub8`: bindings of both maps, map2 winning, search tree), `kappa-toolset/tests/oracle_setmap.rs` drops the `munion` ops that reach it before calling the oracle, `kappa-ds/tests/ub18_ub8.rs` (`ub8_union_keeps_every_key`, proptest). Verification: see UB-18.
- **Severity:** Low (latent) — no caller in KappaTools (unchanged).
- **Affects:** none observable (latent). Exposed to KaSa through `Map_wrapper` (`union`, `core/KaSa_rep/more_datastructures/map_wrapper.ml` line 503 → `Map.union_with_logs`), but no KaSa code calls `Map.union` (grep of `core/`).
- **OCaml:** `core/dataStructures/setMap.ml` `Map.union` lines 1586–1606 (wrong key in the `else` branch, line 1601: `join (union left1 left2) value1 ...`) and `Map.union_with_logs` lines 1608–1644 (same at line 1639: `join_with_logs ... left' value1 ...`).
- **Symptom:** when `height map1 < height map2`, the result rebuilt around `value2`'s split uses `value1`: map2's root key is lost, map1's root key is duplicated/misplaced and the tree is no longer a BST. E.g. `{5→a}` ∪ `{1→x; 2→y; 3→z}` (root 2) gives `1→x, 5→y, 3→z, 5→a`. Also the winner on a shared key depends on heights (map2 in the `then` branch, map1 in the `else` branch).
- **Rust:** `rust/crates/kappa-ds/src/map.rs` (`Map::union`, ~line 352; wrong key ~line 369, "sic: OCaml uses value1 here"); wrapper `rust/crates/kappa-toolset/src/map_wrapper.rs` (`map::union`, ~line 1242). Pinned by `rust/crates/kappa-ds/tests/oracle_map.rs` (`union_quirk_matches_ocaml`, line 140).
- **Fix:** use `value2` in both `else` branches (`union` and `union_with_logs`), and choose one precedence rule for shared keys (e.g. map2 wins in both branches). Rust: same in `Map::union` (the wrapper inherits it). Gate impact: `oracle_map.rs` `union` cases become known diffs; no tool output changes.
- **Fix size:** S. **Depends on / group:** UB-18 (same file, same `split`-result handling pattern).

## UB-9: `ValMap.create` height uses `min` (Low, performance)

- **Severity:** Low (performance) — results correct (apart from UB-1) but trees degenerate (unchanged).
- **Affects:** KaSim performance on models with unary-rate rules; no output change (but fixing it changes draws, see Fix).
- **OCaml:** `core/dataStructures/valMap.ml` lines 33–36 (`create`): `Node (l, key, r, succ (min hl hr), acc)`.
- **Symptom:** heights are underestimated, so `bal` rarely rebalances; inserting 1..n in order gives a right-leaning chain of depth n, making `add`/`remove`/`random` O(n) with non-tail recursion depth n.
- **Rust:** `rust/crates/kappa-ds/src/val_map.rs` (`ValMap::create`, ~line 100: `1 + l.height().min(r.height()) // sic: min`). Pinned by the shape comparison in `rust/crates/kappa-ds/tests/oracle_collections.rs`.
- **Fix:** `succ (max (height l) (height r))`. Rust: `max` in `ValMap::create`; add a test that inserting 1..10 000 in order gives height O(log n). Gate impact: tree shapes change, hence `ValMap.random` draws: `oracle_collections` ValMap shapes/draws and lockstep/integration runs of models with unary rates show known diffs (same set as UB-1).
- **Fix size:** S (code) / goldens shared with UB-1. **Depends on / group:** UB-1 (fix in the same commit).

## UB-10: AST JSON loses `Absent` agent locations (Low)

- **Severity:** Low — only error locations are lost after a JSON round trip (unchanged).
- **Affects:** KaSaAgent (receives the AST as JSON from clients: `kasa_client`, `switchman_client`) and any consumer of `Kappa_facade.get_raw_ast`: errors about `.` agents ("Left hand side/right hand side agent mismatch", ...) lose their position.
- **OCaml:** `core/grammar/ast.ml` `agent_to_json` lines 757–758 (``| Absent _ -> `Null``) and `agent_of_json` lines 767–768 (``| `Null -> Absent Loc.dummy``). Writers: `core/api/kasa_client.ml`, `core/api/switchman_client.ml`, `core/api/kappa_facade.ml` (`get_raw_ast`); reader: `core/KaSa_rep/export/kasa_mpi.ml`. 121 corpus files contain `.` agents.
- **Rust:** `rust/crates/kappa-grammar/src/ast.rs` (`parametric_agent_to_json`, ~line 584/590; `parametric_agent_of_json`, ~line 600/607). Covered by `rust/crates/kappa-grammar/tests/oracle_ast_json.rs` (byte-identical round trip of OCaml's JSON; records OCaml's lossiness) and `oracle_parse.rs` (ignores the lossy round trip, "Absent locations").
- **Fix:** write `` `Assoc ["absent", Loc.to_compact_yojson filenames loc] `` when the location is not dummy (keep `` `Null `` for dummy), and read both `` `Null `` and `{"absent": loc}` with `Loc.of_compact_yojson ~filenames`. Rust: same in `parametric_agent_to_json`/`_of_json`. Gate impact: `oracle_ast_json.rs` JSON of the 121 models with `.` agents becomes a known diff; KaSaAgent comparisons (`dev/oracle/kasa_agent_compare.sh`) only if a case has an error at a `.` agent. Format change: ship the reader first or version it.
- **Fix size:** M (JSON format change). **Depends on / group:** JSON round-trip group (UB-13, UB-14, UB-17).

## UB-11: stack overflow on counters of an undeclared agent (Medium)

- **Severity:** Medium — crash (`Stack overflow`, exit 3) during compilation of models that KaSim itself writes (snapshots of counter models) (unchanged).
- **Affects:** every tool that compiles models (KaSim, KaDE, KaSimAgent/KaMoHa) on models without `%agent` lines that use counters; e.g. `tests/integration/compiler/counters_*/output/counter_perturbation.ka` fed back to KaSim.
- **OCaml:** `core/grammar/lKappa_compiler.ml` `compil_of_ast` lines 2591–2604 (dead guard "implicit signature is incompatible with counters"); `core/grammar/counters_compiler.ml` `has_counters` lines 255–265 (only scans `compil.Ast.signatures`), `compile_counter_in_raw_agent` lines 792 on (`corrected_j = j - min_value` line 842, `add_incr 0 lnk_nb final_lnk_nb min_value (corrected_j + 1) true sigs` line 845), `add_incr` lines 591–606, `link_incr` lines 608–622; `core/grammar/ast.ml` `counter_sig_of_counter` lines 40–57, `merge_sites_counter` line 1497, `infer_agent_signatures` line 1591.
- **Repro:** no `%agent` line: `%init: 1 A(c{=4})` then `%init: 1 A(c{=0})`; `KaSim -l 1 t.ka -syntax 4` prints `Stack overflow` after "+ Sanity checks", exit 3. One `%init` works.
- **Cause:** (1) the guard is dead: `agent_sig_is_implicit` needs `signatures = []`, and `has_counters` on an empty list is always false, so `Ast.infer_agent_signatures` runs. (2) inference takes the first `CEQ` value seen as the counter minimum (4) and the test's delta (0) as maximum; later occurrences are ignored. (3) for `c{=0}`, `corrected_j = -4`, `add_incr` gets `delta = -3`; `i` counts *up* from 0 and never equals it (non-tail recursion → `Stack_overflow`). `link_incr` fails the same way with a negative count. With values 1 and 0 the length is 0 → UB-12. Very long finite chains also overflow (stack-size dependent).
- **Rust:** `rust/crates/kappa-grammar/src/lkappa_compiler.rs` (`compil_of_ast`, ~line 2384; dead check ~line 2396) and `rust/crates/kappa-grammar/src/counters_compiler.rs` (`add_incr` ~line 631, `link_incr` ~line 659): loops returning `counters_compiler::stack_overflow()` (`KappaError::Exn("Stack overflow")`, ~line 39) for a negative length or a chain longer than `MAX_CHAIN` (100 000, ~line 44). No dedicated test; covered by `rust/crates/kappa-grammar/tests/oracle_compile.rs` (corpus + fuzz, accepts "Stack overflow" on both sides).
- **Fix:** OCaml: in `compil_of_ast`, infer first and raise `Malformed_Decl ("implicit signature is incompatible with counters", pos_of_first_counter)` if the inferred signatures contain a `Counter`; compute `has_counters` after that. In `compile_counter_in_raw_agent` (and before `link_incr` for `CEQ` tests in rules) reject `j < min_value || j > max_value` with a located `Malformed_Decl`; make `add_incr`/`link_incr` stop on `i >= delta` (or assert `delta >= 0`); optionally make them tail-recursive. Rust: same in `lkappa_compiler::compil_of_ast` and `counters_compiler::{compile_counter_in_raw_agent, add_incr, link_incr}`, removing the `stack_overflow()`/`MAX_CHAIN` emulation. Gate impact: `oracle_compile.rs` implicit-signature counter models (corpus + fuzz) become known diffs; integration cases that read back counter snapshots change; models without `%agent` that use counters and run today are rejected (behaviour decision; consider making the snapshot writer emit `%agent` lines).
- **Fix size:** M. **Depends on / group:** UB-12 (same root cause, one commit).

## UB-12: internal error on counters of an undeclared agent (Medium)

- **Severity:** Medium — "Internal Error (please report)" instead of a model error, on models KaSim can produce (unchanged).
- **Affects:** same tools as UB-11 (KaSim, KaDE, agents) on models without `%agent` lines using counters.
- **OCaml:** `core/grammar/counters_compiler.ml` `compile_counter_in_raw_agent` (from line 792): `CEQ j` case at lines 824–849 sets `ports.(port_id) <- VAL lnk_nb` (lines 825–826) before `add_incr ... (corrected_j + 1)` (line 845). The error is raised in `core/term/pattern_compiler.ml` via `link_occurence_failure` (lines 9–15) when a link of the created mixture has one end. Root cause as UB-11 (`lKappa_compiler.ml` lines 2591–2604, `ast.ml` `counter_sig_of_counter` lines 40–57).
- **Repro:** `%init: 1 A(c{=1})` then `%init: 1 A(c{=0})`: exit 3, `Internal Error (please report): Bug: Link 2 is problematic! LKappa is either broken or unused! Please report.`
- **Cause:** (was "not yet analysed") inferred minimum 1; for `c{=0}` `corrected_j = -1`, `final_lnk_nb = lnk_nb - 1`, `add_incr` gets `delta = 0` and returns `[]`. `A.c` keeps link `lnk_nb` with no partner and the next free link number is reset to `lnk_nb`; `complete_with_creation` then reports the dangling link. A difference > 1 gives a negative length → UB-11.
- **Rust:** `rust/crates/kappa-grammar/src/counters_compiler.rs` (`compile_counter_in_raw_agent`, ~line 810; `CEQ` case `add_incr(lnk_nb, final_lnk_nb, corrected_j + 1, ...)` ~line 853), dead check in `rust/crates/kappa-grammar/src/lkappa_compiler.rs` (`compil_of_ast`, ~line 2396); error text from `rust/crates/kappa-terms/src/pattern_compiler.rs` (`link_occurence_failure`, ~line 41). No dedicated test; covered by `rust/crates/kappa-grammar/tests/oracle_compile.rs`.
- **Fix:** the UB-11 fix (guard on the inferred signature; reject `CEQ` values outside `[min, max]` *before* writing `ports.(port_id)`; assert `delta >= 1` for a `CEQ` chain; `j = min_value` stays valid and gives one counter agent). Rust: same functions as UB-11. Gate impact: as UB-11 (`oracle_compile.rs` implicit-signature counter cases; expected-error goldens).
- **Fix size:** M (shared with UB-11). **Depends on / group:** UB-11.

## UB-13: `Contact_map.of_yojson` does not invert `to_yojson` (Low, latent)

- **Severity:** Low (latent) — no tool uses the read-back contact map (unchanged).
- **Affects:** none observable (latent): `Model.of_yojson` (KaStor/`kastor_mpi` reading a trace, API clients) reads it but nothing consumes `env.contact_map` afterwards in those paths.
- **OCaml:** `core/term/contact_map.ml` `to_yojson` lines 18–34 (`Array.fold_left` + prepend at both levels, lines 30 and 34; state/link sets written descending, harmless) and `of_yojson` lines 36–63 (`Tools.array_map_of_list` keeps list order). Writer `Model.to_yojson` (`core/term/model.ml` line 371); reader `Model.of_yojson` (`core/term/model.ml`), called from `core/simulation/trace.ml` (`fold_trace`, lines ~502/538).
- **Symptom:** read back, agents and each agent's sites are reversed: with `%agent: A(x)` and `%agent: B(y, z)`, entry 0 gets B's sites (z, y) and entry 1 gets A's.
- **Rust:** `rust/crates/kappa-terms/src/contact_map.rs` (`to_yojson` ~line 20, `of_yojson` ~line 39 reproduce it; `of_yojson_fixed` ~line 78 is the true inverse, used by the `ast_compiled` reader). Pinned by `contact_map::tests::json_reverses` (~line 250) and `rust/crates/kappa-grammar/tests/oracle_compiled_json.rs`.
- **Fix:** keep the JSON format and reverse both levels in the reader: `Tools.array_map_of_list (... Tools.array_map_of_list array_of_json (List.rev array2) ...) (List.rev array1)`; add a round-trip test. Rust: make `of_yojson` the inverse (merge with `of_yojson_fixed`). Gate impact: read-back contact maps in `oracle_compiled_json.rs` become known diffs; no tool output changes.
- **Fix size:** S. **Depends on / group:** JSON round-trip group (UB-10, UB-14, UB-17).

## UB-14: `LKappa.rule_of_json` drops `~filenames` for the unary-rate radius (Medium)

- **Severity:** Medium — changed from Low: `Model.of_yojson` is how KaStor reads the model from a trace (`Trace.fold_trace`), so KaStor (and the KaStor agent, `cflow/kastor_mpi.ml`) crashes on traces of *valid* models that have a rule with a unary-rate radius (crash on valid input, per the scale). 8 corpus rules (syntax 4) hit it.
- **Affects:** KaStor (stories/stdout: uncaught `Invalid_argument "index out of bounds"`), KaStor agent, API clients loading such an environment from JSON.
- **OCaml:** `core/term/lKappa.ml` `rule_of_json` lines 694–727: radius read at line 719 with `Loc.annoted_of_yojson (lalg_expr_of_json filenames)` (no `~filenames`; the writer `rule_to_json`, lines 669–690, passes it). `Loc.of_compact_yojson ?(filenames = [||])` (`core/dataStructures/loc.ml` lines 107–115) does `` `Int i -> filenames.(i) ``. Called by `Model.of_yojson` (`core/term/model.ml` lines 433, 436), from `core/simulation/trace.ml` `fold_trace` (lines ~502, ~538).
- **Repro:** syntax-4 rule `A(x[.]), A(x[.]) -> A(x[1]), A(x[1]) @ 1 {2 : 3}`; `KaSim -trace t.json` then `KaStor t.json`: `Invalid_argument "index out of bounds"` (only `Not_found` is caught). (Derived from the code + corpus count; not re-run here.)
- **Rust:** `rust/crates/kappa-terms/src/lkappa.rs` (`rule_of_json` ~line 376 reproduces it; `rule_of_json_fixed` ~line 382 passes the file table). Pinned by `lkappa::tests::rule_json_roundtrip` (~line 1260) and counted in `rust/crates/kappa-grammar/tests/oracle_compiled_json.rs`.
- **Fix:** add `~filenames` to the radius `Loc.annoted_of_yojson`; also make `Loc.of_compact_yojson` raise `Type_error ("Invalid location", x)` on an out-of-range index (see UB-32). Rust: `rule_of_json` passes the table (merge with `rule_of_json_fixed`). Gate impact: `oracle_compiled_json.rs` radius models and KaStor traces of those models (`rust/crates/kappa-trace/tests/oracle_trace.rs`, `dev/oracle` KaStor comparisons) go from "both crash" to Rust output; regenerate any KaStor golden of such models.
- **Fix size:** S. **Depends on / group:** UB-32 (other escaping exceptions in `Model.of_yojson`); JSON round-trip group (UB-10, UB-13, UB-17).

## UB-15: shared port arrays in `find_implicit_infos` (Medium)

- **Severity:** Medium — internal error on a valid rule depending on agent order (unchanged).
- **Affects:** every tool that compiles rules (KaSim, KaDE, agents): "Internal Error (please report): Bug: Link 2 is problematic!".
- **OCaml:** `core/term/pattern_compiler.ml` `find_implicit_infos` lines 20–98, inner `aux_one` (line 25): `LNK_TYPE` case lines 41–48 writes `ports.(i) <- LNK_VALUE ...` in place; `LNK_SOME` case lines 50–62 forks one branch per contact-map partner with `Array.copy ports` (line 54) of the *current* agent only, while `ag_tail` (line 60) is shared; `LNK_FREE`/`LNK_ANY` simplifications (lines 66–92) also write in place but identically in all branches. Called from `rule_mixtures_of_ambiguous_rule`.
- **Symptom:** contact map with `A.x` binding `C.s` and `D.z`: `'bug' A(x[_]), B(y[s.C]) -> A(x[_]), B(y[.]) @ 1` stops with the internal error; `B(y[s.C]), A(x[_]) -> ...` compiles and runs. The second branch finds the first branch's `LNK_VALUE` in B's shared array, records no todo, and leaves the link dangling.
- **Rust:** `rust/crates/kappa-terms/src/pattern_compiler.rs` (`find_implicit_infos` ~line 173, `aux_one` ~line 95; port arrays are `Rc<RefCell<..>>` during that phase, ~lines 63/103). Exercised by `rust/crates/kappa-terms/tests/oracle_pattern.rs` (random `LNK_SOME`/`LNK_TYPE` rules vs OCaml).
- **Fix:** in the `LNK_SOME` fork give each branch its own copy of the unprocessed agents: `let ag_tail' = List.map LKappa.copy_rule_agent ag_tail in ... aux_one ... ag_tail' ag ports' (succ i)` (`copy_rule_agent`, `core/term/lKappa.ml` ~line 775); or never write in place (copy `ports` before assigning in `LNK_TYPE`). Rust: drop the `Rc<RefCell<..>>` arrays, clone the tail per branch. Gate impact: fuzz cases where OCaml reports "Link N is problematic" in `oracle_pattern.rs` (and `oracle_compile.rs`) become known diffs; no corpus golden should change (verify compiled models identical).
- **Fix size:** M. **Depends on / group:** none.

## UB-16: `$SPECIES_OF` file name pieces reversed (Low)

- **Severity:** Low — wrong output file name, data unaffected (unchanged).
- **Affects:** KaSim (and agents) `$SPECIES_OF` output files whose name has several pieces.
- **OCaml:** `core/grammar/lKappa_compiler.ml` `translate_clte_into_cgte` (from line 1988), lines 2550–2552: `SPECIES_OF (b, List.rev_map map_print l, ...)`; the neighbouring `STOP`/`SNAPSHOT`/`PRINT`/`DIN`/`DINOFF` cases (lines ~2539–2549) use `List.rev_map map_print (List.rev l)`. Runs on every model (`compil_of_ast`, line 2589).
- **Symptom:** `$SPECIES_OF A() [true] > "sp_".[E].".ka"` writes to a file like `.ka10sp_` (pieces in reverse). Single-piece names are unaffected.
- **Rust:** `rust/crates/kappa-grammar/src/lkappa_compiler.rs` (`translate_clte_into_cgte` ~line 1999; reversed list ~line 2246, "sic, UB-16"). No dedicated test; `rust/crates/kappa-grammar/tests/oracle_compile.rs` and `dev/oracle/integration_compare.sh` compare compiled interventions/file names.
- **Fix:** `SPECIES_OF (b, List.map map_print l, ...)` (or `List.rev_map map_print (List.rev l)`). Rust: keep the order in that arm. Gate impact: `oracle_compile.rs` cases with multi-piece `$SPECIES_OF` names and any integration/fuzz case producing such files become known diffs.
- **Fix size:** S. **Depends on / group:** none.

## UB-17: `Pattern.Env.of_yojson` does not restore `recogn_nav` (Low, latent)

- **Severity:** Low (latent) — patterns identical; only the embedding exploration order of read-back environments differs (unchanged).
- **Affects:** none observable in the CLI tools; consumers of `Model.of_yojson` (KaStor reading a trace, API/JS clients) explore embeddings in a different order than KaSim on the same model.
- **OCaml:** `core/term/pattern.ml` CC reader `of_yojson` lines 892–953: `nodes_by_type` filled with `List.iteri` + prepend (line 942, descending ids), then `recogn_nav = raw_to_navigation false nodes_by_type nodes` (line 949). The writer stores `sorts`/`nodes`, not the per-type order; `raw_to_navigation` depends on it via `raw_find_root` (lines 144–154). Built CCs get allocation order (`raw_finish_new`, `recogn_nav` line 1941) which is not ascending (ids reused). Reader used by `Pattern.Env.of_yojson` (line 1415) → `Model.of_yojson`.
- **Symptom:** over the corpus (both syntaxes) 650 of 15 441 CCs (141 of 406 models) get a different `recogn_nav` after `Env.of_yojson`.
- **Rust:** `rust/crates/kappa-terms/src/pattern.rs` (`cc_of_yojson`, ~line 1098). `rust/crates/kappa-terms/tests/oracle_pattern.rs` corpus test checks Rust read-back = OCaml read-back (`cc_readback`) and counts the differences.
- **Fix:** add an optional `"nodes_by_type"` field (per-type id lists in order) to the CC JSON and use it when present (checking consistency with `sorts`), else fall back to today's rebuild; ascending order alone is not enough. Readers that match the object exactly must be updated first (or gate by format version). Rust: same in the CC writer and `cc_of_yojson`. Gate impact: environment JSON (traces, `oracle_compiled_json.rs`, `oracle_pattern.rs` read-back counts, KaStor trace comparisons that diff the JSON) becomes a known diff (new field).
- **Fix size:** M (JSON format change). **Depends on / group:** JSON round-trip group (UB-10, UB-13, UB-14).

## UB-18: `SetMap.Set.disjoint_union` ignores the `mem` flag of `split` (High)

- **Status:** **Fixed in Rust (2026-12-22)**, together with UB-8; OCaml unchanged. `Set::disjoint_union` (kappa-ds/set.rs) returns `None` when the `split` at the other set's root finds the element (both recursive branches), exactly as the entry's fix; `disjoint_union_is_some` follows; KaSa's logged variant (`kappa-toolset` `map_wrapper.rs` `union_gen`, used as `disjoint_union`) now reports a shared root element as `add_with_logs` does (`shared_root`; no caller, latent). Same fix in OCaml: `dev/oracle/known_diffs/UB-18.patch` (`Set.disjoint_union`, `union_gen`, plus UB-8). Trajectory-changing, so the KaSim comparisons run **strictly against the patched OCaml oracle** (`UB-18.json`: no rules, `oracle_patch`; `build_patched.sh` builds all tools; gates take KaSim/KaStor/KaSimAgent/KaMoHa/KappaSwitchman from `$KNOWN_DIFFS_PATCHED_BIN` through `patched_bin.sh` or kafuzz; KNOWN_DIFFS.md "Patched KaSim oracle"). Current build: /data/fengs/kappa-hpc/runs/11/patched18/bin (KaDE UB-142 + UB-148, everything + UB-18). Verified (PBS 318949-318963, 2026-12-22): release build, clippy 0 warnings; new tests `kasim/tests/ub18_clash.rs` (u1s/u2s/u3s, seeds 1-3: no productive event, no snapshot, `Clashing instance: 100.00%`; control with two complexes fires) and `kappa-ds/tests/ub18_ub8.rs` (the shared-split-root shape, proptest `disjoint_union` = `None` iff intersecting else `Some (union)`); `oracle_counter_sets.rs` `intset_ops_match_ocaml` no longer sends intersecting `disjoint_union` calls to the unpatched oracle and asserts `None` on them (inverted "case occurs" assertion), `oracle_setmap.rs` drops intersecting `sdunion` ops. Rust vs patched OCaml, strict: the m18 probes (u1-u4, u1s-u3s, c1s, c2s x seeds 1-3) 27/27 identical (unpatched OCaml differs on 22: every u*s and c2s run, u1-u3 and u4 seed 1; on u1s the patched OCaml and Rust make 0 events, `deadlock was reached after 0 events`, `Clashing instance: 100.00%`); integration_compare 159 OK (mixed) and 264 OK (all-Rust tools); lockstep suite 57/57 OK against a regenerated patched reference (/data/fengs/kappa-hpc/runs/11/ub18/lockstep-ocaml-patched); examples_compare (5000 events, seeds 1 2) identical 202, differ 0, skipped 82; kafuzz KaSim mode (seed0 7180000, 1500 models) 3176 identical, 0 DIFF, 28 skipped. **Reach** (unpatched vs patched OCaml, same inputs): integration 159 OK (0 differ), lockstep reference 57/57 identical, examples 0 of 202 differ, kafuzz 4 of 3176 runs (2 of 1500 models) differ: case7180070 (`'r0'` reverse with CCs `B(x~s1)`, `B(a~on!1),B(a~u!1,x~s1)`, `C()`: unpatched applies the pick of roots [917,13,916], patched clashes) and case7181124 (unary-rate rule `'r2'`: unpatched applies roots [47,46], patched clashes), +10 clashes in all. Side finding: the fuzz regression case 11 (the UB-30 repro) is a UB-18 case (see UB-30). Full split gate (runs/11/ub18/{build,tests,rest}.sh, PBS 318958/318962/318963, `KNOWN_DIFFS_PATCHED_BIN` = runs/11/patched18/bin): build ok, clippy 0 warnings, 88 test binaries, 199 tests passed, 1 failed = kasim `fuzz_regressions` (case 11 against the unpatched OCaml: that run predates the `patched_oracle` mechanism); rerun alone with the patched oracle 14/14 identical, without it case 11 skipped and the rest identical (PBS 319198); clippy after the last test changes 0 warnings (319232); rest: integration 159 OK, with Rust tools 264 OK, kasa cli 117 OK, kade_compare integration SAME 67, cli SAME 112, fuzz SAME 2440 KNOWN(UB-142) 47 DIFF 0, kasa agent SAME 2010, lockstep 57/57 OK (patched reference), kamoha 3835 SAME, agents cli 82/82, agent stack all OK (direct 453/453, switchman 39/39, kappy OK, malformed 540/540, astfuzz 2000+2000), switchman 1494 SAME + 5 SAME(timeout), no stray files. Scripts and outputs: /data/fengs/kappa-hpc/runs/11/ub18/.
- **Severity:** High — changed from Medium (latent). The function is KaSim's *only* injectivity check when it combines the connected components (CCs) of a rule into one matching, it is on the hot path of every event of every rule with ≥2 CCs, and the failing case is reachable by ordinary models and plain random picks (reasoning below). The effect is that a clash (which must be a null event) is applied as a real event on a non-injective matching: silently wrong trajectories.
- **Affects:** KaSim trajectories/plot/outputs (and KaSimAgent/KaMoHa simulations) of models with a rule whose LHS has two (or more) CCs of ≥2 agents each that can overlap in the mixture; `$ADD/$DEL/$APPLY` (`force_rule`) and `$TRACK` story tests on such patterns. Not KaDE/symmetries (they only call `add_cc` on disjoint fresh mixtures). KaSa's `disjoint_union_with_logs` has the same flaw (logs only).
- **OCaml:** `core/dataStructures/setMap.ml` `Set.disjoint_union` lines 818–848: `let left2, _, right2 = split value1 set2` (line 832) and `let left1, _, right1 = split value2 set1` (line 844) drop the membership flag; only the singleton branches (lines 824–829, 838–843, `add ... == set`) detect a shared element. `disjoint_union_with_logs` (line 887, via `union_gen` lines 850–885) drops the flag of `split_with_logs` too. Callers: `core/term/matching.ml` `add_cc` (lines 18–22) and `reconstruct` (lines 65–69: `disjoint_union (Renaming.image rename) (snd inj)`).
- **Where KaSim reaches it (normal simulation):** `core/simulation/generic_rule_interpreter.ml`:
  - `pick_a_rule_instance` (lines 248–269, `from_patterns`): for each event of a rule with n CCs, `Instances.fold_picked_instance` (`core/simulation/instances.ml` lines 72–91) picks one root per CC *independently* and `Matching.reconstruct` (line 256) adds the CCs one by one; `None` = clash = null event. There is no other overlap check before the event is applied (`apply_given_rule`, line 1147).
  - `pick_a_unary_rule_instance` (lines 330–364, reconstruct at 356/363) and `adjust_unary_rule_instances` (lines 368 on, reconstruct at 377/384) for unary-rate rules.
  - `all_injections`/`instance_to_matching` (lines 207–243): exact matchings for `force_rule` (`$ADD/$DEL/$APPLY`, line 1175), `adjust_rule_instances` (line 274, blocked events), and tracked-observable tests (line 700).
- **Why ordinary models hit it:** `Renaming.image` is built by `IntSet.add` in navigation order, the CC root first (`core/siteGraphs/navigation.ml` line 377, `Renaming.imperative_add`), so the image of a 2-agent CC is a height-2 set whose root is the agent matched by the CC root; `reconstruct` on the first CC returns that image as the codomain (`_, Empty -> Some set1`). For the second CC both sets have height 2, so the `else` branch splits the new image at the codomain's root. If the two CCs were picked on the same root agent (roots of the same agent type, the type with the smallest id in both CCs) and their other agents differ, the shared agent is exactly the split point, the flag is dropped, the two remaining singletons are disjoint, and the result is `Some`. Concrete model (derived from the code; reproduced since, see **Reproduced** below):
  ```
  %agent: K(a, b)
  %agent: S(k)
  %agent: T(k)
  %init: 100 K(a[1], b[2]), S(k[1]), T(k[2])
  'r' K(a[1]), S(k[1]), K(b[2]), T(k[2]) -> K(a[.]), S(k[.]), K(b[2]), T(k[2]) @ 1
  ```
  Both CCs are rooted at `K`. Whenever the two independent picks choose the same `K` (probability 1/#instances per event, the ordinary clash rate), OCaml applies the rule with both `K`s mapped to one agent instead of discarding the event, so the rule fires too often (and with both CCs writing the same agent, it can produce states no injective event could). Single-agent CCs are never affected (the singleton branches detect the overlap), and full overlaps are caught at a leaf; that is why the usual binding rules (`A(x[.]), B(y[.])`) and the integration corpus have not shown it. With CCs of ≥3 agents more shapes miss the overlap: 331 of the random intersecting-set calls of the `intset2` oracle test returned `Some` (OCaml and Rust agree). Since Rust reproduces it bit for bit, no lockstep/oracle gate can see it; recommended measurement of its reach: count, on the integration and fuzz models, the events where `inter (Renaming.image rename) (snd inj)` is non-empty but `disjoint_union` returned `Some` (debug assertion in `reconstruct`), and run the model above.
- **Reproduced (2026-12-22, PBS 318831/318835/318837; OCaml and Rust KaSim give identical outputs, uuid aside):** the model above with a single complex, so the *only* way to match the two CCs is with both `K`s on the same agent (every pick is a clash; a correct KaSim makes only null events and the state never changes):
  ```
  %agent: K(a, b)
  %agent: S(k)
  %agent: T(k)
  %obs: 'Sfree' |S(k[.])|
  %obs: 'Kfree' |K(a[.], b[.])|
  %init: 1 K(a[1], b[2]), S(k[1]), T(k[2])
  'r' K(a[1]), S(k[1]), K(b[2]), T(k[2]) -> K(a[.]), S(k[.]), K(b[2]), T(k[2]) @ 1
  %mod: [E] > 0 do $SNAPSHOT "after_first_event.ka";
  ```
  `KaSim -i u1s.ka -l 5 -p 0.5 -seed 1` (seeds 1-3 alike): the rule is *applied* (`deadlock was reached after 1 events and 1.932288E+00s (Activity = 0.00000)`), and the snapshot `after_first_event.ka` is `K(a[.] b[1]), T(k[1])` + `S(k[.])`: a productive event on a non-injective matching. Variants: RHS `K(a[.]), S(k[.]), K(b[.]), T(k[.])` gives `K(a[.] b[.])`, `S(k[.])`, `T(k[.])` (both CCs wrote the same agent); RHS `., S(k[.]), K(b[2]), T(k[2])` deletes the `K` that the second CC keeps bound to `T`, leaving `S(k[.])`, `T(k[.])`. Controls: with `%init: 2` the first event (an injective match exists) frees one `S` as it should; a rule with single-agent CCs on one agent (`%init: 1 K()`, `'r' K(a[.]), K(b[.]) -> K(a[1]), K(b[1]) @ 1`) never fires and ends with `Null event cause: Clashing instance: 100.00%`, i.e. the singleton branch of `disjoint_union` detects the overlap and the clash is a null event. Models and outputs: /data/fengs/kappa-hpc/runs/11/ub-investigate/m18/ (`u1s`, `u2s`, `u3s`, controls `c2s`, `c1s`; `run.sh`).
- **Rust:** `rust/crates/kappa-ds/src/set.rs` (`Set::disjoint_union` ~line 352, `disjoint_union_is_some` ~line 393); used by `rust/crates/kappa-terms/src/matching.rs` (`add_cc` ~line 147, `reconstruct` ~line 187/197) and `rust/crates/kappa-sim/src/rule_interpreter.rs` (~lines 367, 432, 436). Pinned by `rust/crates/kappa-sim/tests/oracle_counter_sets.rs` (`intset_ops_match_ocaml`, line 85; asserts the case occurs, counts `ub18`).
- **Fix:** OCaml: in both recursive branches `let left2, mem, right2 = split value1 set2 in if mem then None else (match ... )` (resp. `split value2 set1`); same in `union_gen` when used as `disjoint_union_with_logs` (return/log a failure when the `split_with_logs` flag is true). Add a property test `disjoint_union a b = None` iff `inter a b <> empty`, else `Some (union a b)`. Rust: same in `Set::disjoint_union` and `disjoint_union_is_some` (and the KaSa logged variant in `kappa-toolset/src/map_wrapper.rs` if it mirrors `union_gen`). Gate impact: `oracle_counter_sets.rs` intersecting cases become known diffs (invert the "case occurs" assertion); lockstep/integration runs of models with overlapping multi-agent CCs change (clashes become null events) — measure how many integration/fuzz models move, then regenerate those goldens.
- **Fix size:** S (code) / M with the golden regeneration. **Depends on / group:** UB-8 (same file; `split` result handling).

## UB-19: `Snapshot.counter_value` loops on cyclic counter chains (Low, latent)

- **Severity:** Low (latent) — not reachable from a well-formed model's rules, only from a raw `Edges` graph (unchanged; marked latent).
- **Affects:** none observable from valid models; would hit snapshot/species output (KaSim `$SNAPSHOT`, `$SPECIES_OF`, deadlock dumps, API snapshots) if a counter cycle existed.
- **OCaml:** `core/siteGraphs/snapshot.ml` `counter_value` lines 116–126 (recursive call at line 125 inside a fold, no visited set); called by `cc_to_user_cc` (line 195), hence `Edges.species` and the user snapshot export.
- **Symptom:** a cycle of agents through counter sites makes `counter_value` recurse until `Stack_overflow`. Very long finite chains also overflow (non-tail recursion).
- **Rust:** `rust/crates/kappa-sitegraph/src/snapshot.rs` (`counter_value` ~line 315; explicit stack, `Exn("Stack overflow")` past `STACK_LIMIT` = 100 000, ~lines 310/336). Exercised by the Edges fuzz; `rust/crates/kappa-sim/tests/common/mod.rs` (`Rec::emit`, ~lines 630–655, `UB19_SKIPPED`) keeps `species`/`snapshot` ops that overflow *out* of the oracle sequences (the native oracle can SIGSEGV instead of raising), so the Rust answer was only checked against an older oracle build.
- **Fix:** iterate with a visited set and stop on a revisit (raise a clear `Internal_Error "Cyclic chain of counter agents"`), tail-recursive so long chains work (code in issue #19). Rust: replace the depth emulation with a visited set in `snapshot::counter_value`. Gate impact: none on valid models; drop the `UB19_SKIPPED` filter (or keep it as an expected deviation).
- **Fix size:** S. **Depends on / group:** none.

## UB-20: tokens in boolean expressions are printed with double bars (Low)

- **Severity:** Low — printed model does not parse back; simulation unaffected (unchanged).
- **Affects:** KaSim `inputs.ka`, `--compile`/`-make-sim` dumps (`Kappa_printer.env`/`env_kappa`/`decompiled_env`) of models with a token in a `%mod` (or other boolean) condition.
- **OCaml:** `core/term/kappa_printer.ml` `bool_expr` lines 34–37 passes `fun f i -> Format.fprintf f "|%a|" (Model.print_token ?env) i` (line 36) to `Alg_expr.print_bool`; `core/term/alg_expr.ml` `print` line 198 already prints `TOKEN_ID` as `|%a|`. `Kappa_printer.alg_expr` (lines 30–32) passes the bare printer.
- **Symptom:** `%mod: |t| > 3 do ...` is written `%mod: (||t|| > 3) do ...`; re-reading `inputs.ka` fails with "Incorrect beginning of sentence !!!" (`||` lexes as boolean or).
- **Rust:** `rust/crates/kappa-terms/src/kappa_printer.rs` (`bool_expr`, ~line 67). Checked by `rust/crates/kappa-sim/tests/oracle_printers.rs`.
- **Fix:** `Alg_expr.print_bool (cc_mix ~noCounters ?env) (Model.print_token ?env) (Model.print_alg ?env)`; check that `diff(e, t)` in boolean expressions then prints in a form the parser accepts. Rust: pass the bare token printer in `kappa_printer::bool_expr`. Gate impact: `oracle_printers.rs` outputs with tokens in boolean expressions and the `inputs.ka` goldens of integration cases with such conditions (`integration_compare.sh`) become known diffs.
- **Fix size:** S. **Depends on / group:** none.

## UB-21: negative-activity error names the wrong rule (Low)

- **Severity:** Low — wrong text (or `Invalid_argument "index out of bounds"`) on a run that is already failing (unchanged).
- **Affects:** KaSim/agents error message when a rule activity becomes negative.
- **OCaml:** `core/simulation/generic_rule_interpreter.ml` `store_activity` lines 895–935; the error (lines ~916–931) prints `(Model.print_rule ~noCounters:debug_mode ~env) id` where `id` is the activity slot (`2 * rule`, `+1` for the unary rate); the debug print above (line ~904) correctly uses `id / 2`. `Model.print_rule` indexes `env.rules.(id)`. The format `"At t=%.2f %sctivity of rule %a ..."` with arguments `"Unary "`/`""` also prints "ctivity"/"Unary ctivity".
- **Symptom:** the message names rule `2r` (or `2r+1`) instead of `r`, or dies with `Invalid_argument "index out of bounds"` for rules in the upper half. Repro (derived, not run): `%var: 'k' 1 - [T]`, rules `'r0' A() -> A() @ 1`, `'r1' A() -> A() @ 'k'`.
- **Rust:** `rust/crates/kappa-sim/src/rule_interpreter.rs` (`Graph::store_activity` ~line 1122; UB-21 comment ~line 1164, text ~line 1169; position evaluated first as OCaml's right-to-left tuple). No dedicated test; lockstep/integration/fuzz comparisons check the error text.
- **Fix:** `Format.asprintf "At t=%.2f %s of rule %a has become negative (%f)" t (if unary then "Unary activity" else "Activity") (Model.print_rule ~noCounters:debug_mode ~env) (id / 2) act`. Rust: same in `store_activity`. Gate impact: fuzz/integration runs that end with a negative-activity error (e.g. `fuzz_regressions` case 09 if it reaches this message) become known text diffs; update expected-error goldens containing "ctivity of rule".
- **Fix size:** S. **Depends on / group:** none.

## UB-22: buffered warnings print the counter of the moment they are flushed (Low)

- **Severity:** Low — wrong time/event in stderr warnings (unchanged).
- **Affects:** KaSim CLI stderr (`error.log`/warnings) only; the agents (`Kappa_facade`) print warnings at once and are not affected.
- **OCaml:** closures that read the mutable counter late: `core/simulation/generic_rule_interpreter.ml` `force_rule` (from line 1157), warning lines 1180–1187 ("At t=%f, %a does not apply (anymore)"); `core/simulation/state_interpreter.ml` `DIN` effect lines 196–203 ("At t=%f, e=%i: tracking DIN into ... was already on"), deadlock warning in `a_loop` lines 626–636. Buffering: `core/cli/outputs.ml` `go` line 194 (`Data.Warning` pushed on `warning_buffer`), `flush_warning` lines 212–217, `close` line 233; called from `core/main/KaSim.ml` lines 421, 458.
- **Symptom:** e.g. `tests/integration/cflows/abc`: the `$DEL` at event 1999 is reported at the time of event 2000 (`output/error.log.ref`). Warnings that copy the value first (`let ct = ...`, infinite activity variation) are right.
- **Rust:** these three are `Data::CounterWarning` (`rust/crates/kappa-sim/src/data.rs`, ~lines 93/150) rendered at flush time from `Outputs::counter_now` (`rust/crates/kasim/src/outputs.rs`, ~lines 82, 130, 329), updated by `kasim` after each loop iteration (also on failure), after the initial state and at the end. Checked by `dev/oracle/integration_compare.sh` (`cflows/abc`).
- **Fix:** capture the values when emitting (`let t = Counter.current_time counter and e = Counter.current_event counter in outputs (Data.Warning (None, fun f -> ... t ...))`) in the three sites; audit the other `Data.Warning` closures for reads of mutable state. Rust: store time/event in the warning at emission, remove `CounterWarning` and `counter_now`. Gate impact: `integration_compare.sh` diffs on `cflows/abc` and on deadlock warnings where the counter moved after the deadlock (`simulation/mix_changing_pert`, `simulation/perturbation_after_deadlock`, `simulation/clashing_instances`, `simulation/counters_deg`, `compiler/lpc1` `error.log.ref`); regenerate those.
- **Fix size:** M. **Depends on / group:** none.

## UB-23: `$PLOTENTRY` without observables dies on `assert false` (Medium)

- **Severity:** Medium — changed from Low: a valid (if unusual) model crashes (`Assertion failed`, exit 3) and the rest of the intervention is not run; per the scale, a crash on valid input.
- **Affects:** KaSim CLI (exit code, missing later outputs of the same intervention: `$PRINTF`, `$DIN`, ...). The API (`Kappa_facade`) keeps plot lines in memory and does not crash.
- **OCaml:** `core/cli/outputs.ml` `plot_now` lines 154–162, `| None -> assert false` at line 156; `core/main/KaSim.ml` lines 312–326 (`plotPack = None` unless `Array.length head > 1`, i.e. some observable); `core/simulation/state_interpreter.ml` lines 152–153 (`PLOTENTRY` sends `Data.Plot` unconditionally, while the regular plot points are guarded by `Array.length cand > 1`).
- **Repro:** `%mod: alarm 5 do ($PLOTENTRY)` alone (`-syntax 3 -u time -l 0 -initial 2.5 -seed 939413774`), or `%agent: A() %init: 10 A() A() -> A() @ 1 %mod: [E] = 3 do $PLOTENTRY;`: `File "core/cli/outputs.ml", line 156, characters 12-18: Assertion failed`, exit 3. Found by the random-model fuzzer.
- **Rust:** `rust/crates/kasim/src/outputs.rs` (`Outputs::plot_now` ~line 241, same text ~line 251 as `FileError::Exn`); raised at the call site via `kappa_sim::data::emit` / `Outputs::fail`. Pinned by `rust/crates/kasim/tests/fuzz_regressions.rs` cases `rust/tests/fuzz_regressions/01_plotentry_without_plot`, `02_output_error_aborts_event`, `03_output_error_aborts_init_perturbation`.
- **Fix:** guard in `state_interpreter.ml`: `let cand = observables_values env graph counter in if Array.length cand > 1 then outputs (Data.Plot cand)`, and make `Outputs.plot_now` ignore `None` as a safety net (optionally warn once). If the API should keep the time-only line, only change `plot_now`. Rust: same guard in the `PlotEntry` effect of `kappa_sim::state_interpreter` and `Outputs::plot_now` returns `Ok(())` on no plot. Gate impact: fuzz cases 01–03 change to normal runs (keep 02/03 as tests of the later effects; `Outputs::fail` stays covered by other cases); fuzzer (`dev/fuzz/kafuzz.py`) must treat these as expected deviations; no integration golden known.
- **Fix size:** S. **Depends on / group:** none.

## UB-24: interventions that use a bond are refused as "new link type" (Low)

- **Severity:** Low — a valid interactive intervention is refused with a clear error; no wrong results (unchanged).
- **Affects:** KaSim interactive toplevel and KaSimAgent `SimulationIntervention` (JS clients, kappy): `$ADD`/`$DEL`/... whose mixture holds a bond.
- **OCaml:** `core/grammar/evaluator.ml` `do_interactive_directives` lines 9–31, check at lines 21–31 (`x != contact_map.(n).(s)`, message line 30); `core/grammar/lKappa_compiler.ml` `add_link_contact_map` lines 26–33 stores a fresh tuple on every call, even for a known link.
- **Repro:** model `A(x[.]), B(y[.]) -> A(x[1]), B(y[1]) @ 0.001` (with `%agent: A(x)`, `%agent: B(y)`); intervention `$ADD 2 A(x[1]), B(y[1])`: "Creating new link type is forbidden".
- **Rust:** `rust/crates/kasim/src/evaluator.rs` (`do_interactive_directives` ~line 279; compares `kappa_grammar::lkappa_compiler::contact_map_link_adds()` before/after, ~lines 291/305; counter at `rust/crates/kappa-grammar/src/lkappa_compiler.rs` ~line 2319). Pinned by the `m_bond` session of `dev/oracle/interactive_compare.sh` (`dev/oracle/interactive/sessions.txt`) and the `$ADD` interventions of `dev/oracle/agent_compare.sh`.
- **Fix:** compare link sets structurally: `b || not (Mods.Int2Set.equal (snd contact_map.(n).(s)) links')` (optionally also the state sets; report the first new link in the message). Rust: compare the link sets of the copy with the original in `do_interactive_directives`, remove `contact_map_link_adds`. Gate impact: `interactive_compare.sh` `m_bond` session and affected `agent_compare.sh` interventions become known diffs (transcripts to regenerate).
- **Fix size:** S. **Depends on / group:** none.

## UB-25: a plot request past the last line kills `KaSimAgent` (Medium)

- **Severity:** Medium — agent process dies on a plausible client request (polling from the last offset) and the client hangs (unchanged).
- **Affects:** KaSimAgent (`simulation_detail_plot`), hence KappaSwitchman/kappy/JS clients (`simulation_plot(PlotLimit(offset=...))` hangs).
- **OCaml:** `core/api/kasim_runtime.ml` `select_observables` lines 113–129, `Array.sub plot_time_series start len` at line 127 (`len` clamped, `start` not; negative values unchecked); called from `manager_plot#get_plot` (lines 136–143).
- **Symptom:** offset > number of plot lines, or a negative offset/number of points: `Invalid_argument "Array.sub"` escapes, `Fatal error: exception Invalid_argument("Array.sub")`, exit 2; KappaSwitchman does not notice.
- **Rust:** `rust/crates/kasim/src/agent/mod.rs` (`select`, ~line 267) returns `None` on a bad range and the agent dies the same way. Covered by `dev/oracle/agent_compare.sh` (plot requests).
- **Fix:** clamp: `o = clamp 0 size offset`, `len = clamp 0 (size - o) nb` (cases in issue #25), so an offset at/past the end yields an empty series; or answer `` `Bad_request "invalid plot limit" ``; and make the agent request loop turn unexpected exceptions into error answers. Rust: same in `agent::select` (return an empty series / error answer). Gate impact: plot requests past the end in `agent_compare.sh` become known diffs; no golden change.
- **Fix size:** S. **Depends on / group:** UB-26 (agent robustness).

## UB-26: a bad `%def` value kills `KaSimAgent` (Low)

- **Severity:** Low — invalid input; the agent dies instead of answering the configuration error (unchanged).
- **Affects:** KaSimAgent `SimulationLoad` (JS UI, kappy): process exit 2, no error answer.
- **OCaml:** `core/api/kappa_facade.ml` `parse` lines 143–208: `Configuration.parse` at line 150, outside the `Lwt.catch` that starts at line 152 (handler `catch_error`, lines ~206–208). `core/term/configuration.ml` `parse` (line 38) raises `Malformed_Decl` for bad values.
- **Repro:** `%def: "seed" "abc"` loaded through KaSimAgent: `Fatal error: exception Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)`, exit 2.
- **Rust:** `rust/crates/kasim/src/agent/facade.rs` (`Facade::parse` ~line 231, `ParseError::Fatal` ~lines 226/233); the agent dies the same way. Covered by `dev/oracle/agent_compare.sh`.
- **Fix:** move `let conf, _, _, _ = Configuration.parse ...` inside the `Lwt.catch` body (only used there). Rust: map the configuration error to a normal error answer in `Facade::parse`, drop the `Fatal` path if unused. Gate impact: this case in `agent_compare.sh` becomes a known diff; no golden change.
- **Fix size:** S. **Depends on / group:** UB-25 (agent robustness).

## UB-27: an alarm past the time limit makes KaSim loop forever (Medium)

- **Severity:** Medium — silent infinite loop on a valid model and options (unchanged).
- **Affects:** KaSim (and agents) runs with `-u time -l L` and an alarm perturbation without backtrack effects whose next time is past `L` and before the next event.
- **OCaml:** `core/simulation/state_interpreter.ml` `perturbate_until_first_backtrack` lines 479–526: `one_time_advance` at line 495; failure branch `true, graph, state, dt'` at line 516 keeps `ti` in `stopping_times`, followed by the unconditional recursive call (lines 519–520); the `None` (non-finite `ti`) branch at line 491 also recurses unchanged. `core/simulation/counter.ml` `one_time_advance` lines 211–213. Called from `a_loop` when `ti < t + dt`.
- **Repro:** `%agent: E() %init: 49 E() E() -> E() @ 0.003 %mod: alarm 0.1 [true] do $PRINT "x";` with `-mode batch -seed 322849564 -u time -l 0.05 -syntax 4`: never ends, no output (first event at t ≈ 7). Found by the fuzzer (a run spun for 30 h).
- **Cause:** first pass: clock moved to `ti`, check fails, `stop = true` returned but ignored; next pass `dti = 0`, fails again with the same `dt`: tail-recursive loop.
- **Rust:** `rust/crates/kappa-sim/src/state_interpreter.rs` (`perturbate_until_first_backtrack`, ~line 561), same loop. Pinned by `rust/crates/kasim/tests/fuzz_regressions.rs` case `rust/tests/fuzz_regressions/07_alarm_past_time_limit_hangs` (both KaSims still running after 3 s); the fuzzer records "OCaml and Rust hang" skips.
- **Fix:** in the failure branch return `(true, graph, state, dt', false)` instead of recursing; in the `None` branch drop the non-finite stopping time (`state.stopping_times <- tail`) before recursing. Check that the final time and last plot line match the regular "next event past the limit" path. Rust: same two changes. Gate impact: case 07 becomes a normal run ending at the limit (update the case); fuzzer must accept "OCaml hangs, Rust ends" for this class; no integration golden changes.
- **Fix size:** S. **Depends on / group:** fuzzer-hang group (UB-28, UB-29).

## UB-28: `$ADD` of an infinite quantity never ends (Low)

- **Severity:** Low — degenerate input (infinite or ≥ 2^53 quantity); ends with `Out of memory` after minutes (unchanged).
- **Affects:** KaSim and agents (interventions in `%mod` or interactive).
- **OCaml:** `core/dataStructures/nbr.ml` `maybe_iteri` lines 161–167 (recurses while `n > 0` with `pred n`); `core/simulation/state_interpreter.ml` `ITER_RULE` effect lines 99–118 (`Nbr.maybe_iteri` at line 106).
- **Repro:** `%agent: C() %init: 1 C() %mod: [E] = 0 do $ADD (19 / 0.0) C();`: agents are added until `Out of memory`, exit 3. Also any float ≥ 2^53 (`n -. 1. = n`). `$DEL inf` terminates (`force_rule` returns `None` once nothing matches).
- **Rust:** the `Modification::IterRule` arm of `rust/crates/kappa-sim/src/state_interpreter.rs` (~line 240), same `maybe_iteri` loop. No pinning test; the fuzzer (`dev/fuzz/kafuzz.py`) kills both after its timeout ("OCaml and Rust hang" skip), caps memory (`KAFUZZ_MEM_GB`) and skips OCaml `Out of memory` runs.
- **Fix:** in `ITER_RULE`, when the quantity is `F x` with `x >= 2^53` (includes infinity) and the rule has no LHS (`connected_components = [||]`, pure creation), raise a located `Malformed_Decl "Cannot apply an intervention an infinite number of times"` (or warn and skip); keep `$DEL inf`. Optionally convert finite quantities to an integer count once. Rust: same check in the `IterRule` arm. Gate impact: these fuzz cases become "Rust error, OCaml OOM" expected deviations; no golden change.
- **Fix size:** S. **Depends on / group:** fuzzer-hang group (UB-27, UB-29).

## UB-29: a fresh output file name is searched forever when `open` fails for another reason (Low)

- **Severity:** Low — only under resource exhaustion/permission errors; silent hang instead of an error (unchanged).
- **Affects:** KaSim (snapshots `$SNAPSHOT`/deadlock dumps, cflow files, `inputs.ka`, flux maps) and other tools using `Kappa_files.open_out_fresh`.
- **OCaml:** `core/cli/kappa_files.ml` `aux_open_out_fresh` lines 38–44 (`with Sys_error _ -> aux_open_out_fresh base (succ v) ext`), `open_out_fresh` lines 46–67 (falls back on any `Sys_error`, lines 59, 67). Callers: `with_snapshot`, the cflow output, `Outputs` for `inputs.ka`.
- **Repro:** `%mod: [true] do $PRINT "x" > "p_".[E].".txt"; $SNAPSHOT "f.ka"; repeat [true]` (`$PRINT` files stay open), run under `prlimit --nofile=32`: once descriptors run out, the next `$SNAPSHOT` tries `f_N~0.ka`, `~1`, ... forever (fuzzer hit it after 16 376 events on the batch nodes).
- **Rust:** `rust/crates/kasim/src/kappa_files.rs` (`KappaFiles::open_out_fresh`, ~line 212; 63-bit wrapping counter) and `rust/crates/kappa-params/src/kappa_files.rs` (`aux_open_out_fresh` ~line 107, `open_out_fresh` ~line 119). `rust/crates/kasim/src/main.rs` also holds the eventfd OCaml's `Lwt_unix` opens so the limit is hit at the same event. Pinned by `rust/crates/kasim/tests/fuzz_regressions.rs` case `rust/tests/fuzz_regressions/08_fresh_file_name_retries_forever`.
- **Fix:** retry only when the name exists: `with Sys_error _ as e -> if Sys.file_exists name then aux_open_out_fresh base (succ v) ext else raise e`; same rule for the first two attempts in `open_out_fresh` (or `Unix.openfile` with `O_EXCL` and match `EEXIST`); optional retry cap. Rust: same in both ports. Gate impact: case 08 changes to expect the `Sys_error` exit; this fuzz class becomes an expected deviation; no golden change. The eventfd emulation can then go.
- **Fix size:** S. **Depends on / group:** fuzzer-hang group (UB-27, UB-28).

## UB-30: a valid rule dies on `assert false` in `Edges.remove_internal` (Medium)

- **Status (2026-12-22):** **cause found: UB-18; the repro is fixed in Rust by the UB-18 fix (2026-12-22).** In `'r2'` the two `E` CCs (each with the counter `r` or the bond `y`, i.e. multi-agent CCs) were picked on the same `E`; OCaml's `disjoint_union` missed the overlap at the split root, the rule was applied on the non-injective matching and both CCs rewrote `s1` of that agent, so the second `remove_internal` found no state. With UB-18 fixed the pick is a clash (null event): the patched OCaml KaSim (UB-18.patch) and the Rust KaSim both end normally (exit 0, `Clashing instance: 100.00%`, identical outputs; unpatched OCaml exit 3; PBS 318964). The fuzz regression case `rust/tests/fuzz_regressions/11_assert_text_edges_remove_internal` now has `"patched_oracle": "UB-18"` (run against the patched oracle, skipped without it). The counters-compiler candidates below are not needed for this repro; keep the entry open until another repro (without overlapping CCs) is ruled out.
- **Severity:** Medium — changed from Low: a valid model crashes (exit 3) on the first application of a valid rule, i.e. a crash on valid input per the scale. Root cause not isolated: if a created agent can lack the internal state of a site in `Edges`, other models could also be silently mis-simulated (rules testing that state would not match); re-evaluate (possibly High) once the cause is known.
- **Affects:** KaSim (and agents) on models that create agents with counters next to sites with internal states (at least two counters on the created agent).
- **OCaml:** failure in `core/siteGraphs/edges.ml` `remove_internal` lines 409–424, `| None -> assert false` at line 417 (`graph.tables <- None` already done at line 413, so the graph is unusable afterwards). Candidates for the cause: `core/grammar/lKappa_compiler.ml` `annotate_created_agent` (default states, `Signature.default_internal_state`), `core/grammar/counters_compiler.ml` `annotate_created_counters` (line 1148) and the chain building (`compile_counter_in_raw_agent`, `add_incr`).
- **Repro:** (fuzzer case322474, minimised)
  ```
  B(r[#], x[.]), ., . -> B(r[#], x[.]), E(s1{s2}[101], y[.]), E(r{=1}, p{=-1}, y[101]) @ 9.83
  %init: 18 B(r[.], x[.])
  %agent: B(r, x)
  %agent: E(s1{s2}, r{=1 / +=4}, p{=-2 / +=0}, y)
  'r2' E(s1{#}[.], r{>=1}), B(r[.], x[.]), E(s1{#}[.], y[#]) -> E(s1{s2}[.], r{+=0}), B(r[.], x[.]), E(s1{s2}[.], y[#]) @ [int] (17)
  ```
  `-seed 986970900 -u event -l 5 -syntax 4`: `File "core/siteGraphs/edges.ml", line 417, characters 14-20: Assertion failed`, exit 3. The agent matched by the third `r2` pattern is the second `E` created by the first rule, written without `s1` (`inputs.ka` prints `s1{s2}`); its `s1` slot has no state. Needs two counters on `E`; smaller variants do not fail.
- **Rust:** reproduced bit for bit (same event, same text; `rust/crates/kappa-sitegraph/src/edges.rs` `Edges::remove_internal` ~line 561). Pinned by `rust/crates/kasim/tests/fuzz_regressions.rs` case `rust/tests/fuzz_regressions/11_assert_text_edges_remove_internal`.
- **Fix:** first isolate (in the Rust port): dump the compiled first rule and check whether the `Instantiation.Create` actions of the second `E` carry `s1 = s2`; if yes, follow `Rule_interpreter.apply_*` → `Edges.add_agent`/`add_internal`; if no, bisect between `annotate_created_agent` and `Pattern_compiler.complete_with_creation` (hypothesis: counter-agent insertion shifts positional indexing of created agents/states). Fix the root cause so every created agent gets its default state for every site with states. Also replace the bare `assert false` with an `Internal_Error` naming agent and site, and do not clear `graph.tables` before the check. Gate impact: case 11 becomes a normal run; fuzzer expected deviation; rerun lockstep/integration on models creating agents with counters (trajectories may move if the cause affects other models).
- **Fix size:** L (cause unknown). **Depends on / group:** possibly UB-11/UB-12 (counter compilation).

## UB-31: `Pattern.raw_find_ty` (via `Model.of_yojson`): untyped node in a garbled environment hits `assert (i >= 0)` (Low)

- **Severity:** Low — crash with a bad message on invalid input (garbled trace); valid traces unaffected.
- **Affects:** KaStor (reading the environment of a trace: `Fatal error: exception Assert_failure(...)`, exit 2, instead of `Json error: ...`); any API/JS client loading a model with `Model.of_yojson`.
- **OCaml:** `core/term/pattern.ml` lines 103–109 (`raw_find_ty`, `assert (i >= 0)` at line 105, was "line 104"). Reached from `Pattern.of_yojson` (CC reader, lines 892–953; `nodes_by_type` built at line 942) → `raw_to_navigation` (line 325) → `raw_find_ty`; called by `Pattern.Env.of_yojson` ← `Model.of_yojson` (`core/term/model.ml` line 390, env read at line 398).
- **Symptom:** A garbled CC in which a node appears in `"nodes"` (or as a link target) but has no type in `"sorts"` makes KaStor die on `Assert_failure("core/term/pattern.ml", 105, 4)` instead of a JSON error. (The old entry blamed "a negative agent type"; a negative/out-of-range type instead raises `Invalid_argument "index out of bounds"` at `nodes_by_type.(ty)`, line 942, which belongs to UB-32.)
- **Cause:** `Pattern.of_yojson` builds `nodes_by_type` from `"sorts"` and the node table from `"nodes"` independently and never checks that they agree; the search in `raw_find_ty` runs below index 0 for an untyped node.
- **Rust:** `rust/crates/kappa-terms/src/pattern.rs` (`raw_find_ty`, ~line 274, returns `af(105)`; reader `cc_of_yojson`, ~line 1098). Pinned by `rust/crates/kappa-trace/tests/oracle_trace.rs` (`malformed_traces`: truncations and byte mutations of small traces must give the same steps or the same exception as OCaml).
- **Fix:** In `Pattern.of_yojson`, after building `nodes` and `nodes_by_type`, validate: every agent type in `"sorts"` satisfies `0 <= ty < Signature.size sig_decl`; every node id in `nodes` is in some `nodes_by_type` list; every `Link (n, s)` targets an existing node and a site `0 <= s < arity n`. Raise `Yojson.Basic.Util.Type_error ("...", x)` otherwise; `raw_find_ty` keeps its assertion as an internal invariant. Rust: same checks in `cc_of_yojson`, returning `Type_error`. Add regression tests (untyped node, link to unknown node, out-of-range type). Gate impact: `oracle_trace.rs` `malformed_traces` — mutants where OCaml gives `Assert_failure`/`Invalid_argument` and Rust now gives `Type_error` become expected deviations; `models_roundtrip` and all trace/KaStor goldens unchanged.
- **Fix size:** S. **Depends on / group:** UB-32 (same reader; fix together), UB-14 (`LKappa.rule_of_json`).

## UB-32: `Model.of_yojson` lets `Failure`/`Malformed_Decl`/`Invalid_argument` escape on bad JSON (Low)

- **Severity:** Low — crash with a non-JSON exception on invalid input only.
- **Affects:** KaStor (environment of a trace: `Fatal error: exception ...`, exit 2, instead of `Json error: ...`); API/JS clients loading a model from JSON.
- **OCaml:** `core/term/model.ml` lines 390–478 (`of_yojson`): `filenames = List.tl (...)` at line 400 (`Failure "tl"` on `[]`); `tokens`/`algs` via `NamedDecls.of_json` at lines 406–414 (`core/dataStructures/namedDecls.ml` `name_map_of_array`, lines 11–25, raises `Malformed_Decl` on a duplicate name); the only handler converts `Not_found` (lines 475–476). Unchecked indices: `Loc.of_compact_yojson` (`core/dataStructures/loc.ml` line 114, `` `Int i -> filenames.(i) ``; issue says 113), `Pattern.of_yojson` (`nodes_by_type.(ty)`, `core/term/pattern.ml` line 942), and the printers that index `env.rules`/`env.algs`/signatures with never-checked ids.
- **Symptom:** `"filenames": []` → `Failure "tl"`; duplicate `"algs"`/`"tokens"` names → `ExceptionDefn.Malformed_Decl`; out-of-range agent types, rule/alg/token ids or file indices → `Invalid_argument "index out of bounds"` (while reading or later when the model is printed). Only some malformed inputs become `Type_error` (`Json error: ...`).
- **Rust:** `rust/crates/kappa-terms/src/model.rs` (`Model::of_yojson`, ~line 197; `failure("tl")` at ~line 266). Pinned by `rust/crates/kappa-trace/tests/oracle_trace.rs` (`models_roundtrip`, `malformed_traces`).
- **Fix:** OCaml: replace `List.tl` by an explicit match raising `Type_error ("Empty filenames", x)`; extend the handler with `| Failure msg | Invalid_argument msg -> raise (Type_error ("Not a correct environment: " ^ msg, x))` and `| ExceptionDefn.Malformed_Decl (msg, _) -> raise (Type_error (... ^ msg, x))`; add a `check_env : t -> unit` at the end of `of_yojson` that validates agent types against `Signature.size`, rule ids (ast_rules, interventions) against the rule arrays, alg/token ids against `NamedDecls.size`, and file indices against `filenames`; bound-check the index in `Loc.of_compact_yojson` and the agent type in `Pattern.of_yojson` (UB-31). Rust: same in `Model::of_yojson` (map every decoding failure to `Type_error`, add the id validation), `cc_of_yojson` and the compact-loc reader in `kappa-ds`. Gate impact: `malformed_traces` mutants with non-JSON exceptions in OCaml become expected deviations; `models_roundtrip`, trace and KaStor goldens unchanged.
- **Fix size:** M (several readers in `kappa-terms`/`kappa-ds`, plus a validation pass). **Depends on / group:** UB-31, UB-14 (fix together: "Model.of_yojson validation").

## UB-33: `Trace.fold_trace` rejects valid traces whose top-level fields are in another order (Low)

- **Severity:** Low — valid-but-unusual input rejected with a clear message; traces written by KaSim are unaffected.
- **Affects:** KaStor (`KaStor <trace.json>`: `Json error: trace lacks the field "..." (at the right place)`) and the KaStor agent's `RUN` message (`core/cflow/kastor_mpi.ml` ~line 56), for traces rewritten by other tools (key-sorting pretty-printers, `jq`, extra fields).
- **OCaml:** `core/simulation/trace.ml`: `assert_field` lines 470–473, `read_trace_headers` 475–493, `fold_trace` 495–518, `get_headers_from_file` 528–542 (issue says 529; no caller in `core/`). Writers fixing the order: `init_trace_file` (455–468) and `core/api/kappa_facade.ml` (~565–586). The streaming step decoder is `read_step` (line 281).
- **Symptom:** A valid trace whose `uuid`/`dict`/`model`/`trace` fields are reordered, or that has an extra field, is rejected.
- **Cause:** fields are read positionally for streaming; the real constraint is only that `model` must be decoded before the steps are.
- **Rust:** `rust/crates/kappa-trace/src/read.rs` (`assert_field` ~line 250, `read_trace_headers` ~262, `read_model` ~279, `fold_trace` ~290, `get_headers_from_file` ~380). Pinned by `rust/crates/kappa-trace/tests/oracle_trace.rs` (`malformed_traces`, compares the exception text on mutated traces; `traces_match`).
- **Fix:** OCaml: rewrite `fold_trace` as a loop over the object fields: skip `uuid`/`dict`/unknown fields (`Yojson.Basic.skip_json`, remembering `uuid` for `get_headers_from_file`), decode `model` with `Model.of_yojson`, and for `trace` stream the steps with `read_sequence` if `model` is already known, else buffer the raw array and decode it with `read_step` after the loop. Missing fields give `trace lacks the field "model"` / `"trace"`; `dict` becomes optional. Rebuild `get_headers_from_file` on the same loop. Rust: same rewrite of `fold_trace`/`read_trace_headers`/`get_headers_from_file` in `read.rs`. Gate impact: `malformed_traces` mutants whose OCaml error is `... (at the right place)` become expected deviations (accepted, or a different message); `traces_match`, KaStor goldens and `integration_compare.sh`/`examples_compare.sh` on KaSim-written traces unchanged.
- **Fix size:** M (reader restructure + buffered slow path). **Depends on / group:** none.

## UB-34: `StoryProfiling.close_event` prints the "Interrupted" cell on the main logger (Low)

- **Severity:** Low — malformed profiling table and a stray word on stdout; no effect on stories.
- **Affects:** KaStor / KaSim story compression: `profiling.html` (row of an interrupted task shifted one column left) and the main logger (stdout gets a stray `Interrupted`). Reached when an event is left open, e.g. the dummy-graph branch of `Dag.graph_of_grid` (UB-64).
- **OCaml:** `core/profiling/storyProfiling.ml` `StoryStats.close_event` lines 344–431, branch `| current_task :: tail ->` (lines 403–422); the faulty `Loggers.print_cell (Remanent_parameters.get_logger parameter) "Interrupted"` is at lines 410–414 (old entry said "~400–410").
- **Symptom:** The "Interrupted" cell of an interrupted task goes to `get_logger`, while the row is opened/closed and the task cells printed on `get_profiler`.
- **Rust:** `rust/crates/kappa-params/src/story_profiling.rs` (`close_event`, ~line 241; faulty call ~line 300; module doc lines 11–15). Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (`profiling_vs_oracle`, compares main logger and profiler buffers byte for byte).
- **Fix:** OCaml: `Remanent_parameters.get_logger parameter` → `Remanent_parameters.get_profiler parameter` at line 412. Rust: `loggers::print_cell(get_profiler(parameters), "Interrupted")` in `close_event`; update the doc comment; add a regression test (open two events, close the outer one: profiler row starts with `Interrupted`, main logger empty). Gate impact: `profiling_vs_oracle` op sequences that close a non-innermost event become expected deviations; KaStor stdout changes only where an event was left open (check `oracle_kastor.rs`/`examples_compare.sh` outputs for a stray `Interrupted`; profiling.html is not compared).
- **Fix size:** S. **Depends on / group:** UB-64, UB-65 (story profiling; UB-64 is one way to reach this branch).

## UB-35: `Circular_buffers.clean` leaves `start`/`final` set, so iteration yields default values (Low, latent)

- **Severity:** Low (latent) — no production path cleans a circular-buffer logger.
- **Affects:** none observable (latent). Only caller `Loggers.flush_and_clean` is used by KaDE (`core/odes/odes.ml` ~2354, ~2424, ~2926) on `logger_err`, an *infinite* buffer; circular-buffer loggers are only created in `core/cflow/cflow_handler.ml` (lines 277–278) and never cleaned.
- **OCaml:** `core/dataStructures/circular_buffers.ml` lines 37–45 (`clean`); `iter` lines 28–35 walks from `start` to `final`. Caller `core/logging/loggers.ml` lines 350–354 (`flush_and_clean`).
- **Symptom:** After `clean`, `iter` (hence `Loggers.flush_buffer`, `Loggers.to_json`) yields as many default values (`""`) as the buffer held before: e.g. a second `flush_and_clean` prints two empty lines and `to_json` gives `[{"line":""},{"line":""}]` instead of `[]`.
- **Rust:** `rust/crates/kappa-logging/src/circular_buffers.rs` (`CircularBuffer::clean`, ~line 56). Pinned by `rust/crates/kappa-logging/tests/oracle_loggers.rs` (`loggers_vs_oracle`, `loggers_matrix_vs_oracle`: random logger ops including `flush_and_clean` on circular buffers).
- **Fix:** OCaml: `let clean t = Array.fill t.content 0 t.size t.default; t.start <- 0; t.final <- 0; t` (both 0 = the state of a fresh buffer). Rust: also set `self.start = 0; self.final_ = 0;` in `clean`; add a unit test (add two, clean, iter visits nothing; logger `to_json` gives `[]`). Gate impact: `oracle_loggers.rs` sequences that `flush_and_clean` a circular-buffer logger and read it again become expected deviations; no tool output changes.
- **Fix size:** S. **Depends on / group:** none.

## UB-36: `StoryProfiling.int_of_json` reports "Not a correct float" for an int field (Low, latent)

- **Severity:** Low (latent) — wrong text in an error on invalid input; no production caller (changed from Low: added "latent").
- **Affects:** none observable in the tools: `log_info_of_json` is only reachable by API users decoding a `log_info` (`Story_json.message_of_json`, `core/cflow/story_json.ml` line 150, decodes stories with `(fun _ -> ())`).
- **OCaml:** `core/profiling/storyProfiling.ml` lines 547–549 (`StoryStats.int_of_json`, copy-pasted from `float_of_json` at 543–545); used by `log_info_of_json` (lines 551–567).
- **Symptom:** A non-integer `next_depth`/`branch`/`cut` raises `Type_error ("Not a correct float", x)`.
- **Rust:** `rust/crates/kappa-params/src/story_profiling.rs` (`int_of_json`, ~line 426; message at ~line 429). Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (`profiling_vs_oracle`, `of_json` op).
- **Fix:** OCaml: message `"Not a correct int"` in `int_of_json` (optionally use `JsonUtil.to_int ~error_msg:"next_depth"` etc. to name the field). Rust: same string in `int_of_json`; unit test with `next_depth = "x"`. Gate impact: `profiling_vs_oracle` decodes of malformed int fields become expected deviations (message only); no tool output changes.
- **Fix size:** S. **Depends on / group:** none (same text-bug family as UB-39).

## UB-37: `Exception_without_parameter.exn_to_json` has an unreachable `Unix.Unix_error` branch with a wrong key (Cosmetic, latent)

- **Severity:** Cosmetic (latent) — dead code; output is always the `"UnixLabels.Unix_error"` encoding, which `exn_of_json` reads (changed from Low (latent): no observable effect at all).
- **Affects:** none observable. (Would affect the `errors` field of KaSa JSON outputs — `KaSa_json.ml` line 38, `remanent_state.ml` lines 333/454, `export_to_json.ml` line 220, `kasa_mpi.ml`, `kasa_client.ml` line 17 — only if the first branch were removed.)
- **OCaml:** `core/parameters/exception_without_parameter.ml`: `exn_to_json` lines 29–66 (live `UnixLabels.Unix_error` case 42–52; dead `Unix.Unix_error` case 53–63 writing key `"Unix.Unix.error"`, which `exn_of_json` does not accept); `exn_of_json` lines 81–126 (accepts `"UnixLabels.Unix_error"` 97–106 and `"Unix.Unix_error"` 107–116); `stringlist_of_exception` lines 179–200 has the same dead pair at lines 192/193.
- **Symptom:** `UnixLabels.Unix_error` is the same exception as `Unix.Unix_error` (`exception Unix_error = Unix.Unix_error`), so the second case never matches; the compiler does not flag it.
- **Rust:** `rust/crates/kappa-params/src/exception_without_parameter.rs` (`exn_to_json` ~line 47, comment at ~61 "the first case wins"; `stringlist_of_exception` ~253; `exn_of_json` ~129 accepts both keys). Rust has a single `Exn::UnixError` case: it already behaves like the fix. Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (`exn_vs_oracle`).
- **Fix:** OCaml: delete the dead `Unix.Unix_error` cases in `exn_to_json` and `stringlist_of_exception` (keep one case writing `"UnixLabels.Unix_error"`; keep both keys in `exn_of_json`); drop `JsonUtil.of_unix_error` if then unused. Rust: nothing to change if the key is kept; add a round-trip unit test (`exn_of_json(exn_to_json(e)) == e` for a Unix error). Gate impact: no observable diff.
- **Fix size:** S. **Depends on / group:** UB-38 (same file; fix in one commit; also `Stream.Error` printed without parentheses).

## UB-38: `Exception_without_parameter.stringlist_of_exception` prints `Scanf.Scan_failure` as `Scanf.Scan.failure(` (Low)

- **Severity:** Low — wrong exception name in error/warning text; no run in the corpora raises `Scan_failure`.
- **Affects:** error/warning lines printed through `core/error_handlers/exception.ml` (`safe_warn` ~24–35, `print_for_KaSim` ~85–115) on the main logger: KaSa, KaStor and static analyses called from KaSim, when an internal error carries a `Scanf.Scan_failure`.
- **OCaml:** `core/parameters/exception_without_parameter.ml` `stringlist_of_exception` lines 179–200, typo at line 190 (`"Scanf.Scan.failure("`).
- **Symptom:** `Scanf.Scan_failure "bad input"` prints as `Scanf.Scan.failure(bad input)`. JSON is unaffected (`exn_to_json` uses the key `"Scan_failure"`, line 40).
- **Rust:** `rust/crates/kappa-params/src/exception_without_parameter.rs` (`stringlist_of_exception`, ~line 253; arm `Exn::ScanFailure(x) => p(&["Scanf.Scan.failure(", x, ")"])` at ~line 266). Pinned by `rust/crates/kappa-params/tests/oracle_params.rs` (`exn_vs_oracle`, `errors_vs_oracle`).
- **Fix:** OCaml: `"Scanf.Scan_failure("` at line 190 (optionally `Stream.Error` → `"Stream.Error(" :: x :: ")"`). Rust: same string in `stringlist_of_exception`; unit test of the printed text. Gate impact: `exn_vs_oracle`/`errors_vs_oracle` printed text for generated `Scan_failure` exceptions becomes an expected deviation (JSON still compared); KaSa CLI goldens (`kasa_cli_compare.sh`) unchanged.
- **Fix size:** S. **Depends on / group:** UB-37 (same function).

## UB-39: `Graph_json.linestyle_of_json` reports "Not a correct headkind" for a bad line style (Low)

- **Severity:** Low — wrong text in an error on invalid input.
- **Affects:** KaStor clients decoding `STORY` messages (`Kastor_client.receive`, `core/api/kastor_client.ml` ~line 123 → `Story_json.of_json`, `core/cflow/story_json.ml` line 28 → `Graph_json.of_json`), on malformed graph JSON only.
- **OCaml:** `core/classical_graphs/graph_json.ml` lines 106–110 (`linestyle_of_json`, copy-pasted from `headkind_of_json` at 112–117); called by `directive_of_json` for `"linestyle"` (~lines 161–162).
- **Symptom:** An invalid line style raises `Type_error ("Not a correct headkind", x)`.
- **Rust:** `rust/crates/kappa-logging/src/graph_json.rs` (`linestyle_of_json`, ~line 129; message at ~line 134; module doc ~line 10). Pinned by `rust/crates/kappa-logging/tests/oracle_graph.rs` (`graph_vs_oracle`).
- **Fix:** OCaml: `"Not a correct linestyle"` in `linestyle_of_json` only. Rust: same string at ~line 134 (not the `headkind_of_json` one at ~144); update the doc; unit test decoding `"Wavy"`. Gate impact: `graph_vs_oracle` inputs with an invalid line style become expected deviations for the error text; no tool output changes.
- **Fix size:** S. **Depends on / group:** none (same family as UB-36).

## UB-40: `Graph_loggers.print_edge` (DOT) writes no separator between `label` and `style` (Cosmetic, latent)

- **Severity:** Cosmetic (latent) — changed from Low: Graphviz 2.44 accepts `[label="x"style="dotted"]` (attribute separators are optional in DOT), and no current caller emits a DOT edge with both a label and a line style.
- **Affects:** none observable today. DOT edges with a style: `Dag` conflict edges (`core/cflow/dag.ml` ~168–180, no label) and `Graph_loggers.print_one_to_n_relation` with `~style_one`/`~style_n` (`core/KaSa_rep/reachability_analysis/agent_trace.ml` ~1072–1074, no label).
- **OCaml:** `core/classical_graphs/graph_loggers.ml` `print_edge` (line 866ff), `Loggers.DOT` branch: the `edge_label` case (~935–947) sets `bool = true`, then the `edge_style` case (~950–961) prints `style="dotted"` (line 954) / `style="dashed"` (line 959) without `between_attributes_in_dot` (defined lines 106–110), unlike the following `edge_color`/`edge_arrowhead` cases.
- **Symptom:** An edge with both `Label "x"` and `LineStyle Dotted` prints `"a" -> "b" [label="x"style="dotted"]`.
- **Rust:** `rust/crates/kappa-logging/src/graph_loggers.rs` (`print_edge`, ~line 636; `match a.style` arms ~689–698, `style="dotted"` at ~692; helper `between_attributes_in_dot` ~128). Pinned by `rust/crates/kappa-logging/tests/oracle_graph.rs` (`graph_vs_oracle`).
- **Fix:** OCaml: call `between_attributes_in_dot logger bool` before both `style=` prints (a single space, the file's convention — not `, ` as the old entry said); output changes only for edges with both a label and a style. Rust: `between_attributes_in_dot(t, b)` before both prints; unit test expecting `[label="x" style="dotted"]`. Gate impact: `graph_vs_oracle` DOT edges with label + non-plain style become expected deviations; KaSa/KaStor DOT goldens unchanged.
- **Fix size:** S. **Depends on / group:** none.

## UB-41: `Int_storage_imperatif.expand_and_copy` drops the last slot or makes a short array (Low, latent)

- **Severity:** Low (latent) — no known KaSa/KaStor input triggers it.
- **Affects:** none observable today; potentially KaSa (all `Nearly_inf_Imperatif`/`Quick_Nearly_inf_Imperatif`/`Extend` storages in `Ckappa_sig`, `Cckappa_sig`, reachability domains, `Graphs`, `Union_find`) and KaStor (`Dag`).
- **OCaml:** `core/KaSa_rep/more_datastructures/int_storage.ml` lines 143–150 (`Int_storage_imperatif.expand_and_copy`; old entry said "~114–122"). Reached through `Nearly_infinite_arrays.expand` (lines 376–382) on every `set` past the end.
- **Symptom:** Storage holds keys `0..size` in `size + 1` slots, but `expand_and_copy` forgets the `+ 1`: growing blits only `dimension` slots (value at key `dimension` lost: later `get` returns `None` and logs "133:k"); shrinking keeps `size` but allocates `size` slots, so every later access to key `size` (get/set/free/iter/fold/for_all/fold2/print/free_all...) raises `Invalid_argument "index out of bounds"`; a negative size raises `Invalid_argument "Array.sub"`. Latent because `Nearly_infinite_arrays.set` never writes slot `size` (it expands as soon as `key >= dimension`); the grow case needs a slot filled by `init` (e.g. `Union_find.create`) followed by a `set` beyond it.
- **Rust:** `rust/crates/kappa-toolset/src/int_storage.rs` (`impl Storage for IntStorageImperatif`, `fn expand_and_copy`, ~line 339; every `Storage` op returns `Result<_, Exn>` partly to emulate this). Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (`int_storage_imperatif`, `nearly_inf_imperatif`, and the `Quick`/`Extend` variants; also covers `Array.make` raising for huge sizes).
- **Fix:** OCaml: grow branch `Array.blit array.array 0 array'.array 0 (dimension + 1)`; shrink branch `{ array = Array.sub array.array 0 (size + 1); size }`; `size < 0` → `create 0` + logged `invalid_arg ... Exit` (as `create`/`init` do). Rust: same in `IntStorageImperatif::expand_and_copy`; keep a grow-after-`init` and a shrink-then-fold regression test; later the `Result` plumbing used only for this can be simplified. Gate impact: `oracle_storage.rs` `expand_and_copy` sequences (grow after `init`, shrink) become expected deviations; rerun `kasa_reachability_oracle.sh`/`kasa_cli_compare.sh` and `oracle_kastor.rs` to confirm no output moves (none expected).
- **Fix size:** S (code) — M if the `Result` plumbing is simplified. **Depends on / group:** UB-42..45 (Int_storage).

## UB-42: `Int_storage_imperatif.fold2` skips the keys beyond the smaller storage (Low, latent)

- **Severity:** Low (latent) — no current caller is known to fold two storages of different sizes (KaSa callers not yet audited one by one).
- **Affects:** none observable known; potentially KaSa (`frontend/preprocess.ml`, `reachability_analysis/{common_static,bdu_dynamic_views,parallel_bonds,parallel_bonds_static,counters_domain_static}.ml`, mostly through `Quick`/`Map` variants).
- **OCaml:** `core/KaSa_rep/more_datastructures/int_storage.ml` lines 337–353 (`Int_storage_imperatif.fold2`); inherited by `Nearly_infinite_arrays` (`let fold2 = Basic.fold2`, line 407) and the outer level of `Extend`. `Quick_key_list` has its own correct `fold2`. `fold2_common` (lines 320–335) is **not** buggy: bounding by `min` is correct for keys bound in both.
- **Symptom:** `let size = min t1.size t2.size` bounds the loop, so keys present only in the larger storage above that bound never reach `f`/`g`.
- **Rust:** `rust/crates/kappa-toolset/src/int_storage.rs` (`impl Storage for IntStorageImperatif`, `fn fold2`, ~line 619; `NearlyInfiniteArrays::fold2` ~822 delegates). Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (`int_storage_imperatif`, `nearly_inf_imperatif`, `Extend` variants; op `fold2`).
- **Fix:** OCaml: `let size = max t1.size t2.size` and read each array through `let get t k = if k > t.size then None else t.array.(k)`, keeping the `f`/`g`/`h`/skip dispatch; leave `fold2_common` unchanged (add a comment). Rust: same in `IntStorageImperatif::fold2`. Gate impact: `oracle_storage.rs` `fold2` on storages of different sizes becomes an expected deviation; rerun the KaSa oracle suites (`kasa_reachability_oracle.sh`, `kasa_cli_compare.sh`) to confirm nothing moves.
- **Fix size:** S. **Depends on / group:** UB-41, UB-43..45 (Int_storage).

## UB-43: `Int_storage.Quick_key_list.free` leaves the key in the key list (Low, latent)

- **Severity:** Low (latent) — no known input triggers it; a plausible path exists via `Counters_domain.stabilize` (unverified).
- **Affects:** none observable known; potentially KaSa / KaSaAgent error log (spurious "133:k"/Exit warnings) and double visits in folds.
- **OCaml:** `core/KaSa_rep/more_datastructures/int_storage.ml` functor `Quick_key_list` (line 602): `free` lines 649–651; `set` 637–647 re-adds the key; readers `iter` 670–680, `fold` 682–690, `for_all` 692–709, `fold_with_interruption` 719–738, `fold2`/`fold2_common` 740–766. Possible path: `core/KaSa_rep/reachability_analysis/counters_domain.ml` ~853–873 frees a counter-store key when `MI.solve_all` has no solution.
- **Symptom:** `free` clears the slot but keeps the key in `keys`: later folds call `get` on it and log a spurious error; setting it again adds it a second time, so later folds visit it twice. (`free_all` is fine.)
- **Rust:** `rust/crates/kappa-toolset/src/int_storage.rs` (`impl<Bs: Storage> Storage for QuickKeyList<Bs>`, `fn free`, ~line 1343). Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (`quick_nearly_inf_imperatif`, `quick_key_list_int_storage`, `Extend` on `Quick`).
- **Fix:** OCaml: in `free`, read `old` with `Basic.unsafe_get` first; if `Some _`, return `{ basic; keys = List.filter (fun k -> compare k key <> 0) array.keys }`, else `{ array with basic }` (Basic.free already logged). Rust: same in `QuickKeyList::free` (`retain`). Gate impact: `oracle_storage.rs` sequences that `free` a bound key on a `Quick` storage then fold/set become expected deviations; rerun `kasa_reachability_oracle.sh` (counters models) and `kasa_cli_compare.sh` — only error-summary counts could move.
- **Fix size:** S. **Depends on / group:** UB-44, UB-45 (same functor); group Int_storage (UB-41..45).

## UB-44: `Quick_key_list.fold_with_interruption` drops errors logged by earlier steps (Low, latent)

- **Severity:** Low (latent) — only matters when the callback logs an error.
- **Affects:** none observable known; KaSa error log/summary (lost warnings) via every `fold_with_interruption` on a `*_quick_*` storage.
- **OCaml:** `core/KaSa_rep/more_datastructures/int_storage.ml` `Quick_key_list.fold_with_interruption` lines 719–738 (old entry "~722–733").
- **Symptom:** Each step calls `get parameters error head a` with the `error` bound before the loop and threads only `snd output`, so errors logged by all steps but the last are lost.
- **Rust:** `rust/crates/kappa-toolset/src/int_storage.rs` (`QuickKeyList::fold_with_interruption`, ~line 1478). Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (`quick_nearly_inf_imperatif`, `quick_key_list_int_storage`).
- **Fix:** OCaml: in the loop body `let error, b = output in let error, im = get parameters error head a in ...` (on `Sys.Break` keep returning `output`). Rust: thread the accumulator's error in `QuickKeyList::fold_with_interruption`; do it in the same change as UB-45 (`List.rev`). Gate impact: `oracle_storage.rs` `fold_with_interruption` sequences whose callback logs become expected deviations; rerun KaSa oracle suites — only warning counts in the error summary could move.
- **Fix size:** S. **Depends on / group:** UB-45 (same function, one commit), UB-43; group Int_storage.

## UB-45: `Int_storage.Quick_key_list`: `for_all`/`fold_with_interruption` visit newest first, `iter`/`fold` oldest first (Low, latent)

- **Severity:** Low (latent) — results do not depend on the order; only the order of callback side effects (logged warnings, which failing key stops `for_all`, where `Sys.Break` stops).
- **Affects:** none observable known; KaSa warning order (e.g. `Counters_domain` calls `Site_type_quick_nearly_Inf_Int_storage_Imperatif.for_all`, `core/KaSa_rep/reachability_analysis/counters_domain.ml` line 529, whose callback logs).
- **OCaml:** `core/KaSa_rep/more_datastructures/int_storage.ml` `Quick_key_list`: `init` 628–635 and `set` 637–647 build `keys` newest first; `iter` 670–680 and `fold` 682–690 use `List.rev`; `for_all` 692–709 and `fold_with_interruption` 719–738 do not.
- **Rust:** `rust/crates/kappa-toolset/src/int_storage.rs` (`QuickKeyList`: `for_all` ~1431, `fold_with_interruption` ~1478; `iter` ~1394, `fold` ~1411). Pinned by `rust/crates/kappa-toolset/tests/oracle_storage.rs` (`Quick` storages).
- **Fix:** OCaml: use insertion order everywhere: `aux (List.rev list) error` in `for_all`, `aux (List.rev list) (error, b)` in `fold_with_interruption`. Rust: iterate the key list reversed in `QuickKeyList::for_all`/`fold_with_interruption`. Gate impact: `oracle_storage.rs` `for_all`/`fold_with_interruption` on `Quick` storages with ≥2 keys become expected deviations; rerun KaSa oracle suites — only log order could move.
- **Fix size:** S. **Depends on / group:** UB-44 (same function; one commit), UB-43; group Int_storage.

## UB-46: `SetMap.Map.remove_with_logs` raises `Failure` instead of logging a missing key (Low, latent)

- **Severity:** Low (latent) — all current KaSa call sites check the key first.
- **Affects:** none observable known; would abort KaSa/KaSaAgent with an uncaught exception instead of a warning.
- **OCaml:** `core/dataStructures/setMap.ml` lines 1471–1484 (`Map.remove_with_logs`; `failwith` at 1481–1482; old entry "~994–1003" was the line quoted inside the stale message). Exposed as `Map.remove` in `core/KaSa_rep/more_datastructures/map_wrapper.ml` line 476; call sites in `frontend/prepreprocess.ml` (70, 90, 172), `frontend/preprocess.ml` (1405, 1418), `reachability_analysis/side_effects_domain.ml` (183), `counting_enumerating_species/counting_engine.ml` (157, 291).
- **Symptom:** The exception argument of `warn` is `failwith "..."`, which raises while the argument is evaluated: removing a missing key raises `Failure "Try to remove an association that is not defined in Map.remove"`. (`Set.remove_with_logs`, lines 763–774, correctly passes `Not_found`.)
- **Rust:** `rust/crates/kappa-toolset/src/map_wrapper.rs` (`pub mod map`, `fn remove`, ~line 1010, returns `Err(Exn::Failure(...))`). Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (`map_wrapper_int_setmap`, op `mremove`).
- **Fix:** OCaml: pass the exception value `(Failure "Try to remove an association that is not defined in Map.remove")` (or `Not_found`) and drop the stale `"SetMap line 994"` prefix. Rust: log the warning and return `(Errors, Map)` (drop the `Result`, simplifying callers). Gate impact: `oracle_setmap.rs` remove-missing-key sequences become expected deviations; KaSa outputs unchanged.
- **Fix size:** S (M if the `Result` removal ripples to callers). **Depends on / group:** UB-47..49 (SetMap/Map_wrapper).

## UB-47: `SetMap.Set.diff_with_logs` computes `a \ b`, not the symmetric difference (Low, latent)

- **Severity:** Low (latent) — the two KaSa callers only use it with `b ⊆ a`, where both definitions agree.
- **Affects:** none observable; KaSa dynamic contact map domain would be affected only if the invariant broke.
- **OCaml:** `core/dataStructures/setMap.ml`: signature doc lines 51–55 (`diff a b = minus (union a b) (inter a b)`), plain `Set.diff` 938–944 (symmetric), `Set.diff_with_logs` 946–955 (`| Private.Empty, _ -> error, empty`), `minus_with_logs` 965–974. Exposed as `Set.diff` in `map_wrapper.ml` line 418. Callers: `core/KaSa_rep/reachability_analysis/dynamic_contact_map_domain.ml` lines 325–327 and 462–464.
- **Symptom:** `{1} diff {2}` gives `{1}` instead of `{1, 2}` (same code as `minus_with_logs`).
- **Rust:** `rust/crates/kappa-toolset/src/map_wrapper.rs` (`pub mod set`, `fn diff`, ~line 522, delegates to minus). Callers `rust/crates/kappa-reachability/src/dynamic_contact_map_domain.rs` (~lines 238, 316, `wset::diff`). Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (`map_wrapper_int_setmap`, op `sdiff`).
- **Fix:** OCaml: `| Private.Empty, _ -> error, set2` in `diff_with_logs` (symmetric, as documented); in `dynamic_contact_map_domain.ml` call `Set.minus` instead of `Set.diff` (the code wants the new bonds). Rust: implement the symmetric difference in `set::diff`; switch the two `dynamic_contact_map_domain.rs` callers to `minus`. Gate impact: `oracle_setmap.rs` `sdiff` with `b ⊄ a` becomes an expected deviation; `kasa_reachability_oracle.sh` unchanged (verify).
- **Fix size:** S. **Depends on / group:** UB-46, UB-48, UB-49 (SetMap/Map_wrapper).

## UB-48: `SetMap.Map.map2_with_logs` drops the right subtree's errors for keys in both maps (Low, latent)

- **Severity:** Low (latent) — current callers' `h` callbacks never log.
- **Affects:** none observable; KaSa error log (`core/KaSa_rep/frontend/preprocess.ml` lines 1508, 1619 via `Map.map2`/`map2z`, `map_wrapper.ml` 485–486). KaDE's `StoreMap.map2_with_logs` (`core/odes/odes.ml` line 858) uses a `unit` error log: unaffected.
- **OCaml:** `core/dataStructures/setMap.ml` lines 1906–1926 (`Map.map2_with_logs`, faulty `h parameters errors data1 d2` at line 1925); `map2z_with_logs` (1929ff) builds on it.
- **Symptom:** In the `Some d2` branch `h` gets `errors` (log after the left subtree) instead of `error` (after the right subtree), so errors from the right subtree are overwritten.
- **Rust:** `rust/crates/kappa-toolset/src/map_wrapper.rs` (`fn map2_with_logs`, ~line 828; used by `map::map2` ~1046 and `map::map2z`). Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (`map_wrapper_int_setmap`, ops `map2`/`map2z`).
- **Fix:** OCaml: `| Some d2 -> h parameters error data1 d2` (and rename the bindings `error_left`/`error_right`). Rust: pass the right-subtree log to `h` in `map2_with_logs`. Gate impact: `oracle_setmap.rs` `map2`/`map2z` sequences whose `h` logs on a key with a non-empty right subtree become expected deviations; KaSa outputs unchanged.
- **Fix size:** S. **Depends on / group:** UB-46, UB-47, UB-49 (SetMap/Map_wrapper).

## UB-49: `Map_wrapper.Proj2.proj2`/`proj2_monadic` log a spurious warning when two keys project to the same pair (Low, latent)

- **Severity:** Low (latent) — the functor has no caller (KaSa uses the log-free `SetMap.Proj2`); maps are correct, only the error log is wrong.
- **Affects:** none observable.
- **OCaml:** `core/KaSa_rep/more_datastructures/map_wrapper.ml` functor `Proj2` (line 739): `proj2` lines 758–775 (`MC.add` at 770), `proj2_monadic` lines 777–797 (`MC.add` at 792); warning from `SetMap.Map.add_with_logs` (`core/dataStructures/setMap.ml` lines 1353–1367). Correct one-level analogue: `Proj.proj_map` (630–641) uses `add_or_overwrite`.
- **Symptom:** Merging two keys that land on the same `(f a, g a)` logs "Attempt to add an association over a former one in a map".
- **Rust:** `rust/crates/kappa-toolset/src/map_wrapper.rs` (`pub mod proj2`: `fn proj2` ~line 1609, `map::add` at ~1633; `fn proj2_monadic` ~1641, `map::add` at ~1678). Pinned by `rust/crates/kappa-toolset/tests/oracle_setmap.rs` (`map_wrapper_int_setmap`, ops `proj2`/`proj2_monadic`).
- **Fix:** OCaml: `MC.add_or_overwrite` instead of `MC.add` in both functions (or delete the unused functor). Rust: `map::add_or_overwrite` at both sites. Gate impact: `oracle_setmap.rs` `proj2*` sequences with colliding pairs become expected deviations (error log only); no tool output changes.
- **Fix size:** S. **Depends on / group:** UB-46..48 (SetMap/Map_wrapper).

## UB-50: `Dictionary.unsafe_allocate` does not reset `is_stabilized` (Low, latent)

- **Severity:** Low (latent) — `unsafe_allocate` has no caller in `core/`.
- **Affects:** none observable (mvbdu memo tables in `core/KaSa_rep/abstract_domains/mvbdu/boolean_mvbdu.ml` 54–66 use `Dictionary` but not `unsafe_allocate`).
- **OCaml:** `core/KaSa_rep/more_datastructures/dictionary.ml` lines 246–256 (`unsafe_allocate`); compare `allocate_uniquely_or_not` 197–234 (resets the flag at ~213–217), `stabilize` 183–191, `translate` 193–195, `iter` 258–269. Exported in `dictionary.mli` line 49.
- **Symptom:** After `unsafe_allocate` on a stabilized dictionary, `translate` of the new id returns `None` with a "missing entry" warning and `iter` does not see it.
- **Rust:** `rust/crates/kappa-toolset/src/dictionary.rs` (`Dictionary::unsafe_allocate`, ~line 341). Pinned by `rust/crates/kappa-toolset/tests/oracle_misc.rs` (`dictionary_matches`, op `unsafe_allocate`).
- **Fix:** OCaml: `{ dictionary with in_construction = hash; is_stabilized = false }`; document in `dictionary.mli` that re-allocating an existing value gives it a new id (the "unsafe" part). Rust: set `is_stabilized: false` in `unsafe_allocate`. Gate impact: `dictionary_matches` sequences with `unsafe_allocate` after stabilization then `translate`/`iter` become expected deviations; no tool output changes.
- **Fix size:** S. **Depends on / group:** none.

## UB-51: `Misc_sa.inter_list` returns the intersection in reverse (decreasing) order (Low, possibly not latent)

- **Severity:** Low — kept, but unverified: the old "latent" tag is dropped because the only caller chains two intersections, and a reversed intermediate list makes the second merge walk drop common elements. If real models reach that chain, KaSa under-approximates rule preconditions (would be Medium/High for the static analysis). Measure before deciding.
- **Affects:** possibly KaSa reachability analysis (rule preconditions → reachability results, dead rules, refinement lemmas) in `KaSa`/`KaSaAgent`.
- **OCaml:** `core/KaSa_rep/more_datastructures/misc_sa.ml` `rev_inter_list` lines 32–44 (ends with `List.rev rep`) and `inter_list` line 57 (`List.rev (rev_inter_list ...)`). Only caller: `Usual_domains.glb_list` (`core/KaSa_rep/reachability_analysis/usual_domains.ml` lines 14–22), used in `core/KaSa_rep/reachability_analysis/views_domain.ml` lines 1880, 1898, 1906, 2551, 2566, 2574 (`glb_list new_answer former_answer`, then `glb_list answer_contact_map new_answer`).
- **Symptom:** `inter_list compare [1;2;3] [1;2;3]` = `[3;2;1]`; `inter_list compare [1;2] (inter_list compare [1;2] [1;2])` = `[2]` instead of `[1;2]`.
- **Rust:** `rust/crates/kappa-toolset/src/misc_sa.rs` (`inter_list`, ~line 53; final `rep.reverse()` at ~71); caller `rust/crates/kappa-reachability/src/usual_domains.rs` (`glb_list`, ~line 47). Pinned by `rust/crates/kappa-toolset/tests/oracle_misc.rs` (`misc_matches`, op `inter_list`).
- **Fix:** OCaml: make `rev_inter_list` return `rep` (decreasing) and keep `inter_list = List.rev (rev_inter_list ...)` (increasing); `rev_inter_list` is not exported. Rust: drop the final `rep.reverse()` in `inter_list`. Gate impact: `misc_matches` `inter_list` with ≥2 common elements becomes an expected deviation; **rerun `dev/oracle/kasa_reachability_oracle.sh` and `kasa_cli_compare.sh`** — some models' reachability/dead-rule outputs may move (record them as known diffs, regenerate goldens). Before fixing, instrument `glb_list` (Rust) on the KaSa corpus to count calls where both inputs are `Val` with ≥2 elements and the result differs from the sorted intersection; that number settles the severity.
- **Fix size:** S (code); M if KaSa goldens move. **Depends on / group:** none.

## UB-52: `Working_list.pop` would loop forever on empty lists with a non-empty pool (Low, latent)

- **Severity:** Low (latent) — the state is unreachable through the API (`t` is abstract; `push`/`pop` keep `pool` in sync). Robustness issue, arguably not a user-visible bug.
- **Affects:** none observable (KaSa reachability fixpoint work list).
- **OCaml:** `core/KaSa_rep/more_datastructures/working_list.ml` `WlMake.pop` lines 86–96 (`is_empty` 52–54 tests only `pool`).
- **Symptom:** With `in_list = out_list = []` and a non-empty pool, `pop` recurses on the same value forever.
- **Rust:** `rust/crates/kappa-toolset/src/working_list.rs` (`pop`, ~line 88): the `None` arm (~line 121, comment "OCaml loops forever") returns `None` and keeps the list — Rust already deviates harmlessly. `rust/crates/kappa-toolset/tests/oracle_misc.rs` (`working_list_matches`) drives only `push`/`pop`, so it cannot reach (or pin) this state.
- **Fix:** OCaml: match `out_list, in_list`; on `[], []` log `Exception.warn ... Exit` and return `None, empty`; on `[], _` reverse; on `h :: tl, _` pop. Rust: add the logged warning (or `debug_assert!`) in the `None` arm; unit test building the inconsistent state directly. Gate impact: no observable diff.
- **Fix size:** S. **Depends on / group:** none.

## UB-53: `Blackboard_generation.add_step_strong`: created-agents event resets `pre_fictitious_list` to `[]` (Low)

- **Severity:** Low — strong compression only; visible only when a step's substitution phase writes no event (otherwise UB-55 overwrites the reset). Effect: missing closing fictitious checks in `finalize`, possibly different strong stories.
- **Affects:** KaStor `--strong` stories (and KaSim with strongly compressed stories, which runs KaStor).
- **OCaml:** `core/cflow/blackboard_generation.ml` `add_step_strong` (line 1417), created-agents block lines 2111–2323: `let fictitious_list = [] in` at line 2122, written back by `pre_fictitious_list = fictitious_list;` at line 2316 (non-empty branch 2285–2322). Since `side_effect = []` (line 2119) the value written is always `[]`. Read by `finalize` (line 3331). `add_step_up_to_iso = add_step_strong` (line 3393), called from `Blackboard.import` (`core/cflow/blackboard.ml` line 1966).
- **Symptom:** After a step that creates agents while an opening fictitious event exists (`init_step = Some nsid`), the list loses this step's `Lock_agent`/`Lock_links` mutexes and all earlier steps' wires, so `finalize` adds no closing event for them (and if the list stays empty, `finalize` returns early: UB-58). Also, the created actions are recorded at the opening fictitious event `nsid`, whose `pre_event`/`pre_kind_of_event` is never set (probably intended; undocumented).
- **Rust:** `rust/crates/kappa-cflow/src/blackboard_generation.rs` (`add_step_strong`, ~line 1446; created-agents block ~1755–1802: `let mut fictitious_list: Vec<PredicateId> = Vec::new();` ~1759, `bb.pre_fictitious_list = fictitious_list;` ~1798; module doc lines 27–34). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`; sweep PBS 311052).
- **Fix:** OCaml: in the created-agents block, leave `pre_fictitious_list` untouched (delete the dead side-effect fold and the `pre_fictitious_list = fictitious_list` field; `pre_nsteps = nsid` is a no-op and may go too). Rust: drop the local `fictitious_list` and the assignment at ~1798. Must ship with UB-55 + UB-56 (one commit). Gate impact: `blackboard_vs_ocaml` strong runs on affected stories; `oracle_kastor.rs` (`utilities_vs_oracle_kastor`, op `strong`); KaStor strong goldens via `examples_compare.sh`/`integration_compare.sh` with `RUST_TOOLS=KaStor` — record moved stories as known diffs.
- **Fix size:** M (as part of the UB-53/55/56 commit). **Depends on / group:** UB-55, UB-56 (same commit); UB-54, UB-57 (same block); UB-58.
- **Group UB-53..UB-58 (fix order):** (1) UB-54 + UB-57 in one commit: restructure the created-agents block so it returns only the blackboard (no `step_id` rebinding) and compute `creations_recorded` before it — no story change, only labels in debug/pre-blackboard prints. (2) UB-53 + UB-55 + UB-56 in one commit: thread a single `fictitious_list` from `pre_fictitious_list` *after* the created-agents block through all substitution events, cons each mutex once — these mask each other and must not be fixed separately (fixing UB-55 alone exposes UB-53 and spreads UB-56's duplicates). (3) UB-58 last (`finalize` always computes levels): largest observable effect (weak and strong), and its strong-mode effect depends on whether (2) left `pre_fictitious_list` empty, so measure it on top of (2). Then UB-59 (per-level counters, more meaningful once UB-58 yields non-`Highest` levels); UB-60 is independent.

## UB-54: `Blackboard_generation.add_step_strong`: step id rebound to an event id after the created-agents block (Low)

- **Severity:** Low — changes only mutex labels unless two steps' labels collide (not established on any trace); a collision would merge mutex columns and could change strong stories.
- **Affects:** KaStor `--strong`: labels in the printed pre-blackboard (debug) and `.sxw` grid dumps; stories only if a collision occurs.
- **OCaml:** `core/cflow/blackboard_generation.ml` `add_step_strong`: lines 2112–2118 (`let ..., step_id = match init_step with ... | Some nsid -> let nsid_void = nsid + 1 in let nsid_next = nsid + 1 in`), returns `nsid_void` at 2284 and `nsid_next` at 2322; later uses of the rebound value: 2397 (`Lock_side_effect (step_id, ...)` in substitution events), 2918 (rigid block), 3046/3087 (`(blackboard, step_id + 1)` returned). Caller `Blackboard.import` (`core/cflow/blackboard.ml` lines 1963–1968) folds from `PB.zero_step_id`.
- **Symptom:** `step_id` (one per trace step, used only in predicate labels) becomes `nsid + 1` (a `pre_event` index, a different numbering), so the step's later `Lock_side_effect` labels and the counter given to the next step jump. Distinctness of labels across steps (needed because `allocate`, line 565, shares a column between equal predicates) is no longer guaranteed.
- **Rust:** `rust/crates/kappa-cflow/src/blackboard_generation.rs` (`add_step_strong` ~1446; `step_id = nsid_void;` ~1791, `step_id = nsid_next;` ~1800; module doc 27–34). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`).
- **Fix:** OCaml: the created-agents block returns `error, log_info, blackboard` only; delete `nsid_void`/`nsid_next`, so the step returns `step_id + 1` of the caller's counter (as weak `add_step`). Rust: remove the two assignments (`step_id` no longer `mut`). Before fixing, add a Rust debug assertion (labels strictly increasing across steps) and run the oracle traces to learn whether a collision ever happens. Gate impact: `blackboard_vs_ocaml` strong runs whose printed pre-blackboard shows labels become expected deviations; no KaStor story change expected unless a collision is found.
- **Fix size:** S. **Depends on / group:** UB-57 (same block; commit together, step 1), UB-53.
- **Group UB-53..UB-58 (fix order):** (1) UB-54 + UB-57 in one commit: restructure the created-agents block so it returns only the blackboard (no `step_id` rebinding) and compute `creations_recorded` before it — no story change, only labels in debug/pre-blackboard prints. (2) UB-53 + UB-55 + UB-56 in one commit: thread a single `fictitious_list` from `pre_fictitious_list` *after* the created-agents block through all substitution events, cons each mutex once — these mask each other and must not be fixed separately (fixing UB-55 alone exposes UB-53 and spreads UB-56's duplicates). (3) UB-58 last (`finalize` always computes levels): largest observable effect (weak and strong), and its strong-mode effect depends on whether (2) left `pre_fictitious_list` empty, so measure it on top of (2). Then UB-59 (per-level counters, more meaningful once UB-58 yields non-`Highest` levels); UB-60 is independent.

## UB-55: `Blackboard_generation.add_step_strong`: only the last substitution event's mutexes are kept (Low)

- **Severity:** Low — strong compression only; the lost wires are still closed by the rigid event through `nlist`, only the `finalize` closing case is missing. Impact on stories unmeasured.
- **Affects:** KaStor `--strong` stories (and KaSim strong story compression).
- **OCaml:** `core/cflow/blackboard_generation.ml` `add_step_strong`: line 2076 (`let fictitious_list = blackboard.pre_fictitious_list in`, read before the created-agents block); substitution fold lines 2326–2642 (inner side-effect fold starts from that value at ~2460–2467); line 2631 (`pre_fictitious_list = fictitious_list;`) written by each non-empty substitution event. Read by `finalize` (3331).
- **Symptom:** The folds thread only `(error, log_info, blackboard, init_step, nlist)`; each substitution event restarts from the 2076 value and overwrites `pre_fictitious_list`, dropping the `Lock_side_effect` mutexes of earlier substitution events of the step. This rewrite also undoes UB-53's reset (the 2076 value predates the created-agents block).
- **Rust:** `rust/crates/kappa-cflow/src/blackboard_generation.rs` (`add_step_strong`: `let fictitious_list_2076 = bb.pre_fictitious_list.clone();` ~1753, `let mut fictitious_list = fictitious_list_2076.clone();` per substitution event ~1821, `bb.pre_fictitious_list = fictitious_list;` ~1910; module doc 27–34). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`).
- **Fix:** OCaml: thread `fictitious_list` through both folds, starting from `blackboard.pre_fictitious_list` *after* the created-agents block, including events that take the empty-map `then` branch (~2600) so their mutexes are not lost; write `pre_fictitious_list` once after the fold. Rust: replace `fictitious_list_2076` by a single `fictitious_list` carried through the substitution loops (initialized from `bb.pre_fictitious_list` after the created-agents block) and assign it once at the end. Same commit as UB-53 and UB-56. Gate impact: `blackboard_vs_ocaml` strong runs; `oracle_kastor.rs` `strong`; KaStor strong goldens (`examples_compare.sh`/`integration_compare.sh`, `RUST_TOOLS=KaStor`) — record moved stories.
- **Fix size:** M (with UB-53/56). **Depends on / group:** UB-53, UB-56 (same commit), UB-58.
- **Group UB-53..UB-58 (fix order):** (1) UB-54 + UB-57 in one commit: restructure the created-agents block so it returns only the blackboard (no `step_id` rebinding) and compute `creations_recorded` before it — no story change, only labels in debug/pre-blackboard prints. (2) UB-53 + UB-55 + UB-56 in one commit: thread a single `fictitious_list` from `pre_fictitious_list` *after* the created-agents block through all substitution events, cons each mutex once — these mask each other and must not be fixed separately (fixing UB-55 alone exposes UB-53 and spreads UB-56's duplicates). (3) UB-58 last (`finalize` always computes levels): largest observable effect (weak and strong), and its strong-mode effect depends on whether (2) left `pre_fictitious_list` empty, so measure it on top of (2). Then UB-59 (per-level counters, more meaningful once UB-58 yields non-`Highest` levels); UB-60 is independent.

## UB-56: `Blackboard_generation.add_step_strong`: substitution side-effect mutex consed twice onto the fictitious list (Low)

- **Severity:** Low — performance/size: an extra identical closing case per affected wire; kept stories should not change (same test and action).
- **Affects:** KaStor `--strong`: pre-blackboard size, column lengths, short event ids, printed pre-blackboard and `.sxw` dumps; solver work.
- **OCaml:** `core/cflow/blackboard_generation.ml` `add_step_strong`, substitution side-effect fold (~2359–2468): first cons at line 2406 (`let fictitious_list = predicate_id :: fictitious_list in`), second at line 2456 (`predicate_id :: fictitious_list,` in the fold result). The created-agents (2220) and rigid (2968) blocks cons once. `finalize` (3331) calls `add_fictitious_action` (line 1029) per occurrence.
- **Symptom:** An ambiguous substitution side effect's `Lock_side_effect` wire gets two closing cases at the fictitious observable event (counters `v`, `v+1`). Because of UB-55 the duplicates survive only for the last substitution event of a step.
- **Rust:** `rust/crates/kappa-cflow/src/blackboard_generation.rs` (`handle_side_effects` ~line 1180: `double_cons` parameter ~1195, `if double_cons { fictitious_list.push(predicate_id); }` ~1210; substitution call site passes `true` ~1840). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`).
- **Fix:** OCaml: delete the cons at line 2406; optionally `List.sort_uniq compare` the list in `finalize` as a safeguard. Rust: remove the `double_cons` parameter and its push. Same commit as UB-53/UB-55. Gate impact: `blackboard_vs_ocaml` strong runs (event counts per predicate, printed pre-blackboard); `oracle_kastor.rs` `strong` and KaStor strong goldens should not change stories — confirm.
- **Fix size:** S (part of the M UB-53/55/56 commit). **Depends on / group:** UB-55, UB-53 (same commit).
- **Group UB-53..UB-58 (fix order):** (1) UB-54 + UB-57 in one commit: restructure the created-agents block so it returns only the blackboard (no `step_id` rebinding) and compute `creations_recorded` before it — no story change, only labels in debug/pre-blackboard prints. (2) UB-53 + UB-55 + UB-56 in one commit: thread a single `fictitious_list` from `pre_fictitious_list` *after* the created-agents block through all substitution events, cons each mutex once — these mask each other and must not be fixed separately (fixing UB-55 alone exposes UB-53 and spreads UB-56's duplicates). (3) UB-58 last (`finalize` always computes levels): largest observable effect (weak and strong), and its strong-mode effect depends on whether (2) left `pre_fictitious_list` empty, so measure it on top of (2). Then UB-59 (per-level counters, more meaningful once UB-58 yields non-`Highest` levels); UB-60 is independent.

## UB-57: `Blackboard_generation.add_step_strong`: created-agent actions keyed on two readings of `init_step` (Low, latent)

- **Severity:** Low (latent) — changed from Low: the inconsistent state cannot occur with the current code (see Symptom); it is a fragile invariant, not an observed bug.
- **Affects:** none observable (would be KaStor `--strong`: `Create` actions on no wire).
- **OCaml:** `core/cflow/blackboard_generation.ml` `add_step_strong`: created-agents block runs on `init_step` at lines 2111–2115 (`None` → skipped); substitution phase can turn `None` into `Some _` via `init_fictitious_action` at lines 2407–2409 (threaded out at 2327); rigid block lines 2869–2874 includes `create_actions` only when the post-substitution `init_step` is `None` (match at 2870–2872).
- **Symptom:** If the substitution phase were first to open the fictitious event, neither block would record the step's creations. But the mutex phase (fold at ~1801–2002) iterates over the same `old_agents_potential_substitution` map as the substitution phase (fold ending at ~2640) and calls `init_fictitious_action` for every key (line 1818), so `init_step` is already `Some _` before the created-agents block whenever the substitution phase has anything to iterate; the two readings always agree.
- **Rust:** `rust/crates/kappa-cflow/src/blackboard_generation.rs` (`add_step_strong`: `if let Some(nsid) = init_step` ~1756; `init_step = st;` in the substitution loop ~1846; rigid block `match init_step { None => create ++ sure, Some(_) => sure }` ~2007–2010). `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`) cannot exercise the path.
- **Fix:** OCaml: `let creations_recorded = (init_step <> None)` before the created-agents block; rigid block uses `if creations_recorded then sure_actions else create_actions @ sure_actions`. Rust: same, plus `debug_assert_eq!(init_step.is_some(), creations_recorded)` after the substitution loop. Commit with UB-54 (same block, step 1). Gate impact: no observable diff (if `blackboard_vs_ocaml` moves, investigate).
- **Fix size:** S. **Depends on / group:** UB-54 (same commit), UB-53.
- **Group UB-53..UB-58 (fix order):** (1) UB-54 + UB-57 in one commit: restructure the created-agents block so it returns only the blackboard (no `step_id` rebinding) and compute `creations_recorded` before it — no story change, only labels in debug/pre-blackboard prints. (2) UB-53 + UB-55 + UB-56 in one commit: thread a single `fictitious_list` from `pre_fictitious_list` *after* the created-agents block through all substitution events, cons each mutex once — these mask each other and must not be fixed separately (fixing UB-55 alone exposes UB-53 and spreads UB-56's duplicates). (3) UB-58 last (`finalize` always computes levels): largest observable effect (weak and strong), and its strong-mode effect depends on whether (2) left `pre_fictitious_list` empty, so measure it on top of (2). Then UB-59 (per-level counters, more meaningful once UB-58 yields non-`Highest` levels); UB-60 is independent.

## UB-58: `Blackboard_generation.finalize` ignores event priorities when there is no fictitious wire (Low)

- **Severity:** Low — kept: stories stay valid compressions, but the configured heuristic is ignored, which changes the solver's branching order and so which stories are found/kept, their order and the compression statistics. Probably the largest observable effect in UB-53..60; reconsider Medium once the number of changed stories is measured.
- **Affects:** KaStor `--weak` and `--strong` (and KaSim story compression): stories found, their order, statistics/timings. Causal mode (`Priority.causal`, all `Highest`) unaffected.
- **OCaml:** `core/cflow/blackboard_generation.ml` `finalize` lines 3331–3391: `| [] -> error, log_info, blackboard` at line 3334 returns early; the level loop `A.iteri ... A.set blackboard.pre_level_of_event i level` (lines 3373–3381) is only in the `| _ ->` branch. `pre_level_of_event` defaults to `A.make 1 Priority.highest` (line 985). Consumers: `Blackboard.import` copies levels (`core/cflow/blackboard.ml` line 1016) and calls `PB.finalize` (line 1994); `Propagation_heuristics.next_choice` (`core/cflow/propagation_heuristics.ml` ~274–300) tries levels highest to lowest.
- **Symptom:** With an empty `pre_fictitious_list` (common in weak compression without ambiguous side effects; in strong mode for stories without substitution ambiguity, or after UB-53) every event keeps level `Highest`, e.g. `Init`/`Subs`/`Dummy` events do not get `High` under `Priority.weak`.
- **Rust:** `rust/crates/kappa-cflow/src/blackboard_generation.rs` (`finalize`, ~line 2136; early `if blackboard.pre_fictitious_list.is_empty() { return ... }` at ~2144; module doc lines 35–37). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`, compares levels for weak/strong/heuristic runs).
- **Fix:** OCaml: split `finalize` into (a) `match pre_fictitious_list with [] -> unchanged | l -> add closing fictitious event + observable (pre_nsteps, pre_observable_list, pre_fictitious_observable, add_fictitious_action over l)` and (b) always: collect the observables' agents and run the level loop (optionally only over `0 .. pre_nsteps`). Rust: same restructure of `finalize`. Gate impact: `blackboard_vs_ocaml` weak/strong runs without fictitious wires (levels); `oracle_kastor.rs` `utilities_vs_oracle_kastor` (`weak`, `strong`); KaStor goldens via `examples_compare.sh`/`integration_compare.sh` with `RUST_TOOLS=KaStor` — count and record moved stories as known diffs.
- **Fix size:** M (small code change, many known diffs). **Depends on / group:** UB-53/55/56 (fix after them), UB-59 (fix after this).
- **Group UB-53..UB-58 (fix order):** (1) UB-54 + UB-57 in one commit: restructure the created-agents block so it returns only the blackboard (no `step_id` rebinding) and compute `creations_recorded` before it — no story change, only labels in debug/pre-blackboard prints. (2) UB-53 + UB-55 + UB-56 in one commit: thread a single `fictitious_list` from `pre_fictitious_list` *after* the created-agents block through all substitution events, cons each mutex once — these mask each other and must not be fixed separately (fixing UB-55 alone exposes UB-53 and spreads UB-56's duplicates). (3) UB-58 last (`finalize` always computes levels): largest observable effect (weak and strong), and its strong-mode effect depends on whether (2) left `pre_fictitious_list` empty, so measure it on top of (2). Then UB-59 (per-level counters, more meaningful once UB-58 yields non-`Highest` levels); UB-60 is independent.

## UB-59: `Blackboard.import` counts unresolved events per level over 1..n instead of 0..n-1 (Low, latent)

- **Severity:** Low (latent) — changed from Low: the per-level counters are only decremented (`Propagation_heuristics` line 4144 via `B.n_unresolved_events_at_level`) and read back only by `dec` (line ~1276); no solver decision depends on them (the solver stops on `n_unresolved_events`), so stories cannot change.
- **Affects:** none observable in stories; counter values in debug prints and the undo-stack entries `dec` records when a counter would saturate at 0.
- **OCaml:** `core/cflow/blackboard.ml` `import` (line 849), lines 985–1002 (`aux k` with `if k = 0 then ...`, started by `aux n_events ...` at line 1002); `n_events = pre_nsteps + 1` (`core/cflow/blackboard_generation.ml` line 3414). `Blackboard.dec` saturates at 0 (~line 1675).
- **Symptom:** Levels of events `n_events .. 1` are counted: event 0 is never counted and the nonexistent slot `n_events` (default `Highest` from `Mods.DynArray.get`) is.
- **Rust:** `rust/crates/kappa-cflow/src/blackboard.rs` (`import_preblackboard`, ~line 916; loop `let mut k = n_events; while k != 0 { ... }` ~1015–1023). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`, compares the imported blackboard and `N_unresolved_events_at_level` reads).
- **Fix:** OCaml: `if k < 0 then ... else ...` and start with `aux (n_events - 1)`. Rust: iterate `(0..n_events).rev()`. Gate impact: `blackboard_vs_ocaml` per-level counters (when event 0's level ≠ `Highest`, i.e. mostly after UB-58) become expected deviations; no KaStor story/golden change expected.
- **Fix size:** S. **Depends on / group:** UB-58 (fix after it); cflow blackboard group (UB-53..60).

## UB-60: `Blackboard.print_blackboard` discards errors logged while printing older stack levels (Low, latent)

- **Severity:** Low (latent) — debug-only printer; printed bytes are unaffected.
- **Affects:** none observable in normal runs (debug builds only: error log/profiling info returned by the printer).
- **OCaml:** `core/cflow/blackboard.ml` `print_blackboard` (line 719), lines 774–786 (`let _ = List.fold_left ... blackboard.stack`). Errors can come from `print_assignment` → ... → `get_case` ("Dereferencing null pointer", lines 479–491). Callers: `Blackboard.branch`/`reset_last_branching` in debug mode (~1707, 1731, 1754) and `Utilities.print_musical_grid` (`core/cflow/utilities.ml` line 457), called by `Compression_main` only in `debug_mode` (line 226).
- **Symptom:** The fold result over the older stack levels (error log and `log_info`) is thrown away; the function returns the values from before that fold.
- **Rust:** `rust/crates/kappa-cflow/src/blackboard.rs` (`print_blackboard`, ~line 817; discarded copy `let (mut e2, mut l2) = (error.clone(), log_info.clone());` ~863–872). Pinned by `rust/crates/kappa-cflow/tests/oracle_blackboard.rs` (`blackboard_vs_ocaml`, which calls `print_blackboard` periodically and compares bytes and error log).
- **Fix:** OCaml: `let error, log_info = List.fold_left ... in` instead of `let _ = ...`. Rust: thread `error`/`log_info` through the loop instead of the clones. Gate impact: no observable diff expected (only error logs on invalid blackboards; `blackboard_vs_ocaml` should stay identical on valid ones).
- **Fix size:** S. **Depends on / group:** none (cflow blackboard group, independent).

## UB-61: `Dag.aux_outer` (story table) merges a story without comparing canonical forms (High)

- **Severity:** High — changed from Low: by code reading the faulty branch is reached on ordinary traces (no unusual input needed), and it silently counts a story as an occurrence of a different, non-isomorphic story, so the story is never printed (frequency not yet measured on the story corpus).
- **Affects:** KaStor (`--none`/`--weak`/`--strong`) and KaSim with story tracking: the story files (dot/html/json), the per-story lines and occurrence counts of `*_Summary.dat`, the story numbering, and the `Same_as` messages in server mode.
- **OCaml:** `core/cflow/dag.ml` lines 976–978 (`BucketTable.add_story`, local `aux_outer` at line 940, branch `| Outer_leave (_q, id') ->` of the empty-suffix case). `BucketTable` is always the table in use: `Dag.StoryTable = Choice(BucketTable)(ListTable)` (lines 1211–1217) with `do_we_use_bucket_sort` set by `Compression_main` (`bucket_sort = true`). Caller: `Utilities` (`D.add_story`, `core/cflow/utilities.ml` line 594).
- **Symptom:** when the new story's prehash (sorted `(label, count)` multiset of its events, `Dag.prehash` line 351) is used up and the tree holds a leaf, the leaf's story is reused unconditionally (`add_story_info ... id'`):
  - leaf rest `_q <> []`: the stored story has strictly more events, so the two cannot be the same story;
  - leaf rest `_q = []`: equal prehashes, but the stories may differ; everywhere else (branch `Outer_node (map, Some id')` line 950, `aux_outer2 [] []` line 852) the code decides with `canonicalize` + `aux_inner2`.
- **Repro (derived from the code):** labels `A < B < C < D`. (1) `S0 = {A,B,C}`; (2) `S1 = {A,D}` splits the leaf into `Outer_node({A -> Outer_node({B -> Outer_leave([C],0); D -> Outer_leave([],1)}, None)}, None)`; (3) `S2 = {A,B}` reaches `Outer_leave([C],0)` with an empty suffix and is recorded as an occurrence of `S0`. Equal-prehash variant, the common one: (3') a story `{A,D}` that is NOT isomorphic to `S1` (same rules, different causal order) reaches `Outer_leave([],1)` and is merged into `S1` without any comparison. Any leaf left with an empty rest by a split (`aux_outer2` `[], t'::q'` / `t::q, t'::q'`, `aux_outer` `Outer_node(_, _)` + `None`) is such a trap.
- **Rust:** `rust/crates/kappa-cflow/src/dag.rs` (`BucketTable` `aux_outer`, ~line 1075; the branch `OuterTree::Leave(_q, id2)` in the empty-suffix arm, ~line 1120, marked `// upstream: merged whatever the rest ...`). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs` (`stories_match`, PBS 311063).
- **Fix:** OCaml: replace the branch by `| Outer_leave (l', id') -> aux_outer2 log_info error [] l' id' table`. `aux_outer2` already handles both sub-cases: `[], []` canonicalises the new graph, compares it with the stored canonical form of `id'` (`get_cannonical_form` computes and caches it) and returns `To_inner (PreHashMap.empty, inner)`; `[], t'::q'` adds the new story and returns `Outer_node ({t' -> Outer_leave (q', id')}, Some id)`. `aux_outer2` reads `graph`/`assoc` from the `add_story` closure, which are the new story's (the same values `aux_outer` threads). Rust: in `aux_outer`, replace the `Leave(_q, id2)` arm of the empty-suffix case by `self.aux_outer2(log_info, error, &[], l2, *id2, table)`. Add a unit test with the two sequences above (`count_stories` = 3 for the first, 2 non-merged stories for the equal-prehash variant). Gate impact: `stories_match` (bucket-table `count_stories`/`hash_list`/`fold_table`/printed files) and `rust/crates/kastor/tests/compare_ocaml.rs` (`traces_match`: story files, `*_Summary.dat`) will show known diffs on traces that hit the branch; add them to `dev/oracle/known_diffs.py`. Internal cross-check after the fix (with UB-62): the bucket table must find the same stories with the same occurrence counts as `ListTable`, which groups by prehash and always compares canonical forms. Extra `Cannonic_form_computation` profiling events appear.
- **Fix size:** M (one branch, but known diffs across story cases). **Depends on / group:** UB-62 (same function; fix and measure together).

## UB-62: `Dag.aux_outer` (`To_inner`) drops the node's outer map (Medium)

- **Severity:** Medium — changed from Low: on valid traces with enough stories it loses deduplication, so the same story is printed several times and its occurrence count is split (wrong numbers); it never merges different stories.
- **Affects:** KaStor and KaSim story output: duplicate story files, occurrence lists, story numbering, per-story lines of `*_Summary.dat`; `Same_as` messages in server mode.
- **OCaml:** `core/cflow/dag.ml` lines 1023–1032 (`BucketTable.add_story` → `aux_outer`, case `t :: q` with `To_inner (_map, inner)`). A `To_inner` node with a non-empty map is created at line 973 (empty suffix on `Outer_node (map, Some id')`).
- **Symptom:** the new map is `PreHashMap.add t (Outer_leave (q, id)) (PreHashMap.add t (Outer_leave (q, id)) PreHashMap.empty)` (copy-paste of the `Outer_leave (t' :: q', id')` branch, where the inner `add` is for `t'`): the existing `_map` is dropped and one binding is added twice. Every story stored under `_map` becomes unreachable for later comparisons (the stories stay in `table.array`, so they are still printed), and if `t` was already a key of `_map` the new story is not compared with the subtree below it.
- **Repro (derived from the code):** prehashes `S0=[p1;p2]`, `S1=[p1]`, `S2=[p1]` (makes `To_inner({p2 -> Outer_leave([],0)}, inner)`), `S3=[p1;p3]` (drops the `p2` binding), `S4` isomorphic to `S0`: stored as a new story instead of an occurrence of `S0`.
- **Rust:** `rust/crates/kappa-cflow/src/dag.rs` (`BucketTable` `aux_outer`, ~line 1075; arm `OuterTree::ToInner(_map, inner)` of the `Some((t, q))` case, ~line 1165, marked `// upstream: the outer map is dropped`). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs` (`stories_match`, PBS 311063).
- **Fix:** OCaml: treat the map like the `Outer_node` map:
  ```ocaml
  | To_inner (map, inner) ->
    (match PreHashMap.find_option t map with
     | None ->
       let error, log_info, id, table = add_story error assoc table in
       error, log_info, table, To_inner (PreHashMap.add t (Outer_leave (q, id)) map, inner)
     | Some outer_tree' ->
       let error, log_info, table', outer_tree'' =
         aux_outer log_info error assoc story_info q outer_tree' table in
       if outer_tree'' == outer_tree' then error, log_info, table', outer_tree
       else error, log_info, table', To_inner (PreHashMap.add t outer_tree'' map, inner))
  ```
  `inner` is kept unchanged. Rust: mirror the `OuterTree::Node(map, assoc2)` arm just above (`map.find_option(t)`, `Rc::ptr_eq`), keeping `inner`. Add a regression test with the S0..S4 sequence (`count_stories` = 3 after S4, S4 merged into S0). Gate impact: known diffs in `stories_match` and `rust/crates/kastor/tests/compare_ocaml.rs` (`traces_match`) on traces that hit the branch (fewer story files, longer occurrence lists); record in `dev/oracle/known_diffs.py`. After UB-61 + UB-62 the bucket table must agree with `ListTable`.
- **Fix size:** M. **Depends on / group:** UB-61 (same function; with UB-62 fixed, S4 reaches the UB-61 branch, so fix and measure both together).

## UB-63: `Causal.depth_and_size_of_event` returns the last event's depth (Low)

- **Severity:** Low — kept: wrong value in one summary column, and probably latent: in a story every event is in the causal past of the observable, which has the largest id, so its depth is already the maximum; only grids with several sinks show a wrong value.
- **Affects:** the `depth` column of `<compression>_Summary.dat` written by KaStor and KaSim story output (`Causal.pretty_print`, `core/cflow/causal.ml` lines 1071–1088).
- **OCaml:** `core/cflow/causal.ml` lines 486–497 (`depth_and_size_of_event`); called by `enrich_grid` (line 513), stored in `enriched_grid.depth`.
- **Symptom:** the fold accumulator `(emap, _)` discards the running value and returns the current event's `d`, i.e. the depth of the last key in increasing id order, not the maximum. The per-event map `emap` is correct (predecessors have smaller ids). Example: `prec_1 = {0->{}; 1->{0}; 2->{1}; 3->{}}` gives 0 instead of 2.
- **Rust:** `rust/crates/kappa-cflow/src/causal.rs` (`depth_and_size_of_event`, ~line 676; called from `enrich_grid`, ~line 715). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs` (`stories_match`, PBS 311063).
- **Fix:** OCaml: `(fun eid prec_eids (emap, dmax) -> ... Mods.IntMap.add eid d emap, max d dmax)` (same as `subenriched_grid_with_subs`, lines 156–158, which takes the max of the map). Rust: return `(emap.add(*eid, d), d.max(dmax))` in the fold closure. Unit test on the example above (depth 2). Gate impact: `stories_match` and `traces_match` (`*_Summary.dat`) diff only for stories whose largest-id event is not the deepest; expected none on KaSim traces (measure first).
- **Fix size:** S. **Depends on / group:** none.

## UB-64: `Dag.graph_of_grid` leaves `Graph_conversion` open on an empty grid (Low, latent)

- **Severity:** Low (latent) — kept: profiling bookkeeping only, and an empty grid is only met with empty traces (a story always holds its observable event).
- **Affects:** story profiling output only (`profiling.html` / the profiling logger; the stray "Interrupted" cell goes to the main logger, UB-34). Stories, story files and summaries are unchanged.
- **OCaml:** `core/cflow/dag.ml` lines 279–330 (`graph_of_grid`): `add_event Graph_conversion` at lines 280–284, early return `| None -> error, log_info, dummy_graph` at line 293, the only `close_event` at lines 324–328 (`Some size` branch). Callers: `ListTable.add_story` (line 531), `BucketTable.add_story` (line 734), `Utilities.compute_canonical_form` (`core/cflow/utilities.ml` line 987).
- **Symptom:** when `Causal.cut` returns an empty `prec_1`, the event is never closed: later events are nested one level too deep, and the next enclosing `close_event` prints `Graph_conversion` as "Interrupted" (`core/profiling/storyProfiling.ml` `close_event`).
- **Rust:** `rust/crates/kappa-cflow/src/dag.rs` (`graph_of_grid`, ~line 313; early `return Ok((error, log_info, dummy_graph()))` at ~line 325 skips the `close_event` at ~line 347). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs` (`stories_match`, PBS 311063).
- **Fix:** OCaml: in the `None` branch call `StoryProfiling.StoryStats.close_event (get_kasa_parameters parameter) error StoryProfiling.Graph_conversion None log_info` before returning `dummy_graph` (or compute the graph in a helper and close once after the match). Rust: call `story_profiling::close_event(kasa, error, StepKind::GraphConversion, None, log_info)` before the early return. Unit test: `graph_of_grid` on an empty grid leaves `log_info`'s task stack and `next_depth` unchanged. Gate impact: none expected (no corpus grid is empty); if `stories_match` meets one, only its profiling log differs.
- **Fix size:** S. **Depends on / group:** UB-65, UB-34 (story profiling bookkeeping).

## UB-65: `Causal.fold_over_causal_past_of_obs` opens `Build_configuration` twice (Low)

- **Severity:** Low — kept: profiling output only, but on every weak/strong compression.
- **Affects:** KaStor and KaSim story compression profiling (`profiling.html`, `Kappa_files.tasks_profilingName`): one extra nested "Build configuration" task per call, and the depths of later tasks shift. Stories, `*_Summary.dat`, dot/json and stdout are unchanged.
- **OCaml:** `core/cflow/causal.ml` lines 524–546 (`fold_over_causal_past_of_obs`): outer `add_event` at lines 531–534, outer `close_event` at lines 539–542, around `config_of_grid` (= `cut`, line 461) which already brackets its work with `Build_configuration` (lines 374–377 and 421–424). Callers: `core/cflow/utilities.ml` lines 869 and 912. The other caller of `config_of_grid`, `enrich_grid` (line 499), has no outer bracket.
- **Rust:** `rust/crates/kappa-cflow/src/causal.rs` (`fold_over_causal_past_of_obs`, ~line 723; outer bracket at ~lines 736 and 738; inner one in `cut`, ~lines 572/595). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs` (`stories_match`, PBS 311063), which compares the profiling log.
- **Fix:** OCaml: delete the outer `add_event`/`close_event` pair (lines 531–534, 539–542) and call `config_of_grid ~with_reduction:false ...` directly. Rust: delete the two calls in `fold_over_causal_past_of_obs`. Unit test: one `Build_configuration` task per call. Gate impact: `stories_match` profiling-log comparison and any `profiling.html` goldens differ (known diff); stories unchanged.
- **Fix size:** S. **Depends on / group:** UB-64, UB-34 (story profiling bookkeeping).

## UB-66: `Graph_closure` statistics print is dead code (Low, latent)

- **Severity:** Low (latent) — kept: a debugging/statistics feature that never runs; nothing is computed wrongly.
- **Affects:** none observable today. After the fix: one extra stdout line (KaSa logger) per transitive closure of a graph with more than 300 nodes, in KaStor and KaSim story compression.
- **OCaml:** `core/cflow/graph_closure.ml` lines 141–152 (`closure_bottom_up_with_fold`; guard at line 143 `config.stat_trans_closure_for_big_graphs && config.max_index > 300`). All three configs (lines 38–59) set `max_index = 300`, so the guard is always false. The progress-bar guards hard-code the threshold instead (line 155, and `closure_top_down` line 317: `max_index > 300 && config.do_tick`), on the local graph size. Callers: `Causal.fold_over_causal_past_of_obs` (via `utilities.ml` lines 869, 912).
- **Symptom:** the local `max_index` (graph size) and the config field `config.max_index` (threshold) share a name; the guard tests the threshold against 300, so "Transitive closure (N nodes, M edges)" is never printed.
- **Rust:** `rust/crates/kappa-cflow/src/graph_closure.rs` (`closure_bottom_up_with_fold`, guard at ~line 409; `ticker`, ~line 368, hard-codes 300). Pinned by `rust/crates/kappa-cflow/tests/oracle_causal.rs` (`stories_match`, `closure_match`, PBS 311063).
- **Fix:** OCaml: `let is_big = max_index > config.max_index in` and use it in the statistics guard (`config.stat_trans_closure_for_big_graphs && is_big`) and in both progress-bar guards (`is_big && config.do_tick`, also in `closure_top_down`). Rust: same in `closure_bottom_up_with_fold` and `ticker` (pass the config threshold). If the maintainers do not want the new output, the alternative is to delete the dead block and the `stat_trans_closure_for_big_graphs` field (no output change). Gate impact: with the first option, KaStor/KaSim stdout gains the statistics line on traces whose causal grid has more than 300 events (`traces_match`, `stories_match`/`closure_match` large inputs: known diff); none with the second.
- **Fix size:** S (behaviour choice: print or delete). **Depends on / group:** none.

## UB-67: `Pseudo_inverse.cut` leaks predicate columns between calls through the shared map (Low)

- **Severity:** Low — kept: KaSim traces create every agent they use (`Init` steps after `split_init`, or rules), so the leak needs traces that use agents without creating them (snapshots, hand-made or filtered traces).
- **Affects:** KaStor/KaSim weak and strong stories (pseudo-inverse simplification) on such traces; none on ordinary KaSim traces.
- **OCaml:** `core/cflow/pseudo_inverse.ml` lines 579–612 (`cut`; recycling at lines 610–611: `List.iter (CPredicateMap.recycle tab) blackboard.agent_list`). `init_blackboard` (lines 61–71) takes `steps_by_column = Po.K.H.get_predicate_map handler`, the handler's shared `QPredicateMap` (a `DynArray` indexed by agent id, `core/cflow/predicate_maps.ml` lines 47–51 mutate it in place). `agent_list` only receives agents of `Create` actions (line 221). Caller: `Utilities.remove_pseudo_inverse_events` (line 376).
- **Symptom:** `add_step`, `clean` and `pop` write a column for every predicate the trace touches, but only the columns of created agents are reset; the next `cut` (next story, or next compression level) reads stale `old_list`/`old_value` entries whose step ids belong to another trace.
- **Rust:** `rust/crates/kappa-cflow/src/pseudo_inverse.rs` (`cut`, ~line 400; recycling at ~line 431; module doc lines 12–14). Pinned by `rust/crates/kappa-cflow/tests/oracle_cflow.rs` (`kfun_match`, which dumps the shared map after each call; PBS 310263/311051/311054).
- **Fix:** OCaml: record every agent id written into `steps_by_column` and recycle them all at the end of `cut`: add `touched_agents : Mods.IntSet.t` to `pseudo_inv_blackboard`, update it in `add_step` with `CPredicateMap.hash id` of every predicate id merged into the map (export `hash` from `QPredicateMap`), and replace line 611 by `Mods.IntSet.iter (CPredicateMap.recycle tab) blackboard.touched_agents`. Equivalent without a new field: at the end of `cut`, recycle `hash pid` for every predicate of `predicates_of_event k`, `k = 0 .. nsteps` (popped events keep their predicates there). Rust: the same in `pseudo_inverse::cut` (track a `BTreeSet` of agent ids, recycle all). Regression test: two `cut` calls on one handler, the first trace touching an agent it does not create; the map must be empty after the first call. Gate impact: `kfun_match` column dump differs (known diff) on its mutated sequences; stories (`stages_match`, `traces_match`) should not change on KaSim traces (verify).
- **Fix size:** M (new blackboard field threaded through `add_step`). **Depends on / group:** none.

## UB-68: `Kappa_instantiation.convert_init` fails on `Init` steps with `Bind`/`Remove` (Low)

- **Severity:** Low — kept: KaSim writes bonds of initial events as pairs of `Bind_to`, so only traces from other producers (hand-written, converted) crash.
- **Affects:** KaStor (and KaSim story compression) on such traces: `Failure "Problematic initial event"`, no stories.
- **OCaml:** `core/cflow/kappa_instantiation.ml` lines 319–371 (`convert_init`); the failure is raised in the local `extract_agent` at line 328 (was given as line 247). `split_init` (lines 469–480) calls it for every `Trace.Init`; caller `Utilities.split_init` (first simplification stage).
- **Symptom:** `extract_agent id soup` is a `List.partition` whose predicate fails on any `Bind`/`Remove`, and it is applied to the whole remaining action list: an `Init` step with at least one `Create` and any `Bind`/`Remove` (even about another agent) fails. The `standalone` test just below (lines 343–351) already accepts `Bind`/`Remove`.
- **Rust:** `rust/crates/kappa-cflow/src/kappa_instantiation.rs` (`convert_init`, ~line 362; error at ~line 365; module doc line 13). Pinned by `rust/crates/kappa-cflow/tests/oracle_cflow.rs` (`kfun_match`, garbled-`Init` mutants; PBS 310263/311051/311054).
- **Fix:** OCaml: classify by the agents the action mentions:
  `| PI.Bind (((id1, _), _), ((id2, _), _)) -> id = id1 || id = id2` and `| PI.Remove (id', _) -> id = id'`. A `Bind`/`Remove` on the extracted agent then makes it non-standalone (emitted as its own `Init`, the existing conservative path); a `Bind` between two created agents goes with the first extracted; actions on no created agent stay in the trailing `Trace.Init soup`. Rust: the same match arms in `convert_init`'s partition. Regression test: an `Init` with two `Create`s and a `Bind`. Gate impact: `kfun_match`/`stages_match` mutants that raised now succeed (known diff); no KaSim trace changes.
- **Fix size:** S. **Depends on / group:** none.

## UB-69: `Po_cut.cut_step` keeps a step against the `seen` set before its creations are removed (None (not a bug))

- **Severity:** None (not a bug) — was "Low (maybe intended)". Not a bug (intended); code-clarity only.
- **Affects:** none (no behaviour change proposed).
- **OCaml:** `core/cflow/po_cut.ml` lines 114–171 (`cut_step`): closures `keep`/`keep2` at lines 115–137 capture the argument `seen`; the shadowing `let seen` (created predicates removed) at lines 139–147; the decision at lines 149–151; tests and side-effect predicates added to the new `seen` at lines 153–168. Callers: `cut_rev_trace` (line 176, `List.fold_left cut_step init_cut rev_event_list`) used by `Po_cut.cut` (stage "cutting concurrent events", `Utilities.cut`, `core/cflow/utilities.ml` line 292, run from `compression_main.ml` lines 360, 475, 565), and `Utilities.on_the_fly_cut_step`/`cut_rev_trace` (lines 302–310; no caller in `core/` today).
- **Why it is intended:** the fold runs over the trace reversed (last event first). On entry, `seen` holds the predicates tested by the kept events *after* `event`. A step is needed iff it writes one of them (`predicates_of_action`, which for a `Create` lists `Here id`, and the `Bound_site`/`Internal_state` of each site). A `Create` of agent 7 must be kept when a later kept step tests `Here 7` or a site of 7, so `keep` has to look at `seen` *before* the created predicates are removed; testing the post-removal set would cut every creation that later kept steps depend on. The removal is still needed for the steps *before* `event`: agent ids can be reused after a deletion, and an earlier agent with the same id must not be kept because of tests on the new one. When the step is not kept, none of its created predicates was in `seen` (else `keep` would be true), so the removal is a no-op there. The closure capture is therefore the correct order; it only reads as if it used the updated set.
- **Rust:** `rust/crates/kappa-cflow/src/po_cut.rs` (`cut_step`, ~lines 106–132; `keep`/`keep2` computed before the removal, with a comment; module doc lines 6–8). Covered by `rust/crates/kappa-cflow/tests/oracle_cflow.rs` (`kfun_match`, `stages_match`; PBS 310263/311051/311054).
- **Fix:** no behaviour change; clarification only. OCaml: compute the decision explicitly on the incoming set and name the two sets, e.g. `let cut_step (seen_after, kept, n_cut) event =` ... `let needed p = PS.mem p seen_after in let keep = List.exists (fun a -> List.exists needed (predicates_of_action a)) action_list in let keep2 = List.exists needed (predicates_of_side_effects (Trace.side_effects_of_step event)) in let seen_before = (* remove created predicates of [event] from seen_after *) ...`, then add the tests and side-effect predicates to `seen_before` when kept; plus a comment stating why the decision uses `seen_after`. Rust: rename `seen` to `seen_after`/`seen_before` in `cut_step` (logic unchanged) and add a unit test: a trace where step k creates agent 7 and a later kept step tests `Here 7`; step k must be kept (fails if someone "fixes" the order). Gate impact: none.
- **Fix size:** S. **Depends on / group:** none.

## UB-70: `Generic_branch_and_cut_solver.iter` writes a debug `FAIL_<n>_<m>.sxw` file in all-stories mode (Low, latent)

- **Severity:** Low (latent) — kept: the all-stories mode is switched off at compile time.
- **Affects:** none observable with the default build. With `get_all_stories = true`: a stray `FAIL_<n_story>_<n_branch>.sxw` file in the output directory after every compression (KaStor/KaSim weak/strong).
- **OCaml:** `core/cflow/generic_branch_and_cut_solver.ml` lines 214–218 (`iter`, lines 178–252; the `None` branch after `backtrack`); switch `core/cflow/compression_main.ml` line 39 (`let get_all_stories = false`, used at line 57). File name built by `Blackboard.export_blackboard_to_xls` (`prefix ^ "_" ^ n_story ^ "_" ^ n_branch ^ ".sxw"`).
- **Symptom:** leftover debug dump: unconditional (not guarded by the `Parameter.dump_grid_after_branching_*` switches that protect the other xls dumps), misleadingly named "FAIL" although this is the normal end of the enumeration, and its returned `(error, log_info)` is dropped.
- **Rust:** `rust/crates/kappa-cflow/src/generic_branch_and_cut_solver.rs` (`iter`, ~line 222; the dump at ~line 272; module doc lines 11–12). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs` (`heuristics_vs_ocaml`, PBS 311088/311093).
- **Fix:** OCaml: replace the `None` branch by `| None -> error, log_info, (blackboard, story_list)`. (If a final dump is wanted for debugging, guard it with the same `Parameter.dump_grid_after_branching_*` flag as the other dumps, name it e.g. `"ALL_STORIES_END"`, and thread its `error, log_info`.) Rust: delete the `export_blackboard_to_xls(..., "FAIL", ...)` call in `iter`. Gate impact: none in the default build; `heuristics_vs_ocaml` all-stories inputs (if any reach this branch) stop producing the file.
- **Fix size:** S. **Depends on / group:** UB-71 (the file name uses `n_branch`); cflow solver group.

## UB-71: `Generic_branch_and_cut_solver.compress` increments `Priority.n_branch` by 2 (Low, latent)

- **Severity:** Low (latent) — kept: only the names of the debug xls dumps depend on the counter, and those dumps are off by default.
- **Affects:** none observable with the default build (`Parameter.dump_grid_after_branching_during_weak/strong_compression = false`, `core/cli/parameter.ml` lines 53–54); with them on, the branch numbers in the `.sxw` file names skip values.
- **OCaml:** `core/cflow/generic_branch_and_cut_solver.ml` line 403 (`compress`; was given as 386): `Priority.n_branch := 1 + (!Priority.n_branch + 1)`; `core/cflow/propagation_heuristics.ml` line 212 (`next_choice`; was given as 211) adds 1. Reset per story in `core/cflow/blackboard.ml` lines 1999–2000. Readers: `export_blackboard_to_xls` file names (`generic_branch_and_cut_solver.ml` lines 217, 408; `propagation_heuristics.ml` line 217).
- **Symptom:** after the reset to 1, `compress` moves the counter to 3, so branch number 2 is never used.
- **Rust:** `rust/crates/kappa-cflow/src/generic_branch_and_cut_solver.rs` (`compress`, ~line 414; `priority::set_n_branch(1 + (priority::n_branch() + 1))` at ~line 451). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs` (`heuristics_vs_ocaml`, PBS 311088/311093).
- **Fix:** OCaml: `Priority.n_branch := !Priority.n_branch + 1`. Rust: `priority::set_n_branch(priority::n_branch() + 1)`. (Longer term: move the counters out of module-level refs into the handler/blackboard.) Gate impact: no story/stdout diff; only if `heuristics_vs_ocaml` compares `n_branch` or dump names (then a known diff on that field).
- **Fix size:** S. **Depends on / group:** UB-70; cflow solver group.

## UB-72: `Propagation_heuristics.next_choice` error messages are garbled (Low)

- **Severity:** Low — kept: wrong message text, only in error situations (no-mode or inconsistent blackboard).
- **Affects:** the error log printed by KaStor/KaSim story compression when these warnings fire (not on valid traces in normal runs).
- **OCaml:** `core/cflow/propagation_heuristics.ml` `next_choice` (lines 201–324): line 228 `~message:"Compression mode has to been selected"` (exception at line 229 says "has not been selected"); lines 309–310 `~message:("An empty wire has been selected" ^ string_of_int n)` (was given as 308), followed by `ERROR 249: %s` on the debugging channel (line 313).
- **Symptom:** a grammar slip, and "An empty wire has been selected3": no separator, and `n` is the (non-zero) count of unresolved events of the wire, so the text contradicts itself.
- **Rust:** `rust/crates/kappa-cflow/src/propagation_heuristics.rs` (`next_choice`, ~line 336; texts at ~lines 374 and 447). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs` (`heuristics_vs_ocaml`, compares error logs).
- **Fix:** OCaml: `~message:"Compression mode has not been selected"`; `~message:(Printf.sprintf "No unresolved event found on wire %i although %i were counted at level %s" p_id n (Priority.string_of_level level))` (both in scope). Rust: the same strings in `next_choice`. Gate impact: error-log text diff only on inputs that hit these warnings (none expected on valid traces).
- **Fix size:** S. **Depends on / group:** UB-73, UB-74 (`propagation_heuristics.ml`).

## UB-73: `next_choice` and the solver's `iter` drop the returned `log_info` (Low, latent)

- **Severity:** Low (latent) — kept: nothing in between updates `log_info` today.
- **Affects:** none observable; any profiling added in `get_unresolved_event`/`export_blackboard_to_xls` would be lost from `profiling.html`/`compression_status.txt`.
- **OCaml:** `core/cflow/propagation_heuristics.ml` line 298 (`next_choice`, inside `try_level`; was given as 300): `let error, _log_info, event_id = get_unresolved_event ...`; `core/cflow/generic_branch_and_cut_solver.ml` lines 225–226 (`iter`; was given as 226): `let error, _log_info, list = PH.next_choice ...`.
- **Rust:** `rust/crates/kappa-cflow/src/propagation_heuristics.rs` (`next_choice`, `get_unresolved_event` result at ~line 439) and `rust/crates/kappa-cflow/src/generic_branch_and_cut_solver.rs` (`iter`, ~line 286). Pinned by `rust/crates/kappa-cflow/tests/oracle_heuristics.rs` (`heuristics_vs_ocaml`).
- **Fix:** OCaml: in `next_choice` make `try_level` carry `log_info` (`let rec try_level level_opt error log_info`), bind `let error, log_info, event_id = get_unresolved_event ...` and return the final `log_info`; in `iter`: `let error, log_info, choice_list = if no_more_choice choice_list then (let error, log_info, list = PH.next_choice ... in error, log_info, update_current choice_list list) else error, log_info, choice_list in`. Rust: thread `log_info` the same way (drop the `.clone()`/`_log_info`). Gate impact: no observable diff.
- **Fix size:** S. **Depends on / group:** UB-72, UB-74 (`propagation_heuristics.ml`).

## UB-74: `Propagation_heuristics` debug traces print wrong texts (Low, latent)

- **Severity:** Low (latent) — kept: the traces are compiled out (`debug_mode = false`, line 22).
- **Affects:** none observable; only the debugging channel when `debug_mode` is turned on.
- **OCaml:** `core/cflow/propagation_heuristics.ml`: down case 5 (branch `| false, false ->`, "there is a test and an action in the next event", lines 727–790) prints "next event is kept, a test but no action" at line 757 (text copied from case 3, line 557); up case 11 (lines 2914–3025) prints `preview_predicate_value` at lines 2994–2998 while the instruction it emits is `Refine_value_before (event_case_address, new_predicate_value)` (line 3022).
- **Rust:** `rust/crates/kappa-cflow/src/propagation_heuristics.rs` (`debug_block!` invocations: down case 5 at ~line 642, up case 11 at ~line 1036). Pinned by `heuristics_vs_ocaml` (`rust/crates/kappa-cflow/tests/oracle_heuristics.rs`), which cannot see the debug blocks.
- **Fix:** OCaml: line 757 `"next event is kept, there is a test and an action"`; line 2997 print `new_predicate_value`. Rust: the same two edits in the `debug_block!` lists (`D::S(...)` and `D::P(new_predicate_value)`). Gate impact: none.
- **Fix size:** S. **Depends on / group:** UB-72, UB-73 (`propagation_heuristics.ml`).

## UB-75: `Utilities.lift_to_care_about_ambiguities` marks traces ambiguous after `Neutral` stages (Low)

- **Severity:** Low — kept: redundant work and an extra log line; stories are unchanged (`make_unambiguous` is idempotent on an unambiguous trace).
- **Affects:** KaStor and KaSim story compression stdout (an extra `\t\t\t\t- alpha-conversion` line at the start of every simplification iteration after the first) and the profiling output (`Agent_ids_disambiguation` events).
- **OCaml:** `core/cflow/utilities.ml` line 278 (`lift_to_care_about_ambiguities`, lines 250–281): `set_ambiguity_level trace (handle_ambiguities effect true)`; `handle_ambiguities` (lines 202–206) is `Neutral -> b`, so the flag becomes the literal `true`. Neutral stages: `split_init`, `cut` (line 292), `remove_pseudo_inverse_events` (line 376), ...; `fill_siphon` requires the absence of ambiguity and reruns `make_unambiguous`.
- **Rust:** `rust/crates/kappa-cflow/src/utilities.rs` (`lift_to_care_about_ambiguities`, ~line 369; the call at ~line 395). Pinned by every KaStor comparison (`rust/crates/kastor/tests/compare_ocaml.rs`, stdout of `traces_match`) and `stages_match` (`rust/crates/kappa-cflow/tests/oracle_cflow.rs`).
- **Fix:** OCaml: `set_ambiguity_level trace (handle_ambiguities effect (may_initial_sites_be_ambiguous trace))` (`trace` is the stage's output, to which `transform_trace_gen` already copied the input's flag). Traces start ambiguous (`trace_of_pretrace` uses `true`), so the first `make_unambiguous` still runs. Rust: `handle_ambiguities(stage.effect, may_initial_sites_be_ambiguous(&trace))`. Unit test: after `cut` on an unambiguous trace the flag stays false. Gate impact: known stdout diff (fewer alpha-conversion lines) in `traces_match` and every KaStor/KaSim story stdout golden, plus profiling logs; stories identical (check).
- **Fix size:** M (one line, but stdout known diffs on every multi-iteration story run). **Depends on / group:** UB-76 (`utilities.ml` ambiguity handling).

## UB-76: dead physical-equality tests in `Utilities.transform_trace_gen` / `make_unambiguous` (Low, latent)

- **Severity:** Low (latent) — kept (could be Cosmetic): dead code, no effect.
- **Affects:** none.
- **OCaml:** `core/cflow/utilities.ml` line 151 (`transform_trace_gen`, lines 114–160: `if trace == trace' then trace else ...` where `trace'` is the fresh `trace_of_pretrace pretrace'`) and line 243 (`make_unambiguous`, lines 230–248: both branches build the same value).
- **Rust:** only the live branch (`rust/crates/kappa-cflow/src/utilities.rs`, `transform_trace_gen` ~line 218, `make_unambiguous` ~line 341). No pinning test.
- **Fix:** OCaml: `let trace = set_ambiguity_level (trace_of_pretrace pretrace') (may_initial_sites_be_ambiguous trace)` and `error, profiling_info, set_ambiguity_level trace' false`. Rust: nothing to change (mark fixed). Gate impact: none.
- **Fix size:** S. **Depends on / group:** UB-75.

## UB-77: `KaStor -format <bad value>` dies with an uncaught `Malformed_Decl` (Low)

- **Severity:** Low — kept: crash with an unhelpful message on invalid input.
- **Affects:** KaStor CLI: `Fatal error: exception Kappa_data_structures.ExceptionDefn.Malformed_Decl(_)`, exit 2, no usage; the `-format` help text is wrong ("Print stories in html format" although it selects dot/html/json).
- **OCaml:** `core/agents/KaStor.ml` lines 26–38 (the `-format` entry of `options`); `main` calls `Arg.parse` (which only handles `Arg.Bad`/`Arg.Help`) with no other handler.
- **Rust:** `rust/crates/kastor/src/lib.rs` (`parse`, ~line 293; the `Malformed_Decl` path at ~lines 264–267; help text in the option table at ~line 104). Pinned by `cli_match` in `rust/crates/kastor/tests/compare_ocaml.rs`.
- **Fix:** OCaml: use `Arg.Symbol (["dot"; "html"; "json"; "true"; "yes"; "false"; "no"], fun s -> ...)` (validated by `Arg`, listed in `--help`), or keep `Arg.String` and `raise (Arg.Bad ("-format: value " ^ v ^ " should be dot, html or json"))`; doc `" Output format of the stories: dot (default), html or json (true/yes = dot, false/no = html)"`. Rust: produce the `Arg.Bad`-style usage error (message + usage on stderr, exit 2) in `parse`, and the new help text. Gate impact: `cli_match` bad-`-format` and `--help` cases (known diff).
- **Fix size:** S. **Depends on / group:** UB-78 (KaStor CLI texts).

## UB-78: `KaStor` / `Agent_args` CLI texts (Low)

- **Severity:** Low — kept: bad messages on invalid input and typos.
- **Affects:** KaStor CLI (stderr without a final newline for a second file; `--time-independent` help text) and the `--delimiter` errors of every agent sharing `Agent_args` (KaStor, KaSimAgent, KaSaAgent, KaMoHa, KappaSwitchman).
- **OCaml:** `core/agents/KaStor.ml` line 75 (`Format.eprintf "Deals only with 1 file"` then `exit 2`) and line 41 ("Disable the use of time is story heuritics (for test suite)"); `core/cli/agent_args.ml` lines 26 and 31 ("delimeter").
- **Rust:** `rust/crates/kastor/src/lib.rs` (~line 105 help, ~lines 228/234 delimiter, ~line 356 "Deals only with 1 file"); the same delimiter strings in `rust/crates/kamoha/src/cli.rs` (~lines 96, 102) and `rust/crates/kasim/src/agent/mod.rs` (~lines 609, 615). Pinned by `cli_match` in `rust/crates/kastor/tests/compare_ocaml.rs` and the agent CLI comparisons (`dev/oracle/agents_cli_compare.py`, `dev/oracle/agent_compare.sh`).
- **Fix:** OCaml: `Format.eprintf "Deals only with 1 file@."` (or `raise (Arg.Bad "KaStor deals with only one trace file")`); `"Disable the use of time in story heuristics (for the test suite)"`; `"delimiter has multiple characters '%s'"`, `"failed to parse delimiter '%s'"`. Rust: the same strings in the three crates, and the newline. Gate impact: KaStor `--help`, two-file and bad-delimiter CLI cases, and the other agents' delimiter error cases (known diffs).
- **Fix size:** S. **Depends on / group:** UB-77.

## UB-79: `Kastor_mpi.on_message` `CONFIG` resets unspecified levels to the command line (Low)

- **Severity:** Low — kept: agent-protocol quirk; the result is a well-defined (if surprising) configuration, and bad values are reported on stderr.
- **Affects:** KaStor in agent mode (no trace file; JSON messages on stdin): which compression levels a `RUN` uses after partial `CONFIG` messages; stderr on non-boolean values.
- **OCaml:** `core/cflow/kastor_mpi.ml` lines 20–52 (`on_message`, lines 9–73; was given as 20–44); called by `core/agents/KaStor.ml` `process_command` (lines 44–52).
- **Symptom:** missing keys default to the closure's `~none ~weak ~strong` (the command line), not to the configuration in force: `{"none":true}` then `{"strong":true}` gives strong only (unless `--none` was given). `{"none":1}` raises `Yojson.Basic.Util.Type_error`, printed on stderr by the catch-all; the configuration is unchanged.
- **Rust:** `rust/crates/kappa-cflow/src/kastor_mpi.rs` (`on_message`, ~line 73; `OnMessage::handle`, the `CONFIG` arm defaults to `self.none/weak/strong`, ~lines 95–104). Pinned by `agent_match` in `rust/crates/kastor/tests/compare_ocaml.rs`.
- **Fix:** OCaml (if partial updates are intended): keep `let levels = ref (none, weak, strong)` next to `parameter`; in `CONFIG`, `let get key cur = match Yojson.Basic.Util.member key conf with `Null -> cur | `Bool b -> b | x -> raise (Yojson.json_error (Printf.sprintf "CONFIG: %s must be a boolean, got %s" key (Yojson.Basic.to_string x)))`, compute the three levels from `!levels`, store them in `levels` and rebuild `parameter`. Rust: in the `CONFIG` arm, after building the parameter, assign `self.none = none; self.weak = weak; self.strong = strong`, and map a non-boolean to the same error text. If instead each `CONFIG` is meant to be complete, default missing keys to `false` and document it; the client (Kappa UI) semantics must be confirmed first. Gate impact: `agent_match` partial-update and bad-value sequences (known diffs), KaStor cases of `dev/oracle/agent_compare.sh`.
- **Fix size:** M (small code, protocol decision needed). **Depends on / group:** none.

## UB-80: `Ckappa_sig.add_agent` at a `SKIP` position (Low, latent)

- **Severity:** Low (latent) — kept: the only caller is not reached by KaSa.
- **Affects:** none observable: `Build_graph.add_agent` (`core/KaSa_rep/frontend/build_graph.ml` lines 15–26) calls it only when `cckappa_only = false`, and its one user (polymer detection, `core/KaSa_rep/polymer_detection/contact_map_scc.ml` lines 128–157) sets `cckappa_only = true`.
- **OCaml:** `core/KaSa_rep/frontend/ckappa_sig.ml` lines 538–581 (`add_agent`): `SKIP` case lines 542–548, `EMPTY_MIX`/`aux2` lines 570–578.
- **Symptom:** three defects. (1) `k = 0` at a `SKIP`: the case recurses into the tail with `k - 1 = -1` *before* testing `k = 0`; the index never meets 0 again (the `COMMA`/`DOT`/`PLUS` cases only test `k = 0`), so the recursion always ends at `EMPTY_MIX` with a negative index and `aux2` counts down forever: `Stack_overflow`. (2) `SKIP` before position `k` (`k > 0`): the result is `SKIP mixture'`, the old tail, so the insertion made below (and any warning it logged is kept while the mixture is not) is dropped. (3) A negative `agent_id` at entry overflows the same way. Examples: `add_agent p e 0 "A" (SKIP EMPTY_MIX)` overflows (expected `COMMA (A, EMPTY_MIX)`); `add_agent p e 2 "A" (SKIP EMPTY_MIX)` returns `SKIP EMPTY_MIX` (expected `SKIP (SKIP (COMMA (A, EMPTY_MIX)))`).
- **Rust:** `rust/crates/kappa-kasa/src/frontend/ckappa_sig.rs` (`add_agent`, ~line 950; the `Skip` arm recurses first and returns `Skip(m.clone())`; the `EmptyMix` arm raises `Exn::StackOverflow` for `k < 0`, ~line 1026). Pinned by `ub80_add_agent_at_a_skip` in `rust/crates/kappa-kasa/tests/ckappa_sig_ub.rs`.
- **Fix:** OCaml:
  ```ocaml
  let add_agent parameters error agent_id agent_name mixture =
    let agent = { dummy_agent with agent_name } in
    let k = int_of_agent_id agent_id in
    if k < 0 then Exception.warn parameters error __POS__ Exit mixture
    else
      let rec aux k mixture =
        match mixture with
        | SKIP mixture' ->
          if k = 0 then error, COMMA (agent, mixture')   (* fill the gap *)
          else
            let error, mixture'' = aux (k - 1) mixture' in
            error, SKIP mixture''                          (* keep the updated tail *)
        | COMMA _ | DOT _ | PLUS _ -> (unchanged)
        | EMPTY_MIX ->
          let rec aux2 k = if k <= 0 then COMMA (agent, EMPTY_MIX) else SKIP (aux2 (k - 1)) in
          error, aux2 k
      in
      aux k mixture
  ```
  The recursive call must move into the `else` branch (the `.md` fix `if k = 0 then COMMA (agent, mixture') else SKIP mixture''` alone still recurses with `-1` at `k = 0`); the entry guard makes negative indices a warning (like `mod_agent_gen`, whose `EMPTY_MIX` case warns), so `aux2` only ever sees `k >= 0` (`k <= 0` is defensive). Rust: same structure in `add_agent`: guard `agent_id < 0` → `warn(..., Exn::Exit, mixture.clone())`; `Skip(m)`: `if k == 0 { (error, Comma(agent.clone(), m.clone())) } else { let (error, m2) = aux(.., k - 1, m); (error, Skip(Rc::new(m2))) }`; drop the `StackOverflow` raise in `EmptyMix`. Update `ub80_add_agent_at_a_skip` to expect `COMMA (A, EMPTY_MIX)` (k = 0), `SKIP (SKIP (COMMA (A, EMPTY_MIX)))` (k = 2) and a warning for a negative id. Gate impact: none (not reached by KaSa).
- **Fix size:** S. **Depends on / group:** UB-81 (unused `Ckappa_sig` mixture helpers).

## UB-81: `Ckappa_sig.has_counter` looks for a site after the first port (Low, latent)

- **Severity:** Low (latent) — kept: `add_counter`, its only caller, has no caller.
- **Affects:** none observable.
- **OCaml:** `core/KaSa_rep/frontend/ckappa_sig.ml` lines 641–649 (`has_counter`; the bad case at line 644 `| PORT_SEP (_, intf) -> has_site x intf`); only caller `add_counter` (lines 691–703), itself unused (the `add_counter` of `quark.ml`/`influence_map.ml` are unrelated).
- **Symptom:** after a port, a counter `x` is not found and a site named `x` is reported as a counter; `add_counter` may then skip adding a missing counter.
- **Rust:** `rust/crates/kappa-kasa/src/frontend/ckappa_sig.rs` (`has_counter`, ~line 1154). Pinned by `ub81_has_counter_looks_for_a_site_after_a_port` in `rust/crates/kappa-kasa/tests/ckappa_sig_ub.rs`.
- **Fix:** OCaml: `| PORT_SEP (_, intf) -> has_counter x intf`. Rust: recurse with `has_counter` in the `PortSep` arm; flip the pinning test's assertions. Gate impact: none.
- **Fix size:** S. **Depends on / group:** UB-80.

## UB-82: `Print_ckappa.print_counter` closes a negative delta with the CVAR symbol (Low, latent)

- **Severity:** Low (latent) — kept (could be Cosmetic): both closing symbols are `""` in every shipped symbol table, so nothing visible changes.
- **Affects:** none observable (KaSa prints of ckappa rules: `Handler.print_rule`/`string_of_rule`, influence-map rule labels, flow traces).
- **OCaml:** `core/KaSa_rep/frontend/print_ckappa.ml` line 223 (`print_counter`, lines 171–224, the `Some n (*when n<0*)` case uses `get_close_countercvar`; the positive case at line 215 uses `get_close_counterdelta`). Symbol tables: `core/parameters/symbol_table.ml` lines 121–122 and 196–197.
- **Rust:** `rust/crates/kappa-kasa/src/frontend/print_ckappa.rs` (`print_counter`, ~line 178; the wrong symbol at ~line 234). Covered (invisibly) by `frontend_vs_oracle_kasa_frontend` in `rust/crates/kappa-kasa/tests/oracle_frontend.rs`.
- **Fix:** OCaml: `(Remanent_parameters.get_close_counterdelta parameter)` at line 223. Rust: `sy.close_counterdelta` at ~line 234. Unit test with a symbol table whose two closing symbols differ. Gate impact: none.
- **Fix size:** S. **Depends on / group:** none.

## UB-83: `Prepreprocess` prefix of edit-notation rules is the number of lines (Low)

- **Severity:** Low — kept: the translated mixtures are unaffected; the `prefix` field feeds the influence-map quarks, where it can only add (over-approximating) inhibition arcs for edit-notation rules; to be measured.
- **Affects:** KaSa influence map (`--compute-influence-map`, default) of models in edit notation: `Quark.scan_rule` uses `rule.prefix` in `is_in_common_prefix` (`core/KaSa_rep/influence_map/quark.ml` lines 1352–1356: inside the prefix a modified state that the rule also sets is not added to `site_modif_minus`) and in `clean_bound_modif` (line 1483). Also the `prefix=` field of `--debugging-mode` dumps. `Algebraic_construction.shift_agent_id` reads it but is a no-op with `delta = 0`.
- **OCaml:** `core/KaSa_rep/frontend/prepreprocess.ml` lines 947–957 (`translate_compil` → `translate_rule`; the edit case at lines 950–952: `(List.flatten l, List.flatten r), (List.length e.Ast.mix, 0, 0)`); `longuest_prefix` lines 438–452. Copied to `Cckappa_sig.prefix` in `preprocess.ml`.
- **Symptom:** `Ast.mixture` is `agent list list` (one list per `\`-separated line), so the prefix is the number of lines (usually 1), while the arrow form gets the length of the longest compatible prefix in agents. For edit rules `Ast.split_mixture` gives lhs/rhs of equal length with `Absent` placeholders, which `compatible_agent` accepts, so the intended prefix is the full flattened length. Example: `A(x[./1]), B(x[./1]) @ 1` gets `prefix = 1`; its arrow version gets 2. Consequence: agents at positions >= the line count are treated as outside the common prefix, so e.g. an unconstrained site that the rule sets gets its new state also listed in `site_modif_minus` (spurious inhibition arcs).
- **Rust:** `rust/crates/kappa-kasa/src/frontend/prepreprocess.rs` (`translate_rule`, the `RuleContent::Edit(e)` arm, ~lines 1439–1443: `e.mix.len()`). Pinned by the F1 Prepreprocess dump comparison (`dev/oracle/oracle_kasa_f1.ml` vs `rust/crates/kappa-kasa/examples/kasa_f1_dump.rs`, `prefix=` field; 0 differences on 7 664 models), indirectly by `influence_vs_oracle_kasa_influence` (`rust/crates/kappa-kasa/tests/oracle_influence.rs`, `quarks`/`low`).
- **Fix:** OCaml: `| Ast.Edit e -> let l, r = Ast.split_mixture e.Ast.mix in let l = List.flatten l and r = List.flatten r in (l, r), longuest_prefix l r` (= `(List.length l, 0, 0)`); with zero tails `refine_mixture_in_rule`/`translate_mixture_in_rule` produce the same mixtures. Rust: in the `Edit` arm, `let (l, r) = (flatten l, flatten r); ((l, r), longuest_prefix(&l, &r))`. Test: an edit rule and its arrow equivalent get equal prefixes and equal quarks. Gate impact: F1 dump `prefix=` field on every edit-notation model with more than one agent per line (known diff, many models); influence-map stages (`quarks`, `low`, ...) and `dev/oracle/kasa_cli_compare.sh`/`kasa_compare.py` influence outputs on edit-notation models where arcs change (measure and record in `known_diffs.py`).
- **Fix size:** M (one line, known diffs across many KaSa cases). **Depends on / group:** UB-103 (`clean_bound_modif` uses the same prefix).

## UB-90: `Print_handler.gexf_of_contact_map` edge names (Low, latent)

- **Severity:** Low (latent) — kept: the function's only caller is commented out.
- **Affects:** none observable: KaSa writes its GEXF contact map with `Preprocess.gexf_of_contact_map`; `Export.dump_raw_internal_contact_map` (`core/KaSa_rep/export/export.ml` lines 1235–1241), the only caller, is used nowhere (every `~dump:dump_raw_internal_contact_map`, lines 1251, 1266, 1857, 1905, is commented out).
- **OCaml:** `core/KaSa_rep/frontend/print_handler.ml` lines 470–496 (`gexf_of_contact_map`, starts at line 396; nodes written by `Dictionary_of_agents.iter`, lines 419–463). `Dictionary_of_agents.fold` passes `value (a, b) key acc` (`dictionary.mli` lines 87–88); the callback `fun _ ((), ()) agent_name (error, counter)` names the key (the agent number) `agent_name` and prints `string_of_agent_name agent_name`.
- **Symptom:** nodes are `<node id="A">`, `<node id="A:x">`, but the agent-to-site edges read `source ="0" target="0:x"`: they point to nodes that do not exist. The dual-relation edges use the names.
- **Rust:** `rust/crates/kappa-kasa/src/frontend/print_handler.rs` (`gexf_of_contact_map`, ~line 339). Pinned by the F2 handler dump comparison (`dev/oracle/oracle_kasa_f2.ml` vs `rust/crates/kappa-kasa/examples/kasa_f2_dump.rs`).
- **Fix:** OCaml: `fun agent_string ((), ()) agent_type (error, counter) -> let string_name = agent_string in ...` and keep `agent_type` (the number) for the `Agent_type_nearly_Inf_Int_storage_Imperatif.get ... handler.Cckappa_sig.sites` lookup (optionally also drop the stray space in `source =\"`). Rust: use the agent's name (dictionary value) for `string_name`, the key for the lookup. Test: every edge `source`/`target` is a declared node id. Gate impact: GEXF part of the F2 dump comparison (known diff); no KaSa CLI output.
- **Fix size:** S. **Depends on / group:** none.

## UB-100: `Preprocess.translate_view` drops the dead states (Low, latent in default runs)

- **Severity:** Low (latent in default runs) — kept: the fix only makes KaSa more precise (a rule testing a state that can never occur becomes dead); the current behaviour is a sound over-approximation.
- **Affects:** by code reading (not run), only KaSa runs where an internal state used in a mixture is missing from the handler's state dictionary. `List_tokens.scan_compil` (`core/KaSa_rep/frontend/list_tokens.ml` lines 518–550) declares states from `%agent` signatures, initial states, rule rhs and perturbation rhs; rule/perturbation lhs only when `Remanent_parameters.lexical_analysis_of_tested_only_patterns` holds (influence map on, or contact map at Low/Medium accuracy: `remanent_parameters.ml` lines 1272–1300; true by default), and `%obs`/`%var` never (`scan_observables` is a TODO stub). KaSa works from the raw AST and does not run KaSim's `Ast.infer_agent_signatures`. So with an implicit signature (no `%agent`/`%token`): a state that only occurs in a rule lhs is dead when the influence map is off and the contact map is off or at High/Full accuracy, and a state that only occurs in a `%obs`/`%var` is always dead (KaSim would reject the latter model, it does not infer signatures from observables). Outputs that could change after the fix: the KaSa reachability results for such rules (dead-rule warnings, views; such a rule can never apply, since the state is never produced) and, for variables, the influence map (`scan_var`/`scan_mixture_in_var` dead-state quarks and the arcs towards the variable).
- **OCaml:** `core/KaSa_rep/frontend/preprocess.ml` `translate_view` (starts at line 356), local `aux`: the `COUNTER_SEP` case binds the fourth component as `_dead_states_sites` (line 402); the `PORT_SEP` case does the same (line 468), so the recursive `aux interface ... dead_state_sites ...` (lines 1118–1119) gets the old map; `[ None ]` port state: lines 494–504 (`let error', _dead_state_sites = Map.add ... (Internal None)`, inside `| _, Some ...` after `| true, _` has matched, so `bool` is always false there: dead branch); `[ Some state ]` with an undeclared state (`| _, None | true, _` of the state dictionary): lines 577–587 (`let error', _dead_state_sites = Map.add ... (Internal (Some state))`, then returns the old `dead_state_sites`). The result (lines 1120–1163) already builds `Agent` only when `deadlink == dead_link_sites && deadstate == dead_state_sites && deadsites == dead_sites`, and `Dead_agent (..., dead_sites, dead_state_sites, dead_link_sites)` otherwise. Dead link sites (lines 812–815, 926–929) are threaded correctly, which shows the intended pattern.
- **Symptom:** the third component of `Dead_agent` is always empty, and an agent whose only problem is an undefined internal state is a plain `Agent` whose interface simply lacks that site (the test on it is silently dropped).
- **Rust:** `rust/crates/kappa-kasa/src/frontend/preprocess.rs` (`translate_view`, ~line 629: `let dead_state_sites = Map::empty()` at ~line 674 is never updated; the `(_, None) | (true, _)` arm of the state lookup binds `_dead_state_sites` at ~line 836; the final test at ~lines 1290–1296 checks only `dead_link_sites`/`dead_sites`; the dead `[None]` branch is not ported; module doc lines 9–11). Pinned by the F5 stage oracle (`dev/oracle/oracle_kasa_frontend.ml`, `c_compil` stage; `frontend_vs_oracle_kasa_frontend` in `rust/crates/kappa-kasa/tests/oracle_frontend.rs`).
- **Fix:** OCaml, both occurrences plus the threading: (1) line 468: `let error, (c_interface, question_marks, dead_sites, dead_state_sites) =` so that the recursive call at lines 1118–1119 receives the updated map; (2) line 578: `let error', dead_state_sites = Ckappa_sig.Site_map_and_set.Map.add parameters error site_name (Ckappa_sig.Internal (Some state)) dead_state_sites in (Exception.check_point ..., (c_interface, question_marks, dead_sites, dead_state_sites))`; (3) line 495: the same rebinding (or delete the unreachable `if bool then ... else` and keep the `else` body); (4) line 402: `dead_state_sites` instead of `_dead_states_sites` (no semantic change: the counter case never adds a dead state). No change is needed in the final construction: with the map threaded, a non-empty `dead_state_sites` is no longer physically equal to `deadstate`, so an agent with only undefined states becomes `Dead_agent (agent, dead_sites, dead_state_sites, dead_link_sites)` with the states listed. Rust: `let mut dead_state_sites` (~line 674); in the `(_, None) | (true, _)` arm assign `dead_state_sites = ds` from `map::add`; change the final test to `dead_link_sites.is_empty() && dead_sites.is_empty() && dead_state_sites.is_empty()`; update the module doc and the comment at ~line 1290. Downstream once `Dead_agent` appears: `Quark.scan_rule` (lines 1036–1044) and `scan_mixture_in_var` (line 749 ff.) add `dead_states`/`dead_states_minus` quarks from the third component; `Algebraic_construction.check_interface` compares the dead-state maps (Medium influence map; see UB-107/UB-108); the rule translation of `preprocess.ml` treats a `Dead_agent` lhs specially (lines 1772, 1851, 1812/1909 `dead` flag); the reachability domains (`agents_domain`, `views_domain`, `bdu_static_views`, ...) treat a dead lhs agent as never matched. Test: translate a view with a handler lacking the state; expect `Dead_agent` with the state in the third component. Gate impact: `c_compil` stage of the F5 oracle on the inputs above (known diff; none in the default corpus if every model declares or scans its states); KaSa reachability/influence outputs of implicit-signature models with lhs-only states run without influence map (`kasa_compare.py`/`kasa_reachability_oracle.sh` cases if any; measure).
- **Fix size:** S (one function per language; few known diffs). **Depends on / group:** UB-104 (quark dead maps), UB-107/UB-108 (dead agents in `check_interface`); UB-101 (same file).

## UB-101: `Preprocess.set_released_sites` resets the set on lhs-only sites (Low, latent)

- **Severity:** Low (latent) — kept: the rhs view of a kept agent always documents its lhs sites in KaSa's translation, so the branch is not reached.
- **Affects:** none observable (would affect the half-release actions of the compiled rule: reachability analysis and influence map).
- **OCaml:** `core/KaSa_rep/frontend/preprocess.ml` lines 1326–1370 (`set_released_sites`); the lhs-only callback of `Map.fold2` at lines 1328–1329: `(fun parameters error _site _state _ -> Exception.warn parameters error __POS__ Exit set)`. Caller: rule translation, line 1896 (`set_released_sites parameters error k lagk ragk half_release_set`).
- **Symptom:** the callback ignores the accumulator (its last argument) and returns the `set` argument of `set_released_sites`, i.e. the set as it was before this agent: the released sites of this agent found earlier in the fold are lost (the sites of earlier agents are in `set` and are kept), and a warning is logged.
- **Rust:** `rust/crates/kappa-kasa/src/frontend/preprocess.rs` (`set_released_sites`, ~line 1521; returns `init = s0.clone()` in that case; module doc lines 14–15). Covered by `frontend_vs_oracle_kasa_frontend` (never reaches the branch).
- **Fix:** OCaml: `(fun parameters error _site _state set -> Exception.warn parameters error __POS__ Exit set)`. Rust: return the accumulator instead of `init`. Unit test with crafted views (a released site, then an lhs-only site): the released site stays, plus a warning. Gate impact: none.
- **Fix size:** S. **Depends on / group:** UB-100 (same file).

## UB-102: `Print_cckappa.print_removed_counters` prints a missing upper bound as minus infinity (Low)

- **Severity:** Low — kept (wrong text in a debug dump; could be read as Cosmetic).
- **Affects:** KaSa `--debugging-mode` dump of the compiled rules ("counters:" lines of `print_actions`, `Print_cckappa.print_compil`, called from `core/KaSa_rep/export/export.ml` lines 405 and 1224), for rules that remove an agent whose counter is tested with a lower bound only (e.g. `A(c{>=2}) -> .`): `[2 .. -oo[` instead of `[2 .. +oo[`.
- **OCaml:** `core/KaSa_rep/frontend/print_cckappa.ml` line 759 (`print_removed_counters`, lines 740–767: `| None -> Remanent_parameters.get_minus_infinity_symbol parameters` for `max`; the sibling printers at lines 704/721 use `get_plus_infinity_symbol`). The list comes from `preprocess.ml` lines 1529–1552.
- **Rust:** `rust/crates/kappa-kasa/src/frontend/print_cckappa.rs` (`print_removed_counters`, ~line 568; `bound(p, condition.max, sy.minus_infinity)` at ~line 578). Compared by the trace (`--debugging-mode`) variants of the frontend/influence oracles and the KaSa CLI cases.
- **Fix:** OCaml: `| None -> Remanent_parameters.get_plus_infinity_symbol parameters` for `max` (optionally take the right bracket from the `close_int_interval_*` symbols; same default strings). Rust: `bound(p, condition.max, sy.plus_infinity)`. Gate impact: `--debugging-mode` outputs of models that remove agents with lower-bounded counter tests (known diff in the trace variants / `kasa_cli_compare.sh` cases that use it).
- **Fix size:** S. **Depends on / group:** none.

## UB-103: `Quark.clean_bound_modif` maps a side-effect label to agent `1 - l` (Low, latent)

- **Severity:** Low (latent) — kept: the misclassified entries can never match.
- **Affects:** none observable (KaSa influence map quarks).
- **OCaml:** `core/KaSa_rep/influence_map/quark.ml` lines 577–591 (`clean_bound_modif`: `agent_id_of_label` at lines 578–585 uses `1 - l` for `l < 0`; the prefix filter at lines 587–591). Side-effect labels are created as `-1 - agent_id` (lines 1186–1187, 1427–1428). Called from `scan_rule` (line 1483) with `common_prefix = rule.prefix`.
- **Symptom:** label `-1 - i` decodes to `i + 2` instead of `i`, so the half-bond-breaking entries of agents `prefix - 2` and `prefix - 1` count as outside the common prefix. Latent: only `set2_` can hold negative labels and it is only subtracted from `set1`, which holds non-negative labels.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/quark.rs` (`clean_bound_modif`, ~line 478; closure at ~line 485). Pinned by `influence_vs_oracle_kasa_influence` (`rust/crates/kappa-kasa/tests/oracle_influence.rs`, `quarks` and `low` stages).
- **Fix:** OCaml: `if l >= 0 then l else -1 - l` (better: put the encode/decode pair in `Quark_type.Labels`). Rust: `-1 - l` in the closure. Unit test of the round trip `agent_id_of_label (-1 - i) = i`. Gate impact: none expected (any diff would contradict the latency argument).
- **Fix size:** S. **Depends on / group:** UB-83 (the `prefix` itself).

## UB-104: `Quark.scan_rule` drops the lhs bound-site tests and the dead agents/sites/states tested by rules (Low, latent)

- **Severity:** Low (latent) — changed from Low: the only lost update (`dead_agent`) needs an `Unknown_agent` in a rule lhs, which cannot occur when quarks are computed (see Affects).
- **Affects:** none observable in KaSa runs. Quarks are only computed for the influence map, and then `List_tokens` also scans tested-only patterns (`lexical_analysis_of_tested_only_patterns`, true whenever the influence map is on), so every agent of a rule lhs is declared and never translated as `Unknown_agent`. If reached, the `dead_agent`-based arcs of `core/KaSa_rep/influence_map/influence_map.ml` lines 158–177 (`dead_agent` vs `dead_agent_plus`/`dead_agent_minus`) would be missing and the `dead_agent**:` section of the quark dump (`print_quarks.ml` line 286, `--debugging-mode`) would stay empty.
- **OCaml:** `core/KaSa_rep/influence_map/quark.ml` `scan_rule` (lines 885–1567): the lhs fold result is bound at lines 910–919 as `_site_bound_test`, `_dead_agents`, `_dead_sites`, `_dead_states`; `add_dead_agent` is called for `Unknown_agent` at lines 997–1000; the returned record (lines 1547–1567) sets `dead_agent = dead_agents_test; dead_sites = dead_sites_test; dead_states = dead_states_test` (the values read before the fold) and does not set `site_test_bound`.
- **Symptom:** `site_test_bound`, `dead_sites` and `dead_states` are `Int_storage` imperative arrays whose outer dimension is `n_agents` (`create_biggest_key`, lines ~70–101), so the updates are made in place on the shared storage and survive (inner storages that grow are stored back into the outer array in place). `dead_agent` is a persistent `StringMap`: `add_dead_agent` (lines 388–423) adds a new key for a new agent type and that map is dropped, so `dead_agent` stays empty. Its companion `dead_agent_minus` is threaded and kept.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/quark.rs` (`scan_rule`, ~line 728; Rc-shared imperative storages reproduce the in-place updates; module doc line 14). Pinned by `influence_vs_oracle_kasa_influence` (`rust/crates/kappa-kasa/tests/oracle_influence.rs`, `quarks` stage, trace variant).
- **Fix:** OCaml: bind the fold results `(agent_test, site_test, site_bound_test, dead_agents, dead_sites, dead_states, dead_agents_minus, dead_sites_minus, dead_states_minus)` and return `{ quarks with ...; Quark_type.site_test_bound = site_bound_test; Quark_type.dead_agent = dead_agents; Quark_type.dead_sites = dead_sites; Quark_type.dead_states = dead_states; ... }` (check that no later code in `scan_rule` relies on the shadowed names `dead_sites`/`dead_states`; the later folds use their own names). Rust: store the fold's values in the returned record instead of the pre-fold ones. Gate impact: none on KaSa CLI runs (unreachable); `quarks` stage unchanged on the corpus. Becomes relevant if quarks are computed on a handler that lacks lhs agents (API use) or if `List_tokens` changes.
- **Fix size:** S. **Depends on / group:** UB-100 (dead states of `Dead_agent`), UB-105, UB-107 (unknown agents in the Medium map).

## UB-105: `Quark.scan_var` only scans a variable that is a bare Kappa instance, positively (Low)

- **Severity:** Low — missing influence-map arcs towards composite variables; the code is marked "to do", so it is a known simplification, not a wrong computation.
- **Affects:** KaSa influence map (all accuracies: `--compute-influence-map` DOT/HTML/JSON outputs, `--backdoor-dump-nbr-influences`), and the quark dump of `--debugging-mode` (the `agent_var--**:` / `site_vars--**:` sections never print). Also KaSaAgent/KappaSwitchman `INFLUENCE_MAP` replies.
- **OCaml:** `core/KaSa_rep/influence_map/quark.ml` lines 828-855 (`scan_var`; `aux` only matches `Alg_expr.KAPPA_INSTANCE` at the root, every other constructor is `(* to do *)`, and `list_neg` is always `[]`). Called from `scan_var_set` (lines 1582-1591). `scan_mixture_in_var` lines 635-823, `scan_pos_mixture`/`scan_neg_mixture` lines 825-826.
- **Symptom:** a mixture under an operator (`2 * |A()|`, `|A()| + |B()|`, `[log] |A()|`, `[if] ...`) contributes no quarks; since `scan_neg_mixture` is never reached, the `agent_var_minus`/`site_var_minus`/`site_bound_var_minus` quarks stay empty. Repro (derived from the code, not run): `%agent: A(x{u p})`, `%var: 'pA' |A(x{p})|`, `%var: 'twice' 2 * |A(x{p})|`, `'phos' A(x{u}) -> A(x{p}) @ 1`: `phos -> 'pA'` is an arc, `phos -> 'twice'` is not.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/quark.rs` (`scan_var`, ~line 671). Pinned by `rust/crates/kappa-kasa/tests/oracle_influence.rs` (`influence_vs_oracle_kasa_influence`, `quarks` and `low` stages).
- **Fix:** walk the whole expression with a polarity (`Pos|Neg|Both`): `KAPPA_INSTANCE` goes to `list_pos`/`list_neg`/both; `SUM` keeps the polarity of both operands, `MINUS` flips the right one, `UMINUS` flips; every other operator, `IF` (including mixtures in the condition), `DIFF_KAPPA_INSTANCE`, `DIFF_TOKEN` use `Both`; `CONST`/`TOKEN_ID`/`STATE_ALG_OP`/`ALG_VAR` add nothing (following `ALG_VAR` needs the variable dependency graph, separate feature). Check that reusing `dead_*_minus` for negative variable occurrences gives the intended arcs (or add variable-specific fields). Teach `Algebraic_construction.filter_influence`/`filter_influence_high` `get_var` the same (check each instance instead of warning "Composite observable"), otherwise Medium/High maps still drop these arcs. Rust: same change in `quark::scan_var` and `algebraic_construction::{filter_influence, filter_influence_high}`. Gate impact: known diffs in `oracle_influence.rs` stages `quarks`, `low`, `medium`, `bidirectional`, `local` on every model with a composite variable, and in `dev/oracle/kasa_cli_compare.sh` influence-map cases; regenerate influence-map goldens. Semantics (sign handling) needs a maintainer decision first.
- **Fix size:** M (behaviour decision on polarity; two modules). **Depends on / group:** UB-106 (same `get_var` in `algebraic_construction`), UB-104.

## UB-106: `Algebraic_construction.filter_influence` drops the error log on variables (Low, latent)

- **Severity:** Low (latent) — only error-log content; nothing is logged in the fold on valid models.
- **Affects:** KaSa final error report (stderr / `Exception.print`, and the `errors` of the JSON/agent state) for the Medium (`--influence-map-accuracy-level Direct`, default) and High/Full influence maps. None observable on valid models.
- **OCaml:** `core/KaSa_rep/influence_map/algebraic_construction.ml`: `filter_influence` (line 292), local `get_var` lines 295-307 (returns the closed-over `error` argument), used at line 377; same pattern in `filter_influence_high` (line 406), `get_var` lines 411-424, used at line 495. Callers: `core/KaSa_rep/export/export.ml` (Medium and High internal influence maps).
- **Symptom:** every influence towards a variable resets the fold's error log to the one `filter_influence` was called with; warnings logged for earlier pairs (e.g. "Missing rule", safe-mode warnings in `check`) are lost. The "Composite observable" warning path also raises `Pass` with the initial log plus the warning, losing the same entries.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/algebraic_construction.rs` (`filter_influence` ~line 363, note at ~430; `filter_influence_high` ~line 492, note at ~533). Pinned by `rust/crates/kappa-kasa/tests/oracle_influence.rs` (`influence_vs_oracle_kasa_influence`, `medium` stage, error-log comparison).
- **Fix:** make the log an argument: `let get_var error v = ...` in both functions and call `get_var error v` at lines 377 and 495. Rust: pass the current `error` to the `get_var` equivalent in `filter_influence` and `filter_influence_high`. Gate impact: only the error-log comparison of the `medium` stage (and High in `kasa_cli_compare.sh` cases `c8-im-high`/`c8-im-full`) on models that log a warning before a variable influence; expected to be none on the current corpus.
- **Fix size:** S. **Depends on / group:** UB-105 (same `get_var`), UB-107/UB-108 (same file); error-log-drop family UB-110, UB-115, UB-125 (and UB-133, UB-134).

## UB-107: `Algebraic_construction.check` lets `False` escape on unknown agents (Low)

- **Severity:** Low — uncaught exception (KaSa stops) only when the frontend produced an `Unknown_agent`, i.e. an agent missing from the signature dictionary.
- **Affects:** KaSa with the Medium influence map (default `--influence-map-accuracy-level Direct`, also `--backdoor-dump-nbr-influences`, KaSaAgent/KappaSwitchman `INFLUENCE_MAP` at Medium): KaSa terminates with `Kappa_influence_map.Algebraic_construction.False(_)` on stderr instead of producing the map. High/Full are not affected (`filter_influence_high` catches `False`, lines 441-444).
- **OCaml:** `core/KaSa_rep/influence_map/algebraic_construction.ml`: `exception False` line 15; `check` lines 61-271; `check_interface` lines 156-262 raises `False` outside any handler at lines 169, 172, 176, 230 and 238 (the raises inside the `deal_with` callbacks are caught at lines 132/153). `filter_influence` (lines 292-402) calls `check` without catching `False` (only `Exit` around `filter_couple` and `Pass` per pair). `Unknown_agent` comes from `Preprocess.translate_view` (`core/KaSa_rep/frontend/preprocess.ml` lines 364-376).
- **Symptom:** an influence involving an unknown agent (or a dead agent on the second side with `allow_dead_agent = false`, only in High where it is caught) aborts the whole Medium map instead of discarding that influence.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/algebraic_construction.rs` (`check_interface` ~line 263 returns `Err`, `check` ~line 200 turns it into `escape_false()` = `Exn::Other("Kappa_influence_map.Algebraic_construction.False(_)")`; `check_or_false` ~line 216 is the non-raising variant used by High). Pinned by `rust/crates/kappa-kasa/tests/oracle_influence.rs` (`influence_vs_oracle_kasa_influence`, `medium` stage, rules with unknown agents).
- **Fix:** in `check_interface`, replace each top-level `raise (False error)` (lines 169, 172, 176, 230, 238) by `error, (false, (to_do, already_done))`, so the existing `if bool then check_agent ... else error, None` discards the influence; optionally also wrap the body of `check` in `try ... with False error -> error, None` as a safety net. Rust: in `check`, map `Err(error)` to `(error, None)` instead of `escape_false()` (or return `Ok((e,(false,st)))` from the `UnknownAgent`/dead arms of `check_interface`). Gate impact: known diffs in `oracle_influence.rs` `medium`, `bidirectional`, `local` stages on the unknown-agent models, and any `kasa_cli_compare.sh`/kafuzz case that currently records the crash (exit code, stderr).
- **Fix size:** S. **Depends on / group:** UB-108 (same function), UB-106, UB-104.

## UB-108: `Algebraic_construction.check_interface` ignores the result for two dead agents (Low)

- **Severity:** Low — the Medium influence map is an over-approximation; this only keeps extra (spurious) arcs between rules with dead agents.
- **Affects:** KaSa Medium influence map (default accuracy `Direct`): `--compute-influence-map` outputs, `--backdoor-dump-nbr-influences`, the bidirectional/local maps, KaSaAgent/KappaSwitchman `INFLUENCE_MAP`/local map replies; only models whose rules contain dead agents (`Cckappa_sig.Dead_agent`).
- **OCaml:** `core/KaSa_rep/influence_map/algebraic_construction.ml`, `check_interface`, `Dead_agent`/`Dead_agent` case lines 182-207 (`let error, (_bool, (to_do, already_done)) = deal_with ...` at line 185, then `(* to do check consistency of dead sites *)` and `error, (true, (to_do, already_done))` at line 207). `deal_with` (lines 101-155) returns its input injections with `false` on failure.
- **Symptom:** incompatible interfaces/bonds (or a dead site on one side present on the other) between two dead agents never cut the influence; the check continues with the injections from before the failed `deal_with`.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/algebraic_construction.rs` (`check_interface` ~line 263, the `DeadAgent`/`DeadAgent` arm ~line 300 "the result is ignored (UB-108)"). Pinned by `rust/crates/kappa-kasa/tests/oracle_influence.rs` (`influence_vs_oracle_kasa_influence`, `medium` stage).
- **Fix:** return `deal_with error (...) ag1 ag2 bonds1 bonds2 (to_do, already_done)` directly, as the other three cases do (the iteration callback already raises `False` for dead-site conflicts, which `deal_with` catches). Rust: return the `(bool, st)` of `deal_with` in that arm. Gate impact: known diffs in `oracle_influence.rs` `medium`, `bidirectional`, `local` stages on models with two dead agents of the same type; regenerate the affected influence-map goldens.
- **Fix size:** S. **Depends on / group:** UB-107 (same function), UB-104 (dead-agent quarks).

## UB-109: `Local_influence_map.visit` explores the backward negative influences with the forward distance (Low)

- **Severity:** Low — wrong neighbourhood of the local influence map when `fwd`/`bwd` bounds differ; API-only.
- **Affects:** not the KaSa CLI. Only the local influence map API: KaSaAgent / KappaSwitchman `get_local_influence_map` replies (`core/api/kasa_client.ml`, `core/agents/kappaswitchman_mpi.ml` line 198, `Export_to_json.get_local_influence_map`), used by the Kappa UI.
- **OCaml:** `core/KaSa_rep/influence_map/local_influence_map.ml`, `visit` lines 172-217; `distance_next`/`distance_prev` at lines 181-182; the faulty call is lines 202-205 (`(add_rev add_negative_influence) ... distance_next neg_bwd`, line 205), while the backward positive call (lines 197-200) uses `distance_prev`. `explore_influence_map ?fwd ?bwd ~total` line 219.
- **Symptom:** predecessors through inhibition arcs are kept/dropped according to the forward budget and get a wrong distance. Repro (derived, not run): `r1` inhibits `r2`; local map of `r2` with `fwd=0,bwd=1` misses `r1`; with `fwd=1,bwd=0` it includes it.
- **Rust:** `rust/crates/kappa-kasa/src/influence_map/local_influence_map.rs` (`visit` ~line 201; the `neg_bwd` call ~line 258-268). Pinned by `rust/crates/kappa-kasa/tests/oracle_influence.rs` (`influence_vs_oracle_kasa_influence`, `local` stage, requests from `local_requests`).
- **Fix:** pass `distance_prev` for `neg_bwd` (line 205). Rust: same argument in `visit`. Gate impact: known diffs in the `local` stage of `oracle_influence.rs` for requests with bounds on graphs with inhibition arcs (also distances/order with `total` only), and in `dev/oracle/kasa_agent_compare.sh` if it issues local-map requests.
- **Fix size:** S. **Depends on / group:** none.

## UB-110: the flow-of-information traces drop their error logs (Low, latent)

- **Severity:** Low (latent) — only error-log content; the printers log nothing on valid models.
- **Affects:** KaSa final error report, only with `--compute-ODE-flow-of-information` / `--compute-stochastic-flow-of-information` together with `--debugging-mode` (trace). None observable on valid models.
- **OCaml:** `core/KaSa_rep/flow/ode_fragmentation.ml`, `scan_rule_set` (line 1121), the dropped print result `let _ = if get_do_ODE_flow_of_information && get_trace then (... Handler.string_of_rule ... with _ -> Exception.warn ...) else error in` at lines 1161-1177; `core/KaSa_rep/reachability_analysis/stochastic_classes.ml`, `stochastic_classes` lines 269-274 (`let _ = print_stochastic_class parameters error handler result in` at line 273).
- **Symptom:** warnings logged while printing a rule (including the `with _ ->` fallback warning) or a stochastic class are lost from the final log.
- **Rust:** `rust/crates/kappa-kasa/src/flow/ode_fragmentation.rs` (`scan_rule_set` ~line 562, note ~585); `rust/crates/kappa-kasa/src/reachability_analysis/stochastic_classes.rs` (`stochastic_classes` ~line 230, note ~237). Pinned by `rust/crates/kappa-kasa/tests/oracle_influence.rs` (`influence_vs_oracle_kasa_influence`, `ode_flow` and `ctmc_flow` stages, trace variant).
- **Fix:** `let error = if ... then (...; error) else error in` before `scan_rule` in `ode_fragmentation.ml`, and `let error = print_stochastic_class parameters error handler result in error, result` in `stochastic_classes.ml`. Rust: thread the returned `Errors` in both functions. Gate impact: none expected (no corpus input logs there); error-log comparison of the `ode_flow`/`ctmc_flow` trace stages would be the place to see it.
- **Fix size:** S. **Depends on / group:** error-log-drop family UB-106, UB-115, UB-125 (and UB-133, UB-134).

## UB-111: `Mvbdu_algebra.width` counts the true branch twice (Low, latent)

- **Severity:** Low (latent) — no caller in KaSa, KaSim, KaDE or the sanity tests.
- **Affects:** none observable (latent; only `Mvbdu_wrapper.mvbdu_width` library API).
- **OCaml:** `core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml`, `width` lines 776-811; defect at lines 789-791 (second recursive call on `mvbdu.Mvbdu_sig.branch_true`). Reached via `Boolean_mvbdu.width` (memo `boolean_mvbdu_width`) and `Mvbdu_wrapper.Make(...).mvbdu_width`.
- **Symptom:** `width(node) = 2 * width(branch_true)`; the false branch is never visited. E.g. `x1 = 0` has width 1 but gets 0 or 2. (The old entry said the sanity tests call it: they do not; only the wrapper API and the rewrite's mvbdu oracle `"width"` op.)
- **Rust:** `rust/crates/kappa-mvbdu/src/mvbdu_algebra.rs` (`width` ~line 852, comment "upstream: the "false" width is the true branch's again" ~line 872). Pinned by `rust/crates/kappa-mvbdu/tests/oracle_mvbdu.rs` (`mvbdu_vs_oracle_kasa_mvbdu`, `"width"` op; runner `dev/oracle/kasa_mvbdu_oracle.sh`).
- **Fix:** use `mvbdu.Mvbdu_sig.branch_false` in the second call. Rust: `&mv.branch_false` in `width`, update the module doc. Gate impact: the `"width"` op of `oracle_mvbdu.rs` becomes a known diff (skip or compare against an independent count); no KaSa output changes.
- **Fix size:** S. **Depends on / group:** UB-112, UB-113 (unused mvbdu helpers).

## UB-112: `Mvbdu_algebra.height` stops at the first node below the head (Low, latent)

- **Severity:** Low (latent) — not used by any analysis.
- **Affects:** none observable (latent; only `Mvbdu_wrapper.mvbdu_height` library API).
- **OCaml:** `core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml`, `height` lines 814-858 (was 813-850); inner `aux` lines 822-848, spurious warning line 844 (`acc = None`), early return line 847, seed `aux handler error [ mvbdu_input ] None` line 849.
- **Symptom:** at the first node whose variable differs from the head, `acc = None` logs a warning and `aux` returns `max 0 (1 + h)` without visiting the rest of the to-do list: every non-trivial mvbdu logs an error and gets the height of one sub-mvbdu only.
- **Rust:** `rust/crates/kappa-mvbdu/src/mvbdu_algebra.rs` (`height` ~line 894, comment ~line 932). Pinned by `rust/crates/kappa-mvbdu/tests/oracle_mvbdu.rs` (`mvbdu_vs_oracle_kasa_mvbdu`, `"height"` op, error logs compared).
- **Fix:** integer accumulator starting at 0 and keep walking: `| Node _ | Leaf _ -> let h = ... in aux handler error q (max acc (1 + h))`, `| [] -> error, (handler, Some acc)`, seed `aux ... [ mvbdu_input ] 0`; keep the warning only for a `None` recursive result. Rust: same loop in `height` (`acc: i64 = 0`, continue, return `Some(acc)`). Gate impact: the `"height"` op (value and error log) of `oracle_mvbdu.rs` becomes a known diff; no KaSa output changes.
- **Fix size:** S. **Depends on / group:** UB-111, UB-113 (unused mvbdu helpers).

## UB-113: `build_reverse_sorted_renaming_list` sorts in increasing order (Low, latent)

- **Severity:** Low (latent) — no caller in `core/`.
- **Affects:** none observable (latent; library API `Mvbdu_wrapper` / `Internalize`).
- **OCaml:** `core/KaSa_rep/abstract_domains/mvbdu/mvbdu_wrapper.ml` line 824 in `Make` (`let build_reverse_sorted_renaming_list = build_sorted_renaming_list`); lifted by `Internalize` lines 1202-1203 and the `Optimize` wrapper line 1416; declared at lines 202 and 394.
- **Symptom:** a reverse-sorted input is treated as sorted, so the resulting renaming list is reversed. Only the rewrite's mvbdu oracle (`dev/oracle/oracle_kasa_mvbdu.ml`) calls it.
- **Rust:** `rust/crates/kappa-mvbdu/src/mvbdu_wrapper.rs` (`make::build_reverse_sorted_renaming_list` ~line 574) and `rust/crates/kappa-mvbdu/src/internalize.rs` (~line 288). Pinned by `rust/crates/kappa-mvbdu/tests/oracle_mvbdu.rs` (`mvbdu_vs_oracle_kasa_mvbdu`, renaming-list builder kind 2).
- **Fix:** `let build_reverse_sorted_renaming_list = build_reverse_sorted_association_list` (defined at line 765). Rust: call `build_reverse_sorted_association_list` in `make::build_reverse_sorted_renaming_list` (`internalize` follows). Gate impact: oracle sequences using kind-2 renaming lists become known diffs from the first use (later ids shift); no KaSa output changes.
- **Fix size:** S. **Depends on / group:** UB-111, UB-112 (unused mvbdu helpers).

## UB-114: `Bdu_static_views.collect_proj_bdu_test_restriction_pattern` keeps the last agent only (Low, latent)

- **Severity:** Low (latent) — changed from Low: the field is never read (`_get_store_proj_bdu_test_restriction_pattern` in `views_domain.ml` lines 78-80 is unused), so nothing observable depends on it.
- **Affects:** none observable (latent); only wasted work in every KaSa run with the views domain (default).
- **OCaml:** `core/KaSa_rep/reachability_analysis/bdu_static_views.ml`, `collect_proj_bdu_test_restriction_pattern` lines 832-866 (was 830-866), defect at line 863 (`error, get_pair_list)` replaces the accumulator). Called per rule by `scan_rule_static_pattern` (line 958) from `scan_rule_set_pattern` (line 969); stored by `views_domain.ml` `initialize`.
- **Symptom:** the fold over the pattern's agents returns the current agent's `get_pair_list` instead of adding it to `store_result`, so `store_proj_bdu_test_restriction_pattern` only holds the restrictions of the last proper agent of the last rule.
- **Rust:** `rust/crates/kappa-reachability/src/bdu_static_views.rs` (`collect_proj_bdu_test_restriction_pattern` ~line 970); stored in `views_domain.rs` (`domain_static_information_pattern`). Not pinned by any test (the field is never printed); only code review keeps it in lockstep.
- **Fix:** either accumulate (`error, List.rev_append get_pair_list store_result`), or, better since there is no reader, delete the field with `scan_rule_set_pattern` and `domain_static_information_pattern`. If a reader is added later, key it by `(rule_id, agent_id)`. Rust: same in `bdu_static_views.rs` and `views_domain.rs`. Gate impact: no observable diff (reachability oracle must stay 0 DIFF).
- **Fix size:** S. **Depends on / group:** none.

## UB-115: covering-class computations drop part of their error logs (Low, latent)

- **Severity:** Low (latent) — only error-log content on internal errors; the third case is unreachable from the CLI.
- **Affects:** KaSa final error report, only on internal errors (none observable on valid models).
- **OCaml:** `core/KaSa_rep/reachability_analysis/covering_classes_main.ml`:
  - `clean_classes` lines 353-443: the recursive `aux` (lines 395-430, was 395-435) closes over the outer `error` of the lookups (lines 387-393), so `[] -> error, remanent` and the `check_point` (line 416) drop the errors of the previous iterations.
  - `site_covering_classes` lines 591-623 (was 533-603): the inner `List.fold_left (fun (_error, store_result) ...)` (line 605) restarts every `add_dependency_pair_sites_cv` from the dictionary fold's error.
  - `scan_rule_set_remanent` lines 448-557 (was 627-650): the site-dependency dump `let _ = if Remanent_parameters.get_dump_site_dependencies parameters then ...` (lines 490-538) discards its errors and prints on `stdout`. `Config.dump_site_dependencies` (`core/parameters/config.ml` line 91) is never set by an option: there is no `--dump-site-dependencies` flag, so this case is reachable only programmatically.
- **Rust:** `rust/crates/kappa-reachability/src/covering_classes_main.rs` (`clean_classes` ~line 416; `scan_rule_set_remanent` ~line 504, dump dropped ~line 541-545; `site_covering_classes` ~line 625, `let (_error, store_result) = acc;` ~line 645). No dedicated test; the reachability oracle (`rust/crates/kasa/tests/oracle_reachability.rs` `reachability_vs_oracle_kasa_reachability`, `dev/oracle/kasa_reachability_oracle.sh`) compares the error report but no input logs on these paths.
- **Fix:** (1) make `aux` take `error` (`let rec aux error to_visit potential_supersets`), thread the lookup and `Set.inter` errors, return `error, remanent` on `[]`, drop the now-redundant `check_point`; (2) `fun (error, store_result) site_type_cv ->` in `site_covering_classes`; (3) `let error = if get_dump_site_dependencies ... then (... iter ... ) else error in`, and print through `Remanent_parameters.get_logger` instead of `stdout`. Rust: the same three changes in the functions above. Gate impact: none expected (reachability oracle stays 0 DIFF).
- **Fix size:** S. **Depends on / group:** error-log-drop family UB-106, UB-110, UB-125 (and UB-133, UB-134).

## UB-116: mvbdu memo tables outlive the handler they belong to; a stale handler can make the algebra loop (Medium, latent)

- **Severity:** Medium (latent) — kept: a stale handler can make the mvbdu algebra recurse forever (`Stack_overflow`) or return mvbdus of another dictionary (wrong results). No real/fuzzed model was seen to loop; the wrong-result consequence is shown at model level by UB-128. Whether UB-131 (default reachability) ever hits a stale memo entry is unmeasured: if it does, this is High.
- **Affects:** KaSa reachability analysis whenever a computation resumes from an older handler: UB-126 (`Agents_domain.print`, later prints/`--debugging-mode` traces), UB-128 (backdoor dumps `--backdoor-dump-*`), UB-131 (`Parallel_bonds.apply_rule`, every run with the parallel-bonds domain). Directly visible only via the mvbdu library / oracle.
- **OCaml:** `core/KaSa_rep/abstract_domains/mvbdu/memo_sig.ml` lines 75-101 (`handler` record: `data` = memo tables + persistent dictionaries); `core/KaSa_rep/abstract_domains/mvbdu/boolean_mvbdu.ml` lines 77-81 (`Hash_1/2/3` = `Int_storage.*_Imperatif`, mutable arrays), `memo_tables` record from line 85, `init_data` line 317, allocators `mvbdu_allocate` line 438 and `gen_list_allocate`/`*_list_allocate` lines 868-897; `core/KaSa_rep/abstract_domains/mvbdu/mvbdu_algebra.ml` `project_keep_only` lines 697-774 (`cmp > 0` branch lines 719-731: memoised `clean_head` then recursion), same shape in `project_keep_only_with_threshold` (line 860) and `project_abstract_away` (line 967).
- **Symptom:** handler copies share the imperative memo tables while their dictionaries diverge; after resuming from an older copy, fresh ids reuse ids the tables already map to mvbdus of the newer dictionary. A memoised `clean_head` can return an mvbdu that does not shrink and `project_keep_only` recurses forever (OCaml `Stack_overflow`). Repro: kappa-mvbdu oracle seed 2325 (`save`, work, `restore k`, `project_keep_only`): `KAPPA_MVBDU_SEED=2325 KAPPA_MVBDU_N=1 cargo test --release -p kappa-mvbdu --test oracle_mvbdu` (on a compute node).
- **Rust:** `rust/crates/kappa-mvbdu/src/boolean_mvbdu.rs` (`Handler` ~line 107 is `Clone` and shares `MemoTables` ~line 58); `rust/crates/kappa-mvbdu/src/mvbdu_algebra.rs` (`enter()` ~line 44 raises `Stack_overflow` past `MAX_DEPTH = 100_000` ~line 27; `project_keep_only` ~line 788). The depth cut-off is the approved deviation DV-3 (`docs/rust-rewrite/DEVIATIONS.md`). Pinned by `rust/crates/kappa-mvbdu/tests/oracle_mvbdu.rs` (`mvbdu_vs_oracle_kasa_mvbdu`, `save`/`restore` ops, seed 2325; runner `dev/oracle/kasa_mvbdu_oracle.sh`).
- **Fix:** two layers. (1) Fix the callers so no handler is ever resumed: UB-126, UB-128, UB-131 (then grep `core/KaSa_rep` for `let _, x = f state` / `set_mvbdu_handler <old>`). (2) Make the memo tables safe: add a shared high-water mark `(mvbdu, assoc, range, vars dictionary sizes) ref` to `memo_tables`; at every memo `get`/`store` and every allocate, if the handler's dictionary sizes (`Dictionary.last_entry`) are below the mark, replace `data` by a fresh `init_data` (resumed handler gets its own tables), else raise the mark. (Alternative: persistent Map-based memo tables, O(log n) per access.) Rust: callers in `kappa_reachability::agents_domain::print`, `kasa::export::with_dropped_state`, `kappa_reachability::parallel_bonds` `apply_rule`; high-water check in `boolean_mvbdu.rs` get/store/allocate. Afterwards reword or close DV-3 (no endless recursion remains; preferably make deep recursions iterative and drop `enter()`). Gate impact: `oracle_mvbdu.rs` sequences containing `restore` become known diffs after the first `restore`; reachability oracle / kafuzz diffs as listed for UB-126/UB-128/UB-131 (backdoor and trace outputs).
- **Fix size:** L (cross-crate design change; deviation DV-3 follows). **Depends on / group:** stale-handler group UB-116 + UB-126 + UB-128 + UB-131 (UB-116 is the root cause; UB-128 the observed model-level symptom).

## UB-117: `Matrices.Matrice.merge` does not terminate when the first matrix runs out before a pivot-less row of the second (Medium, latent in KaSa)

- **Severity:** Medium (latent in KaSa) — a hang with unbounded memory growth; not seen to be reached by KaSa's counter analysis.
- **Affects:** none observed in KaSa outputs (latent). Potential hang of KaSa reachability with the default counters domain (`--counters-accuracy mi`) on models with counters, through `Counters_domain.set`.
- **OCaml:** `core/KaSa_rep/abstract_domains/numerical_domains/matrices.ml`, `Matrice.merge` lines 663-701: `avant` lines 677-688, `aux` lines 689-700; `pivot` line 561. Callers: `Mat_inter.Mat_int.merge` (`mat_inter.ml`), `Counters_domain.Functor(...).set` (`counters_domain.ml`).
- **Symptom:** once `k1 > n_ligne m`, `pivot m k1` fails (taken as `Affine_cst`); if row `k2 <= n_ligne m2` of `m2` has no pivot (constant-only or empty), `avant` stays `true` and `aux (k1+1) k2` appends empty rows to `new_m` forever. Random `Mat_int` sequences hit it about once in 60 (oracle job 313761: OCaml killed after 2h+).
- **Rust:** `rust/crates/kappa-numerical/src/matrices.rs` (`MatInner::merge` ~line 378, same loop). Pinned by `rust/crates/kappa-numerical/tests/oracle_numerical.rs` (`numerical_vs_oracle_kasa_numerical`; `merge_loops` ~line 168 predicts the loop and both sides answer "loop"; OCaml side `dev/oracle/oracle_kasa_numerical.ml`, runner `dev/oracle/kasa_numerical_oracle.sh`).
- **Fix:** test exhaustion before `avant`: `if k1 > n1 && k2 > n2 then done else if k1 > n1 then copy row k2 of m2, aux k1 (k2+1) else if k2 > n2 || avant k1 k2 then copy row k1 of m, aux (k1+1) k2 else copy row k2 of m2, aux k1 (k2+1)`. Identical on every terminating input. Rust: same in `MatInner::merge`. Gate impact: none on terminating inputs; in `oracle_numerical.rs` the `merge_loops` inputs stay "loop" on the OCaml side and become a known diff (check the Rust result against an interleave-by-pivot reference instead).
- **Fix size:** S. **Depends on / group:** UB-119 (same numerical domain).

## UB-118: `Octo.affiche_mat` prints on stdout, not on the logger (Cosmetic)

- **Severity:** Cosmetic — the octagon dump goes to the wrong channel (and carries `<HR>`/`<BR>` HTML markers), results unchanged.
- **Affects:** KaSa stdout with `--counters-accuracy oct|octo|octagon` and `--verbosity-level-for-reachability-analysis High` or `Full` (both set `dump_reachability_analysis_diff`), on models with counters; the dump bypasses the logger/output file.
- **OCaml:** `core/KaSa_rep/abstract_domains/numerical_domains/octo.ml`, `affiche` lines 140-153 (`print_string "<HR>"`, `print_string s`, `print_newline ()`, `print_string "<BR>"`), `affiche_mat` line 202. Called via `MI.affiche_mat` in `counters_domain.ml` (`Domain_octagons`).
- **Symptom:** the octagon dump is written with `print_string` to the process stdout, whatever the logger; the other numerical domains (`Matrices.affiche`, `Mat_int.affiche_mat`) print on `Remanent_parameters.get_logger`.
- **Rust:** `rust/crates/kappa-numerical/src/octo.rs` (`affiche_mat` ~line 310, writes to `OutChannel::stdout()`; module doc line 7). Not pinned: `dev/oracle/kasa_reachability_oracle.sh` has `--counters-accuracy octo` but no set combining octagons with High/Full verbosity.
- **Fix:** print through `Loggers.fprintf (Remanent_parameters.get_logger parameters)` with the prefix, one interval per line (optionally with the variable name via `print_trans`), drop `<HR>`/`<BR>` (or emit them only when the logger encoding is HTML). Rust: write to `get_logger(parameters)` in `octo.rs` `affiche_mat`. Gate impact: add a reachability-oracle set `--counters-accuracy octo --verbosity-level-for-reachability-analysis High` before the fix; after the fix it is a known diff (stdout vs logger output).
- **Note:** separate untracked bug found while checking: `--counters-accuracy octagons` (the name in the help) does not select octagons: `core/parameters/remanent_parameters.ml` lines 297-304 match only `"octagon" | "oct" | "octo"` and fall back to `Mi` (Rust: `rust/crates/kappa-params/src/remanent_parameters.rs` ~line 279). The oracle set `--counters-accuracy octagons` therefore tests `Mi`. Should get its own UB id.
- **Fix size:** S. **Depends on / group:** none.

## UB-119: `Mat_int.solve_inf` first phase: negative coefficients also counted as positive, and the row bound read on the wrong matrix (Low)

- **Severity:** Low — the counter bounds remain sound over-approximations, only less precise.
- **Affects:** KaSa reachability output (counter ranges, and dead rules derived from them) with the default counters domain (`--counters-accuracy mi`) on models with counters.
- **OCaml:** `core/KaSa_rep/abstract_domains/numerical_domains/mat_inter.ml`, functor `Mat_inter`, `solve_inf` (line 192), local `aux_174`/`aux2`/`aux3` lines 203-238; defect lines 209-221 (`if i > M.n_ligne m` and `else aux2 (i + 1) (i :: lneg) (i :: lpos)`).
- **Symptom:** a row with a negative coefficient for `j` is consed onto both `lneg` and `lpos`, so the pivot `posref` can be a negative row, and the pivot row can be eliminated against itself (`addligne posm posref (-1) posref` zeroes it). Later rows then "divide" by 0 (`fdiv` yields `den = 0` without raising) and keep their `j` coefficient. Case `false` (`j` unbounded below): always loses the pivot row; case `true`: no row is eliminated when the highest nonzero row is negative. Only the working copy `posm` is affected. The second point (bound on `m` while reading `posm`) has no effect today: `posm` is a fresh copy of `m` at each `while` iteration and gains rows only later.
- **Rust:** `rust/crates/kappa-numerical/src/mat_inter.rs` (`solve_inf_inner` ~line 305; `while i <= m.n_ligne()` ~line 326, double insert ~lines 329-332). Pinned by `rust/crates/kappa-numerical/tests/oracle_numerical.rs` (`numerical_vs_oracle_kasa_numerical`, `solve_inf`/`solve_all` ops) and the reachability oracle on models with counters.
- **Fix:** `else aux2 (i + 1) (i :: lneg) lpos` and bound `if i > M.n_ligne posm`; optionally skip `t = i` in `aux3` as a safety net. Rust: push the negative row only onto `lneg` and loop to `posm.n_ligne()`. Gate impact: known diffs in `oracle_numerical.rs` on `solve_inf`/`solve_all` results with a negative coefficient on an infinite variable, and in `dev/oracle/kasa_reachability_oracle.sh` (`--counters-accuracy mi`, default sets) on models with counters whose bounds tighten; regenerate those goldens.
- **Fix size:** S (code) / M (known-diff bookkeeping across counter models). **Depends on / group:** UB-117 (same numerical domains).

## UB-120: `Site_across_bonds_domain.get_state_of_site_in_pre_post_condition_2` lists the states of the wrong site when the precondition knows nothing (Medium)

- **Severity:** Medium — changed from Low: reachable on valid input from the CLI with `--no-views-domain` (the site-across-bonds domain stays on and the precondition then answers `Any`), where the recorded relations range over the state indices of the bond site instead of the tracked site, i.e. wrong reachability output; if this is shown to drop reachable states (tracked site with more states than the bond site), raise to High. With the views domain on, `Any` is unexpected and logs a warning.
- **Affects:** KaSa reachability output of the site-across-bonds domain (relations printed for (A,x,y,B,z,t) tuples, possibly dead rules) with `--no-views-domain`; with views on, only the warning in the error log in the rare `Any` case.
- **OCaml:** `core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml`, `get_state_of_site_in_pre_post_condition_2` lines 1156-1201; wrong call lines 1197-1198 (`Handler.state_list parameter kappa_handler error agent_type_y site_type_y`). Reached via `get_state_of_site_in_postcondition_2` (lines 1240-1245) and `get_state_of_site_in_postcondition_gen` (lines 1254-1267) from `apply_rule_modified_explicity_gen`.
- **Symptom:** when a rule modifies a site of a tuple, the potential states of the partner site `site_type'_y` (path A.x -> B.z, site t) fall back, if the precondition answers `Any`, to the states of the bond site z instead of t.
- **Rust:** `rust/crates/kappa-reachability/src/site_across_bonds_domain.rs` (`get_state_of_site_in_postcondition_gen` ~line 584; `state_list_of_path(..., agent_type_in, site_in, 1192)` ~line 610 with an "upstream" comment). Covered by `dev/oracle/kasa_reachability_oracle.sh` / `rust/crates/kasa/tests/oracle_reachability.rs`, but no option set has `--no-views-domain` with the site-across-bonds domain on (the existing set disables all domains), so it is effectively unpinned.
- **Fix:** `Handler.state_list parameter kappa_handler error agent_type_y site_type'_y` (both directions are covered since `_gen` swaps x/y for `Snd`). Rust: pass the path's `site` instead of `site_in` to `state_list_of_path`. Gate impact: first add a reachability-oracle set `--no-views-domain` (site-across-bonds on) to pin today's behaviour and measure soundness; after the fix those models are known diffs.
- **Fix size:** S. **Depends on / group:** UB-124(c) (same function's error context).

## UB-121: `Site_across_bonds_domain_static.collect_potential_tuple_pair_rule_rhs` maps each rule to the cumulative tuple set (Low)

- **Severity:** Low — performance only: the wake-up relation is over-approximated, the fixpoint is unchanged.
- **Affects:** KaSa reachability cost (extra rule re-evaluations); visible only in the iteration / working-list traces of high `--verbosity-level-for-reachability-analysis` levels. Results unaffected.
- **OCaml:** `core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml`, `scan_rule` lines 433-470 (was 437-452): the call `collect_potential_tuple_pair_rule_rhs ... rule_id store_potential_tuple_pair` at lines 446-458 passes the global accumulated set; `core/KaSa_rep/reachability_analysis/site_across_bonds_domain_static.ml` `collect_potential_tuple_pair_rule_rhs` lines 241-244, `collect_potential_tuple_pair` lines 206-239. Consumers: `scan_rules` (lines 521-598) builds `store_rule_partition_modified_map_1/_2` and `store_rule_partition_created_bonds_map_1/_2`, which **are read** by `complete_wake_up_relation` (lines 705-739, via `add_rules_tuples_into_wake_up_relation` lines 673-699).
- **Symptom:** rule r is associated with the tuples of all rules scanned up to r, so it is woken up by sites of tuples it does not touch.
- **Rust:** `rust/crates/kappa-reachability/src/site_across_bonds_domain.rs` (`scan_rule` ~line 101, call ~line 120; `scan_rules` ~line 142; `complete_wake_up_relation` ~line 1039); `rust/crates/kappa-reachability/src/site_across_bonds_domain_static.rs` (`collect_potential_tuple_pair_rule_rhs` ~line 175). No dedicated test; the reachability oracle (`rust/crates/kasa/tests/oracle_reachability.rs`) keeps traces in lockstep.
- **Fix:** compute the rule's own tuples (`collect_potential_tuple_pair ... rule_id ... Set.empty`), union them into the global set, and pass the per-rule set to `collect_potential_tuple_pair_rule_rhs`. Do NOT delete the maps (the GitHub issue suggests it as an alternative; that would remove wake-up dependencies). Rust: same in `scan_rule`. Gate impact: results identical; the `--verbosity-level-for-reachability-analysis Full`/`High` sets of `dev/oracle/kasa_reachability_oracle.sh` may show known diffs in iteration/working-list traces.
- **Fix size:** S. **Depends on / group:** UB-122, UB-124(b) (same partition maps).

## UB-122: `Site_across_bonds_domain.scan_rules` computes `store_rule_partition_created_bonds_map_2` with the `_1` function (Cosmetic)

- **Severity:** Cosmetic — both functions end in `collect_rule_partition_aux`, which unions every partition class of a rule regardless of its key, so `_1` and `_2` produce the same map.
- **Affects:** none observable.
- **OCaml:** `core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml`, `scan_rules` lines 590-598, wrong call at line 595; `site_across_bonds_domain_static.ml` `collect_rule_partition_created_bonds_map_1` (lines 374-392), `_2` (lines 394-412), `collect_rule_partition_aux` (lines 343-372). The maps feed `complete_wake_up_relation` (lines 705-739).
- **Symptom:** copy-paste: the `_2` map is built with the `_1` collector (partition on the x side instead of y); same content after the union.
- **Rust:** `rust/crates/kappa-reachability/src/site_across_bonds_domain.rs` (`scan_rules` ~lines 200-202, "upstream computes map_2 with collect_rule_partition_created_bonds_map_1"); `collect_rule_partition_created_bonds_map_2` exists in `site_across_bonds_domain_static.rs` (~line 328). Not pinned (unobservable).
- **Fix:** call `collect_rule_partition_created_bonds_map_2` at line 595 (Rust: same call in `scan_rules`). Gate impact: no observable diff (reachability oracle stays 0 DIFF). Keep the maps: they are read by the wake-up relation.
- **Fix size:** S. **Depends on / group:** UB-121, UB-124(b).

## UB-123: `Agent_trace.distrib_list` debugging output on stdout (Low)

- **Severity:** Low — stray debugging lines on stdout for some (hidden) option combinations; results unchanged.
- **Affects:** KaSa stdout with local traces and singular states: `--compute-local-traces --add-singular-macrostates`, `--compute-separating-transitions --add-singular-macrostates`, or `--compute-separating-transitions --add-singular-microstates` (the `--add-singular-*` options are hidden). `--compute-separating-transitions` alone prints nothing.
- **OCaml:** `core/KaSa_rep/reachability_analysis/agent_trace.ml`: the real `distrib_list` lines 610-623, the debugging redefinition lines 625-641 (`Printf.fprintf stdout "DISTRIB\n"` line 636, then the five site lists `%i;` per site and an empty line). Used once in `add_singular` (line 706, call at line 790, under `get_add_singular_macrostates || get_compute_separating_transitions` lines 757-758); `add_singular` runs from `agent_trace` only if `--add-singular-macrostates` or `--add-singular-microstates` (lines 1436-1437).
- **Rust:** `rust/crates/kappa-reachability/src/agent_trace.rs` (`distrib_list` ~line 601, `DISTRIB` ~line 635 via the shared `OutChannel::stdout()`; `add_singular` ~line 687). Covered by the reachability oracle only if a set enables `--add-singular-*` (the current sets `--compute-separating-transitions` / `--compute-local-traces` do not), so effectively unpinned.
- **Fix:** delete lines 625-641 (or route the dump to `Remanent_parameters.get_logger` under `get_trace`, passing `parameters` from `add_singular`). Rust: drop the printing in `distrib_list`. Gate impact: stdout of runs with the option combinations above is a known diff (or strip `DISTRIB` blocks from the OCaml side); add such a set to the reachability oracle first.
- **Fix size:** S. **Depends on / group:** UB-124(a) (same file).

## UB-124: minor slips in `Agent_trace` and the site-across-bonds domain (Cosmetic)

- **Severity:** Cosmetic — (a) and (b) have no effect; (c) only changes the text of an error-context message.
- **Affects:** (a), (b) none; (c) KaSa error log text, only when an error is logged while computing the partner site's state on the `Snd` side.
- **OCaml:**
  - (a) `core/KaSa_rep/reachability_analysis/agent_trace.ml`, `agent_trace`, lines 1534-1539 (`let error, pre, low, on_stack, scc, bridges = Graphs.add_bridges ...`), while `core/KaSa_rep/more_datastructures/graphs.ml` `add_bridges` (line 296) returns `error, low, pre, on_stack, scc, bridges` (line 324). Runs with `--compute-local-traces` / `--compute-separating-transitions`.
  - (b) `core/KaSa_rep/reachability_analysis/site_across_bonds_domain_static.ml`, `collect_rule_partition_aux` (lines 343-372), `Exception.check_point ... error error` at line 354 (no-op; `error'` is never checked).
  - (c) `core/KaSa_rep/reachability_analysis/site_across_bonds_domain.ml`, `apply_rule_modified_explicity_gen`, lines 1343-1350: the context names `site_type'_x` for both `Fst` and `Snd` (line 1348).
- **Symptom:** (a) the two scratch arrays are swapped for the next call, harmless since `compute_scc` frees them; (b) no-op check; (c) misleading message.
- **Rust:** (a) `rust/crates/kappa-reachability/src/agent_trace.rs` (~line 1189, `let (error, pre2, low2, ...) = ok(graphs::add_bridges(...))`; `graphs::add_bridges` in `rust/crates/kappa-toolset/src/graphs.rs` ~line 394); (b) `rust/crates/kappa-reachability/src/site_across_bonds_domain_static.rs` (`collect_rule_partition_aux` ~line 278, `check_point(..., error.clone(), error, pos(354) ...)` ~line 294); (c) `rust/crates/kappa-reachability/src/site_across_bonds_domain.rs` (`apply_rule_modified_explicity_gen` ~line 638, `context(rule_id, agent_id_mod, site_type_x2)` ~line 718). No dedicated test.
- **Fix:** (a) bind `let error, low, pre, on_stack, scc, bridges = ...`; (b) `check_point ... error error'` and thread `error` into `Set.union`; (c) `| Snd -> site_type'_y` (check the convention against `Fst`). Rust: same three. Gate impact: none for (a)/(b); (c) only error-log text in the reachability oracle in the rare `Snd` error case (none expected).
- **Fix size:** S. **Depends on / group:** UB-123 (a, same file); UB-121/UB-122 (b, same partition maps, which must be kept); UB-120 (c, same code path).

## UB-125: `Export.compute_high_res_internal_influence_map` drops the errors of the reachability analysis it triggers (Low)

- **Severity:** Low — only the final error log loses entries; maps and results unchanged.
- **Affects:** KaSa final error report (stderr `Exception.print`, JSON/agent `errors`) with `--influence-map-accuracy-level High|Full` (KaSa outputs the influence map before the reachability output, so the High map triggers the analysis) and `--backdoor-dump-nbr-influences` at High; KaSaAgent/KappaSwitchman High influence-map requests made before any reachability request.
- **OCaml:** `core/KaSa_rep/export/export.ml`, `compute_high_res_internal_influence_map` lines 968-1025: stale read `let error = Remanent_state.get_errors state` at line 975, `get_reachability_analysis state` at line 976, write-back `Remanent_state.set_errors error state` at line 990.
- **Symptom:** every error/warning recorded by the reachability analysis run from inside this function is overwritten by the earlier log.
- **Rust:** `rust/crates/kasa/src/export.rs` (`compute_high_res_internal_influence_map` ~line 535; `let error = state.errors.clone();` ~line 543 before `get_reachability_analysis(state)?` ~line 544). Pinned by `dev/oracle/kasa_cli_compare.sh` (cases `c8-im-high`, `c8-im-full`, `c8-bd-inf-high` in `dev/oracle/kasa_cli_cases.txt`), the `--influence-map-accuracy-level High` set of `dev/oracle/kasa_reachability_oracle.sh`, and `dev/fuzz/kafuzz.py kasa`.
- **Fix:** move `let error = Remanent_state.get_errors state` after `get_reachability_analysis state`. Rust: swap the two statements. Gate impact: known diffs in the error output of the cases above only on models whose reachability analysis logs errors/warnings; none on clean models.
- **Fix size:** S. **Depends on / group:** error-log-drop family UB-106, UB-110, UB-115 (and UB-133, UB-134).

## UB-126: `Agents_domain.print` discards the mvbdu handler updated by `print_dead_agent` (Low, latent)

- **Severity:** Low (latent) — printed results unchanged; it is one of the stale-handler sources of UB-116 (later mvbdu work resumes from the pre-print handler while the memo tables keep the print's entries).
- **Affects:** none observable in results; mvbdu ids/memo state after the agents-domain print, i.e. later `--debugging-mode` / mvbdu-id traces of the reachability output, and potentially later mvbdu computations through UB-116.
- **OCaml:** `core/KaSa_rep/reachability_analysis/agents_domain.ml`: `print_dead_agent` lines 703-810 (first fold lines 708-725 drops the `dynamic` of `is_true_mvbdu`; second fold threads it and drops it with `fst @@`); `print` lines 812-815 returns the input `dynamic`. Runs when the reachability result is dumped (default reachability output).
- **Rust:** `rust/crates/kappa-reachability/src/agents_domain.rs` (`print` ~line 553 saves the handler, ~line 564 restores it; `print_dead_agent` ~line 284, first fold on a cloned handler). Pinned only indirectly by the reachability oracle (`rust/crates/kasa/tests/oracle_reachability.rs`, `--debugging-mode` set) and kafuzz def/dbg option sets.
- **Fix:** make `print_dead_agent` return `error, dynamic`, threading `dynamic` through both folds (no `fst`), and `print` return it. Rust: drop the save/restore in `print`; write back the handler of the first fold. Gate impact: known diffs only in traces that print mvbdu ids after the agents-domain print (`--debugging-mode` set of `dev/oracle/kasa_reachability_oracle.sh`, kafuzz dbg sets) on models with non-creatable agents; printed results unchanged.
- **Fix size:** S. **Depends on / group:** stale-handler group UB-116 + UB-126 + UB-128 + UB-131.

## UB-127: `Export.translate_scc_decomposition` adds an empty component and reverses the component order (Low, latent for KaSa)

- **Severity:** Low (latent for the KaSa CLI) — wrong shape (extra empty component, reversed order) only in API replies.
- **Affects:** KaSaAgent and KappaSwitchman `POLYMERS` replies (`core/KaSa_rep/export/kasa_mpi.ml`, `core/agents/kappaswitchman_mpi.ml` line 274) and `Export_to_json.get_scc_decomposition` / the `scc` part of `Remanent_state.to_json`. Not the KaSa binary: `Export_to_KaSa.get_scc_decomposition` is bound to `get_internal_scc_decomposition` (`export_to_KaSa.ml` line 146), so `--backdoor-dump-nbr-scc` / `--backdoor-dump-average-scc` are unaffected.
- **OCaml:** `core/KaSa_rep/export/export.ml`, `translate_scc_decomposition` lines 1442-1477, seed `(error, [ [] ]) internal_scc` at line 1474; used by `compute_scc_map` (line 1501) and the public `get_scc_decomposition`.
- **Symptom:** the outer fold starts from `[ [] ]` and conses, so the result has one extra empty component (last) and components (and pairs inside them) in reverse order; clients counting components get one too many.
- **Rust:** ported (the old entry's "not ported" is stale): `rust/crates/kasa/src/export_api.rs` (`translate_scc_decomposition` ~line 493, same `[[]]` seed and front inserts), used by `get_scc_decomposition` and `rust/crates/kasa/src/kasa_mpi.rs`. Pinned by `dev/oracle/kasa_agent_compare.sh` with `dev/oracle/agent/kasa_agent_diff.py` (`POLYMERS` requests).
- **Fix:** fold from `(error, [])`, `List.rev` each component and the outer list (or `List.map` with an error ref). Rust: start from an empty `Vec` and `push` at both levels. Gate impact: known diffs in `POLYMERS` replies of `kasa_agent_compare.sh` (and the switchman agent comparison if it sends `POLYMERS`); no KaSa CLI output changes.
- **Fix size:** S. **Depends on / group:** UB-138 (`Remanent_state.to_json` with an SCC decomposition).

## UB-128: KaSa's backdoors drop the state of the SCC / constraints / influence-map calls while the mvbdu memo tables keep what those calls added (Medium)

- **Severity:** Medium — changed from Low: wrong numbers on valid inputs have been observed (kafuzz case 9401291: `--backdoor-dump-nbr-scc` prints 2, then `--backdoor-dump-average-scc` prints N/A), which is the doc's Medium ("wrong numbers on some inputs"); limited to the backdoor dump options.
- **Affects:** KaSa backdoor outputs (backdoor file / stdout): `--backdoor-dump-nbr-constraints`, `--backdoor-dump-nbr-nr-constraints`, `--backdoor-dump-nbr-influences`, `--backdoor-dump-nbr-scc`, `--backdoor-dump-average-scc` when several are combined, mainly with `--polymer-detection-accuracy-level` above Low; also the `--debugging-mode` trace (SCC computed twice, edge lists differ, kafuzz case 9402256).
- **OCaml:** `core/KaSa_rep/main/KaSa.ml`, backdoor section of `main`: `let _, constraints = Export_to_KaSa.get_constraints_list state` at lines 341 and 353, `let _, (_, influence_plus, influence_minus) = Export_to_KaSa.get_influence_map ...` at line 370, `let _, scc = Export_to_KaSa.get_scc_decomposition ...` at lines 417 and 447; memo tables `core/KaSa_rep/abstract_domains/mvbdu/boolean_mvbdu.ml` lines 77-89.
- **Symptom:** each call's new state (including the reachability result whose mvbdu handler it updated) is thrown away; the persistent dictionaries revert but the imperative memo tables keep the new entries, so the next call recomputes with old dictionaries and newer memo tables: ids collide and memo lookups return results for other mvbdus. The second SCC filtering can keep/drop different contact-map edges than the first.
- **Rust:** `rust/crates/kasa/src/export.rs` (`with_dropped_state` ~line 843: puts back the analyzer's global dynamic information; the handler clone shares the memo tables, so it matches OCaml), used by the backdoor section of `rust/crates/kasa/src/lib.rs` (~lines 224-251). Pinned by `dev/oracle/kasa_cli_compare.sh` (backdoor cases `c8-backdoor`, `c8-bd-inf-high`, `bd-inf*` in `dev/oracle/kasa_cli_cases.txt`), the backdoor set of `dev/oracle/kasa_reachability_oracle.sh`, and `dev/fuzz/kafuzz.py kasa` (cases 9401291, 9402256).
- **Fix:** thread the state: turn each `let () = if flag then (let _, x = f state in ...)` into `let state = if flag then (let state, x = f state in ...; state) else state in`, keeping the output order (the second SCC dump then reuses the cached decomposition). Decide separately whether to print `Export_to_KaSa.get_errors state` again after the section. Rust: replace each `with_dropped_state(&state, f)` with `let (state, x) = f(state)?;` and delete `with_dropped_state`. Gate impact: known diffs in backdoor values after the first call on models where the collision changed the result (kafuzz 9401291-type cases, backdoor set of the reachability oracle with polymer accuracy above Low) and in `--debugging-mode` traces (one SCC computation instead of two).
- **Fix size:** S (KaSa.ml / lib.rs only). **Depends on / group:** stale-handler group UB-116 + UB-126 + UB-128 + UB-131 (root cause UB-116).

## UB-129: `Side_effects_domain.apply_one_side_effect` tests "already seen" by physical equality, which only holds when the target is the root of the set (Low)

- **Severity:** Low — no effect on the reachability results; only the order/number of mvbdu computations (mvbdu ids in `--debugging-mode` traces) and the cost change.
- **Affects:** KaSa reachability analysis, `--debugging-mode` trace only (mvbdu ids); results unchanged.
- **OCaml:** `core/KaSa_rep/reachability_analysis/side_effects_domain.ml` lines 158-194 (`apply_one_side_effect`; the `==` test at lines 175-180), with `core/dataStructures/setMap.ml` lines 505-528 (`add_while_testing_freshness`) and `core/KaSa_rep/more_datastructures/map_wrapper.ml` line 410 (`add_when_not_in` drops the freshness flag). Caller: `Composite_domain.apply_side_effect` (`composite_domain.ml` line 515), which folds over `seen` (source `None`) and over `not_seen_yet` (`Some source`).
- **Symptom:** the function adds the target to `seen` with `add_when_not_in` and treats the side effect as already seen only if the result is physically equal (`==`) to the old set. `add_while_testing_freshness` returns the same set only when the element is at the root; otherwise it rebuilds the path with `balance_with_logs` (unlike `Set.add`, which keeps "add x s == s iff mem x s"). So for a target already in `seen` but not at the root, the source is still removed from `not_seen_yet`, although the intended behaviour would keep it. Later applications of the rule then skip those side effects through `not_seen_yet` (they are still applied through `seen`). That changes when the views domain computes some mvbdus (hence the mvbdu ids in `--debugging-mode` traces) but not the results. Seen on kafuzz case 9402886.
- **Rust:** `rust/crates/kappa-reachability/src/side_effects_domain.rs` (`apply_one_side_effect`, ~line 103; the test `seen.ptr_eq(&side_effects_r_id.seen)` at ~line 125, marked UB-129). The ported sets rebuild the same paths, so the result is the same as in OCaml. No dedicated unit test; pinned by the debug-trace comparisons of `dev/fuzz/kafuzz.py kasa` (case 9402886) and `dev/oracle/kasa_reachability_oracle.sh` / `kasa_compare.py` with `--debugging-mode`.
- **Fix:** test membership explicitly: `if Set.mem target seen0 then (error, dynamic, (precondition, [])) else (let error, seen = Set.add parameter error target seen0 in ... remove source from not_seen_yet; store {seen; not_seen_yet})`. (Alternative: make `add_while_testing_freshness` return `set` unchanged when the recursive call returned a physically equal subtree, as `add` does — that fixes every `==`-based caller of `add_when_not_in` (~30 in `core/KaSa_rep`) but shifts traces everywhere; audit first.) If maintainers prefer "drop the source as soon as its target is seen", drop the `==` test and always remove the source instead; either way, write the intent down. Rust: in `apply_one_side_effect`, test `mem(target, &side_effects_r_id.seen)` before adding. Gate impact: reachability results unchanged; the `--debugging-mode` trace comparisons (kafuzz `kasa` dbg option set incl. case 9402886, `kasa_reachability_oracle.sh` debug runs) show known diffs in mvbdu ids/order; regenerate trace goldens.
- **Fix size:** S. **Depends on / group:** none (same "trace-only mvbdu id" family as UB-126/UB-131).

## UB-130: `Parallel_bonds.apply_gen` reads both pre-states of the other site from the same tuple in the `Snd` case (Low)

- **Severity:** Low — can give a wrong (less precise or wrong-valued) parallel/non-parallel property for a pair of bonds, but only when the binding-state index of `A.y` for partner `B.t` differs from that of `B.t` for `A.y` (or the second agent's pre-state matters); impact on real models not measured. Kept Low; would be Medium if a model with a wrong "Properties of pairs of bonds" output is found.
- **Affects:** KaSa reachability analysis with the double-bonds domain (on by default): the "* Properties of pairs of bonds" output, the exported constraints (JSON / KaSaAgent), and indirectly the fixpoint order and mvbdu traces.
- **OCaml:** `core/KaSa_rep/reachability_analysis/parallel_bonds.ml`, `apply_gen` (starts at line 823); the `pre_state_other` match at lines 989-998, `Snd` branch at 995-998 (`let _, _, _, _, pre_state1, _ = x' in let _, _, _, _, pre_state1', _ = x' in`, the wrong read at line 997). Called from `apply_rule` at lines 1221-1230.
- **Symptom:** when a rule creates the second bond of a potential pair of parallel bonds (`pos = Snd`), the states of the other sites are read as `pre_state1` of `x'` and `pre_state1'` of `x'` again (the `Fst` case correctly reads `x'` and `y'`). The check `pre_state_other = state_unspecified && pre_state_other' = state_unspecified'` therefore compares the first agent's state with both expected states: if the two indices differ it is never true (every potential tuple adds `Undefined`, the rule's `Any`/`Val true` contribution is never recorded); if they coincide, the second agent's pre-state is ignored.
- **Repro (derived, not run):** `%agent: A(x y)`, `%agent: B(z t)`, `%agent: C(u)`; rules `A(y[.]),C(u[.]) -> A(y[1]),C(u[1])` (gives `A.y` a first partner type), `A(x[.]),B(z[.]) -> A(x[1]),B(z[1])`, `A(x[1],y[.]),B(z[1],t[.]) -> A(x[1],y[2]),B(z[1],t[2])`, `A(y[.]),B(t[.]) -> A(y[1]),B(t[1])`; compare "Properties of pairs of bonds" with a build reading `y'` (swap `x`/`y` in `%agent: A` if the bond order makes it `Fst`).
- **Rust:** `rust/crates/kappa-reachability/src/parallel_bonds.rs` (`apply_gen`, ~line 280; the `Snd` arm `pbs::Pos::Snd => (x2.4, x2.4)` at ~line 384, marked UB-130). No dedicated unit test; pinned by `dev/oracle/kasa_reachability_oracle.sh`, `dev/oracle/kasa_compare.py` and `dev/fuzz/kafuzz.py kasa`.
- **Fix:** OCaml: in the `Snd` branch read `let _, _, _, _, pre_state1', _ = y' in` (mirrors `Fst`; `state_unspecified`/`state_unspecified'` are already swapped for `Snd` at lines 888-897). Rust: `pbs::Pos::Snd => (x2.4, y2.4)`. Add a regression model (above) with hand-checked "Properties of pairs of bonds". Gate impact: KaSa reachability comparisons (`kasa_reachability_oracle.sh`, `kasa_compare.py`, kafuzz `kasa`) show known diffs on models with such pairs (parallel-bond properties, possibly fixpoint order and mvbdu ids in traces); count unknown until the patched Rust is run over the corpus.
- **Fix size:** S. **Depends on / group:** Parallel_bonds group UB-130/UB-131/UB-132 (same `apply_gen`/`apply_rule`).

## UB-131: `Parallel_bonds.apply_rule` drops the mvbdu-handler updates of `apply_gen` (Low, latent)

- **Severity:** Low (latent) — results not affected as far as we know; handler state (ids, sharing) and cost only. But it is one of the "resume from an older handler" sites that, with the imperative memo tables, can trigger UB-116 (Medium).
- **Affects:** KaSa reachability analysis (double-bonds domain on, default): mvbdu ids / memo hits in `--debugging-mode` traces; cost.
- **OCaml:** `core/KaSa_rep/reachability_analysis/parallel_bonds.ml`, `apply_rule` (line 1178): stale read at line 1185 (`let bdu_handler = get_mvbdu_handler dynamic in`); `apply_gen Fst`/`apply_gen Snd` at lines 1221-1230 update the handler in `dynamic` through `can_only_be_parallel_bond` (lines 809-819: `add_first_variable_to_mvbdu`, `mvbdu_is_false_for_guards`, `set_mvbdu_handler`); the old handler is threaded through the `add_value_and_event` folds (lines 1326-1347 and 1387-1397) and written back at line 1399 (`set_mvbdu_handler bdu_handler dynamic`).
- **Symptom:** the hash-consing dictionary entries and memo results created by `apply_gen` are lost (the dictionaries are persistent and revert), so the same mvbdus are rebuilt later with fresh ids; meanwhile the imperative memo tables keep what `apply_gen` added, which is the inconsistent-handler hazard of UB-116.
- **Rust:** `rust/crates/kappa-reachability/src/parallel_bonds.rs`, `impl Domain for ParallelBondsDomain::apply_rule` (~line 732): the handler is cloned at ~line 747 (`// stale read: written back after apply_gen (UB-131)`), `apply_gen` is called after it, and the clone is written back at ~line 909. No dedicated unit test; pinned by the debug-trace and result comparisons of `kasa_reachability_oracle.sh`, `kasa_compare.py`, kafuzz `kasa` (def/dbg option sets).
- **Fix:** OCaml: delete the read at line 1185 and re-read `let bdu_handler = get_mvbdu_handler dynamic in` after the two `apply_gen` calls, right before the first `add_value_and_event` fold (nothing between 1185 and 1326 uses `bdu_handler`; `restriction_mvbdu`/`precondition_mvbdu` do not depend on it). Rust: take `ah::get_mvbdu_handler(dynamic).clone()` after the `apply_gen` calls instead of at ~line 747. Add a test that after `apply_rule` the handler holds the mvbdus built by `apply_gen` (a second identical query allocates no new id). Gate impact: no result diff expected; `--debugging-mode` trace comparisons (mvbdu ids) show known diffs; regenerate trace goldens.
- **Fix size:** S. **Depends on / group:** Parallel_bonds UB-130/UB-131/UB-132; stale mvbdu handler group UB-116 (DV-3)/UB-126/UB-128/UB-131 — fixing this removes one trigger of UB-116.

## UB-132: `Parallel_bonds.can_we_prove_this_is_not_the_first_application` returns the opposite of its name (Cosmetic, behaviour correct)

- **Severity:** Cosmetic — the boolean is right; only the name and comments are wrong.
- **Affects:** none observable.
- **OCaml:** `core/KaSa_rep/reachability_analysis/parallel_bonds.ml` lines 1167-1176 (comment at 1167, definition 1169-1176), used at lines 1274-1283 in `apply_rule` (`store_parallel_map`, call at 1275, inverted comments 1276-1281). Identical helper in `core/KaSa_rep/reachability_analysis/counters_domain.ml` lines 588-596, bound at line 625-626 to `first_application` (binding name right, function name wrong). Correctly named sibling: `views_domain.ml` line 2815 (`can_we_prove_this_is_the_first_application`).
- **Symptom:** the function returns `true` iff `is_the_rule_applied_for_the_first_time precondition = Sure_value true`, i.e. when the rule is surely applied for the FIRST time (the comments at its use in `apply_rule` are inverted the same way). The resulting behaviour is the sensible one: the non-parallel double bonds created by the rule's right-hand side are recorded on the first application only (`Maybe` records nothing; the rules domain always gives a `Sure_value`, `rules_domain.ml` lines 202-228). Do NOT "fix" the boolean: `if not (...)` would record the rhs double bonds on every application except the first, and never for rules applied once, changing the reachability results.
- **Rust:** `rust/crates/kappa-reachability/src/parallel_bonds.rs` (`can_we_prove_this_is_not_the_first_application`, ~line 474, doc comment says "sic ... UB-132"; used at ~line 792). `counters_domain.rs` already inlines it as `first_application`. No test needed.
- **Fix:** rename to `is_surely_the_first_application` (body `Sure_value b -> b | Maybe -> false`), fix the comment at line 1167 and the two branch comments ("first application: record the double bonds created by the rhs" / "not the first application (or unknown): nothing new to record"); same rename in `counters_domain.ml` (lines 588-596, 626). Optionally move the helper to `Communication` and use it in all three domains. Rust: same rename at ~line 474/792. Gate impact: none — every differential test must stay identical (that is the check); no deviation entry.
- **Fix size:** S. **Depends on / group:** Parallel_bonds UB-130/UB-131/UB-132.

## UB-133: `Views_domain.smash_map` checks its errors against a stale error log (Low, latent)

- **Severity:** Low (latent) — only the error report is affected, and only when an error is logged while smashing; nothing is logged on valid models.
- **Affects:** none observable on valid models; otherwise KaSa's error report (reachability analysis: `stabilize`, non-relational properties output, `--compute-local-traces` / `--compute-separating-transitions`).
- **OCaml:** `core/KaSa_rep/reachability_analysis/views_domain.ml` lines 2955-2992 (`smash_map`): the stale binding `error'` from `Views_bdu.mvbdu_true` at lines 2959-2961 (its first `check_point`, 2962-2963, is correct), the faulty `check_point ... error error'` at lines 2981-2983. Callers: `stabilise_bdu_update_map_gen_decomposition` (line 3033), the local-trace code (line 3438), `stabilize` (line 3795). `check_point` is `core/error_handlers/exception.ml` line 183.
- **Symptom:** `check_point warn p error error'` returns `error` when `error == error'`, otherwise `warn p error' ...`. Here `error'` is bound once before the fold, so once anything has been logged (by `decomposition`, `get_list_of_sites_correspondence_map`, `rename_bdu_to_original_names`, or earlier iterations), each later check REPLACES the current log by the stale one plus an `Exit` warning (located at line 2982): the real errors are dropped and replaced by one meaningless warning per mvbdu.
- **Rust:** `rust/crates/kappa-reachability/src/views_domain.rs` (`smash_map`, ~line 2053; `check_point(parameters, error, error_p.clone(), pos(2983), ...)` at ~line 2076, marked UB-133). No dedicated test; covered by `dev/oracle/kasa_reachability_oracle.sh` (compares error logs).
- **Fix:** in each iteration, bind the log before the checked call: `let error_before = error in let error', handler, renamed_mvbdu = rename_bdu_to_original_names parameters error handler bdu map2 nsites in let error = Exception.check_point Exception.warn parameters error_before error' __POS__ Exit in ...` (or delete this `check_point` and keep `error'`, if the extra `Exit` warning is unwanted). Rust: same in `smash_map` (pass the log taken just before `rename_bdu_to_original_names`). Add a unit test where a site correspondence is missing: the logged error survives and `Exit` is not repeated. Gate impact: none on the oracle corpus (nothing logged); any input that logs during smashing shows a known diff in the error report.
- **Fix size:** S. **Depends on / group:** views-domain dropped-errors group UB-133/UB-134 (and UB-115, covering classes).

## UB-134: the views-domain precondition refinements drop the errors logged before a recursive navigation (Low, latent)

- **Severity:** Low (latent) — only the error report, and only when something is logged on these paths (never on valid models).
- **Affects:** none observable on valid models; otherwise KaSa's error report (reachability analysis: rule enabling and pattern reachability in the views domain).
- **OCaml:** `core/KaSa_rep/reachability_analysis/views_domain.ml`: `compute_precondition_enable` (starts line 1828; closure `let rec aux dynamic path` from line 1863), `maybe_reachable_aux` (starts line 2323; closure `aux` from line 2536); the `Located` recursions that use the closure's log: `precondition_inside_pattern` (line 1568; `Located` at 1593-1603, `aux dynamic next_path` at 1602), called from `compute_pattern_navigation` (line 1660) whose `check_point` is at lines 1803-1805; `precondition_step_pattern` (line 1990; `Located` at 2119-2128, call at 2127).
- **Symptom:** the recursive `aux dynamic path` closes over the error log of the refinement (`error` after `scan_bot_warn`), not over the error of the navigation. When the navigation reaches a `Located` agent, the result of `aux dynamic next_path` replaces the error log: the errors logged by `compute_pattern_navigation` (agent lookup, line ~1664) / `Communication.follow_path_inside_cc` before the recursive call are lost, and for rules the `check_point` at lines 1803-1805 then adds an `Exit` warning.
- **Rust:** `rust/crates/kappa-reachability/src/views_domain.rs` (`enable_aux`, ~line 1355, doc comment mentions UB-134; `reach_aux`, ~line 1564): the recursive closure reuses the captured `error`. No dedicated test; covered by `dev/oracle/kasa_reachability_oracle.sh`.
- **Fix:** make the log an explicit argument: `let rec aux error dynamic path = ... compute_pattern_navigation parameters error kappa_handler aux ...` and `aux error dynamic current_path` at the entry; in both `Located` branches call `aux error dynamic next_path`; update the type of the `aux` parameter of `compute_pattern_navigation`, `precondition_inside_pattern` and `precondition_step_pattern`. The `check_point`s keep their meaning (before/after the call). Rust: give the recursive closure an `Errors` argument in `enable_aux`/`reach_aux` and pass the current log from `pattern_navigation` and the `Located` branches. Add a unit test where the inside-pattern navigation logs an error that must survive. Gate impact: none on the corpus (nothing logged); inputs that log on these paths show a known diff in the error report.
- **Fix size:** M (signature change threaded through 5 functions in one file). **Depends on / group:** views-domain dropped-errors group UB-133/UB-134 (and UB-115).

## UB-135: `Affine_combinations.minus` adds the terms of its second operand that the first one lacks (Medium)

- **Severity:** Medium (changed from Low) — a wrongly accepted symmetry is reported by `KaSa --compute-symmetries` and is used by KaDE `--with-symmetries` to lump species that are not equivalent, giving wrong reduced ODEs (wrong numbers) on valid models; triggers are rare (a rate `e1 - e2` where `e2` has an atom `e1` lacks, compared with a rate where that atom has the opposite sign).
- **Affects:** KaSa `--compute-symmetries` (symmetric sites reported), KaDE `--with-symmetries` (reduced ODEs), the symmetries `--debugging-mode` trace ("rate i:" lines).
- **OCaml:** `core/symmetries/affine_combinations.ml` lines 59-75 (`apply_2`; the faulty "key only in `aff2`" callback at line 72), line 78 (`minus`), used by `linearise` (line 107; `MINUS` case at line 112). `linearise` is called by `Symmetries.cannonic_form_from_syntactic_rule` (`core/symmetries/symmetries.ml` line 414); `LKappa_group_action.check_orbit` compares rates with `Affine_combinations.necessarily_equal` (`lKappa_group_action.ml` line 583).
- **Symptom:** `apply_2 op aff1 aff2` folds from `aff1.linear` (keys only in `aff1` keep `a`, right since `a op 0 = a`); a key present only in `aff2` is added with `aff2`'s coefficient as is (`fun _ err k a map -> err, add k a map`), `op` is not applied. For `sum` that is right; for `minus` the term gets the wrong sign: `linearise ('k' - |A()|)` is `k + |A()|`. Two rates `x - y` and `x + y` are taken as equal.
- **Repro (constructed, not run):** `%agent: A(x{u p}, y{u p})`, `%var: 'k' 10`, `A(x{u}) -> A(x{p}) @ 'k' - |A()|`, `A(y{u}) -> A(y{p}) @ 'k' + |A()|`, `%init: 1 A()`: `x`/`y` should not be symmetric; with the bug both rates linearise to `{'k':1, |A()|:1}`.
- **Rust:** `rust/crates/kappa-symmetries/src/affine_combinations.rs` (`apply_2`, ~line 232; the `(None, Some(a)) => linear.insert(k.clone(), *a)` arm at ~line 254; `minus` ~line 269). Pinned by `rust/crates/kappa-symmetries/tests/oracle_symmetries.rs` (`symmetries_vs_oracle_kasa_symmetries`, run by `dev/oracle/kasa_symmetries_oracle.sh` against `dev/oracle/oracle_kasa_symmetries.ml`; compares the "rate i:" linearisations and the detected symmetries).
- **Fix:** OCaml: replace the third callback with `(fun _ err k a map -> let rep = op Fractions.zero a in (err, if Fractions.is_zero rep then map else AnonamisedExprMap.add k rep map))` (no change for `sum`; `-a` for `minus`). Rust: in the `(None, Some(a))` arm insert `op(zero, a)` unless zero. Unit test `minus(atom k, atom a) = {k:1, a:-1}` plus the model above (expects no x/y symmetry). Gate impact: `kasa_symmetries_oracle.sh` / `oracle_symmetries.rs` show known diffs on models whose rates contain such a subtraction (rate lines, possibly detected symmetries); KaSa `--compute-symmetries` and KaDE `--with-symmetries` comparisons on those models.
- **Fix size:** S. **Depends on / group:** symmetry detection group UB-135/UB-136 (`check_orbit`).

## UB-136: the symmetry orbits are checked again from each of their rules (Low, efficiency and trace)

- **Severity:** Low — the detected symmetries are the same; only the work and the trace grow.
- **Affects:** KaSa `--compute-symmetries` and KaDE `--with-symmetries` with the trace on (KaSa `--debugging-mode` = `Config.trace`; KaDE passes its trace to the KaSa parameters, `KaDE.ml` line ~215): the "Check an orbit ... / rule: ... / Existing rule / Unknown rule" blocks are repeated; run time on large models. Non-trace outputs unchanged.
- **OCaml:** `core/symmetries/lKappa_group_action.ml`, `check_orbit` (lines 489-617); the reset loop at lines 606-612 (`counter.(i) <- 0; to_be_checked.(i) <- true`). Interface: `core/symmetries/lKappa_group_action.mli` lines 16-23 (repeated for the other two permutations): "`to_be_checked` ... false means that there is no rule corresponding to this hash, or that this rule is already in an orbit". Callers in `core/symmetries/symmetries.ml`: `check_invariance_gen` (lines 473-495; skips ids whose `to_be_checked` is false) via `check_invariance_internal_states`/`_binding_states`/`_both` (497-516), driven by `refine_partitioned_contact_map_in_lkappa_representation` (line 280, through `refine_class`, lines 258-278). The arrays are created once per detection by `build_array_for_symmetries` (lines 336-345) and filled by `initial_value_of_arrays` (lines 565-576); `detect_symmetries` (line 578) builds one set for the rules and one for rules x initial states (`to_be_checked_init`), and reuses each across ALL candidate `(agent_type, site1, site2)` pairs and all three permutation kinds.
- **Symptom:** after visiting the orbit of a rule, `check_orbit` resets the counters of the rules met and sets `to_be_checked.(i) <- true`, so `check_invariance_gen` never skips a rule: the orbit is visited again from each of its rules, and from each copy of a rule (`cannonic_form_from_syntactic_rules`, lines 423-470, pairs every rule with every initial species, so `hash_and_rule_list` holds each hash several times). The "Check an orbit" trace repeats the orbit and the work grows accordingly. (The .md previously gave lines 760-766: wrong.)
- **Why the results are unchanged (so the fix only changes trace/work):** `for_all_over_orbit` (line 213) enumerates all 2^n subsets of swaps at the n positions of `agent_type` in the rule, so the visited set of hashes is the whole orbit whatever member it starts from, and `counter.(i)` (the stabiliser count used in `weight`) is the same from any member (an isomorphism between rules transports subsets of positions bijectively); `necessarily_equal` is an equivalence. So `good_rates` is the same from every member.
- **Why the tracker's one-line fix is NOT enough:** `to_be_checked` is shared by every candidate permutation. If `check_orbit` just wrote `false`, the next candidate pair (or permutation kind) would skip every rule already visited by an earlier, successful candidate and accept the permutation without checking them: wrong symmetries could be reported (results change). The "visited" marks must be local to one call of `check_invariance_gen`.
- **Rust:** `rust/crates/kappa-symmetries/src/lkappa_group_action.rs` (`check_orbit`, ~line 427, doc comment ~line 424 mentions UB-136; the reset `counter[*h] = 0; to_be_checked[*h] = true;` at ~lines 522-523; caller `check_orbit_permutation` ~line 531); caller `refine_with_rules` / inner `fn check` in `rust/crates/kappa-symmetries/src/symmetries.rs` (~lines 527-560), which passes `&mut st.arrays.to_be_checked` directly. Pinned by `rust/crates/kappa-symmetries/tests/oracle_symmetries.rs` (`symmetries_vs_oracle_kasa_symmetries`, trace on and off, via `dev/oracle/kasa_symmetries_oracle.sh`), which compares the repeated "Check an orbit" output byte for byte.
- **Fix:** (1) `check_orbit`: `to_be_checked.(i) <- false` in the reset loop; keep `counter.(i) <- 0` (still needed: `counter` is shared across orbits and candidates and must be 0 at the start of each orbit, as the interface says). (2) `check_invariance_gen`: work on a per-call copy: `let visited = Array.copy to_be_checked in` and use `visited` both for the skip test and as the array passed to `p`; return the ORIGINAL `to_be_checked` in `(cache, to_be_checked, counter)`, so every candidate permutation starts from the initial marks. Edge cases: an orbit failing midway stops the candidate (copy discarded); "Unknown rule" (hash with `false`) cannot be hit through an earlier orbit's `false` because orbits are disjoint (a hash of an already-visited orbit is only reachable from that orbit, whose rules are then skipped); `counter` still ends all-zero. (3) Update the .mli comments to say the array is a per-call visited set. Rust: in `check_orbit` write `to_be_checked[*h] = false`; in `fn check` (symmetries.rs) clone `st.arrays.to_be_checked` into a local `Vec<bool>` at the start, test and pass that clone to `check_orbit_permutation`. Gate impact: detected symmetries identical (non-trace `kasa_symmetries_oracle.sh` runs, KaSa `--compute-symmetries` and KaDE `--with-symmetries` outputs: no diff); the trace variant of `oracle_symmetries.rs` and any KaSa/KaDE `--debugging-mode` comparison with symmetries show a known diff (one "Check an orbit" block per orbit and candidate); regenerate trace goldens.
- **Fix size:** S (two functions, two files, both sides). **Depends on / group:** symmetry detection group UB-135/UB-136.

## UB-137: KaDE's printers print the agent of a binding type from the site id (Low)

- **Severity:** Low (changed from Cosmetic) — wrong agent name in printed rules; in addition `pr_type p` is `Signature.print_agent sigs` = `NamedDecls.elt_name` = `decls.(p)`, so a site id >= the number of agent types should raise `Invalid_argument "index out of bounds"` while KaDE prints the rule name (not run; would be Medium if confirmed on a valid model).
- **Affects:** KaDE outputs that print unnamed rules containing a binding-type link `x[y.B]` (rule names in the ODE files / reaction comments via `Symmetry_interface.print_rule_name`, `odes.ml` lines 2227, 2344, 2539, SBML backend line ~1446).
- **OCaml:** `core/symmetries/kade_backend.ml` lines 13-18 (`Utils.print_binding_type_symbol`), used by `Utils.print_binding_type` (line 43) and `Ast.print_link` (`LNK_TYPE` case, lines 230-231), reached from `Kade_backend.LKappa.print_rule_link` / `print_link_lhs` / `print_link_rhs` (lines 363, 575, 584) and `Model.print_ast_rule` (line 939; unnamed rules -> `LKappa.print_rule`), i.e. `Symmetry_interface.print_rule_name` (`core/symmetries/symmetry_interface.ml` line 397). Reference printer done right: `core/term/lKappa.ml` line 54.
- **Symptom:** `print_binding_type_symbol symbol_table pr_port pr_type p f a` prints `pr_port a p`, the separator, then `pr_type p`: the agent type printed is the one whose id is the site number (e.g. `%agent: B(y, z)`, rule `A(x[y.B]) -> A(x[.])` prints `x[y.A]`).
- **Rust:** `rust/crates/kappa-symmetries/src/kade_backend.rs` (`utils::print_binding_type_symbol`, ~line 101; `pr_type(f, p)` at ~line 114; doc comment mentions UB-137). No dedicated test.
- **Fix:** OCaml: `Format.fprintf f "%a%s%a" (pr_port a) p symbol_table.Symbol_table.btype_sep pr_type a`. Rust: `pr_type(f, a)`. Add a unit test printing `LNK_TYPE (p, a)` with `p <> a`. Gate impact: KaDE comparisons (Phase 9 KaDE oracle, kafuzz KaDE mode) on models with unnamed rules containing `site[s.Agent]` show a known diff in the printed rule names; none otherwise.
- **Fix size:** S. **Depends on / group:** none.

## UB-138: `Remanent_state.to_json` raises when the state holds an scc decomposition (Low, latent)

- **Severity:** Low (latent) — no OCaml main calls `to_json` on a state with an scc decomposition.
- **Affects:** none observable today (KaSa_json does not compute SCCs; the agents never call `to_json`). A front end that fills `scc_decomposition` and then serialises the state would get an exception.
- **OCaml:** `core/KaSa_rep/remanent_state/remanent_state.ml`: labels at lines 39-53 (`accuracy_string`, `scc_contact_maps = "scc contact maps"`, `scc_contact_map = "scc contact map"`, `accuracy_scc`, `scc`); `add_triple`/`add_list_triple`/`add_list_of_list_of_triple` (lines 344-364); `annotate_triple` (366-374) / `annotate_map_triple` (376-382); `add_scc_map` (384-392); `add_scc_map_to_json` (394-397); `to_json` (439-449); `of_json` (451-497). `core/KaSa_rep/type_interface/public_data.ml`: `contactmapscc = "contact map scc"` (line 66), `scc_to_json` (328-335) / `scc_of_json` (337-350). Exposed as `Export_to_json.to_json`/`of_json` (`export_to_json.ml` lines 222-223), called by `KaSa_json` (`KaSa_json.ml` lines 39, 45: it round-trips its own output). The scc map is filled by `Export.translate_scc_decomposition` (UB-127).
- **Symptom:** `to_json` calls `add_scc_map get_scc_decomposition scc_contact_map scc_contact_maps Public_data.scc_to_json`, but `add_scc_map` takes `get title label to_json`. `add_triple` unwraps `to_json l` with `` `Assoc [ (s, m) ] when s = label ``; `scc_to_json` writes the single field `"contact map scc"`, which matches neither `"scc contact maps"` (the label passed) nor `"scc contact map"`. So the first scc entry raises `Type_error ("Not a correct `scc contact map`: couldn't import from json.", <first scc json>)`. **Swapping the two labels (the old fix) is not enough**: the label must be `Public_data.contactmapscc`.
- **Further defects on the same path (visible once the exception is gone):** `annotate_map_triple` ignores the outer key (contact-map accuracy) and writes the inner key twice (`(x, x, (x, x, scc))`), and its fold starts from `[ [] ]` (one extra empty list, same seed bug as UB-127). If the outer map is non-empty but every inner map is empty, today's output is the key `"scc contact map"` (the title actually passed) bound to n+1 empty lists.
- **of_json side:** no swap there — `of_json` has no SCC case at all (it returns errors, contact maps, influence maps, dead rules, constraints, separating transitions), so `to_json`/`of_json` are not inverse for SCCs (nor for `conditionally_dead_rules`, which `to_json` writes and `of_json` ignores; out of scope here).
- **Rust:** `rust/crates/kappa-kasa/src/remanent_state_json.rs` (`to_json`, ~lines 107-148: returns `Err(type_error(cant_import(SCC_CONTACT_MAP), scc_to_json(x, x, scc)))` for the first scc, else the `[ [] ]`-shaped `"scc contact map"` entry; constants at lines 21-22; `OfJson` type ~line 154; `of_json` ~line 186). No dedicated test; the JSON front-end oracle (`dev/oracle/oracle_kasa_json.ml`, `rust/crates/kasa/src/json_oracle_main.rs`) never computes SCCs.
- **Fix (both directions, consistent labels):**
  - `to_json`: `annotate_map_triple map = AccuracyMap.fold (fun cm_acc inner l -> List.rev (AccuracyMap.fold (fun scc_acc scc l' -> (cm_acc, scc_acc, (cm_acc, scc_acc, scc)) :: l') inner []) :: l) map []` (seed `[]`, both accuracies); `add_scc_map_to_json state l = add_scc_map get_scc_decomposition scc_contact_maps (* title = JSON key, like "contact maps" *) Public_data.contactmapscc (* label = field written by scc_to_json *) Public_data.scc_to_json state l`. The triple written per entry is `{"accuracy": cm_acc, "accuracy scc": scc_acc, "scc": <body of scc_to_json>}`.
  - `of_json`: add the reader with the same title/labels: `let scc_decomposition = try get_scc_map (List.assoc scc_contact_maps l) with Not_found -> AccuracyMap.empty`, where `get_scc_map json = List.fold_left (List.fold_left (fun map (cm_acc, scc_acc, (_, _, scc)) -> let inner = Option.value ~default:AccuracyMap.empty (AccuracyMap.find_option cm_acc map) in AccuracyMap.add cm_acc (AccuracyMap.add scc_acc scc inner) map)) AccuracyMap.empty (JsonUtil.to_list (JsonUtil.to_list (JsonUtil.to_triple ~lab1:accuracy_string ~lab2:accuracy_scc ~lab3:scc Public_data.accuracy_of_json Public_data.accuracy_of_json (fun j -> Public_data.scc_of_json (`Assoc [ Public_data.contactmapscc, j ])))) json)`; return it as a 7th component (update `remanent_state.mli` line 116 and `export_to_json.ml/.mli` `of_json` signatures; `KaSa_json` ignores the result).
  - Rust: same in `to_json` (drop the `Err` branch and the `[ [] ]` shape, emit `SCC_CONTACT_MAPS` with `pj::CONTACTMAPSCC` unwrapping and `(cm_acc, scc_acc)`), add the scc reader to `of_json` and `OfJson`. Test: a state with one scc decomposition (two accuracy levels) serialises and round-trips.
  - Gate impact: none on the current oracles (no SCCs serialised); JSON output changes only for states with SCCs (now an `"scc contact maps"` entry instead of an exception, or instead of the `"scc contact map": [[]...]` shape when all inner maps are empty).
- **Fix size:** M (to_json + of_json + 2 interfaces, both sides). **Depends on / group:** UB-127 (`translate_scc_decomposition`, same `[ [] ]` seed; fix together so the serialised SCC list is right).

## UB-139: `Int_inf.bi_n_n_plus_1_divided_by_2` does not divide by two (Low)

- **Severity:** Low — wrong counts, but the counting engine is only reached by the KaSa sanity test; no KaSa command calls it.
- **Affects:** the KaSa sanity test output only (`core/KaSa_rep/sanity_test/sanity_test.expected`: "There are 41 chemical species."); no user tool.
- **OCaml:** `core/KaSa_rep/counting_enumerating_species/int_inf.ml` line 40 (`big_two = Big_int.unit_big_int`) and lines 56-66 (`bi_n_n_plus_1_divided_by_2`). Used by `square` in `counting_algebrae.ml` (`Explicit_enumeration`, line 174-177; `Counting`, line 210), called by `Counting_engine.conclude` for interfaces with one self-dual hole (`counting_engine.ml` ~line 380). Only caller of the engine: `Counting_test.test_counting_procedure` (`sanity_test.ml` line 77).
- **Symptom:** `big_two` is 1: every n is "even" and the result is n(n+1) (`(Int 6)` gives 42, not 21). The counting engine uses it for the number of symmetric species (`square`); the sanity test's expected counts (41 at lines 8 and 11 of `sanity_test.expected`, the literal 41 in `counting_test.ml` line 115 for `Counting1`) were recorded with it. The `+oo` results are unaffected; `Counting0`/`Counting2` compare the two algebras with each other.
- **Rust:** `rust/crates/kappa-kasa/src/counting_enumerating_species/int_inf.rs` (`bi_n_n_plus_1_divided_by_2`, ~line 198, doc comment UB-139). Pinned by the unit test `bigint_arith` (same file, ~line 210: expects `"42"` for 6), `counting_enumerating_species/counting_test.rs` (~line 81, `Counting1` vs 41) and `rust/crates/kappa-kasa/tests/sanity_test.rs` (`sanity_test_expected`, byte-for-byte vs `sanity_test.expected`).
- **Fix:** `let big_two = Big_int.big_int_of_int 2` (both branches are then right: (i/2)(i+1) for even i, i((i+1)/2) for odd i). Rust: compute `n*(n+1)/2` with the even/odd split. Recompute the first counting test's expected count (41 is likely wrong, the test has a self-dual hole). Gate impact: `bigint_arith` (expect 21; add 0, 1, 2, odd values), `counting_test.rs` `Counting1`, and `sanity_test.rs` vs the OCaml `.expected` (lines 8, 11) show a known diff — keep a Rust-side expected file or mark those lines until OCaml is fixed.
- **Fix size:** S. **Depends on / group:** none.

## UB-140: `List_util.smart_map` overflows the stack on the tests of a huge species (Medium, crash)

- **Severity:** Medium (changed from Low) — a crash (`Stack_overflow`, exit 2) on a valid model (`examples/large/big/big_1.ka`), which the scale puts at Medium.
- **Affects:** KaSa `--compute-symmetries` and KaDE (always, when turning the initial state into species; also `--with-symmetries`) on species with more than ~175 000 tests-map depth (≈ 10 000-agent DNA ladders); stdout/exit status. KaSim does not reach this path.
- **OCaml:** `core/dataStructures/list_util.ml` lines 50-58 (`smart_map`; `smart_filter` at 38-48 has the same shape; `fold_right_map` at 138 is on the backtrace too); `core/term/instantiation.ml` lines 456-468 (`subst_map_agent_in_event`) and 470-482 (`subst_map2_agent_in_event`), both `List_util.smart_map (List_util.smart_map (subst_map_agent_in_test f)) e.tests`. 27 `smart_map` uses in `core/` share the depth limit on long lists (e.g. `core/cflow/kappa_instantiation.ml` lines 182-195, 273-281; `core/term/pattern_compiler.ml` lines 674-683).
- **Symptom:** `KaSa examples/large/big/big_1.ka -syntax 3 --compute-symmetries` (one %init of a single 50 000-agent DNA species) dies after ~490-550 s / 2.1 GB with `Fatal error: exception Stack overflow`, exit 2 (OCaml 4.14.2, `ulimit -s 8192`, the hard limit on the cluster nodes; jobs 315322, 315340, 315357). OCaml KaDE dies the same way on big_1 after ~1 200 s (jobs 316047, 316049). Calibrated OCaml limit: depth 174 534 for KaSa, 174 536 for KaDE (≈ 48 bytes/level; big_1's depth is 875 003).
- **Backtrace** (OCAMLRUNPARAM=b, job 315340): `List_util.smart_map` (list_util.ml:52, repeated) <- `List_util.smart_map` (list_util.ml:53) <- `Instantiation.subst_map_agent_in_event` (instantiation.ml:459) <- `Pattern_compiler.connected_components_of_mixture.aux` (pattern_compiler.ml:684) <- `List_util.fold_right_map` (list_util.ml:143) <- `Pattern_compiler.connected_components_sum_of_ambiguous_mixture` (pattern_compiler.ml:734) <- `Pattern_decompiler.patterns_of_mixture` (pattern_decompiler.ml:69, 66) <- `Symmetry_interface.connected_components_of_mixture_sigs` (symmetry_interface.ml:183) <- `Symmetry_interface.species_of_initial_state_env` (symmetry_interface.ml:620, 616) <- `Export.compute_symmetries` (export.ml:2024) <- `Export.output_symmetries` (export.ml:2049) <- `KaSa.main` (KaSa.ml:149).
- **Rust:** the Rust maps are iterative; deviation DV-4 reproduces the crash in these call contexts with a calibrated depth limit: `rust/crates/kappa-terms/src/instantiation.rs` (`SMART_MAP_DEPTH_LIMIT`, `with_smart_map_depth_limit` ~line 123, `smart_map_depth` ~line 134, early `Stack overflow` in `subst_map_agent_in_event` ~line 139-145), enabled by `rust/crates/kasa/src/export_sym.rs` (`DV4_SMART_MAP_DEPTH = 174_534`, `compute_symmetries` ~lines 131-151) and `rust/crates/kade/src/odes.rs` (`DV4_SMART_MAP_DEPTH = 174_536`, `species_of_initial_state` ~lines 1436-1449). Pinned by the DV-4 calibration runs in `docs/rust-rewrite/DEVIATIONS.md` (KaSa jobs 315438, 315480; KaDE job 316133) and `dev/oracle/kade_dv4_probe.sh`.
- **Fix:** make `smart_map` tail recursive while keeping its sharing (return the input when nothing changed, share the longest unchanged suffix) and its call order (`f` applied from the last element to the first):
  `let smart_map f l = let rec suffixes acc = function [] -> acc | _ :: q as l -> suffixes (l :: acc) q in List.fold_left (fun res l -> match l with t :: q -> let t' = f t in if t' == t && res == q then l else t' :: res | [] -> assert false) [] (suffixes [] l)` (O(n) heap instead of O(n) stack; same results, sharing and order). Same pattern for `smart_filter`; check `fold_right_map`. (`List.map` from OCaml >= 5.1 would lose the sharing; KappaTools builds on 4.14.) Then **drop DV-4**: remove the `with_smart_map_depth_limit` wrappers in `kasa::export_sym::compute_symmetries` and `kade::odes::species_of_initial_state`, delete `SMART_MAP_DEPTH_LIMIT`, `smart_map_depth`, the early-error branch of `subst_map_agent_in_event` and both `DV4_SMART_MAP_DEPTH` constants, remove the DV-4 row/section from DEVIATIONS.md (or mark it superseded), retire `kade_dv4_probe.sh`. Gate impact: big_1 and every ladder above the boundary become known diffs vs the unfixed OCaml oracle (KaSa `--compute-symmetries`, KaDE); turn them into regression tests that expect success (big_1 under PBS). Note: OCaml KaDE has further, separate stack limits later in the pipeline for species near the boundary (DEVIATIONS.md, DV-4 KaDE paragraph) that Rust already does not emulate; fixing `smart_map` alone does not remove those in OCaml.
- **Fix size:** M (OCaml helper + DV-4 removal across kappa-terms/kasa/kade + docs). **Depends on / group:** DV-4.

## UB-141: `--counters-accuracy octagons` silently selects the Mi domain (Medium)

- **Severity:** Medium — the documented spelling silently runs a different abstract domain: different (less precise) counter bounds, no warning.
- **Affects:** KaSa reachability analysis with counters (`--counters-accuracy octagons` or `Octagons`): the counter properties in the reachability output (and everything that depends on them).
- **OCaml:** `core/parameters/get_option.ml` lines 163-197 (the `--counters-accuracy` Superarg `Choice`: keys `non-relational`, `octagons`, `mi`, plus aliases `oct`, `octo`, `octagon`, `MI`, `Mi`, `Oct`, `Octo`, `Octagon`, `Octagons` and the non-relational spellings); `core/parameters/remanent_parameters.ml` lines 298-305 (string to `counter_domain`); used by `core/KaSa_rep/reachability_analysis/domain_selection.ml` (~line 77).
- **Symptom:** `KaSa --counters-accuracy octagons`, the spelling the help shows, runs the `Mi` domain, so its output equals `--counters-accuracy mi`. Only `oct`, `octo` and `octagon` (any case) select octagons. No warning.
- **Cause:** Superarg accepts `octagons` and stores the raw string. The mapping matches `"octagon" | "oct" | "octo"` after `Tools.lowercase`, and its catch-all `_ -> Mi` takes `"octagons"`. (The `abstract-multiset`/`am` case is unreachable: Superarg does not accept those strings.)
- **Rust:** `rust/crates/kappa-params/src/remanent_parameters.rs` (the `counter_domain` match, ~lines 278-282, same catch-all `_ => CountersDomain::Mi`).
- **Testing note:** the reachability oracle set `--counters-accuracy octagons` therefore compared `Mi`. An option set `--counters-accuracy octo` was added to `dev/oracle/kasa_reachability_oracle.sh` (line 45, 2026-12-19) so that the octagon counters domain is compared end to end; kafuzz (`dev/fuzz/kafuzz.py` ~line 1913) draws every spelling at random.
- **Fix:** add `"octagons"` to the octagon case (`| "octagon" | "octagons" | "oct" | "octo" -> Octagons`) and replace the catch-all with explicit cases for every accepted key (anything else: internal error), so a new alias cannot fall through silently; add a test mapping every key and alias. Rust: same in the `counter_domain` match. Gate impact: the `--counters-accuracy octagons` option set of `kasa_reachability_oracle.sh` / `kasa_compare.py`, and kafuzz cases drawing `octagons`/`Octagons`, become known diffs vs the unfixed OCaml oracle (wherever octagons and Mi differ).
- **Fix size:** S. **Depends on / group:** none.

## UB-142: `Alg_expr_extra.simplify` rewrites four expression shapes wrongly (High, silently wrong ODEs)

- **Status:** **Fixed in Rust (7c8b2aa5a, 2026-12-22)**; OCaml unchanged. Rust `simplify` now rewrites `(a*b)/c` and `(b*a)/c` (`c <> 0`, `c | a`) to `(a/c)*b`, `a/(b/c)` (`c <> 0`) to `(a*c)/b` with the product simplified at its root, leaves `x mod y` alone, and rewrites `sin 0`/`tan 0` (not `1`) to `0`. Known diff: `dev/oracle/known_diffs/UB-142.json` (hook `UB-142.py`: the expected artifact is the one of an OCaml KaDE built with the same fix, `UB-142.patch`, rerun on the case through kade_compare.py's new `ctx["rerun"]`; the buggy rewrites lose the original expression, so no rule can derive it from the OCaml bytes). Verified (PBS 318569, 318573, 318780): release build, clippy 0 warnings, kappa-odes + kade tests 9/9 (new `ub142_simplify_fixed`, `ub142_simplify_keeps_values` = random trees evaluated before/after `simplify`, `octave_associate` flipped to `var(3)=var(1)*3`, `var(2)=2*var(1)`); kade_compare with the registry: probe models (`ub1.ka` = the repro, `ub3.ka` = `(2*'k')/0`, full backend x option matrix) SAME 230 KNOWN(UB-142) 256 DIFF 0, `ub2.ka` (every shape in variables, rates and unary rates; full matrix) SAME 34 KNOWN(UB-142) 128 DIFF 0, integration SAME 67, cli SAME 112, fuzz 9810000:300 SAME 2440 KNOWN(UB-142) 47 SKIP 213 DIFF 0; with `KNOWN_DIFFS=0` the same 256 + 128 + 47 cases are DIFF (fuzz: `sin(0)`/`tan(0)` now printed `0`, and an observable sum where OCaml dropped three species terms, coefficient `c/a = 0`: `case9810293 -syntax 3 --max-size-for-species 6`); with the unpatched OCaml given as the patched oracle the hook explains nothing (256 DIFF). Still needed: the full gate (runs/11/s3/gates.sh, with `KNOWN_DIFFS_PATCHED_BIN` set) before the commit; kafuzz KaDE mode and integration_compare.sh do not pass `rerun`, so there UB-142 differences stay DIFF (none in the integration tests). Probe models and scripts: /data/fengs/kappa-hpc/runs/11/ub142/ (models/, build_oracle.sh, compare.sh; patched OCaml KaDE in bin/). Since UB-148 the gates use the combined patched oracle (UB-142 + UB-148, /data/fengs/kappa-hpc/runs/11/patched/bin, built by `dev/oracle/known_diffs/build_patched.sh`); the UB-142 probe verdicts are unchanged with it (see UB-148).
- **Severity:** High — KaDE writes wrong variable values, rates, initial values and Jacobians without any warning; plus a `Division_by_zero` crash for `(a*x)/0`.
- **Affects:** KaDE, every backend (Octave/Matlab/Maple/Mathematica/SBML/DOTNET): ODE files (and the Jacobian). Only KaDE calls `simplify` (`core/odes/ode_loggers.ml` lines 1085, 1406; `core/odes/odes.ml` lines 1623-1674; `core/odes/lin_comb.ml` line 148); KaSim is not affected.
- **OCaml:** `core/term/alg_expr_extra.ml`, `simplify` (lines 20-277): `DIV` case from line 121 (the `(a*b)/c` cases at lines 127-148, the `a/(b/c)` case at 149-156), `MODULO` at lines 194-196, `SINUS | TAN` at lines 230-232.
- **Symptom:** with `%var: 'k' 2`, OCaml KaDE (Octave) prints `'a' 6*'k'/3` as `var(2)=0` (should be 4), `'b' 'k'/(1/3)` as `var(3)=var(1)/3` (should be `3*var(1)` = 6), `'c' 'k' [mod] 1` as `var(4)=var(1)` (should be 0), `'d' [sin] 1` and `'e' [tan] 1` as `0` (should be 0.841… and 1.557…). Same in every backend. A rate `(2*'k')/0` makes KaDE raise `Division_by_zero` (the guard computes `Nbr.rem 2 0` on integers).
- **Cause:** (1) `(a*b)/c` and `(b*a)/c` with `c | a` are rewritten to `(c/a)*b` (comment says so; correct is `(a/c)*b`); with integers `c/a` is 0 whenever `a > c`. The guards do not check `c <> 0`. (2) `a/(b/c)` (b, c constants) is rewritten to `a/(b*c)` (comment says `a/b/c`, but the pattern matches `a/(b/c)` = `a*c/b`). (3) `x mod 1` is rewritten to `x` (it is 0 on integers; copied from `POW`). (4) `sin 1`/`tan 1` are rewritten to 0 (the test should be `is_zero`, as for `cos`/`exp`).
- **Rust:** `rust/crates/kappa-odes/src/alg_expr_extra.rs` (`simplify_div`, ~line 340; the `BinAlgOp::Modulo` arm ~line 171 and the `UnAlgOp::Sinus | UnAlgOp::Tan` arm ~line 220 of `simplify_gen`). Pinned (before the fix) by `rust/crates/kappa-odes/tests/loggers.rs` `ub142_simplify_bugs` and `octave_associate`; after the fix `ub142_simplify_fixed`, `ub142_simplify_keeps_values`, `octave_associate`. Repro model: `/data/fengs/kappa-hpc/runs/9/L/ub1/m.ka` (job 315756).
- **Fix:** (1) use `Nbr.internal_div a c` and guard `not (Nbr.is_zero c) && Nbr.is_zero (Nbr.rem a c)` in both `MULT` shapes; (2) rewrite `a/(b/c)` to `(a*c)/b`, i.e. `BIN_ALG_OP (DIV, (BIN_ALG_OP (MULT, a, CONST c), loc), CONST b)`, or drop the case; (3) drop the `MODULO` simplification (for float `x`, `x mod 1` is the fractional part, so returning `CONST 0` is only right for integer constants); (4) test `Nbr.is_zero a` for `SINUS`/`TAN`. Rust: same four places in `simplify_div` / `simplify_gen`. Add unit tests of `simplify` per shape comparing values before/after on random constant valuations, and an ODE regression test. Gate impact: `ub142_simplify_bugs` (and `octave_associate` if it exercises these shapes) flip to the correct results; KaDE differential runs (Phase 9 KaDE oracle, kafuzz KaDE mode) show known diffs on every model whose expressions hit these shapes.
- **Fix size:** S (one function, both sides; tests to flip). **Depends on / group:** none.

## UB-143: KaDE reuses a consumed mixture for the unary applications of a binary rule (Medium, crash)

- **Severity:** Medium — crash (no ODE file) on valid models.
- **Affects:** KaDE (all backends): `Fatal error: exception File "core/siteGraphs/edges.ml", line 664, characters 12-18: Assertion failed`, exit 2, no output file.
- **OCaml:** `core/odes/odes.ml`, `compute_reactions` (line 762), the `Rule_modes.Unary` case (lines 950-997; `I.compose_embeddings_unary_binary` at line 977 returns one mixture `mix` and a list of embeddings; `fold_left_swap` calls `add_reaction ... embed mix remanent` for each). `add_reaction` (lines 672-713) calls `petrify_mixture` on `mixture` then `I.apply compil rule embedding_forest mixture` (line 681; `Symmetry_interface.apply` line 485 -> `apply_sigs` line 451 -> `Rule_interpreter` / `Edges` imperative operations). `Edges.build_snapshot`'s `assert false` is at `core/siteGraphs/edges.ml` line 664; `Edges.copy` is at line 222.
- **Symptom:** on a model with a rule that has a unary rate (`@ k {k1}`) and whose two patterns can be found several ways in one species, KaDE stops during "saturating the set of molecular species" with the assertion above. Found by the kafuzz KaDE mode (round 2: 34 divergences, all this crash; e.g. `/data/fengs/kappa-hpc/runs/9/O/round2/kfz/divergences/case5020/run0`: `'poly' A(r[./1]), A(l[./1]) @ 0.455 {0.308}` on chains of `A`).
- **Cause:** `Edges.t` is semi-persistent: every imperative operation sets the `tables` of the value it was applied to to `None` and returns a new value sharing the mutated tables. The first `add_reaction` applies the rule to `mix`, which makes `mix` outdated; the second one starts with `petrify_mixture` on that `mix`, and `Edges.build_snapshot` meets `tables = None`. Even without the assertion, the second application would read a graph already modified by the first one. The regular (non-unary) case builds one mixture per refinement and is not affected.
- **Rust:** `rust/crates/kade/src/odes.rs` (`add_reaction`, ~line 875: applies the rule to `mixture.clone()` and then, if `apply` wrote, calls `mixture.poison()` at ~line 898 so the next `build_snapshot` raises the same `Assert_failure`; `Edges::poison` in `rust/crates/kappa-sitegraph/src/edges.rs` ~line 403). Pinned by the kafuzz cases above (`dev/fuzz/kafuzz.py kade-recheck`).
- **Fix:** give each embedding its own mixture: in `Symmetry_interface.apply` apply the rule to `Edges.copy mix` (one line; harmless for the regular case, which never reuses `mix`), or expose `copy_mixture` in the ODE interface and call `add_reaction ... embed (I.copy_mixture mix) remanent` in the unary fold, or let `compose_embeddings_unary_binary` return one mixture per embedding. Rust: delete the `poison` lines in `add_reaction` (it already applies to a copy), and `Edges::poison` if unused. Add a regression model with a unary-rate rule whose patterns embed twice into one species. Gate impact: the kafuzz KaDE-mode cases of this crash (round 2, e.g. case5020) become known diffs (Rust writes the ODE file, unfixed OCaml crashes); no other KaDE comparison changes.
- **Fix size:** S. **Depends on / group:** none.

## UB-144: KaMoHa reads and writes outside its slot array for a negative file position (Medium, crash)

- **Severity:** Medium — segfault / heap corruption / garbage answers on a well-formed request (any integer position is accepted by the protocol); through KappaSwitchman kappy hangs.
- **Affects:** KaMoHa and KappaSwitchman (kappy, the GUI's file catalog): `FileCreate`/`FileMove` replies, process crash.
- **OCaml:** `core/grammar/kfiles.ml`: `put` (lines 50-60), `file_create` (62-67), `file_move` (69-75), `file_delete` (86-94) pass the user's position to `Mods.DynArray.get`/`set`; `core/dataStructures/dynamicArray.ml` `get` (line 38: `if length a > i then G.get a.array i`, true for every negative `i`) and `set`; `core/dataStructures/largeArray.ml` uses `Array.unsafe_get`/`Array.unsafe_set` (lines 63-76).
- **Symptom:** `[1,["FileCreate",-1,"a",""]]` kills KaMoHa with SIGSEGV (it reads the array header as a `string option`); through KappaSwitchman the request is never answered and kappy hangs. Other negative positions read the word `8*i` bytes away from the array: a position `i` with `i mod 2^61` inside the array (e.g. `-2^62`, `-2^61`) aliases that slot (the catalog lists the file there, `FileGet` reports the negative rank); otherwise the answer contains heap bytes (`There is already P\x17...`), the heap is silently corrupted (`Ok`), or the process segfaults, depending on the heap layout.
- **Cause:** no bounds check for negative indices in `DynArray.get`/`set`, unsafe accessors in `LargeArray`.
- **Rust:** `rust/crates/kamoha/src/kfiles.rs` (`DynArr::slot`, ~line 35; `get`/`set`; `Catalog::put` ~line 114, `file_move` ~line 134) reproduces the deterministic cases: the alias `i mod 2^61` when it is inside the array, a segmentation fault otherwise (OCaml's behaviour for `-1`). The other out-of-array accesses are memory-unsafe in OCaml and not reproducible (DV-5). Pinned by `rust/crates/kamoha/tests/kfiles.rs` (`ub144_negative_positions`) and the `negative` / `neg*` sessions of `dev/oracle/kamoha_compare.py` (positions `-1`, `-2^61`, `-2^62` only). Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-144.md.
- **Fix:** reject `position < 0` in `Kfiles.file_create` and `Kfiles.file_move` with an error result (e.g. `"Invalid position -1"`), before any side effect; independently make `DynArray.get`/`set` raise `Invalid_argument` for `i < 0` (or use the checked `Array.get`/`set` in `LargeArray`). Rust: return the error for `position < 0` in `file_create`/`file_move` and delete the `slot` aliasing/`Fault::Segv` emulation; then drop the negative-position part of DV-5 in `docs/rust-rewrite/DEVIATIONS.md`. Test: `FileCreate` at `-1`, `-2`, `min_int` answers an error and leaves the catalog unchanged. Gate impact: the `negative`/`neg*` sessions of `kamoha_compare.py` (and any switchman session with negative positions) become known diffs vs the unfixed OCaml oracle; `ub144_negative_positions` flips.
- **Fix size:** S. **Depends on / group:** UB-145 (same `put`/`file_move`; fix together so the position check comes before the side effects); DV-5.

## UB-145: KaMoHa records a file even when its slot is taken; a refused FileMove loses the file's slot (Low)

- **Severity:** Low — wrong catalog state after a refused request (the refusal itself is answered correctly); no crash.
- **Affects:** KaMoHa and KappaSwitchman (kappy / GUI file catalog): later `FileGet`, `FileCatalog`, `FileDelete`, `ProjectParse` replies.
- **OCaml:** `core/grammar/kfiles.ml`, `put` (lines 50-60): `Hashtbl.replace catalog.elements id {rank; content}` before the slot is checked; `file_move` (lines 69-75) clears the old slot (`DynArray.set catalog.index rank None`) before calling `put`.
- **Symptom:** `FileCreate` of `b` at the slot of `a` answers `Slot 0 is not available. There is already a`, but `b` is recorded (`FileGet "b"` works, a new `FileCreate "b"` says it exists) and `FileDelete "b"` clears slot 0, so `a` silently leaves the catalog and the project. `FileMove` to a taken slot answers the same error, but the file has left its slot (gone from `FileCatalog` and `ProjectParse`) and `FileGet` reports the refused position; the parse cache is not reset, so `ProjectParse` keeps answering the old AST until the next change.
- **Cause:** side effects before the check.
- **Rust:** `rust/crates/kamoha/src/kfiles.rs` (`Catalog::put` ~line 114, `Catalog::file_move` ~line 134) reproduces the order. Pinned by `rust/crates/kamoha/tests/kfiles.rs` (`ub145_refused_create_records_the_file`, `ub145_refused_move_loses_the_slot`) and the `dupslot` and `move` sessions of `dev/oracle/kamoha_compare.py`. Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-145.md.
- **Fix:** in `put`, check `DynArray.get catalog.index rank` first and return the error without touching `catalog.elements`; on success do the `Hashtbl.replace`, the `DynArray.set` and `catalog.ast := None`. In `file_move`, check that the target slot is free or equal to the file's current rank before releasing the old slot; reset `catalog.ast` only on success. Rust: same in `Catalog::put` / `file_move`. Tests: both sequences (refused create / refused move leave `FileCatalog` and `FileGet` unchanged; move to the file's own slot still succeeds). Gate impact: `dupslot` and `move` sessions of `kamoha_compare.py` (and kappy/switchman sessions that hit a taken slot) become known diffs; the two `ub145_*` tests flip.
- **Fix size:** S. **Depends on / group:** UB-144 (same functions; put the negative-position check first).

## UB-146: KaMoHa and KappaSwitchman answer a malformed message with the id of an earlier failed request (Low)

- **Severity:** Low — wrong reply (stale id, wrong text) to an invalid message.
- **Affects:** KaMoHa and KappaSwitchman replies (kappy/GUI): an unreadable message after a failed request is answered `[old_id, ["Error", ...]]`.
- **OCaml:** `core/grammar/kamoha_mpi.ml`, `on_message` (lines 44-163): `current_id` is created once (line 45) for the closure that serves all messages, set at line 51 (`current_id := Some msg_id`), reset only in the success continuation (line 130), read by the `with e ->` handler (line 142). `core/agents/kappaswitchman_mpi.ml`, `on_message` (lines 77-520): created at line 89, set at 95, reset at 402, read at 497.
- **Symptom:** after `[1,["FileCreate",0,"a"]]` (answered `[1,["Error",[... "Exception raised: ..."]]]`), the message `garbage` is answered `[1,["Error",[{"text":"Exception raised: Yojson.Json_error(\"Line 1, bytes 0-7:\\nExpected '[' but found 'garbage'\")"}],400]]` instead of the string `"...\nMessage format must be [ id, [\"Request\", ... ] ]"`.
- **Cause:** the exception handler never resets `current_id`, which is shared by all messages.
- **Rust:** `rust/crates/kamoha/src/mpi.rs` (`Agent::on_message`, ~line 149; `current_id` reset ~line 156, read ~line 162, set ~line 190) and `rust/crates/switchman/src/lib.rs` (`Switchman::on_message`, ~line 738; reset ~742, read ~746). Pinned by the `stale_id` session of `dev/oracle/kamoha_compare.py` and `bad-args` of `dev/oracle/switchman_compare.py`. Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-146.md.
- **Fix:** reset `current_id := None` at the start of the per-message function (`fun text -> let () = current_id := None in try ...`) in both files (or reset it in the `with` handler after use). Rust: `self.current_id = None` at the start of both `on_message`. Test: a failing request followed by an unreadable one. Gate impact: `stale_id` (kamoha_compare.py) and `bad-args` (switchman_compare.py) sessions become known diffs vs the unfixed OCaml oracle.
- **Fix size:** S. **Depends on / group:** none (same reply code in both agents).

## UB-147: KappaSwitchman swaps the fwd and bwd radii of a local influence map (Low)

- **Severity:** Low — the two radius fields of the reply are exchanged; the map itself is right, and the GUI ignores both fields (`gui/.../subtab_influences.ml` destructures `(_, _, _, _, origin, influence_map)`).
- **Affects:** KappaSwitchman `LOCAL_INFLUENCE_MAP` replies (kappy); KaSaAgent alone and KaSa's own JSON are right.
- **OCaml:** `core/KaSa_rep/type_interface/public_data.ml`: `local_influence_map_to_json` (line 659) destructures `(accuracy, total, bwd, fwd, origin, map)`; `local_influence_map_of_json` (line 718) returns `(accuracy, total, fwd, bwd, origin, map)`. KaSa (`core/KaSa_rep/export/export_to_json.ml` line 143) builds the tuple in the `to_json` order. `core/api/kasa_client.ml` (line 142, `get_local_influence_map`) and `core/api/switchman_client.ml` (line 104) decode with `of_json`; `core/agents/kappaswitchman_mpi.ml` (line 428) re-encodes with `to_json`, which exchanges the fields.
- **Symptom:** `[3,["LOCAL_INFLUENCE_MAP","low",1,2,1,{"rule":0}]]` through KappaSwitchman answers `"fwd":2,"bwd":1` (KaSaAgent alone: `"fwd":1,"bwd":2`).
- **Cause:** the two functions disagree on the order of the two `int option` components (the type in `public_data.mli` lines 127-143 does not distinguish them).
- **Rust:** `rust/crates/kappa-kasa/src/public_data_json.rs` (`local_influence_map_to_json` ~line 770, `local_influence_map_of_json` ~line 793, returning the OCaml order); the only Rust caller of `of_json` is the `LOCAL_INFLUENCE_MAP` arm of `Switchman::directive` in `rust/crates/switchman/src/lib.rs` (~lines 995-997, comment UB-147), which passes the tuple positionally. Covered by the corpus sessions of `dev/oracle/switchman_compare.py` (queries at ~lines 261-263, 423: fwd 1/bwd 2, fwd None/bwd 1). Issue draft: /data/fengs/kappa-hpc/runs/10/issues/UB-147.md.
- **Fix:** make `local_influence_map_of_json` return `(accuracy, total, bwd, fwd, origin, influence_map)` (the `to_json` and `Export_to_json` order; no other consumer reads the two fields), or better replace the tuple by a record with named `fwd`/`bwd`; add a round-trip test `to_json (of_json j) = j` with `fwd <> bwd`. Rust: return the same order from `public_data_json::local_influence_map_of_json` (switchman arm unchanged). Gate impact: `switchman_compare.py` sessions with `fwd <> bwd` (the `1, 2` and `None, 1` queries) become known diffs vs the unfixed OCaml oracle.
- **Fix size:** S. **Depends on / group:** none.

## UB-148: KaDE drops observables divided by an integer constant from the DOTNET groups (Medium)

- **Status:** **Fixed in Rust (2026-12-22)**; OCaml unchanged. Rust `lin_comb::of_expr` divides each coefficient by the constant (`Nbr::of_bin_alg_op(Div, ..)`: integer when exact, float otherwise) instead of scaling by the integer reciprocal. Known diff: `dev/oracle/known_diffs/UB-148.json` (hook `UB-148.py`, patch `UB-148.patch`); the expected artifact is the one of the *combined* patched OCaml KaDE (UB-142 + UB-148 patches, `dev/oracle/known_diffs/build_patched.sh`, current build /data/fengs/kappa-hpc/runs/11/patched/bin), attributed to UB-148 iff UB-148.patch alone changes it (`patched_kade.py`, KNOWN_DIFFS.md "Patched KaDE oracle"). Verified: PBS 318897 (release build, clippy 0 warnings, kappa-odes + kade tests 11/11: new `ub148_lin_comb_div_by_int` (`x/2`, `(3*x)/2`, `(x+y)/4`, `(4x+2y)/2` exact integers, `x/-1`, `x/1`, `x/2.0`, `x/0` not linear) and `ub148_dotnet_groups_div_by_int` (KaDE binary, DOTNET groups of the model above plus `(4*|A()|+2*|B()|)/2` -> `1,2*2,3*3` and `|A()|/-1`)); 318905/318906/318916 (kade_compare with the combined oracle): probe models runs/11/ub148/models/m148.ka (the model above) and m148b.ka (`%var` reference, exact division, `/-2`, a difference, and `(6*|A()|)/3` which needs both fixes), full matrix 324 cases: SAME 172, KNOWN 152 (UB-148 24 = the DOTNET cases of m148; UB-142 128 = m148b, whose DOTNET artifact is changed by both patches and attributed to the first), DIFF 0; with `KNOWN_DIFFS=0` DIFF 152; with the UB-142-only oracle as patched binary DIFF 48 (all DOTNET cases), with the unpatched one DIFF 152; the UB-142 probes give per-case verdicts identical to the UB-142 runs (SAME 102 KNOWN(UB-142) 384; ub2 SAME 34 KNOWN 128); integration SAME 67, cli SAME 112, fuzz 9810000:300 SAME 2440 KNOWN(UB-142) 47 SKIP 213 DIFF 0 (no UB-148 case among them; strict: the same 47 DIFF). Full split gate (runs/11/ub148/{build,tests,rest}.sh, PBS 318909/318913/318914, `KNOWN_DIFFS_PATCHED_BIN` = combined oracle): build/clippy 0/86 test binaries; tests 194 passed, 1 failed = kasim `fuzz_regressions` case 08 (UB-29 hang case with a 3 s timeout: OCaml got fewer events done than Rust on the loaded node; KaSim, unrelated), passed 3/3 when rerun alone (PBS 318948); rest: integration 159 OK, with Rust tools 264 OK, kasa cli 117 OK, kade_compare as above, kasa agent SAME 2010, lockstep 57 OK, kamoha 3835 SAME, agents cli 82/82, agent stack all OK, switchman 1494 SAME + 5 SAME(timeout), no stray files. Models and scripts: /data/fengs/kappa-hpc/runs/11/ub148/.
- **Severity:** Medium — KaDE's DOTNET (BNGL `.net`) output silently writes a wrong observable: `|A()| / 2` becomes an empty group (value 0) instead of `0.5*A`; no warning. Only the `begin groups` section of the DOTNET backend is affected (reactions, rates and initial values are right, and the other backends print the observables from the expression, not through `Lin_comb`), so it is wrong numbers in one output, not wrong dynamics.
- **Affects:** KaDE `--ode-backend dotnet`, observables (`%obs`, also through `%var` references) whose (simplified) expression divides a linear combination by an integer constant `c` with `|c| >= 2`: the group is empty (coefficient 0); for `c = -1` the result is right (`1/-1 = -1`). Float divisors (`/ 2.0`) are right. Not KaSim.
- **OCaml:** `core/odes/lin_comb.ml` `of_expr`, `Operator.DIV` case lines 125-129: `scale (Nbr.internal_div Nbr.one b) (of_expr env a)`. `Nbr.internal_div` (`core/dataStructures/nbr.ml` line 83) is the raw integer division on two `I`s, so `1/2 = I 0`, and `scale` (line 72) with a zero factor returns `Map.empty`. Caller: `core/odes/ode_loggers.ml` `doit_obs` (lines 1404-1437, DOTNET `Obs` variables), which prints the empty map as an empty group.
- **Symptom:** model (job 318830, /data/fengs/kappa-hpc/runs/11/ub-investigate/m148/div.ka):
  ```
  %agent: A(x)
  %agent: B(x)
  %init: 10 A()
  %init: 6 B()
  'bind' A(x[.]), B(x[.]) -> A(x[1]), B(x[1]) @ 1
  %obs: 'half_A' |A()| / 2
  %obs: 'half_A_float' |A()| / 2.0
  %obs: 'A_times3_over2' (3 * |A()|) / 2
  %obs: 'AB_over4' (|A()| + |B()|) / 4
  %obs: 'A_over1' |A()| / 1
  %obs: 'A' |A()|
  ```
  `KaDE m.ka --ode-backend dotnet` (OCaml and Rust, byte-identical) writes `1 half_A ` (empty; should be `0.5*2,0.5*3`), `3 A_times3_over2 ` (should be `1.5*2,1.5*3`), `4 AB_over4 ` (should be 0.25 on species 1 and 2 and 0.5 on species 3), while `2 half_A_float 0.5*2,0.5*3` and `5 A_over1 2,3` are right. The Octave and SBML outputs of the same model are right (`var(1)=(y(2)+y(3))/2`).
- **Cause:** the reciprocal of the divisor is computed with integer division; `Nbr.of_bin_alg_op Operator.DIV` (nbr.ml line 201: integer result only when exact, else float) is the operation meant.
- **Rust:** `rust/crates/kappa-odes/src/lin_comb.rs` `of_expr`, `BinAlgOp::Div` arm (~line 102: `scale1(ne(Nbr::I(1).internal_div(*y))?, r)`); caller `rust/crates/kappa-odes/src/ode_loggers.rs` (~line 1063, DOTNET observables). Regression tests (fixed behaviour): `kappa-odes/tests/loggers.rs ub148_lin_comb_div_by_int`, `kade/tests/dotnet.rs ub148_dotnet_groups_div_by_int`.
- **Fix:** OCaml: divide each coefficient instead of multiplying by an integer reciprocal: `| Alg_expr.CONST b, _ -> lift1 (Map.map (fun x -> Nbr.of_bin_alg_op Operator.DIV x b)) (of_expr env a)` (keeps integer coefficients when the division is exact, e.g. `(4*|A()|)/2` gives `2*A`, float otherwise; the `is_zero b` guard stays). Rust: same in the `Div` arm of `lin_comb::of_expr` (per-coefficient `Nbr` division with the exact-else-float rule). Add a unit test of `of_expr` on `x/2`, `(3*x)/2`, `(x+y)/4`, `x/-1`, `x/2.0` and a DOTNET regression test with the model above. Gate impact: KaDE DOTNET outputs of models with such observables become known diffs (the group lines only); none in the integration corpus is known.
- **Fix size:** S. **Depends on / group:** UB-142 (KaDE expression handling; fix after it so the known-diff hook of UB-142 does not have to model this one too).

## Not bugs (recorded so they are not "fixed" by mistake)

- `SetMap.Map.join` only rebalances the root, so `split`/`update`/`diff`/`map2`
  can leave subtrees with height differences ≥ 3. The results are correct,
  but the shapes are observable through `Set.random`, so they must be kept
  for bit-exactness.
- OCaml's structural `=` on `StringMap` depends on tree shape, which is why
  `compil_of_json ∘ compil_to_json = id` is false for files with several
  `%guard_param` lines in ascending order. The data is preserved.
- OCaml 4.14 `nan` has bit pattern `0x7FF0000000000001`.
- UB-69 (`Po_cut.cut_step` closure capture): intended, see its entry; only a clarification is proposed.
- UB-132: the boolean of `can_we_prove_this_is_not_the_first_application` is right; only its name and comments are inverted.
