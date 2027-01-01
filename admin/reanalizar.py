#!/usr/bin/env python3
"""Vuelve a descargar de Valve las demos de tus partidas guardadas y las analiza otra vez con la versión
instalada (recorridos completos, mallas nuevas…). Guarda copia de lo anterior en respaldo/reanalisis-<fecha>/.
Valve borra las demos pasadas unas semanas: las que ya no estén se dejan como estaban.
Uso: reanalizar.py [carpeta_temporal]"""
import concurrent.futures, datetime, json, os, re, shutil, subprocess, sys, tempfile, urllib.request, zlib, bz2

BASE = os.path.expanduser("~/.local/share/cs2-coach")
M = os.path.join(BASE, "matches")
BIN = os.path.expanduser("~/.local/bin/cs2coach")
tmp = sys.argv[1] if len(sys.argv) > 1 else tempfile.mkdtemp(prefix="cs2c-")
os.makedirs(tmp, exist_ok=True)
resp = os.path.join(BASE, "respaldo", "reanalisis-" + datetime.datetime.now().strftime("%Y%m%d-%H%M"))
os.makedirs(resp, exist_ok=True)

def una(f):
    if not f.endswith(".json"):
        return None
    nombre = f[:-5]
    g = re.fullmatch(r"match730_(\d+)_(\d+)_(\d+)", nombre)
    if not g:
        print(f"· {nombre}: no es una partida de Valve, se deja igual", flush=True)
        return None
    url = f"http://replay{g[3]}.valve.net/730/{g[1]}_{g[2]}.dem.bz2"
    dem = os.path.join(tmp, nombre + ".dem")
    try:
        with urllib.request.urlopen(url, timeout=120) as r, open(dem, "wb") as out:
            d = bz2.BZ2Decompressor()
            while chunk := r.read(1 << 20):
                out.write(d.decompress(chunk))
    except Exception as e:
        print(f"· {nombre}: Valve ya no la tiene ({e}), se deja igual", flush=True)
        if os.path.exists(dem): os.remove(dem)
        return "falta"
    p = subprocess.run(["nice", "-n", "19", BIN, "--analizar", dem], capture_output=True)
    os.remove(dem)
    try:
        nuevo = json.loads(p.stdout)
    except Exception:
        print(f"· {nombre}: error al analizar: {p.stderr.decode()[-300:]}", flush=True)
        return "error"
    j = os.path.join(M, f)
    viejo = json.load(open(j))
    for ext in (".json", ".mapa", ".tray"):
        if os.path.exists(os.path.join(M, nombre + ext)):
            shutil.copy2(os.path.join(M, nombre + ext), resp)
    nuevo["fecha"] = viejo.get("fecha", nuevo.get("fecha"))
    if isinstance(nuevo.get("rc"), dict):
        tr = nuevo["rc"].pop("tr", None)     # recorridos precisos: se guardan en el PC, como hace la app
        if tr:
            open(os.path.join(M, nombre + ".tray"), "wb").write(bytes.fromhex(tr))
    mapa = nuevo.pop("mapa2d", None)
    if mapa is not None:
        c = zlib.compressobj(9, zlib.DEFLATED, -15)
        open(os.path.join(M, nombre + ".mapa"), "wb").write(c.compress(json.dumps(mapa, separators=(",", ":")).encode()) + c.flush())
    json.dump(nuevo, open(j, "w"), separators=(",", ":"))
    print(f"✓ {nombre} ({nuevo.get('map')}, {len(mapa['rondas']) if mapa else 0} rondas)", flush=True)
    return "ok"


# varias a la vez: casi todo el tiempo es descarga (cada análisis ocupa alrededor de 1 GB de memoria)
with concurrent.futures.ThreadPoolExecutor(4) as ex:
    res = list(ex.map(una, sorted(os.listdir(M))))
ok, falta, error = (res.count(k) for k in ("ok", "falta", "error"))

print(f"\nHecho: {ok} reanalizadas, {falta} ya no están en Valve, {error} con error. Copia de lo anterior en {resp}")
