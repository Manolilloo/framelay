"""Lo que gasta el overlay con un juego de prueba delante (~30 s). Uso: python -I ui_overlay_uso.py <framelay-cli.exe>"""
import os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7, ui_uso as Uso
motor = os.path.abspath(sys.argv[1]); d = os.path.dirname(motor); Uso.HZ = Uso.hertz()
default = open("crates/config/default.toml", encoding="utf8").read()
g = sp.Popen([d + "/examples/pantalla.exe", "d3d11", "ventana", "60", "2"], stdout=sp.PIPE, creationflags=h7.NW); pid = g.stdout.readline().strip().decode()
open(h7.CFG, "w", encoding="utf8").write(default); p = sp.Popen([motor, "run", "--quiet", "--overlay", "--config", h7.CFG, "--no-logs", "--pid", pid], creationflags=h7.NW)
try:
    h7.until(h7.visible, 10); time.sleep(4); o = h7.owner(h7.window()); api = h7.Api()
    for design, graph in (("panel", True), ("panel", False), ("line", True), ("fps", True)):
        api.ask("edit", edits=[{"op": "set", "profile": "Global", "key": "style.design", "value": design}, {"op": "set", "profile": "Global", "key": "graphs.enabled", "value": graph}]); time.sleep(1); Uso.use(f"{design}{' con fotogramas' if graph else ''}", o, 4)
    Uso.use("motor", p.pid, 4); print(api.ask("report")["overlay"])
finally: p.kill(); g.kill()
