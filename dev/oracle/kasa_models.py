#!/usr/bin/env python3
"""List the model sets of the KaSa gates (Phase 8), one per line:
"SYNTAX<TAB>FILE1 FILE2 ..." (absolute paths).

    python3 -I dev/oracle/kasa_models.py integration   # every KaSa/KaSim
        # command of tests/integration/*/*/README: its .ka files and -syntax
        # (default 4)
    python3 -I dev/oracle/kasa_models.py examples      # examples/**/*.ka,
        # syntax 4 (the oracle_frontend test and kasa_compare.sh try 3 when
        # 4 does not parse)
"""
import glob
import os
import re
import shlex
import sys

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))


def integration():
    seen = set()
    for readme in sorted(glob.glob(os.path.join(REPO, "tests/integration/*/*/README"))):
        d = os.path.dirname(readme)
        for line in open(readme, errors="replace"):
            if not re.search(r'"\$\{KAPPABIN\}"(KaSa|KaSim|KaDE)\b', line):
                continue
            cmd = line.split("||")[0].strip()
            try:
                toks = shlex.split(cmd)
            except ValueError:
                continue
            files = [os.path.normpath(os.path.join(d, t)) for t in toks[1:] if t.endswith(".ka")]
            if not files or not all(os.path.isfile(f) for f in files):
                continue
            syn = "4"
            for i, t in enumerate(toks):
                if t == "-syntax" and i + 1 < len(toks):
                    syn = toks[i + 1].lstrip("Vv")
            key = (syn, tuple(files))
            if key not in seen:
                seen.add(key)
                print("%s\t%s" % (syn, " ".join(files)))


def examples():
    for f in sorted(glob.glob(os.path.join(REPO, "examples/**/*.ka"), recursive=True)):
        print("4\t%s" % f)


if __name__ == "__main__":
    {"integration": integration, "examples": examples}[sys.argv[1]]()
