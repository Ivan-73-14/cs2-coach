#!/usr/bin/env python3
"""Monta la web en web/dist: la página de la aplicación y, en probar/, el panel de la aplicación, el motor en WebAssembly y las mallas y radares de los mapas
(se bajan de la tabla pública `recursos`; si ya están en web/dist no se repiten).
Antes hay que compilar el motor: cd web/motor && cargo build --release --target wasm32-unknown-unknown
Uso: construir.py [motor.wasm]     Probar en local: python3 -m http.server -d web/dist 8080"""
import json, os, re, shutil, sys, urllib.request

W = os.path.dirname(os.path.abspath(__file__))
D = os.path.join(W, "dist")
A = os.path.join(W, "..", "app")
wasm = sys.argv[1] if len(sys.argv) > 1 else os.path.join(W, "motor/target/wasm32-unknown-unknown/release/motor.wasm")
os.makedirs(D, exist_ok=True)
shutil.copy(os.path.join(W, "index.html"), D)       # portada: la página de la aplicación
D = os.path.join(D, "probar")                        # el análisis en el navegador
for d in ("", "radar", "malla"):
    os.makedirs(os.path.join(D, d), exist_ok=True)

panel = open(os.path.join(A, "assets/panel.html")).read()
css = re.search(r"<style>(.*?)</style>", panel, re.S)[1]
js = re.search(r"<script>(.*?)</script>", panel, re.S)[1]
hueco = "/*__DATA__*/{}"
assert js.count(hueco) == 1
open(os.path.join(D, "panel.css"), "w").write(css)
open(os.path.join(D, "panel.js"), "w").write(js.replace(hueco, "window.DATOS"))
shutil.copy(os.path.join(W, "web.html"), os.path.join(D, "index.html"))
for f in ("web.js", "web.css", "worker.js", "ejemplo.json"):
    shutil.copy(os.path.join(W, f), D)
shutil.copy(os.path.join(A, "assets/icon.png"), D)
shutil.copy(wasm, os.path.join(D, "motor.wasm"))

web = open(os.path.join(W, "web.js")).read()
supa, key = re.search(r'SUPA = "([^"]+)", KEY = "([^"]+)"', web).groups()


def pide(q):
    with urllib.request.urlopen(urllib.request.Request(f"{supa}/rest/v1/recursos?{q}", headers={"apikey": key}), timeout=120) as r:
        return json.load(r)


for n in [x["nombre"] for x in pide("select=nombre") if x["nombre"].startswith(("malla/", "radar/"))]:
    f = os.path.join(D, n + (".mesh.xz" if n.startswith("malla/") else ".png"))
    if not re.fullmatch(r"(malla|radar)/\w+", n) or os.path.exists(f):
        continue
    open(f, "wb").write(bytes.fromhex(pide(f"select=datos&nombre=eq.{n}")[0]["datos"][2:]))
print("web/dist listo:", round(sum(os.path.getsize(os.path.join(p, f)) for p, _, fs in os.walk(D) for f in fs) / 1e6, 1), "MB")
