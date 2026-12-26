#!/usr/bin/env python3
"""Differential test of the Rust KaMoHa against OCaml's (Phase 10).

usage: kamoha_compare.py --ocaml KAMOHA --rust KAMOHA --out DIR
                         [--random N] [--mutants N] [--seed S] [--jobs J]
                         [--sources scripted,corpus,random,malformed]

Each session is a list of messages sent to a fresh agent of each side.
Interactive mode: one message at a time, waiting for its answer (or a
timeout, or the end of the output); batch mode: every message at once on
stdin. stdout (the answers), stderr and the exit status (signals included)
must be identical. A message b'@OVERWRITE id' is replaced by a
ProjectOverwrite of the AST of the last successful ProjectParse answer of
that side.

Sources: scripted (every directive, slots, moves, errors, negative and
huge positions, stale ids, overwrite round trips), corpus (every .ka of
tests/integration, examples, dev/oracle/agent/models: created, parsed,
overwritten with its own AST, re-read, updated, moved, deleted), random
(random request sequences over a few ids, positions and corpus contents,
with mutated contents), malformed (fixed malformed messages and random
byte-level mutants of valid ones).

Golden files (dev/oracle/golden.py, harness "kamoha"): with KAPPA_GOLDEN=SET
the OCaml side of every session (interactive and batch runs, keyed by the
messages) comes from the golden set and --ocaml is not run (a session
without a record is a DIFF); KAPPA_GOLDEN_RECORD=STAGE records it.
"""
import argparse, glob, json, os, random, resource, select, subprocess, sys, time
from concurrent.futures import ThreadPoolExecutor

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import known_diffs  # noqa: E402

KD = known_diffs.load()
G = golden.store('kamoha')
SESSION = ('answers', 'rest', 'stderr', 'exit')

D = b'\x1e'
ROOT = os.path.abspath(os.path.join(os.path.dirname(__file__), '..', '..'))
TIMEOUT = float(os.environ.get('KAMOHA_TIMEOUT', '30'))
# address-space limit of both agents: the OCaml KaMoHa allocates its slot
# array up to a huge position (UB-151) and the unpatched one loops on some
# unterminated comments while its memory grows (UB-3); with the limit OCaml
# raises Out_of_memory instead of taking the node's memory (the huge-position
# sessions are KNOWN(UB-151) by a registry rule, nothing is skipped)
MEM = int(os.environ.get('KAMOHA_MEM_GB', '6')) << 30


def limit():
    resource.setrlimit(resource.RLIMIT_AS, (MEM, MEM))


def js(x):
    return json.dumps(x, separators=(',', ':'), ensure_ascii=False).encode('utf-8', 'surrogateescape')


def msg(i, *d):
    return js([i, list(d)])


def run_interactive(exe, msgs):
    p = subprocess.Popen([exe, '--delimiter', '\\x1e'], stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                         stderr=subprocess.PIPE, preexec_fn=limit)
    out, buf, last_ast = [], b'', None
    dead = False
    for m in msgs:
        if m.startswith(b'@OVERWRITE '):
            name = m[len(b'@OVERWRITE '):].decode()
            if last_ast is None:
                continue
            m = b'[77,["ProjectOverwrite",' + js(name) + b',' + last_ast + b']]'
        try:
            p.stdin.write(m + D)
            p.stdin.flush()
        except (BrokenPipeError, OSError):
            out.append(b'<epipe>')
            dead = True
            break
        t0 = time.time()
        while D not in buf:
            r, _, _ = select.select([p.stdout], [], [], max(0.0, TIMEOUT - (time.time() - t0)))
            if not r:
                out.append(b'<timeout>')
                break
            c = os.read(p.stdout.fileno(), 1 << 16)
            if not c:
                out.append(b'<eof>' + buf)
                dead = True
                break
            buf += c
        else:
            a, buf = buf.split(D, 1)
            out.append(a)
            try:
                j = json.loads(a)
                if isinstance(j, list) and j[1][0] == 'Ok' and isinstance(j[1][1], dict) and 'filenames' in j[1][1]:
                    last_ast = js(j[1][1])
            except Exception:
                pass
            continue
        if dead or out[-1] == b'<timeout>':
            break
    try:
        p.stdin.close()
    except OSError:
        pass
    p.stdin = None
    try:
        rest, err = p.communicate(timeout=TIMEOUT)
    except subprocess.TimeoutExpired:
        p.kill()
        rest, err = p.communicate()
        return out, buf, b'<killed>', 'hang'
    return out, buf + rest, err, p.returncode


def run_batch(exe, msgs):
    data = b''.join(m + D for m in msgs if not m.startswith(b'@'))
    try:
        p = subprocess.run([exe, '--delimiter', '\\x1e'], input=data, capture_output=True, timeout=TIMEOUT * 4,
                           preexec_fn=limit)
        return p.stdout, p.stderr, p.returncode
    except subprocess.TimeoutExpired as e:
        return e.stdout, b'<timeout>', 'hang'


def compare(args, name, msgs):
    try:
        return compare1(args, name, msgs)
    except golden.Missing as e:
        return name, 'DIFF', 'no golden record: %s' % e


def compare1(args, name, msgs):
    ia = golden.call(G, {'run': 'interactive', 'msgs': msgs}, lambda: run_interactive(args.ocaml, msgs), name)
    if G and G.mode == 'record' and args.batch:
        # the batch run whatever the Rust side does (a later replay may need it)
        golden.call(G, {'run': 'batch', 'msgs': msgs}, lambda: run_batch(args.ocaml, msgs), name)
    ib = run_interactive(args.rust, msgs)
    res = 'SAME'
    detail = ''
    known = []  # (artifact, UB) of the differences explained by known_diffs
    if ia != ib:
        res = 'DIFF'
        for k, (x, y) in enumerate(zip(ia[0], ib[0])):
            if x != y:
                detail = 'interactive answer %d:\n O %r\n R %r' % (k, x[:600], y[:600])
                break
        else:
            detail = 'interactive tail: O %r R %r' % ((len(ia[0]),) + ia[1:], (len(ib[0]),) + ib[1:])
        if KD:
            k, bad = KD.explain_all('kamoha_compare', name, known_diffs.seq_items(SESSION, ia, ib),
                                    {'ocaml_run': known_diffs._bytes(list(ia[0]) + [ia[1], ia[2]])})
            if not bad:
                res, known = 'SAME', k
    if res == 'SAME' and args.batch:
        if G and G.mode == 'record':
            ba = G.get({'run': 'batch', 'msgs': msgs})
        else:
            ba = golden.call(G, {'run': 'batch', 'msgs': msgs}, lambda: run_batch(args.ocaml, msgs), name)
        bb = run_batch(args.rust, msgs)
        # a segmentation fault loses the answers not yet flushed, and how
        # much was flushed depends on how the input arrived (Lwt flushes
        # while it waits for input): then one output must be a prefix of
        # the other (the interactive run compared every answer)
        crash = ba[2] == bb[2] == -11 and ba[1] == bb[1] and (ba[0].startswith(bb[0]) or bb[0].startswith(ba[0]))
        kb, bad = [], [1]
        if ba != bb and not crash and KD:
            kb, bad = KD.explain_all('kamoha_compare', name,
                                     known_diffs.seq_items(('stdout', 'stderr', 'exit'), ba, bb, 'batch-'),
                                     {'ocaml_run': known_diffs._bytes([ba[0], ba[1]])})
        if ba != bb and not crash and not bad:
            known += kb
        elif ba != bb and not crash:
            res = 'DIFF'
            known = []
            detail = 'batch: O %r\n R %r' % (tuple(x[:600] if isinstance(x, bytes) else x for x in ba),
                                             tuple(x[:600] if isinstance(x, bytes) else x for x in bb))
    if res != 'SAME':
        d = os.path.join(args.out, 'diffs', name)
        os.makedirs(d, exist_ok=True)
        open(os.path.join(d, 'session'), 'wb').write(b'\n'.join(msgs))
        open(os.path.join(d, 'detail.txt'), 'w').write(detail)
    if ia[3] == 'hang' and res == 'SAME':
        res = 'SAME(hang)'
    if known and res.startswith('SAME'):
        res = known_diffs.label(ub for _, ub in known)
    return name, res, detail


def corpus_files():
    fs = []
    for pat in ('tests/integration/*/*/*.ka', 'examples/*.ka', 'examples/*/*.ka', 'dev/oracle/agent/models/*.ka'):
        fs += sorted(glob.glob(os.path.join(ROOT, pat)))
    return fs


def read(f):
    return open(f, 'rb').read().decode('utf-8', 'surrogateescape')


def recorded_sessions(pattern):
    """KaMoHa input streams recorded behind a switchman
    (switchman_compare.py --kamoha-rec)"""
    S = {}
    for f in sorted(glob.glob(pattern)) if pattern else []:
        m = [x for x in open(f, 'rb').read().split(D) if x]
        if m:
            S['rec-' + os.path.basename(f)] = m
    return S


def scripted():
    S = {}
    a = '%agent: A(x{u p})\nA(x{u}) -> A(x{p}) @ 1\n%init: 10 A()\n'
    b = '%agent: B()\n%var: \'v\' 3\n%plot: \'v\'\n'
    S['empty'] = [msg(1, 'FileCatalog'), msg(2, 'ProjectParse'), msg(3, 'FileGet', 'x'), msg(4, 'FileDelete', 'x'),
                  msg(5, 'FileMove', 0, 'x'), msg(6, 'FileUpdate', 'x', 'y'), msg(7, 'Nope'), msg(8, 'FileCatalog', 1)]
    S['basic'] = [msg(1, 'FileCreate', 0, 'a.ka', a), msg(2, 'FileCreate', 1, 'b.ka', b), msg(3, 'FileCatalog'),
                  msg(4, 'ProjectParse'), msg(5, 'ProjectParse'), msg(6, 'FileGet', 'a.ka'),
                  msg(7, 'FileUpdate', 'b.ka', b + '%var: \'w\' 4\n'), msg(8, 'ProjectParse'),
                  msg(9, 'FileMove', 5, 'a.ka'), msg(10, 'FileCatalog'), msg(11, 'ProjectParse'),
                  msg(12, 'FileDelete', 'a.ka'), msg(13, 'ProjectParse'), b'@OVERWRITE c.ka', msg(14, 'FileCatalog'),
                  msg(15, 'FileGet', 'c.ka'), msg(16, 'ProjectParse'), msg(17, 'FileGet', 'b.ka')]
    S['dupslot'] = [msg(1, 'FileCreate', 0, 'a', a), msg(2, 'FileCreate', 0, 'b', b), msg(3, 'FileCatalog'),
                    msg(4, 'FileGet', 'b'), msg(5, 'FileDelete', 'b'), msg(6, 'FileCatalog'), msg(7, 'ProjectParse'),
                    msg(8, 'FileGet', 'a'), msg(9, 'FileCreate', 3, 'a', b), msg(10, 'FileMove', 0, 'a'),
                    msg(11, 'FileCatalog'), msg(12, 'ProjectParse')]
    S['move'] = [msg(1, 'FileCreate', 0, 'a', a), msg(2, 'FileCreate', 1, 'b', b), msg(3, 'ProjectParse'),
                 msg(4, 'FileMove', 1, 'a'), msg(5, 'FileCatalog'), msg(6, 'FileGet', 'a'), msg(7, 'ProjectParse'),
                 msg(8, 'FileMove', 7, 'zz'), msg(9, 'FileMove', 1, 'b'), msg(10, 'FileMove', 2, 'b'),
                 msg(11, 'FileMove', 0, 'b'), msg(12, 'FileCatalog'), msg(13, 'ProjectParse')]
    S['stale_id'] = [msg(1, 'FileCreate', 0, 'a'), b'garbage', msg(2, 'Nope'), b'{', b'', b'[3', b'[4,',
                     b'[5,[', b'[6,["FileCatalog"', b'[7,["FileCatalog"]', b'xx']
    S['trailing'] = [b'[1,["FileCatalog"]] junk', b' [1,["FileCatalog"]]', b'[1 , [ "FileCatalog" ] ]',
                     b'[1,["FileCatalog",3]]', b'[2,["FileCreate",0,"a","%agent: A()",9]]', b'[3,["FileCatalog"]]',
                     b'[4,["ProjectParse",1]]', b'[5,["ProjectParse"]]', b'[6,["FileDelete","a"],7]',
                     b'[7,["FileGet","a"]]', b'[ 8,["FileCatalog"]]', b'[9, ["FileCatalog"] ]',
                     b'[10,/*c*/["FileCatalog"]]', b'["1",["FileCatalog"]]', b'[1.5,["FileCatalog"]]',
                     b'[11,["FileCreate","1","q","%agent: Q()"]]', b'[12,["FileCatalog"]]',
                     b'[99999999999999999999,["FileCatalog"]]', b'[13,"FileCatalog"]', b'[14,[FileCatalog]]',
                     b'[15,["File\\u0043atalog"]]', b'[16,["FileCreate",0,"x","\\ud800"]]']
    S['parse_err'] = [msg(1, 'FileCreate', 0, 'a', '%agent: A(x'), msg(2, 'FileCreate', 1, 'b',
                      "%init: 10 B()\n%var: 'v' 1/0\n%agent: C(\n%agent: D()\n"), msg(3, 'ProjectParse'),
                      msg(4, 'FileCreate', 2, 'c', '%init: 99999999999999999999999 A()\n'), msg(5, 'ProjectParse'),
                      msg(6, 'FileUpdate', 'c', 'A() -> B() @ 1.0e\n'), msg(7, 'ProjectParse'),
                      msg(8, 'FileUpdate', 'c', '\x01\x02 %agent: \xe9()\n'), msg(9, 'ProjectParse'),
                      msg(10, 'FileDelete', 'a'), msg(11, 'FileDelete', 'b'), msg(12, 'FileUpdate', 'c', ''),
                      msg(13, 'ProjectParse')]
    S['overwrite'] = [msg(1, 'FileCreate', 3, 'a', a + "%mod: [T]>1 do $STOP;\n%obs: 'o' |A()|\n"),
                      msg(2, 'ProjectParse'), b'@OVERWRITE z', msg(3, 'FileCatalog'), msg(4, 'FileGet', 'z'),
                      msg(5, 'ProjectParse'), msg(6, 'FileUpdate', 'z', b), msg(7, 'ProjectParse'),
                      b'[8,["ProjectOverwrite","y",{}]]', b'[9,["ProjectOverwrite","y",null]]',
                      b'[10,["ProjectOverwrite","y",{"filenames":[]}]]', msg(11, 'FileCatalog'),
                      b'[12,["ProjectOverwrite",3,{}]]', b'[13,["ProjectOverwrite","y"]]']
    S['negative'] = [msg(1, 'FileCreate', -4611686018427387904, 'a', a), msg(2, 'FileCatalog'), msg(3, 'FileGet', 'a'),
                     msg(4, 'FileCreate', -2305843009213693952, 'b', b), msg(5, 'FileCreate', 1, 'c', b),
                     msg(6, 'FileMove', -2305843009213693951, 'c'), msg(7, 'FileCatalog'), msg(8, 'ProjectParse'),
                     msg(9, 'FileDelete', 'a'), msg(10, 'FileCatalog'), msg(11, 'FileMove', -1, 'c'),
                     msg(12, 'FileCatalog'), msg(13, 'FileGet', 'c'), msg(14, 'ProjectParse'),
                     msg(15, 'FileMove', -1, 'zz'), msg(16, 'FileCreate', -2, 'c', a), msg(17, 'FileCreate', -2, 'd', a),
                     msg(18, 'FileGet', 'd'), msg(19, 'FileCatalog')]
    # UB-144 (fixed): every negative position is refused ("Invalid
    # position n"), before any change; positions within OCaml's 63-bit int
    # range only (-2^62 is min_int; a smaller number is a malformed message)
    for k, n in enumerate([-1, -4611686018427387904, -2305843009213693952, -2, -7, -1000003,
                           -2305843009213693951, -4611686018427387903]):
        S['neg%d' % k] = [msg(1, 'FileCreate', 0, 'a', a), msg(2, 'FileCreate', 3, 'c', a),
                          msg(3, 'FileCreate', n, 'b', b), msg(4, 'FileCatalog'), msg(5, 'FileGet', 'b'),
                          msg(6, 'FileMove', n, 'c'), msg(7, 'FileCatalog'), msg(8, 'ProjectParse')]
    # UB-151: a huge position makes the OCaml KaMoHa allocate its slot
    # array up to it (Out_of_memory under the address-space limit); the
    # Rust catalog is sparse and answers: KNOWN(UB-151) by a registry rule
    for k, n in enumerate([1 << 40, 4611686018427387903, 1 << 33]):
        S['huge%d' % k] = [msg(1, 'FileCreate', 0, 'a', a), msg(2, 'FileCreate', n, 'b', b), msg(3, 'FileCatalog'),
                           msg(4, 'FileGet', 'b'), msg(5, 'ProjectParse'), msg(6, 'FileMove', 1, 'b'),
                           msg(7, 'FileCatalog'), msg(8, 'FileMove', n, 'a'), msg(9, 'FileCatalog')]
    # former DV-5 item 3: a model ending inside an unclosed comment; the
    # unpatched OCaml loops and runs out of memory (UB-3), the patched one
    # and Rust answer the syntax error
    S['eof_comment'] = [msg(1, 'FileCreate', 0, 'a', "%agent: A(x,c)\n'aith 2 sites\n\n/* Ru.b' A(x[./1]),B(x[./"),
                        msg(2, 'ProjectParse'), msg(3, 'FileUpdate', 'a', "%agent: A(x)\nA(x[./1]),B(x[./ /* x"),
                        msg(4, 'ProjectParse'), msg(5, 'FileCatalog')]
    S['large'] = [msg(1, 'FileCreate', 100000, 'a', a), msg(2, 'FileCreate', 3, 'b', b), msg(3, 'FileCatalog'),
                  msg(4, 'ProjectParse'), msg(5, 'FileMove', 4611686018427387903 // (1 << 40), 'b'), msg(6, 'FileCatalog')]
    S['strings'] = [msg(1, 'FileCreate', 0, 'é\x01"\\\x7f', a), msg(2, 'FileCatalog'), msg(3, 'FileGet', 'é\x01"\\\x7f'),
                    msg(4, 'ProjectParse'), b'[5,["FileCreate",1,"\xff\xfe","%agent: Z()\xff"]]', msg(6, 'FileCatalog'),
                    msg(7, 'ProjectParse'), b'@OVERWRITE \xc3\xa9', msg(8, 'FileCatalog')]
    return S


def corpus_sessions(files):
    S = {}
    for k, f in enumerate(files):
        c = read(f)
        rel = os.path.relpath(f, ROOT)
        S['corpus-%04d' % k] = [msg(1, 'FileCreate', 0, rel, c), msg(2, 'ProjectParse'), msg(3, 'FileCatalog'),
                                b'@OVERWRITE over.ka', msg(4, 'FileGet', 'over.ka'), msg(5, 'ProjectParse'),
                                msg(6, 'FileCreate', 1, rel, c), msg(7, 'FileUpdate', 'over.ka', c),
                                msg(8, 'ProjectParse'), msg(9, 'FileMove', 2, 'over.ka'), msg(10, 'FileCatalog'),
                                msg(11, 'FileDelete', 'over.ka'), msg(12, 'ProjectParse')]
    # multi-file models: the files of one integration test directory, in slot order
    dirs = sorted({os.path.dirname(f) for f in files if '/tests/integration/' in f})
    for k, d in enumerate(dirs):
        fs = sorted(glob.glob(os.path.join(d, '*.ka')))
        if len(fs) < 2:
            continue
        m = [msg(i + 1, 'FileCreate', i, os.path.basename(x), read(x)) for i, x in enumerate(fs)]
        m += [msg(50, 'ProjectParse'), b'@OVERWRITE all.ka', msg(51, 'FileGet', 'all.ka'), msg(52, 'ProjectParse')]
        S['multi-%04d' % k] = m
    return S


def mutate(rng, s):
    b = bytearray(s.encode('utf-8', 'surrogateescape'))
    for _ in range(rng.randint(1, 4)):
        op = rng.randrange(5)
        if not b:
            b += b'x'
        i = rng.randrange(len(b))
        if op == 0:
            del b[i:i + rng.randint(1, 20)]
        elif op == 1:
            b[i:i] = bytes(rng.choice(b'(){}[],.@|:;$%\'"#<>-+*/\\ \n\t\x00\x7f\xff\xc3AZaz09=_^!?&'
                                      ) for _ in range(rng.randint(1, 5)))
        elif op == 2:
            b[i] = rng.randrange(256)
        elif op == 3:
            del b[i:]
        else:
            j = rng.randrange(len(b))
            b[i:i] = b[j:j + rng.randint(1, 40)]
    return b.decode('utf-8', 'surrogateescape')


def random_sessions(files, n, seed):
    S = {}
    contents = [read(f) for f in files if os.path.getsize(f) < 20000]
    for k in range(n):
        rng = random.Random(seed + k)
        ids = ['a.ka', 'b.ka', 'c', 'model.ka', '']
        m = []
        for i in range(rng.randint(3, 25)):
            r = rng.random()
            pos = rng.choice([0, 0, 1, 1, 2, 3, 5, 7, 10, 33, rng.randint(0, 3000)])
            if rng.random() < 0.03:
                pos = rng.choice([-4611686018427387904, -2305843009213693952, -1, -2, -rng.randint(3, 3000)])
            fid = rng.choice(ids)
            c = rng.choice(contents)
            if rng.random() < 0.4:
                c = mutate(rng, c)
            if r < 0.25:
                m.append(msg(i, 'FileCreate', pos, fid, c))
            elif r < 0.45:
                m.append(msg(i, 'ProjectParse'))
            elif r < 0.55:
                m.append(msg(i, 'FileUpdate', fid, c))
            elif r < 0.63:
                m.append(msg(i, 'FileMove', pos, fid))
            elif r < 0.71:
                m.append(msg(i, 'FileDelete', fid))
            elif r < 0.79:
                m.append(msg(i, 'FileGet', fid))
            elif r < 0.87:
                m.append(msg(i, 'FileCatalog'))
            elif r < 0.95:
                m.append(('@OVERWRITE ' + fid).encode('utf-8', 'surrogateescape'))
            else:
                m.append(msg(i, rng.choice(['Nope', 'fileCatalog', 'FileCreate'])))
        S['random-%06d' % (seed + k)] = m
    return S


def malformed_sessions(n, seed):
    base = [msg(1, 'FileCreate', 0, 'a.ka', '%agent: A(x)\nA(x[.]),A(x[.]) -> A(x[1]),A(x[1]) @ 1\n%init: 3 A()\n'),
            msg(2, 'ProjectParse'), msg(3, 'FileCatalog'), msg(4, 'FileGet', 'a.ka'), msg(5, 'FileMove', 2, 'a.ka'),
            msg(6, 'FileUpdate', 'a.ka', '%agent: B()'), msg(7, 'FileDelete', 'a.ka')]
    S = {}
    fixed = [b'', b' ', b'x', b'[', b']', b'[]', b'null', b'"s"', b'1', b'[1]', b'[1,]', b'[1,2]', b'[1,[]]',
             b'[1,[1]]', b'[1,[null]]', b'[1,["FileCreate"]]', b'[1,["FileCreate",0]]', b'[1,["FileCreate",0,"a"]]',
             b'[1,["FileCreate","a",0,"b"]]', b'[1,["FileCreate",0,"a",3]]', b'[1,["FileCreate",0.5,"a","b"]]',
             b'[1,["FileCreate",1e2,"a","b"]]', b'[1,["FileCreate",0,"a","b"]', b'[1,["FileCreate",0,"a","b"]]]',
             b'[1,["FileGet"]]', b'[1,["FileGet",1]]', b'[1,["FileMove","a",1]]', b'[1,["ProjectOverwrite"]]',
             b'[1,["ProjectOverwrite","a",[]]]', b'[1,["ProjectOverwrite","a",{"filenames":3}]]',
             b'[-1,["FileCatalog"]]', b'[4611686018427387903,["FileCatalog"]]', b'[-4611686018427387904,["FileCatalog"]]',
             b'[4611686018427387904,["FileCatalog"]]', b'[0x10,["FileCatalog"]]', b'["0x10",["FileCatalog"]]',
             b'["abc",["FileCatalog"]]', b'[1 ,["FileCatalog"]]', b'[1\n,\n[\n"FileCatalog"\n]\n]',
             b'[1,["FileCatalog"]/*x*/]', b'[1,["FileCatalog"]//x\n]', b'[1,["FileCatalog" /* unterminated',
             b'[1,["File', b'[1,["\\', b'[1,["\\q"]]', b'[1,["\\u00"]]', b'\xff', b'[1,["\xff"]]',
             b'[1,[<FileCatalog>]]', b'[1,("FileCatalog")]', b'{"id":1,"data":["FileCatalog"]}']
    for k, f in enumerate(fixed):
        S['malf-%03d' % k] = base[:2] + [f, msg(9, 'FileCatalog'), b'garbage']
    rng = random.Random(seed)
    for k in range(n):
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
        S['mut-%06d' % (seed + k)] = m
    return S


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--ocaml', required=True)
    ap.add_argument('--rust', required=True)
    ap.add_argument('--out', required=True)
    ap.add_argument('--random', type=int, default=2000)
    ap.add_argument('--mutants', type=int, default=1000)
    ap.add_argument('--seed', type=int, default=1)
    ap.add_argument('--jobs', type=int, default=int(os.environ.get('JOBS', '8')))
    ap.add_argument('--sources', default='scripted,corpus,random,malformed')
    ap.add_argument('--no-batch', dest='batch', action='store_false')
    ap.add_argument('--recorded', default='', help='glob of recorded KaMoHa inputs')
    args = ap.parse_args()
    os.makedirs(args.out, exist_ok=True)
    files = corpus_files()
    src = args.sources.split(',')
    S = {}
    if 'scripted' in src:
        S.update({'scripted-' + k: v for k, v in scripted().items()})
    if 'corpus' in src:
        S.update(corpus_sessions(files))
    if 'random' in src:
        S.update(random_sessions(files, args.random, args.seed * 1000000))
    if 'malformed' in src:
        S.update(malformed_sessions(args.mutants, args.seed * 1000000))
    S.update(recorded_sessions(args.recorded))
    counts = {}
    with ThreadPoolExecutor(args.jobs) as ex, open(os.path.join(args.out, 'results.txt'), 'w') as log:
        for name, res, detail in ex.map(lambda kv: compare(args, *kv), sorted(S.items())):
            counts[res] = counts.get(res, 0) + 1
            log.write('%s %s\n' % (res, name))
            if res == 'DIFF':
                print('DIFF', name, detail[:1500].replace('\n', ' | '), flush=True)
    print('kamoha_compare:', ' '.join('%s=%d' % kv for kv in sorted(counts.items())), 'sessions=%d' % len(S))
    if G:
        print('golden %s: %s (flavour %s)' % (G.mode, G.root, golden.flavour()))
        if G.mode == 'record':
            golden.provenance_to(G.root)
    sys.exit(1 if counts.get('DIFF') else 0)


if __name__ == '__main__':
    main()
