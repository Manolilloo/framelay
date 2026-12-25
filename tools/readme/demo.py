"""Graba la ventana real para el README: docs/img/app.webp, y dos capturas en target/out/tmp (~70 s). En el segundo monitor y sin quitar el foco.
Uso, desde la carpeta del proyecto: python -X utf8 tools/readme/demo.py target/release
Los datos son de verdad. El «juego» es la ventana de prueba, con algún tirón a propósito; el puntero se dibuja después."""
import ctypes as C, os, sys, threading, time
from ctypes import wintypes as W
from PIL import Image, ImageDraw, ImageFilter
sys.dont_write_bytecode = True; sys.path.insert(0, "tools/verify")
import ui_app as A
from ui_app import U
A.EXTRA = ["--ritmo"]; SIZE = (1000, 650)
frames, cursor, stop = [], [900.0, 420.0, 0.0], False

def record():
    while not stop:
        t = time.time(); w, h, b = A.pixels(A.app()); frames.append((t, w, h, b, tuple(cursor))); time.sleep(max(0, 1 / 15 - (time.time() - t)))

def go(x, y, s=.55, held=0):
    x0, y0 = cursor[:2]; n = int(s * 60)
    for i in range(1, n + 1):
        e = 1 - (1 - i / n) ** 3; cursor[:2] = x0 + (x - x0) * e, y0 + (y - y0) * e; U.PostMessageW(A.app(), 0x200, held, A.xy(*cursor[:2])); time.sleep(1 / 60)
def press(x, y, wait): go(x, y); cursor[2] = 1; U.PostMessageW(A.app(), 0x201, 1, A.xy(x, y)); time.sleep(.12); U.PostMessageW(A.app(), 0x202, 0, A.xy(x, y)); cursor[2] = 0; time.sleep(wait)
def drag(a, b, s): go(*a); cursor[2] = 1; U.PostMessageW(A.app(), 0x201, 1, A.xy(*a)); time.sleep(.1); go(*b, s, 1); U.PostMessageW(A.app(), 0x202, 0, A.xy(*b)); cursor[2] = 0

ARROW = [(0, 0), (0, 17), (4, 13.4), (7, 20), (10, 18.8), (7.2, 12.4), (12.4, 12.2)]
def draw(f):
    _, w, h, b, (x, y, down) = f; im = Image.frombuffer("RGB", (w, h), b, "raw", "BGRX", 0, 1).copy(); s = 1.5 if not down else 1.32
    big = Image.new("L", (160, 160)); ImageDraw.Draw(big).polygon([(16 + px * s * 4, 16 + py * s * 4) for px, py in ARROW], fill=255); mask = big.resize((40, 40), Image.LANCZOS)
    at = (int(x) - 4, int(y) - 4); im.paste((8, 9, 11), at, mask.filter(ImageFilter.MaxFilter(3))); im.paste((246, 247, 249), at, mask); return im

if __name__ == "__main__":
    k = C.WinDLL("kernel32"); k.SetThreadExecutionState(0x80000003)  # sin salvapantallas mientras graba: Windows no mostraría nada
    with A.Run() as r:
        # Pequeña y a la vista: si otra ventana la tapa entera, Windows no la muestra y no hay FPS que medir
        U.SetWindowPos.argtypes = [W.HWND, W.HWND] + [C.c_int] * 4 + [W.UINT]; game = U.FindWindowW("framelay-pantalla", None)
        def show():
            while not stop: U.SetWindowPos(game, C.c_void_p(-1), 1950, -330, 260, 180, 0x10); time.sleep(.3)
        threading.Thread(target=show, daemon=True).start()
        time.sleep(3); U.PostMessageW(A.app(), 6, 1, 0); time.sleep(46)
        still = {}; snap = lambda n: still.__setitem__(n, A.pixels(A.app())); snap("inicio")
        t = threading.Thread(target=record); t.start(); time.sleep(2.6); press(38, 102, 1.3); drag((330, 210), (690, 640), .9); time.sleep(.8)
        press(1023, 130, 1.2); press(1110, 130, 1.1); press(947, 130, .7); drag((993, 444), (1080, 444), .6); time.sleep(.9); snap("overlay"); press(38, 214, 1.2); press(38, 46, .9); go(900, 420, .5); stop = True; t.join()
    print(len(frames), "fotogramas", round(frames[-1][0] - frames[0][0], 1), "s")
    ims = [draw(f).resize(SIZE, Image.LANCZOS) for f in frames]; ms = [round((b[0] - a[0]) * 1000) for a, b in zip(frames, frames[1:])] + [400]
    ims[0].save("docs/img/app.webp", save_all=True, append_images=ims[1:], duration=ms, loop=0, quality=72, method=4, minimize_size=False); print("app.webp", os.path.getsize("docs/img/app.webp") // 1024, "KB")
    os.makedirs("target/out/tmp/demo", exist_ok=True)
    for n, (w, h, b) in still.items(): Image.frombuffer("RGB", (w, h), b, "raw", "BGRX", 0, 1).save(f"target/out/tmp/{n}.png")
    [ims[i].save(f"target/out/tmp/demo/{i:03}.png") for i in range(0, len(ims), max(1, len(ims) // 12))]
