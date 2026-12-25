"""Fugas del overlay: cambia de página y lo oculta sin parar, con letra mínima en una esquina.
Uso: python -I h7_leaks.py <framelay-cli.exe> <pid del juego> [gpu|layered] [segundos]"""
import ctypes as C, os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
motor, pid, kind, sec = os.path.abspath(sys.argv[1]), sys.argv[2], sys.argv[3], float(sys.argv[4]); K, U = h7.K, h7.U; h7.config("bottom-right", font_size=6, opacity=0.2)
t = open(h7.CFG, encoding="utf8").read().replace(' }]', ' }, { name = "B", metrics = ["CPU.Usage.Thread.*", "Storage.Temperature@*"] }]', 1); open(h7.CFG, "w", encoding="utf8").write(t)
p = h7.start(motor, "--pid", pid, "--renderer", kind)
try:
    h7.until(h7.visible, 8); api = h7.Api(); o = h7.owner(h7.window()); H = K.OpenProcess(0x1000 | 0x400, 0, o); m = (C.c_size_t * 10)(); n = C.c_ulong(); rows = []; a = time.time(); i = 0
    while time.time() - a < sec:
        for _ in range(8): api.ask("action", action="toggle_overlay" if i % 5 == 0 else "next_page"); i += 1; time.sleep(.12)
        K.K32GetProcessMemoryInfo(H, m, 80); K.GetProcessHandleCount(H, C.byref(n)); rows.append((m[9] / 1048576, n.value, U.GetGuiResources(H, 0), U.GetGuiResources(H, 1)))
    k = len(rows) // 4; avg = lambda r: [round(sum(x) / len(r), 1) for x in zip(*r)]
    print(f"{kind}: {i} cambios; MiB, identificadores, GDI, USER: segundo cuarto {avg(rows[k:2 * k])}, último {avg(rows[-k:])}; mismo proceso: {h7.owner(h7.window()) == o}")
finally: p.kill()
