#!/usr/bin/env python3
"""Drive a model through kappy (KappaStd) with requests of every kind, so
that the KappaSwitchman recording wrapper records the request stream.

usage: sw_scen.py BIN_DIR MODEL.ka
"""
import os, sys
here = os.path.dirname(os.path.abspath(__file__))
sys.path.insert(0, os.path.join(here, '..', '..', '..'))
import kappy

def t(f, *a):
    try:
        return f(*a)
    except Exception as e:
        return e

bindir, m = sys.argv[1], sys.argv[2]
k = kappy.KappaStd(kappa_bin_path=bindir)
t(k.add_model_file, m)
t(k.project_parse)
for f in (k.simulation_info, k.simulation_pause, k.simulation_snapshots, k.simulation_log_messages, k.simulation_delete):
    t(f)
t(k.simulation_start, kappy.SimulationParameter(1.0, '[E] > 1200', 11, True))
t(k.wait_for_simulation_stop, 60)
t(k.simulation_info)
t(k.simulation_plot)
t(k.simulation_plot, kappy.PlotLimit(offset=0))
t(k.simulation_plot, kappy.PlotLimit(points=3))
for i in ('$SNAPSHOT "s.ka"', '$SNAPSHOT "s.ka"', '$SNAPSHOT "d.dot"', '$PRINT "hi" > "f.txt"', '$PRINT "log ".[E]',
          '$DIN "x.json" [true]', 'nope', '$STOP'):
    t(k.simulation_intervention, i)
t(k.simulation_continue, '[E] > 2400')
t(k.wait_for_simulation_stop, 60)
t(k.simulation_intervention, '$DIN "x.json" [false]')
t(k.simulation_continue, 'bad (')
for f in (k.simulation_info, k.simulation_snapshots, k.simulation_DINs, k.simulation_info_file_line, k.simulation_log_messages):
    t(f)
t(k.simulation_snapshot, 's.ka'); t(k.simulation_snapshot, 'nope')
t(k.simulation_DIN, 'x.json'); t(k.simulation_DIN, 'nope')
t(k.simulation_file_line, 'f.txt'); t(k.simulation_file_line, 'nope')
t(k.simulation_start, kappy.SimulationParameter(1.0, '[E] > 10', 1, False))
t(k.simulation_delete)
t(k.simulation_start, kappy.SimulationParameter(0.5, '[T] > 2', 5, False))
t(k.wait_for_simulation_stop, 60)
t(k.simulation_plot)
t(k.simulation_delete)
k.shutdown()
print('done', m)
