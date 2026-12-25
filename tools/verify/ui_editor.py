"""Maneja el editor de piezas de verdad en el segundo monitor: arrastra, cambia, deshace y comprueba lo que queda
guardado en el archivo (~45 s). Nunca cambia la ventana activa. Uso: python -I ui_editor.py <carpeta con los .exe> [sin-juego]."""
import os, sys, time, tomllib
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7, ui_app as A
from h7 import ok, U


def pages(): return tomllib.load(open(h7.CFG, "rb"))["global"]["pages"]
def now(): g = tomllib.load(open(h7.CFG, "rb"))["global"]; return next(p for p in g["pages"] if p["name"] == g["page"])
def kinds(): d = now()["design"]; return d if isinstance(d, str) else [p["kind"] for p in d["pieces"]]


with A.Run() as r:
    time.sleep(3 if not A.GAME else 8); A.click(38, 102); time.sleep(1.8); w, t, _ = A.shot("editor"); print("tamaño", w, t)
    ok("empieza con el diseño incluido", kinds() == "complete", kinds())
    left = 76 + 28; pal = left + 60; row = lambda i: 233 + i * 56
    # Un clic en la paleta añade la pieza al final.
    A.click(pal, row(8)); ok("añadir con un clic", h7.until(lambda: kinds() != "complete" and kinds()[-1] == "separator", 4), kinds()); n = len(kinds()); A.shot("editor-pieza")
    # Arrastrar una nueva al principio del panel; a medio camino se hace una captura.
    osd = (left + 208 + 22 + 24 + 150, 72 + 60 + 24)
    A.move(pal, row(1)); U.PostMessageW(A.app(), 0x201, 1, A.xy(pal, row(1))); time.sleep(.05)
    for i in range(1, 11): A.move(pal + (osd[0] - pal) * i / 10, row(1) + (osd[1] + 12 - row(1)) * i / 10)
    A.shot("editor-arrastre"); U.PostMessageW(A.app(), 0x202, 0, A.xy(osd[0], osd[1] + 12)); time.sleep(.5)
    ok("arrastrar una nueva", h7.until(lambda: len(kinds()) == n + 1 and kinds()[0] == "chart", 4), kinds())
    # Llevarla a la paleta la quita.
    A.move(osd[0], osd[1] + 50); U.PostMessageW(A.app(), 0x201, 1, A.xy(osd[0], osd[1] + 50))
    for i in range(1, 9): A.move(osd[0] + (pal - osd[0]) * i / 8, osd[1] + 50 + (row(4) - osd[1] - 50) * i / 8)
    A.shot("editor-quitar"); U.PostMessageW(A.app(), 0x202, 0, A.xy(pal, row(4))); time.sleep(.4)
    ok("quitarla arrastrando", h7.until(lambda: len(kinds()) == n and kinds()[0] == "title", 4), kinds())
    # Deshacer y rehacer con los botones de arriba.
    undo, redo = (w - 28 - 78 + 18, 72 + 24), (w - 28 - 36 + 18, 72 + 24)
    A.click(*undo); ok("deshacer", h7.until(lambda: len(kinds()) == n + 1, 4), kinds()); A.click(*redo); ok("rehacer", h7.until(lambda: len(kinds()) == n, 4), kinds())
    A.shot("editor-fin"); ok("se mide lo que se ve", set(["GPU.Usage.Total", "CPU.Usage.Busiest"]) <= set(now()["metrics"]))
    other = [p["design"] for p in pages() if p["name"] != "Completo"]; ok("los demás no se tocan", other == ["compact", "strip", "fps"], other)
    # Opciones: textos, barras, sitio, forma y datos.
    d = lambda k: now()["design"].get(k); piece = lambda: now()["design"]["pieces"][7]; text = lambda t: [U.PostMessageW(A.app(), 0x102, ord(c), 0) for c in t]
    # El lateral empieza en x; las alturas son las del panel sin pieza elegida.
    x = w - 28 - 300; A.click(left + 200 + 60, t - 12); A.click(x + 150, 221); text("Mi año"); time.sleep(.2); A.key(0x0D); ok("ponerle nombre", h7.until(lambda: any(p["name"] == "Mi año" for p in pages()), 4), [p["name"] for p in pages()]); ok("y sigue siendo el que se ve", now()["name"] == "Mi año")
    A.click(x + 250, 463); ok("sitio", h7.until(lambda: (d("x"), d("y")) == (1, 1), 4), (d("x"), d("y"))); A.drag((x + 100, 564), (x + 200, 564)); ok("tamaño", h7.until(lambda: 160 < d("size") < 200, 4), d("size")); A.shot("editor-grande")
    A.click(x + 110, 308); ok("en tira", h7.until(lambda: d("direction") == "row", 4)); A.shot("editor-tira"); A.click(x + 40, 308); ok("en columna", h7.until(lambda: d("direction") is None, 4)); A.click(x + 30, 390); ok("arriba a la izquierda", h7.until(lambda: (d("x"), d("y")) == (0, 0), 4))
    A.drag((x + 200, 564), (x + 95, 564)); time.sleep(.3); A.click(left + 208 + 22 + 150, 463); A.shot("editor-barra"); A.click(x + 100, 236); A.shot("editor-datos")
    # Diseño nuevo, y volver a otro.
    A.click(*undo); time.sleep(.3); A.shot("editor-antes"); c = len(pages())
    A.click(left + 440, 96); time.sleep(.6); [A.wheel(-3) for _ in range(9)]; A.click(left + 180, t - 200); ok("diseño nuevo", h7.until(lambda: len(pages()) == c + 1 and kinds() == ["big"], 4), [p["name"] for p in pages()]); A.shot("editor-nuevo")
    A.click(left + 45, 96); ok("elegir otro", h7.until(lambda: kinds() == "compact", 4), now()["name"]); A.shot("editor-compacto")
    ok("sigue abierta", r.app.poll() is None); f = h7.owner(U.GetForegroundWindow()); print("    delante:", f, "antes:", h7.owner(r.front)); ok("no quita el foco", f not in [p.pid for p in r.p])
