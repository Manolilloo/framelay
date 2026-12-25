"""Comprueba el canal del auxiliar de sensores sin privilegios. Uso: helper.py <framelay-sensors.exe>  (~70 s)"""
import json, os, subprocess, sys, time

PIPE = r"\\.\pipe\framelay-sensors"
bad = 0


def check(name, ok, detail=""):
    global bad
    bad += not ok
    print("OK  " if ok else "MAL ", name, detail, flush=True)


def connect():
    for _ in range(100):
        try:
            return open(PIPE, "rb")
        except OSError:
            time.sleep(0.05)
    raise SystemExit("no hay canal")


p = subprocess.Popen([os.path.abspath(sys.argv[1])], stderr=subprocess.DEVNULL)
try:
    a = connect()
    h = json.loads(a.readline())
    check("saludo", h["protocol"] == 1, f"acceso={h['access']} pawnio={h['pawnio']} sensores={len(h['sensors'])}")
    check("sin driver no publica nada", h["access"] == "ok" or not h["sensors"])
    t = time.time()
    check("valores", all("values" in json.loads(a.readline()) for _ in range(3)), f"3 en {time.time() - t:.1f} s")
    for mode in ("r+b", "wb"):
        try:
            open(PIPE, mode, buffering=0).close()
            check(f"escritura rechazada ({mode})", False)
        except OSError as e:
            check(f"escritura rechazada ({mode})", True, f"error {e.winerror or e.errno}")
    # Clientes que se conectan y no leen: el más antiguo se expulsa y los nuevos siguen recibiendo.
    others = [connect() for _ in range(4)]
    last = others[-1]
    check("con el cupo lleno, el nuevo recibe", b"protocol" in last.readline() and b"values" in last.readline())
    end = time.time() + 5
    while (line := a.readline()) and time.time() < end:
        pass
    check("el más antiguo se cierra", not line)
    for f in (a, *others):
        f.close()
    t = time.time()
    check("vuelve a admitir clientes", b"protocol" in connect().readline())
    p.wait(75)
    check("se cierra solo sin clientes", p.returncode == 0, f"a los {time.time() - t:.0f} s, código {p.returncode}")
finally:
    if p.poll() is None:
        p.kill()
sys.exit(bad > 0)
