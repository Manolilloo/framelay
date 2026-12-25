"""Contrasta las lecturas con cargas de tamaño conocido y con otras fuentes (~60 s). Sin foco, sin administrador y sin salir a la red.
Uso: python -I -X utf8 h14.py <framelay-cli.exe>. Escribe y borra unos 600 MB en target/out/h14."""
import json, os, re, socket, statistics as st, subprocess as sp, sys, tempfile, threading, time

NW = 0x08000000; motor = os.path.abspath(sys.argv[1]); load = os.path.dirname(motor) + "/examples/carga.exe"; D = os.path.abspath("target/out/h14"); os.makedirs(D, exist_ok=True); bad = 0
def ok(what, good, extra=""):
    global bad; bad += not good; print("OK " if good else "MAL", what, extra, flush=True)
def near(what, got, want, pct, unit=""): ok(what, want and abs(got / want - 1) <= pct / 100, f"{got:.1f} frente a {want:.1f} {unit} ({(got / want - 1) * 100:+.2f} %)")
def ps(c): return json.loads(sp.run(["powershell", "-NoProfile", "-Command", f"[Console]::OutputEncoding=[Text.Encoding]::UTF8; ConvertTo-Json @({c})"], capture_output=True, encoding="utf8", creationflags=NW).stdout or "[]")

inv = json.loads(sp.run([motor, "json", "--seconds", "3"], capture_output=True, encoding="utf8", creationflags=NW).stdout); dev = {}
for d in inv["devices"]: dev.setdefault(d["category"], []).append(d | {"p": dict(d["properties"])})
# 1. Inventario frente a WMI
c = ps("Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores,NumberOfLogicalProcessors,MaxClockSpeed")[0]; p = dev["cpu"][0]["p"]
ok("procesador, núcleos e hilos", c["Name"].strip() == dev["cpu"][0]["name"].strip() and [int(p["Núcleos físicos"].split()[0]), int(p["Hilos"])] == [c["NumberOfCores"], c["NumberOfLogicalProcessors"]], dev["cpu"][0]["name"])
m = ps("Get-CimInstance Win32_PhysicalMemory | Select-Object Capacity,ConfiguredClockSpeed,PartNumber"); mine = [v for k, v in dev["memory"][0]["properties"][1:]]
ok("módulos de memoria", len(m) == len(mine) and all(f"{x['Capacity'] >> 30} GiB a {x['ConfiguredClockSpeed']} MT/s" in y and x["PartNumber"].strip() in y for x, y in zip(m, mine)), mine)
ok("sin textos de relleno de la BIOS", not re.search("Unknown|To Be Filled|Default string", json.dumps(inv["devices"]), re.I))
g = ps("Get-CimInstance Win32_VideoController | Where-Object PNPDeviceID -like 'PCI*' | Select-Object -Expand Name"); ok("gráficas", sorted(g) == sorted(x["name"] for x in dev["gpu"]), g)
k = ps("Get-PhysicalDisk | Select-Object -Expand FriendlyName"); ok("discos", sorted(k) == sorted(x["name"] for x in dev["storage"]), k)
b = ps("Get-CimInstance Win32_BaseBoard | Select-Object -Expand Product")[0]; ok("placa", b == dev["board"][0]["name"], b)

# 2. Todo lo demás, mientras se registra una lectura por segundo
log = tempfile.TemporaryFile(); start = time.time()
rec = sp.Popen([motor, "record", "--seconds", "52", "--only", "windows-cpu,windows-system,windows-storage,windows-network,nvidia-nvml,amd-adlx,windows-d3dkmt"], stdout=log, creationflags=NW)
def rows(a, b):
    log.seek(0); return [r for r in map(json.loads, log.read().decode("utf8").splitlines()) if a <= r["unix"] <= b]
def mean(key, a, b): v = [r[key] for r in rows(a, b) if key in r]; return st.mean(v) if v else float("nan")
time.sleep(3); spans = {}; mhz = {}
def cpu():
    for t in (4, 11):
        a = time.time(); mhz[t] = float(sp.run([load, "cpu", str(t), "8"], capture_output=True, text=True, creationflags=NW).stdout); spans["cpu", t] = (a + 2.5, time.time() - .3)
    for t in (4, 11): a = time.time(); sp.run([load, "calor", str(t), "6"], check=True, creationflags=NW); spans["calor", t] = (a + 2.5, time.time() - .3)
RATE, SECS = 50, 7; letter = os.path.splitdrive(D)[0]; disk = next(x for x in dev["storage"] if letter in x["p"]["Unidades"].split())
# Contador acumulado de Windows, con su hora: incluye lo que hagan otros programas
counter = sp.Popen(["powershell", "-NoProfile", "-Command", f"for(;;) {{ Get-CimInstance Win32_PerfRawData_PerfDisk_PhysicalDisk | Where-Object Name -match ' {letter}( |$)' | ForEach-Object {{ '{{0}} {{1}} {{2}}' -f $_.Timestamp_Sys100NS,$_.DiskWriteBytesPersec,$_.DiskReadBytesPersec }}; Start-Sleep -Milliseconds 250 }}"], stdout=sp.PIPE, text=True, creationflags=NW)
def disco():
    a = time.time(); sp.run([load, "disco", D + "/bloque.bin", str(RATE), str(SECS)], check=True, creationflags=NW); spans["w"] = (a + .5, a + SECS - .2); spans["r"] = (a + SECS + .5, time.time() - .2)
# Red: difusión en una red virtual que no sale del equipo, si hay alguna
lan = next((x for x in dev["network"] if "VMnet1" in x["name"] or "Default Switch" in x["name"]), None); PACKET, EACH = 1400, 1500
def red():
    ip = ps(f"Get-NetIPAddress -AddressFamily IPv4 -InterfaceAlias '{lan['name']}' | Select-Object IPAddress,PrefixLength")[0]; import ipaddress
    to = str(ipaddress.ip_interface(f"{ip['IPAddress']}/{ip['PrefixLength']}").network.broadcast_address); s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM); s.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1); s.bind((ip["IPAddress"], 0)); a = time.time()
    for i in range(EACH * 7):
        s.sendto(b"x" * PACKET, (to, 9))
        if i % 50 == 49: time.sleep(max(0, a + (i + 1) / EACH - time.time()))
    spans["net"] = (a + 2.2, time.time() - .3)
def ram():
    a = time.time() + .5; x = bytearray(b"\1") * (2 << 30); spans["ram"] = (time.time() + 1.5, time.time() + 5); time.sleep(5.2); del x; time.sleep(3.5)
smi = sp.Popen(["nvidia-smi", "--query-gpu=temperature.gpu,power.draw,clocks.mem,memory.used,memory.total,pci.bus_id", "--format=csv,noheader,nounits", "-lms", "500"], stdout=sp.PIPE, text=True, creationflags=NW) if any(x["vendor"] == "NVIDIA" for x in dev["gpu"]) else None; t_smi = time.time()
one = threading.Thread(target=cpu); one.start(); disco(); lan and red(); one.join(); ram(); end = time.time(); smi and smi.terminate(); rec.wait()
C = "cpu:0/CPU."
for t in (4, 11):
    s = spans["cpu", t]; u = [mean(f"{C}Usage.Thread.{i}", *s) for i in range(int(p["Hilos"]))]; ok(f"CPU: la carga en el hilo {t} aparece en el hilo {t}", u[t] > 97 and u.index(max(u)) == t, f"{u[t]:.1f} %; media de los demás {(sum(u) - u[t]) / (len(u) - 1):.1f} %")
    near(f"CPU: frecuencia del hilo {t}, contando ciclos", mean(f"{C}Clock.Thread.{t}", *s), mhz[t], 1.5, "MHz")
    s = spans["calor", t]; w = [mean(f"{C}Power.Core.{i}", *s) for i in range(int(p["Núcleos físicos"].split()[0]))]
    if w[0] == w[0]: ok(f"CPU: quien más gasta es el núcleo cargado ({t // 2})", w.index(max(w)) == t // 2, f"{w[t // 2]:.1f} W, el siguiente {sorted(w)[-2]:.1f} W; paquete {mean(C + 'Power.Package', *s):.1f} W, núcleos {sum(mean(f'{C}Power.Core.{i}', *s) for i in range(len(w))):.1f} W")
counter.terminate(); seen = [[int(x) for x in l.split()] for l in counter.communicate()[0].splitlines() if l.count(" ") == 2]; seen = [((t / 1e7 - 11644473600), w, r) for t, w, r in seen]
for n, m_, k in (("w", "Write", 1), ("r", "Read", 2)):
    s = spans[n]; what = f"disco {letter} {'escritura' if n == 'w' else 'lectura'}"; mine = rows(s[0] + 1, s[1]); a, b = (min(seen, key=lambda x: abs(x[0] - t)) for t in (mine[0]["unix"] - 1, mine[-1]["unix"]))
    got = st.mean(r[f"{disk['id']}/Storage.{m_}"] for r in mine) / 2**20; near(what + " frente al contador de Windows", got, (b[k] - a[k]) / (b[0] - a[0]) / 2**20, 12, "MiB/s"); ok(what + f": están los {RATE} MiB/s de la carga", got > RATE * .95, f"{got:.1f}")
if lan: near(f"red: subida por {lan['name']}", mean(f"{lan['id']}/Network.Upload", *spans["net"]) / 1e6, EACH * (PACKET + 42) / 1e6, 3, "MB/s")
U = lambda a, b: mean("ram:0/Memory.Used", spans["ram"][0] + a, spans["ram"][0] + b); near("RAM: 2 GiB reservados y soltados", (U(0, 2) - U(-4, -2) + U(1.5, 3.4) - U(4.6, 6.8)) / 2 / 2**20, 2048, 12, "MiB")
if smi:
    q = [l.split(", ") for l in smi.communicate()[0].splitlines() if l.count(",") == 5]; nv = next(x["id"] for x in dev["gpu"] if x["vendor"] == "NVIDIA"); G = lambda k: mean(f"{nv}/GPU.{k}", t_smi + 1, end); S = lambda i: st.mean(float(x[i]) for x in q)
    near("GPU: temperatura", G("Temperature.Core"), S(0), 3, "°C"); near("GPU: consumo", G("Power"), S(1), 8, "W"); near("GPU: VRAM usada", G("Memory.Used") / 2**20, S(3), 3, "MiB"); near("GPU: VRAM total", G("Memory.Total") / 2**20, S(4), .1, "MiB")
last = rows(start, end)[-1]; T = [(x["name"], last.get(x["id"] + "/Storage.Temperature")) for x in dev["storage"]]
rel = ps("Get-PhysicalDisk | ForEach-Object { $n=$_.FriendlyName; $r=$_ | Get-StorageReliabilityCounter -ErrorAction SilentlyContinue; if ($r) { @{n=$n;t=$r.Temperature;w=$r.Wear} } }")
if rel: ok("temperatura de los discos frente a Windows", all(abs(dict(T)[x["n"]] - x["t"]) <= 2 for x in rel), [T, rel])
else: print("--  temperatura de los discos: Windows pide administrador para dar la suya; sin contrastar", T)
print("TODO BIEN" if not bad else f"{bad} FALLOS"); sys.exit(bad)
