"""Makes logos with black or very dark parts easy to see on near-black. Which ones, and how, is kept by hand in tests/logo_names.txt:
  lighten: dark shapes turn light; a dark colour keeps its hue. Whatever shows well already stays as it is.
  brighten: all of it gets one step lighter.
  tile: a white tile under it, for drawings and fine lines that need their black.
make_icons.py does this as it packs them. To do it to the packed ones, just once: light_logos.py [<before and after picture.png>]"""
import colorsys, io, os, sys
import numpy as np
from PIL import Image, ImageDraw
CARD = np.array([0x20, 0x23, 0x25]) / 255  # what they're drawn on
here = os.path.dirname(os.path.abspath(__file__))
def brightness(c):
    return np.where(c <= .04045, c / 12.92, ((c + .055) / 1.055) ** 2.4) @ [.2126, .7152, .0722]
def contrast(c):
    a, b = brightness(c), brightness(CARD)
    return (np.maximum(a, b) + .05) / (np.minimum(a, b) + .05)
def grown(m, k=1):
    for _ in range(k):
        n = m.copy(); n[1:] |= m[:-1]; n[:-1] |= m[1:]; n[:, 1:] |= m[:, :-1]; n[:, :-1] |= m[:, 1:]; m = n
    return m
def reach(m, start):
    """What hangs together with these dots."""
    now = start & m
    while (more := grown(now) & m).sum() > now.sum(): now = more
    return now
def lost(a):
    """Dark shapes with nothing on them that can be made out: a black tile with a white letter isn't one."""
    left = (a[..., 3] > .35) & (contrast(a[..., :3]) < 1.5); seen = (a[..., 3] > .35) & (contrast(a[..., :3] * a[..., 3:] + CARD * (1 - a[..., 3:])) > 2.2)
    out = np.zeros_like(left)
    while left.any():
        start = np.zeros_like(left); start[tuple(np.argwhere(left)[0])] = True
        shape = reach(left, start); left &= ~shape
        rest = np.pad(~shape, 1, constant_values=True); corner = np.zeros_like(rest); corner[0, 0] = True
        whole = ~reach(rest, corner)[1:-1, 1:-1]
        if shape.sum() > 4 and (whole & seen).sum() < .07 * whole.sum(): out |= shape
    return out
def lighten(a):
    dark, out = lost(a), a.copy()
    for y, x in np.argwhere(grown(dark, 2) & (a[..., 3] > 0)):
        c = a[y, x, :3]; h, l, s = colorsys.rgb_to_hls(*c)
        much = 1 if dark[y, x] else np.clip((.16 - brightness(c)) / .12, 0, 1)  # soft edges go along in part
        to = np.full(3, .96 - .5 * l) if np.ptp(c) < .13 else np.array(colorsys.hls_to_rgb(h, max(l, .62), min(max(s, .45), .9)))
        out[y, x, :3] = c * (1 - much) + to * much
    return out
def brighten(a):
    solid = a[..., 3] > .5; hls = [[colorsys.rgb_to_hls(*c) for c in row] for row in a[..., :3]]
    for step in np.arange(0, .6, .02):
        out = a.copy(); out[..., :3] = [[colorsys.hls_to_rgb(h, l + (1 - l) * step, s) for h, l, s in row] for row in hls]
        if np.median(contrast(out[..., :3])[solid]) >= 3: break
    return out
def tile(a):
    """The same white tile a dark picture of someone's own gets (src/own.rs)."""
    size = a.shape[0]; at = np.abs(np.arange(size) + .5 - size / 2); part = round(size * .77)
    y, x = np.meshgrid(np.maximum(at - size * .27, 0), np.maximum(at - size * .27, 0), indexing="ij")
    white = np.full(a.shape, .96); white[..., 3] = (size * .23 + .5 - np.hypot(x, y)).clip(0, 1)
    im = Image.fromarray((a * 255).round().astype("uint8"), "RGBA").convert("RGBa").resize((part, part), Image.LANCZOS)
    out = Image.fromarray((white * 255).round().astype("uint8"), "RGBA"); out.alpha_composite(im.convert("RGBA"), ((size - part) // 2,) * 2)
    return np.array(out).astype(float) / 255
HOW = dict(lighten=lighten, brighten=brighten, tile=tile)
def lists():
    return {name: HOW[key] for key, _, rest in (line.partition(":") for line in open(here + "/logo_names.txt")) if key in HOW for name in rest.split()}
def light(im, how):
    out = (how(np.array(im.convert("RGBA")).astype(float) / 255) * 255).round().astype("uint8"); out[out[..., 3] == 0] = 0
    return Image.fromarray(out, "RGBA")
def packed(im):
    f = io.BytesIO(); im.quantize(64, method=Image.FASTOCTREE).convert("RGBA").save(f, "WEBP", lossless=True, quality=100, method=6)
    return f.getvalue()
if __name__ == "__main__":
    assets = here + "/../assets"; blob = open(assets + "/logos.bin", "rb").read(); out, lines, pairs = bytearray(), [], []; todo = lists()
    for line in open(assets + "/logos.txt").read().splitlines():
        at, long, rest = line.split(" ", 2); data = blob[int(at):int(at) + int(long)]
        if how := todo.pop(rest.split(" ")[0].lstrip("~="), None):
            before = Image.open(io.BytesIO(data)).convert("RGBA"); data = packed(light(before, how))
            pairs.append((rest.split(" ")[0].lstrip("~="), before, Image.open(io.BytesIO(data)).convert("RGBA")))
        lines.append(f"{len(out)} {len(data)} {rest}"); out += data
    if todo: sys.exit(f"no such logos: {' '.join(todo)}")
    if len(sys.argv) > 1:
        across, wide, high = 12, 122, 76; sheet = Image.new("RGB", (across * wide, -(-len(pairs) // across) * high), "#202325"); d = ImageDraw.Draw(sheet)
        for n, (name, *both) in enumerate(pairs):
            x, y = n % across * wide + 4, n // across * high + 2; d.text((x, y + 56), name[:18], fill="#9ca1a6")
            for k, im in enumerate(both): sheet.paste(im, (x + k * 56, y), im)
        sheet.save(sys.argv[1])
    open(assets + "/logos.bin", "wb").write(out); open(assets + "/logos.txt", "w").write("\n".join(lines) + "\n")
    print(len(pairs), "of", len(lines), "logos made lighter")
