"""Lays the icon ideas in a folder out on one picture. Usage: icon_sheet.py <folder of svgs> <out.png>"""
import os, sys
from PIL import Image, ImageDraw, ImageFont
sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
from make_app_icon import draw, without_tile
here = os.path.dirname(os.path.abspath(__file__)); font = lambda s, w="Medium": ImageFont.truetype(f"{here}/../assets/Inter-{w}.otf", s)
files = sorted(f for f in os.listdir(sys.argv[1]) if f.endswith(".svg")); W, H = 372, 250
im = Image.new("RGB", (W * 3 + 56, H * 2 + 56), "#f3f3f5"); d = ImageDraw.Draw(im)
for n, f in enumerate(files):
    svg = open(os.path.join(sys.argv[1], f)).read(); x, y = 40 + n % 3 * W, 36 + n // 3 * H
    letter, *words = f[:-4].split("-")
    d.text((x, y), letter.upper(), font=font(20, "SemiBold"), fill="#111114"); d.text((x + 24, y + 3), " ".join(words).capitalize(), font=font(16), fill="#66666e")
    d.rounded_rectangle((x, y + 36, x + W - 24, y + 36 + 172), 14, fill="#26262b"); m = y + 36 + 86; at = x + 26
    for s, picture in ((128, svg), (32, without_tile(svg)), (16, without_tile(svg))):  # the small two as they sit on the taskbar
        i = draw(picture, s); im.paste(i, (at, m - s // 2), i); at += s + 40
im.save(sys.argv[2])
