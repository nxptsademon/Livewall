"""Renders the LiveWall icon set (PNG sizes + multi-resolution ICO).

Usage: python scripts/generate-icons.py
Requires Pillow. The design is drawn procedurally so it stays crisp at
every size: a rounded tile with a blue-violet gradient and two layered
waves suggesting a living landscape.
"""

import math
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "src-tauri" / "icons"
ASSETS = ROOT / "src" / "assets"
MASTER = 1024


def lerp(a, b, t):
    return tuple(int(a[i] + (b[i] - a[i]) * t) for i in range(len(a)))


def gradient(size, top, bottom):
    img = Image.new("RGBA", (size, size))
    px = img.load()
    for y in range(size):
        for x in range(size):
            t = min(1.0, max(0.0, (x * 0.35 + y * 0.65) / size))
            px[x, y] = lerp(top, bottom, t)
    return img


def wave(size, base, amplitude, phase, colour):
    layer = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(layer)
    points = []
    for i in range(0, size + 1, 4):
        y = base + math.sin(i / size * math.pi * 2 + phase) * amplitude
        points.append((i, y))
    points += [(size, size), (0, size)]
    draw.polygon(points, fill=colour)
    return layer


def master():
    s = MASTER
    tile = gradient(s, (59, 130, 246, 255), (139, 92, 246, 255))
    tile = Image.alpha_composite(tile, wave(s, s * 0.60, s * 0.06, 0.6, (255, 255, 255, 70)))
    tile = Image.alpha_composite(tile, wave(s, s * 0.70, s * 0.05, 2.4, (255, 255, 255, 150)))
    # Sun / glow.
    glow = Image.new("RGBA", (s, s), (0, 0, 0, 0))
    ImageDraw.Draw(glow).ellipse((s * 0.56, s * 0.18, s * 0.80, s * 0.42), fill=(255, 255, 255, 235))
    glow = Image.alpha_composite(glow.filter(ImageFilter.GaussianBlur(s * 0.03)), glow)
    tile = Image.alpha_composite(tile, glow)
    # Rounded-square mask with a margin, as Windows icons expect.
    margin = int(s * 0.06)
    mask = Image.new("L", (s, s), 0)
    ImageDraw.Draw(mask).rounded_rectangle((margin, margin, s - margin, s - margin), radius=int(s * 0.22), fill=255)
    alpha = ImageChops.multiply(tile.getchannel("A"), mask)
    tile.putalpha(alpha)
    return tile


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    ASSETS.mkdir(parents=True, exist_ok=True)
    icon = master()
    resize = lambda n: icon.resize((n, n), Image.LANCZOS)
    resize(32).save(OUT / "32x32.png")
    resize(128).save(OUT / "128x128.png")
    resize(256).save(OUT / "128x128@2x.png")
    resize(512).save(OUT / "icon.png")
    icon.save(OUT / "icon.ico", sizes=[(16, 16), (24, 24), (32, 32), (48, 48), (64, 64), (128, 128), (256, 256)])
    resize(64).save(ASSETS / "logo.png")
    print("icons written to", OUT)


if __name__ == "__main__":
    main()
