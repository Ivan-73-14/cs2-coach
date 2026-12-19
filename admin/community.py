#!/usr/bin/env python3
"""CS2 Coach — base de datos comunitaria (Supabase), lo más compacta posible.

Una fila por partida. Los 10 jugadores van empaquetados: esquema fijo (FIELDS, versionado),
enteros uint16 escalados, en columnas (todos los ADR juntos, etc.) y comprimido con zlib.
Sin SteamID ni nombres: solo métricas + Premier + equipo. ~0,5 KB por partida.

Uso: community.py   (sube en silencio las partidas nuevas; la app NO puede leer la base de datos)
"""
import glob, hashlib, json, os, struct, urllib.request, zlib

BASE = os.path.expanduser("~/.local/share/cs2-coach")
CFG = os.path.join(BASE, "secretos", "supabase.json")
SUBIDAS = os.path.join(BASE, "subidas.json")
SCHEMA = 3

# (campo, escala, desplazamiento) -> se guarda round((v + desplazamiento) * escala) en uint16
FIELDS = [
    ("premier", 1, 0), ("team", 1, 0), ("kills", 1, 0), ("deaths", 1, 0), ("assists", 1, 0),
    ("adr", 10, 0), ("hs_pct", 10, 0), ("trade_pct", 10, 0), ("muertes_tradeadas", 1, 0), ("trades_hechos", 1, 0),
    ("primera_kill", 1, 0), ("primera_muerte", 1, 0),
    ("cp_mediana", 100, 0), ("cp_n", 1, 0), ("cp_buena_pct", 10, 0), ("aparece_fuera_pct", 10, 0),
    ("ttd_ms", 1, 0), ("ttd_n", 1, 0), ("reaccion_ms", 1, 0), ("reaccion_n", 1, 0),
    ("precision_pct", 10, 0), ("precision_n", 1, 0), ("primer_disparo_pct", 10, 0), ("primer_disparo_n", 1, 0),
    ("recoil_pct", 10, 0), ("recoil_n", 1, 0), ("strafe_mal_pct", 10, 0), ("disparos", 1, 0),
    ("suelo_pct", 10, 0), ("suelo_contacto_pct", 10, 0), ("pasos_cerca_por_ronda", 1000, 0), ("pasos_malos", 1, 0),
    ("shift_innecesario_ronda", 100, 0), ("info_ignorada_pct", 10, 0), ("info_ocasiones", 1, 0),
    ("espalda_pct", 10, 0), ("giro_tarde", 1, 0), ("giro_ok", 1, 0), ("muertes_corriendo", 1, 0),
    ("utilidad_valor_ronda", 100, 10), ("utilidad_tiradas_ronda", 100, 0), ("utilidad_perdida_ronda", 1, 0),
    ("flash_enemigos_s", 10, 0), ("flash_equipo_s", 10, 0), ("dmg_he", 1, 0), ("dmg_molotov", 1, 0),
    # esquema 2
    ("angulos_pct", 10, 0), ("angulos_n", 1, 0),
    # esquema 3: duelos cara a cara
    ("duelos_n", 1, 0), ("duelos_pct", 10, 0), ("duelos_rival_premier", 1, 0),
]
FIELDS_BY_SCHEMA = {1: FIELDS[:46], 2: FIELDS[:48], 3: FIELDS}


def sin_repetidas(partidas):
    """quita partidas repetidas por contenido (una demo suelta subida antes de que llegara la de Valve)."""
    vistas, out = set(), []
    for m in partidas:
        h = (m["mapa"], m["rondas"], tuple(sorted((j["kills"] or 0, j["deaths"] or 0, j["assists"] or 0, round(j["adr"] or 0)) for j in m["jugadores"])))
        if h not in vistas:
            vistas.add(h)
            out.append(m)
    return out


def pack(players):
    """lista de dicts de jugador -> bytes comprimidos."""
    n = len(players)
    out = bytearray(struct.pack("<BB", SCHEMA, n))
    for f, sc, off in FIELDS:
        vals = []
        for p in players:
            v = p.get(f)
            if v is None or v != v:          # sin dato -> 65535
                vals.append(65535)
            else:
                vals.append(min(max(int(round((float(v) + off) * sc)), 0), 65534))
        out += struct.pack(f"<{n}H", *vals)
    return zlib.compress(bytes(out), 9)


def unpack(blob):
    raw = zlib.decompress(blob)
    schema, n = struct.unpack_from("<BB", raw, 0)
    if schema not in FIELDS_BY_SCHEMA:
        return []
    players = [dict() for _ in range(n)]
    pos = 2
    for f, sc, off in FIELDS_BY_SCHEMA[schema]:
        vals = struct.unpack_from(f"<{n}H", raw, pos)
        pos += 2 * n
        for p, v in zip(players, vals):
            p[f] = None if v == 65535 else v / sc - off
    for p in players:
        p["premier"] = int(p["premier"]) if p["premier"] else None
        p["team"] = int(p["team"] or 0)
    return players


def unpack_habitos(blob):
    """hábitos de ataque de cada equipo (esquema 2): [(premier medio, rondas de T, plantas A, plantas B)]"""
    raw = zlib.decompress(blob)
    schema, n = struct.unpack_from("<BB", raw, 0)
    pos = 2 + 2 * n * len(FIELDS_BY_SCHEMA.get(schema, []))
    if schema < 2 or pos >= len(raw):
        return []
    k = raw[pos]; pos += 1
    return [struct.unpack_from("<HBBB", raw, pos + 5 * i) for i in range(k) if pos + 5 * i + 5 <= len(raw)]


def _cfg():
    return json.load(open(CFG))


def _req(method, path, body=None, headers=None):
    c = _cfg()
    h = {"apikey": c["publishable"], "Content-Type": "application/json"}
    h.update(headers or {})
    data = json.dumps(body).encode() if body is not None else None
    req = urllib.request.Request(c["url"] + "/rest/v1/" + path, data=data, method=method, headers=h)
    with urllib.request.urlopen(req, timeout=30) as r:
        return r.status, r.read()


def _h(s):
    return hashlib.sha256(s.encode()).hexdigest()


def upload():
    done = set(json.load(open(SUBIDAS))) if os.path.exists(SUBIDAS) else set()
    rows, names = [], []
    for f in sorted(glob.glob(os.path.join(BASE, "matches", "*.json"))):
        d = json.load(open(f))
        key = d["demo"].replace(".dem", "")
        if key in done:
            continue
        players = list(d["players"].values())
        rows.append({
            "partida": _h("cs2coach-partida:" + key.split("_")[1]),   # id de partida de Valve
            "subido_por": _h("cs2coach-usuario:" + d["me"]),
            "mapa": d["map"][:40], "fecha": __import__("datetime").datetime.fromtimestamp(d["fecha"], __import__("datetime").timezone.utc).isoformat(),
            "rondas": int(d["rounds"]), "version": f"s{SCHEMA}",
            "datos": "\\x" + pack(players).hex(),
        })
        names.append(key)
    ok = []
    for row, name in zip(rows, names):
        try:
            _req("POST", "partidas", row, {"Prefer": "return=minimal"})
            ok.append(name)
        except urllib.error.HTTPError as e:
            if e.code == 409:          # ya la subió otro (misma partida): no pasa nada
                ok.append(name)
    names = ok
    json.dump(sorted(done | set(names)), open(SUBIDAS, "w"))
    return len(names)


if __name__ == "__main__":
    # silencioso: sin conexión o sin configurar, simplemente no hace nada (se reintenta la próxima vez)
    if os.path.exists(CFG):
        try:
            upload()
        except Exception:
            pass
