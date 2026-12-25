"""El overlay sobre ventanas que imitan un juego, con cada API gráfica (~15 s por caso).
Uso: python -I h7_modes.py <framelay-cli.exe> <PresentMon.exe> <monitor> <api:modo> [...]
No activa la ventana, salvo en el modo «exclusiva», que lo necesita."""
import os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7

motor, pm, monitor = os.path.abspath(sys.argv[1]), os.path.abspath(sys.argv[2]), sys.argv[3]; h7.EX = os.path.dirname(motor) + "/examples"; h7.config()
for case in sys.argv[4:]:
    api, mode = case.split(":"); ex = mode == "exclusiva"
    # Sin las «optimizaciones de pantalla completa», Windows deja usar la exclusiva de verdad. Solo afecta a este proceso.
    env = dict(os.environ, **({"__COMPAT_LAYER": "DISABLEDXMAXIMIZEDWINDOWEDMODE"} if ex else {}))
    g = sp.Popen([h7.EX + "/pantalla.exe", api, mode, "15", monitor, *(["--activar"] if ex else [])], stdout=sp.PIPE, stderr=sp.PIPE, env=env, creationflags=h7.NW)
    pid = g.stdout.readline().strip().decode()
    if not pid: print(case, "NO ARRANCA:", g.stderr.read().decode(errors="replace")[-200:]); continue
    out = f"{h7.OUT}/modo.csv"; cap = sp.Popen([pm, "--output_file", out, "--no_console_stats", "--session_name", "framelay-verify", "--process_id", pid, "--no_track_gpu"], stdout=sp.DEVNULL, stderr=sp.DEVNULL, creationflags=h7.NW); c0 = time.time(); time.sleep(3)
    t0 = time.time() - c0; p = h7.start(motor, "--pid", pid); seen = h7.until(h7.visible, 7); time.sleep(2); t1 = time.time() - c0; white = None; st = None
    try:
        if seen: white = h7.shot(f"{api}-{mode}"); st = h7.Api().overlay(), "ventana en", h7.rect(), "delante la prueba:", h7.owner(h7.U.GetForegroundWindow()) == int(pid)
        time.sleep(1)
    finally:
        p.kill(); cap.kill(); cap.wait(); sp.run(["logman", "stop", "framelay-verify", "-ets"], capture_output=True, creationflags=h7.NW); (None if ex else g.kill())
        try: g.wait(20)  # en exclusiva sale sola: así devuelve el monitor a su modo
        except sp.TimeoutExpired: g.kill(); g.wait()
    R = h7.frames(out); print(f"{case}: ventana del overlay {'visible' if seen else 'NO'}; texto en el monitor {'?' if white is None else f'{white * 100:.1f} %'}\n   antes {h7.modes(R, 0, t0)}\n   con overlay {h7.modes(R, t1 - 1.5, 1e9)}\n   {st}", flush=True); time.sleep(.5)
