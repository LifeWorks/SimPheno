#!/usr/bin/env python3
"""Command lines of KaMoHa and KappaSwitchman (Phase 10): OCaml vs Rust.

usage: agents_cli_compare.py OCAML_BIN_DIR RUST_BIN_DIR OUTDIR

Each case runs a binary with arguments and a short stdin; stdout, stderr
and the exit status must be identical (the version string of --version is
masked: DV-2). The switchman cases also run in directories missing some
agents, and with odd delimiters.

Golden files (dev/oracle/golden.py, harness "agents_cli"): with
KAPPA_GOLDEN=SET the OCaml outcomes of each case (every distinct outcome of
its runs: 60 runs for the racy missing-agent cases) come from the golden set
and OCAML_BIN_DIR is not used; KAPPA_GOLDEN_RECORD=STAGE records them (all
60 runs of a racy case, not stopping at the first match).
"""
import os, re, shutil, subprocess, sys

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import golden  # noqa: E402
import known_diffs  # noqa: E402

KD = known_diffs.load()
G = golden.store('agents_cli')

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
replay = G is not None and G.mode == 'replay'
for name, args, inp, agents in cases:
    n += 1
    if agents is not None:
        eo = None if replay else os.path.join(mkdir('o-' + str(n), O, agents), 'KappaSwitchman')
        er = os.path.join(mkdir('r-' + str(n), R, agents), 'KappaSwitchman')
    elif name == 'KappaSwitchman':
        eo = None if replay else os.path.join(mkdir('o-sw', O, ['KaMoHa', 'KaSimAgent', 'KaSaAgent']), 'KappaSwitchman')
        er = os.path.join(mkdir('r-sw', R, ['KaMoHa', 'KaSimAgent', 'KaSaAgent']), 'KappaSwitchman')
    else:
        eo, er = None if replay else os.path.join(O, name), os.path.join(R, name)
    norm = lambda r, e: (r[0], r[1].replace(os.path.dirname(e).encode(), b'<dir>'), r[2])
    # with missing agents, OCaml notices the failed exec of an agent when
    # its event loop handles SIGCHLD: a race with the first request (UB-152);
    # Rust's output is compared with up to 60 OCaml runs
    reps = 60 if agents is not None else 1
    to = 10 if agents is not None else 60
    b = norm(run(er, args, inp, timeout=to), er)
    gk = {'name': name, 'args': args, 'input': inp, 'agents': agents, 'reps': reps}

    def ocaml_outcomes():
        seen = []
        for _ in range(reps):
            a = norm(run(eo, args, inp, timeout=to), eo)
            if a not in seen:
                seen.append(a)
            if a == b and not G:  # record: every run, whatever Rust gives
                break
        return seen
    try:
        seen = golden.call(G, gk, ocaml_outcomes, name)
    except golden.Missing:
        seen = []
        print('golden: no record for', name, args)
    # with a missing agent the Rust switchman knows at once that the exec
    # failed and refuses every request (UB-152); an OCaml race that ends
    # otherwise in all its runs (an answer, SIGPIPE, a hang) is
    # KNOWN(UB-152) when Rust gives the expected refusals (registry rule)
    known = None
    if KD and b not in seen:
        # case id for the registry: the binary (or dir:AGENTS) and its arguments
        cid = ' '.join([name] + args)
        for a in seen:
            k, bad = KD.explain_all('agents_cli_compare', cid, known_diffs.seq_items(('stdout', 'stderr', 'exit'), a, b),
                                    {'input': inp})
            if not bad:
                known = k
                break
    if b in seen:
        ok += 1
        print('OK', name, args, '(OCaml outcomes: %d)' % len(seen) if len(seen) > 1 else '')
    elif known:
        kn += 1
        print(known_diffs.label(ub for _, ub in known), name, args)
    else:
        print('DIFF', name, args, ''.join('\n O %r' % (a,) for a in seen), '\n R', b)
print('agents cli: %d/%d identical' % (ok, n) + (', %d known diffs' % kn if kn else ''))
if G:
    print('golden %s: %s (flavour %s)' % (G.mode, G.root, golden.flavour()))
    if G.mode == 'record':
        golden.provenance_to(G.root)
sys.exit(0 if ok + kn == n else 1)
