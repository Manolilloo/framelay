"""Perfiles por ejecutable con el overlay real (~40 s): cada uno con su posición, fuente, teclas y visibilidad.
Uso: python -I -X utf8 h8.py <framelay-cli.exe> [monitor] [segundos de espera]
Abre dos ventanas de prueba en ese monitor (2 por defecto) y les da el foco, porque el perfil sigue a la ventana
en uso. Espera a que nadie use el equipo ni haya nada a pantalla completa; si se mueve el ratón, se cancela y
devuelve el foco. Salida 3: no se ha podido hacer."""
import _thread, threading, ctypes as C, json, os, shutil, subprocess as sp, sys, time
from ctypes import wintypes as W
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import U, NW, ok, until, visible, rect, press

motor = os.path.abspath(sys.argv[1]); monitor = sys.argv[2] if len(sys.argv) > 2 else "2"; patience = int(sys.argv[3]) if len(sys.argv) > 3 else 60
D = os.path.abspath("target/out/h8"); os.makedirs(D, exist_ok=True); CFG = D + "/config.toml"; h7.EX = os.path.dirname(motor) + "/examples"; h7.OUT = D
U.SetForegroundWindow.argtypes = [W.HWND]; U.GetClientRect.argtypes = [W.HWND, C.c_void_p]; U.ClientToScreen.argtypes = [W.HWND, C.c_void_p]
TEXT = '''version = 1
# comentario propio
[global]
pages = [{ name = "Global", metrics = ["GPU.Temperature.Core", "CPU.Usage.Total", "Memory.Used"] }]
[global.overlay]
position = "top-left"
[global.hotkeys]
toggle_overlay = "F13"
[[profiles]]
name = "Uno"
match = ["demo-uno.exe"]
game = true
pages = [{ name = "Orden", metrics = ["Memory.Used", "GPU.Temperature.Core"] }]
refresh = { gpu = 250 }
overlay = { position = "bottom-right", scale = 2.0, opacity = 0.5 }
sources = { "GPU.Temperature.Core" = "windows-d3dkmt" }
hotkeys = { toggle_overlay = "F14" }
[[profiles]]
name = "Dos"
match = ["demo-dos.exe"]
game = true
visible = false
graphs = { enabled = true, metrics = ["CPU.Clock.Active"] }
'''


class Last(C.Structure): _fields_ = [("size", W.UINT), ("time", W.DWORD)]


def idle():
    i = Last(8, 0); U.GetLastInputInfo(C.byref(i)); return ((h7.K.GetTickCount() - i.time) & 0xFFFFFFFF) / 1000


def busy():
    q = C.c_int(); C.WinDLL("shell32").SHQueryUserNotificationState(C.byref(q)); return idle() < 4 or q.value in (2, 3, 4)


def cursor():
    p = W.POINT(); U.GetCursorPos(C.byref(p)); return p.x, p.y


def guard():
    """Si alguien mueve el ratón, se deja libre el equipo."""
    at = cursor()
    while cursor() == at: time.sleep(.05)
    if not done: _thread.interrupt_main()


def cli(*a):
    r = sp.run([motor, "profiles", "--config", CFG, *a], capture_output=True, encoding="utf8", creationflags=NW); return r.returncode, (r.stdout + r.stderr).strip()


def window(pid):
    found = []
    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def f(w, _):
        if h7.owner(w) == pid and U.IsWindowVisible(w): found.append(w)
        return True
    U.EnumWindows(f, 0); return found[0] if found else None


def focus(w):
    for key in (0x87, 0x12):  # Windows solo deja cambiar de ventana a quien acaba de recibir una tecla: F24 y, si no basta, Alt
        U.keybd_event(key, 0, 0, 0); U.keybd_event(key, 0, 2, 0); U.SetForegroundWindow(w)
        if until(lambda: U.GetForegroundWindow() == w, .4): return True
    return False


def client(w):
    r, p = W.RECT(), W.POINT(); U.GetClientRect(w, C.byref(r)); U.ClientToScreen(w, C.byref(p)); return p.x, p.y, p.x + r.right, p.y + r.bottom


end = time.time() + patience
while busy():
    if time.time() > end: print("Se está usando el equipo: no se hace la prueba."); sys.exit(3)
    time.sleep(1)
done = False; threading.Thread(target=guard, daemon=True).start()
open(CFG, "w", encoding="utf8").write(TEXT); before = U.GetForegroundWindow(); games = {}; p = None
try:
    for n in ("uno", "dos"):
        shutil.copy2(h7.EX + "/pantalla.exe", f"{D}/demo-{n}.exe")
        g = sp.Popen([f"{D}/demo-{n}.exe", "d3d11", "ventana", "75", monitor], stdout=sp.PIPE, creationflags=NW); g.stdout.readline(); games[n] = (g, window(g.pid))
    p = sp.Popen([motor, "run", "--json", "--overlay", "--no-logs", "--config", CFG], stdout=sp.DEVNULL, creationflags=NW)
    api = h7.Api(); state = lambda: api.ask("state"); is_on = lambda n: lambda: (s := state())["profile"] == n and s
    def go(n):
        if not focus(games[n][1]): sys.exit("Windows no ha dejado cambiar de ventana: prueba no válida.")
        t = time.perf_counter(); s = until(is_on(n.capitalize()), 3); return s, time.perf_counter() - t
    def temp():
        for r in api.ask("data")["rows"] + api.ask("data")["graphs"]:
            if r["request"] == "GPU.Temperature.Core" and r["sensor"] and r["sensor"]["status"] == "valid": return r["sensor"]
    ok("sin perfil propio, el global", state()["profile"] == "Global" and until(visible, 8)); time.sleep(1.5); g0 = rect(); x = until(temp, 3); auto = x and x["provider"]; print("   fuente automática:", auto)

    s, t = go("uno"); ok("al usar «uno» se aplica su perfil", bool(s), f"en {t:.2f} s")
    c = client(games["uno"][1]); near = lambda: abs(rect()[2] - c[2]) < 60 and abs(rect()[3] - c[3]) < 60
    ok("posición: abajo a la derecha de su ventana", until(near, 3), (rect(), c))
    d = api.ask("data")["rows"]; ok("sus métricas, en su orden", [r["request"] for r in d] == ["Memory.Used", "GPU.Temperature.Core"]); r = rect(); per = lambda q: (q[3] - q[1])
    ok("escala 2", per(r) > per(g0), f"2 líneas a escala 2: {per(r)} px; 3 líneas a escala 1: {per(g0)} px"); ok("opacidad 0.5", s["overlay"]["opacity"] == 0.5)
    x = until(temp, 3); ok("su fuente preferida", x and x["provider"] == "windows-d3dkmt" != auto, x and (x["provider"], x["value"])); ok("su frecuencia", x and x["period_ms"] == 250, x and x["period_ms"]); time.sleep(.4); h7.shot("uno")
    press(13); time.sleep(.4); ok("la tecla del global ya no actúa", visible()); press(14); ok("su propia tecla lo oculta", until(lambda: not visible(), 2))

    s, t = go("dos"); ok("al usar «dos» se aplica el suyo", bool(s), f"en {t:.2f} s"); time.sleep(.3); ok("visibilidad: empieza oculto", not visible() and not s["visible"])
    press(13); ok("hereda la tecla del global", until(visible, 2)); time.sleep(.6); c = client(games["dos"][1]); ok("hereda la posición del global", abs(rect()[0] - c[0]) < 60 and abs(rect()[1] - c[1]) < 60)
    q = api.ask("data"); ok("gráficas activadas solo aquí", [g["request"] for g in q["graphs"]] == ["CPU.Clock.Active"]); x = until(temp, 3); ok("vuelve la fuente automática", x and x["provider"] == auto, x and x["provider"]); h7.shot("dos")

    go("uno"); time.sleep(.5); ok("«uno» sigue oculto, como se dejó", not visible()); press(14); ok("y se muestra con su tecla", until(visible, 2))
    old = rect(); r = cli("set", "uno", "overlay.position", "top"); ok("cambiar una opción desde la consola, en marcha", r[0] == 0 and until(lambda: rect() != old, 3), r[1])
    r = cli("set", "Uno", "overlay.opacity", "9"); ok("un valor imposible se rechaza", r[0] == 1 and "opacity" in r[1], r[1]); r = cli("unset", "Uno", "overlay.scale"); ok("quitar la escala: hereda la global", r[0] == 0 and until(lambda: state()["overlay"]["scale"] == 1, 3))
    print(cli("show", "Uno")[1]); r = cli("set", "Uno", "sources.GPU.Temperature.Core", "windows-cpu"); ok("avisa de una fuente que no sirve", until(lambda: any("no da GPU.Temperature.Core" in w for w in state()["warnings"]), 3), state()["warnings"])
    go("dos"); ok("«dos» sigue visible, como se dejó", until(visible, 1)); cli("remove", "Dos"); ok("juego sin perfil: usa el global", until(lambda: (s := state())["profile"] == "Global" and s["app"] and s["app"]["exe"] == "demo-dos.exe", 3))
    r = cli("add", "Nuevo"); ok("crear un perfil para el juego abierto, sin escribir el ejecutable", r[0] == 0 and until(is_on("Nuevo"), 3), r[1]); ok("los comentarios del archivo siguen", "# comentario propio" in open(CFG, encoding="utf8").read())
    for n in games: games[n][0].kill()
    ok("al cerrar los juegos vuelve el global", until(lambda: (s := state())["profile"] == "Global" and not s["app"], 3) and until(visible, 2))
except KeyboardInterrupt: print("Se ha movido el ratón: prueba cancelada."); h7.bad = 3
finally:
    done = True
    if p: p.kill()
    for g, _ in games.values(): g.kill(); g.wait()
    focus(before); ok("no queda ningún overlay", until(lambda: not h7.window(), 5))
print("TODO BIEN" if not h7.bad else f"{h7.bad} FALLOS"); sys.exit(h7.bad)
