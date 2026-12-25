"""Pulsa los controles de la ventana y comprueba en el motor lo que ha quedado guardado (~35 s).
Uso: python -I ui_manejo.py <carpeta con los .exe>. Solo mensajes a la propia ventana: no mueve el ratón."""
import os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7, ui_app as A
from ui_app import click, drag, key, move, wheel, shot, app, U, NW, ok
A.GAME = False

with A.Run() as r:
    api = h7.Api(); time.sleep(1.2)
    def opt(k, p="Global"): return next(x for x in api.ask("config")["profiles"] if x["name"] == p)["options"].get(k, {}).get("value")
    def names(): return [p["name"] for p in api.ask("config")["profiles"]]
    def is_(name, f, want):
        got = f(); e = time.time() + 2
        while got != want and time.time() < e: time.sleep(.05); got = f()
        ok(name, got == want, "" if got == want else f"es {got!r}, se esperaba {want!r}")
    click(1198, 43); is_("ocultar el overlay", lambda: api.ask("state")["visible"], False); click(1198, 43); is_("volver a mostrarlo", lambda: api.ask("state")["visible"], True)
    click(38, 102); time.sleep(1)
    click(1198, 185); is_("quitar el ritmo de fotogramas", lambda: opt("graphs.enabled"), False); click(1198, 185); is_("ponerlo", lambda: opt("graphs.enabled"), True)
    click(1171, 359); is_("posición con el botón", lambda: opt("overlay.position"), "bottom-right")
    drag((800, 700), (300, 200)); is_("posición arrastrando", lambda: opt("overlay.position"), "top-left"); shot("overlay-arrastrado")
    drag((993, 444), (1100, 444)); v = opt("overlay.scale"); ok("tamaño con la barra", 1.5 < v < 1.9, v); shot("overlay-grande")
    drag((1160, 518), (1000, 518)); v = opt("overlay.opacity"); ok("fondo con la barra", .2 < v < .5, v)
    n = len(opt("pages")[0]["metrics"]); click(949, 735); is_("quitar los FPS", lambda: (len(opt("pages")[0]["metrics"]), "Performance.FPS" in opt("pages")[0]["metrics"]), (n - 1, False))
    click(949, 735); is_("ponerlos en su sitio", lambda: opt("pages")[0]["metrics"][0], "Performance.FPS")
    click(1127, 600); is_("añadir una página", lambda: len(opt("pages")), 3); shot("overlay-pagina")
    click(1023, 130); is_("diseño en línea", lambda: opt("style.design"), "line"); shot("overlay-linea"); click(1110, 130); is_("solo FPS", lambda: opt("style.design"), "fps"); shot("overlay-fps")
    api.ask("edit", edits=[{"op": "add", "profile": "Mi juego", "exe": "mijuego.exe"}, {"op": "add", "profile": "Un juego con un nombre larguísimo que no cabe de ninguna manera en su sitio", "exe": "otro.exe"}])
    click(38, 158); time.sleep(.6); shot("juegos-lista"); click(858, 182); is_("ocultarlo en un juego", lambda: opt("visible", "Mi juego"), False)
    click(758, 182); ok("quitar pide confirmación", "Mi juego" in names()); shot("juegos-seguro"); click(740, 182); is_("quitar un perfil", lambda: "Mi juego" in names(), False)
    click(38, 214); time.sleep(.6); click(816, 167); shot("ajustes-tecla"); key(0x76); is_("cambiar una tecla", lambda: opt("hotkeys.toggle_overlay"), "F7")
    click(845, 167); key(0x2E); is_("quitarla", lambda: opt("hotkeys.toggle_overlay") or "", "")
    click(816, 213); key(0x1B); is_("Esc no cambia nada", lambda: opt("hotkeys.next_page"), "Ctrl+Shift+F10")
    click(816, 213); key(0x51); time.sleep(.4); shot("ajustes-error"); is_("una letra sola no vale", lambda: opt("hotkeys.next_page"), "Ctrl+Shift+F10")
    click(416, 619); is_("frecuencia", lambda: opt("refresh_ms"), 500); click(176, 619); is_("frecuencia automática", lambda: opt("refresh_ms"), None)
    click(858, 754); is_("apagar una fuente", lambda: opt("disabled_sources"), ["windows-cpu"]); click(858, 754); is_("encenderla", lambda: opt("disabled_sources"), [])
    for _ in range(9): key(9)
    shot("teclado")
    tray = lambda: U.FindWindowW("hw-overlay-bandeja", None)
    U.PostMessageW(app(), 0x10, 0, 0); ok("al cerrar queda el icono", h7.until(tray, 4) and h7.until(lambda: not app(), 3)); ok("y el motor sigue", api.ask("state")["visible"] is not None)
    h = tray(); import ctypes as C; pid = h7.owner(h); K = h7.K; import ui_uso as Uso; m = Uso.Mem(cb=C.sizeof(Uso.Mem)); hp = K.OpenProcess(0x1000, False, pid); K.K32GetProcessMemoryInfo(hp, C.byref(m), m.cb); print(f"    bandeja: {m.private / 2**20:.1f} MB privados, {m.ws / 2**20:.1f} MB en uso")
    U.PostMessageW(h, 0x111, 2, 0); is_("ocultar desde el icono", lambda: api.ask("state")["visible"], False)
    r.p.append(sp.Popen([A.D + "/hwo-app.exe", "--test", "2"], creationflags=NW)); ok("al abrir la ventana se va el icono", h7.until(app, 5) and h7.until(lambda: not tray(), 4))
    U.PostMessageW(app(), 0x10, 0, 0); ok("vuelve al cerrarla", h7.until(tray, 5)); U.PostMessageW(tray(), 0x111, 3, 0)
    ok("«Cerrar todo» lo cierra todo", h7.until(lambda: not tray() and r.p[-3].poll() is not None, 6)); f = U.GetForegroundWindow(); print("    delante:", h7.owner(f), "antes:", h7.owner(r.front)); ok("no quita el foco", h7.owner(f) not in [p.pid for p in r.p])
print("fallos:", h7.bad)
