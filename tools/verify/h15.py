"""Prueba de aceptación: los criterios de la fase 15, uno a uno, con el programa real (~75 s).
Uso: python -I -X utf8 h15.py <framelay-cli.exe> <PresentMon.exe> [monitor]. No toma el foco ni es administrador. La ventana de prueba va a ese monitor (2 por defecto).
Las pruebas automáticas (criterio 15) van aparte: tools/cargo.ps1 test --workspace. El inventario y las lecturas se contrastan además en h14.py."""
import ctypes as C, getpass, glob, math, os, re, shutil, socket, statistics as st, subprocess as sp, sys, threading, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import K, NW, U, W, json, ok, rect, until, visible, window

motor, pm = map(os.path.abspath, sys.argv[1:3]); monitor = sys.argv[3] if len(sys.argv) > 3 else "2"; EX = h7.EX = os.path.dirname(motor) + "/examples"
D = h7.OUT = os.path.abspath("target/out/h15"); LOGS = D + "/logs"; shutil.rmtree(LOGS, ignore_errors=True); os.makedirs(D, exist_ok=True); CFG = D + "/c.toml"
BASE = 'version = 1\n[global]\npages = [{ name = "A", metrics = ["GPU.Temperature.Core", "GPU.Memory.Used", "CPU.Usage.Total", "Memory.Used", "Performance.FPS", "Performance.FPS.Low1", "Performance.Frametime"] }, { name = "B", metrics = ["GPU.*@*", "CPU.*", "Memory.*", "Storage.*@*", "Network.*"] }]\n[global.hotkeys]\ntoggle_overlay = "F13"\nnext_page = "F14"\n'
open(CFG, "w", encoding="utf8").write(BASE)


class Ui(h7.Api):
    error = None
    def ask(s, cmd, **a):
        s.f.write(json.dumps({"id": 1, "cmd": cmd, "args": a}).encode() + b"\n")
        while (r := s.line()).get("id") != 1: pass
        s.error = r.get("error"); return r.get("result")


put = lambda key, value, profile="Global": {"op": "set", "profile": profile, "key": key, "value": value}
def ps(c): return json.loads(sp.run(["powershell", "-NoProfile", "-Command", f"[Console]::OutputEncoding=[Text.Encoding]::UTF8; ConvertTo-Json @({c})"], capture_output=True, encoding="utf8", creationflags=NW).stdout or "[]")
def name(pid):
    h = W.HANDLE(K.OpenProcess(0x1000, 0, pid)); b = C.create_unicode_buffer(600); n = W.DWORD(600); r = K.QueryFullProcessImageNameW(h, 0, b, C.byref(n)); h.value and K.CloseHandle(h); return os.path.basename(b.value).lower() if r else ""
K.OpenProcess.restype = W.HANDLE
def children(pid): return [x for x in ps(f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}' | Select-Object ProcessId,Name")]
active, stop, order = set(), False, []
def watch():
    while not stop:
        x = name(h7.owner(U.GetForegroundWindow()) or 0); active.add(x)
        if not order or order[-1] != x: order.append(x)
        time.sleep(.02)
threading.Thread(target=watch, daemon=True).start()
def key_free(n):
    r = U.RegisterHotKey(None, 1, 0x4000, 0x6F + n); r and U.UnregisterHotKey(None, 1); return bool(r)

# --- Primera sesión: la aplicación que haya en primer plano, sea cual sea (10 y 11)
p = sp.Popen([motor, "run", "--quiet", "--no-logs", "--config", CFG], creationflags=NW); a = Ui()
try:
    front = lambda: name(h7.owner(U.GetForegroundWindow()) or 0); time.sleep(1.5)
    for _ in range(8):  # quien usa el equipo puede cambiar de ventana a mitad
        exe = front(); time.sleep(.7)
        if front() != exe or exe in ("", "applicationframehost.exe"): continue  # la Tienda usa una ventana de otro proceso
        quiet = a.ask("state")["app"]
        a.ask("edit", edits=[{"op": "add", "profile": "Prueba", "exe": exe}, put("overlay.position", "bottom", "Prueba")]); t = time.time()
        now = until(lambda: (s := a.ask("state"))["profile"] == "Prueba" and s, 3); took = time.time() - t
        a.ask("edit", edits=[put("game", True, "Prueba")]); g = until(lambda: (s := a.ask("state"))["app"] and s["app"]["game"], 3)
        a.ask("edit", edits=[{"op": "remove", "profile": "Prueba"}]); back = until(lambda: (s := a.ask("state"))["profile"] == "Global" and not s["app"], 4)
        if front() == exe or now and g: break
        print(f"    se cambió de ventana a mitad ({exe} → {front()}); se repite", flush=True)
    ok("10. no revela la aplicación en uso si no es un juego ni tiene perfil", quiet is None or quiet["game"])
    ok("11. asocia un perfil a la aplicación en uso y lo aplica solo", now and now["app"]["exe"].lower() == exe, f"{took:.2f} s")
    ok("10. se puede marcar a mano como juego", g, g); ok("11. al borrar el perfil vuelve al Global", back)
finally: p.kill(); p.wait()
print("--  10. la detección automática necesita un juego abierto: se probó con uno real en h4.py", flush=True)

# --- Segunda sesión: motor, overlay y una ventana de prueba
open(CFG, "w", encoding="utf8").write(BASE); csvp = D + "/frames.csv"
g = sp.Popen([EX + "/pantalla.exe", "d3d11", "ventana", "90", monitor], stdout=sp.PIPE, creationflags=NW); g.stdout.readline(); w = U.FindWindowW("framelay-pantalla", None); U.SetWindowPos.argtypes = [W.HWND, W.HWND] + [C.c_int] * 4 + [W.UINT]
h7.in_view(w)
cap = sp.Popen([pm, "--output_file", csvp, "--no_console_stats", "--session_name", "framelay-verify", "--process_id", str(g.pid), "--no_track_gpu"], stdout=sp.DEVNULL, stderr=sp.DEVNULL, creationflags=NW); c0 = time.time(); time.sleep(5)
p = sp.Popen([motor, "run", "--quiet", "--overlay", "--config", CFG, "--logs", LOGS, "--pid", str(g.pid)], creationflags=NW); a, b = Ui(), Ui()
state = lambda i: next(x for x in a.ask("providers") if x["id"] == i)["state"]
try:
    shown = until(visible, 10); time.sleep(4); t_on = time.time()
    # Overlay: los datos que se ven son los reales
    smi = sp.run(["nvidia-smi", "--query-gpu=temperature.gpu,memory.used", "--format=csv,noheader,nounits"], capture_output=True, text=True, creationflags=NW).stdout.split(","); r = {x["request"]: x["sensor"] for x in a.ask("data")["rows"]}
    ok("O1. el overlay aparece", shown); white = h7.shot("overlay"); ok("O1. el texto sale por el monitor", white and white > .005, f"{(white or 0) * 100:.1f} % de píxeles de texto; captura en target/out/h15/overlay.png")
    print("    filas:", {k: round(v["value"], 1) if v and v.get("value") is not None else v and v["status"] for k, v in r.items()}, flush=True)
    if len(smi) == 2: ok("O1. sus datos coinciden con nvidia-smi", abs(r["GPU.Temperature.Core"]["value"] - float(smi[0])) <= 2 and abs(r["GPU.Memory.Used"]["value"] / 2**20 / float(smi[1]) - 1) < .1, smi)
    # 1. Hardware
    dev = a.ask("devices"); kinds = {}
    for d in dev: kinds.setdefault(d["category"], []).append(d["name"])
    gpus = ps("Get-CimInstance Win32_VideoController | Where-Object PNPDeviceID -like 'PCI*' | Select-Object -Expand Name"); disks = ps("Get-PhysicalDisk | Select-Object -Expand FriendlyName")
    ok("1. detecta el hardware, igual que Windows", {"cpu", "gpu", "memory", "storage", "board", "network"} <= set(kinds) and sorted(kinds["gpu"]) == sorted(gpus) and sorted(kinds["storage"]) == sorted(disks), {k: len(v) for k, v in kinds.items()})
    # 2 y 3. Sensores y métricas, con todo despierto
    want = ["GPU.*@*", "CPU.*", "Memory.*", "Storage.*@*", "Network.*@*"]; b.ask("watch", metrics=want, period_ms=500); time.sleep(3.5); b.ask("watch", metrics=want, period_ms=500); s = a.ask("sensors"); ids = {d["id"] for d in dev}
    ok("2. detecta los sensores y cada uno tiene su dispositivo", len(s) > 60 and all(x["device"] in ids for x in s), f"{len(s)} sensores")
    num = [x for x in s if x["status"] == "valid" and isinstance(x["value"], (int, float)) and not isinstance(x["value"], bool)]; odd = [x["metric"] for x in num if not math.isfinite(x["value"]) or x["value"] < 0 or (x["unit"] == "percent" and x["value"] > 100.01 and "Limit" not in x["metric"])]
    v1 = {(x["device"], x["metric"]): x["value"] for x in num}; time.sleep(1.2); b.ask("watch", metrics=want, period_ms=500); time.sleep(1); v2 = {(x["device"], x["metric"]): x.get("value") for x in a.ask("sensors")}; moved = sum(v2.get(k) != v for k, v in v1.items())
    ok("3. recopila métricas con valores posibles y que cambian", len(num) > 50 and not odd and moved > 15, f"{len(num)} con valor, {moved} cambiaron en 2 s; raros: {odd}")
    # 4 y 7. Unificación y duplicados
    every = a.ask("sensors", all=True); temp = {x["device"]: x["provider"] for x in s if x["metric"] == "GPU.Temperature.Core" and x["status"] == "valid"}; pairs = [(x["device"], x["metric"]) for x in s]
    ok("4. la misma métrica y unidad para fabricantes distintos", len(temp) == len(gpus) and (len(temp) < 2 or len(set(temp.values())) > 1) and len({x["unit"] for x in s if x["metric"] == "GPU.Temperature.Core"}) == 1, temp)
    several = len(every) - len({(x["device"], x["metric"]) for x in every}); ok("7. sin duplicados: una lectura por métrica y dispositivo", len(pairs) == len(set(pairs)) and len(ids) == len(dev) and several > 0, f"{len(every)} lecturas de todas las fuentes, {several} repetidas, {len(pairs)} al unificar")
    # 5. Lo que falta
    none = [x for x in every if x["status"] != "valid"]; ok("5. lo no disponible lleva su motivo y nunca un valor", none and all(x.get("value") is None for x in none), sorted({x["status"] for x in none}))
    ok("5. ninguna temperatura ni voltaje a cero", not [x for x in num if x["unit"] in ("celsius", "volt") and x["value"] == 0])
    # 6. Proveedores
    pr = {x["id"]: x["state"] for x in a.ask("providers")}; ok("6. varias fuentes a la vez", sum(x == "active" for x in pr.values()) >= 6, pr); main = next((d for d, v in temp.items() if v == "nvidia-nvml"), None)
    if main:
        src = lambda: next((x["provider"], x.get("value")) for x in a.ask("data")["rows"] and a.ask("sensors") if x["metric"] == "GPU.Temperature.Core" and x["device"] == main)
        a.ask("edit", edits=[put("disabled_sources", ["nvidia-nvml"])]); alt = until(lambda: (q := src())[0] != "nvidia-nvml" and q[1] and q, 8); ok("6. si falta la mejor fuente, otra da el dato y dice cuál es", alt, alt)
        a.ask("edit", edits=[put("disabled_sources", [])]); ok("6. y al volver, vuelve la mejor", until(lambda: (q := src())[0] == "nvidia-nvml" and q[1], 10), src())
    b.f.close()
    # 8. Fallos reales, solo en mis procesos
    good = lambda: (x := next(r for r in a.ask("data")["rows"] if r["request"] == "Performance.FPS")["sensor"]) and x["status"] == "valid"
    kid = next((x["ProcessId"] for x in children(p.pid) if x["Name"].startswith("PresentMon")), 0); until(good, 8); sp.run(["taskkill", "/F", "/PID", str(kid)], capture_output=True, creationflags=NW); t = time.time(); lost = until(lambda: not good(), 5); back = until(good, 20)
    ok("8. PresentMon muere: lo dice, y se recupera solo", kid and lost and back, f"{time.time() - t:.1f} s"); o = h7.owner(window()); sp.run(["taskkill", "/F", "/PID", str(o)], capture_output=True, creationflags=NW); t = time.time(); ok("8. el overlay muere: el motor lo reabre", until(lambda: visible() and h7.owner(window()) != o, 12), f"{time.time() - t:.1f} s")
    # 9. Estadísticas, contra otra captura independiente
    time.sleep(9); e0 = time.time(); q = {m: a.ask("history", device="app:target", metric=m, window_ms=6000) for m in ("Performance.Frametime.Each", "Performance.FPS")}; pts = [v for _, v in q["Performance.Frametime.Each"]["points"]]; z = q["Performance.Frametime.Each"]["summary"]
    ok("9. media, mínimo y máximo correctos", len(pts) > 100 and abs(z["average"] / st.mean(pts) - 1) < .02 and abs(z["min"] - min(pts)) < .01 and abs(z["max"] - max(pts)) < .01, f"{len(pts)} fotogramas: media {z['average']:.2f}, mínimo {z['min']:.2f}, máximo {z['max']:.2f} ms"); fps = 1000 * len(pts) / sum(pts)
    # 12. Teclas
    lat, tries = [], 0; free = lambda: not any(U.GetAsyncKeyState(k) & 0x8000 for k in (16, 17, 18, 91, 92))
    while len(lat) < 10 and tries < 40:
        tries += 1; until(free, 10); was = a.ask("state")["visible"]; t = time.perf_counter(); h7.press(13); good_ = until(lambda: visible() != was, 2); took = (time.perf_counter() - t) * 1e3
        if good_: lat.append(took)
        elif "tapa" in str((a.overlay() or {}).get("reason")): print("    otra ventana tapa la de prueba: el overlay se oculta, como debe; se espera", flush=True); until(visible, 10)
        else: lat.append(9999)
        time.sleep(.2)
    if not a.ask("state")["visible"]: h7.press(13)
    ok("O2. aparece y desaparece con su tecla, 10 veces", len(lat) == 10 and max(lat) < 300, f"de {min(lat or [0]):.0f} a {max(lat or [0]):.0f} ms"); h7.press(14); ok("12. otra tecla cambia de página", until(lambda: a.ask("state")["page"]["index"] == 1, 2)); h7.press(14)
    U.RegisterHotKey(None, 7, 0x4000, 0x6F + 15); a.ask("edit", edits=[put("hotkeys.next_profile", "F15")]); busy = until(lambda: next((h for h in a.ask("state")["hotkeys"] if h["action"] == "next_profile" and h["problem"]), None), 3); ok("12. avisa si otro programa ya usa la tecla", busy, busy and busy["problem"]); U.UnregisterHotKey(None, 7)
    # 13. API
    c = Ui(); r = c.ask("noexiste"); e = c.error; ok("13. varios programas a la vez, y una orden desconocida no rompe nada", r is None and e and c.ask("state") and a.ask("state"), e)
    c.ask("subscribe", period_ms=250); ev = [c.line()["event"] for _ in range(4)]; ok("13. envía avisos sin preguntar", "data" in ev, ev); c.f.close()
    # O3. No molesta
    if not until(visible, 3): print("    overlay oculto:", a.overlay(), "| delante:", name(h7.owner(U.GetForegroundWindow()) or 0), flush=True)
    l, t, rr, bb = until(lambda: visible() and rect(), 25) or rect(); mine = {p.pid, h7.owner(window())}; x = U.GetAncestor(U.WindowFromPoint(W.POINT((l + rr) // 2, (t + bb) // 2)), 2); ok("O3. el ratón lo atraviesa", h7.owner(x) not in mine)
    f = U.GetWindowLongW(window(), -20) & 0xFFFFFFFF; ok("O3. ni foco ni sitio en Alt+Tab", f & 0x08000000 and f & 0x80 and f & 0x20)
    cost = {}; th = [threading.Thread(target=lambda n=n, i=i: cost.__setitem__(n, h7.cost(i, 6))) for n, i in (("motor", p.pid), ("overlay", h7.owner(window())))]; [x.start() for x in th]; [x.join() for x in th]; total = sum(v[0] for v in cost.values()); ok("O3. gasta poco", total < 150, "; ".join(f"{k}: {v[0]:.0f} millones de ciclos/s y {v[1]:.0f} MiB" for k, v in cost.items()) + f"; {total / 5200 / os.cpu_count() * 100:.2f} % de la CPU"); t_off = time.time()
    # 14. Diagnósticos
    rep = a.ask("report"); log = "".join(open(x, encoding="utf8").read() for x in glob.glob(LOGS + "/*.log")); ok("14. el registro anota los fallos provocados", log.count("presentmon") >= 1 and "overlay" in log and "nvidia-nvml" in log, f"{len(log) // 1024} KiB"); ok("14. informe con conclusiones", "diagnosis" in rep and rep["sensors"] and rep["providers"], [x if isinstance(x, str) else list(x.values())[:2] for x in (rep["diagnosis"] if isinstance(rep["diagnosis"], list) else [])][:4])
    ok("14. sin datos personales", not [x for x in (getpass.getuser(), socket.gethostname()) if re.search(rf"\b{re.escape(x)}\b", log + json.dumps(rep, ensure_ascii=False), re.I)])
    kids = [x["ProcessId"] for x in children(p.pid)]; a.ask("quit"); ok("O3. al cerrar no deja nada: procesos, teclas ni ventana", until(lambda: p.poll() is not None, 8) and until(lambda: not window(), 5) and key_free(13) and key_free(14) and not [k for k in kids if name(k) in ("framelay-overlay.exe", "presentmon-2.6.1-x64.exe")], f"código {p.returncode}"); time.sleep(5)
finally:
    p.poll() is None and p.kill(); cap.kill(); cap.wait(); g.kill(); stop = True; sp.run(["logman", "stop", "framelay-verify", "-ets"], capture_output=True, creationflags=NW)
R = [(c0 + float(r["TimeInMs"]) / 1000, float(r["MsBetweenPresents"])) for r in h7.frames(csvp)]; ref = [m for t, m in R if e0 - 7.5 <= t <= e0 - .5]
ref and ok("9. FPS frente a otra captura de PresentMon", abs(fps / (1000 * len(ref) / sum(ref)) - 1) < .05, f"{fps:.1f} y {1000 * len(ref) / sum(ref):.1f}")
off = [m for t, m in R if t < c0 + 4.5 or t > t_off + 3.5]; on = [m for t, m in R if t_off - 6 <= t <= t_off]; q = lambda v: (1000 * len(v) / sum(v), sorted(v)[int(len(v) * .99)], max(v))
print("O3. ventana de prueba sin y con el programa: " + " | ".join("{:.1f} FPS, P99 {:.1f} ms, máx {:.1f} ms".format(*q(v)) for v in (off, on)))
ok("O3. el programa nunca toma el foco", not active & {"framelay-cli.exe", "framelay-overlay.exe", "presentmon-2.6.1-x64.exe"}, f"{len(active)} programas activos y {len(order) - 1} cambios de ventana durante la prueba")
if "pantalla.exe" in active: k = order.index("pantalla.exe"); print("--  la ventana de prueba (no el programa) llegó a estar delante, tras", order[k - 1])
print("TODO BIEN" if not h7.bad else f"{h7.bad} FALLOS"); sys.exit(h7.bad)
