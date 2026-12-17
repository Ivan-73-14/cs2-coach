#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: convierte mallas awpy (.mesh o .mesh.bz2, formato AWMH) al formato compacto AWMQ
(vértices a 1 unidad ≈ 2 cm, índices por primer uso, xz) y las sube a `recursos` como malla/<mapa>.
Comprobado 17-dic: 0,05 % de líneas de visión distintas y 8 de ~570 métricas con cambios mínimos en una partida de Inferno.
Uso: publicar_mallas.py fichero1.mesh.bz2 [fichero2.mesh ...]"""
import bz2, json, lzma, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from mallas_codec import load_awmh, encode, decode

BASE = os.path.expanduser("~/.local/share/cs2-coach")
cfg = json.load(open(os.path.join(BASE, "secretos", "supabase.json")))
pw = open(os.path.join(BASE, "secretos", "supabase-db.txt")).read().splitlines()[1]
DB = ["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require", "-q", "-f", "-"]
for f in sys.argv[1:]:
    raw = open(f, "rb").read()
    if f.endswith(".bz2"):
        raw = bz2.decompress(raw)
    mapa = os.path.basename(f).split(".")[0]
    q = encode(*load_awmh(raw))
    decode(q)  # comprobación de ida y vuelta
    z = lzma.compress(q, preset=9 | lzma.PRESET_EXTREME)
    sqlq = (f"insert into recursos(nombre,version,datos) values ('malla/{mapa}','q1',decode('{z.hex()}','hex')) "
            "on conflict (nombre) do update set datos=excluded.datos, version=excluded.version, actualizado=now();")
    subprocess.run(DB, input=sqlq, text=True, env=dict(os.environ, PGPASSWORD=pw), check=True)
    print(f"malla/{mapa}: {len(raw) / 1e6:.1f} MB → {len(z) / 1e6:.2f} MB")
