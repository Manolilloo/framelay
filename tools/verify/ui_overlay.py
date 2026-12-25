"""Capturas de los diseños del overlay sobre una ventana de prueba, en el segundo monitor (~25 s).
Uso: python -I ui_overlay.py <framelay-cli.exe>. No cambia la ventana activa. Las deja en target/out/ui."""
import os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
motor = os.path.abspath(sys.argv[1]); d = os.path.dirname(motor); h7.EX = d + "/examples"
M = ["Performance.FPS", "Performance.FPS.Low1", "GPU.Usage.Total", "GPU.Temperature.Core", "CPU.Usage.Total", "CPU.Temperature.Package", "Memory.Used", "Memory.Usage"]
h7.config("top-left", M); base = open(h7.CFG, encoding="utf8").read().replace("[global.hotkeys]", "[global.graphs]\nenabled = true\nmetrics = [\"Performance.Frametime\"]\n[global.style]\ndesign = \"panel\"\n[global.hotkeys]")
open(h7.CFG, "w", encoding="utf8").write(base)
g = sp.Popen([h7.EX + "/pantalla.exe", "d3d11", "ventana", "60", "2"], stdout=sp.PIPE, creationflags=h7.NW); pid = g.stdout.readline().strip().decode()
p = sp.Popen([motor, "run", "--quiet", "--overlay", "--config", h7.CFG, "--no-logs", "--pid", pid], creationflags=h7.NW)
try:
    h7.ok("aparece", h7.until(h7.visible, 10)); time.sleep(6)
    for name, extra in (("panel", ""), ("line", ""), ("fps", ""), ("claro", "opacity = 0.2\n")):
        t = base.replace('design = "panel"', f'design = "{name if name != "claro" else "panel"}"'); open(h7.CFG, "w", encoding="utf8").write(t + extra); time.sleep(2.2)
        x, y, r, b = h7.rect(); w, h = r - x, b - y; out = sp.run([h7.EX + "/captura.exe", str(x), str(y), str(w), str(h)], capture_output=True, creationflags=h7.NW)
        h7.ok(name, len(out.stdout) == w * h * 4 and h7.visible(), f"{w}x{h} {out.stderr.decode(errors='replace')[:200]}")
        if out.stdout: h7.png(f"target/out/ui/overlay-{name}.png", w, h, out.stdout)
finally:
    p.kill(); g.kill()
