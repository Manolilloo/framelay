"""Hace de futura interfaz: usa las diez funciones de la fase 13 solo a través de la API (~35 s). No toma el foco.
Uso: python -I -X utf8 h13.py <hwo.exe> [monitor]. La ventana de prueba va a ese monitor (2 por defecto)."""
import os, subprocess as sp, sys, time
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__))); sys.dont_write_bytecode = True
import h7
from h7 import U, NW, ok, until, visible, rect, window

hwo = os.path.abspath(sys.argv[1]); monitor = sys.argv[2] if len(sys.argv) > 2 else "2"
D = os.path.abspath("target/out/h13"); os.makedirs(D, exist_ok=True); CFG = D + "/interfaz.toml"
open(CFG, "w", encoding="utf8").write('version = 1\n# mío\n[global]\npages = [{ name = "A", metrics = ["Memory.Used", "Memory.Usage"] }]\n[global.hotkeys]\ntoggle_overlay = "F13"\nnext_page = "F14"\n')


class Ui(h7.Api):
    def ask(s, cmd, **a):
        s.f.write(h7.json.dumps({"id": 1, "cmd": cmd, "args": a}).encode() + b"\n")
        while (r := s.line()).get("id") != 1: pass
        s.error = r.get("error"); return r.get("result")
    def edit(s, *e, **k): return s.ask("edit", edits=list(e), **k)
    def option(s, key, profile=0): return s.ask("config")["profiles"][profile]["options"].get(key)


put = lambda key, value, profile="Global": {"op": "set", "profile": profile, "key": key, "value": value}
good = lambda r: bool(r["sensor"]) and r["sensor"]["status"] == "valid"
front = U.GetForegroundWindow()
g = sp.Popen([os.path.dirname(hwo) + "/examples/pantalla.exe", "d3d11", "ventana", "60", monitor], stdout=sp.PIPE, creationflags=NW); p = None
try:
    g.stdout.readline(); U.SetWindowPos.argtypes = [h7.W.HWND, h7.W.HWND] + [h7.C.c_int] * 4 + [h7.W.UINT]
    w = U.FindWindowW("hwo-pantalla", None); U.SetWindowPos(w, -1, 0, 0, 0, 0, 0x13); U.SetWindowPos(w, -2, 0, 0, 0, 0, 0x13)
    # 1. Aplicación de escritorio: abre el motor sin consola y habla con él
    p = sp.Popen([hwo, "run", "--quiet", "--overlay", "--no-logs", "--config", CFG, "--pid", str(g.pid)], creationflags=NW); a, b = Ui(), Ui()
    ok("1. la aplicación abre el motor y se conecta", bool(until(visible, 10)) and a.ask("state")["profile"] == "Global")
    # 2. Panel de hardware: lo que el overlay no muestra
    def sensors(): return {(x["device"], x["metric"]): x for x in a.ask("sensors")}
    time.sleep(3); s = sensors(); usage = [x["status"] for (d, m), x in s.items() if m == "GPU.Usage.Total"]
    ok("2. sin pedirlo, lo que nadie mira está en pausa", usage and all(x != "valid" for x in usage), usage)
    a.edit(put("visible", False)); until(lambda: not visible())
    want = ["GPU.*@*", "CPU.Usage.Total", "Storage.Temperature@*"]; t = time.perf_counter(); b.ask("watch", metrics=want, period_ms=500)
    got = until(lambda: sum(map(good, b.ask("watch", metrics=want, period_ms=500))) > 15, 8); rows = b.ask("watch", metrics=want, period_ms=500)
    ok("2. con el overlay oculto, el panel recibe lo que pide", got, f"{sum(map(good, rows))} de {len(rows)} lecturas válidas; primeras en {time.perf_counter() - t:.1f} s")
    ok("2. dispositivos con nombre", len(a.ask("devices")) >= 4 and all(d["name"] for d in a.ask("devices")))
    b.f.close(); stop = until(lambda: all(x["status"] != "valid" for (d, m), x in sensors().items() if m == "GPU.Usage.Total"), 8); ok("2. al cerrarse, deja de consultarse", stop)
    a.edit(put("visible", True)); until(visible); flat = rect(); time.sleep(1.5)
    ok("2. al reaparecer no enseña un recuadro vacío", flat[3] - flat[1] >= 40, f"alto {flat[3] - flat[1]}")
    # 3. Editor visual: mover y escalar, con lo permitido dado por el motor
    c = a.ask("config")["choices"]; x0 = rect(); a.edit(put("overlay.position", "bottom-right"), put("overlay.scale", 2.0)); t = time.perf_counter()
    moved = until(lambda: rect()[0] > x0[0] and rect()[1] > x0[1] and rect()[2] - rect()[0] > 1.5 * (x0[2] - x0[0]))
    ok("3. el editor mueve y escala el overlay al momento", moved, f"{(time.perf_counter() - t) * 1e3:.0f} ms, {x0} → {rect()}, {a.error}"); ok("3. conoce posiciones y límites", len(c["overlay.position"]) == 8 and c["limits"]["overlay.scale"] == [0.5, 4.0])
    # 4. Perfiles
    a.edit({"op": "add", "profile": "Prueba", "exe": "no-existe-hwo.exe"}, put("overlay.opacity", 0.5, "Prueba")); o = [a.option(k, 1) for k in ("overlay.opacity", "overlay.scale", "refresh.gpu")]
    ok("4. crea un perfil y ve qué es propio y qué hereda", [x["from"] for x in o] == ["own", "own" if o[1]["from"] == "own" else "global", "default"] and o[0]["value"] == 0.5 and o[1]["value"] == 2.0)
    a.edit({"op": "unset", "profile": "Prueba", "key": "overlay.opacity"}); back = a.option("overlay.opacity", 1)["from"]; a.edit({"op": "remove", "profile": "Prueba"}); ok("4. deshace y borra", back != "own" and len(a.ask("config")["profiles"]) == 1)
    # 5. Selector de métricas
    m = [x["metric"] for x in a.ask("sensors") if x["status"] != "not_supported"]; a.edit(put("pages", [{"name": "Mía", "metrics": ["CPU.Usage.Total", "Memory.Used"]}, {"name": "Otra", "metrics": ["GPU.Power"]}]))
    rows = until(lambda: (d := a.ask("data")["rows"]) and d[0]["request"] == "CPU.Usage.Total" and good(d[0]) and d); ok("5. elige métricas de una lista y se muestran en su orden", rows and rows[1]["request"] == "Memory.Used", f"{len(set(m))} disponibles")
    # 6. Teclas
    ok("6. rechaza una tecla repetida y explica por qué", a.edit(put("hotkeys.next_page", "F13"), check=True) is None and "F13" in a.error, a.error)
    a.edit(put("hotkeys.toggle_overlay", "F14"), put("hotkeys.next_page", "F13")); keys = until(lambda: {h["action"]: h for h in a.ask("state")["hotkeys"]}["next_page"]["chord"] == "F13")
    h7.press(13); ok("6. intercambia dos y funcionan", keys and until(lambda: a.ask("state")["page"]["index"] == 1), "F13 cambia de página"); a.edit(put("hotkeys.next_page", ""))
    # 7. Fuentes
    f = {x["id"]: x for x in a.ask("providers")}; off = "nvidia-nvml" if f["nvidia-nvml"]["state"] == "active" else "windows-storage"; state = lambda i: {x["id"]: x for x in a.ask("providers")}[i]["state"]
    a.edit(put("disabled_sources", [off, "presentmon"])); ok("7. desactiva fuentes en marcha", until(lambda: state(off) == state("presentmon") == "disabled", 8) and all(x["provider"] != off for x in a.ask("sensors", all=True)), off)
    a.edit({"op": "unset", "profile": "Global", "key": "disabled_sources"}); ok("7. y las recupera", until(lambda: state(off) == state("presentmon") == "active", 15), [state(off), state("presentmon")])
    # 8 y 9. Gráficas y estadísticas
    each = "Performance.Frametime.Each"; ask = lambda: a.ask("watch", metrics=[each, "Performance.FPS"], period_ms=500); ask(); until(lambda: all(map(good, ask())), 10); time.sleep(6); fps = ask()[1]["sensor"]["value"]
    h = a.ask("history", device="app:target", metric=each, window_ms=4000); n = len(h["points"]); span = (h["points"][0][0] - h["points"][-1][0]) / 1000; real = (n - 1) / span
    same = [v for t, v in a.ask("history", device="app:target", metric="Performance.FPS", window_ms=4000)["points"]]; last, fps = fps, sum(same) / len(same)  # el mismo periodo
    ok("8. un punto por fotograma, en orden", abs(real / fps - 1) < .05 and all(x[0] >= y[0] for x, y in zip(h["points"], h["points"][1:])), f"{n} fotogramas en {span:.2f} s: {real:.1f} por segundo; FPS medidos {fps:.1f} (último {last:.1f})")
    mean = sum(v for _, v in h["points"]) / n; s = h["summary"]; ok("9. estadísticas del mismo periodo", abs(s["average"] / mean - 1) < .02 and s["min"] <= mean <= s["max"], f"media {s['average']:.2f} ms, mínimo {s['min']:.2f}, máximo {s['max']:.2f}")
    # 10. Aspecto: opciones que el motor no conoce
    a.edit(put("style.label.color", "#ff8800"), put("style.sombra", [1, 2.5])); st = until(lambda: a.ask("state").get("style")); ok("10. opciones de aspecto nuevas llegan sin tocar el motor", st == {"label.color": "#ff8800", "sombra": [1, 2.5]}, st); shown = visible(); r = a.ask("report"); ok("10. y el overlay sigue a la vista", shown, "" if shown else [r["overlay"], r.get("overlay_visibility")])
    ok("los comentarios del archivo siguen ahí", "# mío" in open(CFG, encoding="utf8").read()); a.ask("quit")
    ok("1. la aplicación cierra el motor y el overlay", until(lambda: p.poll() is not None, 8) and p.returncode == 0 and until(lambda: not window()))
    ok("la ventana activa no ha cambiado por esta prueba", h7.owner(U.GetForegroundWindow()) not in (g.pid, p.pid))
finally:
    for x in (p, g): x and x.poll() is None and x.kill()
print("TODO BIEN" if not h7.bad else f"{h7.bad} FALLOS"); sys.exit(h7.bad)
