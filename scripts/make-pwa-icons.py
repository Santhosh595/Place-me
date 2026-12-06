#!/usr/bin/env python3
"""Regenerate the PWA icons in public/icons/ from app/icon.svg's mark.

The SVG is a 32x32 dark square with a white outlined square (8,8)-(24,24)
and a plus (12..20). This draws the same geometry with Pillow so the PNGs
match the favicon instead of being a different logo that happens to share
a name. Run after changing app/icon.svg:

    python3 scripts/make-pwa-icons.py
"""

from PIL import Image, ImageDraw
from pathlib import Path

OUT = Path(__file__).resolve().parent.parent / "public" / "icons"
DARK = (10, 10, 11)
LIGHT = (250, 250, 250)


def draw(size: int) -> Image.Image:
    img = Image.new("RGB", (size, size), DARK)
    d = ImageDraw.Draw(img)
    s = size / 32.0
    w = max(1, round(2 * s))
    d.rectangle([8 * s, 8 * s, 24 * s, 24 * s], outline=LIGHT, width=w)
    d.line([(12 * s, 16 * s), (20 * s, 16 * s)], fill=LIGHT, width=w)
    d.line([(16 * s, 12 * s), (16 * s, 20 * s)], fill=LIGHT, width=w)
    return img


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
