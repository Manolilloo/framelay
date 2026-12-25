"""Overlay real sobre un juego abierto (~60 s). Nunca cambia la ventana activa.
Uso: python -I h7.py <framelay-cli.exe> <PresentMon.exe> <pid del juego> [gpu|layered]
Deja capturas del trozo de pantalla del overlay en target/out/h7."""
import csv, ctypes as C, io, json, os, struct, subprocess as sp, sys, threading, time, zlib
from ctypes import wintypes as W

NW = 0x08000000; PIPE = r"\\.\pipe\framelay-api"
U = C.WinDLL("user32", use_last_error=True); K = C.WinDLL("kernel32")
U.SetProcessDpiAwarenessContext(C.c_void_p(-4)); U.WindowFromPoint.argtypes = [W.POINT]; U.WindowFromPoint.restype = W.HWND
U.GetForegroundWindow.restype = U.GetAncestor.restype = W.HWND; U.GetAncestor.argtypes = [W.HWND, W.UINT]
U.GetWindowThreadProcessId.argtypes = [W.HWND, C.c_void_p]; U.IsWindowVisible.argtypes = [W.HWND]; U.GetWindowRect.argtypes = [W.HWND, C.c_void_p]
U.GetWindowLongW.argtypes = [W.HWND, C.c_int]
OUT = os.path.abspath("target/out/h7"); os.makedirs(OUT, exist_ok=True); CFG = OUT + "/config.toml"; bad = 0


def ok(name, c, extra=""):
    global bad; bad += not c; print("OK " if c else "MAL", name, extra, flush=True)


def owner(w):
    p = W.DWORD(); U.GetWindowThreadProcessId(w, C.byref(p)); return p.value


def config(position="top-left", metrics=None, **over):
    m = metrics or ["Performance.FPS", "Performance.Frametime", "GPU.Usage.Total", "GPU.Temperature.Core", "GPU.Power", "GPU.Memory.Used", "CPU.Usage.Total", "Memory.Used"]
    o = "".join(f"{k} = {v}\n" for k, v in over.items())
    t = f'version = 1\n[global]\nvisible = true\npages = [{{ name = "A", metrics = {json.dumps(m)} }}]\n[global.hotkeys]\ntoggle_overlay = "F13"\nrestart_presentation = "F18"\n[global.overlay]\nposition = "{position}"\n{o}'
    open(CFG, "w", encoding="utf8").write(t)


class Api:
    def __init__(s):
        for _ in range(300):
            try: s.f = open(PIPE, "r+b", buffering=0); break
            except OSError: time.sleep(.02)
        s.b = b""; s.line()
    def line(s):
        while b"\n" not in s.b:
            if not (d := s.f.read(65536)): raise EOFError("el motor se ha cerrado")
            s.b += d
        l, s.b = s.b.split(b"\n", 1); return json.loads(l)
    def ask(s, cmd, **a):
        s.f.write(json.dumps({"id": 1, "cmd": cmd, "args": a}).encode() + b"\n")
        while (r := s.line()).get("id") != 1: pass
        return r["result"]
    def overlay(s): return s.ask("report")["overlay"]


def in_view(w, box=(1300, -650, 900, 600)):
    """Mantiene a la vista la ventana de prueba, con el overlay por encima y sin activar nada. Si otra la tapa entera,
    Windows no la muestra y no hay FPS que medir. Se para al cerrarse la ventana."""
    put = C.WINFUNCTYPE(W.BOOL, W.HWND, W.HWND, C.c_int, C.c_int, C.c_int, C.c_int, W.UINT)(("SetWindowPos", U))
    at = C.WINFUNCTYPE(W.HWND, W.POINT)(("WindowFromPoint", U)); top = W.HWND(-1); x, y, cx, cy = box
    def go():
        while U.IsWindow(W.HWND(w)):
            if any(at(W.POINT(a, b)) != w for a, b in ((x + cx // 2, y + cy // 2), (x + 60, y + cy - 60), (x + cx - 60, y + cy - 60))):
                put(w, top, 0, 0, 0, 0, 0x13); o = window(); o and put(o, top, 0, 0, 0, 0, 0x13)
            time.sleep(.2)
    put(w, top, *box, 0x10); threading.Thread(target=go, daemon=True).start()


def window():
    """La ventana del overlay, por su clase."""
    U.FindWindowW.restype = W.HWND; return U.FindWindowW("framelay", None)


def visible():
    w = window(); return bool(w and U.IsWindowVisible(w))


def until(f, t=5):
    e = time.perf_counter() + t
    while time.perf_counter() < e:
        if (r := f()): return r
        time.sleep(.001)


def rect():
    r = W.RECT(); U.GetWindowRect(window(), C.byref(r)); return r.left, r.top, r.right, r.bottom


def png(path, w, h, bgra):
    rows = b"".join(b"\0" + bytes(x for i in range(w) for x in (bgra[(y * w + i) * 4 + 2], bgra[(y * w + i) * 4 + 1], bgra[(y * w + i) * 4])) for y in range(h))
    c = lambda t, d: struct.pack(">I", len(d)) + t + d + struct.pack(">I", zlib.crc32(t + d))
    open(path, "wb").write(b"\x89PNG\r\n\x1a\n" + c(b"IHDR", struct.pack(">IIBBBBB", w, h, 8, 2, 0, 0, 0)) + c(b"IDAT", zlib.compress(rows)) + c(b"IEND", b""))


def shot(name, r=None, margin=12):
    """Copia lo que sale por el monitor alrededor del overlay. Devuelve la proporción de píxeles casi blancos (texto)."""
    l, t, rr, b = r or rect(); m = 0 if r else margin; w, h = rr - l + m, b - t + m
    d = sp.run([EX + "/captura.exe", str(l), str(t), str(w), str(h)], capture_output=True, creationflags=NW)
    if len(d.stdout) != w * h * 4: print("   sin captura:", d.stderr.decode(errors="replace").strip()[-150:]); return None
    if name: png(f"{OUT}/{name}.png", w, h, d.stdout)
    return sum(1 for i in range(0, len(d.stdout), 4) if min(d.stdout[i:i + 3]) > 235) / (w * h)


def press(n):
    # Con Mayús, Ctrl, Alt o Win pulsadas por quien usa el equipo, Windows ve otra combinación
    until(lambda: not any(U.GetAsyncKeyState(k) & 0x8000 for k in (16, 17, 18, 91, 92)), 10); U.keybd_event(0x6F + n, 0, 0, 0); U.keybd_event(0x6F + n, 0, 2, 0)


def cost(pid, sec):
    h = K.OpenProcess(0x1000, 0, pid); v = C.c_uint64(); q = lambda: (K.QueryProcessCycleTime(h, C.byref(v)), v.value / 1e6)[1]
    m = (C.c_size_t * 10)(); a, t = q(), time.time(); time.sleep(sec); r = (q() - a) / (time.time() - t); K.K32GetProcessMemoryInfo(h, m, 80); K.CloseHandle(h)
    return r, m[9] / 1048576


def start(motor, *a):
    return sp.Popen([motor, "run", "--json", "--overlay", "--config", CFG, "--logs", OUT + "/logs", *a], stdout=sp.DEVNULL, creationflags=NW)


def frames(path):
    b = open(path, "rb").read()
    return [r for r in csv.DictReader(io.StringIO(b.decode("utf-16" if b[:2] == b"\xff\xfe" else "utf-8-sig"))) if r["MsBetweenPresents"] not in ("NA", "", None) and r["TimeInMs"]]  # la última línea puede llegar cortada


def modes(rows, a, b):
    n = {}
    for r in rows:
        if a <= float(r["TimeInMs"]) / 1000 < b: n[r["PresentMode"]] = n.get(r["PresentMode"], 0) + 1
    return n


if __name__ == "__main__":
    motor, pm, pid = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), int(sys.argv[3]); kind = sys.argv[4] if len(sys.argv) > 4 else None
    EX = os.path.dirname(motor) + "/examples"; extra = ["--renderer", kind] if kind else []; tag = kind or "auto"
    fronts, stop = set(), False
    def watch():
        while not stop: fronts.add(owner(U.GetForegroundWindow())); time.sleep(.004)
    threading.Thread(target=watch, daemon=True).start(); config(); csvp = f"{OUT}/frames-{tag}.csv"
    cap = sp.Popen([pm, "--output_file", csvp, "--no_console_stats", "--session_name", "framelay-verify", "--process_id", str(pid), "--no_track_gpu"], stdout=sp.DEVNULL, stderr=sp.DEVNULL, creationflags=NW)
    c0 = time.time(); at = lambda: time.time() - c0; ev = []; time.sleep(6); t0 = time.time(); ev.append(("arranque", at())); p = start(motor, "--pid", str(pid), *extra)
    try:
        ok("aparece el overlay", until(visible, 8), f"a los {time.time() - t0:.1f} s de abrir el motor"); api = Api(); o = owner(window()); time.sleep(4); ev.append(("visible", at()))
        s = api.overlay(); print("   estado:", s); ok("el motor sabe que se ve", s and s["shown"] and not s["error"]); white = shot(f"juego-{tag}"); ok("el texto sale por el monitor", white and white > .005, f"{(white or 0) * 100:.1f} % de píxeles de texto")
        l, t, r, b = rect(); x = U.GetAncestor(U.WindowFromPoint(W.POINT((l + r) // 2, (t + b) // 2)), 2); ok("el ratón lo atraviesa", owner(x) != o, f"debajo está el proceso {owner(x)}")
        ex = U.GetWindowLongW(window(), -20) & 0xFFFFFFFF; ok("estilos: encima, sin foco, transparente al ratón", all(ex & f for f in (0x8, 0x08000000, 0x20, 0x80)), hex(ex))
        c, m = cost(o, 8); c2, _ = cost(p.pid, 4); print(f"   overlay: {c:.1f} millones de ciclos/s, {m:.1f} MiB privados | motor: {c2:.1f}"); ev.append(("quieto", at()))
        lat = []
        for i in range(10):
            want = i % 2 == 1; a = time.perf_counter(); press(13); f = until(lambda: visible() == want, 2); lat.append((time.perf_counter() - a) * 1000 if f else 9999); time.sleep(.25)
        ok("tecla mostrar y ocultar, 10 veces", max(lat) < 200, f"de {min(lat):.0f} a {max(lat):.0f} ms"); ev.append(("teclas", at()))
        seen = {}; G = None
        for a in ("top-left", "top", "top-right", "left", "right", "bottom-left", "bottom", "bottom-right"):
            old = rect(); config(a); until(lambda: rect() != old, 3); time.sleep(.15); seen[a] = rect()
        ok("las 8 posiciones, al guardar el archivo", len(set(seen.values())) == 8, {k: v[:2] for k, v in seen.items()}); ev.append(("posiciones", at()))
        a = rect(); config("bottom-right", scale=2.0, opacity=0.4); until(lambda: rect() != a, 3); b = rect(); ok("escala 2", 1.8 < (b[2] - b[0]) / (a[2] - a[0]) < 2.2, f"{a[2] - a[0]} a {b[2] - b[0]} px"); config(); time.sleep(1.5)
        gone = 0; e = time.time() + 5
        while time.time() < e: gone += not visible(); time.sleep(.002)
        ok("no parpadea en 5 s de lecturas nuevas", gone == 0, gone); ev.append(("parpadeo", at()))
        press(18); time.sleep(1.5); ok("se rehace con la tecla de reinicio", until(visible, 3)); w0 = owner(window()); sp.run(["taskkill", "/F", "/PID", str(w0)], capture_output=True, creationflags=NW); a = time.time()
        ok("si muere, el motor lo reabre", until(lambda: visible() and owner(window()) != w0, 10), f"en {time.time() - a:.1f} s"); ev.append(("reapertura", at())); time.sleep(1)
        x = sp.run([os.path.dirname(motor) + "/framelay-overlay.exe"], creationflags=NW, timeout=5).returncode; ok("un segundo overlay se niega a abrir", x == 3, x); w1 = owner(window()); p.kill(); a = time.time(); ok("si muere el motor, desaparece", until(lambda: not window(), 5), f"en {time.time() - a:.1f} s"); ok("no queda ningún proceso", until(lambda: str(w1) not in sp.run(["tasklist", "/FI", f"PID eq {w1}", "/NH"], capture_output=True, creationflags=NW, text=True, errors="replace").stdout, 5)); ev.append(("cierre", at())); time.sleep(4)
    finally:
        if p.poll() is None: p.kill()
        stop = True; cap.kill(); cap.wait(); sp.run(["logman", "stop", "framelay-verify", "-ets"], capture_output=True, creationflags=NW)
    ok("nunca toma el foco", o not in fronts, f"procesos activos: {fronts}"); R = frames(csvp); prev = 0
    for n, t in [*ev, ("después", 1e9)]:
        x = sorted(float(r["MsBetweenPresents"]) for r in R if prev <= float(r["TimeInMs"]) / 1000 < t)
        if x: print(f"   hasta {n:<11} {1000 * len(x) / sum(x):5.0f} FPS  P99 {x[int(len(x) * .99)]:5.1f}  máx {x[-1]:5.1f} ms ", modes(R, prev, t))
        prev = t
    print("TODO BIEN" if not bad else f"{bad} FALLOS"); sys.exit(bad)
