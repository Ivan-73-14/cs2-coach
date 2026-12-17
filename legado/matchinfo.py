"""Lee del .dem.info (protobuf CDataGCCStrike15_v2_MatchInfo) la fecha de la partida."""


def _varint(b, i):
    x = s = 0
    while True:
        c = b[i]; i += 1
        x |= (c & 0x7F) << s; s += 7
        if c < 0x80:
            return x, i


def match_time(path):
    """campo 2 (matchtime, uint32) del mensaje raíz, o None."""
    try:
        b = open(path, "rb").read()
        i = 0
        while i < len(b):
            key, i = _varint(b, i)
            f, wt = key >> 3, key & 7
            if wt == 0:
                v, i = _varint(b, i)
                if f == 2:
                    return v
            elif wt == 2:
                n, i = _varint(b, i); i += n
            elif wt == 1:
                i += 8
            elif wt == 5:
                i += 4
            else:
                return None
    except Exception:
        return None
    return None
