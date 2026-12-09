# Determinism audits

This file records, for each item of the determinism contract (PLAN.md §2),
where the item matters in the ported code and how it is kept bit-exact.

## D7: `Hashtbl` iteration order (Phase 4a audit, 2026-12-09)

This is every `Hashtbl` in the runtime site graph and the simulation modules
(`core/siteGraphs`, `core/term/{matching,pattern}.ml`,
`core/simulation/{roots,instances,instances_sig,counter,expr_interpreter,generic_rule_interpreter}.ml`,
`core/dataStructures/intCollection.ml`):

| Table | Operations | Order-sensitive? | Rust |
|---|---|---|---|
| `Roots.mod_ccs_cache` = `Generic_rule_interpreter.changed_connectivity` (`(int, unit) Hashtbl.t`) | `replace` in `roots.ml:50,51,78,79,112`; **`fold`** in `generic_rule_interpreter.ml:308`; `length` and `reset` at `:980,990` | **Yes.** The fold adds and removes CCs in a `ValMap`, a weight tree whose shape (and so `ValMap.random`) depends on the insertion order. | `ocaml_compat::hashtbl::Hashtbl` (exact `caml_hash` of ints, bucket layout, resizing, `fold` order; Phase 1). `kappa_sim::roots::ModCcsCache` is that type. The `mod_conn` op of `oracle_matching` compares the fold order after random `update_roots`/`merge_cc`/`break_apart_cc` sequences. |
| `IntCollection.dict` | `mem`, `find`, `replace`, `remove` | No: lookup only. The collection order comes from the `bag` array (swap-remove, D4). | Any map is fine. The existing port is kept. |
| `User_graph.get_color` store | `find`, `add` | No: lookup only (output colouring). | Not ported yet (Phase 5 printers). |

No other `Hashtbl` exists in these modules: `Edges`, `Navigation`,
`Matching`, `Snapshot`, `Instances`, `Counter` and `Expr_interpreter` use only
arrays, `SetMap` trees and lists.

**Conclusion:** there is one order-sensitive iteration, the
`changed_connectivity` fold, which Phase 4b ports in
`Generic_rule_interpreter`. Its order is reproduced exactly by the ported
OCaml `Hashtbl`; it is not argued to be order-independent, because the
`ValMap` shape makes it order-dependent.

## Related shape-dependence found in 4a

- `SetMap.Set.random` (D3) is used by `Instances.pick_unary_instance_in_cc`
  on the per-CC root sets of `Roots.of_unary_pattern`. Those sets are built
  with `add`/`remove`/`union`/`disjoint_union`/`partition`/`filter`, and all of
  them are exact ports (`partition`/`filter` insert in pre-order). The tree
  shapes are compared with the oracle (`of_unary`, `intset2` `shape`).
- `IntCollection` order (D4) appears in `roots_of`, `Roots.of_pattern`,
  `fold_instances` and `Edges.all_agents_where` results, which are compared
  element by element.
