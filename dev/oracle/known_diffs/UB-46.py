"""UB-46 (SetMap.Map.remove_with_logs raised Failure on a missing key): the
expected Rust artifact is the one written by an OCaml KaDE with the same fix
(UB-46.patch: the Failure is logged and the map returned).

KaDE reaches the KaSa preprocessing through `--with-symmetries`: on a rule
whose preprocessing removes a missing key (preprocess.ml lines 1410, 1423),
the unfixed OCaml dies with `Fatal error: exception Failure("Try to remove an
association that is not defined in Map.remove")`, exit 2 and no ODE file, so
the corrected output cannot be recomputed from the OCaml bytes (kade_compare
fuzz 9810137, `--with-symmetries Forward`). The gate reruns the case with the
patched OCaml KaDE (ctx["rerun"]) and the Rust artifact must equal its
artifact byte for byte (after the gate's mask); the rule (expected = combined
oracle, attributed to UB-46 iff UB-46.patch alone changes the artifact) is in
patched_kade.py. Without it, or in a gate that passes no ctx["rerun"], the
hook explains nothing (the gate stays strict).
"""
import importlib.util
import os

_spec = importlib.util.spec_from_file_location(
    "known_diffs_patched_kade", os.path.join(os.path.dirname(os.path.abspath(__file__)), "patched_kade.py"))
_pk = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(_pk)


def expected(ocaml, ctx):
    return _pk.expected("UB-46", ocaml, ctx)
