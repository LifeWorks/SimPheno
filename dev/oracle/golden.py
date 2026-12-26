#!/usr/bin/env python3
"""Golden files: the recorded outputs of the OCaml oracle (PLAN.md Phase 11).

Every comparison harness runs an OCaml side and a Rust side. With the
golden files, the OCaml side is read from a recorded set instead of being
run, so the harnesses work without OCaml (docs/rust-rewrite/TESTING.md,
"Golden files").

Environment (one switch for every harness, and for the Rust tests: the
Rust module oracle_client::golden reads the same variables and sets):

    KAPPA_GOLDEN=DIR         replay mode: read the OCaml outputs from the
                             golden set DIR (DIR/<flavour>/<harness>.tar.xz,
                             checked against dev/oracle/golden/<basename DIR>.json)
    KAPPA_GOLDEN_RECORD=DIR  record mode: run the OCaml side as usual and also
                             write its outputs to DIR/<flavour>/<harness>/
                             (uncompressed staging; `golden.py pack` compresses)
    KAPPA_GOLDEN_FLAVOUR     patched (default) or unpatched. Record mode:
                             must agree with KNOWN_DIFFS_PATCHED_BIN (set for
                             patched, unset for unpatched).
    KAPPA_GOLDEN_CACHE       where archives are extracted (default
                             $TMPDIR/kappa-golden)
    KAPPA_GOLDEN_NOVERIFY=1  skip the sha256 check of the archives
    KAPPA_GOLDEN_MANIFESTS   the manifest directory (default dev/oracle/golden)

Neither variable: live mode (the default; nothing changes).

Two kinds of content, both under <flavour>/<harness>/:

  records   content-addressed: rec/<hh>/<sha256>.json, one per OCaml run,
            {"key": INPUT, "value": OUTPUT[, "name": CASE]}. INPUT is what
            determines the run (binary role, argv, stdin, files...), OUTPUT
            what the harness compares. sha256 = key(INPUT): the sha256 of
            the canonical JSON of enc(INPUT). Bytes, tuples and lists round
            trip exactly (enc/dec).
  files     anything else a harness keeps as a tree: files/... (the OCaml
            output directories of integration_compare.sh, frozen generated
            corpora, lockstep traces).
  shards    the same records, many per file: recs/<hh>.jsonl, one JSON line
            {"k": SHA, "key", "value"[, "name"]} per record, sorted by SHA.
            The Rust tests (harnesses l2_<test binary>, 11b) append their
            records to recs-stage/<pid>.jsonl; `pack` merges them into the
            shards (checking each SHA and that no key has two values).

Python use:

    import golden
    G = golden.store("kamoha")          # None in live mode
    out = golden.call(G, {"run": "interactive", "msgs": msgs},
                      lambda: run_interactive(ocaml, msgs))

Shell use:

    golden.py mode                 live | replay | record
    golden.py flavour              patched | unpatched
    golden.py dir HARNESS          replay: extract, print <root>/<harness>;
                                   record: create and print the staging dir
    golden.py stub-patched-bin     replay: a directory standing for
                                   KNOWN_DIFFS_PATCHED_BIN (PATCHES,
                                   KASA_PATCHES, stub executables)
    golden.py provenance OUT.json  record: the oracle state (commit, registry,
                                   binaries' sha256)
    golden.py pack STAGE SET ID [WHAT...]
                                   compress STAGE/<flavour>/<harness>/ into
                                   SET/<flavour>/<harness>.tar.xz, write
                                   SET/MANIFEST.json and dev/oracle/golden/ID.json
                                   (WHAT: HARNESS, FLAVOUR/HARNESS or FLAVOUR/*;
                                   default everything)
    golden.py verify [SET]         check every archive against the manifest
    golden.py get HARNESS SHA      print a record (debugging; rec/ or recs/ shards)
"""
import base64
import fcntl
import hashlib
import io
import json
import os
import subprocess
import sys
import tarfile
import threading

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.abspath(os.path.join(HERE, "..", ".."))
# the checked-in manifests (KAPPA_GOLDEN_MANIFESTS: another directory, for tests)
MANIFEST_DIR = os.environ.get("KAPPA_GOLDEN_MANIFESTS") or os.path.join(HERE, "golden")
FLAVOURS = ("patched", "unpatched")


class GoldenError(Exception):
    pass


class Missing(GoldenError):
    """replay: no record for this input (the input changed since the
    recording, or the case was not recorded)"""


# ---------------------------------------------------------------------------
# modes


def mode():
    if os.environ.get("KAPPA_GOLDEN"):
        if os.environ.get("KAPPA_GOLDEN_RECORD"):
            raise GoldenError("KAPPA_GOLDEN and KAPPA_GOLDEN_RECORD are exclusive")
        return "replay"
    if os.environ.get("KAPPA_GOLDEN_RECORD"):
        return "record"
    return "live"


def flavour():
    f = os.environ.get("KAPPA_GOLDEN_FLAVOUR")
    if not f:
        if mode() == "record":
            return "patched" if os.environ.get("KNOWN_DIFFS_PATCHED_BIN") else "unpatched"
        return "patched"
    if f not in FLAVOURS:
        raise GoldenError("KAPPA_GOLDEN_FLAVOUR must be patched or unpatched, not %r" % f)
    if mode() == "record":
        p = bool(os.environ.get("KNOWN_DIFFS_PATCHED_BIN")) and os.environ.get("KNOWN_DIFFS", "1") != "0"
        if (f == "patched") != p:
            raise GoldenError("record mode: flavour %s but KNOWN_DIFFS_PATCHED_BIN is %s"
                              % (f, "set" if p else "unset"))
    return f


# ---------------------------------------------------------------------------
# encoding


def enc(x):
    if isinstance(x, bytes):
        return {"$b": base64.b64encode(x).decode("ascii")}
    if isinstance(x, tuple):
        return {"$t": [enc(y) for y in x]}
    if isinstance(x, list):
        return [enc(y) for y in x]
    if isinstance(x, dict):
        for k in x:
            if not isinstance(k, str):
                raise TypeError("golden: dict keys must be str, not %r" % (k,))
        return {k: enc(v) for k, v in x.items()}
    if x is None or isinstance(x, (bool, int, float, str)):
        return x
    raise TypeError("golden: cannot encode %r" % type(x))


def dec(x):
    if isinstance(x, list):
        return [dec(y) for y in x]
    if isinstance(x, dict):
        if len(x) == 1 and "$b" in x:
            return base64.b64decode(x["$b"])
        if len(x) == 1 and "$t" in x:
            return tuple(dec(y) for y in x["$t"])
        return {k: dec(v) for k, v in x.items()}
    return x


def canon(x):
    return json.dumps(enc(x), sort_keys=True, separators=(",", ":"), ensure_ascii=True)


def key(x):
    return hashlib.sha256(canon(x).encode("ascii")).hexdigest()


# ---------------------------------------------------------------------------
# golden sets: archives, manifest, extraction


def set_dir():
    return os.path.abspath(os.environ["KAPPA_GOLDEN"])


def set_id(d=None):
    return os.path.basename(os.path.normpath(d or set_dir()))


def manifest_path(sid):
    return os.path.join(MANIFEST_DIR, sid + ".json")


def load_manifest(sid):
    p = manifest_path(sid)
    if not os.path.isfile(p):
        raise GoldenError("no manifest %s for the golden set %s" % (p, sid))
    with open(p) as fh:
        return json.load(fh)


def sha256_file(p):
    h = hashlib.sha256()
    with open(p, "rb") as fh:
        for b in iter(lambda: fh.read(1 << 20), b""):
            h.update(b)
    return h.hexdigest()


_extract_lock = threading.Lock()


def extracted(harness, fl=None):
    """replay: the extracted <harness> directory of the current set and
    flavour (extracted once per cache directory, under a file lock)"""
    fl = fl or flavour()
    rel = "%s/%s.tar.xz" % (fl, harness)
    arc = os.path.join(set_dir(), rel)
    if not os.path.isfile(arc):
        raise GoldenError("golden set %s has no %s" % (set_dir(), rel))
    m = load_manifest(set_id())
    ent = m.get("archives", {}).get(rel)
    if ent is None:
        raise GoldenError("manifest %s does not list %s" % (manifest_path(set_id()), rel))
    cache = os.environ.get("KAPPA_GOLDEN_CACHE") or os.path.join(os.environ.get("TMPDIR") or "/tmp",
                                                                 "kappa-golden")
    dest = os.path.join(cache, ent["sha256"][:24])
    done = os.path.join(dest, ".complete")
    root = os.path.join(dest, harness)
    if os.path.exists(done):
        return root
    with _extract_lock:
        os.makedirs(cache, exist_ok=True)
        with open(os.path.join(cache, ent["sha256"][:24] + ".lock"), "w") as lk:
            fcntl.flock(lk, fcntl.LOCK_EX)
            if not os.path.exists(done):
                if os.environ.get("KAPPA_GOLDEN_NOVERIFY") != "1":
                    s = sha256_file(arc)
                    if s != ent["sha256"]:
                        raise GoldenError("%s: sha256 %s, manifest says %s" % (arc, s, ent["sha256"]))
                tmp = dest + ".part"
                if os.path.exists(tmp):
                    subprocess.run(["rm", "-rf", tmp], check=True)
                os.makedirs(tmp)
                with tarfile.open(arc, "r:xz") as t:
                    for mem in t.getmembers():
                        if mem.name.startswith("/") or ".." in mem.name.split("/"):
                            raise GoldenError("%s: bad member %s" % (arc, mem.name))
                    try:
                        t.extractall(tmp, filter="data")
                    except TypeError:  # a Python without extraction filters
                        t.extractall(tmp)
                os.rename(tmp, dest)
                with open(done, "w") as fh:
                    fh.write(ent["sha256"] + "\n")
    return root


def staging(harness):
    """record: the staging directory of <harness> (created)"""
    d = os.path.join(os.path.abspath(os.environ["KAPPA_GOLDEN_RECORD"]), flavour(), harness)
    os.makedirs(d, exist_ok=True)
    return d


def harness_dir(harness):
    m = mode()
    if m == "replay":
        return extracted(harness)
    if m == "record":
        return staging(harness)
    raise GoldenError("golden: live mode has no harness directory")


# ---------------------------------------------------------------------------
# records


class Store(object):
    def __init__(self, harness):
        self.harness = harness
        self.mode = mode()
        self.root = harness_dir(harness)
        self.missing = 0

    def files(self, *parts):
        """the files/ tree (frozen corpora, output trees)"""
        return os.path.join(self.root, "files", *parts)

    def _path(self, k):
        return os.path.join(self.root, "rec", k[:2], k + ".json")

    def has(self, keyobj):
        return os.path.isfile(self._path(key(keyobj)))

    def _shard(self, hh):
        """the records of recs/<hh>.jsonl (the sharded form the Rust tests
        record, 11b): {sha: line}"""
        if not hasattr(self, "_shards"):
            self._shards = {}
        if hh not in self._shards:
            idx = {}
            p = os.path.join(self.root, "recs", hh + ".jsonl")
            if os.path.isfile(p):
                with open(p) as fh:
                    for line in fh:
                        if line.startswith('{"k":"'):
                            idx[line[6:70]] = line
            self._shards[hh] = idx
        return self._shards[hh]

    def get(self, keyobj):
        k = key(keyobj)
        p = self._path(k)
        if not os.path.isfile(p):
            line = self._shard(k[:2]).get(k)
            if line is not None:
                return dec(json.loads(line)["value"])
            self.missing += 1
            raise Missing("golden %s: no record %s for %s" % (self.harness, k, canon(keyobj)[:300]))
        with open(p) as fh:
            return dec(json.load(fh)["value"])

    def put(self, keyobj, value, name=None):
        k = key(keyobj)
        p = self._path(k)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        d = {"key": enc(keyobj), "value": enc(value)}
        if name is not None:
            d["name"] = name
        tmp = "%s.%d.%d.tmp" % (p, os.getpid(), threading.get_ident())
        with open(tmp, "w") as fh:
            # not sort_keys: a recorded value keeps the order of its dicts
            # (e.g. an AST that a harness serializes again); the record's
            # name is key(keyobj), computed on the canonical (sorted) form
            json.dump(d, fh, separators=(",", ":"))
        os.rename(tmp, p)
        return k


_stores = {}


def store(harness):
    """the Store of <harness> in replay or record mode, None in live mode"""
    if mode() == "live":
        return None
    if harness not in _stores:
        _stores[harness] = Store(harness)
    return _stores[harness]


def call(st, keyobj, fn, name=None):
    """the OCaml output for keyobj: fn() in live mode, fn() recorded in
    record mode, the record in replay mode (Missing when absent)"""
    if st is None:
        return fn()
    if st.mode == "replay":
        return st.get(keyobj)
    v = fn()
    st.put(keyobj, v, name)
    return v


def file_key(path, rel_to=None):
    """a file as part of a key: its name (relative to rel_to) and bytes"""
    with open(path, "rb") as fh:
        b = fh.read()
    return [os.path.relpath(path, rel_to) if rel_to else os.path.basename(path), b]


# ---------------------------------------------------------------------------
# the patched oracle's metadata (replay: no binary)


def stub_patched_bin():
    """replay: a directory standing for KNOWN_DIFFS_PATCHED_BIN: the
    recorded PATCHES and KASA_PATCHES files and, for every recorded binary
    name, a stub executable that fails (the hooks check that the binary
    exists; the harness serves their reruns from the records). None when
    the flavour has no patched oracle (unpatched: no meta archive)"""
    if not os.path.isfile(os.path.join(set_dir(), flavour(), "meta.tar.xz")):
        return None
    root = extracted("meta")
    src = os.path.join(root, "files", "patched-bin")
    dest = os.path.join(os.path.dirname(root), "stub-patched-bin")
    if os.path.isdir(dest):
        return dest
    tmp = dest + ".%d" % os.getpid()
    os.makedirs(tmp, exist_ok=True)
    with open(os.path.join(src, "LISTING")) as fh:
        names = [l.strip() for l in fh if l.strip()]
    for n in names:
        p = os.path.join(tmp, n)
        os.makedirs(os.path.dirname(p), exist_ok=True)
        with open(p, "w") as fh:
            fh.write("#!/bin/sh\necho 'golden stub of the patched OCaml %s: not runnable' >&2\nexit 125\n" % n)
        os.chmod(p, 0o755)
    for f in ("PATCHES", "KASA_PATCHES"):
        if os.path.isfile(os.path.join(src, f)):
            with open(os.path.join(src, f), "rb") as a, open(os.path.join(tmp, f), "wb") as b:
                b.write(a.read())
    try:
        os.rename(tmp, dest)
    except OSError:  # another process made it
        subprocess.run(["rm", "-rf", tmp])
    return dest


def record_patched_bin_meta():
    """record (patched flavour): PATCHES, KASA_PATCHES and the list of
    executables of KNOWN_DIFFS_PATCHED_BIN into meta/files/patched-bin"""
    p = os.environ.get("KNOWN_DIFFS_PATCHED_BIN")
    if not p:
        return
    d = os.path.join(staging("meta"), "files", "patched-bin")
    os.makedirs(d, exist_ok=True)
    names = []
    for dp, dn, fn in os.walk(p):
        dn[:] = [x for x in dn if x not in ("src",)]
        for f in fn:
            q = os.path.join(dp, f)
            if os.access(q, os.X_OK) and os.path.isfile(q):
                names.append(os.path.relpath(q, p))
    with open(os.path.join(d, "LISTING"), "w") as fh:
        fh.write("\n".join(sorted(names)) + "\n")
    for f in ("PATCHES", "KASA_PATCHES"):
        if os.path.isfile(os.path.join(p, f)):
            with open(os.path.join(p, f), "rb") as a, open(os.path.join(d, f), "wb") as b:
                b.write(a.read())


# ---------------------------------------------------------------------------
# provenance, pack, verify


def _git(*args):
    try:
        return subprocess.run(["git", "-C", REPO] + list(args), stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                              check=True).stdout.decode().strip()
    except (OSError, subprocess.CalledProcessError):
        return None


def tree_sha(d, skip=("__pycache__",)):
    h = hashlib.sha256()
    for dp, dn, fn in os.walk(d):
        dn[:] = sorted(x for x in dn if x not in skip)
        for f in sorted(fn):
            q = os.path.join(dp, f)
            h.update(os.path.relpath(q, d).encode() + b"\0")
            with open(q, "rb") as fh:
                h.update(hashlib.sha256(fh.read()).digest())
    return h.hexdigest()


def provenance():
    ocaml = os.path.join(REPO, "_build", "install", "default", "bin")
    p = os.environ.get("KNOWN_DIFFS_PATCHED_BIN")
    bins = {}
    for d, tag in ((ocaml, "unpatched"), (p, "patched")):
        if d and os.path.isdir(d):
            for f in sorted(os.listdir(d)):
                q = os.path.join(d, f)
                if os.path.isfile(q) and os.access(q, os.X_OK):
                    bins["%s/%s" % (tag, f)] = sha256_file(q)
    info = {
        "flavour": flavour(),
        "git_head": _git("rev-parse", "HEAD"),
        "git_dirty_files": [l for l in (_git("status", "--porcelain") or "").splitlines() if l],
        "ocaml_core_tree": _git("rev-parse", "HEAD:core"),
        "registry_sha256": tree_sha(os.path.join(HERE, "known_diffs")),
        "registry_entries": sorted(f for f in os.listdir(os.path.join(HERE, "known_diffs"))
                                   if f.startswith("UB-") and f.endswith(".json")),
        "known_diffs": os.environ.get("KNOWN_DIFFS", "1"),
        "patched_bin": p,
        "binaries_sha256": bins,
    }
    if p:
        for f in ("PATCHES", "KASA_PATCHES"):
            q = os.path.join(p, f)
            if os.path.isfile(q):
                with open(q) as fh:
                    info[f] = [l.strip() for l in fh if l.strip()]
    return info


def provenance_to(root):
    """record: write <root>/provenance.json"""
    with open(os.path.join(root, "provenance.json"), "w") as fh:
        json.dump(provenance(), fh, indent=1, sort_keys=True)


def _tar_filter(ti):
    ti.uid = ti.gid = 0
    ti.uname = ti.gname = ""
    ti.mtime = 0
    return ti


def shard_stage(src):
    """recs-stage/*.jsonl (the records the Rust tests append, one line
    each: {"k": SHA, "key", "value"[, "name"]}) -> recs/<hh>.jsonl, sorted
    by key, one line per key (merged with an existing recs/). Two different
    values for one key are a conflict: GoldenError. Returns the number of
    records."""
    st = os.path.join(src, "recs-stage")
    if not os.path.isdir(st):
        return None
    out = os.path.join(src, "recs")
    os.makedirs(out, exist_ok=True)
    # pass 1: distribute the lines by key prefix (bounded memory)
    tmpd = os.path.join(src, "recs-tmp")
    os.makedirs(tmpd, exist_ok=True)
    parts = {}
    try:
        srcs = [os.path.join(st, f) for f in sorted(os.listdir(st))]
        srcs += [os.path.join(out, f) for f in sorted(os.listdir(out))]
        for f in srcs:
            with open(f) as fh:
                for line in fh:
                    if not line.startswith('{"k":"'):
                        if line.strip():
                            raise GoldenError("%s: not a record line: %r" % (f, line[:80]))
                        continue
                    hh = line[6:8]
                    if hh not in parts:
                        parts[hh] = open(os.path.join(tmpd, hh), "w")
                    parts[hh].write(line if line.endswith("\n") else line + "\n")
        for fh in parts.values():
            fh.close()
        # pass 2: per prefix, one line per key, sorted
        n = 0
        conflicts = []
        for hh in sorted(parts):
            recs = {}
            with open(os.path.join(tmpd, hh)) as fh:
                for line in fh:
                    k = line[6:70]
                    if k not in recs:
                        # the Rust key (oracle_client::golden::key) must be
                        # golden.py's key of the same input
                        kk = key(dec(json.loads(line)["key"]))
                        if kk != k:
                            raise GoldenError("%s: record named %s but its key hashes to %s" % (src, k, kk))
                    if k in recs and recs[k] != line:
                        a, b = json.loads(recs[k]), json.loads(line)
                        if a["value"] != b["value"]:
                            conflicts.append("%s %s" % (k, canon(dec(a["key"]))[:200]))
                        continue
                    recs[k] = line
            with open(os.path.join(out, hh + ".jsonl"), "w") as fh:
                for k in sorted(recs):
                    fh.write(recs[k])
            n += len(recs)
        if conflicts:
            raise GoldenError("%s: %d keys recorded with different values: %s"
                              % (src, len(conflicts), "; ".join(conflicts[:5])))
        return n
    finally:
        for fh in parts.values():
            fh.close()
        subprocess.run(["rm", "-rf", tmpd])


def pack_one(src, arc, name):
    """deterministic tar.xz of src (members under name/; recs-stage/ is
    sharded into recs/ first and not archived)"""
    shard_stage(src)
    tmp = arc + ".part"
    nfiles = 0
    nrec = 0
    raw = 0
    import contextlib
    import lzma
    import shutil
    with open(tmp, "wb") as out, contextlib.ExitStack() as stack:
        xzbin = shutil.which("xz")
        if xzbin:  # multithreaded, a fixed thread count (the same blocks on every machine)
            proc = subprocess.Popen([xzbin, "-6", "-T8", "-c"], stdin=subprocess.PIPE, stdout=out)
            xz = proc.stdin
        else:
            proc = None
            xz = stack.enter_context(lzma.open(out, "wb", preset=6))
        if True:
            with tarfile.open(fileobj=xz, mode="w|", format=tarfile.PAX_FORMAT) as t:
                entries = []
                for dp, dn, fn in os.walk(src):
                    if dp == src:
                        dn[:] = [x for x in dn if x not in ("recs-stage", "recs-tmp")]
                    dn.sort()
                    for x in dn:
                        entries.append(os.path.join(dp, x))
                    for f in sorted(fn):
                        entries.append(os.path.join(dp, f))
                for q in sorted(entries, key=lambda q: os.path.relpath(q, src).split(os.sep)):
                    rel = os.path.relpath(q, src)
                    ti = t.gettarinfo(q, arcname=name + "/" + rel)
                    ti = _tar_filter(ti)
                    if ti.isreg():
                        nfiles += 1
                        raw += ti.size
                        if rel.startswith("rec" + os.sep):
                            nrec += 1
                        elif rel.startswith("recs" + os.sep) and rel.endswith(".jsonl"):
                            with open(q, "rb") as fh:
                                nrec += sum(1 for _ in fh)
                        with open(q, "rb") as fh:
                            t.addfile(ti, fh)
                    else:
                        t.addfile(ti)
        if proc is not None:
            proc.stdin.close()
            if proc.wait() != 0:
                raise GoldenError("xz failed on %s" % src)
    os.rename(tmp, arc)
    return {"sha256": sha256_file(arc), "bytes": os.path.getsize(arc), "raw_bytes": raw, "files": nfiles,
            "records": nrec}


def pack(stage, setdir, sid, only=None):
    os.makedirs(setdir, exist_ok=True)
    mp = os.path.join(setdir, "MANIFEST.json")
    m = {}
    if os.path.isfile(mp):
        with open(mp) as fh:
            m = json.load(fh)
    m.setdefault("id", sid)
    m.setdefault("archives", {})
    m.setdefault("provenance", {})
    for fl in FLAVOURS:
        fd = os.path.join(stage, fl)
        if not os.path.isdir(fd):
            continue
        for h in sorted(os.listdir(fd)):
            if only and not ({h, "%s/%s" % (fl, h), "%s/*" % fl} & only):
                continue
            src = os.path.join(fd, h)
            if not os.path.isdir(src):
                continue
            os.makedirs(os.path.join(setdir, fl), exist_ok=True)
            rel = "%s/%s.tar.xz" % (fl, h)
            ent = pack_one(src, os.path.join(setdir, rel), h)
            pv = os.path.join(src, "provenance.json")
            if not os.path.isfile(pv):
                # the Layer-2 test harnesses (11b): one provenance per flavour
                pv = os.path.join(fd, "provenance.json")
            if os.path.isfile(pv):
                with open(pv) as fh:
                    ent["provenance"] = json.load(fh)
            m["archives"][rel] = ent
            sys.stderr.write("golden pack: %s %d files %d records %d -> %d bytes\n"
                             % (rel, ent["files"], ent["records"], ent["raw_bytes"], ent["bytes"]))
    m["total_bytes"] = sum(e["bytes"] for e in m["archives"].values())
    m["provenance"] = top_provenance(m["archives"])
    text = json.dumps(m, indent=1, sort_keys=True) + "\n"
    os.makedirs(MANIFEST_DIR, exist_ok=True)
    for path in (mp, manifest_path(sid)):  # atomically: a replay may be reading it
        tmp = "%s.%d.tmp" % (path, os.getpid())
        with open(tmp, "w") as fh:
            fh.write(text)
        os.replace(tmp, path)
    return m


def top_provenance(archives):
    """the set's provenance: per flavour, the oracle state its archives were
    recorded from (the fields every archive of the flavour agrees on; the
    git heads and the archives of each)"""
    top = {}
    for fl in FLAVOURS:
        ents = {rel: e["provenance"] for rel, e in sorted(archives.items())
                if rel.startswith(fl + "/") and e.get("provenance")}
        if not ents:
            continue
        keys = set.intersection(*(set(p) for p in ents.values()))
        common = {}
        for k in sorted(keys):
            vals = [json.dumps(p[k], sort_keys=True) for p in ents.values()]
            if len(set(vals)) == 1 and k not in ("git_dirty_files",):
                common[k] = next(iter(ents.values()))[k]
        heads = {}
        for rel, p in ents.items():
            heads.setdefault(p.get("git_head") or "?", []).append(rel.split("/", 1)[1][:-len(".tar.xz")])
        common["recorded_at"] = {h: sorted(v) for h, v in sorted(heads.items())}
        top[fl] = common
    return top


def verify(setdir):
    sid = set_id(setdir)
    m = load_manifest(sid)
    bad = 0
    for rel, ent in sorted(m["archives"].items()):
        p = os.path.join(setdir, rel)
        if not os.path.isfile(p):
            print("MISSING %s" % rel)
            bad += 1
            continue
        s = sha256_file(p)
        if s != ent["sha256"]:
            print("BAD     %s (sha256 %s, manifest %s)" % (rel, s, ent["sha256"]))
            bad += 1
        else:
            print("OK      %s %d bytes" % (rel, ent["bytes"]))
    return 1 if bad else 0


def main(argv):
    if not argv:
        sys.stderr.write(__doc__)
        return 2
    cmd = argv[0]
    try:
        if cmd == "mode":
            print(mode())
        elif cmd == "flavour":
            print(flavour())
        elif cmd == "dir" and len(argv) == 2:
            print(harness_dir(argv[1]))
        elif cmd == "stub-patched-bin":
            print(stub_patched_bin() or "")
        elif cmd == "record-meta":
            record_patched_bin_meta()
        elif cmd == "provenance" and len(argv) == 2:
            with open(argv[1], "w") as fh:
                json.dump(provenance(), fh, indent=1, sort_keys=True)
        elif cmd == "files" and len(argv) == 2:
            print(os.path.join(harness_dir(argv[1]), "files"))
        elif cmd == "pack" and len(argv) >= 4:
            pack(os.path.abspath(argv[1]), os.path.abspath(argv[2]), argv[3], set(argv[4:]) or None)
        elif cmd == "verify":
            return verify(os.path.abspath(argv[1] if len(argv) > 1 else set_dir()))
        elif cmd == "get" and len(argv) == 3:
            p = os.path.join(harness_dir(argv[1]), "rec", argv[2][:2], argv[2] + ".json")
            if os.path.isfile(p):
                with open(p) as fh:
                    rec = json.load(fh)
            else:
                rec = json.loads(Store(argv[1])._shard(argv[2][:2])[argv[2]])
            sys.stdout.write(json.dumps(rec, indent=1)[:200000] + "\n")
        elif cmd == "selftest":
            return _selftest()
        else:
            sys.stderr.write(__doc__)
            return 2
    except GoldenError as e:
        sys.stderr.write("golden: %s\n" % e)
        return 3
    return 0


def _selftest():
    import tempfile
    x = {"a": [b"\x00\xff", (1, b"x", None), 2.5, True, "s"], "b": ()}
    assert dec(enc(x)) == x and isinstance(dec(enc(x))["a"][1], tuple)
    assert key(x) == key(dec(enc(x)))
    d = tempfile.mkdtemp(prefix="golden-selftest.")
    try:
        os.environ.pop("KAPPA_GOLDEN", None)
        os.environ["KAPPA_GOLDEN_RECORD"] = os.path.join(d, "stage")
        os.environ["KAPPA_GOLDEN_FLAVOUR"] = "unpatched"
        os.environ.pop("KNOWN_DIFFS_PATCHED_BIN", None)
        _stores.clear()
        st = store("selftest")
        assert call(st, {"in": b"q"}, lambda: (0, b"out")) == (0, b"out")
        os.makedirs(st.files(), exist_ok=True)
        with open(st.files("f.txt"), "w") as fh:
            fh.write("hello\n")
        # a record in the Rust tests' form (recs-stage, sharded by pack)
        os.makedirs(os.path.join(st.root, "recs-stage"), exist_ok=True)
        with open(os.path.join(st.root, "recs-stage", "1.jsonl"), "w") as fh:
            line = '{"k":"%s","key":%s,"value":"sharded"}\n' % (key({"rust": 1}), json.dumps({"rust": 1}))
            fh.write(line + line)
        sid = "selftest-%d" % os.getpid()
        pack(os.path.join(d, "stage"), os.path.join(d, sid), sid)
        del os.environ["KAPPA_GOLDEN_RECORD"]
        os.environ["KAPPA_GOLDEN"] = os.path.join(d, sid)
        os.environ["KAPPA_GOLDEN_CACHE"] = os.path.join(d, "cache")
        _stores.clear()
        st = store("selftest")
        assert call(st, {"in": b"q"}, lambda: 1 / 0) == (0, b"out")
        try:
            st.get({"in": b"other"})
            raise AssertionError("missing record not reported")
        except Missing:
            pass
        with open(st.files("f.txt")) as fh:
            assert fh.read() == "hello\n"
        assert st.get({"rust": 1}) == "sharded"
        assert verify(os.path.join(d, sid)) == 0
        print("golden selftest: OK")
        return 0
    finally:
        try:
            os.remove(manifest_path("selftest-%d" % os.getpid()))
        except OSError:
            pass
        for k in ("KAPPA_GOLDEN", "KAPPA_GOLDEN_RECORD", "KAPPA_GOLDEN_FLAVOUR", "KAPPA_GOLDEN_CACHE"):
            os.environ.pop(k, None)
        subprocess.run(["rm", "-rf", d])


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
