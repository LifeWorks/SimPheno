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

### Not bugs (recorded so they are not "fixed" by mistake)

- `SetMap.Map.join` only rebalances the root, so `split`/`update`/`diff`/`map2`
  can leave subtrees with height differences ≥ 3. The results are correct,
  but the shapes are observable through `Set.random`, so they must be kept
  for bit-exactness.
- OCaml's structural `=` on `StringMap` depends on tree shape, which is why
  `compil_of_json ∘ compil_to_json = id` is false for files with several
  `%guard_param` lines in ascending order. The data is preserved.
- OCaml 4.14 `nan` has bit pattern `0x7FF0000000000001`.
