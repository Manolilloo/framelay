"""Hojas con todos los diseños incluidos, dibujados por el mismo código que en el juego, sobre fondos claros y oscuros y con
casos extremos. No abre ventanas. Uso: python -I laminas.py <carpeta con laminas.exe> [escala]. Las deja en target/out/laminas.
Necesita Pillow. Lo que las pruebas no ven (algo feo, apretado o que no se lee) hay que mirarlo aquí."""
import os, subprocess as sp, sys
from concurrent.futures import ThreadPoolExecutor
from PIL import Image, ImageDraw
exe = os.path.abspath(sys.argv[1] + "/laminas.exe"); k = sys.argv[2] if len(sys.argv) > 2 else "1"; K = float(k); out = "target/out/laminas"; os.makedirs(out, exist_ok=True)
BACK = {"noche": ((12, 21, 48), (61, 84, 128)), "nieve": ((127, 180, 226), (255, 255, 255)), "arena": ((214, 158, 96), (92, 122, 60))}
def ground(name, w, h):
    a, b = BACK[name]; g = Image.new("RGB", (1, h)); [g.putpixel((0, y), tuple(round(a[i] + (b[i] - a[i]) * y / max(1, h - 1)) for i in range(3))) for y in range(h)]; g = g.resize((w, h)); d = ImageDraw.Draw(g)
    # Un fondo de verdad no es liso: manchas claras y oscuras por debajo de las letras.
    for i in range(0, w, 46): d.polygon([(i, h), (i + 23, h - 40 - i * 37 % 90), (i + 46, h)], fill=tuple(max(0, c - 70) for c in b))
    return g
def one(case):
    d = f"{out}/{case}"; os.makedirs(d, exist_ok=True); said = []
    for l in filter(None, sp.run([exe, d, k, case], capture_output=True, text=True, check=True, creationflags=0x08000000).stdout.split("\n")):
        n, w, h, x, y, stuck, ms = l.split(); w, h, x, y = int(w), int(h), float(x), float(y); raw = open(f"{d}/{n}.raw", "rb").read(); os.remove(f"{d}/{n}.raw")
        px = Image.frombuffer("RGBa", (w, h), raw, "raw", "BGRa", 0, 1).convert("RGBA"); pad = round(24 * K); W, H = w + 2 * pad, h + 2 * pad; row = Image.new("RGB", (3 * W + 20, H), (30, 30, 30))
        for i, b in enumerate(BACK):
            g = ground(b, W, H); at = (0 if stuck == "true" and x == 0 else 2 * pad if stuck == "true" and x == 1 else pad, 0 if stuck == "true" and y == 0 else pad); g.paste(px, at, px); row.paste(g, (i * (W + 10), 0))
        row.save(f"{d}/{n}.png"); said.append(f"{case} {n} {w}x{h} {ms} ms")
    return "\n".join(said)
with ThreadPoolExecutor(4) as pool: print("\n".join(pool.map(one, ("normal", "limite", "sin", "raro", "poco", "tirones", "opciones"))))
