#!/usr/bin/env python3
"""Replay a recorded KappaSwitchman request stream against two KappaSwitchman
binaries (one next to the OCaml KaSimAgent, one next to the Rust one) and
compare the responses.

usage: diff_sw.py SWITCHMAN_A SWITCHMAN_B REQFILE [OUTDIR]

Null seeds are made fixed; SimulationInfo requests the client sent while
the simulation was running are replaced by a settle loop (polls with ids
>= 900000, not compared) followed by one SimulationInfo.

Golden files (dev/oracle/golden.py, harness "agent_sw"): with KAPPA_GOLDEN=SET
the answers of SWITCHMAN_A (the OCaml stack; keyed by the requests) come from
the golden set and SWITCHMAN_A is not run; KAPPA_GOLDEN_RECORD=STAGE records
them.
"""
import json, os, subprocess, sys
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import golden  # noqa: E402

D = b'\x1e'

def reqs_of(path):
    out = []
    seed = 500
    prev_info = False
    for p in open(path, 'rb').read().split(D):
        if not p.strip():
            continue
        j = json.loads(p)
        d = j[1]
        if d[0] == 'SimulationStart' and d[1].get('seed') is None:
            seed += 1
            d[1]['seed'] = seed
        # collapse runs of SimulationInfo (client polling loops)
        if d == ['SimulationInfo'] and prev_info:
            continue
        prev_info = d == ['SimulationInfo']
        out.append(j)
    return out

class Sw:
    def __init__(self, exe):
        self.p = subprocess.Popen([exe, '--delimiter', '\\x1e'], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.buf = b''
        self.pid = 900000

    def ask(self, j):
        self.p.stdin.write(json.dumps(j).encode() + D)
        self.p.stdin.flush()
        while D not in self.buf:
            c = os.read(self.p.stdout.fileno(), 65536)
            if not c:
                return None
            self.buf += c
        r, self.buf = self.buf.split(D, 1)
        return r

    def settle(self):
        while True:
            self.pid += 1
            r = self.ask([self.pid, ['SimulationInfo']])
            if r is None:
                return
            d = json.loads(r)[1]
            if d[0] != 'Ok' or not d[1]['simulation_info_progress']['simulation_progress_is_running']:
                return

def run(exe, reqs):
    s = Sw(exe)
    out = []
    for j in reqs:
        r = s.ask(j)
        if r is None:
            out.append(b'<dead>')
            break
        out.append(r)
        if j[1][0] in ('SimulationStart', 'SimulationContinue'):
            s.settle()
    s.p.stdin.close()
    s.p.wait(timeout=30)
    return out

a, b, path = sys.argv[1:4]
reqs = reqs_of(path)
try:
    ra = golden.call(golden.store('agent_sw'), {'reqs': reqs}, lambda: run(a, reqs), os.path.basename(path))
except golden.Missing:
    print('DIFF %s (%d requests): no golden record' % (path, len(reqs)))
    sys.exit(1)
rb = run(b, reqs)
if len(sys.argv) > 4:
    os.makedirs(sys.argv[4], exist_ok=True)
    open(os.path.join(sys.argv[4], 'a.out'), 'wb').write(b'\n'.join(ra))
    open(os.path.join(sys.argv[4], 'b.out'), 'wb').write(b'\n'.join(rb))
ok = ra == rb
if not ok:
    for i, (x, y) in enumerate(zip(ra, rb)):
        if x != y:
            print('first diff at %d (%s):\n A %s\n B %s' % (i, json.dumps(reqs[i])[:150], x[:400], y[:400]))
            break
    else:
        print('lengths', len(ra), len(rb))
print('%s %s (%d requests)' % ('OK' if ok else 'DIFF', path, len(reqs)))
