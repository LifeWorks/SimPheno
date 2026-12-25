"""UB-135 (Affine_combinations.minus, KaDE --with-symmetries): the expected
Rust artifact is the one written by an OCaml KaDE with the same fix
(UB-135.patch).

The unfixed OCaml linearises a rate `e1 - e2` as `e1 + e2` for the terms of
`e2` that `e1` lacks, so it can accept a symmetry the rates break and lump
species that are not equivalent; the corrected ODEs cannot be recomputed
from the OCaml bytes. The gate reruns the case with the patched OCaml KaDE
(ctx["rerun"], kade_compare.py or kafuzz kade) and the Rust artifact must
equal its artifact byte for byte (after the gate's mask).

The patched oracle is the combined one of every fixed KaDE UB (UB-142.patch,
UB-148.patch, UB-135.patch, ...), built by dev/oracle/known_diffs/build_patched.sh into
KNOWN_DIFFS_PATCHED_BIN; the rule (expected = combined oracle, attributed to
UB-135 iff UB-135.patch alone changes the artifact) is in patched_kade.py.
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
    return _pk.expected("UB-135", ocaml, ctx)
