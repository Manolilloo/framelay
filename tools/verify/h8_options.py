"""Cada opción de un perfil con el overlay real, sin tocar el foco (~20 s).
Uso: python -I -X utf8 h8_options.py <framelay-cli.exe> [monitor]
El overlay sigue a una ventana de prueba de ese monitor (2 por defecto) y los perfiles se cambian con la API.
El cambio automático entre dos juegos lo comprueba h8.py, que sí necesita el foco."""
import ctypes as C, os, subprocess as sp, sys, time
from ctypes import wintypes as W
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import U, NW, ok, until, visible, rect, press

motor = os.path.abspath(sys.argv[1]); monitor = sys.argv[2] if len(sys.argv) > 2 else "2"
D = os.path.abspath("target/out/h8"); os.makedirs(D, exist_ok=True); CFG = D + "/opciones.toml"; h7.EX = os.path.dirname(motor) + "/examples"; h7.OUT = D
U.GetClientRect.argtypes = U.ClientToScreen.argtypes = [W.HWND, C.c_void_p]; T = "GPU.Temperature.Core"


def exe_in_use():
    t = sp.run([motor, "app"], capture_output=True, encoding="utf8", creationflags=NW).stdout
    return t.splitlines()[0].split(": ", 1)[1].split("  (")[0]


def cli(*a):
    r = sp.run([motor, "profiles", "--config", CFG, *a], capture_output=True, encoding="utf8", creationflags=NW); return r.returncode, (r.stdout + r.stderr).strip()


def client(pid):
    found = []
    @C.WINFUNCTYPE(W.BOOL, W.HWND, W.LPARAM)
    def f(w, _):
        if h7.owner(w) == pid and U.IsWindowVisible(w): found.append(w)
        return True
    U.EnumWindows(f, 0); r, p = W.RECT(), W.POINT(); U.GetClientRect(found[0], C.byref(r)); U.ClientToScreen(found[0], C.byref(p)); return p.x, p.y, p.x + r.right, p.y + r.bottom


def free(n):
    r = U.RegisterHotKey(None, 1, 0x4000, 0x6F + n); r and U.UnregisterHotKey(None, 1); return bool(r)


open(CFG, "w", encoding="utf8").write('''version = 1
# comentario propio
[global]
pages = [{ name = "Global", metrics = ["GPU.Temperature.Core", "CPU.Usage.Total", "Memory.Used"] }]
overlay = { position = "top-left" }
hotkeys = { toggle_overlay = "F13" }
[[profiles]]
name = "Uno"
pages = [{ name = "Orden", metrics = ["Memory.Used", "GPU.Temperature.Core"] }]
refresh = { gpu = 250 }
overlay = { position = "bottom-right", scale = 2.0, opacity = 0.5, font_size = 20.0, offset = [40, 30] }
sources = { "GPU.Temperature.Core" = "windows-d3dkmt" }
hotkeys = { toggle_overlay = "F14" }
[[profiles]]
name = "Dos"
visible = false
graphs = { enabled = true, metrics = ["CPU.Clock.Active"] }
''')
front = U.GetForegroundWindow(); p = None; g = sp.Popen([h7.EX + "/pantalla.exe", "d3d11", "ventana", "70", monitor], stdout=sp.PIPE, creationflags=NW)
try:
    g.stdout.readline()
    # Delante de las demás ventanas normales de ese monitor, sin activarla: si otra la tapa, el overlay se oculta
    U.FindWindowW.restype = C.c_void_p; w = U.FindWindowW("framelay-pantalla", None)
    for z in (-1, -2): U.SetWindowPos(C.c_void_p(w), C.c_void_p(z), 0, 0, 0, 0, 0x13)
    c = client(g.pid); p = sp.Popen([motor, "run", "--json", "--overlay", "--no-logs", "--pid", str(g.pid), "--config", CFG], stdout=sp.DEVNULL, creationflags=NW)
    api = h7.Api(); state = lambda: api.ask("state"); size = lambda q: (q[2] - q[0], q[3] - q[1])
    def go(n):
        while state()["profile"] != n: api.ask("action", action="next_profile"); time.sleep(.15)
        time.sleep(.6); return state(), api.ask("data")
    def temp():
        for r in api.ask("data")["rows"]:
            if r["request"] == T and r["sensor"] and r["sensor"]["status"] == "valid": return r["sensor"]
    s, _ = go("Global"); ok("perfil global: se ve", until(visible, 8)); x = until(temp, 5); auto = x and x["provider"]; time.sleep(.5); a = rect()
    ok("arriba a la izquierda, margen 16", (a[0] - c[0], a[1] - c[1]) == (16, 16), (a, c)); ok("su tecla", not free(13) and free(14)); h7.shot("global")

    s, d = go("Uno"); b = rect(); ok("métricas en su orden", [r["request"] for r in d["rows"]] == ["Memory.Used", T]); ok("abajo a la derecha, margen 40 y 30, que no crece con el tamaño", (c[2] - b[2], c[3] - b[3]) == (40, 30), (b, c))
    h = (size(b)[1] / 2) / (size(a)[1] / 3); ok("escala 2 y letra de 20", 2.1 < h < 2.9, f"una línea mide {h:.2f} veces la global (esperado 2.5)"); x = until(temp, 4)
    ok("fuente preferida", x and x["provider"] == "windows-d3dkmt" != auto, f"{auto} → {x and x['provider']}"); ok("frecuencia 250 ms", x and x["period_ms"] == 250); ok("tecla propia en lugar de la global", free(13) and not free(14)); time.sleep(.4); h7.shot("uno")

    s, d = go("Dos"); ok("empieza oculto", not visible() and not s["visible"]); press(13); ok("se muestra con la tecla heredada", until(visible, 2)); time.sleep(.6); d = api.ask("data"); a2 = rect()
    ok("posición y tamaño heredados", a2[:2] == a[:2]); ok("gráficas solo aquí", [r["request"] for r in d["graphs"]] == ["CPU.Clock.Active"]); x = until(temp, 4); ok("vuelve la fuente automática", x and x["provider"] == auto); h7.shot("dos")

    go("Uno"); press(14); ok("su tecla oculta", until(lambda: not visible(), 2)); press(14); ok("y muestra", until(visible, 2)); old = rect(); r = cli("set", "uno", "overlay.position", "top"); ok("«set» se aplica en marcha", r[0] == 0 and until(lambda: rect() != old, 3))
    r = cli("set", "Uno", "overlay.opacity", "9"); ok("un valor imposible se rechaza", r[0] == 1 and "opacity" in r[1]); r = cli("unset", "Uno", "overlay.scale"); ok("«unset» hereda la escala", r[0] == 0 and until(lambda: state()["overlay"]["scale"] == 1, 3))
    cli("set", "Uno", f"sources.{T}", "windows-cpu"); ok("avisa de una fuente que no sirve", until(lambda: any(f"no da {T}" in w for w in state()["warnings"]), 3), state()["warnings"])
    # La aplicación en uso, sea cual sea: se le asigna un perfil que la trata como juego y luego se borra.
    chosen = state()["profile"]; exe = exe_in_use(); cli("add", "Activa", exe); cli("set", "Activa", "game", "true"); ok("cambio automático por ejecutable", until(lambda: state()["profile"] == "Activa" or None, 3)); until(lambda: s if (s := state())["app"] and s["app"]["game"] else None, 3)
    r = cli("add", "Nuevo"); ok("«add» sin ejecutable toma el juego abierto, y no lo repite en dos perfiles", r[0] == 1 and exe.lower() in r[1].lower() and "Activa" in r[1], r[1]); cli("remove", "Activa")
    ok("sin perfil propio, el elegido antes, y ya no es un juego", until(lambda: (s := state())["profile"] == chosen and not (s["app"] or {}).get("game"), 3), state()["app"]); ok("el archivo conserva los comentarios", "# comentario propio" in open(CFG, encoding="utf8").read())
finally:
    if p: p.kill()
    g.kill(); g.wait(); ok("no queda ningún overlay", until(lambda: not h7.window(), 5)); ok("mis ventanas no han tomado el foco", h7.owner(U.GetForegroundWindow()) != g.pid)
print("TODO BIEN" if not h7.bad else f"{h7.bad} FALLOS"); sys.exit(h7.bad)
