"""Interpretar calls de voz (castellano/inglés) y cruzarlos con la demo."""
import math, re, unicodedata
import numpy as np

# palabra(s) habladas -> nombres de zona de la demo (se filtran por los que existen en el mapa)
ALIASES = [
    (r"\b(larga|long)\b", ["OutsideLong", "LongA", "LongDoors", "Long", "LongDog"]),
    (r"\b(corta|short|cat|catwalk)\b", ["ShortStairs", "Catwalk", "Short"]),
    (r"\b(medio|mid|middle)\b", ["Middle", "Mid", "TopofMid", "LowerMid", "MidDoors", "SecondMid"]),
    (r"\b(top mid|arriba medio)\b", ["TopofMid"]),
    (r"\b(conector|connector|con)\b", ["Connector"]),
    (r"\b(puente|bridge)\b", ["Bridge"]),
    (r"\b(canal|canales|canals)\b", ["Canal"]),
    (r"\b(agua|water)\b", ["Water", "Canal"]),
    (r"\b(ruinas|ruins)\b", ["Ruins"]),
    (r"\b(pasarela|walkway)\b", ["Walkway"]),
    (r"\b(palacio|palace)\b", ["PalaceInterior", "PalaceAlley"]),
    (r"\b(apps|apartamentos|apartments)\b", ["Apartments"]),
    (r"\b(banana)\b", ["Banana"]),
    (r"\b(rampa|ramp)\b", ["TRamp", "ARamp", "Ramp"]),
    (r"\b(jungla|jungle)\b", ["Jungle"]),
    (r"\b(ventana|window|sniper|nido)\b", ["SnipersNest"]),
    (r"\b(cocina|kitchen)\b", ["Kitchen"]),
    (r"\b(market|mercado|tienda|shop)\b", ["Shop"]),
    (r"\b(underpass|subterraneo|bajo medio)\b", ["Underpass"]),
    (r"\b(tunel|tuneles|tunnel|tunnels|tuns|tunas)\b", ["Tunnel", "Tunnels", "UpperTunnel", "LowerTunnel", "TunnelStairs"]),
    (r"\b(fuente|fountain)\b", ["Fountain"]),
    (r"\b(calle|street)\b", ["Street"]),
    (r"\b(callejon|alley)\b", ["Alley", "BackAlley", "SideAlley"]),
    (r"\b(heaven|cielo)\b", ["Heaven"]),
    (r"\b(hell|infierno)\b", ["Hell"]),
    (r"\b(main|principal)\b", ["Main", "AMain", "BMain", "TMain", "MainHall"]),
    (r"\b(ct|base ct|spawn ct)\b", ["CTSpawn"]),
    (r"\b(base t|spawn t)\b", ["TSpawn"]),
    (r"\b(puertas|doors)\b", ["MidDoors", "LongDoors", "BDoors"]),
    (r"\b(escaleras|stairs)\b", ["Stairs", "TStairs", "ShortStairs", "TunnelStairs", "AStairs"]),
    (r"\b(casa|house)\b", ["House"]),
    (r"\b(pit|pozo)\b", ["Pit"]),
    (r"\b(ladrillos|bricks)\b", ["Bricks"]),
    (r"\b(boost)\b", ["Boost", "ABoost"]),
    (r"\b(lobby)\b", ["Lobby"]),
    (r"\b(ramp|rampa)\b", ["Ramp"]),
    (r"\b(silo)\b", ["Silo"]),
    (r"\b(secret|secreto)\b", ["Secret"]),
    (r"\b(vents|ventilacion)\b", ["Vents"]),
    (r"\b(outside|fuera)\b", ["Outside", "OutsideA", "OutsideB", "OutsideLong", "OutsideTunnel"]),
]
SITE = [(r"\b(a|la a|site a|en a|sitio a)\b", "BombsiteA"), (r"\b(b|la b|site b|en b|sitio b|be)\b", "BombsiteB")]
NUM = {"uno": 1, "una": 1, "one": 1, "1": 1, "dos": 2, "two": 2, "2": 2, "tres": 3, "three": 3, "3": 3,
       "cuatro": 4, "four": 4, "4": 4, "cinco": 5, "five": 5, "5": 5, "todos": 5, "all": 5, "full": 5}
INFO_WORDS = r"\b(hay|estan|esta|se meten|meten|vienen|viene|van|uno|dos|tres|cuatro|cinco|todos|one|two|three|four|five|" \
             r"lit|tocado|tocao|toco|low|one hp|rush|pushing|push|empujan|asoma|asomado|asoman|awp|awper|planta|plantando|planting)\b"
OWN_POS = r"\b(voy|estoy|me voy|vamos|rotad|rota|roto|i'?m|going)\b"


def norm(s):
    s = unicodedata.normalize("NFKD", s.lower())
    return re.sub(r"[^a-z0-9' ]", " ", "".join(c for c in s if not unicodedata.combining(c)))


def initial_prompt(map_places):
    """sesgar a Whisper hacia el vocabulario de CS."""
    return ("Calls de Counter-Strike: uno en larga, dos en corta, medio, conector, se meten B, plantada, "
            "rotad, lit, tocado, one HP, AWP, flash, humo, molo, " + ", ".join(sorted(map_places)[:30]) + ".")


def parse_call(text, map_places):
    t = norm(text)
    places = set()
    for rx, names in ALIASES:
        if re.search(rx, t):
            places |= {n for n in names if n in map_places}
    for rx, name in SITE:
        if re.search(rx, t) and name in map_places:
            places.add(name)
    count = None
    for w in t.split():
        if w in NUM:
            count = NUM[w]
            break
    is_info = bool(re.search(INFO_WORDS, t)) or count is not None
    own = bool(re.search(OWN_POS, t)) and count is None
    return {"places": sorted(places), "count": count, "info": is_info and not own and bool(places)}


def sync_offset(events, freeze_ticks, tickrate=64):
    """segundos de sesión = tick/64 + offset. Cuadra el inicio de cada ronda (GSI) con la demo."""
    live_t = {}
    prev = None
    for e in events:
        r = (e.get("round") or {}).get("phase")
        if r == "live" and prev != "live":
            n = (e.get("map") or {}).get("round")
            if n is not None:
                live_t.setdefault(int(n), e["t"])
        if r:
            prev = r
    diffs = [live_t[k] - freeze_ticks[k] / tickrate for k in live_t if k < len(freeze_ticks)]
    if not diffs:
        return None, 0
    off = float(np.median(diffs))
    good = [d for d in diffs if abs(d - off) < 2]
    return off, len(good)
