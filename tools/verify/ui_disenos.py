"""Los doce diseños en el overlay de verdad, sobre una ventana de prueba del segundo monitor, y la Isla abriéndose y
cerrándose al cargar un núcleo (~65 s). Uso: python -I ui_disenos.py <framelay-cli.exe>. No cambia la ventana activa.
Capturas en target/out/ui/diseno-*.png."""
import ctypes as C_, json, os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import ok, U
motor = os.path.abspath(sys.argv[1]); h7.EX = os.path.dirname(motor) + "/examples"; OUT = os.path.abspath("target/out/ui"); os.makedirs(OUT, exist_ok=True)
P, G, C = "Performance.", "GPU.", "CPU."; M = [P + "FPS", P + "FPS.Low1", P + "FPS.Low01", P + "FPS.Average", P + "Frametime", P + "Frametime.Max", G + "Usage.Total", G + "Temperature.Core", G + "Power", G + "Memory.Used", G + "Memory.Total", G + "Clock.Core", G + "Fan.0.Speed", C + "Usage.Total", C + "Usage.Busiest", C + "Temperature.Package", C + "Power.Package", "Memory.Usage", "Memory.Used", "Storage.Read", "Network.Download"]
IDS = ["compact", "complete", "strip", "fps", "pulse", "island", "rings", "banner", "tiles", "gauge", "levels", "classic"]
def write(page):
    pages = ",\n".join(f'{{ name = "{i}", design = "{i}", metrics = {json.dumps(M)} }}' for i in IDS)
    open(h7.CFG, "w", encoding="utf8").write(f'version = 1\n[global]\nvisible = true\npage = "{page}"\npages = [{pages}]\n[global.overlay]\noffset = [16, 16]\n[global.graphs]\nenabled = true\nmetrics = ["Performance.Frametime"]\n')
def heights(sec):
    seen, start = [], time.perf_counter()
    while time.perf_counter() - start < sec:
        r = h7.rect(); h = r[3] - r[1]
        if not seen or seen[-1][1] != h: seen.append((time.perf_counter(), h))
        time.sleep(.003)
    return seen
write("compact"); front = U.GetForegroundWindow()
g = sp.Popen([h7.EX + "/pantalla.exe", "d3d11", "ventana", "90", "2"], stdout=sp.PIPE, creationflags=h7.NW); pid = g.stdout.readline().strip().decode()
seen = []; find = C_.WINFUNCTYPE(C_.c_bool, C_.c_void_p, C_.c_ssize_t)(lambda w, _: seen.append(w) or True if h7.owner(w) == int(pid) and U.IsWindowVisible(C_.c_void_p(w)) else True)
U.EnumWindows(find, 0); h7.in_view(seen[0], (540, -885, 1280, 800))
p = sp.Popen([motor, "run", "--quiet", "--overlay", "--config", h7.CFG, "--no-logs", "--pid", pid], creationflags=h7.NW); burn = None
try:
    ok("aparece", h7.until(h7.visible, 10)); time.sleep(4); l, t, _, _ = h7.rect(); W, H = 900, 560; area = (540, -885); api = h7.Api()
    for n in IDS:
        write(n); time.sleep(1); c, mb = h7.cost(h7.owner(h7.window()), 2.2); r = h7.rect(); ok(n, h7.visible(), f"{r[2] - r[0]}x{r[3] - r[1]}  {c:.0f} Mciclos/s  {mb:.0f} MB" if h7.visible() else (api.overlay(), g.poll()))
        out = sp.run([h7.EX + "/captura.exe", str(area[0]), str(area[1]), "1280", "800"], capture_output=True, creationflags=h7.NW)
        if len(out.stdout) == 1280 * 800 * 4: h7.png(f"{OUT}/diseno-{n}.png", 1280, 800, out.stdout)
        else: print("   sin captura", out.stderr.decode(errors="replace")[-120:])
    write("island"); time.sleep(2); low = h7.rect(); low = low[3] - low[1]
    burn = sp.Popen([sys.executable, "-I", "-c", "import ctypes as C\nk=C.windll.kernel32;k.GetCurrentProcess.restype=C.c_void_p;k.SetProcessAffinityMask.argtypes=[C.c_void_p,C.c_size_t];k.SetProcessAffinityMask(k.GetCurrentProcess(),1<<5)\nwhile 1:pass"], creationflags=h7.NW | 0x4000)
    up = heights(7); burn.kill(); burn.wait(); burn = None; down = heights(7)
    for name, s, end in (("se abre", up, max), ("se cierra", down, min)):
        hs = [h for _, h in s]; far = end(hs); i = hs.index(far); j = i
        while j and (hs[j - 1] < hs[j] if end is max else hs[j - 1] > hs[j]): j -= 1
        took = (s[i][0] - s[min(j + 1, i)][0]) * 1000; ok(f"la Isla {name}", far != hs[j] and i - j >= 4 and took < 400, f"{hs[j]} a {far} en {i - j} pasos y {took:.0f} ms")
    ok("vuelve a su alto", h7.rect()[3] - h7.rect()[1] == low); f = h7.owner(U.GetForegroundWindow()); ok("no quita el foco", f not in (p.pid, g.pid))
finally:
    if burn: burn.kill()
    p.kill(); g.kill()
