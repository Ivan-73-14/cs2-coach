#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: saca de los archivos del propio CS2 lo que necesita un mapa nuevo (p. ej. de_cache, que awpy no trae):
radar (png 768), coordenadas del radar (para MAPINFO en panel.html) y malla de visión AWMQ (física del mapa, sin cristales,
vallas, clips ni cielo). Necesita Source2Viewer-CLI (https://github.com/ValveResourceFormat/ValveResourceFormat/releases).
Uso: mapa_desde_juego.py de_cache RUTA/Source2Viewer-CLI [--subir]"""
import json, lzma, os, re, struct, subprocess, sys, tempfile
import numpy as np
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mallas_codec import encode, decode

mapa, s2v = sys.argv[1], sys.argv[2]
G = os.path.expanduser("~/.local/share/Steam/steamapps/common/Counter-Strike Global Offensive/game/csgo")
tmp = tempfile.mkdtemp()
run = lambda *a: subprocess.run([s2v, *a, "-o", tmp], capture_output=True, check=True)
run("-i", f"{G}/pak01_dir.vpk", "-f", f"resource/overviews/{mapa}.txt")
run("-i", f"{G}/pak01_dir.vpk", "-f", f"panorama/images/overheadmaps/{mapa}_radar_psd.vtex_c", "-d")
run("-i", f"{G}/maps/{mapa}.vpk", "-f", f"maps/{mapa}/world_physics.vmdl_c", "--gltf_export_format", "glb")
ov = open(f"{tmp}/resource/overviews/{mapa}.txt").read()
v = {k: float(re.search(rf'"{k}"\s+"([-\d.]+)"', ov)[1]) for k in ("pos_x", "pos_y", "scale")}
print(f"MAPINFO: {mapa}: {{x: {v['pos_x']:g}, y: {v['pos_y']:g}, s: {v['scale']:g}}},")

from PIL import Image
radar = f"{tmp}/{mapa}.png"
Image.open(f"{tmp}/panorama/images/overheadmaps/{mapa}_radar_psd.png").resize((768, 768), Image.LANCZOS).save(radar, optimize=True)

def glb(p):
    b = open(p, "rb").read(); n = struct.unpack("<I", b[12:16])[0]; js = json.loads(b[20:20 + n]); o = 20 + n
    return js, b[o + 8:o + 8 + struct.unpack("<I", b[o:o + 4])[0]]
def acc(js, bn, i):
    a = js["accessors"][i]; bv = js["bufferViews"][a["bufferView"]]
    dt = {5126: "<f4", 5125: "<u4", 5123: "<u2", 5121: "u1"}[a["componentType"]]; nc = {"SCALAR": 1, "VEC3": 3}[a["type"]]
    r = np.frombuffer(bn, dt, a["count"] * nc, bv.get("byteOffset", 0) + a.get("byteOffset", 0))
    return r.reshape(-1, 3) if nc == 3 else r
js, bn = glb(f"{tmp}/maps/{mapa}/world_physics_physics.glb")
Vs, Ts, off = [], [], 0
for nd in js["nodes"]:
    nm = nd.get("name", "")
    if "mesh" not in nd or not nm.startswith("physics_group_") or any(x in nm.lower() for x in ("glass", "chainlink", "passbullets", "clip", "sky", "ladder")):
        continue
    for pr in js["meshes"][nd["mesh"]]["primitives"]:
        V = acc(js, bn, pr["attributes"]["POSITION"]).astype(np.float64); I = acc(js, bn, pr["indices"]).astype(np.int64).reshape(-1, 3)
        Vs.append(V); Ts.append(I + off); off += len(V)
q = encode(np.concatenate(Vs), np.concatenate(Ts)); decode(q)
z = lzma.compress(q, preset=9 | lzma.PRESET_EXTREME)
open(f"{tmp}/{mapa}.mesh.xz", "wb").write(z)
print(f"malla: {struct.unpack('<III', q[4:16])[2]} triángulos, {len(z) / 1e6:.1f} MB · radar y malla en {tmp}")

if "--subir" in sys.argv:
    BASE = os.path.expanduser("~/.local/share/cs2-coach")
    cfg = json.load(open(f"{BASE}/secretos/supabase.json")); pw = open(f"{BASE}/secretos/supabase-db.txt").read().splitlines()[1]
    DB = ["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require", "-q", "-f", "-"]
    for nombre, ver, path in ((f"radar/{mapa}", "juego", radar), (f"malla/{mapa}", "q1", f"{tmp}/{mapa}.mesh.xz")):
        b = open(path, "rb").read()
        subprocess.run(DB, input=f"insert into recursos(nombre,version,datos) values ('{nombre}','{ver}',decode('{b.hex()}','hex')) "
                       "on conflict (nombre) do update set datos=excluded.datos, version=excluded.version, actualizado=now();",
                       text=True, env=dict(os.environ, PGPASSWORD=pw), check=True)
        print(f"{nombre} subido")
