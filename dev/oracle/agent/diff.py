#!/usr/bin/env python3
"""Differential driver for KaSimAgent.

usage: diff.py OCAML_AGENT RUST_AGENT REQFILE [OUTDIR]

REQFILE: requests separated by \\x1e (as recorded) or one JSON per line.
Null seeds are replaced by fixed ones. After SimulationStart /
SimulationContinue / SimulationPause the driver polls SimulationInfo (ids
>= 100000, not compared) until the simulation is not running, so that the
compared transcript does not depend on timing. Zip responses are compared
after masking the DOS time/date fields.

Golden files (dev/oracle/golden.py, harness "agent_direct"): with
KAPPA_GOLDEN=SET the OCaml transcript (keyed by the requests) comes from the
golden set and OCAML_AGENT is not run; KAPPA_GOLDEN_RECORD=STAGE records it.
"""
import base64, json, os, subprocess, sys, struct
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import golden  # noqa: E402

D = b'\x1e'

def read_reqs(path):
    data = open(path, 'rb').read()
    if D in data:
        parts = [p for p in data.split(D) if p.strip()]
    else:
        parts = [l for l in data.split(b'\n') if l.strip()]
    out = []
    seed = 1000
    for p in parts:
        if p.startswith(b'@'):
            out.append(p)
            continue
        try:
            j = json.loads(p)
        except Exception:
            out.append(p)
            continue
        d = j.get('data')
        if isinstance(d, list) and d and d[0] == 'SimulationStart' and isinstance(d[1], dict) and d[1].get('seed', 0) is None:
            seed += 1
            d[1]['seed'] = seed
            p = json.dumps(j, separators=(',', ':')).encode()
        out.append(p)
    return out

class Agent:
    def __init__(self, exe):
        self.p = subprocess.Popen([exe], stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        self.buf = b''
        self.poll_id = 100000

    def ask(self, req):
        self.p.stdin.write(req + D)
        self.p.stdin.flush()
        while D not in self.buf:
            c = os.read(self.p.stdout.fileno(), 65536)
            if not c:
                return None
            self.buf += c
        r, self.buf = self.buf.split(D, 1)
        return r

    def settle(self):
        for _ in range(100000):
            self.poll_id += 1
            r = self.ask(b'{"id":%d,"data":"SimulationInfo"}' % self.poll_id)
            if r is None:
                return
            j = json.loads(r)
            d = j['data']
            if d[0] != 'Ok' or not d[1][1]['simulation_info_progress']['simulation_progress_is_running']:
                return

    def close(self):
        self.p.stdin.close()
        rest = self.p.stdout.read()
        err = self.p.stderr.read()
        code = self.p.wait()
        return self.buf + rest, err, code

def mask_zip(r):
    try:
        j = json.loads(r)
    except Exception:
        return r
    d = j.get('data')
    if isinstance(d, list) and d[0] == 'Ok' and isinstance(d[1], list) and d[1][0] == 'SimulationOutputsZip':
        z = bytearray(base64.b64decode(d[1][1]))
        i = 0
        while i + 4 <= len(z):
            sig = z[i:i+4]
            if sig == b'PK\x03\x04':
                z[i+10:i+14] = b'\0\0\0\0'
                i += 30
            elif sig == b'PK\x01\x02':
                z[i+12:i+16] = b'\0\0\0\0'
                i += 46
            else:
                i += 1
        d[1][1] = base64.b64encode(bytes(z)).decode()
        return json.dumps(j, separators=(',', ':')).encode()
    return r

def run(exe, reqs):
    a = Agent(exe)
    out = []
    nid = 200000
    for q in reqs:
        if q.startswith(b'@DETAILS'):
            for cat, det in (('SimulationCatalogFileLine', 'SimulationDetailFileLine'), ('SimulationCatalogDIN', 'SimulationDetailDIN'), ('SimulationCatalogSnapshot', 'SimulationDetailSnapshot')):
                nid += 1
                r = a.ask(b'{"id":%d,"data":"%s"}' % (nid, cat.encode()))
                if r is None:
                    break
                out.append(r)
                try:
                    ids = json.loads(r)['data'][1][1]
                except Exception:
                    ids = []
                for i in ids + ['nonexistent']:
                    nid += 1
                    r = a.ask(json.dumps({'id': nid, 'data': [det, i]}, separators=(',', ':')).encode())
                    if r is None:
                        break
                    out.append(r)
            continue
        r = a.ask(q)
        if r is None:
            break
        out.append(mask_zip(r))
        try:
            k = json.loads(q)['data']
            k = k[0] if isinstance(k, list) else k
        except Exception:
            k = None
        if k in ('SimulationStart', 'SimulationContinue', 'SimulationPause'):
            a.settle()
    rest, err, code = a.close()
    return out, rest, err, code

def main():
    oc, rs, path = sys.argv[1:4]
    outdir = sys.argv[4] if len(sys.argv) > 4 else None
    reqs = read_reqs(path)
    try:
        ro = golden.call(golden.store('agent_direct'), {'reqs': reqs}, lambda: run(oc, reqs), os.path.basename(path))
    except golden.Missing:
        print('DIFF %s (%d requests): no golden record' % (path, len(reqs)))
        sys.exit(1)
    rr = run(rs, reqs)
    if outdir:
        os.makedirs(outdir, exist_ok=True)
        for n, r in (('ocaml', ro), ('rust', rr)):
            with open(os.path.join(outdir, n + '.out'), 'wb') as f:
                f.write(b'\n'.join(r[0]) + b'\n--rest--\n' + r[1] + b'\n--err--\n' + r[2] + b'\n--code %d\n' % r[3])
    ok = ro == rr
    if not ok:
        for i, (a, b) in enumerate(zip(ro[0], rr[0])):
            if a != b:
                print('first diff at response %d:\n O %s\n R %s' % (i, a[:600], b[:600]))
                break
        else:
            print('lengths %d %d; rest %r %r; err %r %r; code %d %d' % (len(ro[0]), len(rr[0]), ro[1][:200], rr[1][:200], ro[2][:300], rr[2][:300], ro[3], rr[3]))
    print('%s %s (%d requests)' % ('OK' if ok else 'DIFF', path, len(reqs)))
    sys.exit(0 if ok else 1)

main()
