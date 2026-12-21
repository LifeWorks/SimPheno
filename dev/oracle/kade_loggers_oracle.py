#!/usr/bin/env python3
"""Phase 9: differential test of KaDE's loggers (Ode_loggers_sig,
Ode_loggers, Sbml_backend, Lin_comb) on random operation sequences.

    python3 -I dev/oracle/kade_loggers_oracle.py --out DIR [--ocaml EXE] [--rust EXE]
        [--seed0 S] [--n N] [--jobs J] [--batch B] [--timeout T]

Request i (seed S+i) is a random backend, csv separator, variable names,
varmap and a sequence of operations (see dev/oracle/kade/oracle_kade_loggers.ml
for the request format); both executables read the requests on stdin and
answer one JSON line each. Answers must be equal (as JSON values).
--ocaml defaults to _build/default/dev/oracle/kade/oracle_kade_loggers.exe,
--rust to rust/target/release/kade-loggers-oracle (the Rust twin,
rust/crates/kade-oracle). Requests the OCaml oracle rejects as malformed
("driver_error") are counted apart (DRIVER) and are failures too.

Writes DIR/summary.txt and, per failing request, DIR/fails/SEED.json
({request, ocaml, rust}). Exit status 1 when a request differs.
"""
import argparse
import json
import multiprocessing
import os
import random
import signal
import subprocess
import sys

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))

BACKENDS = ["Octave", "Matlab", "Mathematica", "Maple", "SBML", "DOTNET"]
ENCS = BACKENDS + ["TXT", "Json", "HTML", "DOT"]
BIN = ["+", "-", "*", "/", "^", "[mod]", "[min]", "[max]"]
UN = ["[log]", "[sqrt]", "[exp]", "[sin]", "[cos]", "[tan]", "[int]", "-"]
STATE = ["[T]", "[T]", "[T]", "[E]", "[E-]", "[Tsim]", "[Tmax]", "[Emax]"]
CMP = [">", "<", "=", "!="]
NAMES = ["k_on", "kd", "x y", "a(b)", "V1", "1abc", "t", "rate-2", "k", "obs'1", "Tot", "s--x"]
FLOATS = [0.0, 1.0, -1.0, 0.5, 2.5, 1e-05, 3.14159, 2.5e10, 1e-300, 100.0, -0.25, 7.0, 1.5e-07, 6.02e23]
INTS = [0, 1, 2, -1, 3, 10, 100, 1000000, -7]

VAR0 = ["Tinit", "Tend", "InitialStep", "MaxStep", "RelTol", "AbsTol", "Period_t_points", "N_max_stoc_coef",
        "N_rules", "N_ode_var", "N_var", "N_obs", "N_rows", "Tmp", "Current_time", "Time_scale_factor",
        "NonNegative"]
VAR1 = ["Expr", "Init", "Initbis", "Concentration", "Deriv", "Obs", "Rate", "Rated", "Rateun", "Rateund"]
VAR2 = ["Jacobian", "Jacobian_var", "Stochiometric_coef", "Jacobian_rate", "Jacobian_rated",
        "Jacobian_rateun", "Jacobian_rateund"]


class G:
    def __init__(self, seed):
        self.r = random.Random("kade-loggers-%d" % seed)

    def var(self, kinds=None):
        r = self.r
        if kinds is None:
            x = r.random()
            if x < 0.2:
                return [r.choice(VAR0)]
            if x < 0.8:
                return [r.choice(VAR1), r.randint(1, 6)]
            if x < 0.97:
                return [r.choice(VAR2), r.randint(1, 4), r.randint(1, 4)]
            return ["Jacobian_stochiometric_coef", r.randint(1, 3), r.randint(1, 3), r.randint(1, 3)]
        k = r.choice(kinds)
        if k in VAR0:
            return [k]
        if k in VAR1:
            return [k, r.randint(1, 6)]
        if k == "Jacobian_stochiometric_coef":
            return [k, r.randint(1, 3), r.randint(1, 3), r.randint(1, 3)]
        return [k, r.randint(1, 4), r.randint(1, 4)]

    def nbr(self):
        r = self.r
        if r.random() < 0.55:
            return r.choice(INTS)
        return r.choice(FLOATS)

    def expr(self, d=3, maxv=7, pure=False):
        """maxv: the largest variable id the expression may refer to (the
        definitions of variables must stay acyclic: Sbml_backend follows
        aliases without a bound)"""
        r = self.r
        x = r.random()
        if d <= 0 or x < 0.3:
            y = r.random()
            if y < 0.35 or (y < 0.55 and maxv < 1):
                return self.nbr()
            if y < 0.55:
                return ["VAR", r.randint(1, maxv)]
            if pure:
                return r.choice([x for x in STATE if x != "[Tmax]"])
            if y < 0.75:
                return ["MIX", r.randint(1, 6)]
            if y < 0.85:
                return ["TOKEN", r.randint(1, 3)]
            return r.choice(STATE)
        if x < 0.65:
            return [r.choice(BIN), self.expr(d - 1, maxv, pure), self.expr(d - 1, maxv, pure)]
        if x < 0.82:
            return [r.choice(UN), self.expr(d - 1, maxv, pure)]
        if x < 0.94:
            return ["IF", self.bexpr(d - 1, maxv, pure), self.expr(d - 1, maxv, pure), self.expr(d - 1, maxv, pure)]
        if x < 0.97:
            return ["DIFF_TOKEN", self.expr(d - 1, maxv, pure), r.randint(1, 3)]
        return ["DIFF_MIXTURE", self.expr(d - 1, maxv, pure), r.randint(1, 6)]

    def def_expr(self, var, d=3):
        """an expression defining var, keeping the definitions acyclic
        (Sbml_backend follows ALG_VAR -> Expr i, KAPPA_INSTANCE and
        TOKEN_ID -> Init i, [Tmax] -> Tend without a bound): Expr i may use
        the variables j < i; Init, Initbis and Tend only constants and
        state operators other than [Tmax]"""
        if var[0] in ("Init", "Initbis", "Tend"):
            return self.expr(d, 0, True)
        return self.expr(d, var[1] - 1 if var[0] == "Expr" else 7)

    def bexpr(self, d, maxv=7, pure=False):
        r = self.r
        x = r.random()
        if d <= 0 or x < 0.2:
            return r.random() < 0.5
        if x < 0.4:
            return [r.choice(["&&", "||"]), self.bexpr(d - 1, maxv, pure), self.bexpr(d - 1, maxv, pure)]
        if x < 0.5:
            return ["[not]", self.bexpr(d - 1, maxv, pure)]
        return [r.choice(CMP), self.expr(d - 1, maxv, pure), self.expr(d - 1, maxv, pure)]

    def correct(self):
        x = self.r.random()
        if x < 0.4:
            return "Nil"
        return [self.r.choice(["Div", "Mul"]), self.r.randint(1, 4)]

    def opt(self, f, p=0.5):
        return f() if self.r.random() < p else None

    def encs(self):
        return self.r.sample(ENCS, self.r.randint(0, 3))

    def text(self):
        r = self.r
        return r.choice(["", "rule 1", "A(x[.]) -> A(x[1]) @ 'k'", "a -- b -- c", "it's", "x/y", "100%", "<b>"])

    def op(self, backend):
        r = self.r
        w = [
            (10, "associate"), (5, "increment"), (6, "print_expr"), (4, "consume"), (4, "produce"),
            (2, "consume_jac"), (2, "produce_jac"), (2, "update_token"), (2, "update_token_jac"),
            (3, "declare_global"), (2, "initialize"), (2, "comment"), (1, "newline"), (2, "set_expr"),
            (2, "get_expr"), (1, "is_const"), (1, "fresh_obs"), (1, "fresh_reaction"), (1, "fresh_meta"),
            (1, "set_id"), (1, "is_dangerous"), (1, "flag_dangerous"), (1, "alloc_fresh"), (1, "allocate"),
            (1, "has_forbidden"), (2, "string_of_variable"), (1, "derived"), (1, "sig_ops"), (1, "text"),
            (1, "breakable_hint"), (2, "lin"), (1, "is_time"), (1, "smash"), (1, "open_proc"), (1, "close_proc"),
            (1, "return"), (1, "nrows"), (1, "assoc_t"), (1, "init_time"), (1, "start_time"), (1, "declare_init"),
            (1, "nonneg"), (1, "time_advance"), (1, "launch_main"), (1, "license"), (1, "integrate"),
            (1, "interpolate"), (1, "dump_plots"), (1, "print_options"), (1, "preamble"),
        ]
        if backend in ("SBML", "DOTNET") or r.random() < 0.15:
            w += [
                (2, "sbml_print_comment"), (1, "sbml_string_in_comment"), (3, "sbml_string_of_variable"),
                (1, "sbml_unit_of_variable"), (3, "sbml_print_parameters"), (4, "sbml_print_expr"),
                (2, "sbml_eval_init"), (2, "sbml_eval_const"), (2, "sbml_substance"), (2, "sbml_time_dep"),
                (2, "sbml_initial_species"), (2, "sbml_species_ref"), (2, "sbml_species_ref_list"),
                (1, "sbml_pair"), (4, "sbml_kinetic_law"), (2, "sbml_token_vector"), (1, "sbml_time_advance"),
                (1, "sbml_open_box"), (1, "sbml_close_box"), (1, "sbml_single_box"), (2, "sbml_add_box"),
                (1, "sbml_products_tokens"), (1, "sbml_reactants_tokens"), (1, "sbml_has_products_tokens"),
                (1, "sbml_has_reactants_tokens"),
            ]
        tot = sum(x for x, _ in w)
        k = r.uniform(0, tot)
        for x, name in w:
            k -= x
            if k <= 0:
                break
        e, v = self.expr, self.var
        b = lambda: r.random() < 0.5  # noqa: E731
        bo = lambda: self.opt(b)  # noqa: E731
        so = lambda: self.opt(self.text)  # noqa: E731
        n = lambda: r.randint(0, 5)  # noqa: E731
        if name == "associate":
            x = v()
            return [name, b(), bo(), so(), x, self.def_expr(x)]
        if name == "increment":
            x = v()
            return [name, bo(), so(), x, self.def_expr(x)]
        if name == "print_expr":
            return [name, bo(), e(4)]
        if name in ("consume", "produce"):
            return [name, v(["Deriv", "Jacobian"]), r.randint(1, 3), r.randint(1, 3), r.randint(1, 3),
                    v(["Rate", "Rated", "Rateun", "Rateund"]),
                    [[v(["Concentration", "Expr"]), self.correct()] for _ in range(r.randint(0, 3))]]
        if name in ("consume_jac", "produce_jac"):
            return [name, v(["Jacobian", "Deriv"]), r.randint(1, 3), r.randint(1, 3), r.randint(1, 3),
                    v(["Jacobian_rate", "Jacobian_rated", "Rate", "Jacobian_rateun", "Jacobian_rateund"]),
                    [[r.randint(1, 5), self.correct()] for _ in range(r.randint(0, 3))],
                    sorted(set(r.randint(1, 5) for _ in range(r.randint(0, 3))))]
        if name == "update_token":
            return [name, v(["Deriv"]), r.randint(1, 3), r.randint(1, 3), v(["Rate", "Rated", "Rateun"]),
                    v(["Stochiometric_coef"]),
                    [[v(["Concentration"]), self.correct()] for _ in range(r.randint(0, 3))]]
        if name == "update_token_jac":
            return [name, v(["Jacobian", "Deriv"]), r.randint(1, 3), r.randint(1, 3),
                    v(["Jacobian_rate", "Rate", "Jacobian_rated"]),
                    v(["Jacobian_stochiometric_coef", "Stochiometric_coef"]),
                    [[r.randint(1, 5), self.correct()] for _ in range(r.randint(0, 3))],
                    sorted(set(r.randint(1, 5) for _ in range(r.randint(0, 3)))),
                    sorted(set(r.randint(1, 5) for _ in range(r.randint(0, 2)))),
                    sorted(set(r.randint(1, 3) for _ in range(r.randint(0, 2))))]
        if name in ("declare_global", "get_expr", "is_const", "is_dangerous", "sbml_string_of_variable",
                    "sbml_unit_of_variable"):
            return [name, v()]
        if name == "initialize":
            return [name, r.randint(0, 6), v()]
        if name == "comment":
            return [name, bo(), self.opt(self.encs), self.encs(), self.text()]
        if name == "set_expr":
            x = v()
            return [name, x, self.def_expr(x)]
        if name in ("set_id", "flag_dangerous"):
            return [name, v(), r.choice(NAMES)]
        if name == "alloc_fresh":
            return [name, r.choice(NAMES), r.choice(["_", "'", "x"])]
        if name == "allocate":
            return [name, r.choice(NAMES)]
        if name == "has_forbidden":
            return [name, r.choice(NAMES)]
        if name == "string_of_variable":
            return [name, r.choice(["LHS", "RHS"]), v()]
        if name == "derived":
            return [name, v(), r.randint(1, 5)]
        if name == "text":
            return [name, self.text()]
        if name == "lin":
            return [name, e(3), r.choice(["+", " + ", ""]), r.choice(["*", ".*", " "])]
        if name in ("is_time", "sbml_eval_init", "sbml_eval_const", "sbml_substance", "sbml_time_dep",
                    "sbml_print_expr"):
            return [name, e()]
        if name == "smash":
            return [name, r.choice(ENCS)]
        if name == "open_proc":
            return [name, r.choice(["dydt", "main", "Init"]), r.choice(["ode_jacobian", "ode_aux", "f"]),
                    r.sample(["t", "y", "x", "nonneg"], r.randint(0, 3))]
        if name == "return":
            return [name, r.choice(["y", "dydt"])]
        if name in ("assoc_t", "init_time"):
            return [name, n()]
        if name == "start_time":
            return [name, r.choice(FLOATS)]
        if name == "declare_init":
            return [name, so(), n()]
        if name == "nonneg":
            return [name, b()]
        if name == "integrate":
            return [name, n(), n()]
        if name == "dump_plots":
            return [name, n(), r.choice(["data.csv", "out/d.csv", "x"]), "KaDE model.ka -p 0.1",
                    r.sample(["[T]", "AB", "x y", "'C'"], r.randint(0, 3))]
        if name == "print_options":
            return [name, b(), sorted(set(r.randint(1, 6) for _ in range(r.randint(0, 4)))), n()]
        if name == "preamble":
            return [name, "KaDE 'model.ka' '-p' '0.1'", b(), r.choice(["Embeddings", "Occurrences"]),
                    r.choice(["kasim", "divide", "biochemist", "common"]),
                    self.opt(lambda: r.choice(["kasim", "divide", "biochemist"])), self.opt(self.encs, 0.3),
                    self.encs() if r.random() < 0.3 else []]
        if name in ("sbml_print_comment", "sbml_string_in_comment"):
            return [name, self.text()]
        if name == "sbml_print_parameters":
            return [name, v(VAR0 + ["Expr", "Init", "Rate", "Rated", "Rateun", "Rateund", "Obs",
                                    "Stochiometric_coef", "Concentration"]), self.nbr()]
        if name == "sbml_initial_species":
            return [name, self.opt(lambda: r.choice(["substance", "mole"])), r.randint(1, 6),
                    r.choice(["A(x[.])", "s1", "B(x[1]),A(y[1])"]), "s%d" % r.randint(1, 6)]
        if name == "sbml_species_ref":
            return [name, self.opt(lambda: r.choice([",", "", "+"])), r.randint(1, 6), r.randint(1, 3)]
        if name == "sbml_species_ref_list":
            return [name, self.opt(lambda: r.choice([",", ""])),
                    [[r.randint(1, 5), r.randint(1, 2)] for _ in range(r.randint(0, 4))]]
        if name == "sbml_pair":
            return [name, r.randint(1, 6), r.randint(1, 3)]
        if name == "sbml_kinetic_law":
            return [name, b(), [[r.randint(1, 5), r.randint(1, 3)] for _ in range(r.randint(0, 3))],
                    v(["Rate", "Rated", "Rateun", "Rateund"]), r.randint(1, 3), r.randint(1, 3)]
        if name in ("sbml_token_vector", "sbml_products_tokens", "sbml_reactants_tokens",
                    "sbml_has_products_tokens", "sbml_has_reactants_tokens"):
            return [name, r.randint(1, 4), [r.randint(1, 3) for _ in range(r.randint(0, 3))]]
        if name in ("sbml_open_box", "sbml_single_box"):
            return [name, r.choice(["listOfSpecies", "apply", "", "reaction"]),
                    r.choice(["", "id=\"x\"", " a=\"1\""])]
        if name == "sbml_close_box":
            return [name, r.choice(["listOfSpecies", "apply", ""])]
        if name == "sbml_add_box":
            return [name, b(), r.choice(["apply", "math", ""]), r.choice(["", "begin reactions"]),
                    r.choice(["", "x=\"1\""]), r.choice(["", "y"]), r.choice(["<times/>", "", "1 2"])]
        return [name]

    def request(self):
        r = self.r
        backend = r.choice(BACKENDS)
        ops = []
        # some known expressions first, so that variable lookups succeed
        for i in range(1, r.randint(1, 7)):
            if r.random() < 0.7:
                kind = r.choice(["associate", "set_expr"])
                if kind == "associate":
                    ops.append(["associate", r.random() < 0.5, None, None, ["Expr", i], self.expr(2, i - 1)])
                else:
                    ops.append(["set_expr", ["Expr", i], self.expr(2, i - 1)])
        if r.random() < 0.3:
            ops.append(self.op(backend) if r.random() < 0.2 else
                       ["preamble", "KaDE 'm.ka'", r.random() < 0.5, "Embeddings", "divide", None, None, []])
        for _ in range(r.randint(1, 25)):
            ops.append(self.op(backend))
        return {
            "backend": backend,
            "csv_sep": r.choice([" ", ",", ";", "\t"]),
            "names": r.sample(NAMES, r.randint(0, 4)),
            # k -> v <= k: keeps the variable definitions acyclic
            "varmap": [[k, r.randint(1, k)] for k in (r.randint(1, 7) for _ in range(r.randint(0, 3)))],
            "ops": ops,
        }


def wrap_e(e):
    """the Alg_expr.e_of_yojson form: every sub-expression annotated"""
    if isinstance(e, list):
        h = e[0]
        if h in ("VAR", "TOKEN", "MIX"):
            return e
        if h == "IF":
            return [h, {"val": wrap_b(e[1])}, {"val": wrap_e(e[2])}, {"val": wrap_e(e[3])}]
        if h in ("DIFF_TOKEN", "DIFF_MIXTURE"):
            return [h, {"val": wrap_e(e[1])}, e[2]]
        return [h] + [{"val": wrap_e(x)} for x in e[1:]]
    return e


def wrap_b(b):
    if isinstance(b, list):
        if b[0] in CMP:
            return [b[0], {"val": wrap_e(b[1])}, {"val": wrap_e(b[2])}]
        return [b[0]] + [{"val": wrap_b(x)} for x in b[1:]]
    return b


EXPR_ARG = {"associate": [5], "increment": [4], "print_expr": [2], "set_expr": [2], "lin": [1], "is_time": [1],
            "sbml_eval_init": [1], "sbml_eval_const": [1], "sbml_substance": [1], "sbml_time_dep": [1],
            "sbml_print_expr": [1]}


def wrap_request(q):
    q = dict(q)
    ops = []
    for op in q["ops"]:
        op = list(op)
        for i in EXPR_ARG.get(op[0], []):
            op[i] = {"val": wrap_e(op[i])}
        ops.append(op)
    q["ops"] = ops
    return q


def run_exe(exe, data, timeout):
    p = subprocess.Popen([exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                         start_new_session=True)
    try:
        out, err = p.communicate(data, timeout=timeout)
    except subprocess.TimeoutExpired:
        try:
            os.killpg(p.pid, signal.SIGKILL)
        except OSError:
            pass
        out, err = p.communicate()
        return None, err
    return out, err


def shard(job):
    seeds, cfg = job
    reqs = [wrap_request(G(s).request()) for s in seeds]
    data = "".join(json.dumps(q) + "\n" for q in reqs).encode()
    res = {"n": len(seeds), "same": 0, "diff": [], "driver": [], "crash": None}
    outs = {}
    for side in ("ocaml", "rust"):
        out, err = run_exe(cfg[side], data, cfg["timeout"])
        if out is None:
            res["crash"] = "%s timeout" % side
            return res
        text = out.decode("latin-1")
        if side == "ocaml":
            # the oracle compiles copies of core/odes in dev/oracle/kade
            text = text.replace("dev/oracle/kade/", "core/odes/")
        outs[side] = text.splitlines()
    for i, s in enumerate(seeds):
        o = outs["ocaml"][i] if i < len(outs["ocaml"]) else None
        r = outs["rust"][i] if i < len(outs["rust"]) else None
        try:
            oj = json.loads(o) if o is not None else None
        except ValueError:
            oj = o
        try:
            rj = json.loads(r) if r is not None else None
        except ValueError:
            rj = r
        if isinstance(oj, dict) and "driver_error" in oj:
            res["driver"].append(s)
        if oj == rj and oj is not None:
            res["same"] += 1
        else:
            res["diff"].append(s)
            d = os.path.join(cfg["out"], "fails")
            os.makedirs(d, exist_ok=True)
            with open(os.path.join(d, "%d.json" % s), "w") as f:
                json.dump({"request": reqs[i], "ocaml": oj, "rust": rj}, f, indent=1)
    return res


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--ocaml", default=os.path.join(REPO, "_build/default/dev/oracle/kade/oracle_kade_loggers.exe"))
    ap.add_argument("--rust", default=os.path.join(REPO, "rust/target/release/kade-loggers-oracle"))
    ap.add_argument("--seed0", type=int, default=1)
    ap.add_argument("--n", type=int, default=2000)
    ap.add_argument("--jobs", type=int, default=int(os.environ.get("JOBS", "4")))
    ap.add_argument("--batch", type=int, default=200)
    ap.add_argument("--timeout", type=float, default=600)
    ap.add_argument("--dump", type=int, default=None, help="print request SEED and exit")
    a = ap.parse_args()
    if a.dump is not None:
        print(json.dumps(wrap_request(G(a.dump).request())))
        return 0
    out = os.path.abspath(a.out)
    os.makedirs(out, exist_ok=True)
    cfg = {"ocaml": os.path.abspath(a.ocaml), "rust": os.path.abspath(a.rust), "timeout": a.timeout, "out": out}
    seeds = list(range(a.seed0, a.seed0 + a.n))
    jobs = [(seeds[i:i + a.batch], cfg) for i in range(0, len(seeds), a.batch)]
    tot = {"n": 0, "same": 0, "diff": [], "driver": [], "crash": []}
    with multiprocessing.Pool(a.jobs) as pool:
        for r in pool.imap_unordered(shard, jobs):
            tot["n"] += r["n"]
            tot["same"] += r["same"]
            tot["diff"] += r["diff"]
            tot["driver"] += r["driver"]
            if r["crash"]:
                tot["crash"].append(r["crash"])
    lines = ["kade_loggers_oracle: %d requests (seeds %d..%d), SAME %d, DIFF %d, DRIVER %d, CRASH %d" % (
        tot["n"], a.seed0, a.seed0 + a.n - 1, tot["same"], len(tot["diff"]), len(tot["driver"]),
        len(tot["crash"]))]
    if tot["diff"]:
        lines.append("diff seeds: " + " ".join(map(str, sorted(tot["diff"])[:50])))
    if tot["driver"]:
        lines.append("driver-error seeds: " + " ".join(map(str, sorted(tot["driver"])[:50])))
    if tot["crash"]:
        lines.append("crashes: " + "; ".join(tot["crash"][:10]))
    ok = not tot["diff"] and not tot["driver"] and not tot["crash"]
    lines.append("RESULT: %s" % ("OK" if ok else "FAIL"))
    text = "\n".join(lines) + "\n"
    with open(os.path.join(out, "summary.txt"), "w") as f:
        f.write(text)
    sys.stdout.write(text)
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
