"""Packs company logos into assets/logos.bin and assets/logos.txt, each a small lossless WebP drawn for a dark background.
Usage: make_icons.py <dashboard-icons checkout> <unpacked @iconify-json/logos> <2factorauth/twofactorauth checkout> <word list> <unpacked simple-icons>... (newest first)
Sources, best first: tests/logos (see assets/LOGO-CREDITS.txt), Dashboard Icons (Apache-2.0), SVG Logos (CC0), Simple Icons (CC0), 2FA Directory
(which also says which sites each belongs to). The word list is google-10000-english's 20k.txt. Drawn by Chrome, so gradients come out right.
tests/logo_names.txt has the corrections kept by hand.
Each line of logos.txt: where the picture starts, its length, the logo's name, then other names, "=names" that must be the whole title, and sites. A name with ~ isn't one people's titles are matched with."""
import base64, html, io, json, os, re, sys, unicodedata
from PIL import Image
from playwright.sync_api import sync_playwright
from light_logos import HOW, light, lists as too_dark
SIZE = 52
# Brands in the word list whose name may still begin a longer title ("Google work", "Netflix family").
KNOWN = """adidas adobe alibaba amazon amd apple asus bmw cisco debian dell disney ebay epson expedia ferrari firefox flickr fujitsu garmin gmail
google hilton honda hotmail hsbc hyundai ibm intel itunes kodak lexmark linux logitech macquarie marriott mastercard mazda mcafee
mediawiki mercedes microsoft mitsubishi motorola mozilla myspace mysql nasa nba netgear nhl nike nintendo nissan nokia norton nvidia
oracle outlook panasonic paramount paypal playstation porsche samsung skype sony starbucks steam stripe subaru suzuki symantec telstra
ticketmaster toyota tripadvisor uber ubuntu verizon vodafone volkswagen volvo wikipedia windows wordpress xbox yahoo zoom"""
squash = lambda t: "".join(c for c in t.lower() if c.isalnum())
svgs, names, spare, others = {}, {}, {}, {}
def add(key, text, more=()):
    if key and key not in svgs:
        svgs[key] = text; names[key] = list(dict.fromkeys([key] + [squash(m) for m in more if squash(m)]))
    elif key:  # second choices, for when the first turns out to be a long wordmark
        others.setdefault(key, []).append(text)
dash, logos, tfa, wordlist, simple = sys.argv[1], sys.argv[2], sys.argv[3], sys.argv[4], sys.argv[5:]
have = {f[:-4] for f in os.listdir(dash + "/svg")}
for stem in sorted(have):
    if re.search(r"-(light|dark)$", stem) and re.sub(r"-(light|dark)$", "", stem) in have: continue
    best = stem + "-light" if stem + "-light" in have else stem
    path = f"{dash}/svg/{best}.svg"
    if not os.path.exists(path) or os.path.getsize(path) > 200_000: continue
    meta = f"{dash}/meta/{stem}.json"
    key = squash(stem)
    if best != stem and key not in svgs and os.path.exists(f"{dash}/svg/{stem}.svg"):
        spare[key + "|"] = open(f"{dash}/svg/{stem}.svg", encoding="utf8", errors="replace").read()  # its everyday colours
    add(key, open(path, encoding="utf8", errors="replace").read(), json.load(open(meta)).get("aliases", []) if os.path.exists(meta) else [])
pack = json.load(open(logos + "/package/icons.json"))
for name, icon in pack["icons"].items():
    w, h = icon.get("width", pack.get("width", 256)), icon.get("height", pack.get("height", 256))
    if not 0.7 < w / h < 1.45: continue  # wordmarks can't be read this small
    add(squash(re.sub(r"-icon$", "", name)), f'<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" viewBox="0 0 {w} {h}">{icon["body"]}</svg>')
def slug(t):
    t = t.lower()
    for a, b in (("+", "plus"), (".", "dot"), ("&", "and")): t = t.replace(a, b)
    return re.sub(r"[^a-z0-9]", "", unicodedata.normalize("NFD", t))
for folder in simple:
    folder += "/package"
    data = json.load(open(next(p for p in (folder + "/data/simple-icons.json", folder + "/_data/simple-icons.json") if os.path.exists(p))))
    for i in data if isinstance(data, list) else data["icons"]:
        s = i.get("slug") or slug(i["title"]); path = f"{folder}/icons/{s}.svg"
        if not os.path.exists(path): continue
        a = i.get("aliases", {})
        add(s, open(path).read().replace("<svg ", f'<svg fill="#{i["hex"]}" ', 1), [i["title"]] + a.get("aka", []) + [x["title"] for x in a.get("dup", [])] + a.get("old", []))
here = os.path.dirname(os.path.abspath(__file__))
hand, lists = {}, {}
for line in open(here + "/logo_names.txt"):
    if line.strip() and line[0] != "#":
        key, rest = line.split(":", 1)
        if key in ("apart", "skip", "drop"): lists[key] = set(rest.split())
        elif key in HOW: continue
        else: hand.setdefault(key, []).extend(rest.split())
for key in lists["drop"] - set(hand):
    svgs.pop(key, None); names.pop(key, None); others.pop(key, None); spare.pop(key + "|", None)
# The 2FA Directory: an icon and the web addresses for each of its sites.
sites = {}
two = {"com", "co", "net", "org", "gov", "edu", "ac", "id", "asn"}
claimed = {word: k for k, some in hand.items() for word in some if "." in word and word[0] != "-"}
for folder, _, files in sorted(os.walk(tfa + "/entries")):
    for file in sorted(files):
        for title, e in json.load(open(f"{folder}/{file}", encoding="utf8")).items():
            domain = e["domain"]; parts = domain.split("."); all_sites = [domain] + e.get("additional-domains", [])
            if domain in lists["skip"]: continue
            end = 2 if len(parts) > 2 and len(parts[-1]) == 2 and parts[-2] in two else 1
            label = squash(parts[0]) if len(parts) == end + 1 else ""
            known = claimed[domain] if claimed.get(domain) in names else None if domain in claimed or domain in lists["apart"] else next((k for k in (squash(title), label, squash(domain)) if k in names), None)
            picture = f"{tfa}/img/{(e.get('img') or domain + '.svg')[0]}/{e.get('img') or domain + '.svg'}"
            if known:
                sites.setdefault(known, []).extend(all_sites)
                if os.path.exists(picture) and os.path.getsize(picture) < 200_000: others.setdefault(known, []).append(open(picture, encoding="utf8", errors="replace").read())
                continue
            regions = e.get("regions") or []
            if domain in claimed: regions = []
            if regions and "au" not in regions and not all(r.startswith("-") for r in regions): continue  # banks and shops of one other country
            if not picture.endswith(".svg") or not os.path.exists(picture) or os.path.getsize(picture) > 200_000: continue
            key = claimed.get(domain) or (squash(title) if squash(title) not in names else squash(domain))
            if not key or key in names: continue
            add(key, open(picture, encoding="utf8", errors="replace").read(), [label] if label not in names and domain not in lists["apart"] else [])
            sites.setdefault(key, []).extend(all_sites)
svgs |= spare
svgs |= {f"{k}|{n}": t for k, some in others.items() for n, t in enumerate(some)}
def brightness(im):
    px = [p for p in im.resize((26, 26)).getdata() if p[3] > 128]
    return sum(.2126 * (p[0] / 255) ** 2.2 + .7152 * (p[1] / 255) ** 2.2 + .0722 * (p[2] / 255) ** 2.2 for p in px) / max(1, len(px))
def fit(im, widest=2.6):
    """Fills the space, then makes sure it can be seen on near-black."""
    box = im.getchannel("A").point(lambda v: 255 if v > 20 else 0).getbbox()
    if not box or box[2] - box[0] < 8: return None
    if not 1 / widest < (box[2] - box[0]) / (box[3] - box[1]) < widest: return None  # too thin to make out; a letter is clearer
    im = im.crop(box); k = SIZE / max(im.size)
    im = im.convert("RGBa").resize([max(1, round(s * k)) for s in im.size], Image.LANCZOS).convert("RGBA")
    out = Image.new("RGBA", (SIZE, SIZE)); out.paste(im, ((SIZE - im.width) // 2, (SIZE - im.height) // 2))
    px = [p for p in out.getdata() if p[3] > 128]
    light = lambda p: (.2126 * (p[0] / 255) ** 2.2 + .7152 * (p[1] / 255) ** 2.2 + .0722 * (p[2] / 255) ** 2.2)
    if not px or sum(light(p) for p in px) / len(px) >= .055: return out
    if max(max(p[:3]) - min(p[:3]) for p in px) < 40 and max(light(p) for p in px) < .1:
        return Image.merge("RGBA", [Image.new("L", out.size, 245)] * 3 + [out.getchannel("A")])
    if max(light(p) for p in px) < .12:  # one dark colour: lighten it, keeping the hue
        import colorsys
        def up(p):
            h, l, s = colorsys.rgb_to_hls(*[c / 255 for c in p[:3]]); return tuple(round(c * 255) for c in colorsys.hls_to_rgb(h, .66, max(s, .55) if s > .15 else s)) + (p[3],)
        cache = {}; out.putdata([cache.setdefault(p, up(p)) for p in out.getdata()]); return out
    return out  # dark with light parts reads as it is
keys = sorted(svgs); per = 200; blob = bytearray(); lines = []; drawn = {}
with sync_playwright() as p:
    page = p.chromium.launch(executable_path="/usr/bin/google-chrome", args=["--no-sandbox"]).new_page(viewport=dict(width=20 * 112, height=10 * 112))
    for start in range(0, len(keys), per):
        some = keys[start:start + per]
        page.set_content("<style>*{margin:0}body{background:transparent}div{position:absolute;width:104px;height:104px}img{width:100%;height:100%;object-fit:contain}</style>" + "".join(
            f'<div style="left:{n % 20 * 112}px;top:{n // 20 * 112}px"><img src="data:image/svg+xml;base64,{base64.b64encode(svgs[k].encode()).decode()}" onerror="this.remove()"></div>' for n, k in enumerate(some)))
        page.evaluate("Promise.all([...document.images].map(i=>i.decode().catch(()=>0)))")
        sheet = Image.open(io.BytesIO(page.screenshot(omit_background=True))).convert("RGBA")
        for n, k in enumerate(some):
            x, y = n % 20 * 112, n // 20 * 112
            drawn[k] = sheet.crop((x, y, x + 104, y + 104))
# Logos the collections lack, or only have as long wordmarks: each site's own icon.
extra = here + "/logos"
extras = {f[:-4] for f in os.listdir(extra)}  # chosen by hand, so a wide one is fine
for f in sorted(os.listdir(extra)):
    k = f[:-4]; names.setdefault(k, [k]); drawn[k] = Image.open(os.path.join(extra, f)).convert("RGBA"); drawn.pop(k + "|", None)
# Which names may be used, and how.
words = set(open(wordlist).read().split()) - set(KNOWN.split())
owner = {}  # each site belongs to one logo, and what's written by hand wins
for k, some in hand.items():
    if k not in names: print("no picture for", k); continue
    for word in some:
        if "." in word and word[0] != "-": owner[word] = k
for k, some in sites.items():
    for site in some:
        if "-" + site not in hand.get(k, []): owner.setdefault(site, k)
for k in names:
    some = hand.get(k, []); away = {w[1:] for w in some if w[0] == "-"}
    mine = [w for w in some if w[0] != "-" and "." not in w]; whole = {w[1:] for w in mine if w[0] == "="}
    plain = [w for w in dict.fromkeys(names[k] + mine) if w[0] != "=" and w not in away and w not in whole]
    # Nicknames from the packs that are everyday words ("music", "router") say nothing about the site.
    plain = [w for w in plain if w == k or w in mine or w not in words and len(w) > 2]
    hold = lambda w: w not in mine and (w in words or len(w) < 4)  # a common word only counts when it's the whole title
    own = "~" + k if k in away else "=" + k if k in whole or hold(k) else k
    names[k] = [own] + [w for w in sorted("=" + w if hold(w) else w for w in plain if w != k) + sorted("=" + w for w in whole if w != k)] + sorted(s for s, o in owner.items() if o == k)
darks = too_dark()
for k in sorted(names):
    # The version made for dark backgrounds is often plain white, so it's only used where the coloured one is too dark.
    own = drawn.get(k + "|")
    im = fit(own if own and brightness(own) > .1 else drawn[k]) or (own and fit(own)) or (fit(drawn[k], 3.6) if k in extras else None) or next((f for n in range(len(others.get(k, []))) if (f := fit(drawn[f"{k}|{n}"]))), None)
    if im is None: continue
    if k in darks: im = light(im, darks[k])
    f = io.BytesIO(); im.quantize(64, method=Image.FASTOCTREE).convert("RGBA").save(f, "WEBP", lossless=True, quality=100, method=6)  # a quarter smaller than PNG
    lines.append(f"{len(blob)} {f.tell()} " + " ".join(names[k])); blob += f.getvalue()
here = os.path.join(here, "..", "assets")
open(here + "/logos.bin", "wb").write(blob); open(here + "/logos.txt", "w").write("\n".join(lines))
print(len(lines), "logos", len(blob) // 1024, "KB")
