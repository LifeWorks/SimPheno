"""Shared helper of the KaDE patched-oracle hooks (UB-142.py, UB-148.py, UB-11.py, UB-15.py, UB-135.py, UB-136.py, UB-137.py, UB-143.py, UB-46.py).

The expected Rust artifact of a case is the one written by the *combined*
patched OCaml KaDE: the oracle sources with the patch of every fixed KaDE UB
applied (dev/oracle/known_diffs/build_patched.sh). Layout of the
directory KNOWN_DIFFS_PATCHED_BIN (default: _build-ub/install/default/bin
under the repository root):

    KaDE              the combined patched oracle (named KaDE: the ODE files
                      quote the command line with the binary's name)
    PATCHES           the UB ids applied to it, one per line
    only/UB-<n>/KaDE  the oracle with UB-<n>.patch alone (attribution)

Rule (each hook UB-n calls expected(ub, ocaml, ctx)): the Rust artifact must
equal the combined oracle's artifact byte for byte (after the gate's mask),
and the difference is attributed to UB-n iff UB-n's patch alone changes this
artifact (only/UB-n/KaDE output != OCaml's). An artifact changed by several
fixes is attributed to the first of them in registry order (the gate's
label lists one UB per artifact; the case label lists all of them). When
PATCHES lists UB-n alone, the combined binary is UB-n's own and no only/
binary is needed. When PATCHES lists several UBs and only/UB-n/KaDE is
missing the hook explains nothing (strict), and without PATCHES at all (a
legacy single-fix directory) the combined binary is taken as UB-n's own.
In a gate that passes no ctx["rerun"] (kade_compare.py and kafuzz's KaDE
mode do), or without the combined binary, the hooks explain nothing.
"""
import os
import sys

_REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
_warned = set()


def _warn(key, msg):
    if key not in _warned:
        _warned.add(key)
        sys.stderr.write("known_diffs %s\n" % msg)


def bindir():
    return os.environ.get("KNOWN_DIFFS_PATCHED_BIN") or os.path.join(_REPO, "_build-ub", "install", "default", "bin")


def _exe(p):
    return p if os.path.isfile(p) and os.access(p, os.X_OK) else None


def patches(d):
    """the UB ids of the combined binary, None without a PATCHES file"""
    p = os.path.join(d, "PATCHES")
    if not os.path.isfile(p):
        return None
    with open(p) as fh:
        return [l.strip() for l in fh if l.strip() and not l.startswith("#")]


def expected(ub, ocaml, ctx):
    rerun = ctx.get("rerun")
    d = bindir()
    kade = _exe(os.path.join(d, "KaDE"))
    if kade is None:
        _warn(d, "%s: no patched OCaml KaDE in %s (set KNOWN_DIFFS_PATCHED_BIN)" % (ub, d))
    if rerun is None or kade is None:
        return None
    ubs = patches(d)
    if ubs is not None and ub not in ubs:
        _warn((d, ub), "%s: the patched OCaml KaDE in %s lacks %s (PATCHES: %s)" % (ub, d, ub, " ".join(ubs)))
        return None
    if ubs is None or ubs == [ub]:
        single = kade
    else:
        single = _exe(os.path.join(d, "only", ub, "KaDE"))
        if single is None:
            _warn((d, ub, "only"), "%s: no %s/only/%s/KaDE to attribute differences" % (ub, d, ub))
            return None
    art = ctx["artifact"]
    # attribution: UB-n's patch alone changes this artifact
    alone = rerun(single).get(art)
    if alone == ocaml:
        return None
    arts = rerun(kade)
    if art not in arts:
        return "@missing"
    return arts[art]
