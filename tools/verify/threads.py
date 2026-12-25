"""Ciclos de CPU por hilo del motor según lo que se muestra (~45 s). Uso: threads.py <framelay-cli.exe> <config.toml> [argumentos de run]"""
import ctypes as C, os, subprocess as sp, sys, time
from ctypes import wintypes as W

K = C.WinDLL("kernel32"); K.OpenThread.restype = W.HANDLE; K.CreateToolhelp32Snapshot.restype = W.HANDLE
motor = os.path.abspath(sys.argv[1])


class TE(C.Structure):
    _fields_ = [("size", W.DWORD), ("u", W.DWORD), ("tid", W.DWORD), ("pid", W.DWORD), ("p", W.LONG), ("d", W.LONG), ("f", W.DWORD)]


def cycles(pid):
    out = {}; s = W.HANDLE(K.CreateToolhelp32Snapshot(4, 0)); e = TE(size=C.sizeof(TE)); ok = K.Thread32First(s, C.byref(e))
    while ok:
        if e.pid == pid:
            h = W.HANDLE(K.OpenThread(0x1800 | 0x40, 0, e.tid)); v = C.c_uint64(); n = C.c_wchar_p()
            K.QueryThreadCycleTime(h, C.byref(v)); K.GetThreadDescription(h, C.byref(n)); out[e.tid] = (n.value or "?", v.value / 1e6); K.CloseHandle(h)
        ok = K.Thread32Next(s, C.byref(e))
    K.CloseHandle(s); return out


def act(a):
    sp.run([motor, "api", "action", '{"action":"%s"}' % a], check=True, stdout=sp.DEVNULL)


p = sp.Popen([motor, "run", "--json", "--config", sys.argv[2], *sys.argv[3:]], stdout=sp.DEVNULL)
try:
    time.sleep(6); r = {}
    for name, a in (("pagina", None), ("oculto", "hide_overlay"), ("todo", "toggle_extra_monitoring"), ("pagina otra vez", "toggle_extra_monitoring")):
        if a: act(a)
        if name.endswith("vez"): act("show_overlay")
        time.sleep(1); x, t = cycles(p.pid), time.time(); time.sleep(8); y, t = cycles(p.pid), time.time() - t
        r[name] = {n: sum((v - x.get(i, (0, 0))[1]) / t for i, (m, v) in y.items() if m == n) for n in {m for m, _ in y.values()}}
    names = sorted({n for v in r.values() for n in v}, key=lambda n: -max(v.get(n, 0) for v in r.values()))
    print(f"{'Mciclos/s':<28}", *(f"{k:>16}" for k in r))
    for n in names: print(f"{n:<28}", *(f"{v.get(n, 0):16.2f}" for v in r.values()))
    print(f"{'TOTAL':<28}", *(f"{sum(v.values()):16.2f}" for v in r.values()))
finally:
    p.kill()
