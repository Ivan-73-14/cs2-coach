#!/usr/bin/env python3
"""CS2 Coach — grabador de partida (prototipo).

Mientras está abierto escucha Game State Integration de CS2. Cuando entras en una
partida graba, hasta que termina:
  - tu micro (fuente por defecto)          -> mic.opus
  - la voz de Discord/Yapfast (solo esa app) -> voz_NN.opus
  - los eventos del juego con marca de tiempo -> eventos.jsonl
Audio a 16 kbit/s Opus mono (~7 MB/hora por pista). Nada de vídeo.
"""
import json, os, signal, subprocess, sys, threading, time
from datetime import datetime
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PORT = 3556
BASE = os.path.expanduser("~/.local/share/cs2-coach/sesiones")
CS2_CFG = os.path.expanduser("~/.local/share/Steam/steamapps/common/Counter-Strike Global Offensive/game/csgo/cfg")
VOICE_APPS = ("yapfast", "discord", "webrtc voiceengine", "vesktop", "webcord", "teamspeak", "mumble")
END_GRACE = 45  # s sin mapa antes de dar la partida por terminada

GSI_CFG = f'''"CS2 Coach"
{{
  "uri" "http://127.0.0.1:{PORT}"
  "timeout" "1.0"
  "buffer" "0.1"
  "throttle" "0.25"
  "heartbeat" "10.0"
  "data"
  {{
    "provider" "1"
    "map" "1"
    "round" "1"
    "player_id" "1"
    "player_state" "1"
    "player_weapons" "1"
    "player_match_stats" "1"
    "player_position" "1"
    "phase_countdowns" "1"
    "map_round_wins" "1"
  }}
}}
'''


def notify(msg):
    print(time.strftime("%H:%M:%S"), msg, flush=True)
    subprocess.Popen(["notify-send", "-a", "CS2 Coach", "CS2 Coach", msg],
                     stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def voice_stream():
    """serial del stream de salida de la app de voz, o None."""
    try:
        dump = json.loads(subprocess.run(["pw-dump"], capture_output=True, text=True, timeout=5).stdout)
    except Exception:
        return None
    for o in dump:
        p = (o.get("info") or {}).get("props") or {}
        if p.get("media.class") != "Stream/Output/Audio":
            continue
        name = " ".join(str(p.get(k, "")) for k in ("application.name", "application.process.binary", "node.name")).lower()
        if any(a in name for a in VOICE_APPS):
            return str(p.get("object.serial", o["id"]))
    return None


class Track:
    """pw-record -> ffmpeg opus, a prioridad baja."""
    def __init__(self, target, path):
        cmd = ["pw-record", "--channels", "1", "--rate", "16000"]
        if target:
            cmd += ["--target", target]
        self.rec = subprocess.Popen(["nice", "-n", "15"] + cmd + ["-"], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.enc = subprocess.Popen(["nice", "-n", "15", "ffmpeg", "-hide_banner", "-loglevel", "error", "-y",
                                     "-i", "-", "-c:a", "libopus", "-b:a", "16k", "-application", "voip", path],
                                    stdin=self.rec.stdout, stderr=subprocess.DEVNULL)
        self.rec.stdout.close()

    def alive(self):
        return self.rec.poll() is None

    def stop(self):
        if self.rec.poll() is None:
            self.rec.send_signal(signal.SIGINT)
        try:
            self.rec.wait(5)
        except subprocess.TimeoutExpired:
            self.rec.kill()
        try:
            self.enc.wait(10)
        except subprocess.TimeoutExpired:
            self.enc.kill()


class Session:
    def __init__(self, gs):
        mp = gs.get("map", {})
        self.t0 = time.monotonic()
        self.dir = os.path.join(BASE, datetime.now().strftime("%Y%m%d-%H%M%S") + "_" + mp.get("name", "mapa"))
        os.makedirs(self.dir, exist_ok=True)
        self.ev = open(os.path.join(self.dir, "eventos.jsonl"), "a")
        self.mic = Track(None, os.path.join(self.dir, "mic.opus"))
        self.voice, self.nvoice = None, 0
        self.lock = threading.Lock()
        self.log({"tipo": "inicio", "epoch": time.time(), "map": mp.get("name"), "modo": mp.get("mode"),
                  "steamid": gs.get("provider", {}).get("steamid")})
        self.check_voice()
        notify(f"Grabando partida en {mp.get('name', '?')}")

    def now(self):
        return round(time.monotonic() - self.t0, 2)

    def log(self, obj):
        obj = {"t": self.now(), **obj}
        with self.lock:
            self.ev.write(json.dumps(obj, ensure_ascii=False, separators=(",", ":")) + "\n")
            self.ev.flush()

    def check_voice(self):
        if self.voice and self.voice.alive():
            return
        tgt = voice_stream()
        if tgt:
            self.nvoice += 1
            fn = f"voz_{self.nvoice:02d}.opus"
            self.voice = Track(tgt, os.path.join(self.dir, fn))
            self.log({"tipo": "voz_inicio", "archivo": fn})

    def close(self, why):
        self.log({"tipo": "fin", "motivo": why, "epoch": time.time()})
        self.mic.stop()
        if self.voice:
            self.voice.stop()
        self.ev.close()
        mb = sum(os.path.getsize(os.path.join(self.dir, f)) for f in os.listdir(self.dir)) / 1e6
        notify(f"Partida guardada ({self.now() / 60:.0f} min, {mb:.1f} MB). Transcribiendo audio…")
        postgame(self.dir)
        pause_post(False)


STATE = {"session": None, "last_map": 0.0, "prev": {}}
POST = []  # procesos de postgame (se pausan si empieza otra partida)
VENV_PY = os.path.join(os.path.dirname(os.path.abspath(__file__)), ".venv", "bin", "python")


def postgame(d):
    p = subprocess.Popen(["nice", "-n", "19", "ionice", "-c3", VENV_PY,
                          os.path.join(os.path.dirname(os.path.abspath(__file__)), "postgame.py"), d],
                         stdout=subprocess.DEVNULL, stderr=open(os.path.join(d, "postgame.log"), "w"))
    POST.append(p)


def pause_post(stop):
    for p in list(POST):
        if p.poll() is not None:
            POST.remove(p)
            continue
        p.send_signal(signal.SIGSTOP if stop else signal.SIGCONT)

LOCK = threading.Lock()


def interesting(gs):
    """lo que guardamos de cada mensaje: solo lo que cambia."""
    out = {}
    for k in ("map", "round", "player", "phase_countdowns"):
        if k in gs:
            out[k] = gs[k]
    if "player" in out:  # solo nos interesa el jugador local (no espectando)
        prov = gs.get("provider", {}).get("steamid")
        out["yo"] = out["player"].get("steamid") == prov
    return out


def on_state(gs):
    with LOCK:
        mp = gs.get("map")
        s = STATE["session"]
        if mp:
            STATE["last_map"] = time.monotonic()
            phase = mp.get("phase")
            if s is None and phase in ("warmup", "live", "intermission") and mp.get("mode") != "deathmatch":
                pause_post(True)
                s = STATE["session"] = Session(gs)
            if s and phase == "gameover":
                s.log({"tipo": "estado", **interesting(gs)})
                s.close("gameover")
                STATE["session"] = None
                return
        if s:
            snap = interesting(gs)
            # no guardar repetidos (heartbeat)
            key = json.dumps({k: v for k, v in snap.items() if k != "phase_countdowns"}, sort_keys=True)
            if key != STATE["prev"].get("key"):
                STATE["prev"]["key"] = key
                s.log({"tipo": "estado", **snap, **({"antes": gs["previously"]} if "previously" in gs else {})})


class H(BaseHTTPRequestHandler):
    def do_POST(self):
        n = int(self.headers.get("Content-Length", 0))
        try:
            on_state(json.loads(self.rfile.read(n)))
        except Exception as e:
            print("error:", e, file=sys.stderr)
        self.send_response(200); self.end_headers()

    def log_message(self, *a):
        pass


def watchdog():
    while True:
        time.sleep(5)
        with LOCK:
            s = STATE["session"]
            if not s:
                continue
            if time.monotonic() - STATE["last_map"] > END_GRACE:
                s.close("sin mapa (saliste de la partida)")
                STATE["session"] = None
            else:
                s.check_voice()


def main():
    cfg = os.path.join(CS2_CFG, "gamestate_integration_cs2coach.cfg")
    if os.path.isdir(CS2_CFG) and not os.path.exists(cfg):
        open(cfg, "w").write(GSI_CFG)
        notify("Config GSI instalada: reinicia CS2 para que empiece a enviar datos")
    os.makedirs(BASE, exist_ok=True)
    srv = ThreadingHTTPServer(("127.0.0.1", PORT), H)
    threading.Thread(target=watchdog, daemon=True).start()

    def bye(*_):
        with LOCK:
            if STATE["session"]:
                STATE["session"].close("programa cerrado")
                STATE["session"] = None
        notify("Cerrado")
        os._exit(0)
    signal.signal(signal.SIGINT, bye)
    signal.signal(signal.SIGTERM, bye)
    notify("Abierto: esperando partida")
    srv.serve_forever()


if __name__ == "__main__":
    main()
