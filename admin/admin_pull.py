#!/usr/bin/env python3
"""SOLO ADMINISTRADOR (PC del administrador): descarga toda la base de datos comunitaria con la contraseña
de la base de datos y la deja descomprimida en ~/.local/share/cs2-coach/comunidad.json para calibrar."""
import json, os, subprocess, sys
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import community as c

cfg = json.load(open(c.CFG))
pw = open(os.path.join(c.BASE, "secretos", "supabase-db.txt")).read().splitlines()[1]
# incremental: solo las partidas subidas después de la última que ya tenemos (ahorra tráfico de Supabase)
dst = os.path.join(c.BASE, "comunidad.json")
try:
    out = json.load(open(dst))
except Exception:
    out = []
if out and "creado" not in out[0]:
    out = []          # formato viejo sin fecha de subida: se baja todo una vez
desde = max((o["creado"] for o in out), default="1970-01-01")
q = ("select partida, subido_por, mapa, fecha, rondas, version, encode(datos,'hex'), coalesce(encode(detalle_rondas,'hex'),''), "
     "coalesce(encode(jugadores,'hex'),''), creado "
     f"from partidas where creado > '{desde}' order by creado")
r = subprocess.run(["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require",
                    "-tA", "-F", "\t", "-c", q], env=dict(os.environ, PGPASSWORD=pw), capture_output=True, text=True, check=True)
import zlib
nuevas = 0
for line in r.stdout.splitlines():
    partida, por, mapa, fecha, rondas, version, hx, rc_hx, seud, creado = line.split("\t")
    if version not in ("s1", "s2", "s3"):
        continue
    rc = json.loads(zlib.decompress(bytes.fromhex(rc_hx))) if rc_hx else None
    js = c.unpack(bytes.fromhex(hx))
    # seudónimo de cada jugador (6 bytes, mismo orden): el mismo en todas sus partidas; las apps viejas no lo mandan
    if len(seud) == 12 * len(js):
        for i, j in enumerate(js):
            j["seud"] = seud[12 * i:12 * i + 12]
    out.append({"partida": partida, "subido_por": por, "mapa": mapa, "fecha": fecha, "rondas": int(rondas), "creado": creado,
                "jugadores": js, "habitos": c.unpack_habitos(bytes.fromhex(hx)), "rc": rc})
    nuevas += 1
json.dump(out, open(dst, "w"), separators=(",", ":"))
print(f"{nuevas} nuevas · {len(out)} partidas, {len({o['subido_por'] for o in out})} usuarios, {sum(len(o['jugadores']) for o in out)} jugadores")
