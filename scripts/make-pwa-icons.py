#!/usr/bin/env python3
"""Regenerate the PWA icons in public/icons/ from app/icon.svg's mark.

The SVG is a 32x32 dark square with a white location pin whose knocked-out
negative space forms a "P" for Place Me. The curves below are the same paths,
sampled into polygons so the PNGs match the favicon instead of being a
different logo that happens to share a name. Run after changing app/icon.svg:

    python3 scripts/make-pwa-icons.py
"""

from pathlib import Path

from PIL import Image, ImageDraw

OUT = Path(__file__).resolve().parent.parent / "public" / "icons"
DARK = (10, 10, 11)
LIGHT = (250, 250, 250)
SUPERSAMPLE = 4


def bezier(p0, p1, p2, p3, steps=40):
    points = []
    for i in range(steps + 1):
        t = i / steps
        u = 1 - t
        x = u**3 * p0[0] + 3 * u * u * t * p1[0] + 3 * u * t * t * p2[0] + t**3 * p3[0]
        y = u**3 * p0[1] + 3 * u * u * t * p1[1] + 3 * u * t * t * p2[1] + t**3 * p3[1]
        points.append((x, y))
    return points


# app/icon.svg: outer pin, then the "P" cut out of it.
PIN = (
    bezier((16, 29.5), (13, 25), (7, 19), (7, 13.5))
    + bezier((7, 13.5), (7, 8.5), (11, 4), (16, 4))
    + bezier((16, 4), (21, 4), (25, 8.5), (25, 13.5))
    + bezier((25, 13.5), (25, 19), (19, 25), (16, 29.5))
)

P_CUT = (
    [(10.5, 8.5), (17, 8.5)]
    + bezier((17, 8.5), (19.8, 8.5), (21, 10.2), (21, 12.2))
    + bezier((21, 12.2), (21, 14.4), (19.6, 15.8), (17, 15.8))
    + [(13.5, 15.8), (13.5, 20.5), (10.5, 20.5)]
)


def draw(size: int) -> Image.Image:
    big = size * SUPERSAMPLE
    scale = big / 32.0
    img = Image.new("RGB", (big, big), DARK)
    d = ImageDraw.Draw(img)
    d.polygon([(x * scale, y * scale) for x, y in PIN], fill=LIGHT)
    d.polygon([(x * scale, y * scale) for x, y in P_CUT], fill=DARK)
    return img.resize((size, size), Image.Resampling.LANCZOS)


def maskable(size: int) -> Image.Image:
    """Artwork scaled into the central safe zone (maskable icons get cropped)."""
    inner = draw(round(size * 0.6))
    canvas = Image.new("RGB", (size, size), DARK)
    off = (size - inner.width) // 2
    canvas.paste(inner, (off, off))
    return canvas


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    for name, im in [
        ("icon-192.png", draw(192)),
        ("icon-512.png", draw(512)),
        ("icon-maskable-512.png", maskable(512)),
        ("apple-touch-icon.png", draw(180)),
    ]:
        im.save(OUT / name, optimize=True)
        print(f"{name} {im.size}")


if __name__ == "__main__":
    main()
