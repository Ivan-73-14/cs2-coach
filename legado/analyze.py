#!/usr/bin/env python3
"""CS2 Coach — prototipo del analizador de demos (fase 1).

Uso: analyze.py DEMO.dem [--steamid ID] [--dpi 800] [--sens 0.51]
Saca métricas de los 10 jugadores, compara al jugador objetivo con el lobby,
escribe un informe en castellano y guarda un resumen JSON pequeño.
"""
import argparse, json, math, os, sys
from collections import defaultdict
import numpy as np
import pandas as pd
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from demoparser2 import DemoParser

TICKRATE = 64
STEP = 4                      # muestreo de posiciones: 16 Hz
HEAR_DIST = 1100              # unidades: pasos audibles aprox.
FAR_DIST = 2500
FLOOR_DEG = 12             # más abajo que esto al moverse = mirar al suelo               # sin enemigos cerca: andar con shift sobra
DEFAULT_STEAMID = ""  # tu SteamID64

MAX_SPEED = {  # velocidad máxima por arma (unidades/s); preciso si <= 34 %
    "ak47": 215, "m4a1": 225, "m4a1_silencer": 225, "galilar": 215, "famas": 220,
    "aug": 220, "sg556": 210, "awp": 200, "ssg08": 230, "scar20": 215, "g3sg1": 215,
    "deagle": 230, "revolver": 220, "glock": 240, "hkp2000": 240, "usp_silencer": 240,
    "p250": 240, "fiveseven": 240, "tec9": 240, "cz75a": 240, "elite": 240,
    "mac10": 240, "mp9": 240, "mp7": 220, "mp5sd": 235, "ump45": 230, "p90": 230,
    "bizon": 240, "m249": 195, "negev": 150,
}
NO_GUN = ("knife", "bayonet", "grenade", "flashbang", "smokegrenade", "molotov",
          "incgrenade", "decoy", "c4", "taser", "healthshot")


def ang_diff(a, b):
    return (a - b + 180.0) % 360.0 - 180.0


def view_angles_to(src, dst):
    """yaw/pitch (convención Source: pitch positivo = abajo) de src a dst."""
    dx, dy, dz = dst[0] - src[0], dst[1] - src[1], dst[2] - src[2]
    yaw = math.degrees(math.atan2(dy, dx))
    pitch = -math.degrees(math.atan2(dz, math.hypot(dx, dy)))
    return yaw, pitch


def seg_point_dist(a, b, c):
    a, b, c = np.asarray(a), np.asarray(b), np.asarray(c)
    ab = b - a
    t = np.clip(np.dot(c - a, ab) / (np.dot(ab, ab) + 1e-9), 0, 1)
    return float(np.linalg.norm(a + t * ab - c))


def line_of_sight(p, map_name, S, ev):
    """vis[t][(v,q)] = True si v puede ver la cabeza de q (paredes y humos)."""
    from awpy import VisibilityChecker
    chk = VisibilityChecker(map_name)
    A, B = S["A"], S["B"]
    T, N = A["X"].shape
    sm = ev.get("smokegrenade_detonate", pd.DataFrame())
    try:
        se = p.parse_event("smokegrenade_expired")
        exp = dict(zip(se["entityid"], se["tick"]))
    except Exception:
        exp = {}
    smokes = [(r.tick, exp.get(r.entityid, r.tick + 22 * TICKRATE), (r.x, r.y, r.z + 60)) for r in sm.itertuples()] if len(sm) else []
    starts, ends, keys = [], [], []
    for t in range(T):
        if not B["live"][t].any():
            continue
        for v in range(N):
            if not B["alive"][t, v]:
                continue
            for q in range(v + 1, N):
                if not B["alive"][t, q] or A["team"][t, v] == A["team"][t, q]:
                    continue
                starts.append(eye(S, t, v)); ends.append(eye(S, t, q)); keys.append((t, v, q))
    ok = chk.is_visible_many(np.array(starts, np.float32), np.array(ends, np.float32)).to_numpy() if keys else []
    vis = [dict() for _ in range(T)]
    for (t, v, q), o, a_, b_ in zip(keys, ok, starts, ends):
        if o and smokes:
            tick = S["ticks"][t]
            for t0, t1, c in smokes:
                if t0 + 3 * TICKRATE <= tick <= t1 and seg_point_dist(a_, b_, c) < 140:
                    o = False
                    break
        vis[t][(v, q)] = bool(o); vis[t][(q, v)] = bool(o)
    return vis, smokes


def load(path):
    p = DemoParser(path)
    header = p.parse_header()
    ev = {}
    for name in ["player_death", "player_hurt", "weapon_fire", "player_footstep",
                 "player_blind", "round_freeze_end", "round_officially_ended",
                 "smokegrenade_detonate", "flashbang_detonate", "hegrenade_detonate",
                 "inferno_startburn", "rank_update", "round_announce_match_start", "bomb_planted"]:
        try:
            ev[name] = p.parse_event(name, player=["team_num"] if name in ("player_death", "player_hurt", "player_blind") else [])
        except Exception:
            ev[name] = pd.DataFrame()
    last = int(max(ev["player_death"]["tick"].max(), ev["round_officially_ended"]["tick"].max()))
    ticks = list(range(0, last + STEP, STEP))
    props = ["X", "Y", "Z", "pitch", "yaw", "is_walking", "is_alive", "ducking", "team_num",
             "active_weapon_name", "approximate_spotted_by", "is_freeze_period",
             "is_warmup_period", "total_rounds_played", "last_place_name", "health"]
    df = p.parse_ticks(props, ticks=ticks)
    return p, header, ev, df


def build(df):
    df = df.copy()
    df["steamid"] = df["steamid"].astype(str)
    players = sorted(df["steamid"].unique())
    idx = {s: i for i, s in enumerate(players)}
    tlist = np.array(sorted(df["tick"].unique()))
    tpos = {t: i for i, t in enumerate(tlist)}
    T, N = len(tlist), len(players)
    A = {k: np.full((T, N), np.nan) for k in ["X", "Y", "Z", "pitch", "yaw", "team", "hp"]}
    B = {k: np.zeros((T, N), bool) for k in ["alive", "walk", "duck", "live"]}
    weap = np.full((T, N), "", object)
    place = np.full((T, N), "", object)
    spotted_by = [[()] * N for _ in range(T)]
    rnd = np.zeros(T, int)
    ti = df["tick"].map(tpos).to_numpy()
    pi = df["steamid"].map(idx).to_numpy()
    for k, c in [("X", "X"), ("Y", "Y"), ("Z", "Z"), ("pitch", "pitch"), ("yaw", "yaw"),
                 ("team", "team_num"), ("hp", "health")]:
        A[k][ti, pi] = df[c].to_numpy(float)
    B["alive"][ti, pi] = df["is_alive"].fillna(False).to_numpy(bool)
    B["walk"][ti, pi] = df["is_walking"].fillna(False).to_numpy(bool)
    B["duck"][ti, pi] = df["ducking"].fillna(False).to_numpy(bool)
    live = ~(df["is_freeze_period"].fillna(True).to_numpy(bool) | df["is_warmup_period"].fillna(True).to_numpy(bool))
    B["live"][ti, pi] = live
    weap[ti, pi] = df["active_weapon_name"].fillna("").to_numpy(object)
    place[ti, pi] = df["last_place_name"].fillna("").to_numpy(object)
    rnd[ti] = df["total_rounds_played"].fillna(0).to_numpy(int) + 1
    for t, p_, s in zip(ti, pi, df["approximate_spotted_by"]):
        spotted_by[t][p_] = tuple(str(x) for x in s) if s is not None else ()
    # velocidad horizontal
    dx = np.diff(A["X"], axis=0, prepend=np.nan)
    dy = np.diff(A["Y"], axis=0, prepend=np.nan)
    speed = np.hypot(dx, dy) * TICKRATE / STEP
    speed[speed > 450] = np.nan  # teletransportes / respawn
    return dict(players=players, idx=idx, ticks=tlist, tpos=tpos, A=A, B=B, weap=weap,
                place=place, spotted_by=spotted_by, rnd=rnd, speed=speed)


def nearest_sample(S, tick):
    i = np.searchsorted(S["ticks"], tick)
    return int(min(max(i, 0), len(S["ticks"]) - 1))


def eye(S, t, p):
    A, B = S["A"], S["B"]
    return (A["X"][t, p], A["Y"][t, p], A["Z"][t, p] + (46 if B["duck"][t, p] else 64))


def enemy_dist(S):
    """distancia al enemigo vivo más cercano, (T,N)."""
    A, B = S["A"], S["B"]
    T, N = A["X"].shape
    out = np.full((T, N), np.inf)
    for p in range(N):
        for q in range(N):
            if p == q:
                continue
            d = np.sqrt((A["X"][:, p] - A["X"][:, q]) ** 2 + (A["Y"][:, p] - A["Y"][:, q]) ** 2 +
                        (A["Z"][:, p] - A["Z"][:, q]) ** 2)
            enemy = (A["team"][:, p] != A["team"][:, q]) & B["alive"][:, q]
            out[:, p] = np.where(enemy & (d < out[:, p]), d, out[:, p])
    return out


def round_clock(freeze_ticks, tick):
    prev = [f for f in freeze_ticks if f <= tick]
    if not prev:
        return "?"
    el = (tick - prev[-1]) / TICKRATE
    return f"{int(el // 60)}:{int(el % 60):02d}"


def analyze(path, me, dpi, sens):
    p, header, ev, df = load(path)
    S = build(df)
    A, B, speed = S["A"], S["B"], S["speed"]
    P, idx = S["players"], S["idx"]
    T, N = A["X"].shape
    names = df.drop_duplicates("steamid").set_index(df.drop_duplicates("steamid")["steamid"].astype(str))["name"].to_dict()
    freeze = sorted(ev["round_freeze_end"]["tick"].tolist())
    start_tick = int(ev["round_announce_match_start"]["tick"].max()) if len(ev["round_announce_match_start"]) else freeze[0]
    freeze = [f for f in freeze if f >= start_tick]
    n_rounds = max(len(freeze), 1)
    liveA = B["live"] & B["alive"] & (S["ticks"][:, None] >= start_tick)
    edist = enemy_dist(S)
    M = {s: defaultdict(float) for s in P}
    EX = {s: defaultdict(list) for s in P}  # ejemplos concretos

    def when(tick):
        return f"ronda {S['rnd'][nearest_sample(S, tick)]}, {round_clock(freeze, tick)}"

    # ---------- 1. Mirar al suelo al moverse ----------
    for s in P:
        i = idx[s]
        mv = liveA[:, i] & (speed[:, i] > 100)
        contact = mv & (edist[:, i] < 1500)
        pit = A["pitch"][:, i]
        M[s]["mov_samples"] = int(mv.sum())
        M[s]["suelo_pct"] = float((pit[mv] > FLOOR_DEG).mean() * 100) if mv.any() else 0
        M[s]["suelo_contacto_pct"] = float((pit[contact] > FLOOR_DEG).mean() * 100) if contact.any() else 0
        M[s]["pitch_mov_mediana"] = float(np.nanmedian(pit[mv])) if mv.any() else 0
        # ejemplos: tramos largos mirando abajo con enemigo cerca
        bad = contact & (pit > FLOOR_DEG)
        runs, t = [], 0
        while t < T:
            if bad[t]:
                u = t
                while u < T and bad[u]:
                    u += 1
                if u - t >= 8:  # >= 0,5 s
                    runs.append((t, u))
                t = u
            t += 1
        for a, b in runs[:6]:
            EX[s]["suelo"].append(f"{when(S['ticks'][a])} ({S['place'][a, i] or '?'}): "
                                  f"{(b - a) * STEP / TICKRATE:.1f} s mirando al suelo con un enemigo a {edist[a, i]:.0f} u")

    # ---------- 2. Shift / pasos (con contexto) ----------
    # Un paso es un fallo solo si: hay un enemigo a distancia de oírlo, vas solo, ningún
    # enemigo te ha visto en los últimos 4 s, no hay tiros cerca en los últimos 3 s y la
    # bomba no está plantada. Correr en grupo (ejecución, fingir rotación) no cuenta.
    plant_ticks = sorted(ev["bomb_planted"]["tick"].tolist()) if len(ev.get("bomb_planted", [])) else []
    def planted(tick):
        r = S["rnd"][nearest_sample(S, tick)]
        return any(S["rnd"][nearest_sample(S, pt)] == r and pt <= tick for pt in plant_ticks)
    fs = ev["player_footstep"]
    fs = fs[fs["tick"] >= start_tick].copy() if len(fs) else fs
    fs["sid"] = fs["user_steamid"].astype(str)
    fs_t = fs["tick"].to_numpy()
    fs_sid = fs["sid"].to_numpy()
    shots = ev["weapon_fire"][["tick", "user_steamid"]].copy()
    shots["sid"] = shots["user_steamid"].astype(str)
    shot_t = shots["tick"].to_numpy(); shot_sid = shots["sid"].to_numpy()
    for s in P:
        M[s]["pasos_total"] = 0; M[s]["pasos_cerca_enemigo"] = 0; M[s]["pasos_malos"] = 0
    for s, g in fs.groupby("sid"):
        if s not in idx:
            continue
        i = idx[s]
        M[s]["pasos_total"] = int(len(g))
        last_ex = -10**9
        for tick in g["tick"]:
            t = nearest_sample(S, tick)
            if not edist[t, i] < HEAR_DIST:
                continue
            M[s]["pasos_cerca_enemigo"] += 1
            if planted(tick):
                continue
            myteam = A["team"][t, i]
            # ¿te ha visto ya algún enemigo?
            t4 = max(t - 4 * TICKRATE // STEP, 0)
            seen = any(viewer in idx and A["team"][u, idx[viewer]] != myteam
                       for u in range(t4, t + 1) for viewer in S["spotted_by"][u][i])
            if seen:
                continue
            # ¿vas en grupo? compañero a <700 u que también hace ruido (±1 s)
            mates = [k for k in range(N) if k != i and A["team"][t, k] == myteam and B["alive"][t, k]
                     and math.dist(eye(S, t, i), eye(S, t, k)) < 700]
            if mates:
                lo, hi = np.searchsorted(fs_t, [tick - TICKRATE, tick + TICKRATE])
                mate_ids = {P[k] for k in mates}
                if any(x in mate_ids for x in fs_sid[lo:hi]):
                    continue
            # ¿hay pelea cerca? disparos de cualquiera a <1200 u en los últimos 3 s
            lo, hi = np.searchsorted(shot_t, [tick - 3 * TICKRATE, tick])
            fight = False
            for x in shot_sid[lo:hi]:
                if x in idx and B["alive"][t, idx[x]] and math.dist(eye(S, t, i), eye(S, t, idx[x])) < 1200:
                    fight = True
                    break
            if fight:
                continue
            M[s]["pasos_malos"] += 1
            if tick - last_ex > 5 * TICKRATE and len(EX[s]["pasos"]) < 6:
                EX[s]["pasos"].append(f"{when(tick)} ({S['place'][t, i] or '?'}): corriendo solo y sin que te hayan visto, con un enemigo a {edist[t, i]:.0f} u")
                last_ex = tick
    for s in P:
        i = idx[s]
        slow_far = liveA[:, i] & B["walk"][:, i] & (speed[:, i] > 40) & (edist[:, i] > FAR_DIST)
        M[s]["shift_innecesario_s"] = float(slow_far.sum() * STEP / TICKRATE)
        M[s]["shift_innecesario_ronda"] = M[s]["shift_innecesario_s"] / n_rounds
        M[s]["pasos_cerca_por_ronda"] = M[s]["pasos_malos"] / n_rounds

    # ---------- 3. Counter-strafe (primer disparo de cada ráfaga) ----------
    wf = ev["weapon_fire"]
    wf = wf[(wf["tick"] >= start_tick)].copy()
    wf["w"] = wf["weapon"].str.replace("weapon_", "", regex=False)
    wf = wf[~wf["w"].str.contains("|".join(NO_GUN))]
    wf["sid"] = wf["user_steamid"].astype(str)
    firsts = []
    for s, g in wf.groupby("sid"):
        g = g.sort_values("tick")
        gap = g["tick"].diff().fillna(1e9)
        firsts.append(g[gap > 0.35 * TICKRATE])
    firsts = pd.concat(firsts) if firsts else wf.iloc[0:0]
    need = sorted(set(firsts["tick"].tolist()) | set((firsts["tick"] - 2).tolist()))
    vel = p.parse_ticks(["X", "Y", "Z"], ticks=need)
    vel["steamid"] = vel["steamid"].astype(str)
    pos = {(r.steamid, r.tick): (r.X, r.Y, r.Z) for r in vel.itertuples()}
    for s in P:
        M[s]["disparos"] = 0; M[s]["disparos_moviendo"] = 0; M[s]["disparos_aire"] = 0
    for r in firsts.itertuples():
        a, b = pos.get((r.sid, r.tick - 2)), pos.get((r.sid, r.tick))
        if not a or not b or r.sid not in M:
            continue
        v = math.hypot(b[0] - a[0], b[1] - a[1]) * TICKRATE / 2
        if v > 450:
            continue
        lim = 0.34 * MAX_SPEED.get(r.w, 230)
        M[r.sid]["disparos"] += 1
        if abs(b[2] - a[2]) > 3:
            M[r.sid]["disparos_aire"] += 1
        if v > lim:
            M[r.sid]["disparos_moviendo"] += 1
            if len(EX[r.sid]["strafe"]) < 6 and v > lim * 1.5:
                EX[r.sid]["strafe"].append(f"{when(r.tick)}: primer disparo con {r.w} a {v:.0f} u/s (preciso por debajo de {lim:.0f})")
    for s in P:
        M[s]["strafe_mal_pct"] = M[s]["disparos_moviendo"] / M[s]["disparos"] * 100 if M[s]["disparos"] else 0

    # ---------- 4. Colocación de mira (línea de visión real con la geometría del mapa) ----------
    vis, smokes_at = line_of_sight(p, header["map_name"], S, ev)
    errs = {s: [] for s in P}; verr = {s: [] for s in P}; fuera = {s: 0 for s in P}
    last_vis = {}  # (v,q) -> último índice visible
    for t in range(T):
        if S["ticks"][t] < start_tick or not B["live"][t].any():
            continue
        for (v, q), visible in vis[t].items():
            if not visible:
                continue
            prev = last_vis.get((v, q), -10**9)
            last_vis[(v, q)] = t
            if t - prev <= TICKRATE // STEP:  # mismo contacto (<1 s sin verse)
                continue
            src_, dst = eye(S, t, v), eye(S, t, q)
            d = math.dist(src_, dst)
            if d < 250:
                continue
            yaw_w, pit_w = view_angles_to(src_, dst)
            ey = ang_diff(A["yaw"][t, v], yaw_w)
            ep = A["pitch"][t, v] - pit_w  # + = apuntas por debajo
            if abs(ey) > 53:  # aparece fuera de pantalla: no es colocación de mira
                fuera[P[v]] += 1
                continue
            errs[P[v]].append(math.hypot(ey, ep))
            verr[P[v]].append(ep)
    for s in P:
        e = np.array(errs[s])
        M[s]["cp_n"] = int(len(e))
        M[s]["cp_mediana"] = float(np.median(e)) if len(e) else 0
        M[s]["cp_buena_pct"] = float((e < 5).mean() * 100) if len(e) else 0
        M[s]["cp_vertical_mediana"] = float(np.median(verr[s])) if verr[s] else 0
        M[s]["aparece_fuera_pct"] = fuera[s] / (fuera[s] + len(e)) * 100 if (fuera[s] + len(e)) else 0

    # ---------- 4b. Tiempo hasta el daño, giros (sensibilidad) ----------
    hurt_all = ev["player_hurt"]
    hurt_all = hurt_all[hurt_all["tick"] >= start_tick]
    hurt_by = defaultdict(list)
    for r in hurt_all.itertuples():
        hurt_by[(str(r.attacker_steamid), str(r.user_steamid))].append(int(r.tick))
    episodes = defaultdict(list)  # (v,q) -> ticks de inicio de contacto visual
    last_v = {}
    for t in range(T):
        if S["ticks"][t] < start_tick:
            continue
        for (v, q), visible in vis[t].items():
            if visible:
                if t - last_v.get((v, q), -10**9) > TICKRATE // STEP:
                    episodes[(v, q)].append(t)
                last_v[(v, q)] = t
    ttd = {s: [] for s in P}
    for (v, q), starts in episodes.items():
        hs = hurt_by.get((P[v], P[q]), [])
        for t in starts:
            tick = S["ticks"][t]
            yaw_w, _ = view_angles_to(eye(S, t, v), eye(S, t, q))
            if abs(ang_diff(A["yaw"][t, v], yaw_w)) > 53:
                continue
            j = np.searchsorted(hs, tick)
            if j < len(hs) and hs[j] - tick <= 3 * TICKRATE:
                ttd[P[v]].append((hs[j] - tick) / TICKRATE * 1000)
    # reacción: desde que ves al enemigo (en pantalla) hasta tu primer disparo
    AUTO = ("ak47", "m4a1", "m4a1_silencer", "galilar", "famas", "aug", "sg556", "mac10", "mp9", "mp7", "mp5sd",
            "ump45", "p90", "bizon", "m249", "negev", "cz75a")
    SHOTGUN = ("nova", "xm1014", "mag7", "sawedoff")
    gf = ev["weapon_fire"]
    gf = gf[gf["tick"] >= start_tick].copy()
    gf["w"] = gf["weapon"].str.replace("weapon_", "", regex=False)
    gf = gf[~gf["w"].str.contains("|".join(NO_GUN)) & ~gf["w"].isin(SHOTGUN)]
    gf["sid"] = gf["user_steamid"].astype(str)
    fires = {s_: g.sort_values("tick")[["tick", "w"]].to_numpy() for s_, g in gf.groupby("sid")}
    react = {s_: [] for s_ in P}
    for (v, q), starts in episodes.items():
        fv = fires.get(P[v])
        if fv is None or not len(fv):
            continue
        ft = fv[:, 0].astype(int)
        for t in starts:
            tick = S["ticks"][t]
            yaw_w, _ = view_angles_to(eye(S, t, v), eye(S, t, q))
            if abs(ang_diff(A["yaw"][t, v], yaw_w)) > 53:
                continue
            j = np.searchsorted(ft, tick)
            if j < len(ft) and ft[j] - tick <= 2 * TICKRATE:
                react[P[v]].append((ft[j] - tick) / TICKRATE * 1000)
    # precisión (solo con enemigo a la vista), primer disparo y control del recoil (balas 4+ de la ráfaga)
    hurt_w = defaultdict(list)
    for r in hurt_all.itertuples():
        hurt_w[str(r.attacker_steamid)].append((int(r.tick), str(r.weapon)))
    for s_ in P:
        M[s_]["reaccion_ms"] = float(np.median(react[s_])) if react[s_] else 0
        M[s_]["reaccion_n"] = len(react[s_])
        fv = fires.get(s_)
        hv = sorted(hurt_w.get(s_, []))
        ht = np.array([h[0] for h in hv]) if hv else np.array([], int)
        shots = hits = f_sh = f_hit = sp_sh = sp_hit = 0
        if fv is not None and len(fv):
            v = idx[s_]
            prev_t, prev_w, k = -10**9, None, 0
            for tick, w in fv:
                tick = int(tick)
                k = k + 1 if (w == prev_w and tick - prev_t <= 0.25 * TICKRATE) else 1
                prev_t, prev_w = tick, w
                t = nearest_sample(S, tick)
                if not any(vis[t].get((v, q)) for q in range(N) if q != v):
                    continue
                lo, hi = np.searchsorted(ht, [tick, tick + 3])
                hit = any(hv[x][1] not in ("hegrenade", "inferno", "molotov", "incgrenade", "planted_c4", "") for x in range(lo, hi))
                shots += 1; hits += hit
                if k == 1:
                    f_sh += 1; f_hit += hit
                if k >= 4 and w in AUTO:
                    sp_sh += 1; sp_hit += hit
        M[s_]["precision_pct"] = hits / shots * 100 if shots else 0
        M[s_]["precision_n"] = shots
        M[s_]["primer_disparo_pct"] = f_hit / f_sh * 100 if f_sh else 0
        M[s_]["primer_disparo_n"] = f_sh
        M[s_]["recoil_pct"] = sp_hit / sp_sh * 100 if sp_sh else 0
        M[s_]["recoil_n"] = sp_sh
    for s in P:
        M[s]["ttd_ms"] = float(np.median(ttd[s])) if ttd[s] else 0
        M[s]["ttd_n"] = len(ttd[s])
        M[s]["giro_tarde"] = 0; M[s]["giro_ok"] = 0
    dth0 = ev["player_death"]
    for r in dth0[dth0["tick"] >= start_tick].itertuples():
        v, a = str(r.user_steamid), str(r.attacker_steamid)
        if v not in idx or a not in idx or v == a:
            continue
        iv, ia = idx[v], idx[a]
        td = nearest_sample(S, r.tick)
        # muerte: ¿el asesino apareció lejos de tu mira y no llegaste a girarte a tiempo?
        st = [t for t in episodes.get((iv, ia), []) if td - 3 * TICKRATE // STEP <= t <= td]
        if st:
            t0 = st[-1]
            yw, _ = view_angles_to(eye(S, t0, iv), eye(S, t0, ia))
            if abs(ang_diff(A["yaw"][t0, iv], yw)) > 60 and (td - t0) * STEP >= 0.3 * TICKRATE:
                reached = any(abs(ang_diff(A["yaw"][u, iv], view_angles_to(eye(S, u, iv), eye(S, u, ia))[0])) < 20
                              for u in range(t0, td + 1))
                if not reached:
                    M[v]["giro_tarde"] += 1
                    EX[v]["giro"].append(f"{when(r.tick)}: {names.get(a, '?')} aparece a {abs(ang_diff(A['yaw'][t0, iv], yw)):.0f}° de tu mira y no llegas a girarte")
        # kill: ¿el enemigo apareció lejos de tu mira y aun así lo mataste? (giro bueno)
        st = [t for t in episodes.get((ia, iv), []) if td - 3 * TICKRATE // STEP <= t <= td]
        if st:
            t0 = st[-1]
            yw, _ = view_angles_to(eye(S, t0, ia), eye(S, t0, iv))
            if abs(ang_diff(A["yaw"][t0, ia], yw)) > 60:
                M[a]["giro_ok"] += 1

    # ---------- 4c. Utilidad detallada ----------
    U = {s: defaultdict(float) for s in P}
    wfu = ev["weapon_fire"]
    wfu = wfu[wfu["tick"] >= start_tick]
    kind = {"weapon_flashbang": "flash", "weapon_smokegrenade": "humo", "weapon_hegrenade": "he",
            "weapon_molotov": "molotov", "weapon_incgrenade": "molotov", "weapon_decoy": "decoy"}
    for r in wfu.itertuples():
        k = kind.get(r.weapon)
        if k and str(r.user_steamid) in U:
            U[str(r.user_steamid)][k + "_tiradas"] += 1
    blind = ev["player_blind"]
    eff_flash = defaultdict(set)  # (lanzador, entity) -> enemigos cegados de verdad
    if len(blind):
        for r in blind[blind["tick"] >= start_tick].itertuples():
            a, v = str(r.attacker_steamid), str(r.user_steamid)
            if a not in idx or v not in idx or a == v:
                continue
            t = nearest_sample(S, r.tick)
            if not B["alive"][t, idx[v]]:
                continue
            if A["team"][t, idx[a]] == A["team"][t, idx[v]]:
                U[a]["flash_equipo_s"] += float(r.blind_duration)
                if r.blind_duration > 1.0:
                    U[a]["flash_equipo_n"] += 1
            else:
                U[a]["flash_enemigos_s"] += float(r.blind_duration)
                if r.blind_duration > 1.0:
                    U[a]["flash_enemigos_n"] += 1
                    eff_flash[(a, r.entityid)].add(v)
    for (a, _), vs in eff_flash.items():
        U[a]["flash_utiles"] += 1
    for r in dth0[dth0["tick"] >= start_tick].itertuples():
        if bool(r.assistedflash) and str(r.assister_steamid) in U:
            U[str(r.assister_steamid)]["flash_asistencias"] += 1
    for r in hurt_all.itertuples():
        a, v = str(r.attacker_steamid), str(r.user_steamid)
        if a not in idx or v not in idx or a == v:
            continue
        t = nearest_sample(S, r.tick)
        if A["team"][t, idx[a]] == A["team"][t, idx[v]]:
            continue
        if r.weapon == "hegrenade":
            U[a]["he_dmg"] += min(float(r.dmg_health), 100); U[a]["he_impactos"] += 1
        elif r.weapon in ("inferno", "molotov", "incgrenade"):
            U[a]["molotov_dmg"] += min(float(r.dmg_health), 100)
    # muertes con utilidad sin usar
    VAL = {"Flashbang": 200, "Smoke Grenade": 300, "High Explosive Grenade": 300, "Molotov": 400,
           "Incendiary Grenade": 500, "Decoy Grenade": 50}
    dticks = sorted({int(t) - 2 for t in dth0[dth0["tick"] >= start_tick]["tick"]})
    if dticks:
        inv = p.parse_ticks(["inventory"], ticks=dticks)
        inv["steamid"] = inv["steamid"].astype(str)
        invd = {(r.steamid, r.tick): r.inventory for r in inv.itertuples()}
        for r in dth0[dth0["tick"] >= start_tick].itertuples():
            v = str(r.user_steamid)
            if v not in U:
                continue
            items = invd.get((v, int(r.tick) - 2)) or []
            val = sum(VAL.get(x, 0) for x in items)
            if val:
                U[v]["muertes_con_utilidad"] += 1
                U[v]["utilidad_perdida"] += val
    for s in P:
        u = U[s]
        u["tiradas"] = sum(u[k + "_tiradas"] for k in ("flash", "humo", "he", "molotov"))
        # valor de la utilidad por ronda: efecto real, no porcentaje (tirar y no conseguir nada no suma)
        u["valor_ronda"] = (u["flash_enemigos_s"] + 4 * u["flash_asistencias"] + u["he_dmg"] / 10 + u["molotov_dmg"] / 10
                            + 0.8 * u["humo_tiradas"] - 0.7 * u["flash_equipo_s"]) / n_rounds
        M[s]["utilidad_valor_ronda"] = u["valor_ronda"]
        M[s]["utilidad_tiradas_ronda"] = u["tiradas"] / n_rounds
        M[s]["utilidad_perdida_ronda"] = u["utilidad_perdida"] / n_rounds
    UT = {s: {k: round(v, 2) for k, v in U[s].items()} for s in P}

    # ---------- 5. Muertes, trades, conciencia del mapa ----------
    dth = ev["player_death"]
    dth = dth[dth["tick"] >= start_tick].copy()
    for c in ("user_steamid", "attacker_steamid", "assister_steamid"):
        dth[c] = dth[c].astype(str)
    dth = dth.sort_values("tick")
    first_death_round = set()
    for s in P:
        for k in ("kills", "deaths", "assists", "hs", "muertes_tradeadas", "muertes_espalda",
                  "muertes_corriendo", "primera_muerte", "primera_kill", "info_ignorada", "info_ocasiones", "trades_hechos"):
            M[s][k] = 0
    rows = list(dth.itertuples())
    for j, r in enumerate(rows):
        v, a = r.user_steamid, r.attacker_steamid
        t = nearest_sample(S, r.tick)
        rd = S["rnd"][t]
        if a in M and a != v:
            if A["team"][t, idx[a]] != A["team"][t, idx[v]] if v in idx else True:
                M[a]["kills"] += 1
                M[a]["hs"] += int(bool(r.headshot))
        if r.assister_steamid in M:
            M[r.assister_steamid]["assists"] += 1
        if v not in M:
            continue
        M[v]["deaths"] += 1
        if rd not in first_death_round:
            first_death_round.add(rd)
            M[v]["primera_muerte"] += 1
            if a in M:
                M[a]["primera_kill"] += 1
        # trade: el asesino muere a manos de un compañero de la víctima en <5 s
        traded = False
        for r2 in rows[j + 1:]:
            if r2.tick - r.tick > 5 * TICKRATE:
                break
            if r2.user_steamid == a and r2.attacker_steamid in idx and v in idx and \
                    A["team"][t, idx[r2.attacker_steamid]] == A["team"][t, idx[v]]:
                traded = True
                M[r2.attacker_steamid]["trades_hechos"] += 1
                break
        M[v]["muertes_tradeadas"] += int(traded)
        tp = max(t - 1, 0)
        iv = idx[v]
        if a in idx:
            ia = idx[a]
            yaw_w, _ = view_angles_to(eye(S, tp, iv), eye(S, tp, ia))
            if abs(ang_diff(A["yaw"][tp, iv], yaw_w)) > 90:
                M[v]["muertes_espalda"] += 1
                EX[v]["espalda"].append(f"{when(r.tick)} ({S['place'][tp, iv] or '?'}): te mata {names.get(a, '?')} desde detrás/lado ({abs(ang_diff(A['yaw'][tp, iv], yaw_w)):.0f}° fuera de tu mira)")
        if speed[tp, iv] > 150:
            M[v]["muertes_corriendo"] += 1
            EX[v]["corriendo"].append(f"{when(r.tick)} ({S['place'][tp, iv] or '?'}): mueres corriendo a {speed[tp, iv]:.0f} u/s")
        if not traded:
            EX[v]["sin_trade"].append(f"{when(r.tick)} ({S['place'][tp, iv] or '?'}): muerte sin trade")
        # info: compañeros cerca del asesino que no reaccionan en 3 s
        if a in idx:
            ia = idx[a]
            t3 = min(t + 3 * TICKRATE // STEP, T - 1)
            for s in P:
                k = idx[s]
                if s == v or A["team"][t, k] != A["team"][t, iv] or not B["alive"][t, k] or not B["alive"][t3, k] or not B["alive"][t3, ia]:
                    continue
                dk = math.dist(eye(S, t, k), eye(S, t, ia))
                if dk > 1600:
                    continue
                # ¿está ocupado con otro enemigo que ve?
                busy = any(s in S["spotted_by"][t3][q] for q in range(N) if q != ia and A["team"][t3, q] != A["team"][t3, k] and B["alive"][t3, q])
                if busy:
                    continue
                M[s]["info_ocasiones"] += 1
                yaw_w, _ = view_angles_to(eye(S, t3, k), eye(S, t3, ia))
                off = abs(ang_diff(A["yaw"][t3, k], yaw_w))
                if off > 100:
                    M[s]["info_ignorada"] += 1
                    EX[s]["info"].append(f"{when(r.tick)}: matan a {names.get(v, '?')} a {dk:.0f} u de ti ({S['place'][t, ia] or '?'}), "
                                         f"3 s después sigues mirando a {off:.0f}° de donde está el asesino ({S['place'][t, k] or '?'})")

    # ---------- 6. Daño y utilidad ----------
    hurt = ev["player_hurt"]
    hurt = hurt[hurt["tick"] >= start_tick].copy()
    for s in P:
        for k in ("dmg", "dmg_he", "dmg_molotov", "flash_enemigos_s", "flash_equipo_s", "humos"):
            M[s][k] = 0.0
    for r in hurt.itertuples():
        a, v = str(r.attacker_steamid), str(r.user_steamid)
        if a not in idx or v not in idx or a == v:
            continue
        t = nearest_sample(S, r.tick)
        if A["team"][t, idx[a]] == A["team"][t, idx[v]]:
            continue
        d = min(float(r.dmg_health), 100.0)
        M[a]["dmg"] += d
        if r.weapon == "hegrenade":
            M[a]["dmg_he"] += d
        elif r.weapon in ("inferno", "molotov", "incgrenade"):
            M[a]["dmg_molotov"] += d
    bl = ev["player_blind"]
    if len(bl):
        for r in bl[bl["tick"] >= start_tick].itertuples():
            a, v = str(r.attacker_steamid), str(r.user_steamid)
            if a not in idx or v not in idx or a == v:
                continue
            t = nearest_sample(S, r.tick)
            k = "flash_equipo_s" if A["team"][t, idx[a]] == A["team"][t, idx[v]] else "flash_enemigos_s"
            M[a][k] += float(r.blind_duration)
    sm = ev["smokegrenade_detonate"]
    if len(sm):
        for s, c in sm[sm["tick"] >= start_tick]["user_steamid"].astype(str).value_counts().items():
            if s in M:
                M[s]["humos"] = int(c)
    for s in P:
        m = M[s]
        m["adr"] = m["dmg"] / n_rounds
        m["kpr"] = m["kills"] / n_rounds
        m["dpr"] = m["deaths"] / n_rounds
        m["hs_pct"] = m["hs"] / m["kills"] * 100 if m["kills"] else 0
        m["trade_pct"] = m["muertes_tradeadas"] / m["deaths"] * 100 if m["deaths"] else 0
        m["espalda_pct"] = m["muertes_espalda"] / m["deaths"] * 100 if m["deaths"] else 0
        m["info_ignorada_pct"] = m["info_ignorada"] / m["info_ocasiones"] * 100 if m["info_ocasiones"] else 0

    # ---------- 7. Premier real (para calibrar) ----------
    rank = {}
    ru = ev["rank_update"]
    for r in ru.itertuples():
        rank[str(r.user_steamid)] = int(r.rank_old)
    t_start = nearest_sample(S, start_tick + 5 * TICKRATE)
    team_of = {s: int(np.nan_to_num(A["team"][t_start, idx[s]])) for s in P}

    C = calls_analysis(path, header["map_name"], S, vis, freeze, start_tick, me, names)
    score = None
    try:
        sc = p.parse_ticks(["team_rounds_total", "team_num"], ticks=[int(S["ticks"][-1])])
        sc["steamid"] = sc["steamid"].astype(str)
        myteam = int(sc[sc.steamid == me]["team_num"].iloc[0])
        tr = sc.groupby("team_num")["team_rounds_total"].max().to_dict()
        score = [int(tr.get(myteam, 0)), int(max(v for k, v in tr.items() if k != myteam))]
    except Exception:
        pass
    return dict(header=header, n_rounds=n_rounds, M=M, EX=EX, names=names, rank=rank, calls=C, score=score, UT=UT,
                team_of=team_of, players=P, me=me, dpi=dpi, sens=sens,
                rank_change={str(r.user_steamid): float(r.rank_change) for r in ru.itertuples()})


# ---------------- Calls de voz ----------------
SESSIONS = os.path.expanduser("~/.local/share/cs2-coach/sesiones")


def find_session(map_name):
    import glob
    best = None
    for d in sorted(glob.glob(os.path.join(SESSIONS, "*_" + map_name))):
        if os.path.exists(os.path.join(d, "transcripcion.json")) and not os.path.exists(os.path.join(d, "demo.txt")):
            best = d
    return best


def calls_analysis(path, map_name, S, vis, freeze, start_tick, me, names):
    from calls import parse_call, sync_offset
    d = find_session(map_name)
    if not d or me not in S["idx"]:
        return None
    evs = [json.loads(l) for l in open(os.path.join(d, "eventos.jsonl"))]
    off, nsync = sync_offset([e for e in evs if e.get("tipo") == "estado"], freeze)
    if off is None or nsync < 3:
        return {"resumen": f"Hay audio de esta partida pero no he podido sincronizarlo con la demo ({nsync} rondas cuadran).",
                "ejemplos": [], "num": {}}
    frases = json.load(open(os.path.join(d, "transcripcion.json")))["frases"]
    A, B = S["A"], S["B"]
    T, N = A["X"].shape
    i = S["idx"][me]
    map_places = {x for x in np.unique(S["place"]) if x}
    tk = lambda t: int((t - off) * TICKRATE)
    step_s = TICKRATE // STEP  # muestras por segundo
    def fmt(tick):
        return f"ronda {S['rnd'][nearest_sample(S, tick)]}, {round_clock(freeze, tick)}"
    n = dict(mios=0, mios_ok=0, mios_mal=0, equipo=0, equipo_ok=0, reaccion_ocasiones=0, reaccionaste=0,
             avistamientos=0, sin_cantar=0, frases=len(frases))
    ex, lat = [], []
    mic_ticks = []
    for f in frases:
        tick = tk(f["t"])
        if tick < start_tick:
            continue
        if f["src"] == "mic":
            mic_ticks.append(tick)
        c = parse_call(f["texto"], map_places)
        if not c["info"]:
            continue
        t = nearest_sample(S, tick)
        myteam = A["team"][t, i]
        enemies = [q for q in range(N) if A["team"][t, q] != myteam and not np.isnan(A["team"][t, q])]
        w0, w1 = max(t - 6 * step_s, 0), min(t + 2 * step_s, T - 1)
        present = [max((sum(1 for q in enemies if B["alive"][u, q] and S["place"][u, q] in c["places"])
                        for u in range(w0, w1 + 1)), default=0)]
        real = present[0]
        ok = real > 0
        where = sorted({S["place"][t, q] for q in enemies if B["alive"][t, q] and S["place"][t, q]})
        tag = "tú" if f["src"] == "mic" else "equipo"
        if f["src"] == "mic":
            n["mios"] += 1; n["mios_ok"] += ok; n["mios_mal"] += (not ok)
            if ok:
                # latencia: desde que viste a alguien en esa zona
                seen = [u for u in range(max(t - 10 * step_s, 0), t + 1)
                        if any(vis[u].get((i, q)) and S["place"][u, q] in c["places"] for q in enemies)]
                if seen:
                    lat.append((t - seen[0]) / step_s)
            else:
                ex.append(f"{fmt(tick)} — dices «{f['texto']}» pero allí no había nadie (estaban en: {', '.join(where) or '?'})")
        else:
            n["equipo"] += 1; n["equipo_ok"] += ok
            if ok and B["alive"][t, i]:
                tgt = [q for q in enemies if B["alive"][t, q] and S["place"][t, q] in c["places"]]
                if tgt and min(math.dist(eye(S, t, i), eye(S, t, q)) for q in tgt) < 1500:
                    n["reaccion_ocasiones"] += 1
                    reacted = False
                    for u in range(t, min(t + 4 * step_s, T - 1) + 1):
                        if not B["alive"][u, i]:
                            break
                        for q in tgt:
                            yw, _ = view_angles_to(eye(S, u, i), eye(S, u, q))
                            if abs(ang_diff(A["yaw"][u, i], yw)) < 45:
                                reacted = True
                    n["reaccionaste"] += reacted
                    if not reacted:
                        ex.append(f"{fmt(tick)} — te cantan «{f['texto']}» (cierto, a <1500 u de ti) y en 4 s no miras hacia allí")
        if c["count"] and ok and c["count"] != real and len(ex) < 12:
            ex.append(f"{fmt(tick)} — {tag}: «{f['texto']}» dice {c['count']}, había {real}")
    # avistamientos tuyos sin cantar
    mic_ticks = np.array(sorted(mic_ticks))
    last = {}
    for t in range(T):
        if S["ticks"][t] < start_tick or not B["alive"][t, i]:
            continue
        for (v, q), visible in vis[t].items():
            if v != i or not visible:
                continue
            prev = last.get(q, -10**9); last[q] = t
            if t - prev <= 3 * step_s:
                continue
            if t + 2 * step_s >= T or not B["alive"][t + 2 * step_s, i]:
                continue  # moriste al momento: no da tiempo a cantar
            n["avistamientos"] += 1
            tick = S["ticks"][t]
            near = len(mic_ticks) and np.any((mic_ticks > tick - TICKRATE) & (mic_ticks < tick + 5 * TICKRATE))
            if not near:
                n["sin_cantar"] += 1
                if sum("no dices nada" in e for e in ex) < 5:
                    ex.append(f"{fmt(tick)} — ves a {names.get(S['players'][q], '?')} en {S['place'][t, q] or '?'} y no dices nada")
    open(os.path.join(d, "demo.txt"), "w").write(os.path.basename(path))
    pct = lambda a, b: f"{a / b * 100:.0f}%" if b else "—"
    res = (f"Audio sincronizado con la demo ({nsync} rondas cuadran). {n['frases']} frases transcritas.\n"
           f"- Tus calls con info: {n['mios']}, correctos {pct(n['mios_ok'], n['mios'])}"
           + (f", tardas de mediana {np.median(lat):.1f} s desde que los ves" if lat else "") + ".\n"
           f"- Enemigos que viste y no cantaste: {n['sin_cantar']} de {n['avistamientos']} ({pct(n['sin_cantar'], n['avistamientos'])}).\n"
           f"- Calls del equipo: {n['equipo']}, correctos {pct(n['equipo_ok'], n['equipo'])}. "
           f"Cuando era cerca de ti, miraste hacia allí en {n['reaccionaste']} de {n['reaccion_ocasiones']}.")
    n["latencia_mediana"] = float(np.median(lat)) if lat else None
    return {"resumen": res, "ejemplos": ex[:12], "num": n, "sesion": d}


# ---------------- Estimación de nivel (v0, SIN calibrar) ----------------
# Pesos a ojo; se sustituirán por un modelo entrenado con el Premier real de muchas demos.
RATING_FEATURES = [  # (métrica, peso, mayor_es_mejor)
    ("adr", 1.2, True), ("kpr", 0.8, True), ("dpr", 0.8, False), ("trade_pct", 0.3, True),
    ("cp_mediana", 1.0, False), ("strafe_mal_pct", 0.7, False), ("suelo_contacto_pct", 0.5, False),
    ("espalda_pct", 0.4, False), ("pasos_cerca_por_ronda", 0.3, False), ("info_ignorada_pct", 0.3, False),
]


def estimate_levels(R):
    P = [s for s in R["players"] if R["M"][s]["deaths"] + R["M"][s]["kills"] > 0]
    X = np.array([[R["M"][s][f] for f, _, _ in RATING_FEATURES] for s in P], float)
    mu, sd = X.mean(0), X.std(0) + 1e-9
    z = (X - mu) / sd
    w = np.array([wt * (1 if up else -1) for _, wt, up in RATING_FEATURES])
    score = z @ w / np.abs(w).sum()
    ranks = [R["rank"].get(s, 0) for s in P]
    lobby = np.mean([r for r in ranks if r > 0]) if any(ranks) else 0
    # ~1 desviación de rendimiento ≈ 2500 de Premier (a ojo, pendiente de calibrar)
    return {s: (float(sc), int(max(1000, lobby + sc * 2500 / max(score.std(), 1e-9) * 0.5))) for s, sc in zip(P, score)}, lobby


# ---------------- Informe ----------------
def report(R):
    M, me, names = R["M"], R["me"], R["names"]
    m = M[me]
    others = [s for s in R["players"] if s != me]
    def lob(k):
        return float(np.median([M[s][k] for s in others]))
    L = []
    h = R["header"]
    L.append(f"# Informe de {names[me]} — {h['map_name']} ({R['n_rounds']} rondas)")
    rc = R["rank_change"].get(me)
    L.append(f"Premier: {R['rank'].get(me, '?')} → {R['rank'].get(me, 0) + int(rc or 0)} ({'+' if (rc or 0) >= 0 else ''}{int(rc or 0)})\n")

    L.append("## Números básicos (vs mediana del lobby)")
    for k, lab, fmt in [("kills", "Kills", "{:.0f}"), ("deaths", "Muertes", "{:.0f}"), ("adr", "ADR", "{:.0f}"),
                        ("hs_pct", "% HS", "{:.0f}%"), ("trade_pct", "Muertes tradeadas", "{:.0f}%"),
                        ("primera_kill", "Primeras kills", "{:.0f}"), ("primera_muerte", "Primeras muertes", "{:.0f}")]:
        L.append(f"- {lab}: {fmt.format(m[k])}  (lobby {fmt.format(lob(k))})")

    lv, lobby = estimate_levels(R)
    L.append(f"\n## Nivel estimado en esta partida (v0, sin calibrar — media real del lobby {lobby:.0f})")
    for team in sorted(set(R["team_of"].values())):
        L.append(f"**{'CT' if team == 3 else 'T'} de inicio:**")
        for s in sorted([s for s in lv if R["team_of"][s] == team], key=lambda s: -lv[s][1]):
            tag = " ← tú" if s == me else ""
            L.append(f"- {names[s]}: juega como ~{lv[s][1]}  (Premier real {R['rank'].get(s) or '?'}){tag}")

    L.append("\n## Entrenador")
    tips = []
    def cmp(val, ref, worse_if_higher=True, margin=1.15):
        return val > ref * margin if worse_if_higher else val < ref / margin

    # sensibilidad
    if R["dpi"] and R["sens"]:
        cm = 360 / (0.022 * R["sens"] * R["dpi"]) * 2.54
        tips.append(("Sensibilidad", f"Tienes {R['sens']} a {R['dpi']} DPI = {R['sens'] * R['dpi']:.0f} eDPI ≈ {cm:.0f} cm/360. "
                     "Es muy baja (lo típico está entre 35 y 60 cm/360)." if cm > 70 else f"{cm:.0f} cm/360, dentro de lo normal.",
                     [f"Muertes desde detrás/lado: {m['espalda_pct']:.0f}% (lobby {lob('espalda_pct'):.0f}%). "
                      + ("Si además te cuesta girarte a tiempo, prueba a subir un 10-15 %." if m['espalda_pct'] > lob('espalda_pct') else "No se ve que te maten por no girarte a tiempo.")]))
    # suelo
    sv, sl = m["suelo_contacto_pct"], lob("suelo_contacto_pct")
    tips.append(("Mirar al suelo al moverte",
                 f"Con enemigos a menos de 1500 u, el {sv:.0f}% del tiempo que te mueves miras >{FLOOR_DEG}° hacia abajo (lobby {sl:.0f}%). "
                 + ("Mal: lleva la mira a la altura de la cabeza al moverte, sobre todo al asomar." if cmp(sv, max(sl, 3)) else "Bien."),
                 m and R["EX"][me]["suelo"]))
    # mira
    tips.append(("Colocación de mira",
                 f"Al ver a un enemigo, tu mira está de mediana a {m['cp_mediana']:.0f}° de su cabeza (lobby {lob('cp_mediana'):.0f}°); "
                 f"el {m['cp_buena_pct']:.0f}% de las veces a menos de 5° (lobby {lob('cp_buena_pct'):.0f}%); el {m['aparece_fuera_pct']:.0f}% de los enemigos te aparecen fuera de pantalla (lobby {lob('aparece_fuera_pct'):.0f}%). Desvío vertical medio {m['cp_vertical_mediana']:+.1f}° "
                 f"({'apuntas bajo' if m['cp_vertical_mediana'] > 2 else 'apuntas alto' if m['cp_vertical_mediana'] < -2 else 'altura correcta'}).", []))
    # strafe
    tips.append(("Counter-strafe",
                 f"{m['strafe_mal_pct']:.0f}% de tus primeros disparos fueron moviéndote (lobby {lob('strafe_mal_pct'):.0f}%), "
                 f"{int(m['disparos_aire'])} en el aire. " + ("Para antes de disparar (A↔D)." if cmp(m['strafe_mal_pct'], lob('strafe_mal_pct')) else ""),
                 R["EX"][me]["strafe"]))
    # pasos
    tips.append(("Shift",
                 f"{int(m['pasos_cerca_enemigo'])} pasos ruidosos con un enemigo a menos de {HEAR_DIST} u ({m['pasos_cerca_por_ronda']:.1f}/ronda, lobby {lob('pasos_cerca_por_ronda'):.1f}). "
                 f"Andando con shift sin nadie cerca: {m['shift_innecesario_s']:.0f} s (lobby {lob('shift_innecesario_s'):.0f} s).",
                 R["EX"][me]["pasos"]))
    # info / minimapa
    tips.append(("Lectura del minimapa",
                 f"Cuando matan a un compañero cerca de ti, en {int(m['info_ignorada'])} de {int(m['info_ocasiones'])} ocasiones seguías mirando a otro lado 3 s después "
                 f"({m['info_ignorada_pct']:.0f}%, lobby {lob('info_ignorada_pct'):.0f}%).", R["EX"][me]["info"]))
    tips.append(("Muertes",
                 f"Tradeadas {m['trade_pct']:.0f}% (lobby {lob('trade_pct'):.0f}%). Corriendo al morir: {int(m['muertes_corriendo'])}. Por la espalda/lado: {int(m['muertes_espalda'])}.",
                 R["EX"][me]["espalda"][:4] + R["EX"][me]["corriendo"][:4]))
    tips.append(("Utilidad",
                 f"Cegaste a enemigos {m['flash_enemigos_s']:.1f} s (lobby {lob('flash_enemigos_s'):.1f}) y a tu equipo {m['flash_equipo_s']:.1f} s (lobby {lob('flash_equipo_s'):.1f}). "
                 f"Daño de HE {m['dmg_he']:.0f}, de molotov {m['dmg_molotov']:.0f}. Humos: {int(m['humos'])}.", []))
    C = R.get("calls")
    if C:
        tips.append(("Comunicación", C["resumen"], C["ejemplos"]))
    # veredicto por apartado (para el panel): bien / mal / neutro
    v = {}
    v["Sensibilidad"] = "neutro"
    v["Mirar al suelo al moverte"] = "mal" if cmp(sv, max(sl, 3)) else "bien"
    cpm = lob("cp_mediana")
    v["Colocación de mira"] = "bien" if m["cp_mediana"] < cpm * 0.9 else "mal" if m["cp_mediana"] > cpm * 1.1 else "neutro"
    v["Counter-strafe"] = "mal" if cmp(m["strafe_mal_pct"], lob("strafe_mal_pct")) else "bien"
    v["Shift"] = "mal" if (m["pasos_cerca_por_ronda"] > lob("pasos_cerca_por_ronda") * 1.3 or m["shift_innecesario_s"] > lob("shift_innecesario_s") + 10) else "bien"
    v["Lectura del minimapa"] = "mal" if m["info_ignorada_pct"] > lob("info_ignorada_pct") + 5 else "bien"
    v["Muertes"] = "bien" if m["trade_pct"] >= lob("trade_pct") else "mal"
    v["Utilidad"] = "mal" if m["flash_equipo_s"] > m["flash_enemigos_s"] * 0.6 else "bien"
    v["Comunicación"] = "neutro"
    R["tips"] = [{"titulo": t, "texto": x, "ejemplos": list(e or [])[:8], "veredicto": v.get(t, "neutro")} for t, x, e in tips]
    R["lobby"] = {k: round(lob(k), 2) for k in ("kills", "deaths", "adr", "hs_pct", "trade_pct", "suelo_contacto_pct", "cp_mediana",
                                               "cp_buena_pct", "strafe_mal_pct", "pasos_cerca_por_ronda", "shift_innecesario_s",
                                               "info_ignorada_pct", "flash_enemigos_s", "flash_equipo_s", "espalda_pct", "primera_kill", "primera_muerte")}
    for title, txt, exs in tips:
        L.append(f"\n### {title}\n{txt}")
        for e in (exs or [])[:12 if title == 'Comunicación' else 5]:
            L.append(f"  - {e}")
    return "\n".join(L)


def match_date(path):
    from matchinfo import match_time
    rep = os.path.expanduser("~/.local/share/Steam/steamapps/common/Counter-Strike Global Offensive/game/csgo/replays")
    for f in (path + ".info", os.path.join(rep, os.path.basename(path) + ".info")):
        if os.path.exists(f):
            t = match_time(f)
            if t:
                return int(t)
    return int(os.path.getmtime(path))


def summary(R, path):
    lv, lobby = estimate_levels(R)
    keep = ["kills", "deaths", "assists", "adr", "hs_pct", "trade_pct", "suelo_pct", "suelo_contacto_pct",
            "cp_mediana", "cp_buena_pct", "aparece_fuera_pct", "pitch_mov_mediana", "cp_vertical_mediana", "strafe_mal_pct", "pasos_cerca_por_ronda",
            "shift_innecesario_s", "espalda_pct", "info_ignorada_pct", "flash_enemigos_s", "flash_equipo_s",
            "dmg_he", "dmg_molotov", "primera_kill", "primera_muerte", "muertes_corriendo",
            "ttd_ms", "ttd_n", "giro_tarde", "giro_ok", "pasos_malos", "pasos_cerca_enemigo", "shift_innecesario_ronda",
            "utilidad_valor_ronda", "utilidad_tiradas_ronda", "utilidad_perdida_ronda", "kpr", "dpr", "info_ocasiones", "info_ignorada",
            "disparos", "muertes_tradeadas", "trades_hechos", "cp_n", "reaccion_ms", "reaccion_n", "precision_pct", "precision_n",
            "primer_disparo_pct", "primer_disparo_n", "recoil_pct", "recoil_n"]
    C = R.get("calls") or {}
    return {
        "calls": C.get("num", {}), "score": R.get("score"), "tips": R.get("tips", []), "lobby": R.get("lobby", {}),
        "fecha": match_date(path), "sens": R["sens"], "dpi": R["dpi"],
        "demo": os.path.basename(path), "map": R["header"]["map_name"], "rounds": R["n_rounds"], "me": R["me"],
        "players": {s: {"utilidad": R["UT"][s], "name": R["names"][s], "team": R["team_of"][s], "premier": R["rank"].get(s),
                        "premier_delta": R["rank_change"].get(s), "nivel_v0": lv.get(s, (0, 0))[1],
                        **{k: round(float(R["M"][s][k]), 2) for k in keep}} for s in R["players"]},
    }


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("demo")
    ap.add_argument("--steamid", default=DEFAULT_STEAMID)
    ap.add_argument("--dpi", type=int, default=800)
    ap.add_argument("--sens", type=float, default=0.51)
    a = ap.parse_args()
    R = analyze(a.demo, a.steamid, a.dpi, a.sens)
    print(report(R))
    out = os.path.expanduser("~/.local/share/cs2-coach/matches")
    os.makedirs(out, exist_ok=True)
    fn = os.path.join(out, os.path.basename(a.demo).replace(".dem", ".json"))
    with open(fn, "w") as f:
        json.dump(summary(R, a.demo), f, ensure_ascii=False, separators=(",", ":"))
    print(f"\n[resumen guardado: {fn}, {os.path.getsize(fn)} bytes]", file=sys.stderr)
