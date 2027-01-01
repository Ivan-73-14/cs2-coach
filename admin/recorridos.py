#!/usr/bin/env python3
"""Lee los recorridos de la base común: formato TRY3 (app/src/recorridos.rs) y el anterior, TRY2.
leer(bytes) -> {"orden": [posición de cada jugador en la fila, 255 = no está],
                "tramos": [(ronda, jugador, [(muestra, x, y, z)…], [(muestra, yaw, pitch)…])…]}   (muestras de 1/16 s)
Uso: recorridos.py archivo.tray   (muestra un resumen)"""
import sys, zlib


class _Dec:
    def __init__(self, b):
        self.b, self.i, self.r, self.c, self.p = b, 0, 0xFFFFFFFF, 0, {}
        for _ in range(5):
            self.c = ((self.c << 8) | self._next()) & 0xFFFFFFFF

    def _next(self):
        x = self.b[self.i] if self.i < len(self.b) else 0
        self.i += 1
        return x

    def bit(self, k):
        p = self.p.get(k, 1024)
        r = (self.r >> 11) * p
        if self.c < r:
            self.r, b = r, 0
            self.p[k] = p + ((2048 - p) >> 5)
        else:
            self.c -= r
            self.r -= r
            self.p[k], b = p - (p >> 5), 1
        while self.r < 1 << 24:
            self.r <<= 8
            self.c = ((self.c << 8) | self._next()) & 0xFFFFFFFF
        return b

    def nat(self, campo, ctx):
        base = (campo * 64 + ctx) * 512
        k = 1
        for _ in range(5):
            k = k * 2 + self.bit(base + k)
        n, v, pre = k - 31, 1, 1
        for i in range(n - 2, -1, -1):
            alto = n - 2 - i
            b = self.bit(base + (32 + n * 8 + pre if alto < 3 else 300 + i))
            v = v * 2 + b
            if alto < 2:
                pre = pre * 2 + b
        return v - 1

    def ent(self, campo, ctx, ant):
        a = self.nat(campo, ctx)
        if a and self.bit((campo * 64 + ctx) * 512 + 400 + (ant > 0) - (ant < 0) + 1):
            return -a
        return a


def _bt(x):
    return min(abs(x).bit_length(), 7)


def _try3(b):
    qp, qm, d = b[4], b[5] / 10, _Dec(b[6:])
    orden = [0] * d.nat(0, 0)
    orden = [d.nat(0, 1) for _ in orden]
    tramos, ronda, t0 = [], 0, 0
    for _ in range(d.nat(0, 2)):
        ronda = (ronda + d.nat(0, 3)) & 0xFFFFFFFF
        jug = d.nat(0, 4)
        pos, a, e = [], [t0, 0, 0, 0], [0] * 4
        for i in range(d.nat(0, 5)):
            ini = i == 0
            t = d.ent(1, 63 if ini else _bt(e[0]), -1)
            x = d.ent(2, 63 if ini else _bt(t), e[1])
            y = d.ent(3, 63 if ini else _bt(t) * 4 + min(_bt(x) // 2, 3), e[2])
            z = d.ent(4, 63 if ini else _bt(t) * 2 + (e[3] != 0), e[3])
            e = [t, x, y, z]
            a = [p + q for p, q in zip(a, e)]
            pos.append((a[0], a[1] * qp, a[2] * qp, a[3] * qp))
            if ini:
                t0 = a[0]
        mira, a, e = [], [t0, 0, 0], [0] * 3
        for i in range(d.nat(0, 6)):
            ini = i == 0
            t = d.ent(5, 63 if ini else _bt(e[0]), -1)
            y = d.ent(6, 63 if ini else _bt(t) * 4 + min(_bt(e[1]) // 2, 3), e[1])
            p = d.ent(7, 63 if ini else min(_bt(t), 3) * 8 + _bt(y), e[2])
            e = [t, y, p]
            a = [u + v for u, v in zip(a, e)]
            mira.append((a[0], a[1] * qm, a[2] * qm))
        tramos.append((ronda, jug, pos, mira))
    return {"orden": orden, "tramos": tramos}


def _try2(b):
    i = 4

    def vu():
        nonlocal i
        x = s = 0
        while True:
            c = b[i]
            i += 1
            x |= (c & 127) << s
            s += 7
            if c < 128:
                return x

    def vz():
        u = vu()
        return (u >> 1) ^ -(u & 1)

    def puntos(n, esc):
        a, out = [0] * len(esc), []
        for _ in range(n):
            a = [x + vz() for x in a]
            out.append(tuple(x * k for x, k in zip(a, esc)))
        return out
    orden = [vu() for _ in range(vu())]
    tramos = []
    while i < len(b):
        r, p = vu(), vu()
        pos = puntos(vu(), (1, 1, 1, 1))
        tramos.append((r, p, pos, puntos(vu(), (1, .1, .1))))
    return {"orden": orden, "tramos": tramos}


def leer(b):
    if b[:4] == b"TRY3":
        return _try3(b)
    b = zlib.decompress(b)
    if b[:4] != b"TRY2":
        raise ValueError("formato de recorridos desconocido")
    return _try2(b)



LETRAS = [chr(c) for c in range(35, 127) if chr(c) not in "\\|~"]


def resumen(mv):
    """Resumen de movimiento de la base común (rc["mv"], ver resumen_mov en app/src/analysis.rs) -> lista de
    {"ronda", "jugador" (posición en la fila), "lado" (2 T, 3 CT), "zonas": [nombre cada 2 s], "pos": [(x, y) cada 4 s, centro de la casilla]}"""
    n, out = {c: i for i, c in enumerate(LETRAS)}, []
    for r, (zs, cs) in enumerate(zip(mv["t"], mv["c"]), 1):
        for j, (z, c) in enumerate(zip(zs.split("|"), cs.split("|"))):
            if not z:
                continue
            x, y = n[c[0]] - 44, n[c[1]] - 44
            pos = [(x, y)]
            for q in c[2:]:
                x, y = x + n[q] // 9 - 4, y + n[q] % 9 - 4
                pos.append((x, y))
            out.append({"ronda": r, "jugador": j, "lado": int(z[0]), "zonas": [mv["z"][n[q]] if q in n else "" for q in z[1:]],
                        "pos": [(a * 256 + 128, b * 256 + 128) for a, b in pos]})
    return out


if __name__ == "__main__":
    for f in sys.argv[1:]:
        r = leer(open(f, "rb").read())
        print(f"{f}: {len(r['orden'])} jugadores, {len(r['tramos'])} tramos, {sum(len(t[2]) for t in r['tramos'])} posiciones, "
              f"{sum(len(t[3]) for t in r['tramos'])} miras, {max((t[0] for t in r['tramos']), default=0)} rondas")
