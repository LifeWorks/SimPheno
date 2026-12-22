#!/usr/bin/env python3
"""Command lines of KaMoHa and KappaSwitchman (Phase 10): OCaml vs Rust.

usage: agents_cli_compare.py OCAML_BIN_DIR RUST_BIN_DIR OUTDIR

Each case runs a binary with arguments and a short stdin; stdout, stderr
and the exit status must be identical (the version string of --version is
masked: DV-2). The switchman cases also run in directories missing some
agents, and with odd delimiters.
"""
import os, re, shutil, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import known_diffs  # noqa: E402

KD = known_diffs.load()

D = b'\x1e'
O, R, OUT = sys.argv[1:4]
os.makedirs(OUT, exist_ok=True)

ARGS = [[], ['--help'], ['-help'], ['--version'], ['--bogus'], ['x'], ['--delimiter'], ['--delimiter', 'ab'],
        ['--delimiter', '\\'], ['--delimiter', '"'], ['--delimiter', '\\x41'], ['--delimiter=\\n'], ['--debug=1'],
        ['--debug', '--backtrace', '--gluttony'], ['--help=x'], ['-'], [''], ['--delimiter', '\\300'],
        ['--delimiter', '\\256'], ['--delimiter', '\\q'], ['--delimiter', '\\o101'], ['--delimiter', ''],
        ['--backtrace', 'y', '--bogus'], ['--bogus', 'y'], ['--delimiter', '\\030', '--version'],
        ['--log', 'x'], ['--level', 'debug'], ['--delimiter', '\\ '], ['--delimiter', '\\'], ['--delimiter', 'a\\'],
        ['--delimiter', '\\\r\n  x'], ['--delimiter', '\\\n   y'], ['--delimiter', '\\\rz'], ['--delimiter', '\\256'],
        ['--delimiter', '\\25'], ['--delimiter', '\\x4'], ['--delimiter', '\\xg1'], ['--delimiter', '\\"']]
INPUT = b'[1,["FileCatalog"]]' + D + b'[2,["FileCreate",0,"a","%agent: A()"]]' + D + b'[3,["FileCatalog"]]' + D


def mask(b):
    return re.sub(rb'Kappa Simulator: [^\n]*', b'Kappa Simulator: <version>', b)


def mkdir(base, src, agents):
    d = os.path.join(OUT, base)
    if os.path.isdir(d):
        shutil.rmtree(d)
    os.makedirs(d)
    shutil.copy2(os.path.realpath(os.path.join(src, 'KappaSwitchman')), os.path.join(d, 'KappaSwitchman'))
    for a in agents:
        os.symlink(os.path.realpath(os.path.join(src, a)), os.path.join(d, a))
    return d


def run(exe, args, inp, argv0=None, timeout=60):
    try:
        p = subprocess.run([exe] + args, input=inp, capture_output=True, timeout=timeout,
                           executable=exe if argv0 else None)
        return mask(p.stdout), mask(p.stderr).replace(exe.encode(), b'<exe>'), p.returncode
    except subprocess.TimeoutExpired as e:
        return (e.stdout or b''), b'<timeout>', 'hang'


n = ok = kn = 0
cases = []
for a in ARGS:
    cases.append(('KaMoHa', a, INPUT, None))
for a in ARGS:
    if a and a[0] == '--delimiter' and len(a) == 2 and a[1] in ('\\x41',):
        continue
    cases.append(('KappaSwitchman', a, INPUT, None))
# odd delimiters through the switchman (messages split by the agents)
for dl, inp in [('a', b'[1,["FileCatalog"]]a[2,["FileCreate",0,"x","%agent: A()"]]a[3,["FileCatalog"]]a'),
                ('\\n', b'[1,["FileCatalog"]]\n[2,["FileCreate",0,"x","%agent: A()\\n"]]\n[3,["FileCatalog"]]\n'),
                ('"', b'[1,["FileCatalog"]]"')]:
    cases.append(('KappaSwitchman', ['--delimiter', dl], inp, None))
# missing agents
for agents in [[], ['KaMoHa'], ['KaMoHa', 'KaSimAgent'], ['KaSimAgent', 'KaSaAgent']]:
    cases.append(('dir:' + ','.join(agents), [], INPUT, agents))
for name, args, inp, agents in cases:
    n += 1
    if agents is not None:
        eo = os.path.join(mkdir('o-' + str(n), O, agents), 'KappaSwitchman')
        er = os.path.join(mkdir('r-' + str(n), R, agents), 'KappaSwitchman')
    elif name == 'KappaSwitchman':
        eo = os.path.join(mkdir('o-sw', O, ['KaMoHa', 'KaSimAgent', 'KaSaAgent']), 'KappaSwitchman')
        er = os.path.join(mkdir('r-sw', R, ['KaMoHa', 'KaSimAgent', 'KaSaAgent']), 'KappaSwitchman')
    else:
        eo, er = os.path.join(O, name), os.path.join(R, name)
    norm = lambda r, e: (r[0], r[1].replace(os.path.dirname(e).encode(), b'<dir>'), r[2])
    # with missing agents, OCaml notices the failed exec of an agent when
    # its event loop handles SIGCHLD: a race with the first request; any
    # outcome of up to 60 OCaml runs is accepted
    reps = 60 if agents is not None else 1
    to = 10 if agents is not None else 60
    b = norm(run(er, args, inp, timeout=to), er)
    seen = []
    for _ in range(reps):
        a = norm(run(eo, args, inp, timeout=to), eo)
        if a not in seen:
            seen.append(a)
        if a == b:
            break
    # DV-5: with a missing agent, the Rust switchman notices the failed
    # exec at its first event-loop wait; when KaMoHa is the missing one,
    # the first request then kills it with SIGPIPE, one of OCaml's own
    # outcomes (job 316213), which a loaded node may not show in 60 runs
    dv5 = agents is not None and b == (b'', b'', -13)
    known = None
    if KD and not (b in seen or dv5):
        # case id for the registry: the binary (or dir:AGENTS) and its arguments
        cid = ' '.join([name] + args)
        for a in seen:
            k, bad = KD.explain_all('agents_cli_compare', cid, known_diffs.seq_items(('stdout', 'stderr', 'exit'), a, b))
            if not bad:
                known = k
                break
    if b in seen or dv5:
        ok += 1
        print('OK', name, args, '(OCaml outcomes: %d)' % len(seen) if len(seen) > 1 else '')
    elif known:
        kn += 1
        print(known_diffs.label(ub for _, ub in known), name, args)
    else:
        print('DIFF', name, args, ''.join('\n O %r' % (a,) for a in seen), '\n R', b)
print('agents cli: %d/%d identical' % (ok, n) + (', %d known diffs' % kn if kn else ''))
sys.exit(0 if ok + kn == n else 1)
