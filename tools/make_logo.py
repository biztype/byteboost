"""ByteBoost's mark: a minimal falcon diving diagonally, drawn once and written out as an SVG
and as PNG/ICO sizes, so every size matches exactly.

The bird is designed flying to the right in its own frame, then turned to dive down-right.

Usage: python mark.py <out_dir>
"""
import math
import sys
from pathlib import Path

from PIL import Image, ImageDraw

S = 512
TILE_TOP, TILE_BOTTOM = (0x3B, 0x76, 0xF2), (0x1D, 0x45, 0xC0)
MARK = (0xFF, 0xFF, 0xFF)
FAR = (0xC7, 0xD7, 0xFE)  # the wing behind, a shade softer for depth
ANGLE = math.radians(50)  # dive angle below horizontal
SCALE = 1.0
CENTER = (256, 262)

# Shapes in the bird's own frame: x forward (towards the beak), y down.
# Drawn straight on the 512 grid: the bird dives towards the bottom right.
NEAR_WING = [  # front wing: a long blade streaming back to the top left
    ("M", (96, 120)),
    ("C", (170, 190), (250, 252), (330, 300)),
    ("L", (290, 346)),
    ("C", (220, 286), (150, 216), (96, 120)),
    ("Z",),
]
FAR_WING = [  # far wing, lifted: a blade streaming back to the top
    ("M", (288, 64)),
    ("C", (310, 140), (336, 216), (366, 286)),
    ("L", (314, 306)),
    ("C", (298, 226), (288, 146), (288, 64)),
    ("Z",),
]
BODY = [  # body and a slim falcon head, ending in a short hooked beak
    ("M", (248, 346)),
    ("L", (330, 284)),
    ("C", (352, 288), (372, 300), (386, 318)),
    ("C", (396, 330), (400, 344), (400, 358)),
    ("C", (406, 374), (414, 392), (422, 410)),        # hooked beak tip
    ("C", (408, 406), (394, 398), (384, 390)),
    ("C", (342, 388), (292, 372), (248, 346)),
    ("Z",),
]
EYE = ((370, 328), 7.0)
SHAPES = [(FAR_WING, FAR), (NEAR_WING, MARK), (BODY, MARK)]
GAP = 8  # the slit of background colour between the body and the wings


def bounds():
    pts = [p for shape, _ in SHAPES for c in shape for p in c[1:]]
    xs, ys = [p[0] for p in pts], [p[1] for p in pts]
    return (min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2


MID = bounds()


def place(p):
    """From the bird's frame to the 512 grid: centre, rotate to dive, scale, move."""
    x, y = p[0] - MID[0], p[1] - MID[1]
    return (256 + SCALE * x, 256 + SCALE * y)


def placed(cmds):
    return [(c[0], *[place(p) for p in c[1:]]) for c in cmds]


def svg_path(cmds):
    return " ".join(c[0] + " ".join(f"{x:.1f} {y:.1f}" for x, y in c[1:]) for c in cmds)


def hexc(rgb):
    return "#%02X%02X%02X" % rgb[:3]


def flatten(cmds, steps=32):
    pts, cur, start = [], None, None
    for c in cmds:
        k = c[0]
        if k == "M":
            cur = start = c[1]
            pts.append(cur)
        elif k == "L":
            cur = c[1]
            pts.append(cur)
        elif k == "C":
            (ax, ay), (bx, by), (x, y) = c[1], c[2], c[3]
            x0, y0 = cur
            for i in range(1, steps + 1):
                t = i / steps
                u = 1 - t
                pts.append((u**3 * x0 + 3 * u * u * t * ax + 3 * u * t * t * bx + t**3 * x,
                            u**3 * y0 + 3 * u * u * t * ay + 3 * u * t * t * by + t**3 * y))
            cur = (x, y)
        elif k == "Z":
            cur = start
    return pts


def write_svgs(out):
    eye_c, eye_r = place(EYE[0]), EYE[1] * SCALE
    marks = "\n    ".join(
        f'<path d="{svg_path(placed(s))}" fill="{{{name}}}"' + (' stroke="{gap}" stroke-width="%d" stroke-linejoin="round" paint-order="stroke"' % (GAP * 2) if s is BODY else "") + "/>"
        for (s, _), name in zip(SHAPES, ["far", "mark", "mark"])
    )
    tile = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {S} {S}" width="{S}" height="{S}">
  <title>ByteBoost</title>
  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{hexc(TILE_TOP)}"/>
      <stop offset="1" stop-color="{hexc(TILE_BOTTOM)}"/>
    </linearGradient>
  </defs>
  <rect width="{S}" height="{S}" rx="112" fill="url(#tile)"/>
  <g>
    {marks.format(far=hexc(FAR), mark=hexc(MARK), gap=hexc(TILE_BOTTOM))}
    <circle cx="{eye_c[0]:.1f}" cy="{eye_c[1]:.1f}" r="{eye_r:.1f}" fill="{hexc(TILE_BOTTOM)}"/>
  </g>
</svg>
"""
    # The bare mark in brand teal, for light backgrounds, documents and the web.
    bare = f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {S} {S}" width="{S}" height="{S}">
  <title>ByteBoost</title>
  <mask id="eye"><rect width="{S}" height="{S}" fill="#fff"/><circle cx="{eye_c[0]:.1f}" cy="{eye_c[1]:.1f}" r="{eye_r:.1f}" fill="#000"/></mask>
  <g mask="url(#eye)">
    {marks.format(far="#618BFF", mark="#2563EB", gap="#FFFFFF")}
  </g>
</svg>
"""
    (out / "byteboost.svg").write_text(tile, encoding="utf-8")
    (out / "byteboost-mark.svg").write_text(bare, encoding="utf-8")


def render(size, tile=True, colors=None):
    k = 4
    big = size * k
    f = big / S
    img = Image.new("RGBA", (big, big), (0, 0, 0, 0))
    if tile:
        grad = Image.new("RGBA", (big, big))
        gd = ImageDraw.Draw(grad)
        for y in range(big):
            t = y / max(1, big - 1)
            gd.line([(0, y), (big, y)], fill=tuple(round(a + (b - a) * t) for a, b in zip(TILE_TOP, TILE_BOTTOM)) + (255,))
        mask = Image.new("L", (big, big), 0)
        ImageDraw.Draw(mask).rounded_rectangle([0, 0, big - 1, big - 1], radius=112 * f, fill=255)
        img.paste(grad, (0, 0), mask)
    d = ImageDraw.Draw(img)
    palette = colors or {FAR: FAR, MARK: MARK}
    background = TILE_BOTTOM + (255,) if tile else (255, 255, 255, 255)
    for shape, color in SHAPES:
        points = [(x * f, y * f) for x, y in flatten(placed(shape))]
        if shape is BODY:
            d.line(points + [points[0]], fill=background, width=round(GAP * f * SCALE), joint="curve")
        d.polygon(points, fill=palette[color] + (255,))
    (ex, ey), r = place(EYE[0]), EYE[1] * SCALE * (1.3 if size < 48 else 1.0)
    eye_color = TILE_BOTTOM + (255,) if tile else (0, 0, 0, 0)
    d.ellipse([(ex - r) * f, (ey - r) * f, (ex + r) * f, (ey + r) * f], fill=eye_color)
    return img.resize((size, size), Image.LANCZOS)


def main():
    out = Path(sys.argv[1])
    out.mkdir(parents=True, exist_ok=True)
    write_svgs(out)
    render(512).save(out / "byteboost-512.png")
    render(1024).save(out.parent.parent / "macos" / "byteboost-1024.png")  # macOS app icon
    render(256).save(out / "byteboost.png")
    render(64).save(out / "byteboost-64.png")
    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [render(s) for s in sizes]
    frames[-1].save(out / "byteboost.ico", sizes=[(s, s) for s in sizes], append_images=frames[:-1])
    ext = out / "extension-icons"
    ext.mkdir(exist_ok=True)
    extension_master = Path(__file__).resolve().parents[1] / "macos" / "byteboost-squircle-1024.png"
    with Image.open(extension_master) as icon:
        for s in (16, 32, 48, 128):
            icon.resize((s, s), Image.Resampling.LANCZOS).save(ext / f"{s}.png")
    # Review sheet: tiles on dark and light, plus the bare teal mark on white.
    sheet = Image.new("RGBA", (900, 300), (14, 16, 18, 255))
    ImageDraw.Draw(sheet).rectangle([0, 150, 900, 300], fill=(244, 246, 248, 255))
    x = 16
    for s in (128, 64, 48, 32, 24, 16):
        icon = render(s)
        sheet.alpha_composite(icon, (x, 75 - s // 2))
        sheet.alpha_composite(icon, (x, 225 - s // 2))
        x += s + 26
    bare = render(128, tile=False, colors={FAR: (0x61, 0x8B, 0xFF), MARK: (0x25, 0x63, 0xEB)})
    sheet.alpha_composite(bare, (740, 160))
    sheet.save(out / "sheet.png")
    print("written to", out)


if __name__ == "__main__":
    main()
