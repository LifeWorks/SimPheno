#!/usr/bin/env python3
"""Load models through kappy + KappaSwitchman so that the SimulationLoad
requests (with the ASTs made by KaMoHa) are recorded by the KaSimAgent
recording wrapper.

usage: collect.py BIN_DIR CORPUS_DIR MODEL.ka...
(BIN_DIR: KappaSwitchman, KaMoHa and the recording KaSimAgent wrapper)
"""
import os, sys
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, '..', '..', '..'))
import kappy

bindir, corpus = sys.argv[1], sys.argv[2]
for f in sys.argv[3:]:
    name = os.path.relpath(os.path.abspath(f)).replace('/', '__')
    os.environ['KASIMAGENT_REC'] = os.path.join(corpus, name)
    k = kappy.KappaStd(kappa_bin_path=bindir)
    try:
        k.add_model_file(f)
        k.project_parse()
        print('ok', f)
    except Exception as e:
        print('parse-error', f, str(e)[:100])
    k.shutdown()
