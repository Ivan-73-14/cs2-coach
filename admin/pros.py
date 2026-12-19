#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: demos de profesionales para calibrar el techo de la escala.

Cada demo se analiza con el mismo analizador de la app (cs2coach --analizar) y se borra. Se guardan las métricas de los
10 jugadores en ~/.local/share/cs2-coach/pros/partidas/ y TODO el análisis (recorridos, economía, tácticas, duelos…)
comprimido en pros/completo/ (de OpenCS2, también su propio análisis: arma de cada kill, KAST, rating). Luego `etiquetar` agrega
por jugador y le pone un Premier "de profesional" (el mejor = TECHO) que publicar_calibracion.py mezcla con la
base común.

Fuentes (sin cuentas ni verificaciones):
  rar ARCHIVO.rar           demos sueltas dentro de un .rar/.zip (p. ej. el Major de Singapur 2026 de
                            huggingface.co/datasets/Malekbennabi3/CS2_MAJOR, Apache-2.0)
  opencs2 [--hilos N]       huggingface.co/datasets/blanchon/opencs2_dataset_demo (CC BY 4.0, HLTV mar-abr 2026):
                            descarga, analiza y borra cada mapa; primero los eventos de primer nivel
  etiquetar                 agrega por jugador y escribe pros/pros.json
"""
import concurrent.futures as cf, json, lzma, math, os, re, subprocess, sys, tempfile, threading, urllib.parse, urllib.request
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import coach

BASE = os.path.expanduser("~/.local/share/cs2-coach")
PROS = os.path.join(BASE, "pros")
PART = os.path.join(PROS, "partidas")      # métricas por jugador (lo que usa el etiquetado)
COMPLETO = os.path.join(PROS, "completo")  # todo lo que saca el analizador (recorridos, economía, tácticas…), en .json.xz
BIN = os.environ.get("CS2COACH_BIN") or os.path.expanduser("~/.local/bin/cs2coach")
ANALISIS = 2             # versión del análisis guardado (2: con duelos cara a cara); las más viejas se repiten
PISO = 30000             # el profesional más flojo analizado (tier 3): los que compiten están todos por encima de 30k (administrador)
TECHO = 40000            # el mejor profesional (supuesto del administrador); la app muestra "35.000+" desde 35000
MIN_RONDAS = 60          # rondas mínimas para etiquetar a un jugador (~3 mapas)
HF = "https://huggingface.co"
OPENCS2 = "blanchon/opencs2_dataset_demo"
# eventos de primer nivel (se descargan primero)
TIER1 = re.compile(r"major|iem |pgl (?!.*qualif)|blast (premier|open|bounty)(?!.*qualif)|esl pro league|betboom (circuit|dacha)|thunderpick|cologne|starladder", re.I)

os.makedirs(PART, exist_ok=True)
os.makedirs(COMPLETO, exist_ok=True)
_lock = threading.Lock()


def log(*a):
    with _lock:
        print(*a, flush=True)


def analizar(dem, clave, info):
    """analiza una demo, guarda las métricas de sus jugadores y la borra."""
    try:
        p = subprocess.run(["nice", "-n", "10", BIN, "--analizar", dem], capture_output=True, timeout=600)
        d = json.loads(p.stdout)
    except Exception as e:
        log(f"  ✗ {clave}: {e}")
        return False
    finally:
        if os.path.exists(dem):
            os.remove(dem)
    jug = {}
    for sid, j in d.get("players", {}).items():
        j = {k: v for k, v in j.items() if k not in ("utilidad", "duelo_ct", "duelo_t", "premier", "premier_delta")}
        jug[sid] = j
    out = dict(info, analisis=ANALISIS, mapa=d.get("map"), rondas=d.get("rounds"), sin_malla=d.get("sin_malla", False), score=d.get("score"), jugadores=jug)
    # primero el completo: "hecho" mira los dos, así un corte a medias se repite entero
    with lzma.open(os.path.join(COMPLETO, clave + ".json.xz"), "wt", preset=6) as f:
        json.dump(dict(info, analisis=d), f, separators=(",", ":"))
    json.dump(out, open(os.path.join(PART, clave + ".json"), "w"), separators=(",", ":"))
    log(f"  ✓ {clave} ({out['mapa']}, {out['rondas']} rondas{', sin malla' if out['sin_malla'] else ''})")
    return True


def hecho(clave):
    """ya analizada con la versión actual del análisis (las viejas se repiten)."""
    p = os.path.join(PART, clave + ".json")
    if not (os.path.exists(p) and os.path.exists(os.path.join(COMPLETO, clave + ".json.xz"))):
        return False
    try:
        return json.load(open(p)).get("analisis", 1) >= ANALISIS
    except Exception:
        return False


def desde_rar(arch, fuente=None, borrar=False):
    """las demos de un .rar/.zip, de una en una (no hace falta sitio para descomprimirlo entero).
    Los .rar de dentro (una serie de HLTV por archivo) se abren igual y se borran al acabar."""
    nombre = re.sub(r"\W+", "_", os.path.splitext(os.path.basename(arch))[0])
    fuente = fuente or nombre
    lista = subprocess.run(["7z", "l", "-slt", arch], capture_output=True, text=True, check=True).stdout
    miembros = re.findall(r"^Path = (.+)$", lista, re.M)[1:]
    dems = [m for m in miembros if m.lower().endswith(".dem")]
    rars = [m for m in miembros if m.lower().endswith((".rar", ".zip"))]
    log(f"{os.path.basename(arch)}: {len(dems)} demos, {len(rars)} archivos dentro")
    tmp = tempfile.mkdtemp(prefix="pros-", dir=PROS)
    for m in dems:
        clave = fuente + "__" + re.sub(r"\W+", "_", os.path.basename(m)[:-4])[-120:]
        if hecho(clave):
            continue
        subprocess.run(["7z", "e", "-y", "-bso0", "-bsp0", f"-o{tmp}", arch, m], check=True)
        analizar(os.path.join(tmp, os.path.basename(m)), clave, {"fuente": fuente, "evento": fuente, "archivo": m})
    for m in rars:
        subprocess.run(["7z", "e", "-y", "-bso0", "-bsp0", f"-o{tmp}", arch, m], check=True)
        desde_rar(os.path.join(tmp, os.path.basename(m)), fuente, borrar=True)
    os.rmdir(tmp)
    if borrar:
        os.remove(arch)


def _json(url):
    with urllib.request.urlopen(url, timeout=120) as r:
        return json.load(r), r.headers.get("Link", "")


def desde_opencs2(hilos):
    # 1) lista de archivos (paginada)
    url = f"{HF}/api/datasets/{OPENCS2}/tree/main/demos?recursive=true&limit=1000"
    files = []
    while url:
        d, link = _json(url)
        files += [f for f in d if f["type"] == "file"]
        m = re.search(r'<([^>]+)>;\s*rel="next"', link)
        url = m[1] if m else None
    partidos = {}
    for f in files:
        partidos.setdefault(os.path.dirname(f["path"]), []).append(f["path"])
    log(f"OpenCS2: {sum(p.endswith('.dem') for f in partidos.values() for p in f)} demos en {len(partidos)} partidos")

    # 2) evento de cada partido (meta.json) para ordenar: primero el primer nivel
    def meta(d):
        try:
            with urllib.request.urlopen(f"{HF}/datasets/{OPENCS2}/resolve/main/{urllib.parse.quote(d)}/meta.json", timeout=60) as r:
                return d, json.load(r)
        except Exception:
            return d, {}
    cache = os.path.join(PROS, "opencs2_meta.json")
    metas = json.load(open(cache)) if os.path.exists(cache) else {}
    falta = [d for d in partidos if d not in metas]
    with cf.ThreadPoolExecutor(16) as ex:
        for d, m in ex.map(meta, falta):
            metas[d] = m
    json.dump(metas, open(cache, "w"))

    def evento(m):
        return str(m.get("event") or "")
    tareas = []
    for d, fs in partidos.items():
        ev = evento(metas.get(d, {}))
        for p in fs:
            if p.endswith(".dem"):
                clave = "opencs2__" + os.path.basename(d) + "__" + re.sub(r"\W+", "_", os.path.basename(p)[:-4])[-100:]
                if not hecho(clave):
                    tareas.append((0 if TIER1.search(ev) else 1, p, clave, ev, metas.get(d, {})))
    tareas.sort(key=lambda t: t[0])
    log(f"pendientes: {len(tareas)} ({sum(t[0] == 0 for t in tareas)} de primer nivel)")
    tmp = tempfile.mkdtemp(prefix="pros-", dir=PROS)

    def una(t):
        _, p, clave, ev, m = t
        dem = os.path.join(tmp, clave + ".dem")
        try:
            subprocess.run(["curl", "-sS", "-L", "--retry", "3", "-o", dem, f"{HF}/datasets/{OPENCS2}/resolve/main/{urllib.parse.quote(p)}"],
                           check=True, timeout=1800)
        except Exception as e:
            log(f"  ✗ {clave}: descarga ({e})")
            if os.path.exists(dem):
                os.remove(dem)
            return
        try:
            with urllib.request.urlopen(f"{HF}/datasets/{OPENCS2}/resolve/main/{urllib.parse.quote(p[:-4])}.analysis.json", timeout=120) as r:
                extra = r.read()
            with lzma.open(os.path.join(COMPLETO, clave + ".opencs2.json.xz"), "wb", preset=6) as f:
                f.write(extra)
        except Exception as e:
            log(f"  · {clave}: sin análisis de OpenCS2 ({e})")
        analizar(dem, clave, {"fuente": "opencs2", "evento": ev, "fecha": m.get("date") or m.get("match_date"),
                              "equipos": [m.get("team1"), m.get("team2")], "archivo": p})
    with cf.ThreadPoolExecutor(hilos) as ex:
        list(ex.map(una, tareas))
    os.rmdir(tmp)


# ---------------------------------------------------------------- etiquetado
# Métricas que NO se pueden comparar entre una partida de pros y una de Premier:
#  - de suma cero o relativas al rival: un pro hace el ADR/K-D medio porque juega contra pros
#  - artefactos de las demos de torneo (GOTV): ruido y shift salen a 0 en todos
#  - precisión: depende del arma (AWP) y queda justo en el margen; una sola partida la metía o la sacaba
NO_COMPARABLES = {"precision_pct", "adr", "kd", "duelos_pct", "trade_pct", "espalda_pct", "info_ignorada_pct", "utilidad_valor_ronda",
                  "pasos_cerca_por_ronda", "shift_innecesario_ronda"}
PCT_TOP = 90             # los pros deben ser mejores que lo típico del percentil 90 de Premier de la base común
# dependen del rol: entran en la calibración pero no en el orden entre pros (un AWPer tiene menos HS % sin ser peor)
DE_ROL = {"hs_pct"}
MARGEN = 0.15            # cuánto mejores (en desviaciones de la base común) tienen que ser para contar como comparable


def _comunidad():
    com = json.load(open(os.path.join(BASE, "comunidad.json")))
    rows = coach.players_flat([{"players": {f"c{i}": {k: v for k, v in j.items() if v is not None} for i, j in enumerate(m["jugadores"])}} for m in com])
    return [r for r in rows if r.get("premier") and r["premier"] >= 500]


def agregar():
    """filas por mapa de cada jugador y un registro por jugador con sus medias (ponderadas por rondas o por la muestra de la métrica)."""
    por = {}
    for f in os.listdir(PART):
        d = json.load(open(os.path.join(PART, f)))
        for sid, j in d["jugadores"].items():
            if sid and sid != "0":
                por.setdefault(sid, []).append(dict(coach.players_flat([{"players": {sid: j}}])[0], rondas=d.get("rondas") or 0, mapa=d.get("mapa")))
    filas = []
    for sid, js in por.items():
        r = {"sid": sid, "name": js[-1].get("name", ""), "mapas": len(js), "rondas": sum(j["rondas"] for j in js)}
        for k, name, up, unit, dec, cat, req in coach.METRICS:
            pares = [(j[k], j.get(req[0], 0) if req else j["rondas"]) for j in js if j.get(k) is not None and coach.enough(j, k)]
            pares = [(a, b) for a, b in pares if b]
            if pares:
                r[k] = sum(a * b for a, b in pares) / sum(b for a, b in pares)
                if req:
                    r[req[0]] = sum(b for a, b in pares)
        filas.append(r)
    return por, filas


def comparables(lab, por):
    """métricas en las que los pros siguen la tendencia de la base común (son mejores que su percentil 90)."""
    p90 = np.percentile([r["premier"] for r in lab], PCT_TOP)
    out, info = [], {}
    for k, name, up, *_ in coach.METRICS:
        if k in NO_COMPARABLES:
            continue
        top = [r[k] for r in lab if r["premier"] >= p90 and r.get(k) is not None and coach.enough(r, k)]
        pv = [j[k] for js in por.values() for j in js if j.get(k) is not None and coach.enough(j, k)]
        if len(top) < 5 or len(pv) < 50:
            continue
        mt, mp = float(np.median(top)), float(np.median(pv))
        sd = float(np.std([r[k] for r in lab if r.get(k) is not None and coach.enough(r, k)])) or 1.0
        info[k] = (mt, mp)
        if (mp - mt) * (1 if up else -1) >= MARGEN * sd:
            out.append(k)
    return out, info, float(p90)


def etiquetar():
    """Premier de profesional para cada jugador con muestra suficiente.

    1. Solo métricas comparables (ver comparables()). Cada una se tipifica con la media y la desviación de la base común.
    2. Compuesto C = media de las métricas tipificadas (positivo = mejor). Por jugador, con todas sus demos.
    3. Pendiente de la escala, de los datos: en la base común, C ≈ c0 + β·Premier (ajuste por partida; el ruido de C
       no sesga β). Lineal y no logarítmica: Premier funciona como un Elo y arriba la escala logarítmica separa
       demasiado (con ella m0NESY salía en 700). Comprobación: con esta recta, la media de los pros cae sola en ~30.000.
       Esa pendiente solo sirve de comprobación: entre pros se reparte lineal de PISO (percentil 2) a TECHO (el mejor).
    4. Antes, C se encoge hacia la media de los pros según sus rondas (con pocos mapas el mejor suele ser suerte).
    """
    lab = _comunidad()
    por, filas = agregar()
    incl, info, p90 = comparables(lab, por)
    print(f"percentil {PCT_TOP} de la base común: {p90:.0f} · comparables: {', '.join(incl)}")
    for k, (mt, mp) in info.items():
        print(f"   {k:22s} base común p{PCT_TOP}+ {mt:8.2f}  pros {mp:8.2f}  {'✓' if k in incl else '✗'}")
    st = {}
    for k in [k for k in incl if k not in DE_ROL]:
        v = np.array([r[k] for r in lab if r.get(k) is not None and coach.enough(r, k)])
        st[k] = (float(v.mean()), float(v.std()) or 1.0, coach.MET[k][2])

    def comp(r):
        zs = [((r[k] - m) / s) * (1 if up else -1) for k, (m, s, up) in st.items() if r.get(k) is not None and coach.enough(r, k)]
        return float(np.mean(zs)) if len(zs) >= max(2, len(st) // 2) else None

    pts = [(r["premier"] / 1000, comp(r)) for r in lab]
    x, y = np.array([p for p in pts if p[1] is not None]).T
    beta, c0 = np.polyfit(x, y, 1)
    rr = float(np.corrcoef(x, y)[0, 1])
    print(f"base común: C = {c0:.2f} + {beta:.3f}·Premier/1000  (r = {rr:.2f}, n = {len(x)})")
    if beta <= 0.005:
        sys.exit("la base común no da una pendiente fiable: no se etiqueta")

    filas = [r for r in filas if r["rondas"] >= MIN_RONDAS]
    ok = [(r, comp(r)) for r in filas]
    ok = [(r, c) for r, c in ok if c is not None]
    if len(ok) < 10:
        sys.exit(f"solo {len(ok)} jugadores con {MIN_RONDAS}+ rondas: analiza más demos")
    e = np.array([c for _, c in ok])
    n = np.array([r["rondas"] for r, _ in ok], float)
    # ruido de C por ronda, medido con la dispersión de cada pro entre sus propios mapas
    dev = [(comp(j) - c) ** 2 * j["rondas"] for (r, c) in ok for j in por[r["sid"]] if j["rondas"] and comp(j) is not None]
    ruido = float(np.median(dev)) / 0.455                      # mediana de una chi² (1) → varianza
    mu = float(np.average(e, weights=n))
    var_t = max(float(np.average((e - mu) ** 2, weights=n)) - ruido * float(np.mean(1 / n)), 1e-6)
    s = mu + var_t / (var_t + ruido / n) * (e - mu)
    print(f"media de los pros según la base común (sin forzar): {(float(np.average(e, weights=n)) - c0) / beta * 1000:.0f}")
    # Reparto entre PISO y TECHO según la puntuación (encogida). La pendiente de la base común solo informa: con
    # pocas partidas es débil (r ≈ 0,1-0,2) y estiraba a los pros hasta 1.000. Los extremos se toman en los
    # percentiles 2 y 100 para que un caso raro no fije el suelo.
    lo, hi = float(np.percentile(s, 2)), float(s.max())
    prem = PISO + np.clip((s - lo) / (hi - lo), 0, 1) * (TECHO - PISO)
    pros = sorted([dict(r, C=round(float(c), 3), Cenc=round(float(si), 3), premier=int(round(max(pp, coach.RMIN))))
                   for (r, c), si, pp in zip(ok, s, prem)], key=lambda r: -r["premier"])
    out = {"techo": TECHO, "metricas": incl, "no_comparables": sorted(NO_COMPARABLES), "beta": float(beta), "r": rr,
           "jugadores": len(pros), "mapas": len(os.listdir(PART)), "pros": pros,
           # filas por mapa con la etiqueta de su jugador; las métricas no comparables van vacías
           "filas": [dict({k: (j.get(k) if k in incl else None) for k in coach.MET}, premier=r["premier"],
                          **{q[6][0]: j.get(q[6][0]) for q in coach.METRICS if q[6]}, giro_tarde=j.get("giro_tarde"))
                     for r in pros for j in por[r["sid"]]]}
    json.dump(out, open(os.path.join(PROS, "pros.json"), "w"), separators=(",", ":"))
    print(f"{len(pros)} pros etiquetados ({out['mapas']} mapas) · desviación real entre pros {math.sqrt(var_t):.2f}, ruido por ronda {math.sqrt(ruido):.2f}")
    for r in pros[:20]:
        print(f"  {r['premier']:6d}  {r['name'][:18]:18s} {r['mapas']:3d} mapas  C {r['C']:+.2f} → {r['Cenc']:+.2f}")
    print("  …")
    for r in pros[-8:]:
        print(f"  {r['premier']:6d}  {r['name'][:18]:18s} {r['mapas']:3d} mapas  C {r['C']:+.2f} → {r['Cenc']:+.2f}")


if __name__ == "__main__":
    a = sys.argv[1:]
    if not a:
        sys.exit(__doc__)
    if a[0] == "rar":
        for x in a[1:]:
            desde_rar(x)
    elif a[0] == "opencs2":
        desde_opencs2(int(a[a.index("--hilos") + 1]) if "--hilos" in a else 3)
    elif a[0] == "etiquetar":
        etiquetar()
    else:
        sys.exit(__doc__)
