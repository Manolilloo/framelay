"""Registro e informe con el programa real (~40 s). No toma el foco.
Uso: python -I -X utf8 h9.py <framelay-cli.exe> [monitor]
Provoca problemas (tecla ocupada, fuente que no sirve, archivo roto, fallo de dibujo, motor terminado a la
fuerza, consola cerrada) y comprueba que el registro y el informe los cuentan, sin datos personales.
Usa una ventana de prueba en ese monitor (2 por defecto) para que el overlay no salga en el principal."""
import ctypes as C, json, os, re, shutil, subprocess as sp, sys, time
from ctypes import wintypes as W
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import U, K, NW, ok, until, visible

motor = os.path.abspath(sys.argv[1]); monitor = sys.argv[2] if len(sys.argv) > 2 else "2"; here = os.path.dirname(motor)
D = os.path.abspath("target/out/h9/prueba"); shutil.rmtree(D, ignore_errors=True); os.makedirs(D); CFG, LOGS, REP = D + "/config.toml", D + "/logs", D + "/informe.json"
GOOD = '''version = 1
[global]
pages = [{ name = "A", metrics = ["Performance.FPS", "GPU.Temperature.Core", "Storage.Temperature@*"] }]
sources = { "GPU.Temperature.Core" = "windows-cpu" }
hotkeys = { toggle_overlay = "F13", next_page = "F14" }
[[profiles]]
name = "Otro"
'''
K.GetConsoleWindow.restype = W.HWND; U.PostMessageW.argtypes = [W.HWND, W.UINT, W.WPARAM, W.LPARAM]


def write(t): open(CFG, "w", encoding="utf8").write(t)


def log():
    try: return [json.loads(l) for l in open(LOGS + "/framelay.log", encoding="utf8") if l.endswith("\n")]
    except OSError: return []


def events(name): return [r["data"] for r in log() if r["event"] == name]


def run(*a, console=False):
    si = sp.STARTUPINFO(); si.dwFlags = 1; si.wShowWindow = 0  # consola propia, pero oculta
    return sp.Popen([motor, "run", *([] if console else ["--json"]), "--config", CFG, "--logs", LOGS, "--pid", str(g.pid), *a], stdout=None if console else sp.DEVNULL, creationflags=0x10 if console else NW, startupinfo=si if console else None)


def children(pid):
    t = sp.run(["powershell", "-NoProfile", "-Command", f"(Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}').Name"], capture_output=True, text=True, creationflags=NW).stdout
    return [n for n in t.split() if n.lower() != "conhost.exe"]


def report():
    t = sp.run([motor, "report", "--output", REP], capture_output=True, encoding="utf8", creationflags=NW).stdout
    return t, json.load(open(REP, encoding="utf8"))


write(GOOD); p = o = None; g = sp.Popen([here + "/examples/pantalla.exe", "d3d11", "ventana", "80", monitor], stdout=sp.PIPE, creationflags=NW)
try:
    g.stdout.readline(); taken = U.RegisterHotKey(None, 1, 0x4000, 0x7C)  # F13 queda ocupada
    p = run(); api = h7.Api(); o = sp.Popen([here + "/framelay-overlay.exe", "--parent", str(p.pid), "--follow", str(g.pid), "--fail", "1"], creationflags=NW)
    ok("el overlay se recupera del fallo simulado", until(visible, 10)); ok("fallo de dibujo registrado aunque ya esté resuelto", until(lambda: events("render_error"), 6), events("render_error"))
    st = events("start"); ok("inicio, con Windows y monitores", st and st[0]["system"]["build"] and st[0]["system"]["monitors"])
    dev = until(lambda: events("device_added"), 3) or []; ok("hardware", {"gpu", "cpu", "storage"} <= {d["kind"] for d in dev}, f"{len(dev)} dispositivos"); ok("fuentes", len(events("provider")) >= 8, len(events("provider")))
    s = {x["provider"]: x for x in events("sensors")}; ok("métricas de cada fuente, por nombre", "GPU.Power" in s["nvidia-nvml"]["available"] if "nvidia-nvml" in s else len(s) > 4, f"{sum(len(x['available']) for x in s.values())} disponibles y {sum(len(x['not_supported']) for x in s.values())} no compatibles")
    hk = {h["action"]: h["problem"] for h in events("hotkey")}; ok("teclas: una ocupada y otra bien", taken and hk.get("toggle_overlay") and hk.get("next_page", 1) is None, hk)
    ok("aviso de la fuente que no sirve", any("windows-cpu" in w["reason"] for w in events("config_warning")))
    write("version = 1\n[global]\nopacidad = 3\n"); ok("archivo con error", until(lambda: events("config_rejected"), 4)); write(GOOD); ok("archivo corregido", until(lambda: events("config_fixed"), 4))
    api.ask("action", action="next_profile"); ok("cambio de perfil", until(lambda: any(x["name"] == "Otro" for x in events("profile")), 3)); ok("estado del overlay", any(x["status"]["shown"] for x in events("overlay")))

    ids = [d["id"] for d in api.ask("devices") if d["category"] in ("storage", "network")]; text, r = report(); f = r["diagnosis"]; print(text)
    about = lambda t: [x for x in f if t in x["what"]]; ok("el diagnóstico explica los tres problemas", about("F13") and about("windows-cpu") and about("errores de dibujo"))
    ok("consumo de los programas que abre", [c["name"] for c in r["process"]["children"]] and all(c["private_bytes"] for c in r["process"]["children"]), r["process"]["children"])
    ok("frecuencia y lecturas del último minuto", any(x["period_ms"] and (x["last_minute"] or {}).get("count") for x in r["sensors"]))
    raw = (open(LOGS + "/framelay.log", encoding="utf8").read() + open(REP, encoding="utf8").read()).lower(); secrets = [os.environ["COMPUTERNAME"], "users\\\\" + os.environ["USERNAME"], *ids]
    ok("ni usuario, ni equipo, ni identificadores de disco o red", not [x for x in secrets if re.search(r'(?<!\w)' + re.escape(x.lower()) + r'(?!\w)', raw)], f"buscados {len(secrets)}")

    kids = children(p.pid); p.kill(); p.wait(); o.wait(8); time.sleep(1); U.UnregisterHotKey(None, 1)
    p = run("--overlay", console=True); ok("sesión anterior mal cerrada: se anota", until(lambda: events("previous_session_unclean"), 6)); ok("overlay y PresentMon en marcha", until(visible, 10) and until(lambda: len(children(p.pid)) >= 2, 8), children(p.pid))
    time.sleep(1.5); _, r = report(); ok("el consumo incluye los dos", {"framelay-overlay.exe"} < {c["name"].lower() for c in r["process"]["children"]}, [(c["name"], round(c["private_bytes"] / 1048576, 1)) for c in r["process"]["children"]])
    K.FreeConsole(); K.AttachConsole(p.pid); w = K.GetConsoleWindow(); K.SetConsoleCtrlHandler(None, 1); K.FreeConsole(); K.AttachConsole(-1); t = time.time(); U.PostMessageW(w, 0x10, 0, 0); p.wait(12)
    last = log()[-1]; ok("cerrar la ventana de la consola: cierre anotado", last["event"] == "stop" and last["data"]["process"]["private_bytes"], f"{time.time() - t:.1f} s; {last['data'].get('up_seconds')} s en marcha, tarde: {last['data'].get('late')}")
    t = sp.run(["tasklist"], capture_output=True, text=True, errors="replace", creationflags=NW).stdout.lower(); ok("no queda ningún proceso", not any(n in t for n in ("framelay", "presentmon")))
    n = len(events("previous_session_unclean")); p = run(); until(lambda: len(events("start")) == 3, 5); time.sleep(.5); ok("tras un cierre bueno no hay aviso", len(events("previous_session_unclean")) == n)
    size = os.path.getsize(LOGS + "/framelay.log"); print(f"   registro: {len(log())} líneas, {size / 1024:.0f} KiB en tres sesiones; niveles {sorted({x['level'] for x in log()})}")
finally:
    for x in (p, o, g):
        if x and x.poll() is None: x.kill(); x.wait()
print("TODO BIEN" if not h7.bad else f"{h7.bad} FALLOS"); sys.exit(h7.bad)
