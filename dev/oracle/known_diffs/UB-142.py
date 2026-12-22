"""UB-142 (KaDE, Alg_expr_extra.simplify): the expected Rust artifact is the
one written by an OCaml KaDE with the same fix (UB-142.patch).

The unfixed OCaml rewrites lose the original expression (`6*'k'/3` is
printed as `0`, `'k'/(1/3)` as `var(1)/3`), so the corrected output cannot
be recomputed from the OCaml bytes; instead the gate reruns the case with
the patched OCaml KaDE (ctx["rerun"], kade_compare.py) and the Rust
artifact must equal its artifact byte for byte (after the gate's mask).

The patched oracle: the OCaml sources with UB-142.patch applied, built with
`dune build core/odes/KaDE.exe` and copied as `KaDE` (the ODE files quote
the binary's name) into the directory KNOWN_DIFFS_PATCHED_BIN (default:
_build-ub/install/default/bin under the repository root); see UB-142.json.
Without it, or in a gate that passes no ctx["rerun"], the hook explains
nothing (the gate stays strict).
"""
import os
import sys

_REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
_warned = []


def _kade():
    d = os.environ.get("KNOWN_DIFFS_PATCHED_BIN") or os.path.join(_REPO, "_build-ub", "install", "default", "bin")
    # named KaDE: the ODE files quote the command line with the binary's name
    p = os.path.join(d, "KaDE")
    if os.path.isfile(p) and os.access(p, os.X_OK):
        return p
    if not _warned:
        _warned.append(1)
        sys.stderr.write("known_diffs UB-142: no patched OCaml KaDE in %s (set KNOWN_DIFFS_PATCHED_BIN)\n" % d)
    return None


def expected(ocaml, ctx):
    rerun = ctx.get("rerun")
    kade = _kade()
    if rerun is None or kade is None:
        return None
    arts = rerun(kade)
    art = ctx["artifact"]
    if art not in arts:
        return "@missing"
    exp = arts[art]
    # the fix changes this artifact: otherwise the difference is not UB-142's
    if exp == ocaml:
        return None
    return exp
