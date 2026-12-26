"""Checks of an installed kappy wheel, run by dev/kappy/test-wheel.sh with
the virtual environment's Python (python -I check_wheel.py WORKDIR).

Prints what the wheel holds and which bin directory kappy picks; the last
line is the mode for test-wheel.sh: "full" (KappaSwitchman bundled: the
whole tests/kappy runs) or "pure" (no switchman: Python-only tests).
Raises (exit status 1) when a check fails."""
import os
import shutil
import subprocess
import sys
import time

import kappy
import kappy.kappa_std as ks

WORK = sys.argv[1]
MODEL = "%agent: A(x)\n%init: 10 A()\n'r' A(x[.]), A(x[.]) -> A(x[1]), A(x[1]) @ 1\n"


def children_exes(pid):
    """Executables of the child processes of pid (Linux /proc; {} elsewhere)."""
    out = {}
    if not os.path.isdir("/proc/self"):
        return out
    for d in os.listdir("/proc"):
        if not d.isdigit():
            continue
        try:
            with open("/proc/%s/stat" % d) as f:
                ppid = int(f.read().rsplit(")", 1)[1].split()[1])
            if ppid == pid:
                out[int(d)] = os.readlink("/proc/%s/exe" % d)
        except (OSError, ValueError, IndexError):
            pass
    return out


def check_client(client, bin_dir, what):
    sw = client.switch_agent.args[0]
    assert os.path.dirname(os.path.abspath(sw)) == os.path.abspath(bin_dir), \
        "%s: switchman %s not from %s" % (what, sw, bin_dir)
    client.add_model_string(MODEL, 0, "m.ka")
    client.project_parse()
    exes = {}
    for _ in range(50):  # the agents start with the switchman
        exes = children_exes(client.switch_agent.pid)
        if len(exes) >= 3 or not os.path.isdir("/proc/self"):
            break
        time.sleep(0.1)
    for pid, exe in sorted(exes.items()):
        print("  %s: agent pid %d runs %s" % (what, pid, exe))
        assert os.path.dirname(exe) == os.path.realpath(bin_dir), \
            "%s: agent %s not from %s" % (what, exe, bin_dir)
    if os.path.isdir("/proc/self"):
        names = sorted(os.path.basename(e) for e in exes.values())
        assert names == ["KaMoHa", "KaSaAgent", "KaSimAgent"], \
            "%s: agents %s" % (what, names)
    client.shutdown()
    print("  %s: switchman %s, parse ok" % (what, sw))


print("kappy %s from %s" % (kappy.__version__, os.path.dirname(kappy.__file__)))
assert kappy.__version__ != "unknown", "no kappy/_version.py in the wheel"
kasim_dir = os.path.abspath(os.environ["KASIM_DIR"])
assert not os.path.abspath(kappy.__file__).startswith(kasim_dir + os.sep), \
    "kappy imported from the source tree"
b = ks.BUNDLED_BIN_DIR
if os.path.isdir(b):
    for n in sorted(os.listdir(b)):
        p = os.path.join(b, n)
        print("bundled %-20s %9d bytes, mode %o"
              % (n, os.path.getsize(p), os.stat(p).st_mode & 0o777))
        assert os.name == "nt" or os.access(p, os.X_OK), p + " is not executable"
print("candidates:", ks.candidate_bin_dirs())
print("BIN_DIR", ks.BIN_DIR)

if os.path.isfile(os.path.join(b, ks.SWITCHMAN)):
    assert ks.BIN_DIR == b, "kappy did not pick its bundled binaries first"
    check_client(ks.KappaStd(), b, "bundled")
    # kappa_bin_path and KAPPY_DIR still select another bin directory
    alt = os.path.join(WORK, "alt")
    os.makedirs(os.path.join(alt, "bin"))
    for n in os.listdir(b):
        shutil.copy2(os.path.join(b, n), os.path.join(alt, "bin", n))
    check_client(ks.KappaStd(kappa_bin_path=os.path.join(alt, "bin")),
                 os.path.join(alt, "bin"), "kappa_bin_path")
    env = dict(os.environ, KAPPY_DIR=alt)
    got = subprocess.check_output(
        [sys.executable, "-I", "-c",
         "import kappy.kappa_std as k; print(k.BIN_DIR)"], env=env).decode().strip()
    assert got == os.path.join(alt, "bin"), "KAPPY_DIR: BIN_DIR = " + got
    print("  KAPPY_DIR: BIN_DIR %s" % got)
    print("full")
else:
    assert ks.BIN_DIR is None or not ks.BIN_DIR.startswith(b), ks.BIN_DIR
    if ks.BIN_DIR is None:
        try:
            ks.KappaStd()
            raise AssertionError("KappaStd() without binaries did not fail")
        except kappy.KappaError as e:
            print("  KappaStd() without binaries: KappaError: %s" % e)
    print("pure")
