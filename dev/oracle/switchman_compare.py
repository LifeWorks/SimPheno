#!/usr/bin/env python3
"""Differential test of KappaSwitchman stacks (Phase 10): the OCaml stack
(KappaSwitchman + KaMoHa + KaSimAgent + KaSaAgent) against the Rust one.

usage: switchman_compare.py --left BIN_DIR --right BIN_DIR --out DIR
         [--kamoha OCAML_KAMOHA] [--sources scripted,corpus,random,malformed,recorded]
         [--random N] [--seed S] [--jobs J] [--recorded GLOB]

Each BIN_DIR holds KappaSwitchman, KaMoHa, KaSimAgent and KaSaAgent (the
switchman starts the agents of the directory of its own executable, links
resolved: the script copies KappaSwitchman into OUT/bin-left|right and
links the agents next to it).

A session is a list of requests sent to a fresh switchman of each side, one
at a time, each answer awaited (timeout: a "<timeout>" answer, then the
session ends). After a SimulationStart or SimulationContinue answer the
driver polls SimulationInfo (ids >= 900000, not compared) until the
simulation stops, so that no answer depends on timing. Null seeds are
fixed. Compared: every answer, the switchman's stderr and exit status.

Sources: corpus (per model: the file requests, ProjectParse, every KaSa
directive with several accuracies, nodes and positions, a scripted
simulation, overwrite/INIT with the model's AST from --kamoha), scripted
(errors, dead agents, malformed directives), random (random request
sequences over a few models), recorded (kappy request streams recorded at a
switchman's stdin, e.g. agent_compare.sh's swrec/*.req), malformed (byte
mutants of valid requests).

Golden files (dev/oracle/golden.py, harness "switchman"): with
KAPPA_GOLDEN=SET the left (OCaml) side of every session (keyed by its
requests) and the ASTs of --kamoha (keyed by the model text) come from the
golden set; --left and --kamoha are not run (a session without a record is
a DIFF). KAPPA_GOLDEN_RECORD=STAGE records them.
"""
import argparse, base64, glob, json, os, random, resource, select, shutil, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import known_diffs  # noqa: E402

# --left is the OCaml (oracle) side, --right the Rust side
KD = known_diffs.load()
G = golden.store('switchman')

D = b'\x1e'
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
TIMEOUT = float(os.environ.get('SWITCHMAN_TIMEOUT', '60'))
SETTLE = float(os.environ.get('SWITCHMAN_SETTLE', '120'))


def js(x):
    return json.dumps(x, separators=(',', ':'), ensure_ascii=False).encode('utf-8', 'surrogateescape')


def mkbin(src, dst, kamoha_rec=None):
    os.makedirs(dst, exist_ok=True)
    shutil.copy2(os.path.realpath(os.path.join(src, 'KappaSwitchman')), os.path.join(dst, 'KappaSwitchman'))
    for x in ('KaMoHa', 'KaSimAgent', 'KaSaAgent', 'KaStor'):
        p = os.path.join(dst, x)
        if os.path.lexists(p):
            os.remove(p)
        if x == 'KaMoHa' and kamoha_rec:
            # record KaMoHa's input (kamoha_compare.py --recorded)
            os.makedirs(kamoha_rec, exist_ok=True)
            open(p, 'w').write('#!/bin/bash\nexec 3>"%s/$(date +%%s%%N)-$$.req"\ntee /dev/fd/3 | exec "%s" "$@"\n'
                               % (kamoha_rec, os.path.realpath(os.path.join(src, x))))
            os.chmod(p, 0o755)
            continue
        os.symlink(os.path.realpath(os.path.join(src, x)), p)
    return os.path.join(dst, 'KappaSwitchman')


def limit():
    # every process of a stack (inherited): an agent that runs out of
    # memory (e.g. the OCaml KaMoHa on a huge file position, UB-151, see
    # kamoha_compare.py) dies instead of filling the node
    m = int(os.environ.get('SWITCHMAN_MEM_GB', '12')) << 30
    resource.setrlimit(resource.RLIMIT_AS, (m, m))


class Sw:
    def __init__(self, exe):
        self.p = subprocess.Popen([exe, '--delimiter', '\\x1e'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.PIPE, preexec_fn=limit)
        self.buf = b''
        self.pid = 900000

    def ask(self, m, timeout=TIMEOUT):
        try:
            self.p.stdin.write(m + D)
            self.p.stdin.flush()
        except (BrokenPipeError, OSError):
            return b'<epipe>'
        t0 = time.time()
        while D not in self.buf:
            r, _, _ = select.select([self.p.stdout], [], [], max(0.0, timeout - (time.time() - t0)))
            if not r:
                return b'<timeout>'
            c = os.read(self.p.stdout.fileno(), 1 << 16)
            if not c:
                return b'<eof>' + self.buf
            self.buf += c
        r, self.buf = self.buf.split(D, 1)
        return r

    def settle(self):
        t0 = time.time()
        while time.time() - t0 < SETTLE:
            self.pid += 1
            r = self.ask(js([self.pid, ['SimulationInfo']]))
            try:
                d = json.loads(r)[1]
                if d[0] != 'Ok' or not d[1]['simulation_info_progress']['simulation_progress_is_running']:
                    return
            except Exception:
                return
            time.sleep(0.02)

    def close(self):
        try:
            self.p.stdin.close()
        except OSError:
            pass
        self.p.stdin = None
        try:
            rest, err = self.p.communicate(timeout=30)
            return self.buf + rest, err, self.p.returncode
        except subprocess.TimeoutExpired:
            self.p.kill()
            rest, err = self.p.communicate()
            return self.buf + rest, err, 'hang'


def run(exe, reqs):
    s = Sw(exe)
    out = []
    for m in reqs:
        r = s.ask(m)
        out.append(r)
        if r.startswith(b'<'):
            break
        try:
            j = json.loads(m)
            if j[1][0] in ('SimulationStart', 'SimulationContinue'):
                s.settle()
        except Exception:
            pass
    if out and out[-1] == b'<timeout>':
        s.p.kill()
        rest, err = s.p.communicate()
        return out, b'', err, 'killed'
    rest, err, rc = s.close()
    return out, rest, err, rc


def mask_zip(ans):
    """The DOS time and date of the zip entries (the time of the request)"""
    try:
        j = json.loads(ans)
        z = bytearray(base64.b64decode(j[1][1]))
    except Exception:
        return ans
    i = 0
    while True:
        i = z.find(b'PK', i)
        if i < 0:
            break
        if z[i:i + 4] == b'PK\x03\x04':
            z[i + 10:i + 14] = b'\0\0\0\0'
        elif z[i:i + 4] == b'PK\x01\x02':
            z[i + 12:i + 16] = b'\0\0\0\0'
        i += 2
    j[1][1] = base64.b64encode(bytes(z)).decode()
    return b'<zip-masked>' + js(j)


def masked(reqs, r):
    out, rest, err, rc = r
    o = []
    for m, a in zip(reqs, out):
        o.append(mask_zip(a) if b'"SimulationOutputsZip"' in m[:40] else a)
    return o + out[len(o):], rest, err, rc


def compare(args, name, reqs):
    try:
        left = golden.call(G, {'run': 'session', 'reqs': reqs}, lambda: run(args.left_exe, reqs), name)
    except golden.Missing as e:
        return name, 'DIFF', 'no golden record: %s' % e
    a = masked(reqs, left)
    b = masked(reqs, run(args.right_exe, reqs))
    res = 'SAME' if a == b else 'DIFF'
    detail = ''
    known = []  # (artifact, UB) of the differences explained by known_diffs
    if res == 'DIFF' and KD:
        k, bad = KD.explain_all('switchman_compare', name,
                                known_diffs.seq_items(('answers', 'rest', 'stderr', 'exit'), a, b))
        if not bad:
            known = k
    if res == 'DIFF' and not known:
        for k, (x, y) in enumerate(zip(a[0], b[0])):
            if x != y:
                detail = 'answer %d to %r:\n L %r\n R %r' % (k, reqs[k][:200], x[:800], y[:800])
                break
        else:
            detail = 'tail: L %r R %r' % ((len(a[0]),) + tuple(x[:400] if isinstance(x, bytes) else x for x in a[1:]),
                                          (len(b[0]),) + tuple(x[:400] if isinstance(x, bytes) else x for x in b[1:]))
        d = os.path.join(args.out, 'diffs', name)
        os.makedirs(d, exist_ok=True)
        open(os.path.join(d, 'session'), 'wb').write(b'\n'.join(reqs))
        open(os.path.join(d, 'left.out'), 'wb').write(b'\n'.join(a[0]) + b'\n--rest--\n' + a[1] + b'\n--err--\n' + a[2]
                                                      + b'\n--rc-- ' + str(a[3]).encode())
        open(os.path.join(d, 'right.out'), 'wb').write(b'\n'.join(b[0]) + b'\n--rest--\n' + b[1] + b'\n--err--\n' + b[2]
                                                       + b'\n--rc-- ' + str(b[3]).encode())
    elif a[0] and a[0][-1] == b'<timeout>':
        res = 'SAME(timeout)'
    if known:
        res = known_diffs.label(ub for _, ub in known)
    if args.keep and res != 'DIFF':
        d = os.path.join(args.out, 'kept', name)
        os.makedirs(d, exist_ok=True)
        open(os.path.join(d, 'session'), 'wb').write(b'\n'.join(reqs))
        open(os.path.join(d, 'answers'), 'wb').write(b'\n'.join(a[0]))
    return name, res, detail


def corpus_files():
    fs = []
    for pat in ('tests/integration/*/*/*.ka', 'examples/*.ka', 'dev/oracle/agent/models/*.ka'):
        fs += sorted(glob.glob(os.path.join(ROOT, pat)))
    return fs


def read(f):
    return open(f, 'rb').read().decode('utf-8', 'surrogateescape')


def ast_of(kamoha, text):
    """The AST of a model (OCaml KaMoHa), or None (golden: keyed by the text;
    not recorded: None)"""
    if not kamoha:
        return None
    try:
        return golden.call(G, {'run': 'ast', 'text': text}, lambda: ast_of_live(kamoha, text))
    except golden.Missing:
        return None


def ast_of_live(kamoha, text):
    m = js([1, ['FileCreate', 0, 'model.ka', text]]) + D + js([2, ['ProjectParse']]) + D
    try:
        p = subprocess.run([kamoha, '--delimiter', '\\x1e'], input=m, capture_output=True, timeout=60)
        a = p.stdout.split(D)[1]
        j = json.loads(a)
        if j[1][0] == 'Ok':
            return j[1][1]
    except Exception:
        pass
    return None


class Ids:
    def __init__(self):
        self.i = 0

    def __call__(self, *d):
        self.i += 1
        return js([self.i, list(d)])


ACC = [None, 'low', 'medium', 'high', 'full']


def kasa_requests(q, rng, fname):
    r = [q('CONTACT_MAP', None), q('CONTACT_MAP', rng.choice(ACC[1:])), q('INFLUENCE_MAP', None),
         q('INFLUENCE_MAP', rng.choice(ACC[1:])), q('INFLUENCE_MAP_ALL_NODES', None),
         q('INFLUENCE_MAP_ALL_NODES', rng.choice(ACC[1:])), q('INFLUENCE_MAP_ORIGINAL_NODE'),
         q('INFLUENCE_MAP_NEXT_NODE', None), q('INFLUENCE_MAP_NEXT_NODE', {'rule': 0}),
         q('INFLUENCE_MAP_PREVIOUS_NODE', {'variable': 0}), q('INFLUENCE_MAP_NEXT_NODE', {'rule': 99}),
         q('LOCAL_INFLUENCE_MAP', None, None, None, 0, None),
         q('LOCAL_INFLUENCE_MAP', rng.choice(ACC[1:]), 1, 2, 1, {'rule': 0}),
         q('LOCAL_INFLUENCE_MAP', 'low', None, 1, 0, {'variable': 0}),
         q('INFLUENCE_MAP_NODE_AT', fname, {'line': 1, 'chr': 0}),
         q('INFLUENCE_MAP_NODE_AT', fname, {'line': rng.randint(1, 30), 'chr': rng.randint(0, 20)}),
         q('INFLUENCE_MAP_NODE_AT', fname, {'chr': 3, 'line': rng.randint(1, 30)}),
         q('DEAD_RULES'), q('CONDITIONALLY_DEAD_RULES'), q('DEAD_AGENTS'), q('CONDITIONALLY_DEAD_AGENTS'),
         q('NON_WEAKLY_REVERSIBLE_TRANSITIONS'), q('CONSTRAINTS'), q('POLYMERS', None, None),
         q('POLYMERS', 'low', 'high'), q('POLYMERS', None, 'high'), q('POLYMERS', 'high', None)]
    return r


def sim_requests(q, rng):
    stop = rng.choice(['[E] > 300', '[E] > 1000 || [T] > 20', '[T] > 1', '[E] > 50'])
    return [q('SimulationInfo'), q('SimulationPause'), q('SimulationDetailLogMessage'), q('SimulationDelete'),
            q('SimulationStart', {'plot_period': rng.choice([0.5, 1.0, 1, 0.01]), 'pause_condition': stop,
                                  'seed': rng.randint(1, 1000), 'store_trace': rng.random() < 0.5}),
            q('SimulationInfo'), q('SimulationEfficiency'), q('SimulationParameter'),
            q('SimulationDetailPlot', {'offset': None, 'nb_points': None}),
            q('SimulationDetailPlot', {'offset': 0, 'nb_points': 3}),
            q('SimulationIntervention', '$SNAPSHOT "s.ka"'), q('SimulationIntervention', '$DIN "x.json" [true]'),
            q('SimulationIntervention', '$PRINT "hi" > "f.txt"'), q('SimulationIntervention', 'nope ('),
            q('SimulationContinue', '[E] > 1500 || [T] > 40'), q('SimulationPause'),
            q('SimulationIntervention', '$DIN "x.json" [false]'), q('SimulationCatalogSnapshot'),
            q('SimulationCatalogDIN'), q('SimulationCatalogFileLine'), q('SimulationDetailSnapshot', 's.ka'),
            q('SimulationDetailSnapshot', 'nope'), q('SimulationDetailDIN', 'x.json'),
            q('SimulationDetailFileLine', 'f.txt'), q('SimulationDetailLogMessage'), q('SimulationTrace'),
            q('SimulationOutputsZip'), q('SimulationContinue', 'bad ('), q('SimulationInfo'), q('SimulationDelete'),
            q('SimulationInfo')]


def corpus_sessions(args, files):
    S = {}
    for k, f in enumerate(files):
        rng = random.Random(args.seed * 7919 + k)
        text = read(f)
        if len(text) > 200000:
            continue
        ast = ast_of(args.kamoha, text)
        q = Ids()
        fname = 'model.ka'
        r = [q('FileCreate', 0, fname, text), q('FileCatalog'), q('FileGet', fname),
             q('ProjectParse', rng.choice(['compatible_patterns', 'no_sharing', 'max_sharing']), [])]
        r += kasa_requests(q, rng, fname)
        r += sim_requests(q, rng)
        if ast is not None:
            r += [q('ProjectOverwrite', 'over.ka', ast), q('FileCatalog'), q('FileGet', 'over.ka'),
                  q('ProjectParse', 'compatible_patterns', [['nope', 2]]), q('INIT', ast), q('DEAD_RULES'),
                  q('CONTACT_MAP', 'low'), q('INFLUENCE_MAP_NODE_AT', 'over.ka', {'line': 3, 'chr': 2})]
        r += [q('FileUpdate', 'model.ka', text + '\n%var: \'zz\' 1\n'), q('FileMove', 1, fname),
              q('FileDelete', fname), q('FileCatalog'), q('ProjectParse', 'compatible_patterns', []), q('Nope')]
        S['corpus-%04d' % k] = r
    return S


def scripted_sessions(args, files):
    S = {}
    a = '%agent: A(x{u p})\nA(x{u}) -> A(x{p}) @ 1\n%init: 10 A()\n%obs: \'a\' |A(x{p})|\n'
    q = Ids()
    S['empty'] = [q('FileCatalog'), q('ProjectParse', 'compatible_patterns', []), q('DEAD_RULES'),
                  q('CONTACT_MAP', None), q('INFLUENCE_MAP_NODE_AT', 'x', {'line': 1, 'chr': 1}),
                  q('SimulationInfo'), q('SimulationStart', {'plot_period': 1, 'pause_condition': '[T]>1',
                                                             'seed': 9, 'store_trace': False}),
                  q('Nope'), q('FileGet', 'x')]
    q = Ids()
    S['parse-errors'] = [q('FileCreate', 0, 'a.ka', '%agent: A(x'), q('ProjectParse', 'compatible_patterns', []),
                         q('DEAD_RULES'), q('FileUpdate', 'a.ka', a + '%var: \'v\' |B()|\n'),
                         q('ProjectParse', 'compatible_patterns', []), q('DEAD_RULES'),
                         q('FileUpdate', 'a.ka', a), q('ProjectParse', 'compatible_patterns', [['v', 3]]),
                         q('ProjectParse', 'max_sharing', [['a', 1.5]]), q('DEAD_RULES'),
                         q('INFLUENCE_MAP_NODE_AT', 'a.ka', {'line': 2, 'chr': 3})]
    q = Ids()
    S['bad-args'] = [q('FileCreate', 0, 'a.ka', a), q('ProjectParse', 'compatible_patterns', []),
                     b'[3,["ProjectParse","bad",[]]]', b'[4,["ProjectParse","no_sharing",[["x"]]]]',
                     b'[5,["ProjectParse","no_sharing",[["x","1"]]]]', b'[6,["CONTACT_MAP","huge"]]',
                     b'[7,["CONTACT_MAP",3]]', b'[8,["POLYMERS","low"]]', b'[9,["LOCAL_INFLUENCE_MAP","low",1,1]]',
                     b'[10,["INFLUENCE_MAP_NEXT_NODE",{"rule":"x"}]]', b'[11,["INFLUENCE_MAP_NODE_AT","a.ka",{"line":1}]]',
                     b'[12,["SimulationStart",{"plot_period":NaN,"pause_condition":"[T]>1","seed":1,"store_trace":false}]]',
                     b'[13,["SimulationStart",{"plot_period":1,"pause_condition":"[T]>1","seed":1}]]',
                     b'[14,["SimulationDetailPlot",{"offset":1}]]', b'[15,["INIT",{}]]', b'[16,["DEAD_RULES",1]]',
                     b'[17,["FileCatalog"]] x', b'[18,["SimulationInfo"],1]', b'garbage', b'[19,["Nope"]]',
                     b'{', b'', b'[20,["SimulationStart",{"plot_period":Infinity,"pause_condition":"[T]>1","seed":1,"store_trace":false}]]',
                     b'[21,["SimulationStart",{"plot_period":1,"pause_condition":"[T]>1","seed":1,"store_trace":false}]]',
                     b'[22,["SimulationInfo"]]']
    q = Ids()
    S['kamoha-negative'] = [q('FileCreate', 0, 'a.ka', a), q('FileCreate', -1, 'b.ka', a), q('FileCatalog'),
                            q('FileCreate', 0, 'c.ka', a), q('FileMove', -2, 'a.ka'), q('FileGet', 'c.ka'),
                            q('FileCatalog'), q('ProjectParse', 'compatible_patterns', [])]
    q = Ids()
    # UB-25: a plot offset past the end killed KaSimAgent (the session ended
    # in SAME(timeout)); with the fix (patched oracle) the plot is empty and
    # the session goes on (plain SAME): this scenario no longer exercises a
    # dead KaSimAgent behind the switchman
    S['kasim-dies'] = [q('FileCreate', 0, 'a.ka', a), q('ProjectParse', 'compatible_patterns', []),
                       q('SimulationStart', {'plot_period': 1, 'pause_condition': '[T]>3', 'seed': 4,
                                             'store_trace': False}),
                       q('SimulationDetailPlot', {'offset': 100000, 'nb_points': 2}), q('SimulationInfo')]
    q = Ids()
    S['overwrite'] = [q('FileCreate', 0, 'a.ka', a), q('ProjectParse', 'compatible_patterns', []),
                      b'[3,["ProjectOverwrite","b.ka",{"filenames":[]}]]', b'[4,["ProjectOverwrite","b.ka",3]]',
                      q('FileCatalog'), b'[6,["INIT",{"filenames":["x"]}]]', q('DEAD_RULES')]
    return S


def random_sessions(args, files):
    S = {}
    small = [f for f in files if os.path.getsize(f) < 6000]
    for k in range(args.random):
        rng = random.Random(args.seed * 1000003 + k)
        q = Ids()
        ids = ['a.ka', 'b.ka', 'c']
        r = []
        for i in range(rng.randint(4, 30)):
            x = rng.random()
            if x < 0.15:
                r.append(q('FileCreate', rng.choice([0, 0, 1, 2, 5]), rng.choice(ids), read(rng.choice(small))))
            elif x < 0.25:
                r.append(q('ProjectParse', rng.choice(['compatible_patterns', 'no_sharing']), []))
            elif x < 0.3:
                r.append(q(rng.choice(['FileUpdate']), rng.choice(ids), read(rng.choice(small))))
            elif x < 0.35:
                r.append(q('FileMove', rng.choice([0, 1, 3]), rng.choice(ids)))
            elif x < 0.4:
                r.append(q('FileDelete', rng.choice(ids)))
            elif x < 0.45:
                r.append(q(rng.choice(['FileCatalog', 'FileGet']), *( [rng.choice(ids)] if rng.random() < .5 else [])))
            elif x < 0.7:
                r.append(rng.choice(kasa_requests(q, rng, rng.choice(ids))))
            else:
                sr = sim_requests(q, rng)
                r.append(rng.choice(sr))
        S['random-%06d' % (args.seed * 1000003 + k)] = r
    return S


def recorded_sessions(args):
    S = {}
    for f in sorted(glob.glob(args.recorded)) if args.recorded else []:
        reqs = []
        seed = 500
        prev_info = False
        for p in open(f, 'rb').read().split(D):
            if not p.strip():
                continue
            try:
                j = json.loads(p)
                d = j[1]
                if d[0] == 'SimulationStart' and d[1].get('seed') is None:
                    seed += 1
                    d[1]['seed'] = seed
                if d == ['SimulationInfo'] and prev_info:
                    continue
                prev_info = d == ['SimulationInfo']
                reqs.append(js(j))
            except Exception:
                reqs.append(p)
        S['rec-' + os.path.basename(f)] = reqs
    return S


def malformed_sessions(args, files):
    S = {}
    rng = random.Random(args.seed)
    a = '%agent: A(x{u p})\nA(x{u}) -> A(x{p}) @ 1\n%init: 10 A()\n'
    q = Ids()
    base = [q('FileCreate', 0, 'a.ka', a), q('ProjectParse', 'compatible_patterns', []), q('DEAD_RULES'),
            q('CONTACT_MAP', 'high'), q('LOCAL_INFLUENCE_MAP', 'low', 1, 1, 0, {'rule': 0}),
            q('SimulationStart', {'plot_period': 1, 'pause_condition': '[T]>2', 'seed': 3, 'store_trace': True}),
            q('SimulationDetailPlot', {'offset': 0, 'nb_points': 2}), q('SimulationIntervention', '$SNAPSHOT "s.ka"'),
            q('POLYMERS', 'low', 'low'), q('FileGet', 'a.ka')]
    for k in range(args.mutants):
        m = list(base)
        i = rng.randrange(len(m))
        b = bytearray(m[i])
        for _ in range(rng.randint(1, 3)):
            j = rng.randrange(len(b) + 1)
            op = rng.randrange(3)
            if op == 0 and b:
                del b[j:j + rng.randint(1, 4)]
            elif op == 1:
                b[j:j] = bytes([rng.choice(b'[]{}",:0123456789-.eE \\/\n\x00\xffnulrtaxyz')])
            elif b:
                b[min(j, len(b) - 1)] = rng.randrange(256)
        m[i] = bytes(b).replace(D, b'')
        S['mut-%06d' % (args.seed * 1000 + k)] = m
    return S


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--left', required=True)
    ap.add_argument('--right', required=True)
    ap.add_argument('--out', required=True)
    ap.add_argument('--kamoha', default=os.path.join(ROOT, '_build/install/default/bin/KaMoHa'))
    ap.add_argument('--sources', default='scripted,corpus,random,malformed,recorded')
    ap.add_argument('--random', type=int, default=300)
    ap.add_argument('--mutants', type=int, default=300)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--recorded', default='')
    ap.add_argument('--only', default='')
    ap.add_argument('--keep', action='store_true', help='keep the answers of identical sessions too')
    ap.add_argument('--kamoha-rec', default='', help='record the input of the left KaMoHa in this directory')
    ap.add_argument('--jobs', type=int, default=int(os.environ.get('JOBS', '8')))
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    if G and G.mode == 'replay':
        args.left_exe = None
    else:
        args.left_exe = mkbin(args.left, os.path.join(args.out, 'bin-left'), args.kamoha_rec)
    args.right_exe = mkbin(args.right, os.path.join(args.out, 'bin-right'))
    files = corpus_files()
    src = args.sources.split(',')
    S = {}
    if 'scripted' in src:
        S.update({'scripted-' + k: v for k, v in scripted_sessions(args, files).items()})
    if 'corpus' in src:
        S.update(corpus_sessions(args, files))
    if 'random' in src:
        S.update(random_sessions(args, files))
    if 'malformed' in src:
        S.update(malformed_sessions(args, files))
    if 'recorded' in src:
        S.update(recorded_sessions(args))
    if args.only:
        S = {k: v for k, v in S.items() if args.only in k}
    counts = {}
    with ThreadPoolExecutor(args.jobs) as ex, open(os.path.join(args.out, 'results.txt'), 'w') as log:
        for name, res, detail in ex.map(lambda kv: compare(args, *kv), sorted(S.items())):
            counts[res] = counts.get(res, 0) + 1
            log.write('%s %s\n' % (res, name))
            log.flush()
            if res == 'DIFF':
                print('DIFF', name, detail[:1500].replace('\n', ' | '), flush=True)
    print('switchman_compare:', ' '.join('%s=%d' % kv for kv in sorted(counts.items())), 'sessions=%d' % len(S))
    if G:
        print('golden %s: %s (flavour %s)' % (G.mode, G.root, golden.flavour()))
        if G.mode == 'record':
            golden.provenance_to(G.root)
    sys.exit(1 if counts.get('DIFF') else 0)


if __name__ == '__main__':
    main()
