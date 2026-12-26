#!/usr/bin/env python3
"""Structural mutants of the ASTs of SimulationLoad requests: the OCaml and
Rust KaSimAgent must die (or answer) identically: the first error met
depends on OCaml's evaluation order and on where Not_found is caught
(kappa_ds::json_read).

usage: astfuzz.py OCAML_AGENT RUST_AGENT CORPUSDIR N SEED NPROC OUTDIR

CORPUSDIR: agent_compare.sh's corpus (one SimulationLoad per model).
Env SIBLINGS=1: each mutant breaks two siblings of one JSON node (which
error comes first), else 1-3 random mutations. Differing inputs are
saved in OUTDIR.

Golden files (dev/oracle/golden.py, harness "agent_astfuzz"): with
KAPPA_GOLDEN=SET the OCaml outcome of each mutant (keyed by its input) comes
from the golden set and OCAML_AGENT is not run; KAPPA_GOLDEN_RECORD=STAGE
records them.
"""
import json, os, random, subprocess, sys, glob, tempfile
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import golden  # noqa: E402
sys.setrecursionlimit(1000000)
from multiprocessing import Pool
D = b'\x1e'
O, R, C, N, SEED, NP, OUT = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4]), int(sys.argv[5]), int(sys.argv[6]), sys.argv[7]
loads = []
for d in sorted(glob.glob(C + '/*')):
    for f in sorted(glob.glob(d + '/*.req'))[:1]:
        m = open(f, 'rb').read().split(D)[0]
        try:
            j = json.loads(m)
        except Exception:
            continue
        if isinstance(j.get('data'), list) and j['data'][0] == 'SimulationLoad' and len(m) < 200000:
            loads.append(j)

def nodes(x, path=()):
    yield path, x
    if isinstance(x, dict):
        for k, v in x.items():
            yield from nodes(v, path + (k,))
    elif isinstance(x, list):
        for i, v in enumerate(x):
            yield from nodes(v, path + (i,))

def get(x, p):
    for k in p: x = x[k]
    return x

VALS_ = [None, 0, 1, -1, 2.5, "", "x", "A", True, [], {}, [None], {"val": "x"}, {"file": 1}, 99]


class _Vals(object):
    """VALS, a fresh copy of the value each time: a shared mutable value
    (the list or dict put into an AST) would be changed by a later
    mutation, and the mutants would depend on which cases a worker ran
    before (the golden files key the OCaml outcome by the input)"""

    def __len__(self):
        return len(VALS_)

    def __getitem__(self, i):
        return json.loads(json.dumps(VALS_[i]))


VALS = _Vals()

def mutate(rnd, ast):
    ns = list(nodes(ast))
    path, v = rnd.choice(ns[1:])
    parent = get(ast, path[:-1]); k = path[-1]
    op = rnd.randrange(7)
    if op == 0:
        parent[k] = rnd.choice(VALS)
    elif op == 1 and isinstance(parent, dict):
        del parent[k]
    elif op == 2 and isinstance(parent, dict):
        parent[k + rnd.choice(['x', ''])[:1] or 'y'] = parent.pop(k)
    elif op == 3 and isinstance(parent, list):
        del parent[k]
    elif op == 4 and isinstance(parent, list):
        parent.insert(k, rnd.choice(VALS))
    elif op == 5 and isinstance(parent, dict):
        parent['zz'] = rnd.choice(VALS)
    elif op == 6 and isinstance(v, (int, float)) and not isinstance(v, bool):
        parent[k] = rnd.choice([v + 1, -v, v * 1000, 0.5])
    else:
        parent[k] = rnd.choice(VALS)

def mutate_siblings(rnd, ast):
    ns = [(p, v) for p, v in nodes(ast) if isinstance(v, (dict, list)) and len(v) >= 2]
    path, v = rnd.choice(ns)
    keys = list(v.keys()) if isinstance(v, dict) else list(range(len(v)))
    k1, k2 = rnd.sample(keys, 2)
    for k in (k1, k2):
        c = v[k]
        sub = [(p, x) for p, x in nodes(c)]
        p2, _ = rnd.choice(sub)
        if p2 == ():
            v[k] = rnd.choice(VALS)
        else:
            par = get(c, p2[:-1])
            par[p2[-1]] = rnd.choice(VALS)

def run(exe, inp):
    with tempfile.TemporaryDirectory() as t:
        p = subprocess.run([exe], input=inp, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=120, cwd=t)
    return p.stdout, p.stderr, p.returncode

def case(i):
    rnd = random.Random(SEED * 1000003 + i)
    j = json.loads(json.dumps(rnd.choice(loads)))
    ast = j['data'][1]['ast']
    if os.environ.get('SIBLINGS'):
        mutate_siblings(rnd, ast)
    else:
        for _ in range(rnd.choice([1, 1, 2, 3])):
            mutate(rnd, ast)
    j['data'][1]['ast'] = ast
    m = json.dumps(j, separators=(',', ':')).encode()
    inp = m + D + b'{"id":2,"data":"SimulationInfo"}' + D
    try:
        a = golden.call(golden.store('agent_astfuzz'), {'stdin': inp}, lambda: run(O, inp), 'case%d' % i)
        b = run(R, inp)
    except subprocess.TimeoutExpired:
        return i, 'timeout', None
    except golden.Missing:
        return i, 'DIFF', 'no golden record' 
    if a != b:
        open('%s/case%d.req' % (OUT, i), 'wb').write(inp)
        return i, 'DIFF', (a[1][-300:], b[1][-300:], a[2], b[2], a[0][-200:], b[0][-200:])
    return i, 'OK', None

if __name__ == '__main__':
    os.makedirs(OUT, exist_ok=True)
    bad = 0
    with Pool(NP) as p:
        for i, st, info in p.imap_unordered(case, range(N)):
            if st != 'OK':
                bad += 1
                print(i, st, info, flush=True)
    print('astfuzz: %d/%d identical' % (N - bad, N))
