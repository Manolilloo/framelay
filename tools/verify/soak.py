"""Estabilidad: el motor completo con un cliente fijo y otros que entran y salen.
Uso: soak.py <framelay-cli.exe> <config.toml> <carpeta> <minutos>. Mide desde fuera memoria, identificadores e hilos."""
import ctypes as C, json, os, subprocess as sp, sys, threading, time
from ctypes import wintypes as W

motor, cfg, out, minutes = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3], float(sys.argv[4])
K = C.WinDLL("kernel32"); PIPE = r"\\.\pipe\framelay-api"; os.makedirs(out, exist_ok=True)


class MEM(C.Structure):
    _fields_ = [("cb", W.DWORD), ("pf", W.DWORD)] + [(n, C.c_size_t) for n in ("pw", "ws", "a", "b", "c", "d", "e", "g", "private")]


def sample(h, pid):
    m = MEM(cb=C.sizeof(MEM)); n = W.DWORD(); K.K32GetProcessMemoryInfo(h, C.byref(m), m.cb); K.GetProcessHandleCount(h, C.byref(n)); v = C.c_uint64(); K.QueryProcessCycleTime(h, C.byref(v))
    return m.private / 1048576, m.ws / 1048576, n.value, v.value / 1e6


class Client:
    def __init__(s):
        for _ in range(200):
            try: s.f = open(PIPE, "r+b", buffering=0); break
            except OSError: time.sleep(.02)
        s.b = b""; s.line()
    def line(s):
        while b"\n" not in s.b:
            d = s.f.read(65536)
            if not d: raise EOFError
            s.b += d
        l, s.b = s.b.split(b"\n", 1); return json.loads(l)
    def ask(s, cmd, **a):
        s.f.write(json.dumps({"id": 1, "cmd": cmd, "args": a}).encode() + b"\n")
        while (r := s.line()).get("id") != 1: pass
        return r


p = sp.Popen([motor, "run", "--json", "--config", cfg, "--logs", out + "/logs"], stdout=sp.DEVNULL, creationflags=0x4000)
H = W.HANDLE(int(p._handle)); stats = {"data": 0, "state": 0, "gap": 0.0, "bad": 0, "churn": 0, "errors": []}


def steady():
    try:
        c = Client(); c.ask("subscribe", period_ms=250); last = time.time()
        while True:
            e = c.line(); stats[e["event"]] += 1
            if e["event"] == "data":
                stats["gap"] = max(stats["gap"], time.time() - last); last = time.time()
                # Un cero en una temperatura o una potencia delataría un sensor ausente disfrazado
                stats["bad"] += sum(1 for r in e["data"]["rows"] if r["sensor"] and r["sensor"]["unit"] in ("celsius", "watt") and r["sensor"].get("value") == 0)
    except Exception as x:
        if p.poll() is None and not done: stats["errors"].append(repr(x))


done = False; rows = []; t0 = time.time()
try:
    time.sleep(4); threading.Thread(target=steady, daemon=True).start()
    while time.time() - t0 < minutes * 60:
        for _ in range(5):
            c = Client(); c.ask("subscribe", period_ms=100); c.ask("report" if stats["churn"] % 50 == 0 else "sensors"); c.f.close(); stats["churn"] += 1
        c = Client(); c.ask("action", action="next_page"); c.f.close()
        rows.append((round(time.time() - t0, 1), *sample(H, p.pid))); time.sleep(max(1, minutes * 60 / 200))
        if p.poll() is not None: stats["errors"].append(f"el motor ha terminado: {p.returncode}"); break
finally:
    done = True
    if p.poll() is None: p.kill()
json.dump({"rows": rows, "stats": stats}, open(out + "/soak.json", "w"))
half = rows[len(rows) // 3:]; n = len(half)


def slope(i):
    x = [r[0] / 3600 for r in half]; y = [r[i] for r in half]; mx, my = sum(x) / n, sum(y) / n
    return sum((a - mx) * (b - my) for a, b in zip(x, y)) / sum((a - mx) ** 2 for a in x)


for i, name in ((1, "MiB privados"), (2, "MiB residentes"), (3, "identificadores")):
    v = [r[i] for r in half]; print(f"{name:<18} inicio {half[0][i]:8.1f}  fin {half[-1][i]:8.1f}  mín {min(v):8.1f}  máx {max(v):8.1f}  tendencia {slope(i):+8.2f} por hora")
print(f"Ciclos: {(rows[-1][4] - rows[0][4]) / (rows[-1][0] - rows[0][0]):.1f} M/s | registro: {sum(os.path.getsize(out + '/logs/' + f) for f in os.listdir(out + '/logs')) / 1024:.0f} KiB")
print(stats)
