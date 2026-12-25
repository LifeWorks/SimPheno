#!/usr/bin/env python3
"""Known differences between the Rust port and the OCaml oracle.

Once an upstream bug (docs/rust-rewrite/UPSTREAM_BUGS.md, UB-n) is fixed in
Rust, the Rust output intentionally differs from OCaml's on the inputs that
reach the bug. The oracle gates accept such a difference only when a rule of
the registry attributes it to a fixed UB *and* says what the Rust output must
be; every other difference still fails. Design: docs/rust-rewrite/KNOWN_DIFFS.md.

Registry: dev/oracle/known_diffs/UB-<n>.json (env KNOWN_DIFFS_DIR overrides
the directory; KNOWN_DIFFS=0 disables the mechanism, i.e. strict oracle
mode). With an empty registry nothing changes in any gate.

Python use (the gates mask both sides first, then ask):

    import known_diffs
    KD = known_diffs.load()
    ub = KD.explain("kasa_compare", case_id, "file output/x.dot", o, r, ctx)
    # -> "UB-n" (the difference is the known effect of UB-n's fix) or None

    o, r: the (masked) bytes of the artifact on each side, None when the
    artifact is missing on that side. ctx: optional dict passed to hooks
    ("mask": the gate's mask function, also applied to golden files; the
    case's "args", ...).

Shell use (integration_compare.sh, kasa_cli_compare.sh):

    known_diffs.py check GATE CASE ARTIFACT OCAML_FILE RUST_FILE
        prints UB-n and exits 0 when explained, exits 1 otherwise
        (a file argument "@missing" stands for a missing artifact)
    known_diffs.py active      exit 0 iff the registry has a rule
    known_diffs.py list        the rules, one line each
    known_diffs.py validate    load every entry, report errors (exit 1)
    known_diffs.py selftest    tests of this module on a temporary registry
"""
import fnmatch
import importlib.util
import json
import os
import re
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
DEFAULT_DIR = os.path.join(HERE, "known_diffs")
UB_FILE = re.compile(r"^UB-(\d+)\.json$")
EXPECT_KINDS = ("normalize", "golden", "hook", "accept")


class RegistryError(Exception):
    pass


def _as_list(x, default):
    if x is None:
        return list(default)
    return [x] if isinstance(x, str) else list(x)


class Rule(object):
    """One rule of an entry: where it applies (gates, cases, artifacts,
    optional preconditions on the OCaml / Rust bytes) and what the Rust
    artifact must be (expect)."""

    def __init__(self, ub, entry_dir, d, idx):
        self.ub = ub
        self.idx = idx
        self.dir = entry_dir
        self.gates = _as_list(d.get("gates"), ["*"])
        self.cases = _as_list(d.get("cases"), ["*"])
        self.artifacts = _as_list(d.get("artifacts"), ["*"])
        self.when_ocaml = [re.compile(p.encode(), re.M) for p in _as_list(d.get("when_ocaml"), [])]
        self.when_rust = [re.compile(p.encode(), re.M) for p in _as_list(d.get("when_rust"), [])]
        # preconditions on the whole OCaml run (stdout + stderr, ctx["ocaml_run"], given by the KaSa gates):
        # e.g. an OCaml crash signature that changes every artifact of the case (DV-3: Stack_overflow)
        self.when_ocaml_run = [re.compile(p.encode(), re.M) for p in _as_list(d.get("when_ocaml_run"), [])]
        self.unless_rust_run = [re.compile(p.encode(), re.M) for p in _as_list(d.get("unless_rust_run"), [])]
        exp = d.get("expect")
        if not isinstance(exp, dict) or len(exp) != 1 or list(exp)[0] not in EXPECT_KINDS:
            raise RegistryError("%s rule %d: 'expect' must be one of %s" % (ub, idx, "/".join(EXPECT_KINDS)))
        self.kind, self.arg = list(exp.items())[0]
        if self.kind == "normalize":
            subs = []
            for s in self.arg:
                side = s.get("side", "ocaml")
                if side not in ("ocaml", "rust", "both"):
                    raise RegistryError("%s rule %d: side must be ocaml, rust or both" % (ub, idx))
                subs.append((side, re.compile(s["re"].encode(), re.M), s.get("sub", "").encode(),
                             int(s.get("count", 0))))
            self.arg = subs
        elif self.kind == "accept":
            # an unconditional acceptance must be narrow: explicit cases or a
            # precondition on the OCaml output (a crash signature, ...)
            if not str(self.arg).strip():
                raise RegistryError("%s rule %d: accept needs a reason" % (ub, idx))
            if self.cases == ["*"] and not self.when_ocaml and not self.when_ocaml_run:
                raise RegistryError("%s rule %d: accept needs explicit cases or when_ocaml" % (ub, idx))
        elif self.kind == "hook":
            path = os.path.join(entry_dir, self.arg)
            if not os.path.isfile(path):
                raise RegistryError("%s rule %d: no hook file %s" % (ub, idx, path))
        self.hook_fn = None
        self.used = 0

    def applies(self, gate, case, artifact):
        return (any(fnmatch.fnmatchcase(gate, g) for g in self.gates)
                and any(fnmatch.fnmatchcase(case, c) for c in self.cases)
                and any(fnmatch.fnmatchcase(artifact, a) for a in self.artifacts))

    def _pre(self, regs, b):
        return all(b is not None and r.search(b) for r in regs)

    def _hook(self):
        if self.hook_fn is None:
            path = os.path.join(self.dir, self.arg)
            spec = importlib.util.spec_from_file_location("known_diff_hook_%s_%d" % (self.ub.replace("-", "_"),
                                                                                     self.idx), path)
            mod = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(mod)
            self.hook_fn = mod.expected
        return self.hook_fn

    def matches(self, gate, case, artifact, o, r, ctx):
        if not self._pre(self.when_ocaml, o) or not self._pre(self.when_rust, r):
            return False
        if self.when_ocaml_run and not self._pre(self.when_ocaml_run, (ctx or {}).get("ocaml_run")):
            return False
        if any(x.search((ctx or {}).get("rust_run") or b"") for x in self.unless_rust_run):
            return False
        if self.kind == "accept":
            return True
        if self.kind == "normalize":
            if o is None or r is None:
                return False
            for side, rx, sub, count in self.arg:
                if side in ("ocaml", "both"):
                    o = rx.sub(sub, o, count)
                if side in ("rust", "both"):
                    r = rx.sub(sub, r, count)
            return o == r
        if self.kind == "golden":
            name = self.arg.format(case=_safe(case), artifact=_safe(artifact), gate=gate)
            path = os.path.join(self.dir, name)
            if not os.path.isfile(path):
                return False
            with open(path, "rb") as fh:
                g = fh.read()
            mask = (ctx or {}).get("mask")
            return r is not None and (r == g or (mask is not None and mask(g) == r))
        if self.kind == "hook":
            try:
                exp = self._hook()(o, dict(ctx or {}, gate=gate, case=case, artifact=artifact))
            except Exception as e:  # a broken hook explains nothing
                sys.stderr.write("known_diffs: hook %s of %s failed: %r\n" % (self.arg, self.ub, e))
                return False
            if exp == "@missing":
                return r is None
            return exp is not None and exp == r
        return False

    def describe(self):
        a = self.arg
        if self.kind == "normalize":
            a = "%d substitution(s)" % len(a)
        return "%s rule %d: gates=%s cases=%s artifacts=%s %s=%s" % (
            self.ub, self.idx, ",".join(self.gates), ",".join(self.cases), ",".join(self.artifacts), self.kind, a)


def _safe(s):
    return re.sub(r"[^A-Za-z0-9._+-]", "_", s)


class Registry(object):
    def __init__(self, rules, directory, errors=()):
        self.rules = rules
        self.dir = directory
        self.errors = list(errors)

    @property
    def empty(self):
        return not self.rules

    def __bool__(self):
        return bool(self.rules)

    def explain(self, gate, case, artifact, o, r, ctx=None):
        """The UB id of the first rule that explains this difference, else None."""
        for rule in self.rules:
            if rule.applies(gate, case, artifact) and rule.matches(gate, case, artifact, o, r, ctx):
                rule.used += 1
                return rule.ub
        return None

    def explain_all(self, gate, case, items, ctx=None):
        """items: [(label, artifact, o, r)] of the differences of one case.
        Returns (known, unexplained): known = [(label, ub)],
        unexplained = [label]."""
        known, bad = [], []
        for label, artifact, o, r in items:
            ub = self.explain(gate, case, artifact, o, r, ctx) if self.rules else None
            if ub:
                known.append((label, ub))
            else:
                bad.append(label)
        return known, bad

    def unused(self):
        """Rules that explained nothing in this process (single-process
        callers only; the gates use summary_lines)."""
        return [r for r in self.rules if not r.used]


def _bytes(x):
    if x is None or isinstance(x, bytes):
        return x
    if isinstance(x, (list, tuple)):
        return b"\n".join(_bytes(y) or b"" for y in x)
    return str(x).encode()


def seq_items(names, a, b, prefix=""):
    """Difference items for two same-shape tuples of outputs (the session
    gates: answers list, stderr, exit status, ...): one item per differing
    position, named prefix + names[i]; lists of answers are joined with
    newlines, numbers and other values are printed."""
    items = []
    for n, x, y in zip(names, a, b):
        if x != y:
            items.append((prefix + n, prefix + n, _bytes(x), _bytes(y)))
    return items


def label(ubs):
    """KNOWN(UB-1,UB-9) from an iterable of UB ids (sorted, unique)."""
    u = sorted(set(ubs), key=lambda x: int(x.split("-")[1]) if x.split("-")[-1].isdigit() else 0)
    return "KNOWN(%s)" % ",".join(u)


def load(directory=None, strict=False):
    """The registry (empty when disabled by KNOWN_DIFFS=0 or when the
    directory has no UB-n.json). Malformed entries raise RegistryError when
    strict, otherwise they are reported on stderr and skipped: a broken
    entry explains nothing, so a gate can only get stricter."""
    if os.environ.get("KNOWN_DIFFS", "1") == "0":
        return Registry([], None)
    directory = directory or os.environ.get("KNOWN_DIFFS_DIR") or DEFAULT_DIR
    rules, errors = [], []
    if not os.path.isdir(directory):
        return Registry([], directory)
    for f in sorted(os.listdir(directory), key=lambda f: (len(f), f)):
        m = UB_FILE.match(f)
        if not m:
            continue
        ub = "UB-" + m.group(1)
        try:
            with open(os.path.join(directory, f)) as fh:
                d = json.load(fh)
            if d.get("ub", ub) != ub:
                raise RegistryError("%s: 'ub' field says %s" % (f, d.get("ub")))
            if d.get("status", "fixed") != "fixed":
                continue  # an entry prepared before its fix explains nothing yet
            for i, rd in enumerate(d.get("rules", [])):
                rules.append(Rule(ub, directory, rd, i))
        except (OSError, ValueError, KeyError, re.error, RegistryError) as e:
            if strict:
                raise RegistryError("%s: %s" % (f, e))
            errors.append("%s: %s" % (f, e))
            sys.stderr.write("known_diffs: ignoring %s: %s\n" % (f, e))
    return Registry(rules, directory, errors)


def patched_kasa_bin():
    """The patched-KaSa directory (docs/rust-rewrite/KNOWN_DIFFS.md, "Patched
    KaSa oracle"): $KNOWN_DIFFS_PATCHED_BIN (build_patched.sh OUT/bin) when
    its KASA_PATCHES file lists a UB (a fix whose registry entry says
    "patched_kasa": true) and KNOWN_DIFFS is not 0; None otherwise (the KaSa
    gates then keep the unpatched OCaml KaSa, as patched_bin.sh does)."""
    if os.environ.get("KNOWN_DIFFS", "1") == "0":
        return None
    d = os.environ.get("KNOWN_DIFFS_PATCHED_BIN") or ""
    try:
        with open(os.path.join(d, "KASA_PATCHES")) as fh:
            listed = any(line.strip() for line in fh)
    except OSError:
        return None
    return os.path.abspath(d) if d and listed else None


def ocaml_argv(args, directory=None):
    """The OCaml-side argv for a gate whose OCaml binary is unpatched: each
    fixed registry entry may give "ocaml_argv_subst": [[FLAG, FROM, TO], ...],
    meaning "the fixed behaviour of FLAG FROM is exactly the unpatched
    behaviour of FLAG TO" (e.g. UB-141: --counters-accuracy octagons -> octo).
    Disabled with KNOWN_DIFFS=0 (strict)."""
    if os.environ.get("KNOWN_DIFFS", "1") == "0":
        return list(args)
    directory = directory or os.environ.get("KNOWN_DIFFS_DIR") or DEFAULT_DIR
    subst = []
    if os.path.isdir(directory):
        for f in sorted(os.listdir(directory)):
            if not UB_FILE.match(f):
                continue
            try:
                with open(os.path.join(directory, f)) as fh:
                    d = json.load(fh)
            except (OSError, ValueError):
                continue
            if d.get("status", "fixed") == "fixed":
                subst += [tuple(t) for t in d.get("ocaml_argv_subst", [])]
    if not subst:
        return list(args)
    out = list(args)
    for i in range(1, len(out)):
        for flag, frm, to in subst:
            if out[i - 1] == flag and out[i] == frm:
                out[i] = to
    return out


def ocaml_undo(args):
    """The byte replacements that map the OCaml outputs of a run with
    ocaml_argv(args) back to what they would show for args: the echoed
    command line, and the option summary's "(default: VALUE)" of each
    substituted value. Empty when nothing was substituted."""
    oargs = ocaml_argv(args)
    if oargs == list(args):
        return []
    pairs = [(" ".join(oargs).encode(), " ".join(args).encode())]
    for a, b in zip(oargs, args):
        if a != b:
            pairs.append((("(default: %s)" % a).encode(), ("(default: %s)" % b).encode()))
    return pairs


def undo_bytes(pairs, b):
    if b is None:
        return b
    for x, y in pairs:
        b = b.replace(x, y)
    return b


def _ubkey(x):
    return int(x.split("-")[1])


def summary_lines(per_ub, reg=None, gate=None):
    """Report lines for a gate summary: per_ub = {ub: [case ids]} (built by
    the gate from its results, so that it also works across worker
    processes). Also lists the entries with a rule for this gate that
    explained nothing in this run (information, not a failure: the run may
    not include their cases). Empty when there is nothing to report, so an
    empty registry adds no line."""
    lines = []
    for ub in sorted(per_ub, key=_ubkey):
        cs = sorted(per_ub[ub])
        lines.append("known diff %s: %d case(s): %s%s" % (ub, len(cs), " ".join(cs[:10]),
                                                         " ..." if len(cs) > 10 else ""))
    if reg is not None and reg.rules and gate is not None:
        idle = sorted(set(r.ub for r in reg.rules if any(fnmatch.fnmatchcase(gate, g) for g in r.gates))
                      - set(per_ub), key=_ubkey)
        if idle:
            lines.append("known diff entries for %s that explained nothing: %s" % (gate, " ".join(idle)))
    return lines


# ---------------------------------------------------------------------------
# command line


def _read(p):
    if p == "@missing":
        return None
    with open(p, "rb") as fh:
        return fh.read()


def _selftest():
    import shutil
    import tempfile
    d = tempfile.mkdtemp(prefix="known_diffs_selftest.")
    try:
        assert load(d).empty
        with open(os.path.join(d, "UB-142.json"), "w") as fh:
            json.dump({"ub": "UB-142", "status": "fixed", "rules": [
                {"gates": ["kade_compare"], "cases": ["examples-*"], "artifacts": ["file *.m"],
                 "expect": {"normalize": [{"re": r"var\(2\)=0", "sub": "var(2)=4"}]}},
                {"gates": ["kade_compare"], "cases": ["cli-001"], "artifacts": ["stdout"],
                 "expect": {"golden": "UB-142/{case}.{artifact}"}},
                {"gates": ["kafuzz-kade"], "artifacts": ["stderr"], "when_ocaml": ["Division_by_zero"],
                 "expect": {"accept": "OCaml raised Division_by_zero in simplify"}}]}, fh)
        with open(os.path.join(d, "UB-147.json"), "w") as fh:
            json.dump({"rules": [{"gates": ["switchman_compare"], "artifacts": ["answers"],
                                  "expect": {"hook": "UB-147.py"}}]}, fh)
        with open(os.path.join(d, "UB-147.py"), "w") as fh:
            fh.write("import re\n"
                     "def expected(o, ctx):\n"
                     "    if o is None: return None\n"
                     "    return re.sub(rb'\"fwd\":(\\d+),\"bwd\":(\\d+)', rb'\"fwd\":\\2,\"bwd\":\\1', o)\n")
        with open(os.path.join(d, "UB-3.json"), "w") as fh:
            json.dump({"status": "open", "rules": [{"expect": {"accept": "x"}, "cases": ["a"]}]}, fh)
        os.makedirs(os.path.join(d, "UB-142"))
        with open(os.path.join(d, "UB-142", "cli-001.stdout"), "wb") as fh:
            fh.write(b"good\n")
        reg = load(d, strict=True)
        assert len(reg.rules) == 4, len(reg.rules)
        ex = reg.explain
        assert ex("kade_compare", "examples-00001-oct-def", "file ode.m", b"x\nvar(2)=0\n", b"x\nvar(2)=4\n") == "UB-142"
        # a wrong Rust output is not explained
        assert ex("kade_compare", "examples-00001-oct-def", "file ode.m", b"var(2)=0\n", b"var(2)=5\n") is None
        # nor an unrelated difference, nor another gate / case / artifact
        assert ex("kade_compare", "examples-00001-oct-def", "file ode.m", b"a\n", b"b\n") is None
        assert ex("kasa_compare", "examples-00001-oct-def", "file ode.m", b"var(2)=0", b"var(2)=4") is None
        assert ex("kade_compare", "fuzz-00001", "file ode.m", b"var(2)=0", b"var(2)=4") is None
        assert ex("kade_compare", "examples-00001", "stdout", b"var(2)=0", b"var(2)=4") is None
        assert ex("kade_compare", "cli-001", "stdout", b"bad\n", b"good\n") == "UB-142"
        assert ex("kade_compare", "cli-001", "stdout", b"bad\n", b"other\n") is None
        assert ex("kade_compare", "cli-002", "stdout", b"bad\n", b"good\n") is None
        assert ex("kafuzz-kade", "case1/run0", "stderr", b"Fatal error: exception Division_by_zero\n", b"") == "UB-142"
        assert ex("kafuzz-kade", "case1/run0", "stderr", b"Fatal error: Not_found\n", b"") is None
        sw_o = b'[3,["Ok",{"fwd":2,"bwd":1}]]'
        assert ex("switchman_compare", "corpus-x", "answers", sw_o, b'[3,["Ok",{"fwd":1,"bwd":2}]]') == "UB-147"
        assert ex("switchman_compare", "corpus-x", "answers", sw_o, sw_o) is None
        # UB-3 is not marked fixed: never used
        assert ex("x", "a", "y", b"1", b"2") is None
        known, bad = reg.explain_all("kade_compare", "examples-00001-oct-def",
                                     [("file ode.m", "file ode.m", b"var(2)=0", b"var(2)=4"),
                                      ("stderr", "stderr", b"a", b"b")])
        assert known == [("file ode.m", "UB-142")] and bad == ["stderr"], (known, bad)
        assert label(["UB-9", "UB-1", "UB-9"]) == "KNOWN(UB-1,UB-9)"
        # whole-run preconditions (DV-3): any artifact of a case whose OCaml run overflowed, unless Rust did too
        with open(os.path.join(d, "UB-116.json"), "w") as fh:
            json.dump({"rules": [{"gates": ["kasa_compare"], "when_ocaml_run": ["Stack_overflow"],
                                  "unless_rust_run": ["Stack_overflow"], "expect": {"accept": "DV-3"}}]}, fh)
        r6 = load(d, strict=True)
        so = {"ocaml_run": b"exception:Stack_overflow\n", "rust_run": b"ok\n"}
        assert r6.explain("kasa_compare", "fuzz-1", "stdout", b"a", b"b", so) == "UB-116"
        assert r6.explain("kasa_compare", "fuzz-1", "stdout", b"a", b"b", dict(so, rust_run=b"Stack_overflow")) is None
        assert r6.explain("kasa_compare", "fuzz-1", "stdout", b"a", b"b", {"ocaml_run": b"ok"}) is None
        assert r6.explain("kasa_compare", "fuzz-1", "stdout", b"a", b"b") is None
        os.remove(os.path.join(d, "UB-116.json"))
        # broken entries: skipped (non-strict), raised (strict)
        with open(os.path.join(d, "UB-5.json"), "w") as fh:
            json.dump({"rules": [{"expect": {"accept": "too broad"}}]}, fh)
        try:
            load(d, strict=True)
            raise AssertionError("accept without cases must be refused")
        except RegistryError:
            pass
        assert len(load(d).rules) == 4
        os.environ["KNOWN_DIFFS"] = "0"
        assert load(d).empty
        del os.environ["KNOWN_DIFFS"]
        print("known_diffs selftest: OK")
        return 0
    finally:
        shutil.rmtree(d, ignore_errors=True)


def main(argv):
    if not argv:
        sys.stderr.write(__doc__)
        return 2
    cmd = argv[0]
    if cmd == "selftest":
        return _selftest()
    if cmd == "validate":
        try:
            reg = load(strict=True)
        except RegistryError as e:
            print("known_diffs: %s" % e)
            return 1
        print("known_diffs: %d rule(s) in %s" % (len(reg.rules), reg.dir))
        return 0
    reg = load()
    if cmd == "active":
        return 0 if reg.rules else 1
    if cmd == "list":
        for r in reg.rules:
            print(r.describe())
        return 0
    if cmd == "check" and len(argv) == 6:
        _, gate, case, artifact, of, rf = argv
        ub = reg.explain(gate, case, artifact, _read(of), _read(rf)) if reg.rules else None
        if ub:
            print(ub)
            return 0
        return 1
    sys.stderr.write(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
