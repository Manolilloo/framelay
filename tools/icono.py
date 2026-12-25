"""Dibuja el icono: SVG en diseno/marca y crates/app/icono.ico. Necesita Chrome o Edge y Pillow.
Uso, desde la carpeta del proyecto: python tools/icono.py"""
import io, os, subprocess as sp, tempfile
from PIL import Image

# Coordenadas de la imagen aprobada (ventana de 934×899), llevadas a un cuadrado de 1024
X = lambda x: round((x - 29) / 934 * 1024, 1); Y = lambda y: round((y - 33) / 899 * 1024, 1)
def path(points, close=False): return "M" + " L".join(f"{X(x)} {Y(y)}" for x, y in points) + ("Z" if close else "")
PULSE = [(20, 499), (296, 499), (338, 570), (485, 254), (572, 693), (650, 512)]
BOLT = f"M{X(862)} {Y(170)} L{X(797)} {Y(421)} L{X(963)} {Y(419)} Q{X(850)} {Y(540)} {X(770)} {Y(662)} T{X(652)} {Y(830)} L{X(738)} {Y(514)} L{X(690)} {Y(514)} L{X(680)} {Y(534)} L{X(610)} {Y(511)} Q{X(690)} {Y(395)} {X(862)} {Y(170)}Z"
# A 16-24 px: menos quiebros, trazo más grueso y sin brillo
SMALL_PULSE = "M-20 560 H250 L430 250 L575 800 L640 640"; SMALL_BOLT = "M900 90 L800 420 H1010 L640 960 L740 590 H560Z"
def svg(small=False):
    line = SMALL_PULSE if small else path(PULSE); bolt = SMALL_BOLT if small else BOLT
    glow = "" if small else f'<path d="{bolt}" fill="#ff4a10" filter="url(#b)" opacity=".9"/>'
    return f'''<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024" role="img" aria-label="hw-overlay">
<defs><linearGradient id="g" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#ff8a24"/><stop offset="1" stop-color="#ff5216"/></linearGradient>
<linearGradient id="f" x1="0" y1="0" x2="0" y2="1"><stop stop-color="#15181f"/><stop offset=".55" stop-color="#08090b"/></linearGradient>
<filter id="b" x="-60%" y="-40%" width="220%" height="180%"><feGaussianBlur stdDeviation="34"/></filter><clipPath id="c"><rect width="1024" height="1024" rx="224"/></clipPath></defs>
<g clip-path="url(#c)"><rect width="1024" height="1024" fill="url(#f)"/>{glow}
<path d="{line}" fill="none" stroke="#f6f7f9" stroke-width="{118 if small else 81}" stroke-linejoin="round"/><path d="{bolt}" fill="url(#g)"/></g>
<rect x="6" y="6" width="1012" height="1012" rx="218" fill="none" stroke="#fff" stroke-opacity=".16" stroke-width="{0 if small else 12}"/></svg>
'''
CHROME = next(p for p in (r"C:\Program Files\Google\Chrome\Application\chrome.exe", r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe") if os.path.isfile(p))
def render(text, px):
    with tempfile.TemporaryDirectory(ignore_cleanup_errors=True) as d:
        open(d + "/i.html", "w", encoding="utf8").write(f"<style>*{{margin:0}}svg{{display:block;width:{px}px;height:{px}px}}</style>{text}")
        sp.run([CHROME, "--headless=new", "--disable-gpu", f"--user-data-dir={d}/p", "--default-background-color=00000000", "--hide-scrollbars", f"--window-size={px},{px}", f"--screenshot={d}/o.png", "file:///" + (d + "/i.html").replace("\\", "/")], check=True, capture_output=True)
        return Image.open(io.BytesIO(open(d + "/o.png", "rb").read())).convert("RGBA").crop((0, 0, px, px))
if __name__ == "__main__":
    for name, small in (("icono", False), ("icono-pequeno", True)): open(f"diseno/marca/{name}.svg", "w", encoding="utf8", newline="\n").write(svg(small))
    big, little = render(svg(), 1024), render(svg(True), 1024); big.save("diseno/marca/icono.png")
    ims = [(little if s <= 24 else big).resize((s, s), Image.LANCZOS) for s in (16, 20, 24, 32, 40, 48, 64, 128, 256)]
    ims[-1].save("crates/app/icono.ico", format="ICO", sizes=[i.size for i in ims], append_images=ims[:-1]); print("icono.ico", os.path.getsize("crates/app/icono.ico"), "bytes")
