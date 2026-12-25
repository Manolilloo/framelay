"""Apaga y enciende cada fuente muchas veces y cuenta identificadores y memoria del motor (~50 s). Sin foco ni administrador.
Uso: python -I -X utf8 h14_leaks.py <framelay-cli.exe>. Necesita que no haya otro motor abierto."""
import ctypes as C, json, os, shutil, subprocess as sp, sys, tempfile, time
from ctypes import wintypes as W

PIPE = r"\\.\pipe\framelay-api"; K = C.WinDLL("kernel32"); D = tempfile.mkdtemp(); cfg = D + "/c.toml"; bad = 0
open(cfg, "w").write('version = 1\n[global]\npages = [{ name = "A", metrics = ["GPU.*@*", "CPU.Usage.Total", "Memory.Used", "Storage.*@*", "Network.*"] }]\n')
class MEM(C.Structure): _fields_ = [("cb", W.DWORD), ("pf", W.DWORD)] + [(n, C.c_size_t) for n in ("pw", "ws", "a", "b", "c", "d", "e", "g", "private")]
def sample():
    m = MEM(cb=C.sizeof(MEM)); n = W.DWORD(); K.K32GetProcessMemoryInfo(H, C.byref(m), m.cb); K.GetProcessHandleCount(H, C.byref(n)); return n.value, m.private / 2**20
p = sp.Popen([os.path.abspath(sys.argv[1]), "run", "--quiet", "--no-logs", "--config", cfg], creationflags=0x08000000); H = W.HANDLE(int(p._handle))
for _ in range(300):
    try: f = open(PIPE, "r+b", buffering=0); break
    except OSError: time.sleep(.02)
buf = b""
def line():
    global buf
    while b"\n" not in buf: buf += f.read(65536)
    l, buf = buf.split(b"\n", 1); return json.loads(l)
def ask(cmd, **a):
    f.write(json.dumps({"id": 1, "cmd": cmd, "args": a}).encode() + b"\n")
    while (r := line()).get("id") != 1: pass
    return r["result"]
def turn(source, off):
    ask("edit", edits=[{"op": "set", "profile": "Global", "key": "disabled_sources", "value": [source] if off else []}]); end = time.time() + 5
    while time.time() < end:
        if next(x for x in ask("providers") if x["id"] == source)["state"] == ("disabled" if off else "active"): return True
        time.sleep(.01)
    return False
try:
    line(); time.sleep(5); ids = [x["id"] for x in ask("providers") if x["state"] == "active" and x["id"] != "presentmon"]
    for i in ids:
        good = all(turn(i, o) for _ in range(5) for o in (1, 0)); a = sample(); n = 0; end = time.time() + 4
        while time.time() < end and n < 60: good &= turn(i, 1) and turn(i, 0); n += 1
        time.sleep(.5); b = sample(); leak = (b[0] - a[0]) / max(n, 1); fine = good and leak < .5; bad += not fine
        print("OK " if fine else "MAL", f"{i:<22}{n:>3} reinicios: identificadores {a[0]} -> {b[0]}, memoria {a[1]:.1f} -> {b[1]:.1f} MiB", "" if good else "no volvió a tiempo", flush=True)
    time.sleep(2); alive = {r["provider"] for r in ask("sensors") if r["status"] == "valid"}; gone = set(ids) - alive
    bad += bool(gone); print("MAL sin lecturas al terminar:" if gone else "OK  todas vuelven a dar lecturas", *gone)
finally: p.kill(); p.wait(); shutil.rmtree(D, ignore_errors=True)
print("TODO BIEN" if not bad else f"{bad} FALLOS"); sys.exit(bad)
