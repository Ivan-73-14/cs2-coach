#!/usr/bin/env python3
"""CS2 Coach Admin — SOLO en el PC del administrador. Vista general de la app (comunidad, calibración, servidor)
y botones de mantenimiento. Servidor local en 127.0.0.1:47614, se abre como ventana de Brave.
Lee la base de datos con la contraseña de administrador (secretos/), nunca la expone fuera de este PC."""
import json, os, re, subprocess, sys, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

AQUI = os.path.dirname(os.path.abspath(__file__))
RAIZ = os.path.dirname(AQUI)
BASE = os.path.expanduser("~/.local/share/cs2-coach")
SEC = os.path.join(BASE, "secretos")
PORT = 47614
LIMITE_BD = 500 * 1024 * 1024        # plan gratis de Supabase
LIMITE_STORAGE = 1024 * 1024 * 1024
PY = os.path.join(RAIZ, ".venv", "bin", "python")
if not os.path.exists(PY):
    PY = sys.executable

cfg = json.load(open(os.path.join(SEC, "supabase.json")))
pw = open(os.path.join(SEC, "supabase-db.txt")).read().splitlines()[1]
DB = f"host={cfg['pooler']} port=5432 dbname=postgres user=postgres.{cfg['ref']} sslmode=require"


def sql(q):
    r = subprocess.run(["psql", DB, "-tA", "-c", q], env=dict(os.environ, PGPASSWORD=pw),
                       capture_output=True, text=True, timeout=60)
    if r.returncode:
        raise RuntimeError(r.stderr.strip())
    return r.stdout.strip()


CONSULTA = """
select json_build_object(
  'partidas', (select count(*) from partidas),
  'aportadores', (select count(*) from (select subido_por from partidas union select subido_por from aportes) u),
  'aportes_repetidos', (select count(*) from aportes),
  'por_dia', (select coalesce(json_agg(x order by x.dia), '[]') from (
      select to_char(date_trunc('day', creado at time zone 'Europe/Madrid'), 'YYYY-MM-DD') dia, count(*) n
      from partidas where creado > now() - interval '30 days' group by 1) x),
  'por_mapa', (select coalesce(json_agg(x order by x.n desc), '[]') from (select mapa, count(*) n, round(avg(rondas)) rondas from partidas group by 1) x),
  'por_esquema', (select coalesce(json_agg(x), '[]') from (select version, count(*) n from partidas group by 1) x),
  'por_persona', (select coalesce(json_agg(x order by x.n desc), '[]') from (
      select left(subido_por, 8) quien, count(*) n, max(creado) ultima from (
        select subido_por, creado from partidas union all select subido_por, null from aportes) t group by 1) x),
  'ultima_subida', (select max(creado) from partidas),
  -- lo que ocupa cada partida, con las 30 últimas (el formato cambia entre versiones): fila + índices, y recorridos en el almacén
  'por_partida', (select json_build_object('n', count(*), 'bd', round(avg(fila)) + 40 +
        (select pg_indexes_size('partidas') / greatest(count(*), 1) from partidas), 'storage', round(avg(tray))) from (
      select pg_column_size(p.*) fila, coalesce((select (o.metadata->>'size')::bigint from storage.objects o
        where o.bucket_id = 'trayectorias' and o.name = p.partida || '.tray'), 0) tray
      from partidas p order by p.creado desc limit 30) u),
  'bd', pg_database_size('postgres'),
  'tablas', (select json_agg(x order by x.bytes desc) from (
      select c.relname tabla, pg_total_relation_size(c.oid) bytes from pg_class c join pg_namespace n on n.oid = c.relnamespace
      where n.nspname = 'public' and c.relkind = 'r') x),
  'recursos', (select json_agg(x order by x.bytes desc) from (
      select nombre, split_part(version, ':', 1) version, octet_length(datos) bytes, actualizado from recursos) x),
  'storage', (select coalesce(json_agg(x), '[]') from (
      select bucket_id, name, (metadata->>'size')::bigint bytes, updated_at from storage.objects) x)
)"""


def systemd(*args):
    return subprocess.run(["systemctl", "--user", *args], capture_output=True, text=True).stdout.strip()


def datos():
    d = json.loads(sql(CONSULTA))
    try:
        d["calibracion"] = json.load(open(os.path.join(BASE, "calibracion.json")))
        d["calibracion_fecha"] = os.path.getmtime(os.path.join(BASE, "calibracion.json"))
    except Exception:
        d["calibracion"] = None
    m = re.search(r'^version\s*=\s*"([^"]+)"', open(os.path.join(RAIZ, "app", "Cargo.toml")).read(), re.M)
    d["version_codigo"] = m.group(1) if m else "?"
    d["version_instalada"] = subprocess.run([os.path.expanduser("~/.local/bin/cs2coach"), "--version"],
                                            capture_output=True, text=True).stdout.strip()
    d["temporizador"] = {
        "ultima": systemd("show", "cs2-coach-admin.service", "-p", "ExecMainExitTimestamp", "--value"),
        "resultado": systemd("show", "cs2-coach-admin.service", "-p", "Result", "--value"),
        "proxima": systemd("show", "cs2-coach-admin.timer", "-p", "NextElapseUSecRealtime", "--value"),
    }
    d["servicio"] = systemd("is-active", "cs2-coach.service")
    d["limites"] = {"bd": LIMITE_BD, "storage": LIMITE_STORAGE}
    try:
        sys.path.insert(0, AQUI); import coach
        d["nombres"] = {m[0]: m[1] for m in coach.METRICS}
    except Exception:
        d["nombres"] = {}
    d["generado"] = time.time()
    return d


# ---------------- acciones ----------------
TRABAJO = {"nombre": None, "log": "", "fin": None, "ok": None}
CARGO_ENV = dict(os.environ, RUSTUP_HOME=os.path.expanduser("~/.rustup"), CARGO_HOME=os.path.expanduser("~/.cargo-rustup"),
                 PATH=os.path.expanduser("~/.cargo-rustup/bin") + ":" + os.environ.get("PATH", ""))
ACCIONES = {
    "calibrar": ("Actualizar comunidad y publicar calibración", [
        ([PY, "admin_pull.py"], AQUI, None),
        ([PY, "publicar_calibracion.py"], AQUI, None)]),
    "borrar_mapas_viejos": ("Borrar mapas del formato antiguo", [
        (["psql", DB, "-c", "delete from recursos where nombre like 'mapa/%'"], AQUI, dict(os.environ, PGPASSWORD=pw))]),
    "publicar_app": ("Compilar y publicar la app (Linux + Windows)", [
        (["cargo", "build", "--release"], os.path.join(RAIZ, "app"), CARGO_ENV),
        (["cargo", "build", "--release", "--target", "x86_64-pc-windows-gnu"], os.path.join(RAIZ, "app"), CARGO_ENV),
        (["cp", "app/target/release/cs2coach", "dist/cs2coach-linux"], RAIZ, None),
        (["cp", "app/target/x86_64-pc-windows-gnu/release/cs2coach.exe", "dist/CS2Coach.exe"], RAIZ, None),
        ([PY, "admin/publicar_app.py"], RAIZ, None),
        (["sh", "-c", "systemctl --user stop cs2-coach && cp dist/cs2coach-linux ~/.local/bin/cs2coach && systemctl --user start cs2-coach"], RAIZ, None)]),
}


def ejecutar(clave):
    nombre, pasos = ACCIONES[clave]
    TRABAJO.update(nombre=nombre, log="", fin=None, ok=None)
    ok = True
    for cmd, cwd, env in pasos:
        TRABAJO["log"] += f"$ {' '.join(os.path.basename(c) if i == 0 else c for i, c in enumerate(cmd))}\n"
        p = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        for linea in p.stdout:
            if "warning" in linea or linea.startswith("   "):   # ruido de cargo
                continue
            TRABAJO["log"] += linea
        if p.wait():
            TRABAJO["log"] += f"\n✗ Falló (código {p.returncode})\n"
            ok = False
            break
    TRABAJO.update(fin=time.time(), ok=ok)


def pedir_cambio():
    # abre una terminal con Claude Code dentro del proyecto
    subprocess.Popen(["alacritty", "--working-directory", RAIZ, "-e", "claude"], start_new_session=True,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


# ---------------- servidor ----------------
PLANTILLA = os.path.join(AQUI, "panel_admin.html")
ICONO = os.path.join(BASE, "icon.png")


ULTIMA = [time.time()]


class H(BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def parse_request(self):
        ULTIMA[0] = time.time()
        return super().parse_request()

    def responder(self, code, ctype, body):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(body)

    def local(self):
        return self.headers.get("Host", "") == f"127.0.0.1:{PORT}"

    def do_GET(self):
        if not self.local():
            return self.responder(403, "text/plain", b"")
        if self.path == "/":
            return self.responder(200, "text/html; charset=utf-8", open(PLANTILLA, "rb").read())
        if self.path == "/datos":
            try:
                return self.responder(200, "application/json", json.dumps(datos(), default=str).encode())
            except Exception as e:
                return self.responder(500, "application/json", json.dumps({"error": str(e)}).encode())
        if self.path == "/vivo":
            return self.responder(200, "text/plain", b"ok")
        if self.path == "/trabajo":
            return self.responder(200, "application/json", json.dumps(TRABAJO).encode())
        if self.path == "/icon.png" and os.path.exists(ICONO):
            return self.responder(200, "image/png", open(ICONO, "rb").read())
        self.responder(404, "text/plain", b"")

    def do_POST(self):
        # solo desde la propia ventana del panel (protege de webs que intenten llamar al puerto)
        if not self.local() or self.headers.get("X-Admin") != "1":
            return self.responder(403, "text/plain", b"")
        accion = self.path.strip("/")
        if accion in ACCIONES:
            if TRABAJO["nombre"] and TRABAJO["fin"] is None:
                return self.responder(409, "text/plain", "Ya hay una tarea en marcha".encode())
            threading.Thread(target=ejecutar, args=(accion,), daemon=True).start()
            return self.responder(200, "text/plain", b"ok")
        if accion == "gideon":
            pedir_cambio()
            return self.responder(200, "text/plain", b"ok")
        self.responder(404, "text/plain", b"")


def abrir():
    subprocess.Popen(["brave", f"--app=http://127.0.0.1:{PORT}/", "--class=cs2coach-admin"], start_new_session=True,
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


if __name__ == "__main__":
    try:
        srv = ThreadingHTTPServer(("127.0.0.1", PORT), H)
    except OSError:          # ya está abierto: solo abre otra ventana
        abrir()
        sys.exit(0)
    abrir()

    def vigilar():   # al cerrar la ventana deja de llegar /vivo: se apaga solo (salvo tarea en marcha)
        while True:
            time.sleep(15)
            ocupado = TRABAJO["nombre"] and TRABAJO["fin"] is None
            if not ocupado and time.time() - ULTIMA[0] > 120:
                os._exit(0)
    threading.Thread(target=vigilar, daemon=True).start()
    srv.serve_forever()
