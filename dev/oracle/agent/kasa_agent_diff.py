#!/usr/bin/env python3
"""Differential test of the Rust KaSaAgent against OCaml's (Phase 8d).

usage: kasa_agent_diff.py --ocaml OCAML_KaSaAgent --rust RUST_KaSaAgent
           --ast OCAML_oracle_kasa_ast.exe --out OUTDIR
           [--sources integration,examples,fuzz] [--fuzz SEED0:N]
           [--streams K] [--seed S] [--jobs J] [--timeout SECONDS]

Each model (the KaSa/KaSim/KaDE models of tests/integration, examples/**,
and kafuzz random models) is turned into the AST JSON an INIT request
carries (oracle_kasa_ast.exe). K random message streams per model (seeded:
the same streams every run) are sent to both agents on stdin; stdout
(every response, byte for byte), stderr and the exit code must be equal.
A stream holds requests before the first INIT, INITs of the model (and
of other models, and broken ASTs), every request kind of kasa_mpi.ml with
valid and invalid arguments (accuracy levels, radii, origins), invalid
requests and malformed messages; a request that makes OCaml's agent die
(an exception escaping Lwt_main.run) ends the stream on both sides.
Fixed command-line cases (help, bad options, delimiters) run once.

Run with `python3 -I`. Timeouts kill the agent by its PID; a stream where
OCaml times out is SKIP. Prints per-source SAME/DIFF/SKIP and RESULT.

Golden files (dev/oracle/golden.py, harness "kasa_agent"): with
KAPPA_GOLDEN=SET the ASTs (oracle_kasa_ast.exe, keyed by the model's name,
syntax and bytes) and the OCaml agent's answers (keyed by the stream and the
arguments) come from the golden set, the fuzz models are the frozen ones of
the set, and --ocaml/--ast are not used. A stream without a record is a
DIFF. KAPPA_GOLDEN_RECORD=STAGE records them from the live run.
"""
import argparse
import json
import os
import random
import subprocess
import sys
import tempfile
import threading
from concurrent.futures import ThreadPoolExecutor

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", ".."))
sys.path.insert(0, os.path.join(REPO, "dev", "fuzz"))
sys.path.insert(0, os.path.join(REPO, "dev", "oracle"))
import golden  # noqa: E402
GOLDEN = golden.mode()
G = golden.store("kasa_agent")
D = b"\x1e"
LOCK = threading.Lock()

ACC = ["low", "medium", "high", "full"]
PLAIN = ["INFLUENCE_MAP_ORIGINAL_NODE", "INFLUENCE_MAP_NODES_LOCATION", "DEAD_RULES", "DEAD_AGENTS",
         "CONDITIONALLY_DEAD_RULES", "CONDITIONALLY_DEAD_AGENTS", "NON_WEAKLY_REVERSIBLE_TRANSITIONS",
         "CONSTRAINTS", "CONTACT_MAP", "INFLUENCE_MAP", "INFLUENCE_MAP_ALL_NODES", "POLYMERS"]


def listing(src):
    """the lines of dev/oracle/kasa_models.py SRC"""
    import contextlib
    import io
    sys.path.insert(0, os.path.join(REPO, "dev", "oracle"))
    import kasa_models  # noqa: E402
    buf = io.StringIO()
    with contextlib.redirect_stdout(buf):
        getattr(kasa_models, src)()
    return [x for x in buf.getvalue().splitlines() if x]


def models(sources, fuzz, out):
    """[(src, name, syntax, files)]"""
    res = []
    for src in ("integration", "examples"):
        if src not in sources:
            continue
        for line in listing(src):
            syn, files = line.split("\t")
            files = files.split(" ")
            res.append((src, " ".join(os.path.relpath(f, REPO) for f in files), syn, files))
    if "fuzz" in sources and fuzz:
        import kafuzz  # noqa: E402
        s0, n = (int(x) for x in fuzz.split(":"))
        d = os.path.join(out, "fuzzmodels")
        os.makedirs(d, exist_ok=True)
        frozen = G.files("fuzzmodels-%d-%d" % (s0, n)) if G else None
        if GOLDEN == "record":
            os.makedirs(frozen, exist_ok=True)
        for s in range(s0, s0 + n):
            p = os.path.join(d, "case%d.ka" % s)
            if GOLDEN == "replay":
                # the frozen corpus: SYNTAX on the first line, then the model
                with open(os.path.join(frozen, "case%d.ka" % s)) as f:
                    syn, text = f.read().split("\n", 1)
            else:
                text, syn, _ = kafuzz.generate(s, None)
            if GOLDEN == "record":
                with open(os.path.join(frozen, "case%d.ka" % s), "w") as f:
                    f.write("%s\n%s" % (syn, text))
            with open(p, "w") as f:
                f.write(text)
            res.append(("fuzz", "case%d" % s, str(syn), [p]))
    return res


def ast_of(ast_exe, syn, files, work, timeout, name=None):
    """the AST JSON (bytes) of a model, or None if OCaml does not parse it
    (golden: keyed by the model's name, syntax and bytes)"""
    k = {"run": "ast", "name": name, "syntax": syn, "files": [golden.file_key(f)[1] for f in files]}
    return golden.call(G, k, lambda: ast_of_live(ast_exe, syn, files, work, timeout))


def ast_of_live(ast_exe, syn, files, work, timeout):
    try:
        r = subprocess.run([ast_exe, syn] + files, cwd=work, stdout=subprocess.PIPE,
                           stderr=subprocess.PIPE, timeout=timeout)
    except subprocess.TimeoutExpired:
        return None
    # the parser's log lines come first: the AST is the last line
    last = r.stdout.rsplit(b"\n", 1)[-1]
    if r.returncode != 0 or not last.startswith(b"{"):
        return None
    try:
        json.loads(last)
    except ValueError:
        return None
    return last


def mutate_ast(r, ast):
    """a broken AST (compil_of_json must fail the same way)"""
    j = json.loads(ast)
    keys = list(j.keys()) if isinstance(j, dict) else []
    k = r.choice(keys) if keys else None
    choice = r.randrange(6)
    if choice == 0 and k:
        del j[k]
    elif choice == 1 and k:
        j[k] = r.choice([None, 3, "x", {}, [1], True])
    elif choice == 2 and k and isinstance(j[k], list) and j[k]:
        i = r.randrange(len(j[k]))
        j[k][i] = r.choice([None, 3, "x", {}, [], [[]], {"val": 1}])
    elif choice == 3:
        return r.choice([b"null", b"3", b"[]", b'"x"', b"{}", b'{"filenames":[]}'])
    elif choice == 4 and k:
        j["extra_field"] = 1
    else:
        return ast.replace(b'"val"', b'"vaal"', 1)
    return json.dumps(j, separators=(",", ":")).encode()


def node(r, n):
    k = r.randrange(-1, n + 3)
    x = r.random()
    if x < 0.4:
        return {"rule": k}
    if x < 0.7:
        return {"variable": k}
    if x < 0.97:
        return None
    return r.choice([{"foo": 1}, {"rule": "x"}, 3, {"rule": 1, "variable": 2}])


def acc(r):
    x = r.random()
    if x < 0.98:
        return r.choice(ACC)
    return r.choice(["LOW", "bogus", 1, None])


def radius(r):
    x = r.random()
    if x < 0.4:
        return None
    if x < 0.98:
        return r.randrange(-1, 5)
    return r.choice(["x", 1.5])


def total(r):
    return r.randrange(0, 7) if r.random() < 0.98 else r.choice([None, "3"])


def request(r, n):
    """a random request (`data`)"""
    k = r.randrange(24)
    if k == 0:
        return ["CONTACT_MAP", acc(r)]
    if k == 1:
        return ["INFLUENCE_MAP", acc(r)]
    if k in (2, 3):
        return ["INFLUENCE_MAP", acc(r), radius(r), radius(r), total(r), node(r, n)]
    if k == 4:
        return ["INFLUENCE_MAP", radius(r), radius(r), total(r), node(r, n)]
    if k in (5, 6):
        return [r.choice(["INFLUENCE_MAP_NEXT_NODE", "INFLUENCE_MAP_PREVIOUS_NODE"]), node(r, n)]
    if k == 7:
        return ["INFLUENCE_MAP_ALL_NODES", acc(r)]
    if k == 8:
        return ["POLYMERS", acc(r)]
    if k == 9:
        return ["POLYMERS", acc(r), acc(r)]
    if k == 10:
        # invalid requests (answered with an ERROR)
        return r.choice([["FOO"], 3, {"a": 1}, ["CONTACT_MAP", "low", 1], [], [3], "INIT",
                         ["INFLUENCE_MAP", "low", 1, 2], ["DEAD_RULES", 1], None, ["POLYMERS", "low", "low", "low"],
                         "contact_map", ["INFLUENCE_MAP_NEXT_NODE"]])
    name = r.choice(PLAIN)
    return name if r.random() < 0.5 else [name]


def malformed(r):
    return r.choice([b"", b" ", b"x", b"{", b"null", b"[]", b'{"id":1}', b'{"data":"DEAD_RULES"}',
                     b'{"id":"1","data":"DEAD_RULES"}', b'{"id":1,"data":"DEAD_RULES","x":2}',
                     b'{"id":1.5,"data":"DEAD_RULES"}', b'{"id":1,"data":"DEAD_RULES"} junk',
                     b'{"id":99999999999999999999,"data":"DEAD_RULES"}', b'{"id":1,"data":"\xff\xfe"}',
                     b'{"data":"CONTACT_MAP","id":7}', b'  {"id" : 2 , "data" : [ "CONTACT_MAP" ] }  ',
                     b'/* c */{"id":3,"data":"DEAD_AGENTS"}', b'{"id":1,"data":"a\\u00e9\\n"}'])


def stream(r, ast, others, n):
    msgs = []
    mid = [0]

    def msg(data):
        mid[0] += r.choice([1, 1, 1, 2, -5]) if r.random() < 0.05 else 1
        return b'{"id":%d,"data":%s}' % (mid[0], json.dumps(data, separators=(",", ":")).encode())

    def init(a):
        mid[0] += 1
        return b'{"id":%d,"data":["INIT",%s]}' % (mid[0], a)

    # before INIT: the empty model
    for _ in range(r.randrange(0, 3)):
        msgs.append(msg(request(r, 2)))
    msgs.append(init(ast))
    for _ in range(r.randrange(4, 16)):
        x = r.random()
        if x < 0.04:
            msgs.append(malformed(r))
        elif x < 0.06:
            msgs.append(init(mutate_ast(r, ast)))
        elif x < 0.08 and others:
            msgs.append(init(r.choice(others)))
        elif x < 0.09:
            msgs.append(init(ast))
        else:
            msgs.append(msg(request(r, n)))
    return D.join(msgs) + D


def run_ocaml(binary, data, timeout, work, args=()):
    """run() of the OCaml agent (golden: keyed by the input and arguments;
    the binary's path is masked in stderr)"""
    k = {"run": "agent", "stdin": data, "args": list(args), "timeout": timeout}
    return golden.call(G, k, lambda: run(binary, data, timeout, work, args))


def run(binary, data, timeout, work, args=()):
    with tempfile.TemporaryFile(dir=work) as f:
        f.write(data)
        f.seek(0)
        p = subprocess.Popen([binary] + list(args), stdin=f, stdout=subprocess.PIPE, stderr=subprocess.PIPE, cwd=work)
        try:
            out, err = p.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            p.kill()  # by PID
            p.communicate()
            return None
        # the program name (Arg's usage messages)
        return (p.returncode, out, err.replace(os.fsencode(binary), b"AGENT"))


def size_of(ast):
    """a guess of the number of rules + variables (origin ids)"""
    try:
        j = json.loads(ast)
        return len(j.get("rules", [])) + len(j.get("variables", []))
    except (ValueError, AttributeError):
        return 4


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--ocaml", required=True)
    ap.add_argument("--rust", required=True)
    ap.add_argument("--ast", required=True)
    ap.add_argument("--out", required=True)
    ap.add_argument("--sources", default="integration,examples,fuzz")
    ap.add_argument("--fuzz", default=None)
    ap.add_argument("--streams", type=int, default=3)
    ap.add_argument("--seed", type=int, default=0)
    ap.add_argument("--jobs", type=int, default=int(os.environ.get("JOBS", "4")))
    ap.add_argument("--timeout", type=int, default=120)
    a = ap.parse_args()
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    work = tempfile.mkdtemp(prefix="kasa-agent-", dir=out)
    ms = models(a.sources.split(","), a.fuzz, out)
    asts = {}

    def get_ast(m):
        src, name, syn, files = m
        try:
            asts[(src, name)] = ast_of(a.ast, syn, files, work, a.timeout, "%s:%s" % (src, name))
        except golden.Missing:
            asts[(src, name)] = None
            with LOCK:
                missing.append("%s:%s" % (src, name))

    missing = []

    with ThreadPoolExecutor(a.jobs) as ex:
        list(ex.map(get_ast, ms))
    valid = [(m, asts[(m[0], m[1])]) for m in ms if asts.get((m[0], m[1]))]
    pool = [x for _, x in valid if len(x) < 200000]
    stats = {}
    fails = os.path.join(out, "fail")

    def case(job):
        (src, name, _syn, _files), ast, k = job
        r = random.Random("%d|%s|%s|%d" % (a.seed, src, name, k))
        others = [r.choice(pool) for _ in range(2)] if pool and r.random() < 0.3 else []
        data = stream(r, ast, others, size_of(ast))
        try:
            o = run_ocaml(a.ocaml, data, a.timeout, work)
        except golden.Missing:
            o = "missing"
        if o == "missing":
            v = "DIFF"
            rr = None
        elif o is None:
            v = "SKIP"
        else:
            rr = run(a.rust, data, a.timeout * 3, work)
            v = "SAME" if rr == o else "DIFF"
            if v == "DIFF":
                d = os.path.join(fails, "%s-%s-%d" % (src, name.replace("/", "_").replace(" ", "+")[:120], k))
                os.makedirs(d, exist_ok=True)
                with open(os.path.join(d, "stdin"), "wb") as f:
                    f.write(data)
                for side, res in (("ocaml", o), ("rust", rr)):
                    if res is None:
                        res = (None, b"", b"TIMEOUT")
                    with open(os.path.join(d, side + ".out"), "wb") as f:
                        f.write(res[1])
                    with open(os.path.join(d, side + ".err"), "wb") as f:
                        f.write(res[2] + b"\nexit %r\n" % (res[0],))
        with LOCK:
            s = stats.setdefault(src, {"SAME": 0, "DIFF": 0, "SKIP": 0})
            s[v] += 1
            if v == "DIFF":
                print("DIFF %s %s stream %d" % (src, name, k), flush=True)

    jobs = [(m, ast, k) for m, ast in valid for k in range(a.streams)]
    with ThreadPoolExecutor(a.jobs) as ex:
        list(ex.map(case, jobs))
    # command lines
    cli = [[], ["--help"], ["-help"], ["--foo"], ["--delimiter", "\\n"], ["--delimiter", "ab"], ["--delimiter"],
           ["--delimiter=;"], ["--debug", "--backtrace"], ["--gluttony"], ["--log", "x"], ["--development"], ["x.ka"]]
    sample = valid[0][1] if valid else b"{}"
    for args in cli:
        delim = b";" if args == ["--delimiter=;"] else (b"\n" if args == ["--delimiter", "\\n"] else D)
        data = delim.join([b'{"id":1,"data":"DEAD_RULES"}', b'{"id":2,"data":["INIT",%s]}' % sample,
                           b'{"id":3,"data":["CONTACT_MAP","low"]}']) + delim
        try:
            o = run_ocaml(a.ocaml, data, a.timeout, work, args)
        except golden.Missing:
            o = "missing"
        rr = run(a.rust, data, a.timeout * 3, work, args)
        v = "SAME" if o == rr else "DIFF"
        s = stats.setdefault("cli", {"SAME": 0, "DIFF": 0, "SKIP": 0})
        s[v] += 1
        if v == "DIFF":
            print("DIFF cli %r: ocaml %r rust %r" % (args, o, rr), flush=True)
    parsed = len(valid)
    print("models: %d (%d parsed by OCaml)" % (len(ms), parsed))
    if GOLDEN != "live":
        print("golden %s: %s (flavour %s)%s" % (GOLDEN, G.root, golden.flavour(),
                                                 "; models without an AST record: %d" % len(missing) if missing else ""))
        if GOLDEN == "record":
            golden.provenance_to(G.root)
    tot = {"SAME": 0, "DIFF": 0, "SKIP": 0}
    for src in sorted(stats):
        s = stats[src]
        print("%s: SAME %d DIFF %d SKIP %d" % (src, s["SAME"], s["DIFF"], s["SKIP"]))
        for k in tot:
            tot[k] += s[k]
    if missing:  # golden replay: a model without its recorded AST is a failure
        print("golden: no AST record for %d model(s): %s" % (len(missing), " ".join(sorted(missing)[:20])))
        tot["DIFF"] += len(missing)
    print("RESULT: SAME %d DIFF %d SKIP %d" % (tot["SAME"], tot["DIFF"], tot["SKIP"]))
    return 1 if tot["DIFF"] else 0


if __name__ == "__main__":
    sys.exit(main())
