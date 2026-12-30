"""ByteBoost's mark: a B split by a lightning bolt, built from exact measurements and written
out as SVG and as every PNG/ICO size the app, the installer and the extension use.

Construction (256 canvas, centred on 128,128 before the last step):
  B     152 x 176; every outer cut is 45 degrees and 32 long; the waist is at the exact middle.
  Bolt  a flat step 16 thick on the centre line, each step 40 wide. The left edges lean 1:5 and
        the right edges 2:5, so each pair is parallel and they close towards the bottom.
  Centre  the solid left side outweighs the cut right side, so a B whose box is centred looks
        too far left and low. The bolt sits 4 to the left and the whole mark moves by NUDGE.
  Surface  the same light as our other apps: a blue glow, fine grain and a thin bright rim. The SVG files are the plain version.
Sizes of 32 px and below have their own drawing: a wider bolt, with edges on whole pixels.

Usage: python tools/make_logo.py            (needs Pillow and numpy; rewrites the files in the repository)
"""
import base64
import io
import math
import re
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parents[1]
S = 256
TILE_TOP, TILE_BOTTOM = (0x2E, 0x74, 0xFF), (0x0B, 0x45, 0xF5)
WHITE, BLUE = (0xFF, 0xFF, 0xFF), (0x15, 0x57, 0xFF)
TILE_RADIUS = 57
LIFT = 12  # how far the bolt's step sits above the middle
RIGHT = 4  # and how far the bolt moves right; under one pixel in tiny icons, so they go without
NUDGE = (1.5, -2)  # makes the mark look centred, not just measure centred


def shape(step=8, widen=0, end=0, box=(52, 40, 204, 216), nudge=(0, 0), lift=LIFT, right_by=0):
    """The two pieces as corners (x, y, radius). `step` is half the flat step's thickness,
    `widen` and `end` open the bolt for tiny sizes, and `box` places the B."""
    left, top, right, bottom = box

    def c(x, y, r):
        return (left + (x - 52) * (right - left) / 152, top + (y - 40) * (bottom - top) / 176, r)

    upper, lower = 128 - lift - step, 128 - lift + step
    a1, a2, b1, b2 = (v + right_by for v in (80 - widen, 120 - widen, 106 + widen, 146 + widen))
    pieces = [
        [c(52, 40, 12), (a1 + 0.2 * (lower - top), top, 5), (a1, lower, 4), (a2, lower, 4),
         (a2 - 0.2 * (bottom - lower) - end, bottom, 2), c(84, 216, 12), c(52, 184, 12)],
        [(b1 + 0.4 * (upper - top), top, 5), c(164, 40, 12), c(196, 72, 12), c(196, 108, 12), c(176, 128, 8),
         c(204, 156, 12), c(204, 184, 12), c(172, 216, 12), (b2 - 0.4 * (bottom - upper) + end, bottom, 2),
         (b2, upper, 4), (b1, upper, 4)],
    ]
    return [[(x + nudge[0], y + nudge[1], r) for x, y, r in piece] for piece in pieces]


def for_size(size):
    if size <= 16:
        return shape(16, 1, 4, (48, 32, 208, 224), lift=16)
    if size <= 24:
        return shape(32 / 3, 2, 3, (160 / 3, 128 / 3, 608 / 3, 640 / 3), lift=32 / 3)
    if size <= 32:
        return shape(8, 3, 2, (48, 40, 208, 216), lift=16)
    return shape(nudge=NUDGE, right_by=RIGHT)


def corners(points):
    """For each corner: where its arc starts and ends, its radius and its turning direction."""
    n = len(points)
    for i, (x, y, r) in enumerate(points):
        (ax, ay, _), (bx, by, _) = points[i - 1], points[(i + 1) % n]
        la, lb = math.hypot(ax - x, ay - y), math.hypot(bx - x, by - y)
        ua, ub = ((ax - x) / la, (ay - y) / la), ((bx - x) / lb, (by - y) / lb)
        half = math.acos(max(-1, min(1, ua[0] * ub[0] + ua[1] * ub[1]))) / 2
        t = min(r / math.tan(half), la / 2, lb / 2)
        yield (x + ua[0] * t, y + ua[1] * t), (x + ub[0] * t, y + ub[1] * t), t * math.tan(half), ua, ub, (x, y), half


def svg_path(piece):
    parts = []
    for i, (start, end, r, ua, ub, _, _) in enumerate(corners(piece)):
        sweep = 1 if ua[0] * ub[1] - ua[1] * ub[0] < 0 else 0
        parts.append(f"{'L' if i else 'M'}{start[0]:.2f} {start[1]:.2f}A{r:.2f} {r:.2f} 0 0 {sweep} {end[0]:.2f} {end[1]:.2f}")
    return "".join(parts) + "Z"


def outline(piece, steps=16):
    """The same rounded piece as plain points, for drawing."""
    points = []
    for start, end, r, ua, ub, (x, y), half in corners(piece):
        mx, my = ua[0] + ub[0], ua[1] + ub[1]
        length = math.hypot(mx, my)
        far = r / math.sin(half)
        cx, cy = x + mx / length * far, y + my / length * far
        a0 = math.atan2(start[1] - cy, start[0] - cx)
        turn = (math.atan2(end[1] - cy, end[0] - cx) - a0 + math.pi) % (2 * math.pi) - math.pi
        points += [(cx + r * math.cos(a0 + turn * i / steps), cy + r * math.sin(a0 + turn * i / steps)) for i in range(steps + 1)]
    return points


def surface(n):
    """The tile's light, n x n: glow and grain."""
    y, x = (np.mgrid[0:n, 0:n] + 0.5) / n
    def spot(cx, cy, reach):
        return np.exp(-(((x - cx) ** 2 + (y - cy) ** 2) / reach ** 2))[..., None]
    def toward(base, colour, amount):
        return base + (np.array(colour, float) - base) * amount
    c = np.empty((n, n, 3)); c[:] = (0x14, 0x50, 0xF2)
    c = toward(c, (0x05, 0x12, 0x52), 0.88 * spot(0.92, 0.12, 0.46))
    c = toward(c, (0x3D, 0x86, 0xFF), 0.95 * spot(0.02, 0.36, 0.42))
    c = toward(c, (0x36, 0x7C, 0xFF), 0.95 * spot(0.74, 0.98, 0.36))
    grain = np.random.default_rng(7).normal(0, 1, (n, n, 1))
    c = c + grain * (7 if n >= 96 else 3 if n >= 48 else 0)
    return Image.fromarray(np.clip(c, 0, 255).astype("uint8"), "RGB")


def render(size, margin=0.0):
    """The tile at `size` pixels; `margin` is the empty border macOS icons keep (0 to 1)."""
    big = size * 8 if size <= 256 else size * 4
    inset = big * margin
    f = (big - 2 * inset) / S
    tile = round(size * (1 - 2 * margin))
    colours = Image.new("RGB", (big, big))
    colours.paste(surface(tile).resize((round(big - 2 * inset),) * 2, Image.Resampling.NEAREST), (round(inset),) * 2)
    # The thin bright rim, then the mark with a soft shadow, so it stands off the tile.
    rim = Image.new("L", (big, big), 0)
    width = max(1.6 * f, big / size * 0.8)
    ImageDraw.Draw(rim).rounded_rectangle([inset, inset, big - 1 - inset, big - 1 - inset], radius=TILE_RADIUS * f, outline=95 if size > 24 else 0, width=round(width))
    colours.paste((0xB8, 0xD6, 0xFF), (0, 0), rim)
    mark = Image.new("L", (big, big), 0)
    for piece in for_size(size):
        ImageDraw.Draw(mark).polygon([(inset + x * f, inset + y * f) for x, y in outline(piece)], fill=255)
    if size >= 48:
        shade = Image.new("L", (big, big), 0)
        shade.paste(mark, (0, round(4 * f)))
        colours.paste((0x02, 0x0A, 0x3A), (0, 0), shade.filter(ImageFilter.GaussianBlur(7 * f)).point(lambda v: v * 0.6))
    colours.paste(WHITE, (0, 0), mark)
    mask = Image.new("L", (big, big), 0)
    ImageDraw.Draw(mask).rounded_rectangle([inset, inset, big - 1 - inset, big - 1 - inset], radius=TILE_RADIUS * f, fill=255)
    # Shrink colour and outline apart, so the rounded edge keeps its blue instead of darkening.
    icon = colours.resize((size, size), Image.Resampling.BOX).convert("RGB")
    icon.putalpha(mask.resize((size, size), Image.Resampling.BOX))
    return icon


def hexc(rgb):
    return "#%02X%02X%02X" % rgb


def svg(tile=True, size=512, view="0 0 256 256", title="ByteBoost"):
    pieces = "".join(svg_path(piece) for piece in for_size(S))
    background = f"""  <defs>
    <linearGradient id="tile" x1="0" y1="0" x2="0" y2="1">
      <stop offset="0" stop-color="{hexc(TILE_TOP)}"/>
      <stop offset="1" stop-color="{hexc(TILE_BOTTOM)}"/>
    </linearGradient>
  </defs>
  <rect width="{S}" height="{S}" rx="{TILE_RADIUS}" fill="url(#tile)"/>
""" if tile else ""
    return f"""<svg xmlns="http://www.w3.org/2000/svg" viewBox="{view}" width="{size}" height="{size}">
  <title>{title}</title>
{background}  <path fill="{hexc(WHITE if tile else BLUE)}" d="{pieces}"/>
</svg>
"""


def set_path(path, name, pieces):
    """Redraws every `<path class="name" d="...">` in a source file."""
    text = path.read_bytes().decode("utf-8")
    text, count = re.subn(rf'(<path class="{name}" d=")[^"]*', lambda m: m[1] + "".join(map(svg_path, pieces)), text)
    if not count:
        raise SystemExit(f"{path} has no {name} path")
    path.write_bytes(text.encode("utf-8"))


def set_picture(path, name, size):
    """Puts the finished icon into every `<img class="name" src="...">` of a page."""
    data = io.BytesIO()
    render(size).save(data, "PNG", optimize=True)
    text, count = re.subn(rf'(<img class="{name}" src=")[^"]*', lambda m: m[1] + "data:image/png;base64," + base64.b64encode(data.getvalue()).decode(),
                          path.read_bytes().decode("utf-8"))
    if not count:
        raise SystemExit(f"{path} has no {name} picture")
    path.write_bytes(text.encode("utf-8"))


def wizard(width, height, size):
    """A picture for the Windows setup window: the icon centred on white."""
    picture = Image.new("RGB", (width, height), (255, 255, 255))
    icon = render(size)
    picture.paste(icon, ((width - size) // 2, (height - size) // 2), icon)
    return picture


def main():
    assets, macos, extension = ROOT / "native" / "assets", ROOT / "macos", ROOT / "extension" / "icons"
    mac_margin = 100 / 1024  # Apple's icon grid: an 824 px tile on a 1024 px canvas

    def write(path, text):
        path.write_text(text, encoding="utf-8", newline="\n")

    write(assets / "byteboost.svg", svg())
    write(assets / "byteboost-mark.svg", svg(tile=False))  # the bare mark, for light backgrounds
    border = S * mac_margin / (1 - 2 * mac_margin)
    write(macos / "byteboost-squircle.svg", svg(size=1024, view=f"{-border:.2f} {-border:.2f} {S + 2 * border:.2f} {S + 2 * border:.2f}", title="ByteBoost for macOS"))

    render(256).save(assets / "byteboost.png")
    render(64).save(assets / "byteboost-64.png")
    render(384, mac_margin).save(assets / "byteboost-macos.png")
    render(64).save(assets / "byteboost-macos-64.png")
    render(1024).save(macos / "byteboost-1024.png")
    render(1024, mac_margin).save(macos / "byteboost-squircle-1024.png")
    for size in (16, 32, 48, 128):
        render(size).save(extension / f"{size}.png")
    sizes = [16, 24, 32, 48, 64, 128, 256]
    frames = [render(size) for size in sizes]
    frames[-1].save(assets / "byteboost.ico", sizes=[(size, size) for size in sizes], append_images=frames[:-1])
    wizard(110, 110, 96).save(ROOT / "installer" / "wizard-small.bmp")
    wizard(164, 314, 112).save(ROOT / "installer" / "wizard-large.bmp")
    # The mark drawn inside the browser buttons, and the whole icon in the app (the phone page asks for /icon.png).
    for script in ("content.js", "mega.js"):
        set_path(ROOT / "extension" / script, "byteboost-mark", for_size(16))
    set_path(ROOT / "extension" / "instagram.js", "byteboost-mark", for_size(32))
    set_picture(ROOT / "native" / "ui" / "index.html", "logo", 84)
    print("Icons written.")


if __name__ == "__main__":
    main()
