"""UB-152 (KappaSwitchman and an agent whose exec failed): the expected Rust
artifact of agents_cli_compare's missing-agent cases (dir:AGENTS).

OCaml notices the failed exec of an agent only when Lwt's event loop handles
its SIGCHLD, racing with the first requests: a request may be answered,
refused, kill the switchman with SIGPIPE, or never be answered. The fixed
switchman (Rust) knows at once that the exec failed, so the agents are not
all running and every KaMoHa request is refused with "kamoha agent has
died" (kappaswitchman_agents_client.ml's own answer), the switchman exits 0
at the end of its input and prints nothing on stderr. The gate passes its
input (ctx["input"]); the expected artifact is computed from the request ids
of that input. A request that is not a KaMoHa directive explains nothing.
"""
import json

D = b'\x1e'
KAMOHA = ('FileCatalog', 'FileCreate', 'FileGet', 'FileMove', 'FileUpdate', 'FileDelete', 'ProjectParse',
          'ProjectOverwrite')


def expected(ocaml, ctx):
    art = ctx.get('artifact')
    if art == 'stderr':
        return b''
    if art == 'exit':
        return b'0'
    if art != 'stdout' or ctx.get('input') is None:
        return None
    out = b''
    for m in ctx['input'].split(D):
        if not m:
            continue
        try:
            msg_id, req = json.loads(m)
        except ValueError:
            return None
        if not isinstance(msg_id, int) or not req or req[0] not in KAMOHA:
            return None
        out += b'[%d,["Error",[{"severity":"error","text":"kamoha agent has died"}],400]]' % msg_id + D
    return out


