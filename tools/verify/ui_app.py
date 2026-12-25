"""Maneja la ventana de verdad en el segundo monitor y guarda capturas (~40 s). Nunca cambia la ventana activa.
Uso: python -I ui_app.py <carpeta con los .exe> [sin-juego]. Capturas en target/out/ui/app-*.png."""
import ctypes as C, os, subprocess as sp, sys, time
from ctypes import wintypes as W
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import U, NW, ok
D = os.path.abspath(sys.argv[1]); GAME = "sin-juego" not in sys.argv; EXTRA = []; OUT = "target/out/ui"; os.makedirs(OUT, exist_ok=True)
G = C.WinDLL("gdi32"); G.CreateCompatibleDC.restype = G.CreateCompatibleBitmap.restype = C.c_void_p
for f, a in ((G.CreateCompatibleDC, [C.c_void_p]), (G.CreateCompatibleBitmap, [C.c_void_p, C.c_int, C.c_int]), (G.SelectObject, [C.c_void_p, C.c_void_p]), (G.DeleteObject, [C.c_void_p]), (G.DeleteDC, [C.c_void_p]), (G.GetDIBits, [C.c_void_p, C.c_void_p, C.c_uint, C.c_uint, C.c_void_p, C.c_void_p, C.c_uint]), (U.PrintWindow, [C.c_void_p, C.c_void_p, C.c_uint]), (U.PostMessageW, [C.c_void_p, C.c_uint, C.c_size_t, C.c_ssize_t]), (U.GetClientRect, [C.c_void_p, C.c_void_p])): f.argtypes = a
U.GetDC.restype = C.c_void_p; U.GetDC.argtypes = [C.c_void_p]; U.ReleaseDC.argtypes = [C.c_void_p, C.c_void_p]; U.FindWindowW.restype = W.HWND


def own(w):
    """Solo ventanas de los programas que se prueban: nunca las del Framelay de quien usa el equipo."""
    if not w: return None
    h = h7.K.OpenProcess(0x1000, False, h7.owner(w)); b = C.create_unicode_buffer(1024); n = W.DWORD(1024); h7.K.QueryFullProcessImageNameW(C.c_void_p(h), 0, b, C.byref(n)); h7.K.CloseHandle(C.c_void_p(h))
    return w if os.path.normcase(b.value).startswith(os.path.normcase(D) + os.sep) else None
def app(): return own(U.FindWindowW("framelay-ventana", None))
def tray(): return own(U.FindWindowW("framelay-bandeja", None))
def size(h): r = W.RECT(); U.GetClientRect(h, C.byref(r)); return r.right, r.bottom


def pixels(h):
    w, t = size(h); dc = U.GetDC(None); m = G.CreateCompatibleDC(dc); b = G.CreateCompatibleBitmap(dc, w, t); G.SelectObject(m, b); U.PrintWindow(h, m, 3)
    head = (C.c_uint32 * 10)(40, w, (-t) & 0xffffffff, 1 | 32 << 16); buf = C.create_string_buffer(w * t * 4); G.GetDIBits(m, b, 0, t, buf, head, 0)
    G.DeleteDC(m); G.DeleteObject(b); U.ReleaseDC(None, dc); return w, t, buf.raw


def shot(name):
    w, t, b = pixels(app()); h7.png(f"{OUT}/app-{name}.png", w, t, b); return w, t, b


def xy(x, y): return int(y) << 16 | int(x) & 0xffff
def move(x, y): U.PostMessageW(app(), 0x200, 0, xy(x, y)); time.sleep(.12)
def click(x, y): move(x, y); U.PostMessageW(app(), 0x201, 1, xy(x, y)); time.sleep(.1); U.PostMessageW(app(), 0x202, 0, xy(x, y)); time.sleep(.35)
def drag(a, b):
    move(*a); U.PostMessageW(app(), 0x201, 1, xy(*a)); time.sleep(.06)
    for i in range(1, 9): move(a[0] + (b[0] - a[0]) * i / 8, a[1] + (b[1] - a[1]) * i / 8)
    U.PostMessageW(app(), 0x202, 0, xy(*b)); time.sleep(.4)
def key(k): U.PostMessageW(app(), 0x100, k, 0); time.sleep(.15)
def wheel(d): U.PostMessageW(app(), 0x20A, (d * 120 & 0xffff) << 16, 0); time.sleep(.15)


class Run:
    def __enter__(s):
        if "framelay-api" in os.listdir(r"\\.\pipe\\") or any(U.FindWindowW(c, None) for c in ("framelay-ventana", "framelay-bandeja")): sys.exit("Ya hay un Framelay abierto con estos nombres: ciérralo tú o prueba una copia con otros.")
        s.p = []; s.front = U.GetForegroundWindow(); h7.CFG = os.path.abspath(OUT + "/ui.toml")
        default = open("crates/config/default.toml", encoding="utf8").read()
        open(h7.CFG, "w", encoding="utf8").write(default)
        a = [D + "/framelay-cli.exe", "run", "--quiet", "--no-logs", "--config", h7.CFG]
        if GAME:
            g = sp.Popen([D + "/examples/pantalla.exe", "d3d11", "ventana", "90", "2"] + EXTRA, stdout=sp.PIPE, creationflags=NW); s.p.append(g); a += ["--pid", g.stdout.readline().strip().decode()]
        s.p.append(sp.Popen(a, creationflags=NW)); s.p.append(sp.Popen([D + "/Framelay.exe", "--test", "2"] + [x for x in sys.argv if x == "--software"])); s.app = s.p[-1]
        ok("se abre", h7.until(app, 8))
        # Detrás de lo que haya en ese monitor: las capturas salen igual y no molesta.
        C.WINFUNCTYPE(W.BOOL, W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT)(("SetWindowPos", U))(app(), W.HWND(1), 0, 0, 0, 0, 0x13); return s
    def __exit__(s, *_):
        for p in reversed(s.p): p.kill()
        for p in s.p: p.wait()


if __name__ == "__main__":
    with Run() as r:
        time.sleep(3 if not GAME else 9); w, t, _ = shot("inicio"); print("tamaño", w, t)
        move(w * .6, t * .4); shot("inicio-atras"); click(w * .45, t - 100); shot("inicio-cpu"); click(w * .45, t - 100)
        click(38, 102); time.sleep(1.6); shot("overlay"); click(38, 158); time.sleep(.5); shot("juegos"); click(38, 214); time.sleep(1); shot("ajustes"); wheel(-20); shot("ajustes-2")
        ok("sigue abierta", r.app.poll() is None); ok("no quita el foco", U.GetForegroundWindow() == r.front)
