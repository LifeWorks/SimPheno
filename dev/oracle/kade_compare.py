#!/usr/bin/env python3
"""Whole-binary comparison of two KaDE binaries (Phase 9).

    python3 -I dev/oracle/kade_compare.py --out DIR [--ocaml BIN] [--rust BIN]
        [--jobs N] [--timeout S] [--sources integration,examples,cli,fuzz]
        [--models FILE]... [--fuzz SEED0:N] [--option-sets NAMES]
        [--backends NAMES] [--matrix full|diag] [--mem-gb G]

Each case runs both binaries in fresh, separate working directories and
compares the exit code, stdout, stderr and every file the run leaves
behind (paths and bytes). Masked on both sides: the version in
"KaDE (VERSION)" (DV-2: the two builds may describe different git
states) and the time of --print-efficiency's "CPU time: T s.".

Case sources (--sources, default all four):
  integration  every "${KAPPABIN}"KaDE command of tests/integration/*/*/README
               (the kade and symmetries kinds), each run alone in a copy of
               its test directory (symlinks; an empty output/ directory)
  examples     every examples/**/*.ka (syntax 4, or 3 when OCaml KaSa says
               the file does not parse in 4) x backend x option set
  cli          help, version, option errors, wrong choices, missing and
               malformed files, an existing output file with and without
               batch mode, ...
  fuzz         the model sets of --models FILE (lines "SYNTAX<TAB>FILES",
               see kasa_fuzz_models.py) and of --fuzz SEED0:N (generated into
               DIR/fuzz-models)

Backends (--backends, default all): oct (the default, Octave), matlab,
mathematica, maple, sbml, dotnet.  Option sets (--option-sets, default
all): see VARIANTS below.  --matrix full runs every backend x every option
set on each model (default for examples; with --profile, the examples
slower than 5 s in OCaml get only the MEDIUM_SETS and those slower than
60 s or timing out only the HEAVY_SETS); diag (default for fuzz) runs
every backend with the default options plus, for model i, the option
sets i, i+7, i+13 (mod the number of sets) each with a rotating backend.

A run that exceeds --timeout (default 120 s), or that the OCaml side
ends with "Out of memory", skips the case (SKIP) when it is the OCaml run;
a Rust timeout or OOM is a difference. When a known_diffs hook takes the
expected artifacts from a patched OCaml KaDE whose run times out, a case
with unexplained differences is skipped (SKIP, "patched OCaml timeout"),
whether the Rust run timed out too or finished. Processes are run in their own
session under `prlimit --as` (--mem-gb, default 16) and killed by process
group on timeout.

The network oracle (dev/oracle/kade/oracle_kade_network.ml and its Rust
twin kade-network-oracle: KaDE up to network_from_compil, then a dump of
the network instead of the export) is compared with the same driver:
--ocaml _build/default/dev/oracle/kade/oracle_kade_network.exe
--rust rust/target/release/kade-network-oracle --kasa .../KaSa.

Writes DIR/results.jsonl (one line per case, with the two run times),
DIR/summary.txt, and for each difference DIR/diffs/CASE/{ocaml,rust}/.
Exit status 1 when a case differs, 0 otherwise.

Golden files (dev/oracle/golden.py, harness "kade"): with KAPPA_GOLDEN=SET
the OCaml runs are read from the golden set: the case's run (exit, stdout,
stderr, files), the reruns of the KaDE hooks (ctx["rerun"]: the combined
patched KaDE and the only/UB-n/KaDE binaries, recorded for every case where
the combined binary's output differs from the unpatched one) and the KaSa
syntax checks of the examples; the --fuzz models are the frozen ones of the
golden set (not regenerated), and KNOWN_DIFFS_PATCHED_BIN is replaced by the
recorded metadata (golden.stub_patched_bin). Absolute paths (the
repository, the scratch and output directories) are stored as @REPO@,
@WORK@, @OUT@. A case without a record is a DIFF ("no golden record").
KAPPA_GOLDEN_RECORD=STAGE records all of that from the live run.
"""
import argparse
import glob
import json
import multiprocessing
import os
import re
import shlex
import shutil
import signal
import subprocess
import sys
import tempfile
import time

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import known_diffs  # noqa: E402

KD = known_diffs.load()
GOLDEN = golden.mode()
if GOLDEN == "replay":
    # the hooks find the recorded PATCHES / only/UB-n there; their reruns are records
    # (unpatched flavour: no patched oracle)
    _stub = golden.stub_patched_bin()
    if _stub:
        os.environ["KNOWN_DIFFS_PATCHED_BIN"] = _stub
    else:
        os.environ.pop("KNOWN_DIFFS_PATCHED_BIN", None)
REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
INTEG = os.path.join(REPO, "tests", "integration")

VERSION_RE = re.compile(rb"KaDE \([^)\n]*\)")
CPU_RE = re.compile(rb"CPU time: [0-9.e+-]+ s\.")
OOM = (b"Out of memory", b"out of memory", b"memory allocation of", b"Cannot allocate memory")


def mask(b):
    b = CPU_RE.sub(b"CPU time: T s.", b)
    return VERSION_RE.sub(b"KaDE (VERSION)", b)


# golden: the absolute paths of this run (repository, scratch, output
# directories) <-> placeholders
ROOTS = []


def set_roots(**kw):
    ROOTS[:] = sorted(((k, os.path.abspath(v)) for k, v in kw.items()), key=lambda x: -len(x[1]))


def portable(x):
    if isinstance(x, bytes):
        for k, v in ROOTS:
            x = x.replace(os.fsencode(v), b"@" + k.encode() + b"@")
        return x
    if isinstance(x, str):
        for k, v in ROOTS:
            x = x.replace(v, "@" + k + "@")
        return x
    if isinstance(x, (list, tuple)):
        return type(x)(portable(y) for y in x)
    if isinstance(x, dict):
        return {portable(k): portable(v) for k, v in x.items()}
    return x


def localize(x):
    if isinstance(x, bytes):
        for k, v in ROOTS:
            x = x.replace(b"@" + k.encode() + b"@", os.fsencode(v))
        return x
    if isinstance(x, str):
        for k, v in ROOTS:
            x = x.replace("@" + k + "@", v)
        return x
    if isinstance(x, (list, tuple)):
        return type(x)(localize(y) for y in x)
    if isinstance(x, dict):
        return {localize(k): localize(v) for k, v in x.items()}
    return x


def case_key(case):
    return portable({"id": case["id"], "args": case["args"], "cwd": case["cwd"], "stdin": case.get("stdin", b""),
                     "pre": case.get("pre", {})})


BACKENDS = [
    ("oct", []),
    ("matlab", ["--ode-backend", "Matlab"]),
    ("mathematica", ["--ode-backend", "MATHEMATICA"]),
    ("maple", ["--ode-backend", "maple"]),
    ("sbml", ["--ode-backend", "SBML"]),
    ("dotnet", ["--ode-backend", "DOTNET"]),
]

VARIANTS = [
    ("def", []),
    ("kasim", ["--rate-convention", "KaSim"]),
    ("bioch", ["--rule-rate-convention", "Biochemist", "--reaction-rate-convention", "Biochemist"]),
    ("rrk", ["--reaction-rate-convention", "KaSim", "--rule-rate-convention", "KaSim"]),
    ("rrdiv", ["--rule-rate-convention", "Biochemist", "--reaction-rate-convention",
               "Divide_by_nbr_of_autos_in_lhs"]),
    ("occ", ["--count", "Occurrences"]),
    ("imocc", ["--internal-meaning", "Occurrences"]),
    ("occim", ["--count", "Occurrences", "--internal-meaning", "Occurrences"]),
    ("fwd", ["--with-symmetries", "Forward"]),
    ("bwd", ["--with-symmetries", "Backward"]),
    ("bwdocc", ["--with-symmetries", "Backward", "--count", "Occurrences", "--rate-convention", "KaSim"]),
    ("fwdbio", ["--with-symmetries", "Forward", "--rule-rate-convention", "Biochemist"]),
    ("showsym", ["--show-symmetries"]),
    ("symnodom", ["--with-symmetries", "Forward", "--show-symmetries", "--no-views-domain",
                  "--no-double-bonds-domain", "--no-site-across-bonds-domain"]),
    ("trunc", ["--truncate", "3"]),
    ("trunc6", ["--max-size-for-species", "6"]),
    ("smash", ["--smash-reactions"]),
    ("cprop", ["--constant-propagation"]),
    ("nojac", ["--no-compute-jacobian"]),
    ("nonneg", ["--nonnegative", "--show-time-advance"]),
    ("noreact", ["--no-show-reactions"]),
    ("csv", ["--csv-separator", ","]),
    ("time", ["-initial", "1", "-l", "5", "-p", "0.25", "--initial-step", "0.001", "--max-step", "0.5",
              "--relative-tolerance", "1e-6", "--absolute-tolerance", "1e-9"]),
    ("prefix", ["--output", "pre", "--output-plot", "plot.csv"]),
    ("eff", ["--print-efficiency", "-d", "outd"]),
    ("dbg", ["--debug"]),
    ("mix", ["--smash-reactions", "--constant-propagation", "--no-compute-jacobian", "--truncate", "4",
             "--count", "Occurrences"]),
]


def option_sets(src, i, matrix, backends, variants):
    if matrix == "full":
        return [(b + "-" + v, bo + vo) for b, bo in backends for v, vo in variants]
    out = [(b + "-def", bo) for b, bo in backends]
    nv = [x for x in variants if x[0] != "def"]
    if nv:
        for k, off in enumerate((0, 7, 13)):
            v, vo = nv[(i + off) % len(nv)]
            b, bo = backends[(i + k) % len(backends)]
            out.append((b + "-" + v, bo + vo))
    return out


# ---------------------------------------------------------------------------
# cases: dicts {"id", "src", "args", "cwd": None | (kind, test), "stdin",
# "pre": {file: bytes}}


def integration_cases():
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
                m = re.match(r'\s*"\$\{KAPPABIN\}"KaDE\b(.*)$', line)
                if not m:
                    continue
                cmd = re.split(r"\|\|", m.group(1))[0]
                try:
                    args = shlex.split(cmd)
                except ValueError:
                    continue
                cases.append({"id": "integ-%s-%s-%d" % (kind, test, k), "src": "integration",
                              "args": args, "cwd": [kind, test]})
                k += 1
    return cases


MEDIUM_SETS = ["def", "trunc", "bwd", "kasim", "smash", "occ"]
HEAVY_SETS = ["trunc"]


def read_profile(path):
    """{model path: OCaml seconds (None: timeout)} from lines
    "SECONDS<TAB>PATH" (PATH relative to the repository)"""
    prof = {}
    if path:
        for line in open(path):
            if line.strip() and not line.startswith("#"):
                t, f = line.rstrip("\n").split("\t", 1)
                prof[os.path.join(REPO, f)] = None if t == "timeout" else float(t)
    return prof


def model_cases(src, sets, matrix, backends, variants, profile=None, light=5.0, medium=60.0):
    """profile (examples): models slower than `light` seconds get only the
    MEDIUM_SETS, slower than `medium` (or timing out) only the HEAVY_SETS"""
    cases = []
    for i, (syn, files) in enumerate(sets):
        vs = variants
        if profile and files[0] in profile:
            t = profile[files[0]]
            if t is None or t > medium:
                vs = [v for v in variants if v[0] in HEAVY_SETS]
            elif t > light:
                vs = [v for v in variants if v[0] in MEDIUM_SETS]
        for name, opts in option_sets(src, i, matrix, backends, vs):
            cases.append({"id": "%s-%05d-%s" % (src, i, name), "src": src,
                          "args": files + ["-syntax", syn] + opts, "cwd": None})
    return cases


CLI_MODELS = {
    # bytes: Latin-1 labels and names (see the end of cli_cases)
    "latin1.ka": (b"%agent: A(x{u p})\n%agent: B(y)\n%var: 'v\xe9' |A(x{p})|\n%var: 'k\xff\xfe' 0.5\n"
                  b"'r\xe8gle' A(x{u}) -> A(x{p}) @ 1\nA(x{p}) -> A(x{u}) @ 'v\xe9'\n"
                  b"'li\xe9n' A(x[.]), B(y[.]) -> A(x[1]), B(y[1]) @ 'k\xff\xfe'\n"
                  b"%obs: '\xe9tat' |A(x{u})|\n%obs: 'AB\xa0' |A(x[1]), B(y[1])|\n%init: 10 A()\n%init: 5 B()\n"),
    "latin1bad.ka": b"%agent: A(x)\n%var: 'v\xe9' |B()|\n%init: 10 A()\n",
    "synerr.ka": "%agent: A(x\n",
    "dangling.ka": "%agent: A(x)\n%init: 10 A(x[1])\nA(x[.]) -> A(x[.]) @ 1\n",
    "unknown_agent.ka": "%agent: A(x)\nA(x[.]), B(y[.]) -> A(x[1]), B(y[1]) @ 1\n",
    "unknown_var.ka": "%agent: A(x)\nA(x[.]) -> @ 'k'\n%init: 10 A()\n",
    "dup_var.ka": "%var: 'k' 1\n%var: 'k' 2\n%agent: A(x)\nA(x[.]) -> @ 'k'\n",
    "empty.ka": "",
    "tokens.ka": "%agent: A(x)\n%token: t\n%init: 10 A()\n%init: 2.5 t\n"
                 "A(x[.]), A(x[.]) -> A(x[1]), A(x[1]) | 2 t @ 0.1\nA(x[1]), A(x[1]) -> A(x[.]), A(x[.]) @ 1\n"
                 "%obs: 'tok' |t|\n%obs: 'AA' |A(x[1]), A(x[1])|\n",
    "time.ka": "%agent: A(x)\n%var: 'k' 1 + [T]\n%init: 10 A()\nA(x[.]), A(x[.]) -> A(x[1]), A(x[1]) @ 'k'\n"
               "%obs: 'A' |A()|\n%obs: 't' [T]\n",
    "local.ka": "%agent: A(x,y)\n%init: 10 A()\nA(x[.]), A(y[.]) -> A(x[1]), A(y[1]) @ 1 {2}\n"
                "A(x[1]), A(y[1]) -> A(x[.]), A(y[.]) @ 1\n",
    "unbounded.ka": "%agent: A(x,y)\n%init: 10 A()\nA(x[.]), A(y[.]) -> A(x[1]), A(y[1]) @ 1\n",
    "abc3.ka": "%agent: A(x)\n%agent: B(x)\n%init: 10 A(x)\n%init: 10 B(x)\nA(x),B(x) -> A(x!1),B(x!1) @ 1\n",
    # UB-135: x/y not symmetric ('k' - 'o' vs 'k' + 'o'); UB-137: unnamed rules with a binding type y.B
    "ub135.ka": "%agent: A(x{u p}, y{u p})\n%var: 'k' 10\n%var: 'o' |A(x{p})| + |A(y{p})|\n"
                "A(x{u}) -> A(x{p}) @ 'k' - 'o'\nA(y{u}) -> A(y{p}) @ 'k' + 'o'\n%init: 1 A()\n",
    "ub137.ka": "%agent: A(x)\n%agent: B(a, b, c, y)\nA(x[y.B]) -> A(x[.]) @ 1\n%init: 10 A(x[1]), B(y[1])\n",
    "ub137b.ka": "%agent: A(x)\n%agent: B(y, z)\nA(x[y.B]) -> A(x[.]) @ 1\n%init: 10 A(x[1]), B(y[1])\n",
    # UB-143: two unary embeddings of one rule into one species (unpatched OCaml: edges.ml assertion);
    # ub143b: kafuzz KaDE round 2 case5020 (kade_models/ub143_case5020.ka), crashes with --truncate 3
    "ub143.ka": "%agent: A(x, y)\n%init: 10 A(x[.], y[1]), A(x[.], y[1])\n'ring' A(x[./1]), A(x[./1]) @ 1 {2}\n",
    "ub143b.ka": open(os.path.join(REPO, "dev", "oracle", "kade_models", "ub143_case5020.ka")).read(),
}


def cli_cases(scratch):
    abc = os.path.join(INTEG, "cflows", "abc", "abc.ka")
    sym = os.path.join(INTEG, "symmetries", "sym_alg", "sym_alg.ka")
    m = {}
    for n, t in CLI_MODELS.items():
        p = os.path.join(scratch, n)
        with open(p, "wb") as f:
            f.write(t if isinstance(t, bytes) else t.encode())
        m[n[:-3]] = p
    s4 = ["-syntax", "4"]
    l = [
        [], ["-h"], ["--help"], ["-help"], ["--version"], ["--version", abc], ["-h", abc], ["--expert", "-h"],
        ["--expert", "--help"], ["--no-expert", "-h"], ["--foo"], ["--foo", abc], ["-x", abc],
        ["--ode-backend"], ["--ode-backend", "FOO", abc], ["--ode-backend", "octave", abc],
        ["--ode-backend", "Sbml", abc], ["--ode-backend", "Dotnet", abc],
        ["--rate-convention", "bad", abc], ["--rule-rate-convention", "biobhemist", abc],
        ["--rule-rate-convention", "BIOCHEMIST", abc], ["--reaction-rate-convention", "Biochemist", abc],
        ["--reaction-rate-convention", "kasim", "--ode-backend", "SBML", abc],
        ["--reaction-rate-convention", "DIVIDE_BY_NBR_OF_AUTOS_IN_LHS", "--ode-backend", "DOTNET", abc],
        ["--count", "x", abc], ["--count", "OCCURRENCES", abc], ["--count", "instances", abc],
        ["--internal-meaning", "EMBEDDINGS", abc], ["--with-symmetries", "maybe", abc],
        ["--with-symmetries", "true", abc], ["--with-symmetries", "FALSE", abc],
        ["--with-symmetries", "TRUE", sym] + s4, ["--with-symmetries", "BACKWARD", "--show-symmetries", sym] + s4,
        ["--show-symmetries", sym] + s4, ["-syntax", "5", abc], ["-syntax"], ["-syntax", "3", abc],
        ["--truncate", "x", abc], ["--truncate", "", abc], ["--truncate", "-1", abc], ["--truncate", "0", abc],
        ["-l", "abc", abc], ["-l", "", abc], ["-l", "0", abc], ["-p", "0", abc], ["-initial", "2", "-l", "1", abc],
        ["-t", "5", abc], ["-o", "plot.csv", abc], ["--output-plot", "p.csv", abc], ["--data-file", "d.csv", abc],
        ["/nonexistent/file.ka"], [m["synerr"]], [m["dangling"]], [m["unknown_agent"]], [m["unknown_var"]],
        [m["dup_var"]], [m["empty"]], [m["tokens"]], [m["tokens"], "--ode-backend", "SBML"],
        [m["tokens"], "--ode-backend", "DOTNET"], [m["tokens"], "--ode-backend", "MATHEMATICA"],
        [m["time"]], [m["time"], "--ode-backend", "SBML"], [m["time"], "--ode-backend", "DOTNET"],
        [m["time"], "--ode-backend", "Maple"], [m["local"], "--truncate", "3"], [m["local"], "--ode-backend", "DOTNET", "--truncate", "3"],
        [m["unbounded"], "--truncate", "4"], [m["unbounded"], "--truncate", "4", "--ode-backend", "SBML"],
        [m["abc3"], "-syntax", "3"], [m["abc3"]], [abc, abc], ["-i", abc], ["-i", abc, abc],
        ["-d", "outdir", abc], ["-d", "out/nested", abc], [abc, "--output", "x"], ["--no-output", abc],
        ["--octave-output", "foo.m", abc], ["--no-octave-output", abc], ["--matlab-output", "mat.m", abc],
        ["--matlab-output", "mat.m", "--ode-backend", "matlab", abc],
        ["--maple-output", "m.mws", "--ode-backend", "maple", abc],
        ["--mathematica-output", "m.nb", "--ode-backend", "mathematica", abc],
        ["--dotnet-output", "n.net", "--ode-backend", "dotnet", abc],
        ["--sbml-output", "s.xml", "--ode-backend", "sbml", abc], ["--no-sbml-output", "--ode-backend", "sbml", abc],
        ["-mode", "batch", abc], ["-mode", "interactive", abc], ["-mode", "foo", abc],
        ["--csv-separator", "", abc], ["--csv-separator", ";", abc], ["--initial-step", "x", abc],
        ["--max-step", "0.1", abc], ["--relative-tolerance", "1e-5", "--absolute-tolerance", "1e-7", abc],
        ["--print-efficiency", abc], ["--debug", abc], ["--backtrace", abc], ["--gluttony", abc], ["--void", abc],
        ["--no-void", abc], ["-", abc], ["--", abc], [abc, "--propagate-constants"], [abc, "--no-show-reactions"],
        [abc, "--no-compute-jacobian", "--nonnegative", "--show-time-advance"],
        [abc, "--views-domain", "--double-bonds-domain", "--site-across-bonds-domain"],
        [m["ub135"], "--with-symmetries", "Forward", "--show-symmetries"],
        [m["ub135"], "--with-symmetries", "Backward", "--show-symmetries", "--debug"],
        [m["ub137"]], [m["ub137b"]], [m["ub137b"], "--ode-backend", "SBML"],
        [m["ub143"], "--truncate", "3"], [m["ub143"], "--truncate", "3", "--ode-backend", "DOTNET"],
        [m["ub143b"], "-syntax", "V4", "--rule-rate-convention", "Biochemist", "--no-site-across-bonds-domain",
         "--truncate", "3"],
    ]
    cases = [{"id": "cli-%03d" % i, "src": "cli", "args": a, "cwd": None} for i, a in enumerate(l)]
    # an existing output file: no batch mode -> question on stderr, the
    # answer on stdin
    n = len(cases)
    for k, (args, stdin) in enumerate([([abc], b""), ([abc], b"y\n"), ([abc], b"n\n"),
                                       ([abc, "-mode", "batch"], b""), ([abc, "--octave-output", "ode.m"], b"yes\n")]):
        cases.append({"id": "cli-%03d" % (n + k), "src": "cli", "args": args, "cwd": None, "stdin": stdin,
                      "pre": {"ode.m": b"old\n"}})
    # Latin-1 / non-UTF-8 bytes (OCaml strings are bytes) in labels,
    # variable and observable names, in the model's file name and in output
    # names (os.fsdecode: the bytes reach argv unchanged), in every backend
    lat = os.path.join(scratch, os.fsdecode(b"m\xe9\xff.ka"))
    with open(lat, "wb") as f:
        f.write(CLI_MODELS["latin1.ka"])
    n = len(cases)
    for k, args in enumerate([[m["latin1"]], [m["latin1"], "--ode-backend", "SBML"],
                              [m["latin1"], "--ode-backend", "DOTNET"], [m["latin1"], "--ode-backend", "MATHEMATICA"],
                              [m["latin1"], "--ode-backend", "MAPLE"], [m["latin1"], "--ode-backend", "MATLAB"],
                              [lat], [lat, "-d", os.fsdecode(b"o\xe9ut"), "--ode-backend", "SBML",
                                      "--sbml-output", os.fsdecode(b"s\xe9.xml")],
                              [m["latin1"], "-o", os.fsdecode(b"p\xe9.csv"), "--octave-output", os.fsdecode(b"o\xe9.m")],
                              [m["latin1bad"]], [os.fsdecode(b"/nonexistent/f\xe9\xff.ka")]]):
        cases.append({"id": "cli-%03d" % (n + k), "src": "cli", "args": args, "cwd": None})
    return cases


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
    directory is real (its files symlinked, an empty output/), so that
    relative paths such as ../../cflows/abc/abc.ka work and outputs land
    in root."""
    os.makedirs(root)
    if case["cwd"] is None:
        for f, b in case.get("pre", {}).items():
            with open(os.path.join(root, f), "wb") as fh:
                fh.write(b)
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
        if f in ("output", "error.log", "LOG"):
            continue
        os.symlink(os.path.join(src, f), os.path.join(td, f))
    os.makedirs(os.path.join(td, "output"))
    return td


def run_one(binary, cwd, args, timeout, stdin=b"", mem_gb=16):
    """(exit code | "timeout" | "oom", stdout, stderr, seconds)"""
    cmd = ["prlimit", "--as=%d" % int(mem_gb * 2 ** 30), binary] + args
    t0 = time.time()
    p = subprocess.Popen(cmd, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         start_new_session=True)
    try:
        out, err = p.communicate(stdin, timeout=timeout)
        st = p.returncode
    except subprocess.TimeoutExpired:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except OSError:
            pass
        out, err = p.communicate()
        st = "timeout"
    dt = time.time() - t0
    if st != "timeout" and any(x in err for x in OOM):
        st = "oom"
    return st, out, err, dt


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
        for x in dirs:
            out.setdefault(os.path.relpath(os.path.join(d, x), root) + "/", b"")
    return out


def diff_items(o, r):
    """o, r: (root, status, stdout, stderr, files); the list of differences as
    (label, artifact, ocaml bytes, rust bytes) (known_diffs.py)"""
    items = []
    if r[1] in ("timeout", "oom"):
        items.append(("Rust " + r[1], r[1], None, None))
    if o[1] != r[1]:
        items.append(("exit %s vs %s" % (o[1], r[1]), "exit", str(o[1]).encode(), str(r[1]).encode()))
    if mask(o[2]) != mask(r[2]):
        items.append(("stdout", "stdout", mask(o[2]), mask(r[2])))
    if mask(o[3]) != mask(r[3]):
        items.append(("stderr", "stderr", mask(o[3]), mask(r[3])))
    fo, fr = o[4], r[4]
    for p in sorted(set(fo) | set(fr)):
        if p not in fo or p not in fr:
            items.append(("file %s only on the %s side" % (p, "OCaml" if p in fo else "Rust"), "file " + p,
                          mask(fo[p]) if p in fo else None, mask(fr[p]) if p in fr else None))
        elif mask(fo[p]) != mask(fr[p]):
            items.append(("file %s" % p, "file " + p, mask(fo[p]), mask(fr[p])))
    return items


def diff_kinds(o, r):
    """o, r: (root, status, stdout, stderr, files); the list of differences"""
    return [x[0] for x in diff_items(o, r)]


def compare_case(job):
    case, cfg = job
    base = tempfile.mkdtemp(prefix=case["id"][:40] + ".", dir=cfg["work"])
    res = {"id": case["id"], "src": case["src"], "args": case["args"]}
    sides = {}
    G = golden.store("kade") if GOLDEN != "live" else None
    ck = case_key(case)
    for side in ("ocaml", "rust"):
        root = os.path.join(base, side)
        if side == "ocaml" and GOLDEN == "replay":
            try:
                st, out, err, files, dt = localize(G.get({"run": "ocaml", "case": ck}))
            except golden.Missing:
                res.update(verdict="DIFF", why=["no golden record"])
                shutil.rmtree(base, ignore_errors=True)
                return res
            res["t_" + side] = dt
            sides[side] = (None, st, out, err, files)
        else:
            cwd = setup_cwd(root, case)
            st, out, err, dt = run_one(cfg[side], cwd, case["args"], cfg["timeout"], case.get("stdin", b""),
                                       cfg["mem_gb"])
            res["t_" + side] = round(dt, 3)
            sides[side] = (root, st, out, err, produced(root))
            if side == "ocaml" and GOLDEN == "record":
                G.put({"run": "ocaml", "case": ck}, portable((st, out, err, sides[side][4], round(dt, 3))),
                      case["id"])
        if side == "ocaml" and st in ("timeout", "oom"):
            res["verdict"] = "SKIP"
            res["why"] = "OCaml " + st
            shutil.rmtree(base, ignore_errors=True)
            return res
    res["status"] = sides["ocaml"][1]
    items = diff_items(sides["ocaml"], sides["rust"])
    diffs = [x[0] for x in items]
    reruns = {}

    def rerun_live(binary):
        root = os.path.join(base, "rerun%d" % len(reruns))
        cwd = setup_cwd(root, case)
        st, out, err, _ = run_one(binary, cwd, case["args"], cfg["timeout"], case.get("stdin", b""),
                                  cfg["mem_gb"])
        arts = {"exit": str(st).encode(), "stdout": mask(out), "stderr": mask(err)}
        for p, b in produced(root).items():
            arts["file " + p] = mask(b)
        return arts

    def role(binary):
        """a patched binary as recorded: its path under KNOWN_DIFFS_PATCHED_BIN"""
        pb = os.environ.get("KNOWN_DIFFS_PATCHED_BIN") or ""
        return os.path.relpath(os.path.abspath(binary), os.path.abspath(pb)) if pb else os.path.abspath(binary)

    def rerun(binary):
        """the masked artifacts of a run of another KaDE (a patched OCaml
        oracle, for known_diffs hooks) on this case, in the same setup:
        {"exit": .., "stdout": .., "stderr": .., "file P": ..}"""
        if binary not in reruns:
            if GOLDEN == "replay":
                try:
                    reruns[binary] = localize(G.get({"run": "rerun", "role": role(binary), "case": ck}))
                except golden.Missing:
                    # not recorded: the combined binary's output equals the
                    # unpatched one (record_reruns); explains nothing
                    reruns[binary] = {"exit": b"golden-missing"}
            else:
                reruns[binary] = rerun_live(binary)
                if GOLDEN == "record":
                    G.put({"run": "rerun", "role": role(binary), "case": ck}, portable(reruns[binary]))
        return reruns[binary]

    if GOLDEN == "record" and sides["ocaml"][1] not in ("timeout", "oom"):
        # the reruns a later replay may need, whatever the Rust output: the
        # combined patched KaDE always, the only/UB-n binaries when the
        # combined one differs from the unpatched OCaml run
        pb = os.environ.get("KNOWN_DIFFS_PATCHED_BIN") or ""
        comb = os.path.join(pb, "KaDE")
        if pb and os.access(comb, os.X_OK):
            o = sides["ocaml"]
            unp = {"exit": str(o[1]).encode(), "stdout": mask(o[2]), "stderr": mask(o[3])}
            for p, b in o[4].items():
                unp["file " + p] = mask(b)
            if rerun(comb) != unp:
                od = os.path.join(pb, "only")
                for u in sorted(os.listdir(od)) if os.path.isdir(od) else []:
                    if os.access(os.path.join(od, u, "KaDE"), os.X_OK):
                        rerun(os.path.join(od, u, "KaDE"))

    known, bad = KD.explain_all("kade_compare", case["id"], items,
                                {"mask": mask, "args": case["args"], "rerun": rerun,
                                 # whole runs, for when_ocaml_run / unless_rust_run rules (UB-140: OCaml-only stack overflow)
                                 "ocaml_run": sides["ocaml"][2] + b"\n" + sides["ocaml"][3],
                                 "rust_run": sides["rust"][2] + b"\n" + sides["rust"][3]})
    if bad and any(a.get("exit") == b"timeout" for a in reruns.values()):
        # the expected artifacts are a patched OCaml KaDE's (a known_diffs
        # hook) and that run timed out (e.g. UB-15, UB-143: the unpatched
        # OCaml stopped at once; the Rust run timed out too, or finished in
        # less time than the patched OCaml): as for an OCaml timeout
        res["verdict"] = "SKIP"
        res["why"] = "patched OCaml timeout (%s)" % ", ".join(sorted({u for _, u in known}))
        shutil.rmtree(base, ignore_errors=True)
        return res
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
            root, code, out, err, files = sides[side]
            if root is not None:
                shutil.copytree(root, os.path.join(dd, side), symlinks=True)
            else:  # golden replay: the recorded files
                for p, b in files.items():
                    q = os.path.join(dd, side, p)
                    if p.endswith("/"):
                        os.makedirs(q, exist_ok=True)
                        continue
                    os.makedirs(os.path.dirname(q), exist_ok=True)
                    with open(q, "wb") as fh:
                        fh.write(b)
            for n, b in (("STDOUT", out), ("STDERR", err), ("EXIT", str(code).encode())):
                with open(os.path.join(dd, side + "." + n), "wb") as fh:
                    fh.write(b)
        with open(os.path.join(dd, "cmd"), "w", errors="surrogateescape") as fh:  # non-UTF-8 file names
            fh.write("cd %s && KaDE %s\n" % (case["cwd"] and "/".join(case["cwd"]) or ".",
                                             " ".join(shlex.quote(a) for a in case["args"])))
    else:
        res["verdict"] = "SAME"
    shutil.rmtree(base, ignore_errors=True)
    return res


def ocaml_parses(kasa, files, syn, work):
    """Does OCaml KaSa parse the files in syntax syn (exit 3 = syntax
    error)? (golden: recorded, keyed by the files' names and bytes)"""
    G = golden.store("kade") if GOLDEN != "live" else None
    k = {"run": "kasa-parses", "syntax": syn, "files": [golden.file_key(f, REPO) for f in files]}
    return golden.call(G, k, lambda: ocaml_parses_live(kasa, files, syn, work))


def ocaml_parses_live(kasa, files, syn, work):
    d = tempfile.mkdtemp(dir=work)
    try:
        p = subprocess.run([kasa, "--reset-all", "--compute-contact-map", "-syntax", syn] + files, cwd=d,
                           stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120, start_new_session=True)
        return p.returncode != 3
    except subprocess.TimeoutExpired:
        return True
    finally:
        shutil.rmtree(d, ignore_errors=True)


def pick(table, names):
    if names is None:
        return table
    keep = names.split(",")
    unknown = [n for n in keep if n not in dict(table)]
    if unknown:
        sys.exit("unknown name(s): %s" % ",".join(unknown))
    return [x for x in table if x[0] in keep]


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--ocaml", default=os.path.join(REPO, "_build/install/default/bin/KaDE"))
    ap.add_argument("--rust", default=os.path.join(REPO, "rust/target/release/KaDE"))
    ap.add_argument("--kasa", default=None, help="OCaml KaSa for the syntax check (default: next to --ocaml)")
    ap.add_argument("--jobs", type=int, default=int(os.environ.get("JOBS", "4")))
    ap.add_argument("--timeout", type=float, default=120)
    ap.add_argument("--mem-gb", type=float, default=16)
    ap.add_argument("--sources", default="integration,examples,cli,fuzz")
    ap.add_argument("--models", action="append", default=[])
    ap.add_argument("--fuzz", default=None)
    ap.add_argument("--option-sets", default=None)
    ap.add_argument("--backends", default=None)
    ap.add_argument("--matrix", default=None, help="full|diag (default: full for examples, diag for fuzz)")
    ap.add_argument("--examples-glob", default="examples/**/*.ka")
    ap.add_argument("--profile", default=os.path.join(REPO, "dev/oracle/kade_examples_profile.txt"),
                    help="OCaml KaDE time per example (see read_profile); empty: every model gets every set")
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    work = tempfile.mkdtemp(prefix="kade_compare.", dir=os.environ.get("TMPDIR") or out)
    set_roots(REPO=REPO, OUT=out, WORK=work)
    backends = pick(BACKENDS, a.backends)
    variants = pick(VARIANTS, a.option_sets)
    kasa = a.kasa or os.path.join(os.path.dirname(os.path.abspath(a.ocaml)), "KaSa")
    srcs = a.sources.split(",")
    cases = []
    if "integration" in srcs:
        cases += integration_cases()
    if "examples" in srcs:
        sets = []
        for f in sorted(glob.glob(os.path.join(REPO, a.examples_glob), recursive=True)):
            syn = "4" if ocaml_parses(kasa, [f], "4", work) else "3"
            sets.append((syn, [f]))
        prof = read_profile(a.profile) if a.profile and os.path.exists(a.profile) else None
        cases += model_cases("examples", sets, a.matrix or "full", backends, variants, prof)
    if "cli" in srcs:
        cases += cli_cases(work)
    if "fuzz" in srcs:
        sets = []
        for m in a.models:
            sets += read_sets(m)
        if a.fuzz:
            s0, n = (int(x) for x in a.fuzz.split(":"))
            fd = os.path.join(out, "fuzz-models")
            shutil.rmtree(fd, ignore_errors=True)
            frozen = "fuzz-models-%d-%d" % (s0, n)
            if GOLDEN == "replay":
                # the frozen corpus of the golden set, not regenerated
                src = golden.store("kade").files(frozen)
                if not os.path.isdir(src):
                    sys.exit("golden: no frozen fuzz models %s" % frozen)
                shutil.copytree(src, fd)
            else:
                subprocess.run([sys.executable, "-I", os.path.join(REPO, "dev/oracle/kasa_fuzz_models.py"),
                                str(s0), str(n), fd], check=True)
            if GOLDEN == "record":
                g = golden.store("kade").files(frozen)
                shutil.rmtree(g, ignore_errors=True)
                shutil.copytree(fd, g)
            # models.txt: absolute paths (live) or names relative to fd (frozen copy)
            with open(os.path.join(fd, "models.txt")) as fh:
                lines = [l.rstrip("\n").split("\t", 1) for l in fh if l.strip()]
            with open(os.path.join(fd, "models.txt"), "w") as fh:
                for syn, f in lines:
                    fh.write("%s\t%s\n" % (syn, os.path.join(fd, os.path.basename(f))))
            if GOLDEN == "record":
                with open(os.path.join(g, "models.txt"), "w") as fh:
                    for syn, f in lines:
                        fh.write("%s\t%s\n" % (syn, os.path.basename(f)))
            sets += read_sets(os.path.join(fd, "models.txt"))
        cases += model_cases("fuzz", sets, a.matrix or "diag", backends, variants)
    cfg = {"ocaml": os.path.abspath(a.ocaml), "rust": os.path.abspath(a.rust), "timeout": a.timeout,
           "out": out, "work": work, "mem_gb": a.mem_gb}
    shutil.rmtree(os.path.join(out, "diffs"), ignore_errors=True)
    counts = {}
    fails = []
    per_ub = {}
    t0 = time.time()
    with open(os.path.join(out, "results.jsonl"), "w") as rf, multiprocessing.Pool(a.jobs) as pool:
        for res in pool.imap_unordered(compare_case, [(c, cfg) for c in cases], chunksize=1):
            rf.write(json.dumps(res) + "\n")
            rf.flush()
            v = res["verdict"]
            counts[(res["src"], v)] = counts.get((res["src"], v), 0) + 1
            if v == "DIFF":
                fails.append(res)
            if v == "KNOWN":
                for _, ub in res["known"]:
                    per_ub.setdefault(ub, set()).add(res["id"])
    shutil.rmtree(work, ignore_errors=True)
    lines = ["kade_compare: %d cases, %.0f s, ocaml=%s rust=%s" % (len(cases), time.time() - t0, cfg["ocaml"],
                                                                  cfg["rust"])]
    for src in srcs:
        c = {v: n for (s, v), n in counts.items() if s == src}
        lines.append("  %-12s SAME %d  DIFF %d  SKIP %d" % (src, c.get("SAME", 0), c.get("DIFF", 0),
                                                            c.get("SKIP", 0))
                     + ("  KNOWN %d" % c.get("KNOWN", 0) if KD else ""))
    lines += known_diffs.summary_lines(per_ub, KD, "kade_compare")
    if GOLDEN != "live":
        lines.append("golden %s: %s (flavour %s)" % (GOLDEN, golden.store("kade").root, golden.flavour()))
        if GOLDEN == "record":
            golden.record_patched_bin_meta()
            golden.provenance_to(golden.store("kade").root)
    for f in sorted(fails, key=lambda r: r["id"])[:200]:
        lines.append("FAIL %s: %s" % (f["id"], f.get("why")))
    lines.append("RESULT: %s" % ("FAIL (%d)" % len(fails) if fails else "OK"))
    text = "\n".join(lines) + "\n"
    with open(os.path.join(out, "summary.txt"), "w", errors="surrogateescape") as fh:
        fh.write(text)
    sys.stdout.flush()
    sys.stdout.buffer.write(text.encode("utf-8", "surrogateescape"))  # non-UTF-8 file names in FAIL lines
    sys.stdout.flush()
    return 1 if fails else 0


if __name__ == "__main__":
    sys.exit(main())
