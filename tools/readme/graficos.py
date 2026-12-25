"""Hace los gráficos animados del README (docs/img/*.svg). Uso, desde la carpeta del proyecto: python tools/readme/graficos.py
Son SVG sueltos: animación en CSS, letra incrustada y versión quieta para quien pide menos movimiento."""
import os, random, sys
sys.dont_write_bytecode = True; sys.path[:0] = ["tools", "tools/readme"]
import icono, letra
FONT = "crates/osd/fonts/Geist.ttf"; OUT = "docs/img"
INK, DIM, BG, LINE = "#f6f7f9", "#9aa0ad", "#08090b", "#23262d"
EASE = "cubic-bezier(.23,1,.32,1)"

def save(name, w, h, alt, css, body):
    import re, html
    chars = "".join(sorted(set(html.unescape("".join(re.findall(r">([^<]*)<", body))))))
    text = f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {w} {h}" role="img" aria-label="{alt}">
<style>@font-face{{font-family:G;font-weight:100 900;src:url(data:font/woff;base64,{letra.recorta(FONT, chars)}) format("woff")}}
text{{font-family:G,"Segoe UI",sans-serif;fill:{INK};font-weight:500}}.d{{fill:{DIM}}}.n{{font-weight:600;font-variant-numeric:tabular-nums}}
{css}
@media (prefers-reduced-motion:reduce){{*{{animation:none!important}}}}</style>
<defs><linearGradient id="o" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#ff8a24"/><stop offset="1" stop-color="#ff5216"/></linearGradient>
<radialGradient id="sky" cx=".72" cy="0" r=".9"><stop stop-color="#1a1f2a"/><stop offset="1" stop-color="{BG}"/></radialGradient><clipPath id="r"><rect width="{w}" height="{h}" rx="28"/></clipPath></defs>
<g clip-path="url(#r)"><rect width="{w}" height="{h}" fill="url(#sky)"/>
{body}</g></svg>
'''
    open(f"{OUT}/{name}.svg", "w", encoding="utf8", newline="\n").write(text); print(name, len(text) // 1024, "KB")

def portada():
    k, tx, ty = .43, 742, -8; p = [(x, y) for x, y in ((icono.X(a), icono.Y(b)) for a, b in icono.PULSE)]
    start = -tx / k - 60; d = f"M{start:.0f} {p[0][1]} L" + " L".join(f"{x} {y}" for x, y in p[1:])
    css = f'''.p{{stroke-dasharray:1 1;animation:p 9s infinite}}@keyframes p{{0%{{stroke-dashoffset:1;animation-timing-function:cubic-bezier(.6,0,.2,1)}}13%,93%{{stroke-dashoffset:0;animation-timing-function:cubic-bezier(.6,0,.8,.4)}}100%{{stroke-dashoffset:-1}}}}
.b{{transform-origin:800px 540px;animation:b 9s infinite}}@keyframes b{{0%,12.6%{{opacity:0;transform:scale(.92)}}13%{{opacity:1;transform:scale(1.07)}}13.8%{{opacity:.35}}14.4%{{opacity:1}}15.2%{{opacity:.6}}17%,93%{{opacity:1;transform:none}}96%,100%{{opacity:0;transform:none}}}}
.g{{opacity:.8;animation:g 9s infinite}}@keyframes g{{0%,12.6%{{opacity:0}}13.2%{{opacity:1}}20%{{opacity:.8}}45%{{opacity:.55}}70%{{opacity:.85}}93%{{opacity:.7}}96%,100%{{opacity:0}}}}
.f{{opacity:0;animation:f 9s infinite}}@keyframes f{{0%,12.6%{{opacity:0}}13%{{opacity:.55}}19%,100%{{opacity:0}}}}'''
    save("portada", 1280, 560, "Framelay: monitor de hardware y overlay para Windows", css, f'''<defs><filter id="blur" x="-100%" y="-60%" width="300%" height="220%"><feGaussianBlur stdDeviation="46"/></filter><radialGradient id="flash" cx=".87" cy=".4" r=".7"><stop stop-color="#ff6a2a"/><stop offset="1" stop-color="#ff6a2a" stop-opacity="0"/></radialGradient></defs>
<rect class="f" width="1280" height="560" fill="url(#flash)"/>
<g transform="translate({tx} {ty}) scale({k})"><path class="g" d="{icono.BOLT}" fill="#ff4a10" filter="url(#blur)"/><path class="p" pathLength="1" d="{d}" fill="none" stroke="{INK}" stroke-width="81" stroke-linejoin="round"/><path class="b" d="{icono.BOLT}" fill="url(#o)"/></g>
<text x="62" y="430" font-size="156" style="font-weight:650;letter-spacing:-.055em">Framelay</text>
<text x="70" y="508" font-size="36" class="d" style="letter-spacing:-.01em">Los FPS, los tirones y todo tu PC, encima del juego.</text>''')

def ritmo():
    random.seed(7); n, step = 80, 16; ms = [random.gauss(6.55, .35) for _ in range(n)]
    for i, v in ((23, 31), (24, 12), (61, 27)): ms[i] = v
    media = round(1000 / (sum(ms) / n)); low = round(1000 / max(ms)); base, scale = 372, 6.4
    bars = "".join(f'<rect x="{i * step + 3}" y="{base - v * scale:.0f}" width="10" height="{v * scale:.0f}" rx="3"' + (' fill="url(#o)"/>' if v > 6.55 * 1.8 else "/>") for i, v in enumerate(ms))
    css = f'''.s{{animation:s 18s linear infinite}}@keyframes s{{to{{transform:translateX(-{n * step}px)}}}}'''
    save("ritmo", 1280, 400, f"Una barra por fotograma. La media dice {media} FPS, pero dos fotogramas largos son dos tirones.", css, f'''<defs><linearGradient id="e"><stop stop-color="#000"/><stop offset=".1" stop-color="#fff"/><stop offset=".9" stop-color="#fff"/><stop offset="1" stop-color="#000"/></linearGradient><mask id="m" maskUnits="userSpaceOnUse" x="0" y="0" width="1280" height="400"><rect width="1280" height="400" fill="url(#e)"/></mask></defs>
<g mask="url(#m)"><g class="s" fill="#8b91a0">{bars}<g transform="translate({n * step})">{bars}</g></g></g>
<text x="64" y="118" font-size="92" class="n" style="letter-spacing:-.05em">{media}</text><text x="236" y="76" font-size="24">FPS de media</text><text x="236" y="112" font-size="24" class="d">Parece perfecto</text>
<text x="830" y="118" font-size="92" class="n" style="letter-spacing:-.05em">{low}</text><text x="952" y="76" font-size="24">FPS en el peor momento</text><text x="952" y="112" font-size="24" class="d">Y eso es lo que notas</text>''')

def coste():
    rows = (("Overlay, diseño Completo", 1.0, "13 MB"), ("Motor, midiendo un juego", 1.4, "36 MB"), ("Icono junto al reloj", 0, "2,4 MB"), ("Ventana abierta en Inicio", 3.3, "68 MB")); x, w = 470, 470
    css = f".w{{transform-box:fill-box;transform-origin:left;animation:w 1.2s {EASE} both}}@keyframes w{{0%{{transform:scaleX(0)}}100%{{transform:none}}}}" + "".join(f".w{i}{{animation-delay:{.3 + i * .06:.2f}s}}" for i in range(4))
    body = f'<text x="{x}" y="62" font-size="24" class="d">Un núcleo del procesador, entero</text><text x="1216" y="62" font-size="24" class="d" text-anchor="end">Memoria</text>'
    for i, (name, v, mb) in enumerate(rows):
        y = 124 + i * 64; pct = f"{v:g}".replace(".", ",") + " %"
        body += f'<text x="64" y="{y}" font-size="31">{name}</text><rect x="{x}" y="{y - 15}" width="{w}" height="12" rx="6" fill="{LINE}"/>' + (f'<rect class="w w{i}" x="{x}" y="{y - 15}" width="{w * v / 100:.1f}" height="12" rx="3" fill="url(#o)"/>' if v else "")
        body += f'<text x="{x + w + 104}" y="{y}" font-size="31" class="n" text-anchor="end">{pct}</text><text x="1216" y="{y}" font-size="31" class="n" text-anchor="end">{mb}</text>'
    save("consumo", 1280, 364, "Consumo medido: overlay 1,0 % de un núcleo y 13 MB; motor 1,4 % y 36 MB; icono 0 % y 2,4 MB; ventana 3,3 % y 68 MB", css, body)

def piezas():
    left = ("Windows", "NVIDIA · NVML", "AMD · ADLX", "Intel · IGCL", "PresentMon"); css = '''.q{offset-rotate:0deg;animation:q 3.2s linear infinite}@keyframes q{0%{offset-distance:0%;opacity:0}12%,88%{opacity:1}100%{offset-distance:100%;opacity:0}}
@media (prefers-reduced-motion:reduce){.q{display:none}}'''
    box = lambda x, y, w, h, t, s="", f="#101319": f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="16" fill="{f}" stroke="{LINE}" stroke-width="1.5"/><text x="{x + 24}" y="{y + (h / 2 + 8 if not s else 44)}" font-size="{25 if not s else 29}">{t}</text>' + (f'<text x="{x + 24}" y="{y + 78}" font-size="22" class="d">{s}</text>' if s else "")
    wires, dots, boxes = "", "", ""
    for i, t in enumerate(left):
        y = 46 + i * 68; c = y + 26; d = f"M304 {c} C392 {c} 392 208 480 208"; boxes += box(64, y, 240, 52, t)
        wires += f'<path d="{d}"/>'; dots += f'<circle class="q" r="5" style="offset-path:path(\'{d}\');animation-delay:-{i * .67:.2f}s"/>'
    for i, (t, s) in enumerate((("El overlay", "Se dibuja sobre el juego"), ("La ventana", "Aquí se configura todo"))):
        y = 72 + i * 168; c = y + 52; d = f"M806 208 C876 208 832 {c} 902 {c}"; boxes += box(902, y, 314, 104, t, s); wires += f'<path d="{d}"/>'
        for j in range(2): dots += f'<circle class="q" r="5" style="offset-path:path(\'{d}\');animation-delay:-{i * .8 + j * 1.6:.2f}s"/>'
    boxes += box(480, 156, 326, 104, "El motor", "Mide y elige la mejor fuente")
    save("piezas", 1280, 416, "Las fuentes de datos llegan al motor, y el motor las reparte por una API local al overlay y a la ventana", css, f'<g fill="none" stroke="#343945" stroke-width="2">{wires}</g><g fill="#ff6a45">{dots}</g>{boxes}<text x="643" y="302" font-size="22" class="d" text-anchor="middle">API local, sin red</text>')

if __name__ == "__main__":
    os.makedirs(OUT, exist_ok=True); portada(); ritmo(); coste(); piezas()
