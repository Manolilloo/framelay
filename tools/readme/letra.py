"""Recorta Geist a unos caracteres y la devuelve como WOFF en base64, para incrustarla en los SVG del README.
GitHub no carga letras externas dentro de una imagen. Sin dependencias: vacía los dibujos que no se usan."""
import base64, struct, zlib
KEEP = ("OS/2", "cmap", "fvar", "glyf", "gvar", "head", "hhea", "hmtx", "HVAR", "loca", "maxp", "name", "post", "prep", "STAT")

def cmap(t):
    n = struct.unpack_from(">H", t, 2)[0]
    for i in range(n):
        o = struct.unpack_from(">HHI", t, 4 + 8 * i)[2]
        if struct.unpack_from(">H", t, o)[0] == 4:
            c = struct.unpack_from(">H", t, o + 6)[0] // 2; g = lambda k, f="H": struct.unpack_from(f">{c}{f}", t, o + k)
            end, start, delta, ro, base = g(14), g(16 + 2 * c), g(16 + 4 * c), g(16 + 6 * c), o + 16 + 6 * c; m = {}
            for j in range(c):
                for ch in range(start[j], min(end[j], 0xFFFE) + 1):
                    v = struct.unpack_from(">H", t, base + 2 * j + ro[j] + 2 * (ch - start[j]))[0] if ro[j] else ch
                    if v: m[ch] = (v + delta[j]) & 0xFFFF
            return m

def recorta(path, chars):
    b = open(path, "rb").read(); T = {}
    for i in range(struct.unpack_from(">H", b, 4)[0]):
        tag, _, o, n = struct.unpack_from(">4sIII", b, 12 + 16 * i); T[tag.decode()] = b[o:o + n]
    n = struct.unpack_from(">H", T["maxp"], 4)[0]; long = struct.unpack_from(">h", T["head"], 50)[0]
    loca = struct.unpack(f">{n + 1}{'I' if long else 'H'}", T["loca"][:(n + 1) * (4 if long else 2)]); loca = loca if long else [2 * x for x in loca]
    m = cmap(T["cmap"]); use = {0} | {m[ord(c)] for c in chars if ord(c) in m}; todo = list(use)
    while todo:                                                  # las letras con tilde se componen de otras
        g = T["glyf"][loca[x := todo.pop()]:loca[x + 1]]
        if g and struct.unpack_from(">h", g)[0] < 0:
            p = 10
            while True:
                f, c = struct.unpack_from(">HH", g, p); p += 4 + (4 if f & 1 else 2) + (2 if f & 8 else 4 if f & 64 else 8 if f & 128 else 0)
                if c not in use: use.add(c); todo.append(c)
                if not f & 32: break
    glyf, off = b"", [0]
    for i in range(n):
        if i in use: glyf += T["glyf"][loca[i]:loca[i + 1]]; glyf += b"\0" * (-len(glyf) % 4)
        off.append(len(glyf))
    T["glyf"] = glyf; T["loca"] = struct.pack(f">{n + 1}I", *off); T["head"] = T["head"][:50] + struct.pack(">h", 1) + T["head"][52:]
    v = T["gvar"]; flags, data = struct.unpack_from(">HI", v, 14); vo = struct.unpack_from(f">{n + 1}{'I' if flags & 1 else 'H'}", v, 20); vo = vo if flags & 1 else [2 * x for x in vo]
    shared = struct.unpack_from(">I", v, 8)[0]; ns = struct.unpack_from(">HH", v, 4)[1]; axes = struct.unpack_from(">H", v, 4)[0]; tuples = v[shared:shared + 2 * ns * axes]; body, o2 = b"", [0]
    for i in range(n):
        if i in use: body += v[data + vo[i]:data + vo[i + 1]]; body += b"\0" * (-len(body) % 4)
        o2.append(len(body))
    at = 20 + 4 * (n + 1); T["gvar"] = v[:8] + struct.pack(">I", at) + v[12:14] + struct.pack(">HI", 1, at + len(tuples)) + struct.pack(f">{n + 1}I", *o2) + tuples + body
    T["post"] = struct.pack(">I", 0x30000) + T["post"][4:32]
    tags = sorted(k for k in KEEP if k in T); pos = 44 + 20 * len(tags); head, blob, total = b"", b"", 12 + 16 * len(tags)
    for k in tags:
        d = T[k]; z = zlib.compress(d, 9); z = z if len(z) < len(d) else d; pad = d + b"\0" * (-len(d) % 4)
        head += struct.pack(">4sIIII", k.encode(), pos + len(blob), len(z), len(d), sum(struct.unpack(f">{len(pad) // 4}I", pad)) & 0xFFFFFFFF); blob += z + b"\0" * (-len(z) % 4); total += len(pad)
    w = struct.pack(">4sIIHHIHHIIIII", b"wOFF", 0x10000, pos + len(blob), len(tags), 0, total, 1, 0, 0, 0, 0, 0, 0) + head + blob
    return base64.b64encode(w).decode()
