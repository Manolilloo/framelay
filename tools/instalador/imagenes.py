"""Dibuja las dos imágenes del instalador con el icono y la letra de Framelay.
Uso, desde la carpeta del proyecto y con Pillow: python tools/instalador/imagenes.py"""
import glob
from PIL import Image, ImageDraw, ImageFont

icon = Image.open("diseno/marca/icono.png").convert("RGBA")
font = ImageFont.truetype(sorted(glob.glob("crates/osd/fonts/*.[to]tf"))[0], 58)
side = Image.new("RGBA", (492, 942), "#0b0c0f")
big = icon.resize((240, 240), Image.LANCZOS); side.alpha_composite(big, (126, 300))
d = ImageDraw.Draw(side); d.text((246, 610), "Framelay", font=font, fill="#f4f4f5", anchor="mm")
side.convert("RGB").save("tools/instalador/lateral.png", optimize=True)
small = Image.new("RGBA", (174, 174)); small.alpha_composite(icon.resize((132, 132), Image.LANCZOS), (21, 21))
small.save("tools/instalador/pequena.png", optimize=True)
