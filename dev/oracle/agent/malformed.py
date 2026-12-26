#!/usr/bin/env python3
"""Malformed requests: the OCaml and Rust KaSimAgent must die (or answer)
identically (stdout, stderr, exit code).

usage: malformed.py OCAML_AGENT RUST_AGENT LOAD_REQ [OUTDIR [NMUT]]

NMUT (default 400): random byte-level mutants of valid messages (seeded,
so the same mutants every run) are sent after the fixed cases.

LOAD_REQ: a file holding one valid SimulationLoad message (its ast is
reused for the SimulationLoad cases).

Golden files (dev/oracle/golden.py, harness "agent_malformed"): with
KAPPA_GOLDEN=SET the OCaml outcome of each case (keyed by its messages) comes
from the golden set and OCAML_AGENT is not run; KAPPA_GOLDEN_RECORD=STAGE
records them.
"""
import json, os, subprocess, sys
sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), '..'))
import golden  # noqa: E402

D = b'\x1e'

def cases(load):
    j = json.loads(load)
    ast = json.dumps(j['data'][1]['ast'], separators=(',', ':')).encode()
    def ld(sharing=b'"compatible_patterns"', a=ast, ov=b'[]', extra=b''):
        return (b'{"id":1,"data":["SimulationLoad",{"pattern_sharing":' + sharing + b',"ast":' + a
                + b',"variable_overwritten":' + ov + extra + b'}]}')
    info = b'{"id":2,"data":"SimulationInfo"}'
    c = [
        [b''], [b' '], [b'x'], [b'{'], [b'}'], [b'[]'], [b'null'], [b'{"id":1'], [b'{"id":1,'],
        [b'{"id" 1}'], [b'{id:1,data:"SimulationInfo"}'], [b'{"id":"1","data":"SimulationInfo"}'],
        [b'{"id":"0x1F","data":"SimulationInfo"}'], [b'{"id":"abc","data":"SimulationInfo"}'],
        [b'{"id":1.5,"data":"SimulationInfo"}'], [b'{"id":1e3,"data":"SimulationInfo"}'],
        [b'{"id":99999999999999999999,"data":"SimulationInfo"}'],
        [b'{"id":4611686018427387903,"data":"SimulationInfo"}'],
        [b'{"id":4611686018427387904,"data":"SimulationInfo"}'],
        [b'{"id":-4611686018427387904,"data":"SimulationInfo"}'],
        [b'{"id":-4611686018427387905,"data":"SimulationInfo"}'],
        [b'{"id":01,"data":"SimulationInfo"}'], [b'{"id":-0,"data":"SimulationInfo"}'],
        [b'{"id":-,"data":"SimulationInfo"}'], [b'{"id":true,"data":"SimulationInfo"}'],
        [b'{}'], [b'{"id":1}'], [b'{"data":"SimulationInfo"}'], [b'{"x":1}'],
        [b'{"id":1,"data":"SimulationInfo" "x":2}'], [b'{"id":1,"data":"SimulationInfo",}'],
        [b'{"id":1,"data":"SimulationInfo"},'],
        [b'{"id":1,"data":"Foo"}'], [b'{"id":1,"data":<Foo>}'], [b'{"id":1,"data":["Foo",1]}'],
        [b'{"id":1,"data":"SimulationContinue"}'], [b'{"id":1,"data":["SimulationInfo"]}'],
        [b'{"id":1,"data":["SimulationInfo",1]}'], [b'{"id":1,"data":<SimulationInfo>}'],
        [b'{"id":1,"data":< SimulationInfo >}'], [b'{"id":1,"data":<"SimulationInfo">}'],
        [b'{"id":1,"data":<SimulationInfo:1>}'], [b'{"id":1,"data":<SimulationContinue>}'],
        [b'{"id":1,"data":<SimulationContinue:"[T]>0">}'],
        [b'{"id":1,"data":<SimulationContinue : "x" >}'],
        [b'{"id":1,"data":["SimulationContinue" "x"]}'], [b'{"id":1,"data":["SimulationContinue",3]}'],
        [b'{"id":1,"data":["SimulationContinue","x" 3]}'], [b'{"id":1,"data":["SimulationContinue","x",3]}'],
        [b'{"id":1,"data":[SimulationContinue,"x"]}'], [b'{"id":1,"data":3}'], [b'{"id":1,"data":{}}'],
        [b'{"id":1,"data":"Simulation\\u0049nfo"}'], [b'{"id":1,"data":"SimulationInfo\\q"}'],
        [b'{"id":1,"data":"\\ud800"}'], [b'{"id":1,"data":"\\ud800\\u0041"}'], [b'{"id":1,"data":"\\ud800x"}'],
        [b'{"id":1,"data":"\\ud83d\\ude00"}'], [b'{"id":1,"data":"\\u12"}'], [b'{"id":1,"data":"\xff\xfe\x01\t"}'],
        [b'{"id":1,"data":"abc'], [b'{"id":1,"data":"abc\\'],
        [b'\n\n  {"id"\n:\n1, "data": x}'], [b'/* c */{"id":1, // c\n "data":"SimulationInfo"}', info],
        [b'{"id":1, /* never closed'], [b'{"id":1, /* never\n closed\n'], [b'{"id":1 // c'],
        [b'{"id":1,"data":"SimulationInfo","x":[1,{"a":(1,2)},<A:3>,<B>,"s\\u00e9",true,null,NaN,-Infinity,Infinity,1.5e3,-2,{}],"y":()}', info],
        [b'{"x":[1,},"id":1}'], [b'{"x":(1 2),"id":1}'], [b'{"x":<A 3>,"id":1}'], [b'{"x":<1>,"id":1}'],
        [b'{"x":"a\\qb","id":1}'], [b'{"x":"abc'], [b'{"x":{a:1, "b" :2},"id":1,"data":"SimulationInfo"}', info],
        [b'{"x":{1:2},"id":1}'], [b'{"x":tru,"id":1}'], [b'{"x":@,"id":1}'], [b'{"x":-,"id":1}'], [b'{"x":1.,"id":1}'],
        [b'{"id":1,"data":"SimulationInfo"} ' + b'z' * 50],
        [b'{"id":1,"data":' + b'y' * 50 + b'}'], [b'{"id":1,"data":"SimulationInfo"' + b'\n' + b'w' * 40 + b'\nmore'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":"x"}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":1}]}'],
        [b'{"id":1,"data":["SimulationStart",{}]}'], [b'{"id":1,"data":["SimulationStart",3]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":1,"pause_condition":"[T]>1","seed":null,"store_trace":"true"}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":"NaN","pause_condition":"[T]>1","seed":"12","store_trace":false}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":"1_0","pause_condition":"[T]>1","seed":1.5,"store_trace":false}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":"0x10","pause_condition":3,"seed":1,"store_trace":false}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":1,"pause_condition":"x","seed":1,"store_trace":1}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":1,"pause_condition":"x","seed":nul,"store_trace":true}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":-Infinity,"pause_condition":"x","seed":1,"store_trace":true}]}'],
        [b'{"id":1,"data":["SimulationStart",{"plot_period":1,"seed":1,"store_trace":true,"z":[1]}]}'],
        [b'{"id":1,"data":["SimulationDetailPlot",{"offset":null}]}'],
        [b'{"id":1,"data":["SimulationDetailPlot",{"offset":1,"nb_points":"x"}]}'],
        [b'{"id":1,"data":["SimulationDetailPlot",{"offset":1,"nb_points":"2"}]}'],
        [b'{"id":1,"data":["SimulationDetailPlot",{"nb_points":null}]}'],
        [b'{"id":1,"data":<SimulationDetailPlot:{"offset":null,"nb_points":null}>}'],
        [ld(), info], [ld(sharing=b'"bad"')], [ld(sharing=b'3')], [ld(sharing=b'(1)')], [ld(sharing=b'')],
        [ld(ov=b'[["a",1]]'), info], [ld(ov=b'[["a"]]')], [ld(ov=b'[("a",1)]'), info], [ld(ov=b'[["a",1,2,[3]]]'), info],
        [ld(ov=b'[["a","1.5"]]'), info], [ld(ov=b'[["a","x"]]')], [ld(ov=b'[["a",1)]')], [ld(ov=b'[("a",1]]')],
        [ld(ov=b'[["a",true]]')], [ld(ov=b'[[]]')], [ld(ov=b'[()]')], [ld(ov=b'[[1,1]]')], [ld(ov=b'{}')],
        [ld(ov=b'[["a",99999999999999999999]]')], [ld(ov=b'[["a",<A>]]')], [ld(ov=b'[["a",1],]')],
        [ld(a=b'3')], [ld(a=b'{}')], [ld(a=b'(1)')], [ld(a=b'<A>')], [ld(a=b'[')], [ld(a=b'{"x":1,}')],
        [ld(a=ast[:-1] + b',"zz":NaN}')], [ld(a=ast[:200])],
        [b'{"id":1,"data":["SimulationLoad",{"ast":' + ast + b'}]}'],
        [b'{"id":1,"data":["SimulationLoad",{}]}'],
        [ld(extra=b',"unknown":{"deep":[1,2,{"x":"y"}]}'), info],
        [b'{\r\n\t"id" : 1 ,\r\n /* a\nb\n */ "data"\t:\r\n\t"Bad"}'],
        [b'{"id":1,\n// x\n// y\n"data":"SimulationInfo"\n\n,\n\n"q":[1,\n2,\n?]}'],
        [b'{"id":1,"data":"SimulationInfo","q":"' + b'k' * 40 + b'\\x' + b'm' * 40 + b'"}'],
        [b'{"id":1,"data":"SimulationInfo","q":' + b'#' * 31 + b'}'],
        [b'{"id":1,"data":"SimulationInfo","q":' + b'#' * 32 + b'}'],
        [b'{"id":1,"data":"SimulationInfo","q":' + b'#' * 33 + b'}'],
        [b'{"id":1,"data":["SimulationIntervention","$ADD 1 A()"],"id":2}', info],
        [b'{"id":1,"data":"SimulationInfo","data":"Nope"}'],
    ]
    return c

def mutants(load, n):
    import random
    rnd = random.Random(20261211)
    valid = [
        b'{"id":1,"data":"SimulationInfo"}',
        b'{"id":7,"data":["SimulationIntervention","$ADD 2 A()"]}',
        b'{"id":3,"data":["SimulationStart",{"plot_period":1.5,"pause_condition":"[T] > 3","seed":42,"store_trace":true}]}',
        b'{"id":4,"data":["SimulationDetailPlot",{"offset":1,"nb_points":2}]}',
        b'{"id":5,"data":["SimulationContinue","[E] > 10"]}',
        b'{"id":6,"data":["SimulationDetailFileLine","f.txt"]}',
        b'{"id":8,"data":<SimulationDetailSnapshot:"s.ka">}',
        b'{"id":9,"data":"SimulationCatalogSnapshot","x":[1,-2.5e3,null,true,{"a":"\\u00e9\\n"},(1,2),<A:3>]}',
    ]
    j = json.loads(load)
    small = json.dumps({'id': 1, 'data': ['SimulationLoad', {'pattern_sharing': 'compatible_patterns',
                       'ast': j['data'][1]['ast'], 'variable_overwritten': []}]}, separators=(',', ':')).encode()
    alpha = b'{}[]()<>:,"\\/*-+.eE0123456789 \n\tabcdnrtuxNIfl\x00\xff\xc3\xa9\x1e'
    out = []
    for _ in range(n):
        base = small if rnd.random() < 0.1 else rnd.choice(valid)
        m = bytearray(base)
        for _ in range(rnd.randint(1, 3)):
            k = rnd.randrange(4)
            i = rnd.randrange(len(m) + 1)
            if k == 0 and len(m) > 1:
                del m[min(i, len(m) - 1):min(i, len(m) - 1) + rnd.randint(1, 4)]
            elif k == 1:
                m[i:i] = bytes([rnd.choice(alpha)])
            elif k == 2 and len(m) > 0:
                m[min(i, len(m) - 1)] = rnd.choice(alpha)
            else:
                j0 = rnd.randrange(len(m) + 1)
                m[i:i] = m[min(i, j0):max(i, j0)][:20]
        m = bytes(m)
        # the delimiter ends a message: keep the mutant one message
        parts = m.split(D)
        out.append([parts[0]] + ([b'{"id":2,"data":"SimulationInfo"}'] if rnd.random() < 0.3 else []))
    return out

def run(exe, msgs, tmp):
    inp = b''.join(m + D for m in msgs)
    p = subprocess.run([exe], input=inp, stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=60, cwd=tmp)
    return p.stdout, p.stderr, p.returncode

def main():
    o, r, load = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), open(sys.argv[3], 'rb').read().split(D)[0]
    out = sys.argv[4] if len(sys.argv) > 4 else None
    tmp = out or '.'
    os.makedirs(tmp, exist_ok=True)
    bad = 0
    nmut = int(sys.argv[5]) if len(sys.argv) > 5 else 400
    cs = cases(load) + mutants(load, nmut)
    G = golden.store('agent_malformed')
    for i, msgs in enumerate(cs):
        try:
            a = golden.call(G, {'msgs': msgs}, lambda: run(o, msgs, tmp), 'case%d' % i)
        except golden.Missing:
            a = ('no golden record',)
        b = run(r, msgs, tmp)
        if a != b:
            bad += 1
            print('DIFF case %d: %r' % (i, msgs[0][:120]))
            for k, (x, y) in enumerate(zip(a, b)):
                if x != y:
                    print('  %s ocaml: %r\n  %s rust:  %r' % (('stdout', 'stderr', 'rc')[k], x[-400:] if k < 2 else x,
                                                          ('stdout', 'stderr', 'rc')[k], y[-400:] if k < 2 else y))
    print('malformed: %d/%d identical' % (len(cs) - bad, len(cs)))
    return 1 if bad else 0

if __name__ == '__main__':
    sys.exit(main())
