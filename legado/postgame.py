#!/usr/bin/env python3
"""CS2 Coach — después de la partida: transcribe el audio de la sesión (CPU, prioridad mínima).

Uso: postgame.py SESION_DIR [--keep-audio]
Escribe transcripcion.json en la sesión y, si no se pide lo contrario, borra el audio.
"""
import json, os, subprocess, sys, glob
import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from calls import initial_prompt

MODEL = os.environ.get("CS2COACH_WHISPER", "small")
KEEP = "--keep-audio" in sys.argv or os.environ.get("CS2COACH_KEEP_AUDIO") == "1"


def load_audio(path):
    raw = subprocess.run(["ffmpeg", "-v", "error", "-i", path, "-f", "f32le", "-ac", "1", "-ar", "16000", "-"],
                         capture_output=True).stdout
    return np.frombuffer(raw, np.float32)


def main(d):
    evs = [json.loads(l) for l in open(os.path.join(d, "eventos.jsonl"))]
    mapa = next((e.get("map") for e in evs if e.get("tipo") == "inicio"), "") or ""
    starts = {e["archivo"]: e["t"] for e in evs if e.get("tipo") == "voz_inicio"}
    places = []
    try:
        cj = json.load(open(max(glob.glob(os.path.expanduser("~/.awpy/*/callouts.json")))))
        places = sorted({c["name"] for c in cj.get(mapa, [])})
    except Exception:
        pass
    from faster_whisper import WhisperModel
    m = WhisperModel(MODEL, device="cpu", compute_type="int8", cpu_threads=4)
    out = []
    files = [("mic", "mic.opus", 0.0)] + [("voz", f, starts.get(f, 0.0)) for f in sorted(starts)]
    for src, fn, t0 in files:
        p = os.path.join(d, fn)
        if not os.path.exists(p):
            continue
        a = load_audio(p)
        if len(a) < 16000:
            continue
        segs, _ = m.transcribe(a, language="es", vad_filter=True, vad_parameters={"min_silence_duration_ms": 400}, initial_prompt=initial_prompt(places),
                               condition_on_previous_text=False)
        for s in segs:
            txt = s.text.strip()
            if txt:
                out.append({"src": src, "t": round(t0 + s.start, 2), "fin": round(t0 + s.end, 2), "texto": txt})
    out.sort(key=lambda x: x["t"])
    json.dump({"mapa": mapa, "modelo": MODEL, "frases": out}, open(os.path.join(d, "transcripcion.json"), "w"),
              ensure_ascii=False, indent=0)
    if not KEEP:
        for f in glob.glob(os.path.join(d, "*.opus")):
            os.remove(f)
    # descarga/análisis de la demo (si ya está disponible) con los calls ya transcritos
    subprocess.run([os.path.join(os.path.dirname(os.path.abspath(__file__)), "auto.sh")],
                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    msg = f"Audio transcrito ({len(out)} frases). El informe sale en cuanto esté la demo."
    subprocess.Popen(["notify-send", "-a", "CS2 Coach", "CS2 Coach", msg])


if __name__ == "__main__":
    main(sys.argv[1])
