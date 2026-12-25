"""Añade cada diseño de la galería con el ratón, en el segundo monitor, y mira cómo queda guardado y dibujado (~45 s).
Nunca cambia la ventana activa. Uso: python -I ui_galeria.py <carpeta con los .exe> [sin-juego]. Capturas en target/out/ui/app-gal-*.png."""
import math, os, sys, time, tomllib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7, ui_app as A
from h7 import ok, U
NEW = [("Pulso", ["pulse"]), ("Isla", ["big", "chart", "row", "row", "advice"]), ("Aros", ["rings"]), ("Directo", ["banner"]), ("Mosaico", ["tiles"]), ("Arco", ["gauge"]), ("Niveles", ["big", "levels"]), ("Clásico", ["table", "chart"])]


def conf(): return tomllib.load(open(h7.CFG, "rb"))["global"]
def now(): g = conf(); return next(p for p in g["pages"] if p["name"] == g["page"])
def card(i, w, scroll):
    """Centro de una muestra: las mismas cuentas que `gallery.rs`."""
    room = w - 76 - 56; cols = min(4, max(1, (room + 18) // 308)); cw = math.floor((room + 18) / cols - 18); ch = round(cw * .62)
    return 104 + (i % cols) * (cw + 18) + cw / 2, 132 + 34 + 20 + 18 + (i // cols) * (ch + 62 + 18) + ch / 2 - scroll


with A.Run() as r:
    time.sleep(3 if not A.GAME else 8); A.click(38, 102); time.sleep(1); w, t, _ = A.pixels(A.app()); print("tamaño", w, t)
    x = 104 + 440; A.click(x, 96); time.sleep(1.6); A.shot("gal-1"); [A.wheel(-3) for _ in range(5)]; A.shot("gal-2"); [A.wheel(3) for _ in range(9)]
    A.click(x, 96); time.sleep(.3)
    ok("abrirla y cerrarla no cambia nada", len(conf()["pages"]) == 4)
    for n, (name, kinds) in enumerate(NEW):
        A.click(x, 96); time.sleep(.3); i = n + 4; scroll = 0; cx, cy = card(i, w, 0)
        while cy - scroll > t - 90: A.wheel(-1); scroll += 90
        A.click(cx, cy - scroll); done = h7.until(lambda: conf().get("page") == name, 4); d = now()["design"]
        ok(name, done and [p["kind"] for p in d["pieces"]] == kinds, conf().get("page")); time.sleep(1.4); A.shot(f"gal-{name}")
        # Se borra para que «+ Nuevo» siga en su sitio: deshacer.
        A.click(w - 28 - 78 + 18, 96); h7.until(lambda: len(conf()["pages"]) == 4, 4)
    ok("deshacer los quita", len(conf()["pages"]) == 4); ok("sigue abierta", r.app.poll() is None)
    f = h7.owner(U.GetForegroundWindow()); ok("no quita el foco", f not in [p.pid for p in r.p])
