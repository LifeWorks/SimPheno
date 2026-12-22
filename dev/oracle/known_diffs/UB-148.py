"""UB-148 (KaDE, Lin_comb.of_expr): the DOTNET `begin groups` line of an
observable divided by an integer constant (`|A()| / 2`) was empty (OCaml
scaled by the integer reciprocal, 0); the expected Rust artifact is the one
written by an OCaml KaDE with the same fix (UB-148.patch: each coefficient
divided with Nbr.of_bin_alg_op DIV, integer when exact, float otherwise).

The patched oracle is the combined one of every fixed KaDE UB (UB-142.patch,
UB-148.patch, ...), built by dev/oracle/known_diffs/build_patched_kade.sh into
KNOWN_DIFFS_PATCHED_BIN; the rule (expected = combined oracle, attributed to
UB-148 iff UB-148.patch alone changes the artifact) is in patched_kade.py.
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
    return _pk.expected("UB-148", ocaml, ctx)
