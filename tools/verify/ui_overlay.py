"""Capturas de los diseños del overlay sobre una ventana de prueba, en el segundo monitor (~25 s).
Uso: python -I ui_overlay.py <framelay-cli.exe>. No cambia la ventana activa. Las deja en target/out/ui."""
import os, re, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
motor = os.path.abspath(sys.argv[1]); d = os.path.dirname(motor); h7.EX = d + "/examples"
base = open("crates/config/default.toml", encoding="utf8").read()
def write(name, extra=lambda t: t): open(h7.CFG, "w", encoding="utf8").write(extra(base.replace('page = "Completo"', f'page = "{name}"')))
def plain(style): return lambda t: re.sub(r'design = "complete", ', "", t) + f'[global.style]\ndesign = "{style}"\n'
write("Completo")
g = sp.Popen([h7.EX + "/pantalla.exe", "d3d11", "ventana", "60", "2"], stdout=sp.PIPE, creationflags=h7.NW); pid = g.stdout.readline().strip().decode()
p = sp.Popen([motor, "run", "--quiet", "--overlay", "--config", h7.CFG, "--no-logs", "--pid", pid], creationflags=h7.NW)
try:
    h7.ok("aparece", h7.until(h7.visible, 10)); time.sleep(6)
    for name, page, extra in (("compacto", "Compacto", str), ("completo", "Completo", str), ("tira", "Tira", str), ("fps", "Solo FPS", str), ("claro", "Completo", lambda t: t.replace("opacity = 0.85", "opacity = 0.2")), ("sin-diseno", "Completo", plain("panel")), ("sin-diseno-tira", "Completo", plain("line"))):
        write(page, extra); time.sleep(2.2)
        x, y, r, b = h7.rect(); w, h = r - x, b - y; out = sp.run([h7.EX + "/captura.exe", str(x), str(y), str(w), str(h)], capture_output=True, creationflags=h7.NW)
        h7.ok(name, len(out.stdout) == w * h * 4 and h7.visible(), f"{w}x{h} {out.stderr.decode(errors='replace')[:200]}")
        if out.stdout: h7.png(f"target/out/ui/overlay-{name}.png", w, h, out.stdout)
finally:
    p.kill(); g.kill()
