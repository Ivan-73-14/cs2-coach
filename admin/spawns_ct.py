#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: asigna a cada spawn CT de prioridad 0 su posición estándar de defensa.
Spawns: entidades info_player_counterterrorist de los propios mapas (extraídas con Source2Viewer-CLI → ct_spawns.json).
Método: setup estándar de 5 CT por mapa; destino = punto alcanzable más céntrico de cada zona (awpy NavMesh + callouts);
spawns y destinos ordenados de izquierda a derecha y emparejados en orden (regla de spawns; comprobada con Dust2).
Salida: spawns_ct.json  {mapa: {"radar": [pos_x, pos_y, escala], "roles": [[nombre, destino x, destino y]×5],
        "spawns": [[x, y, nº de rol] de izquierda a derecha], "verificado": false}}  (se corrige a mano desde CS2 Coach Admin)"""
import itertools, json, sys, collections, warnings
warnings.filterwarnings("ignore")
from awpy import NavMesh
from awpy.callouts import Callouts

# (texto que ve el jugador, zona destino en callouts.json)
SETUP = {
    "de_dust2":   [("Larga", "LongA"), ("Larga (apoyo, luego A)", "Pit"), ("Corta (Short A)", "ShortStairs"), ("Mid (puertas)", "MidDoors"), ("B", "BombsiteB")],
    "de_mirage":  [("A (site)", "BombsiteA"), ("Jungla / Conector", "Jungle"), ("Mid (ventana)", "SnipersNest"), ("B corta (Short)", "Catwalk"), ("B (site)", "BombsiteB")],
    "de_inferno": [("A (Pit / site)", "Pit"), ("A corta (balcón)", "Balcony"), ("Arco / Biblioteca (rotador)", "Arch"), ("Banana", "Banana"), ("B (site)", "BombsiteB")],
    "de_nuke":    [("Outside", "Outside"), ("Rampa", "Ramp"), ("A (Hut / Mini)", "Hut"), ("A (Heaven)", "Heaven"), ("B (abajo)", "BombsiteB")],
    "de_ancient": [("A (site)", "BombsiteA"), ("A (House / Donut)", "House"), ("Mid", "Middle"), ("B (site)", "BombsiteB"), ("B (Ruinas)", "Ruins")],
    "de_anubis":  [("A (site)", "BombsiteA"), ("A (Heaven)", "Heaven"), ("Mid / Conector", "Connector"), ("B (Bricks)", "Bricks"), ("B (site)", "BombsiteB")],
    "de_overpass":[("A (site / Truck)", "BombsiteA"), ("A larga (baños)", "Restroom"), ("Conector", "Connector"), ("B (Water / Pilar)", "Water"), ("B (site / Heaven)", "BombsiteB")],
    "de_train":   [("A (Ivy)", "Ivy"), ("A (site)", "BombsiteA"), ("Conector", "Connector"), ("B (site)", "BombsiteB"), ("B (atrás)", "BackofB")],
    "de_vertigo": [("A (site)", "BombsiteA"), ("A (rampa)", "ARamp"), ("Mid", "Mid"), ("B (site)", "BombsiteB"), ("B (atrás)", "BackofB")],
}

def centro(callouts, nav, nombre, desde):
    # punto de la malla de navegación dentro de la zona, el más cercano a su centro
    pts = [(a["area_id"], a["centroid_x"], a["centroid_y"], a["centroid_z"]) for a in nav.areas.iter_rows(named=True)
           if callouts.place_name((a["centroid_x"], a["centroid_y"], a["centroid_z"])) == nombre]
    if not pts:
        raise SystemExit(f"sin áreas para {nombre}")
    cx = sum(p[1] for p in pts) / len(pts); cy = sum(p[2] for p in pts) / len(pts)
    # el punto alcanzable (desde el spawn) más céntrico de la zona
    for p in sorted(pts, key=lambda p: (p[1] - cx) ** 2 + (p[2] - cy) ** 2):
        if nav.travel_time(desde, p[0]) is not None:
            return p
    p = min(pts, key=lambda p: (p[1] - cx) ** 2 + (p[2] - cy) ** 2)
    return p

spawns = json.load(open(sys.argv[1]))
from awpy.data import map_data
MAPDATA = map_data() if callable(map_data) else map_data
out = {}
for mapa, roles in SETUP.items():
    nav = NavMesh(mapa)
    co = Callouts(mapa)
    sp = [s for s in spawns[mapa.removeprefix("de_")] if s["pr"] == 0 and s["en"] == "true"]
    dest = [centro(co, nav, z, tuple(sp[0]["o"])) for _, z in roles]
    # Regla de spawns: se ordenan de izquierda a derecha (mirando desde el spawn hacia el mapa) y las posiciones también,
    # y se emparejan en orden. Con más spawns que jugadores, cada uno toma la posición de su lugar relativo.
    sx = sum(q["o"][0] for q in sp) / len(sp); sy = sum(q["o"][1] for q in sp) / len(sp)
    dx = sum(d[1] for d in dest) / len(dest) - sx; dy = sum(d[2] for d in dest) / len(dest) - sy
    n = (dx * dx + dy * dy) ** 0.5; dx, dy = dx / n, dy / n
    izq = lambda x, y: -(x - sx) * dy + (y - sy) * dx      # mayor = más a la izquierda
    orden_sp = sorted(range(len(sp)), key=lambda i: -izq(sp[i]["o"][0], sp[i]["o"][1]))
    import math
    ang = lambda x, y: math.atan2(izq(x, y), (x - sx) * dx + (y - sy) * dy)   # ángulo desde el frente; + = izquierda
    # dirección de salida: punto del camino real a ~600 unidades del spawn (por qué salida del spawn vas)
    cz = sum(q["o"][2] for q in sp) / len(sp)
    cen = {a["area_id"]: (a["centroid_x"], a["centroid_y"]) for a in nav.areas.iter_rows(named=True)}
    def salida(d):
        ruta = nav.find_path((sx, sy, cz), d[0], weight="travel_time")
        px, py, rec = sx, sy, 0.0
        for a in ruta:
            x, y = cen[a]
            rec += ((x - px) ** 2 + (y - py) ** 2) ** 0.5
            px, py = x, y
            if rec >= 600:
                break
        return (px, py) if ruta else (d[1], d[2])
    sal = [salida(d) for d in dest]
    orden_rol = sorted(range(5), key=lambda r: (-ang(*sal[r]), -ang(dest[r][1], dest[r][2])))
    asign = []
    for k, i in enumerate(orden_sp):
        r = orden_rol[min(4, round(k * 4 / max(1, len(sp) - 1)))] if len(sp) != 5 else orden_rol[k]
        asign.append([round(sp[i]["o"][0]), round(sp[i]["o"][1]), r])
    md = MAPDATA[mapa]
    out[mapa] = {"radar": [md["pos_x"], md["pos_y"], md["scale"]], "verificado": False,
                 "roles": [[roles[r][0], round(dest[r][1]), round(dest[r][2])] for r in range(5)], "spawns": asign}
    print(mapa, " | ".join(roles[x[2]][0] for x in asign))
import os
dst = os.path.join(os.path.dirname(os.path.abspath(__file__)), "spawns_ct.json")
if os.path.exists(dst):   # no pisar lo ya corregido a mano
    viejo = json.load(open(dst))
    out.update({m: v for m, v in viejo.items() if v.get("verificado")})
json.dump(out, open(dst, "w"), ensure_ascii=False, indent=1)
