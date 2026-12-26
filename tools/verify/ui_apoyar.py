"""El botón de apoyar, en el tamaño normal y en el mínimo: capturas quieto y abierto, y que quieto no se redibuja (~45 s).
Uso: python -I ui_apoyar.py <carpeta con los .exe> [abrir]. Con «abrir» solo lo pulsa dos veces seguidas: abre el navegador de verdad.
En el segundo monitor y sin quitar el foco. Capturas en target/out/ui/app-apoyar-*.png."""
import ctypes as C, os, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7, ui_app as A
from ui_app import U, app, click, move, shot, size, ok
A.GAME = False


def cycles(pid, s):
    """Millones de ciclos por segundo de la ventana."""
    h = h7.K.OpenProcess(0x1000, False, pid); v = C.c_uint64(); q = lambda: (h7.K.QueryProcessCycleTime(C.c_void_p(h), C.byref(v)), v.value / 1e6)[1]
    a, t = q(), time.time(); time.sleep(s); r = (q() - a) / (time.time() - t); h7.K.CloseHandle(C.c_void_p(h)); return r


def free():
    """El ratón de quien usa el equipo también mueve esta ventana: espera a que no esté encima."""
    p, q = A.W.POINT(), A.W.RECT(); U.GetWindowRect(app(), C.byref(q)); inside = lambda: (U.GetCursorPos(C.byref(p)), q.left <= p.x < q.right and q.top <= p.y < q.bottom)[1]
    if not h7.until(lambda: not inside(), 15): sys.exit("el ratón de verdad está sobre la ventana de prueba: apártalo y repite")


def cup(name):
    free()
    w, t = size(app()); x, y = 38, t - 46
    move(w - 300, 300); time.sleep(.4); a = shot(f"apoyar-{name}")[2]
    move(x, y); time.sleep(.12); shot(f"apoyar-{name}-medio"); time.sleep(.8); b = shot(f"apoyar-{name}-abierto")[2]
    ok(f"{name}: se abre al pasar el ratón", a != b)
    move(150, y); time.sleep(.4); c = shot(f"apoyar-{name}-texto")[2]; at = (y * w + 90) * 4; ok(f"{name}: sigue abierto sobre su texto", c[at:at + 4] == b[at:at + 4] != a[at:at + 4])
    move(w - 300, 300); time.sleep(.6); d = shot(f"apoyar-{name}-cerrado")[2]; ok(f"{name}: se cierra al salir", d[at:at + 4] == a[at:at + 4]); return x, y


if "abrir" in sys.argv:
    with A.Run() as r:
        time.sleep(2); free(); x, y = 38, size(app())[1] - 46; click(x, y); click(x, y); time.sleep(1.5); ok("sigue abierta", r.app.poll() is None); shot("apoyar-pulsado")
    sys.exit(h7.bad)

with A.Run() as r:
    time.sleep(2.5); print("tamaño", size(app())); cup("inicio")
    # En Ajustes nada se mueve solo: ahí se nota si el botón pide redibujados.
    click(38, 214); time.sleep(1.2); move(700, 500); time.sleep(1); quiet = cycles(r.app.pid, 4)
    x, y = cup("ajustes"); time.sleep(1); after = cycles(r.app.pid, 4); move(x, y); time.sleep(1); opened = cycles(r.app.pid, 4)
    print(f"    millones de ciclos/s: antes {quiet:.1f}, después {after:.1f}, abierto y quieto {opened:.1f}"); ok("quieto no gasta", max(after, opened) < quiet * 1.5 + 5)
    click(38, 46); rc = A.W.RECT(); U.GetWindowRect(app(), C.byref(rc)); U.SetWindowPos(app(), None, rc.left, rc.top, 600, 400, 0x14); time.sleep(.7); print("mínimo", size(app())); x, y = cup("minimo")
    click(38, 102); time.sleep(1); cup("minimo-overlay"); click(38, 46); time.sleep(.5); free(); w, t = size(app()); at = ((t - 46) * w + 90) * 4; off = A.pixels(app())[2][at:at + 4]; n = 0
    while n < 20 and A.pixels(app())[2][at:at + 4] == off: A.key(9); time.sleep(.3); n += 1
    ok("se llega con Tab", n < 20, n); shot("apoyar-teclado")
print("fallos:", h7.bad)
