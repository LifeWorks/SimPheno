#!/usr/bin/env python3
"""Whole-binary comparison of two KaSa binaries (Phase 8).

    python3 -I dev/oracle/kasa_compare.py --out DIR [--ocaml BIN] [--rust BIN]
        [--jobs N] [--timeout S] [--sources integration,examples,cli,fuzz]
        [--models FILE]... [--fuzz SEED0:N] [--strict-unported]

Each case runs both binaries in fresh, separate working directories and
compares the exit code, stdout, stderr and every file the run leaves
behind (paths and bytes). Masked on both sides, as the integration
Makefile's sed filter does: the "Analysis launched at ... on HOST" lines
are dropped and the version in "Kappa Static Analyzer (VERSION)" is
replaced (the two builds may describe different git states), so is the
time of --print-efficiency's "CPU time: T s."; the content
of profiling.html (timings) is not compared, only its existence.

--ocaml defaults to _build/install/default/bin/KaSa, or to the patched
KaSa of $KNOWN_DIFFS_PATCHED_BIN when its KASA_PATCHES file lists a fix
(docs/rust-rewrite/KNOWN_DIFFS.md, "Patched KaSa oracle"); the callers that
pass an OCaml stage oracle (kasa_reachability_oracle.sh) choose it the same
way (known_diffs/patched_bin.sh --kasa).

Case sources (--sources, default all four):
  integration  every "${KAPPABIN}"KaSa command of tests/integration/*/*/README,
               run in a copy of its test directory (symlinks), with
               --no-compute-reachability-analysis appended (Phase 8b: what
               the Rust KaSa ports; 8a appended --no-compute-influence-map too)
  examples     every examples/**/*.ka (syntax 4, or 3 when OCaml says the
               file does not parse in 4), option sets: default, --debugging-mode,
               --contact-map-format GEPHI, --no-unsafe-mode, the influence
               map in HTML and DIM, at accuracy Low, --debugging-mode at
               accuracy Low, the ODE and stochastic flows of information
               (with and without --debugging-mode), and
               --backdoor-dump-nbr-influences (all with the --no flags)
  cli          help, version, option errors, --reset-all, missing and
               malformed files
  fuzz         the model sets of --models FILE (lines "SYNTAX<TAB>FILES",
               see kasa_fuzz_models.py / kasa_models.py) and of --fuzz
               SEED0:N (generated into DIR/fuzz-models), option sets:
               default and --debugging-mode, plus one of the examples'
               extra sets in turn (model i gets extra set i mod k)
--option-sets NAMES keeps only these option sets of the examples / fuzz
cases (def, dbg, gephi, safe, html, dim, imlow, dbglow, flow, dbgflow,
bdinf, and the Phase 8d symmetry sets sym, symdbg, symcm, symdbgcm,
symlow: --compute-symmetries alone, with --debugging-mode, at contact map
accuracy Medium / High (with --debugging-mode) / Low without the
influence map; the fuzz cases get one of them in turn, as the extra
sets).
--extra-flags replaces the --no flags appended to every case
(default --no-compute-reachability-analysis; the Phase 8a runs used
"--no-compute-influence-map --no-compute-reachability-analysis",
--extra-flags= for everything).

A Rust run that says "KaSa (Rust): ... is not ported yet" is UNPORTED: a
failure, except for integration cases (unported options there, e.g.
--compute-potential-cycles, are listed but do not fail the run) unless
--strict-unported. An OCaml timeout skips the case (SKIP).

Writes DIR/results.jsonl (one line per case), DIR/summary.txt, and for each
difference DIR/diffs/CASE/{ocaml,rust}/ (the two working directories with
stdout/stderr/exit). Exit status 1 when a case differs (or is a failing
UNPORTED), 0 otherwise.
"""
import argparse
import json
import multiprocessing
import os
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import known_diffs  # noqa: E402
import golden  # noqa: E402

KD = known_diffs.load()
REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
INTEG = os.path.join(REPO, "tests", "integration")
NOFLAGS = ["--no-compute-reachability-analysis"]
UNPORTED = b"is not ported yet"

LAUNCH_RE = re.compile(rb"^.*Analysis launched at .*$\n?", re.M)
VERSION_RE = re.compile(rb"Kappa Static Analyzer \([^)\n]*\)")
CPU_RE = re.compile(rb"CPU time: [0-9.e+-]+ s\.")


def mask(b):
    b = LAUNCH_RE.sub(b"", b)
    b = CPU_RE.sub(b"CPU time: T s.", b)
    return VERSION_RE.sub(b"Kappa Static Analyzer (VERSION)", b)


# ---------------------------------------------------------------------------
# cases: dicts {"id", "src", "args", "cwd": None | (kind, test)}


def integration_cases(extra):
    cases = []
    for kind in sorted(os.listdir(INTEG)):
        kd = os.path.join(INTEG, kind)
        if not os.path.isdir(kd):
            continue
        for test in sorted(os.listdir(kd)):
            readme = os.path.join(kd, test, "README")
            if not os.path.isfile(readme):
                continue
            k = 0
            for line in open(readme, errors="replace"):
                m = re.match(r'\s*"\$\{KAPPABIN\}"KaSa\b(.*)$', line)
                if not m:
                    continue
                cmd = re.split(r"\|\|", m.group(1))[0]
                try:
                    args = shlex.split(cmd)
                except ValueError:
                    continue
                cases.append({"id": "integ-%s-%s-%d" % (kind, test, k), "src": "integration",
                              "args": args + extra, "cwd": [kind, test]})
                k += 1
    return cases


EXTRA_SETS = [
    ("html", ["--influence-map-format", "HTML"]),
    ("dim", ["--influence-map-format", "DIM"]),
    ("imlow", ["--influence-map-accuracy-level", "Low"]),
    ("dbglow", ["--debugging-mode", "--influence-map-accuracy-level", "Low"]),
    ("flow", ["--compute-ODE-flow-of-information", "--compute-stochastic-flow-of-information"]),
    ("dbgflow", ["--debugging-mode", "--compute-ODE-flow-of-information",
                 "--compute-stochastic-flow-of-information"]),
    ("bdinf", ["--backdoor-dump-nbr-influences"]),
]


# Phase 8d: the symmetries (KaSa has no rate-convention option: biochemist)
SYM_SETS = [
    ("sym", ["--compute-symmetries"]),
    ("symdbg", ["--compute-symmetries", "--debugging-mode"]),
    ("symcm", ["--compute-symmetries", "--contact-map-accuracy-level", "Medium"]),
    ("symdbgcm", ["--compute-symmetries", "--debugging-mode", "--contact-map-accuracy-level", "High"]),
    ("symlow", ["--compute-symmetries", "--contact-map-accuracy-level", "Low", "--no-compute-influence-map"]),
]


def option_sets(src, i=0):
    if src == "examples":
        return [("def", []), ("dbg", ["--debugging-mode"]), ("gephi", ["--contact-map-format", "GEPHI"]),
                ("safe", ["--no-unsafe-mode"])] + EXTRA_SETS + SYM_SETS
    return [("def", []), ("dbg", ["--debugging-mode"]), EXTRA_SETS[i % len(EXTRA_SETS)],
            SYM_SETS[i % len(SYM_SETS)]]


def model_cases(src, sets, extra, only=None):
    cases = []
    for i, (syn, files) in enumerate(sets):
        for name, opts in option_sets(src, i):
            if only is not None and name not in only:
                continue
            cases.append({"id": "%s-%05d-%s" % (src, i, name), "src": src,
                          "args": files + ["-syntax", syn] + opts + extra, "cwd": None,
                          "files": files, "syntax": syn})
    return cases


def cli_cases(scratch, extra):
    abc = os.path.join(INTEG, "kasa_preprocessing", "abc", "abc.ka")
    bad = os.path.join(scratch, "synerr.ka")
    dangling = os.path.join(scratch, "dangling.ka")
    with open(bad, "w") as f:
        f.write("%agent: A(x\n")
    with open(dangling, "w") as f:
        f.write("%agent: A(x)\n%init: 10 A(x[1])\nA(x[.]) -> A(x[.]) @ 1\n")
    l = [
        [], ["-h"], ["--help"], ["--version"], ["--expert"], ["--no-expert"], ["--expert", "-h"],
        ["--foo"], ["--influence-map-format", "FOO"], ["--contact-map-accuracy-level", "Bad"],
        ["-syntax"], ["-syntax", "5", abc] + extra, ["--reset-all"], ["--reset-all", abc],
        ["--reset-all", "--debugging-mode", abc], ["--reset-all", "--compute-contact-map", abc],
        ["--reset-all", "--compute-contact-map", "--contact-map-format", "GEPHI", abc],
        ["--reset-all", "--compute-contact-map", "--contact-map-format", "DIM", abc],
        ["--reset-all", "/nonexistent/file.ka"], ["/nonexistent/file.ka"] + extra,
        [bad] + extra, [bad, "--reset-all", "--compute-contact-map"],
        [dangling] + extra, [dangling, "--debugging-mode"] + extra, [dangling, "--no-unsafe-mode"] + extra,
        [dangling, "--no-unsafe-mode", "--debugging-mode"] + extra,
        [abc, "--no-compute-contact-map"] + extra, [abc, "--output-directory", "out2"] + extra,
        [abc, "--output-directory", "out3", "--output-contact-map", "cm"] + extra,
        [abc, "--output-contact-map-directory", "cmdir", "--output-contact-map", "cm.dot"] + extra,
        [abc, "--contact-map-accuracy-level", "Low"] + extra, [abc, "-syntax", "V4"] + extra,
        [abc, "-syntax", "3"] + extra, [abc, abc] + extra, [abc, "--print-efficiency"] + extra,
        [abc, "--debugging-mode", "--no-unsafe-mode"] + extra,
        ["--version", abc], ["-h", abc],
        # Phase 8b: influence map and flow options
        [abc, "--influence-map-format", "HTML"] + extra, [abc, "--influence-map-format", "DIM"] + extra,
        [abc, "--influence-map-format", "GEPHI"] + extra,
        [abc, "--influence-map-accuracy-level", "Low"] + extra,
        [abc, "--influence-map-accuracy-level", "Medium"] + extra,
        [abc, "--influence-map-accuracy-level", "Indirect"] + extra,
        [abc, "--output-influence-map", "im"] + extra,
        [abc, "--output-influence-map-directory", "imdir", "--output-influence-map", "im.dot"] + extra,
        [abc, "--output-directory", "out4", "--output-influence-map", "im"] + extra,
        [abc, "--no-compute-contact-map", "--influence-map-format", "HTML"] + extra,
        [abc, "--compute-ODE-flow-of-information"] + extra,
        [abc, "--compute-stochastic-flow-of-information", "--debugging-mode"] + extra,
        [abc, "--backdoor-dump-nbr-influences"] + extra,
        [abc, "--backdoor-dump-nbr-influences", "--backdoor-file", "bd.txt"] + extra,
        [abc, "--backdoor-dump-nbr-influences", "--influence-map-accuracy-level", "Low",
         "--backdoor-dump-nbr-rules"] + extra,
        [abc, "--debugging-mode", "--print-efficiency"] + extra,
        [dangling, "--influence-map-format", "DIM"] + extra,
        [dangling, "--debugging-mode", "--influence-map-accuracy-level", "Low"] + extra,
        ["--reset-all", "--compute-influence-map", abc],
        ["--reset-all", "--compute-influence-map", "--influence-map-format", "HTML", abc],
        ["--reset-all", "--compute-ODE-flow-of-information", "--debugging-mode", abc],
    ]
    return [{"id": "cli-%03d" % i, "src": "cli", "args": a, "cwd": None} for i, a in enumerate(l)]


def read_sets(path):
    sets = []
    for line in open(path):
        line = line.rstrip("\n")
        if line.strip():
            syn, files = line.split("\t", 1)
            sets.append((syn, files.split(" ")))
    return sets


# ---------------------------------------------------------------------------
# running


def setup_cwd(root, case):
    """The working directory of a case under root: fresh, or for an
    integration case a symlink copy of tests/integration where the test's
    directory is real (its files symlinked), so that relative paths such as
    ../../cflows/abc/abc.ka work and outputs land in root."""
    os.makedirs(root)
    if case["cwd"] is None:
        return root
    kind, test = case["cwd"]
    for k in os.listdir(INTEG):
        if k != kind:
            os.symlink(os.path.join(INTEG, k), os.path.join(root, k))
    kd = os.path.join(root, kind)
    os.makedirs(kd)
    for t in os.listdir(os.path.join(INTEG, kind)):
        if t != test:
            os.symlink(os.path.join(INTEG, kind, t), os.path.join(kd, t))
    td = os.path.join(kd, test)
    os.makedirs(td)
    src = os.path.join(INTEG, kind, test)
    for f in os.listdir(src):
        # the reference outputs are not inputs
        if f in ("output", "error.log", "LOG"):
            continue
        os.symlink(os.path.join(src, f), os.path.join(td, f))
    return td


def run_one(binary, cwd, args, timeout):
    try:
        p = subprocess.run([binary] + args, cwd=cwd, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                           timeout=timeout, preexec_fn=lambda: os.setpgrp())
        return p.returncode, p.stdout, p.stderr, False
    except subprocess.TimeoutExpired as e:
        return None, e.stdout or b"", e.stderr or b"", True


def produced(root):
    """{relative path: bytes} of the regular files under root (symlinks
    excluded)"""
    out = {}
    for d, dirs, files in os.walk(root):
        dirs[:] = [x for x in dirs if not os.path.islink(os.path.join(d, x))]
        for f in files:
            p = os.path.join(d, f)
            if os.path.islink(p):
                continue
            with open(p, "rb") as fh:
                out[os.path.relpath(p, root)] = fh.read()
    return out


def _golden():
    """the golden store (dev/oracle/golden.py; harness KASA_COMPARE_GOLDEN,
    default "kasa_compare"), None live"""
    return golden.store(os.environ.get("KASA_COMPARE_GOLDEN") or "kasa_compare")


def _input_key(cwd, args):
    """the files an OCaml run reads: [name, bytes] of every argument naming
    a file (relative to cwd or absolute)"""
    out = []
    for a in args:
        p = os.path.join(cwd, a)
        if os.path.isfile(p):
            out.append(golden.file_key(p, cwd if not os.path.isabs(a) else None))
    return out


def run_ocaml(cfg, case, root, cwd, args):
    """the OCaml run of a case: live, or recorded / replayed in golden mode
    (key: the case id, argv, the input files; value: exit, stdout, stderr,
    timeout and the files produced under root)"""
    G = _golden()
    if G is None:
        return run_one(cfg["ocaml"], cwd, args, cfg["timeout"])
    key = {"run": "KaSa", "case": case["id"], "args": args, "inputs": _input_key(cwd, args)}

    def live():
        code, out, err, to = run_one(cfg["ocaml"], cwd, args, cfg["timeout"])
        return {"code": code, "out": out, "err": err, "to": to, "files": produced(root)}
    v = golden.call(G, key, live, name=case["id"])
    if G.mode == "replay":
        for rel, b in v["files"].items():
            p = os.path.join(root, rel)
            os.makedirs(os.path.dirname(p), exist_ok=True)
            with open(p, "wb") as fh:
                fh.write(b)
    return v["code"], v["out"], v["err"], v["to"]


def compare_case(job):
    case, cfg = job
    base = tempfile.mkdtemp(prefix=case["id"][:40] + ".", dir=cfg["work"])
    res = {"id": case["id"], "src": case["src"], "args": case["args"]}
    sides = {}
    for side in ("ocaml", "rust"):
        root = os.path.join(base, side)
        cwd = setup_cwd(root, case)
        args = known_diffs.ocaml_argv(case["args"]) if side == "ocaml" else case["args"]
        if side == "ocaml":
            code, out, err, to = run_ocaml(cfg, case, root, cwd, args)
        else:
            code, out, err, to = run_one(cfg[side], cwd, args, cfg["timeout"])
        sides[side] = (root, cwd, code, out, err, to)
        if side == "ocaml" and to:
            res["verdict"] = "SKIP"
            res["why"] = "OCaml timeout"
            shutil.rmtree(base, ignore_errors=True)
            return res
    _, _, rcode, rout, rerr, rto = sides["rust"]
    if UNPORTED in rerr:
        res["verdict"] = "UNPORTED"
        res["why"] = rerr.decode("latin-1").strip()[:300]
        shutil.rmtree(base, ignore_errors=True)
        return res
    diffs = []
    items = []  # (label, artifact, ocaml, rust) for known_diffs
    o, r = sides["ocaml"], sides["rust"]
    # option alias substitution (known_diffs.ocaml_argv, e.g. UB-141): the
    # tools echo their command line, so map the substituted argv back
    _undo = known_diffs.ocaml_undo(case["args"])
    undo = lambda b: known_diffs.undo_bytes(_undo, b)  # noqa: E731
    o = (o[0], o[1], o[2], undo(o[3]), undo(o[4]), o[5])
    if rto:
        diffs.append("Rust timeout")
        items.append((diffs[-1], "timeout", None, None))
    if o[2] != r[2]:
        diffs.append("exit %s vs %s" % (o[2], r[2]))
        items.append((diffs[-1], "exit", str(o[2]).encode(), str(r[2]).encode()))
    if mask(o[3]) != mask(r[3]):
        diffs.append("stdout")
        items.append((diffs[-1], "stdout", mask(o[3]), mask(r[3])))
    if mask(o[4]) != mask(r[4]):
        diffs.append("stderr")
        items.append((diffs[-1], "stderr", mask(o[4]), mask(r[4])))
    fo, fr = produced(o[0]), produced(r[0])
    fo = {k: undo(v) for k, v in fo.items()}
    for p in sorted(set(fo) | set(fr)):
        if p not in fo or p not in fr:
            diffs.append("file %s only on the %s side" % (p, "OCaml" if p in fo else "Rust"))
            items.append((diffs[-1], "file " + p, mask(fo[p]) if p in fo else None, mask(fr[p]) if p in fr else None))
        elif os.path.basename(p) == "profiling.html":
            continue
        elif mask(fo[p]) != mask(fr[p]):
            diffs.append("file %s" % p)
            items.append((diffs[-1], "file " + p, mask(fo[p]), mask(fr[p])))
    known, bad = KD.explain_all("kasa_compare", case["id"], items, {"mask": mask, "args": case["args"],
                                                                     "ocaml_run": o[3] + b"\n" + o[4],
                                                                     "rust_run": r[3] + b"\n" + r[4]})
    if diffs and not bad:
        res["verdict"] = "KNOWN"
        res["known"] = known
        res["why"] = diffs
    elif diffs:
        if known:
            res["known"] = known
        res["verdict"] = "DIFF"
        res["why"] = diffs
        dd = os.path.join(cfg["out"], "diffs", case["id"])
        shutil.rmtree(dd, ignore_errors=True)
        os.makedirs(dd)
        for side in ("ocaml", "rust"):
            root, _, code, out, err, _ = sides[side]
            shutil.copytree(root, os.path.join(dd, side), symlinks=True)
            for n, b in (("STDOUT", out), ("STDERR", err), ("EXIT", str(code).encode())):
                with open(os.path.join(dd, side + "." + n), "wb") as fh:
                    fh.write(b)
        with open(os.path.join(dd, "cmd"), "w") as fh:
            fh.write("cd %s && KaSa %s\n" % (case["cwd"] and "/".join(case["cwd"]) or ".",
                                             " ".join(shlex.quote(a) for a in case["args"])))
    else:
        res["verdict"] = "SAME"
    shutil.rmtree(base, ignore_errors=True)
    return res


def ocaml_parses(binary, files, syn, work):
    """Does OCaml KaSa parse the files in syntax syn (exit 3 = syntax
    error)? (golden mode: recorded / replayed)"""
    G = _golden()
    if G is None:
        return ocaml_parses_live(binary, files, syn, work)
    key = {"run": "KaSa parses", "syntax": syn, "inputs": [golden.file_key(f, REPO) for f in files]}
    return golden.call(G, key, lambda: ocaml_parses_live(binary, files, syn, work))


def ocaml_parses_live(binary, files, syn, work):
    d = tempfile.mkdtemp(dir=work)
    try:
        p = subprocess.run([binary, "--reset-all", "--compute-contact-map", "-syntax", syn] + files, cwd=d,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120)
        return p.returncode != 3
    except subprocess.TimeoutExpired:
        return True
    finally:
        shutil.rmtree(d, ignore_errors=True)


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    # default: the patched KaSa of $KNOWN_DIFFS_PATCHED_BIN when its
    # KASA_PATCHES lists a fix (KNOWN_DIFFS.md, "Patched KaSa oracle")
    pk = known_diffs.patched_kasa_bin()
    ap.add_argument("--ocaml", default=os.path.join(pk, "KaSa") if pk else os.path.join(REPO, "_build/install/default/bin/KaSa"))
    ap.add_argument("--rust", default=os.path.join(REPO, "rust/target/release/KaSa"))
    ap.add_argument("--jobs", type=int, default=int(os.environ.get("JOBS", "4")))
    ap.add_argument("--timeout", type=int, default=300)
    ap.add_argument("--sources", default="integration,examples,cli,fuzz")
    ap.add_argument("--models", action="append", default=[])
    ap.add_argument("--fuzz", default=None)
    ap.add_argument("--extra-flags", default=" ".join(NOFLAGS))
    ap.add_argument("--strict-unported", action="store_true")
    ap.add_argument("--option-sets", default=None,
                    help="comma-separated option set names kept for the examples/fuzz cases (default: all)")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    work = os.environ.get("TMPDIR") or out
    work = tempfile.mkdtemp(prefix="kasa_compare.", dir=work)
    extra = a.extra_flags.split()
    only = None if a.option_sets is None else set(a.option_sets.split(","))
    srcs = a.sources.split(",")
    cases = []
    if "integration" in srcs:
        cases += integration_cases(extra)
    if "examples" in srcs:
        import glob
        sets = []
        for f in sorted(glob.glob(os.path.join(REPO, "examples/**/*.ka"), recursive=True)):
            syn = "4" if ocaml_parses(a.ocaml, [f], "4", work) else "3"
            sets.append((syn, [f]))
        cases += model_cases("examples", sets, extra, only)
    if "cli" in srcs:
        cases += cli_cases(work, extra)
    if "fuzz" in srcs:
        sets = []
        for m in a.models:
            sets += read_sets(m)
        if a.fuzz:
            s0, n = (int(x) for x in a.fuzz.split(":"))
            fd = os.path.join(out, "fuzz-models")
            shutil.rmtree(fd, ignore_errors=True)
            subprocess.run([sys.executable, "-I", os.path.join(REPO, "dev/oracle/kasa_fuzz_models.py"),
                            str(s0), str(n), fd], check=True)
            sets += read_sets(os.path.join(fd, "models.txt"))
        cases += model_cases("fuzz", sets, extra, only)
    cfg = {"ocaml": os.path.abspath(a.ocaml), "rust": os.path.abspath(a.rust), "timeout": a.timeout,
           "out": out, "work": work}
    shutil.rmtree(os.path.join(out, "diffs"), ignore_errors=True)
    counts = {}
    fails = []
    per_ub = {}
    with open(os.path.join(out, "results.jsonl"), "w") as rf, multiprocessing.Pool(a.jobs) as pool:
        for res in pool.imap_unordered(compare_case, [(c, cfg) for c in cases], chunksize=1):
            rf.write(json.dumps(res) + "\n")
            rf.flush()
            v = res["verdict"]
            counts[(res["src"], v)] = counts.get((res["src"], v), 0) + 1
            if v == "DIFF" or (v == "UNPORTED" and (a.strict_unported or res["src"] != "integration")):
                fails.append(res)
            if v == "KNOWN":
                for _, ub in res["known"]:
                    per_ub.setdefault(ub, set()).add(res["id"])
    shutil.rmtree(work, ignore_errors=True)
    lines = ["kasa_compare: %d cases, ocaml=%s rust=%s extra=%r" % (len(cases), cfg["ocaml"], cfg["rust"], extra)]
    for src in srcs:
        c = {v: n for (s, v), n in counts.items() if s == src}
        lines.append("  %-12s SAME %d  DIFF %d  UNPORTED %d  SKIP %d" % (
            src, c.get("SAME", 0), c.get("DIFF", 0), c.get("UNPORTED", 0), c.get("SKIP", 0))
            + ("  KNOWN %d" % c.get("KNOWN", 0) if KD else ""))
    lines += known_diffs.summary_lines(per_ub, KD, "kasa_compare")
    unp = sorted(set(json.loads(l)["why"] for l in open(os.path.join(out, "results.jsonl"))
                     if json.loads(l)["verdict"] == "UNPORTED"))
    if unp:
        lines.append("unported (Rust messages): " + " | ".join(unp[:20]))
    for f in sorted(fails, key=lambda r: r["id"])[:200]:
        lines.append("FAIL %s %s: %s" % (f["id"], f["verdict"], f.get("why")))
    lines.append("RESULT: %s" % ("FAIL (%d)" % len(fails) if fails else "OK"))
    text = "\n".join(lines) + "\n"
    with open(os.path.join(out, "summary.txt"), "w") as fh:
        fh.write(text)
    sys.stdout.write(text)
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
