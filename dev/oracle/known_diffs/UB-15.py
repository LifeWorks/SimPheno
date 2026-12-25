"""UB-15 (Pattern_compiler.find_implicit_infos, shared port arrays): the
expected Rust artifact of a KaDE case is the one written by an OCaml KaDE
with the same fix (UB-15.patch).

The unfixed OCaml stops with "Bug: Link N is problematic!" on a rule whose
LNK_SOME port (x[_]) has several contact-map partners and which has a later
agent with an LNK_TYPE port (y[s.C]); the fixed one compiles the rule (more
mixtures) and writes the ODEs. That output cannot be recomputed from the
OCaml bytes, so the gate reruns the case with the patched OCaml KaDE
(ctx["rerun"], kade_compare.py) and the Rust artifact must equal its
artifact byte for byte (after the gate's mask).

The patched oracle is the combined one of every fixed UB with an OCaml
patch, built by dev/oracle/known_diffs/build_patched.sh into
KNOWN_DIFFS_PATCHED_BIN; the rule (expected = combined oracle, attributed to
UB-15 iff UB-15.patch alone changes the artifact) is in patched_kade.py.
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
    return _pk.expected("UB-15", ocaml, ctx)
