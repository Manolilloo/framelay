"""Escribe LICENCIAS-DE-TERCEROS.txt con las licencias de lo que llevan dentro los programas.
Uso, desde la carpeta del proyecto y con Cargo en el PATH: python -I -X utf8 tools/licencias.py
Falla si aparece una licencia que nadie ha revisado."""
import glob, json, os, re, subprocess as sp, sys

OK = {"MIT", "Apache-2.0", "Unicode-3.0", "Unlicense", "ISC", "MPL-2.0"}
LINE = "=" * 78
meta = json.loads(sp.run(["cargo", "metadata", "--format-version", "1", "--offline", "--locked", "--filter-platform", "x86_64-pc-windows-msvc"], capture_output=True, check=True).stdout)
packages = {p["id"]: p for p in meta["packages"]}; nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
# Lo que se enlaza de verdad: sin dependencias de pruebas ni las que solo se usan al compilar
seen, todo = set(), [i for i, p in packages.items() if p["name"] in ("framelay-cli", "framelay-overlay", "framelay-app")]
while todo:
    i = todo.pop()
    if i in seen: continue
    seen.add(i); todo += [d["pkg"] for d in nodes[i]["deps"] if any(k["kind"] is None for k in d["dep_kinds"])]
rust = sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: p["name"])
texts, out, bad = {}, [], []
for p in rust:
    terms = set(re.findall(r"[A-Za-z][\w.+-]*", p["license"])) - {"OR", "AND"}
    if not terms <= OK: bad.append((p["name"], p["license"]))
    d = os.path.dirname(p["manifest_path"]); files = [f for f in sorted(os.listdir(d)) if f.upper().startswith(("LICEN", "COPYING", "UNLICENSE", "NOTICE"))]
    # Con varias a elegir basta la MIT, que es la más corta
    mit = [f for f in files if "MIT" in f.upper()]; files = (mit + [f for f in files if "UNICODE" in f.upper()]) if mit else files
    if not files: bad.append((p["name"], "sin texto de licencia"))
    for f in files:
        t = open(os.path.join(d, f), encoding="utf8", errors="replace").read().strip().replace("\r\n", "\n"); texts.setdefault(t, []).append(f"{p['name']} {p['version']}")
    out.append(f"  {p['name']} {p['version']}  ({p['license']})  {p['repository'] or ''}")
lock = json.load(open("helper/packages.lock.json"))["dependencies"]; net = []
shipped = {os.path.basename(f)[:-4].lower() for f in glob.glob("target/helper/bin/Release/**/*.dll", recursive=True)}
for name, v in sorted({n: v["resolved"] for d in lock.values() for n, v in d.items()}.items()):
    if name.lower() not in shipped: continue
    d = f".toolchains/nuget/{name.lower()}/{v}"; spec = open(glob.glob(d + "/*.nuspec")[0], encoding="utf-8-sig").read()
    m = re.search(r'<license type="expression">([^<]+)', spec); url = re.search(r"<(?:projectUrl|repository[^>]*url=\")[>]?([^<\"]+)", spec); lic = m[1] if m else None
    if not lic:
        # Mono solo da un enlace a su licencia: el texto está guardado en el proyecto
        t = open(next(f for f in (d + "/LICENSE.txt", f"third_party/licencias/{name}.txt") if os.path.isfile(f)), encoding="utf8", errors="replace").read()
        lic = "Apache-2.0" if "Apache License, Version 2.0" in t else "MIT" if name.startswith("Mono.") and "MIT" in t else "?"
        texts.setdefault(t.strip().replace("\r\n", "\n"), []).append(f"{name} {v}")
    if lic not in OK: bad.append((name, lic))
    net.append(f"  {name} {v}  ({lic})  {url[1] if url else ''}")
if bad: sys.exit(f"Sin revisar: {bad}")
pm = open("third_party/presentmon/LICENSE.txt", encoding="utf8", errors="replace").read().strip().replace("\r\n", "\n"); texts.setdefault(pm, []).append("PresentMon 2.6.1")
geist = open("crates/osd/fonts/OFL.txt", encoding="utf8").read().strip().replace("\r\n", "\n"); texts.setdefault(geist, []).append("Letra Geist")
rustc = next(iter(glob.glob(".toolchains/rust/share/doc/rust*/LICENSE-MIT") + glob.glob(".toolchains/rust/**/LICENSE-MIT", recursive=True)), None)
if rustc: texts.setdefault(open(rustc, encoding="utf8").read().strip().replace("\r\n", "\n"), []).append("Biblioteca estándar de Rust")
body = ["LICENCIAS DE TERCEROS", "", "Archivo generado por tools/licencias.py. No editar a mano.", "",
        "framelay-cli.exe, framelay-overlay.exe y Framelay.exe incluyen:", *out, "  Biblioteca estándar de Rust  (MIT OR Apache-2.0)  https://github.com/rust-lang/rust",
        "  Biblioteca de ejecución de Visual C++, de Microsoft (código redistribuible de Visual Studio)",
        "  Letra Geist, sin modificar, en framelay-overlay.exe y Framelay.exe  (OFL-1.1)  https://github.com/vercel/geist-font", "",
        "Programa aparte, sin modificar:", "  PresentMon 2.6.1, de Intel  (MIT)  https://github.com/GameTechDev/PresentMon", "",
        "El auxiliar opcional framelay-sensors.exe se acompaña de estas bibliotecas, sin modificar:", *net,
        "  El código de las que usan MPL-2.0 está en las direcciones indicadas. Texto: https://www.mozilla.org/MPL/2.0/",
        "  LibreHardwareMonitorLib contiene módulos de PawnIO (LGPL-2.1 o posterior): https://github.com/namazso/PawnIO.Modules", ""]
for t, who in sorted(texts.items(), key=lambda x: x[1][0].lower()): body += [LINE, "Se aplica a: " + ", ".join(sorted(set(who), key=str.lower)), LINE, "", t, ""]
open("LICENCIAS-DE-TERCEROS.txt", "w", encoding="utf8", newline="\n").write("\n".join(body)); print(len(rust), "de Rust,", len(net), "de .NET,", len(texts), "textos distintos")
