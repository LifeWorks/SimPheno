#!/usr/bin/env python3
"""Random Kappa models with symmetric sites, for the symmetries gates
(Phase 8d): agents whose sites share states and partners, rules closed
(or almost closed) under site permutations, rates that do or do not
respect the symmetries, initial states and observables that may break
them.

    python3 -I dev/oracle/kasa_symmetries_models.py SEED0 N OUTDIR

writes OUTDIR/sym<SEED>.ka for SEED in SEED0 .. SEED0+N-1 and appends
"SYNTAX<TAB>PATH" lines to OUTDIR/models.txt (the kasa_compare.py
--models format). Deterministic from the seed.
"""
import itertools
import os
import random
import sys

STATES = ["u", "p", "q"]


class Gen:
    def __init__(self, seed):
        self.r = random.Random(seed * 7919 + 17)
        r = self.r
        self.syntax = "3" if r.random() < 0.15 else "4"
        self.agents = []  # (name, [site names], {site: states}, [groups of symmetric sites])
        n_agents = r.choice([1, 1, 2, 2, 3])
        for k in range(n_agents):
            name = "ABCDE"[k]
            nsym = r.choice([2, 2, 3, 3, 4])
            nother = r.choice([0, 0, 1, 2])
            sym = ["s%d" % i for i in range(nsym)]
            other = ["o%d" % i for i in range(nother)]
            states = {}
            st = STATES[: r.choice([0, 2, 2, 3])]
            for s in sym:
                states[s] = list(st)
            for s in other:
                states[s] = STATES[: r.choice([0, 2, 3])]
                if r.random() < 0.3:
                    # break the symmetry with a different state set
                    pass
            groups = [sym]
            if nsym >= 4 and r.random() < 0.5:
                groups = [sym[:2], sym[2:]]
            if r.random() < 0.2 and nother:
                # a symmetric site with a different state set
                states[sym[-1]] = STATES[: max(0, len(st) - 1)] if st else ["u", "p"]
            self.agents.append((name, sym + other, states, groups))
        # bond types: pairs of (agent, site) that may bind
        self.bonds = []
        ports = [(a[0], s) for a in self.agents for s in a[1]]
        nb = r.choice([0, 1, 2, 3, 4])
        for _ in range(nb):
            x, y = r.choice(ports), r.choice(ports)
            self.bonds.append((x, y))
        # close the bond types under the symmetric groups (mostly)
        closed = []
        for (x, y) in self.bonds:
            closed.append((x, y))
            for (gx, gy) in itertools.product(self.images(x), self.images(y)):
                closed.append((gx, gy))
        if ports and r.random() < 0.2:
            # an asymmetric bond type
            closed.append((r.choice(ports), r.choice(ports)))
        seen = set()
        self.bonds = []
        for (x, y) in closed:
            k = tuple(sorted([x, y]))
            if k not in seen:
                seen.add(k)
                self.bonds.append((x, y))

    def agent(self, name):
        for a in self.agents:
            if a[0] == name:
                return a
        raise KeyError(name)

    def images(self, port):
        name, s = port
        for g in self.agent(name)[3]:
            if s in g:
                return [(name, t) for t in g]
        return [port]

    def partners(self, port):
        out = []
        for (x, y) in self.bonds:
            if x == port:
                out.append(y)
            if y == port:
                out.append(x)
        return out

    def sig(self):
        lines = []
        for (name, sites, states, _) in self.agents:
            parts = []
            for s in sites:
                st = states[s]
                p = self.partners((name, s))
                if self.syntax == "4":
                    t = s
                    if st:
                        t += "{" + " ".join(st) + "}"
                    if p:
                        t += "[" + " ".join("%s.%s" % (ps, pa) for (pa, ps) in p) + "]"
                    parts.append(t)
                else:
                    t = s + "".join("~" + x for x in st)
                    parts.append(t)
            sep = " " if self.syntax == "4" else ","
            lines.append("%%agent: %s(%s)" % (name, sep.join(parts)))
        return lines

    # a rule is a list of agents, each {site: (state_l, state_r, link_l, link_r)}
    def site_text(self, s, st, lk):
        if self.syntax == "4":
            t = s
            if st is not None:
                t += "{%s}" % st
            if lk is not None:
                t += "[%s]" % lk
            return t
        t = s
        if st is not None:
            t += "~" + st
        if lk is not None:
            t += {".": "", "_": "!_", "#": "?"}.get(lk, "!" + lk)
        return t

    def render4(self, agents):
        out = []
        for (name, sites) in agents:
            parts = []
            for s, (sl, sr, ll, lr) in sites.items():
                st = None if sl is None and sr is None else (sl if sl == sr else "%s/%s" % (sl or "#", sr))
                lk = None if ll is None and lr is None else (ll if ll == lr else "%s/%s" % (ll or "#", lr))
                parts.append(self.site_text(s, st, lk))
            out.append("%s(%s)" % (name, " ".join(parts)))
        return ", ".join(out)

    def render3(self, agents, side):
        out = []
        for (name, sites) in agents:
            parts = []
            for s, (sl, sr, ll, lr) in sites.items():
                st = sl if side == 0 else sr
                lk = ll if side == 0 else lr
                parts.append(self.site_text(s, st, lk))
            out.append("%s(%s)" % (name, ",".join(parts)))
        return ",".join(out)

    def rule_text(self, agents, rate, rev=None):
        if self.syntax == "4":
            body = self.render4(agents)
            return body + " @ " + rate if rev is None else body + " @ %s, %s" % (rate, rev)
        lhs, rhs = self.render3(agents, 0), self.render3(agents, 1)
        arrow = " -> " if rev is None else " <-> "
        return lhs + arrow + rhs + " @ " + (rate if rev is None else "%s, %s" % (rate, rev))

    def random_rule(self):
        r = self.r
        kind = r.choice(["mod", "mod", "bind", "unbind", "ctx"])
        a = r.choice(self.agents)
        name, sites, states, _ = a
        agents = [(name, {})]
        stsites = [s for s in sites if len(states[s]) >= 2]
        if kind in ("mod", "ctx") or not self.bonds:
            if not stsites:
                return None
            s = r.choice(stsites)
            x, y = r.sample(states[s], 2)
            agents[0][1][s] = (x, y, None, None)
            if kind == "ctx" or r.random() < 0.4:
                others = [t for t in stsites if t != s]
                if others:
                    t = r.choice(others)
                    v = r.choice(states[t])
                    agents[0][1][t] = (v, v, None, None)
            if r.random() < 0.3:
                fs = [t for t in sites if t not in agents[0][1] and self.partners((name, t))]
                if fs:
                    t = r.choice(fs)
                    lk = r.choice([".", "_", "."])
                    agents[0][1][t] = (None, None, lk, lk)
            return agents
        (x, y) = r.choice(self.bonds)
        if x[0] == y[0] and x[1] == y[1]:
            return None
        if kind == "bind":
            if x[0] == y[0] and r.random() < 0.5:
                # intra-agent bond
                return [(x[0], {x[1]: (None, None, ".", "1"), y[1]: (None, None, ".", "1")})] if x[1] != y[1] else None
            return [(x[0], {x[1]: (None, None, ".", "1")}), (y[0], {y[1]: (None, None, ".", "1")})]
        return [(x[0], {x[1]: (None, None, "1", ".")}), (y[0], {y[1]: (None, None, "1", ".")})]

    def permute(self, agents, which):
        """the image of a rule under a transposition of symmetric sites in
        one agent of the rule"""
        r = self.r
        k = r.randrange(len(agents))
        name, sites = agents[k]
        groups = [g for g in self.agent(name)[3] if len(g) >= 2]
        if not groups:
            return None
        g = r.choice(groups)
        s1, s2 = r.sample(g, 2)
        new = dict()
        for s, v in sites.items():
            t = s2 if s == s1 else s1 if s == s2 else s
            new[t] = v
        out = list(agents)
        out[k] = (name, new)
        # the bonds of the image must be declared
        ends = [(n, s) for (n, st) in out for s, v in st.items() if v[2] == "1" or v[3] == "1"]
        if len(ends) == 2 and ends[1] not in self.partners(ends[0]):
            return None
        return out

    def rate(self):
        r = self.r
        return r.choice(["1", "2", "0.5", "'k'", "'k' * 2", "3 / 2", "'k' + 1", "2 * 'k'", "1.5", "|A()|"])

    def gen(self):
        r = self.r
        lines = self.sig()
        lines.append("%var: 'k' 2")
        rules = []
        for _ in range(r.randint(1, 5)):
            rule = self.random_rule()
            if rule is None:
                continue
            rate = self.rate()
            rules.append((rule, rate))
            # symmetrise
            if r.random() < 0.8:
                img = rule
                for _ in range(r.randint(1, 4)):
                    img = self.permute(img, None)
                    if img is None:
                        break
                    rr = rate if r.random() < 0.85 else self.rate()
                    rules.append((img, rr))
        for (rule, rate) in rules:
            if r.random() < 0.15 and self.syntax == "4":
                lines.append(self.rule_text(rule, rate, self.rate()))
            else:
                lines.append(self.rule_text(rule, rate))
        # initial states
        for (name, sites, states, _) in self.agents:
            if r.random() < 0.8:
                parts = []
                for s in sites:
                    if states[s] and r.random() < 0.7:
                        parts.append(self.site_text(s, r.choice(states[s]) if r.random() < 0.7 else states[s][0], None))
                sep = " " if self.syntax == "4" else ","
                lines.append("%%init: %d %s(%s)" % (r.randint(1, 100), name, sep.join(parts)))
        if self.bonds and r.random() < 0.4:
            (x, y) = r.choice(self.bonds)
            if x != y and x[0] != y[0]:
                if self.syntax == "4":
                    lines.append("%%init: 5 %s(%s[1]), %s(%s[1])" % (x[0], x[1], y[0], y[1]))
                else:
                    lines.append("%%init: 5 %s(%s!1),%s(%s!1)" % (x[0], x[1], y[0], y[1]))
        # observables
        for _ in range(r.randint(0, 3)):
            name, sites, states, _ = r.choice(self.agents)
            stsites = [s for s in sites if states[s]]
            if stsites:
                s = r.choice(stsites)
                lines.append("%%obs: 'o%d' |%s(%s)|" % (r.randrange(1000), name, self.site_text(s, r.choice(states[s]), None)))
        lines.append("%obs: 'all' |A()|")
        if r.random() < 0.2:
            lines.append("%token: t")
        return "\n".join(lines) + "\n"


def generate(seed):
    g = Gen(seed)
    return g.gen(), g.syntax


def main(argv):
    seed0, n, out = int(argv[1]), int(argv[2]), os.path.abspath(argv[3])
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "models.txt"), "a") as idx:
        for s in range(seed0, seed0 + n):
            text, syn = generate(s)
            p = os.path.join(out, "sym%d.ka" % s)
            with open(p, "w") as f:
                f.write(text)
            idx.write("%s\t%s\n" % (syn, p))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
