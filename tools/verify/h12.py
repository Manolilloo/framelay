"""Seguridad y compatibilidad con el programa real (~30 s). No toma el foco ni pide permisos de administrador.
Uso: python -I -X utf8 h12.py <framelay-cli.exe> <PresentMon.exe>. Trabaja con una copia en target/out/h12/copia ñ."""
import ctypes as C, json, os, shutil, struct, subprocess as sp, sys, time
from ctypes import wintypes as W

NW = 0x08000000; motor, pm = map(os.path.abspath, sys.argv[1:3]); bad = 0
D = os.path.abspath("target/out/h12/copia ñ"); shutil.rmtree(D, ignore_errors=True); os.makedirs(D)
K = C.WinDLL("kernel32"); A = C.WinDLL("advapi32"); K.OpenProcess.restype = W.HANDLE
def ok(what, good, extra=""):
    global bad; bad += not good; print("OK " if good else "MAL", what, extra, flush=True)

def pe(path):
    """Opciones del ejecutable, DLL que importa y si lleva manifiesto."""
    b = open(path, "rb").read(); o = struct.unpack_from("<I", b, 60)[0]; n, size = struct.unpack_from("<H", b, o + 6)[0], struct.unpack_from("<H", b, o + 20)[0]; h = o + 24
    sec = [struct.unpack_from("<8sIIII", b, h + size + 40 * i) for i in range(n)]
    at = lambda r: next(r - s[2] + s[4] for s in sec if s[2] <= r < s[2] + max(s[1], s[3])); table = lambda i: struct.unpack_from("<I", b, h + 112 + 8 * i)[0]
    dlls, a = [], at(table(1))
    while (r := struct.unpack_from("<IIIII", b, a))[3]: q = at(r[3]); dlls.append(b[q:b.index(b"\0", q)].decode().lower()); a += 20
    return struct.unpack_from("<H", b, h + 70)[0], struct.unpack_from("<H", b, at(table(10)) + 0x4E)[0], dlls, b

for name in ("framelay-cli.exe", "framelay-overlay.exe", "Framelay.exe"):
    flags, load, dlls, b = pe(os.path.join(os.path.dirname(motor), name)); system = os.environ["SystemRoot"] + "/System32/"
    ok(f"{name}: no necesita Visual C++ ni nada que instalar", not any(d.startswith(("vcruntime", "msvcp", "api-ms-win-crt")) for d in dlls) and all(d.startswith("api-ms-") or os.path.isfile(system + d) for d in dlls), f"{len(dlls)} DLL, todas de Windows")
    home = os.path.basename(os.environ["USERPROFILE"]).lower().encode(); ok(f"{name}: no contiene el nombre del usuario", home not in b.lower() and home.decode().encode("utf-16le") not in b.lower(), "" if home not in b.lower() else "compílalo con tools/cargo.ps1")
    # El motor sí la usa, solo con «--updates»: abajo se comprueba que sin él no se conecta a nada
    if name != "framelay-cli.exe": ok(f"{name}: no usa la red", not {"ws2_32.dll", "winhttp.dll", "wininet.dll", "urlmon.dll", "wsock32.dll"} & set(dlls))
    ok(f"{name}: no pide administrador", b"level='asInvoker'" in b.replace(b'"', b"'") and b"requireAdministrator" not in b and b"highestAvailable" not in b)
    ok(f"{name}: direcciones al azar, datos no ejecutables y DLL solo de System32", flags & 0x160 == 0x160 and load == 0x800)

shutil.copy(motor, D); shutil.copy(os.path.join(os.path.dirname(motor), "framelay-overlay.exe"), D); shutil.copy(pm, D); copy = D + "/framelay-cli.exe"; mine = D + "/" + os.path.basename(pm)
# DLL falsas junto al programa: si se cargaran, Windows no podría abrirlo
fakes = ("pdh.dll", "iphlpapi.dll", "cfgmgr32.dll", "dcomp.dll", "d2d1.dll", "d3d11.dll", "dwrite.dll", "nvml.dll", "amdadlx64.dll", "ControlLib.dll")
for f in fakes: open(f"{D}/{f}", "wb").write(b"falsa")
env = {k: v for k, v in os.environ.items() if k.upper() in ("SYSTEMROOT", "APPDATA", "LOCALAPPDATA", "USERPROFILE", "TEMP")}  # sin PATH
run = lambda *a, **k: sp.Popen([copy, *a], cwd=D, env=env, creationflags=NW, **k)
ask = lambda *a: sp.run([copy, *a], cwd=D, env=env, creationflags=NW, capture_output=True, encoding="utf8")
open(D + "/c.toml", "w", encoding="utf8").write('version = 1\n[global]\nhotkeys = { toggle_overlay = "F15" }\n')

def elevated(pid):
    p = W.HANDLE(K.OpenProcess(0x1000, 0, pid)); t = W.HANDLE(); v, n = W.DWORD(9), W.DWORD()
    done = A.OpenProcessToken(p, 8, C.byref(t)) and A.GetTokenInformation(t, 20, C.byref(v), 4, C.byref(n)); K.CloseHandle(t); K.CloseHandle(p); return bool(v.value) if done else None
def children(pid):
    o = sp.run(["powershell", "-NoProfile", "-Command", f"Get-CimInstance Win32_Process -Filter 'ParentProcessId={pid}' | ForEach-Object {{ \"$($_.ProcessId) $($_.Name)\" }}"], capture_output=True, text=True, creationflags=NW).stdout
    return {l.split()[1].lower(): int(l.split()[0]) for l in o.splitlines() if l.strip()}
def sockets(pids):
    o = sp.run(["netstat", "-ano"], capture_output=True, text=True, errors="replace", creationflags=NW).stdout; return [l for l in o.splitlines() if l.split() and l.split()[-1] in map(str, pids)]

p = run("run", "--quiet", "--overlay", "--no-logs", "--config", "c.toml", stdout=sp.DEVNULL, stderr=sp.DEVNULL)
try:
    time.sleep(7); state = ask("api", "providers"); all_ = {x["id"]: x for x in json.loads(state.stdout or "[]")}; kids = children(p.pid); active = sorted(k for k, v in all_.items() if v["state"] == "active")
    ok("funciona copiado a otra carpeta, con ñ y espacios, sin PATH y con DLL falsas al lado", p.poll() is None and "presentmon" in active and len(active) >= 6, f"{len(active)} fuentes activas: {', '.join(active)}")
    ok("overlay y PresentMon abiertos", {"framelay-overlay.exe", os.path.basename(pm).lower()} <= set(kids), sorted(kids)); pids = [p.pid, *kids.values()]
    ok("ningún proceso es administrador", [elevated(x) for x in pids] == [False] * len(pids)); ok("ninguna conexión ni puerto abierto", not sockets(pids))
    def change():
        try: open(mine, "ab").close(); return True
        except PermissionError: return False
    ok("en marcha nadie puede cambiar PresentMon", not change())
finally: p.kill(); p.wait()
time.sleep(1)
with open(mine, "r+b") as f: f.seek(5000); x = f.read(1); f.seek(5000); f.write(bytes([x[0] ^ 1]))
r = ask("providers", "--only", "presentmon", "--seconds", "1").stdout; ok("PresentMon con un solo bit cambiado: no se ejecuta", "no coincide con la versión verificada" in r)
h = ask("helper", "start"); reg = sp.run(["reg", "query", r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\PawnIO"], capture_output=True, creationflags=NW).returncode
# Solo se prueba sin PawnIO: con él, Windows mostraría su aviso
if reg: h = sp.run([motor, "helper", "start"], creationflags=NW, capture_output=True, encoding="utf8"); ok("sin PawnIO no se pide permiso de administrador", h.returncode == 1 and "no se pide permiso" in h.stderr, h.stderr.strip()); ok("explica para qué sirve y avisa de la carpeta", "solo lee" in h.stdout and "AVISO" in h.stdout)
shutil.rmtree(D, ignore_errors=True); t = sp.run(["tasklist"], capture_output=True, text=True, errors="replace", creationflags=NW).stdout.lower(); ok("no queda ningún proceso", not any(n in t for n in ("framelay", "presentmon")))
print("TODO BIEN" if not bad else f"{bad} FALLOS"); sys.exit(bad)
