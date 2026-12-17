#!/usr/bin/env python3
"""Write kafuzz random models for the KaSa gates (Phase 8).

    python3 -I dev/oracle/kasa_fuzz_models.py SEED0 N OUTDIR

writes OUTDIR/case<SEED>.ka for SEED in SEED0 .. SEED0+N-1 (the model of
`kafuzz.py gen SEED`, in the syntax kafuzz picks for the seed) and appends
one line "SYNTAX<TAB>PATH" per model to OUTDIR/models.txt (the list format
of kasa_compare.sh --models and of the kappa-kasa oracle_frontend test,
KAPPA_KASA_MODELS).
"""
import os
import sys

sys.path.insert(0, os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "fuzz"))
import kafuzz  # noqa: E402


def main(argv):
    seed0, n, out = int(argv[1]), int(argv[2]), os.path.abspath(argv[3])
    os.makedirs(out, exist_ok=True)
    with open(os.path.join(out, "models.txt"), "a") as idx:
        for s in range(seed0, seed0 + n):
            text, syn, _feat = kafuzz.generate(s, None)
            p = os.path.join(out, "case%d.ka" % s)
            with open(p, "w") as f:
                f.write(text)
            idx.write("%s\t%s\n" % (syn, p))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
