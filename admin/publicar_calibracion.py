#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: ajusta el modelo con toda la base comunitaria (comunidad.json) y publica
los parámetros (unos KB) en la tabla `recursos` como 'calibracion'. Las apps de todos la descargan.
Si hay demos de profesionales analizadas (pros.py), las mete como techo de la escala.
--local: solo el archivo local, no publica. --prueba RUTA: solo escribe RUTA."""
import json, math, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coach, community as c

com = c.sin_repetidas(json.load(open(os.path.join(c.BASE, "comunidad.json"))))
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
# ---- rendimiento frente a la sala (para "Jugaste como") ----
# I = media del ADR y del ln(K/D) tipificados dentro de la partida; ln(Premier/sala) ≈ γ·I.
# La regresión directa encoge γ (predice el Premier real) y la inversa lo exagera (mide solo rendimiento):
# se usa su media geométrica. La app mezcla técnica (ridge) y rendimiento con PESO_TECNICA.
# Era 0.5 hasta el 2026-12-30: la técnica sale encogida hacia la media (~4200) y hundía las salas altas (-38 % en una de
# 20k, -19 % en las de 5-9k) e inflaba las de menos de 3k (+25 %). Con 0.1 el sesgo queda en ±5 % (dejando fuera cada partida).
PESO_TECNICA = 0.1
_X, _Y = [], []
for m in com:
    js = [j for j in m["jugadores"] if j.get("adr") is not None and j.get("kills") is not None]
    pr = [j["premier"] for j in js if j.get("premier") and j["premier"] >= 500]
    if len(js) < 8 or len(pr) < 6:
        continue
    L = float(np.mean(np.log(pr)))
    adr = np.array([j["adr"] for j in js]); lkd = np.log(np.maximum([j["kills"] / max(j["deaths"] or 0, 1) for j in js], 0.05))
    I = ((adr - adr.mean()) / (adr.std() or 1) + (lkd - lkd.mean()) / (lkd.std() or 1)) / 2
    for j, i in zip(js, I):
        if j.get("premier") and j["premier"] >= 500:
            _X.append(float(i)); _Y.append(float(np.log(j["premier"]) - L))
if len(_X) >= 50 and np.corrcoef(_X, _Y)[0, 1] > 0.1:
    g_dir = float(np.polyfit(_X, _Y, 1)[0]); g_inv = 1 / float(np.polyfit(_Y, _X, 1)[0])
    cal["rendimiento"] = {"gamma": round(math.sqrt(g_dir * g_inv), 3), "peso_tecnica": PESO_TECNICA, "n": len(_X),
                          "r": round(float(np.corrcoef(_X, _Y)[0, 1]), 3)}
    print(f"rendimiento en la sala: γ = {cal['rendimiento']['gamma']} (r = {cal['rendimiento']['r']}, n = {len(_X)})")
# ---- profesionales (pros.py): el techo de la escala ----
# Solo métricas comparables con Premier (pros.py decide cuáles). Las versiones nuevas de la app usan "q2"/"qp2":
# percentiles de 1 en 1 y, para cada métrica, los Premier de las mismas filas (en las no comparables no hay pros).
# "q"/"q_premier"/"fit" quedan solo con la base común, así las versiones viejas siguen igual que antes.
PESO_PROS = 0.10         # los pros pesan el 10 % del total (son el tramo de arriba)
_pp = os.path.join(c.BASE, "pros", "partidas")
if os.path.isdir(_pp) and os.listdir(_pp):
    import pros as P
    P.etiquetar()
    PR = json.load(open(os.path.join(c.BASE, "pros", "pros.json")))
    pro_rows = PR["filas"]
    w_pro = PESO_PROS / (1 - PESO_PROS) * len(lab) / len(pro_rows)

    def wpct(v, w, ps):
        o = np.argsort(v); v, w = np.asarray(v, float)[o], np.asarray(w, float)[o]
        cw = (np.cumsum(w) - w / 2) / w.sum()
        return [float(x) for x in np.interp(np.array(ps) / 100, cw, v)]
    P1 = list(range(0, 101))
    cal["q2"], cal["qp2"] = {}, {}
    for k, name, up, *_ in coach.METRICS:
        rs = [(r[k], r["premier"], 1.0) for r in lab if r.get(k) is not None and coach.enough(r, k)]
        rs += [(r[k], r["premier"], w_pro) for r in pro_rows if r.get(k) is not None and coach.enough(r, k)]
        if len(rs) >= 20:
            v, p, w = zip(*rs)
            cal["q2"][k] = [float(f"{x:.4g}") for x in wpct(v, w, P1)]
            cal["qp2"][k] = [int(round(x)) for x in wpct(p, w, P1)]
    # el nivel global (ridge) se queda SOLO con la base común: con los pros dentro empeoraba para la gente normal
    # (error típico 34 % → 43 %, sesgo +12 %, medido sobre la base común). Arriba ya lo cubre el rendimiento en la sala.
    cal["n"] = M.n + PR["jugadores"]
    cal["pros"] = {"jugadores": PR["jugadores"], "mapas": PR["mapas"], "techo": PR["techo"], "metricas": PR["metricas"]}
# hábitos de ataque por mapa y nivel: % de rondas de T que acaban con bomba en A / en B
TRAMOS = [0, 10000, 15000, 20000, 99999]
hab = {}
for m in com:
    for pr, tr, a, b in m.get("habitos", []):
        if not tr or not pr or pr < 500:      # < 500: rango de Competitivo (1-18), no Premier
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
    return max(j for j in range(len(TRAMOS) - 1) if p >= TRAMOS[j]) if p and p >= 500 else None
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
if "--prueba" in sys.argv:         # prueba: escribe en la ruta dada y no toca nada más
    dst = sys.argv[sys.argv.index("--prueba") + 1]
    open(dst, "wb").write(blob)
    sys.exit(f"calibración de prueba en {dst}: {cal['n']} jugadores, {len(blob)} bytes")
open(os.path.join(c.BASE, "calibracion.json"), "wb").write(blob)
if "--local" in sys.argv:          # prueba: solo el archivo local, no se publica
    sys.exit(f"calibración local (sin publicar): {cal['n']} jugadores, {len(blob)} bytes")
cfg = json.load(open(c.CFG))
pw = open(os.path.join(c.BASE, "secretos", "supabase-db.txt")).read().splitlines()[1]
sql = (f"insert into recursos(nombre,version,datos) values ('calibracion','{M.n}',decode('{blob.hex()}','hex')) "
       "on conflict (nombre) do update set datos=excluded.datos, version=excluded.version, actualizado=now()")
subprocess.run(["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require", "-q", "-c", sql],
               env=dict(os.environ, PGPASSWORD=pw), check=True)
print(f"calibración publicada: {M.n} jugadores, {len(matches)} partidas, {len(blob)} bytes")
