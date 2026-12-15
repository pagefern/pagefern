#!/usr/bin/env python3
"""Draws the app icon and the website's social image, and writes every size
the packages and the site need. Needs Pillow (pip install pillow).

Run from the repository root after changing the product name or the icon:
    python3 packaging/icons/make-assets.py

Writes:
    packaging/icons/app.svg        Linux icon, website favicon source
    packaging/icons/app.ico        Windows program and installer icon
    packaging/icons/AppIcon.icns   macOS app icon
    docs/icon.svg, docs/favicon.ico, docs/icon-192.png, docs/icon-512.png,
    docs/apple-touch-icon.png, docs/og-image.png (1200x630 social preview)

The PNGs live directly in docs/ because .gitignore ignores *.png elsewhere.
"""
import math
import pathlib

from PIL import Image, ImageDraw, ImageFont

ROOT = pathlib.Path(__file__).resolve().parents[2]
ICONS = ROOT / "packaging" / "icons"
DOCS = ROOT / "docs"


def product():
    values = {}
    for line in (ROOT / "packaging" / "product.env").read_text().splitlines():
        if line.strip() and not line.startswith("#") and "=" in line:
            k, v = line.split("=", 1)
            values[k.strip()] = v.strip()
    return values


# ---- geometry on a 1024 x 1024 canvas ------------------------------------
S = 1024
RADIUS = 228
BG_TOP, BG_BOTTOM = (18, 165, 148), (10, 72, 68)
PAGE = [(300, 176), (612, 176), (744, 308), (744, 852), (300, 852)]
FOLD = [(612, 176), (612, 308), (744, 308)]
INK = (13, 110, 100)
LEAF = (22, 150, 120)


def bezier(p0, p1, p2, t):
    a = (1 - t) ** 2
    b = 2 * (1 - t) * t
    c = t * t
    return (a * p0[0] + b * p1[0] + c * p2[0], a * p0[1] + b * p1[1] + c * p2[1])


def fern():
    """A fern frond unfurling up the page: stem, curled tip and leaflets."""
    p0, p1, p2 = (408, 792), (640, 640), (560, 430)
    stem = [bezier(p0, p1, p2, i / 60) for i in range(61)]
    # fiddlehead: a spiral that continues the stem's direction
    end = stem[-1]
    prev = stem[-2]
    heading = math.atan2(end[1] - prev[1], end[0] - prev[0])
    r0 = 62
    centre = (end[0] + r0 * math.cos(heading - math.pi / 2),
              end[1] + r0 * math.sin(heading - math.pi / 2))
    a0 = heading + math.pi / 2
    spiral = []
    for i in range(1, 70):
        a = a0 - i * 0.11
        r = r0 * (1 - i / 95)
        spiral.append((centre[0] + r * math.cos(a), centre[1] + r * math.sin(a)))
    path = stem + spiral

    leaves = []
    n = 9
    for k in range(n):
        t = 0.08 + k * 0.088
        base = bezier(p0, p1, p2, t)
        ahead = bezier(p0, p1, p2, min(1, t + 0.01))
        dx, dy = ahead[0] - base[0], ahead[1] - base[1]
        d = math.hypot(dx, dy)
        tx, ty = dx / d, dy / d
        side = 1 if k % 2 == 0 else -1
        nx, ny = -ty * side, tx * side
        length = 150 * (1 - k / (n + 2))
        width = 30 * (1 - k / (n + 4))
        # leaflet points outward and a little upward along the stem
        ux, uy = nx * 0.85 + tx * 0.5, ny * 0.85 + ty * 0.5
        ul = math.hypot(ux, uy)
        ux, uy = ux / ul, uy / ul
        vx, vy = -uy, ux
        pts = []
        for j in range(0, 21):
            s = j / 20
            w = width * math.sin(math.pi * s) ** 0.9
            pts.append((base[0] + ux * length * s + vx * w, base[1] + uy * length * s + vy * w))
        for j in range(20, -1, -1):
            s = j / 20
            w = width * math.sin(math.pi * s) ** 0.9
            pts.append((base[0] + ux * length * s - vx * w, base[1] + uy * length * s - vy * w))
        leaves.append(pts)
    return path, leaves


STEM_WIDTH = 30


def draw_icon(size):
    scale = 4 * size / S
    big = int(S * scale)
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    grad = Image.new("RGBA", (1, big))
    for y in range(big):
        f = y / (big - 1)
        grad.putpixel((0, y), tuple(int(BG_TOP[i] + (BG_BOTTOM[i] - BG_TOP[i]) * f) for i in range(3)) + (255,))
    grad = grad.resize((big, big))
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).rounded_rectangle([0, 0, big - 1, big - 1], radius=RADIUS * scale, fill=255)
    img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    sc = lambda pts: [(x * scale, y * scale) for x, y in pts]
    shadow = [(x + 10, y + 14) for x, y in PAGE]
    d.polygon(sc(shadow), fill=(0, 40, 38, 90))
    d.polygon(sc(PAGE), fill=(255, 255, 255, 255))
    d.polygon(sc(FOLD), fill=(184, 239, 230, 255))
    path, leaves = fern()
    for leaf in leaves:
        d.polygon(sc(leaf), fill=LEAF + (255,))
    d.line(sc(path), fill=INK + (255,), width=int(STEM_WIDTH * scale), joint="curve")
    r = STEM_WIDTH * scale / 2
    for x, y in sc(path):
        d.ellipse([x - r, y - r, x + r, y + r], fill=INK + (255,))
    return img.resize((size, size), Image.LANCZOS)


def svg():
    path, leaves = fern()
    fmt = lambda pts: " ".join(f"{x:.1f},{y:.1f}" for x, y in pts)
    hexc = lambda c: "#%02x%02x%02x" % c
    shadow = [(x + 10, y + 14) for x, y in PAGE]
    parts = [
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {S} {S}" width="{S}" height="{S}">',
        '<defs><linearGradient id="bg" x1="0" y1="0" x2="0" y2="1">'
        f'<stop offset="0" stop-color="{hexc(BG_TOP)}"/><stop offset="1" stop-color="{hexc(BG_BOTTOM)}"/>'
        '</linearGradient></defs>',
        f'<rect width="{S}" height="{S}" rx="{RADIUS}" fill="url(#bg)"/>',
        f'<polygon points="{fmt(shadow)}" fill="#002826" fill-opacity="0.35"/>',
        f'<polygon points="{fmt(PAGE)}" fill="#ffffff"/>',
        f'<polygon points="{fmt(FOLD)}" fill="#b8efe6"/>',
    ]
    parts += [f'<polygon points="{fmt(leaf)}" fill="{hexc(LEAF)}"/>' for leaf in leaves]
    parts.append(f'<polyline points="{fmt(path)}" fill="none" stroke="{hexc(INK)}" '
                 f'stroke-width="{STEM_WIDTH}" stroke-linecap="round" stroke-linejoin="round"/>')
    parts.append("</svg>\n")
    return "\n".join(parts)


def font(names, size):
    for n in names:
        for base in ("/usr/share/fonts/opentype/inter", "/usr/share/fonts/truetype/dejavu",
                     "/Library/Fonts", "/System/Library/Fonts/Supplemental", "C:/Windows/Fonts"):
            p = pathlib.Path(base) / n
            if p.exists():
                return ImageFont.truetype(str(p), size)
    return ImageFont.load_default(size)


def og_image(p):
    w, h = 1200, 630
    img = Image.new("RGB", (w, h))
    d = ImageDraw.Draw(img)
    for y in range(h):
        f = y / (h - 1)
        top, bottom = (9, 40, 38), (4, 22, 21)
        d.line([(0, y), (w, y)], fill=tuple(int(top[i] + (bottom[i] - top[i]) * f) for i in range(3)))
    icon = draw_icon(300)
    img.paste(icon, (90, 165), icon)
    bold = font(["Inter-Bold.otf", "DejaVuSans-Bold.ttf", "arialbd.ttf"], 96)
    reg = font(["Inter-Regular.otf", "DejaVuSans.ttf", "arial.ttf"], 40)
    small = font(["Inter-Medium.otf", "DejaVuSans.ttf", "arial.ttf"], 30)
    x = 450
    d.text((x, 175), p["PRODUCT_NAME"], font=bold, fill=(255, 255, 255))
    d.text((x, 305), "The open source PDF viewer", font=reg, fill=(204, 251, 241))
    d.text((x, 355), "and editor for the AI era", font=reg, fill=(204, 251, 241))
    d.text((x, 440), "Built entirely by AI  ·  Windows  ·  macOS  ·  Linux", font=small, fill=(94, 234, 212))
    return img


def main():
    p = product()
    ICONS.mkdir(parents=True, exist_ok=True)
    DOCS.mkdir(parents=True, exist_ok=True)
    text = svg()
    (ICONS / "app.svg").write_text(text)
    (DOCS / "icon.svg").write_text(text)
    big = draw_icon(1024)
    big.save(ICONS / "app.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    big.save(ICONS / "AppIcon.icns")
    big.save(DOCS / "favicon.ico", sizes=[(16, 16), (32, 32), (48, 48)])
    for size, name in ((512, "icon-512.png"), (192, "icon-192.png"), (180, "apple-touch-icon.png")):
        draw_icon(size).save(DOCS / name, optimize=True)
    og_image(p).save(DOCS / "og-image.png", optimize=True)
    print("icons and social image written")


if __name__ == "__main__":
    main()
