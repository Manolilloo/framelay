"""Situaciones de ventana y fallos de dibujo, con una ventana de prueba en el segundo monitor (~40 s).
Uso: python -I h7_window.py <framelay-cli.exe>. No cambia la ventana activa ni la configuración de Windows."""
import ctypes as C, os, subprocess as sp, sys, threading, time
from ctypes import wintypes as W
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import U, ok, rect, until, visible, window

motor = os.path.abspath(sys.argv[1]); d = os.path.dirname(motor); h7.EX = d + "/examples"; h7.config("bottom-right")
U.SetWindowPos.argtypes = [W.HWND, W.HWND] + [C.c_int] * 4 + [W.UINT]; U.ShowWindow.argtypes = [W.HWND, C.c_int]; U.SendMessageW.argtypes = [W.HWND, W.UINT, C.c_size_t, C.c_ssize_t]
front = h7.owner(U.GetForegroundWindow())
# Quien usa el PC puede cambiar de ventana durante la prueba: se vigila si alguna de las mías ha estado activa
K = C.WinDLL("kernel32"); K.OpenProcess.restype = W.HANDLE; seen = set()
def watch():
    while True:
        h = W.HANDLE(K.OpenProcess(0x1000, 0, h7.owner(U.GetForegroundWindow()) or 0)); b = C.create_unicode_buffer(600); n = W.DWORD(600)
        if h.value and K.QueryFullProcessImageNameW(h, 0, b, C.byref(n)): seen.add(os.path.basename(b.value).lower())
        h.value and K.CloseHandle(h); time.sleep(.05)
threading.Thread(target=watch, daemon=True).start()
def game():
    p = sp.Popen([h7.EX + "/pantalla.exe", "d3d11", "ventana", "60", "2"], stdout=sp.PIPE, creationflags=h7.NW); pid = p.stdout.readline().strip().decode(); U.FindWindowW.restype = W.HWND
    return p, pid, U.FindWindowW("framelay-pantalla", None)
def inside(w):
    a, b = W.RECT(), W.POINT(); U.GetClientRect.argtypes = [W.HWND, C.c_void_p]; U.ClientToScreen.argtypes = [W.HWND, C.c_void_p]; U.GetClientRect(w, C.byref(a)); U.ClientToScreen(w, C.byref(b)); r = rect()
    return (b.x + a.right - r[2], b.y + a.bottom - r[3]) == (16, 16)
U.WindowFromPoint.argtypes = [W.POINT]; U.WindowFromPoint.restype = U.GetAncestor.restype = W.HWND; U.GetAncestor.argtypes = [W.HWND, W.UINT]; U.GetWindowLongW.argtypes = [W.HWND, C.c_int]
def floating(px, py): q = U.GetAncestor(U.WindowFromPoint(W.POINT(px, py)), 2); return bool(q and U.GetWindowLongW(q, -20) & 8)
def reason(): return (api.overlay() or {}).get("reason")
# Sin activarla, la deja delante de las demás ventanas normales de ese monitor
top = lambda w: [U.SetWindowPos(w, C.c_void_p(z), 0, 0, 0, 0, 0x13) for z in (-1, -2)]
move = lambda w, x, y, cx=1000, cy=600: U.SetWindowPos(w, None, x, y, cx, cy, 0x14)
g, pid, w = game(); p = h7.start(motor, "--pid", pid); extra = None
try:
    ok("aparece", until(visible, 8)); api = h7.Api(); time.sleep(1.5); ok("dentro de la ventana, abajo a la derecha", inside(w), rect()); r = W.RECT(); U.GetWindowRect(w, C.byref(r)); x, y = r.left, r.top
    v = []
    for i in range(6):
        time.sleep(.37); move(w, x + 150 - 50 * i, y + 40 + 10 * i, 1000 + 40 * i, 600); t = time.time(); v.append((inside(w), until(lambda: inside(w), 3) and round(time.time() - t, 2)))
    ok("sigue a la ventana al moverla y cambiar su tamaño", all(b is not None for _, b in v), v)
    U.ShowWindow(w, 7); ok("se oculta si se minimiza", until(lambda: not visible(), 3)); time.sleep(.3); print("   motivo:", reason()); U.ShowWindow(w, 4); top(w); ok("vuelve al restaurarla", until(visible, 3), "" if visible() else reason())
    # Una ventana «siempre visible» de quien usa el PC (un vídeo flotante, por ejemplo) no cuenta como tapar: se busca un hueco sin ella
    clear = False
    for px, py in ((x, y), (340, -1050), (1200, -1050), (340, -650), (1200, -650)):
        move(w, px, py); until(lambda: visible() and inside(w), 3); o = rect()
        if o and not floating((o[0] + o[2]) // 2, (o[1] + o[3]) // 2): clear = True; break
    extra = game()[0]; ws = []; CB = C.WINFUNCTYPE(C.c_int, W.HWND, C.c_ssize_t); U.EnumWindows(CB(lambda h, _: ws.append(h) or 1), 0); e = next(h for h in ws if h7.owner(h) == extra.pid and U.IsWindowVisible(h)); b = W.RECT(); U.GetWindowRect(w, C.byref(b)); o = rect(); print(f'   centro del overlay: x={(o[0] + o[2]) // 2}; una ventana de 1060 px llegaría a x={b.left - 20 + 1060}'); U.SetWindowPos(e, 0, b.left - 20, b.top - 20, b.right - b.left + 40, b.bottom - b.top + 40, 0x10); top(e)
    if clear: ok("se oculta si otra ventana lo tapa", until(lambda: not visible(), 3)); time.sleep(.3); print("   motivo:", reason())
    else: print("SIN COMPROBAR si se oculta al taparlo: una ventana siempre visible ocupa todo ese monitor")
    extra.kill(); extra.wait(); ok("vuelve al destaparlo", until(visible, 3))
    if front != int(pid): U.SetWindowPos(w, C.c_void_p(1), 300, 300, 1000, 600, 0x10); ok("en el otro monitor, detrás de la aplicación activa, no la tapa", until(lambda: not visible(), 3)); move(w, x, y); top(w); ok("vuelve a su monitor", until(lambda: visible() and inside(w), 3))
    a = window(); U.SendMessageW(a, 0x7E, 32, 0); U.SendMessageW(a, 0x10, 0, 0); time.sleep(.6); ok("aguanta los avisos de cambio de pantalla y de cierre", window() == a and visible() and inside(w))
    g.kill(); g.wait(); time.sleep(1.5); print("   al cerrar el juego:", visible(), api.overlay())
finally:
    p.kill(); g.kill(); extra and extra.kill()
time.sleep(1); g, pid, w = game(); top(w); p = sp.Popen([motor, "run", "--json", "--config", h7.CFG, "--no-logs", "--pid", pid], stdout=sp.DEVNULL, creationflags=h7.NW)
try:
    api = h7.Api()
    for n, kind in ((1, "layered"), (3, "gpu")):
        t = time.time(); o = sp.Popen([d + "/framelay-overlay.exe", "--parent", str(p.pid), "--follow", pid, "--fail", str(n)]); s = until(visible, 8); time.sleep(.5); s = api.overlay(); ok(f"tras {n} fallos de dibujo seguidos", s and s["shown"] and s["renderer"] == kind and not s["error"], f"{s}"); o.kill(); o.wait(); time.sleep(.3)
finally:
    p.kill(); g.kill()
ok("mis ventanas no han tomado el foco", seen and not seen & {"pantalla.exe", "framelay-overlay.exe", "framelay-cli.exe"}, f"{len(seen)} programas activos durante la prueba"); print("TODO BIEN" if not h7.bad else f"{h7.bad} FALLOS")
