#!/usr/bin/env python3
"""SOLO ADMINISTRADOR: publica la versión compilada de CS2 Coach para que todas las instalaciones se
actualicen solas. Sube dist/CS2Coach.exe y dist/cs2coach-linux comprimidos a la tabla `recursos`
con la versión de Cargo.toml y su huella SHA-256 (la app descarta la descarga si no coincide)."""
import hashlib, json, os, re, subprocess, sys, zlib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import community as c

raiz = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ver = re.search(r'^version = "([^"]+)"', open(os.path.join(raiz, "app", "Cargo.toml")).read(), re.M).group(1)
cfg = json.load(open(c.CFG))
pw = open(os.path.join(c.BASE, "secretos", "supabase-db.txt")).read().splitlines()[1]
for nombre, f in (("app-windows", "CS2Coach.exe"), ("app-linux", "cs2coach-linux")):
    b = open(os.path.join(raiz, "dist", f), "rb").read()
    z = zlib.compress(b, 9)
    tag = f"{ver}:{hashlib.sha256(b).hexdigest()}"
    sql = (f"insert into recursos(nombre,version,datos) values ('{nombre}','{tag}',decode('{z.hex()}','hex')) "
           "on conflict (nombre) do update set datos=excluded.datos, version=excluded.version, actualizado=now();")
    subprocess.run(["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require", "-q", "-f", "-"],
                   input=sql, text=True, env=dict(os.environ, PGPASSWORD=pw), check=True)
    print(f"{nombre}: versión {ver}, {len(b) / 1e6:.1f} MB → {len(z) / 1e6:.1f} MB comprimido")

# descarga pública (enlace fijo para compartir): bucket "descargas" de Supabase Storage, de solo lectura para todos.
# La subida usa la clave pública con un permiso temporal que se quita al acabar.
import urllib.request
db = ["psql", f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require", "-q", "-f", "-"]
psql = lambda sql: subprocess.run(db, input=sql, text=True, env=dict(os.environ, PGPASSWORD=pw), check=True)
psql("""insert into storage.buckets(id,name,public,file_size_limit) values ('descargas','descargas',true,52428800) on conflict (id) do nothing;
drop policy if exists cs2coach_subida_tmp on storage.objects; drop policy if exists cs2coach_upd_tmp on storage.objects; drop policy if exists cs2coach_sel_tmp on storage.objects;
create policy cs2coach_subida_tmp on storage.objects for insert to anon with check (bucket_id='descargas');
create policy cs2coach_upd_tmp on storage.objects for update to anon using (bucket_id='descargas');
create policy cs2coach_sel_tmp on storage.objects for select to anon using (bucket_id='descargas');""")
try:
    for f, tipo in (("CS2Coach.exe", "application/vnd.microsoft.portable-executable"), ("cs2coach-linux", "application/octet-stream")):
        req = urllib.request.Request(f"{cfg['url']}/storage/v1/object/descargas/{f}", data=open(os.path.join(raiz, "dist", f), "rb").read(), method="POST",
                                     headers={"apikey": cfg["publishable"], "Content-Type": tipo, "x-upsert": "true", "cache-control": "max-age=300"})
        urllib.request.urlopen(req, timeout=300).read()
        print(f"público: {cfg['url']}/storage/v1/object/public/descargas/{f}")
finally:
    psql("drop policy if exists cs2coach_subida_tmp on storage.objects; drop policy if exists cs2coach_upd_tmp on storage.objects; drop policy if exists cs2coach_sel_tmp on storage.objects;")
