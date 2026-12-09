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
- **Cause:** not yet analysed. It happens inside
  `LKappa_compiler.compil_of_ast` (counter handling, `Counters_compiler`),
  before `Eval`. To be pinned down while porting `Counters_compiler`.
- **Fix:** to be determined. A counter without a declared bound should
  probably be an error ("Invalid counter signature - have to specify
  min/max bound", which KaSim already reports for declared agents).
- **Rust:** to be decided while porting. Rust cannot overflow its stack
  safely, so the port needs a recursion guard that reports what OCaml
  reports.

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

---

### Not bugs (recorded so they are not "fixed" by mistake)

- `SetMap.Map.join` only rebalances the root, so `split`/`update`/`diff`/`map2`
  can leave subtrees with height differences ≥ 3. The results are correct,
  but the shapes are observable through `Set.random`, so they must be kept
  for bit-exactness.
- OCaml's structural `=` on `StringMap` depends on tree shape, which is why
  `compil_of_json ∘ compil_to_json = id` is false for files with several
  `%guard_param` lines in ascending order. The data is preserved.
- OCaml 4.14 `nan` has bit pattern `0x7FF0000000000001`.
