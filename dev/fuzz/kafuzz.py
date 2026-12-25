#!/usr/bin/env python3
"""Random-model differential fuzzing of the Rust KaSim against the OCaml one.

docs/rust-rewrite/FUZZ.md describes the design.  Run with `python3 -I`
(isolated mode: nothing is imported from the working directory).

  kafuzz.py gen SEED [--syntax 3|4]       print the model of SEED
  kafuzz.py run --out DIR [--budget S] [--jobs N] [--seed0 N | --case-list F] [--corpus-ratio F]
  kafuzz.py check MODEL [-- KaSim options]  compare one model, one option set
  kafuzz.py minimise CASE_DIR             delta-debug a saved divergence
  kafuzz.py stats DIR                     (re)write DIR/summary.txt
  kafuzz.py recheck DIR                   rerun the divergences of DIR
  kafuzz.py merge OUT SHARD...            merge the results of several runs
  kafuzz.py kasa --out DIR [--budget S] [--jobs N] [--seed0 N] [--runs K] [--no-sym]
                                          KaSa mode: random models x random KaSa option sets
  kafuzz.py kasa-recheck DIR              rerun the KaSa-mode divergences of DIR
  kafuzz.py kasa-minimise RUN_DIR         delta-debug one KaSa-mode divergence
  kafuzz.py kade --out DIR [--budget S] [--jobs N] [--seed0 N] [--runs K]
                                          KaDE mode: random models x random KaDE option sets
  kafuzz.py kade-recheck DIR              rerun the KaDE-mode divergences of DIR
  kafuzz.py kade-minimise RUN_DIR         delta-debug one KaDE-mode divergence

Binaries: env OCAMLBIN (default _build/install/default/bin), RUSTBIN
(default rust/target/release; must hold KaSim and trace-diff).
Everything is deterministic from the seed: the model, the option sets and
the KaSim seeds of case N only depend on N.
"""

import atexit
import hashlib
import json
import os
import random
import re
import shutil
import signal
import subprocess
import sys
import tempfile
import threading
import time
from collections import Counter
from concurrent.futures import ThreadPoolExecutor, as_completed

ROOT = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
sys.path.insert(0, os.path.join(ROOT, "dev", "oracle"))
import known_diffs  # noqa: E402

# differences attributed to fixed upstream bugs (docs/rust-rewrite/KNOWN_DIFFS.md):
# a run whose every difference is explained gets the verdict "known"
KD = known_diffs.load()


def explain_known(res, gate, case, items, ctx=None):
    """items: [(kind, artifact, ocaml bytes, rust bytes)] of a DIFF run;
    turns the verdict into "known" when every difference is explained."""
    if not KD or res.get("verdict") != "DIFF":
        return res
    known, bad = KD.explain_all(gate, case, items, ctx)
    if known and not bad:
        res["verdict"] = "known"
        res["known"] = known
    return res

# ---------------------------------------------------------------------------
# Generator
# ---------------------------------------------------------------------------

AGENT_NAMES = ["A", "B", "C", "D", "E", "Kin", "Sub", "P_1", "x~y", "R-1"]
SITE_NAMES = ["a", "b", "c", "x", "y", "z", "l", "r", "s1", "s2", "p"]
STATE_NAMES = ["u", "p", "on", "off", "s0", "s1", "s2", "ph", "x_1"]


def wchoice(r, items):
    """items: list of (weight, value)"""
    tot = sum(w for w, _ in items)
    x = r.random() * tot
    for w, v in items:
        x -= w
        if x < 0:
            return v
    return items[-1][1]


class SiteSig:
    def __init__(self, name, kind, states=None, cmin=0, cmax=None):
        self.name = name
        self.kind = kind  # 'port' | 'counter'
        self.states = states or []
        self.cmin = cmin
        self.cmax = cmax


class AgentSig:
    def __init__(self, name, sites):
        self.name = name
        self.sites = sites

    def site(self, n):
        for s in self.sites:
            if s.name == n:
                return s
        return None

    def ports(self):
        return [s for s in self.sites if s.kind == "port"]


class Model:
    """Feature counters plus the text of the model."""

    def __init__(self, syntax):
        self.syntax = syntax
        self.features = Counter()
        self.lines = []


class Gen:
    def __init__(self, seed, syntax=None):
        self.r = random.Random(seed)
        r = self.r
        self.syntax = syntax if syntax else (3 if r.random() < 0.2 else 4)
        self.v3 = self.syntax == 3
        self.feat = Counter()
        self.bond_counter = 0
        self.vars = []  # names of %var (usable in expressions)
        self.obs = []
        self.tokens = []
        self.labels = []
        self.track_obs = []
        self.const_vars = []
        self.profile = wchoice(r, [(6, "plain"), (1, "polymer"), (1, "clash"), (1, "edge"), (1, "tokens")])
        self.feat["profile:" + self.profile] += 1

    # -- signature ---------------------------------------------------------
    def gen_signature(self):
        r = self.r
        n = wchoice(r, [(2, 1), (4, 2), (4, 3), (2, 4), (1, 5)])
        names = r.sample(AGENT_NAMES if r.random() < 0.2 else AGENT_NAMES[:5], n)
        if self.v3:
            names = [x for x in names if re.match(r"^[A-Za-z][A-Za-z0-9_]*$", x)] or ["A"]
        agents = []
        for name in names:
            ns = wchoice(r, [(1, 0), (3, 1), (4, 2), (3, 3), (1, 4), (1, 5)])
            snames = r.sample(SITE_NAMES, ns)
            sites = []
            for s in snames:
                if r.random() < 0.12 and self.profile != "polymer" and not self.v3:
                    cmin = wchoice(r, [(5, 0), (1, -2), (1, 1)])
                    if self.v3:
                        cmin = max(cmin, 0)
                    cmax = cmin + wchoice(r, [(2, 1), (2, 2), (2, 3), (1, 5), (1, 10)])
                    sites.append(SiteSig(s, "counter", cmin=cmin, cmax=cmax))
                    self.feat["sig:counter"] += 1
                else:
                    st = []
                    if r.random() < 0.45:
                        st = r.sample(STATE_NAMES, wchoice(r, [(1, 1), (4, 2), (2, 3)]))
                        self.feat["sig:internal"] += 1
                    sites.append(SiteSig(s, "port", states=st))
            agents.append(AgentSig(name, sites))
        if self.profile == "polymer":
            agents[0].sites = [s for s in agents[0].sites if s.name not in ("l", "r")] + [
                SiteSig("l", "port"), SiteSig("r", "port")]
        self.agents = agents
        # contact map: allowed bonds between (agent, site) pairs
        ports = [(a.name, s.name) for a in agents for s in a.ports()]
        pairs = []
        p_bond = 0.35 if len(ports) < 8 else 0.2
        for i in range(len(ports)):
            for j in range(i, len(ports)):
                if r.random() < p_bond:
                    pairs.append((ports[i], ports[j]))
        if self.profile == "polymer":
            pairs.append(((agents[0].name, "l"), (agents[0].name, "r")))
        self.contact = set()
        for a, b in pairs:
            self.contact.add((a, b))
            self.contact.add((b, a))
        self.declared_cm = r.random() < 0.25
        if self.declared_cm:
            self.feat["sig:contact_map"] += 1

    def partners(self, ag, site):
        return sorted(b for (a, b) in self.contact if a == (ag, site))

    def can_bind(self, x, y):
        return (x, y) in self.contact

    def render_sig(self, a):
        parts = []
        for s in a.sites:
            if s.kind == "counter":
                if self.v3:
                    t = "%s:%d" % (s.name, s.cmin)
                    if s.cmax is not None:
                        t += "+=%d" % s.cmax
                else:
                    t = "%s{=%d" % (s.name, s.cmin)
                    if s.cmax is not None:
                        t += " / +=%d" % s.cmax
                    t += "}"
            else:
                t = s.name
                if self.v3:
                    t += "".join("~" + x for x in s.states)
                    if self.declared_cm:
                        t += "".join("!%s.%s" % (ps, pa) for (pa, ps) in self.partners(a.name, s.name))
                else:
                    if s.states:
                        t += "{" + " ".join(s.states) + "}"
                    if self.declared_cm:
                        ps = self.partners(a.name, s.name)
                        if ps:
                            t += "[" + " ".join("%s.%s" % (x, y) for (y, x) in ps) + "]"
            parts.append(t)
        return "%%agent: %s(%s)" % (a.name, ", ".join(parts))

    # -- patterns ------------------------------------------------------------
    def agent(self, name):
        for a in self.agents:
            if a.name == name:
                return a
        raise KeyError(name)

    def new_bond(self):
        self.bond_counter += 1
        return self.bond_counter

    def gen_rule_struct(self, max_lhs=3, allow_create=True, allow_delete=True, for_mixture=False,
                        pattern_only=False, simple=False, allow_cvar=False):
        """Returns a list of slots.  A slot is a dict: type, lhs (bool), rhs (bool),
        sites: {name: {'it','im','lt','lr','ct','cd'}}.
        it: internal test (None|'#'|state), im: new state or None
        lt: link test (None|'.'|'_'|'#'|('t',site,ag)|('b',n)); lr: rhs link
        (None = unchanged | '.' | ('b',n)); ct: counter test (None|(op,n)|('v',name)); cd: delta."""
        r = self.r
        self.bond_counter = 0
        slots = []
        if for_mixture:
            n_lhs = 0
            n_create = wchoice(r, [(5, 1), (3, 2), (1, 3)])
        else:
            n_lhs = wchoice(r, [(1, 0), (4, 1), (5, 2), (2, 3), (1, 4)])
            n_lhs = min(n_lhs, max_lhs)
            n_create = 0
            if allow_create and not pattern_only:
                n_create = wchoice(r, [(8, 0), (2, 1), (1, 2)])
                if n_lhs == 0 and n_create == 0:
                    n_create = 1
            if pattern_only and n_lhs == 0:
                n_lhs = 1
        for _ in range(n_lhs):
            a = r.choice(self.agents)
            deleted = allow_delete and not pattern_only and r.random() < 0.12
            slots.append({"type": a.name, "lhs": True, "rhs": not deleted, "sites": {}})
        for _ in range(n_create):
            a = r.choice(self.agents)
            slots.append({"type": a.name, "lhs": False, "rhs": True, "sites": {}})
        # mention sites
        for sl in slots:
            a = self.agent(sl["type"])
            for s in a.sites:
                p = 0.85 if for_mixture else (0.6 if sl["lhs"] else 0.7)
                if r.random() < p:
                    sl["sites"][s.name] = {"it": None, "im": None, "lt": None, "lr": None, "ct": None, "cd": 0}
        # LHS links
        lhs_ports = [(i, sn) for i, sl in enumerate(slots) if sl["lhs"] for sn in sl["sites"]
                     if self.agent(sl["type"]).site(sn).kind == "port"]
        r.shuffle(lhs_ports)
        for k, (i, sn) in enumerate(lhs_ports):
            st = slots[i]["sites"][sn]
            if st["lt"] is not None:
                continue
            me = (slots[i]["type"], sn)
            if r.random() < 0.35:
                cands = [(j, tn) for (j, tn) in lhs_ports[k + 1:]
                         if slots[j]["sites"][tn]["lt"] is None and (j, tn) != (i, sn)
                         and self.can_bind(me, (slots[j]["type"], tn))
                         and (j != i or r.random() < 0.3)]
                if cands:
                    j, tn = r.choice(cands)
                    b = self.new_bond()
                    st["lt"] = ("b", b)
                    slots[j]["sites"][tn]["lt"] = ("b", b)
                    self.feat["rule:lhs_bond"] += 1
                    continue
            ch = [(45, "."), (8, "#"), (12, None)]
            if self.partners(*me) and not simple:
                ch += [(8, "t"), (12, "_")]
            elif simple:
                ch = [(45, "."), (12, None)]
            c = wchoice(r, ch)
            if c == "t":
                (pa, ps) = r.choice(self.partners(*me))
                c = ("t", ps, pa)
                self.feat["rule:bond_type"] += 1
            if c is None and not self.agent(slots[i]["type"]).site(sn).states:
                c = "."
            st["lt"] = c
            if c in ("_", "#"):
                self.feat["rule:link_wildcard" + c] += 1
        # internal tests and counters on LHS
        for sl in slots:
            if not sl["lhs"]:
                continue
            a = self.agent(sl["type"])
            for sn, st in sl["sites"].items():
                s = a.site(sn)
                if s.kind == "port" and s.states:
                    c = wchoice(r, [(6, "s"), (1, "#" if not self.v3 else None), (3, None)])
                    st["it"] = r.choice(s.states) if c == "s" else c
                elif s.kind == "counter":
                    hi = s.cmax if s.cmax is not None else s.cmin + 4
                    c = wchoice(r, [(3, None), (3, "="), (2, ">="), (1 if pattern_only else 0, "<="), (1, "v")])
                    if c == "v":
                        if self.v3 or not allow_cvar or any(x["ct"] and x["ct"][0] == "v" for y in slots for x in y["sites"].values()):
                            c = "="
                        else:
                            st["ct"] = ("v", "cv")
                            self.feat["rule:counter_var"] += 1
                            continue
                    if c:
                        st["ct"] = (c, r.randint(s.cmin, hi))
                        self.feat["rule:counter_test" + c] += 1
        if pattern_only:
            return slots
        # RHS: modifications on kept agents
        for sl in slots:
            if not (sl["lhs"] and sl["rhs"]):
                continue
            a = self.agent(sl["type"])
            for sn, st in sl["sites"].items():
                s = a.site(sn)
                if s.kind == "port" and s.states and st["it"] is not None and r.random() < 0.35:
                    st["im"] = r.choice(s.states)
                    self.feat["rule:modify_state"] += 1
                if s.kind == "counter" and r.random() < 0.5:
                    d = wchoice(r, [(4, 1), (3, -1), (1, 2), (1, -2), (1, 0)])
                    ct = st["ct"]
                    ok = (ct is None and not simple) or (ct is not None and (ct[0] == "v"
                          or (ct[0] == "=" and s.cmin <= ct[1] + d <= s.cmax)
                          or (ct[0] == ">=" and d >= 0 and ct[1] + d <= s.cmax)
                          or (ct[0] == ">=" and d < 0 and ct[1] + d >= s.cmin)))
                    if ok:
                        st["cd"] = d
                        self.feat["rule:counter_delta"] += 1
        # break / keep LHS bonds
        bonds = {}
        for i, sl in enumerate(slots):
            for sn, st in sl["sites"].items():
                if isinstance(st["lt"], tuple) and st["lt"][0] == "b":
                    bonds.setdefault(st["lt"][1], []).append((i, sn))
        for b, ends in bonds.items():
            kept = [(i, sn) for (i, sn) in ends if slots[i]["rhs"]]
            if len(kept) == 2:
                if r.random() < 0.35:
                    for (i, sn) in kept:
                        slots[i]["sites"][sn]["lr"] = "."
                    self.feat["rule:unbind"] += 1
            elif len(kept) == 1:
                i, sn = kept[0]
                slots[i]["sites"][sn]["lr"] = "."
                self.feat["rule:delete_bound_partner"] += 1
        # side effects: wildcard bound sites freed
        for sl in slots:
            if not (sl["lhs"] and sl["rhs"]):
                continue
            for sn, st in sl["sites"].items():
                if st["lt"] == "_" or (isinstance(st["lt"], tuple) and st["lt"][0] == "t"):
                    if r.random() < 0.25 and not simple:
                        st["lr"] = "."
                        self.feat["rule:side_effect_unbind"] += 1
        # created agents: states
        for sl in slots:
            if sl["lhs"]:
                continue
            self.feat["rule:create"] += 1
            a = self.agent(sl["type"])
            for sn, st in sl["sites"].items():
                s = a.site(sn)
                if s.kind == "port":
                    st["lr"] = "."
                    if s.states:
                        st["im"] = r.choice(s.states)
                else:
                    hi = s.cmax if s.cmax is not None else s.cmin + 3
                    st["ct"] = ("=", r.randint(s.cmin, hi))
        for sl in slots:
            if sl["lhs"] and not sl["rhs"]:
                self.feat["rule:delete"] += 1
        # new bonds between free sites on the RHS
        free = []
        for i, sl in enumerate(slots):
            if not sl["rhs"]:
                continue
            for sn, st in sl["sites"].items():
                if self.agent(sl["type"]).site(sn).kind != "port":
                    continue
                if (sl["lhs"] and st["lt"] == "." and st["lr"] is None) or (not sl["lhs"] and st["lr"] == "."):
                    free.append((i, sn))
                elif sl["lhs"] and st["lr"] == "." and r.random() < 0.15:
                    free.append((i, sn))  # rebinding: break then bind elsewhere
        r.shuffle(free)
        used = set()
        for k, (i, sn) in enumerate(free):
            if (i, sn) in used:
                continue
            if r.random() < 0.55:
                me = (slots[i]["type"], sn)
                cands = [(j, tn) for (j, tn) in free[k + 1:] if (j, tn) not in used
                         and self.can_bind(me, (slots[j]["type"], tn)) and (j != i or r.random() < 0.2)]
                if cands:
                    j, tn = r.choice(cands)
                    b = self.new_bond() + 100
                    slots[i]["sites"][sn]["lr"] = ("b", b)
                    slots[j]["sites"][tn]["lr"] = ("b", b)
                    used.add((i, sn))
                    used.add((j, tn))
                    self.feat["rule:bind"] += 1
        return slots

    def has_wildcards(self, slots):
        for sl in slots:
            for st in sl["sites"].values():
                if st["lt"] in ("_", "#") or isinstance(st["lt"], tuple) and st["lt"][0] == "t":
                    return True
                if st["it"] == "#":
                    return True
                if st["ct"] is not None or st["cd"]:
                    return True
        return False

    def lhs_ccs(self, slots):
        idx = [i for i, s in enumerate(slots) if s["lhs"]]
        parent = {i: i for i in idx}

        def find(x):
            while parent[x] != x:
                x = parent[x]
            return x
        bonds = {}
        for i in idx:
            for st in slots[i]["sites"].values():
                if isinstance(st["lt"], tuple) and st["lt"][0] == "b":
                    bonds.setdefault(st["lt"][1], []).append(i)
        for ends in bonds.values():
            if len(ends) == 2:
                parent[find(ends[0])] = find(ends[1])
        return len({find(i) for i in idx})

    # rendering of one site, v4
    def r4_link(self, l):
        if l is None:
            return None
        if l in (".", "_", "#"):
            return l
        if l[0] == "b":
            return str(l[1])
        return "%s.%s" % (l[1], l[2])

    def r4_counter(self, ct):
        if ct is None:
            return None
        if ct[0] == "v":
            return "=" + ct[1]
        return "%s%d" % (ct[0], ct[1])

    def render4_site(self, a, sn, st, side):
        """side: 'edit', 'lhs', 'rhs', 'create', 'pattern'"""
        s = a.site(sn)
        if s.kind == "counter":
            if side == "edit":
                t, d = self.r4_counter(st["ct"]), st["cd"]
                if d:
                    dd = "+=%d" % d if d > 0 else "-=%d" % -d
                    return "%s{%s}" % (sn, (t + " / " + dd) if t else dd)
                return "%s{%s}" % (sn, t) if t else None
            if side in ("lhs", "pattern"):
                t = self.r4_counter(st["ct"])
                return "%s{%s}" % (sn, t) if t else None
            if side == "create":
                return "%s{%s}" % (sn, self.r4_counter(st["ct"]))
            # rhs
            d = st["cd"]
            if d:
                return "%s{%s}" % (sn, "+=%d" % d if d > 0 else "-=%d" % -d)
            return "%s{+=0}" % sn if st["ct"] else None
        out = sn
        if side == "create":
            if st["im"] is not None:
                out += "{%s}" % st["im"]
            out += "[%s]" % self.r4_link(st["lr"] if st["lr"] is not None else ".")
            return out
        it = st["it"]
        il = self.r4_link(st["lt"])
        if side == "edit":
            if it is not None:
                out += "{%s%s}" % (it, ("/" + st["im"]) if st["im"] is not None else "")
            if il is not None:
                out += "[%s%s]" % (il, ("/" + self.r4_link(st["lr"])) if st["lr"] is not None else "")
            return out
        if side in ("lhs", "pattern"):
            if it is not None:
                out += "{%s}" % it
            if il is not None:
                out += "[%s]" % il
            return out
        # rhs of kept agent
        if it is not None:
            out += "{%s}" % (st["im"] if st["im"] is not None else it)
        if il is not None:
            out += "[%s]" % (self.r4_link(st["lr"]) if st["lr"] is not None else il)
        return out

    def render3_site(self, a, sn, st, side):
        s = a.site(sn)
        if s.kind == "counter":
            ct = st["ct"]
            if side in ("lhs", "pattern"):
                if ct is None:
                    return None
                op = {"=": "", ">=": ">", "<=": "<"}[ct[0]]
                return "%s:%s%d" % (sn, op, ct[1])
            if side == "create":
                return "%s:%d" % (sn, ct[1])
            d = st["cd"]
            if d:
                return "%s+=%d" % (sn, d) if d > 0 else "%s+=-%d" % (sn, -d)
            return None if ct is None else "%s+=0" % sn

        def link3(l):
            if l is None or l == "#":
                return "?" if l == "#" else ""
            if l == ".":
                return ""
            if l == "_":
                return "!_"
            if l[0] == "b":
                return "!%d" % l[1]
            return "!%s.%s" % (l[1], l[2])
        out = sn
        if side == "create":
            if st["im"] is not None:
                out += "~" + st["im"]
            return out + link3(st["lr"] if st["lr"] is not None else ".")
        it = st["it"]
        if side in ("lhs", "pattern"):
            if it is not None:
                out += "~" + it
            if st["lt"] is None:
                return out + "?"
            return out + link3(st["lt"])
        if it is not None:
            out += "~" + (st["im"] if st["im"] is not None else it)
        if st["lt"] is None:
            return out + "?"
        return out + link3(st["lr"] if st["lr"] is not None else st["lt"])

    def render_agent(self, sl, side):
        a = self.agent(sl["type"])
        parts = []
        for sn, st in sl["sites"].items():
            t = (self.render3_site if self.v3 else self.render4_site)(a, sn, st, side)
            if t:
                parts.append(t)
        return "%s(%s)" % (a.name, ", ".join(parts) if not self.v3 else ",".join(parts))

    def render_rule_content(self, slots, mode, toks=None):
        """mode: 'edit' | 'arrow' (v3 always arrow).  Returns None if not
        expressible (v3 ordering)."""
        toks = toks or ([], [])
        if self.v3:
            kept = [s for s in slots if s["lhs"] and s["rhs"]]
            dele = [s for s in slots if s["lhs"] and not s["rhs"]]
            crea = [s for s in slots if not s["lhs"]]
            if dele and crea and dele[0]["type"] == crea[0]["type"]:
                return None
            lhs = ",".join(self.render_agent(s, "lhs") for s in kept + dele)
            rhs = ",".join(self.render_agent(s, "rhs" if s["lhs"] else "create") for s in kept + crea)
            lt = " | " + " + ".join("%s %s" % (e, t) for e, t in toks[0]) if toks[0] else ""
            rt = " | " + " + ".join("%s %s" % (e, t) for e, t in toks[1]) if toks[1] else ""
            return ("%s%s -> %s%s" % (lhs, lt, rhs, rt)).strip()
        if mode == "edit":
            parts = []
            for s in slots:
                if s["lhs"] and s["rhs"]:
                    parts.append(self.render_agent(s, "edit"))
                elif s["lhs"]:
                    parts.append(self.render_agent(s, "lhs") + "-")
                else:
                    parts.append(self.render_agent(s, "create") + "+")
            deltas = [("%s" % e, t) for e, t in toks[1]] + [("-(%s)" % e, t) for e, t in toks[0]]
            txt = ", ".join(parts)
            if deltas:
                txt += " | " + ", ".join("%s %s" % (e, t) for e, t in deltas)
            return txt.strip()
        lhs = ", ".join(self.render_agent(s, "lhs") if s["lhs"] else "." for s in slots)
        rhs = ", ".join((self.render_agent(s, "rhs" if s["lhs"] else "create") if s["rhs"] else ".")
                        for s in slots)
        lt = (" | " + ", ".join("%s %s" % (e, t) for e, t in toks[0])) if toks[0] else ""
        rt = (" | " + ", ".join("%s %s" % (e, t) for e, t in toks[1])) if toks[1] else ""
        if not slots:
            return ("%s-> %s" % (lt.strip() + " " if lt else "", rt.strip())).strip()
        return "%s%s -> %s%s" % (lhs, lt, rhs, rt)

    def gen_pattern(self, max_agents=2, connected=False, simple=False):
        """A pattern (for |...| and $DEL/$TRACK/$SPECIES_OF)."""
        slots = self.gen_rule_struct(max_lhs=max_agents, pattern_only=True, simple=simple)
        if connected:
            for _ in range(10):
                if self.lhs_ccs(slots) == 1:
                    break
                slots = self.gen_rule_struct(max_lhs=max_agents, pattern_only=True)
            else:
                slots = self.gen_rule_struct(max_lhs=1, pattern_only=True)
        # tests only: drop dangling bonds is unnecessary (bonds are paired)
        if self.v3:
            return ",".join(self.render_agent(s, "pattern") for s in slots)
        return ", ".join(self.render_agent(s, "pattern") for s in slots)

    def gen_mixture(self):
        slots = self.gen_rule_struct(for_mixture=True)
        # mixtures: every mentioned port gets a link state
        if self.v3:
            return ",".join(self.render_agent(s, "create") for s in slots)
        return ", ".join(self.render_agent(s, "create") for s in slots)

    # -- expressions ---------------------------------------------------------
    def num(self, kind="rate"):
        r = self.r
        if kind == "rate":
            c = wchoice(r, [(3, "small"), (5, "mid"), (1, "zero"), (1, "huge"), (1, "inf") if self.profile == "edge" else (0.2, "inf"),
                            (1, "int")])
        else:
            c = wchoice(r, [(3, "mid"), (3, "int"), (1, "zero"), (1, "small")])
        if c == "small":
            return "%g" % (10 ** r.uniform(-4, -1))
        if c == "mid":
            return "%.3g" % (10 ** r.uniform(-1, 1.3))
        if c == "zero":
            self.feat["expr:zero"] += 1
            return r.choice(["0", "0.0"])
        if c == "huge":
            self.feat["expr:huge"] += 1
            return r.choice(["1e6", "2.5e8", "1e12"])
        if c == "inf":
            self.feat["expr:inf"] += 1
            return "inf" if not self.v3 else "[inf]" if False else "inf"
        return str(r.randint(1, 20))

    def atom(self, ctx):
        r = self.r
        ch = [(6, "num")]
        vs = self.const_vars if ctx == "init" else self.vars
        if vs:
            ch.append((2, "var"))
        if ctx in ("rate", "cond", "print", "obs", "update"):
            ch += [(2, "pat"), (1, "T"), (1, "E")]
            if self.tokens:
                ch.append((1, "tok"))
            if ctx != "rate":
                ch += [(0.3, "E-"), (0.3, "Emax"), (0.3, "Tmax")]
        c = wchoice(r, ch)
        if c == "num":
            return self.num("rate" if ctx == "rate" else "other")
        if c == "var":
            self.feat["expr:var"] += 1
            return "'%s'" % r.choice(vs)
        if c == "pat":
            self.feat["expr:|pattern|"] += 1
            return "|%s|" % self.gen_pattern()
        if c == "tok":
            self.feat["expr:|token|"] += 1
            return "|%s|" % r.choice(self.tokens)
        self.feat["expr:[%s]" % c] += 1
        return "[%s]" % c

    def expr(self, ctx, depth=2):
        r = self.r
        if depth <= 0 or r.random() < 0.55:
            return self.atom(ctx)
        init = ctx == "init"
        c = wchoice(r, [(4, "bin"), (0 if init else 2, "un"), (1, "mm"), (0 if self.v3 or init else 1, "if"),
                        (0 if init else 0.5, "neg")])
        if c == "bin":
            op = wchoice(r, [(3, "+"), (0.5 if init else 3, "*"), (2, "/"), (1, "-"), (0 if init else 1, "^"),
                             (0.5, "mod")])
            self.feat["expr:op" + op] += 1
            if op == "mod":
                op = "[mod]" if self.v3 else "[mod]"
            return "(%s %s %s)" % (self.expr(ctx, depth - 1), op, self.expr(ctx, depth - 1))
        if c == "un":
            f = r.choice(["log", "exp", "sin", "cos", "sqrt", "int", "tan"])
            self.feat["expr:[%s]" % f] += 1
            return "[%s] (%s)" % (f, self.expr(ctx, depth - 1))
        if c == "mm":
            f = r.choice(["max", "min"])
            self.feat["expr:[%s]" % f] += 1
            return "[%s] (%s) (%s)" % (f, self.expr(ctx, depth - 1), self.expr(ctx, depth - 1))
        if c == "neg":
            self.feat["expr:neg"] += 1
            return "(-%s)" % self.atom(ctx)
        self.feat["expr:if"] += 1
        return "(%s [?] %s [:] (%s))" % (self.bexpr(ctx, depth - 1), self.expr(ctx, depth - 1), self.expr(ctx, depth - 1))

    def bexpr(self, ctx, depth=1):
        r = self.r
        c = wchoice(r, [(5, "cmp"), (1, "true"), (0.3, "false"), (1, "and"), (1, "or"), (0.5, "not")] if depth > 0
                    else [(5, "cmp"), (1, "true")])
        if c == "true":
            return "[true]"
        if c == "false":
            return "[false]"
        if c in ("and", "or"):
            self.feat["bool:" + c] += 1
            op = "&&" if c == "and" else "||"
            return "(%s %s %s)" % (self.bexpr(ctx, depth - 1), op, self.bexpr(ctx, depth - 1))
        if c == "not":
            self.feat["bool:not"] += 1
            return "[not] (%s)" % self.bexpr(ctx, depth - 1)
        op = r.choice([">", "<", "=", "<>"]) if not self.v3 else r.choice([">", "<", "="])
        lhs = r.choice(["[T]", "[E]", "|%s|" % self.gen_pattern()] + (["|%s|" % r.choice(self.tokens)] if self.tokens else []))
        if lhs == "[T]":
            rhs = r.choice(["0", "0.5", "1", "2.5", "5", "10"])
            op = r.choice([">", "<"])
        elif lhs == "[E]":
            rhs = str(r.choice([0, 1, 5, 10, 50, 100, 500]))
        else:
            rhs = str(r.choice([0, 1, 2, 5, 10, 50]))
        return "%s %s %s" % (lhs, op, rhs)

    # -- model ---------------------------------------------------------------
    def gen(self):
        r = self.r
        L = []
        self.gen_signature()
        sig = [self.render_sig(a) for a in self.agents]
        L += sig
        if self.profile == "tokens" or r.random() < 0.2:
            for i in range(r.randint(1, 3)):
                t = "t%d" % i if r.random() < 0.7 else ["T_x", "atp", "Ca"][i]
                self.tokens.append(t)
                L.append("%%token: %s" % t)
            self.feat["token"] += len(self.tokens)
        if r.random() < 0.08 and not self.v3:
            L.append("%%guard_param: g1 %s" % r.choice(["[true]", "[false]"]))
            self.guard = True
            self.feat["guard_param"] += 1
        else:
            self.guard = False
        # variables
        for i in range(wchoice(r, [(3, 0), (3, 1), (2, 2), (1, 4)])):
            ctx = "rate" if r.random() < 0.5 else "other"
            e = self.expr(ctx, 2)
            name = "v%d" % i if r.random() < 0.8 else "var %d" % i
            L.append("%%var: '%s' %s" % (name, e))
            self.vars.append(name)
            if not re.search(r"[|\[']", e):
                self.const_vars.append(name)
            self.feat["%var"] += 1
        # rules
        n_rules = wchoice(r, [(1, 1), (3, 2), (4, 3), (3, 5), (1, 8), (0.5, 14)])
        for i in range(n_rules):
            L += self.gen_rule_line(i)
        if self.profile == "polymer":
            a = self.agents[0].name
            if self.v3:
                L.append("'poly' %s(r),%s(l) -> %s(r!1),%s(l!1) @ %s {%s}" % (a, a, a, a, self.num(), self.num()))
                L.append("'depoly' %s(r!1),%s(l!1) -> %s(r),%s(l) @ %s" % (a, a, a, a, self.num()))
            else:
                L.append("'poly' %s(r[./1]), %s(l[./1]) @ %s {%s}" % (a, a, self.num(), self.num()))
                L.append("'depoly' %s(r[1/.]), %s(l[1/.]) @ %s" % (a, a, self.num()))
            self.feat["polymer"] += 1
        # observables
        for i in range(wchoice(r, [(1, 0), (3, 1), (3, 2), (1, 4)])):
            name = "o%d" % i
            if r.random() < 0.7:
                if r.random() < 0.3:
                    e = "|%s|" % self.gen_pattern(simple=True)
                    self.track_obs.append(name)
                else:
                    e = "|%s|" % self.gen_pattern()
            else:
                e = self.expr("obs", 2)
            L.append("%%obs: '%s' %s" % (name, e))
            self.obs.append(name)
            self.feat["%obs"] += 1
        if r.random() < 0.3:
            L.append("%%plot: %s" % (("'%s'" % r.choice(self.vars + self.obs)) if (self.vars or self.obs) and r.random() < 0.6
                                     else self.expr("obs", 1)))
            self.feat["%plot"] += 1
        # init
        n_init = wchoice(r, [(1, 0), (3, 1), (4, 2), (2, 3), (1, 5)])
        if self.profile == "edge" and r.random() < 0.3:
            n_init = 0
        if n_init == 0:
            self.feat["init:empty"] += 1
        for i in range(n_init):
            cnt = wchoice(r, [(5, str(r.randint(1, 60))), (2, str(r.randint(100, 400))), (1, "0"),
                              (0.5, str(r.randint(1000, 3000))), (1, self.expr("init", 1)), (0.5, "%.2f" % r.uniform(0.5, 30))])
            if self.profile == "polymer" and i == 0:
                cnt = str(r.randint(50, 500))
            g = "#[g1] " if self.guard and r.random() < 0.3 else ""
            L.append("%%init: %s%s %s" % (g, cnt, self.gen_mixture()))
            self.feat["%init:mixture"] += 1
        for t in self.tokens:
            if r.random() < 0.8:
                if r.random() < 0.3 and self.v3:
                    L.append("%%init: %s <- %s" % (t, self.num("other")))
                else:
                    L.append("%%init: %s %s" % (self.num("other"), t))
                self.feat["%init:token"] += 1
        # perturbations
        for i in range(wchoice(r, [(3, 0), (3, 1), (2, 2), (1, 4)])):
            L.append(self.gen_pert(i))
        # %def
        if r.random() < 0.2:
            d = r.choice(['"maxConsecutiveClash" "%d"' % r.choice([0, 1, 3, 100]),
                          '"dumpIfDeadlocked" "true"', '"plotPeriod" "%d" "events"' % r.choice([1, 7, 50]),
                          '"T0" "%s"' % r.choice(["0.5", "2"]), '"progressBarSize" "10"',
                          '"outputFileName" "out.csv"'])
            L.append("%%def: %s" % d)
            self.feat["%def:" + d.split('"')[1]] += 1
        if r.random() < 0.15:
            r.shuffle(L)  # declarations in random order (%var/%obs keep theirs)
            ordered = [x for x in L if x.startswith(("%var:", "%obs:"))]
            ordered.sort(key=lambda x: (0 if x.startswith("%var:") else 1, int(re.match(r"%(?:var|obs): '[a-z ]*(\d+)'", x).group(1))))
            it = iter(ordered)
            L = [next(it) if x.startswith(("%var:", "%obs:")) else x for x in L]
            self.feat["shuffled"] += 1
        if r.random() < 0.95 or any(x.startswith("%mod: alarm") for x in L):
            # bound the null events (they do not count towards -l)
            n = r.choice([200, 2000, 5000])
            L.append("%%mod: [E-] > %d do %s" % (n, "$STOP" if self.v3 else "$STOP;"))
            # bound the events of time-limited runs
            L.append("%%mod: [E] > %d do %s" % (r.choice([5000, 20000]), "$STOP" if self.v3 else "$STOP;"))
            if any(x.startswith("%mod: alarm") for x in L):
                # deadlocked models with alarms loop forever in simulated time
                L.append("%%mod: alarm 150 do %s" % ("$STOP" if self.v3 else "$STOP;"))
            self.feat["null_event_guard"] += 1
        if STORIES:
            L += self.gen_story_lines()
        self.feat["syntax%d" % self.syntax] += 1
        return L

    def gen_story_lines(self):
        """Story mode (KAFUZZ_STORIES=1, Phase 7): track something from the
        start and ask KaSim for stories, so that KaStor runs on the trace."""
        r = random.Random("stories-%s" % self.r.random())
        L = []
        for _ in range(wchoice(r, [(3, 1), (2, 2), (1, 3)])):
            if self.track_obs and r.random() < 0.6:
                eff = "$TRACK '%s' [true]" % r.choice(self.track_obs)
            else:
                eff = "$TRACK %s [true]" % self.gen_pattern(simple=True)
            cond = r.choice(["[true]", "[T] > %s" % r.choice(["0", "0.5", "2"]),
                             "[E] > %d" % r.choice([0, 10, 50])])
            L.append("%%mod: %s do %s%s" % (cond, eff, "" if self.v3 else ";"))
            self.feat["story:track"] += 1
        modes = [m for m in ["none", "weak", "strong"] if r.random() < 0.6] or [r.choice(["none", "weak", "strong"])]
        r.shuffle(modes)
        L.append('%%def: "displayCompression" %s' % " ".join('"%s"' % m for m in modes))
        for m in modes:
            self.feat["story:" + m] += 1
        if r.random() < 0.4:
            fmt = r.choice(["dot", "html", "json", "true", "no"])
            L.append('%%def: "dotCflows" "%s"' % fmt)
            self.feat["story:format:" + fmt] += 1
        if r.random() < 0.15:
            L.append('%def: "cflowFileName" "story"')
            self.feat["story:cflowFileName"] += 1
        return L

    def gen_rate(self, slots, unary_ok=True):
        r = self.r
        k = self.num() if r.random() < 0.75 else self.expr("rate", 2)
        un = ""
        if unary_ok and self.lhs_ccs(slots) == 2 and r.random() < 0.35:
            ku = self.num()
            if r.random() < 0.4:
                ku += ":%d" % r.randint(1, 4)
                self.feat["rule:unary_radius"] += 1
            un = " {%s}" % ku
            self.feat["rule:unary_rate"] += 1
        return k + un

    def gen_rule_line(self, i):
        r = self.r
        for _attempt in range(5):
            slots = self.gen_rule_struct(allow_cvar=True)
            if self.tokens and (r.random() < 0.3 or self.profile == "tokens"):
                toks = ([(self.num("other"), r.choice(self.tokens))] if r.random() < 0.4 else [],
                        [(self.num("other"), r.choice(self.tokens))] if r.random() < 0.8 else [])
                if toks[0] or toks[1]:
                    self.feat["rule:tokens"] += 1
                if r.random() < 0.1 and toks[1]:
                    slots = []
                    self.feat["rule:token_only"] += 1
            else:
                toks = ([], [])
            mode = "edit" if (not self.v3 and r.random() < 0.45) else "arrow"
            if not slots and mode == "edit" and not toks[1]:
                mode = "arrow"
            txt = self.render_rule_content(slots, mode, toks)
            if txt is None:
                continue
            bidir = mode == "arrow" and r.random() < 0.15 and not self.has_wildcards(slots)
            if bidir:
                txt = re.sub(r"(^| )->( |$)", r"\1<->\2", txt, count=1)
                self.feat["rule:bidirectional"] += 1
            self.feat["rule:" + mode] += 1
            rate = self.gen_rate(slots)
            if bidir:
                rate += ", " + self.gen_rate(slots, False)
            label = "'r%d' " % i if r.random() < 0.85 else ""
            if label:
                self.labels.append("r%d" % i)
            g = "#[%sg1] " % ("[not] " if r.random() < 0.5 else "") if self.guard and r.random() < 0.4 else ""
            return ["%s%s%s @ %s" % (label, g, txt, rate)]
        return []

    def print_expr(self):
        r = self.r
        parts = []
        for _ in range(r.randint(1, 3)):
            if r.random() < 0.5:
                parts.append('"%s"' % r.choice(["x=", "ev ", "t", "", "a b"]))
            else:
                parts.append(r.choice(["[T]", "[E]"] + ["'%s'" % v for v in self.vars + self.obs]))
        return ".".join(parts)

    def file_expr(self, ext):
        r = self.r
        base = r.choice(["snap", "f", "out_1", "dir/x"]) if not self.v3 else r.choice(["snap", "f"])
        if r.random() < 0.3:
            return '"%s_".[E]."%s"' % (base, ext)
        return '"%s%s"' % (base, ext)

    def gen_effect(self, i):
        r = self.r
        ch = [(3, "add"), (2, "del"), (2, "apply"), (2, "snapshot"), (2, "print"), (1, "stop"),
              (1, "din"), (0.5, "track"), (1, "plotentry"), (1, "species")]
        if self.vars:
            ch.append((2, "update"))
        if self.tokens:
            ch.append((2, "tokset"))
        c = wchoice(r, ch)
        self.feat["effect:" + c] += 1
        if c == "add":
            return "$ADD %s %s" % (self.expr("init", 1), self.gen_mixture())
        if c == "del":
            n = self.expr("init", 1) if r.random() < 0.8 else ("inf" if not self.v3 else "1000")
            return "$DEL %s %s" % (n, self.gen_pattern(simple=True))
        if c == "apply":
            slots = self.gen_rule_struct(simple=r.random() < 0.9)
            mode = "edit" if (not self.v3 and r.random() < 0.5) else "arrow"
            txt = self.render_rule_content(slots, mode)
            if txt is None:
                return "$PLOTENTRY"
            n = self.num("other") if not self.v3 else "(%s)" % self.num("other")
            return "$APPLY %s %s" % (n, txt)
        if c == "snapshot":
            if r.random() < 0.15:
                return "$SNAPSHOT"
            if not self.v3 and r.random() < 0.2:
                self.feat["effect:snapshot_raw"] += 1
                return "$SNAPSHOT %s [true]" % self.file_expr(r.choice([".ka", ".json"]))
            return "$SNAPSHOT %s" % self.file_expr(r.choice([".ka", ".ka", ".dot", ".json", ""]))
        if c == "print":
            if self.v3:
                if r.random() < 0.5:
                    return "$PRINT <%s>" % self.print_expr()
                return "$PRINT %s <%s>" % (self.file_expr(".txt"), self.print_expr())
            if r.random() < 0.5:
                return "$PRINTF %s" % self.print_expr()
            return "$PRINT %s > %s" % (self.print_expr(), self.file_expr(".txt"))
        if c == "stop":
            return "$STOP" if r.random() < 0.5 else "$STOP %s" % self.file_expr(".ka")
        if c == "din":
            f = self.file_expr(r.choice([".json", ".html", ".dot"]))
            if self.v3:
                return "$FLUX %s [%s]" % (f, r.choice(["true", "false"]))
            kind = r.choice(["", '"absolute" ', '"probability" ', '"relative" '])
            return "$DIN %s %s[%s]" % (f, kind, "true" if kind or r.random() < 0.7 else "false")
        if c == "track":
            if self.track_obs and r.random() < 0.5:
                return "$TRACK '%s' [%s]" % (r.choice(self.track_obs), r.choice(["true", "false"]))
            return "$TRACK %s [true]" % self.gen_pattern(simple=True)
        if c == "plotentry":
            return "$PLOTENTRY"
        if c == "species":
            if self.v3:
                return '$SPECIES_OF "sp.txt" %s [true]' % self.gen_pattern(connected=True)
            return "$SPECIES_OF %s [%s] > %s" % (self.gen_pattern(connected=True), r.choice(["true", "false"]),
                                                  self.file_expr(".txt"))
        if c == "update":
            return "$UPDATE '%s' %s" % (r.choice(self.vars), self.expr("update", 1))
        return "%s <- %s" % (r.choice(self.tokens), self.expr("update", 1))

    def gen_pert(self, i):
        r = self.r
        alarm = ""
        if r.random() < 0.35:
            alarm = "alarm %s " % r.choice(["0.1", "0.5", "1", "1.5", "3", "7"])
            self.feat["pert:alarm"] += 1
        pre = ""
        if not alarm or r.random() < 0.5:
            pre = self.bexpr("cond", 1) + " "
        effs = [self.gen_effect(i) for _ in range(wchoice(r, [(5, 1), (2, 2), (1, 3)]))]
        post = ""
        if r.random() < 0.3:
            post = " repeat %s" % r.choice(["[true]", "[false]", self.bexpr("cond", 1)])
            self.feat["pert:repeat"] += 1
        self.feat["%mod"] += 1
        if self.v3:
            return "%%mod: %s%sdo %s%s" % (alarm, pre, "; ".join(effs), post)
        if r.random() < 0.3 or any(" <- " in e for e in effs):
            body = "(%s)" % "; ".join(effs)
        else:
            body = " ".join(e + ";" for e in effs)
        return "%%mod: %s%sdo %s%s" % (alarm, pre, body, post)


def generate(seed, syntax=None):
    g = Gen(seed, syntax)
    lines = g.gen()
    return "\n".join(lines) + "\n", g.syntax, g.feat


# ---------------------------------------------------------------------------
# Corpus mutation
# ---------------------------------------------------------------------------

def corpus_files():
    out = []
    for base in ("tests/integration/simulation", "tests/integration/compiler",
                 "tests/integration/boolean_parameters", "examples"):
        for dp, dn, fn in os.walk(os.path.join(ROOT, base)):
            dn[:] = sorted(d for d in dn if d not in ("output", ".claude"))
            for f in sorted(fn):
                if f.endswith(".ka"):
                    out.append(os.path.relpath(os.path.join(dp, f), ROOT))
    return sorted(out)


NUM_RE = re.compile(r"(?<![A-Za-z0-9_.'~])(\d+\.?\d*(?:[eE][+-]?\d+)?)(?![A-Za-z0-9_'])")


def mutate_corpus(seed, files):
    """A mutant of a corpus model: rates and initial quantities perturbed,
    perturbations added.  The syntax is decided later (4, else 3)."""
    r = random.Random(seed)
    path = r.choice(files)
    with open(os.path.join(ROOT, path), "rb") as f:
        text = f.read().decode("latin-1")
    feat = Counter({"mutant": 1})
    lines = text.split("\n")
    agents = re.findall(r"%agent:\s*([A-Za-z][A-Za-z0-9_~+-]*)\s*\(", text)
    out = []
    for ln in lines:
        s = ln.lstrip()
        if "@" in ln and not s.startswith(("%", "#", "//")) and r.random() < 0.5:
            head, _, tail = ln.rpartition("@")

            def f(m):
                c = r.random()
                if c < 0.15:
                    return "0"
                if c < 0.25:
                    return "1e6"
                return "%.4g" % (float(m.group(1)) * 10 ** r.uniform(-1.5, 1.5))
            ln = head + "@" + NUM_RE.sub(f, tail, count=1)
            feat["mutant:rate"] += 1
        elif s.startswith("%init:") and r.random() < 0.5:
            def g(m):
                v = float(m.group(1))
                return str(max(0, int(v * r.choice([0, 0.1, 0.5, 2, 3]))))
            ln = NUM_RE.sub(g, ln, count=1)
            feat["mutant:init"] += 1
        out.append(ln)
    extra = []
    for _ in range(wchoice(r, [(2, 0), (3, 1), (2, 2), (1, 3)])):
        cond = r.choice(["[E] > %d" % r.choice([1, 10, 100, 1000]), "[T] > %s" % r.choice(["0.1", "1", "10"]),
                         "[true]", "alarm %s" % r.choice(["0.3", "1", "5"])])
        effs = ["$SNAPSHOT \"mut_snap.ka\"", "$PLOTENTRY", "$STOP \"mut_stop.ka\"", "$DIN \"mut_flux.json\" [true]"]
        if agents:
            a = r.choice(agents)
            effs += ["$ADD %d %s()" % (r.choice([1, 10, 100]), a), "$DEL %d %s()" % (r.choice([1, 10, 1000]), a)]
        e = r.choice(effs)
        feat["mutant:" + e.split()[0]] += 1
        if cond.startswith("alarm"):
            extra.append("%%mod: %s do (%s)" % (cond, e))
        else:
            extra.append("%%mod: %s do (%s)" % (cond, e))
    if any(" alarm " in x for x in extra):
        extra.append("%mod: alarm 150 do ($STOP)")
    if extra:
        out += [""] + extra
    return "\n".join(out) + "\n", path, feat


# ---------------------------------------------------------------------------
# Running and comparing
# ---------------------------------------------------------------------------

OUTCOMES = ["success", "clash", "corrected", "blocked", "correction", "stop", "none"]
MASKS = [(re.compile(rb"(uuid[^0-9-]*)-?[0-9]+"), rb"\1UUID"),
         (re.compile(rb"took [0-9.e+-]*s"), rb"took Ts"),
         (re.compile(rb"time: *[0-9.e+-]*"), rb"time: T")]
TMP_TRACE = re.compile(rb'"[^"]*/trace[0-9a-f]{6}\.json"')
SKIP_FILES = {"profiling.txt", "profiling.html", "compression_status.txt"}


def mask(b):
    for rx, rep in MASKS:
        b = rx.sub(rep, b)
    return b


KASTOR_PROGRESS = re.compile(rb"^(?:[#_ ]*|\t+- .*)\n", re.M)


STORY_FILE = re.compile(r"(cflow|story)_.*\.(dot|html|json)$")


def mask_kastor(b):
    """KaStor's output on stdout without --time-independent: the grouping
    of the observables per round depends on CPU time (utilities_expert.ml),
    in OCaml as in Rust, so the progress bars and the "\t- ..." progress
    lines are dropped (as examples_compare.sh does), and so is everything
    KaStor prints (from its "+ Loading trace"): which observable hits a
    round removes as already visited, hence the rounds and the strong
    stories, vary between two runs of the OCaml binary itself (case
    975006446 of the Phase 7 fuzz run: cflow_Strongly_0.json differs
    between two OCaml runs; identical with --time-independent)."""
    b = mask(b)
    i = b.find(b"\n+ Loading trace\n")
    if i >= 0:
        b = b[: i + 1] + b"<KaStor output>\n"
    return KASTOR_PROGRESS.sub(b"", b)


class Env:
    def __init__(self, out):
        self.out = os.path.abspath(out)
        ob = os.environ.get("OCAMLBIN", os.path.join(ROOT, "_build/install/default/bin"))
        rb = os.environ.get("RUSTBIN", os.path.join(ROOT, "rust/target/release"))
        self.ocamlbin = os.path.join(self.out, ".bin-ocaml")
        self.rustbin = os.path.join(self.out, ".bin-rust")
        os.makedirs(self.out, exist_ok=True)
        # patched oracle (KNOWN_DIFFS_PATCHED_BIN holding a KaSim; not in
        # strict mode KNOWN_DIFFS=0): the OCaml KaSim and KaStor come from
        # there (docs/rust-rewrite/KNOWN_DIFFS.md, "Patched KaSim oracle")
        pb = os.environ.get("KNOWN_DIFFS_PATCHED_BIN") or ""
        if os.environ.get("KNOWN_DIFFS") == "0" or not os.access(os.path.join(pb, "KaSim"), os.X_OK):
            pb = ""
        patched = {t: os.path.join(pb, t) for t in ("KaSim", "KaStor") if pb and os.path.isfile(os.path.join(pb, t))}
        marker = os.path.join(self.ocamlbin, ".patched")
        stale = os.path.isdir(self.ocamlbin) and (open(marker).read() if os.path.isfile(marker) else "") != os.path.abspath(pb) * bool(pb)
        if pb:
            sys.stderr.write("kafuzz: OCaml %s from %s\n" % (" ".join(sorted(patched)), pb))
        # private copies: other builds may replace the binaries during a run
        if not os.path.isdir(self.ocamlbin) or stale or os.environ.get("KAFUZZ_RECOPY"):
            shutil.rmtree(self.ocamlbin, ignore_errors=True)
            shutil.rmtree(self.rustbin, ignore_errors=True)
            os.makedirs(self.ocamlbin)
            os.makedirs(self.rustbin)
            for f in sorted(os.listdir(ob)):
                p = os.path.join(ob, f)
                if os.path.isfile(p):
                    shutil.copy(os.path.realpath(patched.get(f, p)), os.path.join(self.ocamlbin, f))
                    os.symlink(os.path.join(self.ocamlbin, f), os.path.join(self.rustbin, f))
            with open(marker, "w") as fh:
                fh.write(os.path.abspath(pb) if pb else "")
            os.unlink(os.path.join(self.rustbin, "KaSim"))
            shutil.copy(os.path.join(rb, "KaSim"), os.path.join(self.rustbin, "KaSim"))
            # Phase 7: the Rust KaStor too, when there is one (KAFUZZ_OCAML_KASTOR=1: keep OCaml's)
            if os.path.isfile(os.path.join(rb, "KaStor")) and not os.environ.get("KAFUZZ_OCAML_KASTOR"):
                os.unlink(os.path.join(self.rustbin, "KaStor"))
                shutil.copy(os.path.join(rb, "KaStor"), os.path.join(self.rustbin, "KaStor"))
            shutil.copy(os.path.join(rb, "trace-diff"), os.path.join(self.out, ".trace-diff"))
        self.trace_diff = os.path.join(self.out, ".trace-diff")
        self.timeout = float(os.environ.get("KAFUZZ_TIMEOUT", "30"))
        # per-case work dirs (KAFUZZ_WORK: e.g. node-local storage of a batch job)
        self.work = os.path.abspath(os.environ.get("KAFUZZ_WORK") or os.path.join(self.out, "work"))


def gen_options(r, syntax, model_text):
    """One KaSim command line (without the model and -d)."""
    feat = Counter()
    opts = ["-mode", "batch", "-seed", str(r.randint(0, 2 ** 30 - 1))]
    if r.random() < 0.65:
        lim = wchoice(r, [(0.3, 0), (0.5, 1), (2, 20), (4, 200), (3, 1000), (2, 3000)])
        opts += ["-u", "event", "-l", str(lim)]
        feat["opt:event_limit"] += 1
        if r.random() < 0.6:
            opts += ["-p", str(max(1, lim // r.choice([1, 3, 10, 50])))]
            feat["opt:-p"] += 1
    else:
        lim = r.choice(["0.05", "0.5", "2", "10"])
        opts += ["-u", "time", "-l", lim]
        feat["opt:time_limit"] += 1
        if r.random() < 0.6:
            opts += ["-p", "%g" % (float(lim) / r.choice([1, 5, 20, 100]))]
            feat["opt:-p"] += 1
    if r.random() < 0.2:
        opts += ["-o", r.choice(["data.csv", "data.tsv", "data.svg", "my plot.csv"])]
        feat["opt:-o"] += 1
    if r.random() < 0.2:
        opts += ["-trace", "trace.json"]
        feat["opt:-trace"] += 1
    if r.random() < 0.2:
        opts += ["-sharing", r.choice(["None", "Compatible", "Max"])]
        feat["opt:-sharing"] += 1
    if r.random() < 0.05:
        opts += ["-rescale", r.choice(["0.5", "1.7", "0"])]
        feat["opt:-rescale"] += 1
    vs = re.findall(r"^%var: '([^']*)'", model_text, re.M)
    if vs and r.random() < 0.1:
        opts += ["-var", r.choice(vs), r.choice(["0", "2.5", "100"])]
        feat["opt:-var"] += 1
    if r.random() < 0.04:
        opts += ["-initial", r.choice(["2.5", "10"])]
        feat["opt:-initial"] += 1
    if r.random() < 0.03:
        opts += ["--gluttony"]
        feat["opt:--gluttony"] += 1
    if r.random() < 0.03:
        opts += ["--compile"]
        feat["opt:--compile"] += 1
    if r.random() < 0.03:
        opts += ["-dump-cc", "cc.dot"]
        feat["opt:-dump-cc"] += 1
    if STORIES:
        # stories: keep the traces small (strong compression is expensive)
        # and make KaStor's output deterministic
        i = opts.index("-l")
        if opts[i - 1] == "event":
            opts[i + 1] = str(min(int(opts[i + 1]), r.choice([50, 200, 600])))
        else:
            opts[i + 1] = r.choice(["0.05", "0.5", "2"])
        if r.random() < 0.9:
            opts += ["--time-independent"]
            feat["opt:--time-independent"] += 1
    opts += ["-syntax", str(syntax)]
    return opts, feat


# Process groups of the KaSim runs in flight: killed on timeout, on SIGTERM /
# SIGINT / SIGHUP and at exit, so that no KaSim outlives the driver.  Each run
# is also wrapped in coreutils `timeout`, a hard bound that holds even if the
# driver itself is SIGKILLed.
LIVE = {}
LIVE_LOCK = threading.Lock()


def kill_live():
    with LIVE_LOCK:
        pgids = list(LIVE.values())
    for g in pgids:
        try:
            os.killpg(g, signal.SIGKILL)
        except OSError:
            pass


def _on_signal(signum, frame):
    kill_live()
    sys.stderr.write("kafuzz: signal %d, killed %d running KaSim\n" % (signum, len(LIVE)))
    os._exit(128 + signum)


def install_handlers():
    atexit.register(kill_live)
    for s in (signal.SIGTERM, signal.SIGINT, signal.SIGHUP):
        signal.signal(s, _on_signal)


def run_side(env, w, side, opts, timeout, every="1", mem_cap=None):
    """Runs one KaSim in w/side; returns (status, elapsed).  status is the
    exit code, or "timeout" / "hang" (the trace did not grow during the
    last HANG_SECS seconds: no loop iteration finished)."""
    cwd = os.path.join(w, side)
    shutil.rmtree(cwd, ignore_errors=True)
    os.makedirs(cwd)
    link = os.path.join(w, "bin")
    if os.path.lexists(link):
        os.unlink(link)
    os.symlink(env.ocamlbin if side == "ocaml" else env.rustbin, link)
    trace = os.path.join(w, side + ".jsonl")
    if os.path.exists(trace):
        os.unlink(trace)
    e = dict(os.environ)
    e["KAPPA_LOCKSTEP"] = trace
    e["KAPPA_LOCKSTEP_EVERY"] = every
    e.pop("KAPPA_CHECK_INVARIANTS", None)
    t0 = time.time()
    hard = "%d" % (int(timeout) + 15)
    # address-space cap: `$ADD inf` (UB-28) allocates without end; an 8 MB
    # stack as on a default system (batch nodes may have none: OCaml then
    # recurses for hours where it would raise Stack_overflow)
    cmd = ["prlimit", "--as=%d" % (mem_cap or MEM_CAP), "--stack=%d" % (8 << 20), "timeout", "-s", "KILL", hard,
           os.path.join(link, "KaSim"), "../model.ka"] + opts + ["-d", "out"]
    with open(os.path.join(w, side + ".stdout"), "wb") as so, open(os.path.join(w, side + ".stderr"), "wb") as se:
        p = subprocess.Popen(cmd, cwd=cwd, stdout=so, stderr=se, stdin=subprocess.DEVNULL, env=e,
                             start_new_session=True)
        with LIVE_LOCK:
            LIVE[p.pid] = p.pid
        try:
            st = p.wait(timeout=timeout)
            if st == 137 or st == -signal.SIGKILL:  # the hard bound hit (driver stalled)
                st = "timeout"
        except subprocess.TimeoutExpired:
            st = "timeout"
            try:
                stale = time.time() - os.path.getmtime(trace)
            except OSError:
                stale = time.time() - t0
            if stale >= min(HANG_SECS, timeout / 2):
                st = "hang"
                LAST_HANG[(w, side)] = diagnose(p.pid)
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except OSError:
                pass
            p.wait()
        finally:
            with LIVE_LOCK:
                LIVE.pop(p.pid, None)
    return st, time.time() - t0


HANG_SECS = 10
LAST_HANG = {}


def diagnose(tpid):
    """What a hung KaSim (the child of `timeout` tpid) is doing: 'fds' (its
    file descriptors are (nearly) all used: UB-29), 'memory' (it holds more
    than 1 GB: UB-28, or the enumeration of many multi-cc instances), or ''."""
    try:
        kids = open("/proc/%d/task/%d/children" % (tpid, tpid)).read().split()
        pid = int(kids[0])
        nfd = len(os.listdir("/proc/%d/fd" % pid))
        soft = 0
        for line in open("/proc/%d/limits" % pid):
            if line.startswith("Max open files"):
                soft = int(line.split()[3])
        if soft and nfd >= soft - 8:
            return "fds"
        for line in open("/proc/%d/status" % pid):
            if line.startswith("VmRSS:") and int(line.split()[1]) > 2 ** 20:
                return "memory"
    except (OSError, ValueError, IndexError):
        pass
    return ""
MEM_CAP = int(float(os.environ.get("KAFUZZ_MEM_GB", "16")) * 2 ** 30)


def ub27_candidate(opts, w):
    """-u time and an alarm in the model (UPSTREAM_BUGS.md UB-27)."""
    try:
        text = open(os.path.join(w, "model.ka"), "rb").read()
    except OSError:
        return False
    return "time" in opts and b"alarm" in text


def tree_files(d):
    out = set()
    for dp, dn, fn in os.walk(d):
        for f in fn:
            out.add(os.path.relpath(os.path.join(dp, f), d))
    return out


def compare_run(env, w, opts, timeout=None):
    """Runs both binaries; returns a dict (verdict, kinds, details, stats)."""
    timeout = timeout or env.timeout
    res = {"opts": opts}
    every = "1"
    st_o, el_o = run_side(env, w, "ocaml", opts, timeout, every)
    if st_o == "timeout":
        # big graphs: hash the graph and the activities every 97 iterations only
        every = "97"
        st_o, el_o = run_side(env, w, "ocaml", opts, timeout, every)
        res["every"] = 97
    res["status"] = st_o
    res["time_ocaml"] = round(el_o, 3)
    if st_o in ("timeout", "hang"):
        res["verdict"] = "skip"
        if st_o == "hang":
            # no loop iteration finished for HANG_SECS: an infinite loop
            # inside an iteration (UB-27 when an alarm lies past -u time -l).
            # Rust must not finish either: run it with a short timeout.
            st_r, _ = run_side(env, w, "rust", opts, HANG_SECS + 5, every)
            if st_r in ("timeout", "hang"):
                why = LAST_HANG.pop((w, "ocaml"), "")
                LAST_HANG.pop((w, "rust"), None)
                if why == "fds":
                    res["reason"] = "OCaml and Rust hang: no file descriptor left (UB-29)"
                elif why == "memory":
                    res["reason"] = "OCaml and Rust hang: allocating (UB-28 or many multi-cc instances)"
                elif ub27_candidate(opts, w):
                    res["reason"] = "OCaml and Rust hang: -u time and an alarm (UB-27)"
                else:
                    res["reason"] = "OCaml and Rust hang or stall (no loop iteration ended in 10 s)"
            elif st_r == -6 and b"memory allocation of" in open(os.path.join(w, "rust.stderr"), "rb").read()[-4000:]:
                # Rust aborted on an allocation over the memory cap while
                # OCaml is stuck in an iteration: a rule with many
                # connected components whose instances are enumerated
                # (adjust_rule_instances). OCaml folds over the whole
                # cartesian product of the roots (CPU, little memory),
                # Rust prunes it and gets to the next step quickly, where
                # the list of instances outgrows the cap (case980001579 of
                # the Phase 7 run: OCaml >20 min at 10 MB in that
                # iteration; Rust uncapped needs 84 GB, then dies on
                # Random.int's bound as OCaml would). Both exceed the
                # limits: not a divergence.
                LAST_HANG.pop((w, "ocaml"), None)
                LAST_HANG.pop((w, "rust"), None)
                res["reason"] = "OCaml hangs, Rust out of memory at the cap (many multi-cc instances)"
            else:
                # Rust ended: OCaml may only be slow (a big initial state, a
                # long iteration). Give it 4x the time; a run that still
                # does not end while Rust does is a divergence.
                LAST_HANG.pop((w, "ocaml"), None)
                long = max(4 * timeout, 120)
                st_o, el_o = run_side(env, w, "ocaml", opts, long, every)
                res["status"] = st_o
                res["time_ocaml"] = round(el_o, 3)
                res["slow_ocaml"] = True
                if st_o == "hang":
                    res["verdict"] = "DIFF"
                    res["kinds"] = ["status"]
                    res["details"] = ["status: ocaml=hang (%gs) rust=%s" % (long, st_r)]
                    return res
                if st_o == "timeout":
                    res["reason"] = "OCaml timeout (%gs, Rust ended)" % long
                    return res
                res["verdict"] = None  # OCaml ended: compare as usual
        else:
            res["reason"] = "OCaml timeout (%gs)" % timeout
        if res["verdict"] == "skip":
            return res
    if isinstance(st_o, int) and st_o < 0:
        res["signal"] = -st_o
    # "Out of memory" (exception), "Fatal error: out of memory" (runtime)
    if st_o != 0 and b"out of memory" in open(os.path.join(w, "ocaml.stderr"), "rb").read()[-4000:].lower():
        res["verdict"] = "skip"
        res["reason"] = "OCaml out of memory (%g GB cap)" % (MEM_CAP / 2 ** 30)
        return res
    # (no memory retry for Rust: since Phase 6c it needs less memory than
    # OCaml, e.g. case409077: 0.26 GB where OCaml takes 11.4 GB)
    st_r, el_r = run_side(env, w, "rust", opts, max(4 * timeout, 60, 2 * el_o), every)
    res["time_rust"] = round(el_r, 3)
    kinds = []
    details = []
    items = []  # (kind, artifact, ocaml, rust) for known_diffs
    if st_o != st_r:
        kinds.append("status")
        details.append("status: ocaml=%s rust=%s" % (st_o, st_r))
        items.append(("status", "exit", str(st_o).encode(), str(st_r).encode()))
    for s in ("stdout", "stderr"):
        a = open(os.path.join(w, "ocaml." + s), "rb").read()
        b = open(os.path.join(w, "rust." + s), "rb").read()
        if a != b and mask(a) != mask(b):
            if not (s == "stdout" and "--time-independent" not in opts and mask_kastor(a) == mask_kastor(b)):
                kinds.append(s)
                items.append((s, s, mask(a), mask(b)))
    fo = tree_files(os.path.join(w, "ocaml"))
    fr = tree_files(os.path.join(w, "rust"))
    # story files written by (the OCaml) KaStor: cflow_* / story_* (cflowFileName)
    n_st = sum(1 for f in fo if STORY_FILE.match(os.path.basename(f)))
    if n_st:
        res["story_files"] = n_st
    # without --time-independent the stories depend on CPU time, in OCaml
    # too (see mask_kastor): not compared
    time_dep = "--time-independent" not in opts
    for f in sorted(fo | fr):
        if os.path.basename(f) in SKIP_FILES:
            continue
        if time_dep and STORY_FILE.match(os.path.basename(f)):
            continue
        if f not in fo or f not in fr:
            kinds.append("missing:" + f)
            items.append((kinds[-1], "file " + f,
                          mask(open(os.path.join(w, "ocaml", f), "rb").read()) if f in fo else None,
                          mask(open(os.path.join(w, "rust", f), "rb").read()) if f in fr else None))
            continue
        a = open(os.path.join(w, "ocaml", f), "rb").read()
        b = open(os.path.join(w, "rust", f), "rb").read()
        if a != b and mask(a) != mask(b):
            kinds.append("file:" + f)
            items.append((kinds[-1], "file " + f, mask(a), mask(b)))
    to, tr = os.path.join(w, "ocaml.jsonl"), os.path.join(w, "rust.jsonl")
    if os.path.exists(to) or os.path.exists(tr):
        if not (os.path.exists(to) and os.path.exists(tr)):
            kinds.append("trace")
            details.append("trace file missing on one side")
            items.append(("trace", "trace", None, None))
        else:
            # KaStor (stories of $TRACK) inherits KAPPA_LOCKSTEP and logs its
            # command line, which holds a random temporary trace file name
            for t in (to, tr):
                data = open(t, "rb").read()
                if TMP_TRACE.search(data):
                    with open(t, "wb") as f:
                        f.write(TMP_TRACE.sub(b'"TMPTRACE"', data))
            p = subprocess.run([env.trace_diff, to, tr], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
            txt = p.stdout.decode("utf-8", "replace")
            if p.returncode != 0:
                kinds.append("trace")
                details.append(txt[:3000])
                items.append(("trace", "trace", open(to, "rb").read() if KD else None,
                              open(tr, "rb").read() if KD else None))
    # statistics from the OCaml trace
    if os.path.exists(to):
        data = open(to, "rb").read()
        res["iterations"] = max(0, data.count(b"\n") - data.count(b'{"start"'))
        res["outcomes"] = {o: data.count(b'"outcome":"%s"' % o.encode()) for o in OUTCOMES}
        m = list(re.finditer(rb'"ev":(\d+)', data[-2000:]))
        res["events"] = int(m[-1].group(1)) if m else 0
        res["unary_picks"] = data.count(b'"unary":true')
    err = open(os.path.join(w, "ocaml.stderr"), "rb").read().decode("latin-1")
    if st_o != 0:
        lines = [re.sub(r'^File "[^"]*", line \d+, characters [\d-]+: ?', "", x) for x in err.split("\n")]
        lines = [x for x in lines if x.strip() and not x.startswith(("Warning", "+ ", "Parsing", "done"))]
        res["error"] = re.sub(r"\d+(\.\d+)?", "N", lines[-1])[:120] if lines else "(no message)"
    res["warnings"] = err.count("Warning")
    res["kinds"] = kinds
    res["details"] = details
    res["verdict"] = "DIFF" if kinds else "identical"
    return explain_known(res, "kafuzz", os.path.basename(w), items, {"opts": opts, "workdir": w, "mask": mask})


def make_case(case, corpus):
    """Model text, syntax hint (None: try 4 then 3), origin, features, runs (option rng seeds)."""
    r = random.Random("case-%d" % case)
    if corpus and r.random() < CORPUS_RATIO:
        text, path, feat = mutate_corpus(r.randint(0, 2 ** 31), corpus)
        return text, None, "mutant:" + path, feat
    text, syn, feat = generate(r.randint(0, 2 ** 31))
    return text, syn, "gen", feat


CORPUS_RATIO = 0.2
# story mode (Phase 7): env KAFUZZ_STORIES=1 or `run --stories`
STORIES = bool(os.environ.get("KAFUZZ_STORIES"))


def run_case(env, case, corpus, keep_all=False):
    text, syn, origin, feat = make_case(case, corpus)
    w0 = os.path.join(env.work, "case%d" % case)
    shutil.rmtree(w0, ignore_errors=True)
    os.makedirs(w0)
    with open(os.path.join(w0, "model.ka"), "wb") as f:
        f.write(text.encode("latin-1"))
    r = random.Random("runs-%d" % case)
    nruns = wchoice(r, [(1, 1), (2, 2), (3, 3)])
    results = []
    if syn is None:
        # corpus mutant: syntax 4 unless OCaml rejects it
        syn = 4
        w = os.path.join(w0, "probe")
        os.makedirs(w)
        shutil.copy(os.path.join(w0, "model.ka"), os.path.join(w, "model.ka"))
        st, _ = run_side(env, w, "ocaml", ["-mode", "batch", "-seed", "1", "-l", "0", "-syntax", "4"], env.timeout, "1000000")
        if st != 0:
            st3, _ = run_side(env, w, "ocaml", ["-mode", "batch", "-seed", "1", "-l", "0", "-syntax", "3"], env.timeout, "1000000")
            if st3 == 0:
                syn = 3
            else:
                shutil.rmtree(w0, ignore_errors=True)
                return {"case": case, "origin": origin, "features": dict(feat), "runs": [],
                        "skip": "OCaml rejects the corpus model (%s/%s)" % (st, st3)}
        shutil.rmtree(w, ignore_errors=True)
    keep = False
    for k in range(nruns):
        opts, ofeat = gen_options(r, syn, text)
        feat.update(ofeat)
        w = os.path.join(w0, "run%d" % k)
        os.makedirs(w)
        shutil.copy(os.path.join(w0, "model.ka"), os.path.join(w, "model.ka"))
        res = compare_run(env, w, opts)
        res["run"] = k
        results.append(res)
        if res["verdict"] == "DIFF":
            keep = True
            with open(os.path.join(w, "cmd.json"), "w") as f:
                json.dump({"opts": opts, "kinds": res["kinds"]}, f)
            with open(os.path.join(w, "diff.txt"), "w") as f:
                f.write("kinds: %s\n%s\n" % (res["kinds"], "\n".join(res["details"])))
        elif not keep_all:
            shutil.rmtree(w, ignore_errors=True)
    if keep:
        dst = os.path.join(env.out, "divergences", "case%d" % case)
        shutil.rmtree(dst, ignore_errors=True)
        os.makedirs(os.path.dirname(dst), exist_ok=True)
        shutil.move(w0, dst)
    elif not keep_all:
        shutil.rmtree(w0, ignore_errors=True)
    return {"case": case, "origin": origin, "syntax": syn, "features": dict(feat), "runs": results}


# ---------------------------------------------------------------------------
# Minimisation (delta debugging over the lines of the model)
# ---------------------------------------------------------------------------

def still_diverges(env, w, lines, opts, kinds):
    with open(os.path.join(w, "model.ka"), "wb") as f:
        f.write(("\n".join(lines) + "\n").encode("latin-1"))
    res = compare_run(env, w, opts)
    if res["verdict"] != "DIFF":
        return False
    return bool(set(res["kinds"]) & set(kinds)) or (kinds == [] and res["kinds"])


def ddmin(lines, test):
    n = 2
    while len(lines) >= 2:
        chunk = max(1, len(lines) // n)
        subsets = [lines[i:i + chunk] for i in range(0, len(lines), chunk)]
        reduced = False
        for i in range(len(subsets)):
            complement = [x for j, s in enumerate(subsets) if j != i for x in s]
            if complement and test(complement):
                lines = complement
                n = max(n - 1, 2)
                reduced = True
                break
        if not reduced:
            if n >= len(lines):
                break
            n = min(len(lines), n * 2)
    return lines


def minimise(env, case_dir, run_dir=None):
    runs = [d for d in sorted(os.listdir(case_dir)) if d.startswith("run") and
            os.path.exists(os.path.join(case_dir, d, "cmd.json"))]
    if run_dir is None:
        if not runs:
            return None
        run_dir = runs[0]
    rd = os.path.join(case_dir, run_dir)
    cmd = json.load(open(os.path.join(rd, "cmd.json")))
    opts, kinds = cmd["opts"], cmd["kinds"]
    # prefer the trace (and status) as the property to keep: it is the most
    # specific; output-only differences keep their own kinds
    if "trace" in kinds:
        kinds = ["trace"]
    lines = open(os.path.join(case_dir, "model.ka"), "rb").read().decode("latin-1").rstrip("\n").split("\n")
    w = os.path.join(case_dir, "min-work")
    shutil.rmtree(w, ignore_errors=True)
    os.makedirs(w)
    count = [0]

    def test(ls):
        count[0] += 1
        return still_diverges(env, w, ls, opts, kinds)
    if not test(lines):
        return {"case_dir": case_dir, "flaky": True}
    lines = [x for x in lines if x.strip()] if test([x for x in lines if x.strip()]) else lines
    lines = ddmin(lines, test)
    # shorter runs: lower the limit when it is an event count
    if "-l" in opts:
        i = opts.index("-l") + 1
        for lim in ("0", "1", "5", "20", "100"):
            try:
                if float(lim) >= float(opts[i]):
                    break
            except ValueError:
                break
            o2 = list(opts)
            o2[i] = lim
            if still_diverges(env, w, lines, o2, kinds):
                opts = o2
                break
    # drop options that are not needed
    j = 4
    while j < len(opts):
        if opts[j] in ("-mode", "-seed", "-syntax", "-u", "-l"):
            j += 2
            continue
        width = 1 if opts[j].startswith("--") else (3 if opts[j] == "-var" else 2)
        o2 = opts[:j] + opts[j + width:]
        if still_diverges(env, w, lines, o2, kinds):
            opts = o2
        else:
            j += width
    still_diverges(env, w, lines, opts, kinds)
    with open(os.path.join(case_dir, "min.ka"), "w", encoding="latin-1") as f:
        f.write("\n".join(lines) + "\n")
    with open(os.path.join(case_dir, "min.cmd"), "w") as f:
        f.write("KaSim min.ka %s -d out\n" % " ".join(_q(o) for o in opts))
    # the divergence of the minimal case
    res = compare_run(env, w, opts)
    with open(os.path.join(case_dir, "min.diff"), "w") as f:
        f.write("kinds: %s\n%s\n" % (res.get("kinds"), "\n".join(res.get("details", []))))
    return {"case_dir": case_dir, "lines": len(lines), "tests": count[0], "opts": opts, "kinds": res.get("kinds")}


def _q(s):
    return s if re.match(r"^[A-Za-z0-9_.,/=+-]+$", s) else "'%s'" % s.replace("'", "'\\''")


# ---------------------------------------------------------------------------
# Statistics
# ---------------------------------------------------------------------------

def summarise(out, wall=None):
    res = []
    p = os.path.join(out, "results.jsonl")
    if os.path.exists(p):
        with open(p) as f:
            res = [json.loads(x) for x in f if x.strip()]
    feat = Counter()
    nruns = Counter()
    errors = Counter()
    statuses = Counter()
    outcomes = Counter()
    skips = Counter()
    retried = Counter()
    events = iterations = 0
    origins = Counter()
    diverging = []
    for c in res:
        origins["gen" if c["origin"] == "gen" else "mutant"] += 1
        if "skip" in c:
            skips[c["skip"]] += 1
            continue
        for k, v in c["features"].items():
            feat[k] += 1 if not k.startswith("opt:") else 0
        for run in c["runs"]:
            nruns[run["verdict"]] += 1
            for k in run.get("opts", []):
                pass
            if run["verdict"] == "skip":
                skips[run["reason"]] += 1
                continue
            statuses[str(run["status"])] += 1
            for flag in ("slow_ocaml",):
                if run.get(flag):
                    retried[flag] += 1
            if run.get("error"):
                errors[run["error"]] += 1
            events += run.get("events", 0)
            iterations += run.get("iterations", 0)
            for o, n in run.get("outcomes", {}).items():
                outcomes[o] += n
            if run["verdict"] == "DIFF":
                diverging.append((c["case"], run["run"], run["kinds"]))
        for k, v in c["features"].items():
            if k.startswith("opt:"):
                feat[k] += v
    L = []
    L.append("kafuzz summary (%s)" % time.strftime("%Y-%m-%d %H:%M:%S"))
    if wall is not None:
        L.append("wall clock: %.0f s" % wall)
    L.append("models: %d (generated %d, corpus mutants %d)" % (len(res), origins["gen"], origins["mutant"]))
    L.append("runs: %d identical, %d DIFF, %d skipped" % (nruns["identical"], nruns["DIFF"], nruns["skip"])
             + (", %d known (fixed UBs)" % nruns["known"] if nruns["known"] else ""))
    L.append("simulated: %d events, %d loop iterations (OCaml lockstep lines)" % (events, iterations))
    L.append("outcomes: " + ", ".join("%s %d" % kv for kv in sorted(outcomes.items())))
    L.append("exit statuses (OCaml): " + ", ".join("%s: %d" % kv for kv in sorted(statuses.items())))
    L.append("compared after a retry: OCaml rerun with 4x the time (stalled, Rust ended) %d"
             % retried["slow_ocaml"])
    L.append("")
    L.append("divergences (case, run, kinds):")
    for d in diverging:
        L.append("  case%d run%d %s" % d)
    if not diverging:
        L.append("  none")
    L.append("")
    L.append("skips:")
    for k, v in skips.most_common():
        L.append("  %6d  %s" % (v, k))
    L.append("")
    L.append("OCaml errors (runs with a non-zero exit, both sides compared):")
    for k, v in errors.most_common(40):
        L.append("  %6d  %s" % (v, k))
    L.append("")
    L.append("feature coverage (models containing the feature; options: runs):")
    for k, v in sorted(feat.items()):
        L.append("  %6d  %s" % (v, k))
    txt = "\n".join(L) + "\n"
    with open(os.path.join(out, "summary.txt"), "w") as f:
        f.write(txt)
    return txt, nruns["DIFF"]


# ---------------------------------------------------------------------------
# Main
# ---------------------------------------------------------------------------

def default_jobs():
    """Two thirds of the CPUs we may use: nproc, or the cgroup CPU quota
    (cgroup v1 `cpu.cfs_quota_us`, v2 `cpu.max`) when it is smaller."""
    n = len(os.sched_getaffinity(0)) if hasattr(os, "sched_getaffinity") else (os.cpu_count() or 4)
    try:
        for line in open("/proc/self/cgroup"):
            parts = line.strip().split(":", 2)
            if parts[1] in ("cpu,cpuacct", "cpu", ""):
                for base in ("/sys/fs/cgroup/cpu,cpuacct", "/sys/fs/cgroup/cpu", "/sys/fs/cgroup"):
                    d = base + parts[2]
                    while True:
                        if os.path.exists(d + "/cpu.cfs_quota_us"):
                            q = int(open(d + "/cpu.cfs_quota_us").read())
                            per = int(open(d + "/cpu.cfs_period_us").read())
                            if q > 0:
                                n = min(n, max(1, q // per))
                        elif os.path.exists(d + "/cpu.max"):
                            q, per = open(d + "/cpu.max").read().split()
                            if q != "max":
                                n = min(n, max(1, int(q) // int(per)))
                        if d in (base, base + "/") or len(d) <= len(base):
                            break
                        d = os.path.dirname(d)
    except (OSError, ValueError, IndexError):
        pass
    return max(1, n * 2 // 3)


def cmd_run(args):
    import argparse
    ap = argparse.ArgumentParser(prog="kafuzz.py run")
    ap.add_argument("--out", required=True)
    ap.add_argument("--budget", type=float, default=600, help="seconds")
    ap.add_argument("--jobs", type=int, default=default_jobs())
    ap.add_argument("--seed0", type=int, default=0)
    ap.add_argument("--cases", type=int, default=None, help="stop after this many cases")
    ap.add_argument("--corpus-ratio", type=float, default=0.2)
    ap.add_argument("--no-minimise", action="store_true")
    ap.add_argument("--stories", action="store_true",
                    help="story mode: $TRACK + displayCompression in every generated model, --time-independent")
    ap.add_argument("--work", default=None, help="per-case work dirs (default OUT/work)")
    ap.add_argument("--case-list", default=None,
                    help="file of case numbers to (re)run instead of the range from --seed0")
    a = ap.parse_args(args)
    global STORIES
    if a.stories:
        STORIES = True
        os.environ["KAFUZZ_STORIES"] = "1"
    if a.work:
        os.environ["KAFUZZ_WORK"] = a.work
    global CORPUS_RATIO
    CORPUS_RATIO = a.corpus_ratio
    env = Env(a.out)
    corpus = corpus_files() if a.corpus_ratio > 0 else []
    t0 = time.time()
    resf = open(os.path.join(env.out, "results.jsonl"), "a")
    case = a.seed0
    last = case + a.cases if a.cases else None
    todo = None
    if a.case_list:
        todo = [int(x) for x in open(a.case_list).read().split()]
        case, last = 0, len(todo)
    done = 0
    with ThreadPoolExecutor(a.jobs) as ex:
        pending = set()

        def submit():
            nonlocal case
            if time.time() - t0 > a.budget or (last is not None and case >= last):
                return False
            pending.add(ex.submit(run_case, env, todo[case] if todo is not None else case, corpus))
            case += 1
            return True
        for _ in range(a.jobs * 2):
            if not submit():
                break
        while pending:
            fut = next(as_completed(pending))
            pending.discard(fut)
            try:
                c = fut.result()
            except Exception as e:  # keep fuzzing; record the driver error
                c = {"case": -1, "origin": "driver", "features": {}, "runs": [], "skip": "driver error: %r" % e}
            resf.write(json.dumps(c) + "\n")
            resf.flush()
            done += 1
            if any(r["verdict"] == "DIFF" for r in c["runs"]):
                print("DIVERGENCE case%d" % c["case"], flush=True)
            if done % 100 == 0:
                print("%d cases, %.0f s" % (done, time.time() - t0), flush=True)
            submit()
    resf.close()
    shutil.rmtree(env.work, ignore_errors=True)
    with open(os.path.join(env.out, "wall.txt"), "w") as f:
        f.write("%.0f\n" % (time.time() - t0))
    # minimise the divergences
    divdir = os.path.join(env.out, "divergences")
    if not a.no_minimise and os.path.isdir(divdir):
        todo = [os.path.join(divdir, d) for d in sorted(os.listdir(divdir))
                if not os.path.exists(os.path.join(divdir, d, "min.ka"))]
        with ThreadPoolExecutor(a.jobs) as ex:
            for m in ex.map(lambda d: minimise(env, d), todo):
                print("minimised:", m, flush=True)
    txt, ndiff = summarise(env.out, time.time() - t0)
    print(txt)
    return 1 if ndiff else 0


def cmd_check(args):
    model = args[0]
    opts = args[2:] if len(args) > 1 and args[1] == "--" else args[1:]
    out = os.environ.get("KAFUZZ_OUT") or tempfile.mkdtemp(prefix="kafuzz-check-")
    env = Env(out)
    w = os.path.join(env.out, "check")
    shutil.rmtree(w, ignore_errors=True)
    os.makedirs(w)
    shutil.copy(model, os.path.join(w, "model.ka"))
    res = compare_run(env, w, opts)
    print(json.dumps({k: v for k, v in res.items() if k != "details"}, indent=1))
    for d in res.get("details", []):
        print(d)
    print("work dir:", w)
    return 0 if res["verdict"] != "DIFF" else 1


# ---------------------------------------------------------------------------
# KaSa mode (Phase 8d): random models x random KaSa option sets
# ---------------------------------------------------------------------------
#
#   kafuzz.py kasa --out DIR [--budget S] [--jobs N] [--seed0 N] [--cases N]
#                  [--runs K] [--corpus-ratio F] [--timeout S] [--no-sym]
#                  [--case-list F] [--no-minimise]
#   kafuzz.py kasa-recheck DIR       rerun the divergences of DIR
#   kafuzz.py kasa-minimise RUN_DIR  delta-debug one saved divergence
#
# Each case is a model (generated, or a corpus mutant with --corpus-ratio)
# and K (default 2) random KaSa command lines drawn from the whole option
# table of core/parameters/get_option.ml (every analysis, domain, accuracy,
# format, verbosity, output file/directory, backdoor, the --do-all /
# --reset-all macros, enable/disable-every-domain, the choice aliases, the
# --no- forms, repeated options), all decided by the case number.  Both
# KaSa binaries (OCAMLBIN/KaSa, RUSTBIN/KaSa: private copies under
# DIR/.bin-kasa-*; the OCaml one is the patched KaSa of
# $KNOWN_DIFFS_PATCHED_BIN when its KASA_PATCHES lists a fix) run in fresh directories with a time limit (killed by
# process group after --timeout s, plus a `timeout -s KILL` backstop) and an
# address-space cap (KAFUZZ_MEM_GB, default 16); exit code, stdout, stderr
# and every file left behind are compared after the masking of
# kasa_compare.py (launch date/host, version, CPU times).  An OCaml timeout
# or out-of-memory skips the run.  A Rust "is not ported yet" refusal is a
# divergence.  Divergences go to DIR/divergences/caseN/runK (model.ka,
# cmd.json, the two working directories, STDOUT/STDERR/EXIT) and are
# minimised (ddmin over the model's lines, same options) into min.ka.

KASA_ANALYSES = ["contact-map", "influence-map", "ODE-flow-of-information", "stochastic-flow-of-information",
                 "potential-cycles", "reachability-analysis"]
KASA_CHOICES = [
    # (flag, values, weight)
    ("--contact-map-domain", ["static", "dynamic"], 2),
    ("--counters-accuracy", ["non-relational", "octagons", "mi", "oct", "octo", "octagon", "MI", "Mi", "Oct",
                             "Octo", "Octagon", "Octagons", "nr", "non-rel", "non_rel", "non_relational",
                             "Non-relational", "Nr", "Non-rel", "Non_rel", "Non_relational"], 3),
    ("--verbosity-level-for-view-analysis", ["Mute", "Low", "Medium", "High", "Full"], 1),
    ("--verbosity-level-for-reachability-analysis", ["Mute", "Low", "Medium", "High", "Full"], 4),
    ("--output-mode-for-reachability-analysis", ["raw", "kappa", "english"], 3),
    ("--contact-map-format", ["DOT", "GEPHI"], 2),
    ("--contact-map-accuracy-level", ["Low", "High"], 3),
    ("--polymer-detection-accuracy-level", ["Low", "High"], 2),
    ("--influence-map-accuracy-level", ["Indirect", "Direct", "Realisable", "Low", "Medium", "High", "Full"], 3),
    ("--influence-map-format", ["DOT", "DIM", "HTML"], 2),
    ("--local-traces-format", ["DOT", "HTML"], 1),
]
KASA_BOOLS = [
    # (option without --, weight); each is drawn as --X or --no-X
    ("views-domain", 2), ("counters-domain", 2), ("double-bonds-domain", 2), ("sites-across-bonds-domain", 1),
    ("sites-accross-bonds-domain", 1), ("compute-symmetries", 4), ("hide-one-d-relations-from-cartesian-decomposition", 1),
    ("smash-relations", 1), ("compute-local-traces", 2), ("show-rule-names-in-local-traces", 1),
    ("use-macrotransitions-in-local-traces", 1), ("ignore-trivial-losanges", 1), ("add-singular-macrostates", 1),
    ("add-singular-microstates", 1), ("compute-separating-transitions", 2), ("pure-contact", 1),
    ("debugging-mode", 3), ("debug", 1), ("debug-mode", 1), ("unsafe-mode", 1), ("print-efficiency", 1),
    ("backdoor-dump-nbr-rules", 1), ("backdoor-dump-nbr-constraints", 1), ("backdoor-dump-nbr-nr-constraints", 1),
    ("backdoor-dump-nbr-influences", 1), ("backdoor-dump-nbr-dead-rules", 1),
    ("backdoor-dump-nbr-non-weakly-reversible-transitions", 1),
    ("backdoor-dump-nbr-of-rules-with-non-weakly-reversible-transitions", 1), ("backdoor-dump-nbr-scc", 1),
    ("backdoor-dump-average-scc", 1),
]
KASA_STRINGS = [
    ("--output-directory", ["outd", "o/p", "."], 1),
    ("--output-contact-map-directory", ["cmd", "."], 1),
    ("--output-contact-map", ["cm", "cm.dot", "contact.txt"], 1),
    ("--output-influence-map-directory", ["imd"], 1),
    ("--output-influence-map", ["im", "im.html", "infl.dim"], 1),
    ("--output-local-traces-directory", ["ltd"], 1),
    ("--output-log-directory", ["logd"], 1),
    ("--backdoor-file", ["bd.txt"], 1),
    ("--backdoor-directory", ["bdd"], 1),
]
KASA_NO_SYM = False


def kasa_gen_options(r, syntax):
    """A random KaSa command line (without the model file)."""
    o = []
    m = r.random()
    if m < 0.15:
        o.append("--reset-all")
    elif m < 0.25:
        o.append("--do-all")
    # the analyses: mostly the defaults, each toggled now and then
    for a in KASA_ANALYSES:
        x = r.random()
        if x < 0.12:
            o.append("--compute-" + a)
        elif x < 0.22:
            o.append("--no-compute-" + a)
    x = r.random()
    if x < 0.08:
        o.append(r.choice(["--enable-every-domain", "--disable-every-domain"]))
    n = wchoice(r, [(2, 0), (4, 1), (4, 2), (3, 3), (2, 4), (1, 6)])
    for _ in range(n):
        flag, vals, _w = wchoice(r, [(c[2], c) for c in KASA_CHOICES])
        o += [flag, r.choice(vals)]
    n = wchoice(r, [(2, 0), (4, 1), (4, 2), (2, 3), (1, 5)])
    for _ in range(n):
        b = wchoice(r, [(w, b) for b, w in KASA_BOOLS])
        if KASA_NO_SYM and b == "compute-symmetries":
            continue
        o.append(("--no-" if r.random() < 0.25 else "--") + b)
    if r.random() < 0.15:
        flag, vals, _w = r.choice(KASA_STRINGS)
        o += [flag, r.choice(vals)]
    if r.random() < 0.03:
        o.append("--void")
    # the model's syntax, in one of its spellings
    o += ["-syntax", r.choice({"3": ["3", "V3", "v3"], "4": ["4", "V4", "v4"]}[syntax])]
    # shuffle the groups a little (options are read left to right, last wins)
    groups = []
    i = 0
    while i < len(o):
        if i + 1 < len(o) and not o[i + 1].startswith("-") and o[i] not in ("--reset-all", "--do-all"):
            groups.append(o[i:i + 2])
            i += 2
        else:
            groups.append([o[i]])
            i += 1
    if r.random() < 0.5:
        head = [g for g in groups if g[0] in ("--reset-all", "--do-all")]
        rest = [g for g in groups if g[0] not in ("--reset-all", "--do-all")]
        r.shuffle(rest)
        groups = head + rest
    return [x for g in groups for x in g]


class KasaEnv:
    def __init__(self, out, timeout, recopy=False):
        self.out = os.path.abspath(out)
        self.timeout = timeout
        os.makedirs(self.out, exist_ok=True)
        ob = os.environ.get("OCAMLBIN", os.path.join(ROOT, "_build/install/default/bin"))
        rb = os.environ.get("RUSTBIN", os.path.join(ROOT, "rust/target/release"))
        # private copies: other builds may replace the binaries during a run
        # patched oracle ($KNOWN_DIFFS_PATCHED_BIN whose KASA_PATCHES lists a
        # fix; docs/rust-rewrite/KNOWN_DIFFS.md, "Patched KaSa oracle"): the
        # OCaml KaSa comes from there (a stale private copy of another
        # binary is replaced: the source is recorded next to the copy)
        pk = known_diffs.patched_kasa_bin()
        if pk:
            ob = pk
            sys.stderr.write("kafuzz: OCaml KaSa from %s\n" % pk)
        self.bins = {}
        for side, d in (("ocaml", ob), ("rust", rb)):
            p = os.path.join(self.out, ".bin-kasa-" + side)
            src = os.path.realpath(os.path.join(d, "KaSa"))
            try:
                stale = open(p + ".src").read() != src
            except OSError:
                stale = side == "ocaml" and bool(pk)  # a copy made before this record: patched now
            if not os.path.exists(p) or stale or recopy or os.environ.get("KAFUZZ_RECOPY"):
                shutil.copy(src, p + ".tmp")
                os.replace(p + ".tmp", p)
                with open(p + ".src", "w") as fh:
                    fh.write(src)
            self.bins[side] = p
        base = os.environ.get("KAFUZZ_WORK") or os.environ.get("TMPDIR") or self.out
        os.makedirs(base, exist_ok=True)
        self.work = tempfile.mkdtemp(prefix="kafuzz-kasa.", dir=base)


def kasa_run_side(env, w, side, opts, binary=None):
    """Runs one KaSa in w/side on ../model.ka; returns (status, stdout,
    stderr): status is the exit code, "timeout" or "oom". binary: run it
    instead of env.bins[side] (KaDE mode's ctx["rerun"])."""
    cwd = os.path.join(w, side)
    shutil.rmtree(cwd, ignore_errors=True)
    os.makedirs(cwd)
    hard = "%d" % (int(env.timeout) + 15)
    if binary is None and side == "ocaml" and os.path.basename(env.bins[side]).startswith(".bin-kasa-"):
        opts = known_diffs.ocaml_argv(opts)  # e.g. UB-141 (KNOWN_DIFFS.md, option alias substitution)
    cmd = ["prlimit", "--as=%d" % MEM_CAP, "timeout", "-s", "KILL", hard, binary or env.bins[side],
           "../model.ka"] + opts
    so_p, se_p = os.path.join(w, side + ".stdout"), os.path.join(w, side + ".stderr")
    with open(so_p, "wb") as so, open(se_p, "wb") as se:
        p = subprocess.Popen(cmd, cwd=cwd, stdout=so, stderr=se, stdin=subprocess.DEVNULL, start_new_session=True)
        with LIVE_LOCK:
            LIVE[p.pid] = p.pid
        try:
            st = p.wait(timeout=env.timeout)
            if st == 137 or st == -signal.SIGKILL:
                st = "timeout"
        except subprocess.TimeoutExpired:
            st = "timeout"
            try:
                os.killpg(p.pid, signal.SIGKILL)
            except OSError:
                pass
            p.wait()
        finally:
            with LIVE_LOCK:
                LIVE.pop(p.pid, None)
    out, err = open(so_p, "rb").read(), open(se_p, "rb").read()
    if st != "timeout" and (b"Out of memory" in err or b"out of memory" in err or b"memory allocation of" in err
                            or b"Cannot allocate memory" in err):
        st = "oom"
    return st, out, err


def _kc():
    sys.path.insert(0, os.path.join(ROOT, "dev", "oracle"))
    import kasa_compare  # noqa: E402
    return kasa_compare


def kasa_compare_run(env, w, opts):
    kc = _kc()
    res = {"opts": opts}
    so = kasa_run_side(env, w, "ocaml", opts)
    if so[0] in ("timeout", "oom"):
        res.update(verdict="skip", reason="OCaml " + so[0])
        return res
    sr = kasa_run_side(env, w, "rust", opts)
    # option alias substitution (known_diffs.ocaml_argv, e.g. UB-141): KaSa
    # echoes its command line, so map the substituted argv back
    _undo = known_diffs.ocaml_undo(opts) if os.path.basename(env.bins["ocaml"]).startswith(".bin-kasa-") else []
    undo = lambda b: known_diffs.undo_bytes(_undo, b)  # noqa: E731
    so = (so[0], undo(so[1]), undo(so[2]))
    res["status"] = so[0]
    kinds = []
    items = []  # (kind, artifact, ocaml, rust) for known_diffs
    if kc.UNPORTED in sr[2]:
        kinds.append("unported")
        items.append(("unported", "unported", None, None))
    if sr[0] in ("timeout", "oom"):
        kinds.append("Rust " + sr[0])
        items.append((kinds[-1], sr[0], None, None))
    if so[0] != sr[0]:
        kinds.append("exit %s vs %s" % (so[0], sr[0]))
        items.append((kinds[-1], "exit", str(so[0]).encode(), str(sr[0]).encode()))
    if kc.mask(so[1]) != kc.mask(sr[1]):
        kinds.append("stdout")
        items.append(("stdout", "stdout", kc.mask(so[1]), kc.mask(sr[1])))
    if kc.mask(so[2]) != kc.mask(sr[2]):
        kinds.append("stderr")
        items.append(("stderr", "stderr", kc.mask(so[2]), kc.mask(sr[2])))
    fo, fr = kc.produced(os.path.join(w, "ocaml")), kc.produced(os.path.join(w, "rust"))
    fo = {k: undo(v) for k, v in fo.items()}
    for p in sorted(set(fo) | set(fr)):
        if p not in fo or p not in fr:
            kinds.append("file %s only on the %s side" % (p, "OCaml" if p in fo else "Rust"))
            items.append((kinds[-1], "file " + p, kc.mask(fo[p]) if p in fo else None,
                          kc.mask(fr[p]) if p in fr else None))
        elif os.path.basename(p) == "profiling.html":
            continue
        elif kc.mask(fo[p]) != kc.mask(fr[p]):
            kinds.append("file %s" % p)
            items.append((kinds[-1], "file " + p, kc.mask(fo[p]), kc.mask(fr[p])))
    res["verdict"] = "DIFF" if kinds else "identical"
    res["kinds"] = kinds
    return explain_known(res, "kafuzz-kasa", os.path.basename(w), items, {"opts": opts, "workdir": w,
                                                                          "mask": kc.mask,
                                                                          "ocaml_run": so[1] + b"\n" + so[2],
                                                                          "rust_run": sr[1] + b"\n" + sr[2]})


def kasa_ocaml_syntax(env, w):
    """4 when OCaml KaSa parses w/model.ka in syntax 4, else 3"""
    d = os.path.join(w, "syn")
    os.makedirs(d, exist_ok=True)
    cmd = [env.bins["ocaml"], "../model.ka", "--reset-all", "--compute-contact-map", "-syntax", "4"]
    try:
        p = subprocess.run(cmd, cwd=d, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           stdin=subprocess.DEVNULL, timeout=60, start_new_session=True)
        st = p.returncode
    except subprocess.TimeoutExpired:
        st = 0
    shutil.rmtree(d, ignore_errors=True)
    return "3" if st == 3 else "4"


def kasa_run_case(env, case, corpus, runs):
    text, syn, origin, feat = make_case(case, corpus)
    w0 = os.path.join(env.work, "case%d" % case)
    shutil.rmtree(w0, ignore_errors=True)
    os.makedirs(w0)
    with open(os.path.join(w0, "model.ka"), "wb") as f:
        f.write(text.encode("latin-1"))
    if syn is None:
        syn = kasa_ocaml_syntax(env, w0)
    syn = str(syn)
    r = random.Random("kasa-case-%d" % case)
    c = {"case": case, "origin": origin, "syntax": syn, "features": dict(feat), "runs": []}
    for k in range(runs):
        opts = kasa_gen_options(r, syn)
        w = os.path.join(w0, "run%d" % k)
        os.makedirs(w)
        shutil.copy(os.path.join(w0, "model.ka"), os.path.join(w, "model.ka"))
        res = kasa_compare_run(env, w, opts)
        res["run"] = k
        if res["verdict"] == "DIFF":
            dd = os.path.join(env.out, "divergences", "case%d" % case, "run%d" % k)
            shutil.rmtree(dd, ignore_errors=True)
            shutil.copytree(w, dd, symlinks=True)
            with open(os.path.join(dd, "cmd.json"), "w") as f:
                json.dump({"opts": opts, "kinds": res["kinds"]}, f)
        c["runs"].append(res)
    shutil.rmtree(w0, ignore_errors=True)
    return c


def kasa_minimise(env, run_dir):
    cmd = json.load(open(os.path.join(run_dir, "cmd.json")))
    lines = open(os.path.join(run_dir, "model.ka"), "rb").read().decode("latin-1").split("\n")
    kinds0 = set(k for k in cmd["kinds"] if not k.startswith("file "))
    def test(ls):
        # unique per thread and call (several minimisations run at once)
        w = tempfile.mkdtemp(prefix="min-", dir=env.work)
        with open(os.path.join(w, "model.ka"), "wb") as f:
            f.write("\n".join(ls).encode("latin-1"))
        res = kasa_compare_run(env, w, cmd["opts"])
        shutil.rmtree(w, ignore_errors=True)
        if res["verdict"] != "DIFF":
            return False
        k = set(x for x in res["kinds"] if not x.startswith("file "))
        return bool(k & kinds0) or (not kinds0)
    m = ddmin(lines, test)
    with open(os.path.join(run_dir, "min.ka"), "wb") as f:
        f.write("\n".join(m).encode("latin-1"))
    return os.path.join(run_dir, "min.ka")


def kasa_summarise(out, wall=None):
    res = []
    p = os.path.join(out, "results.jsonl")
    if os.path.exists(p):
        res = [json.loads(x) for x in open(p) if x.strip()]
    verdicts, skips, statuses, flags = Counter(), Counter(), Counter(), Counter()
    origins, syn = Counter(), Counter()
    div = []
    for c in res:
        origins["gen" if c["origin"] == "gen" else ("driver" if c["origin"] == "driver" else "mutant")] += 1
        if "skip" in c:
            skips[c["skip"]] += 1
            continue
        syn[c.get("syntax")] += 1
        for run in c["runs"]:
            verdicts[run["verdict"]] += 1
            if run["verdict"] == "skip":
                skips[run["reason"]] += 1
                continue
            statuses[str(run["status"])] += 1
            for o in run["opts"]:
                if o.startswith("-"):
                    flags[o] += 1
            if run["verdict"] == "DIFF":
                div.append((c["case"], run["run"], run["kinds"]))
    L = ["kafuzz kasa summary (%s)" % time.strftime("%Y-%m-%d %H:%M:%S")]
    if wall is not None:
        L.append("wall clock: %.0f s" % wall)
    L.append("models: %d (generated %d, corpus mutants %d, driver errors %d; syntax %s)" % (
        len(res), origins["gen"], origins["mutant"], origins["driver"],
        ", ".join("%s: %d" % kv for kv in sorted((str(k), v) for k, v in syn.items()))))
    L.append("runs: %d identical, %d DIFF, %d skipped" % (verdicts["identical"], verdicts["DIFF"], verdicts["skip"])
             + (", %d known (fixed UBs)" % verdicts["known"] if verdicts["known"] else ""))
    L.append("skips: " + ", ".join("%s: %d" % kv for kv in sorted(skips.items())))
    L.append("exit statuses (OCaml): " + ", ".join("%s: %d" % kv for kv in sorted(statuses.items())))
    L.append("option use (runs): " + ", ".join("%s %d" % kv for kv in sorted(flags.items())))
    L.append("")
    L.append("divergences (case, run, kinds):")
    for d in div:
        L.append("  case%d run%d %s" % d)
    if not div:
        L.append("  none")
    txt = "\n".join(L) + "\n"
    with open(os.path.join(out, "summary.txt"), "w") as f:
        f.write(txt)
    return txt, len(div)


def cmd_kasa(args):
    import argparse
    ap = argparse.ArgumentParser(prog="kafuzz.py kasa")
    ap.add_argument("--out", required=True)
    ap.add_argument("--budget", type=float, default=600, help="seconds")
    ap.add_argument("--jobs", type=int, default=default_jobs())
    ap.add_argument("--seed0", type=int, default=0)
    ap.add_argument("--cases", type=int, default=None)
    ap.add_argument("--runs", type=int, default=2, help="option sets per model")
    ap.add_argument("--corpus-ratio", type=float, default=0.2)
    ap.add_argument("--timeout", type=float, default=120)
    ap.add_argument("--no-sym", action="store_true", help="never draw --compute-symmetries")
    ap.add_argument("--no-minimise", action="store_true")
    ap.add_argument("--case-list", default=None)
    a = ap.parse_args(args)
    global CORPUS_RATIO, KASA_NO_SYM
    CORPUS_RATIO = a.corpus_ratio
    KASA_NO_SYM = a.no_sym
    # a new run always takes the current binaries (a stale copy in an old
    # OUT would otherwise be reused)
    env = KasaEnv(a.out, a.timeout, recopy=True)
    corpus = corpus_files() if a.corpus_ratio > 0 else []
    t0 = time.time()
    resf = open(os.path.join(env.out, "results.jsonl"), "a")
    case = a.seed0
    last = case + a.cases if a.cases else None
    todo = None
    if a.case_list:
        todo = [int(x) for x in open(a.case_list).read().split()]
        case, last = 0, len(todo)
    done = 0
    with ThreadPoolExecutor(a.jobs) as ex:
        pending = set()

        def submit():
            nonlocal case
            if time.time() - t0 > a.budget or (last is not None and case >= last):
                return False
            n = todo[case] if todo is not None else case
            pending.add(ex.submit(kasa_run_case, env, n, corpus, a.runs))
            case += 1
            return True
        for _ in range(a.jobs * 2):
            if not submit():
                break
        while pending:
            fut = next(as_completed(pending))
            pending.discard(fut)
            try:
                c = fut.result()
            except Exception as e:  # keep fuzzing; record the driver error
                c = {"case": -1, "origin": "driver", "features": {}, "runs": [], "skip": "driver error: %r" % e}
            resf.write(json.dumps(c) + "\n")
            resf.flush()
            done += 1
            if any(r["verdict"] == "DIFF" for r in c["runs"]):
                print("DIVERGENCE case%d" % c["case"], flush=True)
            if done % 200 == 0:
                print("%d cases, %.0f s" % (done, time.time() - t0), flush=True)
            submit()
    resf.close()
    with open(os.path.join(env.out, "wall.txt"), "w") as f:
        f.write("%.0f\n" % (time.time() - t0))
    divdir = os.path.join(env.out, "divergences")
    if not a.no_minimise and os.path.isdir(divdir):
        runs = [os.path.join(divdir, c, r) for c in sorted(os.listdir(divdir))
                for r in sorted(os.listdir(os.path.join(divdir, c)))
                if not os.path.exists(os.path.join(divdir, c, r, "min.ka"))]
        with ThreadPoolExecutor(a.jobs) as ex:
            for m in ex.map(lambda d: kasa_minimise(env, d), runs):
                print("minimised:", m, flush=True)
    shutil.rmtree(env.work, ignore_errors=True)
    txt, ndiff = kasa_summarise(env.out, time.time() - t0)
    print(txt)
    return 1 if ndiff else 0


def cmd_kasa_recheck(d):
    d = os.path.abspath(d)
    env = KasaEnv(os.environ.get("KAFUZZ_OUT") or d, float(os.environ.get("KAFUZZ_TIMEOUT", "120")))
    bad = 0
    dd = os.path.join(d, "divergences")
    for case in sorted(os.listdir(dd)) if os.path.isdir(dd) else []:
        for run in sorted(os.listdir(os.path.join(dd, case))):
            rd = os.path.join(dd, case, run)
            cmd = json.load(open(os.path.join(rd, "cmd.json")))
            w = os.path.join(env.work, case, run)
            os.makedirs(w)
            shutil.copy(os.path.join(rd, "model.ka"), os.path.join(w, "model.ka"))
            res = kasa_compare_run(env, w, cmd["opts"])
            print(case, run, res["verdict"], res.get("kinds", res.get("reason", "")), flush=True)
            bad += res["verdict"] == "DIFF"
    shutil.rmtree(env.work, ignore_errors=True)
    return 1 if bad else 0



# ---------------------------------------------------------------------------
# KaDE mode (Phase 9): random models x random KaDE option sets, OCaml KaDE
# vs Rust KaDE (exit code, stdout, stderr, every file left; masks of
# dev/oracle/kade_compare.py). Divergences go to DIR/divergences/caseN/runK
# and are minimised (ddmin over the model's lines) into min.ka.

KADE_CHOICES = [
    # (flag, values, weight)
    ("--ode-backend", ["octave", "Octave", "OCTAVE", "matlab", "Matlab", "MATLAB", "mathematica", "Mathematica",
                       "MATHEMATICA", "maple", "Maple", "MAPLE", "sbml", "Sbml", "SBML", "dotnet", "Dotnet",
                       "DOTNET"], 12),
    ("--rule-rate-convention", ["KaSim", "kasim", "Kasim", "KASIM", "Divide_by_nbr_of_autos_in_lhs",
                                "divide_by_nbr_of_autos_in_lhs", "Biochemist", "BIOCHEMIST"], 4),
    ("--reaction-rate-convention", ["KaSim", "Kasim", "Divide_by_nbr_of_autos_in_lhs", "Biochemist",
                                    "BIOCHEMIST"], 4),
    ("--rate-convention", ["KaSim", "Biochemist", "Divide_by_nbr_of_autos_in_lhs"], 2),
    ("--count", ["Embeddings", "Occurrences", "embeddings", "OCCURRENCES"], 3),
    ("--internal-meaning", ["Embeddings", "Occurrences", "EMBEDDINGS", "occurrences"], 2),
    ("--with-symmetries", ["None", "none", "Backward", "backward", "BACKWARD", "Forward", "forward", "true",
                           "False"], 5),
    ("--truncate", ["1", "2", "3", "4", "5", "6", "8"], 3),
    ("--max-size-for-species", ["2", "3", "5"], 1),
    ("--csv-separator", [",", ";", " ", "\t", ""], 1),
    ("-l", ["0", "1", "2.5", "10", "1e3"], 1),
    ("-p", ["0.01", "0.1", "1", "0.25"], 1),
    ("-initial", ["0", "1", "0.5"], 1),
    ("--initial-step", ["1e-5", "0.001", "0.1"], 1),
    ("--max-step", ["0.02", "1", "0.5"], 1),
    ("--relative-tolerance", ["0.001", "1e-6"], 1),
    ("--absolute-tolerance", ["0.001", "1e-9"], 1),
]
KADE_BOOLS = [
    ("show-reactions", 2), ("smash-reactions", 3), ("compute-jacobian", 3), ("nonnegative", 2),
    ("show-time-advance", 1), ("constant-propagation", 2), ("propagate-constants", 1), ("print-efficiency", 1),
    ("show-symmetries", 3), ("views-domain", 1), ("double-bonds-domain", 1), ("site-across-bonds-domain", 1),
    ("debug", 1),
]
KADE_STRINGS = [
    ("-d", ["outd", "o/p", "."], 2),
    ("--output", ["pre", "x/y"], 1),
    ("--output-plot", ["plot.csv", "p"], 1),
    ("--octave-output", ["oct.m", "o.txt"], 1),
    ("--matlab-output", ["mat.m"], 1),
    ("--mathematica-output", ["m.nb"], 1),
    ("--maple-output", ["m.mws"], 1),
    ("--sbml-output", ["s.xml"], 1),
    ("--dotnet-output", ["n.net"], 1),
]


def kade_gen_options(r, syntax):
    """A random KaDE command line (without the model file). Random models
    often have infinite networks: most runs are truncated."""
    o = []
    n = wchoice(r, [(1, 0), (3, 1), (4, 2), (3, 3), (2, 4), (1, 6)])
    for _ in range(n):
        flag, vals, _w = wchoice(r, [(c[2], c) for c in KADE_CHOICES])
        o += [flag, r.choice(vals)]
    n = wchoice(r, [(2, 0), (4, 1), (3, 2), (1, 4)])
    for _ in range(n):
        b = wchoice(r, [(w, b) for b, w in KADE_BOOLS])
        o.append(("--no-" if r.random() < 0.3 else "--") + b)
    if r.random() < 0.2:
        flag, vals, _w = wchoice(r, [(c[2], c) for c in KADE_STRINGS])
        o += [flag, r.choice(vals)]
    if r.random() < 0.02:
        o.append("--void")
    o += ["-syntax", r.choice({"3": ["3", "V3", "v3"], "4": ["4", "V4", "v4"]}[syntax])]
    groups = []
    i = 0
    while i < len(o):
        if i + 1 < len(o) and (not o[i + 1].startswith("-") or o[i] in ("-l", "-p", "-initial")):
            groups.append(o[i:i + 2])
            i += 2
        else:
            groups.append([o[i]])
            i += 1
    if r.random() < 0.5:
        r.shuffle(groups)
    o = [x for g in groups for x in g]
    # bound the network unless the draw already did (last option wins)
    if "--truncate" not in o and "--max-size-for-species" not in o and r.random() < 0.7:
        o += ["--truncate", r.choice(["2", "3", "4", "5", "6"])]
    return o


class KadeEnv:
    def __init__(self, out, timeout, recopy=False):
        self.out = os.path.abspath(out)
        self.timeout = timeout
        os.makedirs(self.out, exist_ok=True)
        ob = os.environ.get("OCAMLBIN", os.path.join(ROOT, "_build/install/default/bin"))
        rb = os.environ.get("RUSTBIN", os.path.join(ROOT, "rust/target/release"))
        self.bins = {}
        for side, d, tool in (("ocaml", ob, "KaDE"), ("rust", rb, "KaDE"), ("kasa", ob, "KaSa")):
            p = os.path.join(self.out, ".bin-kade-" + side)
            if not os.path.exists(p) or recopy or os.environ.get("KAFUZZ_RECOPY"):
                shutil.copy(os.path.realpath(os.path.join(d, tool)), p + ".tmp")
                os.replace(p + ".tmp", p)
            self.bins[side] = p
        base = os.environ.get("KAFUZZ_WORK") or os.environ.get("TMPDIR") or self.out
        os.makedirs(base, exist_ok=True)
        self.work = tempfile.mkdtemp(prefix="kafuzz-kade.", dir=base)


def _kdc():
    sys.path.insert(0, os.path.join(ROOT, "dev", "oracle"))
    import kade_compare  # noqa: E402
    return kade_compare


def kade_compare_run(env, w, opts):
    kc = _kdc()
    res = {"opts": opts}
    so = kasa_run_side(env, w, "ocaml", opts)
    if so[0] in ("timeout", "oom"):
        res.update(verdict="skip", reason="OCaml " + so[0])
        return res
    sr = kasa_run_side(env, w, "rust", opts)
    res["status"] = so[0]
    items = kc.diff_items((os.path.join(w, "ocaml"), so[0], so[1], so[2]),
                          (os.path.join(w, "rust"), sr[0], sr[1], sr[2]))
    kinds = [x[0] for x in items]
    res["verdict"] = "DIFF" if kinds else "identical"
    res["kinds"] = kinds
    reruns = {}

    def rerun(binary):
        """the masked artifacts of a run of another KaDE (a patched OCaml
        oracle, for known_diffs hooks such as UB-142) on this run, in the
        same setup (w/rerunN, ../model.ka, the same options), as
        kade_compare.py's: {"exit": .., "stdout": .., "stderr": .., "file P": ..}"""
        if binary not in reruns:
            side = "rerun%d" % len(reruns)
            st, out, err = kasa_run_side(env, w, side, opts, binary)
            arts = {"exit": str(st).encode(), "stdout": kc.mask(out), "stderr": kc.mask(err)}
            for p, b in kc.produced(os.path.join(w, side)).items():
                arts["file " + p] = kc.mask(b)
            reruns[binary] = arts
        return reruns[binary]

    ctx = {"opts": opts, "workdir": w, "mask": kc.mask, "rerun": rerun,
           "ocaml_run": so[1] + b"\n" + so[2], "rust_run": sr[1] + b"\n" + sr[2]}
    if KD and kinds:
        known, bad = KD.explain_all("kafuzz-kade", os.path.basename(w), items, ctx)
        if bad and any(a.get("exit") == b"timeout" for a in reruns.values()):
            # as kade_compare.py: the expected artifacts are a patched OCaml
            # KaDE's (a known_diffs hook, e.g. UB-143: the unpatched OCaml
            # crashed at once) and that run timed out, so they are unknown
            res.update(verdict="skip", reason="patched OCaml timeout (%s)" % ", ".join(sorted({u for _, u in known}) or ["hook"]))
        elif known and not bad:
            res.update(verdict="known", known=known)
        return res
    return explain_known(res, "kafuzz-kade", os.path.basename(w), items, ctx)


def kade_ocaml_syntax(env, w):
    """4 when OCaml KaSa parses w/model.ka in syntax 4, else 3"""
    d = os.path.join(w, "syn")
    os.makedirs(d, exist_ok=True)
    cmd = [env.bins["kasa"], "../model.ka", "--reset-all", "--compute-contact-map", "-syntax", "4"]
    try:
        p = subprocess.run(cmd, cwd=d, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                           stdin=subprocess.DEVNULL, timeout=60, start_new_session=True)
        st = p.returncode
    except subprocess.TimeoutExpired:
        st = 0
    shutil.rmtree(d, ignore_errors=True)
    return "3" if st == 3 else "4"


def kade_run_case(env, case, corpus, runs):
    text, syn, origin, feat = make_case(case, corpus)
    w0 = os.path.join(env.work, "case%d" % case)
    shutil.rmtree(w0, ignore_errors=True)
    os.makedirs(w0)
    with open(os.path.join(w0, "model.ka"), "wb") as f:
        f.write(text.encode("latin-1"))
    if syn is None:
        syn = kade_ocaml_syntax(env, w0)
    syn = str(syn)
    r = random.Random("kade-case-%d" % case)
    c = {"case": case, "origin": origin, "syntax": syn, "features": dict(feat), "runs": []}
    for k in range(runs):
        opts = kade_gen_options(r, syn)
        w = os.path.join(w0, "run%d" % k)
        os.makedirs(w)
        shutil.copy(os.path.join(w0, "model.ka"), os.path.join(w, "model.ka"))
        res = kade_compare_run(env, w, opts)
        res["run"] = k
        if res["verdict"] == "DIFF":
            dd = os.path.join(env.out, "divergences", "case%d" % case, "run%d" % k)
            shutil.rmtree(dd, ignore_errors=True)
            shutil.copytree(w, dd, symlinks=True)
            with open(os.path.join(dd, "cmd.json"), "w") as f:
                json.dump({"opts": opts, "kinds": res["kinds"]}, f)
        c["runs"].append(res)
    shutil.rmtree(w0, ignore_errors=True)
    return c


def kade_minimise(env, run_dir):
    cmd = json.load(open(os.path.join(run_dir, "cmd.json")))
    lines = open(os.path.join(run_dir, "model.ka"), "rb").read().decode("latin-1").split("\n")
    kinds0 = set(k for k in cmd["kinds"] if not k.startswith("file "))

    def test(ls):
        w = tempfile.mkdtemp(prefix="min-", dir=env.work)
        with open(os.path.join(w, "model.ka"), "wb") as f:
            f.write("\n".join(ls).encode("latin-1"))
        res = kade_compare_run(env, w, cmd["opts"])
        shutil.rmtree(w, ignore_errors=True)
        if res["verdict"] != "DIFF":
            return False
        k = set(x for x in res["kinds"] if not x.startswith("file "))
        return bool(k & kinds0) or (not kinds0)
    m = ddmin(lines, test)
    with open(os.path.join(run_dir, "min.ka"), "wb") as f:
        f.write("\n".join(m).encode("latin-1"))
    return os.path.join(run_dir, "min.ka")


def cmd_kade(args):
    import argparse
    ap = argparse.ArgumentParser(prog="kafuzz.py kade")
    ap.add_argument("--out", required=True)
    ap.add_argument("--budget", type=float, default=600, help="seconds")
    ap.add_argument("--jobs", type=int, default=default_jobs())
    ap.add_argument("--seed0", type=int, default=0)
    ap.add_argument("--cases", type=int, default=None)
    ap.add_argument("--runs", type=int, default=3, help="option sets per model")
    ap.add_argument("--corpus-ratio", type=float, default=0.2)
    ap.add_argument("--timeout", type=float, default=60)
    ap.add_argument("--no-minimise", action="store_true")
    a = ap.parse_args(args)
    global CORPUS_RATIO
    CORPUS_RATIO = a.corpus_ratio
    env = KadeEnv(a.out, a.timeout, recopy=True)
    corpus = corpus_files() if a.corpus_ratio > 0 else []
    t0 = time.time()
    resf = open(os.path.join(env.out, "results.jsonl"), "a")
    case = a.seed0
    last = case + a.cases if a.cases else None
    done = 0
    with ThreadPoolExecutor(a.jobs) as ex:
        pending = set()

        def submit():
            nonlocal case
            if time.time() - t0 > a.budget or (last is not None and case >= last):
                return False
            pending.add(ex.submit(kade_run_case, env, case, corpus, a.runs))
            case += 1
            return True
        for _ in range(a.jobs * 2):
            if not submit():
                break
        while pending:
            fut = next(as_completed(pending))
            pending.discard(fut)
            try:
                c = fut.result()
            except Exception as e:  # keep fuzzing; record the driver error
                c = {"case": -1, "origin": "driver", "features": {}, "runs": [], "skip": "driver error: %r" % e}
            resf.write(json.dumps(c) + "\n")
            resf.flush()
            done += 1
            if any(r["verdict"] == "DIFF" for r in c["runs"]):
                print("DIVERGENCE case%d" % c["case"], flush=True)
            if done % 200 == 0:
                print("%d cases, %.0f s" % (done, time.time() - t0), flush=True)
            submit()
    resf.close()
    with open(os.path.join(env.out, "wall.txt"), "w") as f:
        f.write("%.0f\n" % (time.time() - t0))
    divdir = os.path.join(env.out, "divergences")
    if not a.no_minimise and os.path.isdir(divdir):
        runs = [os.path.join(divdir, c, r) for c in sorted(os.listdir(divdir))
                for r in sorted(os.listdir(os.path.join(divdir, c)))
                if not os.path.exists(os.path.join(divdir, c, r, "min.ka"))]
        with ThreadPoolExecutor(a.jobs) as ex:
            for m in ex.map(lambda d: kade_minimise(env, d), runs):
                print("minimised:", m, flush=True)
    shutil.rmtree(env.work, ignore_errors=True)
    txt, ndiff = kasa_summarise(env.out, time.time() - t0)
    txt = txt.replace("kafuzz kasa summary", "kafuzz kade summary")
    with open(os.path.join(env.out, "summary.txt"), "w") as f:
        f.write(txt)
    print(txt)
    return 1 if ndiff else 0


def cmd_kade_recheck(d):
    d = os.path.abspath(d)
    env = KadeEnv(os.environ.get("KAFUZZ_OUT") or d, float(os.environ.get("KAFUZZ_TIMEOUT", "60")))
    bad = 0
    dd = os.path.join(d, "divergences")
    for case in sorted(os.listdir(dd)) if os.path.isdir(dd) else []:
        for run in sorted(os.listdir(os.path.join(dd, case))):
            rd = os.path.join(dd, case, run)
            cmd = json.load(open(os.path.join(rd, "cmd.json")))
            w = os.path.join(env.work, case, run)
            os.makedirs(w)
            shutil.copy(os.path.join(rd, "model.ka"), os.path.join(w, "model.ka"))
            res = kade_compare_run(env, w, cmd["opts"])
            print(case, run, res["verdict"], res.get("kinds", res.get("reason", "")), flush=True)
            bad += res["verdict"] == "DIFF"
    shutil.rmtree(env.work, ignore_errors=True)
    return 1 if bad else 0


def main(argv):
    if len(argv) < 2:
        print(__doc__)
        return 2
    c = argv[1]
    install_handlers()
    if c == "gen":
        syn = int(argv[argv.index("--syntax") + 1]) if "--syntax" in argv else None
        text, syn, feat = generate(int(argv[2]), syn)
        sys.stdout.write(text)
        return 0
    if c == "run":
        return cmd_run(argv[2:])
    if c == "kasa":
        return cmd_kasa(argv[2:])
    if c == "kasa-recheck":
        return cmd_kasa_recheck(argv[2])
    if c == "kade":
        return cmd_kade(argv[2:])
    if c == "kade-recheck":
        return cmd_kade_recheck(argv[2])
    if c == "kade-minimise":
        out = os.environ.get("KAFUZZ_OUT") or os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(argv[2]))))
        print(kade_minimise(KadeEnv(out, float(os.environ.get("KAFUZZ_TIMEOUT", "60"))), os.path.abspath(argv[2])))
        return 0
    if c == "kasa-minimise":
        out = os.environ.get("KAFUZZ_OUT") or os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(argv[2]))))
        print(kasa_minimise(KasaEnv(out, float(os.environ.get("KAFUZZ_TIMEOUT", "120"))), os.path.abspath(argv[2])))
        return 0
    if c == "check":
        return cmd_check(argv[2:])
    if c == "minimise":
        out = os.environ.get("KAFUZZ_OUT") or os.path.dirname(os.path.dirname(os.path.abspath(argv[2])))
        env = Env(out)
        print(minimise(env, os.path.abspath(argv[2]), argv[3] if len(argv) > 3 else None))
        return 0
    if c == "recheck":
        # rerun every diverging run of DIR/divergences with the current
        # script and the binaries of OCAMLBIN/RUSTBIN (KAFUZZ_RECOPY=1)
        d = os.path.abspath(argv[2])
        env = Env(os.environ.get("KAFUZZ_OUT") or d)
        bad = 0
        for case in sorted(os.listdir(os.path.join(d, "divergences"))):
            cd = os.path.join(d, "divergences", case)
            for run in sorted(x for x in os.listdir(cd) if x.startswith("run")):
                cmd = json.load(open(os.path.join(cd, run, "cmd.json")))
                w = os.path.join(env.out, "recheck", case, run)
                shutil.rmtree(w, ignore_errors=True)
                os.makedirs(w)
                shutil.copy(os.path.join(cd, "model.ka"), os.path.join(w, "model.ka"))
                res = compare_run(env, w, cmd["opts"])
                print(case, run, res["verdict"], res.get("kinds", ""), flush=True)
                bad += res["verdict"] == "DIFF"
        return 1 if bad else 0
    if c == "merge":
        # merge shards (e.g. one per batch job): kafuzz.py merge OUT SHARD...
        out = os.path.abspath(argv[2])
        os.makedirs(os.path.join(out, "divergences"), exist_ok=True)
        wall = 0.0
        with open(os.path.join(out, "results.jsonl"), "w") as dst:
            for sh in argv[3:]:
                p = os.path.join(sh, "results.jsonl")
                if os.path.exists(p):
                    dst.write(open(p).read())
                try:
                    wall = max(wall, float(open(os.path.join(sh, "wall.txt")).read()))
                except (OSError, ValueError):
                    pass
                dd = os.path.join(sh, "divergences")
                for case in (sorted(os.listdir(dd)) if os.path.isdir(dd) else []):
                    shutil.copytree(os.path.join(dd, case), os.path.join(out, "divergences", case),
                                    symlinks=True, dirs_exist_ok=True)
        txt, _ = summarise(out, wall or None)
        print(txt)
        return 0
    if c == "stats":
        txt, _ = summarise(argv[2])
        print(txt)
        return 0
    print(__doc__)
    return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv))
