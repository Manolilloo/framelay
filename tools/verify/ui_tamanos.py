"""Capturas en ventana pequeña y a pantalla completa, y arranque del motor desde la ventana (~25 s).
Uso: python -I ui_tamanos.py <carpeta con los .exe>. En el segundo monitor y sin quitar el foco."""
import os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7, ui_app as A
from ui_app import U, app, click, shot, ok
with A.Run() as r:
    time.sleep(7); x, y, *_ = [0] * 2; rc = A.W.RECT(); U.GetWindowRect(app(), A.C.byref(rc))
    for name, w, h in (("chica", 600, 400), ("grande", 1920, 1040)):
        U.SetWindowPos(app(), None, 313 if name == "grande" else rc.left, -1080 if name == "grande" else rc.top, w, h, 0x14); time.sleep(.6); print(name, A.size(app()))
        click(38, 46); time.sleep(.7); shot(name + "-inicio"); click(38, 102); time.sleep(.9); shot(name + "-overlay"); click(38, 214); time.sleep(.6); shot(name + "-ajustes")
h7.until(lambda: not app(), 3)
p = sp.Popen([A.D + "/Framelay.exe", "--test", "2", "--launch"], creationflags=A.NW)
api = h7.Api(); ok("la ventana abre el motor", api.ask("state")["visible"] is not None); ok("y el overlay", h7.until(lambda: api.overlay() is not None, 6)); time.sleep(3.5); shot("sin-juego")
U.PostMessageW(app(), 0x10, 0, 0); h7.until(lambda: U.FindWindowW("framelay-bandeja", None), 4); api.ask("quit"); time.sleep(1.5)
U.PostMessageW(U.FindWindowW("framelay-bandeja", None), 0x10, 0, 0); time.sleep(.7)
left = sp.run(["tasklist"], capture_output=True, text=True, errors="replace").stdout; ok("no queda nada abierto", "framelay" not in left.lower())
