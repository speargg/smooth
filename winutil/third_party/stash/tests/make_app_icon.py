"""Turns one SVG into the app's icon files. Usage: make_app_icon.py <icon.svg> <folder to write to>
Writes icon.png (256), icon.ico (16 24 32 48 64 128 256) and tray.ico (16 20 24 32 40 48 64), each size drawn on its own so edges stay sharp.
In the SVG, id="tile" is the dark square behind and id="mark" the picture. tray.ico leaves the tile out and lets the mark fill the space."""
import io, re, struct, subprocess, sys
from PIL import Image

def draw(svg, size):
    png = subprocess.run(["rsvg-convert", "-w", str(size), "-h", str(size)], input=svg.encode(), capture_output=True, check=True).stdout
    return Image.open(io.BytesIO(png)).convert("RGBA")

def without_tile(svg):
    svg = re.sub(r'\s*<rect id="tile"[^>]*/>', "", svg)
    box = draw(svg, 640).getchannel("A").point(lambda v: 255 if v > 8 else 0).getbbox()  # ten dots to a unit
    side = max(box[2] - box[0], box[3] - box[1]) / 10 * 16 / 15  # half a dot of room at 16
    x, y = (box[0] + box[2]) / 20 - side / 2, (box[1] + box[3]) / 20 - side / 2
    return re.sub(r'viewBox="[^"]*"', f'viewBox="{x:.2f} {y:.2f} {side:.2f} {side:.2f}"', svg, count=1)

def small(svg):
    """At small sizes the mark takes up more of the tile."""
    return svg.replace('id="mark"', 'id="mark" transform="translate(-6.4 -6.4) scale(1.2)"')

def ico(svg, sizes, path):
    """Written by hand, as Pillow would shrink one picture for every size."""
    pictures = []
    for size in sizes:
        f = io.BytesIO(); draw(small(svg) if 'id="tile"' in svg and size <= 32 else svg, size).save(f, "PNG", optimize=True); pictures.append(f.getvalue())
    at = 6 + 16 * len(sizes); head = struct.pack("<HHH", 0, 1, len(sizes))
    for size, data in zip(sizes, pictures):
        head += struct.pack("<BBBBHHII", size % 256, size % 256, 0, 0, 1, 32, len(data), at); at += len(data)
    open(path, "wb").write(head + b"".join(pictures))

if __name__ == "__main__":
    svg, out = open(sys.argv[1], encoding="utf8").read(), sys.argv[2]
    draw(svg, 256).save(out + "/icon.png", optimize=True)
    ico(svg, [16, 24, 32, 48, 64, 128, 256], out + "/icon.ico")
    ico(without_tile(svg), [16, 20, 24, 32, 40, 48, 64], out + "/tray.ico")
