#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: ajusta el modelo con toda la base comunitaria (comunidad.json) y publica
los parámetros (unos KB) en la tabla `recursos` como 'calibracion'. Las apps de todos la descargan."""
import json, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coach, community as c

com = json.load(open(os.path.join(c.BASE, "comunidad.json")))
matches = [{"players": {f"c{i}": {k: v for k, v in j.items() if v is not None} for i, j in enumerate(m["jugadores"])}} for m in com]
M = coach.Model(matches)
cal = {
    "version": 1, "n": M.n, "partidas": len(matches),
    "fit": M.fit, "pop": {k: list(v) for k, v in M.pop.items()},
    "ridge": None if not M.ridge else {"feats": M.ridge["feats"], "mu": list(map(float, M.ridge["mu"])),
                                        "sd": list(map(float, M.ridge["sd"])), "w": list(map(float, M.ridge["w"])), "y0": M.ridge["y0"]},
    "giro_med": M.giro_med, "giro_p75": M.giro_p75,
}
# percentiles: valor de cada métrica y Premier, sobre los jugadores con Premier conocido.
# "lo juegas como X" = el Premier que ocupa el mismo percentil que tu valor en esa métrica.
import numpy as np
PCT = list(range(0, 101, 5))
lab = [r for r in M.rows if r.get("premier") and r["premier"] >= 500]
cal["q_premier"] = [float(x) for x in np.percentile([r["premier"] for r in lab], PCT)]
cal["q"] = {}
for k, name, up, *_ in coach.METRICS:
    vals = [r[k] for r in lab if r.get(k) is not None and coach.enough(r, k)]
    if len(vals) >= 20:
        cal["q"][k] = [float(x) for x in np.percentile(vals, PCT)]
# hábitos de ataque por mapa y nivel: % de rondas de T que acaban con bomba en A / en B
TRAMOS = [0, 10000, 15000, 20000, 99999]
hab = {}
for m in com:
    for pr, tr, a, b in m.get("habitos", []):
        if not tr or not pr:
            continue
        i = max(j for j in range(len(TRAMOS) - 1) if pr >= TRAMOS[j])
        h = hab.setdefault(m["mapa"], [[0, 0, 0] for _ in TRAMOS[:-1]])[i]
        h[0] += tr; h[1] += a; h[2] += b
cal["habitos"] = {"tramos": TRAMOS, "mapas": hab}  # [rondas T, plantas A, plantas B] por tramo
# comunidad: solo dos totales (partidas y personas distintas que aportan, contadas por su código anónimo)
_cfg = json.load(open(c.CFG)); _pw = open(os.path.join(c.BASE, "secretos", "supabase-db.txt")).read().splitlines()[1]
_r = subprocess.run(["psql", f"host={_cfg['pooler']} port=5432 dbname=postgres user=postgres.{_cfg['ref']} sslmode=require", "-tA", "-F", ",",
                     "-c", "select (select count(*) from partidas), (select count(*) from (select subido_por from partidas union select subido_por from aportes) u)"],
                    env=dict(os.environ, PGPASSWORD=_pw), capture_output=True, text=True, check=True)
_np, _na = map(int, _r.stdout.strip().split(","))
cal["comunidad"] = {"partidas": _np, "aportadores": _na}
# economía (rondas reales de la base común, por tramo de Premier del lado):
#  rival[tramo][lado][clave] = [eco, force, full]   clave: s0..s4 = derrotas seguidas antes de la ronda; p1/p0 = ronda 2 tras perder/ganar la pistola
#  victoria[tramo][lado][mia-suya] = [ganadas, rondas]
def clase(v):
    return 0 if v < 1600 else (1 if v < 3600 else 2)
CL = ["eco", "force", "full"]
def tramo_de(p):
    return max(j for j in range(len(TRAMOS) - 1) if p >= TRAMOS[j]) if p and p > 0 else None
riv, vic = {}, {}
for m in com:
    rs = (m.get("rc") or {}).get("r") or []
    perd = {2: 0, 3: 0}
    gano_pistola = {}
    for i, (w, eqt, eqct, prt, prct) in enumerate(rs):
        n = i + 1
        mitad_ini = n in (1, 13)
        if n == 13:
            perd = {2: 0, 3: 0}   # cambio de lado: rachas a cero (los equipos cambian de lado; aproximación)
        if not mitad_ini and n <= 24:
            eq = {2: eqt, 3: eqct}; pr = {2: prt, 3: prct}
            for lado, otro in ((2, 3), (3, 2)):
                t = tramo_de(pr[lado])
                if t is None:
                    continue
                nl = "T" if lado == 2 else "CT"
                segunda = n in (2, 14)
                clave = (("p0" if gano_pistola.get(lado) else "p1") if segunda else f"s{min(perd[lado], 4)}")
                r_ = riv.setdefault(str(t), {}).setdefault(nl, {}).setdefault(clave, [0, 0, 0])
                r_[clase(eq[lado])] += 1
                v_ = vic.setdefault(str(t), {}).setdefault(nl, {}).setdefault(f"{CL[clase(eq[lado])]}-{CL[clase(eq[otro])]}", [0, 0])
                v_[0] += int(w == lado); v_[1] += 1
        if mitad_ini:
            gano_pistola = {w: True}
        for lado in (2, 3):
            perd[lado] = 0 if w == lado else perd[lado] + 1
cal["economia"] = {"tramos": TRAMOS, "rival": riv, "victoria": vic}
blob = json.dumps(cal, separators=(",", ":"), default=lambda o: o.item() if hasattr(o, "item") else str(o)).encode()
open(os.path.join(c.BASE, "calibracion.json"), "wb").write(blob)
cfg = json.load(open(c.CFG))
pw = open(os.path.join(c.BASE, "secretos", "supabase-db.txt")).read().splitlines()[1]
sql = (f"insert into recursos(nombre,version,datos) values ('calibracion','{M.n}',decode('{blob.hex()}','hex')) "
       "on conflict (nombre) do update set datos=excluded.datos, version=excluded.version, actualizado=now()")
subprocess.run(["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require", "-q", "-c", sql],
               env=dict(os.environ, PGPASSWORD=pw), check=True)
print(f"calibración publicada: {M.n} jugadores, {len(matches)} partidas, {len(blob)} bytes")
