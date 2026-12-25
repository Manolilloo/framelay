"""Graba el programa real para el README: docs/img/overlay.webp, editor.webp e inicio.webp. Necesita Pillow.
Todo pasa en el segundo monitor, sin quitar el foco. Uso, desde la carpeta del proyecto:
    python -X utf8 tools/readme/demo.py target/release overlay    el overlay sobre la escena de prueba (~35 s)
    python -X utf8 tools/readme/demo.py target/release ventana    el editor y el panel de inicio (~85 s: hace falta un minuto de datos)
Los datos son de verdad. El «juego» es `pantalla --escena`, con algún tirón a propósito; el puntero se dibuja después.
Deja una hoja de contactos de cada clip en target/out/readme: hay que mirarla antes de subirlo."""
import ctypes as C, os, subprocess as sp, sys, threading, time
from ctypes import wintypes as W
from PIL import Image, ImageDraw, ImageFilter
sys.dont_write_bytecode = True; sys.path.insert(0, "tools/verify")
import h7, ui_app as A
from ui_app import U
SCENE = ["--ritmo", "--escena", "--caja"]; WIDTH, FPS = 960, 20; OUT = "target/out/readme"; os.makedirs(OUT, exist_ok=True)


def save(name, ims, ms, quality):
    """Esquinas redondeadas transparentes: vale para el tema claro y el oscuro de GitHub."""
    w, h = WIDTH, round(WIDTH * ims[0].height / ims[0].width); m = Image.new("L", (w * 4, h * 4)); ImageDraw.Draw(m).rounded_rectangle((0, 0, w * 4 - 1, h * 4 - 1), 72, fill=255); m = m.resize((w, h), Image.LANCZOS)
    ims = [i.resize((w, h), Image.LANCZOS) for i in ims]; [i.putalpha(m) for i in ims]; path = f"docs/img/{name}.webp"
    ims[0].save(path, save_all=True, append_images=ims[1:], duration=ms, loop=0, quality=quality, method=4); print(path, f"{w}x{h}", len(ims), "fotogramas", round(sum(ms) / 1000, 1), "s", os.path.getsize(path) // 1024, "KB")
    pick = ims[::max(1, len(ims) // 15)][:16]; s = Image.new("RGB", (4 * 480, 4 * (h // 2 + 4))); [s.paste(p.resize((476, h // 2)).convert("RGB"), (i % 4 * 480, i // 4 * (h // 2 + 4))) for i, p in enumerate(pick)]; s.save(f"{OUT}/{name}.png")


# --- El overlay sobre la escena ---------------------------------------------------------------------------------------
U.GetTopWindow.restype = U.GetWindow.restype = W.HWND; U.GetWindow.argtypes = [W.HWND, C.c_uint]
def over(game, box):
    """La clase de la primera ventana a la vista que esté por encima de la escena y la toque. Recorre el orden de Windows, sin preguntar a ninguna."""
    x, y, w, h = box; r = W.RECT(); off = W.DWORD(); mine = h7.window(); one = U.GetTopWindow(None); dwm = C.windll.dwmapi.DwmGetWindowAttribute; dwm.argtypes = [W.HWND, W.DWORD, C.c_void_p, W.DWORD]
    while one and one != game:
        U.GetWindowRect(one, C.byref(r)); dwm(one, 14, C.byref(off), 4)
        if one != mine and U.IsWindowVisible(one) and not off.value and r.left < x + w and r.right > x and r.top < y + h and r.bottom > y: b = C.create_unicode_buffer(60); U.GetClassNameW(W.HWND(one), b, 60); return b.value or "sin clase"
        one = U.GetWindow(one, 2)
    return "" if one == game else "la escena no está"


def overlay():
    """Se graba la pantalla, así que hay dos seguros: `captura` busca el monitor por coordenadas y, si otra ventana pisa
    el recuadro un solo instante, se tira todo sin escribirlo en el disco."""
    x, y, w, h = box = (613, -900, 1280, 720); n = round(10.5 * FPS)
    if U.GetSystemMetrics(80) < 2: sys.exit("hace falta un segundo monitor")
    open(h7.CFG, "w", encoding="utf8").write(open("crates/config/default.toml", encoding="utf8").read().replace('page = "Completo"', 'page = "Compacto"'))
    g = sp.Popen([A.D + "/examples/pantalla.exe", "d3d11", "ventana", "50", "2", *SCENE, *map(str, box)], stdout=sp.PIPE, creationflags=h7.NW); pid = g.stdout.readline().strip().decode()
    p = sp.Popen([A.D + "/framelay-cli.exe", "run", "--quiet", "--overlay", "--no-logs", "--config", h7.CFG, "--pid", pid], creationflags=h7.NW)
    try:
        game = U.FindWindowW("framelay-pantalla", None); h7.in_view(game, box); api = h7.Api(); h7.ok("aparece", h7.until(h7.visible, 10)); time.sleep(12)
        clean = lambda: not over(game, box); bad = 0
        if not clean(): sys.exit(f"una ventana tapa la escena ({over(game, box)}): no se graba")
        rec = sp.Popen([A.D + "/examples/captura.exe", *map(str, (*box, n, 1000 // FPS))], stdout=sp.PIPE, creationflags=h7.NW); data = []; t = threading.Thread(target=lambda: data.append(rec.stdout.read())); t.start(); start = time.time(); turns = [4.2, 7.8]
        while t.is_alive():
            bad += not clean()
            if turns and time.time() - start > turns[0]: turns.pop(0); api.ask("action", action="next_page")
            time.sleep(.02)
        bad += not clean()
    finally: p.kill(); g.kill()
    size = w * h * 4; d = data[0]
    if bad or len(d) != n * size: sys.exit(f"descartado: otra ventana ha pisado la escena {bad} veces, {len(d) // size} de {n} fotogramas")
    ims = [Image.frombuffer("RGB", (w, h), d[i:i + size], "raw", "BGRX", 0, 1) for i in range(0, len(d), size)]; save("overlay", ims, [1000 // FPS] * len(ims), 62)


# --- La ventana -------------------------------------------------------------------------------------------------------
frames, cursor, on, done = [], [900.0, 420.0, 0.0], False, False
def record():
    while not done:
        t = time.time()
        if on: w, h, b = A.pixels(A.app()); frames.append((t, w, h, b, tuple(cursor)))
        time.sleep(max(0, 1 / FPS - (time.time() - t)))

def go(x, y, s=.55, held=0):
    x0, y0 = cursor[:2]; n = int(s * 60)
    for i in range(1, n + 1):
        e = i / n; e = e * e * (3 - 2 * e); cursor[:2] = x0 + (x - x0) * e, y0 + (y - y0) * e; U.PostMessageW(A.app(), 0x200, held, A.xy(*cursor[:2])); time.sleep(1 / 60)
def press(x, y, wait): go(x, y); cursor[2] = 1; U.PostMessageW(A.app(), 0x201, 1, A.xy(x, y)); time.sleep(.12); U.PostMessageW(A.app(), 0x202, 0, A.xy(x, y)); cursor[2] = 0; time.sleep(wait)
def drag(a, b, s, hold=.15): go(*a); cursor[2] = 1; U.PostMessageW(A.app(), 0x201, 1, A.xy(*a)); time.sleep(.12); go(*b, s, 1); time.sleep(hold); U.PostMessageW(A.app(), 0x202, 0, A.xy(*b)); cursor[2] = 0

ARROW = [(0, 0), (0, 17), (4, 13.4), (7, 20), (10, 18.8), (7.2, 12.4), (12.4, 12.2)]
def draw(f):
    _, w, h, b, (x, y, down) = f; im = Image.frombuffer("RGB", (w, h), b, "raw", "BGRX", 0, 1).copy(); s = 1.5 if not down else 1.32
    big = Image.new("L", (160, 160)); ImageDraw.Draw(big).polygon([(16 + px * s * 4, 16 + py * s * 4) for px, py in ARROW], fill=255); mask = big.resize((40, 40), Image.LANCZOS)
    at = (int(x) - 4, int(y) - 4); im.paste((8, 9, 11), at, mask.filter(ImageFilter.MaxFilter(3))); im.paste((246, 247, 249), at, mask); return im

def clip(name, act, quality=78):
    global on
    frames.clear(); on = True; act(); on = False; time.sleep(.2); fs = list(frames)
    return lambda: save(name, [draw(f) for f in fs], [round((b[0] - a[0]) * 1000) for a, b in zip(fs, fs[1:])] + [900], quality)

def editor():
    time.sleep(.7); drag((150, 267), (520, 268), 1.0, .25); time.sleep(.8)                     # una gráfica nueva, al panel
    press(1012, 412, .7); press(1048, 688, .9)                                                  # línea, y de color azul
    drag((534, 505), (690, 640), 1.0); time.sleep(.7); press(673, 700, 1.3); go(900, 560, .5); time.sleep(.6)

def home():
    time.sleep(1.4); go(980, 340, .6); go(420, 330, 2.6); time.sleep(1.0); go(760, 340, 1.4); time.sleep(.5); go(700, 640, .6); time.sleep(1.2)

def window():
    global done
    A.EXTRA = [*SCENE, "1950", "-330", "260", "180"]; C.WinDLL("kernel32").SetThreadExecutionState(0x80000003)  # sin salvapantallas mientras graba
    with A.Run() as r:
        h7.in_view(U.FindWindowW("framelay-pantalla", None), (1950, -330, 260, 180)); start = time.time(); time.sleep(5)
        U.SetWindowPos(A.app(), None, 360, -1040, 1160 + 16, 760 + 39, 0x14); U.PostMessageW(A.app(), 6, 1, 0); time.sleep(.6)
        A.click(38, 102); time.sleep(.8); A.click(150, 96); time.sleep(1); t = threading.Thread(target=record); t.start(); a = clip("editor", editor)
        A.click(38, 46); cursor[:2] = 900, 560; time.sleep(max(1, 64 - (time.time() - start))); b = clip("inicio", home); done = True; t.join()
    a(); b()


if __name__ == "__main__": overlay() if "overlay" in sys.argv else window()
