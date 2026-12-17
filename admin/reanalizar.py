#!/usr/bin/env python3
"""Vuelve a descargar de Valve las demos de tus partidas guardadas y las analiza otra vez con la versión
instalada (recorridos completos, mallas nuevas…). Guarda copia de lo anterior en respaldo/reanalisis-<fecha>/.
Valve borra las demos pasadas unas semanas: las que ya no estén se dejan como estaban.
Uso: reanalizar.py [carpeta_temporal]"""
import datetime, json, os, re, shutil, subprocess, sys, tempfile, urllib.request, zlib, bz2

BASE = os.path.expanduser("~/.local/share/cs2-coach")
M = os.path.join(BASE, "matches")
BIN = os.path.expanduser("~/.local/bin/cs2coach")
tmp = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="cs2c-")
os.makedirs(tmp, exist_ok=True)
resp = os.path.join(BASE, "respaldo", "reanalisis-" + datetime.datetime.now().strftime("%Y%m%d-%H%M"))
os.makedirs(resp, exist_ok=True)

ok = falta = error = 0
for f in sorted(os.listdir(M)):
    if not f.endswith(".json"):
        continue
    nombre = f[:-5]
    g = re.fullmatch(r"match730_(\d+)_(\d+)_(\d+)", nombre)
    if not g:
        print(f"· {nombre}: no es una partida de Valve, se deja igual", flush=True)
        continue
    url = f"http://replay{g[3]}.valve.net/730/{g[1]}_{g[2]}.dem.bz2"
    dem = os.path.join(tmp, nombre + ".dem")
    try:
        with urllib.request.urlopen(url, timeout=120) as r, open(dem, "wb") as out:
            d = bz2.BZ2Decompressor()
            while chunk := r.read(1 << 20):
                out.write(d.decompress(chunk))
    except Exception as e:
        print(f"· {nombre}: Valve ya no la tiene ({e}), se deja igual", flush=True)
        falta += 1
        if os.path.exists(dem): os.remove(dem)
        continue
    p = subprocess.run(["nice", "-n", "19", BIN, "--analizar", dem], capture_output=True)
    os.remove(dem)
    try:
        nuevo = json.loads(p.stdout)
    except Exception:
        print(f"· {nombre}: error al analizar: {p.stderr.decode()[-300:]}", flush=True)
        error += 1
        continue
    j = os.path.join(M, f)
    viejo = json.load(open(j))
    for ext in (".json", ".mapa"):
        if os.path.exists(os.path.join(M, nombre + ext)):
            shutil.copy2(os.path.join(M, nombre + ext), resp)
    nuevo["fecha"] = viejo.get("fecha", nuevo.get("fecha"))
    if isinstance(nuevo.get("rc"), dict):
        nuevo["rc"].pop("tr", None)          # los recorridos de la base común ya se subieron con la partida
    mapa = nuevo.pop("mapa2d", None)
    if mapa is not None:
        c = zlib.compressobj(9, zlib.DEFLATED, -15)
        open(os.path.join(M, nombre + ".mapa"), "wb").write(c.compress(json.dumps(mapa, separators=(",", ":")).encode()) + c.flush())
    json.dump(nuevo, open(j, "w"), separators=(",", ":"))
    ok += 1
    print(f"✓ {nombre} ({nuevo.get('map')}, {len(mapa['rondas']) if mapa else 0} rondas)", flush=True)

print(f"\nHecho: {ok} reanalizadas, {falta} ya no están en Valve, {error} con error. Copia de lo anterior en {resp}")
