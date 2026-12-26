#!/usr/bin/env python3
"""LEGACY (Phase 12): replaced by rust/crates/kappa-yacc (cargo run -p kappa-yacc),
which makes the same modules from rust/crates/kappa-grammar/grammar/*.mly
without ocamlyacc. Kept until OCaml is removed (Phase 16).
"""
"""Read the %token declarations of an ocamlyacc grammar.

OCaml represents constant constructors as ints numbered in declaration order
and non-constant ones as blocks whose tag is numbered separately, also in
declaration order. Both the oracle token printer and the Rust token enum are
generated from this, so they cannot drift from the grammar.
"""
import re
import sys


def tokens(mly_path):
    text = open(mly_path).read()
    header = text.split("%%", 1)[0]
    const, block = [], []
    for line in header.splitlines():
        m = re.match(r"\s*%token\s*(<\s*([a-z_.]+)\s*>)?\s*(.*)$", line)
        if not m:
            continue
        names = m.group(3).split()
        if m.group(2):
            block += [(n, m.group(2)) for n in names]
        else:
            const += names
    return const, block


if __name__ == "__main__":
    c, b = tokens(sys.argv[1])
    print(len(c), c)
    print(len(b), b)
