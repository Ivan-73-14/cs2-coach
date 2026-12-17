#!/usr/bin/env python3
"""CS2 Coach · capa de brillo (Linux/Wayland). Superposición transparente encima de CS2 que no coge
el foco ni los clics: solo dibuja un marco brillante sobre las casillas recomendadas del menú de compra.
La lanza el servicio; pregunta a http://127.0.0.1:PUERTO/brillo.json qué iluminar."""
import json, math, subprocess, sys, time, urllib.request
import gi
gi.require_version("Gtk", "3.0")
gi.require_version("Gdk", "3.0")
gi.require_version("GtkLayerShell", "0.1")
from gi.repository import Gdk, GLib, Gtk, GtkLayerShell
import cairo

PORT = sys.argv[1] if len(sys.argv) > 1 else "47613"
URL = f"http://127.0.0.1:{PORT}/brillo.json"
COL = {"full": (0.25, 0.75, 0.37), "force": (0.94, 0.65, 0.19), "eco": (0.90, 0.33, 0.29), "pistol": (0.31, 0.63, 1.0)}

state = {"b": {}, "geo": None, "idle": 0}


def cs2_geo():
    """posición y tamaño de la ventana de CS2 en el escritorio"""
    import os
    if os.environ.get("CS2COACH_GEO"):  # pruebas
        return tuple(int(x) for x in os.environ["CS2COACH_GEO"].split(","))
    try:
        cl = json.loads(subprocess.run(["hyprctl", "clients", "-j"], capture_output=True, text=True, timeout=1).stdout)
        for c in cl:
            if c.get("class") == "cs2":
                return c["at"][0], c["at"][1], c["size"][0], c["size"][1]
    except Exception:
        pass
    return None


win = Gtk.Window()
GtkLayerShell.init_for_window(win)
GtkLayerShell.set_layer(win, GtkLayerShell.Layer.OVERLAY)
GtkLayerShell.set_keyboard_mode(win, GtkLayerShell.KeyboardMode.NONE)
GtkLayerShell.set_exclusive_zone(win, -1)
GtkLayerShell.set_namespace(win, "cs2coach-brillo")
for e in (GtkLayerShell.Edge.TOP, GtkLayerShell.Edge.LEFT):
    GtkLayerShell.set_anchor(win, e, True)
screen = win.get_screen()
vis = screen.get_rgba_visual()
if vis:
    win.set_visual(vis)
win.set_app_paintable(True)


def place():
    """coloca la capa sobre el monitor donde está CS2, cubriendo su ventana"""
    g = cs2_geo()
    if not g:
        return False
    state["geo"] = g
    disp = Gdk.Display.get_default()
    mon = None
    for i in range(disp.get_n_monitors()):
        m = disp.get_monitor(i)
        r = m.get_geometry()
        if r.x <= g[0] < r.x + r.width and r.y <= g[1] < r.y + r.height:
            mon = m
            break
    if mon:
        GtkLayerShell.set_monitor(win, mon)
        r = mon.get_geometry()
        GtkLayerShell.set_margin(win, GtkLayerShell.Edge.LEFT, g[0] - r.x)
        GtkLayerShell.set_margin(win, GtkLayerShell.Edge.TOP, g[1] - r.y)
    win.set_size_request(g[2], g[3])
    win.resize(g[2], g[3])
    return True


def on_draw(w, cr):
    cr.set_operator(cairo.OPERATOR_SOURCE)
    cr.set_source_rgba(0, 0, 0, 0)
    cr.paint()
    cr.set_operator(cairo.OPERATOR_OVER)
    b, g = state["b"], state["geo"]
    if not b.get("tipo") or not g:
        return
    sx, sy = g[2] / 1920, g[3] / 1080
    r_, g_, b_ = COL.get(b.get("color"), COL["pistol"])
    pulse = 0.65 + 0.35 * math.sin(time.time() * 4)
    for x0, y0, x1, y1, n in b["rects"]:
        X0, Y0, X1, Y1 = x0 * sx, y0 * sy, x1 * sx, y1 * sy
        # halo: varios trazos cada vez más anchos y más tenues
        for k, a in ((14, 0.10), (10, 0.16), (6, 0.28)):
            cr.set_source_rgba(r_, g_, b_, a * pulse)
            cr.set_line_width(k)
            cr.rectangle(X0, Y0, X1 - X0, Y1 - Y0)
            cr.stroke()
        cr.set_source_rgba(r_, g_, b_, 0.95)
        cr.set_line_width(2.5)
        cr.rectangle(X0, Y0, X1 - X0, Y1 - Y0)
        cr.stroke()
        cr.set_source_rgba(r_, g_, b_, 0.10 * pulse)
        cr.rectangle(X0, Y0, X1 - X0, Y1 - Y0)
        cr.fill()
        # número de orden de compra, en la esquina inferior izquierda de la casilla
        cx, cy, rad = X0 + 15 * sx, Y1 - 15 * sy, 11 * sy
        cr.set_source_rgba(r_, g_, b_, 1)
        cr.arc(cx, cy, rad, 0, 2 * math.pi)
        cr.fill()
        cr.set_source_rgba(0.04, 0.06, 0.09, 1)
        cr.select_font_face("Sans", cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_BOLD)
        cr.set_font_size(14 * sy)
        t = str(n)
        e = cr.text_extents(t)
        cr.move_to(cx - e.width / 2 - e.x_bearing, cy - e.height / 2 - e.y_bearing)
        cr.show_text(t)
    # tipo de compra junto al dinero, en la barra superior del menú
    if b.get("tipo"):
        cr.select_font_face("Sans", cairo.FONT_SLANT_ITALIC, cairo.FONT_WEIGHT_BOLD)
        cr.set_font_size(19 * sy)
        t = b["tipo"]
        e = cr.text_extents(t)
        x, y = 380 * sx, 186 * sy
        cr.set_source_rgba(r_, g_, b_, 0.95)
        cr.rectangle(x - 8 * sx, y, e.x_advance + 16 * sx, 26 * sy)
        cr.fill()
        cr.set_source_rgba(0.04, 0.06, 0.09, 1)
        cr.move_to(x, y + 13 * sy - e.height / 2 - e.y_bearing)
        cr.show_text(t)
        # el porqué, en la zona vacía de abajo del menú
        if b.get("porque"):
            cr.select_font_face("Sans", cairo.FONT_SLANT_NORMAL, cairo.FONT_WEIGHT_NORMAL)
            cr.set_font_size(15 * sy)
            x2, maxw = 272 * sx, 1185 * sx
            words, line, yy = b["porque"].split(), "", 940 * sy
            lines = []
            for w_ in words:
                if cr.text_extents((line + " " + w_).strip()).x_advance > maxw - x2 and line:
                    lines.append(line); line = w_
                else:
                    line = (line + " " + w_).strip()
            lines.append(line)
            for k, ln in enumerate(lines[:2]):
                cr.set_source_rgba(0, 0, 0, 0.75)
                cr.move_to(x2 + 1, yy + 11 * sy + k * 20 * sy + 1)
                cr.show_text(ln)
                cr.set_source_rgba(1, 1, 1, 0.95)
                cr.move_to(x2, yy + 11 * sy + k * 20 * sy)
                cr.show_text(ln)


win.connect("draw", on_draw)


def set_click_through():
    win.input_shape_combine_region(cairo.Region())


def poll():
    try:
        b = json.loads(urllib.request.urlopen(URL, timeout=0.5).read())
    except Exception:
        b = {}
    show = bool(b.get("tipo"))
    state["b"] = b
    if show:
        state["idle"] = 0
        if not win.get_visible():
            if place():
                win.show_all()
                set_click_through()
        win.queue_draw()
    else:
        if win.get_visible():
            win.hide()
        state["idle"] += 1
        # sin menú durante 10 minutos: se cierra (el servicio la vuelve a abrir con la B)
        if state["idle"] > 10 * 60 * 10:
            Gtk.main_quit()
            return False
    return True


GLib.timeout_add(100, poll)
Gtk.main()
