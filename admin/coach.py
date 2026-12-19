"""CS2 Coach — calibración por rango y consejos.

A partir de todos los jugadores de todas las partidas analizadas (cada demo trae el Premier
real de los 10) aprende cómo juega la gente de cada rango, y con eso:
  - traduce cada métrica a un "rango equivalente" (esto lo haces como uno de ~7500),
  - estima con qué nivel jugó cada jugador en cada partida,
  - elige los consejos: 1-2 generales y 2-3 por partida.
"""
import math
import numpy as np

# clave, nombre, mayor_es_mejor, unidad, decimales, categoría, mínimo de muestra (campo, n)
METRICS = [
    ("cp_mediana", "Colocación de mira", False, "°", 1, "Puntería", ("cp_n", 5)),
    ("reaccion_ms", "Tiempo de reacción", False, " ms", 0, "Puntería", ("reaccion_n", 4)),
    ("ttd_ms", "Tiempo hasta el daño", False, " ms", 0, "Puntería", ("ttd_n", 4)),
    ("precision_pct", "Precisión", True, "%", 0, "Puntería", ("precision_n", 20)),
    ("primer_disparo_pct", "Primer disparo", True, "%", 0, "Puntería", ("primer_disparo_n", 8)),
    ("recoil_pct", "Control del recoil", True, "%", 0, "Puntería", ("recoil_n", 15)),
    ("strafe_ok_pct", "Counter-strafe", True, "%", 0, "Puntería", ("disparos", 8)),
    ("hs_pct", "Headshots", True, "%", 0, "Puntería", ("kills", 4)),
    ("pasos_cerca_por_ronda", "Ruido innecesario", False, "/ronda", 2, "Movimiento", None),
    ("suelo_contacto_pct", "Mirar al suelo", False, "%", 1, "Movimiento", None),
    ("shift_innecesario_ronda", "Shift innecesario", False, " s/ronda", 1, "Movimiento", None),
    ("info_ignorada_pct", "Reaccionar a la info", False, "%", 0, "Conciencia", ("info_ocasiones", 3)),
    ("espalda_pct", "Muertes por la espalda", False, "%", 0, "Conciencia", ("deaths", 5)),
    ("utilidad_valor_ronda", "Valor de la utilidad", True, "/ronda", 2, "Utilidad", None),
    ("trade_pct", "Muertes tradeadas", True, "%", 0, "Equipo", ("deaths", 5)),
    ("duelos_pct", "Duelos ganados", True, "%", 0, "Impacto", ("duelos_n", 8)),
    ("adr", "Daño por ronda", True, "", 0, "Impacto", None),
    ("kd", "K/D", True, "", 2, "Impacto", None),
]
MET = {m[0]: m for m in METRICS}
CATS = ["Impacto", "Puntería", "Movimiento", "Conciencia", "Utilidad", "Equipo"]
LEVEL_FEATURES = ["adr", "kd", "cp_mediana", "ttd_ms", "reaccion_ms", "precision_pct", "recoil_pct", "strafe_ok_pct", "hs_pct", "trade_pct",
                  "utilidad_valor_ronda", "suelo_contacto_pct", "info_ignorada_pct", "pasos_cerca_por_ronda"]
RMIN, RMAX = 1000, 40000   # el mejor profesional (el panel muestra "35.000+" desde 35.000)

ADVICE = {
    "cp_mediana": "Cuando aparece un enemigo tu mira está lejos de su cabeza. Antes de asomar a cada esquina, deja la mira pegada al borde y a la altura de la cabeza: así solo tendrás que hacer un ajuste pequeño.",
    "ttd_ms": "Tardas en hacer daño desde que ves al enemigo. Calienta 10 minutos antes de jugar (Aim Botz o un mapa de prefire del mapa que vayas a jugar) y asoma ya preparado para disparar.",
    "reaccion_ms": "Tardas en disparar desde que aparece el enemigo. Asoma ya preparado para disparar (mira colocada, sin moverte) y calienta antes de jugar con un mapa de reflejos o de prefire.",
    "precision_pct": "Muchas de tus balas no impactan aunque tengas al enemigo a la vista. Dispara parado (counter-strafe), en ráfagas cortas a media y larga distancia, y no dispares mientras saltas o corres.",
    "primer_disparo_pct": "Tu primera bala falla a menudo. Coloca bien la mira antes de asomar y espera a estar completamente parado para el primer disparo: es la bala más precisa.",
    "recoil_pct": "En las ráfagas largas las balas se te van. Practica el patrón de recoil de la AK y la M4 (tirando hacia abajo y compensando a los lados) o usa ráfagas de 3-5 balas y resetea.",
    "strafe_ok_pct": "Disparas mientras te mueves y la bala no va donde apuntas. Antes de disparar suelta la tecla y pulsa un instante la contraria (A↔D) para frenar en seco.",
    "hs_pct": "Pocas de tus kills son a la cabeza. Revisa la altura de tu mira: llévala a la altura de la cabeza, no del pecho.",
    "pasos_cerca_por_ronda": "Te oyen correr cuando aún no saben dónde estás: vas solo, nadie te ha visto y hay un enemigo cerca. En esas situaciones camina con shift; corre solo para cruzar, si ya te han visto o si vais en grupo.",
    "suelo_contacto_pct": "Al moverte cerca de enemigos llevas la mira hacia el suelo. Mantenla a la altura de la cabeza todo el rato, también mientras caminas o subes escaleras.",
    "shift_innecesario_ronda": "Vas con shift lejos de cualquier enemigo y pierdes tiempo. Corre hasta que estés cerca de zonas donde te puedan oír.",
    "info_ignorada_pct": "Cuando matan a un compañero cerca de ti sigues mirando a otro sitio. Tras cada muerte de tu equipo mira el minimapa y gírate hacia donde ha caído: el asesino suele seguir ahí.",
    "espalda_pct": "Te matan por la espalda o por los lados. Antes de quedarte quieto, limpia los ángulos abiertos y no des la espalda a zonas que nadie de tu equipo vigila.",
    "utilidad_valor_ronda": "Tu utilidad aporta poco: tiras pocas granadas o no ciegan ni dañan a nadie. Aprende 2-3 flashes y un humo para cada lado del mapa que más juegas y úsalos todas las rondas.",
    "trade_pct": "Mueres solo y nadie puede devolver la kill. Juega a una distancia desde la que un compañero pueda tradearte si caes.",
    "duelos_pct": "Pierdes muchos duelos de frente. Asoma con la mira ya colocada y parado para el primer disparo, no repitas el mismo pico y busca duelos con ventaja: una flash, un compañero que cruce o el rival distraído con otro.",
    "adr": "Haces poco daño por ronda. Busca duelos en los que tengas ventaja (utilidad, compañero cerca, posición) y no te quedes rondas enteras sin disparar.",
    "kd": "Mueres más de lo que matas. Antes de cada pico pregúntate si ganas algo: si no tienes información ni apoyo, espera o recoloca.",
}


def players_flat(matches):
    """una fila por jugador y partida, con las métricas derivadas."""
    rows = []
    for mi, m in enumerate(matches):
        for sid, p in m["players"].items():
            q = dict(p)
            q["kd"] = p["kills"] / p["deaths"] if p.get("deaths") else float(p.get("kills", 0))
            q["strafe_ok_pct"] = 100 - p.get("strafe_mal_pct", 0)
            q["_sid"], q["_m"] = sid, mi
            rows.append(q)
    return rows


def enough(row, key):
    req = MET[key][6]
    return req is None or row.get(req[0], 0) >= req[1]


class Model:
    def __init__(self, matches):
        self.rows = players_flat(matches)
        lab = [r for r in self.rows if r.get("premier") and r["premier"] >= 500]
        self.n = len(lab)
        self.fit = {}
        self.pop = {}
        for k, name, up, *_ in METRICS:
            vals = [r[k] for r in self.rows if r.get(k) is not None and enough(r, k)]
            if len(vals) >= 10:
                self.pop[k] = (float(np.median(vals)), float(np.std(vals)) or 1.0, up)
            pts = [(math.log(r["premier"]), r[k]) for r in lab if r.get(k) is not None and enough(r, k)]
            if len(pts) < 12:
                continue
            x, y = np.array(pts).T
            if np.std(y) < 1e-9 or np.std(x) < 1e-9:
                continue
            rr = float(np.corrcoef(x, y)[0, 1])
            b, a = np.polyfit(x, y, 1)          # valor típico según el rango
            d, c = np.polyfit(y, x, 1)          # rango según el valor (se encoge hacia la media si la relación es débil)
            resid = float(np.std(y - (a + b * x)))
            ok = (b > 0) == up and abs(rr) >= 0.12
            self.fit[k] = dict(a=float(a), b=float(b), c=float(c), d=float(d), sd=resid, r=rr, ok=ok, n=len(pts), up=up)
        # nivel global: ridge sobre log(premier)
        feats = list(LEVEL_FEATURES)
        X = np.array([[r.get(f, 0) or 0 for f in feats] for r in lab], float)
        self.ridge = None
        if len(lab) >= 15:
            y = np.log([r["premier"] for r in lab])
            mu, sd = X.mean(0), X.std(0) + 1e-9
            Z = (X - mu) / sd
            lam = len(lab) * 0.6
            w = np.linalg.solve(Z.T @ Z + lam * np.eye(Z.shape[1]), Z.T @ (y - y.mean()))
            self.ridge = dict(feats=feats, mu=mu, sd=sd, w=w, y0=float(y.mean()))
        # giros tardíos: tasa por muerte en la población
        rates = [r["giro_tarde"] / r["deaths"] for r in self.rows if r.get("deaths", 0) >= 5]
        self.giro_med = float(np.median(rates)) if rates else 0.07
        self.giro_p75 = float(np.percentile(rates, 75)) if rates else 0.12

    def equiv(self, key, value):
        """rango Premier al que corresponde ese valor (o None si no hay datos fiables)."""
        f = self.fit.get(key)
        if not f or not f["ok"] or value is None:
            return None
        return int(round(min(max(math.exp(f["c"] + f["d"] * value), RMIN), RMAX) / 50) * 50)

    def z(self, key, value, premier):
        """cuánto mejor (+) o peor (-) que lo típico de tu rango, en desviaciones."""
        f = self.fit.get(key)
        if value is None:
            return None
        if not f or not f["ok"] or not premier:
            if key not in self.pop:
                return None
            med, sd, up = self.pop[key]
            zz = (value - med) / sd
            return zz if up else -zz
        exp_v = f["a"] + f["b"] * math.log(premier)
        zz = (value - exp_v) / (f["sd"] or 1)
        return zz if f["up"] else -zz

    def level(self, row):
        if not self.ridge:
            return None
        R = self.ridge
        z = (np.array([row.get(f, 0) or 0 for f in R["feats"]], float) - R["mu"]) / R["sd"]
        return int(round(min(max(math.exp(R["y0"] + z @ R["w"]), RMIN), RMAX) / 50) * 50)


def verdict(z):
    if z is None:
        return None
    return "muy bien" if z >= 1.0 else "bien" if z >= 0.35 else "normal" if z >= -0.35 else "a mejorar" if z >= -1.0 else "muy mal"


def community_matches(matches):
    """partidas subidas por la comunidad (comunidad.json, lo descarga el administrador) que no estén ya en local."""
    import hashlib, json, os
    p = os.path.expanduser("~/.local/share/cs2-coach/comunidad.json")
    if not os.path.exists(p):
        return []
    mine = {hashlib.sha256(("cs2coach-partida:" + m["demo"].replace(".dem", "").split("_")[1]).encode()).hexdigest()
            for m in matches if m.get("demo")}
    out = []
    for c in json.load(open(p)):
        if c["partida"] in mine:
            continue
        out.append({"players": {f"c{i}": {k: v for k, v in j.items() if v is not None} for i, j in enumerate(c["jugadores"])}})
    return out


def build(matches, me, cm360=None):
    """modelo de vista para el panel."""
    M = Model(matches + community_matches(matches))
    rows = players_flat(matches)
    out = {"n_calibracion": M.n, "partidas": [], "general": {}}
    my_eq = {k: [] for k in MET}
    my_z = {k: [] for k in MET}
    for mi, m in enumerate(matches):
        meid = m.get("me", me)
        mine = next(r for r in rows if r["_m"] == mi and r["_sid"] == meid)
        ref = mine.get("premier") or 0
        cats = {c: [] for c in CATS}
        for k, name, up, unit, dec, cat, req in METRICS:
            v = mine.get(k)
            eq = M.equiv(k, v) if enough(mine, k) else None
            zz = M.z(k, v, ref) if enough(mine, k) else None
            if eq:
                my_eq[k].append(math.log(eq))
            if zz is not None:
                my_z[k].append(zz)
            cats[cat].append({"key": k, "nombre": name, "valor": v, "unidad": unit, "dec": dec,
                              "equiv": eq, "z": zz, "veredicto": verdict(zz)})
        cat_out = []
        for c in CATS:
            eqs = [math.log(x["equiv"]) for x in cats[c] if x["equiv"]]
            zs = [x["z"] for x in cats[c] if x["z"] is not None]
            ce = int(round(math.exp(np.mean(eqs)) / 50) * 50) if eqs else None
            cat_out.append({"nombre": c, "equiv": ce, "veredicto": verdict(float(np.mean(zs)) if zs else None), "metricas": cats[c]})
        # consejos de la partida: las métricas que más bajan respecto a tu nivel
        weak = sorted([x for c in cats.values() for x in c if x["z"] is not None and x["z"] < -0.35],
                      key=lambda x: x["z"])
        tips = [{"titulo": x["nombre"], "texto": ADVICE[x["key"]], "equiv": x["equiv"]} for x in weak[:3]]
        strong = sorted([x for c in cats.values() for x in c if x["z"] is not None and x["z"] > 0.6],
                        key=lambda x: -x["z"])[:2]
        u = mine.get("utilidad", {})
        if u.get("utilidad_perdida", 0) >= 2000 and len(tips) < 3:
            tips.append({"titulo": "Utilidad sin usar", "equiv": None,
                         "texto": f"Moriste {int(u.get('muertes_con_utilidad', 0))} veces con granadas encima ({int(u['utilidad_perdida'])} $ tirados). Si ves que vas a pelear, lanza antes lo que lleves."})
        if mine.get("giro_tarde", 0) >= 2 and len(tips) < 3:
            tips.append({"titulo": "Giros tardíos", "equiv": None,
                         "texto": f"{int(mine['giro_tarde'])} veces te mató alguien que apareció lejos de tu mira y no llegaste a girarte. Si se repite, sube la sensibilidad un 10-15 %."})
        players = []
        for r in [r for r in rows if r["_m"] == mi]:
            players.append({"name": r["name"], "team": r["team"], "me": r["_sid"] == meid, "k": r["kills"], "d": r["deaths"],
                            "a": r.get("assists", 0), "adr": r["adr"], "premier": r.get("premier") or None,
                            "nivel": M.level(r)})
        out["partidas"].append({
            "demo": m["demo"], "mapa": m["map"], "fecha": m.get("fecha", 0), "score": m.get("score"),
            "premier": mine.get("premier"), "delta": mine.get("premier_delta"), "nivel": M.level(mine),
            "k": mine["kills"], "d": mine["deaths"], "a": mine.get("assists", 0), "adr": mine["adr"], "hs": mine.get("hs_pct"),
            "categorias": cat_out, "consejos": tips,
            "fuertes": [{"nombre": x["nombre"], "equiv": x["equiv"]} for x in strong],
            "utilidad": u, "calls": m.get("calls") or {}, "jugadores": players,
            "giro_tarde": mine.get("giro_tarde", 0), "giro_ok": mine.get("giro_ok", 0),
        })
    # general: tus métricas medias en rango equivalente
    last = out["partidas"][-1] if out["partidas"] else {}
    cur = (last.get("premier") or 0) + (last.get("delta") or 0)
    avg = {k: int(round(math.exp(np.mean(v)) / 50) * 50) for k, v in my_eq.items() if v}
    zavg = {k: float(np.mean(v)) for k, v in my_z.items() if len(v) >= 2}
    gen_weak = sorted([k for k in zavg if zavg[k] < -0.25], key=lambda k: zavg[k])
    gen_strong = sorted([k for k in zavg if zavg[k] > 0.4], key=lambda k: -zavg[k])
    gtips = [{"titulo": MET[k][1], "texto": ADVICE[k], "equiv": avg.get(k)} for k in gen_weak[:2]]
    gt = sum(p["giro_tarde"] for p in out["partidas"])
    gd = sum(p["d"] for p in out["partidas"]) or 1
    rate = gt / gd
    sens = None
    if cm360:
        base = f"Juegas a {cm360:.0f} cm/360 (sensibilidad baja). "
        if rate > M.giro_p75:
            sens = base + f"Te cuesta girarte: el {rate*100:.0f} % de tus muertes son enemigos que aparecen lejos de tu mira y no llegas (lo normal es {M.giro_med*100:.0f} %). Prueba a subirla un 10-15 %."
        elif rate > M.giro_med * 1.3:
            sens = base + f"El {rate*100:.0f} % de tus muertes son por no llegar a girarte, algo más que la media ({M.giro_med*100:.0f} %) pero dentro de lo normal. No hace falta cambiarla; si notas que no llegas a los lados, súbela un 5-10 %."
        else:
            sens = base + f"Pero te giras a tiempo: solo el {rate*100:.0f} % de tus muertes son por no llegar (media {M.giro_med*100:.0f} %). Está bien así, no la cambies."
    levels = [p["nivel"] for p in out["partidas"] if p["nivel"]]
    out["general"] = {
        "premier": cur, "nivel": int(round(math.exp(np.mean(np.log(levels))) / 50) * 50) if levels else None,
        "consejos": gtips, "fuertes": [{"nombre": MET[k][1], "equiv": avg.get(k)} for k in gen_strong[:3]],
        "sensibilidad": sens,
        "metricas": [{"key": k, "nombre": MET[k][1], "categoria": MET[k][5], "equiv": avg.get(k),
                      "veredicto": verdict(zavg.get(k))} for k in MET],
    }
    return out
