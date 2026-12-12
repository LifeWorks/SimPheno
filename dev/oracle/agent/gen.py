#!/usr/bin/env python3
"""Make request scenarios from the recorded SimulationLoad requests.

usage: gen.py CORPUSDIR OUTDIR [NFUZZ]
"""
import glob, json, os, random, sys

D = b'\x1e'
corpus, outdir = sys.argv[1], sys.argv[2]
nfuzz = int(sys.argv[3]) if len(sys.argv) > 3 else 0
os.makedirs(outdir, exist_ok=True)

def loads(model_dir):
    out = []
    for f in sorted(glob.glob(model_dir + '/*.req')):
        for p in open(f, 'rb').read().split(D):
            if b'"SimulationLoad"' in p[:60]:
                out.append(json.loads(p))
    return out

def agent_names(load):
    try:
        return [s['name']['val'] for s in load['data'][1]['ast']['signatures']]
    except Exception:
        return []

class Seq:
    def __init__(self):
        self.l = []
        self.i = 0
    def add(self, data):
        self.i += 1
        if isinstance(data, str) and data.startswith('@'):
            self.l.append(data)
        else:
            self.l.append(json.dumps({'id': self.i, 'data': data}, separators=(',', ':')))
    def write(self, path):
        with open(path, 'w') as f:
            f.write('\n'.join(self.l) + '\n')

def start(pause, seed, trace=True, period=1.0):
    return ['SimulationStart', {'plot_period': period, 'pause_condition': pause, 'seed': seed, 'store_trace': trace}]

def plot(o, n):
    return ['SimulationDetailPlot', {'offset': o, 'nb_points': n}]

def interventions(names):
    l = ['$SNAPSHOT "snap.ka"', '$SNAPSHOT "snap.ka"', '$SNAPSHOT "snap.ka"', '$SNAPSHOT "s.dot"', '$SNAPSHOT "s.json"', '$SNAPSHOT "noext"',
         '$PRINT "hello" > "f.txt"', '$PRINT "x".[E] > "f.txt"', '$PRINT "y" > "g.txt"', '$PRINT "to log ".[T]',
         '$DIN "flux.json" [true]', '$DIN "flux.html" [true]', '$DIN "fl.dot" [true]', '$DIN "flux.json" [true]',
         'this is not kappa', '$PRINT "unterminated', '$STOP', '$PLOTENTRY', '$TRACK |A()| [true]', '$UPDATE \'nonexistent\' 3',
         '$SNAPSHOT "a.ka" ; $PRINT "two" ; $PRINT "effects"', '']
    for n in names[:2]:
        l += ['$ADD 2 %s()' % n, '$DEL 1 %s()' % n, '$PRINT "count ".|%s()|' % n, '$APPLY 1 %s() -> %s()' % (n, n)]
    # interventions that raise after changing the graph (models with a
    # variable 'neg' used as a rate, dev/oracle/agent/models)
    for n in names[:1]:
        l += ['$ADD 2 %s() ; $UPDATE \'neg\' -1' % n, '$PRINT "E=".[E]', '$SNAPSHOT "after.ka"', '$DEL 1 %s()' % n,
              '$UPDATE \'neg\' 100', '$PRINT "count ".|%s()|' % n]
    return l

def scenario(load, names):
    s = Seq()
    s.add(load['data'])
    for r in ['SimulationInfo', 'SimulationParameter', 'SimulationPause', 'SimulationTrace', 'SimulationCatalogSnapshot',
              'SimulationEfficiency', 'SimulationOutputsZip', 'SimulationDetailLogMessage', ['SimulationContinue', '[E] > 1'],
              ['SimulationIntervention', '$PRINT "x"'], 'SimulationDelete']:
        s.add(r)
    s.add(start('[E] > 150', 42))
    for r in ['SimulationInfo', 'SimulationEfficiency', 'SimulationParameter', 'SimulationDetailLogMessage']:
        s.add(r)
    for o, n in ((None, None), (2, None), (None, 3), (1, 2), (None, 0), (0, 100000)):
        s.add(plot(o, n))
    for i in interventions(names):
        s.add(['SimulationIntervention', i])
    s.add(['SimulationContinue', '[E] > 300'])
    s.add('SimulationInfo')
    s.add(['SimulationIntervention', '$DIN "flux.json" [false]'])
    s.add(['SimulationIntervention', '$DIN "fl.dot" [false]'])
    for c in ('bad (', '[T] = 3', '[E] > 300', '|Z()| > 2', '[true]'):
        s.add(['SimulationContinue', c])
        s.add('SimulationInfo')
    s.add('@DETAILS')
    s.add('SimulationDetailLogMessage')
    s.add('SimulationTrace')
    s.add('SimulationOutputsZip')
    s.add(start('[E] > 10', 1))
    s.add('SimulationDelete')
    s.add('SimulationInfo')
    s.add('@DETAILS')
    s.add(start('[T] > 2 || [E] > 400', 7, trace=False, period=0.5))
    for r in ['SimulationInfo', plot(None, None), 'SimulationDetailLogMessage', 'SimulationOutputsZip', 'SimulationTrace']:
        s.add(r)
    s.add('@DETAILS')
    s.add('SimulationDelete')
    s.add(start('[E] > ', 3))
    s.add(start('[T] = 2', 3))
    s.add(start('|Q(x)| > 2', 3))
    s.add('SimulationInfo')
    s.add('SimulationDelete')
    s.add(start('[E] > 50', None, period=-1.0))
    s.add('SimulationInfo')
    s.add(plot(None, None))
    s.add('SimulationDetailLogMessage')
    s.add(plot(100000, None))
    return s

def fuzz(loads_all, rng):
    s = Seq()
    pool_names = []
    for _ in range(rng.randint(5, 40)):
        k = rng.random()
        if k < 0.08 or not s.l:
            ld = rng.choice(loads_all)
            pool_names = agent_names(ld)
            s.add(ld['data'])
        elif k < 0.2:
            s.add(start(rng.choice(['[E] > %d' % rng.randint(0, 300), '[T] > %g' % rng.choice([0.5, 1, 3]), '[true]', '[false] || [E] > 20', 'bad']),
                        rng.choice([None, rng.randint(0, 10**6)]), trace=rng.random() < 0.5, period=rng.choice([0.1, 1.0, 0.0, -1.0, 3])))
        elif k < 0.3:
            s.add(['SimulationContinue', rng.choice(['[E] > %d' % rng.randint(0, 600), '[T] > 4', 'x', '[true]'])])
        elif k < 0.45:
            s.add(['SimulationIntervention', rng.choice(interventions(pool_names))])
        elif k < 0.5:
            s.add('@DETAILS')
        elif k < 0.55:
            s.add(plot(rng.choice([None, 0, 1, 5, 1000, -1]), rng.choice([None, 0, 1, 5, 1000, -2])))
        else:
            s.add(rng.choice(['SimulationInfo', 'SimulationDelete', 'SimulationPause', 'SimulationParameter', 'SimulationTrace',
                              'SimulationOutputsZip', 'SimulationEfficiency', 'SimulationDetailLogMessage', 'SimulationCatalogDIN',
                              'SimulationCatalogFileLine', 'SimulationCatalogSnapshot', ['SimulationDetailSnapshot', 'snap.ka'],
                              ['SimulationDetailFileLine', 'f.txt'], ['SimulationDetailDIN', 'flux.json']]))
    return s

all_loads = []
for d in sorted(glob.glob(corpus + '/*')):
    ls = loads(d)
    if not ls:
        continue
    all_loads.append(ls[0])
    scenario(ls[0], agent_names(ls[0])).write(os.path.join(outdir, os.path.basename(d) + '.req'))
rng = random.Random(20261210)
for i in range(nfuzz):
    fuzz(all_loads, rng).write(os.path.join(outdir, 'fuzz%03d.req' % i))
print(len(all_loads), 'models')
