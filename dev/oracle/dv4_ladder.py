#!/usr/bin/env python3
# DV-4 calibration models (Phase 8d, runs/8/d-C/dv4): usage dv4_ladder.py A [NB] > m.ka
# big_1-style double-stranded DNA species with A agents (syntax 3), single %init, big_1's agent order
import sys
A = int(sys.argv[1]); NB = int(sys.argv[2]) if len(sys.argv) > 2 else 0; P = A // 2; odd = A % 2
S = "pol, lig, dnm, dg, meth~false, base_state~OK, xrc, ape"
n1 = P + odd
b = [0]
def nb():
    b[0] += 1; return b[0]
pair = {}; s1 = {}; s2 = {}
ags = []
for k in range(n1):
    if k < P: pair[k] = nb()
    if k < n1 - 1: s1[k] = nb()
    if k < P - 1: s2[k] = nb()
    e3 = "e3~lig" + ("!%d" % s1[k-1] if k > 0 else "")
    e5 = "e5~lig" + ("!%d" % s1[k] if k < n1 - 1 else "")
    base = "base~G" + ("!%d" % pair[k] if k < P else "")
    ags.append("DNA(%s, %s, %s, init~G, %s)" % (S, e3, base, e5))
    if k < P:
        f5 = "e5~lig" + ("!%d" % s2[k-1] if k > 0 else "")
        f3 = "e3~lig" + ("!%d" % s2[k] if k < P - 1 else "")
        ags.append("DNA(%s, %s, base~C!%d, init~C, %s)" % (S, f5, pair[k], f3))
# NB extra B(x) agents bound to the pol site of the last NB DNA agents (+1 test each)
n0 = len(ags)
for j in range(NB):
    k = n0 - 1 - j
    bb = nb()
    ags[k] = ags[k].replace("DNA(pol,", "DNA(pol!%d," % bb, 1)
    ags.append("B(x!%d)" % bb)
print("%init: 1 " + ", \\\n\t".join(ags))
