"""UB-137 (KaDE's print_binding_type_symbol): the expected Rust artifact is
the one written by an OCaml KaDE with the same fix (UB-137.patch).

The unfixed OCaml prints the agent type of a binding type `x[y.B]` with the
site id (another agent's name, or `Invalid_argument "index out of bounds"`
and no output when the site id is not an agent type id), so the corrected
output cannot be recomputed from the OCaml bytes. The gate reruns the case
with the patched OCaml KaDE (ctx["rerun"], kade_compare.py or kafuzz kade)
and the Rust artifact must equal its artifact byte for byte (after the
gate's mask).

The patched oracle is the combined one of every fixed KaDE UB (UB-142.patch,
UB-148.patch, UB-137.patch, ...), built by dev/oracle/known_diffs/build_patched.sh into
KNOWN_DIFFS_PATCHED_BIN; the rule (expected = combined oracle, attributed to
UB-137 iff UB-137.patch alone changes the artifact) is in patched_kade.py.
Without it, or in a gate that passes no ctx["rerun"], the hook explains
nothing (the gate stays strict).
"""
import importlib.util
import os

_spec = importlib.util.spec_from_file_location(
    "known_diffs_patched_kade", os.path.join(os.path.dirname(os.path.abspath(__file__)), "patched_kade.py"))
_pk = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_pk)


def expected(ocaml, ctx):
    return _pk.expected("UB-137", ocaml, ctx)
