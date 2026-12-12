import sys, json, base64, zipfile, io, difflib
a, b = sys.argv[1], sys.argv[2]
def zips(p):
    out = []
    for line in open(p, 'rb').read().split(b'\n'):
        if b'SimulationOutputsZip' in line[:80]:
            try:
                j = json.loads(line)
                out.append(zipfile.ZipFile(io.BytesIO(base64.b64decode(j['data'][1][1]))))
            except Exception as e:
                out.append(None)
    return out
for za, zb in zip(zips(a), zips(b)):
    if za is None or zb is None: continue
    na, nb = za.namelist(), zb.namelist()
    if na != nb: print('names', na, nb)
    for n in na:
        if n in nb:
            x, y = za.read(n), zb.read(n)
            if x != y:
                print('== entry', n)
                for l in list(difflib.unified_diff(x.decode('latin1').splitlines(), y.decode('latin1').splitlines(), lineterm=''))[:20]: print(l)
                break
